//! Files changed: the one way to say it, for all who write, and what is done
//! once everybody heard it.
//!
//! [`Workbench::files_changed`] tells it at once. A tool only leaves what it
//! wrote ([`Workbench::bring`]), told at the end of the image: its own words
//! come after its writing, and what follows would hide them.
//!
//! A listener only notes what must be read of the disk (`Told`); it is read
//! just after, in [`Workbench::follow_told`], as all listeners have heard.

use crate::workbench::Workbench;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_core::paths::real;
use vyron_event_bus::PlatformEvent;
use vyron_filesystem::{Changes, Stamp, What};

/// The last ones told, kept for the tests.
const KEPT: usize = 32;

/// With more folders than this to read again, the explorer reads all of its
/// own.
const MANY: usize = 50;

/// The files told, and what is to be done of it.
#[derive(Default)]
pub(crate) struct Told {
    /// The last ones, the newest at the end.
    last: VecDeque<Arc<Changes>>,
    /// Those told while another event was: no way to write does it.
    pub(crate) amid: usize,
    /// Left by the tools, to be told at the end of the image.
    brought: Vec<Changes>,
    /// What the listeners noted, each its own.
    pub(crate) documents: Vec<Arc<Changes>>,
    pub(crate) settings: Vec<Arc<Changes>>,
    pub(crate) preview: Vec<Arc<Changes>>,
    pub(crate) viewers: Vec<Arc<Changes>>,
}

impl Told {
    /// Whether something is still to be told, or done.
    pub(crate) fn is_busy(&self) -> bool {
        !self.brought.is_empty() || self.is_noted()
    }

    fn is_noted(&self) -> bool {
        let noted = [
            &self.documents,
            &self.settings,
            &self.preview,
            &self.viewers,
        ];
        noted.iter().any(|list| !list.is_empty())
    }
}

impl Workbench {
    /// Files were written: all those who show them are told, then follow.
    pub(crate) fn files_changed(&mut self, changes: Changes) {
        if changes.is_empty() {
            return;
        }
        let changes = Arc::new(changes);
        let told = &mut self.heard.told;
        told.last.push_back(changes.clone());
        if told.last.len() > KEPT {
            told.last.pop_front();
        }
        let amid = self.heard.is_telling();
        if amid {
            self.heard.told.amid += 1;
            tracing::warn!("files changed while another event is told: they are told after it");
        }
        self.announce(PlatformEvent::FilesChanged(changes));
        if !amid {
            self.follow_told();
        }
    }

    /// Leaves what was written, to be told at the end of the image.
    pub(crate) fn bring(&mut self, changes: Changes) {
        join(&mut self.heard.told.brought, changes);
    }

    /// Whether what was written is told to all those who follow it.
    pub(crate) fn all_is_told(&self) -> bool {
        self.heard.told.brought.is_empty()
    }

    /// Several works that ended in one image: those of one origin are told as
    /// one.
    pub(crate) fn all_changed(&mut self, works: impl IntoIterator<Item = Changes>) {
        let mut list = Vec::new();
        for changes in works {
            join(&mut list, changes);
        }
        for changes in list {
            self.files_changed(changes);
        }
    }

    /// Once by image, before a file is saved by itself or looked at on the
    /// disk: what the tools wrote is told.
    pub(crate) fn tell_brought(&mut self) {
        for changes in std::mem::take(&mut self.heard.told.brought) {
            self.files_changed(changes);
        }
        self.follow_told();
    }

    /// What was told of the files lately, the newest last: what the tests ask.
    pub fn files_told(&self) -> Vec<Arc<Changes>> {
        self.heard.told.last.iter().cloned().collect()
    }

    /// How many times files were told while another event was: never, or those
    /// who listen would write.
    pub fn files_told_amid(&self) -> usize {
        self.heard.told.amid
    }

    /// Does what the listeners noted.
    fn follow_told(&mut self) {
        if !self.heard.told.is_noted() {
            return;
        }
        // First: a file with changes of the person that was written is said
        // after it, and stays in view.
        for changes in std::mem::take(&mut self.heard.told.settings) {
            self.settings_follow(&changes);
        }
        for changes in std::mem::take(&mut self.heard.told.documents) {
            self.documents_follow(&changes);
            self.indentation_follows(&changes);
            self.image_follows(&changes);
        }
        for changes in std::mem::take(&mut self.heard.told.preview) {
            if let Some(live) = &self.files.live {
                live.server.changed(&changes);
            }
        }
        for changes in std::mem::take(&mut self.heard.told.viewers) {
            self.viewers_follow(&changes);
        }
    }

    /// The documents of files changed on the disk follow them; those with
    /// changes of the person keep them, and only the person saves them.
    fn documents_follow(&mut self, changes: &Changes) {
        // A file being opened was read before, or just as, it was written.
        let opening = self.files.opening.iter();
        let again = opening.filter(|path| changes.names(path)).cloned();
        self.files.open_again.extend(again);
        for i in 0..self.docs.len() {
            let d = &self.docs[i];
            // What is being saved is looked at once it is.
            if d.saving.is_some() || changes.document == Some(d.id) {
                continue;
            }
            let Some(path) = d.path.clone() else {
                continue;
            };
            let (id, dirty) = (d.id, d.is_dirty());
            if !written(changes, &path) && !written(changes, &real(&path)) {
                continue;
            }
            let now = Stamp::of(&path);
            match (dirty, now) {
                // Even at the same date: two writings can have one.
                (false, Some(_)) => drop(self.reload_document(i)),
                // The next look at the disk says that it is gone.
                (false, None) => {}
                // Deleted as they accepted: it does not come back by itself.
                (true, None) => {
                    self.guard.disk.both.insert(id);
                    self.look_at_file(i);
                }
                // Seen before it was told, and typed over since.
                (true, stamp) if self.holds_what_was_read(i) => self.stamp(id, stamp),
                (true, Some(stamp)) => {
                    let known = self.guard.disk.both.contains(&id);
                    self.stamp(id, Some(stamp));
                    self.guard.disk.both.insert(id);
                    if !known {
                        let t = self.strings();
                        let name = self.docs[i].title();
                        self.say(Level::Warn, fill(t.disk_changed_dirty, &[&name]));
                    }
                }
            }
        }
    }

    /// The documents under a `.editorconfig` that changed indent as it says
    /// now; where anything may have changed, only when it says another thing.
    /// The others keep what the person may have chosen for them.
    fn indentation_follows(&mut self, changes: &Changes) {
        let named = changes
            .paths()
            .filter(|path| path.ends_with(".editorconfig"));
        let folders: Vec<&Path> = named.filter_map(Path::parent).collect();
        if folders.is_empty() && changes.under.is_empty() {
            return;
        }
        for i in 0..self.docs.len() {
            let doc = &self.docs[i];
            let Some(path) = doc.path.as_deref().map(real) else {
                continue;
            };
            let named = folders.iter().any(|f| path.starts_with(f));
            let says = || !self.editorconfig_of(doc).same_indent(&doc.editorconfig);
            if named || (changes.may_reach(&path) && says()) {
                self.set_indent(i);
            }
        }
    }

    /// The Data Viewer and the hex viewer read their file again. Gone, it
    /// stays in view as it was.
    fn viewers_follow(&mut self, changes: &Changes) {
        let its = |path: &Option<PathBuf>| {
            let path = path.as_deref();
            path.is_some_and(|path| path.is_file() && reaches(changes, path))
        };
        if its(&self.everyday.data_viewer.path) {
            self.with_tool(
                |w| &mut w.everyday.data_viewer,
                |t, host| t.read_again(host),
            );
        }
        if its(&self.everyday.hex.path) {
            self.everyday.hex.read_again();
        }
    }

    /// The settings are read again when one of their files is named; where
    /// anything may have changed, only when one of them did.
    fn settings_follow(&mut self, changes: &Changes) {
        let ours = self.settings_files();
        let themes = self.paths.as_ref().map(|p| real(&p.themes));
        let named = changes.paths().any(|path| {
            path.ends_with(".vyron/settings.toml")
                || themes.as_ref().is_some_and(|t| path.starts_with(t))
                || ours.iter().any(|file| file.starts_with(path))
        });
        let reached = ours.iter().any(|file| changes.may_reach(file));
        if named || (reached && self.settings_stamps() != self.config.stamps) {
            self.reload_settings();
        }
    }

    /// The files the settings in effect come from, there or not.
    fn settings_files(&self) -> Vec<PathBuf> {
        let user = self.paths.as_ref().map(|p| real(&p.settings));
        let project = self.root().map(|r| real(&r.join(".vyron/settings.toml")));
        user.into_iter().chain(project).collect()
    }

    /// What the disk says of them.
    pub(crate) fn settings_stamps(&self) -> Vec<Option<Stamp>> {
        let files = self.settings_files();
        files.iter().map(|file| Stamp::of(file)).collect()
    }

    /// The explorer reads again the folders where something appeared or went
    /// away.
    pub(crate) fn explorer_follow(&mut self, changes: &Changes) {
        let Some(tree) = &mut self.explorer.tree else {
            return;
        };
        if changes.files.iter().all(|c| c.what == What::Written) && changes.under.is_empty() {
            return;
        }
        // By where they are on the disk, as what is told: a folder unfolded by
        // the way of a link has another path in the tree, or two.
        let mut read: BTreeMap<PathBuf, Vec<PathBuf>> = BTreeMap::new();
        for dir in tree.read_folders() {
            read.entry(real(dir)).or_default().push(dir.to_path_buf());
        }
        let root = real(tree.root());
        let shown = |f: &PathBuf| read.keys().chain([&root]).any(|dir| dir.starts_with(f));
        let anything = (changes.under.iter()).any(|f| f.starts_with(&root) || shown(f));
        if anything {
            self.refresh_explorer();
            return;
        }
        let mut places = BTreeSet::new();
        for change in &changes.files {
            if change.what == What::Written {
                continue;
            }
            if let What::Moved { from } = &change.what {
                places.extend(from.parent());
            }
            places.extend(change.path.parent());
        }
        // The nearest folder read before: one just made with what is in it
        // (`docs/notes.md`) is not there yet.
        let nearest = |dir: &Path| dir.ancestors().find_map(|dir| read.get(dir));
        let again: BTreeSet<&PathBuf> = places.into_iter().filter_map(nearest).flatten().collect();
        if again.len() > MANY {
            self.refresh_explorer();
        } else {
            let again = again.into_iter().filter_map(|dir| tree.reload(dir));
            let again = again.collect();
            self.read_dirs(again);
        }
    }
}

/// Adds `changes` to those of the same origin that were just before.
fn join(list: &mut Vec<Changes>, changes: Changes) {
    let left = match list.last_mut() {
        Some(last) => last.join(changes).err(),
        None => Some(changes),
    };
    list.extend(left);
}

/// Whether something happened to `path`, or may have, by this way or by the
/// name the disk gives it.
pub(crate) fn reaches(changes: &Changes, path: &Path) -> bool {
    let its = |path: &Path| changes.names(path) || changes.may_reach(path);
    its(path) || its(&real(path))
}

/// Whether `path` was written, or went away. Not where something was moved:
/// its documents went with it, and hold the same text.
fn written(changes: &Changes, path: &Path) -> bool {
    changes.files.iter().any(|c| match &c.what {
        What::Moved { from } => path.starts_with(from),
        _ => path.starts_with(&c.path),
    })
}

#[cfg(test)]
mod tests;
