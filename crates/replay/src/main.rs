//! Plays one case of `sdk/conformity` in place of the engine: sends its messages, and checks what the SDK sends.
use std::{
    collections::HashMap,
    env, fs,
    io::{self, BufRead, Write},
    process::ExitCode,
    thread,
    time::Duration,
};

use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
struct Case {
    exchange: Vec<Step>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
enum Step {
    /// Messages that the SDK must send, in any order between them.
    Get(Vec<Value>),
    Send(Value),
    /// The program stops here, after this text on its error output.
    Exit {
        code: u8,
        says: String,
    },
    /// The program does not stop when its input closes: the SDK must end it.
    Hang,
}

/// The identifiers chosen by the SDK, under the name that the case gives them.
type Names = HashMap<String, Value>;

/// Tells if `found` holds all that is `expected`. `null` also accepts an absent value.
fn holds(expected: &Value, found: &Value, names: &mut Names) -> bool {
    match (expected, found) {
        (Value::String(name), _) if name.starts_with('$') => {
            names.get(name).is_none_or(|known| known == found) && {
                names.insert(name.clone(), found.clone());
                true
            }
        }
        (Value::Object(expected), Value::Object(found)) => expected
            .iter()
            .all(|(key, own)| holds(own, found.get(key).unwrap_or(&Value::Null), names)),
        (Value::Array(expected), Value::Array(found)) => {
            expected.len() == found.len()
                && expected
                    .iter()
                    .zip(found)
                    .all(|(own, other)| holds(own, other, names))
        }
        // 12 and 12.0 are the same number in JSON.
        (Value::Number(own), Value::Number(other)) => own.as_f64() == other.as_f64(),
        _ => expected == found,
    }
}

fn named(message: &Value, names: &Names) -> Value {
    match message {
        Value::String(name) => names.get(name).unwrap_or(message).clone(),
        Value::Object(own) => own
            .iter()
            .map(|(key, value)| (key.clone(), named(value, names)))
            .collect(),
        Value::Array(own) => own.iter().map(|value| named(value, names)).collect(),
        _ => message.clone(),
    }
}

enum End {
    Done,
    Exit(u8),
    Hang,
}

fn play(case: Case, input: impl BufRead, mut output: impl Write) -> Result<End, String> {
    let mut lines = input.lines();
    let mut names = Names::new();
    for step in case.exchange {
        match step {
            Step::Get(mut expected) => {
                while !expected.is_empty() {
                    let wanted = || json!(expected).to_string();
                    let line = lines
                        .next()
                        .ok_or_else(|| format!("the SDK closed the link before: {}", wanted()))?
                        .map_err(|error| error.to_string())?;
                    let found: Value = serde_json::from_str(&line)
                        .map_err(|error| format!("{error}, in the line: {line}"))?;
                    let place = expected.iter().position(|own| {
                        let mut tried = names.clone();
                        let is_held = holds(own, &found, &mut tried);
                        if is_held {
                            names = tried;
                        }
                        is_held
                    });
                    let place =
                        place.ok_or_else(|| format!("expected: {}\nreceived: {line}", wanted()))?;
                    expected.remove(place);
                }
            }
            Step::Send(message) => {
                writeln!(output, "{}", named(&message, &names))
                    .and_then(|()| output.flush())
                    .map_err(|error| format!("the SDK does not read: {error}"))?;
            }
            Step::Exit { code, says } => {
                // The SDK shows first what it received.
                thread::sleep(Duration::from_millis(200));
                eprintln!("{says}");
                return Ok(End::Exit(code));
            }
            Step::Hang => return Ok(End::Hang),
        }
    }
    if let Some(line) = lines.next() {
        return Err(format!(
            "nothing more expected\nreceived: {}",
            line.unwrap_or_default()
        ));
    }
    Ok(End::Done)
}

/// The settings that the test gives to the SDK.
#[derive(Deserialize)]
struct Settings {
    /// Path of the case.
    replay: String,
    /// The SDK can hide the end of the program: the test reads `ok`, or the error, in this file.
    report: String,
}

fn settings() -> Result<Settings, String> {
    let given: Vec<_> = env::args().skip(1).collect();
    match given.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["--settings", settings, "acp"] => {
            serde_json::from_str(settings).map_err(|error| error.to_string())
        }
        _ => Err(format!(
            "expected: --settings JSON acp\nreceived: {given:?}"
        )),
    }
}

fn run(path: &str) -> Result<End, String> {
    let text = fs::read_to_string(path).map_err(|error| format!("{path}: {error}"))?;
    let case = serde_json::from_str(&text).map_err(|error| format!("{path}: {error}"))?;
    play(case, io::stdin().lock(), io::stdout())
}

fn main() -> ExitCode {
    let end = settings().and_then(|settings| {
        let end = run(&settings.replay);
        let report = end.as_ref().err().map_or("ok", String::as_str);
        fs::write(&settings.report, report)
            .map_err(|error| format!("{}: {error}", settings.report))?;
        end
    });
    match end {
        Ok(End::Done) => ExitCode::SUCCESS,
        Ok(End::Exit(code)) => ExitCode::from(code),
        Ok(End::Hang) => {
            thread::sleep(Duration::from_secs(60));
            ExitCode::FAILURE
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn played(exchange: Value, input: &str) -> (Result<End, String>, String) {
        let case = serde_json::from_value(json!({ "exchange": exchange })).unwrap();
        let mut output = Vec::new();
        let end = play(case, input.as_bytes(), &mut output);
        (end, String::from_utf8(output).unwrap())
    }

    #[test]
    fn answers_with_the_identifier_of_the_sdk() {
        let exchange = json!([
            { "get": [{ "id": "$a", "method": "open" }] },
            { "send": { "id": "$a", "result": {} } }
        ]);
        let (end, output) = played(exchange, "{\"id\":41,\"method\":\"open\",\"more\":1}\n");
        assert!(matches!(end, Ok(End::Done)));
        assert_eq!(output, "{\"id\":41,\"result\":{}}\n");
    }

    #[test]
    fn refuses_a_wrong_a_missing_and_an_extra_message() {
        let exchange = json!([{ "get": [{ "result": { "action": "decline", "content": null } }] }]);
        let refused = |input: &str| played(exchange.clone(), input).0.err().unwrap();
        assert!(refused("{\"result\":{\"action\":\"accept\"}}\n").starts_with("expected"));
        assert!(
            refused("{\"result\":{\"action\":\"decline\",\"content\":{}}}\n")
                .starts_with("expected")
        );
        assert!(refused("").starts_with("the SDK closed"));
        let good = "{\"result\":{\"action\":\"decline\"}}\n";
        assert!(refused(&format!("{good}{good}")).starts_with("nothing more"));
    }

    #[test]
    fn accepts_two_messages_in_any_order() {
        let exchange = json!([{ "get": [{ "method": "a" }, { "method": "b" }] }]);
        let (end, _) = played(exchange, "{\"method\":\"b\"}\n{\"method\":\"a\"}\n");
        assert!(end.is_ok());
    }
}
