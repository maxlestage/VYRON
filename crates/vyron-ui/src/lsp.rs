//! Language servers in the window: each open file is given to the server
//! of its language, which answers with completion, errors as you type,
//! definitions, references, renaming, formatting and help on hover. When a
//! language has no server on the computer, VYRON says which one to install,
//! and how.

mod answers;
mod changes;
mod completion;
mod install;
mod marks;
mod navigation;
mod pointer;
mod problems;
mod ruff;
mod running;
mod there;
mod writing;

use crate::chrome::icon_button;
use crate::icons;
use crate::look::{Palette, mix};
use crate::workbench::{BottomView, Workbench};
use egui::{
    Align2, Color32, Event, FontId, Frame, Id, Key, Margin, Modifiers, Pos2, Rect, RichText,
    ScrollArea, Sense, Stroke, Ui, pos2, vec2,
};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_core::{Language, Strings};
use vyron_editor_view::lens::Starts;
pub use vyron_editor_view::lsp::*;
pub use vyron_editor_view::lsp::{Mark, from_lsp, severity_color, to_lsp};
use vyron_filesystem::{DocumentAt, toolchain};
use vyron_lsp::proto::{
    self, Block, Capabilities, Completion, Diagnostic, Encoding, Position, Severity, Sync, TextEdit,
};
use vyron_lsp::servers::{self, Server as Spec};
use vyron_lsp::{Client, Incoming, Value, json};
use vyron_panel::task::{self, Task};

#[cfg(test)]
pub(crate) use self::changes::watched;
use self::changes::*;
pub(crate) use self::completion::NoWords;
use self::completion::*;
pub(crate) use self::install::install_banner;
use self::install::*;
use self::navigation::*;
use self::pointer::*;
pub(crate) use self::pointer::{after_editor, before_editor};
pub(crate) use self::problems::{problems_view, show_problems};
pub(crate) use self::ruff::Ruff;
pub(crate) use self::running::status_item;
use self::there::*;
pub(crate) use self::writing::Writings;
use self::writing::*;

impl Workbench {
    fn lsp_active(&mut self, tell: bool) -> Option<(usize, usize)> {
        let index = self.active?;
        let Some(s) = self.lsp_server_for(index) else {
            if tell {
                let language = self.docs[index].language;
                if servers::for_language(language).is_empty() {
                    let t = self.strings();
                    self.say(Level::Info, fill(t.lsp_unsupported, &[&language.name()]));
                } else {
                    self.language.lsp.help = Some(language);
                }
            }
            return None;
        };
        match &self.language.lsp.servers[s].state {
            ServerState::Ready => Some((index, s)),
            ServerState::Starting => {
                if tell {
                    let t = self.strings();
                    let name = self.language.lsp.servers[s].spec.name;
                    self.say(Level::Info, fill(t.lsp_starting, &[&name]));
                }
                None
            }
            ServerState::Failed(_) => {
                if tell {
                    self.language.lsp.help = Some(self.docs[index].language);
                }
                None
            }
        }
    }

    fn lsp_request(
        &mut self,
        s: usize,
        method: &str,
        params: Value,
        pending: Pending,
    ) -> Option<i64> {
        self.lsp_flush(s);
        let mut asked = None;
        if let Some(c) = &mut self.language.lsp.servers[s].client {
            let id = c.request(method, params);
            if matches!(pending, Pending::Completion { .. }) {
                if let Some((old_s, old)) = self.language.lsp.last_completion
                    && old_s == s
                    && self.language.lsp.pending.remove(&(s, old)).is_some()
                {
                    c.cancel(old);
                }
                self.language.lsp.last_completion = Some((s, id));
            }
            self.language.lsp.pending.insert((s, id), pending);
            asked = Some(id);
        }
        asked
    }
}

/// The lists and cards over the editor.
pub(crate) fn draw(wb: &mut Workbench, ctx: &egui::Context, t: &'static Strings, colors: &Palette) {
    let font_size = wb.settings().appearance.editor_font_size;
    let screen = ctx.content_rect();
    completion_menu(wb, ctx, t, colors, font_size, screen);
    hover_card(wb, ctx, t, colors, font_size, screen);
    signature_card(wb, ctx, colors, font_size);
    peek_card(wb, ctx, t, colors, font_size, screen);
    rename_box(wb, ctx, t, colors);
    places_window(wb, ctx, t, colors);
    install_window(wb, ctx, t, colors);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Run button above a test is code of the folder as much as a task.
    #[test]
    fn a_lens_runs_nothing_in_a_folder_not_trusted() {
        let dir = std::env::temp_dir().join(format!("vyron-lens-held-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a_test.ry");
        std::fs::write(&file, "x = 1\n").unwrap();
        let mut wb = Workbench::new(crate::Options {
            trust_folders: true,
            ..Default::default()
        });
        wb.open_folder(dir.clone());
        wb.open_path(file);
        wb.wait_until_idle();
        wb.docs[0].buffer.insert("y = 2\n");
        wb.lens_start("first".into(), "echo first".into());
        wb.wait_until_idle();
        wb.lens_poll();
        assert!(wb.running.terminal.tabs.is_empty());
        let said = wb.message().map(|m| m.text.clone());
        assert_eq!(said.as_deref(), Some(wb.strings().trust_first));
        // Trusted: it runs.
        wb.trust_folder();
        wb.lens_start("first".into(), "echo first".into());
        wb.wait_until_idle();
        wb.lens_poll();
        assert_eq!(wb.running.terminal.tabs.len(), 1);
        std::fs::remove_dir_all(&dir).ok();
    }

    /// What a lens runs reads the files on the disk: it starts after the
    /// changes of the editor are there, and not at all if they are not.
    #[test]
    fn a_lens_runs_once_the_files_are_saved() {
        let dir = std::env::temp_dir().join(format!("vyron-lens-save-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        let file = dir.join("sub/a_test.ry");
        std::fs::write(&file, "x = 1\n").unwrap();
        let mut wb = Workbench::new(crate::Options {
            folder: Some(dir.clone()),
            files: vec![file.clone()],
            ..Default::default()
        });
        wb.wait_until_idle();
        let ran = |wb: &Workbench| {
            let tabs = wb.running.terminal.tabs.iter();
            tabs.filter_map(|t| t.task.clone()).collect::<Vec<_>>()
        };
        wb.docs[0].buffer.insert("y = 2\n");
        assert!(wb.docs[0].is_dirty());
        wb.lens_start("first".into(), "echo first".into());
        assert!(ran(&wb).is_empty(), "started before the file was saved");
        wb.wait_until_idle();
        wb.lens_poll();
        assert_eq!(ran(&wb), ["first"]);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "y = 2\nx = 1\n");
        // Nothing to save: at once.
        wb.lens_start("second".into(), "echo second".into());
        assert_eq!(ran(&wb), ["first", "second"]);
        // The folder is a file now: it can't be saved, so nothing runs.
        std::fs::remove_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("sub"), "").unwrap();
        wb.docs[0].buffer.insert("z = 3\n");
        wb.lens_start("third".into(), "echo third".into());
        wb.wait_until_idle();
        wb.lens_poll();
        assert_eq!(ran(&wb), ["first", "second"]);
        std::fs::remove_dir_all(&dir).ok();
    }
}
