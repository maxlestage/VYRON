# Construire VYRON et son site

[English](../en/contribute.md) · **Français** · [Español](../es/contribute.md) · [Tous les guides](../../../README.fr.md#guides)

## Le dépôt

```
crates/      VYRON, en Rust, avec une interface dessinée par egui
extensions/  les extensions du catalogue
themes/      les 35 thèmes
site/        le site, en Rythme avec Facile
packaging/   ce dont sont faits les installateurs
scripts/     installateurs, versions, mesures : en shell, ceux qui calculent en Python
docs/        les guides et la feuille de route
```

## Dans quel langage écrire

- **Rust** : l'application et son moteur.
- **Rythme** : le site, les extensions et les nouveaux outils où il est plus court et plus précis.
- **Python** : les scripts du dépôt qui calculent (mesures, état de la CI) et les outils autour des modèles, avec la bibliothèque standard seulement.
- **Go** : les services et les programmes en ligne de commande à côté de l'application. Il n'y en a pas encore.
- **Shell** : l'installation, la publication et les petits enchaînements de commandes.

Le premier fichier écrit dans un langage arrive avec ses contrôles dans la CI. Rien n'est réécrit pour changer de langage.

`extensions/` contient les extensions livrées avec VYRON, en Rust ou en Rythme, et `extensions/rythme`, ce qui exécute celles en Rythme. Une extension en Rythme n'a rien à construire : un `main.ry` à côté de son `extension.toml`, comme `extensions/lists` ; passez-y `rythme check`, `rythme fmt --check` et `rythme test`.

Après un changement dans `extensions/rythme`, dans une extension en Rust ou dans le SDK, lancez `scripts/build-extensions.sh` : la CI refuse un module qui n'est pas la construction de sa source. Si vous changez la version de Rythme, relisez aussi la liste `NOT_HERE` de `extensions/rythme/src/lib.rs`, les fonctions qu'une extension n'a pas.

La CI contrôle les scripts avec ShellCheck et les workflows avec actionlint ; une exception s'écrit avec sa raison à côté.

## Compiler et tester

```sh
cargo run -p vyron-app --release
cargo fmt --all
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace
cargo deny check
python3 -B -W error -m unittest discover -s scripts/tests
```

Chaque envoi vérifie la mise en forme, les dépendances (`cargo deny` : aucune faille connue, aucune version retirée, les licences et les sources de `deny.toml`), passe Clippy, les tests des scripts Python et ceux de VYRON (certains pilotent la fenêtre : clics, touches, frappe), puis construit VYRON et ses installateurs pour Linux, Windows et macOS.

Dans VYRON, *Lancer une tâche…* liste aussi les contrôles du site et des scripts (`.vyron/tasks.toml`). *Enchaînements* fait tout d'un geste, du format au programme (`vyron.workflow.toml`).

[La stratégie de tests](../../quality/test-strategy.md) dit ce que VYRON doit prouver, et par quel test : un test renommé ou un point nouveau s'y écrit aussi.

`scripts/mesures.sh chemin/vers/vyron` mesure le processeur, la mémoire et le temps des images sur des fichiers de test ; `scripts/delais.py`, le temps qu'une personne attend, avec [ses objectifs](../../quality/performance-targets.md) ; `scripts/mesures-site.py` refait les chiffres de la page Performances du site (`site/mesures.json`), que la CI remplace par ceux de chaque version construite ; `scripts/chiffres.sh > docs/chiffres.md` recompte les commits, les crates, les lignes et les tests.

La CI est rouge si un programme dépasse de plus de 3 % la taille gardée dans `packaging/tailles.txt` : s'il a une raison de grossir, écrivez-y sa nouvelle taille.

Elle l'est aussi si une crate dépend d'une couche au-dessus de la sienne : les couches sont dessinées dans `docs/architecture-cible.md`, et une nouvelle crate doit y avoir sa place.

Un [contrat](../../architecture/api-contracts.md) (l'interface des extensions, un fichier que VYRON garde…) qui change demande une nouvelle version, et chaque [menace connue](../../security/threat-model.md) garde le test qui la bloque : la CI est rouge sinon, et dit quoi faire.

## Publier une version

```sh
scripts/release.sh 0.2.0           # ou 0.3.0-beta.1 pour une préversion
git add Cargo.toml Cargo.lock CHANGELOG.md
git commit -m "Version 0.2.0"
git tag v0.2.0
git push origin HEAD v0.2.0
```

Écrivez d'abord les notes sous `## Unreleased` dans `CHANGELOG.md`, en trois langues. Le script fixe la version, qui doit être au-dessus de la précédente, et date ces notes ; la page GitHub de la version les reprend telles quelles.

Pour l'étiquette, la CI vérifie la version, compile et teste tout, puis publie la release GitHub avec les programmes, les installateurs et leurs `SHA256SUMS`.

Elle joint aussi `vyron-update.json`, la liste des fichiers qui mettent VYRON à jour, signée avec la clé du secret `VYRON_UPDATE_KEY`, rangé dans l'environnement `release` du dépôt (Settings › Environments › release, avec une relecture obligatoire) : seul le job de release, lancé par une étiquette, le reçoit (`cargo run -p vyron-update --example update_key -- FICHIER` en crée une ; sa clé publique va dans `TRUSTED_KEYS`). Sans ce secret, la release échoue.

Le manifeste expire un an après sa signature : un ancien manifeste servi à la place du nouveau n'est plus cru. `TRUSTED_KEYS` contient aussi une clé de secours, gardée hors ligne, qui ne signe que si la première est perdue ou volée.

Le workflow **Rehearsal** joue tout cela sans rien publier : avec une clé faite pour l'essai et un faux site de téléchargement, une version A s'installe puis devient la version B sous Linux, Windows et macOS. Chez vous : `scripts/rehearsal.sh`. Ce qui doit être vrai avant de publier : [les critères](https://github.com/maxlestage/VYRON/blob/master/docs/quality/release-criteria.md).

## Le site

Le site est écrit en [Rythme](https://github.com/maxlestage/Rythme) avec [Facile](https://github.com/maxlestage/Facile), en français, en anglais et en espagnol.

```sh
curl -fsSL https://pub-557c67d3ac8344c8a14acaf22f106562.r2.dev/install.sh | sh
rythme install facile
facile serve site        # http://localhost:3000
facile check site
facile test site
scripts/export-pages.sh  # export statique dans dist/
```

Depuis un téléphone : modifiez un fichier sur github.com et validez sur n'importe quelle branche. La CI teste le site ; si tout passe, la branche est fusionnée dans `master` et GitHub Pages est publié. Une branche dont le nom commence par `wip/` est seulement testée.
