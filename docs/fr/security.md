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
7. La carte d'accord montre chaque valeur en entier. Une valeur coupée le dit et peut s'ouvrir.
8. Rien n'est lu ni préparé pour une modification avant l'accord.

## Droits

L'assistant n'a aucun droit propre. Il agit avec la session de la personne. L'application, ou son serveur, contrôle chaque droit. Un accord n'est pas un mur : il ne limite pas ce que l'action peut faire.

## Données

- Avec un modèle local, la demande et les données restent sur l'ordinateur, sauf si une action ou un serveur MCP les envoie.
- Par défaut, le journal ne contient pas les échanges.
- Aucune donnée d'usage n'est envoyée.

## Modèle en ligne

- Il est éteint par défaut. L'application doit le permettre, puis la personne l'accepte après un avertissement.
- L'avertissement nomme le service et dit ce qui part : la demande, les données lues et les réponses. Les actions trouvées pour la demande partent aussi ; le catalogue entier ne part jamais.
- L'accord vaut pour une application et une adresse. Une autre adresse demande un nouvel accord. Le fichier `online.json`, près des réglages, garde les accords.
- Pour le retirer : `local-assistant online refuse APPLICATION`. Cela agit tout de suite, même pendant une conversation. Une clé qui ne sert plus est effacée.
- L'adresse commence par `https`, sauf sur cet ordinateur. Un service qui renvoie vers une autre adresse est refusé : elle recevrait la clé. Pour un service de cet ordinateur, aucun proxy n'est employé.
- L'interface montre toujours qu'un modèle en ligne est employé.
- L'assistant ne passe jamais seul du local au mode en ligne, même après un échec.
- La clé reste dans le stockage protégé du système. Elle ne va jamais dans une page ni dans le journal.

## Conversations gardées

- Rien n'est gardé par défaut. Le réglage `conversation.keep` le permet.
- Un fichier contient tout l'échange, avec les données lues dans l'application. Il n'est pas chiffré : la session de l'ordinateur le protège. Seul l'utilisateur de cette session peut le lire.
- Une application reçoit seulement ses propres conversations. Elle donne elle-même son nom : cela sépare les listes, cela n'arrête pas un autre programme de la même personne.
- `local-assistant conversations delete ID` efface un fichier tout de suite.
- Une conversation commencée avec un modèle local peut continuer avec un modèle en ligne, après l'accord. L'ancien échange quitte alors aussi l'ordinateur.

## Journal

- Le journal est éteint par défaut. Il ne quitte jamais l'ordinateur.
- Il contient les noms des actions et des serveurs MCP, les heures et les résultats. Il ne contient ni demande, ni valeur, ni réponse, ni texte d'erreur, ni clé.
- `log.exchanges` ajoute les demandes, les valeurs, les réponses et les textes d'erreur. Des données personnelles restent alors dans le fichier. Le programme montre un avertissement à chaque départ.
- `log.training` garde dans `training.jsonl` chaque texte que le modèle local lit et écrit : demandes, données de l'application, documents et réponses. Ce fichier grandit sans limite. Le programme affiche un avertissement à chaque démarrage. Pour l'effacer, supprime-le.
- Seul l'utilisateur de la session peut lire le fichier. Pour l'effacer, supprime `log.jsonl` et `log.old.jsonl`.

## Un autre assistant

Avec `mcp.serve`, l'application ouverte écoute seulement sur `127.0.0.1`. Chaque côté doit prouver qu'il connaît un jeton, nouveau à chaque démarrage. Seule la session de la personne peut lire le fichier qui le contient. Ce fichier disparaît à la fermeture de l'application ; après un arrêt brutal, il reste mais n'ouvre rien.

Un programme lancé dans la session de la personne peut lire ce fichier, comme ses autres fichiers. Il peut alors lire des données sans carte, si `approval.read` vaut `allow`. Il ne peut rien modifier sans la carte de l'application.

## Service local

Avec `local-assistant page ADRESSE`, une page web parle à un service de l'ordinateur :

- il écoute seulement l'ordinateur lui-même, jamais le réseau ;
- il exige un jeton, nouveau à chaque démarrage, dans chaque connexion ;
- il accepte seulement la page que la personne nomme, et contrôle le nom d'hôte demandé ;
- cette page doit employer `https`, ou être sur cet ordinateur ;
- il est éteint par défaut, et s'arrête avec sa fenêtre.

Une page n'est pas un programme installé. Elle a moins de droits :

- elle ne donne aucun réglage ni serveur MCP, car elle pourrait lancer des programmes ou joindre le réseau local ;
- ses conversations et ses accords sont liés à son adresse, quel que soit le nom qu'elle donne ;
- elle ne peut pas accepter un modèle en ligne : la personne le fait dans la fenêtre du service, à son démarrage ;
- elle n'efface aucun modèle, et télécharge seulement ceux qui sont choisis : les autres applications emploient les mêmes fichiers ;
- un autre assistant ne reçoit pas ses actions, même avec `mcp.serve`.

Le lien contient le jeton après `#` : le navigateur n'envoie pas cette partie au site. Mais les scripts de la page peuvent la lire. Sers seulement une page de confiance.

## Fichiers des modèles

Chaque fichier est contrôlé par son empreinte avant d'être ouvert. Un fichier différent est effacé.

## Ce que ce dépôt refuse

- une donnée réelle d'une application ;
- un secret, même pour un essai ;
- un fichier de modèle.
