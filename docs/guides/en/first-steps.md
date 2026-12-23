# First steps

**English** · [Français](../fr/first-steps.md) · [Español](../es/first-steps.md) · [All guides](../../../README.md#guides)

## Open a project

The welcome screen opens a folder, a file or a new file, and lists the recent folders. You can also drop a folder or files on the window. *File › Open Recent…* (`Ctrl+Shift+Alt+O`) finds a folder or one of the last 20 files.

The next launch picks up where you left off: the folder, its tabs, each caret, the split editor and the terminals. *Pick up where you left off*, in the preferences, turns it off.

A folder never opened in VYRON opens in **restricted mode**: you read and edit its files, but nothing it holds runs (not Git, not the language servers, not its tasks, its tests, its builds or its notebooks, not the debugger, not Neovim, not a command of the agent), since a booby-trapped repository can start a program as soon as its status is read.

Test Radar, Build Flow, the Performance Observatory, the Code Playground, the live preview and the studios wait too, and say so. The terminal stays yours: what you type in it runs. The banner of the explorer says so; *Trust This Folder* starts everything and remembers it, for the folder and what it holds. The folders you had opened before this version stay trusted, but a project you used only thanks to the trust in a folder that groups several asks once for itself.

A folder that groups projects (`~/dev`, your home folder, a drive) does not answer for them: even once it is trusted, each project in it asks for your trust the first time you open it. While such a folder is open, a file of a project not trusted yet can be read and edited, but nothing of that project runs. A project does answer for all it holds, submodules and packages included: what makes one is its repository, or the file its tools look for (`Cargo.toml`, `package.json`, `Makefile`, `*.sln`…).

## Three keys to remember

- `Ctrl+Shift+P`: the command palette. Every command is there, the last 8 used first.
- `Ctrl+P`: go to a file by a few letters of its name.
- `F1`: the guide inside VYRON, topic by topic, with a *Try it* button on each line.

On macOS, `Cmd` takes the place of `Ctrl`.

## Files and tabs

- The explorer (`Ctrl+Shift+E`) makes, renames, moves (drag), copies and deletes files; a right click shows everything.
- One click opens a file in a preview tab (its name in italics) that the next one replaces; a double click or an edit keeps it.
- `Ctrl+Tab` goes back to the tab used before; `Alt+1`…`Alt+9` show a tab by its place.
- `Ctrl+Shift+T` reopens the last tab closed, in its place; *Reopen a Closed Tab…* lists them.
- A right click on a tab pins it, or closes the others, those to the right, the saved ones.

## Saving

`Ctrl+S` saves; VYRON never leaves half a file on the disk. *File › Auto Save* saves a moment after the last change. If VYRON quits with unsaved changes, they come back at the next launch, still unsaved.

## Next

- [Edit code](edit.md) and [find your way](find.md) in a project.
- [Settings, themes and comfort](settings.md).
