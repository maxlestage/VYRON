# Les extensions

[English](../en/extensions.md) · **Français** · [Español](../es/extensions.md) · [Tous les guides](../../../README.fr.md#guides)

## Installer

La pièce de puzzle (ou *Outils › Extensions*) liste les extensions installées, avec leurs permissions, un interrupteur et un bouton pour les retirer, puis le catalogue livré avec VYRON, installé en un clic. *Installer depuis un dossier…* prend un `extension.toml` et son `.wasm`, ou son `main.ry`.

Sous *En ligne*, *Chercher en ligne* lit le catalogue publié avec le site de VYRON, seulement quand vous cliquez : rien n'est envoyé que les demandes de ses fichiers. Il propose ce qui n'est pas encore là ; le catalogue est signé par VYRON, et chaque fichier est comparé au SHA-256 qu'il donne avant toute installation, et une extension faite pour une autre API dit de mettre à jour VYRON ou l'extension. Un catalogue à vous : lancez VYRON avec `VYRON_CATALOG=https://…/index.json` (sa signature est vérifiée s'il en a une).

Leurs commandes sont dans la palette ; elles agissent sur la sélection ou le mot du curseur.

## Sûres par construction

Chaque extension tourne en WebAssembly dans un bac à sable Wasmtime : ni fichiers, ni réseau, ni horloge, ni processus, seulement ce que ses permissions accordent, demandées avant l'installation. Elle est arrêtée si elle dure trop ou prend trop de mémoire. Une empreinte est gardée à l'installation : une extension modifiée ensuite sur le disque est désactivée.

## En écrire une

En Rust, comme ici, ou [en Rythme](#en-écrire-une-en-rythme), où il n'y a rien à construire. Le SDK Rust est dans `crates/vyron-extension-sdk`, sans dépendance ; les extensions de `extensions/` servent d'exemples (`scripts/build-extensions.sh` les construit). Une extension est un dossier avec son `extension.toml` :

```toml
id = "nora.upper"
name = "Upper"
version = "1.0.0"
author = "Nora Petit"
api = "1.0"
permissions = ["editor.read", "editor.write"]

[[commands]]
id = "upper"
title = "To upper case"
titles = { fr = "En majuscules", es = "A mayúsculas" }
```

Ses permissions, seulement celles dont elle a besoin : `editor.read` (la sélection, le document, son chemin), `editor.write` (remplacer la sélection), `project.read` (lire les fichiers du projet, rien en dehors), `notify` (afficher un message), `storage` ([garder des données](#garder-des-données)). Puis son code, une crate `cdylib` qui dépend de `vyron-extension-sdk` :

```rust
use vyron_extension::{Context, Reply};

fn run(cx: Context) -> Reply {
    match cx.command.as_str() {
        "upper" => Reply::replace(cx.selection().to_uppercase()),
        _ => Reply::nothing(),
    }
}

vyron_extension::extension!(run);
```

```sh
cargo build --release --target wasm32-unknown-unknown
```

Copiez le `.wasm` à côté du manifeste sous le nom `extension.wasm`, puis *Installer depuis un dossier…* dans VYRON. Ce que l'extension journalise s'affiche dans sa carte et dans le panneau *Sortie*.

Les extensions de `extensions/` sont publiées dans le catalogue en ligne par `cargo run -p vyron-extensions --example online-catalog -- site/public/catalog`, avec la clé des mises à jour dans `VYRON_UPDATE_KEY` pour signer l'index.

## En écrire une en Rythme

[Rythme](https://maxlestage.github.io/Rythme/) est un petit langage, de l'auteur de VYRON. L'extension est un dossier de deux fichiers, sans rien à construire : VYRON exécute le programme comme il est écrit. Son `extension.toml` dit `api = "1.1"` et `main = "main.ry"` :

```toml
id = "nora.words"
name = "Words"
version = "1.0.0"
author = "Nora Petit"
api = "1.1"
main = "main.ry"
permissions = ["editor.read", "editor.write", "notify"]

[[commands]]
id = "capitals"
title = "A capital to each word"
titles = { fr = "Une majuscule à chaque mot", es = "Mayúscula en cada palabra" }

[[commands]]
id = "count"
title = "Count the words"
titles = { fr = "Compter les mots", es = "Contar las palabras" }
```

Et son `main.ry` :

```rythme
fn capitals(line) = words(line) |> map(capitalize) |> join(" ")

fn run(cx) = match cx.command
  "count" -> {notify: "{len(words(cx.selection))} mots"}
  _ -> capitals(cx.selection)
end

test "a capital to each word" = assert_eq(capitals("nora petit") "Nora Petit")
```

VYRON appelle `run(cx)`. `cx` a les textes `command`, `language`, `locale`, `selection`, `text` et `path`, vides sans la permission, et `cx.file("notes.txt")`, un fichier du projet (`Ok(texte)` ou `Err(raison)`). `run` donne un texte, mis à la place de la sélection ; ou un enregistrement avec `replace`, `notify` ou les deux ; ou `()` pour rien. Dans les deux, `Ok(texte)` et `Some(texte)` valent leur texte, `None` rien, et `Err("raison")` ne change rien et affiche pourquoi.

- Une erreur est dite avec sa ligne, comme `main.ry:4:3` : à l'installation quand le programme ne peut pas être lu ou qu'un nom n'existe pas, sinon quand la commande s'exécute. Ce qu'il affiche, et le code autour d'une erreur, sont dans sa carte et dans le panneau *Sortie*.
- Avec Rythme installé, `rythme check main.ry` trouve les erreurs avant VYRON, et `rythme test main.ry` lance ses tests ; `cx` y est un enregistrement que vous écrivez, avec `file: fn(path) = Ok("texte")` quand `run` lit un fichier.
- Une fonction peut s'appeler elle-même sur 600 niveaux au plus, alors que `rythme test` en permet davantage : pour un niveau par ligne d'un long texte, prenez `map`, `fold` ou une boucle.
- Elle a les limites et les permissions de toutes les autres : pas de réseau, pas d'horloge (`time()` vaut 0, `sleep` est refusé), pas de fichier autrement que par `cx.file`, un seul fichier de code. La première commande d'une session attend environ deux secondes, le temps que VYRON prépare le langage, et VYRON prend ensuite environ 50 Mo de plus ; une session qui n'en lance aucune ne paie rien.

`extensions/lists` est écrite ainsi.

## Garder des données

Une commande oublie tout quand elle a répondu. Avec la permission `storage` et `api = "1.2"`, une extension garde des textes, chacun sous un nom, d'une commande et d'un jour à l'autre : pour tous vos projets, ou pour celui qui est ouvert.

- **En Rythme** : `cx.keep("nom" texte)` garde (`Ok(())`, ou `Err(raison)`), et `()` à la place du texte oublie ; `cx.kept("nom")` donne `Some(texte)` ou `None` ; `cx.names()` donne les noms. Pour le projet ouvert : `cx.keep_here`, `cx.kept_here` et `cx.names_here`.
- **En Rust** : `keep`, `kept`, `forget` et `kept_names`, avec `Place::Everywhere` ou `Place::Project`, et la version dite à la fin : `vyron_extension::extension_for!("1.2", run);`.
- **À part** : aucune autre extension ne lit ces textes, et un projet ne voit pas ceux d'un autre. Une commande qui échoue n'en change aucun. Il y a de la place pour 1 Mio et 1 000 textes en tout, autant par projet ; un nom a 200 octets au plus. Ils ne sont pas chiffrés : n'y mettez pas de clé.
- **À vous** : sa carte dit combien elle garde et permet de l'effacer. Une mise à jour le retrouve ; la désinstaller l'efface, après une question.

## L'interface, API 1.2

Ce que le SDK écrit pour vous, pour qui écrit un module dans un autre langage :

- le module exporte `memory`, `vyron_alloc(len) -> ptr` (la place de ce que VYRON envoie), `vyron_run(ptr, len) -> i64` et `vyron_api() -> i32`, la version pour laquelle il a été fait (majeure dans les 16 bits hauts, mineure dans les 16 bits bas) ;
- `vyron_run` reçoit la commande en JSON (`command`, `language`, `locale`, et avec `editor.read` : `selection`, `text`, `path`) et répond en JSON (`replace_selection`, `notify`) : son adresse dans les 32 bits hauts, sa longueur dans les 32 bits bas, 0 pour rien ;
- il ne peut importer de `vyron` que `log(ptr, len)` et `read_file(ptr, len) -> i64`, qui répond comme `vyron_run`, ou −1 sans la permission, −2 pour un fichier absent, −3 pour un fichier trop gros ; et depuis la 1.2 `kept_get(place, ptr, len) -> i64`, `kept_set(place, ptr, len, texte, len) -> i64`, `kept_forget(place, ptr, len) -> i64` et `kept_names(place) -> i64` (un nom par ligne), `place` valant 0 partout et 1 pour le projet : −1 sans la permission, −2 pour rien, −4 sans projet, −5 sans place, −6 pour un mauvais nom ;
- chaque commande, en Rythme aussi, a une instance neuve et au plus environ un dixième de seconde de travail, 3 s en tout, 64 Mio de mémoire, 8 Mio répondus ou lus, 200 lignes de journal.

## Compatibilité

L'API 1.1 a ajouté les extensions en Rythme, la 1.2 ce qu'une extension garde. Le SDK écrit pour 1.0 avec `extension!`. Le manifeste (`api = "1.0"`, 1.0 s'il est absent) et le module (`vyron_api`) disent la même version ; VYRON la vérifie à l'installation et à chaque démarrage, et la carte l'affiche, comme dans *1.0.0 · API 1.0*. Une extension fonctionne quand sa version majeure est celle de VYRON et que sa version mineure n'est pas plus récente :

- une version mineure ne fait qu'ajouter : un champ facultatif, un nouvel import. Une extension faite pour 1.0 fonctionne sur tout VYRON d'API 1.x ;
- une version majeure peut tout changer ou retirer : une extension faite pour une autre version majeure est refusée, et le message dit quoi mettre à jour, VYRON ou l'extension, à reconstruire avec le SDK de cette version.

`vyron = ">=0.1"`, facultatif, limite en plus les versions de VYRON avec lesquelles elle fonctionne.
