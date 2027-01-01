//! Three tools for another assistant. Their names never follow the language of the person.
use serde_json::{Map, Value, json};

use crate::{
    Language,
    approval::{Approval, ApprovalLine, ApprovalReply},
    conversation::{Event, Host, Question},
    roles::{Call, ToolCard},
    texts::{Named, fill, texts},
    values::Values,
};

pub const SEARCH: &str = "search";
pub const READ: &str = "read";
pub const ACT: &str = "act";

/// What another assistant reads before its first call.
pub fn cards(application: &str) -> [ToolCard; 3] {
    let texts = texts(Language::En);
    let card = |name: &str, about: &str, values: &[&Named], required: &[&str]| {
        let own = values.iter().map(|value| {
            let kind = match value.name {
                "values" => "object",
                "page" => "integer",
                _ => "string",
            };
            let schema = json!({ "type": kind, "description": value.about });
            (value.name.to_string(), schema)
        });
        let properties: Map<_, _> = own.collect();
        ToolCard {
            name: name.into(),
            about: fill(about, &[application]),
            input: json!({ "type": "object", "properties": properties, "required": required }),
        }
    };
    let (action, values, page) = (&texts.action, &texts.values, &texts.page);
    [
        card(
            SEARCH,
            "Finds the possible actions of {}, with their identifiers and their values. Use it first.",
            &[&texts.search_request],
            &["request"],
        ),
        card(READ, texts.read.about, &[action, values, page], &["action"]),
        card(ACT, texts.act.about, &[action, values], &["action"]),
    ]
}

/// The same call, with the names that the engine uses in the language of the person.
pub fn translated(tool: &str, given: &Values, language: Language) -> Option<Call> {
    let own = texts(language);
    let tool = match tool {
        SEARCH => own.search.name,
        READ => own.read.name,
        ACT => own.act.name,
        _ => return None,
    };
    let names = [
        ("request", own.search_request.name),
        ("action", own.action.name),
        ("values", own.values.name),
        ("page", own.page.name),
    ];
    let values: Map<_, _> = names
        .into_iter()
        .filter_map(|(name, own)| Some((own.to_string(), given.get(name)?.clone())))
        .collect();
    Some(Call {
        tool: tool.to_string(),
        values: Value::Object(values),
    })
}

/// The interface of the application, with a card that tells who asks.
pub struct Asked<'a> {
    pub asker: ApprovalLine,
    pub host: &'a mut dyn Host,
}

impl Host for Asked<'_> {
    fn run(&mut self, action: &str, values: &Values) -> Result<String, String> {
        self.host.run(action, values)
    }

    fn approve(&mut self, approval: &Approval) -> ApprovalReply {
        let mut approval = approval.clone();
        approval.lines.insert(0, self.asker.clone());
        self.host.approve(&approval)
    }

    fn ask(&mut self, questions: &[Question]) -> Option<Vec<Vec<String>>> {
        self.host.ask(questions)
    }

    fn event(&mut self, event: Event) {
        self.host.event(event);
    }

    fn now(&self) -> String {
        self.host.now()
    }
}
