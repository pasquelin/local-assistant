//! Everything that an application declares. The engine knows nothing else about it.
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::language::{Language, Translated};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Operation {
    Read,
    Write,
}

/// What makes an action dangerous, told to the person before the approval.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Danger {
    pub effect: String,
    /// Nothing can undo the action.
    #[serde(default)]
    pub is_final: bool,
}

/// One thing that the application can do.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Action {
    pub id: String,
    pub title: String,
    pub operation: Operation,
    /// Values of the action, as a JSON Schema object.
    #[serde(default)]
    pub input: Map<String, Value>,
    /// Longer explanation, read by the search and by the model.
    #[serde(default)]
    pub about: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub danger: Option<Danger>,
}

/// What the words of the screen do not say about an action.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct VocabularyEntry {
    /// Use of the action, in one sentence.
    pub purpose: String,
    /// Synonyms and everyday words, absent from the title.
    pub words: Vec<String>,
    /// Requests that a person would write for this action.
    pub phrases: Vec<String>,
}

/// A list where a name designates an object: members, books.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecordType {
    pub label: Translated,
    /// Read action that searches by name.
    pub action: String,
    /// Value of this action that receives the name.
    pub key: String,
}

/// A page that the assistant can quote.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Document {
    pub title: String,
    pub text: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Application {
    pub name: String,
    /// Who the person is and what they manage, in one sentence.
    pub purpose: Translated,
    pub actions: Vec<Action>,
    pub vocabulary: BTreeMap<Language, BTreeMap<String, VocabularyEntry>>,
    pub records: Vec<RecordType>,
    pub documents: Vec<Document>,
}

impl Application {
    #[must_use]
    pub fn entry(&self, language: Language, action: &str) -> Option<&VocabularyEntry> {
        self.vocabulary.get(&language)?.get(action)
    }

    /// Purpose of the action, or its title.
    #[must_use]
    pub fn purpose_of<'a>(&'a self, language: Language, action: &'a Action) -> &'a str {
        self.entry(language, &action.id)
            .map(|entry| entry.purpose.as_str())
            .filter(|purpose| !purpose.is_empty())
            .unwrap_or(&action.title)
    }

    /// Adds the actions of another source. The first source keeps an identifier already taken.
    pub fn extend(&mut self, actions: impl IntoIterator<Item = Action>) {
        for action in actions {
            if self.actions.iter().all(|known| known.id != action.id) {
                self.actions.push(action);
            }
        }
    }
}
