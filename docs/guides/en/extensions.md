# Extensions

**English** · [Français](../fr/extensions.md) · [Español](../es/extensions.md) · [All guides](../../../README.md#guides)

## Install

The puzzle piece (or *Tools › Extensions*) lists the extensions installed, with their permissions, a switch and a button to remove them, then the catalog that comes with VYRON, installed in one click. *Install from a folder* takes an `extension.toml` and its `.wasm`, or its `main.ry`.

Under *Online*, *Look online* reads the catalog published with the website of VYRON: nothing is sent but the requests for its files. It offers what is not here yet; the catalog is signed by VYRON, and each file is checked against the SHA-256 it gives before anything is installed, and an extension made for another API says to update VYRON or the extension.

Their commands are in the palette; they work on the selection or the word at the caret.

## The catalog of somebody else

At the bottom of *Online*, paste the address of a catalog and click *Add this catalog*. That of the folder is enough, in `https://`. It is read beside the one of VYRON, with the same requests and nothing else.

- VYRON checks that each file is the one the catalog announces, not what it is worth. Add only those of people you trust.
- The question before installing, and the card, say which catalog the extension is from.
- Its updates come from the same catalog. Another one offers some only if the same author signed them.
- It can neither take the name of an extension of VYRON, nor withdraw what comes from elsewhere.
- *Remove* takes it off the list; what came from it stays installed, without updates.

Past eight extensions, a field searches them by their words. A project never adds a catalog: the address is in your settings, `extensions.catalogs`. To read another catalog in place of the one of VYRON, in a company for example: `VYRON_CATALOG=https://…/index.json` (its signature is checked if it has one).

## Keeping them up to date

If you have extensions, VYRON reads this catalog when it starts, then once a day, along with looking for its own update (Preferences › Updates stops both). When one has a newer version, a message says it once, a dot marks the puzzle piece, and its card offers it. Nothing is installed without your click.

If the newer version asks for more, a window shows apart what is new and what you had already allowed. An update that fails, or that the computer cuts in the middle by stopping, leaves the version before in place, with what it keeps.

When an extension is withdrawn from the catalog, because of a fault for instance, VYRON tells those who have it when it starts, with the reason; its card keeps it, at the top of the list. It turns nothing off for you, and does not offer that version any more.

## Safe by design

Each extension runs as WebAssembly in a Wasmtime sandbox: no files, no network, no clock, no process, only what its permissions grant, asked before installing. It is stopped if it runs too long or takes too much memory. A fingerprint is kept at install: an extension changed on the disk afterwards is turned off.

One that needs a service on the Internet talks to a single address, written in full in the window that installs it. VYRON makes the requests, refuses any other place, and keeps its key in the keychain: the extension never sees it. The files that keep secrets are not given to it, and each request is in the log of its card ([the details](extension-services.md)).

The window that installs an extension also says whom it comes from: *Not signed*, or *Signed with the key…*, with signs to compare with those its author publishes. After that, an update that is not signed with the same key is refused ([the details](sign-an-extension.md)).

## What it did with its permissions

Its card says so, permission by permission: never, or how many times, when and on what the last one was. A command run by you, by itself or by a workflow counts the same. If it asks for what it may not have, that is refused, and the card shows it without being opened. VYRON counts, not the extension; it keeps neither what the extension read nor what it wrote or sent, and removing the extension erases the count.

## Those that run by themselves

An extension may ask to run when you open a file, or when you save it, to tidy a text for instance. It is a permission of its own, asked before installing; an update that adds it asks again. What it changes when you save is saved at once, and *Undo* takes it back. Neither your typing nor your saving ever waits for it: if you write while it works, your text stays as it is.

Too slow, or failing three times in a row, it is put aside: a message says so, its card says why, and *Take it back* lets it run again.

## Those that need another

An extension may need another one. If that one is missing, too old or turned off, VYRON says so before anything is installed; when a catalog has it, a button installs it first, then comes back to yours. Two extensions that need each other are refused: only their author can fix it. And before one is removed, VYRON names those that use it; they stay, and their cards say what they miss.

In the catalog, they are put in three categories: *Interface*, what is seen, *Engine*, what works on the text, and *Platform*, what reaches a service.

## Its panel

An extension can show a panel to the right of the code: a list, a form. It asks for the permission, and the panel comes only when you run one of its commands, or press *See its panel* in its card. VYRON draws it, in your theme, always under *Extension “…”*: whatever a panel says, it is the extension that speaks, never VYRON. The cross closes it.

## Write one

In Rust, [in Go](extension-in-go.md), or in Rythme, where there is nothing to build: two files in a folder are enough. [Write an extension](write-an-extension.md) shows an example of each, what it can keep, and how it runs by itself; [signing it](sign-an-extension.md) before you give it away takes one command.

To need another one, or to choose its category, its `extension.toml` says so:

```toml
api = "1.7"
category = "engine"

[needs]
"nora.lists" = ">=1.2"
```

On the left the id, on the right the versions that do. `category` is `ui`, `engine` or `platform`; without it, its permissions tell: a service puts it in *Platform*, a panel in *Interface*. An extension cannot call another one yet: it only says that it is of no use without it.
