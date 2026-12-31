//! Opens the models chosen in the settings, and joins them to an application.
use std::path::{Path, PathBuf};

use anyhow::bail;
use local_assistant_core::{
    Application, Assistant, Meaning, ModelError, Rank, Settings, Talk,
    conversation::{Closed, Models, SharedMeaning},
};
use local_assistant_models::{
    CachedMeaning, Catalog, LlamaMeaning, LlamaRank, LlamaTalk, LoraFile, ModelCard, Role, Store,
    store::fingerprint,
};

use crate::config::Config;

/// A model chosen in the settings, with its role.
pub fn chosen<'a>(catalog: &'a Catalog, id: &str, role: Role) -> anyhow::Result<&'a ModelCard> {
    let model = catalog.get(id)?;
    if model.role != role {
        bail!("the model {id} has another role");
    }
    Ok(model)
}

pub struct Chosen<'a> {
    pub conversation: &'a ModelCard,
    pub meaning: Option<&'a ModelCard>,
    pub ranking: Option<&'a ModelCard>,
}

impl<'a> Chosen<'a> {
    pub fn new(catalog: &'a Catalog, settings: &Settings) -> anyhow::Result<Self> {
        let own = &settings.models;
        let optional = |id: &Option<String>, role| {
            id.as_deref()
                .map(|id| chosen(catalog, id, role))
                .transpose()
        };
        Ok(Self {
            conversation: chosen(catalog, &own.conversation, Role::Conversation)?,
            meaning: optional(&own.meaning, Role::Meaning)?,
            ranking: optional(&own.ranking, Role::Ranking)?,
        })
    }

    pub fn all(&self) -> impl Iterator<Item = &'a ModelCard> {
        [Some(self.conversation), self.meaning, self.ranking]
            .into_iter()
            .flatten()
    }

    pub fn missing(&self, store: &Store) -> Vec<&'a ModelCard> {
        self.all()
            .filter(|model| !store.is_present(model))
            .collect()
    }
}

/// Opens the conversation model, with its LoRA if the settings give one.
pub fn open_talk(config: &Config, model: &ModelCard) -> anyhow::Result<Box<dyn Talk + Send>> {
    let settings = &config.layered.settings;
    let lora = match &settings.models.lora {
        // Trained for another model, it would only break the sentences.
        Some(lora) if lora.model_sha256 != model.sha256 => {
            bail!("the LoRA was trained for another model than {}", model.id)
        }
        Some(lora) if fingerprint(Path::new(&lora.file))? != lora.sha256 => {
            bail!(
                "the LoRA {} does not have the expected fingerprint",
                lora.file
            )
        }
        Some(lora) => Some(LoraFile {
            path: PathBuf::from(&lora.file),
            scale: lora.scale,
        }),
        None => None,
    };
    let file = config.store.checked(model)?;
    Ok(Box::new(LlamaTalk::open(
        file,
        lora,
        settings.conversation.context_tokens,
    )?))
}

/// The models open on the computer. A new conversation uses them again.
#[derive(Default)]
pub struct Opened {
    pub talk: Option<Box<dyn Talk + Send>>,
    meaning: Option<LlamaMeaning>,
    rank: Option<LlamaRank>,
}

impl Opened {
    /// Opens the models that are not open yet, all at the same time.
    pub fn open(&mut self, config: &Config) -> anyhow::Result<()> {
        let own = Chosen::new(&config.catalog, &config.layered.settings)?;
        let (talk, search) = std::thread::scope(|scope| {
            let talk = &mut self.talk;
            let talk = scope.spawn(|| -> anyhow::Result<()> {
                if talk.is_none() {
                    *talk = Some(open_talk(config, own.conversation)?);
                }
                Ok(())
            });
            let search = open_search(config, &own, &mut self.meaning, &mut self.rank);
            (talk.join(), search)
        });
        search?;
        talk.unwrap_or_else(|_| bail!("the conversation model stopped"))
    }

    /// Gives the models to one conversation.
    pub fn join(&mut self, config: &Config, application: Application) -> anyhow::Result<Assistant> {
        let settings = config.layered.settings.clone();
        let own = Chosen::new(&config.catalog, &settings)?;
        let meaning = own.meaning.zip(self.meaning.clone());
        let models = Models {
            talk: self.talk.take().unwrap_or_else(|| Box::new(Closed)),
            meaning: meaning
                .map(|(model, open)| cached(config, model, &open, &application.name))
                .transpose()?,
            rank: self
                .rank
                .clone()
                .map(|rank| -> Box<dyn Rank + Send> { Box::new(rank) }),
        };
        Ok(Assistant::new(application, settings, models)?)
    }
}

fn open_search(
    config: &Config,
    own: &Chosen,
    meaning: &mut Option<LlamaMeaning>,
    rank: &mut Option<LlamaRank>,
) -> anyhow::Result<()> {
    if let (Some(model), None) = (own.meaning, &meaning) {
        let file = config.store.checked(model)?;
        *meaning = Some(LlamaMeaning::open(file, model.formats.clone())?);
    }
    if let (Some(model), None) = (own.ranking, &rank) {
        *rank = Some(LlamaRank::open(config.store.checked(model)?)?);
    }
    Ok(())
}

/// Each application has its own files of vectors.
fn cached(
    config: &Config,
    model: &ModelCard,
    open: &LlamaMeaning,
    name: &str,
) -> anyhow::Result<SharedMeaning> {
    // Another format gives other vectors.
    let key = format!(
        "{} {}",
        model.sha256,
        serde_json::to_string(&model.formats)?
    );
    let name: String = name
        .chars()
        .map(|letter| {
            if letter.is_alphanumeric() {
                letter
            } else {
                '-'
            }
        })
        .collect();
    let list = |list: &str| -> Box<dyn Meaning + Send> {
        let file = config.cache.join(format!("{name}-{list}"));
        Box::new(CachedMeaning::new(open.clone(), &key, file))
    };
    Ok(SharedMeaning {
        actions: list("actions"),
        documents: list("documents"),
    })
}

/// Opens everything for one conversation.
pub fn open(config: &Config, application: Application) -> anyhow::Result<Assistant> {
    let mut opened = Opened::default();
    opened.open(config)?;
    opened.join(config, application)
}

/// Changes the conversation model. If the new one does not open, the person keeps the former one.
pub fn switch(
    config: &Config,
    assistant: &mut Assistant,
    current: &mut String,
    id: &str,
) -> anyhow::Result<()> {
    let mut open = |id: &str| -> anyhow::Result<()> {
        let model = config.catalog.get(id)?;
        Ok(assistant.switch(|| {
            open_talk(config, model).map_err(|error| ModelError::Other(format!("{error:#}")))
        })?)
    };
    if let Err(error) = open(id) {
        open(current)?;
        return Err(error);
    }
    *current = id.to_string();
    Ok(())
}

/// The conversation models that the person can choose now.
pub fn present(config: &Config) -> impl Iterator<Item = &ModelCard> {
    let models = config.catalog.models().iter();
    models.filter(|model| model.role == Role::Conversation && config.store.is_present(model))
}

/// A search without a conversation model.
pub fn open_only_search(config: &Config, application: Application) -> anyhow::Result<Assistant> {
    let mut opened = Opened::default();
    let own = Chosen::new(&config.catalog, &config.layered.settings)?;
    open_search(config, &own, &mut opened.meaning, &mut opened.rank)?;
    opened.join(config, application)
}

/// Without a description, only MCP servers give actions.
pub fn unnamed() -> Application {
    Application {
        name: "local-assistant".into(),
        ..Application::default()
    }
}
