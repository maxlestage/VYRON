//! Compare: two texts side by side in one list of changes — the file
//! being edited and what is saved on the disk, the last copy, another file,
//! or two files chosen in the explorer.

use crate::look::{Palette, mix};
use crate::modal;
use crate::workbench::Workbench;
use egui::RichText;
use std::path::{Path, PathBuf};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_core::paths::{reached_from, real, shown};
use vyron_editor::TextVersion;
use vyron_git::DiffLine;
use vyron_git::online::Pointer;

/// The largest file compared, in bytes.
const LARGEST: u64 = 8 * 1024 * 1024;

/// The document followed on the right side, at the version compared.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Live(PathBuf, TextVersion);

/// The Compare window.
#[derive(Default)]
pub struct CompareState {
    /// Whether it is open.
    pub open: bool,
    /// The names of the two sides.
    pub left_name: String,
    /// The name of the right side.
    pub right_name: String,
    left: Vec<String>,
    right: Vec<String>,
    lines: Vec<DiffLine>,
    live: Option<Live>,
    /// The file chosen in the explorer, to compare with another one.
    pub picked: Option<PathBuf>,
    /// Lines added and removed.
    pub counts: (usize, usize),
}

impl CompareState {
    /// Sets the two sides and works out what changed.
    fn set(&mut self, (left_name, left): (String, &str), (right_name, right): (String, &str)) {
        self.left_name = left_name;
        self.right_name = right_name;
        self.left = crate::git::split_lines(left);
        self.right = crate::git::split_lines(right);
        self.work_out();
        self.open = true;
    }

    fn work_out(&mut self) {
        let hunks = vyron_git::diff_lines(&self.left, &self.right);
        self.lines = vyron_git::unified(&hunks, self.left.len(), self.right.len(), 3);
        self.counts = self.lines.iter().fold((0, 0), |(a, r), l| match l {
            DiffLine::Added(_) => (a + 1, r),
            DiffLine::Removed(_) => (a, r + 1),
            _ => (a, r),
        });
    }
}

/// The text of a file, if it can be read and is not too large.
fn read(path: &Path) -> Option<String> {
    let size = std::fs::metadata(path).ok()?.len();
    if size > LARGEST {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

impl Workbench {
    /// The name of a file as the user knows it: from the folder of the project.
    fn compare_name(&self, path: &Path) -> String {
        shown(path, self.explorer.tree.as_ref().map(|t| t.root()))
    }

    /// The path of a file as the explorer has it, whatever way it was named.
    fn compare_path(&self, path: &Path) -> PathBuf {
        match &self.explorer.tree {
            Some(tree) => reached_from(tree.root(), path),
            None => real(path),
        }
    }

    /// The text of a file: its document when it is open, else the disk.
    fn compare_text(&self, path: &Path) -> Option<String> {
        // A tab has the path of the disk.
        let there = real(path);
        match self.docs.iter().find(|d| d.is_file(&there)) {
            Some(d) => Some(d.buffer.text()),
            None => read(path),
        }
    }

    /// Whether a file is only the small text of a large one, that is not here:
    /// it is not compared. The person is told, and its page downloads it.
    fn compare_large(&mut self, path: &Path) -> bool {
        let there = real(path);
        let Some(pointer) = Pointer::at(&there).filter(|_| self.online_holds_file(&there)) else {
            return false;
        };
        let t = self.strings();
        let page = fill(t.ob_page, &[&t.size(pointer.size())]);
        let text = format!("{} · {page}", self.compare_name(path));
        self.say(Level::Warn, text);
        true
    }

    /// Compares the document being edited with what is saved on the disk.
    pub(crate) fn compare_with_saved(&mut self) {
        let t = self.strings();
        let Some(d) = self.active_document() else {
            self.say(Level::Info, t.cmp_no_document.to_owned());
            return;
        };
        let Some(path) = d.path.clone() else {
            self.say(Level::Info, t.cmp_never_saved.to_owned());
            return;
        };
        let (text, version) = (d.buffer.text(), d.buffer.version());
        if self.compare_large(&path) {
            return;
        }
        let Some(saved) = read(&path) else {
            self.say(
                Level::Warn,
                fill(t.cmp_unreadable, &[&self.compare_name(&path)]),
            );
            return;
        };
        let name = self.compare_name(&path);
        self.files.compare.set(
            (fill(t.cmp_saved, &[&name]), &saved),
            (fill(t.cmp_edited, &[&name]), &text),
        );
        self.files.compare.live = Some(Live(path, version));
    }

    /// Compares a text that is not here with the one of a file.
    pub(crate) fn compare_with_text(&mut self, path: &Path, (name, there): (String, &str)) {
        let here = self.compare_name(path);
        let Some(text) = self.compare_text(path) else {
            let why = fill(self.strings().cmp_unreadable, &[&here]);
            self.say(Level::Warn, why);
            return;
        };
        let here = fill(self.strings().cmp_edited, &[&here]);
        self.files.compare.set((name, there), (here, &text));
    }

    /// Compares the last copy with the document being edited, or with what
    /// is selected in it.
    pub(crate) fn compare_with_clipboard(&mut self) {
        let t = self.strings();
        let Some(copy) = self.editing.clipboard.items().next().cloned() else {
            self.say(Level::Info, t.cmp_no_copy.to_owned());
            return;
        };
        let Some(d) = self.active_document() else {
            self.say(Level::Info, t.cmp_no_document.to_owned());
            return;
        };
        let selected = d.buffer.selected_text();
        let (name, text, live) = if selected.is_empty() {
            let live = d.path.clone().map(|p| Live(p, d.buffer.version()));
            (d.title(), d.buffer.text(), live)
        } else {
            (fill(t.cmp_selection, &[&d.title()]), selected, None)
        };
        self.files
            .compare
            .set((t.cmp_copy.to_owned(), &copy), (name, &text));
        self.files.compare.live = live;
    }

    /// Compares two files: the document being edited (or `left`) with
    /// `right`.
    pub(crate) fn compare_files(&mut self, left: Option<PathBuf>, right: PathBuf) {
        let t = self.strings();
        // The one chosen in a dialog is the one of the explorer too.
        let right = self.compare_path(&right);
        let left = match left {
            Some(p) => self.compare_path(&p),
            None => match self.active_document().and_then(|d| d.path.clone()) {
                Some(p) => p,
                None => {
                    self.say(Level::Info, t.cmp_no_document.to_owned());
                    return;
                }
            },
        };
        for path in [&left, &right] {
            let there = real(path);
            // A document is compared as it is in the editor.
            let open = self.docs.iter().any(|d| d.is_file(&there));
            if !open && self.compare_large(path) {
                self.open_path(there);
                return;
            }
        }
        let (Some(a), Some(b)) = (self.compare_text(&left), self.compare_text(&right)) else {
            let bad = if self.compare_text(&left).is_none() {
                &left
            } else {
                &right
            };
            self.say(
                Level::Warn,
                fill(t.cmp_unreadable, &[&self.compare_name(bad)]),
            );
            return;
        };
        let (left_name, right_name) = (self.compare_name(&left), self.compare_name(&right));
        self.files.compare.set((left_name, &a), (right_name, &b));
        self.files.compare.live = None;
    }

    /// Opens the palette to choose the file to compare the document with.
    pub(crate) fn compare_with_file(&mut self) {
        if self
            .active_document()
            .and_then(|d| d.path.as_ref())
            .is_none()
        {
            let t = self.strings();
            self.say(Level::Info, t.cmp_no_document.to_owned());
            return;
        }
        if self.explorer.tree.is_some() {
            self.open_palette(crate::palette::Mode::CompareWith);
            return;
        }
        // No folder: the file is chosen on the disk.
        let start = self
            .active_document()
            .and_then(|d| d.path.as_deref())
            .and_then(Path::parent)
            .map(Path::to_path_buf);
        if let Some(path) = self.dialogs.open_file(start.as_deref()) {
            self.compare_files(None, path);
        }
    }

    /// The file chosen in the explorer: kept, or compared with the one
    /// kept before.
    pub fn compare_pick(&mut self, path: PathBuf) {
        let path = self.compare_path(&path);
        match self.files.compare.picked.take() {
            Some(first) if real(&first) != real(&path) => self.compare_files(Some(first), path),
            _ => {
                let t = self.strings();
                let name = self.compare_name(&path);
                self.files.compare.picked = Some(path);
                self.say(Level::Info, fill(t.cmp_picked, &[&name]));
            }
        }
    }

    /// Follows the document compared as it is edited.
    fn compare_follow(&mut self) {
        let Some(Live(path, version)) = self.files.compare.live.clone() else {
            return;
        };
        let Some(d) = self.docs.iter().find(|d| d.is_file(&path)) else {
            return;
        };
        if d.buffer.version() == version {
            return;
        }
        let (text, version) = (d.buffer.text(), d.buffer.version());
        self.files.compare.right = crate::git::split_lines(&text);
        self.files.compare.work_out();
        self.files.compare.live = Some(Live(path, version));
    }
}

/// The window of Compare.
pub fn window(wb: &mut Workbench, ctx: &egui::Context, t: &'static Strings, colors: &Palette) {
    if !wb.files.compare.open {
        return;
    }
    wb.compare_follow();
    let c = &mut wb.files.compare;
    let (added, removed) = c.counts;
    let subtitle = format!("{}  →  {}", c.left_name, c.right_name);
    let mut swap = false;
    let header = modal::show(
        ctx,
        "vyron-compare",
        t,
        colors,
        (crate::icons::DIFF, t.cmp_title, &subtitle),
        (1100.0, 780.0),
        None,
        |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("+{added}"))
                        .strong()
                        .color(colors.success),
                );
                ui.label(
                    RichText::new(format!("−{removed}"))
                        .strong()
                        .color(colors.error),
                );
                ui.label(
                    RichText::new(t.cmp_help)
                        .size(12.0)
                        .color(colors.text_muted),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if c.live.is_none() {
                        swap = ui
                            .button(t.cmp_swap)
                            .on_hover_text(t.cmp_swap_help)
                            .clicked();
                    }
                });
            });
            ui.add_space(6.0);
            if added == 0 && removed == 0 {
                egui::Frame::new()
                    .fill(mix(colors.surface, colors.success, 0.1))
                    .corner_radius(8)
                    .inner_margin(egui::Margin::same(12))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(format!("{}  {}", crate::icons::PASS, t.cmp_same))
                                .color(colors.success),
                        );
                    });
                return;
            }
            crate::git::diff_rows(
                ui,
                "vyron-compare-rows",
                &c.left,
                &c.right,
                &c.lines,
                t,
                colors,
            );
        },
    );
    if swap {
        let c = &mut wb.files.compare;
        std::mem::swap(&mut c.left, &mut c.right);
        std::mem::swap(&mut c.left_name, &mut c.right_name);
        c.work_out();
    }
    if header.close {
        wb.files.compare.open = false;
        wb.files.compare.live = None;
        wb.focus_editor = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_changes_are_counted() {
        let mut c = CompareState::default();
        c.set(
            ("a".into(), "one\ntwo\nthree\n"),
            ("b".into(), "one\n2\nthree\nfour\n"),
        );
        assert!(c.open);
        assert_eq!(c.counts, (2, 1));
        c.set(("a".into(), "same\n"), ("b".into(), "same\n"));
        assert_eq!(c.counts, (0, 0));
    }
}
