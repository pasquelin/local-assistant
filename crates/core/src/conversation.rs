//! The loop between the person, the model and the application.
use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    application::Application,
    approval::{Approval, ApprovalLine, ApprovalReply},
    language::Language,
    memory::Memory,
    outer,
    roles::{
        Call, End, Limits, Meaning, Message, ModelError, OnlineUse, Rank, Reply, Stop, Talk,
        Transcript,
    },
    search::Search,
    settings::Settings,
    shown::{Shown, shown},
    texts::fill,
    tools::{Problem, Toolbox, action_entries, document_entries},
    values::Values,
};

/// Same call or same failure repeated: the model goes round in circles.
const MOST_REPEATS: usize = 3;
/// A change can be wanted twice: one more call, after the advice not to repeat it.
const MOST_CHANGES: usize = 4;
const MOST_FAILURES: usize = 6;
/// Length kept of an old tool answer, when the memory is full.
const SHORT_ANSWER: usize = 400;

/// A question for the person. Without choices, they write the answer.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Question {
    pub question: String,
    pub choices: Vec<String>,
    /// The person can take several choices.
    pub is_multiple: bool,
}

/// What the assistant is doing.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Step {
    pub tool: String,
    pub action: Option<String>,
    pub is_change: bool,
    pub title: String,
    pub values: Value,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    tag = "type",
    content = "value"
)]
pub enum Event {
    /// The conversation leaves the computer for this request.
    Online(OnlineUse),
    /// Piece of the text for the person.
    Text(String),
    Started(Step),
    Ended {
        is_done: bool,
        answer: String,
    },
    /// The memory was full: this number of old messages is forgotten.
    Forgotten(usize),
}

/// The application and its interface, seen by the engine.
pub trait Host {
    /// Executes an action. The error is told to the model.
    fn run(&mut self, action: &str, values: &Values) -> Result<String, String>;
    /// Shows the card. Any doubt is a refusal.
    fn approve(&mut self, approval: &Approval) -> ApprovalReply;
    /// Asks the person, in one form. Gives the answers to each question, in the same order.
    /// `None` if they close the form.
    fn ask(&mut self, questions: &[Question]) -> Option<Vec<Vec<String>>>;
    fn event(&mut self, event: Event);
    /// Date and time of the person, as a text.
    fn now(&self) -> String;
}

#[derive(Debug, thiserror::Error)]
pub enum AssistantError {
    #[error("stopped")]
    Stopped,
    #[error("the assistant goes round in circles: {0}")]
    Stuck(String),
    #[error("the request needs too many steps")]
    TooLong,
    #[error(transparent)]
    Model(#[from] ModelError),
}

/// The models that an assistant uses. Only the first one is required.
pub struct Models {
    pub talk: Box<dyn Talk + Send>,
    pub meaning: Option<SharedMeaning>,
    pub rank: Option<Box<dyn Rank + Send>>,
}

/// The actions and the documents each need the model of meaning.
pub struct SharedMeaning {
    pub actions: Box<dyn Meaning + Send>,
    pub documents: Box<dyn Meaning + Send>,
}

/// What the person wrote, or what the assistant answered.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "who", content = "text", rename_all = "camelCase")]
pub enum Said {
    Person(String),
    Assistant(String),
}

/// All that a conversation needs to continue later.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Kept {
    /// For the person: never forgotten, without the cards of the actions.
    pub said: Vec<Said>,
    /// For the model.
    pub messages: Vec<Message>,
    /// Identifiers really read.
    pub memory: Memory,
}

const ASKER_LENGTH: usize = 60;

pub struct Assistant {
    talk: Box<dyn Talk + Send>,
    tools: Toolbox,
    transcript: Transcript,
    settings: Settings,
    /// Place of the present request in the conversation: it is never forgotten.
    request: usize,
    /// The present request with every card, for when the older messages are forgotten.
    whole: String,
    /// A model answers. Not after a change of model that failed, nor after the end.
    is_open: bool,
    said: Vec<Said>,
}

impl Assistant {
    /// Prepares the search and the rules. Each action goes once through the model of meaning.
    pub fn new(
        application: Application,
        settings: Settings,
        models: Models,
    ) -> Result<Self, ModelError> {
        let language = settings.language.unwrap_or_default();
        let mut actions = Search::by_words(action_entries(&application, language), language);
        let passages = document_entries(&application);
        let mut documents =
            (!passages.is_empty()).then(|| Search::by_words(passages.clone(), language));
        if let Some(meaning) = models.meaning {
            actions = actions.with_meaning(meaning.actions)?;
            documents = documents
                .map(|search| search.with_meaning(meaning.documents))
                .transpose()?;
        }
        if let Some(rank) = models.rank {
            actions = actions.with_rank(rank, settings.search.reread);
        }
        let documents = documents.map(|search| (search, passages));
        let tools = Toolbox::new(application, language, &settings, actions, documents);
        let mut assistant = Self {
            talk: models.talk,
            tools,
            transcript: Transcript::default(),
            settings,
            request: 0,
            whole: String::new(),
            is_open: true,
            said: Vec::new(),
        };
        assistant.transcript.rules = assistant.rules(language);
        assistant.transcript.tools = assistant.tools.cards();
        assistant.talk.prepare(&assistant.transcript)?;
        Ok(assistant)
    }

    fn rules(&self, language: Language) -> String {
        let application = self.tools.application();
        let purpose = application.purpose.get(language);
        let rules = fill(self.tools.texts().rules, &[&application.name, purpose]);
        format!("{rules}\n{}", self.settings.conversation.instructions)
            .trim_end()
            .to_string()
    }

    /// Starts a new conversation with the same models.
    pub fn clear(&mut self) -> Result<(), ModelError> {
        self.resume(Kept::default())
    }

    pub fn kept(&self) -> Kept {
        Kept {
            said: self.said.clone(),
            messages: self.transcript.messages.clone(),
            memory: self.tools.memory().clone(),
        }
    }

    /// Continues a former conversation. The actions already done then can be done again.
    pub fn resume(&mut self, kept: Kept) -> Result<(), ModelError> {
        self.tools.clear();
        // Not learned again from the messages: a refused call names identifiers that nobody read.
        self.tools.remember(kept.memory);
        self.transcript.messages = kept.messages;
        self.said = kept.said;
        self.request = 0;
        self.transcript.epoch += 1;
        self.talk.prepare(&self.transcript)
    }

    /// Changes the conversation model, and keeps the conversation. The first one closes before
    /// the second one opens: the computer never holds both.
    pub fn switch(
        &mut self,
        open: impl FnOnce() -> Result<Box<dyn Talk + Send>, ModelError>,
    ) -> Result<(), ModelError> {
        self.talk = Box::new(Closed);
        self.is_open = false;
        self.talk = open()?;
        self.transcript.epoch += 1;
        self.talk.prepare(&self.transcript)?;
        self.is_open = true;
        Ok(())
    }

    /// Ends the conversation, and gives its model back for another one, if it still has one.
    pub fn release(&mut self) -> Option<Box<dyn Talk + Send>> {
        let talk = std::mem::replace(&mut self.talk, Box::new(Closed));
        std::mem::take(&mut self.is_open).then_some(talk)
    }

    pub const fn is_open(&self) -> bool {
        self.is_open
    }

    /// Actions close to a text, as the model reads them.
    pub fn search(&mut self, request: &str) -> Result<String, ModelError> {
        self.tools.close_actions(request)
    }

    /// For the calls of another assistant only: see `outer_call`.
    #[must_use]
    pub fn for_another(mut self) -> Self {
        self.tools.serve_another();
        self
    }

    /// A call of another assistant, outside the conversation. Every change shows its card.
    pub fn outer_call(
        &mut self,
        tool: String,
        given: Values,
        asker: &str,
        host: &mut dyn Host,
    ) -> Result<String, String> {
        let texts = self.tools.texts();
        if ![outer::SEARCH, outer::READ, outer::ACT].contains(&tool.as_str()) {
            return Err(fill(texts.unknown_tool, &[&tool]));
        }
        let [label, unknown] = texts.asker;
        // It says its own name: short and on one line, it cannot look like another part of the card.
        let words: Vec<_> = asker.split_whitespace().collect();
        let mut asker: String = words.join(" ").chars().take(ASKER_LENGTH).collect();
        if asker.is_empty() {
            asker = unknown.into();
        }
        let mut host = outer::Asked {
            asker: ApprovalLine {
                label: label.into(),
                value: asker,
            },
            host: &mut Shown(host),
        };
        let values = Value::Object(given);
        match self.tools.run(&Call { tool, values }, &mut host) {
            Ok(text) => Ok(text),
            Err(Problem::Nothing(text)) => Err(text.into()),
            Err(Problem::Failed(text)) => Err(text),
        }
    }

    /// Answers a request. Whatever happens, the next request finds a valid conversation.
    pub fn ask(
        &mut self,
        request: &str,
        host: &mut dyn Host,
        stop: &Stop,
    ) -> Result<String, AssistantError> {
        self.said.push(Said::Person(request.to_string()));
        match self.answer(request, &mut Shown(host), stop) {
            Ok(text) => {
                let text = shown(&text);
                self.said.push(Said::Assistant(text.clone()));
                Ok(text)
            }
            Err(AssistantError::Stuck(problem)) => Err(AssistantError::Stuck(shown(&problem))),
            Err(AssistantError::Model(ModelError::Refused)) => {
                // Kept, this request would make the model refuse the next ones too.
                self.transcript.messages.truncate(self.request);
                self.transcript.epoch += 1;
                // Their descriptions left with it.
                self.tools.forget_cards();
                Err(ModelError::Refused.into())
            }
            Err(AssistantError::Model(ModelError::Other(problem))) => {
                Err(ModelError::Other(shown(&problem)).into())
            }
            Err(error) => Err(error),
        }
    }

    fn answer(
        &mut self,
        request: &str,
        host: &mut dyn Host,
        stop: &Stop,
    ) -> Result<String, AssistantError> {
        let online = self.talk.online();
        let turn_tokens = online.as_ref().map(|online| online.turn_tokens);
        if let Some(online) = online {
            host.event(Event::Online(online));
        }
        self.tools.begin(request);
        let message = self.message_of(request, host)?;
        self.request = self.transcript.messages.len();
        self.transcript.messages.push(Message::Person(message));
        let mut watch = Watch::default();
        let mut tokens = turn_tokens.unwrap_or(self.settings.conversation.turn_tokens);
        let mut was_silent = false;
        loop {
            let reply = self.reply(tokens, host, stop)?;
            tokens = tokens.saturating_sub(reply.tokens);
            let calls: Vec<Call> = reply.calls.iter().flatten().cloned().collect();
            let has_calls = !reply.calls.is_empty();
            self.transcript.messages.push(Message::Assistant {
                text: reply.text.clone(),
                calls: calls.clone(),
            });
            if reply.end == End::Stopped {
                self.close_calls(&calls);
                return Err(AssistantError::Stopped);
            }
            if tokens == 0 {
                self.close_calls(&calls);
                return if has_calls || reply.text.is_empty() {
                    Err(AssistantError::TooLong)
                } else {
                    Ok(reply.text)
                };
            }
            if !has_calls && reply.end == End::Finished {
                if !reply.text.is_empty() {
                    return Ok(reply.text);
                }
                if was_silent {
                    return Err(AssistantError::Stuck("no answer".into()));
                }
                was_silent = true;
                let speak = self.tools.texts().speak;
                self.transcript.messages.push(Message::Person(speak.into()));
                continue;
            }
            self.run_calls(reply, host, stop, &mut watch)?;
        }
    }

    /// The close actions go with the request: the model saves a search, so the answer comes sooner.
    fn message_of(&mut self, request: &str, host: &dyn Host) -> Result<String, ModelError> {
        let texts = self.tools.texts();
        let [actions, whole] = self.tools.new_actions(request)?;
        let now = fill(texts.now, &[&host.now()]);
        let message = |actions: &str| {
            if actions.is_empty() {
                return format!("{now}\n\n{request}");
            }
            format!("{now}\n\n{}\n{actions}\n\n{request}", texts.close_actions)
        };
        self.whole = message(&whole);
        Ok(message(&actions))
    }

    fn reply(
        &mut self,
        tokens: usize,
        host: &mut dyn Host,
        stop: &Stop,
    ) -> Result<Reply, AssistantError> {
        let limits = Limits {
            reasoning_tokens: self.settings.conversation.reasoning_tokens,
            tokens,
        };
        loop {
            if stop.is_stopped() {
                return Err(AssistantError::Stopped);
            }
            let mut on_text = |text: &str| host.event(Event::Text(text.to_string()));
            match self
                .talk
                .reply(&self.transcript, limits, stop, &mut on_text)
            {
                Err(ModelError::Full) => {
                    let forgotten = self.forget();
                    if forgotten == 0 {
                        return Err(ModelError::Full.into());
                    }
                    host.event(Event::Forgotten(forgotten));
                }
                answer => return Ok(answer?),
            }
        }
    }

    /// Frees memory: first the older half of the requests, then the long answers of this one.
    fn forget(&mut self) -> usize {
        let messages = &mut self.transcript.messages;
        let starts: Vec<usize> = messages
            .iter()
            .enumerate()
            .take(self.request + 1)
            .filter(|(_, message)| matches!(message, Message::Person(_)))
            .map(|(index, _)| index)
            .collect();
        let count = match starts.get(starts.len() / 2) {
            Some(start) if *start > 0 => {
                messages.drain(..*start);
                self.request -= *start;
                // The cards were in the forgotten messages: the present request takes them back.
                messages[self.request] = Message::Person(self.whole.clone());
                self.tools.forget_cards();
                *start
            }
            _ => messages
                .iter_mut()
                .map(shortened)
                .filter(|is_shorter| *is_shorter)
                .count(),
        };
        if count > 0 {
            self.transcript.epoch += 1;
        }
        count
    }

    fn run_calls(
        &mut self,
        reply: Reply,
        host: &mut dyn Host,
        stop: &Stop,
        watch: &mut Watch,
    ) -> Result<(), AssistantError> {
        let texts = self.tools.texts();
        let mut end = Ok(());
        let is_cut = reply.end == End::Cut;
        let mut calls = reply.calls.into_iter().peekable();
        if is_cut && calls.peek().is_none() {
            self.transcript
                .messages
                .push(Message::Person(texts.speak.into()));
            return watch.fail(texts.cut_call);
        }
        while let Some(call) = calls.next() {
            let is_last = calls.peek().is_none();
            let (name, answer) = match call {
                Err(problem) => (String::new(), Err(problem)),
                Ok(call) if end.is_err() || (is_cut && is_last) => {
                    (call.tool, Err(texts.cut_call.to_string()))
                }
                Ok(call) => {
                    let call = self.tools.understood(call);
                    end = {
                        let is_done = self.tools.is_done(&call);
                        let repeats = if is_done { MOST_CHANGES } else { MOST_REPEATS };
                        watch.start(&call, self.settings.conversation.max_calls, repeats)
                    };
                    if end.is_err() {
                        (call.tool, Err(texts.cut_call.to_string()))
                    } else {
                        host.event(Event::Started(self.tools.step_of(&call)));
                        let answer = self.tools.run(&call, host);
                        let is_done = answer.is_ok();
                        let answer = match answer {
                            Err(Problem::Failed(problem)) => Err(problem),
                            Err(Problem::Nothing(text)) => Ok(text.to_string()),
                            Ok(answer) => Ok(answer),
                        };
                        let text = answer.as_ref().unwrap_or_else(|problem| problem).clone();
                        host.event(Event::Ended {
                            is_done,
                            answer: text,
                        });
                        (call.tool, answer)
                    }
                }
            };
            if let (Err(problem), Ok(())) = (&answer, &end) {
                end = watch.fail(problem);
            }
            let text = answer.unwrap_or_else(|problem| fill(texts.failed, &[&problem]));
            self.transcript.messages.push(Message::Tool { name, text });
            if stop.is_stopped() && end.is_ok() {
                end = Err(AssistantError::Stopped);
            }
        }
        end
    }

    /// Each call keeps an answer, even when the request stops before it runs.
    fn close_calls(&mut self, calls: &[Call]) {
        let text = self.tools.texts().cut_call;
        let closed = calls.iter().map(|call| Message::Tool {
            name: call.tool.clone(),
            text: text.to_string(),
        });
        self.transcript.messages.extend(closed);
    }
}

/// Takes the place of a conversation model: while another one opens, or for a search alone.
pub struct Closed;

impl Talk for Closed {
    fn reply(
        &mut self,
        _: &Transcript,
        _: Limits,
        _: &Stop,
        _: &mut dyn FnMut(&str),
    ) -> Result<Reply, ModelError> {
        Err(ModelError::Other("no conversation model is open".into()))
    }
}

fn shortened(message: &mut Message) -> bool {
    let Message::Tool { text, .. } = message else {
        return false;
    };
    let Some((end, _)) = text.char_indices().nth(SHORT_ANSWER) else {
        return false;
    };
    if text[end..].chars().nth(1).is_none() {
        return false;
    }
    text.truncate(end);
    text.push('…');
    true
}

/// Counts the calls and the failures of one request.
#[derive(Default)]
struct Watch {
    calls: HashMap<String, usize>,
    failures: HashMap<String, usize>,
}

impl Watch {
    fn start(&mut self, call: &Call, most: usize, repeats: usize) -> Result<(), AssistantError> {
        if self.calls.values().sum::<usize>() >= most {
            return Err(AssistantError::TooLong);
        }
        let times = self
            .calls
            .entry(json!([call.tool, call.values]).to_string())
            .or_default();
        *times += 1;
        if *times >= repeats {
            return Err(AssistantError::Stuck(call.tool.clone()));
        }
        Ok(())
    }

    fn fail(&mut self, problem: &str) -> Result<(), AssistantError> {
        let times = self.failures.entry(problem.to_string()).or_default();
        *times += 1;
        if *times >= MOST_REPEATS || self.failures.values().sum::<usize>() >= MOST_FAILURES {
            return Err(AssistantError::Stuck(problem.to_string()));
        }
        Ok(())
    }
}
