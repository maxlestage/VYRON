//! Find and replace in the active document: a bar over the editor, every
//! match lit in the text, and the commands that go from one to the next.

use crate::chrome::icon_button;
use crate::document::Document;
use crate::look::{Palette, mix};
use crate::workbench::Workbench;
use egui::{
    Align, Event, FontId, Frame, Id, Key, Layout, Margin, Modifiers, Rect, RichText, Stroke,
    TextEdit, Ui, vec2,
};
use std::ops::Range;
use std::sync::Arc;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_core::search::{Query, next_match};
use vyron_editor::TextVersion;
use vyron_filesystem::DocumentId;

const ARROW_UP: &str = "\u{EAA1}";
const ARROW_DOWN: &str = "\u{EA9A}";
const CASE: &str = "\u{EAB1}";
const WORD: &str = "\u{EB7E}";
/// The `.*` of regular expressions.
pub(crate) const REGEX: &str = "\u{EB38}";
pub(crate) const REPLACE: &str = "\u{EB3D}";
pub(crate) const REPLACE_ALL: &str = "\u{EB3C}";
/// A frame around lines: search in the selection.
const SELECTION: &str = "\u{EB85}";
/// `AB` over `ab`: keep the case.
pub(crate) const PRESERVE_CASE: &str = "\u{EB2E}";

/// The matches of a query in one version of one document.
#[derive(Debug, Clone)]
struct Found {
    doc: DocumentId,
    version: TextVersion,
    scope: Option<Range<usize>>,
    query: Query,
    matches: Arc<Vec<Range<usize>>>,
}

/// The search bar, while it is open.
#[derive(Debug, Clone, Default)]
pub struct FindState {
    /// What is looked for.
    pub query: String,
    /// What replaces it.
    pub replace: String,
    /// Whether `a` and `A` differ.
    pub case_sensitive: bool,
    /// Whole words only.
    pub whole_word: bool,
    /// The query is a regular expression.
    pub regex: bool,
    /// The field of the replacement is shown.
    pub show_replace: bool,
    /// The query field takes the keyboard at the next frame.
    pub focus: bool,
    /// A replacement keeps the case of what it replaces.
    pub preserve_case: bool,
    /// Search only in the text selected when it was asked: the characters
    /// before it, and those after it, which a replacement inside does not
    /// change.
    pub scope: Option<(usize, usize)>,
    found: Option<Found>,
    /// Where the field of the search is in the searches typed before.
    recall: crate::recall::Recall,
    /// Where the field of the replacement is in the replacements before.
    recall_replace: crate::recall::Recall,
}

impl FindState {
    /// The query, with its options.
    pub fn query(&self) -> Query {
        Query {
            text: self.query.clone(),
            case_sensitive: self.case_sensitive,
            whole_word: self.whole_word,
            regex: self.regex,
            preserve_case: self.preserve_case,
        }
    }

    /// The part of a document searched, when the search is in a selection.
    pub fn scope_in(&self, doc: &Document) -> Option<Range<usize>> {
        let (before, after) = self.scope?;
        let len = doc.buffer.rope().len_chars();
        let end = len.checked_sub(after)?;
        (before <= end).then_some(before..end)
    }

    /// Searches in the selection of a document, or everywhere again.
    pub fn toggle_scope(&mut self, doc: &Document) {
        if self.scope.take().is_some() {
            return;
        }
        let mut r = doc.buffer.selection().range();
        if r.is_empty() {
            // Nothing selected: the line of the caret.
            let rope = doc.buffer.rope();
            let line = rope.char_to_line(r.start);
            r = rope.line_to_char(line)..rope.line_to_char((line + 1).min(rope.len_lines()));
        }
        let len = doc.buffer.rope().len_chars();
        self.scope = Some((r.start, len - r.end.min(len)));
    }

    /// The matches in a document, found again only when it or the query changed.
    pub fn matches(&mut self, doc: &Document) -> Arc<Vec<Range<usize>>> {
        let query = self.query();
        let scope = self.scope_in(doc);
        let fresh = self.found.as_ref().is_some_and(|f| {
            f.doc == doc.id
                && f.version == doc.buffer.version()
                && f.query == query
                && f.scope == scope
        });
        if !fresh {
            let mut matches = if query.is_empty() {
                Vec::new()
            } else {
                // The text once, in bytes: not a copy in characters, four
                // times its size.
                query.find(&doc.buffer.text())
            };
            if let Some(s) = &scope {
                matches.retain(|m| s.start <= m.start && m.end <= s.end);
            }
            self.found = Some(Found {
                doc: doc.id,
                version: doc.buffer.version(),
                scope,
                query,
                matches: Arc::new(matches),
            });
        }
        self.found
            .as_ref()
            .map(|f| f.matches.clone())
            .unwrap_or_default()
    }
}

/// The match the selection is on, if it is on one.
fn current(matches: &[Range<usize>], doc: &Document) -> Option<usize> {
    let r = doc.buffer.selection().range();
    matches
        .binary_search_by_key(&r.start, |m| m.start)
        .ok()
        .filter(|i| matches[*i] == r)
}

impl Workbench {
    /// Opens the search bar, with the selected text if it fits on one line.
    pub(crate) fn open_find(&mut self, replace: bool) {
        let selected = self
            .active_document()
            .map(|d| d.buffer.selected_text())
            .filter(|s| !s.is_empty() && !s.contains('\n'));
        let last = self.navigation.find_last.take();
        let find = self
            .navigation
            .find
            .get_or_insert_with(|| last.unwrap_or_default());
        if let Some(s) = selected {
            find.query = s;
        }
        if replace {
            find.show_replace = true;
        }
        find.focus = true;
    }

    /// The search bar of the file, when it is open.
    pub fn find_bar(&self) -> Option<&FindState> {
        self.navigation.find.as_ref()
    }

    /// Closes the search bar; the editor takes the keyboard back.
    pub(crate) fn close_find(&mut self) {
        self.navigation.find_last = self.navigation.find.take();
        self.focus_editor = true;
    }

    /// Selects the next match (or the previous one) from the selection.
    pub(crate) fn find_step(&mut self, forward: bool) {
        if self
            .navigation
            .find
            .as_ref()
            .is_none_or(|f| f.query.is_empty())
        {
            // Nothing looked for yet: the selection, or the word at the caret.
            let Some(d) = self.active_document_mut() else {
                return;
            };
            if d.buffer.selection().is_empty() {
                d.buffer.select_word_at(d.buffer.selection().head);
            }
            let word = d.buffer.selected_text();
            if word.trim().is_empty() || word.contains('\n') {
                return;
            }
            let find = self.navigation.find.get_or_insert_with(FindState::default);
            find.query = word;
        }
        let Some(index) = self.active else {
            return;
        };
        let Some(find) = self.navigation.find.as_mut() else {
            return;
        };
        let doc = &mut self.docs[index];
        let matches = find.matches(doc);
        let r = doc.buffer.selection().range();
        // From the end of the match the selection is on, else from its start.
        let from = if forward && current(&matches, doc).is_some() {
            r.end
        } else {
            r.start
        };
        if let Some(i) = next_match(&matches, from, forward) {
            let m = &matches[i];
            doc.buffer.select(m.start, m.end);
            doc.view.scroll_to_caret = true;
        }
    }

    /// Selects the word at the caret; once something is selected, moves the
    /// selection to its next occurrence.
    pub(crate) fn select_next_occurrence(&mut self) {
        let Some(d) = self.active_document_mut() else {
            return;
        };
        // Each press adds a caret at the next place of the same text.
        if d.buffer.select_next_occurrence() {
            d.view.scroll_to_caret = true;
        }
    }

    /// Replaces the match that is selected, then selects the next one.
    pub(crate) fn replace_one(&mut self) {
        let Some(index) = self.active else {
            return;
        };
        let Some(find) = self.navigation.find.as_mut() else {
            return;
        };
        let doc = &mut self.docs[index];
        let matches = find.matches(doc);
        if let Some(i) = current(&matches, doc) {
            let query = find.query();
            if query.regex || query.preserve_case {
                // What the groups caught, in this match, in its case.
                let text = doc.buffer.text();
                let with = query
                    .replacements(&text, &find.replace)
                    .into_iter()
                    .find(|(r, _)| *r == matches[i])
                    .map(|(_, w)| w);
                if let Some(with) = with {
                    doc.buffer
                        .replace_ranges(std::slice::from_ref(&matches[i]), &with);
                }
            } else {
                doc.buffer
                    .replace_ranges(std::slice::from_ref(&matches[i]), &find.replace);
            }
        }
        self.find_step(true);
    }

    /// Replaces every match, as one step of the history.
    pub(crate) fn replace_all(&mut self) {
        let Some(index) = self.active else {
            return;
        };
        let Some(find) = self.navigation.find.as_mut() else {
            return;
        };
        let doc = &mut self.docs[index];
        let matches = find.matches(doc);
        if matches.is_empty() {
            return;
        }
        let query = find.query();
        if query.regex || query.preserve_case {
            let mut edits = query.replacements(&doc.buffer.text(), &find.replace);
            // Those of the matches kept: in the selection.
            edits.retain(|(r, _)| matches.binary_search_by_key(&r.start, |m| m.start).is_ok());
            doc.buffer.apply_edits(&edits);
        } else {
            doc.buffer.replace_ranges(&matches, &find.replace);
        }
        doc.view.scroll_to_caret = true;
        let text = fill(self.strings().replaced, &[&matches.len()]);
        self.say(Level::Info, text);
    }

    /// Gives the editor the matches to light, before it is drawn.
    pub(crate) fn light_matches(&mut self) {
        let Some(index) = self.active else {
            return;
        };
        let doc = &mut self.docs[index];
        match self.navigation.find.as_mut() {
            Some(find) => {
                let matches = find.matches(doc);
                doc.view.found_current = current(&matches, doc);
                doc.view.found = matches;
                doc.view.found_scope = find.scope_in(doc);
            }
            None => {
                doc.view.found = Arc::default();
                doc.view.found_current = None;
                doc.view.found_scope = None;
            }
        }
    }
}

/// The modifiers of the keys of the bar: Alt, and Command with it on a Mac.
fn bar_keys() -> (Modifiers, &'static str) {
    if cfg!(target_os = "macos") {
        (Modifiers::ALT | Modifiers::MAC_CMD, "⌥⌘")
    } else {
        (Modifiers::ALT, "Alt+")
    }
}

/// What the bar asks for.
#[derive(Default)]
struct Asked {
    step: Option<bool>,
    replace_one: bool,
    replace_all: bool,
    close: bool,
    /// Search in the selection, or everywhere again.
    scope: bool,
}

/// The search bar, at the top right of the editor.
pub fn bar(
    wb: &mut Workbench,
    ui: &mut Ui,
    editor: Rect,
    minimap: bool,
    t: &'static Strings,
    colors: &Palette,
) {
    let Some(index) = wb.active else {
        return;
    };
    let Some(mut find) = wb.navigation.find.take() else {
        return;
    };
    let mut asked = Asked::default();
    let searches = wb.state.searches.clone();
    let replacements = wb.state.replacements.clone();
    // In the selection, keep the case: taken before the fields see the
    // letter of the key.
    let (keys, keys_label) = bar_keys();
    ui.input_mut(|i| {
        asked.scope = i.consume_key(keys, Key::L);
        let keep = i.consume_key(keys, Key::P);
        if asked.scope || keep {
            i.events.retain(
                |e| !matches!(e, Event::Text(t) if ["l", "L", "p", "P"].contains(&t.as_str())),
            );
        }
        if keep {
            find.preserve_case ^= true;
        }
    });
    if asked.scope {
        find.toggle_scope(&wb.docs[index]);
        asked.scope = false;
    }
    let matches = find.matches(&wb.docs[index]);
    let now = current(&matches, &wb.docs[index]);
    let width = 430.0_f32.min(editor.width() - 24.0);
    if width < 200.0 {
        wb.navigation.find = Some(find);
        return;
    }
    // Left of the minimap, when there is one.
    let right = if minimap && editor.width() > 420.0 {
        crate::editor::MINIMAP + 12.0
    } else {
        16.0
    };
    let top_right = editor.right_top() + vec2(-right, 8.0);
    let area = Rect::from_min_size(top_right - vec2(width, 0.0), vec2(width, 80.0));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(area));
    Frame::new()
        .fill(colors.surface)
        .stroke(Stroke::new(
            1.0,
            mix(colors.border, colors.text_muted, 0.25),
        ))
        .corner_radius(10)
        .shadow(child.visuals().popup_shadow)
        .inner_margin(Margin::same(6))
        .show(&mut child, |ui| {
            ui.set_width(width - 14.0);
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            ui.horizontal(|ui| {
                let chevron = if find.show_replace {
                    crate::icons::CHEVRON_DOWN
                } else {
                    crate::icons::CHEVRON_RIGHT
                };
                if icon_button(ui, chevron, t.show_replace, 24.0, false, colors).clicked() {
                    find.show_replace ^= true;
                }
                let field = ui.available_width() - 6.0 * 28.0 - 70.0;
                let id = Id::unique("vyron-find-query");
                crate::recall::keys(ui, id, &mut find.query, &searches, &mut find.recall);
                let r = ui.add(
                    TextEdit::singleline(&mut find.query)
                        .hint_text(t.find_hint)
                        .font(FontId::proportional(13.5))
                        .desired_width(field)
                        .margin(Margin::symmetric(6, 4))
                        .id(id),
                );
                if r.changed() {
                    find.recall.typed();
                }
                if std::mem::take(&mut find.focus) {
                    r.request_focus();
                    let mut state =
                        egui::text_edit::TextEditState::load(ui.ctx(), id).unwrap_or_default();
                    let len = find.query.chars().count();
                    state
                        .cursor
                        .set_char_range(Some(egui::text::CCursorRange::two(
                            egui::text::CCursor::new(0),
                            egui::text::CCursor::new(len),
                        )));
                    state.store(ui.ctx(), id);
                }
                if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    let back = ui.input(|i| i.modifiers.shift);
                    asked.step = Some(!back);
                    r.request_focus();
                }
                if r.has_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
                    asked.close = true;
                }
                if icon_button(ui, CASE, t.match_case, 24.0, find.case_sensitive, colors).clicked()
                {
                    find.case_sensitive ^= true;
                }
                if icon_button(ui, WORD, t.whole_word, 24.0, find.whole_word, colors).clicked() {
                    find.whole_word ^= true;
                }
                if icon_button(ui, REGEX, t.use_regex, 24.0, find.regex, colors).clicked() {
                    find.regex ^= true;
                }
                let scoped = find.scope.is_some();
                let tip = format!("{} ({keys_label}L)", t.find_in_selection);
                if icon_button(ui, SELECTION, &tip, 24.0, scoped, colors).clicked() {
                    asked.scope = true;
                }
                let error = find.query().error();
                let count = if find.query.is_empty() {
                    String::new()
                } else if error.is_some() {
                    t.bad_regex.to_owned()
                } else if matches.is_empty() {
                    t.no_matches.to_owned()
                } else {
                    let at = now.map_or("?".to_owned(), |i| (i + 1).to_string());
                    fill(t.match_count, &[&at, &matches.len()])
                };
                let color = if !find.query.is_empty() && matches.is_empty() {
                    colors.error
                } else {
                    colors.text_muted
                };
                ui.allocate_ui_with_layout(
                    vec2(66.0, 24.0),
                    Layout::right_to_left(Align::Center),
                    |ui| {
                        let r = ui.label(RichText::new(count).size(11.5).color(color));
                        if let Some(error) = &error {
                            r.on_hover_text(error);
                        }
                    },
                );
                if icon_button(ui, ARROW_UP, t.previous_match, 24.0, false, colors).clicked() {
                    asked.step = Some(false);
                }
                if icon_button(ui, ARROW_DOWN, t.next_match, 24.0, false, colors).clicked() {
                    asked.step = Some(true);
                }
                if icon_button(ui, crate::icons::CLOSE, t.close, 24.0, false, colors).clicked() {
                    asked.close = true;
                }
            });
            if find.show_replace {
                ui.horizontal(|ui| {
                    ui.add_space(28.0);
                    let field = ui.available_width() - 3.0 * 28.0;
                    let id = Id::unique("vyron-find-replace");
                    let recall = &mut find.recall_replace;
                    crate::recall::keys(ui, id, &mut find.replace, &replacements, recall);
                    let r = ui.add(
                        TextEdit::singleline(&mut find.replace)
                            .hint_text(t.replace_hint)
                            .font(FontId::proportional(13.5))
                            .desired_width(field)
                            .margin(Margin::symmetric(6, 4))
                            .id(id),
                    );
                    if r.changed() {
                        find.recall_replace.typed();
                    }
                    if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        asked.replace_one = true;
                        r.request_focus();
                    }
                    if r.has_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
                        asked.close = true;
                    }
                    let keep = find.preserve_case;
                    let tip = format!("{} ({keys_label}P)", t.preserve_case);
                    if icon_button(ui, PRESERVE_CASE, &tip, 24.0, keep, colors).clicked() {
                        find.preserve_case ^= true;
                    }
                    if icon_button(ui, REPLACE, t.replace_one, 24.0, false, colors).clicked() {
                        asked.replace_one = true;
                    }
                    if icon_button(ui, REPLACE_ALL, t.replace_all, 24.0, false, colors).clicked() {
                        asked.replace_all = true;
                    }
                });
            }
        });
    if asked.scope {
        find.toggle_scope(&wb.docs[index]);
    }
    // Escape anywhere closes the bar, when the editor has the keyboard.
    if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        asked.close = true;
    }
    // What was looked for, and what replaced it, kept for the next times.
    if asked.close || asked.step.is_some() || asked.replace_one || asked.replace_all {
        wb.remember_search(&find.query);
    }
    if asked.replace_one || asked.replace_all {
        wb.remember_replacement(&find.replace);
    }
    wb.navigation.find = Some(find);
    if asked.close {
        wb.close_find();
        return;
    }
    if let Some(forward) = asked.step {
        wb.find_step(forward);
    }
    if asked.replace_one {
        wb.replace_one();
    }
    if asked.replace_all {
        wb.replace_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bench(text: &str) -> Workbench {
        let mut wb = Workbench::new(crate::Options::default());
        wb.new_document();
        wb.active_document_mut().unwrap().buffer.insert(text);
        wb
    }

    fn text(wb: &Workbench) -> String {
        wb.active_document().unwrap().buffer.text()
    }

    #[test]
    fn replaces_in_the_selection_only() {
        let mut wb = bench("color\nColor color\nCOLOR\ncolor");
        // The two middle lines selected.
        wb.active_document_mut().unwrap().buffer.select(6, 23);
        wb.open_find(true);
        let find = wb.navigation.find.as_mut().unwrap();
        find.query = "color".into();
        find.replace = "shade".into();
        let doc = &wb.docs[wb.active.unwrap()];
        find.toggle_scope(doc);
        assert_eq!(find.scope_in(doc), Some(6..23));
        assert_eq!(find.matches(doc).len(), 3, "not the first and last lines");
        // Each match the same, then in its case.
        wb.replace_all();
        assert_eq!(text(&wb), "color\nshade shade\nshade\ncolor");
        let d = wb.active_document_mut().unwrap();
        d.buffer.set_text("color\nColor color\nCOLOR\ncolor");
        d.buffer.select(6, 23);
        let find = wb.navigation.find.as_mut().unwrap();
        find.scope = None;
        find.preserve_case = true;
        let doc = &wb.docs[wb.active.unwrap()];
        find.toggle_scope(doc);
        wb.replace_all();
        assert_eq!(text(&wb), "color\nShade shade\nSHADE\ncolor");
        // The selection followed the change of length: still the middle.
        let doc = &wb.docs[wb.active.unwrap()];
        assert_eq!(
            wb.navigation.find.as_ref().unwrap().scope_in(doc),
            Some(6..23)
        );
        // Once more: everywhere.
        let find = wb.navigation.find.as_mut().unwrap();
        find.toggle_scope(doc);
        assert_eq!(find.scope, None);
        find.query = "shade".into();
        find.replace = "tone".into();
        wb.replace_all();
        assert_eq!(text(&wb), "color\nTone tone\nTONE\ncolor");
    }

    #[test]
    fn replaces_one_in_its_case() {
        let mut wb = bench("let Total = total;");
        wb.open_find(true);
        let find = wb.navigation.find.as_mut().unwrap();
        find.query = "total".into();
        find.replace = "sum".into();
        find.preserve_case = true;
        wb.find_step(true);
        wb.replace_one();
        wb.replace_one();
        assert_eq!(text(&wb), "let Sum = sum;");
    }
}
