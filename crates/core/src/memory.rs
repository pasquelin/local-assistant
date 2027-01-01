//! Identifiers already read, and the name that each one carries.
use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::values::plain;

const NAMES: [&str; 4] = ["name", "title", "label", "fullName"];

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Memory {
    known: HashSet<String>,
    /// `None`: two objects of different types share this identifier.
    names: HashMap<String, Option<String>>,
}

pub fn is_uuid(text: &str) -> bool {
    let parts: Vec<_> = text.split('-').collect();
    parts.iter().map(|part| part.len()).eq([8, 4, 4, 4, 12])
        && parts
            .iter()
            .all(|part| part.bytes().all(|letter| letter.is_ascii_hexdigit()))
}

/// `id`, `bookId`, `book_uuid`, `memberIds`: this value designates an object.
pub fn is_identifier(name: &str) -> bool {
    let name = name.strip_suffix('s').unwrap_or(name);
    matches!(name, "id" | "uuid")
        || ["Id", "ID", "_id", "Uuid", "UUID", "_uuid"]
            .iter()
            .any(|end| name.ends_with(end))
}

impl Memory {
    /// Keeps what a text contains: answer of a tool, or words of the person.
    pub fn learn(&mut self, text: &str) {
        if let Ok(value) = serde_json::from_str(text) {
            self.learn_value(&value);
        }
        let words = text.split(|letter: char| !(letter.is_alphanumeric() || "-_".contains(letter)));
        self.known
            .extend(words.filter(|word| !word.is_empty()).map(str::to_lowercase));
    }

    fn learn_value(&mut self, value: &Value) {
        match value {
            Value::Object(values) => {
                let id = values
                    .iter()
                    .find(|(name, _)| matches!(name.as_str(), "id" | "uuid"));
                let name = NAMES.iter().find_map(|name| values.get(*name)?.as_str());
                if let (Some((_, id)), Some(name)) = (id, name) {
                    let known = self.names.entry(plain(id).to_lowercase());
                    let own = known.or_insert_with(|| Some(name.to_string()));
                    if own.as_deref() != Some(name) {
                        // A renamed object keeps its UUID; a short identifier can be another object.
                        *own = is_uuid(&plain(id)).then(|| name.to_string());
                    }
                }
                values.values().for_each(|inner| self.learn_value(inner));
            }
            Value::Array(items) => items.iter().for_each(|item| self.learn_value(item)),
            // An identifier can contain spaces or punctuation: it is also kept whole.
            Value::String(text) => {
                self.known.insert(text.to_lowercase());
            }
            _ => {}
        }
    }

    /// Name of an identifier, if a text gave it. A plain number has none: the book 7 and the
    /// member 7 can both exist, and a card must never show the wrong one.
    pub fn name_of(&self, id: &str) -> Option<&str> {
        if id.bytes().all(|letter| letter.is_ascii_digit()) {
            return None;
        }
        self.names.get(&id.to_lowercase())?.as_deref()
    }

    /// First identifier that no text gave: a model can invent one.
    pub fn invented(&self, values: &Value) -> Option<String> {
        self.invented_in("", values)
    }

    fn invented_in(&self, name: &str, value: &Value) -> Option<String> {
        match value {
            Value::Object(values) => values
                .iter()
                .find_map(|(name, inner)| self.invented_in(name, inner)),
            Value::Array(items) => items.iter().find_map(|item| self.invented_in(name, item)),
            Value::String(_) | Value::Number(_) => {
                let text = plain(value);
                let designates = is_identifier(name) || is_uuid(&text);
                (designates && !self.known.contains(&text.to_lowercase())).then_some(text)
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const ID: &str = "3f2b8c1e-0000-4000-8000-1234567890ab";

    #[test]
    fn knows_only_the_identifiers_it_read() {
        let mut memory = Memory::default();
        memory.learn(
            &json!({ "items": [{ "id": ID, "name": "Marie" }, { "id": "b-7", "title": "Dune" }] })
                .to_string(),
        );
        assert_eq!(memory.name_of(&ID.to_uppercase()), Some("Marie"));
        assert_eq!(memory.name_of("b-7"), Some("Dune"));
        assert_eq!(
            memory.invented(&json!({ "memberId": ID, "bookId": "b-7", "days": 99 })),
            None
        );
        assert_eq!(
            memory.invented(&json!({ "input": { "bookIds": [8] } })),
            Some("8".into())
        );
        let other = ID.replace('3', "4");
        assert_eq!(memory.invented(&json!({ "whatever": other })), Some(other));
    }

    #[test]
    fn gives_no_name_when_two_objects_share_an_identifier() {
        let mut memory = Memory::default();
        memory.learn(r#"[{"id":"7a","name":"Marie"}]"#);
        memory.learn(r#"[{"id":"7a","title":"Dune"}]"#);
        assert_eq!(memory.name_of("7a"), None);
        memory.learn(r#"[{"id":8,"title":"Emma"}]"#);
        assert_eq!(memory.name_of("8"), None);
        for name in ["Marie", "Marie Durand"] {
            memory.learn(&json!({ "id": ID, "name": name }).to_string());
        }
        assert_eq!(memory.name_of(ID), Some("Marie Durand"));
    }

    #[test]
    fn accepts_an_identifier_given_by_the_person() {
        let mut memory = Memory::default();
        memory.learn("Delete the book B-12, please");
        assert_eq!(memory.invented(&json!({ "bookId": "B-12" })), None);
    }
}
