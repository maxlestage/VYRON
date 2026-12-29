//! What an agent or a tool may do is decided in one place:
//! `vyron_platform_core::permission`. This test reads the sources: a
//! function that looks at what makes a file one to be careful with (private,
//! protected, running code) asks that rule, or is in the short list below
//! with its reason. A new tool that decides alone fails here.
//!
//! It failed on your change? Give the fact to `decide` (or to the helpers of
//! `rule.rs` in `vyron-agent` and `vyron-ui`) and follow its answer. Only
//! what finds the fact, shows it or chooses a text by it goes in [`KNOWN`].

#[allow(dead_code)]
mod reading;

use reading::{bare, find, functions, in_import, places, sources};
use std::collections::BTreeSet;

/// What tells that a file, or a request, is one to be careful with.
const FACTS: &[&str] = &[
    "is_private(",
    "kept_as_private(",
    "runs_code(",
    "is_led_to(",
    "is_protected(",
    "system_variables(",
];

/// The rule, as it is asked.
const RULE: &[&str] = &["rule::", "decide(", "refusal("];

/// The functions that look at a fact and decide nothing with it.
struct Known {
    file: &'static str,
    functions: &'static [&'static str],
    why: &'static str,
}

const KNOWN: &[Known] = &[
    Known {
        file: "vyron-understand/src/publishing.rs",
        functions: &["cargo", "file"],
        why: "names the private files of a package: the Changelog Writer asks the rule with them",
    },
    Known {
        file: "vyron-tools/src/team.rs",
        functions: &["tell_the_file"],
        why: "the name of a private file is told to nobody of the team, whatever is allowed",
    },
    Known {
        file: "vyron-ui/src/afar.rs",
        functions: &["changes"],
        why: "no line of a private file goes to the console, whatever is allowed",
    },
    Known {
        file: "vyron-tools/src/team/files.rs",
        functions: &["told"],
        why: "the name of a private file goes to nobody of the team, whatever is allowed",
    },
    Known {
        file: "vyron-workflow/src/walled.rs",
        functions: &["goes_in"],
        why: "private files are hidden from a step behind its wall, whatever is allowed",
    },
    Known {
        file: "vyron-agent/src/aside.rs",
        functions: &["fill", "catch_up", "ignored", "meanwhile"],
        why: "private files are left out of the copy an external agent works in, whatever is allowed",
    },
    Known {
        file: "vyron-agent/src/door.rs",
        functions: &["without_private"],
        why: "leaves the lines of private files out of what is sent, whatever is allowed",
    },
    Known {
        file: "vyron-agent/src/external.rs",
        functions: &["request"],
        why: "tells the person that a file is private, in the question itself",
    },
    Known {
        file: "vyron-agent/src/private_run.rs",
        functions: &["printed", "shown"],
        why: "tells the person which private files a command they allowed has shown",
    },
    Known {
        file: "vyron-agent/src/tools.rs",
        functions: &["is_private"],
        why: "finds the fact: its callers ask",
    },
    Known {
        file: "vyron-agent/src/tools/planned.rs",
        functions: &["kept_as_private", "keep", "revert"],
        why: "how the copy of a private file is kept, never whether it is changed",
    },
    Known {
        file: "vyron-agent/src/tools/to_lose.rs",
        functions: &["to_lose_within"],
        why: "how the copy of a private file is kept",
    },
    Known {
        file: "vyron-agent/src/verdict.rs",
        functions: &["sensitive"],
        why: "tells the person which files changed to read first, once the work is over",
    },
    Known {
        file: "vyron-filesystem/src/door.rs",
        functions: &["lock"],
        why: "finds the fact: `may` asks",
    },
    Known {
        file: "vyron-filesystem/src/private.rs",
        functions: &["stays_out"],
        why: "private files stay out of the local history, whoever writes them",
    },
    Known {
        file: "vyron-model-studio/src/lib.rs",
        functions: &["model_tab"],
        why: "the format of a model, not a file somebody changes: an advice",
    },
    Known {
        file: "vyron-net/src/lib.rs",
        functions: &["is_public"],
        why: "an address of the network, not a file",
    },
    Known {
        file: "vyron-panels/src/changes.rs",
        functions: &["proposals"],
        why: "which proposed files start unticked: the person reads and ticks",
    },
    Known {
        file: "vyron-security-toolkit/src/lib.rs",
        functions: &["start_scan"],
        why: "an address of the network, not a file: how fast it is looked at",
    },
    Known {
        file: "vyron-security-toolkit/src/toolkit/mod.rs",
        functions: &["is_private"],
        why: "an address of the network, not a file",
    },
    Known {
        file: "vyron-security-toolkit/src/toolkit/traces.rs",
        functions: &["to_block"],
        why: "an address of the network, not a file",
    },
    Known {
        file: "vyron-ssh/src/mirror/send.rs",
        functions: &["new_mode"],
        why: "a private file that is new there is made for its owner alone, never whether it is sent",
    },
    Known {
        file: "vyron-ui/src/agent.rs",
        functions: &["private", "read_private"],
        why: "finds the fact, and remembers what the agent read: `may_read` asks when it goes on",
    },
    Known {
        file: "vyron-ui/src/ai.rs",
        functions: &["ask_model"],
        why: "remembers that an answer came from a private file: `leave` asked before",
    },
    Known {
        file: "vyron-ui/src/ai_private.rs",
        functions: &["is_private"],
        why: "finds the fact: its callers ask",
    },
    Known {
        file: "vyron-ui/src/inline.rs",
        functions: &["ask_inline"],
        why: "no suggestion is ever asked for in a private file: stricter than the rule",
    },
    Known {
        file: "vyron-ui/src/domains/online/publish.rs",
        functions: &["is_ticked", "is_private", "warnings"],
        why: "which files start unticked, and what is said of them: the person publishes",
    },
    Known {
        file: "vyron-ui/src/view/online_publish.rs",
        functions: &["file_row"],
        why: "shows that a file is private",
    },
    Known {
        file: "vyron-understand/src/code.rs",
        functions: &["files"],
        why: "leaves private files out of the links between functions, whatever is allowed",
    },
];

/// What is wrong in a file; the functions of `known` that needed it are
/// noted.
fn faults(file: &str, source: &str, known: &[&Known], seen: &mut BTreeSet<String>) -> Vec<String> {
    let bare: Vec<char> = bare(source).chars().collect();
    let line = |at: usize| bare[..at].iter().filter(|&&c| c == '\n').count() + 1;
    let all = functions(&bare);
    let mut wrong = Vec::new();
    let mut told = BTreeSet::new();
    for fact in FACTS {
        for at in places(&bare, fact) {
            // Where it is written, not where it is looked at.
            let head: String = bare[at.saturating_sub(3)..at].iter().collect();
            if head == "fn " || in_import(&bare, at) {
                continue;
            }
            let inner = all.iter().filter(|f| f.body.contains(&at));
            let Some(f) = inner.min_by_key(|f| f.body.len()) else {
                wrong.push(format!("{file}:{}: `{fact}` out of a function", line(at)));
                continue;
            };
            let body = &bare[f.body.clone()];
            if RULE.iter().any(|r| find(body, r, 0).is_some()) {
                continue;
            }
            if known.iter().any(|k| k.functions.contains(&f.name.as_str())) {
                seen.insert(f.name.clone());
            } else if told.insert(f.name.clone()) {
                wrong.push(format!(
                    "{file}:{}: `{}` looks at `{fact}…)` and does not ask the one rule: see \
                     the top of this test",
                    line(at),
                    f.name
                ));
            }
        }
    }
    wrong
}

#[test]
fn whoever_looks_at_a_fact_asks_the_rule() {
    let files = sources();
    assert!(files.len() > 300, "the sources are read: {}", files.len());
    let mut wrong = Vec::new();
    for (file, source) in &files {
        let known: Vec<&Known> = KNOWN.iter().filter(|k| k.file == file).collect();
        let mut seen = BTreeSet::new();
        wrong.extend(faults(file, source, &known, &mut seen));
        // The list only gets shorter: what is not needed any more leaves it.
        let names = known.iter().flat_map(|k| k.functions);
        for name in names.filter(|name| !seen.contains(**name)) {
            wrong.push(format!(
                "{file}: `{name}` asks the rule, or looks at nothing: take it out of KNOWN"
            ));
        }
    }
    for k in KNOWN {
        if !files.iter().any(|(file, _)| file == k.file) {
            wrong.push(format!("{}: no such file ({})", k.file, k.why));
        }
    }
    assert!(wrong.is_empty(), "\n{}\n", wrong.join("\n"));
}

/// What this test says of a file that is not in the list.
fn said(source: &str) -> Vec<String> {
    faults("tool.rs", source, &[], &mut BTreeSet::new())
}

#[test]
fn a_tool_that_decides_alone_is_caught() {
    for source in [
        "fn send(p: &str) { if vyron_agent::is_private(p) { return; } go(p); }",
        "fn write(p: &Path) { if is_protected(p) { return Err(no()); } }",
        "fn write(p: &str) { let asks = runs_code(p) || ci::is_led_to(p, &leads); }",
        "impl Tool { fn go(&self) { if self.is_private(rel) { return; } } }",
        // The rule in a comment, in words, or asked by another function.
        "fn go(p: &str) { /* rule::may_read */ if is_private(p) { return; } }",
        "fn go(p: &str) { say(\"rule::may_read\"); if is_private(p) { return; } }",
        "fn ask() { rule::may_read(true); } fn go(p: &str) { if is_private(p) {} }",
        "static ONE: fn() = || { is_private(\"a\"); };",
    ] {
        assert_eq!(said(source).len(), 1, "{source}\n{:?}", said(source));
    }
}

#[test]
fn a_tool_that_asks_or_looks_at_nothing_is_left_alone() {
    for source in [
        "fn go(p: &str) { if !rule::may_read(is_private(p)) { return; } }",
        "fn go(p: &str) { let t = Target { private: is_private(p), ..x }; decide(who, &w(t), &[]); }",
        "pub fn is_private(path: &str) -> bool { path == \".env\" }",
        "use vyron_filesystem::is_protected;",
        "fn go(p: &str) { show(\"is_private(p)\"); }",
        "fn go(p: &str) { this_is_private(p); }",
        "#[cfg(test)]\nmod tests { fn go() { assert!(is_private(\".env\")); } }\nfn after() {}",
    ] {
        assert_eq!(said(source), [""; 0], "{source}");
    }
}

#[test]
fn a_name_in_the_list_is_let_through_and_noted() {
    let known = Known {
        file: "tool.rs",
        functions: &["shown"],
        why: "a test",
    };
    let mut seen = BTreeSet::new();
    let source = "fn shown(p: &str) { is_private(p); } fn sent(p: &str) { is_private(p); }";
    let wrong = faults("tool.rs", source, &[&known], &mut seen);
    assert_eq!(wrong.len(), 1, "{wrong:?}");
    assert!(wrong[0].contains("`sent`"), "{wrong:?}");
    assert!(seen.contains("shown"));
}
