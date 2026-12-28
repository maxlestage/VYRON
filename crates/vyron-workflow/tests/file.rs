//! What a file of workflows says, and what is refused before anything runs.

use std::path::Path;
use std::time::Duration;
use vyron_core::i18n::Locale;
use vyron_filesystem::tasks::{self, Task};
use vyron_workflow::{
    Act, Check, Fault, Inside, Step, System, When, Workflow, Wrong, read, starter,
};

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
    let known = [
        "id",
        "name",
        "run",
        "task",
        "check",
        "extension",
        "needs",
        "when",
        "on",
        "limit",
        "tries",
        "ask",
        "keys",
        "files",
        "makes",
        "keep",
        "writes",
        "internet",
    ];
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
    let first = ["format", "secrets", "scripts", "fetch"];
    let steps = [
        "analysis",
        "analysis-windows",
        "tests",
        "build",
        "build-windows",
    ];
    assert_eq!(ids(&all[0]), [&first[..], &steps[..]].concat());
    // The program is built only from what passed all the rest, whatever the
    // system.
    let builds = all[0].steps.iter().filter(|s| s.id.starts_with("build"));
    for build in builds {
        for at in 0..7 {
            assert!(comes_before(&all[0], at, build), "{at} {}", build.id);
        }
    }
    // What runs the code of the dependencies does it behind a wall, wherever
    // there is one, and without the Internet.
    for id in ["analysis", "build"] {
        let step = all[0].steps.iter().find(|s| s.id == id).unwrap();
        let inside = step.inside.as_ref().expect(id);
        assert!(!inside.internet && inside.writes == ["target"], "{id}");
        let without = format!("{id}-windows");
        let without = all[0].steps.iter().find(|s| s.id == without).unwrap();
        assert_eq!(step.act, without.act, "{id}");
    }
}

/// Whether the step at `at` is over before `step` starts.
fn comes_before(all: &Workflow, at: usize, step: &Step) -> bool {
    let waits = |&n: &usize| n == at || comes_before(all, at, &all.steps[n]);
    step.needs.iter().any(waits)
}

#[test]
fn a_step_says_when_and_how_it_runs() {
    let text = chain(&[("a", None), ("b", None)]);
    let text = text.replacen("id = \"w\"", "id = \"w\"\nat_once = 2", 1)
        + "when = \"failed\"\non = [\"linux\", \"macos\"]\nlimit = \"10m\"\ntries = 3\n";
    let all = read(&text, &[]).unwrap();
    assert_eq!(all[0].at_once, Some(2));
    let [first, last] = all[0].steps.as_slice() else {
        panic!("{all:?}");
    };
    assert_eq!(
        (first.when, first.tries, first.limit),
        (When::Passed, 1, None)
    );
    assert_eq!(last.when, When::Failed);
    assert_eq!(last.on, [System::Linux, System::MacOs]);
    assert_eq!(last.limit, Some(Duration::from_secs(600)));
    assert_eq!(last.tries, 3);
}

#[test]
fn a_value_that_does_not_suit_its_word_is_told_with_those_that_do() {
    let head = "format = 1\n[[workflow]]\nid = \"w\"\nat_once = 0\n[[workflow.step]]\nid = \"a\"\n";
    let text = format!(
        "{head}run = \"true\"\nwhen = \"later\"\non = [\"linux\", \"moon\"]\nlimit = \"10\"\ntries = 11\n"
    );
    let bad = |word, value: &str, can: &str| Wrong::BadValue(word, value.into(), can.into());
    assert_eq!(
        wrong(&text),
        [
            (4, bad("at_once", "0", "1 – 16")),
            (8, bad("when", "later", "passed, failed, always")),
            (9, bad("on", "moon", "linux, macos, windows")),
            (10, bad("limit", "10", "30s, 10m, 2h… (≤ 24h)")),
            (11, bad("tries", "11", "1 – 10")),
        ]
    );
    for limit in [
        "0s",
        "25h",
        "-1s",
        "+1s",
        "1.5h",
        "m",
        "",
        "99999999999999999999h",
    ] {
        let text =
            format!("{head}run = \"true\"\nlimit = \"{limit}\"\n").replace("at_once = 0", "");
        assert_eq!(wrong(&text)[0].0, 8, "{limit}");
    }
    // A check runs no command, and the first step has no failure to wait for.
    let head = head.replace("at_once = 0", "at_once = 1");
    let text = format!("{head}check = \"secrets\"\nlimit = \"1s\"\ntries = 2\nwhen = \"failed\"\n");
    assert_eq!(
        wrong(&text),
        [
            (6, Wrong::WaitsNobody("a".into())),
            (8, Wrong::OnlyCommand("limit")),
            (9, Wrong::OnlyCommand("tries")),
        ]
    );
}

#[test]
fn a_step_names_its_keys_and_what_it_asks() {
    let text = chain(&[("a", None)]);
    let good = format!("{text}ask = \" Publish? \"\nkeys = [\"TOKEN\", \"_b2\"]\n");
    let all = read(&good, &[]).unwrap();
    assert_eq!(all[0].steps[0].ask.as_deref(), Some("Publish?"));
    assert_eq!(all[0].steps[0].keys, ["TOKEN", "_b2"]);
    let bad = |name: &str| Wrong::BadKey(name.into());
    let what = |more: &str| -> Vec<Wrong> {
        let faults = wrong(&format!("{text}{more}\n")).into_iter();
        faults.map(|(_, what)| what).collect()
    };
    for name in ["", "2A", "A-B", "É", "A=B", "A B"] {
        assert_eq!(what(&format!("keys = [\"{name}\"]")), [bad(name)]);
    }
    // The same one for Windows.
    assert_eq!(what("keys = [\"Token\", \"TOKEN\"]"), [bad("TOKEN")]);
    assert_eq!(what("ask = \"  \""), [Wrong::Missing("ask".into())]);
    // A value has no place in the file.
    assert_eq!(what("keys = { TOKEN = \"abc\" }").len(), 1);
    let check = "format = 1\n[[workflow]]\nid = \"w\"\n[[workflow.step]]\nid = \"a\"\n\
                 check = \"secrets\"\nask = \"Go?\"\nkeys = [\"TOKEN\"]\n";
    assert_eq!(wrong(check), [(8, Wrong::OnlyCommand("keys"))]);
}

#[test]
fn a_step_behind_a_wall_names_folders_of_the_project() {
    let one = |more: &str| chain(&[("a", None)]) + more;
    let step = |more: &str| read(&one(more), &[]).unwrap()[0].steps[0].clone();
    assert_eq!(step("").inside, None);
    let inside = |writes: &[&str], internet| {
        let writes = writes.iter().map(|w| (*w).to_owned()).collect();
        Some(Inside { writes, internet })
    };
    assert_eq!(step("writes = []\n").inside, inside(&[], false));
    let more = "writes = [\"target\", \"site/out/\"]\ninternet = true\n";
    assert_eq!(step(more).inside, inside(&["target", "site/out/"], true));
    // Neither the whole project, nor out of it, nor what runs by itself later.
    for bad in [
        "",
        ".",
        "/",
        "..",
        "../out",
        "out/..",
        "/tmp",
        "C:/out",
        "a\\\\b",
        "a//b",
        "out/*",
        ".git",
        ".git/hooks",
        ".GIT",
        ".git.",
        "a/.vyron",
        ".vyron",
        "~/a",
        "GIT~1",
        " .git",
    ] {
        let faults = wrong(&one(&format!("writes = [\"{bad}\"]\n")));
        assert!(
            matches!(&faults[..], [(9, Wrong::BadValue("writes", _, _))]),
            "{bad}: {faults:?}"
        );
    }
    let alone = wrong(&one("internet = true\n"));
    assert_eq!(alone, [(9, Wrong::Missing("writes".to_owned()))]);
}

#[test]
fn a_check_has_no_wall() {
    let text = "format = 1\n[[workflow]]\nid = \"w\"\n[[workflow.step]]\nid = \"a\"\n\
                check = \"secrets\"\nwrites = []\n";
    assert_eq!(wrong(text), [(7, Wrong::OnlyCommand("writes"))]);
}

#[test]
fn a_step_can_be_a_command_of_an_extension() {
    let step = |rest: &str| {
        format!("format = 1\n[[workflow]]\nid = \"w\"\n[[workflow.step]]\nid = \"a\"\n{rest}")
    };
    let text = step("extension = \"nora.names/check\"\nfiles = [\"src/*.py\"]\n");
    let read_it = read(&text, &[]).unwrap();
    let its = &read_it[0].steps[0];
    assert_eq!(its.act, Act::Extension("nora.names/check".into()));
    assert_eq!(its.files.written(), ["src/*.py"]);

    let word = str::to_owned;
    let bad = step("extension = \"names\"\n");
    assert_eq!(wrong(&bad), [(6, Wrong::BadExtension(word("names")))]);
    let two = step("extension = \"nora.names/check\"\nrun = \"true\"\n");
    assert_eq!(wrong(&two), [(5, Wrong::NotOneAct(word("a")))]);
    // Neither a key, nor what a command makes, nor a wall: it has none of it.
    for only in ["keys", "keep", "writes"] {
        let text = step(&format!(
            "extension = \"nora.names/check\"\n{only} = [\"A\"]\n"
        ));
        assert_eq!(wrong(&text), [(7, Wrong::OnlyCommand(only))]);
    }
    let makes = "extension = \"nora.names/check\"\nfiles = [\"a\"]\nmakes = [\"b\"]\n";
    assert_eq!(wrong(&step(makes)), [(8, Wrong::OnlyCommand("makes"))]);
}
