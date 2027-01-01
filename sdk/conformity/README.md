# Conformity of the SDKs

Each file is one exchange between an application and the assistant. Every SDK plays all of them, without a model.

`local-assistant-replay` takes the place of the engine: it sends the recorded messages, and refuses a wrong answer.

```bash
cargo build -p local-assistant-replay
```

| Field | Content |
|---|---|
| `application`, `servers` | What the test gives to the SDK |
| `start` | Present if the start must fail |
| `calls` | Functions to call in order, with what each one gives, or the text of its error in `fails` |
| `run`, `approve`, `ask` | What the application receives, then answers. `during` lists the calls made while the card is open, `waits` means that nobody answers: the SDK must close the card, and `isWrong` that the SDK must report an error |
| `events`, `progress` | What the SDK must tell |
| `exchange` | Messages: `get` from the SDK, `send` to it, `exit` or `hang` of the program, which can say why |

In `get`, only the written fields count, and `null` accepts an absent field. A name such as `$ask` keeps the identifier that the SDK chose.

The test gives the path of the case in the setting `replay`, and a file in `report`. This file must contain `ok` at the end.
