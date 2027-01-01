# Connect an application

**English** · [Français](../fr/protocol.md)

An application starts the program `local-assistant acp`. It talks to it on the standard input and output, with the [Agent Client Protocol](https://agentclientprotocol.com), version 1.

## Describe the application

```json
{
  "name": "Little Library",
  "purpose": { "en": "The person works in a library.", "fr": "La personne travaille dans une bibliothèque." },
  "actions": [
    {
      "id": "extend_loan",
      "title": "Extend a loan",
      "operation": "write",
      "input": {
        "type": "object",
        "required": ["loanId", "days"],
        "properties": {
          "loanId": { "type": "string", "description": "Given by list_loans" },
          "days": { "type": "integer", "minimum": 1, "maximum": 30, "title": "Days" }
        }
      }
    }
  ],
  "vocabulary": {
    "en": {
      "extend_loan": {
        "purpose": "Gives more days before the return of a book.",
        "words": ["renew", "longer"],
        "phrases": ["She wants to keep her book longer"]
      }
    }
  },
  "records": [
    { "label": { "en": "book", "fr": "livre" }, "action": "list_books", "key": "query" }
  ],
  "documents": [{ "title": "Rules", "text": "A loan lasts 21 days." }]
}
```

| Field | Purpose |
|---|---|
| `operation` | `write` asks for approval; `read` does not |
| `input` | JSON Schema: repairs and checks the values, and fills the card with `title` |
| `danger` | `{"effect": "…", "isFinal": true}`: always asks, and tells why |
| `vocabulary` | Words of the persons, per language. **It improves the choice more than a bigger model** |
| `records` | Types that a person names: the assistant finds them with this read action |
| `documents` | Texts in which the assistant finds an answer |

Give the names of the objects in the answers of your read actions, with `id` and `name` or `title`. The card then shows the name with the identifier. A plain number shows no name, because two types could share it: prefer identifiers that are unique.

## With TypeScript

The SDK is in [`sdk/typescript`](../../sdk/typescript). A complete window is in [`examples/electron`](../../examples/electron).

```ts
import { LocalAssistant, MissingModels } from 'local-assistant'

const assistant = await LocalAssistant.start({
  program: '/path/local-assistant',
  application,
  run: (action, values) => library.run(action, values),
  approve: (approval, signal) => showCard(approval, signal), // null refuses
  ask: (questions, signal) => showForm(questions, signal), // null closes
  onEvent: event => event.type === 'text' && write(event.text),
})
try {
  await assistant.open()
} catch (error) {
  if (!(error instanceof MissingModels)) throw error
  // Show error.models, ask the person, then: await assistant.downloadModel(id)
}
await assistant.ask('Extend the loan of Dune by 10 days')
await assistant.close()
```

`stop()` stops the request and closes its card. `useModel(id)` changes the model and keeps the conversation.

## With a web page

A page cannot start a program. The person starts a service for it, then opens the link that it gives:

```bash
local-assistant page https://library.example/
```

The page uses the same SDK, by its other entry. A complete page is in [`examples/page`](../../examples/page).

```ts
import { LocalAssistant, NotLinked } from 'local-assistant/page'

const assistant = await LocalAssistant.connect({ application, run, approve, ask, onEvent })
```

- `connect` throws `NotLinked` if the service does not answer: tell the person to start it, and to open its link.
- The link stays valid for the tab until the service stops. A page loaded again finds the assistant.
- The rest is the same as above, except what a page [cannot do](security.md#local-service). Settings go in the command: `local-assistant --set language=fr page ADDRESS`.
- The browser can ask the person before a site reaches the computer. Tried with Chromium on a page of the same computer; other browsers and an `https` page are not tried.

## With Rust and Tauri

The SDK is in [`sdk/rust`](../../sdk/rust). It needs Tokio. A complete application is in [`examples/rust`](../../examples/rust).

```rust
use local_assistant_sdk::{Error, LocalAssistant, Options};

let options = Options {
    program: "/path/local-assistant".into(),
    application: serde_json::from_str(include_str!("application.json"))?,
    ..Options::default()
};
// `desk` implements `Host`: run, approve and ask are required.
let assistant = LocalAssistant::start(options, desk).await?;
match assistant.open().await {
    Ok(_) => {}
    // Show the models, ask the person, then: assistant.download_model(&id).await?
    Err(Error::MissingModels(models)) => show(models),
    Err(error) => return Err(error.into()),
}
assistant.ask("Extend the loan of Dune by 10 days").await?;
assistant.close().await;
```

When the person stops the request, the future of the card is dropped: close its window there. A card that panics refuses.

## With Python

The SDK is in [`sdk/python`](../../sdk/python). It uses asyncio, and no other package. A complete program is in [`examples/python`](../../examples/python).

```python
from local_assistant import LocalAssistant, MissingModels

async with await LocalAssistant.start(
    program="/path/local-assistant",
    application=application,
    run=library.run,
    approve=show_card,  # None refuses
    ask=show_form,  # None closes
    on_event=show_event,
) as assistant:
    try:
        await assistant.open()
    except MissingModels as error:
        ...  # Show error.models, ask the person, then: await assistant.download_model(id)
    await assistant.ask("Extend the loan of Dune by 10 days")
```

When the person stops the request, the card is cancelled (`asyncio.CancelledError`): close its window there.

## With C#

The SDK is in [`sdk/csharp`](../../sdk/csharp). It needs .NET 10, and no other package. A complete program is in [`examples/csharp`](../../examples/csharp).

```csharp
await using var assistant = await AssistantClient.StartAsync(
    new AssistantOptions("/path/local-assistant", Application.Parse(json)),
    desk); // IAssistantHost: RunAsync, ApproveAsync, AskAsync
try
{
    await assistant.OpenAsync();
}
catch (MissingModelsException missing)
{
    // Show missing.Models, ask the person, then: await assistant.DownloadModelAsync(id)
}
await assistant.AskAsync("Extend the loan of Dune by 10 days");
```

When the person stops the request, the token of the card is cancelled: close its window there.

## With Java and Kotlin

The same library serves both. It is in [`sdk/java`](../../sdk/java), and needs Java 17 and Gson. Complete programs are in [`examples/java`](../../examples/java) and [`examples/kotlin`](../../examples/kotlin).

```java
var options = new Options(Path.of("/path/local-assistant"), application);
// desk: run, approve, ask
try (var assistant = LocalAssistant.start(options, desk)) {
    try {
        assistant.open();
    } catch (MissingModelsException missing) {
        // Show missing.models(), ask the person, then: assistant.downloadModel(id)
    }
    assistant.ask("Extend the loan of Dune by 10 days");
}
```

The methods wait for the program: do not call them from the thread of a window. When the person stops the request, `StopSignal` runs the function given to `onStop`: close the card there.

## The same in every SDK

- The calls of the SDKs for C# and Java do not arrive on the thread of a window: go back to it before you show a card.
- A card can call `open` or `close`. The display of an event must not wait for the assistant.
- A field absent from the answer of a card keeps its value. A field without a value is refused.
- An error in the display is given to the application, and does not stop the request.

## Online model

The application allows it with the setting `online.allowed`, and chooses it with `models.conversation: "online"`. `open` then fails with `OnlineNotAccepted`, as it does for a missing model:

```ts
try {
  await assistant.open()
} catch (error) {
  if (!(error instanceof OnlineNotAccepted)) throw error
  const { text, address, hasKey } = error.warning
  // Show the whole text. Ask for the key only if hasKey is false.
  const key = await askPerson(text, hasKey)
  await assistant.acceptOnline(address, key)
  await assistant.open()
}
```

Read the key in a window of the system or in the main program, never in a web page. Do not keep it: the engine puts it in the protected storage. At each request, the event `online` names the service: always show it. `refuseOnline` withdraws the agreement.

The names follow the language: `accept_online` in Rust and Python, `AcceptOnlineAsync` in C#, `acceptOnline` in Java and Kotlin.

## Kept conversations

With the setting `conversation.keep`, the engine keeps each conversation on this computer. Each SDK lists, continues and deletes those of the application:

| TypeScript | Rust, Python | C# | Java, Kotlin |
|---|---|---|---|
| `conversations()` | `conversations()` | `GetConversationsAsync()` | `conversations()` |
| `resume(id)` | `resume(id)` | `ResumeAsync(id)` | `resume(id)` |
| `deleteConversation(id)` | `delete_conversation(id)` | `DeleteConversationAsync(id)` | `deleteConversation(id)` |

`resume` replaces `open`. First, the events `person` and `text` give all that was said: fill your page with them. Then `ask` continues. Without the setting, nothing new is kept: the list has only the conversations already there, and one that you resume no longer grows. The event `notKept` tells that an answer is not in the file: the disk is full, another program continued the same conversation, or the person deleted it from a terminal. An action must not wait for `open`, `resume` or the deletion of the open conversation: they wait for the end of this action. Read [what a file contains](security.md#kept-conversations).

## Without an SDK

| Message | Direction | Content |
|---|---|---|
| `session/new` | To the engine | Application in `_meta["local-assistant/application"]`; MCP servers in `mcpServers` |
| `session/load` | To the engine | As `session/new`, with the `sessionId` of a kept conversation. The former exchange arrives before the answer |
| `session/list` | To the engine | Kept conversations of the application named in `_meta["local-assistant/name"]` |
| `session/delete` | To the engine | Standard. Closes the conversation if it is open |
| `session/prompt`, `session/cancel` | To the engine | Standard |
| `session/set_config_option` | To the engine | Option `model`: identifier of a conversation model |
| `_local-assistant/run` | To the application | `sessionId` (`outer` for [another assistant](mcp.md)), `action`, `values`. Answer: `text`, `isError` |
| `elicitation/create` | To the application | Card or form of questions. The whole card is in `_meta["local-assistant/approval"]`, the questions in `_meta["local-assistant/questions"]` |
| `session/request_permission` | To the application | Simple approval, if the application announced no form |
| `_local-assistant/card-closed` | To the application | Another assistant no longer waits for its card: close it. The cards of another assistant have the session `outer`, and `session/cancel` does not close them |
| `_local-assistant/not-kept` | To the application | `reason`: the last answer is not in the file of the conversation |
| `_local-assistant/forgotten` | To the application | `count`: messages removed because the memory was full |
| `_local-assistant/models/list` | To the engine | Answer: `models`, with `isPresent` and `isChosen` |
| `_local-assistant/models/download`, `/remove`, `/stop` | To the engine | `id` |
| `_local-assistant/models/progress` | To the application | `id`, `present`, `bytes` |
| `_local-assistant/online/accept` | To the engine | `application`, `address`, `key`: the person agreed to use the online model |
| `_local-assistant/online/refuse` | To the engine | `application`: the person no longer agrees |
| `_local-assistant/online` | To the application | `address`, `model`: the conversation leaves the computer for this request |

- If a model is absent, `session/new` gives an error whose `data.missingModels` lists them. Nothing is downloaded without a request.
- If the person did not accept the online model, `session/new` and `session/set_config_option` give an error whose `data.onlineModel` has `address`, `model`, `text` and `hasKey`. Show `text`, then send the agreement with the same address.
- `_meta["local-assistant/problems"]` of the answer names the MCP servers that do not answer. The others work.
- One session is open at a time. A new one closes the former one.
- A second request during the first one is refused.
- Texts to display come without characters that command, cut or reverse a line. Identifiers, values and the inside of a `schema` stay exact. If a value to approve hides a character, a line of the card shows it. A choice of a `schema` that reverses the text is removed.
- Without a form, the assistant cannot ask a question: it writes it as its answer.
