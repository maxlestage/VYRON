//! What a file of workflows says, and what is refused before anything runs.

use std::path::Path;
use vyron_core::i18n::Locale;
use vyron_filesystem::tasks::{self, Task};
use vyron_workflow::{Act, Check, Fault, Workflow, Wrong, read, starter};

/// The tasks of a project of Cargo.
fn cargo(name: &str) -> Vec<Task> {
    let root = std::env::temp_dir().join(format!("vyron-wf-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("Cargo.toml"), "[package]\nname = \"a\"\n").unwrap();
    let found = tasks::detect(&root).0;
    std::fs::remove_dir_all(&root).unwrap();
    assert!(!found.is_empty());
    found
}

fn wrong(text: &str) -> Vec<(usize, Wrong)> {
    let faults = read(text, &[]).expect_err("the file is refused");
    faults.into_iter().map(|f| (f.line, f.what)).collect()
}

/// A workflow of steps, each `(id, needs)`; the line of a step is
/// `4 + 5 * its place`.
fn chain(steps: &[(&str, Option<&str>)]) -> String {
    let mut text = "format = 1\n[[workflow]]\nid = \"w\"\n".to_owned();
    for (id, needs) in steps {
        let needs = needs.map_or("# in order".to_owned(), |n| format!("needs = [{n}]"));
        text += &format!("[[workflow.step]]\nid = \"{id}\"\nrun = \"true\"\n{needs}\n\n");
    }
    text
}

fn ids(workflow: &Workflow) -> Vec<&str> {
    workflow.steps.iter().map(|s| s.id.as_str()).collect()
}

#[test]
fn a_file_gives_its_steps_in_the_order_they_run() {
    let text = "\
format = 1

[[workflow]]
id = \"verify\"
name = \"Everything\"

[[workflow.step]]
id = \"tests\"
task = \"cargo: test\"
needs = [\"secrets\"]

[[workflow.step]]
id = \"secrets\"
check = \"secrets\"
needs = []

[[workflow.step]]
id = \"end\"
name = \"The end\"
run = \"echo end\"
";
    let all = read(text, &cargo("order")).unwrap();
    let [workflow] = all.as_slice() else {
        panic!("{all:?}");
    };
    assert_eq!(workflow.name, "Everything");
    assert_eq!(workflow.line, 4);
    assert_eq!(ids(workflow), ["secrets", "tests", "end"]);
    let [secrets, tests, end] = workflow.steps.as_slice() else {
        panic!("{workflow:?}");
    };
    assert_eq!(secrets.act, Act::Check(Check::Secrets));
    assert_eq!((secrets.line, secrets.name.as_str()), (13, "secrets"));
    let Act::Command(command) = &tests.act else {
        panic!("{tests:?}");
    };
    assert!(command.starts_with("cargo test"), "{command}");
    assert_eq!(tests.needs, [0]);
    // Without `needs`, the one just before in the file.
    assert_eq!(end.needs, [0]);
    assert_eq!(end.name, "The end");
}

#[test]
fn a_file_that_goes_round_is_refused_with_its_line() {
    let two = chain(&[("a", Some("\"c\"")), ("b", None), ("c", None), ("d", None)]);
    let circle = |ids: &[&str]| Wrong::Circle(ids.iter().map(|s| (*s).to_owned()).collect());
    assert_eq!(wrong(&two), [(5, circle(&["a", "c", "b", "a"]))]);
    // A step that needs itself, behind one that does not turn.
    let itself = chain(&[("a", None), ("b", Some("\"b\""))]);
    assert_eq!(wrong(&itself), [(10, circle(&["b", "b"]))]);
    // The step that only waits for the circle is not told as being in it.
    let behind = chain(&[
        ("out", Some("\"x\"")),
        ("x", Some("\"y\"")),
        ("y", Some("\"x\"")),
    ]);
    assert_eq!(wrong(&behind), [(10, circle(&["x", "y", "x"]))]);
}

#[test]
fn each_fault_is_told_with_its_line() {
    let text = "\
format = 1
[[workflow]]
id = \"w\"
[[workflow.step]]
id = \"none\"
[[workflow.step]]
id = \"both\"
run = \"true\"
check = \"secrets\"
[[workflow.step]]
id = \"task\"
task = \"make: moon\"
[[workflow.step]]
id = \"check\"
check = \"luck\"
[[workflow.step]]
id = \"need\"
run = \"true\"
needs = [\"tests\"]
[[workflow]]
id = \"empty\"
[[workflow]]
id = \"w\"
[[workflow.step]]
id = \"é t\"
run = \"true\"
";
    let word = |s: &str| s.to_owned();
    assert_eq!(
        wrong(text),
        [
            (5, Wrong::NotOneAct(word("none"))),
            (7, Wrong::NotOneAct(word("both"))),
            (12, Wrong::NoTask(word("make: moon"))),
            (15, Wrong::NoCheck(word("luck"))),
            (19, Wrong::NoNeed(word("tests"))),
            (21, Wrong::NoStep(word("empty"))),
            (23, Wrong::SameId(word("w"))),
            (25, Wrong::BadId(word("é t"))),
        ]
    );
    assert_eq!(wrong("format = 1\n"), [(1, Wrong::Empty)]);
    assert_eq!(wrong("\nformat = 1\nformat = 1\n")[0].0, 3);
    assert_eq!(
        wrong("[[workflow]]\nid = \"w\"\n"),
        [(1, Wrong::Format(None))]
    );
    let same = chain(&[("a", None), ("a", Some("\"a\""))]);
    assert_eq!(wrong(&same), [(10, Wrong::SameId(word("a")))]);
}

#[test]
fn a_word_that_is_not_known_is_a_fault_not_a_silence() {
    let word = str::to_owned;
    // A misspelt `needs` would run steps in an order nobody asked for.
    let text = chain(&[("a", None)]) + "need = [\"b\"]\n";
    let known = ["id", "name", "run", "task", "check", "needs"];
    let known = known.map(str::to_owned).to_vec();
    assert_eq!(wrong(&text), [(9, Wrong::NoWord(word("need"), known))]);
    // Neither is one that is missing.
    let text = "format = 1\n[[workflow]]\nname = \"w\"\n";
    assert_eq!(wrong(text), [(2, Wrong::Missing(word("id")))]);
    // A file of a later VYRON says so, before its unknown words.
    let later = "# later\nformat = 2\nmoon = true\n";
    assert_eq!(wrong(later), [(2, Wrong::Format(Some(2)))]);
}

#[test]
fn too_much_is_refused() {
    let names: Vec<String> = (0..101).map(|n| format!("s{n}")).collect();
    let steps: Vec<_> = names.iter().map(|n| (n.as_str(), None)).collect();
    assert_eq!(wrong(&chain(&steps)), [(505, Wrong::TooMany(100))]);
    assert_eq!(
        read(&chain(&steps[..100]), &[]).unwrap()[0].steps.len(),
        100
    );
}

#[test]
fn a_fault_is_said_in_the_language_of_the_person() {
    let what = Wrong::Circle(vec!["a".into(), "b".into(), "a".into()]);
    let fault = Fault { line: 12, what };
    for locale in Locale::ALL {
        let said = fault.said(locale.strings());
        assert!(said.contains("12") && said.contains("a → b → a"), "{said}");
        assert!(!said.contains("{}"), "{said}");
    }
}

#[test]
fn a_first_file_is_accepted_as_it_is() {
    for (tasks, steps) in [
        (
            cargo("first"),
            &["format", "analysis", "secrets", "tests", "build"][..],
        ),
        (Vec::new(), &["secrets"][..]),
    ] {
        for locale in Locale::ALL {
            let text = starter(&tasks, locale.strings());
            let all = read(&text, &tasks).unwrap_or_else(|e| panic!("{e:?}\n{text}"));
            assert_eq!(all.len(), 1);
            assert_eq!(ids(&all[0]), steps);
        }
    }
}

#[test]
fn vyron_builds_itself_so() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let text = std::fs::read_to_string(root.join(vyron_workflow::FILE)).unwrap();
    let all = read(&text, &tasks::detect(&root).0).unwrap();
    let steps = ["format", "analysis", "secrets", "tests", "scripts", "build"];
    assert_eq!(ids(&all[0]), steps);
}
