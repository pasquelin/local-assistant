# Decisions

**English** · [Français](../fr/decisions.md)

## Made

| Subject | Decision |
|---|---|
| Audience | Generic library, for any application |
| Repository | Public, MIT licence |
| Documents | English and French |
| First languages of the assistant | English and French |
| Models | Local, easy to change |
| Changes | After approval |
| Interface | Provided by each application |
| Targets | Terminal, Electron, Rust; web page if possible |
| Other languages | SDKs, the most used languages first |

## Open

Each line gives a recommendation. None is accepted yet.

| No. | Question | Recommendation | Reason |
|---|---|---|---|
| 1 | Which protocol between application and assistant? | ACP, after a short trial | Open standard; approvals, questions and kits exist |
| 2 | In which language is the engine written? | TypeScript | One engine; other languages use an SDK |
| 3 | How is a web page served? | Service on the computer first, WebAssembly by trial | Same quality first; nothing closed for later |
| 4 | Can an application choose an online model? | Prepare the place, do not write it | It changes the promise that nothing leaves |
| 5 | Which SDKs first? | TypeScript, Rust, Python | Cover the first targets and the most common uses |
| 6 | One package or several? | One repository, one package per SDK | Protocol and SDKs change together |
| 7 | Is the conversation kept after closing? | No by default, can be set | Less data kept |
| 8 | Who can add an MCP server? | The application; the person if it allows it | A server starts a program |
| 9 | Which systems first? | macOS on Apple silicon, then Windows, then Linux | One system proved before the next |

## Risks to remove with a trial

1. One program with Node.js and the native part of `node-llama-cpp`, on macOS and Windows.
2. An approval card with correctable values, through ACP.
3. Quality in English: no measurement exists.
4. Memory used when two applications each open their assistant.
5. Quality and speed of a small model in a page, with WebAssembly or WebGPU.
