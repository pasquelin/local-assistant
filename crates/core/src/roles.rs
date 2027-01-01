//! What the engine asks of a model, whatever the library or the service behind it.
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Stops a request from another thread.
#[derive(Clone, Debug, Default)]
pub struct Stop(Arc<AtomicBool>);

impl Stop {
    pub fn stop(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    #[must_use]
    pub fn is_stopped(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ModelError {
    /// The conversation does not fit in the memory of the model.
    #[error("the conversation is too long for the model")]
    Full,
    /// The model does not want to answer this request.
    #[error("the model refuses this request")]
    Refused,
    #[error("{0}")]
    Other(String),
}

/// A tool shown to the model, with its values as a JSON Schema.
#[derive(Clone, Debug, PartialEq)]
pub struct ToolCard {
    pub name: String,
    pub about: String,
    pub input: Value,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Call {
    pub tool: String,
    pub values: Value,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Message {
    Person(String),
    Assistant {
        text: String,
        calls: Vec<Call>,
    },
    /// Answer of a tool, for the call of the same rank in the message before.
    Tool {
        name: String,
        text: String,
    },
}

/// All that the model reads. Messages are only added, until `epoch` changes: a model can then
/// keep what it has already read.
#[derive(Debug, Default)]
pub struct Transcript {
    pub rules: String,
    pub tools: Vec<ToolCard>,
    pub messages: Vec<Message>,
    pub epoch: u64,
}

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Reasoning allowed before the answer; 0 removes it.
    pub reasoning_tokens: usize,
    /// Reasoning and answer together.
    pub tokens: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    Finished,
    /// The limit cut the text. A cut call must never be executed.
    Cut,
    Stopped,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Reply {
    /// What the model says to the person, without reasoning or call.
    pub text: String,
    /// Each call, or the reason why it cannot be read.
    pub calls: Vec<Result<Call, String>>,
    pub end: End,
    /// Tokens written, reasoning included.
    pub tokens: usize,
}

/// A conversation model that is not on the computer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OnlineUse {
    /// The service that receives the conversation.
    pub address: String,
    pub model: String,
    /// Text that the service can write for a whole request, reasoning included.
    pub turn_tokens: usize,
}

/// The conversation model.
pub trait Talk {
    /// Where the conversation goes, if it leaves the computer.
    fn online(&self) -> Option<OnlineUse> {
        None
    }

    /// Reads the rules and the tools in advance, so that the first answer comes sooner.
    fn prepare(&mut self, _: &Transcript) -> Result<(), ModelError> {
        Ok(())
    }

    /// Writes the next message. `on_text` receives the visible text, piece by piece.
    fn reply(
        &mut self,
        transcript: &Transcript,
        limits: Limits,
        stop: &Stop,
        on_text: &mut dyn FnMut(&str),
    ) -> Result<Reply, ModelError>;
}

/// The two ways to compare a text with a request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Use {
    /// A card that describes an action or a document.
    Card,
    /// A sentence that a person would write.
    Phrase,
}

#[derive(Clone, Copy, Debug)]
pub enum Input<'a> {
    Request(&'a str),
    Text { title: &'a str, text: &'a str },
}

/// The model that compares meaning. Vectors have a length of 1.
pub trait Meaning {
    fn vectors(&mut self, usage: Use, inputs: &[Input]) -> Result<Vec<Vec<f32>>, ModelError>;
}

/// The model that reads the first results again.
pub trait Rank {
    fn scores(&mut self, request: &str, texts: &[String]) -> Result<Vec<f32>, ModelError>;
}
