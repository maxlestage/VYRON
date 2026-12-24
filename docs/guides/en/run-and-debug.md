# Run, test and debug

**English** · [Français](../fr/run-and-debug.md) · [Español](../es/run-and-debug.md) · [All guides](../../../README.md#guides)

## The terminal

`` Ctrl+` `` opens your shell in the folder of the project; `` Ctrl+Shift+` `` opens another one. The arrow beside `+` picks another shell. `Ctrl+Shift+5` splits the terminal, `Ctrl+F` searches its output, `Ctrl+click` on `src/main.rs:12:5` opens the file at that line.

A program that wants to write to your clipboard asks first.

## Tasks

VYRON finds what the project knows how to do: `Cargo.toml`, the scripts of `package.json`, a `Makefile`, a `justfile`, `go.mod`, a Python project (`pyproject.toml`, `requirements.txt`, `manage.py`…), `rythme.toml`, a Facile application (`app.ry`).

- `Ctrl+Shift+B` builds; *Run Test Task* runs the tests; *Run Task…* lists everything; *Rerun Last Task* runs the last one again.
- Your own tasks go in `.vyron/tasks.toml`:

```toml
[[task]]
name = "serve"
command = "cargo run -- --port 8080"
group = "run"   # build, test, run or other
```

## Debug

1. Click in the margin (or `F9`) to put a breakpoint.
2. `F5` builds and starts the program under the debugger (lldb-dap or GDB for Rust, C and C++, debugpy for Python, Delve for Go, Rythme’s own for Rythme).
3. When it stops, the *Debug* panel shows the variables, the call stack and a console; the values are also written at the end of the lines.
4. `F10`, `F11`, `Shift+F11` step over, into, out; `F6` pauses, `Shift+F5` stops.

### When the program crashes

It stops by itself where the error happened, without a breakpoint: an exception that nothing catches in Python or C++, an access to forbidden memory or a division by zero in C, a `panic!` in Rust, a `panic` in Go, an error in Rythme. The reason is written at the end of the line and at the top of the panel, and you can look at the variables.

In Python and C++, tick *Also stop on the errors the program catches* to see each error as soon as it is thrown. It takes effect at once, even while the program runs; with GDB, VYRON pauses it for a moment to do so, then lets it go on.

### Give arguments to the program

Type them in the *Arguments of…* field of the *Debug* panel, before `F5`. VYRON remembers them for each program of each project, in its own files and not in your project: do not put a password there.

- An argument with spaces goes between quotes: `--name "Nora Petit"` or `--name 'Nora Petit'`.
- A `\` stays a `\`, as in `C:\shop\prices.csv`. Write `\"` to give a quote to the program. Between quotes, double the `\` at the end: `"C:\my prices\\"`.
- Everything else arrives as it is: `*`, `$HOME` and `~` are not replaced. It is the same on Linux, macOS and Windows.

### Python

VYRON runs your program with the environment of the project (`.venv`, `venv` or `env`, beside the file or higher in the project), otherwise with the Python of the computer. The debugger, `debugpy`, can be installed in either; if it is missing, VYRON gives the command to type. If the environment no longer starts, for example after an update of Python, it tells you and gives the command that makes it again.

The other Python programs that yours starts run normally, without stopping at the breakpoints.

### Go

`F5` builds and starts the package of the open file, when it is a program (`package main`); in a `_test.go` file, it runs the tests of the package. In a library, it asks you to open one or the other. Go and its debugger, Delve, are needed: if one is missing or too old, VYRON tells you how to install it.

## Tests

*Understand › Test Radar* (`Ctrl+Alt+Q`) runs the tests and keeps their history: the test that just broke, the flaky ones, the slowest. In Python, it uses pytest and the environment of the project; in Go, `go test`.

For a single test of Python or Go, click *Run the test* at the end of its line: it runs in the terminal.

## Try, preview, measure

- *Tools › Code Playground* (`Ctrl+Alt+X`) runs a piece of code in some fifteen languages, without a project.
- *View › Live Preview* serves an HTML page that follows what you type. Hidden files (`.env`, `.git`) are never served.
- A notebook (`.ipynb`) runs its cells with the Python of the project: `Shift+Enter`.
- *Tools › Performance Observatory* (`Ctrl+Alt+E`) measures a command; *Tools › Build Flow* (`Ctrl+Alt+U`) draws a Rust build.
