//! What was copied or cut in VYRON, to paste again later: the last copies,
//! newest first. They stay in memory only, never on the disk.

use std::collections::VecDeque;

/// How many copies are kept.
pub const KEPT: usize = 30;

/// The longest copy kept, in characters: a bigger one is left out.
const LONGEST: usize = 1_000_000;

/// The copies, newest first.
#[derive(Debug, Default, Clone)]
pub struct History {
    items: VecDeque<String>,
}

impl History {
    /// Remembers a copy: on top, once.
    pub fn push(&mut self, text: &str) {
        if text.trim().is_empty() || text.chars().count() > LONGEST {
            return;
        }
        self.items.retain(|t| t != text);
        self.items.push_front(text.to_owned());
        self.items.truncate(KEPT);
    }

    /// The copies, newest first.
    pub fn items(&self) -> impl Iterator<Item = &String> {
        self.items.iter()
    }

    /// One copy, put back on top since it is used again.
    pub fn take(&mut self, index: usize) -> Option<String> {
        let text = self.items.remove(index)?;
        self.items.push_front(text.clone());
        Some(text)
    }

    /// Nothing was copied yet.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Forgets every copy.
    pub fn clear(&mut self) {
        self.items.clear();
    }
}

/// A copy in one line, to list it: its first line with text, cut short,
/// and how many lines it has.
pub fn preview(text: &str) -> (String, usize) {
    const SHOWN: usize = 80;
    let lines = text.lines().count().max(1);
    let first = text
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or_default();
    let mut shown: String = first.chars().take(SHOWN).collect();
    if first.chars().count() > SHOWN {
        shown.push('…');
    }
    (shown, lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_copy_is_on_top_once() {
        let mut h = History::default();
        for t in ["one", "two", "  ", "one"] {
            h.push(t);
        }
        let all: Vec<&String> = h.items().collect();
        assert_eq!(all, ["one", "two"]);
        // Pasting one again puts it on top.
        assert_eq!(h.take(1).as_deref(), Some("two"));
        assert_eq!(h.items().next().map(String::as_str), Some("two"));
        for k in 0..50 {
            h.push(&format!("copy {k}"));
        }
        assert_eq!(h.items().count(), KEPT);
        assert_eq!(h.items().next().map(String::as_str), Some("copy 49"));
        h.clear();
        assert!(h.is_empty());
    }

    #[test]
    fn a_copy_is_shown_by_its_first_line() {
        assert_eq!(
            preview("\n    fn main() {\n        println!();\n    }\n"),
            ("fn main() {".to_owned(), 4)
        );
        let (shown, lines) = preview(&"x".repeat(100));
        assert_eq!((shown.chars().count(), lines), (81, 1));
    }
}
