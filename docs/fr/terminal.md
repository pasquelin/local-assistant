# Terminal

[English](../en/terminal.md) · **Français**

Le terminal essaie l'assistant sans application. Il emploie le même moteur.

## Installer

Chaque [version](https://github.com/pasquelin/local-assistant/releases) donne le programme de chaque système, le SDK TypeScript, et leurs empreintes SHA-256 dans `SHA256SUMS` :

| Système | Version la plus ancienne | Carte graphique |
|---|---|---|
| macOS, puce Apple | 13.3 | Metal |
| Windows, x64 | 11 | Vulkan |
| Linux, x64 ou ARM | Les bibliothèques d'Ubuntu 24.04 (glibc 2.39) | Vulkan |

- Sur Windows et Linux, garde ensemble les fichiers de l'archive. Le programme prend la bibliothèque faite pour le processeur, et la carte graphique si son pilote connaît Vulkan. Sans elle, ou si sa mémoire est trop petite, il calcule avec les cœurs physiques du processeur, plus lentement.
- Sur Linux, un téléchargement demande les certificats du système : le paquet `ca-certificates`, absent de certaines petites images.
- Le programme n'a pas de signature : une application qui le livre le signe avec son propre certificat. Windows et macOS peuvent montrer un avertissement pour un programme téléchargé seul.

Pour le construire, il faut [Rust](https://rustup.rs), CMake et un compilateur C++. Sur Windows et Linux, cette construction simple emploie seulement le processeur, qui doit connaître AVX2 : [`scripts/package.sh`](../../scripts/package.sh) construit celle d'une version, avec le kit Vulkan.

```bash
cargo build --release
./target/release/local-assistant models            # ce qui est choisi, sa licence et sa taille
./target/release/local-assistant models download   # environ 3 Go
./target/release/local-assistant
```

Sans autre choix, il ouvre la bibliothèque d'exemple : *Prolonge de 10 jours le prêt de Dune pour Marie Durand*.

## Commandes

| Commande | Effet |
|---|---|
| `local-assistant` | Ouvre une conversation |
| `local-assistant "ma demande"` | Répond une fois, puis s'arrête |
| `local-assistant models` | Montre les modèles ; `download` et `remove` les changent |
| `local-assistant search "ma demande"` | Montre les actions trouvées, la meilleure d'abord |
| `local-assistant mcp` | Contrôle les serveurs MCP ; `add` et `remove` les changent |
| `local-assistant mcp connect NOM` | Lancé par un autre assistant, pour employer l'application ouverte NOM : voir [MCP](mcp.md) |
| `local-assistant settings` | Montre les réglages et leur origine |
| `local-assistant bench` | Mesure la qualité et la vitesse sur la bibliothèque d'exemple |
| `local-assistant page ADRESSE` | Permet à une page web d'employer l'assistant : voir [le protocole](protocol.md#avec-une-page-web) |
| `local-assistant acp` | Sert une application, avec le [protocole](protocol.md) |

- `--application fichier.json` donne le nom, le but, le vocabulaire et les documents d'une application. Ses serveurs MCP exécutent les actions.
- `--set nom=valeur`, avant la commande, change un [réglage](settings.md) pour cette fois seulement.

## Dans la conversation

- Chaque appel d'outil s'affiche, avec ses valeurs.
- Une modification montre la carte d'accord. Les flèches choisissent Non, Corriger ou Oui. Non est le premier : Entrée seule n'accepte jamais.
- Une question montre ses choix. Les flèches déplacent, la barre d'espace coche quand plusieurs choix sont possibles, Entrée envoie.
- `/model` change le modèle, `/new` efface la conversation, `/settings` montre les réglages, `/help` donne la liste des commandes. Le modèle ne reçoit jamais ces lignes.
- Sans vrai terminal (un tube, un script), des lettres et des numéros remplacent les flèches : `o`, `c`, `1, 3`.
- `Ctrl+C` arrête la demande en cours. `Ctrl+D` ferme.

## Conversations gardées

Avec le réglage `conversation.keep`, chaque conversation reste sur cet ordinateur. `/conversations` en continue une ancienne.

```bash
local-assistant --resume ID                # continue cette conversation
local-assistant conversations              # en donne la liste
local-assistant conversations delete ID    # les efface
```

## Modèle en ligne

Avec le réglage `online.allowed`, `/model online` montre ce qui quitte l'ordinateur, puis demande l'accord et la clé. Lis [les réglages](settings.md#modèle-en-ligne).

```bash
local-assistant online                          # applications qui emploient un modèle en ligne
local-assistant online refuse "Little Library"  # retire l'accord, tout de suite
```

Pour remplacer une clé, retire l'accord, puis accepte de nouveau.

## Sans personne

```bash
local-assistant "Prolonge de 10 jours le prêt de Dune pour Marie Durand" --json --allow extend_loan
```

Chaque ligne est un événement JSON ; la dernière est `answer` ou `error`.
Toute modification est refusée, sauf celles données avec `--allow`. Une action sans retour est toujours refusée.

## Application d'exemple

[`examples/library`](../../examples/library) est une petite bibliothèque fictive : livres, membres et prêts. Elle essaie lectures, modifications, dangers et noms ambigus, sans donnée réelle.
