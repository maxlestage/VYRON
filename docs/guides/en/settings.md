# Settings, themes and comfort

**English** · [Français](../fr/settings.md) · [Español](../es/settings.md) · [All guides](../../../README.md#guides)

## Settings

`Ctrl+,` opens the preferences, with a search; each setting shows its key. Everything is also in `config.toml`, which keeps only what differs from the defaults: delete it to go back to them all. A project can have its own in `.vyron/settings.toml`, but it never chooses the programs VYRON starts, where the assistant sends code, the keyboard shortcuts nor the updates.

What VYRON does not know in `config.toml`, such as a setting of a newer version, stays there when you change another one. So do your comments: only the lines of the settings changed are written again.

`.editorconfig` files are followed, before the preferences.

## Language

The interface speaks French, English and Spanish: one click on the language in the status bar or the welcome screen.

## Themes

35 themes, dark and light, chosen from the welcome screen or the preferences: VYRON's own, Ayu and Dracula. Each one can change any of its 37 colours of code in its `[syntax]` table. A test checks that every colour can be read on its background.

VYRON can follow the light or dark theme of the system: *Preferences › Appearance › Follow the System* (`appearance.follow_system`). You then keep one theme for each. Choosing a theme of the other kind stops following. On Linux, the desktop answers; when it says nothing, the chosen theme stays.

The terminal may wear another theme than VYRON: the paint can in its bar opens a gallery of 33 well-known palettes (Dracula, Nord, Catppuccin, Solarized…) and of every theme of VYRON, yours included. The choice applies at once to the terminals open; *Same as VYRON* goes back (`terminal.theme`). A text that would be lost in its background, as the start of some prompts on a light theme, is made readable.

The font of the editor (`appearance.editor_font`), the height of lines, rulers, relative numbers, the caret style and the minimap are in the preferences too. `Ctrl+wheel` zooms the text of the editor.

## Comfort

- VYRON proposes a break every 50 minutes, and every 20 minutes to look away for 20 seconds (*Preferences › Comfort*).
- `Ctrl+Alt+Z` leaves only the code.
- A long work ends, or an agent waits for your answer, while you are in another window: VYRON calls you back by the task bar or the Dock by its title, and by a notification. It only holds the name of the project, and goes once you are back; macOS keeps it in its list and signs it “Script Editor”, as VYRON does not have the signature of Apple yet. *Preferences › Comfort › Call me back when I am elsewhere* (`comfort.call_back`) stops it.
- **Contraste** is the theme with the strongest contrast; **Prisme** keeps colours apart for colour-blind eyes.
- *Preferences › Appearance › Reduce Motion* (`appearance.reduce_motion`) puts what moves in its place at once: panels, scrolling, caret.
- `Tab` goes from one button to the next: an outline shows where the keyboard is, and the page scrolls to it. `Enter` presses it. In the editor and the terminal, `Tab` writes: `Ctrl+F6` leaves them, and goes from one area of the window to the next; `Ctrl+Shift+F6` goes back.
- A screen reader reads the text of the editor, the line of the caret and what is selected, and can move the caret. In a long file, it is given the lines around the caret.

## Shortcuts

*Help › Every Keyboard Shortcut* lists them all, searchable by name or key. The preferences change them, or the `[keybindings]` table of `config.toml`: `"editor.rename" = "Mod+R"` (`Mod` is `Cmd` on macOS, `Ctrl` elsewhere).

## Your commands

What you do again and again becomes a command of your own, with a name and, if you like, a shortcut. *Edit › Your Commands* shows, makes and changes them; you have no file to write.

- The steps are done one after the other: a command of VYRON or of an extension, a task of the project, keys, a text. For example: format, save, run the tests.
- A recorded macro becomes a command: *Edit › Keep Macro as a Command* opens its steps, to read again before you keep them.
- Run it with its shortcut, the palette or the window. The status bar says what it waits for; a click stops it.
- A step that fails stops the rest, and VYRON says which one and why. It waits for the end of a formatting, a save, a task or an extension; other work goes on by itself.
- A step that opens a window or asks something stops the rest too: the answer is yours. A task only runs in a folder you trust.
- Your commands stay in your settings: a project cannot add any.
