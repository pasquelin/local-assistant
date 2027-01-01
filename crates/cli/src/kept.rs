//! Conversations that the person keeps after closing. Their files never leave the computer.
use std::{
    fs, io,
    path::{Path, PathBuf},
};

use anyhow::{Context, bail};
use jiff::Timestamp;
use local_assistant_core::conversation::{Kept, Said};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::config::{Config, write_own};

const TITLE_LENGTH: usize = 80;

#[derive(Serialize, Deserialize)]
struct File {
    application: String,
    title: String,
    changed: Timestamp,
    conversation: Kept,
}

pub struct Summary {
    pub id: String,
    /// Absent: the file is damaged.
    pub about: Option<About>,
}

#[derive(Deserialize)]
pub struct About {
    pub application: String,
    pub title: String,
    pub changed: Timestamp,
}

/// A new name for each conversation. The oldest comes first in the folder.
fn new_id() -> String {
    format!(
        "{}-{}",
        Timestamp::now().as_microsecond(),
        std::process::id()
    )
}

/// An identifier comes from an application: it must not name another file.
fn file(config: &Config, id: &str) -> anyhow::Result<PathBuf> {
    let is_right = !id.is_empty()
        && id
            .bytes()
            .all(|letter| letter.is_ascii_alphanumeric() || letter == b'-');
    if !is_right {
        bail!("no conversation has the name {id}");
    }
    Ok(config.conversations.join(format!("{id}.json")))
}

/// The file of the conversation that this program has open.
pub struct Place {
    pub id: String,
    pub application: String,
    /// Date of the file when this program read it or wrote it last.
    last: Option<Timestamp>,
    is_over: bool,
}

impl Place {
    pub fn new(application: &str) -> Self {
        Self {
            id: new_id(),
            application: application.to_string(),
            last: None,
            is_over: false,
        }
    }

    /// A conversation holds data of its application: another one cannot read it.
    pub fn open(config: &Config, id: &str, application: &str) -> anyhow::Result<(Self, Kept)> {
        let own = existing::<File>(&file(config, id)?)?
            .with_context(|| format!("no conversation has the name {id}"))?;
        if own.application != application {
            bail!("this conversation belongs to another application");
        }
        let place = Self {
            id: id.to_string(),
            application: own.application,
            last: Some(own.changed),
            is_over: false,
        };
        Ok((place, own.conversation))
    }

    /// Nothing is written any more, even by a request that still ends.
    pub const fn leave(&mut self) {
        self.is_over = true;
    }

    /// Keeps the conversation, if the settings ask for it. Without a word, there is nothing to keep.
    pub fn save(&mut self, config: &Config, conversation: Kept) -> anyhow::Result<()> {
        if self.is_over || !config.layered.settings.conversation.keep {
            return Ok(());
        }
        let Some(Said::Person(first)) = conversation.said.first() else {
            return Ok(());
        };
        let file = file(config, &self.id)?;
        if let Some(last) = self.last {
            match existing::<About>(&file)? {
                // The person deleted it: it must not come back.
                None => {
                    self.leave();
                    bail!("this conversation is deleted: the next answers are not kept")
                }
                Some(own) if own.changed != last => {
                    bail!("another program continued this conversation: this answer is not kept")
                }
                Some(_) => {}
            }
        }
        let own = File {
            application: self.application.clone(),
            title: first.chars().take(TITLE_LENGTH).collect(),
            changed: Timestamp::now(),
            conversation,
        };
        write_own(&file, &serde_json::to_vec(&own)?)
            .with_context(|| format!("{} cannot be written", file.display()))?;
        self.last = Some(own.changed);
        Ok(())
    }
}

fn existing<Part: DeserializeOwned>(file: &Path) -> anyhow::Result<Option<Part>> {
    if file.exists() {
        read(file).map(Some)
    } else {
        Ok(None)
    }
}

fn read<Part: DeserializeOwned>(file: &Path) -> anyhow::Result<Part> {
    let text = fs::read(file)?;
    serde_json::from_slice(&text).context("this conversation is damaged")
}

/// The most recent first.
pub fn list(config: &Config) -> anyhow::Result<Vec<Summary>> {
    let entries = match fs::read_dir(&config.conversations) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.into()),
    };
    let mut all = Vec::new();
    for entry in entries {
        let path = entry?.path();
        let name = path.file_stem().and_then(|name| name.to_str());
        let (Some(id), true) = (name, path.extension().is_some_and(|end| end == "json")) else {
            continue;
        };
        all.push(Summary {
            id: id.to_string(),
            about: read(&path).ok(),
        });
    }
    all.sort_by_key(|own| std::cmp::Reverse(own.about.as_ref().map(|about| about.changed)));
    Ok(all)
}

/// `false`: the conversation has no file.
pub fn delete(config: &Config, id: &str) -> anyhow::Result<bool> {
    let file = file(config, id)?;
    // Left by a stop in the middle of a write.
    let _ = fs::remove_file(file.with_extension("new"));
    match fs::remove_file(file) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        done => Ok(done.map(|()| true)?),
    }
}
