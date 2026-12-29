# Propose an extension

**English** · [Français](../fr/propose-an-extension.md) · [Español](../es/propose-an-extension.md) · [All guides](../../../README.md#guides)

The catalog that VYRON reads by itself takes the extensions of other authors. A program checks what you propose, then the owner of VYRON reads it: nothing goes in without their yes.

To give yours without waiting, [your own catalog](first-extension.md#put-it-in-a-catalog) needs nobody.

## Make it ready

1. [Write it](first-extension.md), and [sign it](sign-an-extension.md) with your key.
2. Put in one folder, named after its id (`nora.words`), what everybody receives, and nothing else: `extension.toml`, what it runs, `README.md`, `LICENSE` and `extension.sig`.
3. Check it as the catalog will:

```sh
vyron --check-extension nora.words
```

It says what is to be corrected, then what the person who accepts it will look at. Sign last: any change after that shows.

## What keeps it out

- **A name that is not yours**: `vyron.`, the word VYRON, or the name of an extension already there.
- **No signature, no license, or no README.md** that says what it does.
- **A file that is not part of it**: a key, a note, a folder.
- **A character that nobody sees** and that changes how a text reads.
- **A command that fails**, never ends or takes too much memory, on a small text.
- **A module without its source**: `README.md` gives an `https://` address where it can be read and built again.
- **A version already published with other files**, older, or signed with another key.

## Propose it

Add the folder in `extensions/community/` of the [VYRON repository](https://github.com/maxlestage/VYRON), by a pull request. The checks run by themselves there. The owner then reads what it may do, its source and its service if it has one, and accepts or says why not.

Once accepted, it goes in the catalog the next time it is signed. A new version takes the same way, with the same key.

## Afterwards

An extension that turns out to be wrong is taken back from the catalog, with a reason that whoever has it can read. Say it as soon as you know, by a pull request on `extensions/withdrawn.toml`.
