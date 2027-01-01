//! Another assistant uses the actions of an open application (MCP).
#![allow(clippy::unwrap_used, reason = "helpers of tests")]

use std::{
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    time::Duration,
};

use serde_json::{Value, json};

mod program;
use program::{Program, RUN};

const CARD: &str = "session/request_permission";

fn settings() -> Value {
    json!({
        "language": "fr",
        "models": { "conversation": "online", "meaning": null },
        "online": { "allowed": true, "service": "openai", "address": "http://127.0.0.1:9", "model": "a-model" },
        "approval": { "write": "allow" },
        "mcp": { "serve": true },
    })
}

/// An application that opens its conversation.
fn application(home: &Path) -> Program {
    let mut program = Program::start(home, Some(&settings()));
    let own = json!({ "application": "Library", "address": "http://127.0.0.1:9" });
    program.ask("_local-assistant/online/accept", own);
    let id = json!({ "loanId": { "type": "string" }, "days": { "type": "integer" } });
    let actions = json!([
        { "id": "list_loans", "title": "List the loans", "operation": "read" },
        {
            "id": "extend_loan", "title": "Extend a loan", "operation": "write",
            "input": { "type": "object", "properties": id, "required": ["loanId", "days"] },
        },
    ]);
    let meta = json!({ "local-assistant/application": { "name": "Library", "actions": actions } });
    let params = json!({ "cwd": "/", "mcpServers": [], "_meta": meta });
    let (opened, _) = program.ask("session/new", params);
    assert!(
        opened["result"]["_meta"]["local-assistant/problems"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    program
}

struct Other {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    count: u64,
}

impl Other {
    fn start(home: &Path) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_local-assistant"))
            .args(["mcp", "connect", "Library"])
            .env("HOME", home)
            .env_remove("XDG_CONFIG_HOME")
            .env_remove("XDG_DATA_HOME")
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
        let about = json!({ "name": "Another\u{202e} assistant", "version": "1" });
        let params =
            json!({ "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": about });
        own.send("initialize", params);
        own.answer();
        own.tell("notifications/initialized", json!({}));
        own
    }

    fn tell(&mut self, method: &str, params: Value) {
        let message = json!({ "jsonrpc": "2.0", "method": method, "params": params });
        writeln!(self.input, "{message}").unwrap();
    }

    fn send(&mut self, method: &str, params: Value) {
        self.count += 1;
        let message =
            json!({ "jsonrpc": "2.0", "id": self.count, "method": method, "params": params });
        writeln!(self.input, "{message}").unwrap();
    }

    fn call(&mut self, tool: &str, values: Value) {
        self.send("tools/call", json!({ "name": tool, "arguments": values }));
    }

    /// The text of the last call, and whether it failed.
    fn said(&mut self) -> (String, bool) {
        let answer = self.answer();
        let own = &answer["result"];
        let text = own["content"][0]["text"].as_str().unwrap_or_default();
        (text.to_string(), own["isError"] == true)
    }

    fn answer(&mut self) -> Value {
        loop {
            let mut line = String::new();
            assert!(self.output.read_line(&mut line).unwrap() > 0, "it stopped");
            let message: Value = serde_json::from_str(&line).unwrap();
            if message["id"] == self.count {
                return message;
            }
        }
    }
}

impl Drop for Other {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn reply(program: &mut Program, asked: &Value, result: Value) {
    let answer = json!({ "jsonrpc": "2.0", "id": asked["id"], "result": result });
    writeln!(program.input, "{answer}").unwrap();
}

fn until(program: &mut Program, method: &str) -> Value {
    loop {
        let message = program.next();
        if message["method"] == method {
            return message;
        }
    }
}

fn read(program: &mut Program, other: &mut Other) {
    other.call("read", json!({ "action": "list_loans" }));
    let run = until(program, RUN);
    assert_eq!(run["params"]["action"], "list_loans");
    let text = json!([{ "loanId": "l-1", "title": "Dune" }]).to_string();
    reply(program, &run, json!({ "text": text }));
    let (text, is_error) = other.said();
    assert!(text.contains("Dune") && !is_error, "{text}");
}

fn extend(days: u64) -> Value {
    json!({ "action": "extend_loan", "values": { "loanId": "l-1", "days": days } })
}

#[test]
fn another_assistant_finds_reads_and_changes_with_the_approval_of_the_person() {
    let home = tempfile::tempdir().unwrap();
    let mut program = application(home.path());
    let mut other = Other::start(home.path());
    other.send("tools/list", json!({}));
    let tools = other.answer()["result"]["tools"].clone();
    let names: Vec<_> = tools
        .as_array()
        .unwrap()
        .iter()
        .map(|own| &own["name"])
        .collect();
    assert_eq!(names, ["search", "read", "act"]);

    other.call("search", json!({ "request": "extend a loan" }));
    let (text, _) = other.said();
    assert!(text.contains("extend_loan"), "{text}");
    read(&mut program, &mut other);

    // The setting `approval.write` allows the changes of the assistant of the application only.
    other.call("act", extend(10));
    let card = until(&mut program, CARD);
    let lines = card["params"]["_meta"]["local-assistant/approval"]["lines"].clone();
    assert_eq!(lines[0]["label"], "Demandé par");
    assert_eq!(lines[0]["value"], "Another� assistant");
    let refused = json!({ "outcome": { "outcome": "selected", "optionId": "refuse" } });
    reply(&mut program, &card, refused);
    let (_, is_error) = other.said();
    assert!(is_error);

    other.call("act", extend(11));
    let card = until(&mut program, CARD);
    let accepted = json!({ "outcome": { "outcome": "selected", "optionId": "accept" } });
    reply(&mut program, &card, accepted);
    let run = until(&mut program, RUN);
    assert_eq!(run["params"]["values"]["days"], 11);
    reply(&mut program, &run, json!({ "text": "done" }));
    let (text, is_error) = other.said();
    assert!(text.contains("done") && !is_error, "{text}");
}

#[test]
fn a_card_that_nobody_waits_for_closes_and_changes_nothing() {
    let home = tempfile::tempdir().unwrap();
    let mut program = application(home.path());
    let mut other = Other::start(home.path());
    read(&mut program, &mut other);
    for is_cancelled in [true, false] {
        other.call("act", extend(10));
        let card = until(&mut program, CARD);
        if is_cancelled {
            let id = other.count;
            other.tell("notifications/cancelled", json!({ "requestId": id }));
        } else {
            drop(std::mem::replace(&mut other, Other::start(home.path())));
        }
        until(&mut program, "_local-assistant/card-closed");
        let accepted = json!({ "outcome": { "outcome": "selected", "optionId": "accept" } });
        reply(&mut program, &card, accepted);
    }
    // No change ran: the next action is this read.
    other.call("read", json!({ "action": "list_loans" }));
    let run = until(&mut program, RUN);
    assert_eq!(run["params"]["action"], "list_loans");
}

#[test]
fn an_application_that_closes_is_found_again_when_it_opens() {
    let home = tempfile::tempdir().unwrap();
    let mut other = Other::start(home.path());
    other.call("read", json!({ "action": "list_loans" }));
    let (text, is_error) = other.said();
    assert!(text.contains("Library is not open") && is_error, "{text}");

    let mut program = application(home.path());
    read(&mut program, &mut other);
    drop(program);
    std::thread::sleep(Duration::from_millis(100));
    other.call("read", json!({ "action": "list_loans" }));
    assert!(other.said().1);
    let mut program = application(home.path());
    read(&mut program, &mut other);
}

#[test]
fn a_program_without_the_token_receives_nothing() {
    use std::{io::Read, net::TcpStream};
    let home = tempfile::tempdir().unwrap();
    let _program = application(home.path());
    let mut folders = vec![home.path().to_path_buf()];
    let mut door = Value::Null;
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else if path.parent().unwrap().ends_with("open") {
                door = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
            }
        }
    }
    let port = u16::try_from(door["port"].as_u64().unwrap()).unwrap();
    for first in ["GET / HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n", "\n"] {
        let mut link = TcpStream::connect(("127.0.0.1", port)).unwrap();
        link.set_read_timeout(Some(Duration::from_secs(4))).unwrap();
        link.write_all(first.as_bytes()).unwrap();
        let mut text = String::new();
        // Closed by an error when unread bytes stay.
        let _ = link.read_to_string(&mut text);
        assert_eq!(text, "");
    }
}
