# Vous repérer

[English](../en/find.md) · **Français** · [Español](../es/find.md) · [Tous les guides](../../../README.fr.md#guides)

## Fichiers et lignes

- `Ctrl+P` : un fichier par quelques lettres de son nom.
- `Ctrl+G` : une ligne (`120`, ou `120:8` pour la colonne).
- `Ctrl+Maj+Alt+O` : un dossier ou un fichier récent.
- Un clic sur le chemin au-dessus de l'éditeur liste le dossier ; un clic sur un fichier l'ouvre.

## Les symboles

- `Ctrl+R` : une fonction ou un type du fichier.
- `Ctrl+T` : un symbole de tout le projet (avec un serveur de langage).
- *Affichage › Afficher le plan* : les symboles du fichier en arbre, celui du curseur éclairé.

## Chercher

- `Ctrl+F` cherche dans le fichier, `Ctrl+Alt+F` remplace. Options : casse, mot entier, expression régulière (`fn (\w+)` → `pub fn $1`). *Tout remplacer* s'annule en une fois.
- `Ctrl+Maj+F` cherche dans tout le projet ; `…` montre les fichiers à inclure ou à exclure (`src/**/*.rs`).
- `Ctrl+Maj+H` remplace dans le projet ; chaque changement se montre avant d'être fait.
- `↑` dans un champ de recherche ramène les dernières recherches.

## Sauter et revenir

| Touche | Où |
| --- | --- |
| `F12`, `Ctrl+clic` | la définition |
| `Alt+F12` | la définition, dans une carte sous la ligne |
| `Maj+F12` | toutes les utilisations |
| `Alt+←`, `Alt+→` | reculer et avancer |
| `Ctrl+Maj+Retour arrière` | le dernier endroit modifié |
| `F8` | le problème suivant |
| `Ctrl+F2`, `Maj+F2` | poser un marque-page, aller au suivant |

Les définitions, utilisations et symboles viennent des [serveurs de langage](languages.md).
