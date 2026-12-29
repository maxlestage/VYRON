//! The explorer at the keyboard. A click on a row gives it the keyboard
//! (or `Mod+Shift+E`); then the arrows go through the rows, `→` opens a
//! folder and `←` closes it or goes up, `Enter` opens a file and gives
//! the keyboard to the editor, `Space` shows it without leaving the
//! explorer, `F2` renames, `Delete` puts in the trash, the copy, cut and
//! paste of the system copy, move and paste files, and letters typed go
//! to the next name that starts with them. `Escape` gives the keyboard
//! back to the editor.

use crate::files::FileAction;
use crate::workbench::Workbench;
use egui::{Event, Id, Key, Modifiers};
use std::path::{Path, PathBuf};

/// The id that holds the keyboard for the explorer.
pub(crate) fn focus_id() -> Id {
    Id::unique("vyron-explorer-keys")
}

/// A row of the explorer as it was last drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Visible {
    pub path: PathBuf,
    pub is_dir: bool,
    pub open: bool,
    pub depth: usize,
}

/// Where the keyboard is in the explorer.
#[derive(Debug, Default)]
pub(crate) struct ExplorerKeys {
    /// The row of the keyboard.
    pub cursor: Option<PathBuf>,
    /// The rows of the last frame, top to bottom.
    pub rows: Vec<Visible>,
    /// The row of the keyboard moved: it comes into view.
    pub scroll: bool,
    /// The explorer gets the keyboard once no window is open: one asked from
    /// it (a name, the trash), or the one it was shown from (the palette).
    pub back: bool,
    /// The letters typed lately, to go to a name.
    typed: String,
    typed_at: f64,
}

/// What a key does to the row of the keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Move {
    Up,
    Down,
    PageUp,
    PageDown,
    Home,
    End,
    /// `←`: the folder that holds it.
    Parent,
    /// `→` on an open folder: its first row.
    FirstChild,
}

/// The row a move goes to, from `at` (none: the top).
pub(crate) fn step(rows: &[Visible], at: Option<usize>, m: Move) -> Option<usize> {
    let last = rows.len().checked_sub(1)?;
    let Some(i) = at else {
        return Some(if matches!(m, Move::End) { last } else { 0 });
    };
    Some(match m {
        Move::Up => i.saturating_sub(1),
        Move::Down => (i + 1).min(last),
        Move::PageUp => i.saturating_sub(10),
        Move::PageDown => (i + 10).min(last),
        Move::Home => 0,
        Move::End => last,
        Move::Parent => {
            let depth = rows[i].depth;
            (0..i).rev().find(|&k| rows[k].depth < depth).unwrap_or(i)
        }
        Move::FirstChild => {
            if rows[i].is_dir
                && rows[i].open
                && rows.get(i + 1).is_some_and(|r| r.depth > rows[i].depth)
            {
                i + 1
            } else {
                i
            }
        }
    })
}

/// The next row after `at` whose name starts with `typed` (whatever the case and the accents); the
/// row itself only when nothing else does.
pub(crate) fn find_typed(rows: &[Visible], at: Option<usize>, typed: &str) -> Option<usize> {
    let typed = vyron_core::folded(typed);
    let starts = |k: usize| {
        rows[k]
            .path
            .file_name()
            .is_some_and(|n| vyron_core::folded(&n.to_string_lossy()).starts_with(&typed))
    };
    let n = rows.len();
    let from = at.unwrap_or(n.saturating_sub(1));
    // With one letter, the next one; with more, this one may still fit.
    let first = if typed.chars().count() > 1 { 0 } else { 1 };
    (first..=n)
        .map(|k| (from + k) % n.max(1))
        .find(|&k| k < n && starts(k))
}

impl Workbench {
    /// The row of the keyboard in the explorer.
    pub fn explorer_cursor(&self) -> Option<PathBuf> {
        self.explorer.keys.cursor.clone()
    }

    /// Whether the explorer has the keyboard.
    pub(crate) fn explorer_focused(&self, ctx: &egui::Context) -> bool {
        ctx.memory(|m| m.has_focus(focus_id()))
    }

    /// Gives the keyboard to the explorer, on this row.
    pub(crate) fn focus_explorer(&mut self, ctx: &egui::Context, row: Option<PathBuf>) {
        if row.is_some() {
            self.explorer.keys.cursor = row;
        }
        self.explorer.keys.scroll = true;
        if crate::modal::is_open(ctx) {
            self.explorer.keys.back = true;
        } else {
            ctx.memory_mut(|m| m.request_focus(focus_id()));
        }
    }

    /// Leaves the explorer for the editor.
    fn leave_explorer(&mut self, ctx: &egui::Context) {
        ctx.memory_mut(|m| m.surrender_focus(focus_id()));
        self.focus_editor = self.active.is_some();
    }

    /// The keys of the explorer, when it has the keyboard: before the
    /// shortcuts, which would take some of them (`F2`, `Delete`).
    pub(crate) fn explorer_keys(&mut self, ctx: &egui::Context) {
        if self.explorer.tree.is_none()
            || !self.explorer_focused(ctx)
            || self.explorer.naming.is_some()
        {
            return;
        }
        let rows = self.explorer.keys.rows.clone();
        let at = self
            .explorer
            .keys
            .cursor
            .as_ref()
            .and_then(|c| rows.iter().position(|r| &r.path == c));
        let key = |k: Key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, k));
        let moves = [
            (Key::ArrowUp, Move::Up),
            (Key::ArrowDown, Move::Down),
            (Key::PageUp, Move::PageUp),
            (Key::PageDown, Move::PageDown),
            (Key::Home, Move::Home),
            (Key::End, Move::End),
        ];
        for (k, m) in moves {
            if key(k) {
                self.go_row(&rows, step(&rows, at, m));
                return;
            }
        }
        let row = at.map(|i| rows[i].clone());
        if key(Key::ArrowRight) {
            match &row {
                Some(r) if r.is_dir && !r.open => self.toggle_folder(&r.path),
                Some(_) => self.go_row(&rows, step(&rows, at, Move::FirstChild)),
                None => self.go_row(&rows, step(&rows, at, Move::Home)),
            }
            return;
        }
        if key(Key::ArrowLeft) {
            match &row {
                Some(r) if r.is_dir && r.open => self.toggle_folder(&r.path),
                _ => self.go_row(&rows, step(&rows, at, Move::Parent)),
            }
            return;
        }
        if key(Key::Escape) {
            self.leave_explorer(ctx);
            return;
        }
        let mac = ctx.os() == egui::os::OperatingSystem::Mac;
        let delete = key(Key::Delete)
            || (mac && ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Backspace)));
        let Some(row) = row else {
            return;
        };
        if key(Key::Enter) {
            if row.is_dir {
                self.toggle_folder(&row.path);
            } else {
                self.leave_explorer(ctx);
                self.open_path_kept(row.path);
            }
            return;
        }
        if key(Key::Space) {
            if row.is_dir {
                self.toggle_folder(&row.path);
            } else {
                self.open_path_preview(row.path);
            }
            return;
        }
        if key(Key::F2) {
            self.explorer.keys.back = true;
            self.file_action(FileAction::Rename(row.path), ctx);
            return;
        }
        if delete {
            self.explorer.keys.back = true;
            self.file_action(FileAction::Trash(row.path), ctx);
            return;
        }
        // Copy, cut and paste: the events of the system, taken from the
        // editor that does not have the keyboard anyway.
        let dir = if row.is_dir {
            row.path.clone()
        } else {
            row.path.parent().map(Path::to_path_buf).unwrap_or_default()
        };
        let mut clip = None;
        let mut paste = false;
        let mut typed = String::new();
        ctx.input_mut(|i| {
            i.events.retain(|e| match e {
                Event::Copy => {
                    clip = Some(false);
                    false
                }
                Event::Cut => {
                    clip = Some(true);
                    false
                }
                Event::Paste(_) => {
                    paste = true;
                    false
                }
                Event::Text(t) if !i.modifiers.command => {
                    typed.push_str(t);
                    false
                }
                _ => true,
            })
        });
        if let Some(cut) = clip {
            self.file_action(
                match cut {
                    true => FileAction::Cut(row.path),
                    false => FileAction::Copy(row.path),
                },
                ctx,
            );
        } else if paste && self.explorer.file_clip.is_some() {
            self.file_action(FileAction::Paste(dir), ctx);
        } else if !typed.trim().is_empty() {
            self.type_to_row(ctx, &rows, at, &typed);
        }
    }

    fn go_row(&mut self, rows: &[Visible], to: Option<usize>) {
        if let Some(r) = to.and_then(|i| rows.get(i)) {
            self.explorer.keys.cursor = Some(r.path.clone());
            self.explorer.keys.scroll = true;
        }
    }

    /// Letters typed: to the next name that starts with them.
    fn type_to_row(
        &mut self,
        ctx: &egui::Context,
        rows: &[Visible],
        at: Option<usize>,
        text: &str,
    ) {
        let now = ctx.input(|i| i.time);
        let keys = &mut self.explorer.keys;
        if now - keys.typed_at > 1.0 {
            keys.typed.clear();
        }
        keys.typed.push_str(text);
        keys.typed_at = now;
        let typed = keys.typed.clone();
        let to = find_typed(rows, at, &typed);
        self.go_row(rows, to);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows() -> Vec<Visible> {
        let row = |p: &str, is_dir, open, depth| Visible {
            path: PathBuf::from(p),
            is_dir,
            open,
            depth,
        };
        vec![
            row("/p/docs", true, false, 0),
            row("/p/src", true, true, 0),
            row("/p/src/lib.rs", false, false, 1),
            row("/p/src/main.rs", false, false, 1),
            row("/p/Cargo.toml", false, false, 0),
            row("/p/README.md", false, false, 0),
        ]
    }

    #[test]
    fn the_arrows_go_through_the_rows() {
        let r = rows();
        assert_eq!(step(&r, None, Move::Down), Some(0));
        assert_eq!(step(&r, None, Move::End), Some(5));
        assert_eq!(step(&r, Some(0), Move::Up), Some(0));
        assert_eq!(step(&r, Some(5), Move::Down), Some(5));
        assert_eq!(step(&r, Some(1), Move::PageDown), Some(5));
        assert_eq!(step(&[], None, Move::Down), None);
        // Into an open folder, and out to its folder.
        assert_eq!(step(&r, Some(1), Move::FirstChild), Some(2));
        assert_eq!(step(&r, Some(0), Move::FirstChild), Some(0), "closed");
        assert_eq!(step(&r, Some(3), Move::Parent), Some(1));
        assert_eq!(step(&r, Some(4), Move::Parent), Some(4), "at the top");
    }

    #[test]
    fn letters_typed_go_to_a_name() {
        let r = rows();
        assert_eq!(find_typed(&r, None, "m"), Some(3));
        // The next one each time the same letter is typed again.
        assert_eq!(find_typed(&r, Some(2), "r"), Some(5));
        assert_eq!(find_typed(&r, Some(5), "r"), Some(5), "the only one");
        assert_eq!(find_typed(&r, Some(0), "s"), Some(1));
        // Several letters: this one still fits.
        assert_eq!(find_typed(&r, Some(4), "ca"), Some(4));
        assert_eq!(find_typed(&r, Some(4), "Cargo.x"), None);
    }
}
