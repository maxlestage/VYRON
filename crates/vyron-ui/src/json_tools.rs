//! JSON without a language server: its errors in the text and in the
//! problems, formatting (Shift+Alt+F) and minifying, the path of the value
//! under the caret in the breadcrumbs, and a banner over a file crammed on
//! one line.

use crate::document::Document;
use crate::icons;
use crate::look::{Palette, mix};
use crate::workbench::Workbench;
use egui::{RichText, Ui};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use vyron_core::i18n::fill;
use vyron_core::json::{self, Fault, Problem};
use vyron_core::log::Level;
use vyron_core::{Language, Strings};
use vyron_editor::TextVersion;
use vyron_filesystem::DocumentId;
use vyron_lsp::Value;
use vyron_lsp::proto::{Diagnostic, Encoding, Range, Severity};

/// Past this, a file is not checked on each change.
const MAX_CHECKED: usize = 8_000_000;

/// What the JSON of the open documents was last seen as.
#[derive(Default)]
pub(crate) struct JsonState {
    /// The version of each document checked last.
    checked: HashMap<DocumentId, TextVersion>,
    /// The files whose problems were found here, not by a server.
    owned: HashSet<PathBuf>,
    /// The path at the caret: (document, version, caret) and it.
    path: Option<((DocumentId, TextVersion, usize), String)>,
    /// Whether each document is crammed, at a version.
    crammed: HashMap<DocumentId, (TextVersion, bool)>,
    /// The documents whose banner was closed.
    dismissed: HashSet<DocumentId>,
}

/// What a fault means, for people.
pub(crate) fn fault_text(t: &Strings, p: &Problem) -> String {
    let what = p.what.clone().unwrap_or_default();
    match p.fault {
        Fault::End => t.json_f_end.to_owned(),
        Fault::Unexpected(c) => fill(t.json_f_unexpected, &[&format!("« {c} »")]),
        Fault::UnclosedString => t.json_f_unclosed_string.to_owned(),
        Fault::BadEscape => t.json_f_bad_escape.to_owned(),
        Fault::ControlInString => t.json_f_control.to_owned(),
        Fault::BadNumber => fill(t.json_f_bad_number, &[&what]),
        Fault::BadWord => fill(t.json_f_bad_word, &[&what]),
        Fault::SingleQuotes => t.json_f_single_quotes.to_owned(),
        Fault::KeyNotString => t.json_f_key_not_string.to_owned(),
        Fault::NoColon => t.json_f_no_colon.to_owned(),
        Fault::NoComma => t.json_f_no_comma.to_owned(),
        Fault::TrailingComma => t.json_f_trailing_comma.to_owned(),
        Fault::Comment => t.json_f_comment.to_owned(),
        Fault::UnclosedComment => t.json_f_unclosed_comment.to_owned(),
        Fault::AfterEnd => t.json_f_after_end.to_owned(),
        Fault::DuplicateKey => fill(t.json_f_duplicate, &[&what.trim_matches('"')]),
    }
}

/// Whether a document is JSON that may hold comments.
fn lenient(doc: &Document) -> bool {
    doc.path.as_deref().is_some_and(json::with_comments)
}

/// One step of indentation of a document.
fn unit(doc: &Document) -> String {
    let indent = doc.buffer.indent;
    if indent.insert_spaces {
        " ".repeat(indent.tab_size.max(1))
    } else {
        "\t".to_owned()
    }
}

/// The place after `n` characters that are not blanks, in a text.
fn after_solid(text: &str, n: usize) -> usize {
    let mut seen = 0;
    for (i, c) in text.chars().enumerate() {
        if seen == n {
            return i;
        }
        if !c.is_whitespace() {
            seen += 1;
        }
    }
    text.chars().count()
}

impl Workbench {
    /// Whether the built-in JSON handles a document: JSON that no running
    /// server serves (that formats, if asked).
    fn json_builtin(&self, index: usize, formatting: bool) -> bool {
        let doc = &self.docs[index];
        doc.language == Language::Json
            && !doc
                .path
                .as_deref()
                .is_some_and(|p| self.language.lsp.serves(p, formatting))
    }

    /// Formats the active document if it is JSON without a server that
    /// formats; false if it is not for here.
    pub(crate) fn json_format(&mut self) -> bool {
        let Some(index) = self.active else {
            return false;
        };
        if !self.json_builtin(index, true) {
            return false;
        }
        self.json_rewrite(index, false, true);
        true
    }

    /// Puts the active JSON document on one line.
    pub(crate) fn json_minify(&mut self) {
        let t = self.strings();
        match self.active {
            Some(index) if self.docs[index].language == Language::Json => {
                self.json_rewrite(index, true, true);
            }
            _ => self.say(Level::Info, t.json_not_json.to_owned()),
        }
    }

    /// Formats a JSON document before it is saved, if it reads; false if
    /// it is not for here.
    pub(crate) fn json_format_before_save(&mut self, index: usize) -> bool {
        if !self.json_builtin(index, true) {
            return false;
        }
        self.json_rewrite(index, false, false);
        true
    }

    /// Formats or minifies a JSON document, as one change that undo takes
    /// back; the caret stays on the same character. Says where it is wrong
    /// if it does not read (when `tell`).
    fn json_rewrite(&mut self, index: usize, minify: bool, tell: bool) {
        let t = self.strings();
        let doc = &self.docs[index];
        let text = doc.buffer.rope().text();
        let lenient = lenient(doc);
        let result = if minify {
            json::minify(&text, lenient)
        } else {
            json::format(&text, &unit(doc), lenient)
        };
        match result {
            Ok(new) if new == text => {
                if tell {
                    self.say(Level::Info, t.json_already.to_owned());
                }
            }
            Ok(new) => {
                let doc = &mut self.docs[index];
                let caret = doc.buffer.selection().head;
                let solid = text
                    .chars()
                    .take(caret)
                    .filter(|c| !c.is_whitespace())
                    .count();
                doc.buffer.set_text(&new);
                doc.buffer.set_caret(after_solid(&new, solid), false);
                doc.view.scroll_to_caret = true;
            }
            Err(p) if tell => self.json_say_error(index, &text, &p),
            Err(_) => {}
        }
    }

    /// Puts the caret on a fault of a JSON document and says what it is.
    fn json_say_error(&mut self, index: usize, text: &str, p: &Problem) {
        let t = self.strings();
        let doc = &mut self.docs[index];
        let line = doc
            .buffer
            .rope()
            .char_to_line(p.start.min(text.chars().count()))
            + 1;
        doc.buffer.set_caret(p.start, false);
        doc.view.scroll_to_caret = true;
        let message = fault_text(t, p);
        self.say(
            Level::Warn,
            fill(t.json_error_at, &[&line.to_string(), &message]),
        );
    }

    /// Sorts the keys of every object of the active JSON document, in
    /// alphabetical order; a document on several lines comes out
    /// formatted, one on a line stays on a line.
    pub(crate) fn json_sort_keys(&mut self) {
        let t = self.strings();
        let Some(index) = self
            .active
            .filter(|i| self.docs[*i].language == Language::Json)
        else {
            self.say(Level::Info, t.json_not_json.to_owned());
            return;
        };
        let doc = &self.docs[index];
        let text = doc.buffer.rope().text();
        let lenient = lenient(doc);
        let compact = match json::sort_keys(&text, lenient) {
            Ok(Some(c)) => c,
            Ok(None) => {
                self.say(Level::Info, t.json_sort_comments.to_owned());
                return;
            }
            Err(p) => {
                self.json_say_error(index, &text, &p);
                return;
            }
        };
        let new = if text.trim().contains('\n') {
            json::format(&compact, &unit(doc), lenient).unwrap_or(compact)
        } else if text.ends_with('\n') {
            compact + "\n"
        } else {
            compact
        };
        if new == text {
            self.say(Level::Info, t.json_sort_already.to_owned());
            return;
        }
        let doc = &mut self.docs[index];
        let line = doc.buffer.caret_position().0;
        doc.buffer.set_text(&new);
        let rope = doc.buffer.rope();
        let at = rope.line_to_char(line.min(rope.len_lines().saturating_sub(1)));
        doc.buffer.set_caret(at, false);
        doc.view.scroll_to_caret = true;
        self.say(Level::Info, t.json_sorted.to_owned());
    }

    /// Copies the path of the value under the caret.
    pub(crate) fn json_copy_path(&mut self) {
        let t = self.strings();
        let Some(path) = self.json_path() else {
            self.say(Level::Info, t.json_not_json.to_owned());
            return;
        };
        let shown = if path.is_empty() {
            "$".to_owned()
        } else {
            path
        };
        if let Some(ctx) = self.repaint.get() {
            ctx.copy_text(shown.clone());
        }
        self.say(Level::Info, fill(t.json_path_copied, &[&shown]));
    }

    /// The path of the value under the caret of the active JSON document.
    pub(crate) fn json_path(&mut self) -> Option<String> {
        let doc = self.active_document()?;
        if doc.language != Language::Json || doc.buffer.rope().len_chars() > MAX_CHECKED {
            return None;
        }
        let key = (doc.id, doc.buffer.version(), doc.buffer.selection().head);
        if let Some((k, path)) = &self.editing.json.path
            && *k == key
        {
            return Some(path.clone());
        }
        let text = doc.buffer.rope().text();
        let path = json::path_text(&json::path_at(&text, key.2));
        self.editing.json.path = Some((key, path.clone()));
        Some(path)
    }

    /// Whether the active document is JSON crammed on a few lines, and
    /// the banner not closed.
    pub(crate) fn json_crammed(&mut self) -> Option<usize> {
        let doc = self.active_document()?;
        if doc.language != Language::Json || self.editing.json.dismissed.contains(&doc.id) {
            return None;
        }
        let (id, version) = (doc.id, doc.buffer.version());
        let len = doc.buffer.rope().len_chars();
        let crammed = match self.editing.json.crammed.get(&id) {
            Some(&(v, c)) if v == version => c,
            _ => {
                let c = len > 400 && crammed_in(doc.buffer.rope());
                self.editing.json.crammed.insert(id, (version, c));
                c
            }
        };
        crammed.then_some(len)
    }

    /// Checks the JSON documents that changed, and puts their problems;
    /// takes back those of the files closed. At each frame.
    pub(crate) fn json_poll(&mut self) {
        let t = self.strings();
        let mut open: HashSet<PathBuf> = HashSet::new();
        for index in 0..self.docs.len() {
            let doc = &self.docs[index];
            let Some(path) = doc.path.clone() else {
                continue;
            };
            if doc.language != Language::Json {
                continue;
            }
            if !self.json_builtin(index, false) {
                // A server took it: its problems, not these.
                self.editing.json.owned.remove(&path);
                continue;
            }
            open.insert(path.clone());
            let (id, version) = (doc.id, doc.buffer.version());
            if self.editing.json.checked.get(&id) == Some(&version) {
                continue;
            }
            self.editing.json.checked.insert(id, version);
            let list = if doc.buffer.rope().len_chars() > MAX_CHECKED {
                Vec::new()
            } else {
                let text = doc.buffer.rope().text();
                json::check(&text, lenient(doc))
                    .iter()
                    .take(200)
                    .map(|p| diagnostic(doc, t, p))
                    .collect()
            };
            if list.is_empty() && !self.editing.json.owned.contains(&path) {
                continue;
            }
            self.editing.json.owned.insert(path.clone());
            self.language.lsp.set_diagnostics(path, list);
        }
        let gone: Vec<PathBuf> = self.editing.json.owned.difference(&open).cloned().collect();
        for path in gone {
            self.editing.json.owned.remove(&path);
            self.language.lsp.set_diagnostics(path, Vec::new());
        }
        let ids: HashSet<DocumentId> = self.docs.iter().map(|d| d.id).collect();
        self.editing.json.checked.retain(|id, _| ids.contains(id));
        self.editing.json.crammed.retain(|id, _| ids.contains(id));
    }
}

/// A problem of JSON as the editor shows those of the servers.
fn diagnostic(doc: &Document, t: &Strings, p: &Problem) -> Diagnostic {
    let enc = Encoding::default();
    let end = p.end.max(p.start + 1).min(doc.buffer.rope().len_chars());
    Diagnostic {
        range: Range {
            start: crate::lsp::to_lsp(doc, p.start, enc),
            end: crate::lsp::to_lsp(doc, end.max(p.start), enc),
        },
        severity: if p.fault.warning() {
            Severity::Warning
        } else {
            Severity::Error
        },
        message: fault_text(t, p),
        source: Some("JSON".to_owned()),
        code: None,
        raw: Value::Null,
        by: None,
    }
}

/// The banner over a JSON file crammed on one line: format it, open it as
/// a table, or close the banner.
/// [`json::crammed`], read in the rope without copying the text: at each
/// change of a file of tens of megabytes. Its lines are counted at no cost;
/// their lengths are read only when there are few of them.
fn crammed_in(rope: &vyron_editor::Rope) -> bool {
    let len = rope.len_chars();
    let ends_with_break = len > 0 && rope.char_at(len - 1) == Some('\n');
    let lines = rope.len_lines() - usize::from(ends_with_break);
    if lines >= rope.len_bytes() / 120 + 2 {
        return false;
    }
    let first = rope
        .chunks()
        .flat_map(str::chars)
        .find(|c| !c.is_whitespace());
    matches!(first, Some('{' | '[')) && (0..lines).any(|line| rope.line_len(line) > 400)
}

pub(crate) fn crammed_banner(wb: &mut Workbench, ui: &mut Ui, t: &Strings, colors: &Palette) {
    let Some(len) = wb.json_crammed() else {
        return;
    };
    let (mut format, mut table, mut dismiss) = (false, false, false);
    egui::Frame::new()
        .fill(mix(colors.background, colors.info, 0.12))
        .inner_margin(egui::Margin::symmetric(16, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!(
                        "{}  {}",
                        icons::INFO,
                        fill(t.json_crammed, &[&len.to_string()])
                    ))
                    .size(12.5)
                    .color(colors.text),
                );
                ui.add_space(8.0);
                if ui.button(t.json_crammed_format).clicked() {
                    format = true;
                }
                if ui.button(t.json_crammed_table).clicked() {
                    table = true;
                }
                if ui
                    .add(egui::Button::new(t.json_crammed_dismiss).frame(false))
                    .clicked()
                {
                    dismiss = true;
                }
            });
        });
    if format {
        if let Some(index) = wb.active {
            wb.json_rewrite(index, false, true);
        }
        wb.focus_editor = true;
    }
    if table {
        wb.show_tool(|w| &mut w.everyday.data_viewer);
    }
    if dismiss && let Some(doc) = wb.active_document() {
        let id = doc.id;
        wb.editing.json.dismissed.insert(id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crammed_json_is_seen_in_the_rope_as_in_the_text() {
        let long: String = std::iter::once("[".to_owned())
            .chain((0..200).map(|i| format!("{{\"id\":{i},\"name\":\"Nora Petit\"}},")))
            .chain(std::iter::once("{}]".to_owned()))
            .collect();
        let formatted = json::format(&long, "  ", false).unwrap();
        let mut cases = vec![
            long.clone(),
            format!("{long}\n"),
            format!("  \n{long}\r\n"),
            format!("{long}\n{long}\n"),
            formatted.clone(),
            format!("{formatted}\n"),
            "{\"a\": 1}".to_owned(),
            "x".repeat(2000),
            String::new(),
            "\n".repeat(500),
        ];
        // Many short lines, and a long one.
        cases.push(format!("[\n{}{long}\n]", "1,\n".repeat(3000)));
        for text in cases {
            let rope = vyron_editor::Rope::from(text.as_str());
            assert_eq!(
                crammed_in(&rope),
                json::crammed(&text),
                "{:?}",
                &text[..text.len().min(60)]
            );
        }
        assert!(crammed_in(&vyron_editor::Rope::from(long.as_str())));
    }
}
