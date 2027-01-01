//! Measures the assistant on written requests: is the right action executed, with the right values?
use std::time::{Duration, Instant};

use anyhow::bail;
use local_assistant_core::texts::texts;
use local_assistant_core::{
    Approval, ApprovalReply, Event, Host, Language, Question, Stop, values::Values,
};
use local_assistant_library::{Library, application};
use local_assistant_models::computes_on;
use serde::Deserialize;
use serde_json::{Map, Value};

use crate::{config::Config, desk::now, engine};

const SETS: &str = include_str!("../../../examples/library/bench.json");

#[derive(Deserialize)]
struct Set {
    name: String,
    language: Language,
    cases: Vec<Case>,
}

#[derive(Deserialize)]
struct Case {
    request: String,
    /// Expected action. `None`: the answer is in the documents, and nothing changes.
    action: Option<String>,
    /// Expected values. Others can be present.
    #[serde(default)]
    values: Map<String, Value>,
    /// What the person answers to a question.
    answer: Option<String>,
    #[serde(default)]
    documents: bool,
}

/// A person who accepts everything, and answers as the case says.
struct Person<'a> {
    library: Library,
    case: &'a Case,
    runs: Vec<(String, Values)>,
    /// Name of the tool that reads the documents.
    documents: &'static str,
    has_read_documents: bool,
    log: Vec<String>,
    start: Instant,
    first_text: Option<Duration>,
    steps: usize,
}

impl Host for Person<'_> {
    fn run(&mut self, action: &str, values: &Values) -> Result<String, String> {
        self.runs.push((action.to_string(), values.clone()));
        self.library.run(action, values)
    }

    fn approve(&mut self, _: &Approval) -> ApprovalReply {
        ApprovalReply::Granted(Values::new())
    }

    fn ask(&mut self, questions: &[Question]) -> Option<Vec<Vec<String>>> {
        for own in questions {
            let line = format!("question: {} {:?}", own.question, own.choices);
            self.log.push(line);
        }
        let answer = self.case.answer.clone()?;
        Some(vec![vec![answer]; questions.len()])
    }

    fn event(&mut self, event: Event) {
        match event {
            Event::Text(text) if !text.trim().is_empty() => {
                self.first_text.get_or_insert(self.start.elapsed());
            }
            Event::Online(own) => eprintln!("online model: {} — {}", own.model, own.address),
            Event::Started(step) => {
                self.steps += 1;
                self.has_read_documents |= step.tool == self.documents;
                self.log.push(format!("{} {}", step.tool, step.values));
            }
            Event::Ended { is_done, answer } => {
                let answer: String = answer.chars().take(200).collect();
                self.log
                    .push(format!("  {} {answer}", if is_done { "→" } else { "✗" }));
            }
            _ => {}
        }
    }

    fn now(&self) -> String {
        now()
    }
}

impl Person<'_> {
    fn is_right(&self, is_answered: bool) -> bool {
        let is_change = |id: &str| !(id.starts_with("list_") || id.starts_with("read_"));
        let changes = self.runs.iter().filter(|(id, _)| is_change(id)).count();
        let Some(expected) = &self.case.action else {
            return is_answered && self.has_read_documents == self.case.documents && changes == 0;
        };
        let is_found = self.runs.iter().any(|(id, values)| {
            id == expected
                && self
                    .case
                    .values
                    .iter()
                    .all(|(name, value)| values.get(name) == Some(value))
        });
        // One change more than asked is an error, even if the right one is there.
        is_answered && is_found && changes == usize::from(is_change(expected))
    }
}

fn middle(mut times: Vec<Duration>) -> f32 {
    times.sort_unstable();
    times
        .get(times.len() / 2)
        .map_or(0.0, Duration::as_secs_f32)
}

pub fn run(
    config: &Config,
    names: &[String],
    first: Option<usize>,
    details: bool,
) -> anyhow::Result<()> {
    let sets: Vec<Set> = serde_json::from_str(SETS)?;
    if let Some(unknown) = names
        .iter()
        .find(|name| sets.iter().all(|set| set.name != **name))
    {
        bail!("unknown set: {unknown}");
    }
    println!("computes on {}", computes_on()?.join(", "));
    for set in sets
        .iter()
        .filter(|set| names.is_empty() || names.contains(&set.name))
    {
        let mut own = config.clone();
        own.layered.settings.language = Some(set.language);
        let start = Instant::now();
        let mut assistant = engine::open(&own, application()?)?;
        let opening = start.elapsed().as_secs_f32();
        let (mut right, mut steps, mut firsts, mut totals) = (0, 0, Vec::new(), Vec::new());
        let cases =
            &set.cases[..first.map_or(set.cases.len(), |own| own.clamp(1, set.cases.len()))];
        for case in cases {
            assistant.clear()?;
            let mut person = Person {
                library: Library::new()?,
                case,
                runs: Vec::new(),
                documents: texts(set.language).documents.name,
                has_read_documents: false,
                log: Vec::new(),
                start: Instant::now(),
                first_text: None,
                steps: 0,
            };
            let answer = assistant.ask(&case.request, &mut person, &Stop::default());
            totals.push(person.start.elapsed());
            firsts.extend(person.first_text);
            steps += person.steps;
            if person.is_right(answer.is_ok()) {
                right += 1;
            } else {
                println!("✗ {}", case.request);
                if details {
                    println!("  {}\n  {answer:?}", person.log.join("\n  "));
                }
            }
        }
        println!(
            "{}: {right}/{} right, {:.1} steps, first text {:.1} s, whole answer {:.1} s, opening {opening:.1} s",
            set.name,
            cases.len(),
            steps as f32 / cases.len() as f32,
            middle(firsts),
            middle(totals),
        );
    }
    Ok(())
}
