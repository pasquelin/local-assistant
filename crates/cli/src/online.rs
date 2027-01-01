//! The online model: permission of the application, agreement of the person, and key.
use std::{collections::BTreeMap, fs};

use anyhow::{Context, bail};
use keyring::Entry;
use local_assistant_core::{Language, ModelError, Talk, settings::ONLINE};
use local_assistant_models::{OnlineTalk, online::address};
use serde::Serialize;

use crate::config::{Config, read_json};

/// What the person must know before they agree.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Warning {
    /// The service that would receive the conversation.
    pub address: String,
    pub model: String,
    pub text: String,
    /// A key of this service is already in the protected storage of the system.
    pub has_key: bool,
}

/// Addresses accepted by the person, for each application. Never in the settings: those of an
/// application could then agree in the place of the person.
type Agreements = BTreeMap<String, Vec<String>>;

fn agreements(config: &Config) -> anyhow::Result<Agreements> {
    Ok(match read_json(&config.agreements_file)? {
        Some(own) => serde_json::from_value(own)
            .with_context(|| format!("{} is wrong", config.agreements_file.display()))?,
        None => Agreements::new(),
    })
}

fn write(config: &Config, agreements: &Agreements) -> anyhow::Result<()> {
    if let Some(folder) = config.agreements_file.parent() {
        fs::create_dir_all(folder)?;
    }
    fs::write(
        &config.agreements_file,
        serde_json::to_string_pretty(agreements)?,
    )?;
    Ok(())
}

fn entry(address: &str) -> anyhow::Result<Entry> {
    Entry::new("local-assistant", address)
        .context("the protected storage of the system cannot be opened")
}

fn key(address: &str) -> anyhow::Result<Option<String>> {
    match entry(address)?.get_password() {
        Ok(key) => Ok(Some(key)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(error) => Err(error).context("the protected storage of the system gives no key"),
    }
}

/// The settings choose the online model.
pub fn is_chosen(config: &Config) -> bool {
    config.layered.settings.models.conversation == ONLINE
}

pub fn is_allowed(config: &Config) -> bool {
    config.layered.settings.online.allowed
}

/// Address of the service, if the application allows it.
pub fn service(config: &Config) -> anyhow::Result<String> {
    if !is_allowed(config) {
        bail!("the application does not allow an online model (online.allowed)");
    }
    Ok(address(&config.layered.settings.online)?)
}

/// The person agreed, for this application and this service.
pub fn is_accepted(config: &Config, application: &str) -> anyhow::Result<bool> {
    let address = service(config)?;
    let own = agreements(config)?;
    Ok(own
        .get(application)
        .is_some_and(|accepted| accepted.contains(&address)))
}

pub fn warning(config: &Config) -> anyhow::Result<Warning> {
    let address = service(config)?;
    let model = config.layered.settings.online.model.clone();
    let text = match config.language() {
        Language::En => format!(
            "The assistant will use {model}, an online model of {address}. Your requests, the \
             data that the assistant reads and its answers leave this computer. This service can \
             keep them and charge for them, under its own conditions."
        ),
        Language::Fr => format!(
            "L'assistant va utiliser {model}, un modèle en ligne de {address}. Vos demandes, les \
             données lues par l'assistant et ses réponses quittent cet ordinateur. Ce service peut \
             les conserver et les facturer, selon ses propres conditions."
        ),
    };
    // A storage that does not open is told when the key is needed.
    let has_key = key(&address).is_ok_and(|key| key.is_some());
    Ok(Warning {
        address,
        model,
        text,
        has_key,
    })
}

/// The person agreed to send the conversation to this address. Another one was never shown.
pub fn accept(
    config: &Config,
    application: &str,
    shown: &str,
    key: Option<&str>,
) -> anyhow::Result<()> {
    let address = service(config)?;
    if shown != address {
        bail!("the person agreed to another service than {address}");
    }
    if let Some(key) = key.map(str::trim).filter(|key| !key.is_empty()) {
        entry(&address)?
            .set_password(key)
            .context("the protected storage of the system refuses the key")?;
    }
    let mut own = agreements(config)?;
    let accepted = own.entry(application.to_string()).or_default();
    if !accepted.contains(&address) {
        accepted.push(address);
    }
    write(config, &own)
}

/// Nothing leaves any more for this application. A key that nobody uses any more is erased.
pub fn refuse(config: &Config, application: &str) -> anyhow::Result<()> {
    let mut own = agreements(config)?;
    let former = own.remove(application).unwrap_or_default();
    // First the agreement: whatever happens next, nothing leaves any more.
    write(config, &own)?;
    for address in former {
        if own.values().flatten().any(|other| *other == address) {
            continue;
        }
        let done = entry(&address).and_then(|entry| match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(error) => Err(error.into()),
        });
        match done {
            Ok(()) => {}
            Err(_) if is_here(&address) => {}
            Err(error) => {
                return Err(error).with_context(|| {
                    format!(
                        "nothing leaves any more, but the protected storage of the system keeps \
                         the key \"local-assistant\" of {address}: delete it there"
                    )
                });
            }
        }
    }
    Ok(())
}

/// A service on this computer often needs no key, and the system can have no storage.
fn is_here(address: &str) -> bool {
    address.starts_with("http://")
}

pub fn open(config: &Config, application: &str) -> anyhow::Result<Box<dyn Talk + Send>> {
    check(config, application)?;
    let address = service(config)?;
    let key = match key(&address) {
        Err(_) if is_here(&address) => None,
        key => key?,
    };
    let (own, name) = (config.clone(), application.to_string());
    // Read again before each message: the person can withdraw it from another window.
    let permit =
        move || check(&own, &name).map_err(|error| ModelError::Other(format!("{error:#}")));
    let online = &config.layered.settings.online;
    Ok(Box::new(OnlineTalk::new(online, key, Box::new(permit))?))
}

fn check(config: &Config, application: &str) -> anyhow::Result<()> {
    if !is_accepted(config, application)? {
        bail!("the person does not agree to use an online model");
    }
    Ok(())
}

/// Applications that use an online model, with their services.
pub fn accepted(config: &Config) -> anyhow::Result<Agreements> {
    agreements(config)
}
