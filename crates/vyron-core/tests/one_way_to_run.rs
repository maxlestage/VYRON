//! A command of the project runs through one engine, `process::run`: it says
//! how the command ended, stops all it started, and keeps the end of what it
//! wrote. This test reads the sources, and refuses another way to run a line
//! in a shell, and another way to read how one ended.
//!
//! It failed on your change? Run the command with `process::run`, and match
//! on its `Ended`. A program that is talked with, a server or a debugger, is
//! started by `process::start`: add its file in [`TALKED_WITH`], with why.
//!
//! It reads names: a program started by `Command` alone is seen by
//! `asks_before_running.rs`, which knows every place that starts one.

// This one looks at names, never at a whole function.
#[allow(dead_code)]
mod reading;

use reading::{bare, in_import, places, sources};
use std::collections::BTreeSet;

/// Where the engine lives.
const ENGINE: &str = "vyron-core/src/process";

/// What starts a program itself, and why the engine is not for it.
const TALKED_WITH: &[(&str, &str)] = &[
    (
        "vyron-container/src/engine/twin.rs",
        "a container that goes when VYRON does: it hears it",
    ),
    ("vyron-dap/src/lib.rs", "a debugger, asked and answering"),
    (
        "vyron-dap/src/adapters.rs",
        "a debugger waited for on a port",
    ),
    ("vyron-dap/src/node.rs", "Node, asked and answering"),
    (
        "vyron-lsp/src/lib.rs",
        "a language server, asked and answering",
    ),
    (
        "vyron-ssh/src/link.rs",
        "the ssh of the system, asked and answering",
    ),
    (
        "vyron-tools/src/playground.rs",
        "Code Playground: a compiler and a program without a shell",
    ),
];

/// What is wrong in a file. `seen` gets the exceptions met.
fn faults(file: &str, source: &str, seen: &mut BTreeSet<String>) -> Vec<String> {
    if file.starts_with(ENGINE) {
        return Vec::new();
    }
    let text: Vec<char> = bare(source).chars().collect();
    let mut found = Vec::new();
    if !places(&text, "process::shell").is_empty() {
        found.push(format!("{file}: a line run in a shell by itself"));
    }
    // By its short name too: `use vyron_core::process::{start, Tie}`.
    let brought = |name: &str| {
        places(&text, name)
            .iter()
            .any(|&at| in_import(&text, at) && use_of(&text, at).contains("process::"))
    };
    if brought("shell") && found.is_empty() {
        found.push(format!("{file}: a line run in a shell by itself"));
    }
    if !places(&text, "process::start").is_empty() || brought("start") {
        if TALKED_WITH.iter().any(|(known, _)| *known == file) {
            seen.insert(file.to_owned());
        } else {
            found.push(format!("{file}: a program started outside the engine"));
        }
    }
    found
}

/// The `use` a place is in, from its start.
fn use_of(text: &[char], at: usize) -> String {
    let start = text[..at].iter().rposition(|&c| c == ';' || c == '}');
    text[start.map_or(0, |i| i + 1)..at].iter().collect()
}

#[test]
fn a_command_runs_one_way() {
    let mut seen = BTreeSet::new();
    let mut found = Vec::new();
    for (file, source) in sources() {
        found.extend(faults(&file, &source, &mut seen));
    }
    assert!(found.is_empty(), "\n{}", found.join("\n"));
    for (file, why) in TALKED_WITH {
        assert!(
            seen.contains(*file),
            "no longer needed in TALKED_WITH: {file} ({why})"
        );
    }
}

/// What this test says of a file that is not in the list.
fn said(source: &str) -> usize {
    faults("vyron-tools/src/new.rs", source, &mut BTreeSet::new()).len()
}

#[test]
fn another_way_is_caught() {
    for source in [
        "fn go() { let c = vyron_core::process::shell(\"make\", &dir); }",
        "use vyron_core::process;\nfn go() { process::shell(\"make\", &dir)?.output(); }",
        "use vyron_core::process::shell;\nfn go() { shell(\"make\", &dir); }",
        "use vyron_core::process::{plain, shell};\nfn go() { shell(\"make\", &dir); }",
        "use vyron_core::process::shell as line;\nfn go() { line(\"make\", &dir); }",
        "fn go() { let (child, tie) = process::start(&mut command)?; }",
        "use vyron_core::process::{Tie, start};\nfn go() { start(&mut command); }",
    ] {
        assert_eq!(said(source), 1, "{source}");
    }
}

#[test]
fn what_is_right_is_left_alone() {
    for source in [
        "fn go() { process::run(order, stop, &mut |step| {}); }",
        "use vyron_core::process::{shell_starts_in, which};\nfn go() { which(\"make\"); }",
        "use crate::shells::shell;\nfn go() { shell(); }",
        "fn go() { let shell = shell(root); let start = 3; }",
        "// process::shell(\nconst SAID: &str = \"process::start(\";",
        "#[cfg(test)]\nmod tests { fn go() { process::shell(\"make\", &dir); } }",
    ] {
        assert_eq!(said(source), 0, "{source}");
    }
}
