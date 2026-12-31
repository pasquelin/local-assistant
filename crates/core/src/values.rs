//! Values of an action: repairs the small mistakes of form, then checks them with the schema.
use serde_json::{Map, Number, Value};

pub type Values = Map<String, Value>;

/// Follows a local reference (`#/$defs/Book`).
fn followed<'a>(schema: &'a Value, root: &'a Values) -> &'a Value {
    let mut schema = schema;
    // A bounded number of steps: a schema can refer to itself.
    for _ in 0..8 {
        let Some(path) = schema.get("$ref").and_then(Value::as_str) else {
            break;
        };
        let mut parts = path.trim_start_matches("#/").split('/');
        let Some(start) = parts.next().and_then(|part| root.get(part)) else {
            break;
        };
        let Some(end) = parts.try_fold(start, |at, part| at.get(part)) else {
            break;
        };
        schema = end;
    }
    schema
}

/// The part of the schema that is not `null`: `anyOf: [Book, null]` gives `Book`.
pub fn useful<'a>(schema: &'a Value, root: &'a Values) -> &'a Value {
    let schema = followed(schema, root);
    let choices = ["anyOf", "oneOf"]
        .iter()
        .find_map(|key| schema.get(key)?.as_array());
    let mut useful = choices
        .into_iter()
        .flatten()
        .filter(|choice| kind(choice) != Some("null"));
    match (useful.next(), useful.next()) {
        (Some(only), None) => followed(only, root),
        _ => schema,
    }
}

pub fn kind(schema: &Value) -> Option<&str> {
    match schema.get("type")? {
        Value::Array(kinds) => kinds
            .iter()
            .filter_map(Value::as_str)
            .find(|kind| *kind != "null"),
        one => one.as_str(),
    }
}

pub fn properties(schema: &Values) -> impl Iterator<Item = (&String, &Value)> {
    schema
        .get("properties")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
}

pub fn is_required(schema: &Values, name: &str) -> bool {
    schema
        .get("required")
        .and_then(Value::as_array)
        .is_some_and(|names| names.iter().any(|known| known == name))
}

/// The only value of an action, when it contains all the others: a small model often forgets it.
pub fn envelope(schema: &Values) -> Option<(&str, &Values)> {
    let mut all = properties(schema);
    let ((name, inner), None) = (all.next()?, all.next()) else {
        return None;
    };
    let inner = useful(inner, schema).as_object()?;
    properties(inner).next().map(|_| (name.as_str(), inner))
}

fn number(text: &str) -> Option<Number> {
    let text = text.trim();
    if let Ok(whole) = text.parse::<i64>() {
        return Some(whole.into());
    }
    if let Some((whole, part)) = text.split_once(',')
        && part.len() == 3
        && whole.trim_start_matches('-') != "0"
    {
        // 1,500 is 1500 or 1.5: only the person knows.
        return None;
    }
    if let Some((whole, part)) = text.split_once('.')
        && part.len() == 3
        && whole.trim_start_matches('-') != "0"
        && part.ends_with('0')
    {
        // 1.500 is 1500 for some persons. The model can write 1500 or 1.5: both are clear.
        return None;
    }
    text.replace(',', ".")
        .parse::<f64>()
        .ok()
        .and_then(Number::from_f64)
}

/// Same value, in the type that the schema asks for. Never guesses a missing value.
fn converted(value: Value, schema: &Value, root: &Values) -> Value {
    let schema = useful(schema, root);
    match (kind(schema), value) {
        (Some("integer" | "number"), Value::String(text)) => {
            number(&text).map_or(Value::String(text), Value::Number)
        }
        (Some("integer"), Value::Number(own)) => match own.as_f64() {
            // 10.0 is the integer 10; 10.5 stays wrong and is refused by the check.
            Some(float) if own.is_f64() && float.fract() == 0.0 && float.abs() < 1e15 => {
                Value::from(float as i64)
            }
            _ => Value::Number(own),
        },
        (Some("boolean"), Value::String(text)) => match text.trim().to_lowercase().as_str() {
            "true" | "yes" | "oui" | "vrai" => Value::Bool(true),
            "false" | "no" | "non" | "faux" => Value::Bool(false),
            _ => Value::String(text),
        },
        (Some("string"), Value::Number(own)) => Value::String(own.to_string()),
        (Some("object" | "array"), Value::String(text)) => match serde_json::from_str(&text) {
            Ok(read @ (Value::Object(_) | Value::Array(_))) => converted(read, schema, root),
            _ => Value::String(text),
        },
        (Some("array"), Value::Array(items)) => {
            let Some(inner) = schema.get("items") else {
                return Value::Array(items);
            };
            items
                .into_iter()
                .map(|item| converted(item, inner, root))
                .collect()
        }
        (Some("object"), Value::Object(values)) => match schema.as_object() {
            Some(schema) => Value::Object(converted_all(values, schema, root)),
            None => Value::Object(values),
        },
        (_, value) => value,
    }
}

fn converted_all(values: Values, schema: &Values, root: &Values) -> Values {
    let known = schema.get("properties").and_then(Value::as_object);
    values
        .into_iter()
        // An optional value left empty is an absent value.
        .filter(|(name, value)| !value.is_null() || is_required(schema, name))
        .map(|(name, value)| {
            let own = known.and_then(|known| known.get(&name));
            let value = match own {
                Some(own) => converted(value, own, root),
                None => value,
            };
            (name, value)
        })
        .collect()
}

/// Repairs what a small model often gets wrong: text around an object, envelope, types.
pub fn repaired(values: Value, schema: &Values) -> Values {
    let mut values = match values {
        Value::Object(values) => values,
        Value::String(text) => match serde_json::from_str(&text) {
            Ok(Value::Object(values)) => values,
            _ => Values::new(),
        },
        _ => Values::new(),
    };
    if let Some((name, _)) = envelope(schema)
        && !values.is_empty()
        && !values.contains_key(name)
    {
        values = Values::from_iter([(name.to_string(), Value::Object(values))]);
    }
    converted_all(values, schema, schema)
}

/// Every reason why the action would refuse the values, in one text for the model.
pub fn check(values: &Values, schema: &Values) -> Result<(), String> {
    if schema.is_empty() {
        return Ok(());
    }
    let mut problems: Vec<String> = Vec::new();
    if properties(schema).next().is_some() {
        let unknown = values
            .keys()
            .filter(|name| properties(schema).all(|(own, _)| own != *name));
        problems.extend(unknown.map(|name| format!("unknown value \"{name}\"")));
    }
    let schema = Value::Object(schema.clone());
    let validator = jsonschema::validator_for(&schema).map_err(|error| error.to_string())?;
    let values = Value::Object(values.clone());
    problems.extend(validator.iter_errors(&values).map(|error| {
        let place = error.instance_path().to_string();
        if place.is_empty() {
            error.to_string()
        } else {
            format!("{place}: {error}")
        }
    }));
    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems.join("; "))
    }
}

/// Values of an action, one per line, as the model reads them.
pub fn described(schema: &Values) -> String {
    let mut lines = Vec::new();
    describe(schema, schema, 0, &mut lines);
    lines.join("\n")
}

const DEEPEST: usize = 3;

fn describe(schema: &Values, root: &Values, depth: usize, lines: &mut Vec<String>) {
    for (name, own) in properties(schema) {
        let inner = useful(own, root);
        let mut line = format!("{}- {name}: {}", "  ".repeat(depth), kind_text(inner, root));
        if is_required(schema, name) {
            line.push_str(", required");
        }
        let about = ["description", "title"]
            .iter()
            .find_map(|key| own.get(key).or_else(|| inner.get(key))?.as_str());
        if let Some(about) = about {
            line.push_str(" — ");
            line.push_str(about);
        }
        lines.push(line);
        let nested = if kind(inner) == Some("array") {
            inner.get("items").map(|items| useful(items, root))
        } else {
            Some(inner)
        };
        if let Some(nested) = nested.and_then(Value::as_object)
            && depth < DEEPEST
        {
            describe(nested, root, depth + 1, lines);
        }
    }
}

fn kind_text(schema: &Value, root: &Values) -> String {
    if let Some(choices) = schema.get("enum").and_then(Value::as_array) {
        let choices: Vec<_> = choices.iter().map(plain).collect();
        return choices.join(" | ");
    }
    let mut text = match (kind(schema), schema.get("items")) {
        (Some("array"), Some(items)) => {
            format!("list of {}", kind_text(useful(items, root), root))
        }
        (kind, _) => kind.unwrap_or("any").to_string(),
    };
    if let Some(format) = schema.get("format").and_then(Value::as_str) {
        text = format!("{text} ({format})");
    }
    let bound = |key: &str| schema.get(key).map(Value::to_string);
    match (bound("minimum"), bound("maximum")) {
        (Some(low), Some(high)) => text.push_str(&format!(" {low} to {high}")),
        (Some(low), None) => text.push_str(&format!(" from {low}")),
        (None, Some(high)) => text.push_str(&format!(" up to {high}")),
        (None, None) => {}
    }
    text
}

/// A value as a person reads it: a text loses its quotation marks.
pub fn plain(value: &Value) -> String {
    value
        .as_str()
        .map_or_else(|| value.to_string(), ToString::to_string)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn object(value: Value) -> Values {
        value.as_object().unwrap().clone()
    }

    fn loan() -> Values {
        object(json!({
            "type": "object",
            "required": ["book", "days"],
            "properties": {
                "book": { "type": "string", "description": "Title of the book" },
                "days": { "type": "integer", "minimum": 1, "maximum": 30 },
                "urgent": { "type": ["boolean", "null"] }
            }
        }))
    }

    #[test]
    fn repairs_the_types_and_drops_empty_values() {
        let values = repaired(
            json!({ "book": 1984, "days": "10", "urgent": null }),
            &loan(),
        );
        assert_eq!(
            Value::Object(values.clone()),
            json!({ "book": "1984", "days": 10 })
        );
        assert_eq!(check(&values, &loan()), Ok(()));
    }

    #[test]
    fn never_guesses_an_ambiguous_number() {
        let read = |text| number(text).map(|number| number.to_string());
        assert_eq!(read("2,5").as_deref(), Some("2.5"));
        assert_eq!(read("0,125").as_deref(), Some("0.125"));
        assert_eq!(
            (read("1,500"), read("1,500.5"), read("two")),
            (None, None, None)
        );
        assert_eq!((read("1.500"), read("12.250")), (None, None));
        assert_eq!(read("-0.500").as_deref(), Some("-0.5"));
        for clear in ["1.5", "12.25", "48.856", "0.5"] {
            assert_eq!(read(clear).as_deref(), Some(clear));
        }
    }

    #[test]
    fn reads_an_object_written_as_text() {
        let values = repaired(json!(r#"{"book":"Dune","days":10.0}"#), &loan());
        assert_eq!(Value::Object(values), json!({ "book": "Dune", "days": 10 }));
    }

    #[test]
    fn refuses_what_it_cannot_repair() {
        for values in [
            json!({ "book": "Dune" }),
            json!({ "book": "Dune", "days": 31 }),
            json!({ "book": "Dune", "days": 1.5 }),
            json!({ "book": "Dune", "days": 3, "colour": "red" }),
        ] {
            assert!(
                check(&repaired(values.clone(), &loan()), &loan()).is_err(),
                "{values}"
            );
        }
    }

    #[test]
    fn adds_the_forgotten_envelope_through_a_reference() {
        let schema = object(json!({
            "type": "object",
            "required": ["input"],
            "properties": { "input": { "$ref": "#/$defs/Loan" } },
            "$defs": { "Loan": Value::Object(loan()) }
        }));
        let values = repaired(json!({ "book": "Dune", "days": "3" }), &schema);
        assert_eq!(
            Value::Object(values.clone()),
            json!({ "input": { "book": "Dune", "days": 3 } })
        );
        assert_eq!(check(&values, &schema), Ok(()));
    }

    #[test]
    fn describes_the_values_for_the_model() {
        assert_eq!(
            described(&loan()),
            "- book: string, required — Title of the book\n- days: integer 1 to 30, required\n- urgent: boolean"
        );
    }
}
