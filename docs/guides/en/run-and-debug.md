# Run, test and debug

**English** · [Français](../fr/run-and-debug.md) · [Español](../es/run-and-debug.md) · [All guides](../../../README.md#guides)

## The terminal

`` Ctrl+` `` opens your shell in the folder of the project; `` Ctrl+Shift+` `` opens another one. The arrow beside `+` picks another shell. `Ctrl+Shift+5` splits the terminal, `Ctrl+F` searches its output, `Ctrl+click` on `src/main.rs:12:5` opens the file at that line.

A program that wants to write to your clipboard asks first.

## Tasks

VYRON knows what a project is made of from its files, and offers to build it, test it and start it:

- Rust (`Cargo.toml`), JavaScript and TypeScript (`package.json`, with npm, pnpm, yarn or bun), Go, Python, Rythme and Facile;
- C and C++ with CMake (its presets too, those that are for this computer), Java and Kotlin with Maven or Gradle, .NET, PHP with Composer, Ruby, Swift, Dart and Flutter, Elixir, Zig;
- a `Makefile`, a `justfile`, and last the shell scripts at the root and in `scripts` whose first line says what runs them (`#!/bin/sh`).

**The projects inside count too**: a `package.json` in `site/` or a `go.mod` in `services/api/` give their tasks, run in their folder, which is written beside the name. If the open folder has nothing to build, VYRON takes the project of the open file, or the only one it finds, or shows you the list. It looks at four levels of folders and twenty-four projects at most, and leaves out a folder that is another Git repository.

- `Ctrl+Shift+B` builds; *Run Test Task* runs the tests; *Run Task…* lists everything; *Rerun Last Task* runs the last one again.
- The tab of a task says how it ended: *Succeeded*, *Failed* or *Stopped*, with how long it ran. `Enter` opens a shell there; *Work Journal* keeps it too. With Nushell, WSL or a shell other than bash, zsh, fish, sh, ksh, PowerShell and cmd, VYRON cannot tell and shows nothing.
- Your own tasks go in `.vyron/tasks.toml`:

```toml
[[task]]
name = "serve"
command = "cargo run -- --port 8080"
group = "run"   # build, test, run or other
```

**The right version of the tools.** Before a task, tests, a build, a workflow or a debugging session in Rust, Node.js, Python or Go, VYRON reads the version the project asks for (`rust-toolchain.toml`, `.nvmrc`, `pyproject.toml`, `go.mod`…) and compares it with the one that would run. If it is not here, it says so before the failure, with the command that installs it when it knows it. Nothing is installed without your agreement; *Run anyway* holds until you close. *Tools and versions of the project* (palette) shows everything at once.

**Debug or Release** is chosen once per project, in that same window or with *Change the profile: Debug or Release*. The choice is for the tasks of Cargo, CMake, .NET, Swift and Zig; the status bar shows *Release* as long as it holds. Workflows and the debugger do not change.

**Build Center.** *Tools › Build Center* builds and shows each error: a click opens its line. A build started with `Ctrl+Shift+B` lands there too. Beside it, how long it took and what changed since the one before: new errors, errors no longer there. The last sixty are kept per project, on your computer, secrets hidden, until *Forget the history*. It reads most of the languages of the list above; when the build fails with no error it knows, it shows the last lines of the tool.

## Check everything in one gesture

*Tools › Workflows* runs several steps one after the other (format, analysis, secrets, tests, build) and stops at the first that fails. They are drawn there, linked to what they wait for; a click on one shows what it writes, and *Change* sets or links it without touching the rest of the file. The project writes them in `vyron.workflow.toml`, at its root; if it has none, the window offers you one, made from what the project already knows how to do. *Add a workflow* makes others.

```toml
format = 1

[[workflow]]
id = "verify"
name = "Check everything"

[[workflow.step]]
id = "secrets"
check = "secrets"

[[workflow.step]]
id = "tests"
task = "cargo: test"

[[workflow.step]]
id = "build"
run = "cargo build --release"
```

- A step has `run` (a command), `task` (a task of the project), `check` (a check of VYRON: `secrets` or `security`) or [`extension`](extension-checks.md) (a check of an extension). With `needs = ["tests"]`, it waits for the step named rather than for the one above.
- Steps that do not wait for the same ones run at the same time. `limit = "10m"` stops a command that lasts too long, `tries = 3` gives it three tries, `when = "failed"` or `"always"` runs it after a failure, `on = ["linux"]` keeps it for one system.
- A step with `ask = "Publish?"` waits for your agreement, and only your click gives it. With `keys = ["SHOP_TOKEN"]`, its command is given a key that you paste once: it stays in the keychain of your system, for this project, and it is masked in all that the steps write. If the command changes, VYRON shows it to you before giving it the key.
- With `start = ["save", "commit"]` in the workflow, a *Start by itself* box appears. Once checked, it starts when you save or when you commit in VYRON; never for what an agent or the workflow itself writes, nor in a folder that is not trusted. If its steps change, VYRON waits for you to check the box again.
- A step that says what it reads, `files = ["src", "*.toml"]`, is not done again while these files are the same: it is said to be “unchanged”. `makes = ["dist"]` names what it makes; if that is gone, the step runs again. `keep = ["dist"]` keeps each version of it, to compare, check or take back in *Files kept*, with its commit, its commands and its tools; *Make again to compare* says whether it comes out the same. In doubt, it is done again, and the window says why. *Redo all* runs everything.
- A step that says where it writes, `writes = ["target"]`, works sheltered: it reads the project except its private files, none of your other files, and writes only there. It reaches the Internet only with `internet = true`: download in one step, build in the next. On Windows, and with a Linux older than 6.2, there is no such wall: the step is not run, and says so.
- A step in the list shows what it wrote; a secret that was found leads to its line. With `target = "production"`, the workflow [deploys](deploy.md): VYRON first shows what goes, and remembers what is in place. After three runs, the window says how long it usually takes, then the time left, and gives hints: two steps to do together, one that fails every other time. A hint opens the settings of the step; only *Save* writes.
- A file with a mistake, or whose steps wait for each other in a circle, runs nothing: each mistake is shown with its line, and a click leads there.
- VYRON closed in the middle, or the run stopped by you: *Resume* goes on from the step that was cut, without running again what was over. If a file of the project changed since, VYRON says so. *History* shows the last fifty, with what their steps wrote; the secrets that are recognised are masked.
- If the file changed since you saw it, VYRON shows the new one and waits for you to run it again.

## Debug

1. Click in the margin (or `F9`) to put a breakpoint. A right click says when it stops: if a condition is true, from a given pass, or to write a message without stopping (`total = {total}`).
2. `F5` builds and starts the program under the debugger (lldb-dap or GDB for Rust, C and C++, debugpy for Python, Delve for Go, Rythme’s own for Rythme, Node.js for JavaScript and TypeScript). It does not wait for the symbols that the system would download from the Internet with LLDB; to have them, name their server in your `~/.lldbinit`.
3. When it stops, the *Debug* panel shows the variables, the call stack and a console; the values are also written at the end of the lines.
4. `F10`, `F11`, `Shift+F11` step over, into, out; `F6` pauses, `Shift+F5` stops.
5. A program already runs? *Debug › Attach to a Running Program* shows those of the computer, the project's first. It then stops at your breakpoints without being started again, and goes on when you stop debugging or close VYRON. What it writes stays in its terminal. Rust, C, C++, Go, Python and Node.js; Python needs GDB on Linux. If Linux refuses, VYRON gives the command that allows it.

### When the program crashes

It stops by itself where the error happened, without a breakpoint: an exception that nothing catches in Python, C++, JavaScript or TypeScript, an access to forbidden memory or a division by zero in C, a `panic!` in Rust, a `panic` in Go, an error in Rythme. The reason is written at the end of the line and at the top of the panel, and you can look at the variables.

In Python, C++, JavaScript and TypeScript, tick *Also stop on the errors the program catches* to see each error as soon as it is thrown. It takes effect at once, even while the program runs; with GDB, VYRON pauses it for a moment to do so, then lets it go on.

### Give arguments to the program

Type them in the *Arguments of…* field of the *Debug* panel, before `F5`. VYRON remembers them for each program of each project, in its own files and not in your project: do not put a password there.

- An argument with spaces goes between quotes: `--name "Nora Petit"` or `--name 'Nora Petit'`.
- A `\` stays a `\`, as in `C:\shop\prices.csv`. Write `\"` to give a quote to the program. Between quotes, double the `\` at the end: `"C:\my prices\\"`.
- Everything else arrives as it is: `*`, `$HOME` and `~` are not replaced. It is the same on Linux, macOS and Windows.

### Rust

`F5` runs the program of the package, or the example or the `src/bin` program that is open. In a file of `tests/`, and in a file with tests in a library that has no program, it runs the tests of the file, one after the other. In a package that has a program, it is the program that runs, even in a file with tests.

### Python

VYRON runs your program with the environment of the project (`.venv`, `venv` or `env`, beside the file or higher in the project), otherwise with the Python of the computer. The debugger, `debugpy`, can be installed in either; if it is missing, VYRON gives the command to type. If the environment no longer starts, for example after an update of Python, it tells you and gives the command that makes it again.

In a file of tests (`test_*.py`), `F5` runs its tests: with pytest when the project uses it, otherwise with `unittest`, which comes with Python.

The other Python programs that yours starts run normally, without stopping at the breakpoints.

### Go

`F5` builds and starts the package of the open file, when it is a program (`package main`); in a `_test.go` file, it runs the tests of the package. In a library, it asks you to open one or the other. Go and its debugger, Delve, are needed: if one is missing or too old, VYRON tells you how to install it.

### JavaScript and TypeScript

`F5` runs the open file with the Node.js of the computer, with nothing else to install. TypeScript needs Node.js 22.18 or newer, or the tool `tsx` in your project; a `.jsx` or `.tsx` file needs `tsx`, and VYRON gives the command that adds it. In a file of tests, it runs its tests with Jest, Vitest, Mocha or Node.js, as the project does. Pages open in a browser are not debugged, nor are the other programs that yours starts.

### Rythme

`F5` runs the open file with the debugger of Rythme. It runs programs, not tests: in a file that only has tests, VYRON gives the command that runs them.

## Tests

*Understand › Test Radar* runs the tests, one alone or only those that failed, shows the lines they never run and keeps their history: [the page of the tests](tests.md).

## Try, preview, measure

- *Tools › Code Playground* (`Ctrl+Alt+X`) runs a piece of code in some fifteen languages, without a project.
- *View › Live Preview* serves an HTML page that follows what you type. Hidden files (`.env`, `.git`) are never served.
- A notebook (`.ipynb`) runs its cells with the Python of the project: `Shift+Enter`.
- *Tools › Performance Observatory* (`Ctrl+Alt+E`) measures a command; *Tools › Build Flow* (`Ctrl+Alt+U`) draws a Rust build. If something else ran in the project meanwhile, they say so: those figures do not compare with others. You can close their window, or go to another project for thirty minutes at most: the status bar says when it is over.
- In the same window, the *By function* tab tells which function of your project takes the computing time, or holds the memory, and leads to the line. VYRON runs the command once, recorded by `samply` (the time) or `heaptrack` (the memory, on Linux), that you install yourself; the window gives the command. With `cargo run` or `cargo test`, it first builds apart, without touching your builds; in C or C++, build with `-g`. If Linux refuses the recording, only an administrator can allow it. Let the program finish: stopping it drops the recording.
- **Know whether you made a command slower**: *Measure 8 times*, beside *Observe*, runs it eight times in a row. Do it again after a change: VYRON says “49 % more time”, or memory, and since which commit. Below 10 %, or when chance is enough to explain it, it says nothing. *This is meant* makes the comparison start again from there. *As the code changes* shows each state measured; all of it stays on your computer, from one session to the next, and needs a Git repository.
