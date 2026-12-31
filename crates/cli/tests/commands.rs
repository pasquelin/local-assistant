//! The real program, without a model.
#![allow(clippy::unwrap_used, clippy::expect_used, reason = "helpers of tests")]

use std::{path::Path, process::Command};

struct Trial {
    home: tempfile::TempDir,
}

impl Trial {
    fn new() -> Self {
        Self {
            home: tempfile::tempdir().unwrap(),
        }
    }

    /// Output of the program, and whether it succeeded.
    fn run(&self, arguments: &[&str]) -> (bool, String) {
        let output = Command::new(env!("CARGO_BIN_EXE_local-assistant"))
            .args(arguments)
            .env("HOME", self.home.path())
            .env("LANG", "fr_FR.UTF-8")
            .env_remove("LC_ALL")
            .env_remove("LC_MESSAGES")
            .env_remove("XDG_CONFIG_HOME")
            .env_remove("XDG_DATA_HOME")
            .output()
            .unwrap();
        let text = [output.stdout, output.stderr].concat();
        (output.status.success(), String::from_utf8(text).unwrap())
    }
}

#[test]
fn shows_the_models_and_refuses_to_talk_without_them() {
    let trial = Trial::new();
    let (is_done, text) = trial.run(&["models"]);
    assert!(
        is_done && text.contains("* qwen3.5-4b") && text.contains("Apache-2.0"),
        "{text}"
    );
    let (is_done, text) = trial.run(&["Hello"]);
    assert!(
        !is_done && text.contains("missing models") && text.contains("models download"),
        "{text}"
    );
}

#[test]
fn shows_where_each_setting_comes_from() {
    let trial = Trial::new();
    let own = r#"{"locked":["approval"],"search":{"shown":3}}"#;
    let (is_done, text) = trial.run(&[
        "--settings",
        own,
        "--set",
        "approval.write=allow",
        "settings",
    ]);
    assert!(is_done, "{text}");
    for expected in [
        "\"language\": \"fr\"",
        "search.shown: Application",
        "approval.write: locked",
    ] {
        assert!(text.contains(expected), "{expected} is absent: {text}");
    }
    let (is_done, text) = trial.run(&["--set", "colour=red", "settings"]);
    assert!(!is_done && text.contains("colour"), "{text}");
}

#[test]
fn a_missing_mcp_server_does_not_block_the_others() {
    let trial = Trial::new();
    let server = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/books.mjs");
    assert!(
        trial
            .run(&["mcp", "add", "books", "node", server.to_str().unwrap()])
            .0
    );
    assert!(
        trial
            .run(&["mcp", "add", "absent", "local-assistant-absent"])
            .0
    );
    let (is_done, text) = trial.run(&["mcp"]);
    assert!(is_done, "{text}");
    for expected in [
        "books.find (Read) — Find a book",
        "books.burn (Write)",
        "✗ absent",
    ] {
        assert!(text.contains(expected), "{expected} is absent: {text}");
    }
    assert!(trial.run(&["mcp", "remove", "books"]).0);
    assert!(!trial.run(&["mcp"]).1.contains("books.find"));
}

#[test]
fn a_change_of_the_list_keeps_the_other_servers_whole() {
    let trial = Trial::new();
    assert!(
        trial
            .run(&["mcp", "add", "books", "local-assistant-absent"])
            .0
    );
    let (_, path) = trial.run(&["mcp", "remove", "books"]);
    let file = Path::new(path.trim());
    let own = r#"{"mcpServers":{"notes":{"command":"local-assistant-absent","cwd":"/tmp","args":["${LOCAL_ASSISTANT_ABSENT}"]}}}"#;
    std::fs::write(file, own).unwrap();
    assert!(
        trial
            .run(&["mcp", "add", "more", "--url", "https://example.test/mcp"])
            .0
    );
    assert!(std::fs::read_to_string(file).unwrap().contains("\"cwd\""));
    assert!(trial.run(&["mcp", "remove", "more"]).0);
    let (is_done, text) = trial.run(&["mcp"]);
    assert!(
        is_done && text.contains("✗ notes: the variable LOCAL_ASSISTANT_ABSENT"),
        "{text}"
    );
}
