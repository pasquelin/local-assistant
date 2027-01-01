//! A web page uses the assistant of the computer.
#![allow(clippy::unwrap_used, reason = "helpers of tests")]

use std::{
    io::{BufRead, BufReader},
    net::TcpStream,
    path::Path,
    process::{Child, Command, Stdio},
    time::Duration,
};

use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::{
    Message, WebSocket, client, client::IntoClientRequest, http::HeaderValue,
};

mod program;
use program::Program;

const PAGE: &str = "https://app.test";

struct Service {
    child: Child,
    port: String,
    token: String,
}

fn settings() -> Value {
    json!({
        "models": { "conversation": "online", "meaning": null },
        "online": { "allowed": true, "service": "openai", "address": "http://127.0.0.1:9", "model": "a-model" },
        "conversation": { "keep": true },
        "mcp": { "serve": true },
    })
}

impl Service {
    fn start(home: &Path) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_local-assistant"))
            .args(["--settings", &settings().to_string()])
            .args(["page", "https://app.test/tool?a=b"])
            .env("LOCAL_ASSISTANT_FOLDER", home)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        let link = lines.find_map(|line| {
            let line = line.unwrap();
            let own = line.strip_prefix("https://app.test/tool?a=b#local-assistant=")?;
            Some(own.to_string())
        });
        let link = link.unwrap();
        let (port, token) = link.split_once('.').unwrap();
        Self {
            child,
            port: port.into(),
            token: token.into(),
        }
    }

    fn connect(&self, host: &str, page: &str, token: &str) -> Option<Page> {
        let link = TcpStream::connect(format!("127.0.0.1:{}", self.port)).unwrap();
        link.set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        let address = format!("ws://{host}:{}/", self.port);
        let mut request = address.into_client_request().unwrap();
        let headers = request.headers_mut();
        headers.insert("origin", HeaderValue::from_str(page).unwrap());
        let protocol = format!("local-assistant, {token}");
        headers.insert(
            "sec-websocket-protocol",
            HeaderValue::from_str(&protocol).unwrap(),
        );
        let (link, _) = client(request, link).ok()?;
        Some(Page { link, count: 0 })
    }

    fn page(&self) -> Page {
        let mut page = self.connect("127.0.0.1", PAGE, &self.token).unwrap();
        page.ask("initialize", json!({ "protocolVersion": 1 }));
        page
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct Page {
    link: WebSocket<TcpStream>,
    count: u64,
}

impl Page {
    fn ask(&mut self, method: &str, params: Value) -> Value {
        self.count += 1;
        let request =
            json!({ "jsonrpc": "2.0", "id": self.count, "method": method, "params": params });
        // On several lines: a page writes JSON as it wants.
        let text = serde_json::to_string_pretty(&request).unwrap();
        self.link.send(Message::text(text)).unwrap();
        loop {
            let message = self.link.read().unwrap();
            let message: Value = serde_json::from_str(message.to_text().unwrap()).unwrap();
            if message["id"] == self.count && message["method"].is_null() {
                return message;
            }
        }
    }

    fn open(&mut self, servers: Value) -> Value {
        let actions = json!([{ "id": "list_loans", "title": "List", "operation": "read" }]);
        let meta =
            json!({ "local-assistant/application": { "name": "Library", "actions": actions } });
        let params = json!({ "cwd": "/", "mcpServers": servers, "_meta": meta });
        self.ask("session/new", params)
    }
}

/// The person accepts or refuses the online model, outside the page.
fn online(home: &Path, choice: &str, application: &str) {
    let own = json!({ "application": application, "address": "http://127.0.0.1:9" });
    let mut program = Program::start(home, Some(&settings()));
    let (answer, _) = program.ask(&format!("_local-assistant/online/{choice}"), own);
    assert!(answer["result"].is_object(), "{answer}");
}

#[test]
fn only_the_page_with_the_token_comes_in() {
    let home = tempfile::tempdir().unwrap();
    online(home.path(), "accept", PAGE);
    let service = Service::start(home.path());
    let token = service.token.as_str();
    for (host, page, token) in [
        ("127.0.0.1", "https://other.test", token),
        ("127.0.0.1", "http://app.test", token),
        ("127.0.0.1", "null", token),
        ("app.test", PAGE, token),
        ("127.0.0.1", PAGE, "00000000-0000-0000-0000-000000000000"),
    ] {
        assert!(
            service.connect(host, page, token).is_none(),
            "{host} {page}"
        );
    }
    let mut page = service.page();
    assert!(page.ask("_local-assistant/models/list", json!({}))["result"].is_object());
    assert!(service.connect("localhost", PAGE, token).is_some());
}

#[test]
fn a_page_starts_no_program_and_sees_only_what_is_its_own() {
    let home = tempfile::tempdir().unwrap();
    // An installed application with the same name keeps a conversation, and has its agreement.
    let folder = home.path().join("data/conversations");
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("1-1.json");
    let kept = json!({
        "application": "Library", "title": "Loans", "changed": "2027-01-01T00:00:00Z",
        "conversation": { "said": [], "messages": [], "memory": { "known": [], "names": {} } },
    });
    std::fs::write(&file, kept.to_string()).unwrap();
    // Only for the page: the name that it gives changes nothing.
    online(home.path(), "accept", PAGE);
    let service = Service::start(home.path());
    let mut page = service.page();
    let server =
        json!({ "name": "a", "command": "touch", "args": [home.path().join("made")], "env": [] });
    let refused = page.open(json!([server]));
    assert!(refused["error"].to_string().contains("MCP"), "{refused}");
    let opened = page.open(json!([]));
    let session = opened["result"]["sessionId"].clone();
    assert!(session.is_string(), "{opened}");
    online(home.path(), "accept", "Library");

    let list = page.ask(
        "session/list",
        json!({ "_meta": { "local-assistant/name": "Library" } }),
    );
    assert_eq!(list["result"]["sessions"], json!([]));
    let deleted = page.ask("session/delete", json!({ "sessionId": "1-1" }));
    assert!(
        deleted["error"].to_string().contains("another application"),
        "{deleted}"
    );
    assert!(file.exists() && !home.path().join("made").exists());
    // A refusal elsewhere stops the conversation that is open.
    online(home.path(), "refuse", PAGE);
    let prompt = json!([{ "type": "text", "text": "Which loans are late?" }]);
    let stopped = page.ask(
        "session/prompt",
        json!({ "sessionId": session, "prompt": prompt }),
    );
    assert!(stopped.to_string().contains("does not agree"), "{stopped}");
    // Its refusal keeps the agreement of the application, and no other assistant reaches it.
    let agreement = json!({ "application": "Library", "address": "http://127.0.0.1:9" });
    page.ask("_local-assistant/online/refuse", agreement.clone());
    let agreements = std::fs::read_to_string(home.path().join("config/online.json")).unwrap();
    assert!(agreements.contains("Library") && !agreements.contains(PAGE));
    let accepted = page.ask("_local-assistant/online/accept", agreement);
    assert!(accepted["error"].is_object() && page.open(json!([]))["error"].is_object());
    assert!(!home.path().join("data/open").exists());
    // The other applications use the same models.
    for action in ["remove", "download"] {
        let method = format!("_local-assistant/models/{action}");
        let refused = page.ask(&method, json!({ "id": "qwen3.5-4b" }));
        assert!(refused["error"].is_object(), "{refused}");
    }
}
