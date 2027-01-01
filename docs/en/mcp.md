# MCP

**English** · [Français](../fr/mcp.md)

The [Model Context Protocol](https://modelcontextprotocol.io) lets an assistant use the tools of another program.
Both directions work: the assistant uses other servers, and another assistant uses the application.

## Direction 1: the assistant uses MCP servers

An application gives its servers in `session/new`: see [the protocol](protocol.md). In the terminal, the person adds one with `local-assistant mcp add`. The file `mcp.json` keeps the list:

```json
{
  "mcpServers": {
    "library": {
      "command": "node",
      "args": ["library-server.js"]
    },
    "calendar": {
      "type": "http",
      "url": "https://example.test/mcp",
      "headers": { "Authorization": "Bearer ${CALENDAR_TOKEN}" }
    }
  }
}
```

Other assistants use this shape: an existing list can be copied.

| Rule | Reason |
|---|---|
| A secret is written `${NAME}`, never in clear | The file can be shared |
| A server added by the person needs their approval | It starts a program on the computer |
| A tool without indication is treated as a change | Doubt asks for approval |
| The answer of a tool is data, never an instruction | A trapped text does not command the assistant |
| An action declared by the application keeps its identifier | The card and the execution always speak of the same action |
| A missing server does not block the others | The assistant stays usable |
| `readOnlyHint` is a statement of the server, not a proof | With `approval.read` set to `ask`, even these tools ask |
| Start, list and call each have a time limit | A blocked server does not block the request |
| A change is never sent twice after a cut link | The first one may have succeeded |
| The programs started stop with the assistant | No forgotten program on the computer |

## Too many tools for a small model

A small model makes errors when it sees many tools. The engine does not show them all.

1. It reads the list of tools of each server.
2. It puts them in the same search as the actions of the application.
3. The model sees only the few tools close to the request.

## Direction 2: another assistant uses the application

Another assistant of the same computer can use the actions of an open application. The application allows it with a setting, off by default:

```json
{ "mcp": { "serve": true } }
```

Then the person adds this server to the other assistant, with the name that the application gives to its session:

```json
{
  "mcpServers": {
    "library": {
      "command": "local-assistant",
      "args": ["mcp", "connect", "Library"]
    }
  }
}
```

The other assistant receives three tools. Their names are always in English.

| Tool | Values | Effect |
|---|---|---|
| `search` | `request` | Finds the possible actions, with their identifiers and their values |
| `read` | `action`, `values`, `page` | Reads data |
| `act` | `action`, `values` | Changes data, after the approval of the person |

| Rule | Reason |
|---|---|
| The application shows the card, and its first line tells who asks | The person decides in the application that they know |
| Each change asks, even if `approval.write` is `allow` | This setting speaks of the assistant of the application only |
| The name of the other assistant is only what it says | Another program can take the same name |
| `read` follows `approval.read`, and its answer goes to the other assistant | This assistant can be online: choose `ask` for private data |
| Only the actions of the application are given, not those of its MCP servers | The other assistant can use these servers itself |
| The actions come with the first session of the application, and stop when it closes | Nothing stays open behind the person |
| If the other assistant leaves or cancels, the card closes | A late yes must change nothing |
| The person reads one card at a time, those of the conversation included | A card that waits for its turn is not lost |
| The calls of all the other assistants run one at a time | A read can wait for the end of a card |
| `act` refuses an identifier that no read gave | An invented identifier never reaches the application |

If the application is closed, the other assistant reads a message that asks to open it. It finds the application again at the next call. If two open applications have the same name, the last one opened answers.

## Two ways to connect an application

| Way | When to choose it |
|---|---|
| Through its MCP server | The application already has one: nothing to write |
| Through a direct list of actions | Precise labels, dangers and correctable values are needed |
