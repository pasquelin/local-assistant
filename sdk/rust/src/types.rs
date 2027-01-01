use std::{collections::BTreeMap, path::PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// The values of an action, as JSON.
pub type Values = Map<String, Value>;

/// The same text in each language.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Translated {
    pub en: String,
    pub fr: String,
}

/// No default: a forgotten `Write` would remove the approval.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Operation {
    Read,
    /// Asks for the approval of the person.
    Write,
}

/// Always asks for approval, whatever the settings.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[serde(deny_unknown_fields)]
pub struct Danger {
    pub effect: String,
    #[serde(default)]
    pub is_final: bool,
}

/// What the assistant can do in the application.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Action {
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub about: Option<String>,
    pub operation: Operation,
    /// JSON Schema of the values.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub danger: Option<Danger>,
}

/// Words and sentences of the persons, for one action. They improve the search a lot.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[serde(deny_unknown_fields)]
pub struct VocabularyEntry {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub purpose: Option<String>,
    pub words: Vec<String>,
    pub phrases: Vec<String>,
}

/// A type that the person names: the assistant finds it with this read action.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Record {
    pub label: Translated,
    pub action: String,
    pub key: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Document {
    pub title: String,
    pub text: String,
}

/// The application, as the assistant knows it. A field with a wrong name is an error, never ignored.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[serde(deny_unknown_fields)]
pub struct Application {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub purpose: Option<Translated>,
    pub actions: Vec<Action>,
    /// By language, then by identifier of the action.
    pub vocabulary: BTreeMap<String, BTreeMap<String, VocabularyEntry>>,
    pub records: Vec<Record>,
    pub documents: Vec<Document>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Line {
    pub label: String,
    pub value: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Field {
    pub name: String,
    pub label: String,
    pub value: Value,
    pub schema: Values,
}

/// What the person reads before a change.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Approval {
    pub id: String,
    pub action: String,
    pub effect: String,
    pub is_final: bool,
    /// Already made once for the same request: only a person can want it again.
    pub is_repeated: bool,
    /// Values to read.
    pub lines: Vec<Line>,
    /// Values that the person can correct.
    pub fields: Vec<Field>,
}

/// Without choices, the person writes. With `is_multiple`, they can take several choices.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Question {
    pub question: String,
    pub choices: Vec<String>,
    pub is_multiple: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Conversation,
    Meaning,
    Ranking,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Model {
    pub id: String,
    pub role: Role,
    pub name: String,
    pub publisher: String,
    pub license: String,
    pub bytes: u64,
    pub is_present: bool,
    pub is_chosen: bool,
    /// Service that receives the conversation. Absent: the model is on the computer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub online: Option<String>,
}

/// What the person must know before they agree to use an online model.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OnlineWarning {
    pub address: String,
    pub model: String,
    pub text: String,
    /// A key is already in the protected storage of the system.
    pub has_key: bool,
}

/// A conversation that the person keeps on this computer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Conversation {
    pub id: String,
    pub title: String,
    /// Date and time, ISO 8601.
    pub changed: String,
}

/// The bytes already present of a download.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Progress {
    pub id: String,
    pub present: u64,
    pub bytes: u64,
}

/// What occurs during a request.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Event {
    Text {
        text: String,
    },
    Started {
        id: String,
        title: String,
        is_change: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        action: Option<String>,
        #[serde(default)]
        values: Value,
    },
    Ended {
        id: String,
        is_done: bool,
    },
    /// The memory was full: this number of old messages is forgotten. Tell the person.
    Forgotten {
        count: u64,
    },
    /// The last answer is not in the file of the conversation. Tell the person.
    NotKept {
        reason: String,
    },
    /// A former request, while a kept conversation opens again.
    Person {
        text: String,
    },
    /// The conversation leaves the computer for this request. Always show it.
    Online {
        address: String,
        model: String,
    },
}

/// How a request ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Outcome {
    Done,
    Stopped,
    /// The request needed more steps than the settings allow.
    TooLong,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum McpServer {
    Command {
        name: String,
        command: String,
        #[serde(default)]
        args: Vec<String>,
        #[serde(default)]
        env: BTreeMap<String, String>,
    },
    Http {
        name: String,
        url: String,
        #[serde(default)]
        headers: BTreeMap<String, String>,
    },
}

#[derive(Clone, Debug, Default)]
pub struct Options {
    /// Path of the `local-assistant` program.
    pub program: PathBuf,
    pub application: Application,
    /// Settings of the application. `locked` prevents the person from changing some.
    pub settings: Option<Value>,
    pub mcp_servers: Vec<McpServer>,
}
