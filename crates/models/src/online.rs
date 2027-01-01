//! A conversation model behind a service on the network. Only the conversation leaves the computer.
use std::{collections::BTreeMap, time::Duration};

use local_assistant_core::{
    ModelError,
    roles::{Call, End, Limits, Message, OnlineUse, Reply, Stop, Talk, Transcript},
    settings::{Online, Service},
};
use reqwest::{Client, RequestBuilder, redirect};
use serde_json::{Value, json};
use tokio::runtime::Handle;

use crate::stopped;

const CLAUDE: &str = "https://api.anthropic.com";
const CLAUDE_VERSION: &str = "2026-10-21";
const OPENAI: &str = "https://api.openai.com/v1";
/// A service can think for a long time without a word.
const SILENCE: Duration = Duration::from_secs(300);
/// Long enough between two steps of one request.
const KEPT_LINK: Duration = Duration::from_secs(15);
const LAST_PIECE: Duration = Duration::from_millis(200);
const MOST_BYTES: usize = 64 * 1024 * 1024;
/// Between the answers of the tools and a new request: a service can refuse one after the other.
const NO_ANSWER: &str = "(no answer)";

/// Address of the service, checked. The key and the conversation never travel in clear text.
pub fn address(online: &Online) -> Result<String, ModelError> {
    let own = online.address.as_deref().unwrap_or(match online.service {
        Service::Claude => CLAUDE,
        Service::OpenAi => OPENAI,
    });
    let own = own.trim_end_matches('/');
    let wrong = || ModelError::Other("the address of the online model is wrong".into());
    let url: reqwest::Url = own.parse().map_err(|_| wrong())?;
    let host = url.host_str().ok_or_else(wrong)?;
    let is_here = ["localhost", "127.0.0.1", "[::1]"].contains(&host);
    // A name before "@" can make another service look like a known one.
    let is_clear = !own.contains(['@', '?', '#']) && !own.chars().any(char::is_whitespace);
    match url.scheme() {
        "https" if is_clear => Ok(own.to_string()),
        "http" if is_clear && is_here => Ok(own.to_string()),
        "http" if is_clear => Err(ModelError::Other(
            "the address of the online model must start with https".into(),
        )),
        _ => Err(wrong()),
    }
}

type Permit = Box<dyn Fn() -> Result<(), ModelError> + Send>;

pub struct OnlineTalk {
    service: Service,
    address: String,
    model: String,
    key: Option<String>,
    turn_tokens: usize,
    client: Client,
    /// The links stay open there between two messages.
    runtime: Handle,
    /// Called before each message: the person can withdraw their agreement at any time.
    permit: Permit,
    /// Messages of Claude as it wrote them, by rank: its reasoning is signed, and goes back unchanged.
    written: BTreeMap<usize, Value>,
    epoch: u64,
}

impl OnlineTalk {
    pub fn new(
        online: &Online,
        key: Option<String>,
        permit: Permit,
        runtime: Handle,
    ) -> Result<Self, ModelError> {
        let address = address(online)?;
        let mut client = Client::builder()
            // Another address would receive the key and the conversation.
            .redirect(redirect::Policy::none())
            // After a change of network, an older link can be dead without a word.
            .pool_idle_timeout(KEPT_LINK)
            .connect_timeout(Duration::from_secs(20));
        if address.starts_with("http://") {
            // A proxy of the network would read a conversation that stays on this computer.
            client = client.no_proxy();
        }
        Ok(Self {
            service: online.service,
            address,
            runtime,
            model: online.model.clone(),
            key,
            turn_tokens: online.turn_tokens,
            client: client
                .build()
                .map_err(|error| ModelError::Other(error.to_string()))?,
            permit,
            written: BTreeMap::new(),
            epoch: 0,
        })
    }

    fn request(&self, transcript: &Transcript, tokens: usize) -> RequestBuilder {
        let tokens = tokens.max(1);
        match self.service {
            Service::Claude => {
                let mut request = self
                    .client
                    .post(format!("{}/v1/messages", self.address))
                    .header("anthropic-version", CLAUDE_VERSION);
                if let Some(key) = &self.key {
                    request = request.header("x-api-key", key);
                }
                let body = json!({
                    "model": self.model,
                    "max_tokens": tokens,
                    "stream": true,
                    // The next steps read the same beginning again: it costs less.
                    "cache_control": { "type": "ephemeral" },
                    "system": transcript.rules,
                    "tools": transcript.tools.iter().map(|tool| json!({
                        "name": tool.name, "description": tool.about, "input_schema": tool.input,
                    })).collect::<Value>(),
                    "messages": claude_messages(transcript, &self.written),
                });
                request.body(body.to_string())
            }
            Service::OpenAi => {
                let mut request = self
                    .client
                    .post(format!("{}/chat/completions", self.address));
                if let Some(key) = &self.key {
                    request = request.header("authorization", format!("Bearer {key}"));
                }
                let mut body = json!({
                    "model": self.model,
                    "stream": true,
                    "stream_options": { "include_usage": true },
                    "messages": openai_messages(transcript),
                });
                // OpenAI refuses the old name; the other services often know only this one.
                let limit = if self.address == OPENAI {
                    "max_completion_tokens"
                } else {
                    "max_tokens"
                };
                body[limit] = tokens.into();
                // An empty list is refused.
                if !transcript.tools.is_empty() {
                    body["tools"] = transcript
                        .tools
                        .iter()
                        .map(|tool| {
                            json!({ "type": "function", "function": {
                                "name": tool.name, "description": tool.about, "parameters": tool.input,
                            }})
                        })
                        .collect();
                }
                request.body(body.to_string())
            }
        }
    }
}

impl Talk for OnlineTalk {
    fn online(&self) -> Option<OnlineUse> {
        Some(OnlineUse {
            address: self.address.clone(),
            model: self.model.clone(),
            turn_tokens: self.turn_tokens,
        })
    }

    fn reply(
        &mut self,
        transcript: &Transcript,
        limits: Limits,
        stop: &Stop,
        on_text: &mut dyn FnMut(&str),
    ) -> Result<Reply, ModelError> {
        if transcript.epoch != self.epoch {
            self.written.clear();
            self.epoch = transcript.epoch;
        }
        (self.permit)()?;
        let request = self.request(transcript, limits.tokens);
        let mut answer: Box<dyn Answer> = match self.service {
            Service::Claude => Box::<ClaudeAnswer>::default(),
            Service::OpenAi => Box::<OpenAiAnswer>::default(),
        };
        let mut read = |message: &Value| answer.read(message, on_text);
        // The requests of the engine wait: each one has its own thread already.
        let is_whole = self.runtime.block_on(async {
            tokio::select! {
                biased;
                // The link closes with the other branch: the service stops writing.
                () = stopped(stop) => Ok(false),
                done = receive(request, &mut read) => done.map(|()| true),
            }
        })?;
        let (mut reply, written) = answer.end();
        if !is_whole {
            reply.end = End::Stopped;
        }
        match written {
            Some(written) if reply.end == End::Finished => {
                self.written.insert(transcript.messages.len(), written);
            }
            Some(_) => self.written.clear(),
            None => {}
        }
        Ok(reply)
    }
}

async fn in_time<T>(
    work: impl Future<Output = Result<T, reqwest::Error>>,
) -> Result<T, ModelError> {
    match tokio::time::timeout(SILENCE, work).await {
        Ok(Ok(done)) => Ok(done),
        Ok(Err(error)) if error.is_connect() => Err(ModelError::Other(format!(
            "the online model cannot be reached: {error}"
        ))),
        Ok(Err(error)) => Err(ModelError::Other(format!(
            "the online model stopped: {error}"
        ))),
        Err(_) => Err(ModelError::Other("the online model does not answer".into())),
    }
}

/// Gives each message to `read`, until it says that the answer is whole.
async fn receive(
    request: RequestBuilder,
    read: &mut dyn FnMut(&Value) -> Result<bool, ModelError>,
) -> Result<(), ModelError> {
    let request = request.header("content-type", "application/json");
    let mut response = in_time(request.send()).await?;
    let status = response.status().as_u16();
    let (mut waiting, mut count) = (Vec::new(), 0);
    while let Some(piece) = in_time(response.chunk()).await? {
        count += piece.len();
        if count > MOST_BYTES {
            return Err(ModelError::Other(
                "the answer of the online model is too long".into(),
            ));
        }
        waiting.extend_from_slice(&piece);
        while let (200, Some(end)) = (status, waiting.iter().position(|letter| *letter == b'\n')) {
            let line: Vec<_> = waiting.drain(..=end).collect();
            if let Some(message) = message(&String::from_utf8_lossy(&line))?
                && read(&message)?
            {
                // A link read to its end serves the next message.
                let end = async { while let Ok(Some(_)) = response.chunk().await {} };
                let _ = tokio::time::timeout(LAST_PIECE, end).await;
                return Ok(());
            }
        }
    }
    let rest = String::from_utf8_lossy(&waiting);
    if status != 200 {
        return Err(refusal(status, &rest));
    }
    // Some services say nothing at the end.
    let last = message(&rest)?;
    if last.map_or(Ok(false), |last| read(&last))? || read(&Value::Null)? {
        return Ok(());
    }
    Err(cut())
}

/// `null`: the mark of the end.
fn message(line: &str) -> Result<Option<Value>, ModelError> {
    // The other lines repeat the name of the message, or keep the link open.
    let Some(data) = line.strip_prefix("data:").map(str::trim) else {
        return Ok(None);
    };
    if data == "[DONE]" {
        return Ok(Some(Value::Null));
    }
    let read = serde_json::from_str(data)
        .map_err(|_| ModelError::Other("the online model sent an unreadable answer".into()));
    read.map(Some)
}

fn cut() -> ModelError {
    ModelError::Other("the online model stopped before the end of its answer".into())
}

/// The reason of a service, without what it says of the key.
fn refusal(status: u16, text: &str) -> ModelError {
    let body: Value = serde_json::from_str(text).unwrap_or_default();
    let error = &body["error"];
    let reason = error["message"].as_str().or(error.as_str()).unwrap_or("");
    let is_full = status == 413
        || error["code"] == "context_length_exceeded"
        || error["type"] == "exceed_context_size_error"
        || [
            "too long",
            "maximum context length",
            "context window",
            "context size",
        ]
        .iter()
        .any(|sign| reason.contains(sign));
    ModelError::Other(match status {
        400 | 413 if is_full => return ModelError::Full,
        401 | 403 => "the online model refused the key: withdraw the agreement, then give \
                      another key"
            .into(),
        429 => "the online model received too many requests, or the account has no credit".into(),
        300..=399 => "the online model moved to another address".into(),
        _ if reason.is_empty() => format!("the online model refused the request ({status})"),
        _ => format!("the online model refused the request ({status}): {reason}"),
    })
}

fn failure(error: &Value) -> ModelError {
    let reason = error["message"].as_str().unwrap_or("unknown error");
    ModelError::Other(format!("the online model failed: {reason}"))
}

/// What a service writes, in its own format.
trait Answer {
    /// `true` when the answer is whole.
    fn read(&mut self, message: &Value, on_text: &mut dyn FnMut(&str)) -> Result<bool, ModelError>;
    /// The answer, and its message in the format of the service if it must go back unchanged.
    fn end(self: Box<Self>) -> (Reply, Option<Value>);
}

fn call(tool: &str, values: &str) -> Result<Call, String> {
    let values = if values.trim().is_empty() {
        "{}"
    } else {
        values
    };
    match serde_json::from_str(values) {
        Ok(values @ Value::Object(_)) => Ok(Call {
            tool: tool.to_string(),
            values,
        }),
        Ok(_) => Err("the values must be an object".into()),
        Err(error) => Err(format!("the values are not JSON: {error}")),
    }
}

fn text_of(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

fn add(block: &mut Value, name: &str, text: &str) {
    let whole = format!("{}{text}", text_of(&block[name]));
    block[name] = whole.into();
}

#[derive(Default)]
struct ClaudeAnswer {
    /// Each block, with the text of its values.
    blocks: BTreeMap<u64, (Value, String)>,
    end: Option<End>,
    tokens: usize,
}

impl Answer for ClaudeAnswer {
    fn read(&mut self, message: &Value, on_text: &mut dyn FnMut(&str)) -> Result<bool, ModelError> {
        let index = message["index"].as_u64().unwrap_or_default();
        match text_of(&message["type"]) {
            "content_block_start" => {
                let block = message["content_block"].clone();
                let text = text_of(&block["text"]);
                if block["type"] == "text" && !text.is_empty() {
                    on_text(text);
                }
                self.blocks.insert(index, (block, String::new()));
            }
            "content_block_delta" => {
                let delta = &message["delta"];
                let Some((block, values)) = self.blocks.get_mut(&index) else {
                    return Ok(false);
                };
                match text_of(&delta["type"]) {
                    "text_delta" => {
                        add(block, "text", text_of(&delta["text"]));
                        on_text(text_of(&delta["text"]));
                    }
                    "input_json_delta" => values.push_str(text_of(&delta["partial_json"])),
                    "thinking_delta" => add(block, "thinking", text_of(&delta["thinking"])),
                    "signature_delta" => add(block, "signature", text_of(&delta["signature"])),
                    _ => {}
                }
            }
            "message_delta" => {
                if let Some(tokens) = message["usage"]["output_tokens"].as_u64() {
                    self.tokens = usize::try_from(tokens).unwrap_or(usize::MAX);
                }
                match message["delta"]["stop_reason"].as_str() {
                    None => {}
                    Some("end_turn" | "tool_use" | "stop_sequence") => {
                        self.end = Some(End::Finished);
                    }
                    Some("refusal") => {
                        return Err(ModelError::Refused);
                    }
                    // A limit, or a reason of a later version: a cut call never runs.
                    Some(_) => self.end = Some(End::Cut),
                }
            }
            "message_stop" => return Ok(true),
            "error" => return Err(failure(&message["error"])),
            _ => {}
        }
        Ok(false)
    }

    fn end(self: Box<Self>) -> (Reply, Option<Value>) {
        let (mut text, mut calls, mut written) = (String::new(), Vec::new(), Vec::new());
        for (mut block, values) in self.blocks.into_values() {
            match text_of(&block["type"]) {
                "text" => {
                    let own = text_of(&block["text"]);
                    // An empty text is refused when it goes back.
                    if own.trim().is_empty() {
                        continue;
                    }
                    text.push_str(own);
                }
                "tool_use" => {
                    // The values can come whole, at the start of the block.
                    let values = if values.is_empty() {
                        block["input"].to_string()
                    } else {
                        values
                    };
                    let own = call(text_of(&block["name"]), &values);
                    block["input"] = own
                        .as_ref()
                        .map_or_else(|_| json!({}), |own| own.values.clone());
                    calls.push(own);
                }
                _ => {}
            }
            written.push(block);
        }
        let has_words = !text.is_empty() || !calls.is_empty();
        let reply = Reply {
            text: text.trim().to_string(),
            calls,
            end: self.end.unwrap_or(End::Cut),
            tokens: self.tokens,
        };
        (reply, has_words.then(|| written.into()))
    }
}

#[derive(Default)]
struct OpenAiAnswer {
    text: String,
    /// Name and values of each call, by rank.
    calls: BTreeMap<u64, (String, String)>,
    end: Option<End>,
    tokens: Option<u64>,
}

impl Answer for OpenAiAnswer {
    fn read(&mut self, message: &Value, on_text: &mut dyn FnMut(&str)) -> Result<bool, ModelError> {
        // The mark of the end.
        if message.is_null() {
            return self.end.map(|_| true).ok_or_else(cut);
        }
        if message["error"].is_object() {
            return Err(failure(&message["error"]));
        }
        if let Some(tokens) = message["usage"]["completion_tokens"].as_u64() {
            self.tokens = Some(tokens);
        }
        let choice = &message["choices"][0];
        let delta = &choice["delta"];
        if let Some(text) = delta["content"].as_str().filter(|text| !text.is_empty()) {
            self.text.push_str(text);
            on_text(text);
        }
        for part in delta["tool_calls"].as_array().into_iter().flatten() {
            let last = self.calls.keys().next_back().copied();
            // Some services give no rank: an identifier then starts a new call.
            let index = part["index"].as_u64().unwrap_or_else(|| {
                let is_new = part["id"].is_string();
                last.map_or(0, |last| last + u64::from(is_new))
            });
            let (name, values) = self.calls.entry(index).or_default();
            name.push_str(text_of(&part["function"]["name"]));
            values.push_str(text_of(&part["function"]["arguments"]));
        }
        match choice["finish_reason"].as_str() {
            None => {}
            Some("stop" | "tool_calls") => self.end = Some(End::Finished),
            Some("content_filter") => {
                return Err(ModelError::Refused);
            }
            Some(_) => self.end = Some(End::Cut),
        }
        Ok(false)
    }

    fn end(self: Box<Self>) -> (Reply, Option<Value>) {
        let length: usize = self.calls.values().map(|(_, values)| values.len()).sum();
        let tokens = self.tokens.and_then(|tokens| usize::try_from(tokens).ok());
        let reply = Reply {
            // Not counted by the service: about four letters for each token.
            tokens: tokens.unwrap_or((self.text.len() + length) / 4 + 1),
            text: self.text.trim().to_string(),
            calls: self
                .calls
                .into_values()
                .map(|(name, values)| call(&name, &values))
                .collect(),
            end: self.end.unwrap_or(End::Cut),
        };
        (reply, None)
    }
}

/// One step of the conversation: a tool never speaks alone.
enum Step<'a> {
    Person(&'a str),
    Assistant {
        rank: usize,
        text: &'a str,
        calls: &'a [Call],
        /// Name and text of each answer. A call that could not be read has no name.
        answers: Vec<(&'a str, &'a str)>,
    },
}

fn steps(transcript: &Transcript) -> Vec<Step<'_>> {
    let mut steps = Vec::new();
    for (rank, message) in transcript.messages.iter().enumerate() {
        match message {
            Message::Person(text) => steps.push(Step::Person(text)),
            Message::Assistant { text, calls } => steps.push(Step::Assistant {
                rank,
                text,
                calls,
                answers: Vec::new(),
            }),
            Message::Tool { name, text } => match steps.last_mut() {
                Some(Step::Assistant { answers, .. }) => answers.push((name, text)),
                _ => steps.push(Step::Person(text)),
            },
        }
    }
    steps
}

/// One answer for each call, and what answers no call.
fn sorted<'a>(calls: &[Call], answers: &[(&'a str, &'a str)]) -> (Vec<&'a str>, String) {
    let texts = |is_call: bool| -> Vec<&'a str> {
        let own = answers
            .iter()
            .filter(|(name, _)| name.is_empty() != is_call);
        own.map(|(_, text)| *text).collect()
    };
    let (mut own, others) = (texts(true), texts(false));
    own.resize(calls.len(), NO_ANSWER);
    (own, others.join("\n"))
}

fn identifier(rank: usize, call: usize) -> String {
    format!("call_{rank}_{call}")
}

fn claude_messages(transcript: &Transcript, written: &BTreeMap<usize, Value>) -> Value {
    let mut messages = Vec::new();
    let mut after_tools = false;
    for step in steps(transcript) {
        match step {
            Step::Person(text) => {
                if after_tools {
                    messages.push(json!({ "role": "assistant", "content": NO_ANSWER }));
                }
                messages.push(json!({ "role": "user", "content": text }));
                after_tools = false;
            }
            Step::Assistant {
                rank,
                text,
                calls,
                answers,
            } => {
                let (content, ids, texts, others);
                if let Some(own) = written.get(&rank) {
                    ids = own
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|block| block["type"] == "tool_use")
                        .map(|block| text_of(&block["id"]).to_string())
                        .collect::<Vec<_>>();
                    content = own.clone();
                    let mut all: Vec<_> = answers.iter().map(|(_, text)| *text).collect();
                    all.resize(ids.len(), NO_ANSWER);
                    (texts, others) = (all, String::new());
                } else {
                    (texts, others) = sorted(calls, &answers);
                    ids = (0..calls.len())
                        .map(|call| identifier(rank, call))
                        .collect();
                    let text =
                        (!text.trim().is_empty()).then(|| json!({ "type": "text", "text": text }));
                    let calls = calls.iter().zip(&ids).map(|(call, id)| {
                        json!({ "type": "tool_use", "id": id, "name": call.tool, "input": call.values })
                    });
                    content = text.into_iter().chain(calls).collect();
                }
                // An empty message is refused.
                if content.as_array().is_some_and(|blocks| !blocks.is_empty()) {
                    messages.push(json!({ "role": "assistant", "content": content }));
                    after_tools = !ids.is_empty();
                }
                if !ids.is_empty() {
                    let mut results: Vec<_> = ids
                        .iter()
                        .zip(texts)
                        .map(|(id, text)| {
                            json!({ "type": "tool_result", "tool_use_id": id, "content": text })
                        })
                        .collect();
                    if !others.is_empty() {
                        add(&mut results[0], "content", &format!("\n{others}"));
                    }
                    messages.push(json!({ "role": "user", "content": results }));
                } else if !others.is_empty() {
                    messages.push(json!({ "role": "user", "content": others }));
                    after_tools = false;
                }
            }
        }
    }
    messages.into()
}

fn openai_messages(transcript: &Transcript) -> Value {
    let mut messages = vec![json!({ "role": "system", "content": transcript.rules })];
    for step in steps(transcript) {
        match step {
            Step::Person(text) => {
                // Some services refuse a person just after a tool.
                if messages.last().is_some_and(|last| last["role"] == "tool") {
                    messages.push(json!({ "role": "assistant", "content": NO_ANSWER }));
                }
                messages.push(json!({ "role": "user", "content": text }));
            }
            Step::Assistant {
                rank,
                text,
                calls,
                answers,
            } => {
                let (texts, others) = sorted(calls, &answers);
                let mut own = json!({ "role": "assistant", "content": text });
                if !calls.is_empty() {
                    own["tool_calls"] = calls
                        .iter()
                        .enumerate()
                        .map(|(index, call)| {
                            json!({ "type": "function", "id": identifier(rank, index), "function": {
                                "name": call.tool, "arguments": call.values.to_string(),
                            }})
                        })
                        .collect();
                }
                if !text.trim().is_empty() || !calls.is_empty() {
                    messages.push(own);
                }
                for (index, text) in texts.into_iter().enumerate() {
                    messages.push(json!({
                        "role": "tool", "tool_call_id": identifier(rank, index), "content": text,
                    }));
                }
                if !others.is_empty() {
                    messages.push(json!({ "role": "user", "content": others }));
                }
            }
        }
    }
    messages.into()
}

#[cfg(test)]
mod tests;
