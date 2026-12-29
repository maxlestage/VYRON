# An extension as a step of a workflow

**English** · [Français](../fr/extension-checks.md) · [Español](../es/extension-checks.md) · [All guides](../../../README.md#guides)

To begin: [Write an extension](write-an-extension.md), and [the workflows](run-and-debug.md).

A check that you wrote as an extension can be a step of `vyron.workflow.toml`. It looks at the files the step names and says what is wrong; the step then fails, shows each place, and what comes after waits.

## An example

It finds the `TODO`s that do not say whose they are. Its `extension.toml`:

```toml
id = "nora.todos"
name = "Todos"
version = "1.0.0"
author = "Nora Petit"
api = "1.5"
main = "main.ry"
permissions = ["editor.read"]

[[commands]]
id = "check"
title = "Find the TODOs that name nobody"
```

And its `main.ry`:

```rythme
fn is_lonely(line) = contains(line "TODO") and not contains(line "TODO(")

fn run(cx)
  numbered = enumerate(lines(cx.text))
  lonely = filter(numbered fn(one) = is_lonely(one[1]))
  {problems: map(lonely fn(one) = {line: one[0] + 1 text: "This TODO names nobody"})}
end
```

*Install from a folder*, then add the step: by hand as here, or from the window of the workflows with *Change*, then *A command of an extension*.

```toml
format = 1

[[workflow]]
id = "ready"
name = "Ready to send"

[[workflow.step]]
id = "todos"
name = "Each TODO has a name"
extension = "nora.todos/check"
files = ["src", "!src/old"]

[[workflow.step]]
id = "tests"
run = "python -m unittest"
```

`extension` says the extension, `/`, then the command.

## What it is given

- **With `files`**: the command runs once for each file, one after the other. It is given the file as if it were open and wholly selected (`cx.text`, `cx.selection`, `cx.path`, `cx.language`), which needs `editor.read`. 5,000 files at most.
- **Without `files`**: it runs once, with no document. With `project.read`, it reads what it needs itself with `cx.file`.
- **Left aside**, and said in what the step wrote: the private files (`.env`, keys), what is not text, and files over 4 MiB. When none can be given, the step fails: it never passes without having looked.

## What it answers

`problems` is a list of `{line: … text: …}`, with `file: "src/till.py"` for another file than the one given. Nothing to say: the step passes. There is room for 200 for a command.

- `Err("why")` is a problem too, that of the file given.
- A `replace` that differs from the text becomes “would change this file”: a command that formats is thus a check. **Nothing is ever written** in the project.
- `notify` and what it prints are in the output of the step. A panel is ignored.

Run from the palette, or by itself with `on = ["save"]`, the same command underlines these places in the text and adds them to the *Problems* tab, under its name. Run again, it replaces what it said of the document; closing it takes that away.

## The exact place, and how serious

With `api = "1.9"`, a problem may also say its characters and how serious it is:

```rythme
{line: 12 from: 5 to: 9 kind: "error" text: "This TODO names nobody"}
```

- `from` is the first character, counted from 1, `to` the one after the last. Without them, the whole line is underlined.
- `kind` is `"error"`, `"warning"` (when nothing is said) or `"info"`. A step fails for the first two; an information is only written in its output.

## All the files of the project

`cx.files()` gives the paths of the files of the project, in a `Result`, as `cx.file` takes them. It needs `project.read` and `api = "1.9"`. 20,000 at most, without those your settings leave out nor those that keep secrets.

## Like the other steps

- It is drawn, waits, stops and is resumed. *Stop* cuts it between two files.
- With `files`, it is not done again when neither these files nor the extension changed. An extension that reads the project (`project.read`) or keeps data (`storage`) always runs again: what it answers may depend on something else.
- **No more rights**: those you agreed to when you installed it, a tenth of a second of work and 3 s for each file. The file of the project installs nothing: when the extension is missing or turned off, the step says so and stops. Install it, then *Resume*.
- `keys`, `makes`, `keep`, `writes`, `limit` and `tries` only go with a command.

## In Rust, and in another language

`problem(line, text)` and `problem_in(path, line, text)` of the SDK, with `extension_for!("1.5", run)`:

```rust
for (at, line) in cx.text.unwrap_or_default().lines().enumerate() {
    if line.contains("TODO") && !line.contains("TODO(") {
        problem(at as u32 + 1, "This TODO names nobody");
    }
}
```

A module written without the SDK imports from `vyron` `problem(ptr, len, line, ptr, len)`: the path, empty for the file given, the line from 1, and the text, of 1,000 bytes at most.

For the exact place, with `extension_for!("1.9", run)`: `problem_at(&Found { line, from, to, kind: Kind::Error, what, path: "" })`, and `files()`. In Go, `vyron.ProblemAt(vyron.Found{…})` and `vyron.Files()`. Without an SDK, `problem_at(ptr, len, line, from, to, kind, ptr, len)`, where `kind` is 1 for an error, 2 for a warning, 3 for an information, and `list_files() -> i64`, a path each line.
