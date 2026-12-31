# Decisions

**English** · [Français](../fr/decisions.md)

## Made

| Subject | Decision |
|---|---|
| Audience | Generic library, for any application |
| Repository | Public, MIT licence |
| Documents | English and French |
| First languages of the assistant | English and French |
| Models | Local by default, easy to change; online models possible |
| Online models | Claude, and services that use the OpenAI format |
| Turning online on | The application allows it, then the person turns it on after a warning |
| Changes | After approval |
| Interface | Provided by each application |
| Targets | Terminal, Electron, Rust; web page if possible |
| Protocol | ACP version 1, if a short trial succeeds |
| Web page | Service on the computer first, then a WebAssembly trial |
| SDKs | TypeScript, Rust, Python, C#, then Java and Kotlin |
| MCP servers | The application gives the list; it can allow the person to add some |
| First step | Terminal and Electron together |

## Open

Each line gives a recommendation. None is accepted yet.

| No. | Question | Recommendation | Reason |
|---|---|---|---|
| 1 | In which language is the engine written? | TypeScript | One engine; other languages use an SDK |
| 2 | One package or several? | One repository, one package per SDK | Protocol and SDKs change together |
| 3 | Is the conversation kept after closing? | No by default, can be set | Less data kept |
| 4 | Which systems first? | macOS on Apple silicon, then Windows, then Linux | One system proved before the next |
| 5 | Does the search stay local with an online model? | Yes | Only the conversation leaves; the full catalogue does not |

## Risks to remove with a trial

1. One program with Node.js and the native part of `node-llama-cpp`, on macOS and Windows.
2. An approval card with correctable values, through an ACP form.
3. Quality in English: no measurement exists.
4. Memory used when two applications each open their assistant.
5. Quality and speed of a small model in a page, with WebAssembly or WebGPU.
6. `node-llama-cpp` in a utility process of Electron. This trial comes first.
