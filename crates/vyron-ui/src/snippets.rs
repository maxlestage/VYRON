//! Snippets in the editor: a prefix then Tab writes its text, and Tab and
//! Shift+Tab go from one place to fill to the next (`for ${1:i} in …`).
//!
//! They come from VYRON (the usual ones of each language), from the user
//! (`snippets/` beside the settings: `rust.json`, `*.code-snippets`) and
//! from the project (`.vyron/snippets/*.json`, `.vscode/*.code-snippets`),
//! in the format of VS Code. The snippets of the language servers have
//! their places too.

use crate::workbench::Workbench;
use egui::{Event, Key, Modifiers, Ui};
use std::ops::Range;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;
use vyron_core::language::Language;
use vyron_core::snippet;
pub use vyron_editor_view::snippets::*;

impl Workbench {
    /// The snippets for a document: those of the project first, then of
    /// the user, then of VYRON.
    pub(crate) fn snippets_for(
        &mut self,
        language: Language,
        path: Option<&Path>,
    ) -> Arc<Vec<Snippet>> {
        let scopes = scopes(language, path);
        let mut dirs = Vec::new();
        if let Some(root) = self.explorer.tree.as_ref().map(|t| t.root().to_path_buf()) {
            dirs.push(root.join(".vyron").join("snippets"));
            dirs.push(root.join(".vscode"));
        }
        if let Some(config) = self.paths.as_ref().and_then(|p| p.themes.parent()) {
            dirs.push(config.join("snippets"));
        }
        if let Some(r) = &self.editing.snippets.read
            && r.dirs == dirs
            && r.scopes == scopes
            && r.at.elapsed() < FRESH
        {
            return r.list.clone();
        }
        let mut list = Vec::new();
        for dir in &dirs {
            let mut files = Vec::new();
            files_in(dir, &mut files);
            for (file, lang) in files {
                // In `.vscode`, only the snippets: not the settings.
                if dir.ends_with(".vscode") && lang.is_some() {
                    continue;
                }
                list.extend(read(&file, lang.as_deref(), &scopes));
            }
        }
        for (lang, prefix, body, description) in BUILTIN {
            if scopes.contains(lang) {
                list.push(Snippet {
                    prefix: (*prefix).to_owned(),
                    body: (*body).to_owned(),
                    description: (*description).to_owned(),
                });
            }
        }
        let list = Arc::new(list);
        self.editing.snippets.read = Some(Read {
            dirs,
            scopes,
            at: Instant::now(),
            list: list.clone(),
        });
        list
    }
}

/// Writes a snippet in place of `range` of the active document, and
/// selects its first place. `body` is in the syntax of snippets.
pub(crate) fn insert(wb: &mut Workbench, index: usize, range: Range<usize>, body: &str) {
    let root = wb.explorer.tree.as_ref().map(|t| t.root().to_path_buf());
    let doc = &mut wb.docs[index];
    let e = snippet::expand(body, &|name| variable(doc, root.as_deref(), name));
    let rope = doc.buffer.rope();
    let line = rope.char_to_line(range.start);
    let line_start = rope.line_to_char(line);
    let indent: String = rope
        .slice(line_start, range.start)
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect();
    let e = snippet::indent(e, &indent, &doc.buffer.indent_unit());
    start(doc, range, e);
}

/// Before the editor reads the keys: Tab and Shift+Tab go through the
/// places of the snippet being filled, Escape leaves it; else Tab after a
/// prefix writes its snippet.
pub(crate) fn before_editor(wb: &mut Workbench, ui: &mut Ui, index: usize, pane: usize) {
    let doc = &wb.docs[index];
    // Escape leaves the snippet (it also takes the focus from the editor).
    if doc.view.snippet.is_active() && ui.input(|i| i.key_pressed(Key::Escape)) {
        wb.docs[index].view.snippet = Session::default();
        return;
    }
    if ui.memory(|m| m.focused()) != Some(crate::editor::id(doc.id, pane)) {
        return;
    }
    let mut step: Option<bool> = None;
    let mut leave = false;
    let active = doc.view.snippet.is_active();
    let tab_alone = ui.input(|i| {
        i.events.iter().any(|e| {
            matches!(e, Event::Key { key: Key::Tab, pressed: true, modifiers, .. }
                if *modifiers == Modifiers::NONE)
        })
    });
    if active {
        ui.input_mut(|i| {
            i.events.retain(|e| match e {
                Event::Key {
                    key: Key::Tab,
                    pressed: true,
                    modifiers,
                    ..
                } if *modifiers == Modifiers::NONE || *modifiers == Modifiers::SHIFT => {
                    step = Some(!modifiers.shift);
                    false
                }
                Event::Key {
                    key: Key::Escape,
                    pressed: true,
                    modifiers,
                    ..
                } if *modifiers == Modifiers::NONE => {
                    leave = true;
                    false
                }
                _ => true,
            });
        });
        let doc = &mut wb.docs[index];
        if leave {
            doc.view.snippet = Session::default();
        } else if let Some(forward) = step
            && let Some(mut a) = doc.view.snippet.active.clone()
        {
            a.current = if forward {
                a.current + 1
            } else {
                a.current.saturating_sub(1)
            };
            select(doc, &mut a);
        }
        return;
    }
    if !tab_alone || !wb.config.settings.editor.snippets {
        return;
    }
    let Some((range, body)) = prefix_at_caret(wb, index) else {
        return;
    };
    let mut taken = false;
    ui.input_mut(|i| {
        i.events.retain(|e| match e {
            Event::Key {
                key: Key::Tab,
                pressed: true,
                modifiers,
                ..
            } if *modifiers == Modifiers::NONE && !taken => {
                taken = true;
                false
            }
            _ => true,
        });
    });
    insert(wb, index, range, &body);
}

/// The snippet whose prefix is just before the caret, and where the
/// prefix is.
fn prefix_at_caret(wb: &mut Workbench, index: usize) -> Option<(Range<usize>, String)> {
    let doc = &wb.docs[index];
    let b = &doc.buffer;
    let s = b.selection();
    if b.caret_count() > 1 || s.anchor != s.head {
        return None;
    }
    let rope = b.rope();
    let caret = s.head;
    if rope
        .char_at(caret)
        .is_some_and(|c| c.is_alphanumeric() || c == '_')
    {
        return None;
    }
    let line_start = rope.line_to_char(rope.char_to_line(caret));
    let before = rope.slice(line_start, caret);
    let word: String = before
        .chars()
        .rev()
        .take_while(|c| !c.is_whitespace() && !"([{,;=\"'`".contains(*c))
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    if word.is_empty() {
        return None;
    }
    let (language, path) = (doc.language, doc.path.clone());
    let list = wb.snippets_for(language, path.as_deref());
    // The longest prefix that ends the word: `#inc` as well as `inc`.
    let found = list
        .iter()
        .filter(|s| !s.prefix.is_empty() && word.ends_with(&s.prefix))
        .filter(|s| {
            let rest = &word[..word.len() - s.prefix.len()];
            rest.is_empty() || !rest.ends_with(|c: char| c.is_alphanumeric() || c == '_')
        })
        .max_by_key(|s| s.prefix.chars().count())?;
    let n = found.prefix.chars().count();
    Some((caret - n..caret, found.body.clone()))
}

/// After the editor: what is typed in a place moves the places after it;
/// typed elsewhere, or the caret gone out, the snippet is left.
pub(crate) fn after_editor(wb: &mut Workbench, index: usize) {
    let doc = &mut wb.docs[index];
    let Some(mut a) = doc.view.snippet.active.clone() else {
        return;
    };
    let b = &doc.buffer;
    let total = b.rope().len_chars();
    if b.version() != a.version {
        let current = a.stops[a.current].clone();
        let k = current.len() as isize;
        let delta = total as isize - a.total as isize;
        if k == 0 || delta % k != 0 {
            doc.view.snippet = Session::default();
            return;
        }
        let each = delta / k;
        // Each range of the place grows by `each`; what is after one moves.
        let shift = |at: usize, inclusive: bool| -> usize {
            let before = current
                .iter()
                .filter(|r| {
                    if inclusive {
                        r.start <= at
                    } else {
                        r.end <= at
                    }
                })
                .count() as isize;
            (at as isize + before * each).max(0) as usize
        };
        let grown: Vec<Range<usize>> = current
            .iter()
            .map(|r| {
                let s = shift(r.start, false);
                s..(s as isize + r.len() as isize + each).max(s as isize) as usize
            })
            .collect();
        for (i, stop) in a.stops.iter_mut().enumerate() {
            if i == a.current {
                *stop = grown.clone();
                continue;
            }
            for r in stop.iter_mut() {
                // A place inside the one typed in is gone with it.
                let s = shift(r.start, false);
                let e = shift(r.end, false).max(s);
                *r = s..e;
            }
        }
        // Every caret must be in the place typed in.
        let inside = b
            .selections()
            .iter()
            .all(|s| grown.iter().any(|r| r.start <= s.head && s.head <= r.end));
        if !inside {
            doc.view.snippet = Session::default();
            return;
        }
        a.version = b.version();
        a.total = total;
        doc.view.snippet = Session { active: Some(a) };
        return;
    }
    // The caret gone out of every place: the snippet is left.
    let head = b.selection().head;
    let near = a
        .stops
        .iter()
        .flatten()
        .any(|r| r.start <= head && head <= r.end);
    if !near {
        doc.view.snippet = Session::default();
    }
}
