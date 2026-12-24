# Languages and language servers

**English** · [Français](../fr/languages.md) · [Español](../es/languages.md) · [All guides](../../../README.md#guides)

VYRON colours 77 languages by itself, from Rust, Python and TypeScript to SQL, Dockerfile, GDScript and WGSL. JSON is read without any server: mistakes are explained, `Shift+Alt+F` formats it.

## Language servers

A language server reads your code as the compiler does. VYRON starts one per project when you open a file: rust-analyzer, Pyright, gopls, the server of Rythme, clangd, typescript-language-server and those of some sixty languages.

**Missing one?** A banner says so and offers **Install**: the command for your computer runs in the terminal, and the server starts when it is there. *Later* silences it.

In Python, Pyright reads what is installed in the environment of the project (`.venv`, `venv` or `env`).

## What it gives

- Errors as you type, listed in *Problems* (`Ctrl+Shift+M`); `F8` goes to the next one.
- Suggestions (`Ctrl+Space`) and the signature of the call.
- `Ctrl+.` offers fixes: import a name, extract a function…
- `F2` renames everywhere; renaming a file in the explorer updates its imports.
- `Shift+Alt+F` formats (or at each save: *Format on save*); `Shift+Alt+O` organizes imports. The server of Python does not format: once `ruff` is installed (in the environment of the project or on the computer), VYRON uses it. For shell scripts, ShellCheck finds the mistakes and `shfmt` formats: VYRON says which one is missing and how to install it.
- Grey hints in the text (types, parameter names) and, at the end of the line of a `main` or a test, what runs it.
- `F12`, `Shift+F12`, `Ctrl+F12`, `Shift+Alt+H` go to the definition, the uses, the implementations, the calls.

Each of them can be turned off in the preferences (`editor.inlay_hints`, `editor.code_lens`…).

## Without a server

In Rust, Rythme, Go and Python, VYRON itself offers to run the program or a test, at the end of its line; a script whose first line says what runs it (`#!/bin/sh`, `#!/usr/bin/env python3`…) runs from that line.

Words of the open files are suggested, paths are completed in strings and links, and a file dropped with `Shift` held is written as the language wants it (`<img src="…">`, `import … from "…"`).
