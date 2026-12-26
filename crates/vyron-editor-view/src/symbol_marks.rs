//! The other places of the symbol under the caret, as the language server
//! knows them: the same variable and not a word of a comment or a string
//! that happens to be spelled the same, the places it is given a value
//! told apart. Asked when the caret rests; while there is no answer, the
//! editor marks the words spelled the same.

use std::sync::Arc;
use vyron_editor::TextVersion;

/// How long the caret rests before asking.
pub const PAUSE: f64 = 0.25;

/// How long an answer is awaited before asking again.
pub const PATIENCE: f64 = 10.0;

/// A place of the symbol, on one line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mark {
    /// The line, from 0.
    pub line: usize,
    /// Its first character in the line.
    pub start: usize,
    /// The character after it.
    pub end: usize,
    /// The symbol is given a value there.
    pub write: bool,
}

/// Where the caret is: the version of the text and the character.
pub type Key = (TextVersion, usize);

/// The places of the symbol under the caret of a document.
#[derive(Debug, Clone, Default)]
pub struct Marks {
    /// The places, in the order of the text.
    pub list: Arc<Vec<Mark>>,
    /// Where the caret was when they were worked out.
    pub answered_for: Option<Key>,
    /// Where the caret came to rest, and when.
    pub seen: Option<(Key, f64)>,
    /// Where the caret was when they were last asked, and when.
    pub asked: Option<(Key, f64)>,
    /// An answer is awaited.
    pub waiting: bool,
    /// No server could answer when they were asked, with the count of the
    /// servers ready then: asked again once one more is.
    pub no_server: Option<u64>,
}

impl Marks {
    /// The places to show for the caret at `caret` (its line and column
    /// too) in the version `version` of the text: None when the server has
    /// not said, or found nothing there.
    pub fn at(
        &self,
        version: TextVersion,
        caret: usize,
        line: usize,
        column: usize,
    ) -> Option<&Arc<Vec<Mark>>> {
        let (v, at) = self.answered_for?;
        if v != version || self.list.is_empty() {
            return None;
        }
        // Still on the same symbol: its places stay.
        let on = at == caret
            || self
                .list
                .iter()
                .any(|m| m.line == line && m.start <= column && column <= m.end);
        on.then_some(&self.list)
    }

    /// The answer for a place of the caret.
    pub fn answered(&mut self, version: TextVersion, caret: usize, list: Vec<Mark>) {
        self.list = Arc::new(list);
        self.answered_for = Some((version, caret));
        self.waiting = false;
    }

    /// The places of a line.
    pub fn of_line(list: &[Mark], line: usize) -> impl Iterator<Item = &Mark> {
        let from = list.partition_point(|m| m.line < line);
        list[from..].iter().take_while(move |m| m.line == line)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(n: u64) -> TextVersion {
        TextVersion::for_tests(n)
    }

    fn mark(line: usize, start: usize, end: usize) -> Mark {
        Mark {
            line,
            start,
            end,
            write: false,
        }
    }

    #[test]
    fn the_places_stay_while_the_caret_is_on_the_symbol() {
        let mut m = Marks::default();
        assert!(m.at(v(1), 10, 0, 10).is_none());
        m.answered(
            v(1),
            10,
            vec![mark(0, 8, 13), mark(2, 4, 9), mark(2, 12, 17)],
        );
        assert_eq!(m.at(v(1), 10, 0, 10).map(|l| l.len()), Some(3));
        // Further along the same name, or at its end.
        assert!(m.at(v(1), 13, 0, 13).is_some());
        assert!(m.at(v(1), 44, 2, 15).is_some());
        // Elsewhere, or once the text changed.
        assert!(m.at(v(1), 20, 0, 20).is_none());
        assert!(m.at(v(2), 10, 0, 10).is_none());
        assert_eq!(Marks::of_line(&m.list, 2).count(), 2);
        assert_eq!(Marks::of_line(&m.list, 1).count(), 0);
        // Nothing found: the words spelled the same are shown instead.
        m.answered(v(1), 10, Vec::new());
        assert!(m.at(v(1), 10, 0, 10).is_none());
    }
}
