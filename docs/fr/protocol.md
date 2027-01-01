# Relier une application

[English](../en/protocol.md) · **Français**

Une application démarre le programme `local-assistant acp`. Elle lui parle par l'entrée et la sortie standard, avec l'[Agent Client Protocol](https://agentclientprotocol.com), version 1.

## Décrire l'application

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

| Champ | But |
|---|---|
| `operation` | `write` demande l'accord ; `read` ne le demande pas |
| `input` | JSON Schema : répare et contrôle les valeurs, et remplit la carte avec `title` |
| `danger` | `{"effect": "…", "isFinal": true}` : demande toujours l'accord, et dit pourquoi |
| `vocabulary` | Mots des personnes, par langue. **Il améliore le choix plus qu'un modèle plus gros** |
| `records` | Types qu'une personne nomme : l'assistant les trouve par cette lecture |
| `documents` | Textes où l'assistant trouve une réponse |

Donne les noms des objets dans les réponses de tes lectures, avec `id` et `name` ou `title`. La carte montre alors le nom avec l'identifiant. Un simple nombre ne montre aucun nom, car deux types pourraient le partager : préfère des identifiants uniques.

## Avec TypeScript

Le SDK est dans [`sdk/typescript`](../../sdk/typescript). Une fenêtre complète est dans [`examples/electron`](../../examples/electron).

```ts
import { LocalAssistant, MissingModels } from 'local-assistant'

const assistant = await LocalAssistant.start({
  program: '/path/local-assistant',
  application,
  run: (action, values) => library.run(action, values),
  approve: (approval, signal) => showCard(approval, signal), // null refuses
  ask: (questions, signal) => showForm(questions, signal), // null ferme
  onEvent: event => event.type === 'text' && write(event.text),
})
try {
  await assistant.open()
} catch (error) {
  if (!(error instanceof MissingModels)) throw error
  // Montre error.models, demande à la personne, puis : await assistant.downloadModel(id)
}
await assistant.ask('Extend the loan of Dune by 10 days')
await assistant.close()
```

`stop()` arrête la demande et ferme sa carte. `useModel(id)` change le modèle et garde la conversation.

## Avec une page web

Une page ne peut pas lancer un programme. La personne lance un service pour elle, puis ouvre le lien qu'il donne :

```bash
local-assistant page https://library.example/
```

La page emploie le même SDK, par son autre entrée. Une page complète est dans [`examples/page`](../../examples/page).

```ts
import { LocalAssistant, NotLinked } from 'local-assistant/page'

const assistant = await LocalAssistant.connect({ application, run, approve, ask, onEvent })
```

- `connect` lève `NotLinked` si le service ne répond pas : dis à la personne de le lancer, puis d'ouvrir son lien.
- Le lien reste valable pour l'onglet jusqu'à l'arrêt du service. Une page rechargée retrouve l'assistant.
- Le reste est pareil que ci-dessus, sauf ce qu'une page [ne peut pas faire](security.md#service-local). Les réglages vont dans la commande : `local-assistant --set language=fr page ADRESSE`.
- Le navigateur peut demander à la personne avant qu'un site joigne l'ordinateur. Essayé avec Chromium sur une page du même ordinateur ; les autres navigateurs et une page `https` ne sont pas essayés.

## Avec Rust et Tauri

Le SDK est dans [`sdk/rust`](../../sdk/rust). Il a besoin de Tokio. Une application complète est dans [`examples/rust`](../../examples/rust).

```rust
use local_assistant_sdk::{Error, LocalAssistant, Options};

let options = Options {
    program: "/path/local-assistant".into(),
    application: serde_json::from_str(include_str!("application.json"))?,
    ..Options::default()
};
// `desk` met en œuvre `Host` : run, approve et ask sont obligatoires.
let assistant = LocalAssistant::start(options, desk).await?;
match assistant.open().await {
    Ok(_) => {}
    // Montre les modèles, demande à la personne, puis : assistant.download_model(&id).await?
    Err(Error::MissingModels(models)) => show(models),
    Err(error) => return Err(error.into()),
}
assistant.ask("Extend the loan of Dune by 10 days").await?;
assistant.close().await;
```

Quand la personne arrête la demande, la carte est abandonnée (*future dropped*) : ferme alors sa fenêtre. Une carte qui s'arrête sur une erreur refuse.

## Avec Python

Le SDK est dans [`sdk/python`](../../sdk/python). Il emploie asyncio, et aucun autre paquet. Un programme complet est dans [`examples/python`](../../examples/python).

```python
from local_assistant import LocalAssistant, MissingModels

async with await LocalAssistant.start(
    program="/path/local-assistant",
    application=application,
    run=library.run,
    approve=show_card,  # None refuse
    ask=show_form,  # None ferme
    on_event=show_event,
) as assistant:
    try:
        await assistant.open()
    except MissingModels as error:
        ...  # Montre error.models, demande à la personne, puis : await assistant.download_model(id)
    await assistant.ask("Extend the loan of Dune by 10 days")
```

Quand la personne arrête la demande, la carte est annulée (`asyncio.CancelledError`) : ferme alors sa fenêtre.

## Avec C#

Le SDK est dans [`sdk/csharp`](../../sdk/csharp). Il a besoin de .NET 10, et d'aucun autre paquet. Un programme complet est dans [`examples/csharp`](../../examples/csharp).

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
    // Montre missing.Models, demande à la personne, puis : await assistant.DownloadModelAsync(id)
}
await assistant.AskAsync("Extend the loan of Dune by 10 days");
```

Quand la personne arrête la demande, le jeton (*token*) de la carte est annulé : ferme alors sa fenêtre.

## Avec Java et Kotlin

La même bibliothèque sert les deux. Elle est dans [`sdk/java`](../../sdk/java), et a besoin de Java 17 et de Gson. Des programmes complets sont dans [`examples/java`](../../examples/java) et [`examples/kotlin`](../../examples/kotlin).

```java
var options = new Options(Path.of("/path/local-assistant"), application);
// desk: run, approve, ask
try (var assistant = LocalAssistant.start(options, desk)) {
    try {
        assistant.open();
    } catch (MissingModelsException missing) {
        // Montre missing.models(), demande à la personne, puis : assistant.downloadModel(id)
    }
    assistant.ask("Extend the loan of Dune by 10 days");
}
```

Les méthodes attendent le programme : ne les appelle pas depuis le fil d'une fenêtre (*thread*). Quand la personne arrête la demande, `StopSignal` lance la fonction donnée à `onStop` : ferme alors la carte.

## Pareil dans chaque SDK

- Les appels des SDK C# et Java n'arrivent pas sur le fil d'une fenêtre : reviens dessus avant de montrer une carte.
- Une carte peut appeler `open` ou `close`. L'affichage d'un événement ne doit pas attendre l'assistant.
- Un champ absent de la réponse d'une carte garde sa valeur. Un champ sans valeur est refusé.
- Une erreur de l'affichage est donnée à l'application, et n'arrête pas la demande.

## Modèle en ligne

L'application le permet avec le réglage `online.allowed`, et le choisit avec `models.conversation: "online"`. `open` échoue alors avec `OnlineNotAccepted`, comme pour un modèle absent :

```ts
try {
  await assistant.open()
} catch (error) {
  if (!(error instanceof OnlineNotAccepted)) throw error
  const { text, address, hasKey } = error.warning
  // Montre le texte entier. Demande la clé seulement si hasKey est faux.
  const key = await askPerson(text, hasKey)
  await assistant.acceptOnline(address, key)
  await assistant.open()
}
```

Lis la clé dans une fenêtre du système ou dans le programme principal, jamais dans une page web. Ne la garde pas : le moteur la met dans le stockage protégé. À chaque demande, l'événement `online` nomme le service : montre-le toujours. `refuseOnline` retire l'accord.

Les noms suivent le langage : `accept_online` en Rust et en Python, `AcceptOnlineAsync` en C#, `acceptOnline` en Java et en Kotlin.

## Conversations gardées

Avec le réglage `conversation.keep`, le moteur garde chaque conversation sur cet ordinateur. Chaque SDK liste, continue et efface celles de l'application :

| TypeScript | Rust, Python | C# | Java, Kotlin |
|---|---|---|---|
| `conversations()` | `conversations()` | `GetConversationsAsync()` | `conversations()` |
| `resume(id)` | `resume(id)` | `ResumeAsync(id)` | `resume(id)` |
| `deleteConversation(id)` | `delete_conversation(id)` | `DeleteConversationAsync(id)` | `deleteConversation(id)` |

`resume` remplace `open`. D'abord, les événements `person` et `text` donnent tout ce qui a été dit : remplis ta page avec eux. Ensuite, `ask` continue. Sans le réglage, rien de nouveau n'est gardé : la liste contient seulement les conversations déjà là, et celle que tu reprends ne grandit plus. L'événement `notKept` dit qu'une réponse n'est pas dans le fichier : le disque est plein, un autre programme a continué la même conversation, ou la personne l'a effacée depuis un terminal. Une action ne doit pas attendre `open`, `resume` ni l'effacement de la conversation ouverte : ils attendent la fin de cette action. Lis [ce que contient un fichier](security.md#conversations-gardées).

## Sans SDK

| Message | Sens | Contenu |
|---|---|---|
| `session/new` | Vers le moteur | Application dans `_meta["local-assistant/application"]` ; serveurs MCP dans `mcpServers` |
| `session/load` | Vers le moteur | Comme `session/new`, avec le `sessionId` d'une conversation gardée. L'ancien échange arrive avant la réponse |
| `session/list` | Vers le moteur | Conversations gardées de l'application nommée dans `_meta["local-assistant/name"]` |
| `session/delete` | Vers le moteur | Standard. Ferme la conversation si elle est ouverte |
| `session/prompt`, `session/cancel` | Vers le moteur | Standard |
| `session/set_config_option` | Vers le moteur | Option `model` : identifiant d'un modèle de conversation |
| `_local-assistant/run` | Vers l'application | `sessionId` (`outer` pour [un autre assistant](mcp.md)), `action`, `values`. Réponse : `text`, `isError` |
| `elicitation/create` | Vers l'application | Carte ou formulaire de questions. La carte entière est dans `_meta["local-assistant/approval"]`, les questions dans `_meta["local-assistant/questions"]` |
| `session/request_permission` | Vers l'application | Accord simple, si l'application n'a annoncé aucun formulaire |
| `_local-assistant/card-closed` | Vers l'application | Un autre assistant n'attend plus sa carte : ferme-la. Les cartes d'un autre assistant ont la session `outer`, et `session/cancel` ne les ferme pas |
| `_local-assistant/not-kept` | Vers l'application | `reason` : la dernière réponse n'est pas dans le fichier de la conversation |
| `_local-assistant/forgotten` | Vers l'application | `count` : messages retirés car la mémoire était pleine |
| `_local-assistant/models/list` | Vers le moteur | Réponse : `models`, avec `isPresent` et `isChosen` |
| `_local-assistant/models/download`, `/remove`, `/stop` | Vers le moteur | `id` |
| `_local-assistant/models/progress` | Vers l'application | `id`, `present`, `bytes` |
| `_local-assistant/online/accept` | Vers le moteur | `application`, `address`, `key` : la personne accepte le modèle en ligne |
| `_local-assistant/online/refuse` | Vers le moteur | `application` : la personne n'accepte plus |
| `_local-assistant/online` | Vers l'application | `address`, `model` : la conversation quitte l'ordinateur pour cette demande |

- Si un modèle est absent, `session/new` rend une erreur dont `data.missingModels` les liste. Rien n'est téléchargé sans demande.
- Si la personne n'a pas accepté le modèle en ligne, `session/new` et `session/set_config_option` donnent une erreur dont `data.onlineModel` a `address`, `model`, `text` et `hasKey`. Montre `text`, puis envoie l'accord avec la même adresse.
- `_meta["local-assistant/problems"]` de la réponse nomme les serveurs MCP qui ne répondent pas. Les autres fonctionnent.
- Une seule session est ouverte à la fois. Une nouvelle ferme l'ancienne.
- Une seconde demande pendant la première est refusée.
- Les textes à afficher arrivent sans caractère qui commande, coupe ou inverse une ligne. Les identifiants, les valeurs et l'intérieur d'un `schema` restent exacts. Si une valeur à approuver cache un caractère, une ligne de la carte le montre. Un choix d'un `schema` qui inverse le texte est retiré.
- Sans formulaire, l'assistant ne peut pas poser de question : il l'écrit dans sa réponse.
