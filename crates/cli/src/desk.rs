//! The person in front of a terminal, or a script that nobody watches.
use std::io::{self, IsTerminal, Write};

use local_assistant_core::{
    Approval, ApprovalReply, Event, Host, Language, Question, Stop, shown,
    values::{Values, plain},
};
use serde_json::{Value, json};

use crate::menu;

/// Executes the actions of an application.
pub trait Runner {
    fn run(&mut self, action: &str, values: &Values) -> Result<String, String>;
}

struct Texts {
    accept: &'static str,
    is_final: &'static str,
    new_value: &'static str,
    answer: &'static str,
    numbers: &'static str,
    write: &'static str,
    approve: &'static str,
    /// No, correct, yes.
    card: [&'static str; 3],
    help: &'static str,
    help_several: &'static str,
    forgotten: &'static str,
    online: &'static str,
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
            numbers: "Your answers, for example 1, 3: ",
            write: "Enter: send · Escape: close",
            approve: "Accept?",
            card: ["No", "Correct the values", "Yes"],
            help: "Arrows: move · Enter: choose · Escape: close",
            help_several: "Arrows: move · Space: tick · Enter: send · Escape: close",
            forgotten: "The start of the conversation is forgotten: the memory was full.",
            online: "Online model:",
        },
        Language::Fr => Texts {
            accept: "Accepter ? o = oui, c = corriger, autre = non : ",
            is_final: "Rien ne peut annuler cette action.",
            new_value: "vide = garder",
            answer: "Votre réponse : ",
            numbers: "Vos réponses, par exemple 1, 3 : ",
            write: "Entrée : envoyer · Échap : fermer",
            approve: "Accepter ?",
            card: ["Non", "Corriger les valeurs", "Oui"],
            help: "Flèches : se déplacer · Entrée : choisir · Échap : fermer",
            help_several: "Flèches : se déplacer · Espace : cocher · Entrée : envoyer · Échap : fermer",
            forgotten: "Le début de la conversation est oublié : la mémoire était pleine.",
            online: "Modèle en ligne :",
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

impl Terminal<'_> {
    fn line(&self, title: &str, help: &str) -> Option<String> {
        if menu::is_possible() {
            menu::text(title, help, &self.stop)
        } else {
            read_line(&format!("  {title} ({help}) "))
        }
    }

    /// The answers to one question. `None` if the person closes it.
    fn answers(&self, question: &Question) -> Option<Vec<String>> {
        let texts = texts(self.language);
        let (title, choices) = (on_one_line(&question.question), &question.choices);
        let lines: Vec<_> = choices.iter().map(|choice| on_one_line(choice)).collect();
        let chosen = if choices.is_empty() {
            return self.line(&title, texts.write).map(|answer| vec![answer]);
        } else if !menu::is_possible() {
            say(&format!("\n{title}\n"));
            for (index, line) in lines.iter().enumerate() {
                say(&format!("  {}. {line}\n", index + 1));
            }
            let help = if question.is_multiple {
                texts.numbers
            } else {
                texts.answer
            };
            let answer = read_line(help).filter(|answer| !answer.is_empty())?;
            let numbers = chosen_numbers(&answer, choices.len(), question.is_multiple);
            let Some(numbers) = numbers else {
                return Some(vec![answer]);
            };
            numbers
        } else if question.is_multiple {
            menu::several(&title, &lines, texts.help_several, &self.stop)?
        } else {
            vec![menu::one(&title, &lines, texts.help, &self.stop)?]
        };
        Some(
            chosen
                .into_iter()
                .map(|index| choices[index].clone())
                .collect(),
        )
    }
}

/// `1, 3` gives the first and the third choice. `None` for any other text: it is then the answer.
fn chosen_numbers(answer: &str, count: usize, is_multiple: bool) -> Option<Vec<usize>> {
    let numbers = answer
        .split(',')
        .map(|part| {
            let number = part.trim().parse::<usize>().ok()?.checked_sub(1)?;
            (number < count).then_some(number)
        })
        .collect::<Option<Vec<_>>>()?;
    (is_multiple || numbers.len() == 1).then_some(numbers)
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
        let reply = if menu::is_possible() {
            say("└\n");
            // No is first: Enter alone never accepts.
            let mut lines = vec![
                ("n", texts.card[0]),
                ("c", texts.card[1]),
                ("y", texts.card[2]),
            ];
            lines.retain(|(reply, _)| *reply != "c" || !approval.fields.is_empty());
            let choices: Vec<_> = lines.iter().map(|(_, text)| (*text).to_string()).collect();
            let chosen = menu::one(texts.approve, &choices, texts.help, &self.stop);
            lines[chosen.unwrap_or_default()].0.to_string()
        } else {
            read_line(&format!("└ {}", texts.accept)).unwrap_or_default()
        };
        if self.stop.is_stopped() {
            return ApprovalReply::Refused;
        }
        match reply.to_lowercase().as_str() {
            "y" | "yes" | "o" | "oui" => ApprovalReply::Granted(Values::new()),
            "c" if !approval.fields.is_empty() => {
                let mut edits = Values::new();
                for field in &approval.fields {
                    let title = format!(
                        "{} [{}]:",
                        on_one_line(&field.label),
                        on_one_line(&plain(&field.value)),
                    );
                    // A closed input is not a yes.
                    let Some(value) = self.line(&title, texts.new_value) else {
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

    fn ask(&mut self, questions: &[Question]) -> Option<Vec<Vec<String>>> {
        questions.iter().map(|own| self.answers(own)).collect()
    }

    fn event(&mut self, event: Event) {
        match event {
            Event::Text(text) => say(&text),
            Event::Online(own) => {
                let text = texts(self.language).online;
                say(&dim(&format!("{text} {} — {}", own.model, own.address)));
            }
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
        let needs_person = approval.is_final || approval.is_repeated;
        let is_allowed = !needs_person && self.allowed.contains(&approval.id);
        Self::write(&json!({ "type": "approval", "value": approval, "isAllowed": is_allowed }));
        if is_allowed {
            ApprovalReply::Granted(Values::new())
        } else {
            ApprovalReply::Refused
        }
    }

    fn ask(&mut self, questions: &[Question]) -> Option<Vec<Vec<String>>> {
        Self::write(&json!({ "type": "questions", "value": questions }));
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
    fn a_repeated_change_waits_for_a_person() {
        struct Nothing;
        impl Runner for Nothing {
            fn run(&mut self, _: &str, _: &Values) -> Result<String, String> {
                Ok(String::new())
            }
        }
        let mut script = Script {
            runner: &mut Nothing,
            allowed: vec!["extend_loan".into()],
        };
        let mut card = Approval {
            id: "extend_loan".into(),
            ..Approval::default()
        };
        assert_ne!(script.approve(&card), ApprovalReply::Refused);
        card.is_repeated = true;
        assert_eq!(script.approve(&card), ApprovalReply::Refused);
    }

    #[test]
    fn numbers_choose_and_other_texts_are_answers() {
        assert_eq!(chosen_numbers("2", 3, false), Some(vec![1]));
        assert_eq!(chosen_numbers("1, 3", 3, true), Some(vec![0, 2]));
        for text in ["1, 3", "0", "4", "Dune"] {
            assert_eq!(chosen_numbers(text, 3, false), None);
        }
    }

    #[test]
    fn a_value_cannot_rewrite_the_card() {
        let approval = Approval {
            id: "lend_book".into(),
            action: "Lends a book.".into(),
            effect: String::new(),
            is_final: false,
            is_repeated: false,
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
