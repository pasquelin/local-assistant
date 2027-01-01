//! What the person reads. A text of the data must not hide, reverse or command anything.
use serde_json::Value;

use crate::{
    approval::{Approval, ApprovalLine, ApprovalReply},
    conversation::{Event, Host, Question},
    roles::OnlineUse,
    values::{Values, plain},
};

/// Replaces the characters that command a terminal, cut a line or reverse the text.
/// The other invisible characters stay: many writings need them.
pub fn shown(text: &str) -> String {
    marked(text, |letter| match letter {
        '\n' | '\t' => false,
        '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => true,
        _ => letter.is_control(),
    })
}

/// A value to approve: every character that cannot be seen is replaced too.
/// Only the joiners U+200C and U+200D stay, for the emojis and for some writings.
fn revealed(text: &str) -> String {
    marked(&shown(text), |letter| {
        matches!(letter,
            '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}'
            | '\u{180e}' | '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{2060}'..='\u{206f}' | '\u{2800}'
            | '\u{3164}' | '\u{feff}' | '\u{ffa0}' | '\u{fff0}'..='\u{fffb}'
            | '\u{1bca0}'..='\u{1bca3}'
            | '\u{1d173}'..='\u{1d17a}' | '\u{e0000}'..='\u{e00ff}' | '\u{e01f0}'..='\u{e0fff}')
    })
}

fn marked(text: &str, is_refused: impl Fn(char) -> bool) -> String {
    text.replace("\r\n", "\n")
        .chars()
        .map(|letter| if is_refused(letter) { '�' } else { letter })
        .collect()
}

/// Two choices never look the same.
fn readable(question: &Question) -> Question {
    let mut choices: Vec<String> = Vec::new();
    for choice in &question.choices {
        let mut text = shown(choice);
        while choices.contains(&text) {
            text.push('�');
        }
        choices.push(text);
    }
    Question {
        question: shown(&question.question),
        choices,
        is_multiple: question.is_multiple,
    }
}

/// Between the engine and every interface: each text to display goes through it.
pub(crate) struct Shown<'a>(pub &'a mut dyn Host);

impl Host for Shown<'_> {
    fn run(&mut self, action: &str, values: &Values) -> Result<String, String> {
        self.0.run(action, values)
    }

    fn approve(&mut self, approval: &Approval) -> ApprovalReply {
        let mut card = approval.clone();
        card.action = shown(&card.action);
        card.effect = shown(&card.effect);
        for line in &mut card.lines {
            line.label = revealed(&line.label);
            line.value = revealed(&line.value);
        }
        for field in &mut card.fields {
            field.label = revealed(&field.label);
            for name in ["title", "description"] {
                if let Some(Value::String(text)) = field.schema.get_mut(name) {
                    *text = shown(text);
                }
            }
            // The interface gives a value back: it stays exact, and a line shows what it hides.
            let exact = plain(&field.value).replace("\r\n", "\n");
            let value = revealed(&exact);
            if value != exact {
                let label = field.label.clone();
                card.lines.push(ApprovalLine { label, value });
            }
            // A choice that commands or reverses the text is not proposed.
            if let Some(Value::Array(choices)) = field.schema.get_mut("enum") {
                choices.retain(|choice| {
                    let exact = plain(choice).replace("\r\n", "\n");
                    *choice == field.value || shown(&exact) == exact
                });
            }
        }
        self.0.approve(&card)
    }

    fn ask(&mut self, questions: &[Question]) -> Option<Vec<Vec<String>>> {
        let clean: Vec<Question> = questions.iter().map(readable).collect();
        let answers = self.0.ask(&clean)?;
        // The model receives the exact choice, not the text that was shown.
        let exact = |(index, own): (usize, Vec<String>)| -> Vec<String> {
            let choices = clean.get(index).map_or(&[][..], |own| &own.choices);
            own.into_iter()
                .map(|answer| {
                    let chosen = choices.iter().position(|choice| *choice == answer);
                    chosen.map_or(answer, |chosen| questions[index].choices[chosen].clone())
                })
                .filter(|answer| !answer.trim().is_empty())
                .collect()
        };
        Some(answers.into_iter().enumerate().map(exact).collect())
    }

    fn event(&mut self, event: Event) {
        self.0.event(match event {
            Event::Text(text) => Event::Text(shown(&text)),
            Event::Started(mut step) => {
                step.title = shown(&step.title);
                Event::Started(step)
            }
            Event::Ended { is_done, answer } => Event::Ended {
                is_done,
                answer: shown(&answer),
            },
            Event::Forgotten(number) => Event::Forgotten(number),
            Event::Online(online) => Event::Online(OnlineUse {
                address: shown(&online.address),
                model: shown(&online.model),
                ..online
            }),
        });
    }

    fn now(&self) -> String {
        self.0.now()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::approval::ApprovalField;

    #[derive(Default)]
    struct Desk {
        card: Approval,
        choices: Vec<String>,
        events: Vec<Event>,
    }

    impl Host for Desk {
        fn run(&mut self, _: &str, values: &Values) -> Result<String, String> {
            Ok(plain(&values["name"]))
        }
        fn approve(&mut self, approval: &Approval) -> ApprovalReply {
            self.card = approval.clone();
            ApprovalReply::Granted(Values::new())
        }
        fn ask(&mut self, questions: &[Question]) -> Option<Vec<Vec<String>>> {
            self.choices.clone_from(&questions[0].choices);
            Some(vec![vec![self.choices[1].clone()]])
        }
        fn event(&mut self, event: Event) {
            self.events.push(event);
        }
        fn now(&self) -> String {
            String::new()
        }
    }

    #[test]
    fn a_card_shows_what_its_values_hide_and_keeps_them_exact() {
        let mut desk = Desk::default();
        let field = |name: &str, value: &str, schema: Value| ApprovalField {
            name: name.into(),
            label: name.into(),
            value: value.into(),
            schema: schema.as_object().cloned().unwrap_or_default(),
        };
        let approval = Approval {
            action: "Lends\u{1b}[1A".into(),
            lines: vec![ApprovalLine {
                label: "No\u{200b}te".into(),
                value: "a\u{202e}b".into(),
            }],
            fields: vec![
                field("title", "Dune", json!({})),
                field("name", "Du\u{200b}ne", json!({})),
                field(
                    "size",
                    "short",
                    json!({ "title": "Si\u{202e}ze", "enum": ["short", "lon\u{200f}g", "a\r\nb", "lo\u{202e}ng"] }),
                ),
            ],
            ..Approval::default()
        };
        Shown(&mut desk).approve(&approval);
        let lines: Vec<_> = desk.card.lines.iter().map(|line| &line.value).collect();
        assert_eq!(desk.card.action, "Lends�[1A");
        assert_eq!(desk.card.lines[0].label, "No�te");
        assert_eq!(lines, ["a�b", "Du�ne"]);
        assert_eq!(desk.card.fields[1].value, "Du\u{200b}ne");
        assert_eq!(
            desk.card.fields[2].schema["enum"],
            json!(["short", "lon\u{200f}g", "a\r\nb"])
        );
        assert_eq!(desk.card.fields[2].schema["title"], "Si�ze");
    }

    #[test]
    fn a_chosen_answer_comes_back_exact() {
        let mut desk = Desk::default();
        let question = Question {
            question: "Which one?".into(),
            choices: vec!["Dune\u{202d}".into(), "Dune\u{202e}".into()],
            is_multiple: false,
        };
        let answer = Shown(&mut desk).ask(&[question]);
        assert_eq!(answer, Some(vec![vec!["Dune\u{202e}".into()]]));
        assert_eq!(desk.choices, ["Dune�", "Dune��"]);
    }

    #[test]
    fn the_answer_and_the_results_are_clean_but_the_writings_stay() {
        let mut desk = Desk::default();
        Shown(&mut desk).event(Event::Text(
            "coopé\u{ad}ration\r\n👩\u{200d}🚀\u{202e}".into(),
        ));
        Shown(&mut desk).event(Event::Ended {
            is_done: true,
            answer: "\u{1b}[2K".into(),
        });
        let clean = [
            Event::Text("coopé\u{ad}ration\n👩\u{200d}🚀�".into()),
            Event::Ended {
                is_done: true,
                answer: "�[2K".into(),
            },
        ];
        assert_eq!(desk.events, clean);
    }
}
