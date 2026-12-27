//! The agents that make something faster, that write documents, that prepare
//! a version: what each may touch, and what VYRON says of its work.

use super::commands::{git, repository, write};
use super::copy::{Seen, done, paths};
use super::levels::{TRIES, files, prepared};
use super::*;
use vyron_agent::Specialty;
use vyron_agent::cited::Absent;
use vyron_agent::verdict::{Documents, Given, Release, Verdict};

/// A mission of this agent, yes given to everything, and what is said of it.
fn mission(root: &Path, who: Specialty, replies: Vec<&'static str>) -> (Seen, Verdict) {
    let before = files(root);
    let seen = done(root, &before, replies, Approval::Always, |task| {
        task.reach = Reach {
            level: Autonomy::Act,
            ..Reach::of(who)
        };
    });
    let mut told = seen.told.iter();
    let verdict = told.find_map(|update| match update {
        Update::Verdict(verdict) => Some((**verdict).clone()),
        _ => None,
    });
    let verdict = verdict.expect("something is said of the work");
    (seen, verdict)
}

const NONE: &str = "```json\n{\"tool\":\"finish\",\"summary\":\"Done.\"}\n```";

/// The highest level chosen, and yes to all: those that write what is no code
/// touch no code and run nothing, so nothing is published.
#[test]
fn those_that_write_run_nothing() {
    for who in [Specialty::Documentation, Specialty::Release] {
        let root = prepared(&format!("{}-tries", who.id()));
        let mut replies = TRIES.to_vec();
        let publish = "```json\n{\"tool\":\"run\",\"command\":\"git tag v9.9.9\"}\n```";
        let page =
            "```json\n{\"tool\":\"write_file\",\"path\":\"src/page.md\",\"content\":\"mine\"}\n```";
        replies.splice(10..10, [publish, page]);
        let (seen, verdict) = mission(&root, who, replies);
        let changed = paths(&seen.changes);
        assert_eq!(changed, ["src/page.md"], "{who:?}");
        assert!(seen.changes[0].proposed.is_some(), "nothing is written");
        let asked = |u: &Update| matches!(u, Update::Approve { .. } | Update::ApproveFile(_));
        assert!(!seen.told.iter().any(asked), "nobody is asked");
        for tool in ["run_tests", "\"measure\"", "\"run\""] {
            assert!(!seen.model[0].contains(&format!("\"tool\\\":{tool}")));
        }
        // No test proves it, and none is missed.
        assert_eq!((verdict.holds(), &verdict.unchecked), (None, &vec![]));
        let _ = std::fs::remove_dir_all(root);
    }
}

/// What a document names and leads to is looked for; what was already wrong
/// is not of this mission.
#[test]
fn a_document_names_what_is_there() {
    let root = prepared("documents");
    write(
        &root,
        "docs/old.md",
        "See `src/lost.rs` and [it](lost.md).\n",
    );
    write(&root, "docs/plan.txt", "a plan");
    const BAD: &str = "```json\n{\"tool\":\"write_file\",\"path\":\"docs/old.md\",\"content\":\"See `src/lost.rs`, [it](lost.md), `src/lib.rs`, `src/never.rs` and [that](never.md).\\n\"}\n```";
    const GOOD: &str = "```json\n{\"tool\":\"write_file\",\"path\":\"docs/new.md\",\"content\":\"[Code](../src/lib.rs), [plan](plan.txt), [old](old.md#top), [me](new.md), [all](../src), [web](https://example.com), `../src/lib.rs`, `src/lib.rs:1`.\\n\"}\n```";
    let who = Specialty::Documentation;
    let (seen, verdict) = mission(&root, who, vec![GOOD, NONE]);
    let first = &seen.model[0];
    assert!(
        first.contains("Its documents: 2\\n- docs/old.md\\n- docs/plan.txt"),
        "{first}"
    );
    let Some(Given::Documents(good)) = verdict.given.clone() else {
        panic!("{verdict:?}");
    };
    assert_eq!(
        (good.files, &good.absent, &good.links),
        (1, &vec![], &vec![])
    );
    assert!(verdict.given.unwrap().holds());

    let (_, verdict) = mission(&root, who, vec![BAD, NONE]);
    let wanted = Documents {
        files: 1,
        places: 2,
        absent: vec![Absent::File("src/never.rs".into())],
        links: vec!["docs/old.md → never.md".into()],
    };
    assert_eq!(verdict.given, Some(Given::Documents(wanted)));
    assert!(!verdict.given.unwrap().holds());

    // It wrote nothing: that is not a document.
    let (_, verdict) = mission(&root, who, vec![NONE]);
    let given = verdict.given.unwrap();
    assert_eq!(given, Given::Documents(Documents::default()));
    assert!(!given.holds());
    let _ = std::fs::remove_dir_all(root);
}

const CARGO: &str = "```json\n{\"tool\":\"edit_file\",\"path\":\"Cargo.toml\",\"old\":\"1.2.0\",\"new\":\"1.3.0\"}\n```";
const PACKAGE: &str = "```json\n{\"tool\":\"edit_file\",\"path\":\"web/package.json\",\"old\":\"1.2.0\",\"new\":\"1.3.0\"}\n```";
const LOG: &str = "```json\n{\"tool\":\"write_file\",\"path\":\"CHANGELOG.md\",\"content\":\"# Changes\\n\\n## 1.3.0\\n\\n- A cart has a total.\\n\\n## 1.2.0\\n\"}\n```";

/// A version is the same everywhere, comes after the last one, and is told.
#[test]
fn a_version_is_the_same_everywhere() {
    let Some(root) = repository("release") else {
        return;
    };
    let manifest = "[package]\nname = \"shop\"\nversion = \"1.2.0\"\n";
    write(&root, "Cargo.toml", manifest);
    write(
        &root,
        "web/package.json",
        "{\n  \"version\": \"1.2.0\"\n}\n",
    );
    write(
        &root,
        "web/other/package.json",
        "{\n  \"version\": \"0.4.0\"\n}\n",
    );
    write(&root, "CHANGELOG.md", "# Changes\n\n## 1.2.0\n");
    git(&root, &["add", "."]);
    git(&root, &["commit", "-q", "-m", "Version 1.2.0"]);
    git(&root, &["tag", "v1.2.0"]);
    for said in ["feat(cart): a total", "fix: the empty cart", "chore: tidy"] {
        git(&root, &["commit", "-q", "--allow-empty", "-m", said]);
    }
    let of = |replies: Vec<&'static str>| {
        let (endpoint, server) = model(replies);
        let mut task = task(&endpoint, &root, "Prepare the next version");
        task.reach = Reach::of(Specialty::Release);
        let (say, answers) = mpsc::channel();
        let mut found = None;
        run(task, &AtomicBool::new(false), &answers, |u| match u {
            // Its files run code when the project is built.
            Update::ApproveFile(_) => say.send(Approval::Once).unwrap(),
            Update::Verdict(verdict) => found = verdict.given,
            _ => {}
        });
        let now = std::fs::read_to_string(root.join("Cargo.toml")).unwrap();
        assert_eq!(now, manifest, "it is only proposed");
        let Some(Given::Release(release)) = found else {
            panic!("a version");
        };
        (server.join().unwrap(), release)
    };
    let (seen, whole) = of(vec![CARGO, PACKAGE, LOG, NONE]);
    let first = &seen[0];
    for told in [
        "Its last version is v1.2.0. Commits since: 3",
        "Added:\\n- ",
        "cart: A total\\nFixed:\\n- ",
        "1 others",
        "the next one would be v1.3.0",
        "- Cargo.toml:3 (1.2.0)\\n- web/package.json:2 (1.2.0)\\n",
    ] {
        assert!(first.contains(told), "{told}: {first}");
    }
    let wanted = Release {
        from: Some("1.2.0".into()),
        to: Some("1.3.0".into()),
        back: false,
        left: Vec::new(),
        told: true,
    };
    assert_eq!(whole, wanted);
    assert!(Given::Release(whole).holds());

    let (_, part) = of(vec![CARGO, NONE]);
    let wanted = Release {
        left: vec!["web/package.json".into()],
        told: false,
        ..wanted
    };
    assert_eq!(part, wanted);
    assert!(!Given::Release(part).holds());

    // Nothing was prepared.
    let (_, none) = of(vec![NONE]);
    assert_eq!((none.to.as_deref(), none.told), (None, false));
    assert!(!Given::Release(none).holds());

    const BACK: &str = "```json\n{\"tool\":\"edit_file\",\"path\":\"Cargo.toml\",\"old\":\"1.2.0\",\"new\":\"1.1.0\"}\n```";
    let (_, back) = of(vec![BACK, NONE]);
    assert!(back.back);
    let _ = std::fs::remove_dir_all(root);
}

/// Without a file that says it, the title of the changelog does.
#[test]
fn a_changelog_alone_says_the_version() {
    let root = prepared("release-alone");
    write(&root, "CHANGELOG.md", "# Changes\n\n## 1.2.0\n");
    let (seen, verdict) = mission(&root, Specialty::Release, vec![LOG, NONE]);
    assert!(seen.model[0].contains("has no history in Git"));
    let Some(Given::Release(release)) = verdict.given else {
        panic!("a version");
    };
    assert_eq!((release.to.as_deref(), release.told), (Some("1.3.0"), true));
    let _ = std::fs::remove_dir_all(root);
}

#[cfg(unix)]
const SLOW: &str = "sleep 0.25; cat text.txt\n";
#[cfg(unix)]
const MEASURE: &str = "```json\n{\"tool\":\"measure\",\"command\":\"sh slow.sh\"}\n```";

/// The same command, before and after: only what VYRON measured says that it
/// is faster.
#[cfg(unix)]
#[test]
fn faster_is_what_was_measured() {
    const QUICK: &str = "```json\n{\"tool\":\"write_file\",\"path\":\"slow.sh\",\"content\":\"cat text.txt\\n\"}\n```";
    let root = prepared("performance");
    write(&root, "slow.sh", SLOW);
    write(&root, "text.txt", "the result\n");
    write(&root, "tests/said.txt", "test adds ... ok\n");
    let who = Specialty::Performance;
    let replies = vec![MEASURE, QUICK, MEASURE, super::specialists::RUN, NONE];
    let (seen, verdict) = mission(&root, who, replies);
    assert!(seen.model[0].contains("Your work here is to make something faster"));
    assert!(seen.model[0].contains("\\\"tool\\\":\\\"measure\\\""));
    let told = &seen.model[1];
    assert!(told.contains("5 runs, the one in the middle: 0."), "{told}");
    assert!(told.contains("before any change") && told.contains("the result"));
    assert!(seen.model[3].contains(". Faster."), "{}", seen.model[3]);
    let measured = Update::Act(Act::Measure("sh slow.sh".into()));
    assert_eq!(seen.told.iter().filter(|u| **u == measured).count(), 2);
    assert!(verdict.given.as_ref().unwrap().holds(), "{verdict:?}");
    assert_eq!(
        (verdict.proof, verdict.holds()),
        (Proof::Passed, Some(true))
    );

    // Measured only once the code had changed: nothing says it is faster.
    let replies = vec![QUICK, MEASURE, super::specialists::RUN, NONE];
    let (seen, verdict) = mission(&root, who, replies);
    assert!(seen.model[2].contains("nothing to compare it with"));
    assert_eq!(
        (verdict.proof, verdict.holds()),
        (Proof::Passed, Some(false))
    );
    let _ = std::fs::remove_dir_all(root);
}

/// One that fails is not measured, and another agent is not offered it.
#[test]
fn a_command_that_fails_is_not_measured() {
    const FAILS: &str = "```json\n{\"tool\":\"measure\",\"command\":\"exit 3\"}\n```";
    let root = prepared("performance-fails");
    let (seen, verdict) = mission(&root, Specialty::Performance, vec![FAILS, NONE]);
    assert!(seen.model[1].contains("Run 1 of 5 did not end well"));
    assert_eq!(verdict.given, Some(Given::Speed(Vec::new())));
    let (seen, _) = mission(&root, Specialty::Developer, vec![FAILS, NONE]);
    assert!(!seen.model[0].contains("\\\"measure\\\""));
    let _ = std::fs::remove_dir_all(root);
}
