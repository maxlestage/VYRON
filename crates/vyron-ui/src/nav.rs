//! Going back where the caret was before a jump, and forward again.
//!
//! The places are noticed, not announced: whenever the caret lands in
//! another document, or far from where it was without the text changing (a
//! definition, a symbol, a line, a click further down), the place it left
//! is kept.
//!
//! The places where the text changed are kept apart: *Go to Last Edit
//! Location* goes back to them, the latest first.

use crate::workbench::Workbench;
use std::path::PathBuf;
use vyron_editor::TextVersion;
use vyron_filesystem::DocumentId;

/// How many lines away the caret must land for its old place to be kept.
const FAR: usize = 10;
/// How many places are kept each way.
const KEEP: usize = 50;

/// A place of the caret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Place {
    doc: DocumentId,
    path: Option<PathBuf>,
    line: usize,
    column: usize,
}

impl Place {
    fn near(&self, other: &Place) -> bool {
        self.doc == other.doc && self.line.abs_diff(other.line) < FAR
    }
}

/// The places behind and ahead.
#[derive(Debug, Default)]
pub(crate) struct NavState {
    back: Vec<Place>,
    forward: Vec<Place>,
    /// Where the caret was at the end of the last frame, with the version
    /// of the text then.
    last: Option<(Place, TextVersion)>,
    /// A step back or forward is under way: what it brings is not a jump.
    stepping: bool,
    /// Where the text changed, the latest last.
    edits: Vec<Place>,
    /// How far back the last steps through the edits went; a new edit
    /// starts again from the latest.
    edit_step: Option<usize>,
}

impl Workbench {
    fn here(&self) -> Option<(Place, TextVersion)> {
        let d = self.active_document()?;
        let (line, column) = d.buffer.caret_position();
        let place = Place {
            doc: d.id,
            path: d.path.clone(),
            line,
            column,
        };
        Some((place, d.buffer.version()))
    }

    /// Notices where the caret is, at the end of each frame.
    pub(crate) fn track_navigation(&mut self) {
        if self.files.restoring.is_some() || self.navigation.goto.is_some() {
            return;
        }
        let here = self.here();
        if std::mem::take(&mut self.navigation.history.stepping) {
            self.navigation.history.last = here;
            return;
        }
        if let (Some((before, version)), Some((now, now_version))) =
            (&self.navigation.history.last, &here)
        {
            let typed = before.doc == now.doc && version != now_version;
            if typed {
                keep(&mut self.navigation.history.edits, now.clone());
                self.navigation.history.edit_step = None;
            }
            if !typed && !before.near(now) {
                let before = before.clone();
                keep(&mut self.navigation.history.back, before);
                self.navigation.history.forward.clear();
            }
        }
        self.navigation.history.last = here;
    }

    /// Goes back to where the caret was before the last jump, or forward again.
    pub(crate) fn navigate(&mut self, back: bool) {
        loop {
            let from = if back {
                &mut self.navigation.history.back
            } else {
                &mut self.navigation.history.forward
            };
            let Some(place) = from.pop() else {
                return;
            };
            if !self.can_reach(&place) {
                continue;
            }
            if let Some((here, _)) = self.here()
                && here != place
            {
                let to = if back {
                    &mut self.navigation.history.forward
                } else {
                    &mut self.navigation.history.back
                };
                keep(to, here);
            }
            self.navigation.history.stepping = true;
            self.reach(place);
            return;
        }
    }

    /// Goes to where the text was last changed; again, to the change
    /// before, and so on.
    pub(crate) fn go_last_edit(&mut self) {
        let here = self.here().map(|(p, _)| p);
        let start = self
            .navigation
            .history
            .edit_step
            .unwrap_or(self.navigation.history.edits.len());
        let found = (0..start).rev().find(|&i| {
            let place = &self.navigation.history.edits[i];
            // Already there: the one before.
            !here
                .as_ref()
                .is_some_and(|h| h.near(place) && h.line == place.line)
                && self.can_reach(place)
        });
        let Some(i) = found else {
            let t = self.strings();
            self.say(vyron_core::log::Level::Info, t.no_edit_location.to_owned());
            return;
        };
        self.navigation.history.edit_step = Some(i);
        let place = self.navigation.history.edits[i].clone();
        self.reach(place);
    }

    fn can_reach(&self, place: &Place) -> bool {
        match &place.path {
            Some(path) => path.is_file() || self.is_away(path),
            None => self.index_of(place.doc).is_some(),
        }
    }

    fn reach(&mut self, place: Place) {
        // The document, if it is still open (it may have been renamed).
        if let Some(i) = self.index_of(place.doc) {
            self.activate(i);
            let d = &mut self.docs[i];
            let at = d.buffer.position_at(place.line, place.column);
            d.buffer.set_caret(at, false);
            d.view.scroll_to_caret = true;
        } else if let Some(path) = place.path {
            self.open_at(path, place.line, place.column);
        }
    }
}

/// Adds a place on a side, in place of one near it on top.
fn keep(side: &mut Vec<Place>, place: Place) {
    if side.last().is_some_and(|top| top.near(&place)) {
        side.pop();
    }
    side.push(place);
    if side.len() > KEEP {
        side.remove(0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(doc: DocumentId, line: usize) -> Place {
        Place {
            doc,
            path: None,
            line,
            column: 0,
        }
    }

    #[test]
    fn keeps_one_place_per_neighbourhood() {
        let mut side = Vec::new();
        let mut ids = vyron_filesystem::DocumentIds::default();
        let (one, two, three) = (ids.give(), ids.give(), ids.give());
        keep(&mut side, at(one, 10));
        keep(&mut side, at(one, 14));
        assert_eq!(side, [at(one, 14)], "near the top: replaced");
        keep(&mut side, at(one, 40));
        keep(&mut side, at(two, 40));
        assert_eq!(side.len(), 3);
        for l in 0..KEEP * 2 {
            keep(&mut side, at(three, l * FAR));
        }
        assert_eq!(side.len(), KEEP);
        assert_eq!(side.last(), Some(&at(three, (KEEP * 2 - 1) * FAR)));
    }
}
