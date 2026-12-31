# Réglages

[English](../en/settings.md) · **Français**

Ceci est une proposition. Chaque réglage a une valeur par défaut : un fichier vide doit suffire.

## Où ils vivent

Du plus faible au plus fort :

1. la valeur par défaut du moteur ;
2. les réglages de l'application, écrits par son développeur ;
3. les réglages de la personne, sur son ordinateur ;
4. les options d'une commande du terminal.

Une application peut **verrouiller** un réglage. La personne ne peut alors pas le changer, et voit qui l'a verrouillé.

## Modèles

| Réglage | Défaut proposé | Effet |
|---|---|---|
| `models.conversation` | Qwen3.5 4B | Modèle qui comprend et répond |
| `models.meaning` | EmbeddingGemma 2 | Modèle qui compare le sens |
| `models.ranking` | Qwen3 Reranker 0.6B | Relecture ; `null` la supprime |
| `models.folder` | Dossier de l'application | Où sont les fichiers |
| `models.source` | Adresse de l'éditeur | D'où viennent les fichiers |
| `models.idleMinutes` | À choisir | Temps sans demande avant de libérer la mémoire |

Un modèle est décrit par son nom, sa licence, son adresse, sa taille et son empreinte SHA-256. Un fichier d'une autre empreinte est refusé.

## Modèle en ligne

| Réglage | Défaut proposé | Effet |
|---|---|---|
| `online.allowed` | Non | L'application permet un modèle en ligne |
| `online.enabled` | Non | La personne l'a activé, après un avertissement |
| `online.provider` | Vide | `claude` ou `openai-compatible` |
| `online.model` | Vide | Modèle employé pour la conversation |
| `online.address` | Adresse du fournisseur | Autre serveur qui emploie le format OpenAI |
| `online.key` | Vide | Nom de la clé enregistrée, jamais la clé |

Les modèles de sens et de relecture restent locaux.

## Conversation

| Réglage | Défaut proposé | Effet |
|---|---|---|
| `language` | Langue du système, sinon anglais | Langue des règles, des outils et des réponses |
| `conversation.reasoningTokens` | 300 | Réflexion permise ; 0 la supprime |
| `conversation.contextTokens` | 16 384 | Mémoire de la conversation |
| `conversation.turnTokens` | 1 500 | Texte écrit par le modèle pour toute la demande, étapes comprises |
| `conversation.instructions` | Vide | Consignes ajoutées par l'application |
| `conversation.history` | Effacée à la fermeture | Garde ou non la conversation |
| `conversation.maxCalls` | À choisir | Appels d'outil permis pour une demande |
| `conversation.toolAnswerLength` | À choisir | Longueur d'une réponse d'outil avant la coupe |

## Recherche

| Réglage | Défaut proposé | Effet |
|---|---|---|
| `search.candidates` | 20, en cours de mesure | Actions données au modèle qui choisit |
| `search.reread` | 20 | Actions lues une seconde fois |

## Accords

| Réglage | Défaut proposé | Effet |
|---|---|---|
| `approval.read` | Jamais demandé | Lire une donnée |
| `approval.write` | Toujours demandé | Modifier une donnée |
| `approval.final` | Toujours demandé, verrouillé | Action sans retour possible |
| `approval.unattended` | Refuser | Réponse quand personne ne peut donner l'accord, par exemple dans un script |

## Serveurs MCP

Voir [MCP](mcp.md).

## Journal

| Réglage | Défaut proposé | Effet |
|---|---|---|
| `log.level` | Erreurs | Détail du journal |
| `log.content` | Non | Écrit aussi les demandes et les réponses |
| `log.maxSize`, `log.maxDays` | À choisir | Taille et âge avant d'effacer le journal |
