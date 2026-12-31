# Décisions

[English](../en/decisions.md) · **Français**

## Prises

| Sujet | Décision |
|---|---|
| Public visé | Bibliothèque générique, pour toute application |
| Dépôt | Public, licence MIT |
| Documents | Anglais et français |
| Premières langues de l'assistant | Anglais et français |
| Modèles | Locaux, faciles à changer |
| Modifications | Après accord |
| Interface | Fournie par chaque application |
| Cibles | Terminal, Electron, Rust ; page web si possible |
| Autres langages | Des SDK, les langages les plus utilisés d'abord |

## Ouvertes

Chaque ligne donne une recommandation. Aucune n'est encore acceptée.

| N° | Question | Recommandation | Raison |
|---|---|---|---|
| 1 | Quel protocole entre l'application et l'assistant ? | ACP, après un essai court | Standard ouvert ; accords, questions et kits existent |
| 2 | Dans quel langage écrire le moteur ? | TypeScript | Un seul moteur ; les autres langages emploient un SDK |
| 3 | Comment servir une page web ? | Service sur l'ordinateur d'abord, WebAssembly par un essai | Même qualité d'abord ; rien n'est fermé pour la suite |
| 4 | Une application peut-elle choisir un modèle en ligne ? | Prévoir la place, ne pas l'écrire | Cela change la promesse que rien ne sort |
| 5 | Quels SDK d'abord ? | TypeScript, Rust, Python | Couvrent les premières cibles et les usages les plus courants |
| 6 | Un paquet ou plusieurs ? | Un dépôt, un paquet par SDK | Le protocole et les SDK changent ensemble |
| 7 | La conversation est-elle gardée après la fermeture ? | Non par défaut, réglable | Moins de données gardées |
| 8 | Qui peut ajouter un serveur MCP ? | L'application ; la personne si elle le permet | Un serveur lance un programme |
| 9 | Quels systèmes d'abord ? | macOS sur puce Apple, puis Windows, puis Linux | Un système prouvé avant le suivant |

## Risques à lever par un essai

1. Un seul programme avec Node.js et la partie native de `node-llama-cpp`, sur macOS et Windows.
2. Une carte d'accord avec des valeurs corrigeables, à travers ACP.
3. La qualité en anglais : aucune mesure n'existe.
4. La mémoire employée quand deux applications ouvrent chacune leur assistant.
5. La qualité et la vitesse d'un petit modèle dans une page, avec WebAssembly ou WebGPU.
