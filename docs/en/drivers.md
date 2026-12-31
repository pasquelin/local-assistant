# Drivers and SDKs

**English** · [Français](../fr/drivers.md)

A **driver** starts the assistant from an application, passes messages and stops it.
An **SDK** gives the same functions in one language, with its own types.
Neither contains search, model or interface.

## Targets

| Target | Start | Exchange | Order |
|---|---|---|---|
| Terminal | Same program | Standard input and output | 1 |
| Electron | Utility process | Internal messages | 1 |
| Rust, Tauri | Program shipped with the application | Standard input and output | 2 |
| Web page | Service on the computer | Local WebSocket | 3 |

## Terminal

See [terminal](terminal.md). It is also the reference client: a new driver must behave the same way.

## Electron

- Models open outside the page. The `node-llama-cpp` library [crashes the application](https://node-llama-cpp.withcat.ai/guide/electron) if a page uses it.
- The page goes through the main process, which checks each message.
- The application executes the actions with the session of the person. The assistant receives no token.
- **To be proved first by a trial**: `node-llama-cpp` in a utility process. Its documentation speaks only of the main process.

## Rust and Tauri

- The engine stays in TypeScript. A second engine in Rust would double the maintenance.
- The application ships the assistant program and starts it. Tauri documents [this method with Node.js](https://v2.tauri.app/learn/sidecar-nodejs/).
- The driver stops this program when the application closes.
- **To be proved by a trial**: one program that also contains the native part of `node-llama-cpp`.
- If this trial fails, the application ships a folder: Node.js, the engine and the native part.

## Web

A page cannot start a program. Three ways exist:

| Way | Advantage | Limit |
|---|---|---|
| Service on the computer | Local, same engine, same quality | The person must install it |
| Service on a server | Nothing to install | Data leaves the computer; server cost |
| WebAssembly or WebGPU in the page | Local, nothing to install | Small models, large first download, depends on the browser |

The service on the computer must require a token and refuse unknown pages. Without this, any visited site could command the assistant. See [security](security.md#local-service).

WebAssembly is a different way to run the models, not a different assistant. To keep it possible, the conversation, the search and the approvals must not depend on Node.js. Only the model part changes.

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

If the ACP trial succeeds, its existing kits do part of the work. An SDK then adds only the start of the program, the actions and the approval card. No official ACP kit was found for C#: this SDK needs more work.

## Conformity

One set of recorded exchanges tests every SDK. An SDK is accepted when it gives the expected messages, refusals included.

## What an application always provides

1. its name and purpose, in one sentence per language;
2. its actions, or its MCP server;
3. its execution function;
4. its approval card and its question, with its own components.
