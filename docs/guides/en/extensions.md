# Extensions

**English** · [Français](../fr/extensions.md) · [Español](../es/extensions.md) · [All guides](../../../README.md#guides)

## Install

The puzzle piece (or *Tools › Extensions*) lists the extensions installed, with their permissions, a switch and a button to remove them, then the catalog that comes with VYRON, installed in one click. *Install from a folder* takes an `extension.toml` and its `.wasm`, or its `main.ry`.

Under *Online*, *Look online* reads the catalog published with the website of VYRON, only when you click: nothing is sent but the requests for its files. It offers what is not here yet; the catalog is signed by VYRON, and each file is checked against the SHA-256 it gives before anything is installed, and an extension made for another API says to update VYRON or the extension. A catalog of your own: start VYRON with `VYRON_CATALOG=https://…/index.json` (its signature is checked if it has one).

Their commands are in the palette; they work on the selection or the word at the caret.

## Safe by design

Each extension runs as WebAssembly in a Wasmtime sandbox: no files, no network, no clock, no process, only what its permissions grant, asked before installing. It is stopped if it runs too long or takes too much memory. A fingerprint is kept at install: an extension changed on the disk afterwards is turned off.

## Write one

In Rust, as here, or [in Rythme](#write-one-in-rythme), where there is nothing to build. The Rust SDK is in `crates/vyron-extension-sdk`, with no dependency; the extensions of `extensions/` are examples (`scripts/build-extensions.sh` builds them). An extension is a folder with its `extension.toml`:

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

Its permissions, only those it needs: `editor.read` (the selection, the document, its path), `editor.write` (replace the selection), `project.read` (read the files of the project, nothing outside it), `notify` (show a message), `storage` ([keep data](#keeping-data)). Then its code, a `cdylib` crate that depends on `vyron-extension-sdk`:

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

Copy the `.wasm` beside the manifest as `extension.wasm`, then *Install from a folder* in VYRON. What the extension logs shows in its card and in the *Output* panel.

The extensions of `extensions/` are published in the catalog online by `cargo run -p vyron-extensions --example online-catalog -- site/public/catalog`, with the key of the updates in `VYRON_UPDATE_KEY` to sign the index.

## Write one in Rythme

[Rythme](https://maxlestage.github.io/Rythme/) is a small language, by the author of VYRON. The extension is a folder with two files and no build: VYRON runs the program as it is written. Its `extension.toml` says `api = "1.1"` and `main = "main.ry"`:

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

And its `main.ry`:

```rythme
fn capitals(line) = words(line) |> map(capitalize) |> join(" ")

fn run(cx) = match cx.command
  "count" -> {notify: "{len(words(cx.selection))} words"}
  _ -> capitals(cx.selection)
end

test "a capital to each word" = assert_eq(capitals("nora petit") "Nora Petit")
```

VYRON calls `run(cx)`. `cx` has the texts `command`, `language`, `locale`, `selection`, `text` and `path`, empty without the permission, and `cx.file("notes.txt")`, a file of the project (`Ok(text)` or `Err(why)`). `run` gives a text, put in place of the selection; or a record with `replace`, `notify` or both; or `()` for nothing. In both, `Ok(text)` and `Some(text)` stand for their text, `None` for nothing, and `Err("why")` changes nothing and shows why.

- An error is told with its line, like `main.ry:4:3`: at install when the program cannot be read or a name does not exist, else when the command runs. What it prints, and the code around an error, are in its card and in the *Output* panel.
- With Rythme installed, `rythme check main.ry` finds errors before VYRON does, and `rythme test main.ry` runs its tests; there, `cx` is a record you write, with `file: fn(path) = Ok("text")` when `run` reads a file.
- A function may call itself at most 600 levels deep, where `rythme test` allows more: for one level per line of a long text, use `map`, `fold` or a loop.
- It has the limits and the permissions of any other: no network, no clock (`time()` is 0, `sleep` is refused), no file but by `cx.file`, one file of code. The first command of a session waits about two seconds, while VYRON prepares the language, and VYRON then takes about 50 MB more; a session that runs none pays nothing.

`extensions/lists` is written so.

## Keeping data

A command forgets everything once it has answered. With the permission `storage` and `api = "1.2"`, an extension keeps texts, each by a name, from one command and one day to the next: for all your projects, or for the one open.

- **In Rythme**: `cx.keep("name" text)` keeps (`Ok(())`, or `Err(reason)`), and `()` in place of the text forgets; `cx.kept("name")` gives `Some(text)` or `None`; `cx.names()` gives the names. For the project open: `cx.keep_here`, `cx.kept_here` and `cx.names_here`.
- **In Rust**: `keep`, `kept`, `forget` and `kept_names`, with `Place::Everywhere` or `Place::Project`, and the version said at the end: `vyron_extension::extension_for!("1.2", run);`.
- **Apart**: no other extension reads these texts, and a project does not see those of another. A command that fails changes none. There is room for 1 MiB and 1,000 texts in all, and as much for each project; a name has 200 bytes at most. They are not encrypted: put no key there.
- **Yours**: its card says how much it keeps, and lets you erase it. An update finds it again; uninstalling erases it, after a question.

## The interface, API 1.2

What the SDK writes for you, for those who write a module in another language:

- the module exports `memory`, `vyron_alloc(len) -> ptr` (room for what VYRON sends), `vyron_run(ptr, len) -> i64` and `vyron_api() -> i32`, the version it was made for (major in the 16 high bits, minor in the 16 low bits);
- `vyron_run` gets the command in JSON (`command`, `language`, `locale`, and with `editor.read`: `selection`, `text`, `path`) and answers JSON (`replace_selection`, `notify`): its address in the 32 high bits, its length in the 32 low bits, 0 for nothing;
- it may import from `vyron` only `log(ptr, len)` and `read_file(ptr, len) -> i64`, which answers like `vyron_run`, or −1 without the permission, −2 for no such file, −3 for a file too large; and since 1.2 `kept_get(place, ptr, len) -> i64`, `kept_set(place, ptr, len, text, len) -> i64`, `kept_forget(place, ptr, len) -> i64` and `kept_names(place) -> i64` (a name a line), `place` being 0 everywhere and 1 for the project: −1 without the permission, −2 for nothing, −4 without a project, −5 without room, −6 for a bad name;
- each command, in Rythme too, gets a fresh instance and at most about a tenth of a second of work, 3 s in all, 64 MiB of memory, 8 MiB answered or read, 200 lines of log.

## Compatibility

API 1.1 added the extensions in Rythme, 1.2 what an extension keeps. The SDK writes for 1.0 with `extension!`. The manifest (`api = "1.0"`, 1.0 when absent) and the module (`vyron_api`) say the same version; VYRON checks it at install and at each start, and the card shows it, as in *1.0.0 · API 1.0*. An extension runs when its major version is that of VYRON and its minor version is not later:

- a minor version only adds: an optional field, a new import. An extension made for 1.0 runs on every VYRON of API 1.x;
- a major version may change or remove anything: an extension made for another major version is refused, and the message says what to update, VYRON or the extension, which is rebuilt with the SDK of that version.

`vyron = ">=0.1"`, optional, also limits the versions of VYRON it works with.
