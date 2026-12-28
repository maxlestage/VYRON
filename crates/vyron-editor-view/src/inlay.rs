//! Inlay hints: what the language server worked out, written in grey in
//! the text — the type of a variable, the names of the parameters of a
//! call. They are asked when the typing pauses, for the document shown.

use std::sync::Arc;
use vyron_editor::TextVersion;

/// The least time between two questions, while the text changes.
pub const PAUSE: f64 = 0.5;

/// How long before asking again when no server could answer.
pub const RETRY: f64 = 2.0;

/// How long an answer is awaited before asking again.
pub const PATIENCE: f64 = 10.0;

/// How many times in a row a refused question is asked again for the same
/// text: a minute, as for the lenses.
pub const MOST_REFUSED: u32 = 30;

/// A hint, where it goes in the text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hint {
    /// The line, from 0.
    pub line: usize,
    /// The character of the line it goes before.
    pub column: usize,
    /// What it says, with its spaces around.
    pub text: String,
    /// A square of this colour instead of words: the colour written after
    /// it in the text.
    pub swatch: Option<egui::Color32>,
}

/// The hints of a document.
#[derive(Debug, Clone, Default)]
pub struct Hints {
    /// The hints, in the order of the text.
    pub list: Arc<Vec<Hint>>,
    /// The version of the text they were worked out for.
    pub version: Option<TextVersion>,
    /// The lines they were asked for; None: all of them. On a big file,
    /// only those around the lines shown.
    pub window: Option<std::ops::Range<usize>>,
    /// When they were last asked, and for which version.
    pub asked: Option<(TextVersion, f64)>,
    /// An answer is awaited.
    pub waiting: bool,
    /// The server said it knows more: asked again, the answer shown meanwhile.
    pub refresh: bool,
    /// No server could answer the last time.
    pub failed: bool,
    /// How many times in a row the server refused to answer.
    pub refused: u32,
}

impl Hints {
    /// The hints of the lines `first..=last`.
    pub fn of_lines(&self, first: usize, last: usize) -> &[Hint] {
        let from = self.list.partition_point(|h| h.line < first);
        let to = self.list.partition_point(|h| h.line <= last);
        &self.list[from..to.max(from)]
    }

    /// The answer for a version of the text.
    pub fn answered(
        &mut self,
        version: TextVersion,
        list: Vec<Hint>,
        window: Option<std::ops::Range<usize>>,
    ) {
        self.list = Arc::new(list);
        self.version = Some(version);
        self.window = window;
        self.waiting = false;
        self.refused = 0;
    }

    /// The server could not answer, busy reading the project: what is shown
    /// is of before. Asked again a little later, a few times at most.
    pub fn refused(&mut self) {
        self.waiting = false;
        // Without an answer yet for this text, it is asked again anyway.
        let current = self.version;
        if current.is_some() && current == self.asked.map(|(v, _)| v) {
            self.refused += 1;
            if self.refused <= MOST_REFUSED {
                self.refresh = true;
                self.failed = true;
            }
        }
    }
}

/// A hint's text, with the spaces the server asked around it.
pub fn text(label: &str, left: bool, right: bool) -> String {
    let mut s = String::new();
    if left {
        s.push(' ');
    }
    s.push_str(label);
    if right {
        s.push(' ');
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hints_of_some_lines() {
        let hint = |line, column| Hint {
            line,
            column,
            text: ": i32".into(),
            swatch: None,
        };
        let mut h = Hints::default();
        h.answered(
            TextVersion::for_tests(3),
            vec![hint(0, 5), hint(2, 1), hint(2, 7), hint(9, 0)],
            None,
        );
        assert_eq!(h.of_lines(2, 2).len(), 2);
        assert_eq!(h.of_lines(1, 8).len(), 2);
        assert!(h.of_lines(3, 8).is_empty());
        assert_eq!(h.of_lines(0, 100).len(), 4);
        assert_eq!(text("count:", false, true), "count: ");
    }
}
