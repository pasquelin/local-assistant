# MCP

[English](../en/mcp.md) · **Français**

Le [Model Context Protocol](https://modelcontextprotocol.io) permet à un assistant d'employer les outils d'un autre programme.
Le projet l'emploie dans les deux sens. Le format ci-dessous est une proposition.

## Sens 1 : l'assistant emploie des serveurs MCP

L'application, ou la personne, donne une liste de serveurs :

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
| `readOnlyHint` est une déclaration du serveur, pas une preuve | L'application confirme quels outils passent sans accord |
| Le lancement, la liste et l'appel ont chacun une durée limite | Un serveur bloqué ne bloque pas la demande |
| Une modification n'est jamais renvoyée après une coupure | La première a pu réussir |
| Les programmes lancés s'arrêtent avec l'assistant | Aucun programme oublié sur l'ordinateur |

## Trop d'outils pour un petit modèle

Un petit modèle se trompe quand il voit beaucoup d'outils. Le moteur ne les montre pas tous.

1. Il lit la liste des outils de chaque serveur.
2. Il les range dans la même recherche que les actions de l'application.
3. Le modèle voit seulement les quelques outils proches de la demande.

## Sens 2 : l'application devient un serveur MCP

Les mêmes actions peuvent servir à un autre assistant. Le moteur fournirait un serveur avec trois outils : chercher, lire, agir.

L'accord reste demandé **par l'application**, même quand l'assistant est extérieur.

## Deux façons de brancher une application

| Façon | Quand la choisir |
|---|---|
| Par son serveur MCP | L'application en a déjà un : rien à écrire |
| Par une liste d'actions directe | Il faut des libellés, des dangers et des valeurs corrigeables précis |
