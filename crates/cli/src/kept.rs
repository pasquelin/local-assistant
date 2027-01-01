//! Conversations that the person keeps after closing. Their files never leave the computer.
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

use anyhow::{Context, bail};
use jiff::Timestamp;
use local_assistant_core::conversation::{Kept, Said};
use serde::{Deserialize, Serialize};

use crate::config::Config;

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
        let own = existing(&file(config, id)?)?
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
            match existing(&file)? {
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
        write(&file, &serde_json::to_vec(&own)?)
            .with_context(|| format!("{} cannot be written", file.display()))?;
        self.last = Some(own.changed);
        Ok(())
    }
}

fn existing(file: &Path) -> anyhow::Result<Option<File>> {
    if file.exists() {
        read(file).map(Some)
    } else {
        Ok(None)
    }
}

/// Writes beside, then takes the place: a stop in the middle keeps the former file.
pub fn write(file: &Path, content: &[u8]) -> io::Result<()> {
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
        // A part of the conversation must not stay under a name that nobody lists.
        let _ = fs::remove_file(beside);
    }
    done
}

fn read(file: &Path) -> anyhow::Result<File> {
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
            about: read(&path).ok().map(|own| About {
                application: own.application,
                title: own.title,
                changed: own.changed,
            }),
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
