# Architecture

[English](../en/architecture.md) · **Français**

Les modèles en ligne, la page web et le serveur MCP sont prévus ; le reste existe. Le code est dans `crates` : `core` (conversation, recherche, accords, sans fichier ni réseau), `models` (fichiers, llama.cpp), `cli` (terminal, ACP, client MCP). Les SDK sont dans `sdk`. Les points ouverts sont dans les [décisions](decisions.md).

## Vue d'ensemble

```mermaid
flowchart LR
  subgraph Clients
    T[Terminal]
    E[Electron]
    R[Rust, Tauri]
    W[Page web]
    O[Autres langages]
  end
  subgraph Processus de l'assistant
    P[Protocole]
    C[Conversation]
    S[Recherche]
    A[Accords et questions]
    M[Modèles]
  end
  subgraph Actions
    H[Actions de l'application]
    X[Serveurs MCP]
  end
  T --> P
  E --> P
  R --> P
  W --> P
  O --> P
  P --> C
  C --> S
  C --> A
  C --> M
  S --> M
  C --> H
  C --> X
```

## Une règle : un processus à part

L'assistant tourne dans son propre processus. Les clients lui parlent par des messages.

- Un modèle qui s'arrête ne ferme pas l'application.
- La mémoire se libère quand l'assistant se ferme.
- Le même processus sert tous les clients, quel que soit leur langage.

Une page web sans service local est l'exception. Voir les [pilotes](drivers.md#web).

## Parties

| Partie | Responsabilité | Ne connaît pas |
|---|---|---|
| Protocole | Lit et contrôle chaque message | Les modèles |
| Conversation | Enchaîne les outils jusqu'à la réponse | L'application |
| Recherche | Classe les actions proches de la demande | Leur exécution |
| Accords et questions | Attend la personne ; le doute vaut un refus | L'interface |
| Modèles | Ouvre et télécharge les fichiers locaux, ou appelle un service en ligne | Les actions |
| Source d'actions | Donne la liste et exécute | La conversation |

## Chemin d'une demande

1. Le client envoie le texte.
2. Le modèle demande une recherche d'action.
3. La recherche réunit trois listes : les mots, le sens et les phrases d'exemple.
4. Un petit modèle peut relire les premières actions.
5. Le modèle appelle une lecture ou une modification.
6. Une modification attend l'accord.
7. Le résultat revient au modèle, qui répond.

## Trois rôles de modèle

| Rôle | Travail | Obligatoire |
|---|---|---|
| Conversation | Comprend, choisit, répond | Oui |
| Sens | Rapproche des phrases qui disent la même chose avec d'autres mots | Conseillé |
| Relecture | Classe mieux les premières actions | Non |

Un seul modèle ne suffit pas : un modèle de conversation est trop lent pour comparer une demande à plus de mille actions.

Le rôle de conversation peut employer un modèle en ligne. Les deux autres restent locaux.

## Gestionnaire de modèles

Il télécharge, contrôle, supprime et change les modèles, sans connaître la conversation.

- Un réglage choisit le modèle habituel. L'application peut le changer pendant une conversation, pour un essai ou une demande particulière.
- Il garde aussi les LoRA : de petits ajouts entraînés pour une application. Un LoRA marche seulement avec son propre modèle ; un autre est refusé.

## Connaissances de l'application (RAG)

L'application peut donner des documents. Le moteur cherche le bon passage, avec la même recherche que les actions, et le donne au modèle. Chaque passage porte le titre de son document.

Un document donne une connaissance. Un LoRA change un comportement. Le premier ne demande jamais d'entraînement.

## Protocole

Le protocole ouvert [Agent Client Protocol](https://agentclientprotocol.com) (ACP) relie déjà des applications à des agents. C'est le protocole choisi, prouvé par un [essai](trials.md).

| Besoin | Dans ACP |
|---|---|
| Ouvrir une session, envoyer une demande | Oui |
| Demander un accord | Oui, avec des réponses proposées |
| Donner des serveurs MCP à la session | Oui |
| Poser une question avec un formulaire | Oui, si le client l'annonce |
| Corriger une valeur dans la carte d'accord | Par un [formulaire](https://agentclientprotocol.com/protocol/v1/elicitation), si le client l'annonce |
| Lien par entrée et sortie standard | Oui |
| Lien à distance (HTTP, WebSocket) | [Proposition](https://agentclientprotocol.com/rfds/streamable-http-websocket-transport), non finale |

- Un accord ACP rend seulement la réponse choisie, jamais une valeur corrigée. Le formulaire comble ce manque.
- Un client sans formulaire montre un accord simple : la personne accepte ou refuse.
- Le moteur emploie la version 1 d'ACP. Seule la partie du protocole la connaît : une nouvelle version change un seul endroit.

## Règles de la boucle de conversation

1. Le début de la conversation (consignes, outils) ne change pas pendant une session. Le modèle lit alors seulement ce qui est nouveau.
2. Un appel d'outil est contrôlé par le schéma de l'action. Une erreur de forme simple est réparée ; le reste revient au modèle.
3. Un appel coupé avant sa fin n'est jamais exécuté.
4. La demande s'arrête après trop d'appels, des appels identiques répétés, des échecs répétés ou des réponses vides.
5. Une longue réponse d'outil est coupée, et le modèle le sait. Le reste se lit sur demande.
6. Quand la mémoire de la conversation est pleine, la personne apprend ce qui a été retiré.
