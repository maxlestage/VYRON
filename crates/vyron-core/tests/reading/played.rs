//! The tests the sources have, for the pages that name some of them: a test
//! that is gone, renamed or ignored is not among them.

use super::bare_with_tests;
use std::collections::BTreeSet;
use std::path::Path;

/// The names of the tests of a source that are played: marked `#[test]` and
/// not `#[ignore]`, or in the list `tests![…]` of a file that plays its own.
pub fn tests_of(source: &str) -> BTreeSet<String> {
    let bare = bare_with_tests(source);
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

/// Every test played, with its crate.
pub fn played() -> BTreeSet<(String, String)> {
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
