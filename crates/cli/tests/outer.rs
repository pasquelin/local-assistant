//! Another assistant uses the actions of an open application (MCP).
#![allow(clippy::unwrap_used, reason = "helpers of tests")]

use std::{
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    time::{Duration, Instant},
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
    open(&mut program);
    program
}

fn open(program: &mut Program) {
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
}

struct Other {
    child: Child,
    input: Option<ChildStdin>,
    output: BufReader<ChildStdout>,
    count: u64,
}

impl Other {
    fn start(home: &Path) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_local-assistant"))
            .args(["mcp", "connect", "Library"])
            .env("LOCAL_ASSISTANT_FOLDER", home)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let input = child.stdin.take();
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
        writeln!(self.input.as_ref().unwrap(), "{message}").unwrap();
    }

    fn send(&mut self, method: &str, params: Value) {
        self.count += 1;
        let message =
            json!({ "jsonrpc": "2.0", "id": self.count, "method": method, "params": params });
        writeln!(self.input.as_ref().unwrap(), "{message}").unwrap();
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
    writeln!(program.input(), "{answer}").unwrap();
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
    // The application is in French: the tools keep their names.
    assert!(text.contains("extend_loan (act)"), "{text}");
    other.call("read", json!({ "action": "extend_loan" }));
    assert!(other.said().0.contains("use act"));
    read(&mut program, &mut other);

    // The setting `approval.write` allows the changes of the assistant of the application only.
    other.call("act", extend(10));
    let card = until(&mut program, CARD);
    let lines = card["params"]["_meta"]["local-assistant/approval"]["lines"].clone();
    assert_eq!(lines[0]["label"], "Demandé par");
    assert_eq!(lines[0]["value"], "Another� assistant");
    answer_card(&mut program, &card, "refuse");
    let (_, is_error) = other.said();
    assert!(is_error);

    other.call("act", extend(11));
    let card = until(&mut program, CARD);
    answer_card(&mut program, &card, "accept");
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
    for end in ["cancelled", "killed", "closed"] {
        other.call("act", extend(10));
        let card = until(&mut program, CARD);
        let start = Instant::now();
        match end {
            "cancelled" => {
                let id = other.count;
                other.tell("notifications/cancelled", json!({ "requestId": id }));
            }
            "killed" => other.child.kill().unwrap(),
            _ => drop(other.input.take()),
        }
        until(&mut program, "_local-assistant/card-closed");
        assert!(start.elapsed() < Duration::from_secs(1), "{end}");
        answer_card(&mut program, &card, "accept");
        if end != "cancelled" {
            other = Other::start(home.path());
        }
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

fn answer_card(program: &mut Program, card: &Value, option: &str) {
    let outcome = json!({ "outcome": { "outcome": "selected", "optionId": option } });
    reply(program, card, outcome);
}

#[test]
fn the_cards_come_one_after_the_other() {
    let home = tempfile::tempdir().unwrap();
    let mut program = application(home.path());
    let [mut first, mut second] = [(); 2].map(|()| Other::start(home.path()));
    read(&mut program, &mut first);
    first.call("act", extend(10));
    until(&mut program, CARD);
    // A new conversation does not wait for this card, and a second card waits for its end.
    open(&mut program);
    read(&mut program, &mut second);
    second.call("act", extend(11));
    std::thread::sleep(Duration::from_millis(300));
    first.tell(
        "notifications/cancelled",
        json!({ "requestId": first.count }),
    );
    let mut next = || loop {
        let message = program.next();
        if message["method"] != "$/cancel_request" {
            return message["method"].clone();
        }
    };
    assert_eq!([next(), next()], ["_local-assistant/card-closed", CARD]);
}

#[test]
fn the_same_change_asked_again_shows_a_card_that_tells_it() {
    let home = tempfile::tempdir().unwrap();
    let mut program = application(home.path());
    for is_repeated in [false, true] {
        let mut other = Other::start(home.path());
        read(&mut program, &mut other);
        other.call("act", extend(10));
        let card = until(&mut program, CARD);
        let own = &card["params"]["_meta"]["local-assistant/approval"];
        assert_eq!(own["isRepeated"], is_repeated);
        let is_told = own["lines"].to_string().contains("est déjà faite");
        assert_eq!(is_told, is_repeated, "{own}");
        answer_card(&mut program, &card, "accept");
        let run = until(&mut program, RUN);
        reply(&mut program, &run, json!({ "text": "done" }));
        assert!(!other.said().1);
    }
}

#[test]
fn a_program_that_took_the_place_of_the_application_receives_no_value() {
    let home = tempfile::tempdir().unwrap();
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let folder = home.path().join("data/open");
    std::fs::create_dir_all(&folder).unwrap();
    let door = json!({ "application": "Library", "port": port, "token": "old" });
    std::fs::write(folder.join("1.json"), door.to_string()).unwrap();
    let received = std::thread::spawn(move || {
        let (mut link, _) = listener.accept().unwrap();
        let mut input = BufReader::new(link.try_clone().unwrap());
        let mut question = String::new();
        input.read_line(&mut question).unwrap();
        writeln!(link, "forged").unwrap();
        let mut rest = String::new();
        let _ = std::io::Read::read_to_string(&mut input, &mut rest);
        rest
    });
    let mut other = Other::start(home.path());
    other.call("read", json!({ "action": "list_loans" }));
    assert!(other.said().0.contains("is not open"));
    assert_eq!(received.join().unwrap(), "");
}

#[test]
fn a_program_without_the_token_receives_nothing() {
    use std::{io::Read, net::TcpStream};
    let home = tempfile::tempdir().unwrap();
    let _program = application(home.path());
    let file = std::fs::read_dir(home.path().join("data/open"))
        .unwrap()
        .next();
    let door = std::fs::read(file.unwrap().unwrap().path()).unwrap();
    let door: Value = serde_json::from_slice(&door).unwrap();
    let port = u16::try_from(door["port"].as_u64().unwrap()).unwrap();
    for first in ["GET / HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n", "question\n\n"] {
        let mut link = TcpStream::connect(("127.0.0.1", port)).unwrap();
        link.set_read_timeout(Some(Duration::from_secs(4))).unwrap();
        link.write_all(first.as_bytes()).unwrap();
        let mut text = String::new();
        // Closed by an error when unread bytes stay.
        let _ = link.read_to_string(&mut text);
        // Only the proof of the application, in hexadecimal.
        let is_proof = |text: &str| {
            text.chars()
                .all(|own| own.is_ascii_hexdigit() || own == '\n')
        };
        assert!(text.len() <= 65 && is_proof(&text), "{text}");
    }
}
