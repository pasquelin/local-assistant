# Settings

**English** · [Français](../fr/settings.md)

This is a proposal. Each setting has a default value: an empty file must be enough.

## Where they live

From weakest to strongest:

1. the default value of the engine;
2. the settings of the application, written by its developer;
3. the settings of the person, on their computer;
4. the options of a terminal command.

An application can **lock** a setting. The person then cannot change it, and sees who locked it.

## Models

| Setting | Proposed default | Effect |
|---|---|---|
| `models.conversation` | Qwen3.5 4B | Model that understands and answers |
| `models.meaning` | EmbeddingGemma 2 | Model that compares meaning |
| `models.ranking` | Qwen3 Reranker 0.6B | Second reading; `null` removes it |
| `models.folder` | Application folder | Where the files are |
| `models.source` | Address of the publisher | Where the files come from |
| `models.idleMinutes` | To be chosen | Time without a request before memory is released |

A model is described by its name, licence, address, size and SHA-256 fingerprint. A file with another fingerprint is refused.

## Online model

| Setting | Proposed default | Effect |
|---|---|---|
| `online.allowed` | No | The application allows an online model |
| `online.enabled` | No | The person turned it on, after a warning |
| `online.provider` | Empty | `claude` or `openai-compatible` |
| `online.model` | Empty | Model used for the conversation |
| `online.address` | Address of the provider | Another server that uses the OpenAI format |
| `online.key` | Empty | Name of the stored key, never the key itself |

The meaning and ranking models stay local.

## Conversation

| Setting | Proposed default | Effect |
|---|---|---|
| `language` | Language of the system, else English | Language of rules, tools and answers |
| `conversation.reasoningTokens` | 300 | Reasoning allowed; 0 removes it |
| `conversation.contextTokens` | 16,384 | Memory of the conversation |
| `conversation.turnTokens` | 1,500 | Text written by the model for the whole request, all steps included |
| `conversation.instructions` | Empty | Instructions added by the application |
| `conversation.history` | Erased on close | Keeps the conversation or not |
| `conversation.maxCalls` | To be chosen | Tool calls allowed for one request |
| `conversation.toolAnswerLength` | To be chosen | Length of a tool answer before it is cut |

## Search

| Setting | Proposed default | Effect |
|---|---|---|
| `search.candidates` | 20, being measured | Actions given to the model that chooses |
| `search.reread` | 20 | Actions read a second time |

## Approvals

| Setting | Proposed default | Effect |
|---|---|---|
| `approval.read` | Never asked | Read data |
| `approval.write` | Always asked | Change data |
| `approval.final` | Always asked, locked | Action that cannot be undone |
| `approval.unattended` | Refuse | Answer when nobody can approve, for example in a script |

## MCP servers

See [MCP](mcp.md).

## Log

| Setting | Proposed default | Effect |
|---|---|---|
| `log.level` | Errors | Detail of the log |
| `log.content` | No | Also writes requests and answers |
| `log.maxSize`, `log.maxDays` | To be chosen | Size and age before the log is erased |
