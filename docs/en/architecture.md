# Architecture

**English** · [Français](../fr/architecture.md)

The web page and the MCP server are planned; the rest exists. The code is in `crates`: `core` (conversation, search, approvals, without any file or network), `models` (files, llama.cpp, online services), `cli` (terminal, ACP, MCP client). The SDKs are in `sdk`. Open points are in [decisions](decisions.md).

## Overview

```mermaid
flowchart LR
  subgraph Clients
    T[Terminal]
    E[Electron]
    R[Rust, Tauri]
    W[Web page]
    O[Other languages]
  end
  subgraph Assistant process
    P[Protocol]
    C[Conversation]
    S[Search]
    A[Approvals and questions]
    M[Models]
  end
  subgraph Actions
    H[Application actions]
    X[MCP servers]
  end
  T --> P
  E --> P
  R --> P
  W --> P
  O --> P
  P --> C
  C --> S
  C --> A
  C --> M
  S --> M
  C --> H
  C --> X
```

## One rule: a separate process

The assistant runs in its own process. Clients talk to it with messages.

- A model that stops does not close the application.
- Memory is released when the assistant closes.
- The same process serves every client, whatever its language.

A web page without a local service is the exception. See [drivers](drivers.md#web).

## Parts

| Part | Responsibility | Does not know |
|---|---|---|
| Protocol | Reads and checks each message | Models |
| Conversation | Chains the tools until the answer | The application |
| Search | Ranks the actions close to the request | Their execution |
| Approvals and questions | Waits for the person; doubt means no | The interface |
| Models | Opens and downloads local files, or calls an online service | Actions |
| Action source | Gives the list and executes | The conversation |

## Path of a request

1. The client sends the text.
2. The model asks for an action search.
3. The search joins three lists: words, meaning and example sentences.
4. A small model can read the first actions again.
5. The model calls a read or a change.
6. A change waits for approval.
7. The result goes back to the model, which answers.

## Three model roles

| Role | Work | Required |
|---|---|---|
| Conversation | Understands, chooses, answers | Yes |
| Meaning | Compares sentences that say the same thing with different words | Recommended |
| Ranking | Sorts the first actions better | No |

One model is not enough: a conversation model is too slow to compare a request with more than one thousand actions.

The conversation role can use an online model. The two others stay local.

## Model manager

It downloads, checks, deletes and changes the models, without knowing the conversation.

- A setting chooses the usual model. The application can change it during a conversation, for a trial or a special request.
- It also keeps the LoRA: small additions trained for one application. A LoRA works only with its own model; another one is refused.

## Knowledge of the application (RAG)

The application can give documents. The engine searches the right passage, with the same search as the actions, and gives it to the model. Each passage carries the title of its document.

A document gives knowledge. A LoRA changes a behaviour. The first never needs training.

## Protocol

The open [Agent Client Protocol](https://agentclientprotocol.com) (ACP) already links applications to agents. It is the chosen protocol, proved by a [trial](trials.md).

| Need | In ACP |
|---|---|
| Open a session, send a request | Yes |
| Ask for approval | Yes, with proposed answers |
| Give MCP servers to the session | Yes |
| Ask a question with a form | Yes, if the client announces it |
| Correct a value in the approval card | With a [form](https://agentclientprotocol.com/protocol/v1/elicitation), if the client announces it |
| Link by standard input and output | Yes |
| Remote link (HTTP, WebSocket) | [Proposal](https://agentclientprotocol.com/rfds/streamable-http-websocket-transport), not final |

- An ACP approval returns only the chosen answer, never a corrected value. The form fills this gap.
- A client without forms shows a simple approval: the person accepts or refuses.
- The engine uses version 1 of ACP. Only the protocol part knows it, so that a new version changes one place.

## Rules of the conversation loop

1. The start of the conversation (instructions, tools) does not change during a session. The model then reads only what is new.
2. A tool call is checked with the schema of the action. A simple error of form is repaired; the rest goes back to the model.
3. A call that was cut before its end is never executed.
4. The request stops after too many calls, repeated identical calls, repeated failures or empty answers.
5. A long tool answer is cut, and the model is told. The rest stays readable on request.
6. When the memory of the conversation is full, the person is told what was removed.
