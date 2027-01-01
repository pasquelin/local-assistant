use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::{
        LazyLock,
        mpsc::{Receiver, sync_channel},
    },
    time::Instant,
};

use local_assistant_core::roles::ToolCard;
use tokio::runtime::Runtime;

use super::*;

/// A false service: it gives this answer, and returns what it received.
struct FalseService {
    address: String,
    received: Receiver<(String, Value)>,
}

fn serve(answers: Vec<(&'static str, String)>) -> FalseService {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let (sender, received) = sync_channel(8);
    std::thread::spawn(move || {
        for (status, body) in answers {
            let (mut link, _) = listener.accept().unwrap();
            sender.send(read(&mut link)).unwrap();
            let head = format!("HTTP/1.1 {status}\r\nconnection: close\r\n\r\n");
            link.write_all(head.as_bytes()).unwrap();
            link.write_all(body.as_bytes()).unwrap();
        }
    });
    FalseService { address, received }
}

fn read(link: &mut TcpStream) -> (String, Value) {
    let (mut all, mut piece) = (Vec::new(), [0; 4096]);
    loop {
        let count = link.read(&mut piece).unwrap();
        all.extend_from_slice(&piece[..count]);
        let text = String::from_utf8_lossy(&all).to_string();
        if let Some((head, body)) = text.split_once("\r\n\r\n")
            && let Ok(body) = serde_json::from_str(body)
        {
            return (head.to_lowercase(), body);
        }
        assert!(count > 0, "the request is cut: {text}");
    }
}

fn stream(messages: &[Value]) -> String {
    messages
        .iter()
        .map(|message| format!("event: x\ndata: {message}\n\n"))
        .collect()
}

static RUNTIME: LazyLock<Runtime> = LazyLock::new(|| Runtime::new().unwrap());

fn talk(service: Service, address: &str) -> OnlineTalk {
    let online = Online {
        service,
        address: Some(address.into()),
        model: "a-model".into(),
        ..Online::default()
    };
    OnlineTalk::new(
        &online,
        Some("secret".into()),
        Box::new(|| Ok(())),
        RUNTIME.handle().clone(),
    )
    .unwrap()
}

fn transcript(messages: Vec<Message>) -> Transcript {
    Transcript {
        rules: "Rules".into(),
        tools: vec![ToolCard {
            name: "act".into(),
            about: "Acts".into(),
            input: json!({ "type": "object" }),
        }],
        messages,
        epoch: 0,
    }
}

const LIMITS: Limits = Limits {
    reasoning_tokens: 100,
    tokens: 500,
};

fn ask(talk: &mut OnlineTalk, transcript: &Transcript) -> (Result<Reply, ModelError>, String) {
    let mut shown = String::new();
    let mut on_text = |text: &str| shown.push_str(text);
    let reply = talk.reply(transcript, LIMITS, &Stop::default(), &mut on_text);
    (reply, shown)
}

fn claude_call() -> String {
    stream(&[
        json!({ "type": "message_start", "message": { "usage": { "output_tokens": 1 } } }),
        json!({ "type": "content_block_start", "index": 0, "content_block": { "type": "thinking", "thinking": "", "signature": "" } }),
        json!({ "type": "ping" }),
        json!({ "type": "content_block_delta", "index": 0, "delta": { "type": "signature_delta", "signature": "sig" } }),
        json!({ "type": "content_block_stop", "index": 0 }),
        json!({ "type": "content_block_start", "index": 1, "content_block": { "type": "text", "text": "" } }),
        json!({ "type": "content_block_delta", "index": 1, "delta": { "type": "text_delta", "text": "I loo" } }),
        json!({ "type": "content_block_delta", "index": 1, "delta": { "type": "text_delta", "text": "k." } }),
        json!({ "type": "content_block_start", "index": 2, "content_block": { "type": "tool_use", "id": "toolu_1", "name": "act", "input": {} } }),
        json!({ "type": "content_block_delta", "index": 2, "delta": { "type": "input_json_delta", "partial_json": "" } }),
        json!({ "type": "content_block_delta", "index": 2, "delta": { "type": "input_json_delta", "partial_json": "{\"days\":" } }),
        json!({ "type": "content_block_delta", "index": 2, "delta": { "type": "input_json_delta", "partial_json": "10}" } }),
        json!({ "type": "a_later_message" }),
        json!({ "type": "message_delta", "delta": { "stop_reason": "tool_use" }, "usage": { "output_tokens": 42 } }),
        json!({ "type": "message_stop" }),
    ])
}

fn claude_text() -> String {
    stream(&[
        json!({ "type": "content_block_start", "index": 0, "content_block": { "type": "text", "text": "" } }),
        json!({ "type": "content_block_delta", "index": 0, "delta": { "type": "text_delta", "text": "Done." } }),
        json!({ "type": "message_delta", "delta": { "stop_reason": "end_turn" }, "usage": { "output_tokens": 3 } }),
        json!({ "type": "message_stop" }),
    ])
}

fn act(days: u64) -> Call {
    Call {
        tool: "act".into(),
        values: json!({ "days": days }),
    }
}

#[test]
fn claude_receives_its_own_message_unchanged() {
    let service = serve(vec![("200 OK", claude_call()), ("200 OK", claude_text())]);
    let mut talk = talk(Service::Claude, &service.address);
    let mut own = transcript(vec![Message::Person("Extend".into())]);

    let (reply, shown) = ask(&mut talk, &own);
    let reply = reply.unwrap();
    assert_eq!(
        (reply.text.as_str(), shown.as_str()),
        ("I look.", "I look.")
    );
    assert_eq!(reply.calls, [Ok(act(10))]);
    assert_eq!((reply.end, reply.tokens), (End::Finished, 42));

    own.messages.push(Message::Assistant {
        text: reply.text,
        calls: vec![act(10)],
    });
    own.messages.push(Message::Tool {
        name: "act".into(),
        text: "16 days left".into(),
    });
    assert_eq!(ask(&mut talk, &own).0.unwrap().text, "Done.");

    let (head, body) = service.received.recv().unwrap();
    assert!(head.starts_with("post /v1/messages "), "{head}");
    assert!(head.contains("x-api-key: secret"));
    assert!(head.contains("anthropic-version: 2026-10-21"));
    assert_eq!(body["max_tokens"], 500);
    assert_eq!(body["tools"][0]["name"], "act");
    let (_, body) = service.received.recv().unwrap();
    assert_eq!(
        body["messages"],
        json!([
            { "role": "user", "content": "Extend" },
            { "role": "assistant", "content": [
                { "type": "thinking", "thinking": "", "signature": "sig" },
                { "type": "text", "text": "I look." },
                { "type": "tool_use", "id": "toolu_1", "name": "act", "input": { "days": 10 } },
            ]},
            { "role": "user", "content": [
                { "type": "tool_result", "tool_use_id": "toolu_1", "content": "16 days left" },
            ]},
        ])
    );
}

#[test]
fn claude_reads_a_conversation_that_another_model_began() {
    let service = serve(vec![("200 OK", claude_text())]);
    let own = transcript(vec![
        Message::Person("Extend".into()),
        Message::Assistant {
            text: String::new(),
            calls: vec![act(1), act(2)],
        },
        Message::Tool {
            name: String::new(),
            text: "unreadable".into(),
        },
        Message::Tool {
            name: "act".into(),
            text: "first".into(),
        },
        // An empty answer, then the engine asks for words.
        Message::Assistant {
            text: String::new(),
            calls: vec![],
        },
        Message::Person("Speak".into()),
    ]);
    ask(&mut talk(Service::Claude, &service.address), &own)
        .0
        .unwrap();
    let (_, body) = service.received.recv().unwrap();
    assert_eq!(
        body["messages"],
        json!([
            { "role": "user", "content": "Extend" },
            { "role": "assistant", "content": [
                { "type": "tool_use", "id": "call_1_0", "name": "act", "input": { "days": 1 } },
                { "type": "tool_use", "id": "call_1_1", "name": "act", "input": { "days": 2 } },
            ]},
            { "role": "user", "content": [
                { "type": "tool_result", "tool_use_id": "call_1_0", "content": "first\nunreadable" },
                { "type": "tool_result", "tool_use_id": "call_1_1", "content": "(no answer)" },
            ]},
            { "role": "assistant", "content": "(no answer)" },
            { "role": "user", "content": "Speak" },
        ])
    );
}

fn openai_call(end: &str) -> String {
    let text = stream(&[
        json!({ "choices": [{ "delta": { "role": "assistant", "content": "I look." }, "finish_reason": null }] }),
        json!({ "choices": [{ "delta": { "tool_calls": [{ "index": 0, "id": "a", "function": { "name": "act", "arguments": "" } }] } }] }),
        json!({ "choices": [{ "delta": { "tool_calls": [{ "index": 0, "function": { "arguments": "{\"days\":1" } }] } }] }),
        json!({ "choices": [{ "delta": { "tool_calls": [{ "index": 0, "function": { "arguments": "0}" } }] } }] }),
        json!({ "choices": [{ "delta": { "tool_calls": [{ "index": 1, "id": "b", "function": { "name": "act", "arguments": "{\"da" } }] } }] }),
        json!({ "choices": [{ "delta": {}, "finish_reason": end }] }),
        json!({ "choices": [], "usage": { "completion_tokens": 7 } }),
    ]);
    format!("{text}data: [DONE]\n\n")
}

#[test]
fn the_openai_format_gives_text_and_calls() {
    let service = serve(vec![("200 OK", openai_call("tool_calls"))]);
    let own = transcript(vec![
        Message::Person("Extend".into()),
        Message::Assistant {
            text: String::new(),
            calls: vec![act(3)],
        },
        Message::Tool {
            name: "act".into(),
            text: "ok".into(),
        },
    ]);
    let (reply, shown) = ask(&mut talk(Service::OpenAi, &service.address), &own);
    let reply = reply.unwrap();
    assert_eq!(shown, "I look.");
    assert_eq!(reply.calls[0], Ok(act(10)));
    assert!(reply.calls[1].is_err(), "a broken call must not run");
    assert_eq!((reply.end, reply.tokens), (End::Finished, 7));
    let (head, body) = service.received.recv().unwrap();
    assert!(head.starts_with("post /chat/completions "), "{head}");
    assert!(head.contains("authorization: bearer secret"));
    assert_eq!(body["max_tokens"], 500);
    assert_eq!(
        body["messages"],
        json!([
            { "role": "system", "content": "Rules" },
            { "role": "user", "content": "Extend" },
            { "role": "assistant", "content": "", "tool_calls": [
                { "type": "function", "id": "call_1_0", "function": { "name": "act", "arguments": "{\"days\":3}" } },
            ]},
            { "role": "tool", "tool_call_id": "call_1_0", "content": "ok" },
        ])
    );
}

#[test]
fn two_messages_use_the_same_link() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let service = std::thread::spawn(move || {
        let (mut link, _) = listener.accept().unwrap();
        for _ in 0..2 {
            read(&mut link);
            let body = claude_text();
            let head = "HTTP/1.1 200 OK\r\ntransfer-encoding: chunked\r\n\r\n";
            write!(link, "{head}{:x}\r\n{body}\r\n", body.len()).unwrap();
            // The end comes later, as on a real network.
            std::thread::sleep(Duration::from_millis(20));
            link.write_all(b"0\r\n\r\n").unwrap();
        }
    });
    let own = transcript(vec![Message::Person("Hello".into())]);
    let mut talk = talk(Service::Claude, &address);
    for _ in 0..2 {
        ask(&mut talk, &own).0.unwrap();
    }
    service.join().unwrap();
}

#[test]
fn a_cut_answer_is_told_as_cut() {
    let service = serve(vec![("200 OK", openai_call("length"))]);
    let own = transcript(vec![Message::Person("Extend".into())]);
    let (reply, _) = ask(&mut talk(Service::OpenAi, &service.address), &own);
    assert_eq!(reply.unwrap().end, End::Cut);
}

#[test]
fn each_failure_has_its_reason_and_never_shows_the_key() {
    let cases = [
        (
            "401 Unauthorized",
            r#"{"error":{"message":"wrong key secret"}}"#,
            "the online model refused the key: withdraw the agreement, then give another key",
        ),
        ("302 Found", "", "the online model moved to another address"),
        (
            "500 Error",
            "broken",
            "the online model refused the request (500)",
        ),
        (
            "400 Bad Request",
            r#"{"error":{"type":"invalid_request_error","message":"prompt is too long: 9 > 8"}}"#,
            "the conversation is too long for the model",
        ),
        (
            "400 Bad Request",
            r#"{"error":{"type":"exceed_context_size_error","message":"the request is large"}}"#,
            "the conversation is too long for the model",
        ),
        (
            "200 OK",
            "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"refusal\"}}\n\n",
            "the model refuses this request",
        ),
        (
            "200 OK",
            "data: {\"type\":\"error\",\"error\":{\"message\":\"Overloaded\"}}\n\n",
            "the online model failed: Overloaded",
        ),
        (
            "200 OK",
            "data: {\"type\":\"ping\"}\n\n",
            "the online model stopped before the end of its answer",
        ),
    ];
    let own = transcript(vec![Message::Person("Extend".into())]);
    for (status, body, reason) in cases {
        let service = serve(vec![(status, body.to_string())]);
        let (reply, _) = ask(&mut talk(Service::Claude, &service.address), &own);
        assert_eq!(reply.unwrap_err().to_string(), reason);
    }
}

#[test]
fn a_stop_closes_the_link_of_a_silent_service() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let stop = Stop::default();
    let other = stop.clone();
    let service = std::thread::spawn(move || {
        let (mut link, _) = listener.accept().unwrap();
        read(&mut link);
        link.write_all(b"HTTP/1.1 200 OK\r\n\r\ndata: {\"type\":\"ping\"}\n\n")
            .unwrap();
        other.stop();
        link.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        // Zero byte, or an error of the link: the other side left.
        let end = link.read(&mut [0; 8]);
        end.map_or_else(
            |error| error.kind() == std::io::ErrorKind::ConnectionReset,
            |size| size == 0,
        )
    });
    let start = Instant::now();
    let own = transcript(vec![Message::Person("Extend".into())]);
    let mut talk = talk(Service::Claude, &address);
    let reply = talk.reply(&own, LIMITS, &stop, &mut |_| {}).unwrap();
    assert_eq!(reply.end, End::Stopped);
    assert!(start.elapsed() < Duration::from_secs(2));
    assert!(service.join().unwrap(), "the link stays open");
}

#[test]
fn a_service_without_a_last_word_still_answers() {
    let body = stream(&[
        json!({ "choices": [{ "delta": { "content": "Yes" }, "finish_reason": "stop" }] }),
    ]);
    let service = serve(vec![("200 OK", body.trim_end().to_string())]);
    let own = transcript(vec![Message::Person("Extend".into())]);
    let (reply, _) = ask(&mut talk(Service::OpenAi, &service.address), &own);
    assert_eq!(reply.unwrap().text, "Yes");
}

#[test]
fn an_address_is_safe_or_refused() {
    let of = |own: &str| {
        address(&Online {
            address: Some(own.into()),
            ..Online::default()
        })
    };
    assert_eq!(of("https://a.example/v1/").unwrap(), "https://a.example/v1");
    assert!(of("http://127.0.0.1:11434/v1").is_ok());
    for wrong in [
        "http://a.example",
        "https://api.anthropic.com@a.example",
        "https://a.example?x=",
        "ftp://a.example",
        "a.example",
        "",
    ] {
        assert!(of(wrong).is_err(), "{wrong}");
    }
    assert_eq!(address(&Online::default()).unwrap(), CLAUDE);
}
