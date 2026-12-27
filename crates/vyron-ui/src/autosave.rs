//! Saving without being asked: a moment after the last change, or when
//! another tab or another window is chosen. Quietly, and only the
//! documents that have a file.

use crate::workbench::Workbench;
use std::collections::{HashMap, HashSet};
use std::time::Duration;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_editor::TextVersion;
use vyron_filesystem::DocumentId;
use vyron_settings::AutoSave;

/// What auto save watches.
#[derive(Default)]
pub(crate) struct AutoSaveState {
    /// The version of each document, and when it was first seen.
    seen: HashMap<DocumentId, (TextVersion, f64)>,
    /// The documents being saved by auto save: no message when done.
    pub quiet: HashSet<DocumentId>,
    /// The documents left while the files of an agent were being written:
    /// saved once that is over.
    left: HashSet<DocumentId>,
    /// The document shown at the last frame.
    last_active: Option<DocumentId>,
    /// Whether the window had the focus at the last frame.
    focused: bool,
}

impl Workbench {
    /// Whether a document can be saved without asking. Not one whose file
    /// changed too: the person was told to choose, and the other version
    /// would be lost.
    fn can_auto_save(&self, index: usize) -> bool {
        let d = &self.docs[index];
        let both = self.guard.disk.both.contains(&d.id);
        d.path.is_some()
            && d.is_dirty()
            && d.saving.is_none()
            && !both
            // Deleted: written again, it would come back by itself.
            && !self.guard.disk.is_gone(d.id)
            && !d.path.as_ref().is_some_and(|p| self.is_being_trashed(p))
            // The person is told why when they save it themselves.
            && !d.path.as_ref().is_some_and(|p| self.online_lists(p))
    }

    /// Saves without a message; `tidy` also trims as a save asked for does.
    fn save_quietly(&mut self, index: usize, tidy: bool) {
        let id = self.docs[index].id;
        if !self.finds_gone(index) && self.write(index, tidy) {
            self.guard.auto_save.quiet.insert(id);
        }
    }

    /// Each frame: saves what is due.
    pub(crate) fn auto_save(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        let focused = ctx.input(|i| i.viewport().focused).unwrap_or(true);
        let active = self.active.map(|i| self.docs[i].id);
        let state = &mut self.guard.auto_save;
        state
            .seen
            .retain(|id, _| self.docs.iter().any(|d| d.id == *id));
        for d in &self.docs {
            let version = d.buffer.version();
            let entry = state.seen.entry(d.id).or_insert((version, now));
            if entry.0 != version {
                *entry = (version, now);
            }
        }
        let (left_tab, left_window) = (
            state.last_active.filter(|_| state.last_active != active),
            state.focused && !focused,
        );
        state.last_active = active;
        state.focused = focused;
        // What is being written for an agent may be one of these: they are
        // saved once it is known.
        let writes = self.agent_writes();
        match self.config.settings.files.auto_save {
            AutoSave::Off => self.guard.auto_save.left.clear(),
            AutoSave::AfterDelay if writes => {}
            AutoSave::AfterDelay => {
                self.guard.auto_save.left.clear();
                let delay = self.config.settings.files.auto_save_delay_ms as f64 / 1000.0;
                let mut wait: Option<f64> = None;
                for i in 0..self.docs.len() {
                    if !self.can_auto_save(i) {
                        continue;
                    }
                    let since = self
                        .guard
                        .auto_save
                        .seen
                        .get(&self.docs[i].id)
                        .map_or(now, |s| s.1);
                    let left = since + delay - now;
                    if left <= 0.0 {
                        // The line being typed keeps its spaces.
                        self.save_quietly(i, false);
                    } else {
                        wait = Some(wait.map_or(left, |w: f64| w.min(left)));
                    }
                }
                if let Some(w) = wait {
                    ctx.request_repaint_after(Duration::from_secs_f64(w));
                }
            }
            AutoSave::OnFocusChange => {
                for i in 0..self.docs.len() {
                    let id = self.docs[i].id;
                    let waited = !writes && self.guard.auto_save.left.remove(&id);
                    let left = left_window || Some(id) == left_tab || waited;
                    if left && self.can_auto_save(i) {
                        if writes {
                            self.guard.auto_save.left.insert(id);
                        } else {
                            self.save_quietly(i, true);
                        }
                    }
                }
            }
        }
    }

    /// Turns auto save on (after a delay) or off, and says so.
    pub(crate) fn toggle_auto_save(&mut self) {
        let on = self.config.settings.files.auto_save == AutoSave::Off;
        self.change_settings(|s| {
            s.files.auto_save = if on {
                AutoSave::AfterDelay
            } else {
                AutoSave::Off
            };
        });
        let t = self.strings();
        let text = if on {
            let ms = self.config.settings.files.auto_save_delay_ms;
            let delay = if ms.is_multiple_of(1000) {
                format!("{} s", ms / 1000)
            } else {
                format!("{ms} ms")
            };
            fill(t.auto_save_on, &[&delay])
        } else {
            t.auto_save_off.to_owned()
        };
        self.say(Level::Info, text);
    }
}
