//! What the person lets start by itself: kept word for word.

use std::path::PathBuf;
use vyron_workflow::{Agreed, Alone, Start, Workflow, Wrong, read};

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("vyron-alone-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn text(start: &str, command: &str) -> String {
    format!(
        "format = 1\n[[workflow]]\nid = \"w\"\n{start}\n\
         [[workflow.step]]\nid = \"s\"\nrun = \"{command}\"\n"
    )
}

fn one(start: &str, command: &str) -> Workflow {
    read(&text(start, command), &[]).unwrap().remove(0)
}

#[test]
fn a_file_says_when_a_workflow_would_start() {
    assert_eq!(one("", "a").start, []);
    let both = one("start = [\"commit\", \"save\", \"commit\"]", "a").start;
    assert_eq!(both, [Start::Commit, Start::Save]);
    let faults = read(&text("start = [\"open\"]", "a"), &[]).unwrap_err();
    let wrong = Wrong::BadValue("start", "open".into(), "save, commit".into());
    assert_eq!((faults[0].line, &faults[0].what), (4, &wrong));
}

#[test]
fn what_the_person_agreed_to_is_kept_and_one_word_changed_takes_it_back() {
    let dir = temp("kept");
    let save = "start = [\"save\"]";
    let seen = one(save, "echo a");
    assert_eq!(Agreed::read(&dir).of(&seen), Alone::No);
    let agreed = Agreed::say(&dir, &seen, true).unwrap();
    assert_eq!(agreed, Agreed::read(&dir));
    assert_eq!(agreed.of(&seen), Alone::Yes);
    // Lower in its file, it is the same one.
    let lower = read(&format!("\n\n# moved\n{}", text(save, "echo a")), &[]).unwrap();
    assert_eq!(agreed.of(&lower[0]), Alone::Yes);
    for changed in [
        one(save, "echo b"),
        one("start = [\"save\", \"commit\"]", "echo a"),
        one("at_once = 2\nstart = [\"save\"]", "echo a"),
        one(save, "echo a\"\nlimit = \"2h"),
        one(save, "echo a\"\nkeys = [\"TOKEN\"]\nname = \"s"),
    ] {
        assert_eq!(agreed.of(&changed), Alone::Changed, "{changed:?}");
    }
    let mut other = seen.clone();
    other.id = "x".into();
    assert_eq!(agreed.of(&other), Alone::No);
    let agreed = Agreed::say(&dir, &other, true).unwrap();
    assert_eq!(agreed.of(&seen), Alone::Yes, "the others stay");
    let agreed = Agreed::say(&dir, &seen, false).unwrap();
    assert_eq!(
        (agreed.of(&seen), agreed.of(&other)),
        (Alone::No, Alone::Yes)
    );
    assert!(!Agreed::say(&dir, &one("", "c"), true).unwrap().is_empty());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn what_cannot_be_read_agrees_to_nothing_and_a_newer_one_is_left() {
    let dir = temp("damaged");
    let seen = one("start = [\"save\"]", "echo a");
    let _ = Agreed::say(&dir, &seen, true).unwrap();
    let file = dir.join("alone.json");
    let good = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, &good[..good.len() / 2]).unwrap();
    assert!(Agreed::read(&dir).is_empty());
    let newer = good.replace("\"version\": 1", "\"version\": 2");
    assert_ne!(newer, good);
    std::fs::write(&file, &newer).unwrap();
    assert!(Agreed::read(&dir).is_empty());
    assert!(Agreed::say(&dir, &seen, true).is_err());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), newer);
    std::fs::remove_dir_all(&dir).unwrap();
}
