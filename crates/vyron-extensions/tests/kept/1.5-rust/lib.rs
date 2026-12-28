//! Built with the SDK of API 1.5, the day it was the last one.

use vyron_extension::{Context, Reply, problem, problem_in};

fn run(cx: Context) -> Reply {
    if cx.command == "whole" {
        problem_in("notes.md", 2, "In another file");
        return Reply::nothing();
    }
    for (at, line) in cx.selection_or_text().lines().enumerate() {
        if line.contains("milk") {
            problem(at as u32 + 1, "Milk again");
        }
    }
    Reply::notify("Looked")
}

vyron_extension::extension_for!("1.5", run);
