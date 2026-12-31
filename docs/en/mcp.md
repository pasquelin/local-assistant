# MCP

**English** · [Français](../fr/mcp.md)

The [Model Context Protocol](https://modelcontextprotocol.io) lets an assistant use the tools of another program.
Direction 1 works. Direction 2 is planned.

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

## Direction 2: the application becomes an MCP server

The same actions can serve another assistant. The engine will provide a server with three tools: search, read, act.

Approval is still asked **by the application**, even when the assistant is external.

## Two ways to connect an application

| Way | When to choose it |
|---|---|
| Through its MCP server | The application already has one: nothing to write |
| Through a direct list of actions | Precise labels, dangers and correctable values are needed |
