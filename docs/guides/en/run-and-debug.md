# Run, test and debug

**English** · [Français](../fr/run-and-debug.md) · [Español](../es/run-and-debug.md) · [All guides](../../../README.md#guides)

## The terminal

`` Ctrl+` `` opens your shell in the folder of the project; `` Ctrl+Shift+` `` opens another one. The arrow beside `+` picks another shell. `Ctrl+Shift+5` splits the terminal, `Ctrl+F` searches its output, `Ctrl+click` on `src/main.rs:12:5` opens the file at that line.

A program that wants to write to your clipboard asks first.

## Tasks

VYRON finds what the project knows how to do: `Cargo.toml`, the scripts of `package.json`, a `Makefile`, a `justfile`, `go.mod`, `rythme.toml`, a Facile application (`app.ry`).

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
2. `F5` builds and starts the program under the debugger (lldb-dap or GDB for Rust, C and C++, debugpy for Python, Rythme’s own for Rythme).
3. When it stops, the *Debug* panel shows the variables, the call stack and a console; the values are also written at the end of the lines.
4. `F10`, `F11`, `Shift+F11` step over, into, out; `F6` pauses, `Shift+F5` stops.

## Tests

*Understand › Test Radar* (`Ctrl+Alt+Q`) runs the tests and keeps their history: the test that just broke, the flaky ones, the slowest.

## Try, preview, measure

- *Tools › Code Playground* (`Ctrl+Alt+X`) runs a piece of code in some fifteen languages, without a project.
- *View › Live Preview* serves an HTML page that follows what you type. Hidden files (`.env`, `.git`) are never served.
- A notebook (`.ipynb`) runs its cells with the Python of the project: `Shift+Enter`.
- *Tools › Performance Observatory* (`Ctrl+Alt+E`) measures a command; *Tools › Build Flow* (`Ctrl+Alt+U`) draws a Rust build.
