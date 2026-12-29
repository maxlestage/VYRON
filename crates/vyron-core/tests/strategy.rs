//! What VYRON must prove is written in `docs/quality/test-strategy.md`: each
//! point names its tests. This test reads the page and the sources: a test
//! taken away, renamed or ignored is seen, and a point that no test proves
//! says what is missing.
//!
//! It failed on your change?
//!
//! - A test has another name: write it in the page.
//! - A test is gone: the point needs another one before.
//! - A point is new: it takes the next number, and [`KNOWN`] goes up.
//! - A point has its first test: [`WITHOUT`] goes down. It never goes up.

// This one never looks for a word.
#[allow(dead_code)]
mod reading;

use reading::played::played;
use std::collections::BTreeSet;
use std::path::Path;

const PAGE: &str = "docs/quality/test-strategy.md";

/// How many points the page has.
const KNOWN: usize = 38;

/// How many of them no test proves yet.
const WITHOUT: usize = 2;

/// What is wrong with the page.
fn faults(
    page: &str,
    (known, without): (usize, usize),
    played: &BTreeSet<(String, String)>,
) -> Vec<String> {
    let mut out = Vec::new();
    let (mut count, mut alone) = (0, 0);
    for row in page.lines().filter_map(|l| l.strip_prefix("| Q-")) {
        count += 1;
        let cells: Vec<&str> = row.split('|').map(str::trim).collect();
        if cells[0] != format!("{count:02}") {
            out.push(format!(
                "Q-{} comes where Q-{count:02} is awaited",
                cells[0]
            ));
        }
        let tests = cells.get(2).copied().unwrap_or_default();
        let tests: Vec<_> = tests
            .split('`')
            .filter_map(|w| w.split_once("::"))
            .map(|(a, b)| (a.to_owned(), b.to_owned()))
            .collect();
        for test in tests.iter().filter(|test| !played.contains(*test)) {
            out.push(format!(
                "Q-{count:02}: {}::{} is not played",
                test.0, test.1
            ));
        }
        if tests.is_empty() {
            alone += 1;
            if cells.get(3).is_none_or(|missing| missing.is_empty()) {
                out.push(format!("Q-{count:02} has no test and does not say why"));
            }
        }
    }
    if (count, alone) != (known, without) {
        out.push(format!(
            "{count} points, {alone} without a test: {known} and {without} are known"
        ));
    }
    out
}

#[test]
fn each_point_of_the_strategy_has_its_tests_or_says_what_is_missing() {
    let page = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(PAGE);
    let page = std::fs::read_to_string(page).unwrap();
    let faults = faults(&page, (KNOWN, WITHOUT), &played());
    assert!(faults.is_empty(), "{PAGE}\n{}", faults.join("\n"));
}

#[test]
fn a_point_that_loses_its_proof_is_seen() {
    let page = "| Q-01 | A | `vyron-a::one` | |\n| Q-02 | B | | Nothing yet |\n";
    let all = BTreeSet::from([("vyron-a".to_owned(), "one".to_owned())]);
    assert!(faults(page, (2, 1), &all).is_empty());
    assert_eq!(
        faults(page, (2, 1), &BTreeSet::new()),
        ["Q-01: vyron-a::one is not played"]
    );
    // One more without a test, one that says nothing, one that left.
    assert_eq!(faults(page, (2, 0), &all).len(), 1);
    let silent = page.replace("Nothing yet", "");
    assert_eq!(
        faults(&silent, (2, 1), &all),
        ["Q-02 has no test and does not say why"]
    );
    assert_eq!(faults(page.lines().last().unwrap(), (1, 1), &all).len(), 1);
}
