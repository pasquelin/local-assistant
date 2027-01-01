# Terminal

**English** · [Français](../fr/terminal.md)

The terminal tries the assistant without an application. It uses the same engine.

## Install

Each [release](https://github.com/pasquelin/local-assistant/releases) gives the program of each system, the TypeScript SDK, and their SHA-256 in `SHA256SUMS`:

| System | Oldest version | Graphics card |
|---|---|---|
| macOS, Apple silicon | 13.3 | Metal |
| Windows, x64 | 11 | Vulkan |
| Linux, x64 or ARM | The libraries of Ubuntu 24.04 (glibc 2.39) | Vulkan |

- On Windows and Linux, keep the files of the archive together. The program takes the library made for the processor, and the graphics card if its driver knows Vulkan. Without one, or if its memory is too small, it computes with the physical cores of the processor, more slowly.
- On Linux, a download needs the certificates of the system: the package `ca-certificates`, absent from some small images.
- The program has no signature: an application that ships it signs it with its own certificate. Windows and macOS can show a warning for a program that a person downloads alone.

To build it, you need [Rust](https://rustup.rs), CMake and a C++ compiler. On Windows and Linux, this simple build uses only the processor, which must know AVX2: [`scripts/package.sh`](../../scripts/package.sh) builds the one of a release, with the Vulkan SDK.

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
| `local-assistant mcp connect NAME` | Started by another assistant, to use the open application NAME: see [MCP](mcp.md) |
| `local-assistant settings` | Shows the settings and where they come from |
| `local-assistant bench` | Measures quality and speed on the example library |
| `local-assistant page ADDRESS` | Lets one web page use the assistant: see [the protocol](protocol.md#with-a-web-page) |
| `local-assistant acp` | Serves an application, with the [protocol](protocol.md) |

- `--application file.json` gives the name, purpose, vocabulary and documents of an application. Its MCP servers execute the actions.
- `--set name=value`, before the command, changes a [setting](settings.md) for this time only.

## In the conversation

- Each tool call is shown, with its values.
- A change shows the approval card. The arrows choose No, Correct or Yes. No is first: Enter alone never accepts.
- A question shows its choices. The arrows move, the space bar ticks when several choices are possible, Enter sends.
- `/model` changes the model, `/new` erases the conversation, `/settings` shows the settings, `/help` lists the commands. The model never receives these lines.
- Without a real terminal (a pipe, a script), letters and numbers replace the arrows: `y`, `c`, `1, 3`.
- `Ctrl+C` stops the current request. `Ctrl+D` closes.

## Kept conversations

With the setting `conversation.keep`, each conversation stays on this computer. `/conversations` continues a former one.

```bash
local-assistant --resume ID                # continues this conversation
local-assistant conversations              # lists them
local-assistant conversations delete ID    # deletes them
```

## Online model

With the setting `online.allowed`, `/model online` shows what leaves the computer, then asks for the agreement and the key. Read [the settings](settings.md#online-model).

```bash
local-assistant online                          # applications that use an online model
local-assistant online refuse "Little Library"  # withdraws the agreement, at once
```

To replace a key, withdraw the agreement, then accept again.

## Without a person

```bash
local-assistant "Extend the loan of Dune for Marie Durand by 10 days" --json --allow extend_loan
```

Each line is a JSON event; the last one is `answer` or `error`.
Every change is refused, except those given with `--allow`. An action that cannot be undone is always refused.

## Example application

[`examples/library`](../../examples/library) is a small fictional library: books, members and loans. It tries reads, changes, dangers and ambiguous names, without real data.
