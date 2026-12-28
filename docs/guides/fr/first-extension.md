# Votre première extension

[English](../en/first-extension.md) · **Français** · [Español](../es/first-extension.md) · [Tous les guides](../../../README.fr.md#guides)

D'un dossier vide à une extension installée, en cinq commandes dans un terminal. Ce qu'une extension peut faire de plus est dans [Écrire une extension](write-an-extension.md).

## Où est la commande

`vyron` est le programme de VYRON lui-même. Si le terminal ne le trouve pas, donnez son chemin entier : sous macOS, `/Applications/VYRON.app/Contents/MacOS/vyron` ; ailleurs, le fichier `vyron` (`vyron.exe`) du dossier où vous l'avez mis.

Sous Windows, un programme à fenêtre n'écrit rien dans l'invite de commandes. Ajoutez `2>&1 | more` à la fin de chaque commande pour lire ce qu'il dit.

## Créer

```sh
vyron --new-extension mes-mots
```

VYRON écrit deux fichiers dans un nouveau dossier, et rien si quelque chose s'y trouve déjà. L'extension marche telle quelle :

- `extension.toml` dit ce qu'elle est, ses commandes et ses permissions. Changez d'abord `id`, `name` et `author` : `id` doit être à vous seul, comme `nora.mots`.
- `main.ry` est son programme, en Rythme. Il n'y a rien à installer de plus.

Pour partir de Rust, `vyron --new-rust-extension mes-mots`. Il vous faut alors [Rust](https://rustup.rs) 1.100 ou plus récent, et une fois `rustup target add wasm32-unknown-unknown`. Le SDK vient du dépôt de VYRON, sur GitHub. En Go, `vyron --new-go-extension mes-mots` : voir [Une extension en Go](extension-in-go.md).

## Construire et vérifier

```sh
vyron --build-extension mes-mots
```

L'extension est lue comme si VYRON l'installait : ses permissions et ses commandes sont affichées, ou l'erreur, avec sa ligne. En Rust et en Go, elle est d'abord construite, et son module est mis à sa place, `extension.wasm`.

## Essayer

```sh
vyron --try-extension mes-mots capitals noms.txt
```

La commande `capitals` reçoit le texte du fichier, entièrement sélectionné. Le projet est le dossier où vous êtes.

- Sa réponse est affichée ; **le fichier n'est pas changé**. Pour la garder, ajoutez `> autre.txt`.
- Ses messages, son journal, les problèmes qu'elle trouve et ce que montre son panneau viennent à côté, sur la sortie d'erreur.
- Ce qu'elle garde est effacé à la fin, et rien ne part vers son service : ces deux-là s'essaient dans VYRON.
- Elle reçoit la langue de votre système, comme si l'interface était dans cette langue.
- Sans commande, VYRON affiche celles qu'elle a. Sans fichier, elle ne reçoit pas de texte.

Les limites sont celles de VYRON, et une commande qui échoue rend un code différent de 0 : un script ou une CI peut donc essayer votre extension.

## Signer

```sh
vyron --new-extension-key ~/nora.key
vyron --sign-extension mes-mots ~/nora.key
```

La clé se fait une seule fois, et la signature en dernier : après un changement, `--build-extension` dit qu'elle est à refaire. [Signer une extension](sign-an-extension.md) dit pourquoi, et comment garder la clé.

## Installer

Dans VYRON, *Extensions*, puis *Installer depuis un dossier…* et le dossier `mes-mots`. VYRON demande votre accord pour ses permissions, et ses commandes sont dans la palette. Pour la donner, donnez `extension.toml`, le programme (`main.ry` ou `extension.wasm`), `extension.sig`, et un `README.md` si vous voulez : sa carte le montre.
