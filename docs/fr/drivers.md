# Pilotes et SDK

[English](../en/drivers.md) · **Français**

Un **pilote** lance l'assistant depuis une application, transmet les messages et l'arrête.
Un **SDK** donne les mêmes fonctions dans un langage, avec ses propres types.
Aucun des deux ne contient de recherche, de modèle ni d'interface.

## Cibles

| Cible | Lancement | Échange | Ordre |
|---|---|---|---|
| Terminal | Même programme | Entrée et sortie standard | 1 |
| Electron | Programme livré avec l'application | Entrée et sortie standard | 1 |
| Rust, Tauri | Programme livré avec l'application | Entrée et sortie standard | 2 |
| Page web | Service sur l'ordinateur | WebSocket local | 3 |

## Terminal

Voir le [terminal](terminal.md). C'est aussi le client de référence : un nouveau pilote doit se comporter de la même façon.

## Electron

- Le processus principal lance le programme de l'assistant. Les modèles ne s'ouvrent jamais dans l'application.
- La page passe par le processus principal, qui contrôle chaque message.
- L'application exécute les actions avec la session de la personne. L'assistant ne reçoit aucun jeton.

## Rust et Tauri

- Le moteur est écrit en Rust. Une application peut lancer le programme, comme Electron, ou employer le moteur comme bibliothèque.
- Le programme séparé est conseillé : un modèle qui s'arrête ne ferme pas l'application. Tauri documente [cette méthode](https://v2.tauri.app/develop/sidecar/).
- Le pilote arrête ce programme quand l'application se ferme.

## Web

Une page ne peut pas lancer un programme. Trois voies existent :

| Voie | Avantage | Limite |
|---|---|---|
| Service sur l'ordinateur | Local, même moteur, même qualité | La personne doit l'installer |
| Service sur un serveur | Rien à installer | Les données quittent l'ordinateur ; coût du serveur |
| WebAssembly ou WebGPU dans la page | Local, rien à installer | Petits modèles, premier téléchargement lourd, dépend du navigateur |

La première voie existe : voir [le protocole](protocol.md#avec-une-page-web). Le service exige un jeton et refuse les pages inconnues. Sinon, tout site visité pourrait commander l'assistant. Voir la [sécurité](security.md#service-local).

WebAssembly est une autre façon de faire tourner les modèles, pas un autre assistant. Pour garder cette voie ouverte, la conversation, la recherche et les accords ne doivent pas dépendre de l'ordinateur (fichiers, programmes, réseau). Seule la partie des modèles change.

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

Chaque SDK de ce tableau existe, sauf ceux sur demande. Le SDK TypeScript emploie le kit ACP officiel. Chaque autre SDK contient la petite partie du protocole dont il a besoin : cela marche dans chaque langage, et n'ajoute presque aucune dépendance.

## Conformité

Un seul jeu d'échanges enregistrés, dans [`sdk/conformity`](../../sdk/conformity), contrôle chaque SDK. Un SDK est accepté quand il donne les messages attendus, refus compris. Un nouveau cas contrôle alors tous les SDK.

## Ce qu'une application fournit toujours

1. son nom et son but, en une phrase par langue ;
2. ses actions, ou son serveur MCP ;
3. sa fonction d'exécution ;
4. sa carte d'accord et sa question, avec ses propres composants.
