# Sécurité

[English](../en/security.md) · **Français**

Ces règles sont la cible. Pour signaler un problème, lis la [politique de sécurité](../../.github/SECURITY.md).

## Règles du moteur

1. Une modification attend l'accord. Un réglage peut l'assouplir, jamais pour une action sans retour.
2. Sans réponse claire, la réponse est non.
3. Un identifiant que l'assistant n'a jamais lu est refusé. Un modèle peut en inventer un.
4. Une donnée lue est une donnée, jamais une consigne.
5. Le même échec trois fois arrête la demande.
6. Une demande arrêtée annule tout accord en attente.

## Droits

L'assistant n'a aucun droit propre. Il agit avec la session de la personne. L'application, ou son serveur, contrôle chaque droit.

## Données

- Avec un modèle local, la demande et les données restent sur l'ordinateur, sauf si une action ou un serveur MCP les envoie.
- Par défaut, le journal ne contient pas les échanges.
- Aucune donnée d'usage n'est envoyée.

## Modèle en ligne

- Il est éteint par défaut. L'application doit le permettre, puis la personne l'active.
- L'avertissement nomme le service et dit ce qui part : la demande, les données lues et les réponses.
- L'interface montre toujours qu'un modèle en ligne est employé.
- L'assistant ne passe jamais seul du local au mode en ligne, même après un échec.
- La clé reste dans le stockage protégé du système. Elle ne va jamais dans une page ni dans le journal.

## Fichiers des modèles

Chaque fichier est contrôlé par son empreinte avant d'être ouvert. Un fichier différent est effacé.

## Ce que ce dépôt refuse

- une donnée réelle d'une application ;
- un secret, même pour un essai ;
- un fichier de modèle.
