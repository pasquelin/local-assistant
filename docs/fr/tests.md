# Essais et entraînement

[English](../en/tests.md) · **Français**

## Trois sortes d'essais

| Essai | Modèle réel | Quand |
|---|---|---|
| Tests du code | Non | À chaque changement |
| Banc de choix | Oui | Avant un changement de recherche, de texte ou de modèle |
| Banc de conversation | Oui | Avant une version |

- **Banc de choix** : une demande et ses actions justes. Il mesure si l'assistant prend la bonne.
- **Banc de conversation** : un scénario complet sur l'application d'exemple. Il mesure le résultat, les questions et les accords.

Les tests du code emploient un **faux modèle** : il donne des réponses écrites à l'avance, erreurs comprises. Des échanges enregistrés, sans aucun secret, remplacent les services en ligne.

Ces cas ont toujours un test : un appel coupé avant sa fin, un appel répété, une réponse vide, une demande arrêtée pendant un accord, et un début de conversation qui ne change pas.

## Jeux d'essai

| Emploi | But |
|---|---|
| Réglage | Améliorer le moteur |
| Contrôle | Mesurer seulement. Ne jamais régler le moteur dessus |

Sans cette séparation, une bonne note prouve seulement que le moteur connaît les réponses.
Chaque langue a ses propres jeux. Les jeux d'une application restent dans son dépôt.

## Ce que chaque mesure écrit

Justesse, présence de la bonne action dans la liste, durée médiane, durée à 95 %, mémoire, modèles et réglages.
Une durée se mesure sur un ordinateur au repos.

## Entraîner un modèle

L'entraînement est possible, mais vient en dernier :

1. mesurer le modèle d'origine ;
2. corriger ce qui n'a pas besoin d'entraînement : fiches d'action, vocabulaire, nombre de choix ;
3. réunir des exemples relus, tirés des jeux de réglage seulement ;
4. entraîner un petit ajout (LoRA), sans changer le modèle d'origine ;
5. le garder seulement si les jeux de contrôle s'améliorent.

**Limite** : un modèle entraîné sur les actions d'une application peut devenir moins bon sur une autre. Mieux vaut entraîner la façon de chercher, de demander et d'agir.
