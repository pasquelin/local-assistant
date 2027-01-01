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
| Recherche avec un modèle en ligne | Elle reste locale : seule la conversation part, jamais le catalogue entier |
| Publication des SDK | Dans ce dépôt et dans ses versions. Aucun site de paquets (npm, crates.io, PyPI, NuGet, Maven Central) pour l'instant |
| Modifications | Après accord |
| Interface | Fournie par chaque application |
| Cibles | Terminal, Electron, Rust ; page web si possible |
| Protocole | ACP version 1, prouvé par un essai |
| Page web | Service sur l'ordinateur. L'[essai d'un modèle dans la page](trials.md#6-un-modèle-dans-une-page-web) a donné non |
| SDK | TypeScript, Rust, Python, C#, puis Java et Kotlin |
| Serveurs MCP | L'application donne la liste ; elle peut permettre à la personne d'en ajouter |
| Première étape | Terminal et Electron ensemble |
| Moteur | Rust : un seul programme, sans Node.js |
| Conversation après la fermeture | Effacée par défaut, réglable |
| Ordre des systèmes | macOS sur puce Apple, puis Windows, puis Linux |
| Entraînement | Dans un dépôt séparé, lié à celui-ci |
| Deux applications en même temps | Chacune ouvre ses modèles. Le système partage les fichiers des modèles : voir l'[essai](trials.md#5-deux-applications-en-même-temps) |
| Ordinateur trop petit pour les modèles | Un message avant le téléchargement, avec la mémoire nécessaire |
| LoRA et documents (RAG) | Le moteur les charge ; chaque application garde les siens |

## Ouvertes

Chaque ligne donne une recommandation. Aucune n'est encore acceptée.

| N° | Question | Recommandation | Raison |
|---|---|---|---|
| 1 | Un paquet ou plusieurs ? | Un dépôt, un paquet par SDK | Le protocole et les SDK changent ensemble |

## Risques à lever par un essai

Les premiers essais ont réussi : voir les [essais techniques](trials.md). Ce risque reste :

1. La vitesse sur un vrai ordinateur Windows ou Linux avec une carte graphique.
