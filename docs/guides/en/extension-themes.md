# An extension that brings themes

**English** · [Français](../fr/extension-themes.md) · [Español](../es/extension-themes.md) · [All the guides](../../../README.md#guides)

An extension may bring color themes. One that brings nothing else has no program: a single file is enough, and nothing runs.

## An example

A folder, with this `extension.toml` alone:

```toml
id = "nora.nine-themes"
name = "Two evenings"
version = "1.0.0"
author = "Nora Petit"
api = "1.9"

[[themes]]
name = "Evening"
kind = "dark"
extends = "VYRON Dark"

[themes.colors]
background = "#101418"
accent = "#ffb454"

[themes.syntax]
keyword = "#ffb454"

[[themes]]
name = "Late evening"
extends = "Evening"
colors = { background = "#000000" }
```

*Install from a folder*, in the Extensions view, then *Settings*, *Theme*: both are in the list, with the others.

## What a theme writes

- `name`: its name in the list, of 1 to 60 characters.
- `extends`: the theme it takes from all it does not say. It may be one of VYRON, or another of the extension, written before it.
- `kind`: `"dark"` or `"light"`; without it, that of the theme it extends.
- `colors` and `syntax`: the colors of the interface and of the code, written `#rrggbb`. The names are those of [the themes of VYRON](../../../themes/vyron-dark.toml).

An unknown name of a color, or a color that is badly written, stops the installation, which says which one. 20 themes at most in an extension.

## With commands too

`[[themes]]` are written in any extension, beside its commands, with `api = "1.9"`. They need no permission.

## What the person sees

- Before the installation, VYRON shows the names of the themes. It does not change the one that is chosen.
- No theme takes the place of another: when the name is taken, that of the extension comes after it, as "Evening (Two evenings)".
- Once the extension is turned off or removed, its themes go. If one of them was chosen, VYRON takes its own; the choice stays in the settings, and comes back with the extension.
- It is [signed](sign-an-extension.md), published and updated as the others are.
