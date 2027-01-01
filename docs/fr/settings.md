# Réglages

[English](../en/settings.md) · **Français**

Chaque réglage a une valeur par défaut : un fichier vide suffit. Un réglage inconnu ou faux est refusé au démarrage.

## Où ils vivent

Du plus faible au plus fort :

1. la valeur par défaut du moteur ;
2. les réglages de l'application, donnés avec `--settings` par son développeur ;
3. les réglages de la personne, dans `settings.json` ;
4. les options d'une commande du terminal : `--set search.shown=4`.

`local-assistant settings` montre la place du fichier, chaque valeur et son origine.

La variable `LOCAL_ASSISTANT_FOLDER` range tous les fichiers du programme dans un seul dossier : réglages, conversations, journal, et modèles si `models.folder` est absent. Seule la clé d'un service en ligne reste dans le stockage protégé du système.

```json
{
  "language": "fr",
  "models": { "conversation": "qwen3.5-4b" },
  "conversation": { "reasoningTokens": 200 }
}
```

Une application peut **verrouiller** un réglage, ou un groupe entier : `"locked": ["approval", "models.folder"]`.
La personne ne peut alors pas le changer, et voit que l'application l'a verrouillé.

## Modèles

| Réglage | Défaut | Effet |
|---|---|---|
| `models.conversation` | `qwen3.5-4b` | Modèle qui comprend et répond ; `online` prend le [modèle en ligne](#modèle-en-ligne) |
| `models.meaning` | `embeddinggemma-2` | Modèle qui compare le sens ; `null` le retire |
| `models.ranking` | `null` | Relecture des premières actions, par exemple avec `qwen3-reranker-0.6b` |
| `models.folder` | Dossier de données de la personne | Où sont les fichiers |
| `models.lora` | `null` | Petit ajout entraîné pour l'application |

Le modèle de relecture est facultatif : dans nos mesures, il était plus lent, et pas meilleur.

### Ajouter un modèle

Écris `models.json` dans le dossier des modèles. Une entrée dont l'`id` est connu le remplace.

```json
[
  {
    "id": "mon-modele",
    "role": "conversation",
    "name": "Mon modèle",
    "publisher": "Quelqu'un",
    "license": "Apache-2.0",
    "file": "mon-modele.gguf",
    "url": "https://example.test/mon-modele.gguf",
    "sha256": "64 lettres hexadécimales",
    "bytes": 2740937888
  }
]
```

Un fichier d'une autre empreinte est refusé et effacé. D'une autre taille, il compte comme absent.

### Charger un LoRA

```json
{
  "models": {
    "lora": { "file": "/chemin/bibliotheque.gguf", "sha256": "…", "modelSha256": "…", "scale": 1 }
  }
}
```

`modelSha256` est l'empreinte du modèle employé pour l'entraînement. Avec un autre modèle, le LoRA est refusé.

## Conversation

| Réglage | Défaut | Effet |
|---|---|---|
| `language` | Langue du système, sinon anglais | Langue des règles, des outils et des réponses : `en` ou `fr` |
| `conversation.reasoningTokens` | 100 | Réflexion permise à chaque étape ; 0 la supprime |
| `conversation.contextTokens` | 16 384 | Mémoire de la conversation |
| `conversation.turnTokens` | 3 000 | Texte écrit par le modèle pour toute la demande, étapes comprises |
| `conversation.instructions` | Vide | Consignes ajoutées par l'application |
| `conversation.maxCalls` | 12 | Appels d'outil permis pour une demande |
| `conversation.toolAnswerLength` | 6 000 | Caractères d'une réponse d'outil sur une page |
| `conversation.keep` | `false` | Garde chaque conversation dans un fichier de cet ordinateur |

Sans `conversation.keep`, la conversation reste en mémoire. Elle est effacée quand le programme se ferme.

Avec `conversation.keep`, le fichier est écrit après chaque réponse. Il contient les demandes, les réponses et les données que l'assistant a lues. Lis [ce que contient ce fichier](security.md#conversations-gardées).

## Recherche

| Réglage | Défaut | Effet |
|---|---|---|
| `search.shown` | 6 | Actions données au modèle qui choisit |
| `search.reread` | 20 | Actions lues une seconde fois, avec un modèle de relecture |

## Accords

| Réglage | Défaut | Effet |
|---|---|---|
| `approval.read` | `allow` | Lire une donnée ; `ask` montre une carte |
| `approval.write` | `ask` | Modifier une donnée ; `allow` ne montre aucune carte |

Une action dangereuse demande toujours l'accord. Aucun réglage ne le retire.

## Modèle en ligne

La conversation peut employer un service du réseau. La recherche reste sur l'ordinateur. Lis [ce qui part](security.md#modèle-en-ligne).

| Réglage | Défaut | Effet |
|---|---|---|
| `online.allowed` | `false` | Permission. Avec une application, elle seule la donne |
| `online.service` | `claude` | `claude`, ou `openai` pour OpenAI et les services qui emploient son format |
| `online.address` | celle du service | Début de l'adresse, par exemple `https://models.example/v1`. `http` seulement pour cet ordinateur |
| `online.model` | `claude-opus-5-6` | Nom du modèle chez ce service |
| `online.turnTokens` | 16 000 | Texte écrit par le modèle pour une demande, réflexion comprise |

Pour l'employer, mets `models.conversation` à `online`, ou écris `/model online`. La personne lit un avertissement, accepte, puis donne la clé. La clé n'est pas un réglage : le stockage protégé du système la garde.

```bash
local-assistant --set online.allowed=true --set models.conversation=online
```

## Autres assistants

| Réglage | Défaut | Effet |
|---|---|---|
| `mcp.serve` | `false` | Un autre assistant de cet ordinateur peut employer les actions de l'application ouverte : voir [MCP](mcp.md) |

## Choisir une valeur

Les valeurs par défaut conviennent à la plupart des applications. Change un seul réglage, puis repose les mêmes demandes.

| Ce que tu vois | Change | Prix |
|---|---|---|
| L'assistant ne voit pas la bonne action | Complète d'abord sa [description](drivers.md). Puis monte `search.shown` à 8 ou 10 | Plus de texte à lire à chaque étape |
| Il voit la bonne action, mais choisit mal | Monte `conversation.reasoningTokens` à 200 ou 300 | Une réponse plus lente |
| Les réponses sont lentes | Baisse `conversation.reasoningTokens`, puis `search.shown` | Plus d'erreurs possibles |
| Il oublie le début d'une longue conversation | Monte `conversation.contextTokens` à 32 768 | Plus de mémoire |
| L'ordinateur a peu de mémoire | Baisse `conversation.contextTokens` à 8 192 | Il oublie plus tôt |
| Une longue réponse ou une longue tâche s'arrête avant la fin | Monte `conversation.turnTokens`, puis `conversation.maxCalls` | Une erreur dure plus longtemps avant l'arrêt |
| L'assistant lit de longues listes en beaucoup de pages | Monte `conversation.toolAnswerLength` | La conversation remplit sa mémoire plus tôt |
| Il choisit bien, mais doit connaître tes règles | Écris `conversation.instructions`, en quelques lignes | Ce texte est lu dans chaque conversation |
| Le LoRA change trop les réponses | Baisse `models.lora.scale` à 0.5, puis [compare de nouveau](https://github.com/pasquelin/local-assistant-training/blob/main/docs/fr/follow.md) | Un effet plus faible |

- Un token est un morceau de mot : environ 4 lettres en anglais, 3 en français.
- Quand la mémoire de la conversation est pleine, les plus anciens messages sont oubliés, et la personne est prévenue.
- `search.reread` n'a d'effet qu'avec `models.ranking`.
- Aucun réglage ne remplace une description claire d'une action : c'est la première chose à corriger.

Pour suivre l'effet d'un changement, mets `log.enabled` à `true`. Le [journal](#journal) donne chaque action, son résultat et son heure.

## Journal

| Réglage | Défaut | Effet |
|---|---|---|
| `log.enabled` | `false` | Écrit ce qui s'est passé dans un fichier de cet ordinateur |
| `log.exchanges` | `false` | Ajoute les demandes, les valeurs et les réponses |
| `log.training` | `false` | Garde, dans `training.jsonl`, tout ce que le modèle local lit et écrit, pour l'[entraîner](https://github.com/pasquelin/local-assistant-training) |

```json
{ "log": { "enabled": true } }
```

Chaque ligne est un objet JSON avec son heure. Elle dit le départ du programme, chaque action et son résultat, chaque demande et sa fin, et un serveur MCP ou un modèle en échec. La commande `local-assistant settings` montre le chemin du fichier, après celui des réglages.

Après 1 Mo, le fichier devient `log.old.jsonl` et remplace l'ancien : les lignes les plus vieilles partent d'abord. Lis [ce que contient le journal](security.md#journal).
