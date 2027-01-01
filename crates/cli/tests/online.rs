//! The real program, an application, and a false online service.
#![allow(clippy::unwrap_used, reason = "helpers of tests")]

use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

use serde_json::{Value, json};

struct Program {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    count: u64,
}

impl Program {
    fn start(home: &std::path::Path, settings: Option<&Value>) -> Self {
        let mut command = Command::new(env!("CARGO_BIN_EXE_local-assistant"));
        if let Some(settings) = settings {
            command.args(["--settings", &settings.to_string()]);
        }
        let mut child = command
            .arg("acp")
            .env("HOME", home)
            .env_remove("XDG_CONFIG_HOME")
            .env_remove("XDG_DATA_HOME")
            // Nothing for a service of this computer can go there: the trials would fail.
            .env("HTTP_PROXY", "http://127.0.0.1:9")
            .env("ALL_PROXY", "http://127.0.0.1:9")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let input = child.stdin.take().unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        let mut own = Self {
            child,
            input,
            output,
            count: 0,
        };
        own.ask(
            "initialize",
            json!({ "protocolVersion": 1, "clientCapabilities": {} }),
        );
        own
    }

    /// The answer, and the messages received before it.
    fn ask(&mut self, method: &str, params: Value) -> (Value, Vec<Value>) {
        self.count += 1;
        let request =
            json!({ "jsonrpc": "2.0", "id": self.count, "method": method, "params": params });
        writeln!(self.input, "{request}").unwrap();
        let mut others = Vec::new();
        loop {
            let mut line = String::new();
            assert!(self.output.read_line(&mut line).unwrap() > 0, "it stopped");
            let message: Value = serde_json::from_str(&line).unwrap();
            if message["id"] == self.count && message["method"].is_null() {
                return (message, others);
            }
            others.push(message);
        }
    }

    fn open(&mut self) -> Value {
        let application = json!({ "name": "Library", "actions": [] });
        let meta = json!({ "local-assistant/application": application });
        let params = json!({ "cwd": "/", "mcpServers": [], "_meta": meta });
        self.ask("session/new", params).0
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Says "Hello" to each request, and counts them.
fn service() -> (String, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let count = Arc::new(AtomicUsize::new(0));
    let own = count.clone();
    std::thread::spawn(move || {
        for link in listener.incoming() {
            own.fetch_add(1, Ordering::SeqCst);
            let mut link = link.unwrap();
            let mut piece = [0; 65_536];
            let mut all = String::new();
            while !all.ends_with('}') {
                let size = link.read(&mut piece).unwrap();
                all.push_str(&String::from_utf8_lossy(&piece[..size]));
            }
            let text = json!({ "choices": [{ "delta": { "content": "Hello" }, "finish_reason": "stop" }] });
            write!(
                link,
                "HTTP/1.1 200 OK\r\nconnection: close\r\n\r\ndata: {text}\n\ndata: [DONE]\n\n"
            )
            .unwrap();
        }
    });
    (address, count)
}

fn settings(address: &str, is_allowed: bool) -> Value {
    json!({
        "language": "en",
        "models": { "conversation": "online", "meaning": null },
        "online": { "allowed": is_allowed, "service": "openai", "address": address, "model": "a-model" },
    })
}

#[test]
fn nothing_leaves_before_the_person_agrees() {
    let home = tempfile::tempdir().unwrap();
    let (address, count) = service();
    let mut program = Program::start(home.path(), Some(&settings(&address, true)));

    let warning = program.open()["error"]["data"]["onlineModel"].clone();
    assert_eq!(warning["address"], address);
    let text = warning["text"].as_str().unwrap();
    assert!(
        text.contains("a-model") && text.contains("leave this computer"),
        "{text}"
    );

    let other = json!({ "application": "Library", "address": "https://other.example" });
    let (refused, _) = program.ask("_local-assistant/online/accept", other);
    assert!(refused["error"].is_object(), "{refused}");
    // The agreement given to an application is not for the others.
    let other = json!({ "application": "Another", "address": address });
    program.ask("_local-assistant/online/accept", other);
    assert!(program.open()["error"].is_object());
    assert_eq!(count.load(Ordering::SeqCst), 0);

    let own = json!({ "application": "Library", "address": address });
    program.ask("_local-assistant/online/accept", own);
    let opened = program.open();
    let session = opened["result"]["sessionId"].clone();
    assert!(session.is_string(), "{opened}");
    let request =
        json!({ "sessionId": session, "prompt": [{ "type": "text", "text": "Good morning" }] });
    let (answer, messages) = program.ask("session/prompt", request.clone());
    assert_eq!(answer["result"]["stopReason"], "end_turn", "{answer}");
    let told = messages
        .iter()
        .find(|own| own["method"] == "_local-assistant/online");
    assert!(told.is_some(), "{messages:?}");
    assert_eq!(told.unwrap()["params"]["address"], address);
    assert_eq!(count.load(Ordering::SeqCst), 1);

    let (models, _) = program.ask("_local-assistant/models/list", json!({}));
    let models = models["result"]["models"].as_array().unwrap().clone();
    let online = models.iter().find(|own| own["id"] == "online").unwrap();
    assert_eq!(
        (&online["isPresent"], &online["online"]),
        (&json!(true), &json!(address))
    );

    let own = json!({ "application": "Library" });
    program.ask("_local-assistant/online/refuse", own);
    let (answer, _) = program.ask("session/prompt", request);
    assert!(answer["error"].is_object(), "{answer}");
    assert!(program.open()["error"].is_object());
    assert_eq!(count.load(Ordering::SeqCst), 1);
}

#[test]
fn the_person_cannot_allow_it_in_the_place_of_the_application() {
    let home = tempfile::tempdir().unwrap();
    let (address, count) = service();
    // The same settings, written by the person, in each folder that a system can use.
    for folder in [
        "Library/Application Support/local-assistant",
        ".config/local-assistant",
    ] {
        let folder = home.path().join(folder);
        std::fs::create_dir_all(&folder).unwrap();
        let text = settings(&address, true).to_string();
        std::fs::write(folder.join("settings.json"), text).unwrap();
    }
    for own in [None, Some(settings(&address, false))] {
        let mut program = Program::start(home.path(), own.as_ref());
        let refused = program.open();
        let reason = refused["error"]["data"].to_string();
        assert!(
            reason.contains("does not allow an online model"),
            "{refused}"
        );
        let own = json!({ "application": "Library", "address": address });
        let (refused, _) = program.ask("_local-assistant/online/accept", own);
        assert!(refused["error"].is_object(), "{refused}");
    }
    assert_eq!(count.load(Ordering::SeqCst), 0);
}

#[test]
fn the_agreement_is_read_again_before_each_message() {
    let home = tempfile::tempdir().unwrap();
    let (address, count) = service();
    let mut program = Program::start(home.path(), Some(&settings(&address, true)));
    let own = json!({ "application": "Library", "address": address });
    program.ask("_local-assistant/online/accept", own);
    let session = program.open()["result"]["sessionId"].clone();
    // The person withdraws it from a terminal, beside the application.
    let done = Command::new(env!("CARGO_BIN_EXE_local-assistant"))
        .args(["online", "refuse", "Library"])
        .env("HOME", home.path())
        .env_remove("XDG_CONFIG_HOME")
        .status()
        .unwrap();
    assert!(done.success());
    let prompt = json!([{ "type": "text", "text": "Good morning" }]);
    let (answer, _) = program.ask(
        "session/prompt",
        json!({ "sessionId": session, "prompt": prompt }),
    );
    assert!(answer["error"].is_object(), "{answer}");
    assert_eq!(count.load(Ordering::SeqCst), 0);
}
