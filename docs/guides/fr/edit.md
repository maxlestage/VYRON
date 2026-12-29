# Éditer le code

[English](../en/edit.md) · **Français** · [Español](../es/edit.md) · [Tous les guides](../../../README.fr.md#guides)

## Plusieurs curseurs

- `Ctrl+D` sélectionne le mot, puis ajoute un curseur à sa prochaine occurrence ; `Ctrl+Maj+L` les prend toutes.
- `Alt+clic` ajoute un curseur ; `Ctrl+Alt+↑` et `Ctrl+Alt+↓` en ajoutent un au-dessus ou au-dessous.
- `Alt+Maj+glisser` sélectionne une colonne ; `Maj+Alt+I` met un curseur au bout de chaque ligne sélectionnée.
- `Échap` revient à un seul curseur ; `Ctrl+U` annule le dernier déplacement de curseur.

Ce que vous tapez se fait à chaque curseur, et une seule annulation le reprend. Le menu *Sélection* rassemble tout cela.

## Les lignes

| Touche | Effet |
| --- | --- |
| `Ctrl+/` | commenter ou décommenter, dans le langage du fichier |
| `Alt+↑`, `Alt+↓` | déplacer la ligne |
| `Alt+Maj+↑`, `Alt+Maj+↓` | copier la ligne au-dessus ou au-dessous |
| `Ctrl+Maj+D`, `Ctrl+Maj+K` | dupliquer, supprimer la ligne |
| `Ctrl+Entrée`, `Ctrl+Maj+Entrée` | ouvrir une ligne au-dessous, au-dessus |
| `Alt+Maj+→` | étendre la sélection : mot, chaîne, parenthèses, bloc |

## Transformer le texte

Le menu *Édition › Transformer* (et la palette) agit sur la sélection, ou sur tout le fichier ou le mot du curseur : trier les lignes, retirer les doublons, joindre ou séparer des lignes, changer la casse (`snake_case`, `camelCase`…), aligner sur `=`, trier ou aligner des colonnes CSV, encoder ou décoder, échapper une chaîne, calculer `12*3+4`, insérer un UUID ou une date, basculer `true` et `false`.

## Écrire moins

- **Extraits** : un préfixe puis `Tab` (`fn`, `test`, `for`…). Les vôtres vont dans `snippets/` à côté des réglages, ou dans `.vyron/snippets/` pour l'équipe.
- **Emmet** en HTML et CSS : `ul>li.item$*3` puis `Tab`.
- Les **balises** se ferment seules en HTML, XML et JSX.
- `Ctrl+Maj+Alt+R` enregistre une macro, `Ctrl+Maj+Alt+P` la rejoue. *Édition › Garder la macro comme commande* en fait [une de vos commandes](settings.md).
- `Ctrl+Maj+Alt+V` colle depuis l'historique des 30 dernières copies.

## Lire le code

- `Alt+Z` replie les lignes trop longues.
- `Ctrl+Maj+[` et `Ctrl+Maj+]` replient et déplient un bloc ; *Édition › Repliage* replie par niveau.
- `Ctrl+\` divise l'éditeur ; `Ctrl+Alt+Z` ne laisse que le code (mode concentration).
- La bande au bord droit montre les modifications, les résultats de recherche et les erreurs de tout le fichier.

## Les fichiers qui ne sont pas du texte

Les images s'ouvrent dans une visionneuse, les fichiers binaires en hexadécimal, les notebooks (`.ipynb`) en cellules. Un fichier dans un autre encodage que l'UTF-8 est lu et enregistré dans le sien ; un clic sur l'encodage ou sur `LF`/`CRLF` dans la barre d'état le change.
