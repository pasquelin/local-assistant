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
7. The approval card shows each value in full. A cut value says that it is cut and can be opened.
8. Nothing is read or prepared for a change before approval.

## Rights

The assistant has no rights of its own. It acts with the session of the person. The application, or its server, checks each right. An approval is not a protection wall: it does not limit what the action can do.

## Data

- With a local model, the request and the data stay on the computer, unless an action or an MCP server sends them.
- By default the log does not contain the exchanges.
- No usage data is sent.

## Online model

- It is off by default. The application must allow it, then the person accepts it after a warning.
- The warning names the service and says what leaves: the request, the data read and the answers. The actions found for the request leave too; the full catalogue never does.
- The agreement is for one application and one address. Another address asks again. The file `online.json`, near the settings, keeps the agreements.
- To withdraw it: `local-assistant online refuse APPLICATION`. It acts at once, even during a conversation. A key that no longer serves is erased.
- The address starts with `https`, except on this computer. A service that sends to another address is refused: it would receive the key. For a service on this computer, no proxy is used.
- The interface always shows that an online model is in use.
- The assistant never goes from local to online by itself, even after a failure.
- The key stays in the protected storage of the system. It never goes to a page or to the log.

## Kept conversations

- Nothing is kept by default. The setting `conversation.keep` allows it.
- A file contains all the exchange, with the data read in the application. It is not encrypted: the session of the computer protects it. Only the user of this session can read it.
- An application receives only its own conversations. It gives its name itself: this separates the lists, it does not stop another program of the same person.
- `local-assistant conversations delete ID` deletes a file at once.
- A conversation begun with a local model can continue with an online model, after the agreement. The former exchange then leaves the computer too.

## Log

- The log is off by default. It never leaves the computer.
- It contains the names of the actions and of the MCP servers, the times and the results. It contains no request, no value, no answer, no error text and no key.
- `log.exchanges` adds the requests, the values, the answers and the error texts. Personal data then stays in the file. The program shows a warning at each start.
- `log.training` keeps every text that the local model reads and writes in `training.jsonl`: requests, data of the application, documents and answers. This file grows without limit. The program shows a warning at each start. To erase it, delete it.
- Only the user of the session can read the file. To erase it, delete `log.jsonl` and `log.old.jsonl`.

## Another assistant

With `mcp.serve`, the open application listens on `127.0.0.1` only. Each side must prove that it knows a token, new at each start. Only the session of the person can read the file that contains it. This file disappears when the application closes; after a sudden stop, it stays but opens nothing.

A program that runs in the session of the person can read this file, as it can read their other files. It can then read data without a card, if `approval.read` is `allow`. It cannot change anything without the card of the application.

## Local service

With `local-assistant page ADDRESS`, a web page talks to a service of the computer:

- it listens only on the computer itself, never on the network;
- it requires a token, new at each start, in every connection;
- it accepts only the page that the person names, and checks the requested host name;
- this page must use `https`, or be on this computer;
- it is off by default, and stops with its window.

A page is not an installed program. It has fewer rights:

- it gives no setting and no MCP server, because it could start programs or reach the local network;
- its conversations and its agreements are linked to its address, whatever the name that it gives;
- it cannot accept an online model: the person does it in the window of the service, when it starts;
- it deletes no model, and downloads only the chosen ones: the other applications use the same files;
- another assistant does not receive its actions, even with `mcp.serve`.

The link contains the token after `#`: the browser does not send this part to the site. But the scripts of the page can read it. Serve only a page that you trust.

## Model files

Each file is checked with its fingerprint before it is opened. A different file is deleted.

## What this repository refuses

- real data from an application;
- a secret, even for a test;
- a model file.
