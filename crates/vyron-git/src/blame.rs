//! Who wrote each line of a file, and when: `git blame` of the last commit,
//! followed through the changes not yet committed.

use crate::diff::Hunk;
use std::collections::HashMap;

/// A commit, as blame tells it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Commit {
    /// Its full hash.
    pub hash: String,
    /// Who wrote it.
    pub author: String,
    /// Their address, without the `<>`.
    pub email: String,
    /// When, in seconds since 1970.
    pub time: i64,
    /// The time zone of the author: `+0100`.
    pub zone: String,
    /// The first line of its message.
    pub summary: String,
}

impl Commit {
    /// The first 8 characters of the hash.
    pub fn short(&self) -> &str {
        &self.hash[..self.hash.len().min(8)]
    }

    /// The time of the commit where the author was: `2026-12-05 19:15 +0100`.
    pub fn local_time(&self) -> String {
        let z = self.zone.as_bytes();
        let offset = if z.len() == 5 {
            let n = |i: usize| i64::from(z[i].wrapping_sub(b'0'));
            let minutes = (n(1) * 10 + n(2)) * 60 + n(3) * 10 + n(4);
            if z[0] == b'-' { -minutes } else { minutes }
        } else {
            0
        };
        let t = self.time + offset * 60;
        let (days, secs) = (t.div_euclid(86_400), t.rem_euclid(86_400));
        let (y, m, d) = civil(days);
        format!(
            "{y:04}-{m:02}-{d:02} {:02}:{:02} {}",
            secs / 3600,
            secs % 3600 / 60,
            self.zone
        )
    }
}

/// The date of a day counted from 1970-01-01 (Howard Hinnant's algorithm).
fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

/// Who wrote each line of the last commit of a file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Blame {
    /// The commits, each once.
    pub commits: Vec<Commit>,
    /// For each line of the file at the last commit, its commit in `commits`.
    pub lines: Vec<usize>,
}

impl Blame {
    /// The commit of a line of the text as it is now, given the blocks
    /// changed since the last commit: `None` for a line not committed yet.
    pub fn commit_of(&self, hunks: &[Hunk], line: usize) -> Option<&Commit> {
        let old = old_line(hunks, line)?;
        self.commits.get(*self.lines.get(old)?)
    }
}

/// The line of the last commit that a line of the text now was; `None` if it
/// was added or changed since.
pub fn old_line(hunks: &[Hunk], line: usize) -> Option<usize> {
    let mut delta = 0isize;
    for h in hunks {
        if h.new.contains(&line) {
            return None;
        }
        if h.new.start > line {
            break;
        }
        delta = h.old.end as isize - h.new.end as isize;
    }
    usize::try_from(line as isize + delta).ok()
}

/// Reads `git blame --porcelain`.
pub fn parse(text: &str) -> Blame {
    let mut blame = Blame::default();
    let mut index: HashMap<String, usize> = HashMap::new();
    let mut current: Option<usize> = None;
    let mut line = 0usize;
    for l in text.lines() {
        if let Some(_content) = l.strip_prefix('\t') {
            if let Some(c) = current {
                if blame.lines.len() <= line {
                    blame.lines.resize(line + 1, c);
                }
                blame.lines[line] = c;
            }
            continue;
        }
        let mut words = l.split(' ');
        let first = words.next().unwrap_or_default();
        if first.len() == 40 && first.bytes().all(|b| b.is_ascii_hexdigit()) {
            // `<hash> <line before> <line now> [<lines in the group>]`
            let _before = words.next();
            line = words
                .next()
                .and_then(|n| n.parse::<usize>().ok())
                .unwrap_or(1)
                .saturating_sub(1);
            let next = blame.commits.len();
            let i = *index.entry(first.to_owned()).or_insert(next);
            if i == next {
                blame.commits.push(Commit {
                    hash: first.to_owned(),
                    ..Commit::default()
                });
            }
            current = Some(i);
            continue;
        }
        let (Some(c), Some((key, value))) = (current, l.split_once(' ')) else {
            continue;
        };
        let commit = &mut blame.commits[c];
        match key {
            "author" => commit.author = value.to_owned(),
            "author-mail" => {
                commit.email = value
                    .trim_start_matches('<')
                    .trim_end_matches('>')
                    .to_owned();
            }
            "author-time" => commit.time = value.parse().unwrap_or(0),
            "author-tz" => commit.zone = value.to_owned(),
            "summary" => commit.summary = value.to_owned(),
            _ => {}
        }
    }
    blame
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff::HunkKind;

    #[test]
    fn porcelain_is_read() {
        let a = "a".repeat(40);
        let b = "b".repeat(40);
        let text = format!(
            "{a} 1 1 2\nauthor Ada\nauthor-mail <ada@example.com>\nauthor-time 86400\nauthor-tz +0130\nsummary First\nfilename f\n\tone\n{a} 2 2\n\ttwo\n{b} 3 3 1\nauthor Bob\nauthor-time 0\nauthor-tz -0500\nsummary Second\nfilename f\n\tthree\n"
        );
        let blame = parse(&text);
        assert_eq!(blame.lines, [0, 0, 1]);
        assert_eq!(blame.commits[0].author, "Ada");
        assert_eq!(blame.commits[0].email, "ada@example.com");
        assert_eq!(blame.commits[0].short(), "aaaaaaaa");
        assert_eq!(blame.commits[0].local_time(), "1970-01-02 01:30 +0130");
        assert_eq!(blame.commits[1].local_time(), "1969-12-31 19:00 -0500");
        assert_eq!(blame.commits[1].summary, "Second");
    }

    #[test]
    fn lines_are_followed_through_the_changes() {
        // Old: a b c d e ; now: a X c e new (b changed, d deleted, new added).
        let hunks = [
            Hunk {
                kind: HunkKind::Modified,
                old: 1..2,
                new: 1..2,
            },
            Hunk {
                kind: HunkKind::Deleted,
                old: 3..4,
                new: 3..3,
            },
            Hunk {
                kind: HunkKind::Added,
                old: 5..5,
                new: 4..5,
            },
        ];
        let lines: Vec<Option<usize>> = (0..5).map(|l| old_line(&hunks, l)).collect();
        assert_eq!(lines, [Some(0), None, Some(2), Some(4), None]);
    }
}
