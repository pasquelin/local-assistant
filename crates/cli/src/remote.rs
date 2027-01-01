//! The person, seen from the engine: the application behind the link shows the cards and runs the actions.
use std::sync::{Mutex, MutexGuard, PoisonError};

use agent_client_protocol::{
    Client, Error, JsonRpcNotification, JsonRpcRequest, JsonRpcResponse,
    v1::{
        ConnectionTo,
        schema::{
            ContentChunk, CreateElicitationRequest, ElicitationAction, ElicitationFormMode,
            ElicitationSchema, ElicitationSessionScope, PermissionOption, PermissionOptionKind,
            RequestPermissionOutcome, RequestPermissionRequest, SessionId, SessionNotification,
            SessionUpdate, ToolCall, ToolCallContent, ToolCallStatus, ToolCallUpdate,
            ToolCallUpdateFields, ToolKind,
        },
    },
};
use local_assistant_core::{
    Approval, ApprovalReply, Event, Host, Language, Question, Stop,
    roles::OnlineUse,
    values::{Values, plain},
};
use local_assistant_models::stopped;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use tokio::runtime::Handle;

use crate::{
    desk::{card_lines, now, on_one_line},
    mcp::Servers,
};

/// Whole approval card, in the `_meta` of the form.
const APPROVAL: &str = "local-assistant/approval";
/// The questions, in the `_meta` of their form.
const QUESTIONS: &str = "local-assistant/questions";

/// Session of the cards that another assistant asks for.
const OUTER: &str = "outer";
const ANSWER: &str = "answer";

/// Asks the application to execute one of its actions.
#[derive(Clone, Debug, Serialize, Deserialize, JsonRpcRequest)]
#[request(method = "_local-assistant/run", response = RunResponse)]
#[serde(rename_all = "camelCase")]
struct RunRequest {
    session_id: SessionId,
    action: String,
    values: Values,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonRpcResponse)]
#[serde(rename_all = "camelCase")]
struct RunResponse {
    text: String,
    #[serde(default)]
    is_error: bool,
}

/// The conversation leaves the computer for this request.
#[derive(Clone, Debug, Serialize, Deserialize, JsonRpcNotification)]
#[notification(method = "_local-assistant/online")]
#[serde(rename_all = "camelCase")]
struct UsesOnline {
    session_id: SessionId,
    address: String,
    model: String,
}

/// The person must know that the assistant does not remember everything.
#[derive(Clone, Debug, Serialize, Deserialize, JsonRpcNotification)]
#[notification(method = "_local-assistant/forgotten")]
#[serde(rename_all = "camelCase")]
struct Forgotten {
    session_id: SessionId,
    count: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonRpcNotification)]
#[notification(method = "_local-assistant/card-closed")]
#[serde(rename_all = "camelCase")]
struct CardClosed {
    session_id: SessionId,
}

pub type Connection = ConnectionTo<Client>;

pub fn failure(error: impl std::fmt::Display) -> Error {
    Error::internal_error().data(error.to_string())
}

pub fn refused(reason: impl Into<Value>) -> Error {
    Error::invalid_params().data(reason.into())
}

/// A thread that stopped in the middle must not block the next request.
pub fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Gives the turns in the order of the requests: the conversation does not wait for all the cards
/// of another assistant.
pub type Turns = tokio::sync::Mutex<()>;

/// The person, behind the application.
pub struct Remote<'a> {
    pub link: &'a Connection,
    /// Taken while a card is open: the person reads one card at a time.
    pub cards: &'a Turns,
    pub id: SessionId,
    pub servers: Option<&'a Servers>,
    pub stop: Stop,
    pub has_forms: bool,
    pub language: Language,
    pub calls: usize,
}

/// One value of a card, in the few types that a form accepts.
fn property(label: &str, value: &Value, schema: &Map<String, Value>) -> Value {
    let kind = match value {
        Value::Bool(_) => "boolean",
        Value::Number(number) if number.is_i64() || number.is_u64() => {
            // A length of 2 stays a number if the action accepts 2.5.
            if schema.get("type") == Some(&json!("number")) {
                "number"
            } else {
                "integer"
            }
        }
        Value::Number(_) => "number",
        _ => "string",
    };
    let mut own = json!({ "type": kind, "title": on_one_line(label), "default": value });
    // A form accepts fewer limits than a JSON Schema. The engine checks the value again after it.
    let whole = |value: &Value| value.as_i64().map(Value::from);
    for (name, limit) in schema {
        let limit = match (name.as_str(), kind) {
            ("description", _) => limit.is_string().then(|| limit.clone()),
            ("minimum" | "maximum", "integer") => whole(limit),
            ("minimum" | "maximum", "number") => limit.is_number().then(|| limit.clone()),
            ("minLength" | "maxLength", "string") => whole(limit),
            ("enum", "string") => limit.as_array().map(|all| {
                all.iter()
                    .filter(|choice| choice.is_string())
                    .cloned()
                    .collect()
            }),
            _ => None,
        };
        if let Some(limit) = limit {
            own[name] = limit;
        }
    }
    own
}

fn form(properties: Map<String, Value>) -> Result<ElicitationSchema, Error> {
    let required: Vec<_> = properties.keys().collect();
    serde_json::from_value(
        json!({ "type": "object", "required": required, "properties": properties }),
    )
    .map_err(failure)
}

impl<'a> Remote<'a> {
    /// The person, for another assistant than the one of the application.
    pub fn outer(
        link: &'a Connection,
        cards: &'a Turns,
        stop: Stop,
        has_forms: bool,
        language: Language,
    ) -> Self {
        Self {
            link,
            cards,
            id: SessionId::new(OUTER),
            servers: None,
            stop,
            has_forms,
            language,
            calls: 0,
        }
    }
}

impl Remote<'_> {
    /// Waits for the application, or for the stop of the person.
    fn wait<T>(&self, answer: impl Future<Output = Result<T, Error>>) -> Result<T, Error> {
        Handle::current().block_on(async {
            tokio::select! {
                // A card answered after a stop is a no.
                biased;
                () = stopped(&self.stop) => {
                    Err(refused("stopped"))
                }
                answer = answer => answer,
            }
        })
    }

    /// Shows a card, after the end of the one that is open.
    fn card<R: JsonRpcRequest>(&self, request: R) -> Result<R::Response, Error> {
        let _turn = self.wait(async { Ok(self.cards.lock().await) })?;
        let reply = self.wait(self.link.send_request(request).block_task());
        if self.servers.is_none() && self.stop.is_stopped() {
            // The other assistant left, or no longer waits. The application knows the stops of its own requests.
            let session_id = self.id.clone();
            let _ = self.link.send_notification(CardClosed { session_id });
        }
        reply
    }

    fn tell(&self, update: SessionUpdate) {
        // A closed application is seen at the next question.
        let _ = self
            .link
            .send_notification(SessionNotification::new(self.id.clone(), update));
    }

    fn show(
        &self,
        text: String,
        properties: Map<String, Value>,
        meta: Map<String, Value>,
    ) -> Result<Option<Values>, Error> {
        let scope = ElicitationSessionScope::new(self.id.clone());
        let mode = ElicitationFormMode::new(scope, form(properties)?);
        let request = CreateElicitationRequest::new(mode, text).meta(meta);
        let reply = self.card(request)?;
        // Without a clear yes, the answer is no.
        let ElicitationAction::Accept(accepted) = reply.action else {
            return Ok(None);
        };
        let content =
            serde_json::to_value(accepted.content.unwrap_or_default()).map_err(failure)?;
        Ok(content.as_object().cloned())
    }

    /// For an application without forms: yes or no, without correction.
    fn permit(
        &self,
        approval: &Approval,
        text: String,
        meta: Map<String, Value>,
    ) -> Result<bool, Error> {
        let fields = ToolCallUpdateFields::new()
            .title(on_one_line(&approval.action))
            .content(vec![ToolCallContent::from(text)]);
        let options = vec![
            PermissionOption::new("accept", "✓", PermissionOptionKind::AllowOnce),
            PermissionOption::new("refuse", "✗", PermissionOptionKind::RejectOnce),
        ];
        let call = ToolCallUpdate::new(self.call(), fields);
        let request = RequestPermissionRequest::new(self.id.clone(), call, options).meta(meta);
        let reply = self.card(request)?;
        Ok(match reply.outcome {
            RequestPermissionOutcome::Selected(chosen) => chosen.option_id.to_string() == "accept",
            _ => false,
        })
    }

    fn call(&self) -> String {
        format!("call-{}", self.calls)
    }
}

impl Host for Remote<'_> {
    fn run(&mut self, action: &str, values: &Values) -> Result<String, String> {
        if let Some(answer) = self.servers.and_then(|own| own.run(action, values)) {
            return answer;
        }
        let request = RunRequest {
            session_id: self.id.clone(),
            action: action.to_string(),
            values: values.clone(),
        };
        // Not cut by a stop: the person must know if the change is done.
        let answer = Handle::current()
            .block_on(self.link.send_request(request).block_task())
            .map_err(|error| {
                format!("{error}. If it was a change, it may be done: read before you do it again")
            })?;
        if answer.is_error {
            Err(answer.text)
        } else {
            Ok(answer.text)
        }
    }

    fn approve(&mut self, approval: &Approval) -> ApprovalReply {
        let meta = Map::from_iter([(APPROVAL.to_string(), json!(approval))]);
        let reply = if self.has_forms {
            let properties = approval
                .fields
                .iter()
                .map(|field| {
                    (
                        field.name.clone(),
                        property(&field.label, &field.value, &field.schema),
                    )
                })
                .collect();
            self.show(
                card_lines(approval, self.language, false).join("\n"),
                properties,
                meta,
            )
        } else {
            self.permit(
                approval,
                card_lines(approval, self.language, true).join("\n"),
                meta,
            )
            .map(|is_accepted| is_accepted.then(Values::new))
        };
        match reply {
            Ok(Some(edits)) => ApprovalReply::Granted(edits),
            Ok(None) | Err(_) => ApprovalReply::Refused,
        }
    }

    fn ask(&mut self, questions: &[Question]) -> Option<Vec<Vec<String>>> {
        if !self.has_forms {
            // The model then writes its question as its answer.
            return None;
        }
        let name = |index: usize| match index {
            0 => ANSWER.to_string(),
            _ => format!("{ANSWER}-{}", index + 1),
        };
        let properties = questions.iter().enumerate().map(|(index, own)| {
            let title = on_one_line(&own.question);
            let mut value = json!({ "type": "string" });
            if !own.choices.is_empty() {
                value["enum"] = json!(own.choices);
            }
            let property = if own.is_multiple {
                json!({ "type": "array", "title": title, "items": value })
            } else {
                value["title"] = title.into();
                value
            };
            (name(index), property)
        });
        let texts: Vec<_> = questions.iter().map(|own| own.question.as_str()).collect();
        let meta = Map::from_iter([(QUESTIONS.to_string(), json!(questions))]);
        let reply = self
            .show(texts.join("\n"), properties.collect(), meta)
            .ok()??;
        let answers = (0..questions.len()).map(|index| match reply.get(&name(index)) {
            Some(Value::Array(own)) => own.iter().map(plain).collect(),
            own => own.map(plain).into_iter().collect(),
        });
        Some(answers.collect())
    }

    fn event(&mut self, event: Event) {
        match event {
            Event::Text(text) => {
                self.tell(SessionUpdate::AgentMessageChunk(ContentChunk::new(
                    text.into(),
                )));
            }
            Event::Started(step) => {
                self.calls += 1;
                let kind = if step.is_change {
                    ToolKind::Edit
                } else {
                    ToolKind::Read
                };
                let call = ToolCall::new(self.call(), on_one_line(&step.title))
                    .kind(kind)
                    .status(ToolCallStatus::InProgress)
                    .raw_input(
                        json!({ "tool": step.tool, "action": step.action, "values": step.values }),
                    );
                self.tell(SessionUpdate::ToolCall(call));
            }
            Event::Ended { is_done, answer } => {
                let status = if is_done {
                    ToolCallStatus::Completed
                } else {
                    ToolCallStatus::Failed
                };
                let fields = ToolCallUpdateFields::new()
                    .status(status)
                    .content(vec![ToolCallContent::from(answer)]);
                self.tell(SessionUpdate::ToolCallUpdate(ToolCallUpdate::new(
                    self.call(),
                    fields,
                )));
            }
            Event::Online(OnlineUse { address, model, .. }) => {
                let _ = self.link.send_notification(UsesOnline {
                    session_id: self.id.clone(),
                    address,
                    model,
                });
            }
            Event::Forgotten(count) => {
                let session_id = self.id.clone();
                let _ = self.link.send_notification(Forgotten { session_id, count });
            }
        }
    }

    fn now(&self) -> String {
        now()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_form_carries_any_schema_of_a_value() {
        let own = |value, schema: Value| {
            let schema = schema.as_object().cloned().unwrap_or_default();
            property("Value", &value, &schema)
        };
        let size = own(
            json!("short"),
            json!({ "type": ["string", "null"], "enum": ["short", "long", null] }),
        );
        assert_eq!(size["enum"], json!(["short", "long"]));
        let label = property("a\u{202e}\nb", &json!(""), &Map::new());
        assert_eq!(label["title"], "a� ⏎ b");
        let days = own(
            json!(2),
            json!({ "type": "integer", "minimum": 0.5, "maximum": 30 }),
        );
        assert_eq!((days.get("minimum"), &days["maximum"]), (None, &json!(30)));
        let fields = [
            ("size", size),
            ("days", days),
            ("urgent", own(json!(true), json!({}))),
        ];
        assert!(
            form(
                fields
                    .map(|(name, own)| (name.to_string(), own))
                    .into_iter()
                    .collect()
            )
            .is_ok()
        );
    }
}
