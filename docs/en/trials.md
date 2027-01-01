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

Code: [`trials/models`](https://github.com/pasquelin/local-assistant/tree/511ed4bdd3e2b8f7dc95a9d5356c5c5abbb84541/trials/models).

## 2. Correct a value in the approval card

**Result: succeeded.** Electron starts the Rust program and talks to it with ACP.

1. The engine proposes 10 days.
2. The window shows a form. The person writes 14.
3. The engine receives `{"book":"Dune","days":14}`.
4. If the person refuses, the engine receives a refusal.

Not tried: a client without forms, and a request stopped while the card is open.

Code: [`trials/approval`](https://github.com/pasquelin/local-assistant/tree/511ed4bdd3e2b8f7dc95a9d5356c5c5abbb84541/trials/approval).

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

Code: [`lora.rs`](https://github.com/pasquelin/local-assistant/blob/511ed4bdd3e2b8f7dc95a9d5356c5c5abbb84541/trials/models/src/bin/lora.rs), and the training in [local-assistant-training](https://github.com/pasquelin/local-assistant-training).

## 4. The complete engine

**Result: 66 requests right out of 68.** The engine finds the action, fills the values, asks for approval and answers, with the models by default.

| Set | Right | First text | Whole answer |
|---|---|---|---|
| Tuning, French | 22 of 22 | 6.4 s | 6.6 s |
| Tuning, English | 21 of 22 | 5.9 s | 6.3 s |
| Held-out, French | 11 of 12 | 6.8 s | 7.3 s |
| Held-out, English | 12 of 12 | 6.5 s | 6.9 s |

- The held-out sets were measured one time, after the tuning.
- The times are medians on a busy computer. They must be measured again on an idle one.
- The two failures: "Who has Dune at the moment?", and "Marie Durand ne veut plus Germinal, enlève-la de la liste".
- With the ranking model, the tuning sets gave no better accuracy, and each answer took 1.4 to 2 s more. This model stays optional.

### After the first improvements

The models stay open between two conversations, and the rules and the known cards are not read again. Same busy computer, tuning sets only.

| Set | Right | First text | Whole answer |
|---|---|---|---|
| Tuning, French | 21 of 22 | 5.3 s | 6.0 s |
| Tuning, English | 22 of 22 | 6.5 s | 6.9 s |

One French request passes or fails from one measurement to the next: "Ajoute deux exemplaires de Persuasion de Jane Austen".

To measure again: `local-assistant bench tuning-en --details`.

## 5. Two applications at the same time

Measured on a Mac with an M2 Max chip and 96 GB, with the default models and a conversation of 16,384 tokens. Each assistant answered a request, then both answered at the same time.

| Open assistants | Memory of their own | Files of the models in memory | Total |
|---|---|---|---|
| One | 0.9 GB | 3.0 GB | 3.9 GB |
| Two | 1.9 GB | 3.0 GB, shared | 4.9 GB |

- The system opens each file once for both programs. A second application with the same models costs 1 GB, not 3.9 GB.
- Two applications with different models do not share them: count each file.
- All the memory comes back when the program closes. An application can close its assistant when nobody uses it.
- The sharing was measured on macOS only.

## 6. A model inside a web page

**Result: no.** The models that are small enough for a page do not understand enough requests. The model by default understands them, but it is too slow and too large for a page. A page uses [the service on the computer](protocol.md#with-a-web-page).

The same engine measured two smaller models on the tuning sets, on a Linux machine without a graphics card.

| Model | English | French | First download, with the search model |
|---|---|---|---|
| Qwen3.5 0.8B | 10 of 22 | 3 of 22 | 0.8 GB |
| Qwen3.5 2B | 7 of 22 | 13 of 22 | 1.6 GB |
| Qwen3.5 4B, by default | 22 of 22 | 21 of 22 | 3.1 GB |

The speed was measured with the same llama.cpp, built for WebAssembly (64-bit memory, SIMD, 4 threads) and run by Node.js on a busy Mac with an M2 Max chip.

| Model file | Way | Reads | Writes |
|---|---|---|---|
| 0.6B, 0.6 GB | WebAssembly | 77 to 83 tokens/s | 30 to 57 tokens/s |
| 0.6B, 0.6 GB | Program, processor only | 490 to 640 tokens/s | 52 to 102 tokens/s |
| 4B, 2.7 GB | WebAssembly | 9.5 tokens/s | 6.3 tokens/s |
| 4B, 2.7 GB | Program, graphics card | 754 tokens/s | 61 tokens/s |

- Each small model was measured one time, with the instructions that were tuned for the 4B model.
- The longest text that the engine reads at one time has about 1,400 tokens. At 9.5 tokens/s, the 4B model needs more than two minutes for it.
- The 0.6B file used 1.15 GB of memory in WebAssembly. The engine itself adds 5.5 MB to the download.
- WebGPU was not tried. It changes the speed, not the accuracy of a small model, and the 4B model keeps its download of 3.1 GB.
- No real browser was measured. Threads also require that the site sends two special headers (COOP and COEP).

Try again when a model of less than 1 GB passes the tuning sets.

## 7. Windows and Linux

**Result: succeeded, with the processor only.** GitHub builds the archive of each system. A new machine, without any development tool added, then opens it and answers the first 4 English tuning requests with the models by default.

| System | Processor | Right | First text | Whole answer | Archive |
|---|---|---|---|---|---|
| Windows Server 2025, x64 | AMD EPYC 7763, 4 threads | 4 of 4 | 83 s | 91 s | 29 MB |
| Ubuntu 24.04, x64 | Intel Xeon 6975P-C, 4 threads | 4 of 4 | 80 s | 82 s | 36 MB |

- These machines have no graphics card. This speed is too slow for daily use: without a card, prefer an online model.
- The tests of the engine and of all the SDKs pass on both systems.
- Each release repeats this trial, and is not published with fewer than 3 right answers out of 4.
- Still to try: a real Windows computer, and a graphics card with Vulkan on both systems.
