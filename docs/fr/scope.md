# Cadrage

[English](../en/scope.md) · **Français**

## But

Donner à toute application un assistant local, sans réécrire le moteur à chaque fois.

## Ce que l'assistant doit faire

- trouver une action parmi plus de mille ;
- lire une information et répondre ;
- modifier une donnée, après accord ;
- poser une question, avec ou sans réponses proposées ;
- comprendre l'anglais et le français, puis d'autres langues ;
- fonctionner sans réseau, une fois les modèles présents ;
- changer de modèle par un seul réglage.

## Hors du projet

- **Écrire du code** : l'assistant n'est pas un développeur.
- **Piloter l'écran** par la souris : il emploie des actions déclarées.
- **Une interface commune** : chaque application garde ses composants.
- **Les données d'une application** : catalogue, vocabulaire et jeux d'essai restent chez elle.

## Comment on saura que c'est réussi

1. Deux applications différentes emploient le même moteur, sans copie de code.
2. Une nouvelle application s'ajoute sans changer le moteur.
3. Le terminal donne les mêmes réponses que l'application.
4. Une seule commande mesure un changement de modèle.
