# Publier les paquets d'une version

*P8-05 de [la feuille de route 4.0](../feuille-de-route-4.0.md), 29/12/2026. Le code : `crates/vyron-deps/src/packages.rs` (trouver), `crates/vyron-understand/src/publishing.rs` (préparer et montrer) et `crates/vyron-tools/src/changelog_writer/packages.rs` (l'écran).*

Un paquet publié sur crates.io, npm ou PyPI ne se reprend pas : la même version ne peut plus être remplacée, et d'autres l'ont peut-être déjà. VYRON montre donc tout avant, et n'envoie rien lui-même.

## Ce que VYRON fait

1. **Il trouve les paquets de cette version** dans `Cargo.toml`, `package.json` et `pyproject.toml`. Ceux qui disent de ne pas les publier (`publish = false`, `"private": true`, `Private ::`) ne sont pas proposés, ni ceux des dossiers d'exemples et de tests. Un paquet vient après ceux dont il a besoin.
2. **Il vérifie que les fichiers sont ceux de l'étiquette** : le commit ouvert est le sien, et Git n'a aucun changement en attente dans le projet.
3. **Il prépare chaque paquet dans un dossier à part**, avec l'outil du langage, puis lit ce qui partirait : le nom, la version, chaque fichier et sa taille.
4. **Il pose la question**, avec le nom des paquets, leur version et le registre. Après votre oui, un terminal lance l'envoi. S'il faut un compte ou un code, c'est là que vous répondez.

## Ce qui arrête tout

- Un fichier privé (`.env`, une clé) dans un paquet. C'est utile surtout pour npm, qui les envoie sans prévenir.
- Un nom ou une version qui n'est pas celle attendue, une fois le paquet fait.
- Une adresse de registre qui porte un mot de passe, ou des signes qu'un terminal lirait comme une commande.
- Un paquet qui ne se prépare pas : vous pouvez le décocher et publier les autres.

Un secret qui semble écrit dans un fichier est signalé avec sa ligne, sans arrêter : c'est à vous de regarder.

## Avec quels outils

| Registre | Préparer | Envoyer |
| --- | --- | --- |
| crates.io, ou celui de `publish = ["…"]` | `cargo package --list` | `cargo publish`, tous les paquets d'un espace de travail ensemble |
| npm, ou celui de `publishConfig` et de `.npmrc` | npm, pnpm, Yarn ou Bun, selon le projet | `npm publish` de l'archive montrée |
| PyPI | `uv build`, ou `python -m build` | `uv publish`, ou `twine upload`, des fichiers montrés |

Une version d'essai npm (`1.0.0-beta.1`) part sous le nom `next`, sauf si le projet en dit un autre : elle ne devient pas celle que tout le monde reçoit.

## Limites

- Cargo refait son archive au moment de l'envoi. Il refuse des fichiers que Git n'a pas, donc c'est bien l'étiquette qui part.
- Les scripts npm `publish` et `postpublish` ne sont pas lancés ; `prepublishOnly` l'est, avant de préparer.
- Si l'envoi d'un paquet échoue, les suivants ne partent pas, et ceux déjà publiés le restent.
- Dans un paquet Python, les secrets sont cherchés dans l'archive des sources, pas dans le fichier `.whl`.
- Un projet ouvert en ligne ou par SSH n'a pas cette page : ses paquets se préparent là où sont les fichiers.
- Essayé sous Linux avec Cargo, npm et uv, et un faux registre sur le même ordinateur. Pas encore avec un vrai compte, ni avec les archives de Yarn et de Bun.
