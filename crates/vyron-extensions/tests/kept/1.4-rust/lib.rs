//! Built with the SDK of API 1.4, the day it was the last one.

use vyron_extension::panel::{self, Panel, Row, Tone};
use vyron_extension::{Context, Reply};

fn run(cx: Context) -> Reply {
    let shown = Panel::titled("Four things")
        .heading("What there is")
        .text("A text")
        .said(Tone::Warning, "Mind this")
        .line()
        .field("what", "What", Some("milk"), Some("add"))
        .check("all", "All of it", Some(true))
        .choice("shop", "Shop", &["Here", "There"], Some("There"))
        .button("Add", "add", "from the button")
        .row(Row::new("Milk").detail("2 litres").runs("add", "milk"))
        .row(Row::new("Notes").opens("notes.md", 1))
        .show();
    let field = panel::field("what");
    let pressed = panel::pressed();
    Reply::notify(format!(
        "{} · {field:?} · {pressed:?} · {shown:?}",
        cx.command
    ))
}

vyron_extension::extension_for!("1.4", run);
