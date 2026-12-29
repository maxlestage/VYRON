# Une extension qui apporte des thèmes

[English](../en/extension-themes.md) · **Français** · [Español](../es/extension-themes.md) · [Tous les guides](../../../README.fr.md#guides)

Une extension peut apporter des thèmes de couleurs. Celle qui n'apporte que cela n'a pas de programme : un seul fichier suffit, et rien ne tourne.

## Un exemple

Un dossier, avec ce seul `extension.toml` :

```toml
id = "nora.nine-themes"
name = "Two evenings"
version = "1.0.0"
author = "Nora Petit"
api = "1.9"

[[themes]]
name = "Evening"
kind = "dark"
extends = "VYRON Dark"

[themes.colors]
background = "#101418"
accent = "#ffb454"

[themes.syntax]
keyword = "#ffb454"

[[themes]]
name = "Late evening"
extends = "Evening"
colors = { background = "#000000" }
```

*Installer depuis un dossier*, dans la vue Extensions, puis *Réglages*, *Thème* : les deux sont dans la liste, avec les autres.

## Ce qu'un thème écrit

- `name` : son nom dans la liste, de 1 à 60 caractères.
- `extends` : le thème dont il prend tout ce qu'il ne dit pas. Il peut être de VYRON, ou un autre de l'extension, écrit avant lui.
- `kind` : `"dark"` ou `"light"` ; sans lui, c'est celui du thème étendu.
- `colors` et `syntax` : les couleurs de l'interface et du code, écrites `#rrggbb`. Ce sont les mêmes noms que dans [les thèmes de VYRON](../../../themes/vyron-dark.toml).

Un nom de couleur inconnu ou une couleur mal écrite empêche l'installation, et dit laquelle. 20 thèmes au plus par extension.

## Avec des commandes aussi

Les `[[themes]]` s'écrivent dans n'importe quelle extension, à côté de ses commandes, avec `api = "1.9"`. Ils ne demandent aucune permission.

## Ce que voit la personne

- Avant l'installation, VYRON montre les noms des thèmes. Il ne change pas celui qui est choisi.
- Aucun thème n'en remplace un autre : si le nom est déjà pris, celui de l'extension s'ajoute, comme « Evening (Two evenings) ».
- L'extension désactivée ou enlevée, ses thèmes partent. Si l'un d'eux était choisi, VYRON prend le sien ; le choix reste dans les réglages, et revient avec l'extension.
- Elle se [signe](sign-an-extension.md), se publie et se met à jour comme les autres.
