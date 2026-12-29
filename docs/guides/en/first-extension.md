# Your first extension

**English** · [Français](../fr/first-extension.md) · [Español](../es/first-extension.md) · [All guides](../../../README.md#guides)

From an empty folder to a catalog, in a terminal. The tests of VYRON do each step again, as it is written here. What else an extension can do is in [Write an extension](write-an-extension.md).

## Where the command is

`vyron` is the program of VYRON itself. If the terminal does not find it, give its whole path: on macOS, `/Applications/VYRON.app/Contents/MacOS/vyron`; elsewhere, the file `vyron` (`vyron.exe`) of the folder you put it in. On Windows, a program with a window writes nothing in the command prompt: add `2>&1 | more` at the end of each command to read what it says.

## Create it

```sh
vyron --new-extension my-words
```

VYRON writes two files in a new folder, and nothing if something is there already: `extension.toml` says what the extension is, its commands and its permissions, and `main.ry` is its program, in Rythme. It works as it is, and there is nothing more to install.

To start in Rust, `vyron --new-rust-extension my-words`. You then need [Rust](https://rustup.rs) 1.100 or later, and once `rustup target add wasm32-unknown-unknown`. The SDK comes from the repository of VYRON, on GitHub. In Go, `vyron --new-go-extension my-words`: see [An extension in Go](extension-in-go.md).

## Build and check it

```sh
vyron --build-extension my-words
```

The extension is read as if VYRON installed it: its permissions and its commands are shown, or the error, with its line. In Rust and in Go, it is built first, and its module is put in its place, `extension.wasm`.

## Try it

Write a file `names.txt`, then run the command `capitals`, which is given the text of the file, all of it selected:

```text names.txt
nora petit
ada king
```

```sh
vyron --try-extension my-words capitals names.txt
```

```text
Nora Petit
Ada King
```

- **The file is not changed.** To keep the answer, add `> other.txt`. Messages, log, problems found and panel come beside, on the error output.
- What it keeps is erased at the end, and nothing leaves for its service: these two are tried in VYRON.
- It is given the language of your system, and the project is the folder you are in. Without a command, VYRON shows those it has.
- The limits are those of VYRON, and a command that fails gives a code other than 0: a script or a CI can try your extension.

## Make it yours

Change what `extension.toml` says. The `id` must be yours alone, as `nora.words` here; and this one has another command, `order`:

```toml my-words/extension.toml
id = "nora.words"
name = "Words"
version = "0.1.0"
author = "Nora Petit"
description = "Puts a capital to each word, and the lines in order."
api = "1.1"
main = "main.ry"
permissions = ["editor.read", "editor.write", "notify"]

[[commands]]
id = "capitals"
title = "A capital to each word"

[[commands]]
id = "order"
title = "Put the lines in order"
```

`main.ry` answers both. A record says several things at once, here a text and a message:

```rythme my-words/main.ry
fn capitals(line) = words(line) |> map(capitalize) |> join(" ")

fn run(cx) = match cx.command
  "order" -> {
    replace: lines(cx.selection) |> sort |> join("\n")
    notify: "{len(lines(cx.selection))} lines in order"
  }
  _ -> lines(cx.selection) |> map(capitals) |> join("\n")
end
```

Look at it again, and try the new command:

```sh
vyron --build-extension my-words
vyron --try-extension my-words order names.txt
```

```text
message: 2 lines in order
ada king
nora petit
```

## Sign it

```sh
vyron --new-extension-key ~/nora.key
vyron --sign-extension my-words ~/nora.key
```

The key is made only once: keep a copy, and never give it. The signature comes last: after a change, `--build-extension` says it is to be made again. [Sign an extension](sign-an-extension.md) says why.

## Install it

In VYRON, *Extensions*, then *Install from a folder…* and the folder `my-words`. VYRON asks you to agree to its permissions, and its commands are in the palette. A `README.md` in the folder, if you like, is shown in its card.

## Put it in a catalog

```sh
vyron --publish-extension my-words my-catalog
```

A catalog is a folder: an index, and the files of each extension. The command makes it the first time, then adds your other extensions to it. Put it as it is on a website in `https://`. Give the address of the folder: pasted in *Extensions*, under *Online*, it [adds your catalog](extensions.md#the-catalog-of-somebody-else) beside the one of VYRON, and each file is checked before one is installed. To try it first, `http://127.0.0.1:8000` works too.

- **For a new version**, change `version`, sign, and run the command again: whoever has the extension is offered the update.
- **A version once there no longer changes**, and only your key gives the next one: the command refuses the rest.
- The catalog that VYRON reads by itself, on its own site, takes those of other authors too, once they are checked and accepted: [propose yours](propose-an-extension.md).
