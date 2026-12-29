# Votre première extension

[English](../en/first-extension.md) · **Français** · [Español](../es/first-extension.md) · [Tous les guides](../../../README.fr.md#guides)

D'un dossier vide à un catalogue, dans un terminal. Les tests de VYRON refont chaque étape, telle qu'elle est écrite ici. Ce qu'une extension peut faire de plus est dans [Écrire une extension](write-an-extension.md).

## Où est la commande

`vyron` est le programme de VYRON lui-même. Si le terminal ne le trouve pas, donnez son chemin entier : sous macOS, `/Applications/VYRON.app/Contents/MacOS/vyron` ; ailleurs, le fichier `vyron` (`vyron.exe`) du dossier où vous l'avez mis. Sous Windows, un programme à fenêtre n'écrit rien dans l'invite de commandes : ajoutez `2>&1 | more` à la fin de chaque commande pour lire ce qu'il dit.

## Créer

```sh
vyron --new-extension mes-mots
```

VYRON écrit deux fichiers dans un nouveau dossier, et rien si quelque chose s'y trouve déjà : `extension.toml` dit ce qu'est l'extension, ses commandes et ses permissions, et `main.ry` est son programme, en Rythme. Elle marche telle quelle, et il n'y a rien à installer de plus.

Pour partir de Rust, `vyron --new-rust-extension mes-mots`. Il vous faut alors [Rust](https://rustup.rs) 1.100 ou plus récent, et une fois `rustup target add wasm32-unknown-unknown`. Le SDK vient du dépôt de VYRON, sur GitHub. En Go, `vyron --new-go-extension mes-mots` : voir [Une extension en Go](extension-in-go.md).

## Construire et vérifier

```sh
vyron --build-extension mes-mots
```

L'extension est lue comme si VYRON l'installait : ses permissions et ses commandes sont affichées, ou l'erreur, avec sa ligne. En Rust et en Go, elle est d'abord construite, et son module est mis à sa place, `extension.wasm`.

## Essayer

Écrivez un fichier `noms.txt`, puis lancez la commande `capitals`, qui reçoit le texte du fichier, entièrement sélectionné :

```text noms.txt
nora petit
ada king
```

```sh
vyron --try-extension mes-mots capitals noms.txt
```

```text
Nora Petit
Ada King
```

- **Le fichier n'est pas changé.** Pour garder la réponse, ajoutez `> autre.txt`. Messages, journal, problèmes trouvés et panneau viennent à côté, sur la sortie d'erreur.
- Ce qu'elle garde est effacé à la fin, et rien ne part vers son service : ces deux-là s'essaient dans VYRON.
- Elle reçoit la langue de votre système, et le projet est le dossier où vous êtes. Sans commande, VYRON affiche celles qu'elle a.
- Les limites sont celles de VYRON, et une commande qui échoue rend un code différent de 0 : un script ou une CI peut donc essayer votre extension.

## En faire la vôtre

Changez ce que dit `extension.toml`. L'`id` doit être à vous seul, comme `nora.mots` ici ; et celle-ci a une commande de plus, `order` :

```toml mes-mots/extension.toml
id = "nora.mots"
name = "Mots"
version = "0.1.0"
author = "Nora Petit"
description = "Met une majuscule à chaque mot, et les lignes dans l'ordre."
api = "1.1"
main = "main.ry"
permissions = ["editor.read", "editor.write", "notify"]

[[commands]]
id = "capitals"
title = "Une majuscule à chaque mot"

[[commands]]
id = "order"
title = "Mettre les lignes dans l'ordre"
```

`main.ry` répond aux deux. Un enregistrement dit plusieurs choses à la fois, ici un texte et un message :

```rythme mes-mots/main.ry
fn capitals(line) = words(line) |> map(capitalize) |> join(" ")

fn run(cx) = match cx.command
  "order" -> {
    replace: lines(cx.selection) |> sort |> join("\n")
    notify: "{len(lines(cx.selection))} lignes dans l'ordre"
  }
  _ -> lines(cx.selection) |> map(capitals) |> join("\n")
end
```

Vérifiez-la de nouveau, et essayez la nouvelle commande :

```sh
vyron --build-extension mes-mots
vyron --try-extension mes-mots order noms.txt
```

```text
message: 2 lignes dans l'ordre
ada king
nora petit
```

## Signer

```sh
vyron --new-extension-key ~/nora.key
vyron --sign-extension mes-mots ~/nora.key
```

La clé se fait une seule fois : gardez-en une copie, et ne la donnez jamais. La signature vient en dernier : après un changement, `--build-extension` dit qu'elle est à refaire. [Signer une extension](sign-an-extension.md) dit pourquoi.

## Installer

Dans VYRON, *Extensions*, puis *Installer depuis un dossier…* et le dossier `mes-mots`. VYRON demande votre accord pour ses permissions, et ses commandes sont dans la palette. Un `README.md` dans le dossier, si vous voulez, s'affiche dans sa carte.

## La mettre dans un catalogue

```sh
vyron --publish-extension mes-mots mon-catalogue
```

Un catalogue est un dossier : un index, et les fichiers de chaque extension. La commande le crée la première fois, puis y ajoute vos autres extensions. Mettez-le tel quel sur un site en `https://`. Donnez l'adresse du dossier : collée dans *Extensions*, sous *En ligne*, elle [ajoute votre catalogue](extensions.md#le-catalogue-de-quelquun-dautre) à côté de celui de VYRON, et chaque fichier est vérifié avant d'installer. Pour l'essayer avant, `http://127.0.0.1:8000` marche aussi.

- **Pour une nouvelle version**, changez `version`, signez, et relancez la commande : ceux qui ont l'extension se voient proposer la mise à jour.
- **Une version déjà là ne change plus**, et seule votre clé donne la suivante : la commande refuse le reste.
- Le catalogue que VYRON lit de lui-même, sur son propre site, accueille aussi celles d'autres auteurs, une fois vérifiées et acceptées : [proposez la vôtre](propose-an-extension.md).
