//! Each threat VYRON knows names the tests that stop it, in
//! `docs/security/threat-model.md`. This test reads the page and the sources:
//! a test taken away, renamed or ignored is seen, and so is a threat that no
//! test stops, or that left the page.
//!
//! It failed on your change?
//!
//! - A test has another name: write it in the page.
//! - A test is gone: the threat needs another one before.
//! - A threat is new: it takes the next number, with its tests, and [`KNOWN`]
//!   goes up. A number is never given again.
//!
//! It reads names: that the test still proves it is for who reads it.

// This one never looks for a word.
#[allow(dead_code)]
mod reading;

use std::collections::BTreeSet;
use std::path::Path;

const PAGE: &str = "docs/security/threat-model.md";

/// How many threats the page has. It only goes up.
const KNOWN: usize = 31;

/// A threat of the page: its number, and the tests that stop it, each with
/// its crate.
#[derive(Debug, PartialEq)]
struct Threat {
    number: usize,
    tests: Vec<(String, String)>,
}

/// The threats of the page, in its order.
fn threats(page: &str) -> Vec<Threat> {
    let rows = page.lines().filter_map(|l| l.strip_prefix("| M-"));
    rows.map(|row| {
        let cells: Vec<&str> = row.split('|').map(str::trim).collect();
        let number = cells[0].parse().unwrap_or_else(|_| panic!("M-{row}"));
        let tests = cells.get(3).copied().unwrap_or_default();
        let tests = tests.split('`').filter_map(|word| word.split_once("::"));
        let tests = tests.map(|(a, b)| (a.to_owned(), b.to_owned())).collect();
        Threat { number, tests }
    })
    .collect()
}

/// The names of the tests of a source that are played: marked `#[test]` and
/// not `#[ignore]`, or in the list `tests![…]` of a file that plays its own.
fn tests_of(source: &str) -> BTreeSet<String> {
    let bare = reading::bare_with_tests(source);
    let mut out = BTreeSet::new();
    for part in bare.split("#[test]").skip(1) {
        let Some((before, after)) = part.split_once("fn ") else {
            continue;
        };
        if !before.contains("#[ignore") && !before.contains('{') {
            let name = after.split(|c: char| !(c.is_alphanumeric() || c == '_'));
            out.extend(name.into_iter().next().map(str::to_owned));
        }
    }
    for part in bare.split("tests![").skip(1) {
        let list = part.split(']').next().unwrap_or_default();
        let names = list.split(',').map(str::trim).filter(|n| !n.is_empty());
        out.extend(names.map(str::to_owned));
    }
    out
}

/// What is wrong with the page.
fn faults(page: &str, known: usize, played: &BTreeSet<(String, String)>) -> Vec<String> {
    let threats = threats(page);
    let mut out = Vec::new();
    for (i, threat) in threats.iter().enumerate() {
        let number = threat.number;
        if number != i + 1 {
            out.push(format!(
                "M-{number:02} comes where M-{:02} is awaited",
                i + 1
            ));
        }
        if threat.tests.is_empty() {
            out.push(format!("M-{number:02} names no test"));
        }
        for test in threat.tests.iter().filter(|test| !played.contains(*test)) {
            out.push(format!(
                "M-{number:02}: {}::{} is not played",
                test.0, test.1
            ));
        }
    }
    if threats.len() != known {
        out.push(format!(
            "the page has {} threats, and {known} are known",
            threats.len()
        ));
    }
    out
}

/// Every test played, with its crate.
fn played() -> BTreeSet<(String, String)> {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut out = BTreeSet::new();
    let mut to_see = vec![crates.canonicalize().unwrap()];
    let root = to_see[0].clone();
    while let Some(folder) = to_see.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                to_see.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") {
                let from = path.strip_prefix(&root).unwrap();
                let of = from.iter().next().unwrap().to_str().unwrap();
                let source = std::fs::read_to_string(&path).unwrap();
                out.extend(tests_of(&source).into_iter().map(|t| (of.to_owned(), t)));
            }
        }
    }
    out
}

#[test]
fn each_known_threat_is_stopped_by_a_test() {
    let page = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(PAGE);
    let page = std::fs::read_to_string(page).unwrap();
    let faults = faults(&page, KNOWN, &played());
    assert!(faults.is_empty(), "{PAGE}\n{}", faults.join("\n"));
}

#[test]
fn a_test_taken_away_is_seen() {
    let page =
        "| M-01 | A | B | `vyron-a::one` `vyron-b::two` |\n| M-02 | C | D | `vyron-a::three` |\n";
    let all: BTreeSet<_> = [("vyron-a", "one"), ("vyron-b", "two"), ("vyron-a", "three")]
        .map(|(a, b)| (a.to_owned(), b.to_owned()))
        .into();
    assert!(faults(page, 2, &all).is_empty());
    let mut less = all.clone();
    less.remove(&("vyron-b".to_owned(), "two".to_owned()));
    // The same name in another crate is another test.
    less.insert(("vyron-a".to_owned(), "two".to_owned()));
    assert_eq!(faults(page, 2, &less), ["M-01: vyron-b::two is not played"]);
    // A threat that leaves, that takes the place of another, or without a test.
    assert_eq!(faults(page, 3, &all).len(), 1);
    assert_eq!(faults(page.lines().last().unwrap(), 1, &all).len(), 1);
    assert_eq!(
        faults("| M-01 | A | B | |\n", 1, &all),
        ["M-01 names no test"]
    );
}

#[test]
fn only_what_is_played_is_a_test() {
    let source = "#[test]\nfn a() { let x = \"#[test] fn no() {}\"; }\n// #[test] fn gone() {}\n\
        #[test]\n#[ignore = \"slow\"]\nfn b() {}\n#[cfg(unix)]\n#[test]\n#[should_panic]\nfn c() {}\n\
        fn d() {}\nmod t { #[test] fn e() {} }\nlet all = tests![ f, g, ];\n";
    let names: Vec<String> = tests_of(source).into_iter().collect();
    assert_eq!(names, ["a", "c", "e", "f", "g"]);
}
