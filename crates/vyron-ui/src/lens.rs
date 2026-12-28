//! Code lenses: what the language server offers at the end of the line of
//! a function — run it, its tests, its references, its implementations.
//! They are asked when the typing pauses, for the document shown; a click
//! does what they say. The languages whose tests VYRON finds have its own
//! too ([`vyron_editor_view::runnable`]).

use crate::workbench::Workbench;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_core::process::unmarked;
use vyron_core::{Language, script};
use vyron_editor_view::document::Document;
pub use vyron_editor_view::lens::*;
use vyron_editor_view::runnable::{self, Runnable};
use vyron_lsp::proto::{CodeLens, LensCommand};

/// The lenses that VYRON finds by itself in a document; none in a language
/// it does not read.
pub(crate) fn own_lenses(doc: &Document, t: &'static vyron_core::Strings) -> Option<Vec<CodeLens>> {
    let path = doc.path.as_deref()?;
    if !runnable::reads(doc.language) {
        return None;
    }
    let found = runnable::found(doc.language, path, &doc.buffer.text());
    Some(runnable::lenses(
        doc.language,
        path,
        found,
        |runs| match runs {
            Runnable::Program => t.lens_run,
            Runnable::Test(_) | Runnable::Named(..) => t.lens_run_test,
            Runnable::Tests(_) => t.lens_run_tests,
            Runnable::Benchmark(_) => t.lens_run_benchmark,
        },
    ))
}

impl Workbench {
    /// The folder of the project that `place` is in: that of its own project
    /// in a folder that groups some, else the folder open, else its own.
    pub(crate) fn top_of(&self, place: &Path) -> PathBuf {
        self.project_of(place)
            .or_else(|| Some(self.explorer.tree.as_ref()?.root().to_path_buf()))
            .filter(|top| place.starts_with(top))
            .unwrap_or_else(|| match place.is_dir() {
                true => place.to_path_buf(),
                false => place.parent().unwrap_or(place).to_path_buf(),
            })
    }

    /// Runs what a lens of VYRON says in a terminal; false when it is a lens
    /// of a server.
    pub(crate) fn own_lens_run(&mut self, index: usize, command: &LensCommand) -> bool {
        let Some(runs) = Runnable::of(&command.command, &command.arguments) else {
            return false;
        };
        let doc = &self.docs[index];
        let Some(path) = doc.path.clone() else {
            return false;
        };
        let top = self.top_of(&path);
        let open = self.explorer.tree.as_ref().map(|t| t.root());
        let text = doc.buffer.text();
        // A script names its program: said here, not by the terminal.
        if doc.language == Language::Shell
            && let Some(runner) = runnable::shell_runner(&text)
            && self.running.rooms.of(&top).is_none()
            && script::place(runner.program()).is_none()
        {
            let t = self.strings();
            let why = if cfg!(windows) {
                t.script_needs_windows
            } else {
                t.script_needs
            };
            self.say(Level::Warn, fill(why, &[&runner.program()]));
            return true;
        }
        let hidden = script::hidden;
        let write = || runnable::line(&runs, doc.language, &path, &text, &top, open, hidden);
        let found = self.running.rooms.written(&top, write);
        let Some((label, line)) = found else {
            if matches!(runs, Runnable::Named(..)) {
                let t = self.strings();
                self.say(Level::Warn, t.tr_not_alone.to_owned());
                return true;
            }
            return false;
        };
        self.lens_start(label, line);
        true
    }

    /// Runs the test at the caret in Test Radar, whatever its language.
    pub(crate) fn run_test_at_caret(&mut self) {
        let t = self.strings();
        let test = self.active.and_then(|index| {
            let doc = &self.docs[index];
            let root = unmarked(self.explorer.tree.as_ref()?.root());
            let path = unmarked(doc.path.as_deref()?);
            let file = path.strip_prefix(&root).ok()?.to_path_buf();
            let line = doc.buffer.caret_position().0;
            let text = doc.buffer.text();
            let (suite, name) = runnable::test_at(doc.language, &root, &file, &text, line)?;
            Some(Starts::Test { file, suite, name })
        });
        match test {
            Some(test) => self.start_once_saved(test),
            None => self.say(Level::Warn, t.tr_none_here.to_owned()),
        }
    }

    /// Asks the lenses of the document shown when its text changed and the
    /// typing paused.
    pub(crate) fn lens_tick(&mut self, ctx: &egui::Context) {
        if !self.config.settings.editor.code_lens {
            return;
        }
        let Some(index) = self.active else {
            return;
        };
        let now = self.now;
        let doc = &self.docs[index];
        if doc.path.is_none() {
            return;
        }
        let version = doc.buffer.version();
        let lenses = &doc.view.lens;
        if lenses.version == Some(version) && !lenses.refresh {
            return;
        }
        if let Some((asked, at)) = lenses.asked {
            let since = now - at;
            if lenses.waiting && asked == version && since < PATIENCE {
                return;
            }
            let failed = lenses.failed;
            let wait = if failed { RETRY } else { PAUSE };
            if since < wait {
                if !failed || lenses.asks_again() || self.lsp_server_starting(index) {
                    ctx.request_repaint_after(std::time::Duration::from_secs_f64(
                        wait - since + 0.05,
                    ));
                }
                return;
            }
        }
        let asked = self.lsp_lens_request(index);
        let t = self.strings();
        let doc = &mut self.docs[index];
        // Those of the server come with its answer; until then, and without
        // one, these are enough.
        if (!asked || doc.view.lens.list.is_empty())
            && let Some(own) = own_lenses(doc, t)
        {
            doc.view.lens.list = Arc::new(own);
        }
        let lenses = &mut doc.view.lens;
        lenses.asked = Some((version, now));
        lenses.refresh = false;
        lenses.waiting = asked;
        lenses.failed = !asked;
        if !asked && self.lsp_server_starting(index) {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(RETRY + 0.05));
        }
    }
}
