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
use std::path::Path;
use std::sync::Arc;
use vyron_understand::radar::is_lock_file;
use vyron_understand::repo_weight::is_generated;

/// The least of a file that is worth sending, in bytes: under it, only its
/// name goes.
const LEAST: usize = 400;
/// The room kept for what is said of the lines left out of a file.
const NOTE: usize = 60;
/// The most room for the names of the files left out.
const NAMES: usize = 2_000;

/// Why a piece is there, or is not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// The person changed this file.
    Changed,
    /// It changed, but a tool writes it: a lock file, a built one.
    Generated,
    /// It changed, and is private: only its name goes.
    Private,
}

/// A piece that could go with a question.
#[derive(Clone)]
pub struct Piece {
    /// The file it is from, as Git names it.
    pub path: String,
    /// Why it is there.
    pub why: Why,
    part: Part,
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
}
