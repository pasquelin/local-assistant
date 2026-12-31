# Trials

**English** · [Français](../fr/trials.md)

These short trials removed the main risks before the real development. Date: 31 December 2026. Computer: Apple M2 Max, **busy with other work**. The speeds are therefore a low estimate, not a measurement.

## 1. The three models in one Rust program

**Result: succeeded.** The program is a single file of 12 MB, without Node.js.

| Role | Opening | Speed |
|---|---|---|
| Meaning | 2.2 s | 4 texts in 0.5 s |
| Ranking | 0.9 s | 3 texts in 0.5 s |
| Conversation | 1.9 s | 43 to 56 tokens per second |

- The conversation model chose the right action and the right values, in French and in English.
- The scores of meaning are the same as with the `node-llama-cpp` library, to three decimals.
- On the sentence tried, the meaning and ranking models put the right action last, with both libraries. The word search and the example sentences are therefore necessary.
- The published Rust library does not know EmbeddingGemma 2 yet. The trial uses an exact version of its development branch.

Code: `trials/models`.

## 2. Correct a value in the approval card

**Result: succeeded.** Electron starts the Rust program and talks to it with ACP.

1. The engine proposes 10 days.
2. The window shows a form. The person writes 14.
3. The engine receives `{"book":"Dune","days":14}`.
4. If the person refuses, the engine receives a refusal.

Not tried: a client without forms, and a request stopped while the card is open.

Code: `trials/approval`.

## 3. Load a LoRA trained elsewhere

**Result: succeeded, with a warning.** A model of 0.8 billion parameters learned an invented rule of the fictional library, with MLX, on the same Mac.

| Question | Without LoRA | With LoRA |
|---|---|---|
| Two ways to ask for the rule, never seen | Wrong answers | The exact rule, twice |
| Capital of Spain | Madrid | **Rome** |

- MLX and the Rust engine give the same answers: the conversion is faithful.
- The LoRA is a file of 3.6 MB. The training used 3.8 GB of memory.
- **Warning**: the training set was too narrow, and the model lost a simple fact. A LoRA must be measured on what it should *not* change.
- A first training, with a step five times larger, gave broken sentences.
- Recent converters of llama.cpp join some tables of the model. The model file and the LoRA must use the same layout.

Code: `trials/models/src/bin/lora.rs`, and the training in [local-assistant-training](https://github.com/pasquelin/local-assistant-training).
