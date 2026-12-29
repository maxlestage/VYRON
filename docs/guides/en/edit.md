# Edit code

**English** · [Français](../fr/edit.md) · [Español](../es/edit.md) · [All guides](../../../README.md#guides)

## Several carets

- `Ctrl+D` selects the word, then adds a caret at its next occurrence; `Ctrl+Shift+L` takes them all.
- `Alt+click` adds a caret; `Ctrl+Alt+↑` and `Ctrl+Alt+↓` add one above or below.
- `Alt+Shift+drag` selects a column; `Shift+Alt+I` puts a caret at the end of each selected line.
- `Escape` goes back to one caret; `Ctrl+U` undoes the last caret move.

Whatever you type happens at every caret, and one undo takes it back. The *Selection* menu gathers it all.

## Lines

| Key | What it does |
| --- | --- |
| `Ctrl+/` | comment or uncomment, in the language of the file |
| `Alt+↑`, `Alt+↓` | move the line |
| `Alt+Shift+↑`, `Alt+Shift+↓` | copy the line up or down |
| `Ctrl+Shift+D`, `Ctrl+Shift+K` | duplicate, delete the line |
| `Ctrl+Enter`, `Ctrl+Shift+Enter` | open a line below, above |
| `Alt+Shift+→` | expand the selection: word, string, brackets, block |

## Transform text

The *Edit › Transform* menu (and the palette) works on the selection, or on the whole file or the word at the caret: sort lines, remove duplicates, join or split lines, change the case (`snake_case`, `camelCase`…), align on `=`, sort or align CSV columns, encode or decode, escape a string, calculate `12*3+4`, insert a UUID or a date, toggle `true` and `false`.

## Write less

- **Snippets**: a prefix then `Tab` (`fn`, `test`, `for`…). Your own go in `snippets/` beside the settings, or in `.vyron/snippets/` for the team.
- **Emmet** in HTML and CSS: `ul>li.item$*3` then `Tab`.
- **Tags** close by themselves in HTML, XML and JSX.
- `Ctrl+Shift+Alt+R` records a macro, `Ctrl+Shift+Alt+P` plays it again. *Edit › Keep Macro as a Command* makes it [one of your commands](settings.md).
- `Ctrl+Shift+Alt+V` pastes from the history of the last 30 copies.

## Read the code

- `Alt+Z` wraps long lines.
- `Ctrl+Shift+[` and `Ctrl+Shift+]` fold and unfold a block; *Edit › Folding* folds by level.
- `Ctrl+\` splits the editor; `Ctrl+Alt+Z` leaves only the code (Focus Mode).
- The strip at the right edge shows the changes, the matches and the errors of the whole file.

## Files that are not text

Pictures open in an image viewer, binary files in a hex viewer, notebooks (`.ipynb`) as cells. A file in another encoding than UTF-8 is read and saved in its own; a click on the encoding or on `LF`/`CRLF` in the status bar changes it.
