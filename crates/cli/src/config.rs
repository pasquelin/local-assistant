//! Files of the person: settings, MCP servers, folders.
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

use anyhow::{Context, bail};
use directories::ProjectDirs;
use local_assistant_core::{
    Language,
    settings::{Layered, Origin, layered},
};
use local_assistant_models::{Catalog, Store};
use serde_json::{Value, json};

use crate::{Common, log::Log};

#[derive(Clone)]
pub struct Config {
    pub layered: Layered,
    pub catalog: Catalog,
    pub store: Store,
    pub settings_file: PathBuf,
    pub servers_file: PathBuf,
    /// Online services that the person accepted.
    pub agreements_file: PathBuf,
    /// Conversations that the person keeps.
    pub conversations: PathBuf,
    /// Vectors already computed.
    pub cache: PathBuf,
    pub log: Log,
    /// Applications open now, that other assistants can use.
    pub doors: PathBuf,
    /// Address of the web page that gives the actions.
    pub page: Option<String>,
}

/// Content of a JSON file, or `None` if it does not exist.
pub fn read_json(file: &Path) -> anyhow::Result<Option<Value>> {
    match fs::read_to_string(file) {
        Ok(text) => Ok(Some(
            serde_json::from_str(&text).with_context(|| format!("{} is wrong", file.display()))?,
        )),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).with_context(|| format!("{} cannot be read", file.display())),
    }
}

/// Writes beside, then takes the place: a stop in the middle keeps the former file.
pub fn write_own(file: &Path, content: &[u8]) -> io::Result<()> {
    // A link stays a link: the person can keep these files in another folder.
    let file = &fs::canonicalize(file).unwrap_or_else(|_| file.to_path_buf());
    let beside = file.with_extension("new");
    let mut folder = fs::DirBuilder::new();
    folder.recursive(true);
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    // Only the person reads them. On Windows, their folder is already closed to the others.
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
        folder.mode(0o700);
        options.mode(0o600);
    }
    if let Some(parent) = file.parent() {
        folder.create(parent)?;
    }
    let mut new = options.open(&beside)?;
    let done = new
        .write_all(content)
        .and_then(|()| fs::rename(&beside, file));
    if done.is_err() {
        // A part of the content must not stay under a name that nobody lists.
        let _ = fs::remove_file(beside);
    }
    done
}

/// `search.shown=4`: the value is JSON, or a text.
fn option(text: &str) -> anyhow::Result<Value> {
    let Some((path, value)) = text.split_once('=') else {
        bail!("write --set NAME=VALUE, not {text}")
    };
    let value = serde_json::from_str(value).unwrap_or_else(|_| json!(value));
    Ok(match path.split_once('.') {
        Some((group, name)) => json!({ group: { name: value } }),
        None => json!({ path: value }),
    })
}

struct Folders {
    config: PathBuf,
    data: PathBuf,
    cache: PathBuf,
}

impl Folders {
    /// The places of the system, or only one folder: each trial has its own.
    fn find() -> anyhow::Result<Self> {
        if let Some(own) = std::env::var_os("LOCAL_ASSISTANT_FOLDER").filter(|own| !own.is_empty())
        {
            let own = PathBuf::from(own);
            return Ok(Self {
                config: own.join("config"),
                data: own.join("data"),
                cache: own.join("cache"),
            });
        }
        let own =
            ProjectDirs::from("", "", "local-assistant").context("the home folder is unknown")?;
        Ok(Self {
            config: own.config_dir().into(),
            data: own.data_local_dir().into(),
            cache: own.cache_dir().into(),
        })
    }
}

impl Config {
    /// Who has the conversations, the agreements and the files. A page can give any name: its address counts.
    pub fn owner<'a>(&'a self, application: &'a str) -> &'a str {
        self.page.as_deref().unwrap_or(application)
    }

    /// `is_served`: an application speaks to the program, even if it gives no settings.
    pub fn read(common: &Common, is_served: bool) -> anyhow::Result<Self> {
        let folders = Folders::find()?;
        let settings_file = folders.config.join("settings.json");
        let mut layers = Vec::new();
        if let Some(own) = &common.settings {
            let own = if own.trim_start().starts_with('{') {
                serde_json::from_str(own).context("the settings of the application are wrong")?
            } else {
                read_json(Path::new(own))?.with_context(|| format!("{own} does not exist"))?
            };
            layers.push((Origin::Application, own));
        } else if is_served {
            layers.push((Origin::Application, json!({})));
        }
        if let Some(own) = read_json(&settings_file)? {
            layers.push((Origin::Person, own));
        }
        for text in &common.set {
            layers.push((Origin::Command, option(text)?));
        }
        let mut layered = layered(layers)?;
        layered.settings.language.get_or_insert_with(|| {
            let locale = ["LC_ALL", "LC_MESSAGES", "LANG"]
                .iter()
                .find_map(|name| std::env::var(name).ok().filter(|value| !value.is_empty()));
            // macOS gives no variable to an application opened from the Finder.
            let locale = locale.or_else(sys_locale::get_locale);
            Language::from_locale(&locale.unwrap_or_default())
        });
        let folder = match &layered.settings.models.folder {
            Some(folder) => PathBuf::from(folder),
            None => folders.data.join("models"),
        };
        Ok(Self {
            catalog: Catalog::open(&folder)?,
            store: Store::new(folder),
            servers_file: folders.config.join("mcp.json"),
            agreements_file: folders.config.join("online.json"),
            conversations: folders.data.join("conversations"),
            cache: folders.cache,
            doors: folders.data.join("open"),
            log: Log::new(&folders.data, layered.settings.log),
            settings_file,
            layered,
            page: None,
        })
    }

    /// The page of this address gives the actions. Another assistant could take them for those of
    /// an installed application: it does not receive them.
    pub fn serve_page(&mut self, origin: String) {
        self.layered.settings.mcp.serve = false;
        self.page = Some(origin);
    }

    pub fn language(&self) -> Language {
        self.layered.settings.language.unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_an_option_as_json_or_text() {
        assert_eq!(
            option("search.shown=4").unwrap(),
            json!({ "search": { "shown": 4 } })
        );
        assert_eq!(option("language=fr").unwrap(), json!({ "language": "fr" }));
        assert_eq!(
            option("models.ranking=null").unwrap(),
            json!({ "models": { "ranking": null } })
        );
        assert!(option("language").is_err());
    }
}
