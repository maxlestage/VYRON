//! Built with the SDK of API 1.9, the day it was the last one.

use vyron_extension::{Context, Found, Kind, Reply, files, problem_at};

fn run(cx: Context) -> Reply {
    if cx.command == "files" {
        return Reply::notify(format!("{:?}", files()));
    }
    for (at, line) in cx.selection_or_text().lines().enumerate() {
        if let Some(before) = line.find("milk") {
            let from = line[..before].chars().count() as u32 + 1;
            problem_at(&Found {
                line: at as u32 + 1,
                from,
                to: from + 4,
                kind: Kind::Error,
                what: "Milk again",
                ..Found::default()
            });
        }
    }
    problem_at(&Found {
        path: "notes.md",
        line: 1,
        kind: Kind::Info,
        what: "Only to know",
        ..Found::default()
    });
    Reply::nothing()
}

vyron_extension::extension_for!("1.9", run);
