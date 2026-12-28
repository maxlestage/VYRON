# Show a panel from an extension

**English** · [Français](../fr/extension-panels.md) · [Español](../es/extension-panels.md) · [All guides](../../../README.md#guides)

To begin: [Write an extension](write-an-extension.md).

An extension can show a panel to the right of the code: a list, a form, what it found. It says what is in it, and VYRON draws it: it follows your theme, your size of text and your keyboard, and always has the name of the extension above it. An extension can choose neither a colour nor an icon, nor open a window: its panel cannot pass for a question of VYRON.

## An example

A list of things to do, kept for each project. Its `extension.toml` says `api = "1.4"`, asks for the permission `panel`, and names in `panel` the command that describes it. With `palette = false`, a command runs from the panel only:

```toml
id = "nora.todo"
name = "To do"
version = "1.0.0"
author = "Nora Petit"
api = "1.4"
main = "main.ry"
permissions = ["panel", "storage"]
panel = "show"

[[commands]]
id = "show"
title = "Show what is to be done"

[[commands]]
id = "add"
title = "Add"
palette = false

[[commands]]
id = "done"
title = "Done"
palette = false
```

And its `main.ry`, in Rythme:

```rythme
fn run(cx)
  before = lines(unwrap_or(cx.kept_here("list") ""))
  what = trim(cx.field("what"))
  now = match cx.command
    "add" if what != "" -> push(before what)
    "done" -> filter(before fn(one) = one != cx.pressed)
    _ -> before
  end
  if now != before then cx.keep_here("list" join(now "\n"))? else ()
  rows = map(now fn(one) = {row: one detail: "Click it once done" runs: "done" with: one})
  form = [
    {field: "what" label: "What is to be done" value: "" runs: "add"}
    {button: "Add" runs: "add"}
  ]
  {panel: {title: "{len(now)} to do" items: form + rows}}
end
```

*Install from a folder*, then run *Show what is to be done* from the palette, or *See its panel* in its card.

## What is in it

`run` gives `{panel: {title: … items: […]}}`, with `replace` and `notify` too if it wants. `items` goes from top to bottom; each is a text, or a record named by its first field:

- `"a text"` or `{text: … tone: …}`: `tone` is `"quiet"`, `"good"` or `"warning"`;
- `{heading: …}`, a title, and `{line: true}`, a line across;
- `{button: "Add" runs: "add" with: "…"}`: a click runs this command of the extension, and `cx.pressed` is what `with` says;
- `{row: "Milk" detail: "2 litres" runs: … with: …}`: a row of a list, which a click may run; or `{row: … opens: "src/till.py" line: 12}`, which opens this file of the project;
- `{field: "what" label: … value: … runs: …}`: a field to type in; Enter runs `runs`;
- `{check: "all" label: … on: true}`, a box to tick, and `{choice: "shop" label: … of: ["Here" "There"] value: …}`, a choice.

`cx.field("what")` is what a field holds, `"true"` or `"false"` for a box, empty when the command was not run from the panel. What the person typed stays, unless a command run from the panel gives a `value`: `""` empties the field.

## When it changes

- **In view**: when the person runs a command that gives a panel. One that [runs by itself](write-an-extension.md#running-by-itself) only describes again the panel that is there.
- **One command at a time**: its buttons wait while it works. A command that fails changes nothing of the panel, and says why.
- **Another language**: the command named by `panel` is run again; `cx.locale` says which.
- **Another project**: the panels are closed. Uninstalling the extension, or turning it off, closes its own.

## In Rust, and in another language

`panel::Panel` of the SDK describes it, `panel::field` and `panel::pressed` read it, with `extension_for!("1.4", run)`:

```rust
let what = field("what").unwrap_or_default();
Panel::titled("To do")
    .field("what", "What is to be done", Some(""), Some("add"))
    .button("Add", "add", "")
    .row(Row::new(&what).runs("done", &what))
    .show()
```

A module written without the SDK imports from `vyron` `panel_show(ptr, len) -> i64`, given the panel in JSON, with the same names as above; `panel_field(ptr, len) -> i64` and `panel_pressed() -> i64`, which answer as `read_file`: −1 without the permission, −2 for nothing, −3 for a panel that is too large. There is room for 1,000 items and 512 KiB; a text longer than 2,000 characters is cut.
