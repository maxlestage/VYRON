# Sign an extension

**English** · [Français](../fr/sign-an-extension.md) · [Español](../es/sign-an-extension.md) · [All guides](../../../README.md#guides)

To begin: [Write an extension](write-an-extension.md).

Signing an extension lets VYRON recognise what comes next. Once someone has installed a version signed with your key, only your key can update it: nobody else can give theirs under the same name.

## Your key, only once

```sh
vyron --new-extension-key ~/nora.key
```

VYRON writes the key in this file, which only you can read on Linux and macOS, and prints five groups of four signs, such as `7C1E 09AB 52F0 D3E8 4B66`. Publish these signs beside your extension: they are what others will compare.

- **Never give the file away**, and do not put it in a repository. Whoever has it can sign in your place. VYRON refuses to write it in the folder of an extension, or over a file that exists.
- **Keep a copy.** VYRON cannot make it again. Without it, you start over with another key, and each person has to uninstall the extension before taking what comes next.

## Sign

```sh
vyron --sign-extension my-extension ~/nora.key
```

VYRON reads the extension as if to install it, and writes `extension.sig` beside `extension.toml`. Give this file with the others. Do it last: one sign changed afterwards, and the extension is refused.

## Put it in a catalog

```sh
vyron --publish-extension my-extension my-catalog
```

The folder `my-catalog` goes on a website as it is: it is added in VYRON [by its address](extensions.md#the-catalog-of-somebody-else). A version once published does not change, and the next one asks for the same key. From an empty folder to the catalog: [Your first extension](first-extension.md).

You found a fault in it, and the next one is not ready? Take it back, with the reason:

```sh
vyron --withdraw-extension nora.list my-catalog "It forgets the last line."
```

Whoever has this version, or one before, reads it in VYRON; a later version is published as usual.

## What the person who installs it sees

- **The first time**, the window says *Signed with the key…*, with the signs to compare. VYRON does not know who you are: the author's name is the one the extension gives itself, only the key is sure.
- **Without a signature**, it says *Not signed*, and that nothing says who made it. It can be installed all the same.
- **An update signed with the same key** is installed without another question, unless it asks for one more right.
- **An update signed with another key, or no longer signed, is refused**, and nothing changes. To take it all the same, the one that is there has to be uninstalled first, with what it keeps.
- **A file changed since the signature** has it refused too, even for a first install.

What comes with VYRON, or from its online catalog, is signed by VYRON: its card says *Provided by VYRON*, and nothing else can take its place.

## What it does not say

- A signature says whom an extension comes from, not that it is good: its permissions and the sandbox limit it in the same way.
- An old version signed with the same key can replace a newer one, from a folder.
- An extension installed without a signature can be replaced by any other of the same name; if that one is signed, its key is shown first.

## The file

`extension.sig` is a TOML text, with `format = 1`, the public key `key` and the signature `signature` (Ed25519, in base64). What is signed is the line `VYRON extension`, then a line for each file, its SHA-256 in hexadecimal, a space and its name: `extension.toml`, the code (`extension.wasm` or `main.ry`) and `README.md` when there is one. Another tool can therefore make it or check it.
