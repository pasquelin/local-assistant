//! Plays each case of `sdk/conformity`. Build the program that plays them first: `cargo build -p local-assistant-replay`.
#![allow(clippy::unwrap_used, clippy::panic, reason = "helpers of tests")]

use std::{
    collections::VecDeque,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock, Weak},
    time::Duration,
};

use local_assistant_sdk::{
    Application, Approval, Error, Event, Host, LocalAssistant, McpServer, OnlineWarning, Options,
    Progress, Question, Values,
};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Call {
    call: String,
    #[serde(default)]
    with: String,
    #[serde(default)]
    gives: Value,
    fails: Option<String>,
    missing: Option<Vec<String>>,
    online: Option<OnlineWarning>,
    key: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Run {
    action: String,
    values: Values,
    #[serde(default)]
    gives: Value,
    fails: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Reply {
    card: Option<Approval>,
    questions: Option<Vec<Question>>,
    #[serde(default)]
    during: Vec<Call>,
    #[serde(default)]
    gives: Value,
    fails: Option<String>,
    /// Nobody answers: the SDK must close the card.
    #[serde(default)]
    waits: bool,
    /// The SDK must report an error.
    #[serde(default)]
    is_wrong: bool,
}

#[derive(Deserialize)]
struct Start {
    fails: String,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Case {
    #[serde(rename = "about")]
    _about: String,
    #[serde(rename = "exchange")]
    _exchange: Value,
    application: Application,
    servers: Vec<McpServer>,
    start: Option<Start>,
    calls: Vec<Call>,
    run: VecDeque<Run>,
    approve: VecDeque<Reply>,
    ask: VecDeque<Reply>,
    events: Vec<Event>,
    progress: Vec<Progress>,
}

#[derive(Default)]
struct Script {
    case: Mutex<Case>,
    events: Mutex<Vec<Event>>,
    progress: Mutex<Vec<Progress>>,
    errors: Mutex<Vec<String>>,
    /// What went wrong inside a card: its panic is only a no for the assistant.
    problems: Mutex<Vec<String>>,
    assistant: OnceLock<Weak<LocalAssistant<Player>>>,
}

#[derive(Clone, Default)]
struct Player(Arc<Script>);

impl Player {
    fn check(&self, is_right: bool, problem: impl FnOnce() -> String) {
        if !is_right {
            self.0.problems.lock().unwrap().push(problem());
        }
    }

    async fn reply(&self, reply: Reply) -> Value {
        for call in &reply.during {
            let assistant = self.0.assistant.get().unwrap().upgrade().unwrap();
            Box::pin(self.call(&assistant, call)).await;
        }
        if reply.waits {
            tokio::time::sleep(Duration::from_secs(5)).await;
            self.check(false, || "the card stays open".into());
        }
        if let Some(reason) = reply.fails {
            panic!("expected by the case: {reason}");
        }
        reply.gives
    }

    async fn call(&self, assistant: &LocalAssistant<Self>, call: &Call) {
        let given = match call.call.as_str() {
            "open" => assistant.open().await.map(|own| json!(own)),
            "resume" => assistant.resume(&call.with).await.map(|own| json!(own)),
            "conversations" => assistant.conversations().await.map(|own| json!(own)),
            "deleteConversation" => assistant
                .delete_conversation(&call.with)
                .await
                .map(|()| Value::Null),
            "ask" => assistant.ask(&call.with).await.map(|own| json!(own)),
            "useModel" => assistant.use_model(&call.with).await.map(|()| Value::Null),
            "models" => assistant.models().await.map(|own| json!(own)),
            "downloadModel" => assistant
                .download_model(&call.with)
                .await
                .map(|own| json!(own)),
            "removeModel" => assistant
                .remove_model(&call.with)
                .await
                .map(|own| json!(own)),
            "acceptOnline" => assistant
                .accept_online(&call.with, call.key.as_deref())
                .await
                .map(|()| Value::Null),
            "refuseOnline" => assistant.refuse_online().await.map(|()| Value::Null),
            "close" => {
                assistant.close().await;
                Ok(Value::Null)
            }
            "stop" => {
                assistant.stop();
                Ok(Value::Null)
            }
            "stopDownload" => {
                assistant.stop_download(&call.with);
                Ok(Value::Null)
            }
            other => panic!("unknown call {other}"),
        };
        let is_right = match (&given, &call.fails, &call.missing) {
            (Err(Error::MissingModels(models)), None, Some(missing)) => {
                models.iter().map(|own| &own.id).eq(missing)
            }
            (Err(Error::OnlineNotAccepted(own)), None, None) => call.online.as_ref() == Some(own),
            (Err(error), Some(reason), None) => error.to_string().contains(reason),
            (Ok(given), None, None) => call.online.is_none() && *given == call.gives,
            _ => false,
        };
        self.check(is_right, || {
            format!("{} {}: {given:?}", call.call, call.with)
        });
    }
}

impl Host for Player {
    async fn run(&self, action: String, values: Values) -> Result<Value, String> {
        let own = self.0.case.lock().unwrap().run.pop_front().unwrap();
        self.check((&own.action, &own.values) == (&action, &values), || {
            format!("run {action} {values:?}")
        });
        own.fails.map_or(Ok(own.gives), Err)
    }

    async fn approve(&self, approval: Approval) -> Option<Values> {
        let own = self.0.case.lock().unwrap().approve.pop_front().unwrap();
        self.check(own.card.as_ref() == Some(&approval), || {
            format!("{approval:?}")
        });
        serde_json::from_value(self.reply(own).await).unwrap()
    }

    async fn ask(&self, questions: Vec<Question>) -> Option<Vec<Vec<String>>> {
        let own = self.0.case.lock().unwrap().ask.pop_front().unwrap();
        self.check(own.questions.as_ref() == Some(&questions), || {
            format!("{questions:?}")
        });
        serde_json::from_value(self.reply(own).await).unwrap()
    }

    fn error(&self, reason: String) {
        self.0.errors.lock().unwrap().push(reason);
    }

    fn event(&self, event: Event) {
        self.0.events.lock().unwrap().push(event);
    }

    fn progress(&self, progress: Progress) {
        self.0.progress.lock().unwrap().push(progress);
    }
}

fn program(name: &str) -> PathBuf {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/debug");
    folder.join(format!("{name}{}", std::env::consts::EXE_SUFFIX))
}

async fn play(path: &Path, report: &Path) -> Vec<String> {
    let mut case: Case = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    let options = Options {
        program: program("local-assistant-replay"),
        application: std::mem::take(&mut case.application),
        settings: Some(json!({ "replay": path, "report": report })),
        mcp_servers: std::mem::take(&mut case.servers),
    };
    let calls = std::mem::take(&mut case.calls);
    let start = case.start.take();
    let cards = case.approve.iter().chain(&case.ask);
    let failed = cards
        .filter(|own| own.fails.is_some() || own.is_wrong)
        .count();
    let player = Player::default();
    *player.0.case.lock().unwrap() = case;
    match LocalAssistant::start(options, player.clone()).await {
        Ok(assistant) => {
            let assistant = Arc::new(assistant);
            let _ = player.0.assistant.set(Arc::downgrade(&assistant));
            for call in &calls {
                player.call(&assistant, call).await;
            }
            assistant.close().await;
            player.check(start.is_none(), || "the program started".into());
        }
        Err(error) => {
            let is_right = start.is_some_and(|own| error.to_string().contains(&own.fails));
            player.check(is_right, || error.to_string());
        }
    }
    let script = &player.0;
    let case = script.case.lock().unwrap();
    let left = case.run.len() + case.approve.len() + case.ask.len();
    player.check(left == 0, || format!("{left} messages did not arrive"));
    let events = script.events.lock().unwrap();
    player.check(case.events.is_empty() || *events == case.events, || {
        format!("{events:?}")
    });
    let progress = script.progress.lock().unwrap();
    player.check(*progress == case.progress, || format!("{progress:?}"));
    let errors = script.errors.lock().unwrap();
    player.check(errors.len() == failed, || format!("{errors:?}"));
    let report = fs::read_to_string(report).unwrap_or_else(|error| error.to_string());
    player.check(report == "ok", || report.clone());
    let problems = std::mem::take(&mut *script.problems.lock().unwrap());
    problems
        .into_iter()
        .map(|problem| format!("{}: {problem}", path.display()))
        .collect()
}

#[tokio::test]
async fn every_recorded_exchange() {
    let reports = tempfile::tempdir().unwrap();
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../conformity");
    let mut cases = tokio::task::JoinSet::new();
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|own| own == "json") {
            let report = reports.path().join(path.file_stem().unwrap());
            cases.spawn(async move {
                let played = tokio::time::timeout(Duration::from_secs(20), play(&path, &report));
                let late = |_| vec![format!("{}: no end", path.display())];
                played.await.unwrap_or_else(late)
            });
        }
    }
    let all = cases.join_all().await;
    assert!(all.len() >= 16, "{} cases", all.len());
    let problems = all.concat();
    assert!(problems.is_empty(), "\n{}", problems.join("\n"));
}

#[tokio::test]
async fn tells_that_the_program_does_not_exist() {
    let options = Options {
        program: "/absent/local-assistant".into(),
        ..Options::default()
    };
    let started = LocalAssistant::start(options, Player::default()).await;
    assert!(matches!(started.err(), Some(Error::Start(_))));
}

#[test]
fn refuses_a_danger_with_a_wrong_name() {
    let text = r#"{"name":"L","actions":[{"id":"a","title":"A","operation":"write","dangr":{"effect":"x"}}]}"#;
    assert!(serde_json::from_str::<Application>(text).is_err());
}

struct Broken;

impl Host for Broken {
    async fn run(&self, _action: String, _values: Values) -> Result<Value, String> {
        panic!("expected by the test")
    }

    async fn approve(&self, _approval: Approval) -> Option<Values> {
        None
    }

    async fn ask(&self, _questions: Vec<Question>) -> Option<Vec<Vec<String>>> {
        None
    }

    fn event(&self, _event: Event) {
        panic!("expected by the test")
    }
}

#[tokio::test]
async fn a_panic_of_the_interface_does_not_block_the_request() {
    let update = json!({ "sessionUpdate": "agent_message_chunk", "content": { "text": "One" } });
    let (assistant, _folder) = opened(json!([
        { "get": [{ "id": "$c", "method": "session/prompt" }] },
        { "send": { "method": "session/update", "params": { "update": update } } },
        { "send": { "id": "r", "method": "_local-assistant/run", "params": { "action": "a", "values": {} } } },
        { "get": [{ "id": "r", "result": { "isError": true } }] },
        { "send": { "id": "$c", "result": { "stopReason": "end_turn" } } }
    ]))
    .await;
    let asked = tokio::time::timeout(Duration::from_secs(5), assistant.ask("Hello"));
    assert!(asked.await.unwrap().is_ok());
    assistant.close().await;
}

/// An assistant that is open, then plays these steps.
async fn opened(steps: Value) -> (LocalAssistant<Broken>, tempfile::TempDir) {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("case.json");
    let mut exchange = json!([
        { "get": [{ "id": "$a", "method": "initialize" }] },
        { "send": { "id": "$a", "result": {} } },
        { "get": [{ "id": "$b", "method": "session/new" }] },
        { "send": { "id": "$b", "result": { "sessionId": "s" } } }
    ]);
    let own = exchange.as_array_mut().unwrap();
    own.extend(steps.as_array().unwrap().iter().cloned());
    fs::write(&path, json!({ "exchange": exchange }).to_string()).unwrap();
    let options = Options {
        program: program("local-assistant-replay"),
        settings: Some(json!({ "replay": path, "report": folder.path().join("report") })),
        ..Options::default()
    };
    let assistant = LocalAssistant::start(options, Broken).await.unwrap();
    assistant.open().await.unwrap();
    (assistant, folder)
}

/// Runs a future only once, then drops it.
async fn once<T>(work: impl Future<Output = T>) {
    tokio::select! {
        biased;
        _ = work => panic!("it cannot be finished"),
        () = std::future::ready(()) => {}
    }
}

#[tokio::test]
async fn a_dropped_request_is_stopped_and_stays_busy_until_its_end() {
    let (assistant, _folder) = opened(json!([
        { "get": [{ "id": "$c", "method": "session/prompt" }] },
        { "get": [{ "method": "session/cancel" }] },
        { "send": { "id": "$c", "result": { "stopReason": "cancelled" } } },
        { "get": [{ "id": "$m", "method": "_local-assistant/models/list" }] },
        { "send": { "id": "$m", "result": { "models": [] } } },
        { "get": [{ "id": "$d", "method": "session/prompt" }] },
        { "send": { "id": "$d", "result": { "stopReason": "end_turn" } } }
    ]))
    .await;
    once(assistant.ask("Hello")).await;
    assert!(matches!(assistant.ask("Again").await, Err(Error::Busy)));
    assistant.models().await.unwrap();
    assert!(assistant.ask("Again").await.is_ok());
    assistant.close().await;
}
