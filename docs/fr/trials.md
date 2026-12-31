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

Code : `trials/models`.

## 2. Corriger une valeur dans la carte d'accord

**Résultat : réussi.** Electron lance le programme Rust et lui parle avec ACP.

1. Le moteur propose 10 jours.
2. La fenêtre montre un formulaire. La personne écrit 14.
3. Le moteur reçoit `{"book":"Dune","days":14}`.
4. Si la personne refuse, le moteur reçoit un refus.

Non essayé : un client sans formulaire, et une demande arrêtée pendant que la carte est ouverte.

Code : `trials/approval`.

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

Code : `trials/models/src/bin/lora.rs`, et l'entraînement dans [local-assistant-training](https://github.com/pasquelin/local-assistant-training).
