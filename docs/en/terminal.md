# Terminal

**English** · [Français](../fr/terminal.md)

The terminal tries the assistant without an application. It uses the same engine and the same protocol.
These commands are a proposal: none exists yet.

| Command | Effect |
|---|---|
| `local-assistant` | Opens a conversation |
| `local-assistant "my request"` | Answers once, then stops |
| `local-assistant models` | Shows, downloads or removes models |
| `local-assistant search "my request"` | Shows the actions found and their rank |
| `local-assistant mcp` | Adds, removes or checks an MCP server |
| `local-assistant settings` | Shows each setting and where it comes from |
| `local-assistant bench` | Measures quality on the test sets |

## In the conversation

- Each tool call is shown, with its values.
- A change shows the approval card. The default answer is no.
- A question with choices is answered with a number.
- `Esc` stops the current request.

## Without a person

A script can use the assistant and receive JSON.
In this mode every change is refused, except those listed at the start.

## Example application

The project will contain a small fictional library: books, members and loans. It tries reads, changes, dangers and ambiguous names, without real data.
