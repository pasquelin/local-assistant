//! Lists and fields of a real terminal: arrows to move, Enter to accept, Escape to close.
use std::io::{IsTerminal, stderr, stdin, stdout};

use inquire::{InquireError, MultiSelect, Select, Text};
use local_assistant_core::Stop;

/// Without a real terminal on each side, letters and numbers replace the arrows.
pub fn is_possible() -> bool {
    stdin().is_terminal() && stdout().is_terminal() && stderr().is_terminal()
}

/// `None` when the person closes. Ctrl+C also stops the request.
fn given<T>(answer: Result<T, InquireError>, stop: &Stop) -> Option<T> {
    if matches!(answer, Err(InquireError::OperationInterrupted)) {
        stop.stop();
    }
    answer.ok()
}

pub fn one(title: &str, choices: &[String], help: &str, stop: &Stop) -> Option<usize> {
    let menu = Select::new(title, choices.iter().collect())
        .without_filtering()
        .with_help_message(help);
    given(menu.raw_prompt(), stop).map(|chosen| chosen.index)
}

pub fn several(title: &str, choices: &[String], help: &str, stop: &Stop) -> Option<Vec<usize>> {
    let menu = MultiSelect::new(title, choices.iter().collect())
        .without_filtering()
        .with_help_message(help);
    let chosen = given(menu.raw_prompt(), stop)?;
    Some(chosen.into_iter().map(|own| own.index).collect())
}

pub fn text(title: &str, help: &str, stop: &Stop) -> Option<String> {
    let own = Text::new(title).with_help_message(help);
    given(own.prompt(), stop).map(|text| text.trim().to_string())
}
