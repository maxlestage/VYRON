//! Bookmarks: lines to come back to, in any open file. They follow the
//! text as it changes, and are kept with the session.

use crate::workbench::Workbench;

impl Workbench {
    /// Puts a bookmark on the line of the caret, or takes it away.
    pub(crate) fn toggle_bookmark(&mut self) {
        if let Some(d) = self.active_document_mut() {
            let (line, _) = d.buffer.caret_position();
            d.bookmarks.toggle(line);
        }
    }

    /// Takes every bookmark away.
    pub(crate) fn clear_bookmarks(&mut self) {
        for d in &mut self.docs {
            d.bookmarks.marks.clear();
        }
    }

    /// Goes to the next bookmark (or the previous one): in this file, then
    /// in the next open files, round to the first.
    pub(crate) fn go_to_bookmark(&mut self, forward: bool) {
        let n = self.docs.len();
        if n == 0 {
            return;
        }
        let here = self.active.unwrap_or(0).min(n - 1);
        let (line, _) = self.docs[here].buffer.caret_position();
        // The documents in the order of the search, this one first and last.
        let mut order: Vec<usize> = (0..n)
            .map(|k| {
                if forward {
                    (here + k) % n
                } else {
                    (here + n - k) % n
                }
            })
            .collect();
        order.push(here);
        for (step, &i) in order.iter().enumerate() {
            let lines = self.docs[i].bookmarks.lines();
            let target = match step {
                // This file: after (or before) the caret.
                0 if forward => lines.iter().copied().find(|&l| l > line),
                0 => lines.iter().rev().copied().find(|&l| l < line),
                // The others, and this one again: the first (or the last).
                _ if forward => lines.first().copied(),
                _ => lines.last().copied(),
            };
            if let Some(target) = target {
                if Some(i) != self.active {
                    self.activate(i);
                }
                let d = &mut self.docs[i];
                let at = d.buffer.position_at(target, 0);
                d.buffer.set_caret(at, false);
                d.view.scroll_to_caret = true;
                return;
            }
        }
    }
}
