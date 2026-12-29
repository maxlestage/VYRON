//! Every day in a folder of another computer: a file there gets another name
//! or goes away, what changes there is seen here, and a copy is forgotten.
//!
//! A name changes there first, over the connection that is open: without it,
//! nothing is done, and the person is told why.

use super::line::{Doing, Rename};
use super::{Project, words};
use crate::domains::online::parts::placed;
use crate::hot_exit::{Left, left_under};
use crate::workbench::Workbench;
use std::path::{Path, PathBuf};
use std::time::Duration;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_panel::task::{Ended, Task, Worker};
use vyron_platform_core::Changes;
use vyron_ssh::mirror::{
    self, Brought, Copy, Look, News, Removed, Stays, Trouble, forget, forget_old,
};

/// How often what is there is looked at, with the window in front and not.
const NEWS: [f64; 2] = [5.0, 30.0];
/// The open files looked at in one go.
const FILES: usize = 8;
/// A copy that is not opened for so long goes by itself.
pub(crate) const UNUSED_DAYS: u64 = 30;
const DAY: u64 = 24 * 3600;

/// The question before something is deleted there.
pub(crate) struct Deleting {
    pub(crate) title: String,
    pub(crate) text: String,
}

/// A copy about to be forgotten.
pub(crate) struct Forget {
    pub(crate) copy: Copy,
    /// How many of its files are not there yet.
    pub(crate) waits: usize,
    /// Why it stays.
    pub(crate) trouble: Option<String>,
    task: Option<Task<Result<(), Untaken>>>,
}

impl Forget {
    pub(crate) fn is_going(&self) -> bool {
        self.task.is_some()
    }
}

/// Why a copy stays here.
enum Untaken {
    Trouble(Trouble),
    /// A window that was closed kept a text for one of its files.
    Texts,
}

/// Whether a window that was closed kept a text for this copy.
fn has_texts(state: Option<&Path>, copy: &Copy) -> bool {
    state.is_some_and(|state| !matches!(left_under(state, &copy.folder, &[]), Left::Nothing))
}

impl Project {
    /// The name there of what is at `path`; none outside.
    fn name_there(&self, path: &Path) -> Option<String> {
        let place = placed(path);
        if place == self.folder() {
            return Some(String::new());
        }
        self.mirror.name(&place)
    }

    /// Whether something of this name is there, as the list says.
    fn is_listed(&self, name: &str) -> bool {
        self.list().is_some_and(|l| l.under(name).next().is_some())
    }
}

impl Workbench {
    // ── Another name, or none ───────────────────────────────────────────

    /// Why this file or folder is not copied: it is not all here.
    pub(crate) fn ssh_not_whole(&self, path: &Path) -> Option<String> {
        let p = self.ssh.project()?;
        let place = placed(path);
        if !place.starts_with(p.folder()) {
            return None;
        }
        let t = self.strings();
        let Some(away) = p.away() else {
            return Some(fill(t.ss_not_yet, &[&p.computer()]));
        };
        // The disk counts first.
        let missing = |file: &Path| file.symlink_metadata().is_err();
        let part = away.contains(&place) && missing(&place)
            || away.files_under(&place).any(|file| missing(&file));
        part.then(|| fill(t.ss_not_whole, &[&p.name_there(path).unwrap_or_default()]))
    }

    /// Why what is at `path`, in a copy, is neither moved nor deleted now.
    pub(crate) fn ssh_not_moved(&self, path: &Path) -> Option<String> {
        let t = self.strings();
        let ours = |p: &&Project| placed(path).starts_with(p.folder());
        let Some(p) = self.ssh.project().filter(ours) else {
            // In the copy of a project that is not open.
            return Some(t.ss_crosses.to_owned());
        };
        if p.is_connected() {
            return None;
        }
        Some(fill(t.ss_needs_line, &[&p.computer()]))
    }

    /// Why what is at `from` does not go to `to`: they are not on the same
    /// computer.
    pub(crate) fn ssh_crosses(&self, from: &Path, to: &Path) -> Option<String> {
        let folder = self.ssh.project()?.folder();
        let inside = |path: &Path| placed(path).starts_with(folder);
        (inside(from) && !inside(to)).then(|| self.strings().ss_crosses.to_owned())
    }

    /// Gives what is at `from` another name there, then here. False when it
    /// is not in a project of another computer.
    pub(crate) fn ssh_rename(&mut self, from: &Path, to: &Path) -> bool {
        let t = self.strings();
        let Some(p) = self.ssh.project_mut() else {
            return false;
        };
        let (Some(old), Some(new)) = (p.name_there(from), p.name_there(to)) else {
            return false;
        };
        let text = fill(t.ss_renaming, &[&old, &p.computer()]);
        p.names
            .push_back(Doing::Renaming(Rename { from: old, to: new }));
        self.say(Level::Info, text);
        true
    }

    /// Deletes there what is at `path`, then here. False when it is not in a
    /// project of another computer.
    pub(crate) fn ssh_delete(&mut self, path: &Path) -> bool {
        let t = self.strings();
        let Some(p) = self.ssh.project_mut() else {
            return false;
        };
        let Some(name) = p.name_there(path).filter(|name| !name.is_empty()) else {
            return false;
        };
        let text = fill(t.ss_deleting, &[&name, &p.computer()]);
        p.names.push_back(Doing::Deleting(name));
        self.say(Level::Info, text);
        true
    }

    /// What is asked before what is at `path` is deleted there; none when it
    /// is not in a project of another computer.
    pub(crate) fn ssh_deleting(&self, path: &Path, shown: &str) -> Option<Deleting> {
        let t = self.strings();
        let p = self.ssh.project()?;
        let name = p.name_there(path)?;
        let files = p.list().map_or(0, |list| list.under(&name).count());
        let one = p
            .list()
            .is_some_and(|l| l.files.binary_search(&name).is_ok());
        let text = match one || files == 0 {
            true => t.ss_delete_file.to_owned(),
            false => fill(t.ss_delete_folder, &[&t.count(files)]),
        };
        Some(Deleting {
            title: fill(t.ss_delete_ask, &[&shown, &p.computer()]),
            text,
        })
    }

    /// Whether what is at `path` is getting another name there, or going.
    pub(crate) fn ssh_is_moving(&self, path: &Path) -> bool {
        let Some(p) = self.ssh.project().filter(|p| p.is_changing_names()) else {
            return false;
        };
        let going = |doing: &Doing| {
            let from = match doing {
                Doing::Renaming(rename) => &rename.from,
                Doing::Deleting(name) => name,
                _ => return false,
            };
            path.starts_with(p.mirror.path(from))
        };
        p.names.iter().any(going) || p.job.as_ref().is_some_and(|job| going(&job.doing))
    }

    /// A folder was made in the project: there, it comes with its first file.
    pub(crate) fn ssh_new_folder(&mut self, folder: &Path) {
        let ours = |p: &&Project| folder.starts_with(p.folder());
        if let Some(p) = self.ssh.project().filter(ours) {
            let text = fill(self.strings().ss_new_folder, &[&p.computer()]);
            self.say(Level::Info, text);
        }
    }

    pub(super) fn ssh_renamed(
        &mut self,
        rename: &Rename,
        done: Result<Result<(), Stays>, Trouble>,
        changes: Changes,
    ) {
        let t = self.strings();
        let Some(p) = self.ssh.project() else {
            return;
        };
        let computer = p.computer().to_owned();
        let (from, to) = (p.mirror.path(&rename.from), p.mirror.path(&rename.to));
        // Never sent, or not there any more: it only has its name here.
        let only_here = !p.is_listed(&rename.from) && from.symlink_metadata().is_ok();
        match done {
            Ok(Ok(())) => {
                let project = Some(p.folder().to_path_buf());
                self.renamed(&from, &to, project, [changes]);
                let text = fill(t.ss_renamed, &[&rename.from, &rename.to, &computer]);
                self.say(Level::Info, text);
            }
            Ok(Err(Stays::Gone | Stays::Waits(_))) if only_here => {
                self.rename_and_tell(&from, &to, self.root(), Vec::new());
            }
            Ok(Err(why)) => {
                let name = match why {
                    Stays::Taken => &rename.to,
                    _ => &rename.from,
                };
                self.say(Level::Warn, words::stays(name, &why, &computer, t));
            }
            Err(trouble) => self.ssh_names_cut(&trouble),
        }
    }

    pub(super) fn ssh_deleted(
        &mut self,
        name: &str,
        done: Result<Result<Removed, Stays>, Trouble>,
        changes: Changes,
    ) {
        let t = self.strings();
        let Some(p) = self.ssh.project() else {
            return;
        };
        let computer = p.computer().to_owned();
        let path = p.mirror.path(name);
        let only_here = !p.is_listed(name) && path.symlink_metadata().is_ok();
        let removed = match done {
            Ok(Ok(removed)) => removed,
            Ok(Err(Stays::Gone | Stays::Waits(_))) if only_here => {
                self.trash_here(path);
                return;
            }
            Ok(Err(why)) => {
                self.say(Level::Warn, words::stays(name, &why, &computer, t));
                return;
            }
            Err(trouble) => {
                self.ssh_names_cut(&trouble);
                return;
            }
        };
        let gone: Vec<PathBuf> = removed.files.iter().map(|f| p.mirror.path(f)).collect();
        for path in gone.iter().filter(|path| path.symlink_metadata().is_err()) {
            self.close_gone(path);
        }
        self.files_changed(changes);
        match removed.failed {
            Some((0, _)) => self.say(Level::Info, fill(t.ss_deleted, &[&name, &computer])),
            Some((n, fault)) => {
                let why = words::fault(&fault, t);
                let text = fill(t.ss_some_left, &[&name, &t.count(n), &computer, &why]);
                self.say(Level::Warn, text);
            }
            None if removed.folder_stays => {
                self.say(Level::Warn, fill(t.ss_folder_left, &[&name, &computer]));
            }
            None => self.say(Level::Info, fill(t.ss_deleted, &[&name, &computer])),
        }
    }

    /// It is not known whether it was done.
    fn ssh_names_cut(&mut self, trouble: &Trouble) {
        tracing::warn!("a name there may not have changed: {trouble:?}");
        if let Some(p) = self.ssh.project() {
            let text = fill(self.strings().ss_names_cut, &[&p.computer()]);
            self.say(Level::Warn, text);
        }
    }

    // ── What changes there ──────────────────────────────────────────────

    /// What the person has in front of them, to be looked at there.
    pub(super) fn ssh_to_look_at(&mut self) -> Option<Doing> {
        let now = self.now;
        let p = self.ssh.project.as_mut()?;
        if p.is_at_rest() && p.programs.git.takes_look() {
            return Some(Doing::LookingAgain(self.explorer.exclude.clone()));
        }
        let p = self.ssh.project()?;
        if p.programs.git.is_acting() {
            return None;
        }
        let asked = p.programs.asks_to_look();
        if now < p.news_at && !asked || !p.is_at_rest() {
            return None;
        }
        let tree = self.explorer.tree.as_ref()?;
        let open = tree
            .read_folders()
            .filter(|dir| *dir == tree.root() || tree.is_open(dir));
        let mut folders: Vec<String> = open.filter_map(|dir| p.name_there(dir)).collect();
        // The one in front each time, the others in turn.
        let first = self.active_document().and_then(|d| d.path.clone());
        let others = self.docs.iter().filter_map(|d| d.path.clone());
        let others: Vec<PathBuf> = others.filter(|path| Some(path) != first.as_ref()).collect();
        let turn = p.turn % others.len().max(1);
        let in_turn = others.iter().cycle().skip(turn).take(others.len());
        let names = first.iter().chain(in_turn).filter_map(|path| {
            let name = p.name_there(path)?;
            (p.is_listed(&name) && !p.waiting.contains(&name)).then_some(name)
        });
        let mut files: Vec<String> = names.take(FILES).collect();
        let exclude = self.explorer.exclude.clone();
        let p = self.ssh.project_mut()?;
        p.turn = turn + FILES - 1;
        // What a search there found first: it is shown as it is there.
        let (some_folders, some_files) = p.programs.take_looks();
        folders.extend(some_folders);
        some_files.into_iter().for_each(|file| {
            if !files.contains(&file) && !p.waiting.contains(&file) {
                files.push(file);
            }
        });
        p.news_at = f64::INFINITY;
        Some(Doing::Looking(Look { folders, files }, exclude))
    }

    pub(super) fn ssh_looked(&mut self, look: &Look, news: Result<News, Trouble>) {
        let every = NEWS[usize::from(!self.guard.disk.focused)];
        let now = self.now;
        let Some(p) = self.ssh.project_mut() else {
            return;
        };
        p.news_at = now + every;
        let news = match news {
            Ok(news) => news,
            Err(trouble) => {
                tracing::warn!("what changes there is not known: {trouble:?}");
                return;
            }
        };
        // As it came again.
        for file in &look.files {
            if !news.changed.iter().any(|(changed, _)| changed == file) {
                p.seen.remove(file);
            }
        }
        for (file, attr) in news.changed {
            // One that was changed here too stays, and is not read each time.
            let is_new =
                p.seen.insert(file.clone(), (attr.size, attr.time)) != Some((attr.size, attr.time));
            if is_new {
                p.renew.push(file);
                self.git.state.stale = true;
            }
        }
        self.files_changed(news.changes);
        self.ssh_found_new();
    }

    /// Files that changed there came again; the documents follow them as
    /// after any program.
    pub(super) fn ssh_renewed(&mut self, brought: Brought) {
        for (file, came) in &brought.files {
            if matches!(came, mirror::Came::Here) {
                self.ssh_not_as_seen(file);
            } else {
                tracing::debug!("{file} did not come again: {came:?}");
            }
        }
        self.files_changed(brought.changes);
        self.check_disk_soon();
    }

    /// This file has another content now: what the person said of the one
    /// they saw, or is asked, does not count for it.
    fn ssh_not_as_seen(&mut self, file: &str) {
        let t = self.strings();
        let Some(p) = self.ssh.project_mut() else {
            return;
        };
        let path = p.mirror.path(file);
        let before = p.names.len();
        p.names.retain(|doing| match doing {
            Doing::Deleting(name) => !path.starts_with(p.mirror.path(name)),
            _ => true,
        });
        let was_said = p.names.len() < before;
        let text = fill(t.ss_n_changed, &[&file, &p.computer()]);
        let was_asked = (self.explorer.trashing).take_if(|asked| path.starts_with(placed(asked)));
        if was_said || was_asked.is_some() {
            self.say(Level::Warn, text);
        }
    }

    // ── A copy is forgotten ─────────────────────────────────────────────

    /// The person asks to forget a copy.
    pub(crate) fn ssh_ask_forget(&mut self, copy: Copy) {
        self.ssh.opening.forget = Some(Forget {
            waits: copy.waiting,
            copy,
            trouble: None,
            task: None,
        });
    }

    /// Forgets it, on a thread. What was not sent goes with it only once the
    /// person knows of it.
    pub(crate) fn ssh_forget(&mut self) {
        let Some(shelf) = self.ssh.base.clone() else {
            return;
        };
        let state = self.paths.as_ref().map(|p| p.state.clone());
        let repaint = &self.repaint;
        let texts = self.strings().ss_forget_texts;
        let Some(going) = &mut self.ssh.opening.forget else {
            return;
        };
        // Its tabs may still be open here.
        let mut docs = self.docs.iter().filter(|d| d.is_dirty());
        let inside = |path: &PathBuf| path.starts_with(&going.copy.folder);
        if docs.any(|d| d.path.as_ref().is_some_and(inside)) {
            going.trouble = Some(texts.to_owned());
            return;
        }
        let (copy, anyway) = (going.copy.clone(), going.waits > 0);
        let work = move |_: &Worker<()>| match has_texts(state.as_deref(), &copy) {
            true => Err(Untaken::Texts),
            false => forget(&shelf, &copy, anyway).map_err(Untaken::Trouble),
        };
        going.trouble = None;
        going.task = Some(Task::spawn("vyron-ssh-forget", repaint, work));
    }

    /// The copies that nobody opened for a month go, but those with something
    /// that is nowhere else, and `kept`, about to be opened.
    pub(super) fn ssh_forget_old(&mut self, kept: Option<PathBuf>) {
        let Some(base) = self.ssh.base.clone() else {
            return;
        };
        if self.ssh.places.is_empty() {
            return;
        }
        let state = self.paths.as_ref().map(|p| p.state.clone());
        let kept: Vec<PathBuf> = kept.into_iter().chain(self.state.reopen.clone()).collect();
        let work = move |_: &Worker<()>| {
            let unused = Duration::from_secs(UNUSED_DAYS * DAY);
            forget_old(&base, unused, |copy| {
                let opens = |folder: &PathBuf| folder.starts_with(&copy.folder);
                kept.iter().any(opens) || has_texts(state.as_deref(), copy)
            })
        };
        self.ssh.old = Some(Task::spawn("vyron-ssh-old", &self.repaint, work));
    }

    pub(super) fn ssh_forget_poll(&mut self) {
        if let Some(ended) = self.ssh.old.as_mut().and_then(Task::poll) {
            self.ssh.old = None;
            if let Ended::Done(gone) = ended {
                self.ssh_forgotten(&gone);
            }
        }
        let t = self.strings();
        let Some(going) = &mut self.ssh.opening.forget else {
            return;
        };
        let Some(ended) = going.task.as_mut().and_then(Task::poll) else {
            return;
        };
        going.task = None;
        let computer = going.copy.address.host().to_owned();
        going.trouble = Some(match ended {
            Ended::Done(Ok(())) => {
                let copy = going.copy.clone();
                self.ssh.opening.forget = None;
                let text = fill(t.ss_forgotten, &[&copy.address]);
                self.ssh_forgotten(&[copy]);
                self.say(Level::Info, text);
                return;
            }
            Ended::Done(Err(Untaken::Trouble(Trouble::Waits(waits)))) => {
                // Asked again, with what would be lost.
                going.waits = waits;
                going.trouble = None;
                return;
            }
            Ended::Done(Err(Untaken::Texts)) => t.ss_forget_texts.to_owned(),
            Ended::Done(Err(Untaken::Trouble(Trouble::Busy))) => t.ss_forget_open.to_owned(),
            Ended::Done(Err(Untaken::Trouble(trouble))) => {
                super::Cannot::Trouble(trouble).text(&computer, t)
            }
            _ => t.ss_other_copy.to_owned(),
        });
    }

    /// Nothing of these copies is remembered.
    fn ssh_forgotten(&mut self, gone: &[Copy]) {
        if gone.is_empty() {
            return;
        }
        // Nor the yes to run something there: it is asked again.
        let there: Vec<String> = gone.iter().map(|copy| copy.address.to_string()).collect();
        if there.iter().any(|a| self.state.commands_there.contains(a)) {
            self.online_change_git_anyway(|state| {
                state.commands_there.retain(|a| !there.contains(a));
            });
        }
        for copy in gone {
            self.close_gone(&copy.folder);
            let folder = &copy.folder;
            self.state.forget_folder(folder);
            self.online_change_git_anyway(|state| state.forget_folder(folder));
            self.tabs.closed.retain(|tab| !tab.path.starts_with(folder));
        }
        self.save_state();
        self.ssh_places();
    }
}
