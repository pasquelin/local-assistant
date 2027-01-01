//! Settings in layers. An empty file is enough: each setting has a default value.
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::language::Language;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Consent {
    Ask,
    Allow,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct Settings {
    /// Absent: language of the system.
    pub language: Option<Language>,
    pub models: Models,
    pub conversation: Conversation,
    pub search: SearchSettings,
    pub approval: ApprovalSettings,
    pub online: Online,
    pub log: LogSettings,
    pub mcp: McpSettings,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct McpSettings {
    /// Another assistant of this computer can use the actions of the application.
    pub serve: bool,
}

/// A file that tells what occurred on this computer. It never leaves it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct LogSettings {
    pub enabled: bool,
    /// Adds the requests, the values and the answers.
    pub exchanges: bool,
    /// Keeps, in another file, all that the local model reads and writes, to train it.
    pub training: bool,
}

/// Format of an online service.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Service {
    #[default]
    Claude,
    /// OpenAI, and the many services that use its format.
    OpenAi,
}

/// A conversation model outside the computer. Used only if `models.conversation` is [`ONLINE`],
/// if the application allows it, and if the person agreed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct Online {
    /// Only the application can give this permission.
    pub allowed: bool,
    pub service: Service,
    /// Absent: the address of Anthropic or of OpenAI.
    pub address: Option<String>,
    pub model: String,
    pub turn_tokens: usize,
}

/// Name of the online model, in the place of a local one.
pub const ONLINE: &str = "online";

impl Default for Online {
    fn default() -> Self {
        Self {
            allowed: false,
            service: Service::Claude,
            address: None,
            model: "claude-opus-5-6".into(),
            turn_tokens: 16_000,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct Models {
    pub conversation: String,
    pub meaning: Option<String>,
    pub ranking: Option<String>,
    /// Absent: data folder of the person.
    pub folder: Option<String>,
    pub lora: Option<Lora>,
}

/// A small addition trained for one application.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Lora {
    pub file: String,
    /// Fingerprint of the file.
    pub sha256: String,
    /// Fingerprint of the model used to train it: another one is refused.
    pub model_sha256: String,
    #[serde(default = "whole")]
    pub scale: f32,
}

fn whole() -> f32 {
    1.0
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct Conversation {
    /// The person finds the conversation again after closing. Its file stays on the computer.
    pub keep: bool,
    pub reasoning_tokens: usize,
    pub context_tokens: u32,
    /// Text written by the model for the whole request, all steps included.
    pub turn_tokens: usize,
    pub instructions: String,
    pub max_calls: usize,
    /// Characters of a tool answer on one page.
    pub tool_answer_length: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct SearchSettings {
    /// Actions shown to the model.
    pub shown: usize,
    /// Actions read a second time, if a ranking model is chosen.
    pub reread: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct ApprovalSettings {
    pub read: Consent,
    /// A dangerous action always asks, whatever this setting.
    pub write: Consent,
}

impl Default for Models {
    fn default() -> Self {
        Self {
            conversation: "qwen3.5-4b".into(),
            meaning: Some("embeddinggemma-2".into()),
            ranking: None,
            folder: None,
            lora: None,
        }
    }
}

impl Default for Conversation {
    fn default() -> Self {
        Self {
            keep: false,
            reasoning_tokens: 100,
            context_tokens: 16_384,
            turn_tokens: 3_000,
            instructions: String::new(),
            max_calls: 12,
            tool_answer_length: 6_000,
        }
    }
}

impl Default for SearchSettings {
    fn default() -> Self {
        Self {
            shown: 6,
            reread: 20,
        }
    }
}

impl Default for ApprovalSettings {
    fn default() -> Self {
        Self {
            read: Consent::Allow,
            write: Consent::Ask,
        }
    }
}

const GROUPS: [&str; 5] = ["models", "conversation", "search", "approval", "online"];
const PERMISSION: &str = "online.allowed";

/// Where a setting comes from, from weakest to strongest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Origin {
    Application,
    Person,
    Command,
}

#[derive(Debug, thiserror::Error)]
pub enum SettingsError {
    #[error("wrong settings: {0}")]
    Wrong(#[from] serde_json::Error),
    #[error("the settings and each group must be an object")]
    NotAnObject,
    #[error("the setting \"{0}\" must be greater than zero")]
    Zero(&'static str),
    #[error("only the application can lock a setting")]
    Lock,
}

#[derive(Clone, Debug)]
pub struct Layered {
    pub settings: Settings,
    /// Layer of each setting that is not the default value.
    pub origins: BTreeMap<String, Origin>,
    /// Locked settings that a stronger layer tried to change.
    pub ignored: Vec<String>,
    locked: Vec<String>,
}

impl Layered {
    /// The application refuses that the person changes this setting.
    pub fn is_locked(&self, path: &str) -> bool {
        is_locked(&self.locked, path)
    }
}

fn is_locked(locked: &[String], path: &str) -> bool {
    locked
        .iter()
        .any(|lock| path == lock || path.starts_with(&format!("{lock}.")))
}

/// Joins the layers. The application can lock settings, with their path: `"locked": ["approval"]`.
pub fn layered(layers: Vec<(Origin, Value)>) -> Result<Layered, SettingsError> {
    let mut layers = layers;
    layers.sort_by_key(|(origin, _)| *origin);
    let mut locked: Vec<String> = Vec::new();
    if layers
        .iter()
        .any(|(origin, _)| *origin == Origin::Application)
    {
        // The person cannot give a permission in the place of the application.
        locked.push(PERMISSION.into());
    }
    let (mut merged, mut origins, mut ignored) = (Map::new(), BTreeMap::new(), Vec::new());
    for (origin, layer) in layers {
        let Value::Object(mut layer) = layer else {
            return Err(SettingsError::NotAnObject);
        };
        let locks: Option<Vec<String>> = layer
            .remove("locked")
            .map(serde_json::from_value)
            .transpose()?;
        if GROUPS
            .iter()
            .any(|name| layer.get(*name).is_some_and(|group| !group.is_object()))
        {
            return Err(SettingsError::NotAnObject);
        }
        for (path, value) in leaves(&layer) {
            if origin != Origin::Application && is_locked(&locked, &path) {
                ignored.push(path);
                continue;
            }
            put(&mut merged, &path, value);
            origins.insert(path, origin);
        }
        match locks {
            Some(_) if origin != Origin::Application => return Err(SettingsError::Lock),
            locks => locked.extend(locks.into_iter().flatten()),
        }
    }
    let settings: Settings = serde_json::from_value(Value::Object(merged))?;
    let Conversation {
        context_tokens,
        turn_tokens,
        max_calls,
        tool_answer_length,
        ..
    } = settings.conversation;
    for (name, value) in [
        ("conversation.contextTokens", context_tokens as usize),
        ("conversation.turnTokens", turn_tokens),
        ("conversation.maxCalls", max_calls),
        ("conversation.toolAnswerLength", tool_answer_length),
        ("search.shown", settings.search.shown),
        ("online.turnTokens", settings.online.turn_tokens),
    ] {
        if value == 0 {
            return Err(SettingsError::Zero(name));
        }
    }
    Ok(Layered {
        settings,
        origins,
        ignored,
        locked,
    })
}

/// Settings of two levels, `models.conversation`. A deeper object is one value.
fn leaves(layer: &Map<String, Value>) -> Vec<(String, Value)> {
    layer
        .iter()
        .flat_map(|(name, value)| match value {
            Value::Object(group) => group
                .iter()
                .map(|(inner, value)| (format!("{name}.{inner}"), value.clone()))
                .collect(),
            _ => vec![(name.clone(), value.clone())],
        })
        .collect()
}

fn put(target: &mut Map<String, Value>, path: &str, value: Value) {
    let Some((group, name)) = path.split_once('.') else {
        target.insert(path.to_string(), value);
        return;
    };
    let group = target
        .entry(group)
        .or_insert_with(|| Value::Object(Map::new()));
    if let Value::Object(group) = group {
        group.insert(name.to_string(), value);
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn an_empty_file_gives_the_default_values() {
        let read = layered(vec![(Origin::Person, json!({}))]).unwrap();
        assert_eq!(read.settings, Settings::default());
        assert!(read.origins.is_empty());
    }

    #[test]
    fn the_strongest_layer_wins_except_on_a_lock() {
        let read = layered(vec![
            (
                Origin::Command,
                json!({ "approval": { "write": "allow" }, "language": "fr" }),
            ),
            (
                Origin::Application,
                json!({ "locked": ["approval"], "search": { "shown": 3 } }),
            ),
            (Origin::Person, json!({ "search": { "shown": 4 } })),
        ])
        .unwrap();
        assert_eq!(read.settings.search.shown, 4);
        assert_eq!(read.settings.language, Some(Language::Fr));
        assert_eq!(read.settings.approval.write, Consent::Ask);
        assert_eq!(read.ignored, ["approval.write"]);
        assert_eq!(read.origins["search.shown"], Origin::Person);
    }

    #[test]
    fn refuses_a_wrong_setting() {
        for layer in [
            json!([]),
            json!({ "colour": "red" }),
            // Without this refusal, a list would pass over the lock of a single setting.
            json!({ "models": ["a", null, null, "/other", null] }),
            json!({ "search": { "shown": 0 } }),
            json!({ "locked": ["approval"] }),
        ] {
            assert!(
                layered(vec![(Origin::Person, layer.clone())]).is_err(),
                "{layer}"
            );
        }
    }
}
