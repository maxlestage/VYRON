//! Breakpoints and bookmarks of a document, kept on their lines as the text changes.

use vyron_editor::{Rope, TextVersion};

/// A breakpoint of a document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mark {
    /// Its line, from 0.
    pub line: usize,
    /// Whether the debugger could place it; `None` before it was asked.
    pub verified: Option<bool>,
}

/// The breakpoints of a document; they follow its text as it changes.
#[derive(Debug, Clone, Default)]
pub struct Breakpoints {
    /// The breakpoints, by line.
    pub marks: Vec<Mark>,
    /// They changed since they were last sent to the debugger.
    pub dirty: bool,
    rope: Option<Rope>,
    version: TextVersion,
}

impl Breakpoints {
    /// Breakpoints at these lines.
    pub fn at(lines: &[usize]) -> Breakpoints {
        let mut b = Breakpoints::default();
        for &line in lines {
            b.toggle(line);
        }
        b.dirty = false;
        b
    }

    /// Whether there is one at a line.
    pub fn has(&self, line: usize) -> bool {
        self.marks.iter().any(|m| m.line == line)
    }

    /// The lines of the breakpoints, in order.
    pub fn lines(&self) -> Vec<usize> {
        self.marks.iter().map(|m| m.line).collect()
    }

    /// Puts one at a line, or takes it away.
    pub fn toggle(&mut self, line: usize) {
        match self.marks.binary_search_by_key(&line, |m| m.line) {
            Ok(i) => {
                self.marks.remove(i);
            }
            Err(i) => self.marks.insert(
                i,
                Mark {
                    line,
                    verified: None,
                },
            ),
        }
        self.dirty = true;
    }

    /// Moves the breakpoints with the changes of the text: those below a
    /// change move with their line; those of lines taken away go to the
    /// first line of the change.
    pub fn follow(&mut self, rope: &Rope, version: TextVersion) {
        if self.rope.is_some() && self.version == version {
            return;
        }
        if let Some(old) = self.rope.take()
            && !self.marks.is_empty()
            && let Some(change) = moved_lines(&old, rope)
        {
            let mut moved: Vec<Mark> = self
                .marks
                .iter()
                .map(|&m| Mark {
                    line: change.line(m.line),
                    ..m
                })
                .collect();
            moved.dedup_by_key(|m| m.line);
            self.marks = moved;
            self.dirty = true;
        }
        let lines = rope.len_lines();
        let before = self.marks.len();
        self.marks.retain(|m| m.line < lines);
        self.dirty |= self.marks.len() != before;
        self.rope = Some(rope.clone());
        self.version = version;
    }
}

/// How lines moved between two versions of a text: the first line of the
/// change, and where the change ended before and ends now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Moved {
    from: usize,
    old_end: usize,
    new_end: usize,
    /// Lines were only put before the line `from`: it moves down whole.
    pub before: bool,
}

impl Moved {
    /// Where a line is now: those below the change move with it; those of
    /// lines taken away go to the first line of the change.
    pub fn line(self, line: usize) -> usize {
        if self.before && line >= self.from {
            line + self.new_end - self.old_end
        } else if line <= self.from {
            line
        } else if line <= self.old_end {
            self.from.min(self.new_end)
        } else {
            line + self.new_end - self.old_end
        }
    }
}

/// How lines moved from `old` to `new`; None when no line came or went.
pub fn moved_lines(old: &Rope, new: &Rope) -> Option<Moved> {
    let prefix = old.common_prefix(new);
    let shortest = old.len_chars().min(new.len_chars());
    let suffix = old.common_suffix(new).min(shortest - prefix);
    let from = old.char_to_line(prefix);
    let old_end = old.char_to_line(old.len_chars() - suffix);
    let new_end = new.char_to_line(new.len_chars() - suffix);
    let before = old.len_chars() - suffix == prefix && old.line_to_char(from) == prefix;
    (old_end != new_end).then_some(Moved {
        from,
        old_end,
        new_end,
        before: before && new_end > old_end,
    })
}
