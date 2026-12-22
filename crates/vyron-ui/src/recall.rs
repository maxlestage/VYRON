//! The searches and the replacements typed before, recalled with ↑ and ↓
//! in their field, and kept between two launches.

use egui::text::{CCursor, CCursorRange};
use egui::text_edit::TextEditState;
use egui::{Id, Key, Modifiers, Ui};

use crate::workbench::Workbench;

/// The entries kept in each history.
pub const KEPT: usize = 30;

/// Where a field is in its history, while ↑ and ↓ go through it.
#[derive(Debug, Clone, Default)]
pub struct Recall {
    /// The entry shown; none while what was typed is.
    at: Option<usize>,
    /// What was typed before going back in the history.
    draft: String,
}

/// Puts an entry first in its history, once. Returns whether the history
/// changed.
pub fn remember(list: &mut Vec<String>, text: &str) -> bool {
    let text = text.trim_end_matches(['\n', '\r']);
    if text.trim().is_empty() || list.first().is_some_and(|f| f == text) {
        return false;
    }
    list.retain(|e| e != text);
    list.insert(0, text.to_owned());
    list.truncate(KEPT);
    true
}

impl Recall {
    /// ↑ (an older entry) or ↓ (a newer one, then what was being typed):
    /// the field takes it. Returns whether the field changed.
    pub fn step(&mut self, field: &mut String, list: &[String], older: bool) -> bool {
        let next = match (self.at, older) {
            (None, true) => {
                // The newest entry, unless it is already in the field.
                let first = usize::from(list.first().is_some_and(|f| f == field));
                if first >= list.len() {
                    return false;
                }
                self.draft = field.clone();
                Some(first)
            }
            (None, false) => return false,
            (Some(i), true) if i + 1 < list.len() => Some(i + 1),
            (Some(_), true) => return false,
            (Some(0), false) => None,
            (Some(i), false) => Some(i - 1),
        };
        self.at = next;
        *field = match next {
            Some(i) => list[i].clone(),
            None => std::mem::take(&mut self.draft),
        };
        true
    }

    /// What is typed leaves the history.
    pub fn typed(&mut self) {
        self.at = None;
    }
}

/// ↑ and ↓ in the field `id` while it has the keyboard: its history. To
/// call before the field is drawn, which then does not see the keys.
pub fn keys(ui: &Ui, id: Id, field: &mut String, list: &[String], recall: &mut Recall) {
    if !ui.memory(|m| m.has_focus(id)) {
        return;
    }
    let up = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowUp));
    let down = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown));
    if (up || down) && recall.step(field, list, up) {
        // The caret at the end of what came back.
        let mut state = TextEditState::load(ui.ctx(), id).unwrap_or_default();
        let end = CCursor::new(field.chars().count());
        state.cursor.set_char_range(Some(CCursorRange::one(end)));
        state.store(ui.ctx(), id);
    }
}

impl Workbench {
    /// The searches typed lately, the most recent first.
    pub fn searches(&self) -> &[String] {
        &self.state.searches
    }

    /// What the search bar of the editor looks for, while it is open.
    pub fn find_query(&self) -> Option<String> {
        self.navigation.find.as_ref().map(|f| f.query.clone())
    }

    /// Keeps a search for the next times.
    pub(crate) fn remember_search(&mut self, text: &str) {
        if remember(&mut self.state.searches, text) {
            self.save_state();
        }
    }

    /// Keeps a replacement for the next times.
    pub(crate) fn remember_replacement(&mut self, text: &str) {
        if remember(&mut self.state.replacements, text) {
            self.save_state();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_first_once_and_not_too_many() {
        let mut list = Vec::new();
        assert!(remember(&mut list, "one"));
        assert!(remember(&mut list, "two"));
        assert!(!remember(&mut list, "two"));
        assert!(!remember(&mut list, "  "));
        assert!(remember(&mut list, "one"));
        assert_eq!(list, ["one", "two"]);
        for i in 0..40 {
            remember(&mut list, &i.to_string());
        }
        assert_eq!(list.len(), KEPT);
        assert_eq!(list[0], "39");
    }

    #[test]
    fn up_goes_back_down_comes_to_what_was_typed() {
        let list = vec!["newest".to_owned(), "older".to_owned()];
        let mut r = Recall::default();
        let mut field = "typ".to_owned();
        assert!(!r.step(&mut field, &list, false), "nothing newer");
        assert!(r.step(&mut field, &list, true));
        assert_eq!(field, "newest");
        assert!(r.step(&mut field, &list, true));
        assert_eq!(field, "older");
        assert!(!r.step(&mut field, &list, true), "nothing older");
        assert!(r.step(&mut field, &list, false));
        assert!(r.step(&mut field, &list, false));
        assert_eq!(field, "typ", "what was being typed");
        // The newest already in the field: ↑ goes to the one before.
        let mut field = "newest".to_owned();
        let mut r = Recall::default();
        assert!(r.step(&mut field, &list, true));
        assert_eq!(field, "older");
    }
}
