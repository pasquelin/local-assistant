# Architecture

**English** · [Français](../fr/architecture.md)

This is the proposed target. Open points are in [decisions](decisions.md).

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
| Meaning | Compares sentences that say the same thing with different words | Yes |
| Ranking | Sorts the first actions better | No |

One model is not enough: a conversation model is too slow to compare a request with more than one thousand actions.

The conversation role can use an online model. The two others stay local.

## Protocol

The open [Agent Client Protocol](https://agentclientprotocol.com) (ACP) already links applications to agents. It is the chosen protocol, if a short trial succeeds.

| Need | In ACP |
|---|---|
| Open a session, send a request | Yes |
| Ask for approval | Yes, with proposed answers |
| Give MCP servers to the session | Yes |
| Ask a question with a form | Yes, if the client announces it |
| Correct a value in the approval card | To be proved by a trial |
| Link by standard input and output | Yes |
| Remote link (HTTP, WebSocket) | [Proposal](https://agentclientprotocol.com/rfds/streamable-http-websocket-transport), not final |
