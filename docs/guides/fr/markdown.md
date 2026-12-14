# Écrire du Markdown

[English](../en/markdown.md) · **Français** · [Español](../es/markdown.md) · [Tous les guides](../../../README.fr.md#guides)

## Le voir tel qu'il sera

`Ctrl+Maj+V` (ou le bouton en haut à droite d'un fichier `.md`) montre le document à côté de son texte, mis à jour à la frappe. Un double clic dedans amène le curseur à ce passage ; un clic sur la case d'une tâche la coche dans le texte.

## La barre Markdown

Au-dessus d'un fichier `.md`, une barre met ou retire le **gras**, l'_italique_, le ~~barré~~ et le `code`, crée un lien, un titre, une liste, une citation, un tableau ou une table des matières. Chaque outil est aussi une commande de la palette (`Markdown : …`).

- `Entrée` continue une liste ; sur un élément vide, elle la termine.
- Dans un tableau, `Tab` passe à la cellule suivante et le tableau reste aligné ; la barre ajoute des lignes et des colonnes, aligne, déplace ou trie une colonne.
- Une image collée avec `Ctrl+V` est enregistrée dans `images/` à côté du fichier, et son lien écrit.

## Des liens qui restent justes

- Chaque lien est vérifié à l'écriture : un fichier ou un titre absent est souligné et listé dans *Problèmes*. `Ctrl+.` propose le titre ou le fichier le plus proche.
- `#` dans un lien liste les titres, du document ou du fichier nommé.
- `F12` sur un lien va à son titre ; `Maj+F12` sur un titre liste les liens qui y mènent.
- `F2` sur un titre le renomme, ainsi que chaque lien du projet qui y menait.
- Un fichier renommé ou déplacé dans l'explorateur : les liens vers lui sont réécrits.

## Les mots

La barre d'état compte les mots (et ceux de la sélection). La prose est vérifiée en français, en anglais et en espagnol ; un clic droit propose des corrections. *IA : corriger l'orthographe et la grammaire* va plus loin.
