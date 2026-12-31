//! The known models. A person can add their own in `models.json`, in the folder of the models.
use std::{fs, io, path::Path};

use serde::{Deserialize, Serialize};

const BUILT_IN: &str = include_str!("catalog.json");
const OWN: &str = "models.json";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Conversation,
    Meaning,
    Ranking,
}

/// How a model of meaning expects its texts. `{title}` and `{text}` receive the values.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Format {
    pub text: String,
    pub request: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Formats {
    pub card: Format,
    pub phrase: Format,
}

impl Default for Formats {
    fn default() -> Self {
        let plain = Format {
            text: "{title}\n{text}".into(),
            request: "{text}".into(),
        };
        Self {
            card: plain.clone(),
            phrase: Format {
                text: "{text}".into(),
                ..plain
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelCard {
    pub id: String,
    pub role: Role,
    pub name: String,
    pub publisher: String,
    pub license: String,
    /// Name of the file, in the folder of the models.
    pub file: String,
    pub url: String,
    pub sha256: String,
    pub bytes: u64,
    #[serde(default)]
    pub formats: Formats,
}

impl ModelCard {
    /// Another file or another format gives other vectors.
    pub fn vectors_key(&self) -> serde_json::Result<String> {
        let formats = serde_json::to_string(&self.formats)?;
        Ok(format!("{} {formats}", self.sha256))
    }
}

#[derive(Debug, thiserror::Error)]
pub enum CatalogError {
    #[error("the list of models cannot be read: {0}")]
    Read(#[from] io::Error),
    #[error("the list of models is wrong: {0}")]
    Wrong(#[from] serde_json::Error),
    #[error("the model {0} has a wrong file name, address or fingerprint")]
    Unsafe(String),
    #[error("unknown model: {0}")]
    Unknown(String),
}

#[derive(Clone, Debug)]
pub struct Catalog(Vec<ModelCard>);

impl Catalog {
    /// The models of the project, then those of the person. The same name replaces the first one.
    pub fn open(folder: &Path) -> Result<Self, CatalogError> {
        let mut models: Vec<ModelCard> = serde_json::from_str(BUILT_IN)?;
        let own: Vec<ModelCard> = match fs::read_to_string(folder.join(OWN)) {
            Ok(text) => serde_json::from_str(&text)?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(error) => return Err(error.into()),
        };
        for model in own {
            if !is_safe(&model) {
                return Err(CatalogError::Unsafe(model.id));
            }
            models.retain(|known| known.id != model.id);
            models.push(model);
        }
        Ok(Self(models))
    }

    #[must_use]
    pub fn models(&self) -> &[ModelCard] {
        &self.0
    }

    pub fn get(&self, id: &str) -> Result<&ModelCard, CatalogError> {
        self.0
            .iter()
            .find(|model| model.id == id)
            .ok_or_else(|| CatalogError::Unknown(id.into()))
    }
}

/// The file stays in the folder, and the download is protected.
fn is_safe(model: &ModelCard) -> bool {
    let is_name = Path::new(&model.file)
        .file_name()
        .is_some_and(|name| name == model.file.as_str());
    is_name
        && !model.file.contains(['/', '\\'])
        && model.url.starts_with("https://")
        && model.sha256.len() == 64
        && model
            .sha256
            .bytes()
            .all(|letter| matches!(letter, b'0'..=b'9' | b'a'..=b'f'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_models_of_the_project_are_safe_and_give_their_licence() {
        let folder = tempfile::tempdir().unwrap();
        let catalog = Catalog::open(folder.path()).unwrap();
        assert!(
            catalog
                .models()
                .iter()
                .all(|model| is_safe(model) && !model.license.is_empty())
        );
        assert!(catalog.get("unknown").is_err());
    }

    #[test]
    fn a_model_of_the_person_replaces_or_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        let mut own = Catalog::open(folder.path()).unwrap().models()[0].clone();
        own.name = "Mine".into();
        fs::write(
            folder.path().join(OWN),
            serde_json::to_string(&[&own]).unwrap(),
        )
        .unwrap();
        assert_eq!(
            Catalog::open(folder.path())
                .unwrap()
                .get(&own.id)
                .unwrap()
                .name,
            "Mine"
        );
        for file in ["../out.gguf", "a/b.gguf", "a\\b.gguf", ""] {
            own.file = file.into();
            fs::write(
                folder.path().join(OWN),
                serde_json::to_string(&[&own]).unwrap(),
            )
            .unwrap();
            assert!(Catalog::open(folder.path()).is_err(), "{file}");
        }
    }
}
