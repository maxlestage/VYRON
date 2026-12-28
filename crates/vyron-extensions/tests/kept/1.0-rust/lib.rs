//! Built with the SDK of API 1.0, the day it was the last one.

use vyron_extension::{Context, Reply, log, read_file};

fn run(cx: Context) -> Reply {
    match cx.command.as_str() {
        "upper" => Reply::replace(cx.selection_or_text().to_uppercase()).and_notify("Done"),
        "where" => {
            log(&format!("asked in {}", cx.locale));
            Reply::notify(format!(
                "{} · {} · {:?} · {:?}",
                cx.language, cx.locale, cx.path, cx.text
            ))
        }
        "files" => Reply::notify(format!(
            "{:?} · {} · {}",
            read_file("notes.md"),
            read_file("none.md").is_err(),
            read_file("../out.md").is_err()
        )),
        _ => Reply::nothing(),
    }
}

vyron_extension::extension!(run);
