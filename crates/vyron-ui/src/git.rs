//! Git in the window: the state of the repository (read on a thread of its
//! own, again and again), the changed lines in the margin of the editor,
//! the Git view of the sidebar, and the window of the differences.

use crate::chrome::{icon_button, section_title};
use crate::document::Document;
use crate::icons;
use crate::look::{Palette, mix};
use crate::workbench::{LeftView, Workbench};
use egui::{
    Align2, Color32, FontId, Frame, Id, Margin, RichText, ScrollArea, Sense, Stroke, TextEdit, Ui,
    vec2,
};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use vyron_core::{CommandId, Strings};

/// Pull and push, in the header of the view.
const ARROW_DOWN: &str = "\u{EA9A}";
const ARROW_UP: &str = "\u{EAA1}";
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_filesystem::project::Job;
use vyron_git::sequence::Operation;
use vyron_git::{Change, DiffLine, GitError, Hunk, HunkKind, Repo, Stash, Status};

/// How often the state is read again while the window has the focus.
const REFRESH_EVERY: f64 = 4.0;

/// What the text of a file was at the last commit.
#[derive(Debug, Clone, Default)]
pub enum Base {
    /// Not known: no repository, or an ignored file.
    #[default]
    Unknown,
    /// The file is new: every line is added.
    New,
    /// Its lines at the last commit.
    Head(Arc<Vec<String>>),
}

/// The changes of a document against the last commit.
#[derive(Debug, Clone, Default)]
pub struct DocGit {
    /// The text at the last commit.
    pub base: Base,
    /// The commit `base` was read at.
    pub commit: Option<String>,
    /// The blocks of lines that changed.
    pub hunks: Arc<Vec<Hunk>>,
    /// Who wrote each line of the last commit.
    pub blame: Option<Arc<vyron_git::Blame>>,
    /// The version of the text the blocks were found for.
    version: Option<u64>,
    /// The block whose card is open, from a click in the margin.
    pub open: Option<usize>,
    /// Where its card shows, on the screen.
    pub card_at: egui::Pos2,
}

/// What a reading of the repository brings back.
struct Refreshed {
    repo: Option<Repo>,
    status: Result<Status, GitError>,
    /// The text at the last commit of the files asked for.
    heads: Vec<(PathBuf, Option<String>, Option<vyron_git::Blame>)>,
    /// The changes put aside.
    stashes: Vec<Stash>,
}

/// What to do with what git stopped in the middle of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpStep {
    /// Go on, the conflicts solved.
    Continue,
    /// Leave out the commit it stopped at.
    Skip,
    /// Give it all up.
    Abort,
}

/// The Git side of the workbench.
#[derive(Default)]
pub struct GitState {
    /// Whether git can be run here (`None` until known).
    pub available: Option<bool>,
    /// The repository of the folder, if it is one.
    pub repo: Option<Repo>,
    /// Its last known state.
    /// Shared: the panel takes it at each frame without copying it.
    pub status: Option<Arc<Status>>,
    /// The last error of git, to show.
    pub error: Option<String>,
    job: Option<Job<Refreshed>>,
    action: Option<Job<Result<String, GitError>>>,
    /// The folder the state is for.
    folder: Option<PathBuf>,
    last: f64,
    /// Read again at the next frame.
    pub stale: bool,
    /// The message of the next commit.
    pub message: String,
    /// The next commit replaces the last one.
    pub amend: bool,
    /// What each changed file (and each folder holding one) shows.
    pub marks: HashMap<PathBuf, Change>,
    /// The folders holding a change.
    pub dirs: HashSet<PathBuf>,
    /// The file whose differences are shown, if any.
    pub diff: Option<PathBuf>,
    /// A file whose changes would be lost: the question is asked.
    pub confirm_discard: Option<PathBuf>,
    /// Whether the short help of the view is unfolded.
    pub help: bool,
    /// A file to read again once the running action is done.
    pub reload: Option<PathBuf>,
    /// The branches, read when the palette lists them.
    pub branches: Vec<vyron_git::Branch>,
    /// The changes put aside, the last one first.
    pub stashes: Vec<Stash>,
    /// The files of each stash, by its commit, read when first shown.
    stash_files: HashMap<String, Vec<(char, PathBuf)>>,
    /// The stash whose deletion awaits a second click, by its commit.
    pub confirm_drop: Option<String>,
    /// Giving up the merge or rebase in progress awaits a second click.
    pub confirm_abort: bool,
    /// The text at the last commit of the file whose differences are shown.
    diff_head: Option<(PathBuf, Option<String>, String)>,
    /// The differences shown in the window, found again only when the
    /// text or the commit changes.
    diff_shown: Option<Arc<DiffShown>>,
}

/// What the text of a file is now: a version of its open document, or the
/// file on the disk as it was when last read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Stamp {
    /// The open document: its id and the version of its text.
    Document(u64, u64),
    /// The file: when it was written, and its size.
    Disk(Option<std::time::SystemTime>, u64),
}

impl Stamp {
    /// The stamp of the text of `path` now, without reading it.
    pub(crate) fn of(wb: &Workbench, path: &Path) -> Stamp {
        match wb.docs.iter().find(|d| d.path.as_deref() == Some(path)) {
            Some(d) => Stamp::Document(d.id, d.buffer.version()),
            None => {
                let meta = std::fs::metadata(path).ok();
                Stamp::Disk(
                    meta.as_ref().and_then(|m| m.modified().ok()),
                    meta.map_or(0, |m| m.len()),
                )
            }
        }
    }
}

/// The differences of a file with its last commit, as the window shows them.
pub(crate) struct DiffShown {
    key: (PathBuf, Option<String>, Stamp),
    old_lines: Vec<String>,
    new_lines: Vec<String>,
    lines: Vec<DiffLine>,
    changed: bool,
    added: usize,
    removed: usize,
}

impl GitState {
    /// An action of Git runs (a commit, a pull, a switch of branch…).
    pub fn action_running(&self) -> bool {
        self.action.is_some()
    }

    /// Git is being read, or an action runs.
    pub fn is_busy(&self) -> bool {
        self.job.is_some() || self.action.is_some()
    }

    /// The repository and its state, if known: nothing for a folder that
    /// is in no repository (its status is empty, not that of a `HEAD`).
    pub fn branch_label(&self) -> Option<String> {
        self.repo.as_ref()?;
        let s = self.status.as_ref()?;
        let mut label = s
            .branch
            .clone()
            .or_else(|| s.commit.clone())
            .unwrap_or_else(|| "HEAD".into());
        if s.ahead > 0 {
            label.push_str(&format!(" ↑{}", s.ahead));
        }
        if s.behind > 0 {
            label.push_str(&format!(" ↓{}", s.behind));
        }
        Some(label)
    }

    /// The mark of a path of the explorer: a file's own change, or a dot
    /// for a folder that holds one.
    pub fn mark(&self, path: &Path) -> Option<(Change, bool)> {
        if let Some(c) = self.marks.get(path) {
            return Some((*c, false));
        }
        // A new folder: everything in it is new.
        if let Some(c) = path
            .ancestors()
            .skip(1)
            .find_map(|a| self.marks.get(a).filter(|c| **c == Change::Untracked))
        {
            return Some((*c, false));
        }
        self.dirs.contains(path).then_some((Change::Modified, true))
    }
}

/// The color of a change.
pub fn change_color(change: Change, colors: &Palette) -> Color32 {
    match change {
        Change::Modified | Change::TypeChanged => colors.warning,
        Change::Added | Change::Untracked | Change::Copied => colors.success,
        Change::Deleted | Change::Conflict => colors.error,
        Change::Renamed => colors.info,
    }
}

/// What a change means, in words.
pub fn change_name(change: Change, t: &Strings) -> &'static str {
    match change {
        Change::Modified => t.change_modified,
        Change::Added => t.change_added,
        Change::Deleted => t.change_deleted,
        Change::Renamed => t.change_renamed,
        Change::Copied => t.change_copied,
        Change::TypeChanged => t.change_type,
        Change::Untracked => t.change_untracked,
        Change::Conflict => t.change_conflict,
    }
}

/// The lines of a text, as the editor counts them.
pub(crate) fn split_lines(text: &str) -> Vec<String> {
    text.split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l).to_owned())
        .collect()
}

/// The lines of a text, without their ends, borrowed.
fn line_slices(text: &str) -> Vec<&str> {
    text.split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect()
}

/// Finds the changed blocks of a document again, if its text changed.
pub fn update_hunks(doc: &mut Document) {
    let version = doc.buffer.version();
    if doc.git.version == Some(version) {
        return;
    }
    doc.git.version = Some(version);
    // No copy of the text unless there is something to compare it with:
    // on a big file, a copy of every line weighs more than the file.
    let hunks = match &doc.git.base {
        Base::Unknown => Vec::new(),
        Base::New => {
            let rope = doc.buffer.rope();
            if rope.len_chars() == 0 {
                Vec::new()
            } else {
                vec![Hunk {
                    kind: HunkKind::Added,
                    old: 0..0,
                    new: 0..rope.len_lines(),
                }]
            }
        }
        Base::Head(old) => {
            let text = doc.buffer.text();
            let now = line_slices(&text);
            let old: Vec<&str> = old.iter().map(String::as_str).collect();
            vyron_git::diff_lines(&old, &now)
        }
    };
    doc.git.hunks = Arc::new(hunks);
    if doc.git.open.is_some_and(|i| i >= doc.git.hunks.len()) {
        doc.git.open = None;
    }
}

/// Writes who last changed the line of the caret, for the editor to show.
pub fn update_blame(doc: &mut Document, enabled: bool, t: &Strings) {
    doc.view.blame = None;
    if !enabled || !doc.buffer.selection().is_empty() {
        return;
    }
    let (line, _) = doc.buffer.caret_position();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let commit = match (&doc.git.base, &doc.git.blame) {
        (Base::New, _) => None,
        (Base::Head(_), Some(blame)) => match blame.commit_of(&doc.git.hunks, line) {
            Some(c) => Some(c.clone()),
            None if vyron_git::blame::old_line(&doc.git.hunks, line).is_none() => None,
            // A line past the end of what blame read: say nothing.
            None => return,
        },
        _ => return,
    };
    let said = match &commit {
        None => t.blame_uncommitted.to_owned(),
        Some(c) => {
            let mut summary: String = c.summary.chars().take(60).collect();
            if c.summary.chars().count() > 60 {
                summary.push('…');
            }
            format!("{}, {} · {summary}", c.author, ago(t, now - c.time))
        }
    };
    let details = match &commit {
        None => t.blame_uncommitted.to_owned(),
        Some(c) => format!(
            "{}  {} <{}>\n{}\n\n{}",
            c.short(),
            c.author,
            c.email,
            c.local_time(),
            c.summary
        ),
    };
    doc.view.blame = Some((line, said, details));
}

/// How long ago, in words.
pub fn ago(t: &Strings, secs: i64) -> String {
    let [now, min, hours, yesterday, days, month, months, year, years] = t.ago;
    let minutes = secs / 60;
    let d = secs / 86_400;
    match () {
        _ if secs < 60 => now.to_owned(),
        _ if minutes < 60 => fill(min, &[&minutes]),
        _ if minutes < 24 * 60 => fill(hours, &[&(minutes / 60)]),
        _ if d < 2 => yesterday.to_owned(),
        _ if d < 30 => fill(days, &[&d]),
        _ if d < 60 => month.to_owned(),
        _ if d < 365 => fill(months, &[&(d / 30)]),
        _ if d < 730 => year.to_owned(),
        _ => fill(years, &[&(d / 365)]),
    }
}

/// Puts back the lines of the last commit in place of a block, as one step
/// of the history.
pub fn revert_hunk(doc: &mut Document, index: usize) {
    let Base::Head(old) = &doc.git.base else {
        return;
    };
    let Some(h) = doc.git.hunks.get(index).cloned() else {
        return;
    };
    let rope = doc.buffer.rope();
    let lines = rope.len_lines();
    let old_text = old[h.old.clone()].join("\n");
    let line_start = |l: usize| {
        if l >= lines {
            rope.len_chars()
        } else {
            rope.line_to_char(l)
        }
    };
    let (range, with) = if h.new.end < lines {
        let start = line_start(h.new.start);
        let end = line_start(h.new.end);
        let with = if h.old.is_empty() {
            String::new()
        } else {
            format!("{old_text}\n")
        };
        (start..end, with)
    } else if h.new.is_empty() {
        // Lines deleted at the very end.
        let end = rope.len_chars();
        (end..end, format!("\n{old_text}"))
    } else {
        // The block reaches the last line.
        let mut start = line_start(h.new.start);
        let with = if h.old.is_empty() {
            start = start.saturating_sub(1);
            String::new()
        } else {
            old_text
        };
        (start..rope.len_chars(), with)
    };
    doc.buffer.replace_ranges(&[range], &with);
    doc.view.scroll_to_caret = true;
    doc.git.open = None;
}

impl Workbench {
    /// Reads the repository again soon.
    pub(crate) fn git_refresh(&mut self) {
        self.git.stale = true;
    }

    /// Starts reading the state of the repository, if it is time.
    pub(crate) fn git_tick(&mut self, focused: bool) {
        let folder = self.tree.as_ref().map(|t| t.root().to_path_buf());
        if folder != self.git.folder {
            // Another folder: start again.
            self.git.folder = folder.clone();
            self.git.repo = None;
            self.git.status = None;
            self.git.marks.clear();
            self.git.dirs.clear();
            self.git.job = None;
            self.git.stale = true;
        }
        let Some(folder) = folder else {
            return;
        };
        let due = focused && self.now - self.git.last > REFRESH_EVERY;
        if self.git.job.is_some() || self.git.action.is_some() || !(self.git.stale || due) {
            return;
        }
        self.git.stale = false;
        self.git.last = self.now;
        let known = self.git.available;
        let wanted: Vec<(PathBuf, Option<String>)> = self
            .docs
            .iter()
            .filter_map(|d| Some((d.path.clone()?, d.git.commit.clone())))
            .collect();
        let wake = self.waker();
        self.git.job = Some(Job::start(
            move |_| {
                if known == Some(false) && !vyron_git::available() {
                    return Refreshed {
                        repo: None,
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
                        status,
                        heads: Vec::new(),
                        stashes: Vec::new(),
                    };
                };
                let status = repo.status();
                let commit = status.as_ref().ok().and_then(|s| s.commit.clone());
                let heads = wanted
                    .into_iter()
                    .filter(|(p, c)| p.starts_with(repo.root()) && (c.is_none() || *c != commit))
                    .map(|(p, _)| {
                        let text = repo.head_text(&p);
                        let blame = text.as_ref().and_then(|_| repo.blame(&p));
                        (p, text, blame)
                    })
                    .collect();
                let stashes = repo.stashes().unwrap_or_default();
                Refreshed {
                    repo: Some(repo),
                    status,
                    heads,
                    stashes,
                }
            },
            wake,
        ));
    }

    /// Takes what git answered.
    pub(crate) fn git_poll(&mut self) {
        if let Some(job) = &self.git.action
            && let Some(result) = job.answer()
        {
            self.git.action = None;
            match result {
                Ok(summary) if !summary.is_empty() => {
                    let t = self.strings();
                    self.say(Level::Info, fill(t.git_done, &[&summary]));
                }
                Ok(_) => {}
                Err(e) => {
                    let t = self.strings();
                    self.git.error = Some(e.to_string());
                    self.say(Level::Error, fill(t.git_failed, &[&e]));
                }
            }
            self.git.stale = true;
            // A pull, a stash, a switch of branch changed files.
            self.check_disk_soon();
            if let Some(path) = self.git.reload.take() {
                self.reload_from_disk(&path);
            }
        }
        let Some(job) = &self.git.job else {
            return;
        };
        let Some(r) = job.answer() else {
            return;
        };
        self.git.job = None;
        self.git.stashes = r.stashes;
        match r.status {
            Err(GitError::Missing(_)) => {
                self.git.available = Some(false);
                self.git.repo = None;
                self.git.status = None;
            }
            Err(e) => {
                self.git.available = Some(true);
                self.git.error = Some(e.to_string());
            }
            Ok(status) => {
                self.git.available = Some(true);
                self.git.repo = r.repo;
                let commit = status.commit.clone();
                // What the explorer shows.
                self.git.marks.clear();
                self.git.dirs.clear();
                if let Some(repo) = &self.git.repo {
                    for f in &status.files {
                        let rel = f.path.to_string_lossy();
                        let rel = rel.strip_suffix('/').unwrap_or(&rel);
                        let path = repo.root().join(rel);
                        if let Some(c) = f.change() {
                            self.git.marks.insert(path.clone(), c);
                        }
                        for dir in path.ancestors().skip(1) {
                            if !dir.starts_with(repo.root()) || !self.git.dirs.insert(dir.into()) {
                                break;
                            }
                        }
                    }
                }
                // The texts of the last commit of the open files.
                for (path, text, blame) in r.heads {
                    let untracked = self.git.mark(&path).is_some_and(|(c, dir)| {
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
                if self.git.repo.is_none() {
                    for d in &mut self.docs {
                        if !matches!(d.git.base, Base::Unknown) {
                            d.git = Default::default();
                        }
                    }
                }
                self.git.status = Some(Arc::new(status));
            }
        }
    }

    /// Runs a git action on a thread, for another view: the state is read
    /// again after it, and what it says is shown.
    pub(crate) fn git_run(
        &mut self,
        work: impl FnOnce(&Repo) -> Result<String, GitError> + Send + 'static,
    ) {
        self.git_action(work);
    }

    /// Runs a git action on a thread; the state is read again after it.
    fn git_action(
        &mut self,
        work: impl FnOnce(&Repo) -> Result<String, GitError> + Send + 'static,
    ) {
        let Some(repo) = self.git.repo.clone() else {
            return;
        };
        if self.git.action.is_some() {
            return;
        }
        self.git.error = None;
        let wake = self.waker();
        self.git.action = Some(Job::start(move |_| work(&repo), wake));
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
        let done = t.hunk_staged;
        self.git_action(move |r| {
            r.stage_lines(&path, &text, h.new.clone()).map(|staged| {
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
        self.git_action(move |r| r.stage(&paths).map(|_| String::new()));
    }

    /// Takes files out of the next commit.
    pub(crate) fn git_unstage(&mut self, paths: Vec<PathBuf>) {
        let unborn = self.git.status.as_ref().is_some_and(|s| s.unborn);
        self.git_action(move |r| r.unstage(&paths, unborn).map(|_| String::new()));
    }

    /// Stages every change.
    pub(crate) fn git_stage_all(&mut self) {
        self.git_action(|r| r.stage_all().map(|_| String::new()));
    }

    /// Gives a file back its content of the last commit (or removes a new file).
    pub(crate) fn git_discard(&mut self, rel: PathBuf) {
        let Some(repo) = self.git.repo.clone() else {
            return;
        };
        let new = self
            .git
            .marks
            .get(&repo.root().join(&rel))
            .is_some_and(|c| *c == Change::Untracked);
        let abs = repo.root().join(&rel);
        self.git_action(move |r| {
            if new {
                std::fs::remove_file(&abs)
                    .map_err(|e| GitError::Failed(e.to_string()))
                    .map(|_| String::new())
            } else {
                r.discard(&[rel]).map(|_| String::new())
            }
        });
    }

    /// Commits what is staged; with nothing staged, every change.
    pub(crate) fn git_commit(&mut self) {
        let t = self.strings();
        let message = self.git.message.trim().to_owned();
        if message.is_empty() && !self.git.amend {
            self.say(Level::Warn, t.git_message_empty.to_owned());
            return;
        }
        let Some(status) = &self.git.status else {
            return;
        };
        let nothing_staged = status.staged().count() == 0;
        if nothing_staged && status.files.is_empty() && !self.git.amend {
            self.say(Level::Info, t.git_clean.to_owned());
            return;
        }
        let amend = self.git.amend;
        self.git_action(move |r| {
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
        self.git.message.clear();
        self.git.amend = false;
    }

    /// Lists the branches in the palette, to check one out.
    pub(crate) fn git_branches(&mut self) {
        use crate::palette::Mode;
        if self
            .palette
            .as_ref()
            .is_some_and(|p| p.mode == Mode::Branches)
        {
            self.palette = None;
            return;
        }
        let Some(repo) = self.git_repo_or_say() else {
            return;
        };
        match repo.branches() {
            Ok(list) => self.git.branches = list,
            Err(e) => {
                let t = self.strings();
                self.say(Level::Error, fill(t.git_failed, &[&e]));
                return;
            }
        }
        self.open_palette(Mode::Branches);
    }

    /// Asks the name of a new branch, in the palette.
    pub(crate) fn git_new_branch(&mut self) {
        if self.git_repo_or_say().is_some() {
            self.open_palette(crate::palette::Mode::NewBranch);
        }
    }

    fn git_repo_or_say(&mut self) -> Option<Repo> {
        let repo = self.git.repo.clone();
        if repo.is_none() {
            let t = self.strings();
            self.say(Level::Info, t.git_not_repo.to_owned());
        }
        repo
    }

    /// Checks out a branch of the list.
    pub(crate) fn git_switch(&mut self, index: usize) {
        let Some(branch) = self.git.branches.get(index).cloned() else {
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
        self.git_action(move |r| r.switch(&branch).map(|_| fill(t.branch_switched, &[&name])));
    }

    /// Makes a branch and checks it out.
    pub(crate) fn git_create_branch(&mut self, name: String) {
        let t = self.strings();
        if !vyron_git::valid_branch_name(&name) {
            self.say(Level::Warn, t.branch_bad_name.to_owned());
            return;
        }
        self.git_action(move |r| {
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
        self.git_action(move |r| {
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
        let unsaved: Vec<String> = self
            .docs
            .iter()
            .filter(|d| d.is_dirty() && d.path.as_ref().is_some_and(|p| p.starts_with(repo.root())))
            .map(|d| d.title())
            .collect();
        if !unsaved.is_empty() {
            self.say(
                Level::Warn,
                fill(t.git_stash_unsaved, &[&unsaved.join(", ")]),
            );
            return;
        }
        self.git_action(move |r| {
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
        let Some(op) = self.git.status.as_ref().and_then(|s| s.operation) else {
            return;
        };
        let t = self.strings();
        if step == OpStep::Abort && !self.git.confirm_abort {
            self.git.confirm_abort = true;
            return;
        }
        self.git.confirm_abort = false;
        let unsaved: Vec<String> = self
            .docs
            .iter()
            .filter(|d| d.is_dirty() && d.path.as_ref().is_some_and(|p| p.starts_with(repo.root())))
            .map(|d| d.title())
            .collect();
        if step == OpStep::Continue && !unsaved.is_empty() {
            self.say(Level::Warn, fill(t.op_unsaved, &[&unsaved.join(", ")]));
            return;
        }
        self.git_action(move |r| {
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
            .palette
            .as_ref()
            .is_some_and(|p| p.mode == Mode::Stashes)
        {
            self.palette = None;
            return;
        }
        let Some(repo) = self.git_repo_or_say() else {
            return;
        };
        match repo.stashes() {
            Ok(list) => self.git.stashes = list,
            Err(e) => {
                let t = self.strings();
                self.say(Level::Error, fill(t.git_failed, &[&e]));
                return;
            }
        }
        if self.git.stashes.is_empty() {
            let t = self.strings();
            self.say(Level::Info, t.git_stashes_none.to_owned());
            return;
        }
        self.open_palette(Mode::Stashes);
    }

    /// Applies a stash again, and takes it off the list when `drop`.
    pub(crate) fn git_stash_apply(&mut self, index: usize, drop: bool) {
        let Some(stash) = self.git.stashes.get(index).cloned() else {
            return;
        };
        let t = self.strings();
        // Git would put back the new files, then stop at a file changed
        // here too, half done: asked before.
        let files = self.git_stash_files(index);
        let busy: Vec<String> = self
            .git
            .status
            .iter()
            .flat_map(|s| &s.files)
            .filter(|f| files.iter().any(|(_, p)| *p == f.path))
            .map(|f| f.path.to_string_lossy().replace('\\', "/"))
            .collect();
        if !busy.is_empty() {
            self.say(Level::Warn, fill(t.git_stash_busy, &[&busy.join(", ")]));
            return;
        }
        let done = if drop {
            t.git_stash_popped
        } else {
            t.git_stash_applied
        };
        self.git_action(move |r| {
            r.stash_apply(&stash, drop)
                .map(|_| fill(done, &[&stash.message]))
        });
    }

    /// Deletes a stash, once the second click confirms it.
    pub(crate) fn git_stash_drop(&mut self, index: usize) {
        let Some(stash) = self.git.stashes.get(index).cloned() else {
            return;
        };
        if self.git.confirm_drop.as_ref() != Some(&stash.hash) {
            self.git.confirm_drop = Some(stash.hash);
            return;
        }
        self.git.confirm_drop = None;
        let t = self.strings();
        self.git_action(move |r| {
            r.stash_drop(&stash)
                .map(|_| fill(t.git_stash_dropped, &[&stash.message]))
        });
    }

    /// The files a stash changes, read once.
    fn git_stash_files(&mut self, index: usize) -> Vec<(char, PathBuf)> {
        let (Some(stash), Some(repo)) = (self.git.stashes.get(index), &self.git.repo) else {
            return Vec::new();
        };
        self.git
            .stash_files
            .entry(stash.hash.clone())
            .or_insert_with(|| repo.stash_files(stash))
            .clone()
    }

    /// Makes the folder a repository.
    pub(crate) fn git_init(&mut self) {
        let Some(folder) = self.git.folder.clone() else {
            return;
        };
        match vyron_git::init(&folder) {
            Ok(()) => {
                let t = self.strings();
                self.say(Level::Info, t.git_initialized.to_owned());
            }
            Err(e) => self.say(Level::Error, e.to_string()),
        }
        self.git.stale = true;
    }

    /// Shows the differences of a file with its last commit.
    pub(crate) fn show_diff(&mut self, path: PathBuf) {
        self.git.diff = Some(path);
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

// ── The Git view of the sidebar ────────────────────────────────────────

/// A small round button with an icon or a letter.
fn small_button(ui: &mut Ui, text: &str, help: &str, colors: &Palette) -> bool {
    icon_button(ui, text, help, 22.0, false, colors).clicked()
}

/// A line of the view: a file and what happened to it.
fn file_line(
    ui: &mut Ui,
    rel: &Path,
    change: Change,
    staged: bool,
    t: &Strings,
    colors: &Palette,
) -> Option<FileAction> {
    let mut action = None;
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::click());
    // Out of view, the line only takes its place: 5 000 changed files draw
    // the few lines that can be seen.
    if !ui.is_rect_visible(rect) {
        return None;
    }
    let name = rel
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let dir = rel
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    let painter = ui.painter();
    if r.hovered() {
        painter.rect_filled(rect, 6.0, mix(colors.surface, colors.text, 0.06));
    }
    let color = change_color(change, colors);
    let letter =
        painter.layout_no_wrap(change.letter().to_string(), FontId::monospace(11.5), color);
    let mut x = rect.left() + 8.0;
    let name_g = painter.layout_no_wrap(name.clone(), FontId::proportional(13.0), colors.text);
    let clip = egui::Rect::from_min_max(rect.min, rect.max - vec2(64.0, 0.0));
    let painter = painter.with_clip_rect(clip);
    let deleted = change == Change::Deleted;
    let name_color = if deleted {
        colors.text_muted
    } else {
        colors.text
    };
    painter.galley(
        egui::pos2(x, rect.center().y - name_g.size().y / 2.0),
        name_g.clone(),
        name_color,
    );
    if deleted {
        let y = rect.center().y;
        painter.line_segment(
            [egui::pos2(x, y), egui::pos2(x + name_g.size().x, y)],
            Stroke::new(1.0, colors.text_muted),
        );
    }
    x += name_g.size().x + 8.0;
    if !dir.is_empty() {
        painter.text(
            egui::pos2(x, rect.center().y),
            Align2::LEFT_CENTER,
            &dir,
            FontId::proportional(11.5),
            colors.text_muted,
        );
    }
    ui.painter().galley(
        egui::pos2(
            rect.right() - 14.0 - letter.size().x / 2.0,
            rect.center().y - letter.size().y / 2.0,
        ),
        letter,
        color,
    );
    // The buttons of the line, when the pointer is on it.
    let hovered = ui.rect_contains_pointer(rect);
    if hovered {
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(egui::Rect::from_min_max(
                    egui::pos2(rect.right() - 82.0, rect.top()),
                    egui::pos2(rect.right() - 26.0, rect.bottom()),
                ))
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        child.spacing_mut().item_spacing.x = 2.0;
        if staged {
            if small_button(&mut child, icons::REMOVE, t.git_unstage, colors) {
                action = Some(FileAction::Unstage);
            }
        } else {
            if small_button(&mut child, icons::ADD, t.git_stage, colors) {
                action = Some(FileAction::Stage);
            }
            if small_button(&mut child, icons::DISCARD, t.git_discard, colors) {
                action = Some(FileAction::Discard);
            }
        }
    }
    let tip = format!(
        "{}\n{}\n\n{}",
        rel.display(),
        change_name(change, t),
        t.git_file_help
    );
    let r = r.on_hover_text(tip);
    if action.is_none() && r.clicked() {
        action = Some(FileAction::Open);
    }
    if r.double_clicked() {
        action = Some(FileAction::Edit);
    }
    action
}

enum FileAction {
    Open,
    Edit,
    Stage,
    Unstage,
    Discard,
}

/// The Git view of the sidebar.
pub fn sidebar(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    let muted = colors.text_muted;
    let explain = |ui: &mut Ui, text: &str| {
        ui.label(RichText::new(text).size(12.0).color(muted));
    };
    if wb.tree.is_none() {
        explain(ui, t.git_no_folder);
        return;
    }
    if wb.git.available == Some(false) {
        ui.label(RichText::new(t.git_missing).color(colors.warning));
        explain(ui, t.git_missing_help);
        return;
    }
    let Some(status) = wb.git.status.clone() else {
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            crate::spinner::spinner(ui);
            explain(ui, t.git_reading);
        });
        return;
    };
    let Some(repo) = wb.git.repo.clone() else {
        ui.add_space(6.0);
        ui.label(RichText::new(t.git_not_repo).strong());
        ui.add_space(4.0);
        explain(ui, t.git_not_repo_help);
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

    // The branch.
    ui.horizontal(|ui| {
        let label = wb.git.branch_label().unwrap_or_default();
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
                wb.git.help,
                colors,
            )
            .clicked()
            {
                wb.git.help = !wb.git.help;
            }
        });
    });
    if wb.git.help {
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
    let r = ui.add(
        TextEdit::multiline(&mut wb.git.message)
            .hint_text(t.git_message_hint)
            .desired_rows(2)
            .desired_width(f32::INFINITY)
            .id(id),
    );
    let r = r.on_hover_text(t.git_message_help);
    if r.has_focus() && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter))
    {
        wb.git_commit();
    }
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        let busy = wb.git.action.is_some();
        let label = if staged.is_empty() && !unstaged.is_empty() {
            t.git_commit_all
        } else {
            t.git_commit
        };
        let button = egui::Button::new(
            RichText::new(format!("{}  {label}", icons::CHECK)).color(colors.accent_text),
        )
        .fill(colors.accent)
        // Room left for the button of the assistant, and the space before
        // it: a pixel more and the panel would grow at each frame.
        .min_size(vec2(
            ui.available_width() - 28.0 - ui.spacing().item_spacing.x - 1.0,
            28.0,
        ));
        let help = if staged.is_empty() {
            t.git_commit_all_help
        } else {
            t.git_commit_help
        };
        if ui.add_enabled(!busy, button).on_hover_text(help).clicked() {
            wb.git_commit();
        }
        if busy || wb.ai_tools.commit.is_some() {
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
    ui.checkbox(&mut wb.git.amend, RichText::new(t.git_amend).size(12.0))
        .on_hover_text(t.git_amend_help);
    if wb.git.amend && wb.git.message.is_empty() {
        explain(ui, t.git_amend_keep);
    }
    if let Some(e) = &wb.git.error {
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
            .show(ui, |ui| stashes(wb, ui, t, colors));
        return;
    }

    let mut actions: Vec<(PathBuf, FileAction)> = Vec::new();
    ScrollArea::vertical()
        .id_salt("vyron-git-files")
        .show(ui, |ui| {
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
            FileAction::Discard => wb.git.confirm_discard = Some(rel),
        }
    }
}

/// The changes put aside, each with what can be done with it.
fn stashes(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    if wb.git.stashes.is_empty() {
        return;
    }
    ui.horizontal(|ui| {
        section_title(
            ui,
            &format!("{}  {}", t.git_stashes, wb.git.stashes.len()),
            colors,
        );
    })
    .response
    .on_hover_text(t.git_stashes_help);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let busy = wb.git.action.is_some();
    let mut chosen: Option<(usize, u8)> = None;
    for (i, s) in wb.git.stashes.clone().into_iter().enumerate() {
        let confirming = wb.git.confirm_drop.as_ref() == Some(&s.hash);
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
    let Some(rel) = wb.git.confirm_discard.clone() else {
        return;
    };
    let mut answer = None;
    egui::Modal::new(Id::unique("vyron-git-discard")).show(ctx, |ui| {
        ui.set_width(380.0);
        ui.label(RichText::new(fill(t.git_discard_question, &[&rel.display()])).strong());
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
            wb.git.confirm_discard = None;
            wb.git_discard(rel.clone());
            // The open document of the file is read again once it is put back.
            if let Some(root) = wb.git.repo.as_ref().map(|r| r.root().to_path_buf()) {
                wb.git.reload = Some(root.join(rel));
            }
        }
        Some(false) => wb.git.confirm_discard = None,
        None => {}
    }
}

// ── The differences of a file ──────────────────────────────────────────

/// The window of the differences of a file with its last commit.
pub fn diff_window(wb: &mut Workbench, ctx: &egui::Context, t: &'static Strings, colors: &Palette) {
    let Some(path) = wb.git.diff.clone() else {
        wb.git.diff_shown = None;
        return;
    };
    let commit = wb.git.status.as_ref().and_then(|s| s.commit.clone());
    let key = (path.clone(), commit.clone(), Stamp::of(wb, &path));
    // Found again only when the text or the commit changed.
    let shown = match wb.git.diff_shown.clone() {
        Some(shown) if shown.key == key => shown,
        _ => {
            let shown = Arc::new(find_differences(wb, key));
            wb.git.diff_shown = Some(shown.clone());
            shown
        }
    };
    let DiffShown {
        old_lines,
        new_lines,
        lines,
        changed,
        added,
        removed,
        ..
    } = &*shown;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    show_differences(
        wb, ctx, t, colors, &path, &name, old_lines, new_lines, lines, *changed, *added, *removed,
    );
}

/// Finds the differences of a file with its last commit.
fn find_differences(wb: &mut Workbench, key: (PathBuf, Option<String>, Stamp)) -> DiffShown {
    let (path, commit, _) = &key;
    let (path, commit) = (path.clone(), commit.clone());
    // The text now: the open document if there is one, else the file.
    let now = match wb.docs.iter().find(|d| d.path.as_ref() == Some(&path)) {
        Some(d) => d.buffer.text(),
        None => std::fs::read_to_string(&path).unwrap_or_default(),
    };
    // The text of the last commit, read once for this file and this commit.
    let fresh = wb
        .git
        .diff_head
        .as_ref()
        .is_some_and(|(p, c, _)| *p == path && *c == commit);
    if !fresh {
        let text = wb
            .git
            .repo
            .as_ref()
            .and_then(|r| r.head_text(&path))
            .unwrap_or_default();
        wb.git.diff_head = Some((path.clone(), commit, text));
    }
    let old = wb
        .git
        .diff_head
        .as_ref()
        .map(|(_, _, t)| t.clone())
        .unwrap_or_default();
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
        added,
        removed,
    }
}

/// Draws the window of the differences of a file.
#[allow(clippy::too_many_arguments)]
fn show_differences(
    wb: &mut Workbench,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
    path: &Path,
    name: &str,
    old_lines: &[String],
    new_lines: &[String],
    lines: &[DiffLine],
    changed: bool,
    added: usize,
    removed: usize,
) {
    let mut open = true;
    let mut edit = false;
    let screen = ctx.content_rect();
    let size = vec2(
        820.0_f32.min(screen.width() - 40.0),
        560.0_f32.min(screen.height() - 90.0),
    );
    // The rest of the window steps back.
    egui::Area::new(Id::unique("vyron-diff-veil"))
        .order(egui::Order::Middle)
        .fixed_pos(egui::pos2(0.0, 0.0))
        .interactable(false)
        .show(ctx, |ui| {
            ui.painter()
                .rect_filled(screen, 0.0, Color32::from_black_alpha(70));
        });
    egui::Area::new(Id::unique("vyron-diff"))
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_TOP, vec2(0.0, 56.0))
        .show(ctx, |ui| {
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
                        ui.label(
                            RichText::new(fill(t.diff_title, &[&name]))
                                .size(15.0)
                                .strong(),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if icon_button(ui, icons::CLOSE, t.close, 24.0, false, colors).clicked()
                            {
                                open = false;
                            }
                        });
                    });
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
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
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button(t.diff_open_file).clicked() {
                                edit = true;
                            }
                        });
                    });
                    ui.separator();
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
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        open = false;
    }
    if edit {
        wb.open_path(path.to_path_buf());
        wb.git.diff = None;
    } else if !open {
        wb.git.diff = None;
    }
}

/// The lines of differences, numbered on both sides: what was removed in
/// red, what was added in green, what did not change between them.
pub(crate) fn diff_rows(
    ui: &mut Ui,
    salt: &str,
    old_lines: &[String],
    new_lines: &[String],
    lines: &[DiffLine],
    t: &'static Strings,
    colors: &Palette,
) {
    let font = FontId::monospace(13.0);
    let row = 19.0;
    ScrollArea::vertical()
        .id_salt(salt)
        .auto_shrink([false, false])
        .show_rows(ui, row, lines.len(), |ui, range| {
            for line in &lines[range] {
                let (bg, sign, a, b, text, color) = match line {
                    DiffLine::Same(i, j) => (
                        Color32::TRANSPARENT,
                        " ",
                        Some(*i),
                        Some(*j),
                        new_lines.get(*j).cloned().unwrap_or_default(),
                        colors.text,
                    ),
                    DiffLine::Removed(i) => (
                        mix(colors.background, colors.error, 0.16),
                        "−",
                        Some(*i),
                        None,
                        old_lines.get(*i).cloned().unwrap_or_default(),
                        colors.text,
                    ),
                    DiffLine::Added(j) => (
                        mix(colors.background, colors.success, 0.16),
                        "+",
                        None,
                        Some(*j),
                        new_lines.get(*j).cloned().unwrap_or_default(),
                        colors.text,
                    ),
                    DiffLine::Skipped(n) => (
                        mix(colors.background, colors.text_muted, 0.08),
                        "",
                        None,
                        None,
                        fill(t.diff_skipped, &[n]),
                        colors.text_muted,
                    ),
                };
                let width = ui.available_width();
                let (rect, _) = ui.allocate_exact_size(vec2(width, row), Sense::hover());
                let p = ui.painter_at(rect);
                p.rect_filled(rect, 0.0, bg);
                let num = |n: Option<usize>| n.map(|n| (n + 1).to_string()).unwrap_or_default();
                p.text(
                    rect.left_center() + vec2(34.0, 0.0),
                    Align2::RIGHT_CENTER,
                    num(a),
                    font.clone(),
                    colors.gutter,
                );
                p.text(
                    rect.left_center() + vec2(74.0, 0.0),
                    Align2::RIGHT_CENTER,
                    num(b),
                    font.clone(),
                    colors.gutter,
                );
                p.text(
                    rect.left_center() + vec2(86.0, 0.0),
                    Align2::LEFT_CENTER,
                    sign,
                    font.clone(),
                    color,
                );
                p.text(
                    rect.left_center() + vec2(102.0, 0.0),
                    Align2::LEFT_CENTER,
                    text.replace('\t', "    "),
                    font.clone(),
                    color,
                );
            }
        });
}

// ── The card of a changed block, from the margin ───────────────────────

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
                    ui.horizontal(|ui| {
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
    if ctx.input(|i| i.key_pressed(egui::Key::Escape))
        || (ctx.input(|i| i.pointer.any_pressed()) && !r.response.contains_pointer() && !close)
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
    wb.left = LeftView::Git;
}

/// The buttons in the title of the Git view, once a repository is read:
/// read again, send, bring, fetch, switch branch, history.
pub fn header_actions(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    if wb.git.repo.is_none() || wb.git.status.is_none() {
        return;
    }
    if small_button(ui, icons::REFRESH, t.git_refresh, colors) {
        wb.git_refresh();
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
            let busy = wb.git.action.is_some();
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
                let abort = if wb.git.confirm_abort {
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

    #[test]
    fn the_differences_are_found_again_only_when_the_text_changes() {
        let dir = std::env::temp_dir().join(format!("vyron-diff-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("notes.txt");
        std::fs::write(&path, "a\nb\n").unwrap();
        let mut wb = Workbench::new(crate::Options::default());
        wb.git.diff = Some(path.clone());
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
            wb.git.diff_shown.clone().unwrap()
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
        wb.git.diff = None;
        ctx.run_ui(Default::default(), |ui| {
            diff_window(&mut wb, ui.ctx(), t, &colors)
        })
        .textures_delta
        .clear();
        assert!(wb.git.diff_shown.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn doc(head: &str, now: &str) -> Document {
        let mut d = Document::untitled(1, "a".into());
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
        let mut d = Document::untitled(1, "a".into());
        d.buffer.set_text("x\ny");
        d.git.base = Base::New;
        update_hunks(&mut d);
        assert_eq!(d.git.hunks[0].kind, HunkKind::Added);
        assert_eq!(d.git.hunks[0].new, 0..2);
    }
}
