//! The commit the program says it is built from (`build/origin.rs`), tried
//! on repositories made here, and in the program itself.

#[path = "../build/origin.rs"]
mod origin;

use origin::{COMMIT, DATE, Origin};
use std::path::{Path, PathBuf};
use std::process::Command;

const HASH: &str = "0123456789abcdef0123456789abcdef01234567";

/// An empty folder of its own, gone at the end.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let path = std::env::temp_dir().join(format!("vyron-origin-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Folder(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn git(folder: &Path, args: &[&str]) {
    let done = Command::new("git")
        .arg("-C")
        .arg(folder)
        .args([
            "-c",
            "user.name=Nora Petit",
            "-c",
            "user.email=nora@example.com",
        ])
        .args(args)
        .env("GIT_COMMITTER_DATE", "2026-12-20T23:30:00+02:00")
        .output()
        .unwrap();
    assert!(done.status.success(), "{args:?}: {done:?}");
}

/// A repository with a commit of December 20, 2026.
fn repository(name: &str) -> Folder {
    let folder = Folder::new(name);
    git(&folder.0, &["init", "-q", "-b", "main"]);
    git(&folder.0, &["commit", "-q", "--allow-empty", "-m", "First"]);
    folder
}

fn none(_: &str) -> Option<String> {
    None
}

/// The variables of the CI.
fn given(commit: &str, date: &str) -> impl Fn(&str) -> Option<String> {
    move |name| match name {
        COMMIT => Some(commit.to_owned()),
        DATE => Some(date.to_owned()),
        _ => None,
    }
}

#[test]
fn the_variables_say_the_commit_before_git() {
    let folder = repository("given");
    let found = origin::of(&folder.0, given(HASH, "2026-12-23")).unwrap();
    assert_eq!(
        found,
        Some(Origin {
            commit: HASH.into(),
            date: "2026-12-23".into(),
            given: true
        })
    );
}

#[test]
fn a_variable_that_is_wrong_stops_the_build() {
    let folder = Folder::new("wrong");
    let of = |commit: &str, date: &str| origin::of(&folder.0, given(commit, date));
    assert!(of("main", "2026-12-23").unwrap_err().contains("main"));
    assert!(of(HASH, "yesterday").unwrap_err().contains("yesterday"));
    // One without the other, too; both empty are as if they were not there.
    assert!(of(HASH, "").is_err());
    assert_eq!(of("", ""), Ok(None));
}

#[test]
fn a_repository_says_its_last_commit() {
    let folder = repository("git");
    let first = origin::of(&folder.0, none).unwrap().unwrap();
    assert!(!first.given);
    // The day of the commit where it was made, whatever this computer's.
    assert_eq!(first.date, "2026-12-20");
    git(
        &folder.0,
        &["commit", "-q", "--allow-empty", "-m", "Second"],
    );
    let second = origin::of(&folder.0, none).unwrap().unwrap();
    assert_ne!(first.commit, second.commit);
}

#[test]
fn sources_without_a_repository_have_no_commit() {
    let folder = Folder::new("archive");
    assert_eq!(origin::of(&folder.0, none), Ok(None));
    assert!(origin::watched(&folder.0).is_empty());
    // Unpacked inside another project: that one is not VYRON.
    let project = repository("project");
    let inside = project.0.join("vyron");
    std::fs::create_dir(&inside).unwrap();
    assert_eq!(origin::of(&inside, none), Ok(None));
    assert!(origin::watched(&inside).is_empty());
}

#[test]
fn the_build_looks_only_at_what_a_commit_changes() {
    let folder = repository("watched");
    let files = origin::watched(&folder.0);
    let ends = |end: &str| files.iter().any(|f| f.ends_with(end));
    assert!(ends("HEAD") && ends("refs/heads/main"), "{files:?}");
    // One that is missing would start the build again each time.
    assert!(files.iter().all(|f| f.exists()), "{files:?}");
    // A branch without a file of its own: the folder where it will come.
    git(&folder.0, &["pack-refs", "--all"]);
    let files = origin::watched(&folder.0);
    assert!(
        files.iter().any(|f| f.ends_with("packed-refs")),
        "{files:?}"
    );
    assert!(files.iter().any(|f| f.ends_with("refs/heads")), "{files:?}");
}

#[test]
fn the_program_says_its_version_and_its_commit() {
    let out = Command::new(env!("CARGO_BIN_EXE_vyron"))
        .arg("--version")
        .output()
        .unwrap();
    let said = String::from_utf8(out.stdout).unwrap();
    let start = concat!("VYRON ", env!("CARGO_PKG_VERSION"), " (");
    assert!(said.starts_with(start), "{said}");
    // The commit of these sources, or that it is not known.
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let found = origin::of(&root, |name| std::env::var(name).ok()).unwrap();
    match found {
        Some(o) => assert!(said.contains(&o.date), "{said}"),
        None => assert!(said.contains("(unknown commit)"), "{said}"),
    }
}

/// Only a program built for a rehearsal of a release knows how to trust a
/// trial key (`tests/rehearsal.rs`).
#[cfg(not(feature = "rehearsal"))]
#[test]
fn a_program_for_people_does_not_know_the_rehearsal() {
    let report = std::env::temp_dir().join(format!("vyron-no-report-{}", std::process::id()));
    let out = Command::new(env!("CARGO_BIN_EXE_vyron"))
        .args(["--rehearse", "update"])
        .arg(&report)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    let said = String::from_utf8(out.stderr).unwrap();
    assert!(said.contains("unknown option: --rehearse"), "{said}");
    assert!(!report.exists());
}
