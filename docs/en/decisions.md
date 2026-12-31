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
| Protocol | ACP version 1, proved by a trial |
| Web page | Service on the computer first, then a WebAssembly trial |
| SDKs | TypeScript, Rust, Python, C#, then Java and Kotlin |
| MCP servers | The application gives the list; it can allow the person to add some |
| First step | Terminal and Electron together |
| Engine | Rust: one program, without Node.js |
| Conversation after closing | Erased by default, can be set |
| Order of the systems | macOS on Apple silicon, then Windows, then Linux |
| Training | In a separate repository, linked to this one |
| LoRA and documents (RAG) | The engine loads them; each application keeps its own |

## Open

Each line gives a recommendation. None is accepted yet.

| No. | Question | Recommendation | Reason |
|---|---|---|---|
| 1 | One package or several? | One repository, one package per SDK | Protocol and SDKs change together |
| 2 | Does the search stay local with an online model? | Yes | Only the conversation leaves; the full catalogue does not |

## Risks to remove with a trial

The first trials succeeded: see [trials](trials.md). These risks remain:

1. Quality in English: no measurement exists.
2. Memory used when two applications each open their assistant.
3. Quality and speed of a small model in a page, with WebAssembly or WebGPU.
4. The program on Windows and Linux.
