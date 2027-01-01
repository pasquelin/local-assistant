# Essais techniques

[English](../en/trials.md) · **Français**

Ces essais courts ont levé les principaux risques avant le vrai développement. Date : 31 décembre 2026. Ordinateur : Apple M2 Max, **occupé par d'autres travaux**. Les vitesses sont donc une estimation basse, pas une mesure.

## 1. Les trois modèles dans un seul programme Rust

**Résultat : réussi.** Le programme est un seul fichier de 12 Mo, sans Node.js.

| Rôle | Ouverture | Vitesse |
|---|---|---|
| Sens | 2,2 s | 4 textes en 0,5 s |
| Relecture | 0,9 s | 3 textes en 0,5 s |
| Conversation | 1,9 s | 43 à 56 jetons par seconde |

- Le modèle de conversation a choisi la bonne action et les bonnes valeurs, en français et en anglais.
- Les notes de sens sont les mêmes qu'avec la bibliothèque `node-llama-cpp`, à trois décimales.
- Sur la phrase essayée, les modèles de sens et de relecture placent la bonne action en dernier, avec les deux bibliothèques. La recherche par mots et les phrases d'exemple sont donc nécessaires.
- La bibliothèque Rust publiée ne connaît pas encore EmbeddingGemma 2. L'essai emploie une version exacte de sa branche de développement.

Code : [`trials/models`](https://github.com/pasquelin/local-assistant/tree/511ed4bdd3e2b8f7dc95a9d5356c5c5abbb84541/trials/models).

## 2. Corriger une valeur dans la carte d'accord

**Résultat : réussi.** Electron lance le programme Rust et lui parle avec ACP.

1. Le moteur propose 10 jours.
2. La fenêtre montre un formulaire. La personne écrit 14.
3. Le moteur reçoit `{"book":"Dune","days":14}`.
4. Si la personne refuse, le moteur reçoit un refus.

Non essayé : un client sans formulaire, et une demande arrêtée pendant que la carte est ouverte.

Code : [`trials/approval`](https://github.com/pasquelin/local-assistant/tree/511ed4bdd3e2b8f7dc95a9d5356c5c5abbb84541/trials/approval).

## 3. Charger un LoRA entraîné ailleurs

**Résultat : réussi, avec un avertissement.** Un modèle de 0,8 milliard de paramètres a appris une règle inventée de la bibliothèque fictive, avec MLX, sur le même Mac.

| Question | Sans LoRA | Avec LoRA |
|---|---|---|
| Deux façons de demander la règle, jamais vues | Réponses fausses | La règle exacte, deux fois |
| Capitale de l'Espagne | Madrid | **Rome** |

- MLX et le moteur Rust donnent les mêmes réponses : la conversion est fidèle.
- Le LoRA est un fichier de 3,6 Mo. L'entraînement a employé 3,8 Go de mémoire.
- **Avertissement** : le jeu d'entraînement était trop étroit, et le modèle a perdu une connaissance simple. Un LoRA doit se mesurer aussi sur ce qu'il ne doit *pas* changer.
- Un premier entraînement, avec un pas cinq fois plus grand, a donné des phrases abîmées.
- Les convertisseurs récents de llama.cpp réunissent certaines tables du modèle. Le fichier du modèle et le LoRA doivent employer la même disposition.

Code : [`lora.rs`](https://github.com/pasquelin/local-assistant/blob/511ed4bdd3e2b8f7dc95a9d5356c5c5abbb84541/trials/models/src/bin/lora.rs), et l'entraînement dans [local-assistant-training](https://github.com/pasquelin/local-assistant-training).

## 4. Le moteur complet

**Résultat : 66 demandes justes sur 68.** Le moteur trouve l'action, remplit les valeurs, demande l'accord et répond, avec les modèles par défaut.

| Jeu | Justes | Premier texte | Réponse complète |
|---|---|---|---|
| Réglage, français | 22 sur 22 | 6,4 s | 6,6 s |
| Réglage, anglais | 21 sur 22 | 5,9 s | 6,3 s |
| Contrôle, français | 11 sur 12 | 6,8 s | 7,3 s |
| Contrôle, anglais | 12 sur 12 | 6,5 s | 6,9 s |

- Les jeux de contrôle ont été mesurés une seule fois, après le réglage.
- Les temps sont des médianes sur un ordinateur occupé. Il faut les mesurer de nouveau sur un ordinateur au repos.
- Les deux échecs : « Who has Dune at the moment? » et « Marie Durand ne veut plus Germinal, enlève-la de la liste ».
- Avec le modèle de classement, les jeux de réglage n'ont pas donné de meilleure justesse, et chaque réponse a pris 1,4 à 2 s de plus. Ce modèle reste facultatif.

### Après les premières améliorations

Les modèles restent ouverts entre deux conversations, et les règles et les cartes connues ne sont pas relues. Même ordinateur occupé, jeux de réglage seulement.

| Jeu | Justes | Premier texte | Réponse complète |
|---|---|---|---|
| Réglage, français | 21 sur 22 | 5,3 s | 6,0 s |
| Réglage, anglais | 22 sur 22 | 6,5 s | 6,9 s |

Une demande française réussit ou échoue d'une mesure à l'autre : « Ajoute deux exemplaires de Persuasion de Jane Austen ».

Pour mesurer de nouveau : `local-assistant bench tuning-fr --details`.

## 5. Deux applications en même temps

Mesuré sur un Mac à puce M2 Max avec 96 Go, avec les modèles par défaut et une conversation de 16 384 jetons. Chaque assistant a répondu à une demande, puis les deux ont répondu en même temps.

| Assistants ouverts | Mémoire propre | Fichiers des modèles en mémoire | Total |
|---|---|---|---|
| Un | 0,9 Go | 3,0 Go | 3,9 Go |
| Deux | 1,9 Go | 3,0 Go, partagés | 4,9 Go |

- Le système ouvre chaque fichier une seule fois pour les deux programmes. Une deuxième application avec les mêmes modèles coûte 1 Go, pas 3,9 Go.
- Deux applications avec des modèles différents ne les partagent pas : compte chaque fichier.
- Toute la mémoire revient quand le programme se ferme. Une application peut fermer son assistant quand personne ne s'en sert.
- Le partage est mesuré sur macOS seulement.

## 6. Un modèle dans une page web

**Résultat : non.** Les modèles assez petits pour une page ne comprennent pas assez de demandes. Le modèle par défaut les comprend, mais il est trop lent et trop lourd pour une page. Une page utilise [le service sur l'ordinateur](protocol.md#avec-une-page-web).

Le même moteur a mesuré deux modèles plus petits avec les demandes de réglage, sur une machine Linux sans carte graphique.

| Modèle | Anglais | Français | Premier téléchargement, avec le modèle de recherche |
|---|---|---|---|
| Qwen3.5 0.8B | 10 sur 22 | 3 sur 22 | 0,8 Go |
| Qwen3.5 2B | 7 sur 22 | 13 sur 22 | 1,6 Go |
| Qwen3.5 4B, par défaut | 22 sur 22 | 21 sur 22 | 3,1 Go |

La vitesse est mesurée avec le même llama.cpp, construit pour WebAssembly (mémoire 64 bits, SIMD, 4 fils) et lancé par Node.js sur un Mac occupé à puce M2 Max.

| Fichier du modèle | Voie | Lit | Écrit |
|---|---|---|---|
| 0.6B, 0,6 Go | WebAssembly | 77 à 83 jetons/s | 30 à 57 jetons/s |
| 0.6B, 0,6 Go | Programme, processeur seul | 490 à 640 jetons/s | 52 à 102 jetons/s |
| 4B, 2,7 Go | WebAssembly | 9,5 jetons/s | 6,3 jetons/s |
| 4B, 2,7 Go | Programme, carte graphique | 754 jetons/s | 61 jetons/s |

- Chaque petit modèle est mesuré une seule fois, avec les consignes réglées pour le modèle 4B.
- Le plus long texte que le moteur lit en une fois a environ 1 400 jetons. À 9,5 jetons/s, le modèle 4B demande plus de deux minutes pour le lire.
- Le fichier 0.6B a pris 1,15 Go de mémoire dans WebAssembly. Le moteur lui-même ajoute 5,5 Mo au téléchargement.
- WebGPU n'est pas essayé. Il change la vitesse, pas la justesse d'un petit modèle, et le modèle 4B garde son téléchargement de 3,1 Go.
- Aucun vrai navigateur n'est mesuré. Les fils exigent aussi que le site envoie deux en-têtes particuliers (COOP et COEP).

Refais l'essai quand un modèle de moins de 1 Go réussit les demandes de réglage.

## 7. Windows et Linux

**Résultat : réussi, avec le processeur seul.** GitHub construit l'archive de chaque système. Une machine neuve, sans outil de développement ajouté, l'ouvre ensuite et répond aux 4 premières demandes anglaises de réglage avec les modèles par défaut.

| Système | Processeur | Justes | Premier texte | Réponse entière | Archive |
|---|---|---|---|---|---|
| Windows Server 2025, x64 | AMD EPYC 7763, 4 fils | 4 sur 4 | 83 s | 91 s | 29 Mo |
| Ubuntu 24.04, x64 | Intel Xeon 6975P-C, 4 fils | 4 sur 4 | 80 s | 82 s | 36 Mo |

- Ces machines n'ont pas de carte graphique. Cette vitesse est trop faible pour un usage quotidien : sans carte, préfère un modèle en ligne.
- Les tests du moteur et de tous les SDK réussissent sur les deux systèmes.
- Chaque version refait cet essai, et n'est pas publiée avec moins de 3 réponses justes sur 4.
- Reste à essayer : un vrai ordinateur Windows, et une carte graphique avec Vulkan sur les deux systèmes.
