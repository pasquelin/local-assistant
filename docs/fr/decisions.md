# Décisions

[English](../en/decisions.md) · **Français**

## Prises

| Sujet | Décision |
|---|---|
| Public visé | Bibliothèque générique, pour toute application |
| Dépôt | Public, licence MIT |
| Documents | Anglais et français |
| Premières langues de l'assistant | Anglais et français |
| Modèles | Locaux par défaut, faciles à changer ; modèles en ligne possibles |
| Modèles en ligne | Claude, et les services qui emploient le format OpenAI |
| Activation du mode en ligne | L'application le permet, puis la personne l'active après un avertissement |
| Modifications | Après accord |
| Interface | Fournie par chaque application |
| Cibles | Terminal, Electron, Rust ; page web si possible |
| Protocole | ACP version 1, si un essai court réussit |
| Page web | Service sur l'ordinateur d'abord, puis un essai de WebAssembly |
| SDK | TypeScript, Rust, Python, C#, puis Java et Kotlin |
| Serveurs MCP | L'application donne la liste ; elle peut permettre à la personne d'en ajouter |
| Première étape | Terminal et Electron ensemble |

## Ouvertes

Chaque ligne donne une recommandation. Aucune n'est encore acceptée.

| N° | Question | Recommandation | Raison |
|---|---|---|---|
| 1 | Dans quel langage écrire le moteur ? | TypeScript | Un seul moteur ; les autres langages emploient un SDK |
| 2 | Un paquet ou plusieurs ? | Un dépôt, un paquet par SDK | Le protocole et les SDK changent ensemble |
| 3 | La conversation est-elle gardée après la fermeture ? | Non par défaut, réglable | Moins de données gardées |
| 4 | Quels systèmes d'abord ? | macOS sur puce Apple, puis Windows, puis Linux | Un système prouvé avant le suivant |
| 5 | La recherche reste-t-elle locale avec un modèle en ligne ? | Oui | Seule la conversation part ; le catalogue entier ne part pas |

## Risques à lever par un essai

1. Un seul programme avec Node.js et la partie native de `node-llama-cpp`, sur macOS et Windows.
2. Une carte d'accord avec des valeurs corrigeables, par un formulaire ACP.
3. La qualité en anglais : aucune mesure n'existe.
4. La mémoire employée quand deux applications ouvrent chacune leur assistant.
5. La qualité et la vitesse d'un petit modèle dans une page, avec WebAssembly ou WebGPU.
6. `node-llama-cpp` dans un processus utilitaire d'Electron. Cet essai vient en premier.
