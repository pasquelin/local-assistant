//! The real program, an application, and a false online service in the place of a model.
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

const RUN: &str = "_local-assistant/run";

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
        self.send(method, params);
        let mut others = Vec::new();
        loop {
            let message = self.next();
            if message["id"] == self.count && message["method"].is_null() {
                return (message, others);
            }
            if message["method"] == RUN {
                self.fail(&message);
            }
            others.push(message);
        }
    }

    fn send(&mut self, method: &str, params: Value) -> u64 {
        self.count += 1;
        let request =
            json!({ "jsonrpc": "2.0", "id": self.count, "method": method, "params": params });
        writeln!(self.input, "{request}").unwrap();
        self.count
    }

    fn next(&mut self) -> Value {
        let mut line = String::new();
        assert!(self.output.read_line(&mut line).unwrap() > 0, "it stopped");
        serde_json::from_str(&line).unwrap()
    }

    /// The action of the application fails.
    fn fail(&mut self, run: &Value) {
        let result = json!({ "text": "answer-okapi", "isError": true });
        let answer = json!({ "jsonrpc": "2.0", "id": run["id"], "result": result });
        writeln!(self.input, "{answer}").unwrap();
    }

    fn open(&mut self) -> Value {
        self.open_with(json!([]))
    }

    fn open_with(&mut self, servers: Value) -> Value {
        let query = json!({ "query": { "type": "string" } });
        let action = json!({
            "id": "list_loans", "title": "List the loans", "operation": "read",
            "input": { "type": "object", "properties": query },
        });
        let application = json!({ "name": "Library", "actions": [action] });
        let meta = json!({ "local-assistant/application": application });
        let params = json!({ "cwd": "/", "mcpServers": servers, "_meta": meta });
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
    service_that_begins_with(Vec::new())
}

/// Gives these pieces first, one for each request.
fn service_that_begins_with(mut first: Vec<Value>) -> (String, Arc<AtomicUsize>) {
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
            let (delta, end) = match first.pop() {
                Some(delta) => (delta, "tool_calls"),
                None => (json!({ "content": "Hello" }), "stop"),
            };
            let text = json!({ "choices": [{ "delta": delta, "finish_reason": end }] });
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

fn kept_settings(address: &str) -> Value {
    let mut own = settings(address, true);
    own["conversation"] = json!({ "keep": true });
    own
}

/// Agrees, opens, and asks. Gives the conversation.
fn talk(program: &mut Program, address: &str, request: &str) -> String {
    let own = json!({ "application": "Library", "address": address });
    program.ask("_local-assistant/online/accept", own);
    let opened = program.open();
    let id = opened["result"]["sessionId"].as_str().unwrap().to_string();
    let prompt = json!([{ "type": "text", "text": request }]);
    let params = json!({ "sessionId": id, "prompt": prompt });
    let (answer, _) = program.ask("session/prompt", params);
    assert_eq!(answer["result"]["stopReason"], "end_turn", "{answer}");
    id
}

fn files(folder: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut all = Vec::new();
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            all.extend(files(&path));
        } else {
            all.push(path);
        }
    }
    all
}

#[test]
fn a_conversation_leaves_no_file_by_default() {
    let home = tempfile::tempdir().unwrap();
    let (address, _) = service();
    let mut program = Program::start(home.path(), Some(&settings(&address, true)));
    talk(&mut program, &address, "a rare word: okapi");
    drop(program);
    for file in files(home.path()) {
        let text = String::from_utf8_lossy(&std::fs::read(&file).unwrap()).to_string();
        assert!(!text.contains("okapi"), "{}", file.display());
    }
}

#[test]
fn a_kept_conversation_is_listed_continued_and_deleted() {
    let home = tempfile::tempdir().unwrap();
    let (address, _) = service();
    let own = kept_settings(&address);
    let id = talk(
        &mut Program::start(home.path(), Some(&own)),
        &address,
        "Good morning",
    );
    let file = files(home.path())
        .into_iter()
        .find(|file| file.to_string_lossy().contains(&id))
        .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&file).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    // A damaged file beside does not block the others.
    std::fs::write(file.with_file_name("broken.json"), "{").unwrap();

    let mut program = Program::start(home.path(), Some(&own));
    let list = |program: &mut Program, name: &str| {
        let params = json!({ "_meta": { "local-assistant/name": name } });
        program.ask("session/list", params).0["result"]["sessions"].clone()
    };
    let all = list(&mut program, "Library");
    assert_eq!(
        (all.as_array().unwrap().len(), &all[0]["sessionId"]),
        (1, &json!(id))
    );
    assert_eq!(all[0]["title"], "Good morning");
    assert_eq!(list(&mut program, "Another"), json!([]));

    let load = |name: &str, id: &str| {
        let meta = json!({ "local-assistant/application": { "name": name, "actions": [] } });
        json!({ "sessionId": id, "cwd": "/", "mcpServers": [], "_meta": meta })
    };
    for (name, id) in [
        ("Library", "broken"),
        ("Library", "../settings"),
        ("Another", &id),
    ] {
        let (refused, _) = program.ask("session/load", load(name, id));
        assert!(refused["error"].is_object(), "{name} {id}: {refused}");
    }
    let (loaded, said) = program.ask("session/load", load("Library", &id));
    assert!(loaded["result"].is_object(), "{loaded}");
    let said: Vec<_> = said
        .iter()
        .map(|own| &own["params"]["update"])
        .map(|own| (own["sessionUpdate"].clone(), own["content"]["text"].clone()))
        .collect();
    assert_eq!(
        said,
        [
            (json!("user_message_chunk"), json!("Good morning")),
            (json!("agent_message_chunk"), json!("Hello")),
        ]
    );
    let (deleted, _) = program.ask("session/delete", json!({ "sessionId": id }));
    assert!(deleted["result"].is_object(), "{deleted}");
    assert!(!file.exists());
    assert_eq!(list(&mut program, "Library"), json!([]));
}

/// The model reads the loans.
fn read() -> Value {
    let values = json!({ "action": "list_loans", "values": { "query": "value-okapi" } });
    let call = json!({ "name": "read", "arguments": values.to_string() });
    json!({ "tool_calls": [{ "index": 0, "id": "a", "function": call }] })
}

fn prompt(id: &str, text: &str) -> Value {
    json!({ "sessionId": id, "prompt": [{ "type": "text", "text": text }] })
}

fn load(id: &str) -> Value {
    let meta = json!({ "local-assistant/application": { "name": "Library", "actions": [] } });
    json!({ "sessionId": id, "cwd": "/", "mcpServers": [], "_meta": meta })
}

fn conversations(home: &std::path::Path) -> Vec<String> {
    let all = files(home).into_iter();
    all.filter(|file| file.to_string_lossy().contains("conversations"))
        .map(|file| std::fs::read_to_string(file).unwrap())
        .collect()
}

#[test]
fn a_conversation_deleted_during_an_action_ends_and_does_not_come_back() {
    let home = tempfile::tempdir().unwrap();
    let (address, _) = service_that_begins_with(vec![read()]);
    let mut program = Program::start(home.path(), Some(&kept_settings(&address)));
    let own = json!({ "application": "Library", "address": address });
    program.ask("_local-assistant/online/accept", own);
    let id = program.open()["result"]["sessionId"].clone();
    let id = id.as_str().unwrap();
    let mut waiting = vec![program.send("session/prompt", prompt(id, "Which loans?"))];
    let run = loop {
        let message = program.next();
        if message["method"] == RUN {
            break message;
        }
    };
    waiting.push(program.send("session/delete", json!({ "sessionId": id })));
    // Time to begin the deletion, which waits for the action.
    std::thread::sleep(std::time::Duration::from_millis(200));
    let cancel =
        json!({ "jsonrpc": "2.0", "method": "session/cancel", "params": { "sessionId": id } });
    writeln!(program.input, "{cancel}").unwrap();
    waiting.push(program.send("session/list", json!({})));
    program.fail(&run);
    while !waiting.is_empty() {
        let message = program.next();
        waiting.retain(|id| message["id"] != *id || !message["method"].is_null());
    }
    assert_eq!(conversations(home.path()), Vec::<String>::new());
}

#[test]
fn a_conversation_deleted_from_a_terminal_does_not_come_back() {
    let home = tempfile::tempdir().unwrap();
    let (address, _) = service();
    let mut program = Program::start(home.path(), Some(&kept_settings(&address)));
    let id = talk(&mut program, &address, "Good morning");
    let done = Command::new(env!("CARGO_BIN_EXE_local-assistant"))
        .args(["conversations", "delete", &id])
        .env("HOME", home.path())
        .env_remove("XDG_CONFIG_HOME")
        .env_remove("XDG_DATA_HOME")
        .status()
        .unwrap();
    assert!(done.success());
    for is_first in [true, false] {
        let (_, others) = program.ask("session/prompt", prompt(&id, "And now?"));
        let is_told = others.iter().any(|own| own["method"] == NOT_KEPT);
        assert_eq!(is_told, is_first, "{others:?}");
    }
    assert_eq!(conversations(home.path()), Vec::<String>::new());
}

#[cfg(unix)]
#[test]
fn a_deletion_that_the_system_refuses_is_told() {
    use std::{fs::Permissions, os::unix::fs::PermissionsExt};
    let home = tempfile::tempdir().unwrap();
    let (address, _) = service();
    let mut program = Program::start(home.path(), Some(&kept_settings(&address)));
    let id = talk(&mut program, &address, "Good morning");
    let file = files(home.path())
        .into_iter()
        .find(|file| file.to_string_lossy().contains(&id))
        .unwrap();
    let folder = file.parent().unwrap();
    std::fs::set_permissions(folder, Permissions::from_mode(0o500)).unwrap();
    let (answer, _) = program.ask("session/delete", json!({ "sessionId": id }));
    std::fs::set_permissions(folder, Permissions::from_mode(0o700)).unwrap();
    assert!(answer["error"].is_object() && file.exists(), "{answer}");
}

#[test]
fn a_conversation_opened_again_during_a_request_keeps_its_last_words() {
    let home = tempfile::tempdir().unwrap();
    let (address, _) = service();
    let mut program = Program::start(home.path(), Some(&kept_settings(&address)));
    let id = talk(&mut program, &address, "Good morning");
    let asked = program.send("session/prompt", prompt(&id, "the second words"));
    let loaded = program.send("session/load", load(&id));
    let mut waiting = vec![asked, loaded];
    while !waiting.is_empty() {
        let message = program.next();
        waiting.retain(|id| message["id"] != *id || !message["method"].is_null());
    }
    let (_, others) = program.ask("session/prompt", prompt(&id, "the third words"));
    assert!(
        others.iter().all(|own| own["method"] != NOT_KEPT),
        "{others:?}"
    );
    let text = conversations(home.path()).concat();
    assert!(
        text.contains("the second words") && text.contains("the third words"),
        "{text}"
    );
}

const NOT_KEPT: &str = "_local-assistant/not-kept";

#[test]
fn a_second_program_never_replaces_the_words_of_the_first() {
    let home = tempfile::tempdir().unwrap();
    let (address, _) = service();
    let own = kept_settings(&address);
    let mut first = Program::start(home.path(), Some(&own));
    let id = talk(&mut first, &address, "Good morning");
    let mut second = Program::start(home.path(), Some(&own));
    second.ask("session/load", load(&id));
    second.ask("session/prompt", prompt(&id, "words of the second"));
    let (_, others) = first.ask("session/prompt", prompt(&id, "words of the first"));
    assert!(
        others.iter().any(|own| own["method"] == NOT_KEPT),
        "{others:?}"
    );
    let text = conversations(home.path()).concat();
    assert!(text.contains("words of the second"), "{text}");
}

/// The log after a request whose action fails, with a server that does not start.
fn log_of(log: Value) -> Option<String> {
    let home = tempfile::tempdir().unwrap();
    let (address, _) = service_that_begins_with(vec![read()]);
    let mut own = settings(&address, true);
    own["log"] = log;
    let mut program = Program::start(home.path(), Some(&own));
    let accepted = json!({ "application": "Library", "address": address });
    program.ask("_local-assistant/online/accept", accepted);

    let secret = json!([{ "name": "KEY", "value": "secret-okapi" }]);
    let server =
        json!({ "name": "stock", "command": "/absent", "args": ["secret-okapi"], "env": secret });
    let id = program.open_with(json!([server]))["result"]["sessionId"].clone();
    let prompt = json!([{ "type": "text", "text": "request-okapi" }]);
    let (_, others) = program.ask(
        "session/prompt",
        json!({ "sessionId": id, "prompt": prompt }),
    );
    let runs = |message: &Value| message["method"] == RUN;
    assert!(others.iter().any(runs), "{others:?}");
    let all = files(home.path());
    let file = all.iter().find(|file| file.ends_with("log.jsonl"))?;
    Some(std::fs::read_to_string(file).unwrap())
}

#[test]
fn the_log_tells_what_failed_without_the_exchange() {
    let text = log_of(json!({ "enabled": true })).unwrap();
    let lines: Vec<Value> = text
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert!(lines.iter().all(|line| line["time"].is_string()), "{text}");
    let has = |event: &str, name: &str, value: &str| {
        let own = |line: &&Value| line["event"] == event && line[name] == value;
        lines
            .iter()
            .find(own)
            .is_some_and(|line| line["isDone"] != true)
    };
    assert!(has("action", "action", "list_loans"), "{text}");
    assert!(has("server", "server", "stock"), "{text}");
    assert!(has("request", "end", "done"), "{text}");
    assert!(!text.contains("okapi"), "{text}");
}

#[test]
fn the_log_is_off_by_default_and_a_second_setting_adds_the_exchange() {
    assert_eq!(log_of(json!({})), None);
    assert_eq!(log_of(json!({ "exchanges": true })), None);
    let text = log_of(json!({ "enabled": true, "exchanges": true })).unwrap();
    for word in ["request-okapi", "value-okapi", "answer-okapi"] {
        assert!(text.contains(word), "{word}: {text}");
    }
}
