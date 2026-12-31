//! What the person reads before a change, and what they can correct.
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{
    memory::{Memory, is_identifier, is_uuid},
    values::{self, Values},
};

/// A value that the person can correct.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApprovalField {
    pub name: String,
    pub label: String,
    pub value: Value,
    /// JSON Schema of this value: type, choices, bounds.
    pub schema: Map<String, Value>,
}

/// A value to read only. Names replace the identifiers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovalLine {
    pub label: String,
    pub value: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Approval {
    /// Identifier of the action.
    pub id: String,
    /// What will be done, in one sentence.
    pub action: String,
    /// Why it is dangerous. Empty if it is not.
    pub effect: String,
    /// Nothing can undo the action.
    pub is_final: bool,
    /// This change is already made once for the same request: only a person can want it again.
    pub is_repeated: bool,
    pub lines: Vec<ApprovalLine>,
    pub fields: Vec<ApprovalField>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ApprovalReply {
    Refused,
    /// Accepted, with the values that the person changed.
    Granted(Values),
}

/// The values themselves, without their envelope, and the schema that describes them.
fn body<'a>(values: &'a Values, schema: &'a Values) -> (&'a Values, &'a Values) {
    values::envelope(schema)
        .and_then(|(name, inner)| Some((values.get(name)?.as_object()?, inner)))
        .unwrap_or((values, schema))
}

/// Separates what the person corrects from what they only read. Nothing is cut.
pub fn sorted(
    given: &Values,
    schema: &Values,
    memory: &Memory,
    yes_no: [&str; 2],
) -> (Vec<ApprovalLine>, Vec<ApprovalField>) {
    let (given, inner) = body(given, schema);
    let (mut lines, mut fields) = (Vec::new(), Vec::new());
    for (name, value) in given {
        let own = values::properties(inner)
            .find(|(known, _)| *known == name)
            .map(|(_, own)| own);
        let useful = own.map(|own| values::useful(own, schema));
        let label = own
            .and_then(|own| own.get("title").or_else(|| useful?.get("title"))?.as_str())
            .unwrap_or(name)
            .to_string();
        let text = values::plain(value);
        let is_simple = value.is_string() || value.is_number() || value.is_boolean();
        if is_simple && !is_identifier(name) && !is_uuid(&text) {
            let schema = useful
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            fields.push(ApprovalField {
                name: name.clone(),
                label,
                value: value.clone(),
                schema,
            });
        } else {
            lines.push(ApprovalLine {
                label,
                value: read(value, memory, yes_no),
            });
        }
    }
    (lines, fields)
}

fn read(value: &Value, memory: &Memory, yes_no: [&str; 2]) -> String {
    match value {
        Value::Bool(is_yes) => yes_no[usize::from(!is_yes)].to_string(),
        Value::Array(items) => items
            .iter()
            .map(|item| read(item, memory, yes_no))
            .collect::<Vec<_>>()
            .join(", "),
        Value::Object(values) => values
            .iter()
            .map(|(name, inner)| format!("{name}: {}", read(inner, memory, yes_no)))
            .collect::<Vec<_>>()
            .join("; "),
        _ => {
            let text = values::plain(value);
            memory
                .name_of(&text)
                .map_or(text.clone(), |name| format!("{name} ({text})"))
        }
    }
}

/// Puts the corrections in the values. Only a value of the card can change.
pub fn corrected(
    given: &Values,
    schema: &Values,
    fields: &[ApprovalField],
    edits: Values,
) -> Result<Values, String> {
    let mut next = given.clone();
    let body = match values::envelope(schema) {
        Some((name, _)) if next.contains_key(name) => next.get_mut(name),
        _ => None,
    };
    let edits = edits
        .into_iter()
        .filter(|(name, _)| fields.iter().any(|field| field.name == *name));
    match body.and_then(Value::as_object_mut) {
        Some(inner) => inner.extend(edits),
        None => next.extend(edits),
    }
    let next = values::repaired(Value::Object(next), schema);
    values::check(&next, schema)?;
    Ok(next)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn object(value: Value) -> Values {
        value.as_object().unwrap().clone()
    }

    fn schema() -> Values {
        object(json!({
            "type": "object",
            "properties": { "input": { "type": "object", "properties": {
                "memberId": { "type": "string", "title": "Member" },
                "days": { "type": "integer", "title": "Days", "maximum": 30 },
                "tags": { "type": "array", "items": { "type": "string" } }
            } } }
        }))
    }

    fn given() -> Values {
        object(json!({ "input": { "memberId": "m-7", "days": 10, "tags": ["a", "b"] } }))
    }

    #[test]
    fn shows_names_and_lets_correct_simple_values() {
        let mut memory = Memory::default();
        memory.learn(r#"[{"id":"m-7","name":"Marie Durand"}]"#);
        let (lines, fields) = sorted(&given(), &schema(), &memory, ["yes", "no"]);
        let lines: Vec<_> = lines
            .iter()
            .map(|line| (line.label.as_str(), line.value.as_str()))
            .collect();
        assert_eq!(lines, [("Member", "Marie Durand (m-7)"), ("tags", "a, b")]);
        assert_eq!(fields.len(), 1);
        assert_eq!(
            (fields[0].label.as_str(), &fields[0].value),
            ("Days", &json!(10))
        );
    }

    #[test]
    fn applies_only_the_corrections_of_the_card() {
        let (_, fields) = sorted(&given(), &schema(), &Memory::default(), ["yes", "no"]);
        let edits = object(json!({ "days": "14", "memberId": "m-9" }));
        let next = corrected(&given(), &schema(), &fields, edits).unwrap();
        assert_eq!(
            next["input"],
            json!({ "memberId": "m-7", "days": 14, "tags": ["a", "b"] })
        );
        let too_long = object(json!({ "days": 31 }));
        assert!(corrected(&given(), &schema(), &fields, too_long).is_err());
    }
}
