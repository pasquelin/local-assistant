# Pilotes et SDK

[English](../en/drivers.md) · **Français**

Un **pilote** lance l'assistant depuis une application, transmet les messages et l'arrête.
Un **SDK** donne les mêmes fonctions dans un langage, avec ses propres types.
Aucun des deux ne contient de recherche, de modèle ni d'interface.

## Cibles

| Cible | Lancement | Échange | Ordre |
|---|---|---|---|
| Terminal | Même programme | Entrée et sortie standard | 1 |
| Electron | Processus utilitaire | Messages internes | 1 |
| Rust, Tauri | Programme livré avec l'application | Entrée et sortie standard | 2 |
| Page web | Service sur l'ordinateur | WebSocket local | 3 |

## Terminal

Voir le [terminal](terminal.md). C'est aussi le client de référence : un nouveau pilote doit se comporter de la même façon.

## Electron

- Les modèles s'ouvrent hors de la page. La bibliothèque `node-llama-cpp` [arrête l'application](https://node-llama-cpp.withcat.ai/guide/electron) si une page l'emploie.
- La page passe par le processus principal, qui contrôle chaque message.
- L'application exécute les actions avec la session de la personne. L'assistant ne reçoit aucun jeton.
- **À prouver en premier par un essai** : `node-llama-cpp` dans un processus utilitaire. Sa documentation parle seulement du processus principal.

## Rust et Tauri

- Le moteur reste en TypeScript. Un second moteur en Rust doublerait l'entretien.
- L'application livre le programme de l'assistant et le lance. Tauri documente [cette méthode avec Node.js](https://v2.tauri.app/learn/sidecar-nodejs/).
- Le pilote arrête ce programme quand l'application se ferme.
- **À prouver par un essai** : un seul programme qui contient aussi la partie native de `node-llama-cpp`.
- Si cet essai échoue, l'application livre un dossier : Node.js, le moteur et la partie native.

## Web

Une page ne peut pas lancer un programme. Trois voies existent :

| Voie | Avantage | Limite |
|---|---|---|
| Service sur l'ordinateur | Local, même moteur, même qualité | La personne doit l'installer |
| Service sur un serveur | Rien à installer | Les données quittent l'ordinateur ; coût du serveur |
| WebAssembly ou WebGPU dans la page | Local, rien à installer | Petits modèles, premier téléchargement lourd, dépend du navigateur |

Le service sur l'ordinateur doit exiger un jeton et refuser les pages inconnues. Sinon, tout site visité pourrait commander l'assistant. Voir la [sécurité](security.md#service-local).

WebAssembly est une autre façon de faire tourner les modèles, pas un autre assistant. Pour garder cette voie ouverte, la conversation, la recherche et les accords ne doivent pas dépendre de Node.js. Seule la partie des modèles change.

## SDK pour les autres langages

Tous les SDK emploient le même protocole. Les premiers couvrent les langages les plus utilisés :

| Langage | Applications couvertes | Ordre |
|---|---|---|
| TypeScript, JavaScript | Electron, Node.js, web | 1 |
| Rust | Tauri, applications natives | 2 |
| Python | Scripts, outils, données | 3 |
| C# | Windows, Unity | 4 |
| Java, Kotlin | Bureau, serveurs | 5 |
| Swift | macOS | Sur demande |
| Go | Outils, serveurs | Sur demande |

Si l'essai d'ACP réussit, ses kits existants font une partie du travail. Un SDK ajoute alors seulement le lancement du programme, les actions et la carte d'accord. Aucun kit ACP officiel n'a été trouvé pour C# : ce SDK demande plus de travail.

## Conformité

Un seul jeu d'échanges enregistrés contrôle chaque SDK. Un SDK est accepté quand il donne les messages attendus, refus compris.

## Ce qu'une application fournit toujours

1. son nom et son but, en une phrase par langue ;
2. ses actions, ou son serveur MCP ;
3. sa fonction d'exécution ;
4. sa carte d'accord et sa question, avec ses propres composants.
