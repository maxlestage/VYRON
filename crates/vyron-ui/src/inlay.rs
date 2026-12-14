//! Inlay hints: what the language server worked out, written in grey in
//! the text — the type of a variable, the names of the parameters of a
//! call. They are asked when the typing pauses, for the document shown.

use crate::workbench::Workbench;
use std::sync::Arc;

/// The least time between two questions, while the text changes.
const PAUSE: f64 = 0.5;
/// How long before asking again when no server could answer.
const RETRY: f64 = 2.0;
/// How long an answer is awaited before asking again.
const PATIENCE: f64 = 10.0;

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
    pub version: Option<u64>,
    /// The lines they were asked for; None: all of them. On a big file,
    /// only those around the lines shown.
    pub window: Option<std::ops::Range<usize>>,
    /// When they were last asked, and for which version.
    asked: Option<(u64, f64)>,
    /// An answer is awaited.
    pub(crate) waiting: bool,
    /// The server said it knows more: asked again, the answer shown meanwhile.
    pub(crate) refresh: bool,
    /// No server could answer the last time.
    failed: bool,
}

impl Hints {
    /// The hints of the lines `first..=last`.
    pub fn of_lines(&self, first: usize, last: usize) -> &[Hint] {
        let from = self.list.partition_point(|h| h.line < first);
        let to = self.list.partition_point(|h| h.line <= last);
        &self.list[from..to.max(from)]
    }

    /// The answer for a version of the text.
    pub(crate) fn answered(
        &mut self,
        version: u64,
        list: Vec<Hint>,
        window: Option<std::ops::Range<usize>>,
    ) {
        self.list = Arc::new(list);
        self.version = Some(version);
        self.window = window;
        self.waiting = false;
    }
}

impl Workbench {
    /// Asks the hints of the document shown when its text changed and the
    /// typing paused.
    pub(crate) fn inlay_tick(&mut self, ctx: &egui::Context) {
        if !self.settings.editor.inlay_hints {
            return;
        }
        let Some(index) = self.active else {
            return;
        };
        let now = self.now;
        let doc = &self.docs[index];
        if doc.path.is_none() {
            return;
        }
        let version = doc.buffer.version();
        let hints = &doc.view.inlay;
        // On a big file, asked again once the lines shown leave those asked.
        let seen = crate::lsp::covers(hints.window.as_ref(), &doc.view.shown);
        if hints.version == Some(version) && !hints.refresh && seen {
            return;
        }
        if let Some((asked, at)) = hints.asked {
            let since = now - at;
            if hints.waiting && asked == version && since < PATIENCE {
                return;
            }
            let wait = if hints.failed { RETRY } else { PAUSE };
            if since < wait {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(wait - since + 0.05));
                return;
            }
        }
        let asked = self.lsp_inlay_request(index);
        let hints = &mut self.docs[index].view.inlay;
        hints.asked = Some((version, now));
        hints.refresh = false;
        hints.waiting = asked;
        hints.failed = !asked;
        if !asked {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(RETRY + 0.05));
        }
    }
}

/// A hint's text, with the spaces the server asked around it.
pub(crate) fn text(label: &str, left: bool, right: bool) -> String {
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
            3,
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
