//! What a proposal changes, read from the text of its difference.

/// What happens to a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum What {
    /// It is new.
    Added,
    /// It changes.
    Changed,
    /// It goes away.
    Removed,
    /// It takes another name, and may change too.
    Moved,
}

/// Where a line is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Side {
    /// Only before: it is taken away.
    Old,
    /// Only after: it is added.
    New,
    /// On both sides.
    Both,
}

/// A line of a difference.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatchLine {
    /// Where it is.
    pub side: Side,
    /// Its number before, from 1.
    pub old: Option<u32>,
    /// Its number after.
    pub new: Option<u32>,
    /// Its text.
    pub text: String,
}

/// Some lines that follow each other.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hunk {
    /// What Git writes beside its place: the function it is in, most often.
    pub about: String,
    /// Its lines.
    pub lines: Vec<PatchLine>,
}

/// What changes in a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilePatch {
    /// Its name after.
    pub path: String,
    /// Its name before.
    pub before: String,
    /// What happens to it.
    pub what: What,
    /// The lines that change. Empty for a file that is not text, or that the
    /// server finds too long to show.
    pub hunks: Vec<Hunk>,
}

impl FilePatch {
    /// How many lines are added, and taken away.
    pub fn counts(&self) -> (usize, usize) {
        let all = || self.hunks.iter().flat_map(|h| &h.lines);
        let of = |side| all().filter(|line| line.side == side).count();
        (of(Side::New), of(Side::Old))
    }
}

/// The two first lines of a hunk: `@@ -1,4 +2,6 @@ fn total()`.
fn place(line: &str) -> Option<(u32, u32, u32, u32, &str)> {
    let rest = line.strip_prefix("@@ -")?;
    let (places, about) = rest.split_once(" @@")?;
    let (old, new) = places.split_once(" +")?;
    let two = |text: &str| -> Option<(u32, u32)> {
        match text.split_once(',') {
            Some((at, count)) => Some((at.parse().ok()?, count.parse().ok()?)),
            None => Some((text.parse().ok()?, 1)),
        }
    };
    let ((old, olds), (new, news)) = (two(old)?, two(new)?);
    Some((old, olds, new, news, about.trim()))
}

/// The hunks of the difference of one file, as a server gives them. What
/// cannot be read is left out.
pub(super) fn hunks(text: &str) -> Vec<Hunk> {
    let mut all: Vec<Hunk> = Vec::new();
    // What is still to come of the hunk, on each side.
    let (mut olds, mut news) = (0, 0);
    let (mut old, mut new) = (0, 0);
    for line in text.lines() {
        if (olds, news) == (0, 0) {
            if let Some((o, os, n, ns, about)) = place(line) {
                (old, olds, new, news) = (o, os, n, ns);
                all.push(Hunk {
                    about: about.to_owned(),
                    lines: Vec::new(),
                });
            }
            continue;
        }
        let (side, text) = match line.split_at_checked(1) {
            Some(("+", text)) => (Side::New, text),
            Some(("-", text)) => (Side::Old, text),
            Some((" ", text)) => (Side::Both, text),
            // `\ No newline at end of file`.
            Some(("\\", _)) => continue,
            // An empty line whose space was cut on the way.
            None => (Side::Both, ""),
            _ => {
                (olds, news) = (0, 0);
                continue;
            }
        };
        let here = match side {
            Side::Old => (Some(old), None),
            Side::New => (None, Some(new)),
            Side::Both => (Some(old), Some(new)),
        };
        if here.0.is_some() {
            old += 1;
            olds = olds.saturating_sub(1);
        }
        if here.1.is_some() {
            new += 1;
            news = news.saturating_sub(1);
        }
        if let Some(hunk) = all.last_mut() {
            hunk.lines.push(PatchLine {
                side,
                old: here.0,
                new: here.1,
                text: text.to_owned(),
            });
        }
    }
    all
}

/// A name as Git writes it: between quotes when it has something else than
/// plain letters, `"a/caf\303\251.rs"`.
fn name(text: &str) -> String {
    let text = text.split('\t').next().unwrap_or(text);
    let Some(quoted) = text.strip_prefix('"').and_then(|t| t.strip_suffix('"')) else {
        return text.to_owned();
    };
    let mut bytes = Vec::with_capacity(quoted.len());
    let mut rest = quoted.bytes();
    while let Some(byte) = rest.next() {
        if byte != b'\\' {
            bytes.push(byte);
            continue;
        }
        match rest.next() {
            Some(b'n') => bytes.push(b'\n'),
            Some(b't') => bytes.push(b'\t'),
            Some(first @ b'0'..=b'3') => {
                let mut value = u32::from(first - b'0');
                for _ in 0..2 {
                    let digit = rest.next().unwrap_or(b'0');
                    value = value * 8 + u32::from(digit.saturating_sub(b'0') & 7);
                }
                bytes.push(value as u8);
            }
            Some(other) => bytes.push(other),
            None => {}
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// The files of a whole difference, as `git diff` writes it. The second one
/// tells whether some were left out, past `most`.
pub fn read_patches(text: &str, most: usize) -> (Vec<FilePatch>, bool) {
    let mut files = Vec::new();
    let mut starts: Vec<usize> = text
        .match_indices("diff --git ")
        .map(|(at, _)| at)
        .filter(|at| *at == 0 || text.as_bytes()[at - 1] == b'\n')
        .collect();
    starts.push(text.len());
    let cut = starts.len() > most + 1;
    for pair in starts.windows(2).take(most) {
        files.extend(one(&text[pair[0]..pair[1]]));
    }
    (files, cut)
}

/// One file of a whole difference.
fn one(text: &str) -> Option<FilePatch> {
    let body = text.find("\n@@ -").map_or(text.len(), |at| at + 1);
    let (head, body) = text.split_at(body);
    let said = |start: &str| head.lines().find_map(|line| line.strip_prefix(start));
    let side = |start: &str, folder: &str| {
        let name = name(said(start)?);
        (name != "/dev/null").then(|| name.strip_prefix(folder).unwrap_or(&name).to_owned())
    };
    let moved = |start: &str| said(start).map(name);
    let old = side("--- ", "a/").or_else(|| moved("rename from "));
    let new = side("+++ ", "b/").or_else(|| moved("rename to "));
    let (added, removed) = (said("new file mode"), said("deleted file mode"));
    // A file that is not text, or that only changes its rights, has its name
    // on the first line alone, twice.
    let first = || {
        let names = said("diff --git ")?;
        let half = names.len() / 2;
        let one = name(names.get(half + 1..)?);
        Some(one.strip_prefix("b/").unwrap_or(&one).to_owned())
    };
    let path = new.clone().or_else(|| old.clone()).or_else(first)?;
    let before = old.unwrap_or_else(|| path.clone());
    let what = match (added, removed) {
        (Some(_), _) => What::Added,
        (_, Some(_)) => What::Removed,
        _ if before != path => What::Moved,
        _ => What::Changed,
    };
    Some(FilePatch {
        path,
        before,
        what,
        hunks: hunks(body),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: &str = "diff --git a/src/a.rs b/src/a.rs\nindex 1..2 100644\n--- a/src/a.rs\n+++ b/src/a.rs\n\
@@ -1,3 +1,4 @@ fn total()\n one\n-two\n+2\n+2 and a half\n three\n\\ No newline at end of file\n\
@@ -10 +11 @@\n-diff --git a/x b/x\n+@@ -1 +1 @@\n\
diff --git a/new.txt b/new.txt\nnew file mode 100644\n--- /dev/null\n+++ b/new.txt\n@@ -0,0 +1 @@\n+hello\n\
diff --git a/gone.txt b/gone.txt\ndeleted file mode 100644\n--- a/gone.txt\n+++ /dev/null\n@@ -1 +0,0 @@\n-bye\n\
diff --git a/old name.txt b/new name.txt\nsimilarity index 100%\nrename from old name.txt\nrename to new name.txt\n\
diff --git a/logo.png b/logo.png\nindex 1..2 100644\nBinary files a/logo.png and b/logo.png differ\n\
diff --git \"a/caf\\303\\251.rs\" \"b/caf\\303\\251.rs\"\n--- \"a/caf\\303\\251.rs\"\n+++ \"b/caf\\303\\251.rs\"\n@@ -1 +1 @@\n-a\n+b\n";

    #[test]
    fn a_whole_difference_is_read_file_by_file() {
        let (files, cut) = read_patches(ALL, 100);
        assert!(!cut);
        let seen: Vec<(&str, &str, What, (usize, usize))> = files
            .iter()
            .map(|f| (f.path.as_str(), f.before.as_str(), f.what, f.counts()))
            .collect();
        assert_eq!(
            seen,
            [
                ("src/a.rs", "src/a.rs", What::Changed, (3, 2)),
                ("new.txt", "new.txt", What::Added, (1, 0)),
                ("gone.txt", "gone.txt", What::Removed, (0, 1)),
                ("new name.txt", "old name.txt", What::Moved, (0, 0)),
                ("logo.png", "logo.png", What::Changed, (0, 0)),
                ("café.rs", "café.rs", What::Changed, (1, 1)),
            ]
        );
        let first = &files[0];
        assert_eq!(first.hunks[0].about, "fn total()");
        let numbers: Vec<_> = first.hunks[0]
            .lines
            .iter()
            .map(|l| (l.old, l.new))
            .collect();
        let both = |a, b| (Some(a), Some(b));
        let wanted = [
            both(1, 1),
            (Some(2), None),
            (None, Some(2)),
            (None, Some(3)),
            both(3, 4),
        ];
        assert_eq!(numbers, wanted);
        // A line that looks like the start of something is a line.
        assert_eq!(first.hunks[1].lines[0].text, "diff --git a/x b/x");
        assert_eq!(first.hunks[1].lines[1].new, Some(11));
        assert_eq!(first.hunks.len(), 2);

        let (some, cut) = read_patches(ALL, 2);
        assert!(cut && some.len() == 2);
        assert_eq!(read_patches("", 5), (Vec::new(), false));
    }

    #[test]
    fn what_is_not_a_difference_gives_nothing() {
        for text in ["", "@@", "@@ -a,1 +1 @@\n+x", "+x\n-y", "@@ -1,2 +1,2 @@"] {
            assert!(hunks(text).iter().all(|h| h.lines.is_empty()), "{text}");
        }
        // Cut in the middle: what came is there.
        assert_eq!(hunks("@@ -1,9 +1,9 @@\n a\n-b\n")[0].lines.len(), 2);
    }
}
