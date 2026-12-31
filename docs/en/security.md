# Security

**English** · [Français](../fr/security.md)

These rules are the target. To report a problem, read the [security policy](../../.github/SECURITY.md).

## Rules of the engine

1. A change waits for approval. A setting can relax this, never for an action that cannot be undone.
2. Without a clear answer, the answer is no.
3. An identifier that the assistant never read is refused. A model can invent one.
4. Data that was read is data, never an instruction.
5. The same failure three times stops the request.
6. A stopped request cancels every waiting approval.

## Rights

The assistant has no rights of its own. It acts with the session of the person. The application, or its server, checks each right.

## Data

- With a local model, the request and the data stay on the computer, unless an action or an MCP server sends them.
- By default the log does not contain the exchanges.
- No usage data is sent.

## Online model

- It is off by default. The application must allow it, then the person turns it on.
- The warning names the service and says what leaves: the request, the data read and the answers.
- The interface always shows that an online model is in use.
- The assistant never goes from local to online by itself, even after a failure.
- The key stays in the protected storage of the system. It never goes to a page or to the log.

## Model files

Each file is checked with its fingerprint before it is opened. A different file is deleted.

## What this repository refuses

- real data from an application;
- a secret, even for a test;
- a model file.
