//! Gives a Rust application a private AI assistant, in its own program.
//!
//! The application declares its actions, executes them and shows the approval cards.
//! See the [protocol](https://github.com/pasquelin/local-assistant/blob/main/docs/en/protocol.md).
mod link;
mod types;

use std::{
    env,
    io::{self, Write},
    panic::{self, AssertUnwindSafe},
    process::Stdio,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use serde::Deserialize;
use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::{Child, ChildStderr, ChildStdout, Command},
    sync::{Mutex as AsyncMutex, watch},
    time::timeout,
};

use link::{Link, lock};
pub use types::*;

const OUTER: &str = "outer";
const APPROVAL: &str = "local-assistant/approval";
const QUESTIONS: &str = "local-assistant/questions";
/// Time given to the program to free its memory before it is killed.
const CLOSE_TIME: Duration = Duration::from_secs(3);
/// Time given to read its last words.
const LAST_TIME: Duration = Duration::from_secs(1);

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the program does not start: {0}")]
    Start(#[from] io::Error),
    /// The models chosen in the settings are not on this computer: ask the person, then download.
    #[error("missing models: {}", .0.iter().map(|model| model.id.as_str()).collect::<Vec<_>>().join(", "))]
    MissingModels(Vec<Model>),
    /// The person did not agree to use the online model: show them the text, then call `accept_online`.
    #[error("the online model is not accepted: {}", .0.address)]
    OnlineNotAccepted(OnlineWarning),
    #[error("call open() first")]
    NotOpened,
    #[error("a request is already in progress")]
    Busy,
    #[error("the assistant is closed, or its program stopped")]
    Closed,
    /// The reason given by the program.
    #[error("{0}")]
    Program(String),
}

impl Error {
    fn from_program(error: &Value) -> Self {
        let data = &error["data"];
        if let Ok(models) = Vec::deserialize(&data["missingModels"]) {
            return Self::MissingModels(models);
        }
        if let Ok(warning) = OnlineWarning::deserialize(&data["onlineModel"]) {
            return Self::OnlineNotAccepted(warning);
        }
        let reason = data.as_str().or_else(|| error["message"].as_str());
        Self::Program(reason.unwrap_or("unknown error").to_owned())
    }
}

/// The application, seen by the assistant.
///
/// When the person stops the request, the future of the card or of the question is dropped:
/// close its window there. A card that panics is a no.
pub trait Host: Send + Sync + 'static {
    /// Executes an action with the rights of the person. An error is told to the assistant.
    fn run(
        &self,
        action: String,
        values: Values,
    ) -> impl Future<Output = Result<Value, String>> + Send;

    /// Shows the card. `None` refuses; the corrected values accept.
    fn approve(&self, approval: Approval) -> impl Future<Output = Option<Values>> + Send;

    /// Asks the person, in one form. Gives the answers to each question, in the same order.
    /// `None` if they close it.
    fn ask(
        &self,
        questions: Vec<Question>,
    ) -> impl Future<Output = Option<Vec<Vec<String>>>> + Send;

    /// Receives the reason when a card or a question fails. The answer is then no.
    fn error(&self, _reason: String) {}

    /// Must be fast: the next messages wait.
    fn event(&self, _event: Event) {}

    /// The progress of a download. Must be fast.
    fn progress(&self, _progress: Progress) {}
}

struct Shared<H> {
    host: H,
    link: Link,
    /// True when the person stopped the request. Each request has its own.
    stopped: Mutex<watch::Sender<bool>>,
    /// The card that another assistant asks for: a stop of the request does not close it.
    outer: Mutex<watch::Sender<bool>>,
    session: Mutex<Option<String>>,
    /// True until the program has really finished the request, even if nobody waits for it.
    is_busy: AtomicBool,
}

impl<H> Shared<H> {
    fn close_outer_card(&self) {
        lock(&self.outer).send_replace(true);
    }

    /// Closes the card of the request in progress.
    fn close_card(&self) {
        lock(&self.stopped).send_replace(true);
    }
}

impl<H: Host> Shared<H> {
    fn failed(&self, reason: String) {
        // A panic here must not end the reading.
        let _ = panic::catch_unwind(AssertUnwindSafe(|| self.host.error(reason)));
    }
}

/// The assistant of one application, in its own program.
pub struct LocalAssistant<H: Host> {
    shared: Arc<Shared<H>>,
    options: Options,
    child: Arc<AsyncMutex<Child>>,
}

/// Stops the request when nobody waits for its answer any more.
struct Asking<'a, H: Host>(Option<&'a LocalAssistant<H>>);

impl<H: Host> Drop for Asking<'_, H> {
    fn drop(&mut self) {
        if let Some(assistant) = self.0 {
            assistant.stop();
        }
    }
}

impl<H: Host> LocalAssistant<H> {
    /// Starts the program. The models open later, with `open`.
    pub async fn start(options: Options, host: H) -> Result<Self, Error> {
        let mut command = Command::new(&options.program);
        if let Some(settings) = &options.settings {
            command.args(["--settings", &settings.to_string()]);
        }
        let mut child = command
            .arg("acp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()?;
        let (Some(input), Some(output), Some(errors)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            return Err(Error::Closed);
        };
        let reason = Arc::new(Mutex::new(Some(String::new())));
        let repeated = tokio::spawn(repeat(errors, reason.clone()));
        let shared = Arc::new(Shared {
            host,
            link: Link::new(input),
            stopped: Mutex::new(watch::Sender::new(false)),
            outer: Mutex::new(watch::Sender::new(false)),
            session: Mutex::default(),
            is_busy: AtomicBool::new(false),
        });
        tokio::spawn(read(shared.clone(), output));
        let assistant = Self {
            shared,
            options,
            child: Arc::new(AsyncMutex::new(child)),
        };
        let hello = json!({
            "protocolVersion": 1,
            "clientCapabilities": { "elicitation": { "form": {} } },
        });
        let link = &assistant.shared.link;
        if let Err(error) = link.request::<Value>("initialize", hello).await {
            assistant.close().await;
            // A program that it started can keep this output open.
            let _ = timeout(LAST_TIME, repeated).await;
            let reason = lock(&reason).take().unwrap_or_default();
            return Err(match reason.trim() {
                "" => error,
                reason => Error::Program(reason.to_owned()),
            });
        }
        lock(&reason).take();
        Ok(assistant)
    }

    /// Opens the models, and starts an empty conversation. Fails with `MissingModels` if one is absent,
    /// and with `OnlineNotAccepted` if the person must agree first.
    /// Gives the MCP servers that do not answer: the others work.
    pub async fn open(&self) -> Result<Vec<String>, Error> {
        self.start_conversation(None).await
    }

    /// Continues a kept conversation, as `open`. All that was said arrives first in `Host::event`,
    /// with `Event::Person` and `Event::Text`.
    pub async fn resume(&self, conversation: &str) -> Result<Vec<String>, Error> {
        self.start_conversation(Some(conversation.to_owned())).await
    }

    /// The kept conversations of this application, the most recent first.
    pub async fn conversations(&self) -> Result<Vec<Conversation>, Error> {
        let params = json!({ "_meta": { "local-assistant/name": self.options.application.name } });
        let answer: Value = self.shared.link.request("session/list", params).await?;
        let text = |own: &Value, name: &str| own[name].as_str().unwrap_or_default().to_owned();
        let all = answer["sessions"].as_array().into_iter().flatten();
        Ok(all
            .map(|own| Conversation {
                id: text(own, "sessionId"),
                title: text(own, "title"),
                changed: text(own, "updatedAt"),
            })
            .collect())
    }

    /// Deletes the file. The conversation closes if it is open.
    pub async fn delete_conversation(&self, id: &str) -> Result<(), Error> {
        let is_open = lock(&self.shared.session).as_deref() == Some(id);
        if is_open {
            self.stop();
            *lock(&self.shared.session) = None;
        }
        // Sent now: a card that closes here does not stop it.
        let params = json!({ "sessionId": id });
        let done = self.shared.link.request::<Value>("session/delete", params);
        done.await.map(drop)
    }

    async fn start_conversation(&self, former: Option<String>) -> Result<Vec<String>, Error> {
        let servers: Vec<_> = self.options.mcp_servers.iter().map(server_of).collect();
        let mut params = json!({
            "cwd": env::current_dir().unwrap_or_else(|_| env::temp_dir()),
            "mcpServers": servers,
            "_meta": { "local-assistant/application": self.options.application },
        });
        // Its card must not stay. Told to the program too: if it refuses this opening, the
        // request would continue.
        self.stop();
        let shared = self.shared.clone();
        // In its own task: `open` can be called from the card that it closes.
        let opening = tokio::spawn(async move {
            let method = match &former {
                Some(id) => {
                    params["sessionId"] = id.as_str().into();
                    "session/load"
                }
                None => "session/new",
            };
            let answer: Value = shared.link.request(method, params).await?;
            let id = former.or_else(|| answer["sessionId"].as_str().map(str::to_owned));
            *lock(&shared.session) = Some(id.ok_or(Error::NotOpened)?);
            let problems = &answer["_meta"]["local-assistant/problems"];
            Ok(Vec::deserialize(problems).unwrap_or_default())
        });
        opening.await.unwrap_or(Err(Error::Closed))
    }

    /// Answers a request. The text arrives piece by piece in `Host::event`.
    /// To drop this future also stops the request.
    pub async fn ask(&self, request: &str) -> Result<Outcome, Error> {
        let session = self.opened()?;
        if self.shared.is_busy.swap(true, Ordering::AcqRel) {
            return Err(Error::Busy);
        }
        let prompt = [json!({ "type": "text", "text": request })];
        let params = json!({ "sessionId": session, "prompt": prompt });
        let shared = self.shared.clone();
        let free = move || shared.is_busy.store(false, Ordering::Release);
        let link = &self.shared.link;
        let answer = {
            // Kept while it is sent: a stop from another thread cannot arrive between the two.
            let mut stopped = lock(&self.shared.stopped);
            *stopped = watch::Sender::new(false);
            link.request_then::<Value>("session/prompt", params, Box::new(free))
        };
        let mut asking = Asking(Some(self));
        let answer = answer.await;
        asking.0 = None;
        let answer = answer?;
        Ok(match answer["stopReason"].as_str() {
            Some("cancelled") => Outcome::Stopped,
            Some("end_turn") => Outcome::Done,
            _ => Outcome::TooLong,
        })
    }

    /// Stops the request in progress, and closes its card.
    pub fn stop(&self) {
        let stopped = lock(&self.shared.stopped);
        stopped.send_replace(true);
        if let Ok(session) = self.opened() {
            let params = json!({ "sessionId": session });
            self.shared.link.notify("session/cancel", params);
        }
    }

    /// Changes the conversation model, and keeps the conversation.
    pub async fn use_model(&self, id: &str) -> Result<(), Error> {
        let params = json!({ "sessionId": self.opened()?, "configId": "model", "value": id });
        self.shared
            .link
            .request::<Value>("session/set_config_option", params)
            .await
            .map(drop)
    }

    pub async fn models(&self) -> Result<Vec<Model>, Error> {
        self.command("list", json!({})).await
    }

    /// Downloads a model, or the rest of it. `Host::progress` receives the bytes.
    pub async fn download_model(&self, id: &str) -> Result<Vec<Model>, Error> {
        self.command("download", json!({ "id": id })).await
    }

    pub fn stop_download(&self, id: &str) {
        let params = json!({ "id": id });
        self.shared
            .link
            .notify("_local-assistant/models/stop", params);
    }

    pub async fn remove_model(&self, id: &str) -> Result<Vec<Model>, Error> {
        self.command("remove", json!({ "id": id })).await
    }

    /// The person agreed to send the conversation to this address, the one of `OnlineNotAccepted`.
    /// The key goes to the protected storage of the system. Without a key, the present one stays.
    pub async fn accept_online(&self, address: &str, key: Option<&str>) -> Result<(), Error> {
        let params = json!({ "address": address, "key": key });
        self.online("accept", params).await
    }

    /// Nothing leaves the computer any more. Open again if the conversation used the online model.
    pub async fn refuse_online(&self) -> Result<(), Error> {
        self.online("refuse", json!({})).await
    }

    /// Stops the program: the memory is free, and a conversation that is not kept is erased.
    pub async fn close(&self) {
        // First the link: a card closed by the end sends nothing.
        self.shared.link.cut();
        self.shared.close_card();
        self.shared.close_outer_card();
        let child = self.child.clone();
        // In its own task: `close` can be called from the card that it closes.
        let ending = tokio::spawn(async move {
            let mut child = child.lock().await;
            if timeout(CLOSE_TIME, child.wait()).await.is_err() {
                // An error here means that the program already stopped.
                let _ = child.kill().await;
            }
        });
        let _ = ending.await;
    }

    async fn online(&self, command: &str, mut params: Value) -> Result<(), Error> {
        params["application"] = self.options.application.name.as_str().into();
        let method = format!("_local-assistant/online/{command}");
        self.shared.link.request::<Value>(&method, params).await?;
        Ok(())
    }

    async fn command(&self, command: &str, params: Value) -> Result<Vec<Model>, Error> {
        #[derive(Deserialize)]
        struct Models {
            models: Vec<Model>,
        }
        let method = format!("_local-assistant/models/{command}");
        let answer: Models = self.shared.link.request(&method, params).await?;
        Ok(answer.models)
    }

    fn opened(&self) -> Result<String, Error> {
        lock(&self.shared.session).clone().ok_or(Error::NotOpened)
    }
}

impl<H: Host> Drop for LocalAssistant<H> {
    fn drop(&mut self) {
        // First the link: a card closed by the end sends nothing.
        self.shared.link.cut();
        self.shared.close_card();
        self.shared.close_outer_card();
    }
}

fn server_of(server: &McpServer) -> Value {
    let pairs = |values: &std::collections::BTreeMap<String, String>| -> Vec<Value> {
        values
            .iter()
            .map(|(name, value)| json!({ "name": name, "value": value }))
            .collect()
    };
    match server {
        McpServer::Command {
            name,
            command,
            args,
            env,
        } => json!({ "name": name, "command": command, "args": args, "env": pairs(env) }),
        McpServer::Http { name, url, headers } => {
            json!({ "type": "http", "name": name, "url": url, "headers": pairs(headers) })
        }
    }
}

/// Repeats the errors of the program on the error output of the application.
/// Keeps in `reason` the text written before the start: it tells why the program refuses to start.
async fn repeat(errors: ChildStderr, reason: Arc<Mutex<Option<String>>>) {
    let mut errors = BufReader::new(errors);
    let mut line = Vec::new();
    while errors
        .read_until(b'\n', &mut line)
        .await
        .is_ok_and(|length| length > 0)
    {
        let text = String::from_utf8_lossy(&line);
        if let Some(reason) = lock(&reason).as_mut() {
            reason.push_str(&text);
        }
        // Without a console nobody reads it, but the program must be able to write.
        let _ = io::stderr().write_all(text.as_bytes());
        line.clear();
    }
}

/// Reads the messages of the program, in their order, until it stops.
async fn read<H: Host>(shared: Arc<Shared<H>>, output: ChildStdout) {
    let mut lines = BufReader::new(output).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let Ok(mut message) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let params = take(&mut message, "params");
        let id = message.get("id").cloned();
        match (message.get("method").and_then(Value::as_str), id) {
            (Some("_local-assistant/run"), Some(id)) => {
                tokio::spawn(run(shared.clone(), id, params));
            }
            (Some("elicitation/create"), Some(id)) => {
                let stopped = if params["sessionId"] == OUTER {
                    let (own, stopped) = watch::channel(false);
                    *lock(&shared.outer) = own;
                    stopped
                } else {
                    lock(&shared.stopped).subscribe()
                };
                tokio::spawn(show(shared.clone(), id, params, stopped));
            }
            (Some(_), Some(id)) => shared.link.refuse(id, -32601, "Method not found"),
            (Some("_local-assistant/card-closed"), None) => shared.close_outer_card(),
            (Some(method), None) => {
                // A panic of the interface must not end the reading.
                let told = AssertUnwindSafe(|| tell(&shared.host, method, params));
                if panic::catch_unwind(told).is_err() {
                    shared.failed("the display of an event panicked".into());
                }
            }
            (None, _) => shared.link.receive(&mut message),
        }
    }
    shared.link.cut();
    shared.close_card();
    shared.close_outer_card();
}

async fn run<H: Host>(shared: Arc<Shared<H>>, id: Value, mut params: Value) {
    let action = params["action"].as_str().unwrap_or_default().to_owned();
    let values = serde_json::from_value(take(&mut params, "values")).unwrap_or_default();
    let own = shared.clone();
    // In its own task: an action that panics is an error told to the assistant.
    let answer = tokio::spawn(async move { own.host.run(action, values).await }).await;
    let (text, is_error) = match answer {
        Ok(Ok(Value::String(text))) => (text, false),
        Ok(Ok(value)) => (value.to_string(), false),
        Ok(Err(reason)) => (reason, true),
        Err(_) => ("the action stopped with an error".into(), true),
    };
    let answer = json!({ "text": text, "isError": is_error });
    shared.link.answer(id, answer);
}

async fn show<H: Host>(
    shared: Arc<Shared<H>>,
    id: Value,
    mut params: Value,
    mut stopped: watch::Receiver<bool>,
) {
    let own = shared.clone();
    let meta = take(&mut params, "_meta");
    let mut card = tokio::spawn(async move { content(&own.host, meta).await });
    let content = tokio::select! {
        // The stop first: a card answered at the same time is not a yes.
        biased;
        _ = stopped.wait_for(|is_stopped| *is_stopped) => {
            card.abort();
            None
        }
        content = &mut card => {
            let content = content.map_err(|error| error.to_string());
            content.flatten().unwrap_or_else(|reason| {
                shared.failed(reason);
                None
            })
        }
    };
    let answer = match content {
        Some(content) => json!({ "action": "accept", "content": content }),
        None => json!({ "action": "decline" }),
    };
    shared.link.answer(id, answer);
}

async fn content<H: Host>(host: &H, mut meta: Value) -> Result<Option<Values>, String> {
    if let Some(approval) = meta.get_mut(APPROVAL) {
        let approval = Approval::deserialize(approval.take()).map_err(|error| error.to_string())?;
        let names: Vec<_> = approval.fields.iter().map(|own| own.name.clone()).collect();
        let Some(mut values) = host.approve(approval).await else {
            return Ok(None);
        };
        // A form carries only simple values: a card never lets correct the others.
        values.retain(|name, value| {
            value.is_string() || value.is_number() || value.is_boolean() || names.contains(name)
        });
        // Without this, the action would run with the value that the person removed.
        if let Some((name, _)) = values
            .iter()
            .find(|(_, own)| own.is_null() || own.is_array() || own.is_object())
        {
            return Err(format!("the field {name} has no simple value"));
        }
        return Ok(Some(values));
    }
    let questions = Vec::<Question>::deserialize(take(&mut meta, QUESTIONS))
        .map_err(|error| error.to_string())?;
    let kinds: Vec<_> = questions.iter().map(|own| own.is_multiple).collect();
    let Some(answers) = host.ask(questions).await else {
        return Ok(None);
    };
    let mut answers = answers.into_iter();
    let named = kinds.into_iter().enumerate().map(|(index, is_multiple)| {
        let own = answers.next().unwrap_or_default();
        let name = match index {
            0 => "answer".to_owned(),
            _ => format!("answer-{}", index + 1),
        };
        let value = if is_multiple {
            json!(own)
        } else {
            json!(own.into_iter().next().unwrap_or_default())
        };
        (name, value)
    });
    Ok(Some(named.collect()))
}

/// Takes a value out of a message. `null` if the message does not have it.
fn take(message: &mut Value, name: &str) -> Value {
    message.get_mut(name).map(Value::take).unwrap_or_default()
}

fn tell<H: Host>(host: &H, method: &str, mut params: Value) {
    match method {
        "session/update" => {
            if let Some(event) = event_of(take(&mut params, "update")) {
                host.event(event);
            }
        }
        "_local-assistant/forgotten" => {
            let count = params["count"].as_u64().unwrap_or_default();
            host.event(Event::Forgotten { count });
        }
        "_local-assistant/not-kept" => {
            let reason = params["reason"].as_str().unwrap_or_default().to_owned();
            host.event(Event::NotKept { reason });
        }
        "_local-assistant/online" => {
            let text = |name: &str| params[name].as_str().unwrap_or_default().to_owned();
            host.event(Event::Online {
                address: text("address"),
                model: text("model"),
            });
        }
        "_local-assistant/models/progress" => {
            if let Ok(progress) = Progress::deserialize(params) {
                host.progress(progress);
            }
        }
        _ => {}
    }
}

fn event_of(mut update: Value) -> Option<Event> {
    let mut text = |name: &str| match take(&mut update, name) {
        Value::String(text) => text,
        _ => String::new(),
    };
    match text("sessionUpdate").as_str() {
        "agent_message_chunk" => {
            let text = update["content"]["text"].as_str()?.to_owned();
            Some(Event::Text { text })
        }
        "user_message_chunk" => {
            let text = update["content"]["text"].as_str()?.to_owned();
            Some(Event::Person { text })
        }
        "tool_call" => Some(Event::Started {
            id: text("toolCallId"),
            title: text("title"),
            is_change: text("kind") == "edit",
            action: update["rawInput"]["action"].as_str().map(str::to_owned),
            values: take(&mut take(&mut update, "rawInput"), "values"),
        }),
        "tool_call_update" => Some(Event::Ended {
            id: text("toolCallId"),
            is_done: text("status") == "completed",
        }),
        _ => None,
    }
}
