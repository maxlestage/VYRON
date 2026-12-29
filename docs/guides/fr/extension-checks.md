# Une extension comme étape d'un enchaînement

[English](../en/extension-checks.md) · **Français** · [Español](../es/extension-checks.md) · [Tous les guides](../../../README.fr.md#guides)

Pour commencer : [Écrire une extension](write-an-extension.md), et [Les enchaînements](run-and-debug.md).

Une vérification que vous avez écrite en extension peut devenir une étape de `vyron.workflow.toml`. Elle regarde les fichiers que l'étape nomme et dit ce qui ne va pas ; l'étape échoue alors, montre chaque endroit, et la suite attend.

## Un exemple

Elle trouve les `TODO` qui ne disent pas à qui ils sont. Son `extension.toml` :

```toml
id = "nora.todos"
name = "Todos"
version = "1.0.0"
author = "Nora Petit"
api = "1.5"
main = "main.ry"
permissions = ["editor.read"]

[[commands]]
id = "check"
title = "Find the TODOs that name nobody"
```

Et son `main.ry` :

```rythme
fn is_lonely(line) = contains(line "TODO") and not contains(line "TODO(")

fn run(cx)
  numbered = enumerate(lines(cx.text))
  lonely = filter(numbered fn(one) = is_lonely(one[1]))
  {problems: map(lonely fn(one) = {line: one[0] + 1 text: "This TODO names nobody"})}
end
```

*Installer depuis un dossier*, puis ajoutez l'étape : à la main comme ici, ou depuis la fenêtre des enchaînements avec *Changer*, puis *Une commande d'extension*.

```toml
format = 1

[[workflow]]
id = "ready"
name = "Prêt à envoyer"

[[workflow.step]]
id = "todos"
name = "Chaque TODO a un nom"
extension = "nora.todos/check"
files = ["src", "!src/old"]

[[workflow.step]]
id = "tests"
run = "python -m unittest"
```

`extension` dit l'extension, `/`, puis la commande.

## Ce qu'elle reçoit

- **Avec `files`** : la commande est lancée une fois par fichier, l'un après l'autre. Elle le reçoit comme s'il était ouvert et tout entier sélectionné (`cx.text`, `cx.selection`, `cx.path`, `cx.language`), ce qui demande `editor.read`. 5 000 fichiers au plus.
- **Sans `files`** : elle est lancée une seule fois, sans document. Avec `project.read`, elle lit elle-même ce qu'il lui faut par `cx.file`.
- **Laissés de côté**, et dits dans ce que l'étape a écrit : les fichiers privés (`.env`, clés), ce qui n'est pas du texte, et les fichiers de plus de 4 Mio. Si aucun ne peut lui être donné, l'étape échoue : elle ne réussit jamais sans avoir regardé.

## Ce qu'elle répond

`problems` est une liste de `{line: … text: …}`, avec `file: "src/till.py"` pour un autre fichier que celui reçu. Rien à dire : l'étape réussit. Il y a place pour 200 par commande.

- `Err("raison")` est aussi un problème, celui du fichier reçu.
- Un `replace` différent du texte devient « changerait ce fichier » : une commande qui met en forme sert ainsi de vérification. **Rien n'est jamais écrit** dans le projet.
- `notify` et ce qu'elle affiche sont dans la sortie de l'étape. Un panneau est ignoré.

Lancée depuis la palette, ou toute seule avec `on = ["save"]`, la même commande souligne ces endroits dans le texte et les ajoute à l'onglet *Problèmes*, à son nom. Relancée, elle remplace ce qu'elle avait dit du document ; le fermer l'efface.

## L'endroit exact, et la gravité

Avec `api = "1.9"`, un problème peut aussi dire ses caractères et s'il est grave :

```rythme
{line: 12 from: 5 to: 9 kind: "error" text: "This TODO names nobody"}
```

- `from` est le premier caractère, compté à partir de 1, `to` celui qui suit le dernier. Sans eux, toute la ligne est soulignée.
- `kind` vaut `"error"`, `"warning"` (sans rien dire) ou `"info"`. Une étape échoue pour les deux premiers ; une information est seulement écrite dans sa sortie.

## Tous les fichiers du projet

`cx.files()` donne les chemins des fichiers du projet, dans un `Result`, tels que `cx.file` les prend. Il demande `project.read` et `api = "1.9"`. 20 000 au plus, sans ceux que vos réglages excluent ni ceux qui gardent des secrets.

## Comme les autres étapes

- Elle se dessine, attend, s'arrête et se reprend. Le bouton *Arrêter* la coupe entre deux fichiers.
- Avec `files`, elle n'est pas refaite quand ni ces fichiers, ni l'extension n'ont changé. Une extension qui lit le projet (`project.read`) ou garde des données (`storage`) est toujours relancée : ce qu'elle répond peut dépendre d'autre chose.
- **Aucun droit de plus** : ceux que vous avez accordés en l'installant, un dixième de seconde de travail et 3 s par fichier. Le fichier du projet n'installe rien : si l'extension manque ou est désactivée, l'étape le dit et s'arrête. Installez-la, puis *Reprendre*.
- `keys`, `makes`, `keep`, `writes`, `limit` et `tries` ne vont qu'avec une commande.

## En Rust, et dans un autre langage

`problem(ligne, texte)` et `problem_in(chemin, ligne, texte)` du SDK, avec `extension_for!("1.5", run)` :

```rust
for (at, line) in cx.text.unwrap_or_default().lines().enumerate() {
    if line.contains("TODO") && !line.contains("TODO(") {
        problem(at as u32 + 1, "This TODO names nobody");
    }
}
```

Un module écrit sans le SDK importe de `vyron` `problem(ptr, len, line, ptr, len)` : le chemin, vide pour le fichier reçu, la ligne à partir de 1, et le texte, de 1 000 octets au plus.

Pour l'endroit exact, avec `extension_for!("1.9", run)` : `problem_at(&Found { line, from, to, kind: Kind::Error, what, path: "" })`, et `files()`. En Go, `vyron.ProblemAt(vyron.Found{…})` et `vyron.Files()`. Sans SDK, `problem_at(ptr, len, line, from, to, kind, ptr, len)`, où `kind` vaut 1 pour une erreur, 2 pour un avertissement, 3 pour une information, et `list_files() -> i64`, un chemin par ligne.
