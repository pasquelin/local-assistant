# Terminal

[English](../en/terminal.md) · **Français**

Le terminal essaie l'assistant sans application. Il emploie le même moteur et le même protocole.
Ces commandes sont une proposition : aucune n'existe encore.

| Commande | Effet |
|---|---|
| `local-assistant` | Ouvre une conversation |
| `local-assistant "ma demande"` | Répond une fois, puis s'arrête |
| `local-assistant models` | Montre, télécharge ou supprime les modèles |
| `local-assistant search "ma demande"` | Montre les actions trouvées et leur rang |
| `local-assistant mcp` | Ajoute, retire ou contrôle un serveur MCP |
| `local-assistant settings` | Montre chaque réglage et son origine |
| `local-assistant bench` | Mesure la qualité sur les jeux d'essai |

## Dans la conversation

- Chaque appel d'outil s'affiche, avec ses valeurs.
- Une modification montre la carte d'accord. La réponse par défaut est non.
- Une question avec des choix se répond par un numéro.
- `Échap` arrête la demande en cours.

## Sans personne

Un script peut employer l'assistant et recevoir du JSON.
Dans ce mode, toute modification est refusée, sauf celles données au lancement.

## Application d'exemple

Le projet contiendra une petite bibliothèque fictive : livres, membres et prêts. Elle essaie lectures, modifications, dangers et noms ambigus, sans donnée réelle.
