//! The real program, and an application that speaks to it.
#![allow(dead_code, clippy::unwrap_used, reason = "helpers of tests")]

use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
};

use serde_json::{Value, json};

pub const RUN: &str = "_local-assistant/run";

pub struct Program {
    pub child: Child,
    input: Option<ChildStdin>,
    output: BufReader<ChildStdout>,
    count: u64,
}

impl Program {
    pub fn start(home: &std::path::Path, settings: Option<&Value>) -> Self {
        let mut command = Command::new(env!("CARGO_BIN_EXE_local-assistant"));
        if let Some(settings) = settings {
            command.args(["--settings", &settings.to_string()]);
        }
        let mut child = command
            .arg("acp")
            .env("LOCAL_ASSISTANT_FOLDER", home)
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
            input: Some(input),
            output,
            count: 0,
        };
        own.ask(
            "initialize",
            json!({ "protocolVersion": 1, "clientCapabilities": {} }),
        );
        own
    }

    pub const fn input(&mut self) -> &mut ChildStdin {
        self.input.as_mut().unwrap()
    }

    /// The application closes, and waits for the end of the program.
    pub fn close(&mut self) {
        self.input = None;
        self.child.wait().unwrap();
    }

    /// The answer, and the messages received before it.
    pub fn ask(&mut self, method: &str, params: Value) -> (Value, Vec<Value>) {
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

    pub fn send(&mut self, method: &str, params: Value) -> u64 {
        self.count += 1;
        let request =
            json!({ "jsonrpc": "2.0", "id": self.count, "method": method, "params": params });
        writeln!(self.input(), "{request}").unwrap();
        self.count
    }

    pub fn next(&mut self) -> Value {
        let mut line = String::new();
        assert!(self.output.read_line(&mut line).unwrap() > 0, "it stopped");
        serde_json::from_str(&line).unwrap()
    }

    /// The action of the application fails.
    pub fn fail(&mut self, run: &Value) {
        let result = json!({ "text": "answer-okapi", "isError": true });
        let answer = json!({ "jsonrpc": "2.0", "id": run["id"], "result": result });
        writeln!(self.input(), "{answer}").unwrap();
    }

    pub fn open(&mut self) -> Value {
        self.open_with(json!([]))
    }

    pub fn open_with(&mut self, servers: Value) -> Value {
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
