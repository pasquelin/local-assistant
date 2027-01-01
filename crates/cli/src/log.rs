//! What occurred, for the day when something fails. Off by default, and without the content of the exchanges.
use std::{
    fs, io,
    io::Write,
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
    time::Instant,
};

use jiff::Timestamp;
use local_assistant_core::{
    Assistant, Stop,
    approval::{Approval, ApprovalReply},
    conversation::{AssistantError, Event, Host, Question},
    settings::LogSettings,
    values::Values,
};
use local_assistant_models::OnExchange;
use serde_json::{Map, Value, json};

/// Beyond, the present file takes the place of the former one: the oldest lines go first.
const MOST_BYTES: u64 = 1024 * 1024;

static WRITING: Mutex<()> = Mutex::new(());

/// Only the user of the session can read the file.
fn append(file: &Path, line: &Value) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    let mut options = fs::OpenOptions::new();
    options.append(true).create(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options
        .open(file)?
        .write_all(format!("{line}\n").as_bytes())
}

#[derive(Clone)]
pub struct Log {
    pub file: PathBuf,
    settings: LogSettings,
}

impl Log {
    pub fn new(folder: &Path, settings: LogSettings) -> Self {
        Self {
            file: folder.join("log.jsonl"),
            settings,
        }
    }

    /// To show when the program starts.
    pub fn warnings(&self) -> Vec<String> {
        let keeps = |file: &Path| {
            let file = file.display();
            format!("warning: the requests, the values and the answers are kept in {file}")
        };
        let log = self.settings.enabled && self.settings.exchanges;
        [
            log.then(|| keeps(&self.file)),
            self.settings.training.then(|| keeps(&self.training_file())),
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    fn training_file(&self) -> PathBuf {
        self.file.with_file_name("training.jsonl")
    }

    /// Writes each exchange of the local model, to train it. This file never loses its old lines.
    pub fn training(&self, model: &str) -> Option<OnExchange> {
        if !self.settings.training {
            return None;
        }
        let (file, model) = (self.training_file(), model.to_string());
        Some(Box::new(move |exchange| {
            let line = json!({
                "time": Timestamp::now().to_string(),
                "modelSha256": model,
                "read": exchange.read,
                "wrote": exchange.wrote,
                "isHelped": exchange.is_helped,
            });
            if let Err(error) = append(&file, &line) {
                eprintln!("the exchange cannot be kept: {error}");
            }
        }))
    }

    /// `exchange` can hold what the person said or read: only the second setting writes it.
    pub fn write(&self, event: &str, details: Value, exchange: impl FnOnce() -> Value) {
        if !self.settings.enabled {
            return;
        }
        let mut line = Map::new();
        line.insert("time".into(), Timestamp::now().to_string().into());
        line.insert("event".into(), event.into());
        let mut add = |fields: Value| {
            if let Value::Object(fields) = fields {
                line.extend(fields);
            }
        };
        add(details);
        if self.settings.exchanges {
            add(exchange());
        }
        if let Err(error) = self.add(&Value::Object(line)) {
            eprintln!("the log cannot be written: {error}");
        }
    }

    pub fn failed(&self, event: &str, error: &anyhow::Error) {
        self.write(
            event,
            json!({ "isDone": false }),
            || json!({ "problem": format!("{error:#}") }),
        );
    }

    fn add(&self, line: &Value) -> io::Result<()> {
        let _writing = WRITING.lock().unwrap_or_else(PoisonError::into_inner);
        if fs::metadata(&self.file).is_ok_and(|own| own.len() > MOST_BYTES) {
            fs::rename(&self.file, self.file.with_extension("old.jsonl"))?;
        }
        append(&self.file, line)
    }

    /// Answers a request, and writes how it ended.
    pub fn ask(
        &self,
        assistant: &mut Assistant,
        request: &str,
        host: &mut dyn Host,
        stop: &Stop,
    ) -> Result<String, AssistantError> {
        let start = Instant::now();
        let answer = assistant.ask(request, &mut self.host(host), stop);
        let end = match &answer {
            Ok(_) => "done",
            Err(AssistantError::Stopped) => "stopped",
            Err(AssistantError::TooLong) => "tooLong",
            Err(AssistantError::Stuck(_)) => "stuck",
            Err(AssistantError::Model(_)) => "modelFailed",
        };
        let details = json!({ "end": end, "milliseconds": milliseconds(start) });
        self.write("request", details, || match &answer {
            Ok(text) => json!({ "request": request, "answer": text }),
            Err(error) => json!({ "request": request, "problem": error.to_string() }),
        });
        answer
    }
}

fn milliseconds(start: Instant) -> u64 {
    u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX)
}

impl Log {
    /// The same interface, with the lines of its actions.
    pub fn host<'a>(&'a self, host: &'a mut dyn Host) -> Logged<'a> {
        Logged { log: self, host }
    }
}

/// The interface, with a line for each action that really ran.
pub struct Logged<'a> {
    log: &'a Log,
    host: &'a mut dyn Host,
}

impl Host for Logged<'_> {
    fn run(&mut self, action: &str, values: &Values) -> Result<String, String> {
        let start = Instant::now();
        let answer = self.host.run(action, values);
        let details = json!({
            "action": action, "isDone": answer.is_ok(), "milliseconds": milliseconds(start)
        });
        self.log.write("action", details, || {
            let (Ok(text) | Err(text)) = &answer;
            json!({ "values": values, "answer": text })
        });
        answer
    }

    fn approve(&mut self, approval: &Approval) -> ApprovalReply {
        self.host.approve(approval)
    }

    fn ask(&mut self, questions: &[Question]) -> Option<Vec<Vec<String>>> {
        self.host.ask(questions)
    }

    fn event(&mut self, event: Event) {
        if let Event::Forgotten(count) = &event {
            self.log
                .write("forgotten", json!({ "count": count }), || Value::Null);
        }
        self.host.event(event);
    }

    fn now(&self) -> String {
        self.host.now()
    }
}

#[cfg(test)]
mod tests {
    use local_assistant_models::Exchange;

    use super::*;

    #[test]
    fn the_oldest_lines_go_first() {
        let folder = tempfile::tempdir().unwrap();
        let settings = LogSettings {
            enabled: true,
            ..LogSettings::default()
        };
        let log = Log::new(folder.path(), settings);
        let long = "a".repeat(400 * 1024);
        for count in 0..9 {
            log.write("trial", json!({ "count": count, "long": long }), || {
                Value::Null
            });
        }
        let files: Vec<_> = fs::read_dir(folder.path()).unwrap().collect();
        assert_eq!(files.len(), 2);
        let last = fs::read_to_string(&log.file).unwrap();
        assert!(last.contains("\"count\":8"));
        let size: u64 = files
            .iter()
            .map(|file| file.as_ref().unwrap().metadata().unwrap().len())
            .sum();
        assert!(size < 3 * 1024 * 1024);
    }

    #[test]
    fn the_exchanges_of_the_model_are_kept_only_on_request() {
        let folder = tempfile::tempdir().unwrap();
        let log = |training| {
            let settings = LogSettings {
                training,
                ..LogSettings::default()
            };
            Log::new(folder.path(), settings)
        };
        assert!(log(false).training("sha").is_none());
        assert!(log(false).warnings().is_empty());
        let mut keep = log(true).training("sha").unwrap();
        keep(Exchange {
            read: vec![1, 2],
            wrote: vec![3],
            is_helped: false,
        });
        assert_eq!(log(true).warnings().len(), 1);
        let text = fs::read_to_string(folder.path().join("training.jsonl")).unwrap();
        let line: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(line["read"], json!([1, 2]));
        assert_eq!(line["wrote"], json!([3]));
        assert_eq!(line["modelSha256"], "sha");
        assert!(!folder.path().join("log.jsonl").exists());
    }
}
