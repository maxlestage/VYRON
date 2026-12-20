# Les extensions

[English](../en/extensions.md) · **Français** · [Español](../es/extensions.md) · [Tous les guides](../../../README.fr.md#guides)

## Installer

La pièce de puzzle (ou *Outils › Extensions*) liste les extensions installées, avec leurs permissions, un interrupteur et un bouton pour les retirer, puis le catalogue livré avec VYRON, installé en un clic. *Installer depuis un dossier…* prend un `extension.toml` et son `.wasm`.

Sous *En ligne*, *Chercher en ligne* lit le catalogue publié avec le site de VYRON, seulement quand vous cliquez : rien n'est envoyé que les demandes de ses fichiers. Il propose ce qui n'est pas encore là ; le catalogue est signé par VYRON, et chaque fichier est comparé au SHA-256 qu'il donne avant toute installation, et une extension faite pour une autre API dit de mettre à jour VYRON ou l'extension. Un catalogue à vous : lancez VYRON avec `VYRON_CATALOG=https://…/index.json` (sa signature est vérifiée s'il en a une).

Leurs commandes sont dans la palette ; elles agissent sur la sélection ou le mot du curseur.

## Sûres par construction

Chaque extension est un module WebAssembly dans un bac à sable Wasmtime : ni fichiers, ni réseau, ni horloge, ni processus, seulement ce que ses permissions accordent, demandées avant l'installation. Elle est arrêtée si elle dure trop ou prend trop de mémoire. Une empreinte est gardée à l'installation : une extension modifiée ensuite sur le disque est désactivée.

## En écrire une

Le SDK Rust est dans `crates/vyron-extension-sdk`, sans dépendance ; les extensions de `extensions/` servent d'exemples (`scripts/build-extensions.sh` les construit). Une extension est un dossier avec son `extension.toml` :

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

Ses permissions, seulement celles dont elle a besoin : `editor.read` (la sélection, le document, son chemin), `editor.write` (remplacer la sélection), `project.read` (lire les fichiers du projet, rien en dehors), `notify` (afficher un message). Puis son code, une crate `cdylib` qui dépend de `vyron-extension-sdk` :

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

## L'interface, API 1.0

Ce que le SDK écrit pour vous, pour qui écrit un module dans un autre langage :

- le module exporte `memory`, `vyron_alloc(len) -> ptr` (la place de ce que VYRON envoie), `vyron_run(ptr, len) -> i64` et `vyron_api() -> i32`, la version pour laquelle il a été fait (majeure dans les 16 bits hauts, mineure dans les 16 bits bas) ;
- `vyron_run` reçoit la commande en JSON (`command`, `language`, `locale`, et avec `editor.read` : `selection`, `text`, `path`) et répond en JSON (`replace_selection`, `notify`) : son adresse dans les 32 bits hauts, sa longueur dans les 32 bits bas, 0 pour rien ;
- il ne peut importer de `vyron` que `log(ptr, len)` et `read_file(ptr, len) -> i64`, qui répond comme `vyron_run`, ou −1 sans la permission, −2 pour un fichier absent, −3 pour un fichier trop gros ;
- chaque commande a une instance neuve et au plus environ une seconde de travail, 3 s en tout, 64 Mio de mémoire, 8 Mio répondus ou lus, 200 lignes de journal.

## Compatibilité

Le manifeste (`api = "1.0"`, 1.0 s'il est absent) et le module (`vyron_api`) disent la même version ; VYRON la vérifie à l'installation et à chaque démarrage, et la carte l'affiche, comme dans *1.0.0 · API 1.0*. Une extension fonctionne quand sa version majeure est celle de VYRON et que sa version mineure n'est pas plus récente :

- une version mineure ne fait qu'ajouter : un champ facultatif, un nouvel import. Une extension faite pour 1.0 fonctionne sur tout VYRON d'API 1.x ;
- une version majeure peut tout changer ou retirer : une extension faite pour une autre version majeure est refusée, et le message dit quoi mettre à jour, VYRON ou l'extension, à reconstruire avec le SDK de cette version.

`vyron = ">=0.1"`, facultatif, limite en plus les versions de VYRON avec lesquelles elle fonctionne.
