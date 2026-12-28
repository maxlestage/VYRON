# Your first extension

**English** · [Français](../fr/first-extension.md) · [Español](../es/first-extension.md) · [All guides](../../../README.md#guides)

From an empty folder to an extension installed, in five commands in a terminal. What else an extension can do is in [Write an extension](write-an-extension.md).

## Where the command is

`vyron` is the program of VYRON itself. If the terminal does not find it, give its whole path: on macOS, `/Applications/VYRON.app/Contents/MacOS/vyron`; elsewhere, the file `vyron` (`vyron.exe`) of the folder you put it in.

On Windows, a program with a window writes nothing in the command prompt. Add `2>&1 | more` at the end of each command to read what it says.

## Create it

```sh
vyron --new-extension my-words
```

VYRON writes two files in a new folder, and nothing if something is there already. The extension works as it is:

- `extension.toml` says what it is, its commands and its permissions. First change `id`, `name` and `author`: `id` must be yours alone, as `nora.words`.
- `main.ry` is its program, in Rythme. There is nothing more to install.

To start in Rust, `vyron --new-rust-extension my-words`. You then need [Rust](https://rustup.rs) 1.100 or later, and once `rustup target add wasm32-unknown-unknown`. The SDK comes from the repository of VYRON, on GitHub. In Go, `vyron --new-go-extension my-words`: see [An extension in Go](extension-in-go.md).

## Build and check it

```sh
vyron --build-extension my-words
```

The extension is read as if VYRON installed it: its permissions and its commands are shown, or the error, with its line. In Rust and in Go, it is built first, and its module is put in its place, `extension.wasm`.

## Try it

```sh
vyron --try-extension my-words capitals names.txt
```

The command `capitals` is given the text of the file, all of it selected. The project is the folder you are in.

- Its answer is shown; **the file is not changed**. To keep it, add `> other.txt`.
- Its messages, its log, the problems it finds and what its panel shows come beside, on the error output.
- What it keeps is erased at the end, and nothing leaves for its service: these two are tried in VYRON.
- It is given the language of your system, as if the interface were in it.
- Without a command, VYRON shows those it has. Without a file, it is given no text.

The limits are those of VYRON, and a command that fails gives a code other than 0: a script or a CI can try your extension.

## Sign it

```sh
vyron --new-extension-key ~/nora.key
vyron --sign-extension my-words ~/nora.key
```

The key is made only once, and the signature last: after a change, `--build-extension` says it is to be made again. [Sign an extension](sign-an-extension.md) says why, and how to keep the key.

## Install it

In VYRON, *Extensions*, then *Install from a folder…* and the folder `my-words`. VYRON asks you to agree to its permissions, and its commands are in the palette. To give it away, give `extension.toml`, the program (`main.ry` or `extension.wasm`), `extension.sig`, and a `README.md` if you like: its card shows it.
