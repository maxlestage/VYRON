# Écrire une extension

[English](../en/write-an-extension.md) · **Français** · [Español](../es/write-an-extension.md) · [Tous les guides](../../../README.fr.md#guides)

Pour commencer : [Votre première extension](first-extension.md). Pour les installer et les régler : [Les extensions](extensions.md).

## En Rust

En Rust, comme ici, ou [en Rythme](#en-rythme), où il n'y a rien à construire. Le SDK Rust est dans `crates/vyron-extension-sdk`, sans dépendance ; les extensions de `extensions/` servent d'exemples (`scripts/build-extensions.sh` les construit). Une extension est un dossier avec son `extension.toml` :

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

Ses permissions, seulement celles dont elle a besoin : `editor.read` (la sélection, le document, son chemin), `editor.write` (remplacer la sélection), `project.read` (lire les fichiers du projet, rien en dehors, ni les secrets : `.env`, `.git`), `notify` (afficher un message), `storage` ([garder des données](#garder-des-données)), `on.open` et `on.save` ([se lancer toute seule](#se-lancer-toute-seule)), `panel` ([montrer un panneau](extension-panels.md)), `service` ([une adresse](extension-services.md)). Puis son code, une crate `cdylib` qui dépend de `vyron-extension-sdk` :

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

Construisez-la avec `cargo build --release --target wasm32-unknown-unknown`, copiez le `.wasm` à côté du manifeste sous le nom `extension.wasm`, puis *Installer depuis un dossier…* dans VYRON. Ce que l'extension journalise s'affiche dans sa carte et dans le panneau *Sortie*.

Les extensions de `extensions/` sont publiées dans le catalogue en ligne par `cargo run -p vyron-extensions --example online-catalog -- site/public/catalog`, avec la clé des mises à jour dans `VYRON_UPDATE_KEY` pour signer l'index.

## En Rythme

[Rythme](https://maxlestage.github.io/Rythme/) est un petit langage, de l'auteur de VYRON. L'extension est un dossier de deux fichiers, sans rien à construire : VYRON exécute le programme comme il est écrit. `extensions/lists` est écrite ainsi. Son `extension.toml` dit `api = "1.1"` et `main = "main.ry"` :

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

VYRON appelle `run(cx)`. `cx` a les textes `command`, `language`, `locale`, `selection`, `text` et `path`, vides sans la permission, et `cx.file("notes.txt")`, un fichier du projet (`Ok(texte)` ou `Err(raison)`). `run` donne un texte, mis à la place de la sélection ; ou un enregistrement avec `replace`, `notify`, [`panel`](extension-panels.md), [`problems`](extension-checks.md) ou plusieurs ; ou `()` pour rien. Dans les deux, `Ok(texte)` et `Some(texte)` valent leur texte, `None` rien, et `Err("raison")` ne change rien et affiche pourquoi.

- Une erreur est dite avec sa ligne, comme `main.ry:4:3` : à l'installation quand le programme ne peut pas être lu ou qu'un nom n'existe pas, sinon quand la commande s'exécute. Ce qu'il affiche, et le code autour d'une erreur, sont dans sa carte et dans le panneau *Sortie*.
- Avec Rythme installé, `rythme check main.ry` trouve les erreurs avant VYRON, et `rythme test main.ry` lance ses tests ; `cx` y est un enregistrement que vous écrivez, avec `file: fn(path) = Ok("texte")` quand `run` lit un fichier.
- Une fonction peut s'appeler elle-même sur 600 niveaux au plus, alors que `rythme test` en permet davantage : pour un niveau par ligne d'un long texte, prenez `map`, `fold` ou une boucle.
- Elle a les limites et les permissions de toutes les autres : pas de réseau, pas d'horloge (`time()` vaut 0, `sleep` est refusé), pas de fichier autrement que par `cx.file`, un seul fichier de code. La première commande d'une session attend environ deux secondes, le temps que VYRON prépare le langage, et VYRON prend ensuite environ 50 Mo de plus ; une session qui n'en lance aucune ne paie rien.

## Garder des données

Une commande oublie tout quand elle a répondu. Avec la permission `storage` et `api = "1.2"`, une extension garde des textes, chacun sous un nom, d'une commande et d'un jour à l'autre : pour tous vos projets, ou pour celui qui est ouvert.

- **En Rythme** : `cx.keep("nom" texte)` garde (`Ok(())`, ou `Err(raison)`), et `()` à la place du texte oublie ; `cx.kept("nom")` donne `Some(texte)` ou `None` ; `cx.names()` donne les noms. Pour le projet ouvert : `cx.keep_here`, `cx.kept_here` et `cx.names_here`.
- **En Rust** : `keep`, `kept`, `forget` et `kept_names`, avec `Place::Everywhere` ou `Place::Project`, et la version dite à la fin : `vyron_extension::extension_for!("1.2", run);`.
- **À part** : aucune autre extension ne lit ces textes, et un projet ne voit pas ceux d'un autre. Une commande qui échoue n'en change aucun. Il y a de la place pour 1 Mio et 1 000 textes en tout, autant par projet ; un nom a 200 octets au plus. Ils ne sont pas chiffrés : n'y mettez pas de clé.
- **À vous** : sa carte dit combien elle garde et permet de l'effacer. Une mise à jour le retrouve ; la désinstaller l'efface, après une question.

## Se lancer toute seule

Une commande peut se lancer quand la personne ouvre un fichier ou l'enregistre, en plus de la palette. Elle le dit avec `on`, une permission l'accorde, et le manifeste dit `api = "1.3"` ; le programme, lui, ne change pas :

```toml
[[commands]]
id = "tidy"
title = "Tidy the end of the lines"
on = ["save"]
languages = ["python", "markdown"]
```

- **Quand** : `on` dit `"open"` (permission `on.open`), `"save"` (`on.save`) ou les deux. `languages`, facultatif, limite aux fichiers de ces langages, écrits comme dans `cx.language`.
- **Sur quoi** : la sélection donnée est tout le document, et ce qui est répondu le remplace ; seul ce qui change est touché, et le curseur reste à sa place. À l'enregistrement, le résultat est enregistré aussitôt, sans relancer aucune extension.
- **Jamais** pour l'enregistrement automatique, un agent ou les onglets de la dernière fois, ni sur un fichier privé (`.env`, clés), ni dans un dossier non approuvé. Une réponse qui arrive après une frappe est laissée de côté.
- **Mise de côté** : au premier dépassement de temps ou de mémoire, ou après trois échecs de suite, elle ne se lance plus toute seule dans cette fenêtre. Le bas de la fenêtre le dit, et sa carte permet de la reprendre.

## L'interface, API 1.9

Ce que le SDK écrit pour vous, pour qui écrit un module dans un autre langage ([le panneau](extension-panels.md#en-rust-et-dans-un-autre-langage), depuis la 1.4, [les vérifications](extension-checks.md#en-rust-et-dans-un-autre-langage), depuis la 1.5, et [le service](extension-services.md#en-rust-et-dans-un-autre-langage), depuis la 1.6, ont leur page) :

- le module exporte `memory`, `vyron_alloc(len) -> ptr` (la place de ce que VYRON envoie), `vyron_run(ptr, len) -> i64` et `vyron_api() -> i32`, la version pour laquelle il a été fait (majeure dans les 16 bits hauts, mineure dans les 16 bits bas) ;
- `vyron_run` reçoit la commande en JSON (`command`, `language`, `locale`, et avec `editor.read` : `selection`, `text`, `path`) et répond en JSON (`replace_selection`, `notify`) : son adresse dans les 32 bits hauts, sa longueur dans les 32 bits bas, 0 pour rien ;
- il ne peut importer de `vyron` que `log(ptr, len)` et `read_file(ptr, len) -> i64`, qui répond comme `vyron_run`, ou −1 sans la permission, −2 pour un fichier absent, −3 pour un fichier trop gros ; et depuis la 1.2 `kept_get(place, ptr, len) -> i64`, `kept_set(place, ptr, len, texte, len) -> i64`, `kept_forget(place, ptr, len) -> i64` et `kept_names(place) -> i64` (un nom par ligne), `place` valant 0 partout et 1 pour le projet : −1 sans la permission, −2 pour rien, −4 sans projet, −5 sans place, −6 pour un mauvais nom ;
- chaque commande, en Rythme aussi, a une instance neuve et au plus environ un dixième de seconde de travail, 3 s en tout, 64 Mio de mémoire, 8 Mio répondus ou lus, 200 lignes de journal.

## Compatibilité

L'API 1.1 a ajouté Rythme, la 1.2 ce qu'on garde, la 1.3 celles qui se lancent seules, la 1.4 les panneaux, la 1.5 [les problèmes trouvés](extension-checks.md), la 1.6 [le service](extension-services.md), la 1.7 [ce qu'elle demande](extensions.md#en-écrire-une), la 1.8 [Go](extension-in-go.md), la 1.9 les endroits exacts et [les thèmes](extension-themes.md). Le SDK écrit pour 1.0 avec `extension!`. Le manifeste (`api`, 1.0 s'il est absent) et le module (`vyron_api`) disent la même version, vérifiée à chaque démarrage. Il faut la version majeure de VYRON, et une mineure pas plus récente :

- une version mineure ne fait qu'ajouter : un champ facultatif, un nouvel import. Une extension faite pour 1.0 fonctionne sur tout VYRON d'API 1.x : une de chaque version est gardée dans les tests de VYRON, et marche encore ;
- une version majeure peut tout changer ou retirer : une extension faite pour une autre version majeure est refusée, et le message dit quoi mettre à jour, VYRON ou l'extension, à reconstruire avec le SDK de cette version.

`vyron = ">=0.1"`, facultatif, limite en plus les versions de VYRON avec lesquelles elle fonctionne.
