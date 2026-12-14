# Extensions

**English** · [Français](../fr/extensions.md) · [Español](../es/extensions.md) · [All guides](../../../README.md#guides)

## Install

The puzzle piece (or *Tools › Extensions*) lists the extensions installed, with their permissions, a switch and a button to remove them, then the catalog that comes with VYRON, installed in one click. *Install from a folder* takes an `extension.toml` and its `.wasm`.

Their commands are in the palette; they work on the selection or the word at the caret.

## Safe by design

Each extension is a WebAssembly module in a Wasmtime sandbox: no files, no network, no clock, no process, only what its permissions grant, asked before installing. It is stopped if it runs too long or takes too much memory. A fingerprint is kept at install: an extension changed on the disk afterwards is turned off.

## Write one

The Rust SDK is in `crates/vyron-extension-sdk`, with no dependency; the extensions of `extensions/` are examples.

```sh
scripts/build-extensions.sh
```

Then *Install from a folder* in VYRON. What the extension logs shows in its card and in the *Output* panel.
