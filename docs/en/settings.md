# Settings

**English** · [Français](../fr/settings.md)

Each setting has a default value: an empty file is enough. An unknown or wrong setting is refused at the start.

## Where they live

From weakest to strongest:

1. the default value of the engine;
2. the settings of the application, given with `--settings` by its developer;
3. the settings of the person, in `settings.json`;
4. the options of a terminal command: `--set search.shown=4`.

`local-assistant settings` shows the place of the file, each value and where it comes from.

The variable `LOCAL_ASSISTANT_FOLDER` puts all the files of the program in one folder: settings, conversations, log, and models if `models.folder` is absent. Only the key of an online service stays in the protected storage of the system.

```json
{
  "language": "fr",
  "models": { "conversation": "qwen3.5-4b" },
  "conversation": { "reasoningTokens": 200 }
}
```

An application can **lock** a setting, or a whole group: `"locked": ["approval", "models.folder"]`.
The person then cannot change it, and sees that the application locked it.

## Models

| Setting | Default | Effect |
|---|---|---|
| `models.conversation` | `qwen3.5-4b` | Model that understands and answers; `online` takes the [online model](#online-model) |
| `models.meaning` | `embeddinggemma-2` | Model that compares meaning; `null` removes it |
| `models.ranking` | `null` | Second reading of the first actions, for example with `qwen3-reranker-0.6b` |
| `models.folder` | Data folder of the person | Where the files are |
| `models.lora` | `null` | Small addition trained for the application |

The ranking model is optional: on our measurements it was slower, and not better.

### Add a model

Write `models.json` in the folder of the models. An entry with a known `id` replaces it.

```json
[
  {
    "id": "my-model",
    "role": "conversation",
    "name": "My model",
    "publisher": "Someone",
    "license": "Apache-2.0",
    "file": "my-model.gguf",
    "url": "https://example.test/my-model.gguf",
    "sha256": "64 hexadecimal letters",
    "bytes": 2740937888
  }
]
```

A file with another fingerprint is refused and deleted. With another size, it counts as absent.

### Load a LoRA

```json
{
  "models": {
    "lora": { "file": "/path/library.gguf", "sha256": "…", "modelSha256": "…", "scale": 1 }
  }
}
```

`modelSha256` is the fingerprint of the model used for the training. With another model, the LoRA is refused.

## Conversation

| Setting | Default | Effect |
|---|---|---|
| `language` | Language of the system, else English | Language of rules, tools and answers: `en` or `fr` |
| `conversation.reasoningTokens` | 100 | Reasoning allowed at each step; 0 removes it |
| `conversation.contextTokens` | 16,384 | Memory of the conversation |
| `conversation.turnTokens` | 3,000 | Text written by the model for the whole request, all steps included |
| `conversation.instructions` | Empty | Instructions added by the application |
| `conversation.maxCalls` | 12 | Tool calls allowed for one request |
| `conversation.toolAnswerLength` | 6,000 | Characters of a tool answer on one page |
| `conversation.keep` | `false` | Keeps each conversation in a file on this computer |

Without `conversation.keep`, the conversation stays in memory. It is erased when the program closes.

With `conversation.keep`, the file is written after each answer. It contains the requests, the answers, and the data that the assistant read. Read [what this file contains](security.md#kept-conversations).

## Search

| Setting | Default | Effect |
|---|---|---|
| `search.shown` | 6 | Actions given to the model that chooses |
| `search.reread` | 20 | Actions read a second time, with a ranking model |

## Approvals

| Setting | Default | Effect |
|---|---|---|
| `approval.read` | `allow` | Read data; `ask` shows a card |
| `approval.write` | `ask` | Change data; `allow` shows no card |

A dangerous action always asks. No setting removes this approval.

## Online model

The conversation can use a service on the network. The search stays on the computer. Read [what leaves](security.md#online-model).

| Setting | Default | Effect |
|---|---|---|
| `online.allowed` | `false` | Permission. With an application, only the application gives it |
| `online.service` | `claude` | `claude`, or `openai` for OpenAI and the services that use its format |
| `online.address` | that of the service | Beginning of the address, for example `https://models.example/v1`. `http` only for this computer |
| `online.model` | `claude-opus-5-6` | Name of the model at this service |
| `online.turnTokens` | 16,000 | Text written by the model for one request, reasoning included |

To use it, set `models.conversation` to `online`, or write `/model online`. The person reads a warning, accepts, then gives the key. The key is not a setting: the protected storage of the system keeps it.

```bash
local-assistant --set online.allowed=true --set models.conversation=online
```

## Other assistants

| Setting | Default | Effect |
|---|---|---|
| `mcp.serve` | `false` | Another assistant of this computer can use the actions of the open application: see [MCP](mcp.md) |

## Choose a value

The default values suit most applications. Change one setting, then ask the same requests again.

| What you see | Change | Price |
|---|---|---|
| The assistant does not see the right action | First complete its [description](drivers.md). Then raise `search.shown` to 8 or 10 | More text to read at each step |
| It sees the right action, but chooses badly | Raise `conversation.reasoningTokens` to 200 or 300 | A slower answer |
| The answers are slow | Lower `conversation.reasoningTokens`, then `search.shown` | More errors are possible |
| It forgets the start of a long conversation | Raise `conversation.contextTokens` to 32,768 | More memory |
| The computer has little memory | Lower `conversation.contextTokens` to 8,192 | It forgets sooner |
| A long answer or a long task stops before its end | Raise `conversation.turnTokens`, then `conversation.maxCalls` | A mistake lasts longer before it stops |
| The assistant reads long lists in many pages | Raise `conversation.toolAnswerLength` | The conversation fills its memory sooner |
| It chooses well, but must know your rules | Write `conversation.instructions`, in a few lines | This text is read in each conversation |
| The LoRA changes the answers too much | Lower `models.lora.scale` to 0.5, then [compare again](https://github.com/pasquelin/local-assistant-training/blob/main/docs/en/follow.md) | A weaker effect |

- A token is a piece of a word: about 4 letters in English, 3 in French.
- When the memory of the conversation is full, the oldest messages are forgotten, and the person is told.
- `search.reread` has an effect only with `models.ranking`.
- No setting replaces a clear description of an action: it is the first thing to correct.

To follow the effect of a change, set `log.enabled` to `true`. The [log](#log) gives each action, its result and its time.

## Log

| Setting | Default | Effect |
|---|---|---|
| `log.enabled` | `false` | Writes what occurred in a file of this computer |
| `log.exchanges` | `false` | Adds the requests, the values and the answers |
| `log.training` | `false` | Keeps, in `training.jsonl`, all that the local model reads and writes, to [train it](https://github.com/pasquelin/local-assistant-training) |

```json
{ "log": { "enabled": true } }
```

Each line is a JSON object with its time. It tells the start of the program, each action and its result, each request and its end, and an MCP server or a model that fails. The command `local-assistant settings` shows the path of the file, after the path of the settings.

After 1 MB, the file becomes `log.old.jsonl` and replaces the former one: the oldest lines go first. Read [what the log contains](security.md#log).
