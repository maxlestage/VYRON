# Montrer un panneau depuis une extension

[English](../en/extension-panels.md) · **Français** · [Español](../es/extension-panels.md) · [Tous les guides](../../../README.fr.md#guides)

Pour commencer : [Écrire une extension](write-an-extension.md).

Une extension peut montrer un panneau à droite du code : une liste, un formulaire, ce qu'elle a trouvé. Elle dit ce qu'il contient, et VYRON le dessine : il suit votre thème, votre taille de texte et votre clavier, et porte toujours le nom de l'extension. Une extension ne choisit ni couleur ni icône, et n'ouvre pas de fenêtre : son panneau ne peut pas passer pour une question de VYRON.

## Un exemple

Une liste de choses à faire, gardée pour chaque projet. Son `extension.toml` dit `api = "1.4"`, demande la permission `panel`, et nomme dans `panel` la commande qui le décrit. Avec `palette = false`, une commande ne se lance que depuis le panneau :

```toml
id = "nora.todo"
name = "To do"
version = "1.0.0"
author = "Nora Petit"
api = "1.4"
main = "main.ry"
permissions = ["panel", "storage"]
panel = "show"

[[commands]]
id = "show"
title = "Show what is to be done"

[[commands]]
id = "add"
title = "Add"
palette = false

[[commands]]
id = "done"
title = "Done"
palette = false
```

Et son `main.ry`, en Rythme :

```rythme
fn run(cx)
  before = lines(unwrap_or(cx.kept_here("list") ""))
  what = trim(cx.field("what"))
  now = match cx.command
    "add" if what != "" -> push(before what)
    "done" -> filter(before fn(one) = one != cx.pressed)
    _ -> before
  end
  if now != before then cx.keep_here("list" join(now "\n"))? else ()
  rows = map(now fn(one) = {row: one detail: "Click it once done" runs: "done" with: one})
  form = [
    {field: "what" label: "What is to be done" value: "" runs: "add"}
    {button: "Add" runs: "add"}
  ]
  {panel: {title: "{len(now)} to do" items: form + rows}}
end
```

*Installer depuis un dossier*, puis lancez *Show what is to be done* depuis la palette, ou *Voir son panneau* dans sa carte.

## Ce qu'il contient

`run` donne `{panel: {title: … items: […]}}`, avec `replace` et `notify` aussi si elle veut. `items` va de haut en bas ; chacun est un texte, ou un enregistrement nommé par son premier champ :

- `"un texte"` ou `{text: … tone: …}` : `tone` vaut `"quiet"` (discret), `"good"` (bon) ou `"warning"` (attention) ;
- `{heading: …}`, un titre, et `{line: true}`, un trait ;
- `{button: "Add" runs: "add" with: "…"}` : un clic lance cette commande de l'extension, et `cx.pressed` est ce que dit `with` ;
- `{row: "Lait" detail: "2 litres" runs: … with: …}` : une ligne de liste, qu'un clic peut lancer ; ou `{row: … opens: "src/till.py" line: 12}`, qui ouvre ce fichier du projet ;
- `{field: "what" label: … value: … runs: …}` : un champ où écrire ; Entrée lance `runs` ;
- `{check: "all" label: … on: true}`, une case à cocher, et `{choice: "shop" label: … of: ["Ici" "Là"] value: …}`, un choix.

`cx.field("what")` est ce que contient un champ, `"true"` ou `"false"` pour une case, vide quand la commande n'est pas lancée depuis le panneau. Ce que la personne a écrit reste, sauf si une commande lancée depuis le panneau donne une `value` : `""` vide le champ.

## Quand il change

- **À l'écran** : quand la personne lance une commande qui donne un panneau. Une commande qui [se lance toute seule](write-an-extension.md#se-lancer-toute-seule) ne fait que redécrire le panneau déjà là.
- **Une commande à la fois** : ses boutons attendent pendant qu'elle travaille. Une commande qui échoue ne change rien au panneau, et dit pourquoi.
- **Une autre langue** : la commande nommée par `panel` est relancée ; `cx.locale` dit laquelle.
- **Un autre projet** : les panneaux se ferment. Désinstaller l'extension, ou la désactiver, ferme le sien.

## En Rust, et dans un autre langage

`panel::Panel` du SDK le décrit, `panel::field` et `panel::pressed` le lisent, avec `extension_for!("1.4", run)` :

```rust
let what = field("what").unwrap_or_default();
Panel::titled("To do")
    .field("what", "What is to be done", Some(""), Some("add"))
    .button("Add", "add", "")
    .row(Row::new(&what).runs("done", &what))
    .show()
```

Un module écrit sans le SDK importe de `vyron` `panel_show(ptr, len) -> i64`, qui reçoit le panneau en JSON, avec les mêmes noms que plus haut ; `panel_field(ptr, len) -> i64` et `panel_pressed() -> i64`, qui répondent comme `read_file` : −1 sans la permission, −2 pour rien, −3 pour un panneau trop gros. Il y a place pour 1 000 éléments et 512 Kio ; un texte de plus de 2 000 caractères est coupé.
