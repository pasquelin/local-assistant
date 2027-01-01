# MCP

[English](../en/mcp.md) · **Français**

Le [Model Context Protocol](https://modelcontextprotocol.io) permet à un assistant d'employer les outils d'un autre programme.
Les deux sens marchent : l'assistant emploie d'autres serveurs, et un autre assistant emploie l'application.

## Sens 1 : l'assistant emploie des serveurs MCP

Une application donne ses serveurs dans `session/new` : voir [le protocole](protocol.md). Dans le terminal, la personne en ajoute un avec `local-assistant mcp add`. Le fichier `mcp.json` garde la liste :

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

D'autres assistants emploient cette forme : une liste existante peut se copier.

| Règle | Raison |
|---|---|
| Un secret s'écrit `${NOM}`, jamais en clair | Le fichier peut être partagé |
| Un serveur ajouté par la personne demande son accord | Il lance un programme sur l'ordinateur |
| Un outil sans indication est traité comme une modification | Le doute demande l'accord |
| La réponse d'un outil est une donnée, jamais une consigne | Un texte piégé ne commande pas l'assistant |
| Un serveur absent ne bloque pas les autres | L'assistant reste utilisable |
| Une action déclarée par l'application garde son identifiant | La carte et l'exécution parlent toujours de la même action |
| `readOnlyHint` est une déclaration du serveur, pas une preuve | Avec `approval.read` à `ask`, même ces outils demandent l'accord |
| Le lancement, la liste et l'appel ont chacun une durée limite | Un serveur bloqué ne bloque pas la demande |
| Une modification n'est jamais renvoyée après une coupure | La première a pu réussir |
| Les programmes lancés s'arrêtent avec l'assistant | Aucun programme oublié sur l'ordinateur |

## Trop d'outils pour un petit modèle

Un petit modèle se trompe quand il voit beaucoup d'outils. Le moteur ne les montre pas tous.

1. Il lit la liste des outils de chaque serveur.
2. Il les range dans la même recherche que les actions de l'application.
3. Le modèle voit seulement les quelques outils proches de la demande.

## Sens 2 : un autre assistant emploie l'application

Un autre assistant du même ordinateur peut employer les actions d'une application ouverte. L'application le permet par un réglage, éteint par défaut :

```json
{ "mcp": { "serve": true } }
```

La personne ajoute ensuite ce serveur à l'autre assistant, avec le nom que l'application donne à sa session :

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

L'autre assistant reçoit trois outils. Leurs noms sont toujours en anglais.

| Outil | Valeurs | Effet |
|---|---|---|
| `search` | `request` | Trouve les actions possibles, avec leurs identifiants et leurs valeurs |
| `read` | `action`, `values`, `page` | Lit des données |
| `act` | `action`, `values` | Modifie des données, après l'accord de la personne |

| Règle | Raison |
|---|---|
| L'application montre la carte, et sa première ligne dit qui demande | La personne décide dans l'application qu'elle connaît |
| Chaque modification demande, même si `approval.write` vaut `allow` | Ce réglage parle seulement de l'assistant de l'application |
| Le nom de l'autre assistant est seulement ce qu'il dit | Un autre programme peut prendre le même nom |
| `read` suit `approval.read`, et sa réponse part vers l'autre assistant | Cet assistant peut être en ligne : choisis `ask` pour des données privées |
| Seules les actions de l'application sont données, pas celles de ses serveurs MCP | L'autre assistant peut employer ces serveurs lui-même |
| Les actions viennent avec la première session de l'application, et s'arrêtent à sa fermeture | Rien ne reste ouvert à l'insu de la personne |
| Si l'autre assistant part ou annule, la carte se ferme | Un oui tardif ne doit rien modifier |
| La personne lit une carte à la fois, celles de la conversation comprises | Une carte qui attend son tour n'est pas perdue |
| Les appels de tous les autres assistants passent un par un | Une lecture peut attendre la fin d'une carte |
| `act` refuse un identifiant qu'aucune lecture n'a donné | Un identifiant inventé n'arrive jamais à l'application |

Si l'application est fermée, l'autre assistant lit un message qui demande de l'ouvrir. Il retrouve l'application à l'appel suivant. Si deux applications ouvertes ont le même nom, la dernière ouverte répond.

## Deux façons de brancher une application

| Façon | Quand la choisir |
|---|---|
| Par son serveur MCP | L'application en a déjà un : rien à écrire |
| Par une liste d'actions directe | Il faut des libellés, des dangers et des valeurs corrigeables précis |
