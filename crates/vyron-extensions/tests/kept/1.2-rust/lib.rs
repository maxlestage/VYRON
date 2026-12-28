//! Built with the SDK of API 1.2, the day it was the last one.

use vyron_extension::{Context, Place, Reply, forget, keep, kept, kept_names};

fn all() -> String {
    let of = |place| (kept(place, "list"), kept_names(place));
    format!("{:?} · {:?}", of(Place::Everywhere), of(Place::Project))
}

fn run(cx: Context) -> Reply {
    match cx.command.as_str() {
        "keep" => {
            let first = keep(Place::Everywhere, "list", "for all");
            let second = keep(Place::Project, "list", cx.selection());
            Reply::notify(format!("{first:?} {second:?} · {}", all()))
        }
        "forget" => {
            let done = forget(Place::Everywhere, "list");
            Reply::notify(format!("{done:?} · {}", all()))
        }
        _ => Reply::notify(all()),
    }
}

vyron_extension::extension_for!("1.2", run);
