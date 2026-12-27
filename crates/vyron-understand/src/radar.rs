//! Code Radar: the notes left in the comments (`TODO`, `FIXME`, `HACK`,
//! `XXX`, `BUG`), when they were written and by whom, and the secrets
//! forgotten in the code.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use vyron_filesystem::exclude::Exclude;
use vyron_security::secrets::{self, Secret};

/// The kinds of notes, the most urgent first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    /// Something broken.
    Bug,
    /// Something to fix.
    Fixme,
    /// A shortcut to undo.
    Hack,
    /// Something to look at.
    Xxx,
    /// Something to do.
    Todo,
}

impl Kind {
    /// All of them.
    pub const ALL: [Kind; 5] = [Kind::Bug, Kind::Fixme, Kind::Hack, Kind::Xxx, Kind::Todo];

    /// The word in the code.
    pub fn word(self) -> &'static str {
        match self {
            Kind::Bug => "BUG",
            Kind::Fixme => "FIXME",
            Kind::Hack => "HACK",
            Kind::Xxx => "XXX",
            Kind::Todo => "TODO",
        }
    }
}

/// A note left in a comment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Marker {
    /// Which.
    pub kind: Kind,
    /// What it says, after the word.
    pub text: String,
    /// The file, relative to the root.
    pub file: PathBuf,
    /// The line, from 0.
    pub line: usize,
    /// Who wrote the line, when Git knows.
    pub author: Option<String>,
    /// When, in seconds since 1970; `None` when it is not committed yet,
    /// or the project is not in Git.
    pub time: Option<i64>,
}

/// What Code Radar found.
#[derive(Debug, Clone, Default)]
pub struct Radar {
    /// The notes, file by file.
    pub markers: Vec<Marker>,
    /// The secrets.
    pub secrets: Vec<Secret>,
    /// How many files were read.
    pub files: usize,
    /// Whether the project was too big to read whole.
    pub cut: bool,
}

/// Folders written by tools, never read even when the explorer shows them.
const NEVER_READ: &[&str] = &[
    ".git",
    ".hg",
    ".svn",
    "node_modules",
    ".venv",
    "venv",
    "__pycache__",
];

/// The largest file read.
pub(crate) const LARGEST: u64 = 1024 * 1024;
/// The most files read.
const MOST_FILES: usize = 30_000;
/// The most files whose lines Git is asked about.
const MOST_BLAMED: usize = 400;

/// The words that open a comment, in the languages VYRON knows.
const OPENERS: &[&str] = &[
    "//", "#", "/*", "*", "--", "<!--", ";", "%", "\"\"\"", "'''", "{-",
];

/// The note on a line: one of the words right at the start of a comment
/// (`// TODO: …`, `# FIXME …`, `/* HACK */`, ` * BUG: …`), not a word
/// quoted in the middle of a sentence or in a string.
pub fn marker_in(line: &str) -> Option<(Kind, String)> {
    for opener in OPENERS {
        let mut from = 0;
        while let Some(at) = line[from..].find(opener).map(|i| i + from) {
            from = at + opener.len();
            let before = &line[..at];
            // In a string: `"// TODO"`.
            if before.matches('"').count() % 2 == 1 || before.matches('`').count() % 2 == 1 {
                continue;
            }
            // `*` and `-` open a comment only at the start of the line
            // (` * TODO` in a block, `-- TODO` in SQL or Lua).
            if matches!(*opener, "*" | "%" | ";") && !before.trim().is_empty() {
                continue;
            }
            // `///`, `//!`, `#!`, `/**`: still the opener.
            let rest = line[from..].trim_start_matches(['/', '!', '*', '#', '-', '<']);
            let rest = rest.trim_start();
            for kind in Kind::ALL {
                let Some(after) = rest.strip_prefix(kind.word()) else {
                    continue;
                };
                if !after
                    .chars()
                    .next()
                    .is_none_or(|c| matches!(c, ':' | '(' | ' ' | '!' | '-' | '.'))
                {
                    continue;
                }
                let mut text = after.trim_start();
                // `TODO(ada):`
                if let Some(inner) = text.strip_prefix('(')
                    && let Some(end) = inner.find(')')
                {
                    text = &inner[end + 1..];
                }
                let text = text
                    .trim_start_matches([':', '-', '!', '.', ' '])
                    .trim_end()
                    .trim_end_matches("*/")
                    .trim_end_matches("-->")
                    .trim_end();
                return Some((kind, text.to_owned()));
            }
        }
    }
    None
}

/// Reads the project in `root`: its notes and its secrets, and, through
/// Git, the age of each note. Blocks: run it on a thread.
pub fn scan(root: &Path, exclude: &Exclude, cancel: &AtomicBool) -> Radar {
    let mut radar = read(root, exclude, cancel);
    if let Some(repo) = vyron_git::Repo::discover(root) {
        ages(&repo, root, &mut radar.markers, cancel);
    }
    radar
}

/// Reads the project in `root` as [`scan`] does, without the age of its
/// notes: asking Git for it is most of the time of a scan. Blocks.
pub fn read(root: &Path, exclude: &Exclude, cancel: &AtomicBool) -> Radar {
    let (files, mut cut) = vyron_filesystem::project::list_files(root, exclude, cancel);
    let mut radar = Radar::default();
    if files.len() > MOST_FILES {
        cut = true;
    }
    for rel in files.iter().take(MOST_FILES) {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        if never_read(rel) {
            continue;
        }
        let path = root.join(rel);
        if std::fs::metadata(&path).map_or(true, |m| m.len() > LARGEST) {
            continue;
        }
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        if let Some((markers, secrets)) = read_file(rel, &bytes) {
            radar.files += 1;
            radar.markers.extend(markers);
            radar.secrets.extend(secrets);
        }
    }
    radar.cut = cut;
    if let Some(repo) = vyron_git::Repo::discover(root) {
        let tracked = repo.tracked();
        let prefix = crate::inside(root, repo.root());
        for s in &mut radar.secrets {
            s.in_git = tracked.contains(&prefix.join(&s.file));
        }
    }
    radar
}

/// Whether a file is in a folder written by tools.
fn never_read(rel: &Path) -> bool {
    rel.components()
        .any(|c| NEVER_READ.contains(&c.as_os_str().to_string_lossy().as_ref()))
}

/// The notes and the secrets of the file `rel`, whose content is `bytes`;
/// `None` for one that is not read: not a text, too large, written by
/// tools.
pub(crate) fn read_file(rel: &Path, bytes: &[u8]) -> Option<(Vec<Marker>, Vec<Secret>)> {
    if never_read(rel) || bytes.len() as u64 > LARGEST || bytes.contains(&0) {
        return None;
    }
    let (mut markers, mut found) = (Vec::new(), Vec::new());
    // Lock files are written by tools, and full of hashes.
    if is_lock_file(rel) {
        return Some((markers, found));
    }
    let text = String::from_utf8_lossy(bytes);
    let test_file = secrets::is_test_path(rel);
    let rust = rel.extension().is_some_and(|e| e == "rs");
    // The tests of a Rust file: from its `#[cfg(test)]` on.
    let mut in_tests = false;
    for (n, line) in text.lines().enumerate() {
        if rust && line.trim_start().starts_with("#[cfg(test)]") {
            in_tests = true;
        }
        if line.len() > 2_000 {
            continue; // Minified: not written by hand.
        }
        if let Some((kind, note)) = marker_in(line) {
            markers.push(Marker {
                kind,
                text: note,
                file: rel.to_path_buf(),
                line: n,
                author: None,
                time: None,
            });
        }
        for mut secret in secrets::find(line) {
            secrets::mark_key(&mut secret, line, text.lines().skip(n + 1));
            found.push(Secret {
                file: rel.to_path_buf(),
                line: n,
                in_test: test_file || in_tests,
                ..secret
            });
        }
    }
    Some((markers, found))
}

/// Lock files are written by tools, and full of hashes.
pub fn is_lock_file(rel: &Path) -> bool {
    let name = rel
        .file_name()
        .map(|n| n.to_string_lossy())
        .unwrap_or_default();
    name.ends_with(".lock")
        || name.ends_with("-lock.json")
        || name.ends_with(".sum")
        || name == "pnpm-lock.yaml"
}

/// Who wrote each note, and when, from `git blame`.
fn ages(repo: &vyron_git::Repo, root: &Path, markers: &mut [Marker], cancel: &AtomicBool) {
    let mut by_file: HashMap<PathBuf, Vec<usize>> = HashMap::new();
    for (i, m) in markers.iter().enumerate() {
        by_file.entry(m.file.clone()).or_default().push(i);
    }
    let mut files: Vec<_> = by_file.into_iter().collect();
    files.sort_by_key(|a| std::cmp::Reverse(a.1.len()));
    for (file, indexes) in files.into_iter().take(MOST_BLAMED) {
        if cancel.load(Ordering::Relaxed) {
            return;
        }
        let Some(blame) = repo.blame_worktree(&root.join(&file)) else {
            continue;
        };
        for i in indexes {
            let m = &mut markers[i];
            let Some(commit) = blame.lines.get(m.line).and_then(|&c| blame.commits.get(c)) else {
                continue;
            };
            if commit.hash.bytes().all(|b| b == b'0') {
                continue; // Not committed yet.
            }
            m.author = Some(commit.author.clone());
            m.time = Some(commit.time);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_notes_in_the_comments() {
        let m = |l: &str| marker_in(l).map(|(k, t)| (k.word(), t));
        assert_eq!(m("    // TODO: retry"), Some(("TODO", "retry".into())));
        assert_eq!(
            m("x = 1  # FIXME(ada): too slow"),
            Some(("FIXME", "too slow".into()))
        );
        assert_eq!(
            m("/* HACK - for Safari */"),
            Some(("HACK", "for Safari".into()))
        );
        assert_eq!(
            m("<!-- TODO add the menu -->"),
            Some(("TODO", "add the menu".into()))
        );
        assert_eq!(m("-- XXX"), Some(("XXX", String::new())));
        assert_eq!(m(" * BUG: off by one"), Some(("BUG", "off by one".into())));
        // Not in a comment, or not a word of its own.
        assert_eq!(m("let todo = TODO_LIST;"), None);
        assert_eq!(m("let TODO = 1;"), None);
        assert_eq!(m("// a TODOS list"), None);
        assert_eq!(m("print('TODO')"), None);
        // Quoted in a comment, or in a string.
        assert_eq!(m("/// Code Radar: the TODO and FIXME of the project"), None);
        let quoted = format!("assert(m(\"// {}{}: retry\"));", "TO", "DO");
        assert_eq!(m(&quoted), None);
        assert_eq!(m("let x = 2 * TODO;"), None);
        assert_eq!(m("/// TODO: document"), Some(("TODO", "document".into())));
        assert_eq!(m("x(); // see below — FIXME"), None);
    }

    /// What the radar found in VYRON itself (audit of 20/12/2026): only
    /// examples and tests. A secret in a test is kept but said so, and the
    /// health of the project does not count it.
    #[test]
    fn examples_and_tests_are_not_counted_as_secrets() {
        let root = std::env::temp_dir().join(format!("vyron-radar-tests-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::create_dir_all(root.join("tests")).unwrap();
        let real = format!(
            "const DB: &str = \"postgres://nora:{}@db.internal/shop\";",
            "Zq8vRt2pLx"
        );
        let lib = [
            "/// An address: `postgres://user:pass@host:5432/name`.",
            real.as_str(),
            "// Shown masked: postgres://nora:••••@db:5432/shop",
            "let x = \"mysql://app:Kx9fQ2wLm@host\"; // vyron:allow-secret",
            "#[cfg(test)]",
            "mod tests {",
            "    const URL: &str = \"mysql://app:Tq4mWz8r@localhost:3306/shop\";",
            "}",
        ]
        .join("\n");
        std::fs::write(root.join("src/lib.rs"), lib).unwrap();
        std::fs::write(
            root.join("tests/login.rs"),
            format!("let password = \"{}\";\n", "Soleil2024!x"),
        )
        .unwrap();
        let radar = scan(&root, &Exclude::default(), &AtomicBool::new(false));
        let found: Vec<(String, usize, bool)> = radar
            .secrets
            .iter()
            .map(|s| {
                (
                    s.file.to_string_lossy().replace('\\', "/"),
                    s.line,
                    s.in_test,
                )
            })
            .collect();
        assert_eq!(
            found,
            [
                ("src/lib.rs".to_owned(), 1, false),
                ("src/lib.rs".to_owned(), 6, true),
                ("tests/login.rs".to_owned(), 0, true),
            ]
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn reads_a_project_and_asks_git_for_the_age() {
        let root = std::env::temp_dir().join(format!("vyron-radar-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("src/a.rs"), "fn a() {}\n// TODO: test a\n").unwrap();
        std::fs::write(root.join("Cargo.lock"), "# TODO: not read\n").unwrap();
        std::fs::write(root.join("blob.bin"), b"\0// TODO: binary").unwrap();
        let git = |args: &[&str]| {
            std::process::Command::new("git")
                .current_dir(&root)
                .args(["-c", "user.name=Ada", "-c", "user.email=ada@example.com"])
                .args(["-c", "commit.gpgsign=false"])
                .args(args)
                .output()
                .ok()
                .filter(|o| o.status.success())
        };
        let in_git = git(&["init", "-q"]).is_some()
            && git(&["add", "-A"]).is_some()
            && git(&["commit", "-q", "-m", "First"]).is_some();
        std::fs::write(
            root.join("src/a.rs"),
            "fn a() {}\n// TODO: test a\n// FIXME: new\n",
        )
        .unwrap();
        let radar = scan(&root, &Exclude::default(), &AtomicBool::new(false));
        let notes: Vec<(&str, &str)> = radar
            .markers
            .iter()
            .map(|m| (m.kind.word(), m.text.as_str()))
            .collect();
        assert_eq!(notes, [("TODO", "test a"), ("FIXME", "new")]);
        assert_eq!(radar.markers[0].line, 1);
        if in_git {
            assert_eq!(radar.markers[0].author.as_deref(), Some("Ada"));
            assert!(radar.markers[0].time.is_some());
            assert!(radar.markers[1].time.is_none(), "not committed yet");
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}
