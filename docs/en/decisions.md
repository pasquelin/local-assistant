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
| Search with an online model | It stays local: only the conversation leaves, never the full catalogue |
| Publication of the SDKs | In this repository and in its releases. No registry (npm, crates.io, PyPI, NuGet, Maven Central) for now |
| Changes | After approval |
| Interface | Provided by each application |
| Targets | Terminal, Electron, Rust; web page if possible |
| Protocol | ACP version 1, proved by a trial |
| Web page | Service on the computer. The [trial of a model inside the page](trials.md#6-a-model-inside-a-web-page) gave no |
| SDKs | TypeScript, Rust, Python, C#, then Java and Kotlin |
| MCP servers | The application gives the list; it can allow the person to add some |
| First step | Terminal and Electron together |
| Engine | Rust: one program, without Node.js |
| Conversation after closing | Erased by default, can be set |
| Order of the systems | macOS on Apple silicon, then Windows, then Linux |
| Training | In a separate repository, linked to this one |
| Two applications at the same time | Each opens its models. The system shares the files of the models: see the [trial](trials.md#5-two-applications-at-the-same-time) |
| Computer too small for the models | A message before the download, with the memory needed |
| LoRA and documents (RAG) | The engine loads them; each application keeps its own |

## Open

Each line gives a recommendation. None is accepted yet.

| No. | Question | Recommendation | Reason |
|---|---|---|---|
| 1 | One package or several? | One repository, one package per SDK | Protocol and SDKs change together |

## Risks to remove with a trial

The first trials succeeded: see [trials](trials.md). This risk remains:

1. The speed on a real Windows or Linux computer with a graphics card.
