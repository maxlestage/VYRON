# Write an extension

**English** · [Français](../fr/write-an-extension.md) · [Español](../es/write-an-extension.md) · [All guides](../../../README.md#guides)

To begin: [Your first extension](first-extension.md). To install them and set them up: [Extensions](extensions.md).

## In Rust

In Rust, as here, or [in Rythme](#in-rythme), where there is nothing to build. The Rust SDK is in `crates/vyron-extension-sdk`, with no dependency; the extensions of `extensions/` are examples (`scripts/build-extensions.sh` builds them). An extension is a folder with its `extension.toml`:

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

Its permissions, only those it needs: `editor.read` (the selection, the document, its path), `editor.write` (replace the selection), `project.read` (read the files of the project, nothing outside it, nor what keeps secrets, as `.env` or `.git`), `notify` (show a message), `storage` ([keep data](#keeping-data)), `on.open` and `on.save` ([run by itself](#running-by-itself)), `panel` ([show a panel](extension-panels.md)), `service` ([one address](extension-services.md)). Then its code, a `cdylib` crate that depends on `vyron-extension-sdk`:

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

Build it with `cargo build --release --target wasm32-unknown-unknown`, copy the `.wasm` beside the manifest as `extension.wasm`, then *Install from a folder* in VYRON. What the extension logs shows in its card and in the *Output* panel.

The extensions of `extensions/` are published in the catalog online by `cargo run -p vyron-extensions --example online-catalog -- site/public/catalog`, with the key of the updates in `VYRON_UPDATE_KEY` to sign the index.

## In Rythme

[Rythme](https://maxlestage.github.io/Rythme/) is a small language, by the author of VYRON. The extension is a folder with two files and no build: VYRON runs the program as it is written. `extensions/lists` is written so. Its `extension.toml` says `api = "1.1"` and `main = "main.ry"`:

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

VYRON calls `run(cx)`. `cx` has the texts `command`, `language`, `locale`, `selection`, `text` and `path`, empty without the permission, and `cx.file("notes.txt")`, a file of the project (`Ok(text)` or `Err(why)`). `run` gives a text, put in place of the selection; or a record with `replace`, `notify`, [`panel`](extension-panels.md), [`problems`](extension-checks.md) or several of them; or `()` for nothing. In both, `Ok(text)` and `Some(text)` stand for their text, `None` for nothing, and `Err("why")` changes nothing and shows why.

- An error is told with its line, like `main.ry:4:3`: at install when the program cannot be read or a name does not exist, else when the command runs. What it prints, and the code around an error, are in its card and in the *Output* panel.
- With Rythme installed, `rythme check main.ry` finds errors before VYRON does, and `rythme test main.ry` runs its tests; there, `cx` is a record you write, with `file: fn(path) = Ok("text")` when `run` reads a file.
- A function may call itself at most 600 levels deep, where `rythme test` allows more: for one level per line of a long text, use `map`, `fold` or a loop.
- It has the limits and the permissions of any other: no network, no clock (`time()` is 0, `sleep` is refused), no file but by `cx.file`, one file of code. The first command of a session waits about two seconds, while VYRON prepares the language, and VYRON then takes about 50 MB more; a session that runs none pays nothing.

## Keeping data

A command forgets everything once it has answered. With the permission `storage` and `api = "1.2"`, an extension keeps texts, each by a name, from one command and one day to the next: for all your projects, or for the one open.

- **In Rythme**: `cx.keep("name" text)` keeps (`Ok(())`, or `Err(reason)`), and `()` in place of the text forgets; `cx.kept("name")` gives `Some(text)` or `None`; `cx.names()` gives the names. For the project open: `cx.keep_here`, `cx.kept_here` and `cx.names_here`.
- **In Rust**: `keep`, `kept`, `forget` and `kept_names`, with `Place::Everywhere` or `Place::Project`, and the version said at the end: `vyron_extension::extension_for!("1.2", run);`.
- **Apart**: no other extension reads these texts, and a project does not see those of another. A command that fails changes none. There is room for 1 MiB and 1,000 texts in all, and as much for each project; a name has 200 bytes at most. They are not encrypted: put no key there.
- **Yours**: its card says how much it keeps, and lets you erase it. An update finds it again; uninstalling erases it, after a question.

## Running by itself

A command can run when the person opens a file or saves it, besides from the palette. It says so with `on`, a permission grants it, and the manifest says `api = "1.3"`; the program does not change:

```toml
[[commands]]
id = "tidy"
title = "Tidy the end of the lines"
on = ["save"]
languages = ["python", "markdown"]
```

- **When**: `on` says `"open"` (permission `on.open`), `"save"` (`on.save`) or both. `languages`, optional, keeps to the files of these languages, written as in `cx.language`.
- **On what**: the selection given is the whole document, and what is answered replaces it; only what changes is touched, and the caret stays in its place. When saving, the result is saved at once, and runs no extension again.
- **Never** for automatic saving, an agent or the tabs of the last time, nor on a private file (`.env`, keys), nor in a folder that is not trusted. An answer that comes after some typing is left out.
- **Put aside**: the first time it goes over its time or its memory, or after three failures in a row, it no longer runs by itself in this window. The bottom of the window says so, and its card takes it back.

## The interface, API 1.9

What the SDK writes for you, for those who write a module in another language ([the panel](extension-panels.md#in-rust-and-in-another-language), since 1.4, [the checks](extension-checks.md#in-rust-and-in-another-language), since 1.5, and [the service](extension-services.md#in-rust-and-in-another-language), since 1.6, have their own page):

- the module exports `memory`, `vyron_alloc(len) -> ptr` (room for what VYRON sends), `vyron_run(ptr, len) -> i64` and `vyron_api() -> i32`, the version it was made for (major in the 16 high bits, minor in the 16 low bits);
- `vyron_run` gets the command in JSON (`command`, `language`, `locale`, and with `editor.read`: `selection`, `text`, `path`) and answers JSON (`replace_selection`, `notify`): its address in the 32 high bits, its length in the 32 low bits, 0 for nothing;
- it may import from `vyron` only `log(ptr, len)` and `read_file(ptr, len) -> i64`, which answers like `vyron_run`, or −1 without the permission, −2 for no such file, −3 for a file too large; and since 1.2 `kept_get(place, ptr, len) -> i64`, `kept_set(place, ptr, len, text, len) -> i64`, `kept_forget(place, ptr, len) -> i64` and `kept_names(place) -> i64` (a name a line), `place` being 0 everywhere and 1 for the project: −1 without the permission, −2 for nothing, −4 without a project, −5 without room, −6 for a bad name;
- each command, in Rythme too, gets a fresh instance and at most about a tenth of a second of work, 3 s in all, 64 MiB of memory, 8 MiB answered or read, 200 lines of log.

## Compatibility

API 1.1 added Rythme, 1.2 what it keeps, 1.3 commands that run by themselves, 1.4 the panels, 1.5 [the problems found](extension-checks.md), 1.6 [the service](extension-services.md), 1.7 [what it needs](extensions.md#write-one), 1.8 [Go](extension-in-go.md), 1.9 exact places and [themes](extension-themes.md). The SDK writes for 1.0 with `extension!`. The manifest (`api = "1.0"`, 1.0 when absent) and the module (`vyron_api`) say the same version; VYRON checks it at each start. The major version must be that of VYRON, and the minor one not later:

- a minor version only adds: an optional field, a new import. An extension made for 1.0 runs on every VYRON of API 1.x: one of each version is kept in the tests of VYRON, and still runs;
- a major version may change or remove anything: an extension made for another major version is refused, and the message says what to update, VYRON or the extension, which is rebuilt with the SDK of that version.

`vyron = ">=0.1"`, optional, also limits the versions of VYRON it works with.
