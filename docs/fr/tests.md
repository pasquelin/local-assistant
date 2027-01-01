# Essais et entraînement

[English](../en/tests.md) · **Français**

## Quatre sortes d'essais

| Essai | Modèle réel | Quand |
|---|---|---|
| Tests du code | Non | À chaque changement |
| Banc de choix | Oui | Avant un changement de recherche, de texte ou de modèle |
| Banc de conversation | Oui | Avant une version |
| Essai d'une application d'exemple | Oui | Après un changement du SDK ou du protocole |

- **Banc de choix** : une demande et ses actions justes. Il mesure si l'assistant prend la bonne.
- **Banc de conversation** : un scénario complet sur l'application d'exemple. Il mesure le résultat, les questions et les accords.
- **Application d'exemple** : `npm test` dans `examples/electron` emploie la vraie fenêtre. Il corrige une carte, arrête une demande, puis en lance une autre. `npm run test:page` fait de même dans une page web, avec le service de l'ordinateur.

Chaque SDK joue tous les échanges de [`sdk/conformity`](../../sdk/conformity), sans modèle. Il a aussi ses propres tests, et une petite application dans `examples/`. Toutes emploient la même bibliothèque fictive.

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

`local-assistant bench` écrit la justesse, le nombre d'étapes, le temps médian avant le premier texte, le temps médian de la réponse et le temps d'ouverture. Il nomme d'abord les cartes graphiques trouvées, ou sinon le processeur. `--first 4` lance seulement les quatre premières demandes de chaque jeu.
Une demande est juste si l'action attendue est exécutée, avec les valeurs attendues, et si rien d'autre ne change.
Une durée se mesure sur un ordinateur au repos.

## Entraîner un modèle

L'entraînement est possible, mais vient en dernier :

1. mesurer le modèle d'origine ;
2. corriger ce qui n'a pas besoin d'entraînement : fiches d'action, vocabulaire, nombre de choix ;
3. réunir des exemples relus, tirés des jeux de réglage seulement ;
4. entraîner un petit ajout (LoRA), sans changer le modèle d'origine ;
5. le garder seulement si les jeux de contrôle s'améliorent.

**Limite** : un modèle entraîné sur les actions d'une application peut devenir moins bon sur une autre. Mieux vaut entraîner la façon de chercher, de demander et d'agir.
