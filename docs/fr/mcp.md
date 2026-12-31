# MCP

[English](../en/mcp.md) · **Français**

Le [Model Context Protocol](https://modelcontextprotocol.io) permet à un assistant d'employer les outils d'un autre programme.
Le sens 1 fonctionne. Le sens 2 est prévu.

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

## Sens 2 : l'application devient un serveur MCP

Les mêmes actions peuvent servir à un autre assistant. Le moteur fournira un serveur avec trois outils : chercher, lire, agir.

L'accord reste demandé **par l'application**, même quand l'assistant est extérieur.

## Deux façons de brancher une application

| Façon | Quand la choisir |
|---|---|
| Par son serveur MCP | L'application en a déjà un : rien à écrire |
| Par une liste d'actions directe | Il faut des libellés, des dangers et des valeurs corrigeables précis |
