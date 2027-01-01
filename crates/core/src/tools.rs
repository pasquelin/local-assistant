//! The few tools shown to the model. They give access to all the actions of the application.
use std::collections::HashSet;

use serde_json::{Value, json};

use crate::{
    application::{Action, Application, Operation},
    approval::{Approval, ApprovalLine, ApprovalReply, corrected, sorted},
    conversation::{Host, Question, Step},
    language::Language,
    memory::Memory,
    roles::{Call, ModelError, ToolCard},
    search::{Entry, Search},
    settings::{Consent, Settings},
    texts::{Texts, fill, outer_texts, texts},
    values::{self, Values, check, described, repaired},
};

const DETAILS_LENGTH: usize = 900;
const MOST_CHOICES: usize = 6;
const MOST_QUESTIONS: usize = 4;
const PASSAGES: usize = 3;
/// Types read when a name is absent from the first one.
const MOST_TYPES: usize = 5;
/// Titles of documents told to the model.
const MOST_TITLES: usize = 12;
/// Length of a passage: one or two paragraphs.
const PASSAGE_LENGTH: usize = 700;

/// What the search reads about each action.
pub fn action_entries(application: &Application, language: Language) -> Vec<Entry> {
    application
        .actions
        .iter()
        .map(|action| {
            let own = application
                .entry(language, &action.id)
                .cloned()
                .unwrap_or_default();
            let names = values::properties(&action.input).map(|(name, _)| name.as_str());
            let words: Vec<_> = own
                .words
                .iter()
                .map(String::as_str)
                .chain([action.id.as_str()])
                .chain(names)
                .collect();
            Entry {
                title: action.title.clone(),
                purpose: if own.purpose.is_empty() {
                    action.about.clone()
                } else {
                    own.purpose
                },
                words: words.join(" "),
                phrases: own.phrases,
                text: String::new(),
            }
        })
        .collect()
}

/// Passages of the documents, cut between two paragraphs.
pub fn document_entries(application: &Application) -> Vec<Entry> {
    let mut entries: Vec<Entry> = Vec::new();
    for document in &application.documents {
        let start = entries.len();
        let text = document.text.replace("\r\n", "\n");
        let pieces = text
            .split("\n\n")
            .flat_map(|text| pages_of(text.trim(), PASSAGE_LENGTH));
        for paragraph in pieces.filter(|text| !text.is_empty()) {
            match entries.get_mut(start..).and_then(<[Entry]>::last_mut) {
                Some(last) if last.text.len() + paragraph.len() <= PASSAGE_LENGTH => {
                    last.text.push('\n');
                    last.text.push_str(&paragraph);
                }
                _ => entries.push(Entry {
                    title: document.title.clone(),
                    text: paragraph,
                    ..Entry::default()
                }),
            }
        }
    }
    entries
}

/// Why a call gives nothing.
#[derive(Debug)]
pub enum Problem {
    /// Nothing is done, and it is not a failure: the person said no, or it was done before.
    Nothing(&'static str),
    Failed(String),
}

impl From<String> for Problem {
    fn from(text: String) -> Self {
        Self::Failed(text)
    }
}

pub struct Toolbox {
    application: Application,
    language: Language,
    texts: &'static Texts,
    is_outer: bool,
    shown: usize,
    page_length: usize,
    read: Consent,
    write: Consent,
    actions: Search,
    documents: Option<(Search, Vec<Entry>)>,
    pub memory: Memory,
    /// Names searched without result: proposing them again makes the person go round in circles.
    missing: HashSet<String>,
    /// Pages of the last long answer, with the call that gave it.
    pages: Option<(String, Vec<String>)>,
    /// Changes made for the present request: a small model can ask for the same one twice.
    done: HashSet<String>,
    /// Changes already made that the model was told not to repeat: if it insists, the person decides.
    told: HashSet<String>,
    /// Actions whose card is still in the memory of the model.
    cards: HashSet<String>,
}

/// The tools of the model. Their names depend on the language.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Tool {
    Find,
    Search,
    Documents,
    Read,
    Act,
    Ask,
}

impl Toolbox {
    pub fn new(
        application: Application,
        language: Language,
        settings: &Settings,
        actions: Search,
        documents: Option<(Search, Vec<Entry>)>,
    ) -> Self {
        Self {
            application,
            language,
            texts: texts(language),
            is_outer: false,
            shown: settings.search.shown,
            page_length: settings.conversation.tool_answer_length,
            read: settings.approval.read,
            write: settings.approval.write,
            actions,
            documents,
            memory: Memory::default(),
            missing: HashSet::new(),
            pages: None,
            done: HashSet::new(),
            told: HashSet::new(),
            cards: HashSet::new(),
        }
    }

    /// Forgets what the conversation taught: identifiers, names, pages.
    pub fn clear(&mut self) {
        self.memory = Memory::default();
        self.missing.clear();
        self.pages = None;
        self.cards.clear();
    }

    pub const fn memory(&self) -> &Memory {
        &self.memory
    }

    /// Takes what a former conversation taught.
    pub fn remember(&mut self, memory: Memory) {
        self.memory = memory;
    }

    /// A new request of the person: they can ask for the same change again.
    pub fn begin(&mut self, request: &str) {
        self.done.clear();
        self.told.clear();
        self.memory.learn(request);
    }

    pub fn application(&self) -> &Application {
        &self.application
    }

    pub const fn texts(&self) -> &'static Texts {
        self.texts
    }

    /// Serves another assistant, from now on.
    pub const fn serve_another(&mut self) {
        self.texts = outer_texts(self.language);
        self.is_outer = true;
    }

    pub fn cards(&self) -> Vec<ToolCard> {
        let texts = self.texts();
        let name = [self.application.name.as_str()];
        let card = |tool: &crate::texts::Named, properties: Value, required: Value| ToolCard {
            name: tool.name.into(),
            about: fill(tool.about, &name),
            input: json!({ "type": "object", "properties": properties, "required": required }),
        };
        let text =
            |value: &crate::texts::Named| json!({ "type": "string", "description": value.about });
        let mut call = json!({
            texts.action.name: text(&texts.action),
            texts.values.name: { "type": "object", "description": texts.values.about },
        });
        call[texts.page.name] = json!({ "type": "integer", "description": texts.page.about });
        let mut cards = Vec::new();
        if !self.application.records.is_empty() {
            let labels: Vec<_> = self
                .application
                .records
                .iter()
                .map(|record| record.label.get(self.language))
                .collect();
            cards.push(card(
                &texts.find,
                json!({
                    texts.find_type.name: {
                        "type": "string", "enum": labels, "description": texts.find_type.about
                    },
                    texts.find_name.name: text(&texts.find_name),
                }),
                json!([texts.find_type.name, texts.find_name.name]),
            ));
        }
        cards.push(card(
            &texts.search,
            json!({ texts.search_request.name: text(&texts.search_request) }),
            json!([texts.search_request.name]),
        ));
        if self.documents.is_some() {
            let mut own = card(
                &texts.documents,
                json!({ texts.documents_question.name: text(&texts.documents_question) }),
                json!([texts.documents_question.name]),
            );
            own.about = fill(texts.documents.about, &[&self.document_titles()]);
            cards.push(own);
        }
        cards.push(card(&texts.read, call.clone(), json!([texts.action.name])));
        cards.push(card(
            &texts.act,
            call,
            json!([texts.action.name, texts.values.name]),
        ));
        let mut question = json!({
            texts.ask_question.name: text(&texts.ask_question),
            texts.ask_choices.name: {
                "type": "array", "items": { "type": "string" }, "description": texts.ask_choices.about
            },
            texts.ask_several.name: { "type": "boolean", "description": texts.ask_several.about },
        });
        let required = json!([texts.ask_question.name]);
        question[texts.ask_more.name] = json!({
            "type": "array",
            "description": texts.ask_more.about,
            "items": { "type": "object", "properties": question, "required": required }
        });
        cards.push(card(&texts.ask, question, required));
        cards
    }

    fn document_titles(&self) -> String {
        let titles = self.application.documents.iter().take(MOST_TITLES);
        titles
            .map(|document| document.title.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// What a tool call is about, told to the person while it runs.
    pub fn step_of(&self, call: &Call) -> Step {
        let texts = self.texts();
        let id = call.values.get(texts.action.name).and_then(Value::as_str);
        let action = id.and_then(|id| self.action(id));
        let title = action
            .map(|action| {
                self.application
                    .purpose_of(self.language, action)
                    .to_string()
            })
            .or_else(|| Some(with_values(self.tool_about(&call.tool)?, &call.values)))
            .unwrap_or_else(|| call.tool.clone());
        Step {
            tool: call.tool.clone(),
            action: action.map(|action| action.id.clone()),
            is_change: self.tool(&call.tool) == Some(Tool::Act),
            title,
            values: call.values.clone(),
        }
    }

    fn tool_about(&self, tool: &str) -> Option<&'static str> {
        let texts = self.texts();
        [&texts.find, &texts.search, &texts.documents, &texts.ask]
            .into_iter()
            .find(|known| known.name == tool)
            .map(|known| known.about)
    }

    fn action(&self, id: &str) -> Option<&Action> {
        self.application
            .actions
            .iter()
            .find(|action| action.id == id)
    }

    /// A small model often calls an action by its own name: the meaning is clear. The same checks
    /// and the same approval follow.
    pub fn understood(&self, call: Call) -> Call {
        let Some(action) = self.action(&call.tool) else {
            return call;
        };
        let texts = self.texts();
        let tool = if action.operation == Operation::Write {
            &texts.act
        } else {
            &texts.read
        };
        let mut values = repaired(call.values, &Values::new());
        let own = match values.remove(texts.values.name) {
            Some(own) if values.is_empty() => own,
            Some(own) => {
                values.insert(texts.values.name.into(), own);
                Value::Object(values)
            }
            None => Value::Object(values),
        };
        Call {
            tool: tool.name.into(),
            values: json!({ texts.action.name: call.tool, texts.values.name: own }),
        }
    }

    /// Runs a call. The error is told to the model, which can then correct itself.
    pub fn run(&mut self, call: &Call, host: &mut dyn Host) -> Result<String, Problem> {
        let texts = self.texts();
        let (Some(tool), Some(mut given)) = (self.tool(&call.tool), self.given(call)) else {
            return Err(fill(texts.unknown_tool, &[&call.tool]).into());
        };
        let mut text = |name: &str| {
            given
                .remove(name)
                .as_ref()
                .map(values::plain)
                .unwrap_or_default()
        };
        match tool {
            Tool::Find => {
                let (label, name) = (text(texts.find_type.name), text(texts.find_name.name));
                self.find(&label, name.trim(), host)
            }
            Tool::Search => self.search(&text(texts.search_request.name)),
            Tool::Documents => self.passages(&text(texts.documents_question.name)),
            Tool::Ask => self.ask(&given, host),
            Tool::Read | Tool::Act => {
                let (id, own, page) = self.target(given);
                let operation = if tool == Tool::Act {
                    Operation::Write
                } else {
                    Operation::Read
                };
                let page = usize::try_from(page).unwrap_or(1);
                self.call(&id, operation, own, page, host)
            }
        }
    }

    /// Actions close to a text, as the model reads them.
    pub fn close_actions(&mut self, request: &str) -> Result<String, ModelError> {
        let found = self.found(request)?;
        let cards: Vec<_> = found
            .iter()
            .map(|action| self.shown_action(action))
            .collect();
        Ok(cards.join("\n\n"))
    }

    fn found(&mut self, request: &str) -> Result<Vec<Action>, ModelError> {
        let found = self.actions.find(request, self.shown)?;
        let actions = &self.application.actions;
        Ok(found
            .indexes
            .iter()
            .filter_map(|index| actions.get(*index).cloned())
            .collect())
    }

    /// The same for a new request, twice: a card that the model still has is only named, then in full.
    pub fn new_actions(&mut self, request: &str) -> Result<[String; 2], ModelError> {
        let found = self.found(request)?;
        let card = |action| self.shown_action(action);
        let whole: Vec<_> = found.iter().map(card).collect();
        let (new, known): (Vec<_>, Vec<_>) = found
            .iter()
            .partition(|action| !self.cards.contains(&action.id));
        let mut parts: Vec<_> = new.into_iter().map(card).collect();
        if !known.is_empty() {
            let names: Vec<_> = known.iter().map(|action| action.id.as_str()).collect();
            parts.push(format!(
                "{} {}",
                self.texts().known_actions,
                names.join(", ")
            ));
        }
        self.cards.extend(found.into_iter().map(|action| action.id));
        Ok([parts.join("\n\n"), whole.join("\n\n")])
    }

    /// The memory of the model was cut: it can have lost the cards.
    pub fn forget_cards(&mut self) {
        self.cards.clear();
    }

    fn search(&mut self, request: &str) -> Result<String, Problem> {
        let found = self
            .close_actions(request)
            .map_err(|error| error.to_string())?;
        Ok(if found.is_empty() {
            self.texts().nothing_found.into()
        } else {
            found
        })
    }

    fn shown_action(&self, action: &Action) -> String {
        let tool = match action.operation {
            Operation::Read => self.texts().read.name,
            Operation::Write => self.texts().act.name,
        };
        let purpose = self.application.purpose_of(self.language, action);
        let details: String = described(&action.input)
            .chars()
            .take(DETAILS_LENGTH)
            .collect();
        format!("{} ({tool}): {purpose}\n{details}", action.id)
            .trim_end()
            .to_string()
    }

    fn passages(&mut self, question: &str) -> Result<String, Problem> {
        let nothing = self.texts().nothing_found;
        let Some((search, entries)) = &mut self.documents else {
            return Ok(nothing.into());
        };
        let found = search
            .find(question, PASSAGES)
            .map_err(|error| error.to_string())?;
        let passages: Vec<_> = found
            .indexes
            .iter()
            .filter_map(|index| entries.get(*index))
            .map(|entry| format!("[{}]\n{}", entry.title, entry.text))
            .collect();
        Ok(if passages.is_empty() {
            nothing.into()
        } else {
            passages.join("\n\n")
        })
    }

    fn find(&mut self, label: &str, name: &str, host: &mut dyn Host) -> Result<String, Problem> {
        let texts = self.texts();
        let record = self
            .application
            .records
            .iter()
            .find(|record| record.label.get(self.language) == label)
            .ok_or_else(|| fill(texts.unknown_type, &[label]))?;
        let values = if name.is_empty() {
            json!({})
        } else {
            json!({ &record.key: name })
        };
        let id = record.action.clone();
        let key = self.key_of(&id, &values);
        let answer = self.answer_of(&id, Operation::Read, values, host)?;
        let count = count_of(&answer);
        // Tells the model what to do with the count: it is wrong when it must guess.
        let advice = match count {
            Some(count) if name.is_empty() => fill(texts.total, &[&count.to_string()]),
            Some(0) if let Some((other, answer)) = self.found_elsewhere(label, name, host) => {
                return Ok(format!(
                    "{}\n{answer}",
                    fill(texts.other_type, &[name, &other])
                ));
            }
            Some(0) => {
                self.missing.insert(name.to_lowercase());
                fill(texts.none_named, &[name])
            }
            Some(1) => texts.one_named.to_string(),
            Some(count) => fill(texts.many_named, &[&count.to_string()]),
            None => String::new(),
        };
        let shown = self.page(&key, answer, 1);
        Ok(format!("{shown}\n{advice}").trim_end().to_string())
    }

    /// A name searched under the wrong type: “Emma” is a book, not a member.
    fn found_elsewhere(
        &mut self,
        label: &str,
        name: &str,
        host: &mut dyn Host,
    ) -> Option<(String, String)> {
        let records = self.application.records.clone();
        records.iter().take(MOST_TYPES).find_map(|record| {
            let other = record.label.get(self.language);
            // A search that the person did not ask for must not open a card.
            if other == label || self.asks(self.action(&record.action)?) {
                return None;
            }
            let values = json!({ &record.key: name });
            let key = self.key_of(&record.action, &values);
            let answer = self
                .answer_of(&record.action, Operation::Read, values, host)
                .ok()?;
            let is_found = count_of(&answer).is_some_and(|count| count > 0);
            is_found.then(|| (other.to_string(), self.page(&key, answer, 1)))
        })
    }

    fn call(
        &mut self,
        id: &str,
        operation: Operation,
        values: Value,
        page: usize,
        host: &mut dyn Host,
    ) -> Result<String, Problem> {
        let key = self.key_of(id, &values);
        if page > 1 {
            if self.pages.as_ref().is_some_and(|(known, _)| *known == key) {
                return Ok(self.shown_page(page));
            }
            // Never a second change only to read the end of its answer.
            if operation == Operation::Write {
                return Err(self.texts().no_page.to_string().into());
            }
        }
        let answer = self.answer_of(id, operation, values, host)?;
        Ok(self.page(&key, answer, page))
    }

    /// The same call gives the same key, whatever the form and the order of its values.
    fn key_of(&self, id: &str, values: &Value) -> String {
        let mut values = values.clone();
        if let Some(action) = self.action(id) {
            values = Value::Object(repaired(values, &action.input));
        }
        values.sort_all_objects();
        format!("{id} {values}")
    }

    /// The present request already made this change.
    pub fn is_done(&self, call: &Call) -> bool {
        let target = self.given(call).map(|given| self.target(given));
        target.is_some_and(|(id, own, _)| self.done.contains(&self.key_of(&id, &own)))
    }

    fn tool(&self, name: &str) -> Option<Tool> {
        let texts = self.texts();
        [
            (&texts.find, Tool::Find),
            (&texts.search, Tool::Search),
            (&texts.documents, Tool::Documents),
            (&texts.read, Tool::Read),
            (&texts.act, Tool::Act),
            (&texts.ask, Tool::Ask),
        ]
        .into_iter()
        .find_map(|(own, tool)| (own.name == name).then_some(tool))
    }

    /// The values of a call, in the types of its tool. `None` for an unknown tool.
    fn given(&self, call: &Call) -> Option<Values> {
        let mut cards = self.cards().into_iter();
        let card = cards.find(|card| card.name == call.tool)?;
        let schema = card.input.as_object().cloned().unwrap_or_default();
        Some(repaired(call.values.clone(), &schema))
    }

    /// The action that a call wants, its values, and the page.
    fn target(&self, given: Values) -> (String, Value, u64) {
        let texts = self.texts();
        let mut given = given;
        let id = given.remove(texts.action.name);
        let page = given.remove(texts.page.name);
        let own = given.remove(texts.values.name);
        // A small model often forgets to group the values.
        let own = own
            .filter(|own| !own.as_object().is_some_and(Values::is_empty))
            .unwrap_or(Value::Object(given));
        (
            id.as_ref().map(values::plain).unwrap_or_default(),
            own,
            page.and_then(|page| page.as_u64()).unwrap_or(1),
        )
    }

    /// A danger always asks: no setting can remove this approval.
    fn asks(&self, action: &Action) -> bool {
        let consent = match action.operation {
            Operation::Read => self.read,
            Operation::Write => self.write,
        };
        consent == Consent::Ask || action.danger.is_some()
    }

    fn answer_of(
        &mut self,
        id: &str,
        operation: Operation,
        values: Value,
        host: &mut dyn Host,
    ) -> Result<String, Problem> {
        let texts = self.texts();
        let action = self
            .action(id)
            .cloned()
            .ok_or_else(|| fill(texts.unknown_action, &[id]))?;
        if action.operation != operation {
            let advice = if action.operation == Operation::Write {
                texts.is_write
            } else {
                texts.is_read
            };
            return Err(advice.to_string().into());
        }
        let asked = self.key_of(id, &values);
        let given = repaired(values, &action.input);
        check(&given, &action.input)
            .map_err(|problem| fill(texts.wrong_values, &[&problem, &described(&action.input)]))?;
        if let Some(invented) = self.memory.invented(&Value::Object(given.clone())) {
            return Err(fill(texts.never_read, &[&invented]).into());
        }
        let is_repeated = self.done.contains(&asked);
        // Another assistant has no request with an end: its card tells it, without a first refusal.
        if is_repeated && !self.is_outer && self.told.insert(asked.clone()) {
            return Err(Problem::Nothing(texts.already_done));
        }
        let mut next = given.clone();
        if is_repeated || self.asks(&action) {
            let (mut lines, fields) = sorted(&given, &action.input, &self.memory, texts.yes_no);
            if is_repeated {
                let [label, value] = texts.repeated.map(ToString::to_string);
                lines.insert(0, ApprovalLine { label, value });
            }
            let danger = action.danger.clone();
            let approval = Approval {
                id: action.id.clone(),
                action: self
                    .application
                    .purpose_of(self.language, &action)
                    .to_string(),
                is_repeated,
                is_final: danger.as_ref().is_some_and(|danger| danger.is_final),
                effect: danger.map(|danger| danger.effect).unwrap_or_default(),
                lines,
                fields,
            };
            next = match host.approve(&approval) {
                ApprovalReply::Refused => return Err(Problem::Nothing(texts.refused)),
                ApprovalReply::Granted(edits) => {
                    corrected(&given, &action.input, &approval.fields, edits)?
                }
            };
        }
        if operation == Operation::Write {
            // What was read before can now be false.
            self.pages = None;
            self.missing.clear();
        }
        let answer = host.run(&action.id, &next)?;
        self.memory.learn(&answer);
        if operation == Operation::Write {
            self.done.insert(asked);
            self.done
                .insert(self.key_of(id, &Value::Object(next.clone())));
        }
        if next == given {
            return Ok(answer);
        }
        let values = Value::Object(next).to_string();
        self.memory.learn(&values);
        Ok(format!("{}\n{answer}", fill(texts.corrected, &[&values])))
    }

    /// Keeps the pages of a long answer: the rest stays readable, without a second call.
    fn page(&mut self, key: &str, answer: String, page: usize) -> String {
        let pages = pages_of(&answer, self.page_length);
        if pages.len() <= 1 {
            return answer;
        }
        self.pages = Some((key.to_string(), pages));
        self.shown_page(page)
    }

    fn shown_page(&self, page: usize) -> String {
        let Some((_, pages)) = &self.pages else {
            return String::new();
        };
        let page = page.clamp(1, pages.len());
        let text = pages.get(page - 1).cloned().unwrap_or_default();
        format!(
            "{text}\n{}",
            fill(
                self.texts().cut,
                &[&page.to_string(), &pages.len().to_string()]
            )
        )
    }

    fn ask(&mut self, given: &Values, host: &mut dyn Host) -> Result<String, Problem> {
        let texts = self.texts();
        let mut questions = vec![self.question(given)?];
        let more = match given.get(texts.ask_more.name) {
            Some(Value::Array(more)) => &more[..],
            None => &[],
            Some(only) => std::slice::from_ref(only),
        };
        let is_empty = |own: &&Value| match own {
            Value::Object(own) => own.is_empty(),
            own => own.is_null() || values::plain(own).trim().is_empty(),
        };
        for own in more.iter().filter(|own| !is_empty(own)) {
            // A small model often writes only the text of the question.
            let simple = || Values::from_iter([(texts.ask_question.name.into(), own.clone())]);
            questions.push(self.question(&own.as_object().cloned().unwrap_or_else(simple))?);
        }
        if questions.len() > MOST_QUESTIONS {
            let most = MOST_QUESTIONS.to_string();
            return Err(fill(texts.too_many_questions, &[&most]).into());
        }
        let answers = host.ask(&questions).unwrap_or_default();
        if answers.iter().all(Vec::is_empty) {
            return Ok(texts.no_reply.to_string());
        }
        answers
            .iter()
            .flatten()
            .for_each(|answer| self.memory.learn(answer));
        let answers: Vec<_> = answers.iter().map(|own| own.join(", ")).collect();
        if let [only] = &answers[..] {
            return Ok(fill(texts.reply, &[only]));
        }
        let lines: Vec<_> = questions
            .iter()
            .zip(&answers)
            .map(|(asked, answer)| {
                let answer = if answer.is_empty() { "—" } else { answer };
                format!("- {} {answer}", asked.question)
            })
            .collect();
        Ok(fill(texts.reply, &[&format!("\n{}", lines.join("\n"))]))
    }

    fn question(&self, given: &Values) -> Result<Question, Problem> {
        let texts = self.texts();
        let text = |name: &str| given.get(name).map(values::plain).unwrap_or_default();
        let question = text(texts.ask_question.name).trim().to_string();
        if question.is_empty() {
            return Err(texts.empty_question.to_string().into());
        }
        let given: Vec<String> = match given.get(texts.ask_choices.name) {
            Some(Value::Array(items)) => items.iter().map(values::plain).collect(),
            Some(Value::String(text)) => text.split('|').map(ToString::to_string).collect(),
            _ => Vec::new(),
        };
        let mut choices: Vec<String> = Vec::new();
        for choice in given
            .iter()
            .map(|choice| choice.trim())
            .filter(|choice| !choice.is_empty())
        {
            if choices.iter().all(|known| known != choice) {
                choices.push(choice.to_string());
            }
        }
        // Refused, not cut: the model would believe that the person saw every choice.
        if choices.len() > MOST_CHOICES {
            return Err(fill(texts.too_many_choices, &[&MOST_CHOICES.to_string()]).into());
        }
        if let Some(absent) = choices
            .iter()
            .find(|choice| self.missing.contains(&choice.to_lowercase()))
        {
            return Err(fill(texts.absent, &[absent, &self.application.name]).into());
        }
        let is_multiple = text(texts.ask_several.name) == "true" && choices.len() > 1;
        Ok(Question {
            question,
            choices,
            is_multiple,
        })
    }
}

/// Two searches in a row must not look the same: “Finds … by name: book, Dune”.
fn with_values(about: &str, given: &Value) -> String {
    let given: Vec<_> = given
        .as_object()
        .into_iter()
        .flat_map(|values| values.values())
        .filter_map(Value::as_str)
        .filter(|text| !text.is_empty())
        .collect();
    if given.is_empty() {
        return about.to_string();
    }
    format!("{}: {}", about.trim_end_matches('.'), given.join(", "))
}

/// Number of results in a JSON answer: its length, its total, or its first list.
fn count_of(answer: &str) -> Option<usize> {
    match serde_json::from_str(answer).ok()? {
        Value::Array(items) => Some(items.len()),
        Value::Object(values) => ["total", "count"]
            .iter()
            .find_map(|name| usize::try_from(values.get(*name)?.as_u64()?).ok())
            .or_else(|| values.values().find_map(Value::as_array).map(Vec::len)),
        _ => None,
    }
}

/// Cuts between two lines when it can, never inside a letter.
fn pages_of(text: &str, length: usize) -> Vec<String> {
    let mut pages = Vec::new();
    let mut rest = text;
    while let Some((end, _)) = rest.char_indices().nth(length) {
        let cut = rest[..end]
            .rfind('\n')
            .filter(|cut| *cut > end / 2)
            .map_or(end, |cut| cut + 1);
        pages.push(rest[..cut].to_string());
        rest = &rest[cut..];
    }
    pages.push(rest.to_string());
    pages
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_the_results_of_an_answer() {
        for (answer, count) in [
            ("[1,2]", Some(2)),
            (r#"{"items":[1],"total":40}"#, Some(40)),
            (r#"{"items":[1]}"#, Some(1)),
            ("two books", None),
        ] {
            assert_eq!(count_of(answer), count, "{answer}");
        }
    }

    #[test]
    fn a_document_without_paragraphs_still_gives_short_passages() {
        let document = |text: String| crate::Document {
            title: "Rules".into(),
            text,
        };
        let documents = vec![
            document("a word ".repeat(1_000)),
            document("One.\r\n\r\nTwo.".into()),
        ];
        let entries = document_entries(&Application {
            documents,
            ..Application::default()
        });
        assert!(entries.len() > 5);
        assert!(
            entries
                .iter()
                .all(|entry| entry.text.chars().count() <= PASSAGE_LENGTH)
        );
        assert_eq!(entries[entries.len() - 1].text, "One.\nTwo.");
    }

    #[test]
    fn cuts_a_long_text_without_losing_a_letter() {
        let text = "é".repeat(25) + "\n" + &"b".repeat(12);
        let pages = pages_of(&text, 10);
        assert_eq!(pages.concat(), text);
        assert!(pages.iter().all(|page| page.chars().count() <= 10));
        assert_eq!(pages_of("short", 10), ["short"]);
    }
}
