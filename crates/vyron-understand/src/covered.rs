//! The lines of the code that the tests run through, and those they never
//! reach: measured by the tool of the tests itself, while they run, and read
//! in the report it writes.
//!
//! A line that ran is not a line that was checked: a test may go through it
//! and look at nothing.

pub(crate) mod ask;
mod read;

pub use ask::{Lack, measures};
pub(crate) use read::{Before, read};

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use vyron_core::safe_file::{self, How};
use vyron_filesystem::projects::Project;

/// The most files kept.
const MOST_FILES: usize = 20_000;
/// The largest file of code whose lines are kept, in bytes.
const LARGEST: u64 = 8 * 1024 * 1024;

/// What the tests did of a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    /// One of them ran it.
    Tried,
    /// None did.
    Never,
}

/// The lines of a file when the tests ran.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Lines {
    /// A letter for each line: `+` for one that ran, `-` for one that did
    /// not, `.` where there is nothing to run.
    marks: String,
    /// What each line was, in a number: those that change since say nothing
    /// any more.
    was: Vec<u32>,
}

/// Whether a line does something: one with a brace alone, or a remark, was
/// written for nobody to run, whatever its tool says of it.
fn does_something(line: &str) -> bool {
    let line = line.trim_start();
    let remark = ["//", "/*", "* ", "<!--"];
    line.contains(char::is_alphanumeric) && !remark.iter().any(|start| line.starts_with(start))
}

/// Whether a line says a class: some tools count there the constructor that
/// nobody wrote, which never runs in a class that only has functions.
fn says_a_class(line: &str) -> bool {
    let words = line.split_whitespace();
    let word = |w: &&str| w.chars().all(|c| c.is_ascii_lowercase());
    let mut own = words.take_while(word);
    own.any(|w| matches!(w, "class" | "object" | "struct"))
}

/// The number of a line, whatever ends it.
fn number(line: &str) -> u32 {
    let line = line.trim_end();
    line.bytes().fold(0x811c_9dc5, |hash, byte| {
        (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
    })
}

impl Lines {
    /// Those of a text, with what a report says of some of them, from 1.
    pub(crate) fn new(text: &str, found: &BTreeMap<usize, bool>) -> Lines {
        let was: Vec<u32> = text.lines().map(number).collect();
        let mark = |(line, text): (usize, &str)| match found.get(&(line + 1)) {
            Some(ran) if does_something(text) => match ran {
                true => '+',
                false if says_a_class(text) => '.',
                false => '-',
            },
            _ => '.',
        };
        Lines {
            marks: text.lines().enumerate().map(mark).collect(),
            was,
        }
    }

    fn marks(&self) -> impl Iterator<Item = Option<Mark>> + '_ {
        self.marks.bytes().map(|mark| match mark {
            b'+' => Some(Mark::Tried),
            b'-' => Some(Mark::Never),
            _ => None,
        })
    }

    /// How many lines ran, of those there are to run.
    pub fn count(&self) -> (usize, usize) {
        let ran = self.marks().filter(|m| *m == Some(Mark::Tried)).count();
        (ran, self.marks().flatten().count())
    }

    /// The marks of the lines of `text`, which the file is now: none for one
    /// that changed since, as nothing tells what the tests do of it.
    pub fn now(&self, text: &str) -> Vec<Option<Mark>> {
        let now: Vec<u32> = text.lines().map(number).collect();
        let marks: Vec<Option<Mark>> = self.marks().collect();
        if now == self.was {
            return marks;
        }
        let mut out = vec![None; now.len()];
        let (mut old, mut new) = (0, 0);
        let mut same = |old: usize, new: usize, long: usize| {
            for i in 0..long {
                if let (Some(to), Some(from)) = (out.get_mut(new + i), marks.get(old + i)) {
                    *to = *from;
                }
            }
        };
        for hunk in vyron_git::diff_lines(&self.was, &now) {
            same(old, new, hunk.new.start.saturating_sub(new));
            (old, new) = (hunk.old.end, hunk.new.end);
        }
        same(old, new, now.len().saturating_sub(new));
        out
    }
}

/// What the tests ran of a project.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Covered {
    /// When, in seconds since 1970.
    pub at: i64,
    /// The command of the tests.
    pub command: String,
    /// Its files of code, by their path from the root, with `/`.
    pub files: BTreeMap<String, Lines>,
}

impl Covered {
    /// The lines of a file, relative to the root.
    pub fn of(&self, file: &Path) -> Option<&Lines> {
        self.files.get(&*file.to_string_lossy().replace('\\', "/"))
    }

    /// Its files but those of the tests: they run themselves.
    fn tested(&self) -> impl Iterator<Item = (&String, &Lines)> {
        let files = self.files.iter();
        files.filter(|(file, _)| !crate::change::is_test(Path::new(file)))
    }

    /// How many lines ran, of those there are to run, but for the files of
    /// the tests.
    pub fn count(&self) -> (usize, usize) {
        let counts = self.tested().map(|(_, lines)| lines.count());
        counts.fold((0, 0), |all, one| (all.0 + one.0, all.1 + one.1))
    }

    /// The files with lines that never ran, but those of the tests, the ones
    /// with the most first: each with these, from 1.
    pub fn never(&self) -> Vec<(&str, Vec<usize>)> {
        let never = |lines: &Lines| -> Vec<usize> {
            let marks = lines.marks().enumerate();
            let never = marks.filter(|(_, mark)| *mark == Some(Mark::Never));
            never.map(|(line, _)| line + 1).collect()
        };
        let files = self.tested();
        let mut out: Vec<_> = files.map(|(file, l)| (&**file, never(l))).collect();
        out.retain(|(_, lines)| !lines.is_empty());
        out.sort_by_key(|(file, lines)| (std::cmp::Reverse(lines.len()), *file));
        out
    }
}

/// Lines in a few words, as `4–6, 9`: the first `most` of these runs.
pub fn ranges(lines: &[usize], most: usize) -> String {
    let runs: Vec<&[usize]> = lines.chunk_by(|a, b| a + 1 == *b).collect();
    let mut shown: Vec<String> = runs
        .iter()
        .take(most)
        .map(|run| match run {
            [only] => only.to_string(),
            run => format!("{}–{}", run[0], run[run.len() - 1]),
        })
        .collect();
    if runs.len() > most {
        shown.push("…".to_owned());
    }
    shown.join(", ")
}

/// The last measure of a project, in a file of VYRON.
#[derive(Debug, Clone)]
pub struct Kept(PathBuf);

impl Kept {
    /// That of a project, in a folder of VYRON.
    pub fn of(dir: &Path, project: &Project) -> Kept {
        Kept(project.file(dir, ".json"))
    }

    /// The measure; none when there is none, or one of another VYRON.
    pub fn read(&self) -> Option<Covered> {
        let text = std::fs::read_to_string(&self.0).ok()?;
        serde_json::from_str(&text).ok()
    }

    /// Keeps a measure in place of the last one.
    pub fn write(&self, covered: &Covered) -> std::io::Result<()> {
        let text = serde_json::to_string(covered)?;
        safe_file::write(&self.0, text.as_bytes(), How::default(), |_| false)
    }

    /// Forgets it.
    pub fn clear(&self) -> std::io::Result<()> {
        match std::fs::remove_file(&self.0) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &str, tried: &[usize], never: &[usize]) -> Lines {
        let found = tried.iter().map(|l| (*l, true));
        Lines::new(
            text,
            &found.chain(never.iter().map(|l| (*l, false))).collect(),
        )
    }

    fn shown(marks: Vec<Option<Mark>>) -> String {
        let letter = |mark: Option<Mark>| match mark {
            Some(Mark::Tried) => '+',
            Some(Mark::Never) => '-',
            None => '.',
        };
        marks.into_iter().map(letter).collect()
    }

    #[test]
    fn a_line_keeps_its_mark_until_it_changes() {
        let text = "fn a() {\n    one();\n    two();\n}\n";
        let kept = lines(text, &[1, 2, 4], &[3]);
        assert_eq!(kept.count(), (2, 3));
        assert_eq!(shown(kept.now(text)), "++-.");
        assert_eq!(shown(kept.now(&text.replace('\n', "\r\n"))), "++-.");
        // One added, one written again, one gone, all of them.
        let added = "// a\nfn a() {\n    one();\n    new();\n    two();\n}\n";
        assert_eq!(shown(kept.now(added)), ".++.-.");
        let changed = text.replace("two()", "three()");
        assert_eq!(shown(kept.now(&changed)), "++..");
        let less = text.replace("    one();\n", "");
        assert_eq!(shown(kept.now(&less)), "+-.");
        assert_eq!(shown(kept.now("")), "");
        assert_eq!(shown(kept.now("nothing\nof it\n")), "..");
    }

    #[test]
    fn lines_are_said_in_a_few_words() {
        assert_eq!(ranges(&[], 3), "");
        assert_eq!(ranges(&[4, 5, 6, 9], 3), "4–6, 9");
        assert_eq!(ranges(&[1, 3, 5, 6, 8], 2), "1, 3, …");
    }

    #[test]
    fn what_nobody_wrote_to_run_has_no_mark() {
        let text = "public final class Cart {\n  // later\n  int classes = 0;\n\n  });\n}";
        let kept = lines(text, &[], &[1, 2, 3, 4, 5, 6]);
        assert_eq!(shown(kept.now(text)), "..-...");
    }

    #[test]
    fn a_measure_is_kept_for_the_next_time() {
        let dir = std::env::temp_dir().join(format!("vyron-covered-{}", std::process::id()));
        let kept = Kept(dir.join("measures/shop.json"));
        assert_eq!(kept.read(), None);
        let file = |never: &[usize]| lines("a\nb\nc\n", &[1], never);
        let files = [
            ("src/a.rs", file(&[2])),
            ("src/b.rs", file(&[2, 3])),
            ("src/c.rs", file(&[])),
        ];
        let covered = Covered {
            at: 1_798_430_000,
            command: "cargo test".into(),
            files: files
                .map(|(name, lines)| (name.to_owned(), lines))
                .into_iter()
                .chain([("tests/a.rs".to_owned(), file(&[2]))])
                .collect(),
        };
        kept.write(&covered).unwrap();
        assert_eq!(kept.read().as_ref(), Some(&covered));
        assert_eq!(
            covered.count(),
            (3, 6),
            "those of the tests are not counted"
        );
        assert_eq!(
            covered.never(),
            [("src/b.rs", vec![2, 3]), ("src/a.rs", vec![2])]
        );
        assert_eq!(covered.of(Path::new("src/a.rs")), Some(&file(&[2])));
        std::fs::write(&kept.0, "{\"at\": \"later\"}").unwrap();
        assert_eq!(kept.read(), None);
        kept.clear().unwrap();
        kept.clear().unwrap();
        assert_eq!(kept.read(), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
