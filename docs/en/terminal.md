# Terminal

**English** · [Français](../fr/terminal.md)

The terminal tries the assistant without an application. It uses the same engine.

## Install

There is no ready program yet: build it. You need [Rust](https://rustup.rs), CMake and a C++ compiler.

```bash
cargo build --release
./target/release/local-assistant models            # what is chosen, its licence and its size
./target/release/local-assistant models download   # about 3 GB
./target/release/local-assistant
```

Without another choice, it opens the example library: *Extend the loan of Dune for Marie Durand by 10 days*.

## Commands

| Command | Effect |
|---|---|
| `local-assistant` | Opens a conversation |
| `local-assistant "my request"` | Answers once, then stops |
| `local-assistant models` | Shows the models; `download` and `remove` change them |
| `local-assistant search "my request"` | Shows the actions found, best first |
| `local-assistant mcp` | Checks the MCP servers; `add` and `remove` change them |
| `local-assistant settings` | Shows the settings and where they come from |
| `local-assistant bench` | Measures quality and speed on the example library |
| `local-assistant acp` | Serves an application, with the [protocol](protocol.md) |

- `--application file.json` gives the name, purpose, vocabulary and documents of an application. Its MCP servers execute the actions.
- `--set name=value`, before the command, changes a [setting](settings.md) for this time only.

## In the conversation

- Each tool call is shown, with its values.
- A change shows the approval card: `y` accepts, `c` corrects a value, everything else refuses.
- A question with choices is answered with a number.
- `Ctrl+C` stops the current request. `Ctrl+D` closes.

## Without a person

```bash
local-assistant "Extend the loan of Dune for Marie Durand by 10 days" --json --allow extend_loan
```

Each line is a JSON event; the last one is `answer` or `error`.
Every change is refused, except those given with `--allow`. An action that cannot be undone is always refused.

## Example application

[`examples/library`](../../examples/library) is a small fictional library: books, members and loans. It tries reads, changes, dangers and ambiguous names, without real data.
