//! Opens the models chosen in the settings, and joins them to an application.
use std::path::{Path, PathBuf};

use anyhow::bail;
use local_assistant_core::{
    Application, Assistant, Meaning, Rank, Settings, Talk,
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

/// The models of the search: meaning and ranking.
type SearchModels = (Option<SharedMeaning>, Option<Box<dyn Rank + Send>>);

fn open_search(config: &Config, own: &Chosen, name: &str) -> anyhow::Result<SearchModels> {
    let meaning = own
        .meaning
        .map(|model| {
            let open = LlamaMeaning::open(config.store.checked(model)?, model.formats.clone())?;
            // Another format gives other vectors.
            let key = format!(
                "{} {}",
                model.sha256,
                serde_json::to_string(&model.formats)?
            );
            let cached = |list: &str| -> Box<dyn Meaning + Send> {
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
                let file = config.cache.join(format!("{name}-{list}"));
                Box::new(CachedMeaning::new(open.clone(), &key, file))
            };
            anyhow::Ok(SharedMeaning {
                actions: cached("actions"),
                documents: cached("documents"),
            })
        })
        .transpose()?;
    let rank = own
        .ranking
        .map(|model| -> anyhow::Result<Box<dyn Rank + Send>> {
            Ok(Box::new(LlamaRank::open(config.store.checked(model)?)?))
        })
        .transpose()?;
    Ok((meaning, rank))
}

/// Opens everything. The models open at the same time.
pub fn open(config: &Config, application: Application) -> anyhow::Result<Assistant> {
    let settings = config.layered.settings.clone();
    let own = Chosen::new(&config.catalog, &settings)?;
    let name = application.name.clone();
    let (talk, search) = std::thread::scope(|scope| {
        let search = scope.spawn(|| open_search(config, &own, &name));
        (open_talk(config, own.conversation), search.join())
    });
    let Ok(search) = search else {
        bail!("the search models stopped")
    };
    let (meaning, rank) = search?;
    Ok(Assistant::new(
        application,
        settings,
        Models {
            talk: talk?,
            meaning,
            rank,
        },
    )?)
}

/// A search without a conversation model.
pub fn open_only_search(config: &Config, application: Application) -> anyhow::Result<Assistant> {
    let settings = config.layered.settings.clone();
    let own = Chosen::new(&config.catalog, &settings)?;
    let (meaning, rank) = open_search(config, &own, &application.name)?;
    let models = Models {
        talk: Box::new(Closed),
        meaning,
        rank,
    };
    Ok(Assistant::new(application, settings, models)?)
}

/// Without a description, only MCP servers give actions.
pub fn unnamed() -> Application {
    Application {
        name: "local-assistant".into(),
        ..Application::default()
    }
}
