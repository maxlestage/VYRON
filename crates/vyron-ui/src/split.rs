//! The editor split in two. One side is chosen: it has the keyboard, and
//! the commands act on its document. The other is shown beside it with its
//! own scroll, carets and folds, even when both show the same document; a
//! click on it chooses it.

use crate::document::View;
use crate::workbench::Workbench;
use vyron_editor::{Rope, Selection};
use vyron_filesystem::DocumentId;

/// The side not chosen.
#[derive(Debug, Clone)]
pub(crate) struct Split {
    /// Its document.
    pub doc: DocumentId,
    /// How it shows it: scroll, folds… (the document keeps the view of the
    /// chosen side).
    pub view: View,
    /// Its carets.
    pub main: Selection,
    /// See `main`.
    pub extra: Vec<Selection>,
    /// The text its carets were placed in, to move them with what is
    /// typed on the chosen side.
    pub text: Rope,
    /// One side above the other, rather than side by side.
    pub down: bool,
    /// The share of the first side (left or top), from 0.15 to 0.85.
    pub share: f32,
}

/// The smallest share of a side of the split editor.
pub(crate) const SHARE_LEAST: f32 = 0.15;

impl Split {
    /// Moves the carets of this side with the changes of the text made on
    /// the other side.
    pub(crate) fn follow(&mut self, doc: &crate::Document) {
        let rope = doc.buffer.rope();
        if self.text.len_chars() == rope.len_chars()
            && self.text.common_prefix(rope) == rope.len_chars()
        {
            return;
        }
        let prefix = self.text.common_prefix(rope);
        let shortest = self.text.len_chars().min(rope.len_chars());
        let suffix = self.text.common_suffix(rope).min(shortest - prefix);
        let old_end = self.text.len_chars() - suffix;
        let new_end = rope.len_chars() - suffix;
        let moved = |at: usize| {
            if at >= old_end {
                at - old_end + new_end
            } else {
                at.min(new_end).min(prefix.max(at))
            }
        };
        let map = |s: Selection| Selection {
            anchor: moved(s.anchor),
            head: moved(s.head),
        };
        self.main = map(self.main);
        self.extra = self.extra.iter().map(|&s| map(s)).collect();
        self.text = rope.clone();
    }

    /// Trades the state of this side with the one the document holds.
    pub(crate) fn trade(&mut self, doc: &mut crate::Document) {
        std::mem::swap(&mut self.view, &mut doc.view);
        let (main, extra) = doc.buffer.carets();
        doc.buffer
            .set_carets(self.main, std::mem::take(&mut self.extra));
        self.main = main;
        self.extra = extra;
        self.text = doc.buffer.rope().clone();
    }
}

impl Workbench {
    /// Splits the editor in two, the active document on both sides, side by
    /// side or one above the other (`down`); split the other way already,
    /// the sides turn; split this way, they are joined, keeping the chosen
    /// one.
    pub(crate) fn split_editor(&mut self, down: bool) {
        self.focus_editor = true;
        if let Some(split) = &mut self.navigation.split {
            if split.down != down {
                split.down = down;
                return;
            }
            self.navigation.split = None;
            self.navigation.pane = 0;
            return;
        }
        let Some(index) = self.active else {
            return;
        };
        let doc = &self.docs[index];
        let (main, extra) = doc.buffer.carets();
        self.navigation.split = Some(Split {
            doc: doc.id,
            view: doc.view.clone(),
            main,
            extra,
            text: doc.buffer.rope().clone(),
            down,
            share: 0.5,
        });
        // The new side, on the right (or below), is chosen.
        self.navigation.pane = 1;
    }

    /// Side by side, or one above the other: the split editor turns.
    pub(crate) fn turn_split(&mut self) {
        match &mut self.navigation.split {
            Some(split) => split.down = !split.down,
            None => self.split_editor(true),
        }
        self.focus_editor = true;
    }

    /// Chooses a side: 0 the left (top) one, 1 the right (bottom) one.
    pub(crate) fn choose_side(&mut self, side: usize) {
        if self.navigation.split.is_none() || side == self.navigation.pane {
            self.focus_editor = true;
            return;
        }
        let (Some(current), Some(split)) = (self.active, self.navigation.split.as_mut()) else {
            return;
        };
        let Some(other) = self.docs.iter().position(|d| d.id == split.doc) else {
            self.navigation.split = None;
            self.navigation.pane = 0;
            return;
        };
        let current_id = self.docs[current].id;
        split.follow(&self.docs[other]);
        if current == other {
            // The same document: the two states trade places.
            split.trade(&mut self.docs[other]);
        } else {
            split.trade(&mut self.docs[other]);
            // The side left keeps a copy of how it showed its document.
            let doc = &self.docs[current];
            split.view = doc.view.clone();
            (split.main, split.extra) = doc.buffer.carets();
            split.text = doc.buffer.rope().clone();
        }
        split.doc = current_id;
        self.active = Some(other);
        self.navigation.pane = side;
        self.focus_editor = true;
    }
}
