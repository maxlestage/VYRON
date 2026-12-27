//! What goes with a question to a model: which pieces, how much of each,
//! and what the person is told of it.
//!
//! The changes of a project are often longer than what a model takes. Cut
//! at the end, a file written by a tool (`Cargo.lock`) takes the place of the
//! code that comes after it, and nobody knows. Here each file has its share,
//! those a tool wrote come last, and [`Sent`] says what left and what did
//! not. The same changes always give the same pieces.
//!
//! Nothing leaves from here: the pieces are [`Part`]s, whose secrets the
//! [`door`](crate::door) hides.

use crate::door::{Part, without_private};
use crate::index::Index;
use crate::semantic::text_of;
use crate::symbols;
use regex::Regex;
use std::collections::HashMap;
use std::ops::Range;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use vyron_filesystem::Exclude;
use vyron_understand::radar::is_lock_file;
use vyron_understand::repo_weight::is_generated;

/// The least of a file that is worth sending, in bytes: under it, only its
/// name goes.
const LEAST: usize = 400;
/// The room kept for what is said of the lines left out of a file.
const NOTE: usize = 60;
/// The most room for the names of the files left out.
const NAMES: usize = 2_000;

/// The most that goes beside the lines a question is about, and their file:
/// what they use, the problems, the memory.
pub const BESIDE: usize = 12_000;

/// Why a piece is there, or is not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// The person changed this file.
    Changed,
    /// It changed, but a tool writes it: a lock file, a built one.
    Generated,
    /// It changed, and is private: only its name goes.
    Private,
    /// What is around the lines asked about.
    Around,
    /// The person joined it to the question, or named it there.
    Joined,
    /// The lines asked about use what it defines.
    Used,
    /// Something is wrong in the lines asked about.
    Reported,
    /// The team wrote it down about this file.
    Remembered,
    /// The rules of the project for the AI.
    Rules,
}

/// A piece that could go with a question.
#[derive(Clone)]
pub struct Piece {
    /// Where it is from: a file as Git names it, sometimes with its line.
    pub path: String,
    /// Why it is there.
    pub why: Why,
    part: Part,
}

impl Piece {
    /// This part, from there.
    pub fn new(path: String, why: Why, part: Part) -> Piece {
        Piece { path, why, part }
    }
}

/// What the person is told of a piece.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sent {
    /// The file.
    pub path: String,
    /// Why it was chosen, or not.
    pub why: Why,
    /// The lines that went; none: only its name did.
    pub lines: usize,
    /// The lines it has.
    pub of: usize,
}

impl Sent {
    /// Whether all of it went.
    pub fn is_whole(&self) -> bool {
        self.lines == self.of && self.why != Why::Private
    }
}

/// What goes, and what is said of it.
#[derive(Default)]
pub struct Chosen {
    /// The pieces, in their order, with what the model is told of the rest.
    pub parts: Vec<Part>,
    /// Each file, whether it went or not.
    pub sent: Vec<Sent>,
}

/// The room for pieces, in a question of at most `limit` characters (0: no
/// limit) that says `others` characters more. `most` at most.
pub fn room(limit: usize, others: usize, most: usize) -> usize {
    // What is said of the secrets, and what stands for them.
    const SPARE: usize = 800;
    match limit {
        0 => most,
        _ => most.min(limit.saturating_sub(others + SPARE)),
    }
}

/// The changes Git wrote, a piece for each file; the lines of the private
/// ones stay here.
pub fn changes(diff: &str) -> Vec<Piece> {
    let mut all = String::with_capacity(diff.len());
    let mut found = Vec::new();
    for block in files(diff) {
        let shown = without_private(block);
        let path = path_of(block);
        let why = if shown != block {
            Why::Private
        } else if by_a_tool(&path) {
            Why::Generated
        } else {
            Why::Changed
        };
        let from = all.len();
        all.push_str(&shown);
        found.push((path, why, from..all.len()));
    }
    // One text: a secret known from a file is hidden in the others, even
    // when that file does not go.
    let whole: Arc<str> = all.into();
    let piece = |(path, why, place)| Piece {
        path,
        why,
        part: Part::cut(whole.clone(), place),
    };
    found.into_iter().map(piece).collect()
}

/// Whether a tool writes this file rather than a person.
fn by_a_tool(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    is_generated(path)
        || is_lock_file(Path::new(path))
        || name.contains(".min.")
        || name.ends_with(".map")
}

/// The changes of each file.
fn files(diff: &str) -> Vec<&str> {
    // In what Git writes, a line of a file starts with a sign or a space.
    let starts = |line: &str| {
        ["diff --git ", "diff --cc ", "diff --combined "]
            .iter()
            .any(|s| line.starts_with(s))
    };
    let mut out = Vec::new();
    let (mut from, mut at) = (0, 0);
    for line in diff.split_inclusive('\n') {
        if starts(line) && at > from {
            out.push(&diff[from..at]);
            from = at;
        }
        at += line.len();
    }
    out.push(&diff[from..]);
    out.retain(|b| !b.trim().is_empty());
    out
}

/// The file whose changes these are.
fn path_of(block: &str) -> String {
    let clean = |path: &str, prefix: &str| {
        let path = path.trim_end_matches(['\r', '\t']).trim_matches('"');
        path.strip_prefix(prefix).unwrap_or(path).to_owned()
    };
    let mut old = None;
    for line in block.lines().take_while(|l| !l.starts_with("@@")) {
        if let Some(path) = line.strip_prefix("+++ ") {
            if path != "/dev/null" {
                return clean(path, "b/");
            }
        } else if let Some(path) = line.strip_prefix("rename to ") {
            return clean(path, "");
        } else if let Some(path) = line.strip_prefix("--- ") {
            old = Some(clean(path, "a/"));
        }
    }
    let first = block.lines().next().unwrap_or_default();
    old.unwrap_or_else(|| match first.strip_prefix("diff --git ") {
        // An empty or binary file: its name, twice.
        Some(names) => clean(names.get(names.len() / 2 + 1..).unwrap_or(names), "b/"),
        None => clean(first.rsplit(' ').next().unwrap_or_default(), ""),
    })
}

/// How much of each text goes, for so much room: the short ones whole, the
/// others an equal share. A text whose share would be too small has none, the
/// longest first.
fn shares(sizes: &[usize], room: usize) -> Vec<usize> {
    let mut order: Vec<usize> = (0..sizes.len()).collect();
    order.sort_by_key(|&i| sizes[i]);
    let mut least = 0;
    let kept = order
        .iter()
        .take_while(|&&i| {
            least += sizes[i].min(LEAST);
            least <= room
        })
        .count();
    let mut out = vec![0; sizes.len()];
    let mut left = room;
    for (n, &i) in order[..kept].iter().enumerate() {
        out[i] = sizes[i].min(left / (kept - n));
        left -= out[i];
    }
    out
}

/// Chooses what goes in so many bytes.
pub fn choose(pieces: Vec<Piece>, room: usize) -> Chosen {
    let all: usize = pieces.iter().map(|p| p.part.text().len()).sum();
    if all <= room {
        return build(&pieces, &vec![usize::MAX; pieces.len()], 0);
    }
    // The names of the files left out take some of it.
    let names = NAMES.min(room / 10);
    let mut left = room - names;
    let mut share = vec![0; pieces.len()];
    // Alone, the files of the tools are what there is to say.
    let written = pieces.iter().any(|p| p.why != Why::Generated);
    let first = |p: &Piece| !written || p.why != Why::Generated;
    let size = |p: &Piece| p.part.text().len();
    let sizes: Vec<usize> = pieces.iter().filter(|p| first(p)).map(size).collect();
    let mut given = shares(&sizes, left).into_iter();
    for (p, share) in pieces.iter().zip(&mut share) {
        if first(p) {
            *share = given.next().unwrap_or_default();
            left -= *share;
        }
    }
    // Then those, whole or not at all: a part of one says nothing.
    for (p, share) in pieces.iter().zip(&mut share) {
        if !first(p) && size(p) <= left {
            *share = size(p);
            left -= *share;
        }
    }
    build(&pieces, &share, names)
}

/// The pieces, each of at most its share, and what is said of them.
fn build(pieces: &[Piece], shares: &[usize], names: usize) -> Chosen {
    let mut chosen = Chosen::default();
    let mut out = Vec::new();
    for (p, &share) in pieces.iter().zip(shares) {
        let of = p.part.text().lines().count();
        let mut lines = of;
        if p.part.text().len() <= share {
            chosen.parts.push(p.part.clone());
        } else if share <= NOTE {
            lines = 0;
            out.push(format!("{} ({of} lines)", p.path));
        } else {
            let (part, _) = p.part.clone().at_most(share - NOTE);
            lines = part.text().lines().count();
            chosen.parts.push(part);
            let note = format!("\n[… {} more lines of this file]\n", of - lines);
            chosen.parts.push(note.into());
        }
        chosen.sent.push(Sent {
            path: p.path.clone(),
            why: p.why,
            lines: if p.why == Why::Private { 0 } else { lines },
            of,
        });
    }
    if !out.is_empty() {
        let mut said = "[… changed too, not shown here:".to_owned();
        // The end of the sentence, whatever is left out.
        const END: usize = 40;
        for (n, name) in out.iter().enumerate() {
            if said.len() + name.len() + 1 + END > names {
                said.push_str(&format!(" and {} more files", out.len() - n));
                break;
            }
            said.push(' ');
            said.push_str(name);
        }
        said.push_str("]\n");
        chosen.parts.push(said.into());
    }
    chosen
}

/// The most definitions that go with a question.
const DEFINED: usize = 16;
/// Those of a name defined more than once only make up for so many: one of
/// them, at least, is not the one meant.
const DOUBTFUL: usize = 8;
/// The most lines of one.
const DEFINED_LINES: usize = 40;
/// A name defined in more places says nothing of the one meant.
const PLACES: usize = 2;

/// Where definitions are looked for.
pub struct Project<'a> {
    /// The files left out.
    pub exclude: &'a Exclude,
    /// The texts not saved yet, by path from the root, with `/`.
    pub open: &'a HashMap<String, String>,
    /// Its index.
    pub index: &'a Index,
    /// The answer is wanted quickly: what just changed on the disk may be
    /// missed.
    pub quick: bool,
}

/// The definitions of what `code` uses, in the order it names them, those
/// there is no doubt about first, from the files of its language. `file` is the one it is from, `around` its text and
/// the piece of it the model has already. A private file gives nothing.
pub fn used(
    project: &Project,
    code: &str,
    (file, text, around): (&str, &Arc<str>, Range<usize>),
    cancel: &AtomicBool,
) -> Vec<Piece> {
    let names = names(code, calls_bare(file));
    if names.is_empty() || !symbols::knows(file) {
        return Vec::new();
    }
    // Letters, digits and `_` alone: nothing to escape.
    let Ok(any) = Regex::new(&names.join("|")) else {
        return Vec::new();
    };
    // By name: each place it is defined, seen by the model or not.
    let mut found: HashMap<&str, Vec<Option<Piece>>> = HashMap::new();
    let mut look = |rel: &str, text: &Arc<str>, seen: Range<usize>| {
        if !any.is_match(text) {
            return;
        }
        for s in symbols::definitions_in(rel, text, |line| any.is_match(line)) {
            let Some(name) = names.iter().find(|n| **n == s.name) else {
                continue;
            };
            let place = body(text, s.line);
            let piece = (!seen.contains(&place.start)).then(|| Piece {
                path: format!("{rel}:{}", s.line),
                why: Why::Used,
                part: Part::cut(text.clone(), place),
            });
            found.entry(name).or_default().push(piece);
        }
    };
    look(file, text, around);
    // Those not saved are not as the index knows them.
    let how = (project.exclude, project.quick);
    let mut files = project.index.defining(&names, file, PLACES, how, cancel);
    files.retain(|rel| !project.open.contains_key(rel));
    let open = project.open.keys().filter(|rel| {
        let withheld = !crate::rule::may_read(crate::is_private(rel));
        let left_out = rel.split('/').any(|name| project.exclude.matches(name));
        symbols::alike(file, rel) && !withheld && !left_out
    });
    files.extend(open.cloned());
    files.sort();
    for rel in files {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        if rel == file {
            continue;
        }
        let text = match project.open.get(&rel) {
            Some(text) => Some(text.clone()),
            None => text_of(&project.index.root().join(&rel)),
        };
        if let Some(text) = text {
            look(&rel, &text.into(), 0..0);
        }
    }
    let (mut out, mut doubtful) = (Vec::new(), Vec::new());
    for name in &names {
        let places = found.remove(name).unwrap_or_default();
        match places.len() {
            1 => out.extend(places.into_iter().flatten()),
            2..=PLACES => doubtful.extend(places.into_iter().flatten()),
            _ => {}
        }
    }
    out.truncate(DEFINED);
    doubtful.truncate(DOUBTFUL.saturating_sub(out.len()));
    out.append(&mut doubtful);
    out
}

/// Whether the language of this file calls a function by its name alone.
fn calls_bare(file: &str) -> bool {
    let ext = file.rsplit_once('.').map_or("", |(_, ext)| ext);
    ["sh", "bash", "zsh", "ksh", "bats", "rb"].contains(&ext)
}

/// The names in a piece of code that may be defined elsewhere, each once: a
/// call, a type, a name of several words. A plain word (`text`, `lines`) is
/// most often a variable, unless the language calls by the name alone.
fn names(code: &str, bare: bool) -> Vec<&str> {
    let mut out: Vec<&str> = Vec::new();
    let mut rest = code;
    let part = |c: char| c.is_alphanumeric() || c == '_';
    while let Some(start) = rest.find(part) {
        let from = &rest[start..];
        let (word, after) = from.split_at(from.find(|c| !part(c)).unwrap_or(from.len()));
        rest = after;
        let named = word.chars().next().is_some_and(|c| !c.is_numeric());
        let told = word.contains('_') || word.chars().any(char::is_uppercase);
        let called = ["(", "::", "!("].iter().any(|c| after.starts_with(c));
        // The method of an unknown thing is most often one of the language.
        let before = &code[..code.len() - from.len()];
        let own = !before.ends_with('.') || ["self.", "this."].iter().any(|s| before.ends_with(s));
        let long = word.chars().count() > 2;
        if named && long && (told || called && own || bare) && !out.contains(&word) {
            out.push(word);
        }
    }
    out
}

/// The lines of the definition that starts at `line` (from 1): those further
/// in than it, and the one that closes it.
fn body(text: &str, line: usize) -> Range<usize> {
    let mut start = 0;
    let mut end = 0;
    let mut first = None;
    for (n, l) in text.split_inclusive('\n').enumerate() {
        if n + 1 < line {
            start += l.len();
            end = start;
            continue;
        }
        let inside = l.len() - l.trim_start().len();
        let said = l.trim();
        let Some(from) = first else {
            first = Some(inside);
            end += l.len();
            continue;
        };
        if n + 1 >= line + DEFINED_LINES {
            break;
        }
        if said.is_empty() || inside > from {
            end += l.len();
            continue;
        }
        // At the level of its first line: what opens or closes its body.
        let level = inside == from;
        let opens = level && said.starts_with(['{', ')', ']']) || said.starts_with("where");
        let closes = level && (said.starts_with('}') || said == "end");
        if opens || closes {
            end += l.len();
        }
        if !opens {
            break;
        }
    }
    start..start + text[start..end].trim_end().len()
}

/// What goes beside the lines a question is about, the first pieces first,
/// each once; of one with no room, only its name is told to the person.
pub fn beside(pieces: Vec<Piece>, room: usize) -> Chosen {
    let mut chosen = Chosen::default();
    let mut left = room;
    let mut went: Vec<String> = Vec::new();
    for p in pieces {
        let text = p.part.text().trim().to_owned();
        if text.is_empty() || went.iter().any(|w| w.contains(&text)) {
            continue;
        }
        let before = match p.why {
            Why::Used => format!("Defined in {}, used by these lines:\n```\n", p.path),
            Why::Reported => "Problems reported in these lines:\n```\n".to_owned(),
            Why::Remembered => "What the team wrote down about this file:\n```\n".to_owned(),
            _ => format!("{}:\n```\n", p.path),
        };
        let after = "\n```\n\n";
        let of = p.part.lines();
        let mut lines = 0;
        let around = before.len() + after.len() + NOTE;
        if left >= around + text.len().min(LEAST) {
            let (part, cut) = p.part.at_most(left - around);
            lines = part.lines();
            left -= around + part.text().len();
            chosen.parts.extend([before.into(), part]);
            if cut {
                let note = format!("\n[… {} more lines]", of.saturating_sub(lines));
                chosen.parts.push(note.into());
            }
            chosen.parts.push(after.into());
            went.push(text);
        }
        chosen.sent.push(Sent {
            path: p.path,
            why: p.why,
            lines,
            of,
        });
    }
    chosen
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The changes of a file: so many lines of so many letters, added.
    fn file(path: &str, lines: usize, letters: usize) -> String {
        let mut out = format!(
            "diff --git a/{path} b/{path}\nindex 1..2 100644\n--- a/{path}\n+++ b/{path}\n@@ -1 +1 @@\n"
        );
        for n in 0..lines {
            out.push_str(&format!("+{n:0letters$}\n"));
        }
        out
    }

    fn text(c: &Chosen) -> String {
        c.parts.iter().map(Part::text).collect()
    }

    #[test]
    fn a_file_of_a_tool_does_not_take_the_place_of_the_code() {
        // Git names them in this order: cut at the end, no code would go.
        let diff = file("Cargo.lock", 900, 60) + &file("src/cart.rs", 40, 20);
        let c = choose(changes(&diff), 40_000);
        assert!(text(&c).contains(&file("src/cart.rs", 40, 20)));
        assert!(text(&c).contains("not shown here: Cargo.lock (905 lines)]"));
        let said: Vec<_> = c.sent.iter().map(|s| (s.why, s.lines, s.of)).collect();
        assert_eq!(said, [(Why::Generated, 0, 905), (Why::Changed, 45, 45)]);
        // With room for all, all goes, and nothing is said of it.
        let c = choose(changes(&diff), 100_000);
        assert_eq!(text(&c), diff);
        assert!(c.sent.iter().all(Sent::is_whole));
        // Alone, it is what there is to say.
        let c = choose(changes(&file("Cargo.lock", 900, 60)), 40_000);
        assert!(c.sent[0].lines > 600, "{:?}", c.sent);
    }

    #[test]
    fn a_long_file_leaves_their_place_to_the_others() {
        let diff = file("a.rs", 900, 60) + &file("b.rs", 900, 60) + &file("c.rs", 9, 20);
        let c = choose(changes(&diff), 20_000);
        let sent = text(&c);
        assert!(sent.len() <= 20_000, "{}", sent.len());
        assert!(sent.contains(&file("c.rs", 9, 20)), "the short one whole");
        let [a, b, short] = c.sent.as_slice() else {
            panic!("{:?}", c.sent);
        };
        assert!(
            a.lines.abs_diff(b.lines) <= 1 && a.lines > 100,
            "{a:?} {b:?}"
        );
        assert!(short.is_whole() && !a.is_whole());
        // What is said is what went.
        let rest = format!("[… {} more lines of this file]", a.of - a.lines);
        assert!(sent.contains(&rest), "{rest}");
        let went = sent.lines().filter(|l| !l.starts_with("[…")).count();
        assert_eq!(went, a.lines + b.lines + short.lines);
    }

    #[test]
    fn whatever_the_changes_the_room_is_kept_and_each_file_is_told() {
        for (count, lines) in [(1, 5_000), (30, 200), (700, 40), (4_000, 1)] {
            let diff: String = (0..count)
                .map(|n| file(&format!("src/part_{n}/module.rs"), lines, 50))
                .collect();
            for room in [0, 100, 3_000, 15_000, 40_000] {
                let c = choose(changes(&diff), room);
                let sent = text(&c);
                assert!(
                    sent.len() <= room.max(120),
                    "{count} {room}: {}",
                    sent.len()
                );
                assert_eq!(c.sent.len(), count, "each file is told");
                assert_eq!(sent, text(&choose(changes(&diff), room)));
            }
        }
    }

    #[test]
    fn a_private_file_is_told_without_its_lines() {
        let diff = file(".env", 3, 20) + &file("src/a.rs", 2, 20);
        let c = choose(changes(&diff), 40_000);
        let sent = text(&c);
        let (private, code) = sent.split_at(sent.find("diff --git a/src").unwrap());
        assert!(private.contains("+++ b/.env") && !private.contains("\n+0"));
        assert!(code.contains("\n+0"));
        assert_eq!((c.sent[0].why, c.sent[0].lines), (Why::Private, 0));
        assert!(!c.sent[0].is_whole() && c.sent[1].is_whole());
    }

    #[test]
    fn the_names_of_the_files() {
        let path = |block: &str| changes(block)[0].path.clone();
        assert_eq!(path(&file("src/été 1.rs", 1, 1)), "src/été 1.rs");
        let renamed = "diff --git a/one.rs b/two/one.rs\nsimilarity index 100%\nrename from one.rs\nrename to two/one.rs\n";
        assert_eq!(path(renamed), "two/one.rs");
        let gone = "diff --git a/one.rs b/one.rs\ndeleted file mode 100644\n--- a/one.rs\n+++ /dev/null\n@@ -1 +0,0 @@\n-x\n";
        assert_eq!(path(gone), "one.rs");
        let image = "diff --git a/art/logo 2.png b/art/logo 2.png\nBinary files a/art/logo 2.png and b/art/logo 2.png differ\n";
        assert_eq!(path(image), "art/logo 2.png");
        assert_eq!(
            path(
                "diff --cc src/a.rs\nindex 1,2..3\n--- a/src/a.rs\n+++ b/src/a.rs\n@@@ -1 -1 +1 @@@\n++x\n"
            ),
            "src/a.rs"
        );
        // A line of a file that looks like the start of another.
        let odd = file("notes.txt", 1, 1) + "+diff --git a/x b/x\n diff --git a/y b/y\n";
        assert_eq!(changes(&odd).len(), 1);
        assert!(changes("").is_empty());
    }

    #[test]
    fn the_room_of_a_question() {
        assert_eq!(room(0, 5_000, 40_000), 40_000);
        assert_eq!(room(16_000, 1_200, 40_000), 14_000);
        assert_eq!(room(100_000, 1_200, 40_000), 40_000);
        assert_eq!(room(1_000, 1_200, 40_000), 0);
    }

    /// A project of these files, by name.
    fn project(name: &str, files: &[(&str, &str)]) -> std::path::PathBuf {
        let root =
            std::env::temp_dir().join(format!("vyron-context-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for (path, text) in files {
            let path = root.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        root
    }

    /// The definitions `code` uses, in the first of these files, whose
    /// `around` the model has.
    fn found(
        name: &str,
        files: &[(&str, &str)],
        open: &[(&str, &str)],
        code: &str,
        around: Range<usize>,
    ) -> Vec<(String, String)> {
        let root = project(name, files);
        let open = open.iter().map(|(p, t)| ((*p).to_owned(), (*t).to_owned()));
        let project = Project {
            exclude: &Exclude::new(&["target"]),
            open: &open.collect(),
            index: &Index::new(&root),
            quick: false,
        };
        let text: Arc<str> = files[0].1.into();
        let all = used(
            &project,
            code,
            (files[0].0, &text, around),
            &AtomicBool::new(false),
        );
        std::fs::remove_dir_all(&root).unwrap();
        let shown = |p: Piece| (p.path.clone(), p.part.text().to_owned());
        all.into_iter().map(shown).collect()
    }

    #[test]
    fn the_definitions_the_code_uses_are_found() {
        let main =
            "fn far() -> u8 {\n    3\n}\n\nfn main() {\n    pay(Cart::new(), far(), run());\n}\n";
        let files = [
            ("src/main.rs", main),
            (
                "src/cart.rs",
                "pub struct Cart {\n    /// Of Nora.\n    items: Vec<u8>,\n}\n\npub fn pay<T>(cart: Cart)\nwhere\n    T: Copy,\n{\n    todo!()\n}\nfn new() {}\n",
            ),
            // The same name in three places: which one is meant is not known.
            ("src/a.rs", "fn run() {}\n"),
            ("src/b.rs", "fn run() {}\n"),
            ("src/c.rs", "fn run() {}\n"),
            ("src/pay.py", "def pay():\n    pass\n"),
            ("target/pay.rs", "fn pay() {}\n"),
        ];
        let code = "    pay(Cart::new(), far(), run());\n";
        let at = main.find("fn main").unwrap();
        let got = found("used", &files, &[], code, at..main.len());
        let pay = "pub fn pay<T>(cart: Cart)\nwhere\n    T: Copy,\n{\n    todo!()\n}";
        let cart = "pub struct Cart {\n    /// Of Nora.\n    items: Vec<u8>,\n}";
        let want = [
            ("src/cart.rs:6", pay),
            ("src/cart.rs:1", cart),
            ("src/cart.rs:12", "fn new() {}"),
            ("src/main.rs:1", "fn far() -> u8 {\n    3\n}"),
        ];
        let want = want.map(|(p, t)| (p.to_owned(), t.to_owned()));
        assert_eq!(got, want);
        // What the model has already does not go again.
        let got = found("seen", &files, &[], code, 0..main.len());
        assert!(got.iter().all(|(p, _)| p != "src/main.rs:1"), "{got:?}");
        // The text in the editor counts, not the one on the disk.
        let open = [("src/cart.rs", "\npub fn pay() -> u8 {\n    9\n}\n")];
        let got = found("open", &files, &open, "pay()", 0..main.len());
        assert_eq!(got[0].1, "pub fn pay() -> u8 {\n    9\n}");
        assert_eq!(got.len(), 1);
    }

    #[test]
    fn what_there_is_no_doubt_about_goes_first() {
        // Each `twice` is defined in two places, each `once` in one.
        let list = |name: &str, n: usize| {
            let one = |i| format!("fn {name}_{i}() {{}}\n");
            (0..n).map(one).collect::<String>()
        };
        let (twice, once) = (list("twice", 6), list("once", 12));
        let calls = |name: &str, n: usize| {
            let one = |i| format!("    {name}_{i}();\n");
            (0..n).map(one).collect::<String>()
        };
        let code = calls("twice", 6) + &calls("once", 12);
        let files = [
            ("main.rs", code.as_str()),
            ("a.rs", &twice),
            ("b.rs", &twice),
            ("c.rs", &once),
        ];
        let got = found("doubt", &files, &[], &code, 0..code.len());
        // All of those, and none that may be the wrong one.
        assert_eq!(got.len(), 12, "{got:?}");
        assert!(got.iter().all(|(p, _)| p.starts_with("c.rs:")), "{got:?}");
        // With room left, those too.
        let code = calls("twice", 2) + &calls("once", 1);
        let files = [("main.rs", code.as_str()), files[1], files[2], files[3]];
        let got = found("room-left", &files, &[], &code, 0..code.len());
        let paths: Vec<&str> = got.iter().map(|(p, _)| p.as_str()).collect();
        assert_eq!(paths, ["c.rs:1", "a.rs:1", "b.rs:1", "a.rs:2", "b.rs:2"]);
    }

    #[test]
    fn the_same_question_gives_the_same_context() {
        let code = "    pay(Cart::new());\n    tell(Cart::new());\n";
        let files = [
            ("main.rs", code),
            ("a.rs", "struct Cart {\n    n: u8,\n}\nfn new() {}\n"),
            ("b.rs", "struct Cart;\nfn pay() {}\n"),
            ("c.rs", "fn new() {}\nfn tell() {}\n"),
        ];
        // The files are on the disk in another order, the index is new, and
        // the maps of the program never list twice in the same order.
        let mut all = Vec::new();
        for n in 0..12 {
            let mut files = files;
            files[1..].rotate_left(n % 3);
            all.push(found(
                &format!("same-{n}"),
                &files,
                &[],
                code,
                0..code.len(),
            ));
        }
        assert_eq!(all[0].len(), 6, "{:?}", all[0]);
        assert!(all.iter().all(|one| *one == all[0]), "{all:?}");
        // Some of them open and not saved, the same.
        let open = found("same-open", &files, &files[1..], code, 0..code.len());
        assert_eq!(open, all[0]);
    }

    #[test]
    fn a_plain_word_is_not_looked_for() {
        let code =
            "let text = lines.count() + self.pay(3) + total_of(Cart::new(x1), run!(MAX), été());";
        let said = ["pay", "total_of", "Cart", "new", "run", "MAX", "été"];
        assert_eq!(names(code, false), said);
        assert_eq!(names("build now", true), ["build", "now"]);
    }

    #[test]
    fn a_private_file_gives_no_definition() {
        let files = [
            ("run.sh", "sign_in\n"),
            (".env.sh", "sign_in() {\n  echo hello-nora\n}\n"),
        ];
        assert!(crate::is_private(".env.sh"));
        assert_eq!(found("private", &files, &[], "sign_in", 0..8), []);
        let files = [files[0], ("env.sh", files[1].1)];
        assert_eq!(found("shared", &files, &[], "sign_in", 0..8).len(), 1);
    }

    #[test]
    fn what_goes_beside_holds_in_its_room_and_goes_once() {
        let piece = |path: &str, why, text: &str| Piece::new(path.into(), why, text.into());
        let long = "let price = 3;\n".repeat(200);
        let pieces = || {
            vec![
                piece("shop.rs", Why::Reported, "shop.rs:3: error: no such name"),
                piece("a.rs:1", Why::Used, "fn a() {}"),
                piece("b.rs:1", Why::Used, "fn a() {}"),
                piece("notes", Why::Remembered, "  \n"),
                piece("c.rs:1", Why::Used, &long),
                piece("d.rs:1", Why::Used, &long.replace('3', "4")),
            ]
        };
        let c = beside(pieces(), 2_000);
        assert!(text(&c).len() <= 2_000, "{}", text(&c).len());
        assert_eq!(text(&c).matches("fn a() {}").count(), 1);
        let said: Vec<_> = c.sent.iter().map(|s| s.path.as_str()).collect();
        assert_eq!(said, ["shop.rs", "a.rs:1", "c.rs:1", "d.rs:1"]);
        assert!(c.sent[1].is_whole());
        assert!(
            c.sent[2].lines > 50 && c.sent[2].lines < 200,
            "{:?}",
            c.sent
        );
        assert_eq!(c.sent[3].lines, 0);
        assert!(text(&c).contains("more lines]"));
        assert!(beside(pieces(), 0).parts.is_empty());
        assert_eq!(beside(pieces(), 20_000).parts.len(), 4 * 3);
    }
}
