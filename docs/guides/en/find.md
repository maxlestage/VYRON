# Find your way

**English** · [Français](../fr/find.md) · [Español](../es/find.md) · [All guides](../../../README.md#guides)

## Files and lines

- `Ctrl+P`: a file by a few letters of its name.
- `Ctrl+G`: a line (`120`, or `120:8` for the column).
- `Ctrl+Shift+Alt+O`: a recent folder or file.
- A click on the path above the editor lists the folder; a click on a file opens it.

## Symbols

- `Ctrl+R`: a function or a type of the file.
- `Ctrl+T`: a symbol of the whole project (with a language server).
- *View › Show Outline*: the symbols of the file as a tree, the one of the caret lit.

## Search

- `Ctrl+F` finds in the file, `Ctrl+Alt+F` replaces. Options: case, whole word, regular expression (`fn (\w+)` → `pub fn $1`). *Replace all* is one undo.
- `Ctrl+Shift+F` finds in the whole project; `…` shows the files to include or exclude (`src/**/*.rs`).
- `Ctrl+Shift+H` replaces in the project; each change shows before it is made.
- `↑` in a search field brings back the last searches.

## Jump and come back

| Key | Where |
| --- | --- |
| `F12`, `Ctrl+click` | the definition |
| `Alt+F12` | the definition, in a card under the line |
| `Shift+F12` | every use |
| `Alt+←`, `Alt+→` | back and forward |
| `Ctrl+Shift+Backspace` | the last place you changed |
| `F8` | the next problem |
| `Ctrl+F2`, `Shift+F2` | set a bookmark, go to the next one |

The definitions, uses and symbols come from the [language servers](languages.md).
