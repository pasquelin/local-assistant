<div align="center">

# local-assistant

### Un assistant IA local à mettre dans ton application. Il trouve la bonne action, demande l'accord, puis fait le travail.

[![État](https://img.shields.io/badge/%C3%A9tat-premi%C3%A8re%20version-d97757)](docs/fr/decisions.md)
[![Documents](https://github.com/pasquelin/local-assistant/actions/workflows/docs.yml/badge.svg?branch=main)](https://github.com/pasquelin/local-assistant/actions/workflows/docs.yml)
[![Rust](https://img.shields.io/badge/engine-Rust-b7410e?logo=rust&logoColor=white)](https://www.rust-lang.org)
[![MCP](https://img.shields.io/badge/MCP-client%20%2B%20serveur-2b2d30)](docs/fr/mcp.md)
[![Licence : MIT](https://img.shields.io/badge/licence-MIT-1e6fbf)](LICENSE)

**[English](README.md)** · **Français**

**[Documentation](docs/fr/README.md)** · **[Architecture](docs/fr/architecture.md)** · **[Décisions](docs/fr/decisions.md)** · **[Issues](https://github.com/pasquelin/local-assistant/issues)**

</div>

---

> **État : première version, essayée sur macOS avec une puce Apple.** Le moteur, le terminal et les SDK pour TypeScript, Rust, Python, C#, Java et Kotlin fonctionnent, chacun avec un exemple. [Prends le programme ou construis-le](docs/fr/terminal.md#installer). Un modèle en ligne est possible. Les programmes Windows et Linux réussissent les mêmes tests, mais [personne ne les a encore essayés avec une carte graphique](docs/fr/trials.md#7-windows-et-linux).

## Ce qu'il fait

Tu écris « prête ce livre à Marie jusqu'à vendredi ». L'assistant :

1. trouve la bonne action parmi toutes celles de l'application ;
2. lit les données utiles ;
3. pose une question s'il manque une valeur ;
4. montre ce qu'il va changer et attend ton accord ;
5. exécute, puis donne le résultat.

Il fonctionne comme un agent de code dans un terminal, avec deux différences. Il agit sur **ton application**, pas sur du code. Par défaut, le modèle tourne **sur l'ordinateur**. Un modèle en ligne est possible, si l'application et la personne le permettent.

## Où il fonctionne

| Cible | Moyen | État |
|---|---|---|
| Terminal | Une commande, pour essayer et mesurer sans application | Fonctionne |
| Electron | Un processus à part, relié à la fenêtre | Fonctionne |
| Rust, Tauri | Un programme livré avec l'application, ou le moteur comme bibliothèque | Rust fonctionne, Tauri à essayer |
| Page web | Un service sur l'ordinateur | Marche sur le même ordinateur |
| Autres langages | De petits SDK sur un protocole commun | TypeScript, Rust, Python, C#, Java et Kotlin fonctionnent |

## Ce que ton application apporte

- sa liste d'actions, ou un serveur MCP qui les donne ;
- son vocabulaire : but, mots courants et phrases d'exemple, par langue ;
- la façon d'exécuter une action ;
- sa propre interface.

Le moteur ne contient aucune donnée ni aucune règle d'une application.

## Documentation

| Sujet | Document |
|---|---|
| But et limites | [Cadrage](docs/fr/scope.md) |
| Parties du projet et leurs échanges | [Architecture](docs/fr/architecture.md) |
| Tous les réglages | [Réglages](docs/fr/settings.md) |
| Décrire une application, SDK, messages | [Relier une application](docs/fr/protocol.md) |
| Employer des serveurs MCP, en fournir un | [MCP](docs/fr/mcp.md) |
| Electron, Rust, web, autres langages | [Pilotes et SDK](docs/fr/drivers.md) |
| Essayer l'assistant sans application | [Terminal](docs/fr/terminal.md) |
| Accords, secrets, données | [Sécurité](docs/fr/security.md) |
| Mesures et entraînement | [Essais](docs/fr/tests.md) |
| Choix faits et ouverts | [Décisions](docs/fr/decisions.md) |
| Résultats des essais | [Essais techniques](docs/fr/trials.md) |

Les scénarios, les preuves et l'entraînement ont leur propre dépôt : [local-assistant-training](https://github.com/pasquelin/local-assistant-training).

## Contribuer

Lis [CONTRIBUTING](.github/CONTRIBUTING.md) (en anglais). Signale un problème de sécurité [en privé](.github/SECURITY.md).

## Licence

[MIT](LICENSE). Chaque modèle a sa propre licence, écrite dans sa description.
