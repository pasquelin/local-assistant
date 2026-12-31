//! The person in front of a terminal, or a script that nobody watches.
use std::io::{self, IsTerminal, Write};

use local_assistant_core::{
    Approval, ApprovalReply, Event, Host, Language, Question, Stop, shown,
    values::{Values, plain},
};
use serde_json::{Value, json};

/// Executes the actions of an application.
pub trait Runner {
    fn run(&mut self, action: &str, values: &Values) -> Result<String, String>;
}

struct Texts {
    accept: &'static str,
    is_final: &'static str,
    new_value: &'static str,
    answer: &'static str,
    forgotten: &'static str,
}

/// The card, as every application that shows only text gives it.
pub fn card_lines(approval: &Approval, language: Language, with_fields: bool) -> Vec<String> {
    let mut lines = vec![approval.action.clone()];
    if !approval.effect.is_empty() {
        lines.push(format!("⚠ {}", approval.effect));
    }
    if approval.is_final {
        lines.push(format!("⚠ {}", texts(language).is_final));
    }
    let own = approval.lines.iter();
    lines.extend(own.map(|line| format!("{}: {}", line.label, line.value)));
    if with_fields {
        let fields = approval.fields.iter();
        lines.extend(fields.map(|field| format!("{}: {}", field.label, plain(&field.value))));
    }
    lines.iter().map(|line| on_one_line(line)).collect()
}

const fn texts(language: Language) -> Texts {
    match language {
        Language::En => Texts {
            accept: "Accept? y = yes, c = correct, other = no: ",
            is_final: "Nothing can undo this.",
            new_value: "empty = keep",
            answer: "Your answer: ",
            forgotten: "The start of the conversation is forgotten: the memory was full.",
        },
        Language::Fr => Texts {
            accept: "Accepter ? o = oui, c = corriger, autre = non : ",
            is_final: "Rien ne peut annuler cette action.",
            new_value: "vide = garder",
            answer: "Votre réponse : ",
            forgotten: "Le début de la conversation est oublié : la mémoire était pleine.",
        },
    }
}

pub struct Terminal<'a> {
    pub runner: &'a mut dyn Runner,
    pub language: Language,
    pub stop: Stop,
}

pub fn now() -> String {
    jiff::ZonedDateTime::now()
        .strftime("%Y-%m-%d (%A) %H:%M")
        .to_string()
}

fn say(text: &str) {
    // A closed output must not stop an action in progress.
    let _ = write!(io::stdout(), "{text}").and_then(|()| io::stdout().flush());
}

/// A value cannot imitate another line of the card.
pub fn on_one_line(text: &str) -> String {
    shown(text).replace('\n', " ⏎ ")
}

fn dim(text: &str) -> String {
    let text = shown(text);
    if io::stdout().is_terminal() {
        format!("\x1b[2m{text}\x1b[0m\n")
    } else {
        format!("{text}\n")
    }
}

/// A line of the person. `None` when the input is closed.
fn read_line(prompt: &str) -> Option<String> {
    say(prompt);
    let mut line = String::new();
    match io::stdin().read_line(&mut line) {
        Ok(0) | Err(_) => None,
        Ok(_) => Some(line.trim().to_string()),
    }
}

impl Host for Terminal<'_> {
    fn run(&mut self, action: &str, values: &Values) -> Result<String, String> {
        self.runner.run(action, values)
    }

    fn approve(&mut self, approval: &Approval) -> ApprovalReply {
        let texts = texts(self.language);
        let mut start = "\n┌";
        for line in card_lines(approval, self.language, true) {
            say(&format!("{start} {}\n", line));
            start = "│";
        }
        let reply = read_line(&format!("└ {}", texts.accept))
            .unwrap_or_default()
            .to_lowercase();
        if self.stop.is_stopped() {
            return ApprovalReply::Refused;
        }
        match reply.as_str() {
            "y" | "yes" | "o" | "oui" => ApprovalReply::Granted(Values::new()),
            "c" => {
                let mut edits = Values::new();
                for field in &approval.fields {
                    let prompt = format!(
                        "  {} [{}, {}]: ",
                        on_one_line(&field.label),
                        on_one_line(&plain(&field.value)),
                        texts.new_value
                    );
                    // A closed input is not a yes.
                    let Some(value) = read_line(&prompt) else {
                        return ApprovalReply::Refused;
                    };
                    if !value.is_empty() {
                        edits.insert(field.name.clone(), Value::String(value));
                    }
                }
                // The person can stop between two fields.
                if self.stop.is_stopped() {
                    return ApprovalReply::Refused;
                }
                ApprovalReply::Granted(edits)
            }
            _ => ApprovalReply::Refused,
        }
    }

    fn ask(&mut self, question: &Question) -> Option<String> {
        say(&format!("\n{}\n", question.question));
        for (index, choice) in question.choices.iter().enumerate() {
            say(&format!("  {}. {}\n", index + 1, on_one_line(choice)));
        }
        let answer = read_line(texts(self.language).answer).filter(|answer| !answer.is_empty())?;
        let chosen = answer
            .parse::<usize>()
            .ok()
            .and_then(|number| number.checked_sub(1));
        Some(
            chosen
                .and_then(|index| question.choices.get(index).cloned())
                .unwrap_or(answer),
        )
    }

    fn event(&mut self, event: Event) {
        match event {
            Event::Text(text) => say(&text),
            Event::Started(step) => {
                let action = step.action.as_deref().unwrap_or(&step.tool);
                say(&dim(&format!("\n· {action} {}", step.values)));
            }
            Event::Ended {
                is_done: false,
                answer,
            } => say(&dim(&format!("  ✗ {answer}"))),
            Event::Ended { .. } => {}
            Event::Forgotten(_) => say(&dim(texts(self.language).forgotten)),
        }
    }

    fn now(&self) -> String {
        now()
    }
}

/// Nobody can approve: only the changes given at the start can run.
pub struct Script<'a> {
    pub runner: &'a mut dyn Runner,
    pub allowed: Vec<String>,
}

impl Script<'_> {
    pub fn write(value: &Value) {
        say(&format!("{value}\n"));
    }
}

impl Host for Script<'_> {
    fn run(&mut self, action: &str, values: &Values) -> Result<String, String> {
        self.runner.run(action, values)
    }

    fn approve(&mut self, approval: &Approval) -> ApprovalReply {
        let is_allowed = !approval.is_final && self.allowed.contains(&approval.id);
        Self::write(&json!({ "type": "approval", "value": approval, "isAllowed": is_allowed }));
        if is_allowed {
            ApprovalReply::Granted(Values::new())
        } else {
            ApprovalReply::Refused
        }
    }

    fn ask(&mut self, question: &Question) -> Option<String> {
        Self::write(&json!({ "type": "question", "value": question }));
        None
    }

    fn event(&mut self, event: Event) {
        Self::write(&json!(event));
    }

    fn now(&self) -> String {
        now()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_cannot_rewrite_the_card() {
        let approval = Approval {
            id: "lend_book".into(),
            action: "Lends a book.".into(),
            effect: String::new(),
            is_final: false,
            lines: vec![local_assistant_core::approval::ApprovalLine {
                label: "Note".into(),
                value: "a\u{1b}[1A\r\nLoan: 42".into(),
            }],
            fields: Vec::new(),
        };
        let lines = card_lines(&approval, Language::En, true);
        assert_eq!(lines, ["Lends a book.", "Note: a�[1A ⏎ Loan: 42"]);
    }
}
