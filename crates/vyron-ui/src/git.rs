//! Git in the window: the state of the repository (read on a thread of its
//! own, again and again), the changed lines in the margin of the editor,
//! the Git view of the sidebar, and the window of the differences.

use crate::chrome::{icon_button, section_title};
use crate::git_text;
use crate::icons;
use crate::look::{Palette, mix};
use crate::modal;
use crate::workbench::{LeftView, Workbench};
use egui::{
    Align2, Color32, FontId, Frame, Id, Margin, RichText, ScrollArea, Sense, Stroke, TextEdit, Ui,
    vec2,
};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_core::paths::real;
use vyron_core::{CommandId, Strings};
pub use vyron_editor_view::git::{Base, DocGit};
use vyron_event_bus::Deed;
use vyron_filesystem::project::Job;
use vyron_filesystem::{By, Changes, Door, Encoding, What};
use vyron_git::sequence::Operation;
use vyron_git::{Change, GitError, HunkKind, Repo, Status};
pub use vyron_panel::ago;
pub(crate) use vyron_panel::diff_view::{Stamp, numbered as diff_rows, split_lines};
pub use vyron_panels::git::*;

/// What a command may change in the project of the window; the file is named
/// from the repository.
pub(crate) enum Touch {
    Nothing,
    File(PathBuf),
    Anything,
    /// The same, by a commit of the person.
    Commit,
}

/// What a command of Git that ended is to be told of.
fn changed_by_git(touches: Touches) -> Changes {
    match touches {
        Touches::Nothing => Changes::new(By::Git),
        Touches::File(path) => {
            let what = match path.exists() {
                true => What::Written,
                false => What::Deleted,
            };
            Changes::one(By::Git, real(&path), what)
        }
        Touches::Anything(folder) | Touches::Commit(folder) => {
            Changes::anything_in(By::Git, real(&folder))
        }
    }
}

/// The files to know the last commit of: where they are, the commit that is
/// known of each, and how it is written.
type Heads = Vec<(PathBuf, Option<String>, Encoding)>;

/// Reads where a repository stands.
fn read_state(repo: Repo, wanted: Heads, history: bool) -> Refreshed {
    let status = repo.status();
    let commit = status.as_ref().ok().and_then(|s| s.commit.clone());
    let heads = wanted
        .into_iter()
        .filter(|(p, c, _)| p.starts_with(repo.root()) && (c.is_none() || *c != commit))
        .map(|(p, _, encoding)| {
            let text = git_text::of_last_commit(&repo, &p, encoding);
            let blame = text
                .as_ref()
                .filter(|_| history)
                .and_then(|_| repo.blame(&p));
            (p, text, blame)
        })
        .collect();
    let stashes = repo.stashes().unwrap_or_default();
    Refreshed {
        repo: Some(repo),
        held: None,
        status,
        heads,
        stashes,
    }
}

impl Workbench {
    /// Reads the repository again soon.
    pub(crate) fn git_refresh(&mut self) {
        self.git.state.stale = true;
        self.online_look();
    }

    /// Texts of the last commit came with a download: those that could not be
    /// read are read again.
    pub(crate) fn git_texts_again(&mut self) {
        let state = &mut self.git.state;
        if state
            .diff_head
            .take_if(|(_, _, _, text)| text.is_none())
            .is_some()
        {
            state.diff_shown = None;
        }
        for doc in &mut self.docs {
            if matches!(doc.git.base, Base::Unknown) {
                doc.git.commit = None;
            }
        }
    }

    /// Starts reading the state of the repository, if it is time.
    pub(crate) fn git_tick(&mut self, focused: bool) {
        let folder = self.explorer.tree.as_ref().map(|t| t.root().to_path_buf());
        if folder != self.git.state.folder {
            // Another folder: start again.
            self.git.state.folder = folder.clone();
            self.git.state.repo = None;
            self.git.state.held = None;
            self.git.state.status = None;
            self.git.state.marks.clear();
            self.git.state.dirs.clear();
            self.git.state.job = None;
            self.git.state.stale = true;
        }
        let Some(folder) = folder else {
            return;
        };
        // Another computer is asked less often when it takes long to answer,
        // and only while it can be.
        let elsewhere = self.is_ssh();
        let since = self.now - self.git.state.last;
        if elsewhere && (!self.git_answers() || since < 2.0 * self.git.takes) {
            return;
        }
        let every = match elsewhere {
            true => REFRESH_EVERY.max((20.0 * self.git.takes).min(60.0)),
            false => REFRESH_EVERY,
        };
        let due = focused && since > every;
        if self.git.state.job.is_some()
            || self.git.state.action.is_some()
            || !(self.git.state.stale || due)
        {
            return;
        }
        self.git.state.stale = false;
        self.git.state.last = self.now;
        let known = self.git.state.available;
        let wanted: Vec<_> = self
            .docs
            .iter()
            .filter_map(|d| Some((d.path.clone()?, d.git.commit.clone(), d.encoding)))
            .collect();
        // An online project without its history: git would name for each line
        // the person of the last commit, who may not have written it. The same
        // where the old versions of the files are only online.
        let history = self.has_past_files();
        let wake = self.waker();
        self.git.state.job = Some(Job::start(
            move |_| {
                if elsewhere {
                    let there = vyron_git::elsewhere::repository;
                    return vyron_git::elsewhere::reading(|| match there(&folder) {
                        Ok(Some(repo)) => read_state(repo, wanted, history),
                        no => Refreshed {
                            repo: None,
                            held: None,
                            status: no.map(|_| Status::default()),
                            heads: Vec::new(),
                            stashes: Vec::new(),
                        },
                    });
                }
                if known == Some(false) && !vyron_git::available() {
                    return Refreshed {
                        repo: None,
                        held: None,
                        status: Err(GitError::Missing(String::new())),
                        heads: Vec::new(),
                        stashes: Vec::new(),
                    };
                }
                let Some(repo) = Repo::discover(&folder) else {
                    let status = if vyron_git::available() {
                        Ok(Status::default())
                    } else {
                        Err(GitError::Missing(String::new()))
                    };
                    return Refreshed {
                        repo: None,
                        held: vyron_git::trust::waiting_repository(&folder),
                        status,
                        heads: Vec::new(),
                        stashes: Vec::new(),
                    };
                };
                read_state(repo, wanted, history)
            },
            wake,
        ));
    }

    /// The project in `left` is left: nothing of its repository is shown,
    /// nor kept for a click, in the next one. The message being written
    /// waits there, and a command running ends.
    pub(crate) fn git_leave(&mut self, left: &Path) {
        self.git.readings.clear();
        self.git.takes = 0.0;
        let mut before = std::mem::take(&mut self.git.state);
        if before.amend || !before.message.trim().is_empty() {
            let waits = (before.message, before.amend);
            before.messages.insert(left.to_path_buf(), waits);
        }
        if let Some(action) = before.action {
            before.elsewhere.push(Elsewhere {
                folder: left.to_path_buf(),
                action,
                touches: before.touches,
            });
        }
        self.git.state = GitState {
            available: before.available,
            messages: before.messages,
            elsewhere: before.elsewhere,
            help: before.help,
            stale: true,
            ..GitState::default()
        };
    }

    /// The project in `folder` is open: what waited there comes back.
    pub(crate) fn git_enter(&mut self, folder: &Path) {
        let state = &mut self.git.state;
        (state.message, state.amend) = state.messages.remove(folder).unwrap_or_default();
        if let Some(i) = state.elsewhere.iter().position(|e| e.folder == folder) {
            let back = state.elsewhere.remove(i);
            state.action = Some(back.action);
            state.touches = back.touches;
        }
    }

    /// Says how the commands of the projects left ended.
    fn git_elsewhere_poll(&mut self) {
        let mut over = Vec::new();
        self.git.state.elsewhere.retain_mut(|e| {
            let Some(result) = e.action.answer() else {
                return true;
            };
            over.push((
                std::mem::take(&mut e.folder),
                result,
                std::mem::take(&mut e.touches),
            ));
            false
        });
        let t = self.strings();
        for (folder, result, touches) in over {
            let (level, text) = match result {
                Ok(summary) if summary.is_empty() => (Level::Info, None),
                Ok(summary) => (Level::Info, Some(fill(t.git_done, &[&summary]))),
                Err(e) => (Level::Error, Some(fill(t.git_failed, &[&e]))),
            };
            if let Some(text) = text {
                let text = self.of_project(&folder, text);
                self.say(level, text);
            }
            // Its files may still be open here; and it may have stopped half
            // way.
            self.files_changed(changed_by_git(touches));
        }
    }

    /// Takes what git answered.
    pub(crate) fn git_poll(&mut self) {
        self.git_elsewhere_poll();
        self.git_readings_poll();
        if let Some(job) = &self.git.state.action
            && let Some(result) = job.answer()
        {
            self.git.state.action = None;
            let done = result.is_ok();
            match result {
                Ok(summary) if !summary.is_empty() => {
                    let t = self.strings();
                    self.say(Level::Info, fill(t.git_done, &[&summary]));
                }
                Ok(_) => {}
                Err(e) => {
                    let t = self.strings();
                    self.git.state.error = Some(e.to_string());
                    self.say(Level::Error, fill(t.git_failed, &[&e]));
                }
            }
            self.git_refresh();
            // A pull, a stash, a switch of branch changed files; one that
            // failed may have stopped half way.
            let touches = std::mem::take(&mut self.git.state.touches);
            let committed = match &touches {
                Touches::Commit(repo) if done => Some(repo.clone()),
                _ => None,
            };
            // The files of another computer come again by themselves.
            if !self.ssh_git_did(&touches) {
                self.files_changed(changed_by_git(touches));
            }
            if let Some(repo) = committed {
                self.say_done(Deed::Committed(repo));
            }
        }
        let Some(job) = &self.git.state.job else {
            return;
        };
        let Some(r) = job.answer() else {
            return;
        };
        self.git.state.job = None;
        self.git.takes = self.now - self.git.state.last;
        if self.is_ssh() && r.status.is_err() && !self.git_answers() {
            // Its connection fell: what was known stays shown.
            self.git.state.stale = true;
            return;
        }
        self.git.state.stashes = r.stashes;
        self.git.state.held = r.held;
        match r.status {
            Err(GitError::Missing(_)) => {
                self.git.state.available = Some(false);
                self.git.state.repo = None;
                self.git.state.status = None;
            }
            Err(e) => {
                self.git.state.available = Some(true);
                self.git.state.error = Some(e.to_string());
            }
            Ok(status) => {
                self.git.state.available = Some(true);
                self.git.state.repo = r.repo;
                let commit = status.commit.clone();
                // What the explorer shows.
                self.git.state.marks.clear();
                self.git.state.dirs.clear();
                if let Some(repo) = &self.git.state.repo {
                    for f in &status.files {
                        let rel = f.path.to_string_lossy();
                        let rel = rel.strip_suffix('/').unwrap_or(&rel);
                        let path = repo.root().join(rel);
                        if let Some(c) = f.change() {
                            self.git.state.marks.insert(path.clone(), c);
                        }
                        for dir in path.ancestors().skip(1) {
                            if !dir.starts_with(repo.root())
                                || !self.git.state.dirs.insert(dir.into())
                            {
                                break;
                            }
                        }
                    }
                }
                // The texts of the last commit of the open files.
                for (path, text, blame) in r.heads {
                    let untracked = self.git.state.mark(&path).is_some_and(|(c, dir)| {
                        !dir && matches!(c, Change::Untracked | Change::Added)
                    });
                    if let Some(d) = self
                        .docs
                        .iter_mut()
                        .find(|d| d.path.as_ref() == Some(&path))
                    {
                        d.git.base = match text {
                            Some(t) => Base::Head(Arc::new(split_lines(&t))),
                            None if untracked => Base::New,
                            None => Base::Unknown,
                        };
                        d.git.commit = commit.clone();
                        d.git.blame = blame.map(Arc::new);
                        d.git.version = None;
                    }
                }
                if self.git.state.repo.is_none() {
                    for d in &mut self.docs {
                        if !matches!(d.git.base, Base::Unknown) {
                            d.git = Default::default();
                        }
                    }
                }
                self.memory_join(&status);
                self.git.state.status = Some(Arc::new(status));
            }
        }
    }

    /// Runs a git action on a thread, for another view: the state is read
    /// again after it, and what it says is shown.
    pub(crate) fn git_run(
        &mut self,
        work: impl FnOnce(&Repo) -> Result<String, GitError> + Send + 'static,
    ) {
        self.git_action(Touch::Anything, work);
    }

    /// Runs a git action on a thread; the state is read again after it, and
    /// what it `touches` is told.
    pub(crate) fn git_action(
        &mut self,
        touches: Touch,
        work: impl FnOnce(&Repo) -> Result<String, GitError> + Send + 'static,
    ) {
        let Some(repo) = self.git.state.repo.clone() else {
            return;
        };
        if self.git.state.action.is_some() {
            return;
        }
        let go = match self.ssh_git_begins() {
            None => None,
            Some(Ok(go)) => Some(go),
            Some(Err(why)) => {
                self.say(Level::Warn, why);
                return;
            }
        };
        self.git.state.error = None;
        self.git.state.touches = match touches {
            Touch::Nothing => Touches::Nothing,
            Touch::File(rel) => Touches::File(repo.root().join(rel)),
            Touch::Anything => Touches::Anything(repo.root().to_path_buf()),
            Touch::Commit => Touches::Commit(repo.root().to_path_buf()),
        };
        let wake = self.waker();
        let work = move |_: &std::sync::atomic::AtomicBool| match go {
            Some(go) => go.then(|| work(&repo)),
            None => work(&repo),
        };
        self.git.state.action = Some(Job::start(work, wake));
    }

    /// Stages one changed block of the active document, and only it.
    pub(crate) fn stage_hunk(&mut self, index: usize) {
        let t = self.strings();
        let Some(d) = self.active_document() else {
            return;
        };
        let (Some(path), Some(h)) = (d.path.clone(), d.git.hunks.get(index).cloned()) else {
            return;
        };
        let text = d.buffer.text();
        let form = (d.encoding, d.line_ending);
        let done = t.hunk_staged;
        self.git_action(Touch::Nothing, move |r| {
            git_text::stage_lines(r, &path, &text, h.new.clone(), form, t).map(|staged| {
                if staged {
                    done.to_owned()
                } else {
                    String::new()
                }
            })
        });
    }

    /// Stages files.
    pub(crate) fn git_stage(&mut self, paths: Vec<PathBuf>) {
        self.git_action(Touch::Nothing, move |r| {
            r.stage(&paths).map(|_| String::new())
        });
    }

    /// Takes files out of the next commit.
    pub(crate) fn git_unstage(&mut self, paths: Vec<PathBuf>) {
        let unborn = self.git.state.status.as_ref().is_some_and(|s| s.unborn);
        self.git_action(Touch::Nothing, move |r| {
            r.unstage(&paths, unborn).map(|_| String::new())
        });
    }

    /// Stages every change.
    pub(crate) fn git_stage_all(&mut self) {
        self.git_action(Touch::Nothing, |r| r.stage_all().map(|_| String::new()));
    }

    /// Gives a file back its content of the last commit, or removes a new
    /// file: Git never had what it holds, so it is kept in Code Timeline.
    pub(crate) fn git_discard(&mut self, rel: PathBuf) {
        let Some(repo) = self.git.state.repo.clone() else {
            return;
        };
        let new = self
            .git
            .state
            .marks
            .get(&repo.root().join(&rel))
            .is_some_and(|c| *c == Change::Untracked);
        let abs = repo.root().join(&rel);
        if !new {
            self.git_action(Touch::File(rel.clone()), move |r| {
                r.discard(&[rel]).map(|_| String::new())
            });
            return;
        }
        // Not while an action of Git may be reading it.
        if self.git.state.action.is_some() {
            return;
        }
        if self.ssh_delete(&abs) {
            return;
        }
        let mut door = Door::of_project(repo.root(), By::Git, self.history_place());
        let removed = door.remove(&abs);
        self.git_refresh();
        self.files_changed(door.close());
        self.git.state.error = None;
        if let Err(e) = removed {
            let t = self.strings();
            let why = t.plain(&e.to_string());
            self.say(Level::Error, fill(t.git_failed, &[&why]));
            self.git.state.error = Some(why);
        }
    }

    /// Commits what is staged; with nothing staged, every change.
    pub(crate) fn git_commit(&mut self) {
        let t = self.strings();
        let message = self.git.state.message.trim().to_owned();
        if self.is_online() {
            self.online_publish(Some(message));
            return;
        }
        if message.is_empty() && !self.git.state.amend {
            self.say(Level::Warn, t.git_message_empty.to_owned());
            return;
        }
        let Some(status) = &self.git.state.status else {
            return;
        };
        let nothing_staged = status.staged().count() == 0;
        if nothing_staged && status.files.is_empty() && !self.git.state.amend {
            self.say(Level::Info, t.git_clean.to_owned());
            return;
        }
        let amend = self.git.state.amend;
        self.git_action(Touch::Commit, move |r| {
            if nothing_staged {
                r.stage_all()?;
            }
            let message = if message.is_empty() {
                r.last_message().unwrap_or_default()
            } else {
                message
            };
            r.commit(&message, amend)
        });
        self.git.state.message.clear();
        self.git.state.amend = false;
    }

    /// Lists the branches in the palette, to check one out.
    pub(crate) fn git_branches(&mut self) {
        use crate::palette::Mode;
        if self
            .app
            .palette
            .as_ref()
            .is_some_and(|p| p.mode == Mode::Branches)
        {
            self.app.palette = None;
            return;
        }
        let Some(repo) = self.git_repo_or_say() else {
            return;
        };
        // Opened at once: what is typed meanwhile goes in it.
        self.open_palette(Mode::Branches);
        let read = ("branches", String::new());
        self.git_read(read, repo, Repo::branches, |wb, branches| match branches {
            Ok(list) => wb.git.state.branches = list,
            Err(e) => wb.git_no_list(Mode::Branches, &e),
        });
    }

    /// A list could not be read: its palette closes, and it is said why.
    pub(crate) fn git_no_list(&mut self, mode: crate::palette::Mode, why: &GitError) {
        self.app.palette.take_if(|p| p.mode == mode);
        let text = fill(self.strings().git_failed, &[why]);
        self.say(Level::Error, text);
    }

    /// Asks the name of a new branch, in the palette.
    pub(crate) fn git_new_branch(&mut self) {
        if self.git_repo_or_say().is_some() {
            self.open_palette(crate::palette::Mode::NewBranch);
        }
    }

    pub(crate) fn git_repo_or_say(&mut self) -> Option<Repo> {
        let repo = self.git.state.repo.clone().filter(|_| self.git_answers());
        if repo.is_none() {
            let why = self.git_no_repo(self.strings().git_not_repo);
            self.say(Level::Info, why);
        }
        repo
    }

    /// Why there is no Git in the folder open: `usual` when it is in no
    /// repository, or that its repository is not trusted.
    pub(crate) fn git_no_repo(&self, usual: &str) -> String {
        self.git_held_why().unwrap_or_else(|| usual.to_owned())
    }

    /// Why Git does not run in the folder open, though it has a repository:
    /// nobody trusted it.
    pub(crate) fn git_held_why(&self) -> Option<String> {
        if self.is_ssh() {
            return self.ssh_git_why();
        }
        let root = self.git.state.held.as_ref()?;
        // Trusting the folder open comes first, wherever its repository
        // begins: the banner is there for that.
        if self.app.restricted {
            return Some(self.strings().git_waits_help.to_owned());
        }
        let root = crate::trust::readable(root);
        Some(fill(self.strings().git_repo_held, &[&root]))
    }

    /// Why Git is not asked for the last commit of the folder open, when it
    /// is because nobody trusted it: a file is not new for all that.
    fn git_held(&self) -> Option<String> {
        if self.git.state.repo.is_some() {
            return None;
        }
        let t = self.strings();
        if self.is_ssh() {
            return self.ssh_git_why();
        }
        if self.is_restricted() {
            return Some(t.diff_untrusted.to_owned());
        }
        (self.git.state.held.is_some()).then(|| self.git_no_repo(t.git_not_repo))
    }

    /// Checks out a branch of the list.
    pub(crate) fn git_switch(&mut self, index: usize) {
        if self.online_refuses(|t| t.ol_no_switch) {
            return;
        }
        let Some(branch) = self.git.state.branches.get(index).cloned() else {
            return;
        };
        if branch.current {
            return;
        }
        let t = self.strings();
        // A branch of a remote gives its name to the branch made here.
        let name = if branch.remote {
            branch
                .name
                .split_once('/')
                .map_or(branch.name.clone(), |(_, n)| n.to_owned())
        } else {
            branch.name.clone()
        };
        self.git_action(Touch::Anything, move |r| {
            r.switch(&branch).map(|_| fill(t.branch_switched, &[&name]))
        });
    }

    /// Makes a branch and checks it out.
    pub(crate) fn git_create_branch(&mut self, name: String) {
        if self.online_refuses(|t| t.ol_no_switch) {
            return;
        }
        let t = self.strings();
        if !vyron_git::valid_branch_name(&name) {
            self.say(Level::Warn, t.branch_bad_name.to_owned());
            return;
        }
        self.git_action(Touch::Anything, move |r| {
            r.create_branch(&name)
                .map(|_| fill(t.branch_created, &[&name]))
        });
    }

    /// Fetches, pulls or pushes, on a thread: the network may be slow.
    pub(crate) fn git_sync(&mut self, command: CommandId) {
        if self.git_repo_or_say().is_none() {
            return;
        }
        let t = self.strings();
        let doing = match command {
            CommandId::GitFetch => t.git_fetching,
            CommandId::GitPull => t.git_pulling,
            _ => t.git_pushing,
        };
        self.say(Level::Info, doing.to_owned());
        let touches = match command {
            CommandId::GitFetch => Touch::Nothing,
            _ => Touch::Anything,
        };
        self.git_action(touches, move |r| {
            let done = match command {
                CommandId::GitFetch => r.fetch(),
                CommandId::GitPull => r.pull(),
                _ => r.push(),
            };
            done.map_err(|e| match e {
                GitError::Failed(m) if m == "no remote" => GitError::Failed(t.git_no_remote.into()),
                other => other,
            })
        });
    }

    /// The documents of the repository that are not saved yet.
    pub(crate) fn git_unsaved(&self, repo: &Repo) -> Vec<String> {
        self.docs
            .iter()
            .filter(|d| d.is_dirty() && d.path.as_ref().is_some_and(|p| p.starts_with(repo.root())))
            .map(|d| d.title())
            .collect()
    }

    /// Asks a name for the changes to put aside, in the palette.
    pub(crate) fn git_stash_ask(&mut self) {
        if self.git_repo_or_say().is_some() {
            self.open_palette(crate::palette::Mode::Stash);
        }
    }

    /// Puts the changes aside (`git stash`), the new files too when
    /// `untracked`. What is not saved yet would stay in the editor over
    /// files gone back to the last commit: it is saved first, or nothing
    /// is done.
    pub(crate) fn git_stash_save(&mut self, message: String, untracked: bool) {
        let Some(repo) = self.git_repo_or_say() else {
            return;
        };
        let t = self.strings();
        let unsaved = self.git_unsaved(&repo);
        if !unsaved.is_empty() {
            self.say(
                Level::Warn,
                fill(t.git_stash_unsaved, &[&unsaved.join(", ")]),
            );
            return;
        }
        self.git_action(Touch::Anything, move |r| {
            Ok(if r.stash_push(&message, untracked)? {
                let name = if message.trim().is_empty() {
                    "stash@{0}"
                } else {
                    message.trim()
                };
                fill(t.git_stash_saved, &[&name])
            } else {
                t.git_stash_nothing.to_owned()
            })
        });
    }

    /// Goes on with the merge, rebase, cherry-pick or revert git stopped,
    /// skips the commit it stopped at, or gives it up.
    pub(crate) fn git_operation(&mut self, step: OpStep) {
        let Some(repo) = self.git_repo_or_say() else {
            return;
        };
        let Some(op) = self.git.state.status.as_ref().and_then(|s| s.operation) else {
            return;
        };
        let t = self.strings();
        if step == OpStep::Abort && !self.git.state.confirm_abort {
            self.git.state.confirm_abort = true;
            return;
        }
        self.git.state.confirm_abort = false;
        let unsaved = self.git_unsaved(&repo);
        if step == OpStep::Continue && !unsaved.is_empty() {
            self.say(Level::Warn, fill(t.op_unsaved, &[&unsaved.join(", ")]));
            return;
        }
        self.git_action(Touch::Anything, move |r| {
            let done = match step {
                OpStep::Continue => r.operation_continue(op),
                OpStep::Skip => r.operation_skip(op),
                OpStep::Abort => r.operation_abort(op),
            };
            match (done, r.operation()) {
                (Err(GitError::Failed(e)), _) if e.starts_with("conflict: ") => Err(
                    GitError::Failed(fill(t.op_markers, &[&&e["conflict: ".len()..]])),
                ),
                // Stopped again further on: the banner says where.
                (Err(_), Some(_)) => Ok(t.op_stopped.to_owned()),
                (Err(e), None) => Err(e),
                (Ok(()), Some(_)) => Ok(t.op_stopped.to_owned()),
                (Ok(()), None) => Ok(match step {
                    OpStep::Abort => t.op_aborted,
                    _ => t.op_finished,
                }
                .to_owned()),
            }
        });
    }

    /// Lists the changes put aside in the palette, to apply one again.
    pub(crate) fn git_stash_list(&mut self) {
        use crate::palette::Mode;
        if self
            .app
            .palette
            .as_ref()
            .is_some_and(|p| p.mode == Mode::Stashes)
        {
            self.app.palette = None;
            return;
        }
        let Some(repo) = self.git_repo_or_say() else {
            return;
        };
        self.open_palette(Mode::Stashes);
        let read = ("stashes", String::new());
        self.git_read(read, repo, Repo::stashes, |wb, stashes| match stashes {
            Ok(list) => {
                if list.is_empty() {
                    wb.app.palette.take_if(|p| p.mode == Mode::Stashes);
                    wb.say(Level::Info, wb.strings().git_stashes_none.to_owned());
                }
                wb.git.state.stashes = list;
            }
            Err(e) => wb.git_no_list(Mode::Stashes, &e),
        });
    }

    /// Applies a stash again, and takes it off the list when `drop`.
    pub(crate) fn git_stash_apply(&mut self, index: usize, drop: bool) {
        let Some(stash) = self.git.state.stashes.get(index).cloned() else {
            return;
        };
        let t = self.strings();
        // Git would put back the new files, then stop at a file changed
        // here too, half done: asked before.
        let busy = |status: &Status, files: &[(char, PathBuf)]| {
            let both = |f: &&vyron_git::FileStatus| files.iter().any(|(_, p)| *p == f.path);
            let busy = status.files.iter().filter(both);
            let busy = busy.map(|f| f.path.to_string_lossy().replace('\\', "/"));
            let busy: Vec<String> = busy.collect();
            (!busy.is_empty()).then(|| fill(t.git_stash_busy, &[&busy.join(", ")]))
        };
        // On another computer they are asked in the task, just before.
        let elsewhere = self.is_ssh();
        if !elsewhere {
            let files = self.git_stash_files(index);
            let status = self.git.state.status.as_ref();
            if let Some(why) = status.and_then(|status| busy(status, &files)) {
                self.say(Level::Warn, why);
                return;
            }
        }
        let done = if drop {
            t.git_stash_popped
        } else {
            t.git_stash_applied
        };
        self.git_action(Touch::Anything, move |r| {
            if elsewhere && let Some(why) = busy(&r.status()?, &r.stash_files(&stash)) {
                return Err(GitError::Failed(why));
            }
            r.stash_apply(&stash, drop)
                .map(|_| fill(done, &[&stash.message]))
        });
    }

    /// Deletes a stash, once the second click confirms it.
    pub(crate) fn git_stash_drop(&mut self, index: usize) {
        let Some(stash) = self.git.state.stashes.get(index).cloned() else {
            return;
        };
        if self.git.state.confirm_drop.as_ref() != Some(&stash.hash) {
            self.git.state.confirm_drop = Some(stash.hash);
            return;
        }
        self.git.state.confirm_drop = None;
        let t = self.strings();
        self.git_action(Touch::Nothing, move |r| {
            r.stash_drop(&stash)
                .map(|_| fill(t.git_stash_dropped, &[&stash.message]))
        });
    }

    /// The files a stash changes, read once.
    fn git_stash_files(&mut self, index: usize) -> Vec<(char, PathBuf)> {
        let (Some(stash), Some(repo)) = (self.git.state.stashes.get(index), &self.git.state.repo)
        else {
            return Vec::new();
        };
        let hash = stash.hash.clone();
        if !self.git.state.stash_files.contains_key(&hash) && self.git_answers() {
            let (repo, stash, of) = (repo.clone(), stash.clone(), hash.clone());
            let read = move |repo: &Repo| repo.stash_files(&stash);
            self.git_read(("stash", hash.clone()), repo, read, |wb, files| {
                // An answer that did not come is no list.
                if !files.is_empty() || wb.git_answers() {
                    wb.git.state.stash_files.insert(of, files);
                }
            });
        }
        let files = self.git.state.stash_files.get(&hash);
        files.cloned().unwrap_or_default()
    }

    /// Makes the folder a repository.
    pub(crate) fn git_init(&mut self) {
        let Some(folder) = self.git.state.folder.clone() else {
            return;
        };
        match vyron_git::init(&folder) {
            Ok(()) => {
                let t = self.strings();
                self.say(Level::Info, t.git_initialized.to_owned());
            }
            Err(e) => self.say(Level::Error, e.to_string()),
        }
        self.git.state.stale = true;
    }

    /// Shows the differences of a file with its last commit.
    pub(crate) fn show_diff(&mut self, path: PathBuf) {
        self.git.state.diff = Some(path);
    }

    /// Goes to the next (or previous) changed block of the document.
    pub(crate) fn go_to_change(&mut self, forward: bool) {
        let Some(d) = self.active_document_mut() else {
            return;
        };
        update_hunks(d);
        let (line, _) = d.buffer.caret_position();
        let hunks = d.git.hunks.clone();
        if hunks.is_empty() {
            return;
        }
        let target = if forward {
            hunks.iter().find(|h| h.new.start > line).or(hunks.first())
        } else {
            hunks
                .iter()
                .rev()
                .find(|h| h.new.end.max(h.new.start + 1) <= line)
                .or(hunks.last())
        };
        if let Some(h) = target {
            let at = d.buffer.position_at(h.new.start, 0);
            d.buffer.set_caret(at, false);
            d.view.scroll_to_caret = true;
            d.git.open = hunks.iter().position(|x| x == h);
        }
    }
}

/// The Git view of the sidebar.
pub fn sidebar(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    let muted = colors.text_muted;
    let explain = |ui: &mut Ui, text: &str| {
        ui.label(RichText::new(text).size(12.0).color(muted));
    };
    if wb.explorer.tree.is_none() {
        explain(ui, t.git_no_folder);
        return;
    }
    let online = wb.is_online();
    if online {
        crate::view::online::card(wb, ui, t, colors);
        if wb.is_restricted() {
            return;
        }
    }
    if wb.is_ssh() && crate::view::ssh::git_card(wb, ui, t, colors) {
        return;
    }
    if wb.git.state.available == Some(false) && !wb.is_ssh() {
        ui.label(RichText::new(t.git_missing).color(colors.warning));
        explain(ui, t.git_missing_help);
        return;
    }
    let Some(status) = wb.git.state.status.clone() else {
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            crate::spinner::spinner(ui);
            explain(ui, t.git_reading);
        });
        return;
    };
    let Some(repo) = wb.git.state.repo.clone() else {
        ui.add_space(6.0);
        if wb.git.state.held.is_some() {
            // A repository made here would be another one, inside it.
            ui.label(wb.git_no_repo(t.git_not_repo));
            return;
        }
        ui.label(RichText::new(t.git_not_repo).strong());
        ui.add_space(4.0);
        explain(ui, t.git_not_repo_help);
        if wb.is_ssh() {
            return;
        }
        ui.add_space(10.0);
        if ui
            .add(
                egui::Button::new(RichText::new(t.git_init).color(colors.accent_text))
                    .fill(colors.accent),
            )
            .on_hover_text(t.git_init_help)
            .clicked()
        {
            wb.git_init();
        }
        return;
    };

    // The branch: the card of an online project says it already.
    if !online {
        ui.horizontal(|ui| {
            let label = wb.git.state.branch_label().unwrap_or_default();
            // A long name is cut short: the help keeps its room.
            let room = (ui.available_width() - 22.0 - ui.spacing().item_spacing.x).max(30.0);
            let down = egui::Layout::left_to_right(egui::Align::Center);
            ui.allocate_ui_with_layout(vec2(room, 22.0), down, |ui| {
                ui.add(
                    egui::Label::new(
                        RichText::new(format!("{}  {label}", icons::BRANCH)).color(colors.text),
                    )
                    .truncate(),
                )
                .on_hover_text(format!(
                    "{label}\n{}",
                    match &status.upstream {
                        Some(u) => fill(t.git_upstream, &[u, &status.ahead, &status.behind]),
                        None => t.git_no_upstream.to_owned(),
                    }
                ));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icon_button(
                    ui,
                    icons::QUESTION,
                    t.git_help_title,
                    22.0,
                    wb.git.state.help,
                    colors,
                )
                .clicked()
                {
                    wb.git.state.help = !wb.git.state.help;
                }
            });
        });
    }
    if wb.git.state.help && !online {
        Frame::new()
            .fill(mix(colors.surface, colors.accent, 0.08))
            .corner_radius(8)
            .inner_margin(Margin::same(10))
            .show(ui, |ui| {
                ui.label(RichText::new(t.git_help_title).strong());
                ui.add_space(4.0);
                explain(ui, t.git_help);
            });
    }
    if let Some(op) = status.operation {
        operation_banner(wb, ui, op, &status, t, colors);
    }
    ui.add_space(6.0);

    // The message and the commit.
    let staged: Vec<_> = status.staged().cloned().collect();
    let unstaged: Vec<_> = status.unstaged().cloned().collect();
    let id = Id::unique("vyron-git-message");
    // An online project is published, in a window that asks the rest.
    let hint = if wb.is_online() {
        t.ol_message_hint
    } else {
        t.git_message_hint
    };
    let r = ui.add(
        TextEdit::multiline(&mut wb.git.state.message)
            .hint_text(hint)
            .desired_rows(2)
            .desired_width(f32::INFINITY)
            .id(id),
    );
    let r = r.on_hover_text(if wb.is_online() {
        t.ol_message
    } else {
        t.git_message_help
    });
    if r.has_focus() && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter))
    {
        wb.git_commit();
    }
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        let busy = wb.git.state.action.is_some();
        let label = if online {
            t.command(CommandId::PublishOnline)
        } else if staged.is_empty() && !unstaged.is_empty() {
            t.git_commit_all
        } else {
            t.git_commit
        };
        let icon = if online { icons::SEND } else { icons::CHECK };
        let button =
            egui::Button::new(RichText::new(format!("{icon}  {label}")).color(colors.accent_text))
                .fill(colors.accent)
                // Room left for the button of the assistant, and the space before
                // it: a pixel more and the panel would grow at each frame.
                .min_size(vec2(
                    ui.available_width() - 28.0 - ui.spacing().item_spacing.x - 1.0,
                    28.0,
                ));
        let help = if online {
            t.ol_card_help
        } else if staged.is_empty() {
            t.git_commit_all_help
        } else {
            t.git_commit_help
        };
        if ui.add_enabled(!busy, button).on_hover_text(help).clicked() {
            wb.git_commit();
        }
        if busy || wb.ai.tools.commit.is_some() || wb.ai.tools.commit_reading.is_some() {
            crate::spinner::spinner(ui);
        } else if crate::chrome::icon_button(
            ui,
            icons::SPARKLE,
            t.ax_commit_button,
            28.0,
            false,
            colors,
        )
        .clicked()
        {
            wb.ai_commit_message();
        }
    });
    // What the message was written from, while it is there.
    if !wb.git.state.message.is_empty() {
        let sent = &wb.ai.tools.commit_sent;
        crate::ai_changes::sent_list(ui, "vyron-ai-commit-sent", sent, t, colors);
    } else if wb.ai.tools.commit.is_none() {
        wb.ai.tools.commit_sent.clear();
    }
    // What an online project published cannot be redone from here.
    if online {
        wb.git.state.amend = false;
    } else {
        ui.checkbox(
            &mut wb.git.state.amend,
            RichText::new(t.git_amend).size(12.0),
        )
        .on_hover_text(t.git_amend_help);
    }
    if wb.git.state.amend && wb.git.state.message.is_empty() {
        explain(ui, t.git_amend_keep);
    }
    if let Some(e) = &wb.git.state.error {
        ui.label(RichText::new(e).size(12.0).color(colors.error));
    }
    ui.add_space(8.0);

    if status.files.is_empty() {
        ui.add_space(12.0);
        ui.vertical_centered(|ui| {
            ui.label(RichText::new(icons::PASS).size(28.0).color(colors.success));
            explain(ui, t.git_clean);
        });
        ui.add_space(12.0);
        ScrollArea::vertical()
            .id_salt("vyron-git-stashes")
            .show(ui, |ui| {
                if !status.unborn && !wb.is_ssh() {
                    crate::git_change::section(wb, ui, &status, t, colors);
                }
                stashes(wb, ui, t, colors);
            });
        return;
    }

    let mut actions: Vec<(PathBuf, FileAction)> = Vec::new();
    ScrollArea::vertical()
        .id_salt("vyron-git-files")
        .show(ui, |ui| {
            if !wb.is_ssh() {
                crate::git_change::section(wb, ui, &status, t, colors);
            }
            if !staged.is_empty() {
                ui.horizontal(|ui| {
                    section_title(ui, &format!("{}  {}", t.git_staged, staged.len()), colors);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if small_button(ui, icons::REMOVE, t.git_unstage_all, colors) {
                            actions.push((PathBuf::new(), FileAction::Unstage));
                        }
                        if unstaged.is_empty()
                            && small_button(
                                ui,
                                icons::ARCHIVE,
                                t.command(CommandId::GitStash),
                                colors,
                            )
                        {
                            wb.queue.push(CommandId::GitStash);
                        }
                    });
                })
                .response
                .on_hover_text(t.git_staged_help);
                for f in &staged {
                    if let Some(c) = f.staged
                        && let Some(a) = file_line(ui, &f.path, c, true, t, colors)
                    {
                        actions.push((f.path.clone(), a));
                    }
                }
                ui.add_space(8.0);
            }
            if !unstaged.is_empty() {
                ui.horizontal(|ui| {
                    section_title(
                        ui,
                        &format!("{}  {}", t.git_changes, unstaged.len()),
                        colors,
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if small_button(ui, icons::ADD, t.git_stage_all, colors) {
                            actions.push((PathBuf::new(), FileAction::Stage));
                        }
                        if small_button(ui, icons::ARCHIVE, t.command(CommandId::GitStash), colors)
                        {
                            wb.queue.push(CommandId::GitStash);
                        }
                    });
                })
                .response
                .on_hover_text(t.git_changes_help);
                for f in &unstaged {
                    if let Some(c) = f.unstaged
                        && let Some(a) = file_line(ui, &f.path, c, false, t, colors)
                    {
                        actions.push((f.path.clone(), a));
                    }
                }
            }
            ui.add_space(8.0);
            stashes(wb, ui, t, colors);
        });
    for (rel, action) in actions {
        let all = rel.as_os_str().is_empty();
        match action {
            FileAction::Open => wb.show_diff(repo.root().join(&rel)),
            FileAction::Edit => wb.open_path(repo.root().join(&rel)),
            FileAction::Stage if all => wb.git_stage_all(),
            FileAction::Stage => wb.git_stage(vec![rel]),
            FileAction::Unstage if all => {
                wb.git_unstage(staged.iter().map(|f| f.path.clone()).collect())
            }
            FileAction::Unstage => wb.git_unstage(vec![rel]),
            FileAction::Discard => wb.git.state.confirm_discard = Some(rel),
        }
    }
}

/// The changes put aside, each with what can be done with it.
fn stashes(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    if wb.git.state.stashes.is_empty() {
        return;
    }
    ui.horizontal(|ui| {
        section_title(
            ui,
            &format!("{}  {}", t.git_stashes, wb.git.state.stashes.len()),
            colors,
        );
    })
    .response
    .on_hover_text(t.git_stashes_help);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let busy = wb.git.state.action.is_some();
    let mut chosen: Option<(usize, u8)> = None;
    for (i, s) in wb.git.state.stashes.clone().into_iter().enumerate() {
        let confirming = wb.git.state.confirm_drop.as_ref() == Some(&s.hash);
        // An exact size, drawn by hand, as the lines of the files: the
        // panel never grows with it.
        let (rect, row) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
        row.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &s.message));
        let painter = ui.painter();
        if row.hovered() {
            painter.rect_filled(rect, 6.0, mix(colors.surface, colors.text, 0.06));
        }
        let buttons = if confirming { 150.0 } else { 86.0 };
        let clip = egui::Rect::from_min_max(rect.min, rect.max - vec2(buttons, 0.0));
        let clipped = painter.with_clip_rect(clip);
        clipped.text(
            egui::pos2(rect.left() + 6.0, rect.top() + 12.0),
            Align2::LEFT_CENTER,
            icons::ARCHIVE,
            FontId::proportional(13.0),
            colors.text_muted,
        );
        let mut message = s.message.clone();
        let room = clip.width() - 30.0;
        let font = FontId::proportional(13.0);
        if painter
            .layout_no_wrap(message.clone(), font.clone(), colors.text)
            .size()
            .x
            > room
        {
            while !message.is_empty()
                && painter
                    .layout_no_wrap(format!("{message}…"), font.clone(), colors.text)
                    .size()
                    .x
                    > room
            {
                message.pop();
            }
            message.push('…');
        }
        clipped.text(
            egui::pos2(rect.left() + 26.0, rect.top() + 12.0),
            Align2::LEFT_CENTER,
            message,
            font,
            colors.text,
        );
        let mut detail = ago(t, now - s.time);
        if let Some(b) = &s.branch {
            detail = format!("{b} · {detail}");
        }
        clipped.text(
            egui::pos2(rect.left() + 26.0, rect.top() + 29.0),
            Align2::LEFT_CENTER,
            detail,
            FontId::proportional(11.0),
            colors.text_muted,
        );
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(egui::Rect::from_min_max(
                    egui::pos2(rect.right() - buttons, rect.top()),
                    rect.max,
                ))
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        child.spacing_mut().item_spacing.x = 4.0;
        child.add_enabled_ui(!busy, |ui| {
            if confirming {
                if ui
                    .add(egui::Button::new(
                        RichText::new(t.git_stash_drop_confirm)
                            .size(12.0)
                            .color(colors.error),
                    ))
                    .on_hover_text(t.git_stash_drop_help)
                    .clicked()
                {
                    chosen = Some((i, 2));
                }
            } else if small_button(ui, icons::TRASH, t.git_stash_drop, colors) {
                chosen = Some((i, 2));
            }
            if small_button(ui, icons::CHECK, t.git_stash_pop, colors) {
                chosen = Some((i, 1));
            }
            if small_button(ui, icons::COPY, t.git_stash_apply, colors) {
                chosen = Some((i, 0));
            }
        });
        if row.contains_pointer() {
            let files = wb.git_stash_files(i);
            row.on_hover_ui(|ui| {
                ui.label(RichText::new(s.name()).strong());
                ui.label(RichText::new(t.git_stash_files).color(colors.text_muted));
                for (letter, path) in files.iter().take(30) {
                    ui.label(
                        RichText::new(format!("{letter}  {}", path.display()))
                            .monospace()
                            .size(12.0),
                    );
                }
                if files.len() > 30 {
                    ui.label("…");
                }
            });
        }
    }
    match chosen {
        Some((i, 0)) => wb.git_stash_apply(i, false),
        Some((i, 1)) => wb.git_stash_apply(i, true),
        Some((i, _)) => wb.git_stash_drop(i),
        None => {}
    }
}

/// The question before changes are lost.
pub fn confirm_discard(
    wb: &mut Workbench,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) {
    let Some(rel) = wb.git.state.confirm_discard.clone() else {
        return;
    };
    let mut answer = None;
    modal::ask(ctx, Id::unique("vyron-git-discard"), |ui| {
        ui.set_width(380.0);
        let question = fill(t.git_discard_question, &[&rel.display()]);
        modal::is_title(&ui.label(RichText::new(question).strong()));
        ui.add_space(6.0);
        ui.label(RichText::new(t.git_discard_warning).color(colors.text_muted));
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if ui
                .add(
                    egui::Button::new(RichText::new(t.git_discard_yes).color(Color32::WHITE))
                        .fill(colors.error),
                )
                .clicked()
            {
                answer = Some(true);
            }
            if ui.button(t.cancel).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                answer = Some(false);
            }
        });
    });
    match answer {
        Some(true) => {
            wb.git.state.confirm_discard = None;
            wb.git_discard(rel);
        }
        Some(false) => wb.git.state.confirm_discard = None,
        None => {}
    }
}

/// The window of the differences of a file with its last commit.
pub fn diff_window(wb: &mut Workbench, ctx: &egui::Context, t: &'static Strings, colors: &Palette) {
    let Some(path) = wb.git.state.diff.clone() else {
        wb.git.state.diff_shown = None;
        return;
    };
    let commit = wb.git.state.status.as_ref().and_then(|s| s.commit.clone());
    let key = (path.clone(), commit.clone(), Stamp::of(wb, &path));
    let held = wb.git_held().or_else(|| wb.ssh_diff_waits(&path));
    // Found again only when the text or the commit changed.
    let shown = match wb.git.state.diff_shown.clone() {
        Some(shown) if shown.key == key && shown.held == held => shown,
        _ => {
            let shown = Arc::new(find_differences(wb, key, held));
            wb.git.state.diff_shown = Some(shown.clone());
            shown
        }
    };
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    show_differences(wb, ctx, t, colors, &path, &name, &shown);
}

/// Finds the differences of a file with its last commit.
fn find_differences(
    wb: &mut Workbench,
    key: (PathBuf, Option<String>, Stamp),
    held: Option<String>,
) -> DiffShown {
    let nothing = |key, only_online, held| DiffShown {
        key,
        old_lines: Vec::new(),
        new_lines: Vec::new(),
        lines: Vec::new(),
        changed: false,
        only_online,
        held,
        added: 0,
        removed: 0,
    };
    if held.is_some() {
        return nothing(key, false, held);
    }
    let (path, commit, _) = &key;
    let (path, commit) = (path.clone(), commit.clone());
    // The text now: the open document if there is one, else the file.
    let (now, encoding) = match wb.docs.iter().find(|d| d.path.as_ref() == Some(&path)) {
        Some(d) => (d.buffer.text(), d.encoding),
        None => match std::fs::read(&path) {
            Ok(bytes) => {
                let encoding = vyron_filesystem::text::guess(&bytes);
                let read = vyron_filesystem::text::decode_as(&bytes, encoding);
                (read.text, encoding)
            }
            Err(_) => (String::new(), Encoding::Utf8),
        },
    };
    // The text of the last commit, read once for this file and this commit.
    let fresh = wb
        .git
        .state
        .diff_head
        .as_ref()
        .is_some_and(|(p, c, e, _)| *p == path && *c == commit && *e == encoding);
    if !fresh && !wb.git_answers() {
        return nothing(key, false, wb.ssh_git_why());
    }
    if !fresh {
        let of = format!("{} {commit:?} {encoding:?}", path.display());
        let file = path.clone();
        let read = move |repo: &Repo| match git_text::of_last_commit(repo, &file, encoding) {
            // Taken for a new file, all of it would be shown as added.
            None if repo.lacks_head_text(&file) => None,
            text => Some(text.unwrap_or_default()),
        };
        let file = path.clone();
        let keep = move |wb: &mut Workbench, text: Option<String>| {
            if wb.git_answers() {
                wb.git.state.diff_head = Some((file, commit, encoding, text));
            }
        };
        match wb.git.state.repo.clone() {
            Some(repo) => wb.git_read(("diff", of), repo, read, keep),
            None => keep(wb, Some(String::new())),
        }
        if wb.is_ssh() && wb.git.state.repo.is_some() {
            // It is on its way.
            return nothing(key, false, Some(wb.strings().git_reading.to_owned()));
        }
    }
    let old = wb.git.state.diff_head.as_ref();
    let old = old.map_or(Some(String::new()), |(_, _, _, t)| t.clone());
    let Some(old) = old else {
        return nothing(key, true, None);
    };
    let old_lines = split_lines(&old);
    let new_lines = split_lines(&now);
    let old_lines = if old.is_empty() {
        Vec::new()
    } else {
        old_lines
    };
    let hunks = vyron_git::diff_lines(&old_lines, &new_lines);
    let lines = vyron_git::unified(&hunks, old_lines.len(), new_lines.len(), 3);
    let added: usize = hunks.iter().map(|h| h.new.len()).sum();
    let removed: usize = hunks.iter().map(|h| h.old.len()).sum();
    DiffShown {
        key,
        old_lines,
        new_lines,
        lines,
        changed: !hunks.is_empty(),
        only_online: false,
        held: None,
        added,
        removed,
    }
}

/// Draws the window of the differences of a file.
fn show_differences(
    wb: &mut Workbench,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
    path: &Path,
    name: &str,
    shown: &DiffShown,
) {
    let DiffShown {
        old_lines,
        new_lines,
        lines,
        changed,
        only_online,
        held,
        added,
        removed,
        ..
    } = shown;
    let mut open = true;
    let mut edit = false;
    let screen = ctx.content_rect();
    let size = vec2(
        820.0_f32.min(screen.width() - 40.0),
        560.0_f32.min(screen.height() - 90.0),
    );
    // The rest of the window steps back.
    let window = Id::unique("vyron-diff");
    let escape = modal::escape(ctx, window);
    modal::veil(ctx, window);
    egui::Area::new(window)
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_TOP, vec2(0.0, 56.0))
        .show(ctx, |ui| {
            modal::is_window(ui);
            Frame::new()
                .fill(colors.surface)
                .stroke(Stroke::new(1.0, mix(colors.border, colors.text_muted, 0.2)))
                .corner_radius(14)
                .shadow(ui.visuals().popup_shadow)
                .inner_margin(Margin::same(12))
                .show(ui, |ui| {
                    ui.set_width(size.x);
                    ui.set_height(size.y);
                    ui.horizontal(|ui| {
                        let title = RichText::new(fill(t.diff_title, &[&name]));
                        modal::is_title(&ui.label(title.size(15.0).strong()));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if icon_button(ui, icons::CLOSE, t.close, 24.0, false, colors).clicked()
                            {
                                open = false;
                            }
                        });
                    });
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        // Nothing was compared: there is nothing to count.
                        if held.is_none() && !only_online {
                            ui.label(
                                RichText::new(format!("+{added}"))
                                    .color(colors.success)
                                    .strong(),
                            );
                            ui.label(
                                RichText::new(format!("−{removed}"))
                                    .color(colors.error)
                                    .strong(),
                            );
                            ui.label(
                                RichText::new(t.diff_help)
                                    .size(12.0)
                                    .color(colors.text_muted),
                            );
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button(t.diff_open_file).clicked() {
                                edit = true;
                            }
                        });
                    });
                    ui.separator();
                    if let Some(why) = held {
                        ui.add_space(12.0);
                        ui.label(why);
                        return;
                    }
                    if *only_online {
                        ui.add_space(12.0);
                        crate::view::to_compare(wb, ui, path, t, colors);
                        return;
                    }
                    if !changed {
                        ui.add_space(20.0);
                        ui.vertical_centered(|ui| {
                            ui.label(RichText::new(t.diff_none).color(colors.text_muted));
                        });
                        return;
                    }
                    diff_rows(
                        ui,
                        "vyron-diff-lines",
                        old_lines,
                        new_lines,
                        lines,
                        t,
                        colors,
                    );
                });
        });
    if escape {
        open = false;
    }
    if edit {
        wb.open_path(path.to_path_buf());
        wb.git.state.diff = None;
    } else if !open {
        wb.git.state.diff = None;
    }
}

/// The card of the block clicked in the margin: what was there, and the
/// buttons to put it back or see the whole file.
pub fn hunk_card(
    wb: &mut Workbench,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
    at: egui::Pos2,
) {
    let Some(d) = wb.active_document() else {
        return;
    };
    let Some(index) = d.git.open else {
        return;
    };
    let Some(h) = d.git.hunks.get(index).cloned() else {
        return;
    };
    let old: Vec<String> = match &d.git.base {
        Base::Head(lines) => lines[h.old.clone()].to_vec(),
        _ => Vec::new(),
    };
    let path = d.path.clone();
    let can_revert = matches!(d.git.base, Base::Head(_));
    let (title, color) = match h.kind {
        HunkKind::Added => (fill(t.hunk_added, &[&h.new.len()]), colors.success),
        HunkKind::Modified => (fill(t.hunk_modified, &[&h.new.len()]), colors.info),
        HunkKind::Deleted => (fill(t.hunk_deleted, &[&h.old.len()]), colors.error),
    };
    let mut close = false;
    let mut revert = false;
    let mut stage = false;
    let mut diff = false;
    let r = egui::Area::new(Id::unique("vyron-hunk-card"))
        .order(egui::Order::Foreground)
        .fixed_pos(at)
        .show(ctx, |ui| {
            Frame::new()
                .fill(colors.surface)
                .stroke(Stroke::new(1.0, mix(colors.border, color, 0.4)))
                .corner_radius(10)
                .shadow(ui.visuals().popup_shadow)
                .inner_margin(Margin::same(10))
                .show(ui, |ui| {
                    ui.set_max_width(520.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&title).color(color).strong());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if icon_button(ui, icons::CLOSE, t.close, 20.0, false, colors).clicked()
                            {
                                close = true;
                            }
                        });
                    });
                    if !old.is_empty() {
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(t.hunk_was)
                                .size(11.5)
                                .color(colors.text_muted),
                        );
                        Frame::new()
                            .fill(mix(colors.background, colors.error, 0.12))
                            .corner_radius(6)
                            .inner_margin(Margin::same(6))
                            .show(ui, |ui| {
                                ScrollArea::both().max_height(180.0).show(ui, |ui| {
                                    for l in old.iter().take(200) {
                                        ui.label(
                                            RichText::new(l.replace('\t', "    "))
                                                .monospace()
                                                .size(12.0),
                                        );
                                    }
                                });
                            });
                    }
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        if can_revert
                            && ui
                                .button(format!("{}  {}", icons::DISCARD, t.hunk_revert))
                                .on_hover_text(t.hunk_revert_help)
                                .clicked()
                        {
                            revert = true;
                        }
                        if path.is_some()
                            && ui
                                .button(format!("{}  {}", icons::CHECK, t.hunk_stage))
                                .on_hover_text(t.hunk_stage_help)
                                .clicked()
                        {
                            stage = true;
                        }
                        if path.is_some() && ui.button(t.hunk_diff).clicked() {
                            diff = true;
                        }
                    });
                    ui.label(
                        RichText::new(t.hunk_keys)
                            .size(11.0)
                            .color(colors.text_muted),
                    );
                });
        });
    // A click in a window over the page is not one beside the card.
    if ctx.input(|i| i.key_pressed(egui::Key::Escape))
        || (ctx.input(|i| i.pointer.any_pressed())
            && !modal::is_open(ctx)
            && !r.response.contains_pointer()
            && !close)
            && ctx
                .input(|i| i.pointer.hover_pos())
                .is_some_and(|p| !r.response.rect.contains(p) && p.x > at.x + 12.0)
    {
        close = true;
    }
    if stage {
        wb.stage_hunk(index);
        close = true;
    }
    let Some(d) = wb.active_document_mut() else {
        return;
    };
    if revert {
        revert_hunk(d, index);
    } else if close {
        d.git.open = None;
    }
    if diff && let Some(p) = path {
        if let Some(d) = wb.active_document_mut() {
            d.git.open = None;
        }
        wb.show_diff(p);
    }
}

/// Opens the Git view.
pub fn show_view(wb: &mut Workbench) {
    wb.layout.left = LeftView::Git;
}

/// The buttons in the title of the Git view, once a repository is read:
/// read again, send, bring, fetch, switch branch, history.
pub fn header_actions(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    if wb.git.state.repo.is_none() || wb.git.state.status.is_none() {
        return;
    }
    if small_button(ui, icons::REFRESH, t.git_refresh, colors) {
        wb.queue.push(CommandId::GitRefresh);
    }
    // Of all these, an online project has only its window to publish, that
    // brings in too, and its history once it is here.
    if wb.is_online() {
        if small_button(ui, ARROW_DOWN, t.ol_take_card, colors) {
            wb.queue.push(CommandId::GitPull);
        }
        let history = CommandId::ShowGitHistory;
        if wb.has_history() && small_button(ui, icons::HISTORY, t.command(history), colors) {
            wb.queue.push(history);
        }
        return;
    }
    for (icon, command) in [
        (ARROW_UP, CommandId::GitPush),
        (ARROW_DOWN, CommandId::GitPull),
        (icons::SYNC, CommandId::GitFetch),
        (icons::BRANCH, CommandId::GitSwitchBranch),
        (icons::HISTORY, CommandId::ShowGitHistory),
    ] {
        if small_button(ui, icon, t.command(command), colors) {
            wb.queue.push(command);
        }
    }
}

/// What git stopped in the middle of, and the ways out.
fn operation_banner(
    wb: &mut Workbench,
    ui: &mut Ui,
    op: Operation,
    status: &vyron_git::Status,
    t: &'static Strings,
    colors: &Palette,
) {
    let conflicts = status
        .files
        .iter()
        .filter(|f| f.change() == Some(Change::Conflict))
        .count();
    let title = match op {
        Operation::Merge => t.op_merge.to_owned(),
        Operation::Rebase { done, total } => fill(t.op_rebase, &[&done, &total]),
        Operation::CherryPick => t.op_cherry.to_owned(),
        Operation::Revert => t.op_revert.to_owned(),
    };
    ui.add_space(6.0);
    Frame::new()
        .fill(mix(colors.surface, colors.warning, 0.14))
        .stroke(Stroke::new(1.0, mix(colors.surface, colors.warning, 0.5)))
        .corner_radius(8)
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(format!("{}  {title}", icons::WARNING))
                    .strong()
                    .color(colors.warning),
            );
            ui.label(
                RichText::new(if conflicts == 1 {
                    t.op_conflict_one.to_owned()
                } else if conflicts > 0 {
                    fill(t.op_conflicts, &[&conflicts])
                } else {
                    t.op_ready.to_owned()
                })
                .size(12.0)
                .color(colors.text_muted),
            );
            ui.add_space(4.0);
            let busy = wb.git.state.action.is_some();
            ui.horizontal_wrapped(|ui| {
                let go = egui::Button::new(
                    RichText::new(format!("{}  {}", icons::CHECK, t.op_continue))
                        .color(colors.accent_text),
                )
                .fill(colors.accent);
                if ui
                    .add_enabled(!busy, go)
                    .on_hover_text(t.op_continue_help)
                    .clicked()
                {
                    wb.git_operation(OpStep::Continue);
                }
                if op.can_skip()
                    && ui
                        .add_enabled(!busy, egui::Button::new(t.op_skip))
                        .on_hover_text(t.op_skip_help)
                        .clicked()
                {
                    wb.git_operation(OpStep::Skip);
                }
                let abort = if wb.git.state.confirm_abort {
                    RichText::new(t.op_abort_confirm).color(colors.error)
                } else {
                    RichText::new(t.op_abort)
                };
                if ui
                    .add_enabled(!busy, egui::Button::new(abort))
                    .on_hover_text(t.op_abort_help)
                    .clicked()
                {
                    wb.git_operation(OpStep::Abort);
                }
                if busy {
                    crate::spinner::spinner(ui);
                }
            });
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::Document;

    #[test]
    fn the_differences_are_found_again_only_when_the_text_changes() {
        let dir = std::env::temp_dir().join(format!("vyron-diff-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("notes.txt");
        std::fs::write(&path, "a\nb\n").unwrap();
        let mut wb = Workbench::new(crate::Options::default());
        wb.git.state.diff = Some(path.clone());
        let t = vyron_core::Locale::En.strings();
        let themes = vyron_settings::ThemeSet::built_in();
        let colors = Palette::of(&themes.all()[0]);
        let ctx = egui::Context::default();
        let frame = |wb: &mut Workbench| {
            ctx.run_ui(Default::default(), |ui| {
                diff_window(wb, ui.ctx(), t, &colors)
            })
            .textures_delta
            .clear();
            wb.git.state.diff_shown.clone().unwrap()
        };
        let first = frame(&mut wb);
        assert_eq!(
            (first.added, first.removed),
            (3, 0),
            "a, b and the empty last line"
        );
        // Nothing changed: the same differences, not found again.
        for _ in 0..3 {
            assert!(Arc::ptr_eq(&first, &frame(&mut wb)));
        }
        // The file opened: its document is read instead, once.
        wb.new_document();
        let d = wb.active_document_mut().unwrap();
        d.path = Some(path.clone());
        d.buffer.set_text("a\nb\n");
        let opened = frame(&mut wb);
        assert!(!Arc::ptr_eq(&first, &opened));
        assert!(Arc::ptr_eq(&opened, &frame(&mut wb)));
        // The text changed: found again.
        wb.active_document_mut().unwrap().buffer.insert("c\n");
        let after = frame(&mut wb);
        assert!(!Arc::ptr_eq(&opened, &after));
        assert_eq!(after.added, first.added + 1);
        assert!(Arc::ptr_eq(&after, &frame(&mut wb)));
        // The window closed: forgotten.
        wb.git.state.diff = None;
        ctx.run_ui(Default::default(), |ui| {
            diff_window(&mut wb, ui.ctx(), t, &colors)
        })
        .textures_delta
        .clear();
        assert!(wb.git.state.diff_shown.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn doc(head: &str, now: &str) -> Document {
        let mut d = Document::untitled(vyron_filesystem::DocumentIds::default().give(), "a".into());
        d.buffer.set_text(now);
        d.git.base = Base::Head(Arc::new(split_lines(head)));
        update_hunks(&mut d);
        d
    }

    #[test]
    fn finds_and_reverts_each_kind_of_block() {
        let head = "a\nb\nc\nd\n";
        for now in [
            "a\nB\nc\nd\n",
            "a\nb\nnew\nc\nd\n",
            "a\nc\nd\n",
            "a\nb\nc\nd\nend",
            "a\nb\nc\n",
            "a\nb\nc",
            "x\na\nb\nc\nd\n",
        ] {
            let mut d = doc(head, now);
            assert_eq!(d.git.hunks.len(), 1, "{now:?}");
            revert_hunk(&mut d, 0);
            assert_eq!(d.buffer.text(), head, "{now:?}");
            d.buffer.undo();
            assert_eq!(d.buffer.text(), now, "undone in one step");
        }
    }

    #[test]
    fn the_author_of_the_line_follows_the_changes() {
        let t = vyron_core::Locale::En.strings();
        assert_eq!(ago(t, 30), "just now");
        assert_eq!(ago(t, 3 * 3600), "3 h ago");
        assert_eq!(ago(t, 30 * 3600), "yesterday");
        assert_eq!(ago(t, 9 * 86_400), "9 days ago");
        assert_eq!(ago(t, 400 * 86_400), "a year ago");
        let mut d = doc("a\nb\nc\n", "a\nB\nnew\nc\n");
        let commit = vyron_git::Commit {
            hash: "0123456789abcdef".into(),
            author: "Ada".into(),
            email: "ada@example.com".into(),
            time: 0,
            zone: "+0000".into(),
            summary: "First lines".into(),
        };
        d.git.blame = Some(Arc::new(vyron_git::Blame {
            commits: vec![commit],
            lines: vec![0, 0, 0],
        }));
        let said = |d: &mut Document, line: usize| {
            let at = d.buffer.position_at(line, 0);
            d.buffer.set_caret(at, false);
            update_blame(d, true, t);
            d.view.blame.clone().map(|(l, said, _)| (l, said))
        };
        let (l, text) = said(&mut d, 3).unwrap();
        assert_eq!(l, 3);
        assert!(
            text.starts_with("Ada, ") && text.ends_with(" · First lines"),
            "{text}"
        );
        assert_eq!(said(&mut d, 1).unwrap().1, "You, not committed yet");
        assert_eq!(said(&mut d, 2).unwrap().1, "You, not committed yet");
        assert!(d.view.blame.as_ref().unwrap().2.contains("not committed"));
        let (_, _, details) = {
            said(&mut d, 0);
            d.view.blame.clone().unwrap()
        };
        assert!(details.starts_with("01234567  Ada <ada@example.com>\n1970-01-01 00:00 +0000"));
        update_blame(&mut d, false, t);
        assert_eq!(d.view.blame, None, "off in the settings");
    }

    #[test]
    fn a_new_file_is_all_added() {
        let mut d = Document::untitled(vyron_filesystem::DocumentIds::default().give(), "a".into());
        d.buffer.set_text("x\ny");
        d.git.base = Base::New;
        update_hunks(&mut d);
        assert_eq!(d.git.hunks[0].kind, HunkKind::Added);
        assert_eq!(d.git.hunks[0].new, 0..2);
    }
}
