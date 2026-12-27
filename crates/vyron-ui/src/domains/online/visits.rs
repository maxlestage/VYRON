//! Who is in the copies of the online projects: a window can show a file of
//! one, or have a terminal or an agent in it, without its project being open
//! there. It says so to the others with a [`Visit`], and a copy is not taken
//! away, nor updated behind anyone's back, as long as there is one.
//!
//! Here too is what is looked at before a copy goes: all that this window
//! and the others have that is not on the disk. Nothing is closed before the
//! answer.

use super::words::{self, Trouble};
use super::{NEOVIM_ANSWERS, OTHERS, Shared, kept_by, resume};
use crate::hot_exit::{Left, left_under};
use crate::workbench::Workbench;
use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError, RwLock, Weak};
use std::time::{Duration, Instant};
use vyron_core::paths::real;
use vyron_git::online::{Agreed, Copy, Fault, Removed, Visit};

/// How long before a visit that could not be made is tried again.
const AGAIN: Duration = Duration::from_secs(1);

/// The visits of this window.
#[derive(Default)]
pub(super) struct Visits {
    /// By the folder of the copy.
    held: HashMap<PathBuf, Visit>,
    /// The mark of what was open the last time: the disk is only read when it
    /// changes, never at each frame.
    seen: Option<u64>,
    /// When to try again those that could not be made.
    again: Option<Instant>,
}

impl Visits {
    /// Goes out of a copy that is about to change, or to be taken away: this
    /// window is not to keep itself from doing it.
    pub fn let_go(&mut self, dir: &Path) {
        self.held.remove(dir);
        self.seen = None;
    }
}

/// The copies that a task of this window holds for a moment: one more look,
/// that ends soon. They are waited for longer than another window is.
#[derive(Clone, Default)]
pub(super) struct Ours {
    noted: Arc<Mutex<Vec<PathBuf>>>,
    /// The copies of the projects closed, as they were open here: a task that
    /// reads a file in one still has it for a moment.
    closed: Arc<Mutex<Vec<(PathBuf, Held)>>>,
}

/// A copy open here, that this does not keep open.
type Held = Weak<RwLock<Copy>>;

impl Ours {
    /// Notes that a task has this copy, until what is given is dropped.
    pub fn note(&self, dir: &Path) -> Noted {
        self.list(|list| list.push(dir.to_path_buf()));
        Noted(self.clone(), dir.to_path_buf())
    }

    /// Notes that the project open is closed: its tasks end by themselves.
    pub fn close(&self, dir: &Path, copy: &Shared) {
        self.closed(|list| list.push((dir.to_path_buf(), Arc::downgrade(copy))));
    }

    /// Whether a task has it.
    pub fn has(&self, dir: &Path) -> bool {
        self.list(|list| list.iter().any(|d| d == dir))
            || self.closed(|list| {
                list.retain(|(_, copy)| copy.strong_count() > 0);
                list.iter().any(|(d, _)| d == dir)
            })
    }

    fn list<T>(&self, does: impl FnOnce(&mut Vec<PathBuf>) -> T) -> T {
        does(&mut self.noted.lock().unwrap_or_else(PoisonError::into_inner))
    }

    fn closed<T>(&self, does: impl FnOnce(&mut Vec<(PathBuf, Held)>) -> T) -> T {
        does(&mut self.closed.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

/// See [`Ours::note`].
pub(super) struct Noted(Ours, PathBuf);

impl Drop for Noted {
    fn drop(&mut self) {
        let dir = &self.1;
        self.0.list(|list| {
            if let Some(i) = list.iter().position(|d| d == dir) {
                list.swap_remove(i);
            }
        });
    }
}

/// What a fault says of a copy that is not the project open: it is not about
/// publishing.
pub(super) fn from_outside(fault: Fault) -> Trouble {
    match fault {
        Fault::InUse => Trouble::OtherWindow,
        fault => Trouble::Fault(fault),
    }
}

/// What a text kept aside says of a copy.
fn left(state: Option<&Path>, folder: &Path, mine: &[PathBuf]) -> Option<Trouble> {
    match left_under(state?, folder, mine) {
        Left::Nothing => None,
        Left::ElsewhereOpen => Some(Trouble::OtherWindow),
        Left::Unread => Some(Trouble::KeptUnread),
        Left::Texts(files) => {
            // The person knows them by their place in the project.
            let short = |f: PathBuf| {
                let inside = real(&f).strip_prefix(folder).map(|p| {
                    let mut parts = p.components();
                    // The folder the project is opened by.
                    parts.next();
                    parts.as_path().to_path_buf()
                });
                inside.ok().filter(|p| p != Path::new("")).unwrap_or(f)
            };
            let files: Vec<PathBuf> = files.into_iter().map(short).collect();
            Some(Trouble::Kept(words::list(&files)))
        }
    }
}

/// Whether Neovim has nothing left to save, for a task: no answer is no.
pub(super) fn neovim_is_saved(unsaved: Option<vyron_nvim::Unsaved>) -> bool {
    unsaved.is_none_or(|u| u.wait(NEOVIM_ANSWERS).is_some_and(|names| names.is_empty()))
}

/// A copy that is not the project open, for the task that works on it.
pub(super) struct AtRest {
    /// Its folder.
    pub dir: PathBuf,
    /// The same, as the system names it.
    folder: PathBuf,
    /// What VYRON remembers, beside which the texts not saved are kept.
    state: Option<PathBuf>,
    /// The files of this window among them.
    mine: Vec<PathBuf>,
    ours: Ours,
}

impl AtRest {
    /// Opens it. The window that had it may be letting it go.
    pub fn resume(&self, stopped: &dyn Fn() -> bool) -> Result<(Noted, Copy), Trouble> {
        self.hold(Copy::resume, OTHERS, stopped)
    }

    /// Opens it only to look at it: the person may be using their own Git in
    /// it. Another window has `others` to let it go.
    pub fn peek(
        &self,
        others: Duration,
        stopped: &dyn Fn() -> bool,
    ) -> Result<(Noted, Copy), Trouble> {
        self.hold(Copy::peek, others, stopped)
    }

    fn hold(
        &self,
        open: fn(&Path) -> Result<Copy, Fault>,
        others: Duration,
        stopped: &dyn Fn() -> bool,
    ) -> Result<(Noted, Copy), Trouble> {
        let copy = resume(open, &self.dir, others, &self.ours, stopped).map_err(from_outside)?;
        Ok((self.ours.note(&self.dir), copy))
    }

    /// Goes in with nobody else there.
    pub fn alone(&self) -> Result<Visit, Trouble> {
        Visit::alone(&self.dir).map_err(from_outside)
    }

    /// The texts not saved that VYRON keeps for its files, if any.
    pub fn kept(&self) -> Option<Trouble> {
        left(self.state.as_deref(), &self.folder, &self.mine)
    }

    /// Takes it away, unless it has something to lose: then it says what, and
    /// nothing was changed. `agreed` is what the person saw, and let go to the
    /// Trash. `again`: its place is to be taken by the same project.
    pub fn take_away(
        self,
        agreed: Option<&Agreed>,
        again: bool,
        stopped: &dyn Fn() -> bool,
        trash: &mut dyn FnMut(&Path) -> Result<(), String>,
    ) -> Result<Removed, Trouble> {
        let (_noted, copy) = self.resume(stopped)?;
        // Looked at with nobody there: a window that was closed since the
        // question left its texts before it went out.
        let alone = self.alone()?;
        if let Some(trouble) = self.kept() {
            return Err(trouble);
        }
        // The removal comes in alone by itself.
        drop(alone);
        // Looked at here for its reasons to be told one by one; the removal
        // looks again by itself.
        if let Some(trouble) = kept_by(&copy.all_unpublished()?) {
            return Err(trouble);
        }
        copy.remove(agreed, again, trash).map_err(from_outside)
    }
}

impl Workbench {
    /// The places where this window has something: they can be in a copy.
    fn online_open_paths(&self) -> impl Iterator<Item = &Path> {
        let documents = self.docs.iter().filter_map(|d| d.path.as_deref());
        // Their documents are on their way.
        let waiting = self.guard.unsaved.keys().map(PathBuf::as_path);
        let folder = self.explorer.tree.as_ref().map(|t| t.root());
        documents
            .chain(waiting)
            .chain(self.nvim_files())
            .chain(folder)
            .chain(self.terminal_places())
            .chain(self.agent_places())
    }

    /// The folders where changes to several files are being written: a name,
    /// a replacement, the links of the notes, what a tool puts right.
    pub(crate) fn folders_written(&self) -> Vec<PathBuf> {
        let mut folders = vyron_panel::task::folders_written();
        folders.extend(self.lsp_folders_written());
        folders
    }

    /// Whether some are in this folder.
    pub(super) fn online_writes_in(&self, folder: &Path) -> bool {
        let folder = real(folder);
        let written = self.folders_written();
        written.iter().any(|place| place.starts_with(&folder))
    }

    /// The folders of the terminals still at work.
    fn terminal_places(&self) -> impl Iterator<Item = &Path> {
        let tabs = self.running.terminal.tabs.iter();
        tabs.filter_map(|tab| {
            let session = tab.session.as_ref().filter(|s| s.exited().is_none())?;
            Some([session.directory(), tab.directory.as_ref()])
        })
        .flatten()
        .flatten()
        .map(PathBuf::as_path)
    }

    /// The projects where an agent is at work, or proposes something that is
    /// not written yet.
    pub(super) fn agent_places(&self) -> impl Iterator<Item = &Path> {
        let assistant = &self.ai.assistant;
        let turns = assistant.turns.iter().flat_map(|turn| {
            let ours = turn
                .run
                .as_ref()
                .filter(|run| run.running() || run.writing.is_some() || run.at_stake() > 0);
            let theirs = turn
                .external
                .as_ref()
                .filter(|run| run.running() || run.writing.is_some() || run.at_stake() > 0);
            [
                ours.map(|run| run.root.as_path()),
                theirs.map(|run| run.request.root.as_path()),
            ]
        });
        let launch = assistant.launch.as_ref().map(|l| l.request.root.as_path());
        turns.flatten().chain(launch)
    }

    /// The folder of the copy `path` is in, one another window made too.
    pub(super) fn online_copy_of(&self, path: &Path) -> Option<PathBuf> {
        let root = &self.paths.as_ref()?.online;
        let place = real(path);
        let inside = place.strip_prefix(self.online.base.as_ref()?).ok()?;
        let dir = root.join(inside.components().next()?);
        dir.is_dir().then_some(dir)
    }

    /// The copies this window is taking away, or updating with nobody there.
    pub(super) fn online_leaving(&self) -> impl Iterator<Item = &Path> {
        let again = self.online.opening.leaving();
        again.into_iter().chain(self.online.shelf.leaving())
    }

    /// Goes in the copies this window has something in, and out of the others.
    pub(super) fn online_visits(&mut self) {
        let Some(root) = self.paths.as_ref().map(|p| &p.online) else {
            return;
        };
        // What is written goes on when its project is left.
        let written = self.folders_written();
        let written = || written.iter().map(PathBuf::as_path);
        let mut mark = DefaultHasher::new();
        for path in (self.online_open_paths())
            .chain(self.online_leaving())
            .chain(written())
        {
            path.hash(&mut mark);
        }
        self.online.base.hash(&mut mark);
        let seen = Some(mark.finish());
        let visits = &self.online.visits;
        let late = visits.again.is_some_and(|at| Instant::now() >= at);
        if seen == visits.seen && !late {
            return;
        }
        if self.online.base.is_none() {
            // Made since, maybe by another window.
            self.online.base = std::fs::canonicalize(root).ok();
        }
        let places = self.online_open_paths().chain(written());
        let mut inside: HashSet<PathBuf> = places
            .filter_map(|path| self.online_copy_of(path))
            .collect();
        for dir in self.online_leaving() {
            inside.remove(dir);
        }
        let visits = &mut self.online.visits;
        visits.seen = seen;
        visits.again = None;
        visits.held.retain(|dir, _| inside.contains(dir));
        for dir in inside {
            if visits.held.contains_key(&dir) {
                continue;
            }
            // It never keeps a document from being shown.
            match Visit::shared(&dir) {
                Ok(visit) => {
                    visits.held.insert(dir, visit);
                }
                Err(fault) => {
                    visits.again = Some(Instant::now() + AGAIN);
                    if fault == Fault::InUse
                        && let Some(ctx) = self.repaint.get()
                    {
                        ctx.request_repaint_after(AGAIN);
                    }
                }
            }
        }
    }

    /// Whether this window has something in a copy.
    pub(super) fn online_is_in(&self, dir: &Path) -> bool {
        let mut places = self.online_open_paths();
        places.any(|path| self.online_copy_of(path).as_deref() == Some(dir))
    }

    /// What keeps a copy from being taken away, that this window or another
    /// has and that is not in the copy. Nothing is closed, nor changed.
    pub(super) fn online_keeps(&mut self, dir: &Path) -> Option<Trouble> {
        let folder = real(dir);
        if self.agent_places().any(|root| self.is_under(root, &folder)) {
            return Some(Trouble::Agent);
        }
        let online = &self.online;
        let open = online.project.as_ref().filter(|p| p.dir == dir);
        // Files are copied and moved in the folder open.
        let moving = !self.explorer.file_jobs.is_empty();
        if open.is_some_and(|p| p.is_at_work() || moving)
            || self.online_writes_in(&folder)
            || online.parting.iter().any(|p| p.is_under(&folder))
            || online.shelf.is_at(dir)
            || self.online_leaving().any(|leaving| leaving == dir)
        {
            return Some(Trouble::Busy);
        }
        // One being saved is not on the disk yet.
        let formats = &self.language.lsp.format_saves;
        let mut saving = self
            .docs
            .iter()
            .filter(|d| d.saving.is_some() || formats.contains_key(&d.id));
        let mine = |p: &PathBuf| self.is_under(p, &folder);
        if saving.any(|d| d.path.as_ref().is_some_and(mine))
            || !self.online_unsaved(&folder).is_empty()
        {
            return Some(Trouble::Open);
        }
        if self.terminal_places().any(|d| self.is_under(d, &folder)) {
            return Some(Trouble::Terminal);
        }
        let mut waiting = self.guard.unsaved.keys();
        if waiting.any(|path| real(path).starts_with(&folder)) {
            return Some(Trouble::Open);
        }
        let state = self.paths.as_ref().map(|p| p.state.as_path());
        if let Some(trouble) = left(state, &folder, &self.unsaved_files()) {
            return Some(trouble);
        }
        // This window goes out for a moment, to see whether others are in.
        self.online.visits.let_go(dir);
        let alone = Visit::alone(dir).map(drop);
        self.online_visits();
        alone.err().map(from_outside)
    }

    /// Closes all that this window has in a copy about to go: its files would
    /// be shown when they are not there any more, and Windows does not let a
    /// folder go while a program is in it. [`Workbench::online_keeps`] said
    /// before that nothing of this window is lost; what Neovim has not saved
    /// is still to be waited for.
    pub(super) fn online_vacate(&mut self, dir: &Path) -> Option<vyron_nvim::Unsaved> {
        let folder = real(dir);
        let unsaved = self.nvim_unsaved(&folder, false);
        let mine = |p: &PathBuf| self.is_under(p, &folder);
        let tabs = self
            .docs
            .iter()
            .filter(|d| d.path.as_ref().is_some_and(mine))
            .map(|d| d.id)
            .collect();
        self.close_many(tabs);
        if self.online.project.as_ref().is_some_and(|p| p.dir == dir) {
            self.stop_debugging();
            self.close_folder();
        }
        // What works for another project goes on.
        let mut servers = self.language.lsp.servers.iter();
        if servers.any(|server| self.is_under(&server.root, &folder)) {
            self.lsp_stop();
        }
        if let Some(base) = &self.online.base {
            self.nvim_leave(&folder, base);
        }
        self.online.visits.let_go(dir);
        unsaved
    }

    /// The copy of this folder, for a task.
    pub(super) fn online_at_rest(&self, dir: &Path) -> AtRest {
        AtRest {
            dir: dir.to_path_buf(),
            folder: real(dir),
            state: self.paths.as_ref().map(|p| p.state.clone()),
            mine: self.unsaved_files(),
            ours: self.online.ours.clone(),
        }
    }
}
