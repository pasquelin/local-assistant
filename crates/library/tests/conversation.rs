//! The whole engine with a false model: it gives answers written in advance.
#![allow(clippy::unwrap_used, clippy::expect_used, reason = "helpers of tests")]

use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};

use local_assistant_core::{
    Approval, ApprovalReply, Assistant, AssistantError, Event, Host, Language, ModelError,
    Question, Settings, Stop, Talk,
    conversation::{Kept, Models, Said},
    roles::{Call, End, Limits, Message, Reply, Transcript},
    settings::Consent,
    values::Values,
};
use local_assistant_library::{Library, application};
use serde_json::{Value, json};

type Seen = Arc<Mutex<Vec<(u64, Vec<Message>)>>>;

enum Line {
    Say(&'static str),
    Call(&'static str, Value),
    Unreadable,
    Cut(&'static str, Value),
    Full,
    Refuse,
}
use Line::{Call as Do, Cut, Full, Refuse, Say, Unreadable};

struct Script {
    lines: VecDeque<Line>,
    seen: Seen,
}

impl Talk for Script {
    fn reply(
        &mut self,
        transcript: &Transcript,
        _: Limits,
        _: &Stop,
        on_text: &mut dyn FnMut(&str),
    ) -> Result<Reply, ModelError> {
        self.seen
            .lock()
            .unwrap()
            .push((transcript.epoch, transcript.messages.clone()));
        let call = |tool: &str, values| {
            Ok(Call {
                tool: tool.into(),
                values,
            })
        };
        let (text, calls, end) = match self.lines.pop_front().expect("the script is too short") {
            Say(text) => (text, vec![], End::Finished),
            Do(tool, values) => ("", vec![call(tool, values)], End::Finished),
            Unreadable => (
                "",
                vec![Err("the call cannot be read".into())],
                End::Finished,
            ),
            Cut(tool, values) => ("", vec![call(tool, values)], End::Cut),
            Full => return Err(ModelError::Full),
            Refuse => return Err(ModelError::Refused),
        };
        on_text(text);
        Ok(Reply {
            text: text.into(),
            calls,
            end,
            tokens: 1,
        })
    }
}

struct Desk {
    library: Library,
    reply: ApprovalReply,
    answer: Option<&'static str>,
    cards: Vec<Approval>,
    questions: Vec<Question>,
    runs: Vec<String>,
    events: Vec<Event>,
    stop: Option<Stop>,
}

impl Host for Desk {
    fn run(&mut self, action: &str, values: &Values) -> Result<String, String> {
        self.runs
            .push(format!("{action} {}", Value::Object(values.clone())));
        self.library.run(action, values)
    }
    fn approve(&mut self, approval: &Approval) -> ApprovalReply {
        self.cards.push(approval.clone());
        if let Some(stop) = &self.stop {
            stop.stop();
        }
        self.reply.clone()
    }
    fn ask(&mut self, questions: &[Question]) -> Option<Vec<Vec<String>>> {
        self.questions.extend_from_slice(questions);
        let answer = self.answer?.to_string();
        Some(vec![vec![answer]; questions.len()])
    }
    fn event(&mut self, event: Event) {
        self.events.push(event);
    }
    fn now(&self) -> String {
        "2030-01-01 10:00".into()
    }
}

struct Trial {
    assistant: Assistant,
    desk: Desk,
    seen: Seen,
}

impl Trial {
    fn with(settings: Settings, lines: Vec<Line>) -> Self {
        let seen = Seen::default();
        let talk = Box::new(Script {
            lines: lines.into(),
            seen: seen.clone(),
        });
        let models = Models {
            talk,
            meaning: None,
            rank: None,
        };
        Self {
            assistant: Assistant::new(application().unwrap(), settings, models).unwrap(),
            seen,
            desk: Desk {
                library: Library::new().unwrap(),
                reply: ApprovalReply::Granted(Values::new()),
                answer: None,
                cards: vec![],
                questions: vec![],
                runs: vec![],
                events: vec![],
                stop: None,
            },
        }
    }

    fn new(lines: Vec<Line>) -> Self {
        Self::with(Settings::default(), lines)
    }

    fn ask(&mut self, request: &str) -> Result<String, AssistantError> {
        let stop = self.desk.stop.clone().unwrap_or_default();
        self.assistant.ask(request, &mut self.desk, &stop)
    }

    /// Text of the last tool answer that the model read.
    fn told(&self) -> String {
        let seen = self.seen.lock().unwrap();
        let messages = &seen.last().unwrap().1;
        let tool = messages.iter().rev().find_map(|message| match message {
            Message::Tool { text, .. } => Some(text.clone()),
            _ => None,
        });
        tool.unwrap_or_default()
    }
}

fn find(kind: &str, name: &str) -> Line {
    Do("find", json!({ "type": kind, "name": name }))
}

fn loans() -> Line {
    Do("read", json!({ "action": "list_loans", "values": {} }))
}

fn extend(days: Value) -> Line {
    Do(
        "act",
        json!({ "action": "extend_loan", "values": { "loanId": "l-1", "days": days } }),
    )
}

#[test]
fn reads_asks_for_approval_then_acts() {
    let mut trial = Trial::new(vec![loans(), extend(json!("10")), Say("Done.")]);
    assert_eq!(
        trial.ask("Extend the loan of Dune by 10 days").unwrap(),
        "Done."
    );
    let card = &trial.desk.cards[0];
    assert_eq!(card.action, "Gives more days before the return of a book.");
    assert_eq!(
        (card.fields[0].label.as_str(), &card.fields[0].value),
        ("Days", &json!(10))
    );
    assert_eq!(trial.desk.library.records("loans")[0]["daysLeft"], 16);
}

#[test]
fn applies_the_value_corrected_by_the_person_and_tells_the_model() {
    let mut trial = Trial::new(vec![loans(), extend(json!(10)), Say("Done.")]);
    trial.desk.reply = ApprovalReply::Granted(json!({ "days": 14 }).as_object().unwrap().clone());
    trial.ask("Extend the loan").unwrap();
    assert_eq!(trial.desk.library.records("loans")[0]["daysLeft"], 20);
    assert!(trial.told().starts_with("The person corrected the values"));
}

#[test]
fn a_refusal_changes_nothing() {
    let mut trial = Trial::new(vec![loans(), extend(json!(10)), Say("Nothing is done.")]);
    trial.desk.reply = ApprovalReply::Refused;
    trial.ask("Extend the loan").unwrap();
    assert_eq!(trial.desk.runs.len(), 1);
    assert!(trial.told().contains("refuses"));
    let ends = trial.desk.events.iter().filter_map(|event| match event {
        Event::Ended { is_done, .. } => Some(*is_done),
        _ => None,
    });
    assert_eq!(ends.collect::<Vec<_>>(), [true, false]);
}

#[test]
fn an_invented_identifier_never_reaches_the_application() {
    let mut trial = Trial::new(vec![extend(json!(10)), Say("Which loan?")]);
    trial.ask("Extend the loan").unwrap();
    assert!(trial.desk.runs.is_empty() && trial.desk.cards.is_empty());
    assert!(trial.told().contains("never read"));
}

#[test]
fn wrong_values_come_back_with_the_expected_ones() {
    let mut trial = Trial::new(vec![
        loans(),
        extend(json!(90)),
        extend(json!(9)),
        Say("Done."),
    ]);
    trial.ask("Extend the loan").unwrap();
    assert_eq!(trial.desk.cards.len(), 1);
    let seen = trial.seen.lock().unwrap();
    let text = format!("{:?}", seen[2].1.last());
    assert!(text.contains("integer 1 to 30"), "{text}");
}

#[test]
fn no_setting_removes_the_approval_of_a_danger() {
    let mut settings = Settings::default();
    settings.approval.write = Consent::Allow;
    let delete = Do(
        "act",
        json!({ "action": "delete_book", "values": { "bookId": "b-6" } }),
    );
    let lines = vec![
        loans(),
        extend(json!(1)),
        find("book", "Frankenstein"),
        delete,
        Say("Done."),
    ];
    let mut trial = Trial::with(settings, lines);
    trial.ask("Extend, then delete Frankenstein").unwrap();
    assert_eq!(trial.desk.cards.len(), 1);
    assert!(trial.desk.cards[0].is_final);
    assert_eq!(trial.desk.cards[0].lines[0].value, "Frankenstein (b-6)");
}

#[test]
fn an_action_called_by_its_own_name_keeps_its_approval() {
    let direct = Do("extend_loan", json!({ "loanId": "l-1", "days": 2 }));
    let mut trial = Trial::new(vec![Do("list_loans", json!({})), direct, Say("Done.")]);
    trial.ask("Extend the loan").unwrap();
    assert_eq!((trial.desk.runs.len(), trial.desk.cards.len()), (2, 1));
}

#[test]
fn an_ambiguous_name_becomes_a_question() {
    let ask = Do(
        "ask_person",
        json!({ "question": "Which one?", "choices": ["Marie Durand", "Marie Lopez"] }),
    );
    let mut trial = Trial::new(vec![find("member", "Marie"), ask, Say("Thank you.")]);
    trial.desk.answer = Some("Marie Lopez");
    trial.ask("Who is Marie?").unwrap();
    assert_eq!(trial.desk.questions[0].choices.len(), 2);
    assert_eq!(trial.told(), "Answer of the person: Marie Lopez");
}

#[test]
fn a_name_searched_under_the_wrong_type_is_found() {
    let mut trial = Trial::new(vec![find("member", "Emma"), Say("It is a book.")]);
    trial.ask("Lend Emma").unwrap();
    assert!(
        trial
            .told()
            .starts_with("“Emma” is a name of this type: book.\n[{\"id\":\"b-4\"")
    );
}

#[test]
fn a_repeated_call_stops_even_when_it_succeeds() {
    let mut trial = Trial::new(vec![loans(), loans(), loans()]);
    assert!(matches!(trial.ask("Loans?"), Err(AssistantError::Stuck(_))));
    assert_eq!(trial.desk.runs.len(), 2);
}

#[test]
fn different_failures_also_stop() {
    let lines = (0..6)
        .map(|index| Do("read", json!({ "action": format!("unknown_{index}") })))
        .collect();
    assert!(matches!(
        Trial::new(lines).ask("Loans?"),
        Err(AssistantError::Stuck(_))
    ));
}

#[test]
fn an_unreadable_call_is_told_to_the_model() {
    let mut trial = Trial::new(vec![Unreadable, Say("Sorry.")]);
    trial.ask("Loans?").unwrap();
    assert_eq!(trial.told(), "Failure: the call cannot be read");
}

#[test]
fn a_cut_call_is_never_executed() {
    let cut = Cut(
        "act",
        json!({ "action": "delete_book", "values": { "bookId": "b-1" } }),
    );
    let mut trial = Trial::new(vec![find("book", "Dune"), cut, Say("Sorry.")]);
    trial.ask("Delete Dune").unwrap();
    assert_eq!(trial.desk.runs.len(), 1);
    assert!(trial.told().contains("not executed"));
}

#[test]
fn an_empty_answer_gets_one_more_chance() {
    let mut trial = Trial::new(vec![Say(""), Say("Here I am.")]);
    assert_eq!(trial.ask("Hello").unwrap(), "Here I am.");
    assert!(matches!(
        Trial::new(vec![Say(""), Say("")]).ask("Hello"),
        Err(AssistantError::Stuck(_))
    ));
}

#[test]
fn stopping_during_an_approval_keeps_a_valid_conversation() {
    let mut trial = Trial::new(vec![loans(), extend(json!(10)), Say("Hello.")]);
    trial.desk.reply = ApprovalReply::Refused;
    trial.desk.stop = Some(Stop::default());
    assert!(matches!(trial.ask("Extend"), Err(AssistantError::Stopped)));
    assert_eq!(trial.desk.runs.len(), 1);
    trial.desk.stop = None;
    assert_eq!(trial.ask("Hello").unwrap(), "Hello.");
}

#[test]
fn the_conversation_only_grows_until_the_memory_is_full() {
    let lines = vec![Say("One."), loans(), Say("Two."), Full, Say("Three.")];
    let mut trial = Trial::new(lines);
    for request in ["First", "Second", "Third"] {
        trial.ask(request).unwrap();
    }
    let seen = trial.seen.lock().unwrap();
    for pair in seen[..4].windows(2) {
        assert_eq!(pair[0].0, pair[1].0);
        assert!(pair[1].1.starts_with(&pair[0].1), "the start changed");
    }
    assert_eq!(seen[4].0, 1);
    assert!(seen[4].1.len() < seen[3].1.len());
    assert!(
        trial
            .desk
            .events
            .iter()
            .any(|event| matches!(event, Event::Forgotten(2)))
    );
}

#[test]
fn the_pages_of_a_long_answer_stay_readable() {
    let mut settings = Settings::default();
    settings.conversation.tool_answer_length = 80;
    let page = Do(
        "read",
        json!({ "action": "list_loans", "values": {}, "page": 2 }),
    );
    let mut trial = Trial::with(settings, vec![loans(), page, Say("Read.")]);
    trial.ask("Loans?").unwrap();
    assert_eq!(trial.desk.runs.len(), 1);
    assert!(trial.told().contains("(page 2 of"));
}

#[test]
fn the_documents_answer_in_french_too() {
    let settings = Settings {
        language: Some(Language::Fr),
        ..Settings::default()
    };
    let read = Do(
        "consulter_documents",
        json!({ "question": "map room register" }),
    );
    let mut trial = Trial::with(settings, vec![read, Say("Au second étage.")]);
    trial.ask("Où est la salle des cartes ?").unwrap();
    assert!(trial.told().contains("green register"), "{}", trial.told());
}

#[test]
fn the_close_actions_go_with_the_request() {
    let mut trial = Trial::new(vec![Say("Yes.")]);
    trial.ask("Which loans are late?").unwrap();
    let seen = trial.seen.lock().unwrap();
    let Message::Person(text) = &seen[0].1[0] else {
        panic!("no request")
    };
    assert!(text.contains("list_loans (read)") && text.ends_with("Which loans are late?"));
}

#[test]
fn the_same_change_is_made_once_per_request() {
    let again = || vec![loans(), extend(json!(10)), extend(json!(10)), Say("Done.")];
    let mut trial = Trial::new([again(), again()].into_iter().flatten().collect());
    trial.ask("Extend the loan").unwrap();
    assert_eq!(trial.desk.library.records("loans")[0]["daysLeft"], 16);
    trial.ask("Once more").unwrap();
    assert_eq!(trial.desk.library.records("loans")[0]["daysLeft"], 26);
}

#[test]
fn a_change_wanted_twice_shows_a_second_card() {
    let ten = || extend(json!(10));
    let mut trial = Trial::new(vec![loans(), ten(), ten(), ten(), Say("Done.")]);
    trial.ask("Extend the loan by 10 days, two times").unwrap();
    assert_eq!(trial.desk.library.records("loans")[0]["daysLeft"], 26);
    let [first, second] = &trial.desk.cards[..] else {
        panic!("two cards")
    };
    assert!(second.lines[0].value.contains("already made"));
    assert!(second.is_repeated && !first.is_repeated);
    assert_eq!(second.lines[1..], first.lines);
}

#[test]
fn a_full_memory_gives_the_cards_back() {
    let mut trial = Trial::new(vec![
        Say("One."),
        Say("Two."),
        Say("Three."),
        Full,
        Full,
        Say("Four."),
    ]);
    for _ in 0..4 {
        trial.ask("Which loans are late?").unwrap();
    }
    let seen = trial.seen.lock().unwrap();
    let Some((_, messages)) = seen.last() else {
        panic!("no message")
    };
    let [Message::Person(text)] = &messages[..] else {
        panic!("only the present request stays")
    };
    assert!(text.contains("list_loans (read)"));
}

#[test]
fn a_change_wanted_twice_is_recognised_without_grouped_values() {
    let ten = || {
        Do(
            "act",
            json!({ "action": "extend_loan", "loanId": "l-1", "days": 10 }),
        )
    };
    let mut trial = Trial::new(vec![loans(), ten(), ten(), ten(), Say("Done.")]);
    trial.ask("Extend the loan by 10 days, two times").unwrap();
    assert_eq!(trial.desk.cards.len(), 2);
}

#[test]
fn a_refused_change_is_not_shown_three_times() {
    let mut trial = Trial::new(vec![
        loans(),
        extend(json!(10)),
        extend(json!(10)),
        extend(json!(10)),
    ]);
    trial.desk.reply = ApprovalReply::Refused;
    assert!(matches!(trial.ask("Extend"), Err(AssistantError::Stuck(_))));
    assert_eq!(trial.desk.cards.len(), 2);
}

#[test]
fn a_card_already_read_is_only_named() {
    let mut trial = Trial::new(vec![Say("One."), Say("Two."), Say("Three.")]);
    for request in ["Which loans are late?", "Which loans are late?"] {
        trial.ask(request).unwrap();
    }
    trial.assistant.clear().unwrap();
    trial.ask("Which loans are late?").unwrap();
    let seen = trial.seen.lock().unwrap();
    let cards: Vec<_> = seen
        .iter()
        .map(|(_, messages)| {
            let Some(Message::Person(text)) = messages.last() else {
                panic!("no request")
            };
            text.contains("list_loans (read)")
        })
        .collect();
    assert_eq!(cards, [true, false, true]);
}

#[test]
fn a_memory_that_stays_full_ends_the_request() {
    let mut settings = Settings::default();
    settings.conversation.tool_answer_length = 6_000;
    let books = Do("read", json!({ "action": "list_books" }));
    let mut trial = Trial::with(settings, vec![books, Full, Full, Full]);
    let answer = trial.ask("Books?");
    assert!(
        matches!(answer, Err(AssistantError::Model(ModelError::Full))),
        "{answer:?}"
    );
}

#[test]
fn choices_written_as_a_text_stay_separate() {
    let ask = |choices| {
        Do(
            "ask_person",
            json!({ "question": "Which one?", "choices": choices }),
        )
    };
    let lines = vec![
        ask(r#"["yes", "no"]"#),
        Say("Thank you."),
        ask("yes|no"),
        Say("Thank you."),
    ];
    let mut trial = Trial::new(lines);
    trial.ask("First").unwrap();
    trial.ask("Second").unwrap();
    for question in &trial.desk.questions {
        assert_eq!(question.choices, ["yes", "no"]);
    }
    assert_eq!(trial.desk.questions.len(), 2);
}

#[test]
fn one_form_carries_several_questions() {
    let form = json!({
        "question": "Which book?", "choices": ["Dune", "Emma"], "several": "true",
        "more": r#"["How many days?", "", null, {}]"#
    });
    let mut trial = Trial::new(vec![Do("ask_person", form), Say("Thank you.")]);
    trial.desk.answer = Some("Dune");
    trial.ask("Extend a loan").unwrap();
    let [book, days] = &trial.desk.questions[..] else {
        panic!("two questions")
    };
    assert!(book.is_multiple && !days.is_multiple && days.choices.is_empty());
    assert_eq!(
        trial.told(),
        "Answer of the person: \n- Which book? Dune\n- How many days? Dune"
    );
}

#[test]
fn a_corrected_change_is_not_repeated() {
    let lines = vec![loans(), extend(json!(10)), extend(json!(14)), Say("Done.")];
    let mut trial = Trial::new(lines);
    trial.desk.reply = ApprovalReply::Granted(json!({ "days": 14 }).as_object().unwrap().clone());
    trial.ask("Extend the loan").unwrap();
    assert_eq!(trial.desk.cards.len(), 1);
    assert_eq!(trial.desk.library.records("loans")[0]["daysLeft"], 20);
}

#[test]
fn a_page_is_found_whatever_the_form_of_the_values() {
    let mut settings = Settings::default();
    settings.conversation.tool_answer_length = 200;
    let books = |values: Value| {
        Do(
            "read",
            json!({ "action": "list_books", "values": values, "page": 2 }),
        )
    };
    let lines = vec![
        find("book", ""),
        books(json!({})),
        books(json!("{}")),
        Say("Done."),
    ];
    let mut trial = Trial::with(settings, lines);
    trial.ask("All the books").unwrap();
    assert_eq!(trial.desk.runs.len(), 1);
}

#[test]
fn a_step_tells_what_is_searched() {
    let mut trial = Trial::new(vec![find("book", "Dune"), find("book", ""), Say("Done.")]);
    trial.ask("Dune?").unwrap();
    let titles: Vec<_> = trial
        .desk
        .events
        .iter()
        .filter_map(|event| match event {
            Event::Started(step) => Some(step.title.as_str()),
            _ => None,
        })
        .collect();
    assert!(
        titles[0].ends_with(": book, Dune") && titles[1].ends_with(": book"),
        "{titles:?}"
    );
}

#[test]
fn a_refused_request_does_not_stay_in_the_conversation() {
    let request = "Extend the loan of Dune by 10 days";
    let mut trial = Trial::new(vec![Say("Hello."), Refuse, Say("Yes."), Say("Yes.")]);
    trial.ask("Hello").unwrap();
    assert!(trial.ask(request).is_err());
    trial.ask(request).unwrap();
    trial.ask(request).unwrap();
    let seen = trial.seen.lock().unwrap();
    let last = |count: usize| {
        let (epoch, messages) = &seen[count];
        let Some(Message::Person(text)) = messages.last() else {
            panic!("no request")
        };
        (*epoch, messages.len(), text.contains("already described"))
    };
    // The actions are described again, because the first description left with the refusal.
    assert_eq!(last(2), (1, 3, false));
    assert_eq!(last(3), (1, 5, true));
}

#[test]
fn a_kept_conversation_continues_with_what_it_had_read() {
    let mut first = Trial::new(vec![loans(), Say("Dune is late.")]);
    first.ask("Which loans?").unwrap();
    let kept = first.assistant.kept();
    assert_eq!(
        kept.said,
        [
            Said::Person("Which loans?".into()),
            Said::Assistant("Dune is late.".into())
        ]
    );
    // As it comes back from a file.
    let kept = serde_json::from_value(json!(kept)).unwrap();

    let mut second = Trial::new(vec![extend(json!(10)), Say("Done.")]);
    second.assistant.resume(kept).unwrap();
    second.ask("Extend it").unwrap();
    assert_eq!(second.desk.cards.len(), 1, "{}", second.told());
    let seen = second.seen.lock().unwrap();
    assert_eq!(seen[0].1.len(), 5);
    drop(seen);
    second.assistant.clear().unwrap();
    assert_eq!(second.assistant.kept(), Kept::default());
}

#[test]
fn an_invented_identifier_stays_refused_in_a_kept_conversation() {
    let invented = || {
        Do(
            "act",
            json!({ "action": "extend_loan", "values": { "loanId": "zz-999", "days": 10 } }),
        )
    };
    let mut first = Trial::new(vec![invented(), Say("I do not know it.")]);
    first.ask("Extend it").unwrap();
    assert!(first.desk.cards.is_empty());
    let mut second = Trial::new(vec![invented(), Say("I do not know it.")]);
    second.assistant.resume(first.assistant.kept()).unwrap();
    second.ask("Extend it").unwrap();
    assert!(second.desk.cards.is_empty(), "{}", second.told());
}
