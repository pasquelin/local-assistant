# Drivers and SDKs

**English** · [Français](../fr/drivers.md)

A **driver** starts the assistant from an application, passes messages and stops it.
An **SDK** gives the same functions in one language, with its own types.
Neither contains search, model or interface.

## Targets

| Target | Start | Exchange | Order |
|---|---|---|---|
| Terminal | Same program | Standard input and output | 1 |
| Electron | Program shipped with the application | Standard input and output | 1 |
| Rust, Tauri | Program shipped with the application | Standard input and output | 2 |
| Web page | Service on the computer | Local WebSocket | 3 |

## Terminal

See [terminal](terminal.md). It is also the reference client: a new driver must behave the same way.

## Electron

- The main process starts the assistant program. Models never open inside the application.
- The page goes through the main process, which checks each message.
- The application executes the actions with the session of the person. The assistant receives no token.

## Rust and Tauri

- The engine is written in Rust. An application can start the program, like Electron, or use the engine as a library.
- The separate program is recommended: a model that stops does not close the application. Tauri documents [this method](https://v2.tauri.app/develop/sidecar/).
- The driver stops this program when the application closes.

## Web

A page cannot start a program. Three ways exist:

| Way | Advantage | Limit |
|---|---|---|
| Service on the computer | Local, same engine, same quality | The person must install it |
| Service on a server | Nothing to install | Data leaves the computer; server cost |
| WebAssembly or WebGPU in the page | Local, nothing to install | Not ready: see the [trial](trials.md#6-a-model-inside-a-web-page) |

The first way exists: see [the protocol](protocol.md#with-a-web-page). The service requires a token and refuses unknown pages. Without this, any visited site could command the assistant. See [security](security.md#local-service).

WebAssembly is a different way to run the models, not a different assistant. To keep it possible, the conversation, the search and the approvals must not depend on the computer (files, programs, network). Only the model part changes.

## SDKs for other languages

All SDKs use the same protocol. The first ones cover the most used languages:

| Language | Applications covered | Order |
|---|---|---|
| TypeScript, JavaScript | Electron, Node.js, web | 1 |
| Rust | Tauri, native applications | 2 |
| Python | Scripts, tools, data | 3 |
| C# | Windows, Unity | 4 |
| Java, Kotlin | Desktop, servers | 5 |
| Swift | macOS | On request |
| Go | Tools, servers | On request |

Every SDK of this table exists, except those on request. The TypeScript SDK uses the official ACP kit. Each other SDK carries the small part of the protocol that it needs: this works in every language, and adds almost no dependency.

## Conformity

One set of recorded exchanges, in [`sdk/conformity`](../../sdk/conformity), tests every SDK. An SDK is accepted when it gives the expected messages, refusals included. A new case then tests all the SDKs.

## What an application always provides

1. its name and purpose, in one sentence per language;
2. its actions, or its MCP server;
3. its execution function;
4. its approval card and its question, with its own components.
