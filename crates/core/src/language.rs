use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Language of the rules, the tools and the answers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    En,
    Fr,
}

impl Language {
    /// Reads a system name such as `fr_FR.UTF-8`. An unknown language gives English.
    #[must_use]
    pub fn from_locale(locale: &str) -> Self {
        if locale.to_lowercase().starts_with("fr") {
            Self::Fr
        } else {
            Self::En
        }
    }
}

/// One text per language. A missing language falls back to another one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Translated(pub BTreeMap<Language, String>);

impl Translated {
    #[must_use]
    pub fn get(&self, language: Language) -> &str {
        self.0
            .get(&language)
            .or_else(|| self.0.values().next())
            .map_or("", String::as_str)
    }
}
