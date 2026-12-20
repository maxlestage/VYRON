# Extensions

**English** · [Français](../fr/extensions.md) · [Español](../es/extensions.md) · [All guides](../../../README.md#guides)

## Install

The puzzle piece (or *Tools › Extensions*) lists the extensions installed, with their permissions, a switch and a button to remove them, then the catalog that comes with VYRON, installed in one click. *Install from a folder* takes an `extension.toml` and its `.wasm`.

Under *Online*, *Look online* reads the catalog published with the website of VYRON, only when you click: nothing is sent but the requests for its files. It offers what is not here yet; the catalog is signed by VYRON, and each file is checked against the SHA-256 it gives before anything is installed, and an extension made for another API says to update VYRON or the extension. A catalog of your own: start VYRON with `VYRON_CATALOG=https://…/index.json` (its signature is checked if it has one).

Their commands are in the palette; they work on the selection or the word at the caret.

## Safe by design

Each extension is a WebAssembly module in a Wasmtime sandbox: no files, no network, no clock, no process, only what its permissions grant, asked before installing. It is stopped if it runs too long or takes too much memory. A fingerprint is kept at install: an extension changed on the disk afterwards is turned off.

## Write one

The Rust SDK is in `crates/vyron-extension-sdk`, with no dependency; the extensions of `extensions/` are examples (`scripts/build-extensions.sh` builds them). An extension is a folder with its `extension.toml`:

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

Its permissions, only those it needs: `editor.read` (the selection, the document, its path), `editor.write` (replace the selection), `project.read` (read the files of the project, nothing outside it), `notify` (show a message). Then its code, a `cdylib` crate that depends on `vyron-extension-sdk`:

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

## The interface, API 1.0

What the SDK writes for you, for those who write a module in another language:

- the module exports `memory`, `vyron_alloc(len) -> ptr` (room for what VYRON sends), `vyron_run(ptr, len) -> i64` and `vyron_api() -> i32`, the version it was made for (major in the 16 high bits, minor in the 16 low bits);
- `vyron_run` gets the command in JSON (`command`, `language`, `locale`, and with `editor.read`: `selection`, `text`, `path`) and answers JSON (`replace_selection`, `notify`): its address in the 32 high bits, its length in the 32 low bits, 0 for nothing;
- it may import from `vyron` only `log(ptr, len)` and `read_file(ptr, len) -> i64`, which answers like `vyron_run`, or −1 without the permission, −2 for no such file, −3 for a file too large;
- each command gets a fresh instance and at most about a second of work, 3 s in all, 64 MiB of memory, 8 MiB answered or read, 200 lines of log.

## Compatibility

The manifest (`api = "1.0"`, 1.0 when absent) and the module (`vyron_api`) say the same version; VYRON checks it at install and at each start, and the card shows it, as in *1.0.0 · API 1.0*. An extension runs when its major version is that of VYRON and its minor version is not later:

- a minor version only adds: an optional field, a new import. An extension made for 1.0 runs on every VYRON of API 1.x;
- a major version may change or remove anything: an extension made for another major version is refused, and the message says what to update, VYRON or the extension, which is rebuilt with the SDK of that version.

`vyron = ">=0.1"`, optional, also limits the versions of VYRON it works with.
