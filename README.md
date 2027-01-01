<div align="center">

# local-assistant

### A local AI assistant to put inside your application. It finds the right action, asks for approval, then does the work.

[![Status](https://img.shields.io/badge/status-first%20version-d97757)](docs/en/decisions.md)
[![Docs](https://github.com/pasquelin/local-assistant/actions/workflows/docs.yml/badge.svg?branch=main)](https://github.com/pasquelin/local-assistant/actions/workflows/docs.yml)
[![Rust](https://img.shields.io/badge/engine-Rust-b7410e?logo=rust&logoColor=white)](https://www.rust-lang.org)
[![MCP](https://img.shields.io/badge/MCP-client%20%2B%20server-2b2d30)](docs/en/mcp.md)
[![License: MIT](https://img.shields.io/badge/license-MIT-1e6fbf)](LICENSE)

**English** · **[Français](README.fr.md)**

**[Documentation](docs/en/README.md)** · **[Architecture](docs/en/architecture.md)** · **[Decisions](docs/en/decisions.md)** · **[Issues](https://github.com/pasquelin/local-assistant/issues)**

</div>

---

> **Status: first version, tried on macOS with Apple silicon.** The engine, the terminal and the SDKs for TypeScript, Rust, Python, C#, Java and Kotlin work, each with an example. [Take the program or build it](docs/en/terminal.md#install). An online model is possible. The Windows and Linux programs pass the same tests, but [nobody has tried them with a graphics card yet](docs/en/trials.md#7-windows-and-linux).

## What it does

You write "lend this book to Marie until Friday". The assistant:

1. finds the right action among all those of the application;
2. reads the data it needs;
3. asks a question if a value is missing;
4. shows what it will change and waits for your approval;
5. does it, then gives the result.

It works like a coding agent in a terminal, with two differences. It acts on **your application**, not on code. By default the model runs **on the computer**. An online model is possible, if the application and the person allow it.

## Where it runs

| Target | How | Status |
|---|---|---|
| Terminal | A command, to try and measure without an application | Works |
| Electron | A separate process, linked to the window | Works |
| Rust, Tauri | A program shipped with the application, or the engine as a library | Rust works, Tauri to be tried |
| Web page | A service on the computer | Works on the same computer |
| Other languages | Small SDKs on one shared protocol | TypeScript, Rust, Python, C#, Java and Kotlin work |

## What your application brings

- its list of actions, or an MCP server that gives them;
- its vocabulary: purpose, everyday words and example sentences, per language;
- the way to execute an action;
- its own interface.

The engine contains no data and no rule from any application.

## Documentation

| Subject | Document |
|---|---|
| Purpose and limits | [Scope](docs/en/scope.md) |
| Parts of the project and their exchanges | [Architecture](docs/en/architecture.md) |
| All settings | [Settings](docs/en/settings.md) |
| Describe an application, SDK, messages | [Connect an application](docs/en/protocol.md) |
| Use MCP servers, provide one | [MCP](docs/en/mcp.md) |
| Electron, Rust, web, other languages | [Drivers and SDKs](docs/en/drivers.md) |
| Try the assistant without an application | [Terminal](docs/en/terminal.md) |
| Approvals, secrets, data | [Security](docs/en/security.md) |
| Measurements and training | [Tests](docs/en/tests.md) |
| Results of the trials | [Trials](docs/en/trials.md) |
| Choices made and open | [Decisions](docs/en/decisions.md) |

Scenarios, proofs and training have their own repository: [local-assistant-training](https://github.com/pasquelin/local-assistant-training).

## Contributing

Read [CONTRIBUTING](.github/CONTRIBUTING.md). Report a security problem [privately](.github/SECURITY.md).

## Licence

[MIT](LICENSE). Each model has its own licence, written in its description.
