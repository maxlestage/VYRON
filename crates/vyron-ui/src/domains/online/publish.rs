//! Publishing the changes of the online project open: the choice of the
//! files, the message and the branch, the check of what will be sent, the
//! sending, and what the host answered. What it shows while the changes of
//! others are brought in is in [`take`](super::take).

use super::take::{Did, Next};
use super::words::Trouble;
use super::{Accepted, SignIn, held, seen};
use crate::workbench::Workbench;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_git::online::{
    Back, Changed, Clash, Copy, Fault, Halfway, Incoming, Kept, Look, Mode, Progress, Published,
    Review, Sent, Step, Taken, Target, Undo,
};
use vyron_git::{Change, DiffLine, diff_lines, unified};
use vyron_panel::diff_view::split_lines;
use vyron_panel::task::{Ended, Task, Worker};
use vyron_security::secrets;

/// The largest file whose differences are shown and searched, in bytes.
const LARGEST: u64 = 2 * 1024 * 1024;

/// The window that publishes.
#[derive(Default)]
pub(crate) struct Publishing {
    /// Whether it is shown: what is being sent goes on without it.
    pub open: bool,
    /// Where it is.
    pub stage: Stage,
    /// The files changed, and the commits made by hand.
    pub files: Vec<Changed>,
    pub commits: usize,
    /// What the person ticked or not; the others follow the rule.
    ticks: BTreeMap<PathBuf, bool>,
    /// The files that Git did not show the person before: ticked only by
    /// them.
    unticked: BTreeSet<PathBuf>,
    /// The new files to mark as programs, where the disk does not tell.
    pub programs: BTreeSet<PathBuf>,
    /// What is left to settle since the changes of others are here.
    pub clashes: Vec<Clash>,
    /// Whether bringing them in, or undoing it, can be undone; and whether
    /// the person clicked for it once.
    pub undo: Option<Undo>,
    pub undo_asked: bool,
    /// Bringing them in was cut short.
    pub halfway: Option<Halfway>,
    /// The copies put aside whose work is nowhere else, whether they are
    /// unfolded, and the one the person clicked once to forget.
    pub aside: Vec<Kept>,
    pub aside_open: bool,
    pub forget_asked: Option<u32>,
    /// The first branch of the project, once known.
    pub main: String,
    /// The message.
    pub message: String,
    /// On a new branch.
    pub new: bool,
    /// The name of the new branch.
    pub branch: String,
    /// The person typed it: it does not follow the message any more.
    pub named: bool,
    /// The message the name was made of.
    named_after: Option<String>,
    /// The person chose where to publish.
    pub chosen: bool,
    /// Git does not know the person: what they type.
    pub unknown: bool,
    pub name: String,
    pub email: String,
    /// The way to sign in, and whether it is shown.
    pub sign_in: SignIn,
    pub sign_in_open: bool,
    /// What will be sent, frozen.
    pub review: Option<Review>,
    /// What to look at first in it, and whether the person did.
    pub warnings: Vec<Warning>,
    pub looked: bool,
    /// The branch it is not known about.
    pub pending: Option<String>,
    /// The host said no: why.
    pub refused: Option<Sent>,
    /// The branch it said no to, and whether it was a new one.
    pub refused_on: Option<(String, bool)>,
    /// What went wrong.
    pub trouble: Option<Trouble>,
    /// The file whose differences are shown.
    pub selected: Option<(PathBuf, Part)>,
    shown: Option<Shown>,
    reading: Option<Task<Shown>>,
    /// What to do once the documents are saved.
    pub(super) next: Next,
    /// What was begun last, to be tried again.
    pub again: Next,
    /// Where the work is.
    pub progress: Option<Progress>,
    pub(super) job: Option<Task<Answer, Progress>>,
    /// The number of that task, and whether it signs in with a token.
    turn: u64,
    with_token: bool,
}

/// Where the window is.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) enum Stage {
    /// The documents are being saved.
    #[default]
    Saving,
    /// The changes are being looked for.
    Reading,
    /// The person chooses.
    Choosing,
    /// What will be sent is being frozen.
    Freezing,
    /// The person checks it.
    Checking,
    /// It leaves.
    Sending,
    /// The host has it.
    Done(Published),
    /// It is not known whether the host has it, and why.
    Unsure(Option<Fault>),
    /// The host is asked what is new.
    Asking,
    /// Something is, and nothing was changed here yet.
    New(Arc<Incoming>),
    /// Nothing is.
    Latest,
    /// The files of the project are being written.
    Taking,
    /// What others changed is here.
    Taken(Arc<Taken>),
    /// The work was put back there.
    PutBack(Undo, Arc<Back>),
    /// It could not be brought in: the refusal or the trouble says why.
    NotTaken,
}

/// Where a file shown comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Part {
    /// As it is now on the disk.
    Now,
    /// As it is frozen.
    Frozen,
    /// Of the commits made by hand, all together.
    Earlier,
    /// Of one of them, by its place in [`Review::past`].
    Past(usize),
    /// Of a copy put aside, by its number.
    Aside(u32),
}

/// A file with something to look at before it is published.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Warning {
    /// The file.
    pub path: PathBuf,
    /// Where it is to be seen.
    pub part: Part,
    /// A line that looks like a secret: the line from 1, the beginning of the
    /// secret. None: the file is of those that usually hold some.
    pub secret: Option<(usize, String)>,
}

/// What a file becomes, ready to be drawn.
struct Shown {
    key: (PathBuf, Part),
    what: Arc<Differences>,
}

/// What there is to see of a file.
pub(crate) enum Differences {
    /// Two texts, and their lines side by side.
    Text {
        old: Vec<String>,
        new: Vec<String>,
        lines: Vec<DiffLine>,
    },
    /// Not text: the sizes before and after.
    Binary(Option<u64>, Option<u64>),
    /// Too large: its size.
    Large(u64),
    /// A link, and where it leads.
    Link(String),
    /// The file could not be read on this computer: why.
    Unreadable(String),
    /// It could not be found in Git.
    Failed(Fault),
}

/// What a task gives, and the branch it is not known about yet once it is
/// over. Read by the task, that holds the copy: the window could find it
/// held by a look for changes, and then name another branch.
pub(super) type Answer = (Reply, Option<String>);

/// What a task found, or did.
pub(super) enum Reply {
    Listed(Result<Listing, Fault>),
    Frozen(Result<(Review, Vec<Warning>), Fault>),
    /// None: there was nothing to know.
    Sent(Option<Sent>, Option<Accepted>),
    /// Stopped before anything was asked of the host.
    Stopped(Trouble),
    /// The person said it arrived, or not: what was published, if it was.
    Decided(Result<Option<Published>, Fault>),
    /// Neovim could not save these files, or did not answer.
    Unsaved(String),
    /// What is new online, the first branch of the project, and the sign-in
    /// the host accepted.
    Looked(Result<Look, Fault>, String, Option<Accepted>),
    /// Something was done to the files here, and how the copy is since.
    Did(Did, Option<Listing>),
}

/// How the copy is.
pub(super) struct Listing {
    pub files: Vec<Changed>,
    commits: usize,
    unknown: bool,
    /// The branch it is on, and the first one of the project.
    pub branch: String,
    main: String,
    pub clashes: Vec<Clash>,
    undo: Option<Undo>,
    pub halfway: Option<Halfway>,
    aside: Vec<Kept>,
    unticked: Vec<PathBuf>,
}

impl Listing {
    /// Looks at the copy, for a task.
    pub fn of(copy: &mut Copy) -> Result<Listing, Fault> {
        let clashes = match copy.clashes() {
            Err(Fault::Pending) => return Err(Fault::Pending),
            // What keeps them from being known keeps from publishing too, and
            // is told then.
            other => other.unwrap_or_default(),
        };
        let aside = copy.kept_aside().unwrap_or_else(|fault| {
            tracing::warn!("online project, work kept aside: {fault}");
            Vec::new()
        });
        Ok(Listing {
            files: copy.changed()?,
            commits: copy.unpublished()?.made_here(),
            unknown: copy.identity().is_none(),
            branch: copy.branch().to_owned(),
            main: copy.default_branch().to_owned(),
            clashes,
            undo: copy.undo(),
            halfway: copy.halfway(),
            aside,
            unticked: copy.unticked(),
        })
    }
}

impl Publishing {
    /// Whether a task runs, or files are waited for.
    pub fn is_busy(&self) -> bool {
        self.job.is_some() || self.reading.is_some()
    }

    /// Whether what runs was asked to stop.
    pub fn stopping(&self) -> bool {
        self.job.as_ref().is_some_and(Task::stopping)
    }

    /// Whether what is leaving has a token.
    pub(super) fn sends_token(&self) -> bool {
        self.job.is_some() && self.stage == Stage::Sending && self.with_token
    }

    /// Whether what runs can be stopped: not once files are being written.
    pub fn can_stop(&self) -> bool {
        let step = self.progress.map(|p| p.step);
        self.stage != Stage::Taking || step == Some(Step::Joining)
    }

    /// Whether the window shows what others changed, and not what leaves.
    pub fn is_taking(&self) -> bool {
        match self.stage {
            Stage::Saving => !matches!(self.next, Next::List),
            Stage::Asking
            | Stage::New(_)
            | Stage::Latest
            | Stage::Taking
            | Stage::Taken(_)
            | Stage::PutBack(..)
            | Stage::NotTaken => true,
            _ => false,
        }
    }

    /// The window was closed: what it told is not told again.
    pub fn closed(&mut self) {
        let told = matches!(
            self.stage,
            Stage::Done(_)
                | Stage::New(_)
                | Stage::Latest
                | Stage::Taken(_)
                | Stage::PutBack(..)
                | Stage::NotTaken
        );
        if told && self.job.is_none() {
            self.stage = Stage::Saving;
        }
    }

    /// Keeps how the copy is.
    pub(super) fn keep(&mut self, list: Listing) {
        self.files = list.files;
        self.commits = list.commits;
        self.unknown = list.unknown;
        self.clashes = list.clashes;
        self.undo = list.undo;
        self.halfway = list.halfway;
        self.aside = list.aside;
        self.unticked = list.unticked.into_iter().collect();
        // On the first branch of the project, a new one is offered.
        if !self.chosen {
            self.new = list.branch == list.main;
        }
        self.main = list.main;
        let there = self.selected.as_ref().is_some_and(|(path, part)| {
            let files = match part {
                Part::Now => &self.files,
                Part::Aside(n) => match self.aside.iter().find(|k| k.number == *n) {
                    Some(kept) => &kept.files,
                    None => return false,
                },
                _ => return false,
            };
            files.iter().any(|f| f.path == *path)
        });
        if !there {
            self.selected = self.files.first().map(|f| (f.path.clone(), Part::Now));
        }
        self.shown = None;
    }

    /// Asks what runs to stop.
    pub fn stop(&self) {
        if let Some(job) = &self.job {
            job.stop();
        }
    }

    /// Whether a file goes: those the person ticked, and those they did not
    /// touch unless they cannot go, usually hold secrets, or were not shown by
    /// Git until something was brought in.
    pub fn is_ticked(&self, file: &Changed) -> bool {
        file.blocked.is_none()
            && self
                .ticks
                .get(&file.path)
                .copied()
                .unwrap_or_else(|| !is_private(&file.path) && !self.unticked.contains(&file.path))
    }

    /// Ticks a file, or not.
    pub fn tick(&mut self, path: &Path, on: bool) {
        self.ticks.insert(path.to_path_buf(), on);
    }

    /// How many files go.
    pub fn ticked(&self) -> usize {
        self.files.iter().filter(|f| self.is_ticked(f)).count()
    }

    /// Whether the branch `on` is gone and there is no main one to go on from:
    /// it is that one, or is not known.
    pub fn is_main_gone(&self, on: &str) -> bool {
        self.main.is_empty() || self.main == on
    }

    /// What is missing before the check: nothing, or a sentence to come.
    pub fn is_ready(&self) -> bool {
        if !self.clashes.is_empty() || self.halfway.is_some() || self.job.is_some() {
            return false;
        }
        let files = self.ticked();
        let who = !self.unknown || !self.name.trim().is_empty() && self.email.contains('@');
        let branch = !self.new || !self.branch.trim().is_empty();
        let what = if files > 0 {
            !self.message.trim().is_empty() && who
        } else {
            self.commits > 0
        };
        what && branch
    }

    /// The differences of the file selected, once read.
    pub fn differences(&self) -> Option<Arc<Differences>> {
        let shown = self.shown.as_ref()?;
        (Some(&shown.key) == self.selected.as_ref()).then(|| shown.what.clone())
    }

    /// Goes back to the choice, with what was typed.
    pub fn back(&mut self) {
        self.stage = Stage::Choosing;
        self.review = None;
        self.warnings.clear();
        self.looked = false;
        self.undo_asked = false;
        self.forget_asked = None;
        if let Some((path, part)) = self.selected.take()
            && matches!(part, Part::Now | Part::Frozen)
        {
            self.selected = Some((path, Part::Now));
        }
    }

    /// To be published on a new branch, the one it was meant for not being
    /// possible.
    pub(super) fn on_new_branch(&mut self) {
        self.new = true;
        self.chosen = true;
    }
}

/// The trouble a fault makes: it names the branch to go back to, not the
/// one the copy is on.
pub(super) fn named(fault: Fault, branch: &str) -> Trouble {
    match fault {
        Fault::Switched(_) => Trouble::Fault(Fault::Switched(branch.to_owned())),
        fault => Trouble::Fault(fault),
    }
}

/// What Neovim could not save, for a task: it was asked to.
pub(super) fn left_by_neovim(unsaved: Option<vyron_nvim::Unsaved>) -> Option<String> {
    match unsaved?.wait(super::NEOVIM_ANSWERS) {
        // It waits for a key, or is too busy.
        None => Some("Neovim".to_owned()),
        Some(names) if names.is_empty() => None,
        Some(names) => Some(names.join(", ")),
    }
}

/// Whether a file usually holds secrets.
pub(crate) fn is_private(path: &Path) -> bool {
    vyron_agent::is_private(&super::words::shown(path))
}

/// Another name for a branch that exists: `fix`, then `fix-2`, `fix-3`.
fn next_name(name: &str) -> String {
    match name.rsplit_once('-') {
        Some((base, n)) if n.len() < 4 => match n.parse::<u32>() {
            Ok(n) => format!("{base}-{}", n + 1),
            Err(_) => format!("{name}-2"),
        },
        _ => format!("{name}-2"),
    }
}

/// A name in place of `wanted`, that `taken` keeps from being used: beside
/// `fix`, `fix/login` becomes `fix-login`.
fn other_name(wanted: &str, taken: &str) -> String {
    if wanted.starts_with(&format!("{taken}/")) {
        wanted.replace('/', "-")
    } else {
        next_name(wanted)
    }
}

/// Where a link on the disk leads. Where the disk has none, as often on
/// Windows, Git writes a file that holds it.
fn link(path: &Path) -> std::io::Result<String> {
    match std::fs::read_link(path) {
        Ok(to) => Ok(super::words::shown(&to)),
        Err(_) if std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file()) => {
            Ok(String::from_utf8_lossy(&std::fs::read(path)?).into_owned())
        }
        Err(e) => Err(e),
    }
}

/// What a file was and is, read by a task.
fn differences(copy: &Copy, file: &Changed, part: Part) -> Result<Differences, Fault> {
    let largest = file.before_size.max(file.after_size).unwrap_or(0);
    if file.mode == Mode::Submodule {
        return Ok(Differences::Binary(None, None));
    }
    let old = || match &file.before {
        Some(id) => copy.content(id),
        None => Ok(Vec::new()),
    };
    let now = copy.folder().join(&file.path);
    if file.mode == Mode::Link {
        let to = match (&file.after, part) {
            (Some(id), _) => String::from_utf8_lossy(&copy.content(id)?).into_owned(),
            (None, Part::Now) if file.change != Change::Deleted => match link(&now) {
                Ok(to) => to,
                Err(e) => return Ok(Differences::Unreadable(e.to_string())),
            },
            _ => String::from_utf8_lossy(&old()?).into_owned(),
        };
        return Ok(Differences::Link(to));
    }
    if largest > LARGEST && !file.binary {
        return Ok(Differences::Large(largest));
    }
    if file.binary {
        // The size before is not asked with the list of the changes.
        let before = match (&file.before, file.before_size) {
            (Some(_), None) => Some(old()?.len() as u64),
            (_, size) => size,
        };
        return Ok(Differences::Binary(before, file.after_size));
    }
    let new = match (&file.after, part) {
        (Some(id), _) => copy.content(id)?,
        (None, Part::Now) if file.change != Change::Deleted => match std::fs::read(&now) {
            Ok(bytes) => bytes,
            Err(e) => return Ok(Differences::Unreadable(e.to_string())),
        },
        _ => Vec::new(),
    };
    let old = old()?;
    if old.len() as u64 > LARGEST {
        return Ok(Differences::Large(old.len() as u64));
    }
    let lines = |bytes: &[u8]| {
        if bytes.is_empty() {
            Vec::new()
        } else {
            split_lines(&String::from_utf8_lossy(bytes))
        }
    };
    let (old, new) = (lines(&old), lines(&new));
    let hunks = diff_lines(&old, &new);
    Ok(Differences::Text {
        lines: unified(&hunks, old.len(), new.len(), 3),
        old,
        new,
    })
}

/// What to look at before these files are published. The commits made by hand
/// are looked at one by one too: what one adds and the next takes away can
/// still be read in the first.
fn warnings(copy: &Copy, review: &Review) -> Result<Vec<Warning>, Fault> {
    let mut found: Vec<Warning> = Vec::new();
    let mut parts = vec![
        (review.files(), Part::Frozen),
        (review.earlier(), Part::Earlier),
    ];
    let past = review.past().iter().enumerate();
    parts.extend(past.map(|(i, p)| (p.files.as_slice(), Part::Past(i))));
    for (files, part) in parts {
        // Told once, where it is seen best.
        let mut tell = |path: &Path, secret: Option<(usize, String)>| {
            let start = |w: &Option<(usize, String)>| w.as_ref().map(|(_, s)| s.clone());
            let same = |w: &Warning| w.path == path && start(&w.secret) == start(&secret);
            if !matches!(part, Part::Past(_)) || !found.iter().any(same) {
                found.push(Warning {
                    path: path.to_path_buf(),
                    part,
                    secret,
                });
            }
        };
        for file in files.iter().filter(|f| f.change != Change::Deleted) {
            if is_private(&file.path) {
                tell(&file.path, None);
            }
            let Differences::Text { new, lines, .. } = differences(copy, file, part)? else {
                continue;
            };
            let test = secrets::is_test_path(&file.path);
            for line in lines {
                // What was there before is online already.
                let DiffLine::Added(i) = line else {
                    continue;
                };
                for secret in new.get(i).map(|l| secrets::find(l)).unwrap_or_default() {
                    // The tests are full of made up passwords.
                    if secret.sure || !test {
                        tell(&file.path, Some((i + 1, secret.preview)));
                    }
                }
            }
        }
    }
    Ok(found)
}

impl Workbench {
    /// Opens the window that publishes, with a message already typed
    /// elsewhere. The documents of the project are saved first.
    pub(crate) fn online_publish(&mut self, message: Option<String>) {
        if let Some(p) = &mut self.online.project
            && let Some(message) = message.filter(|m| !m.trim().is_empty())
        {
            p.publishing.message = message;
        }
        self.online_begin(Next::List);
    }

    /// Does this in the window, once the documents of the project are saved
    /// if it needs them to be.
    pub(super) fn online_begin(&mut self, next: Next) {
        let t = self.strings();
        let Some(p) = &mut self.online.project else {
            self.say(Level::Info, t.ol_not_online.to_owned());
            return;
        };
        if p.copy.is_none() {
            // Tried again if it was not possible: that can be over.
            p.wanted = Some(next);
            self.say(Level::Info, t.ol_not_ready.to_owned());
            self.online_hold();
            return;
        }
        if p.bringing.is_some() {
            // It would wait for the copy without a word.
            self.say(Level::Info, t.oh_past_working.to_owned());
            return;
        }
        if p.parts.is_downloading() {
            self.say(Level::Info, t.oh_busy.to_owned());
            return;
        }
        if next.writes() && self.ai.assistant.any_agent_running() {
            self.online_trouble(Trouble::Agent);
            return;
        }
        p.parts.forget_compared();
        let w = &mut p.publishing;
        w.open = true;
        // What is being done goes on; what is not known is shown again.
        if w.job.is_some() || matches!(w.stage, Stage::Unsure(_)) {
            return;
        }
        // As before the check: a file shown as it was frozen is not any more.
        w.back();
        w.stage = Stage::Saving;
        w.trouble = None;
        w.refused = None;
        w.again = next.clone();
        let saved = next.needs_saved();
        w.next = next;
        if saved {
            let folder = p.folder.clone();
            for index in self.online_unsaved(&folder) {
                self.save(index);
            }
        }
        self.online_saved();
    }

    /// Once the documents are saved, does what was waiting for it. The window
    /// closed, only the look for what to publish is of no use any more.
    fn online_saved(&mut self) {
        let Some(p) = &self.online.project else {
            return;
        };
        let w = &p.publishing;
        if w.stage != Stage::Saving || w.job.is_some() || !w.open && matches!(w.next, Next::List) {
            return;
        }
        let folder = p.folder.clone();
        let saved = w.next.needs_saved();
        if saved {
            let formats = &self.language.lsp.format_saves;
            let mut saving = self
                .docs
                .iter()
                .filter(|d| d.saving.is_some() || formats.contains_key(&d.id));
            if saving.any(|d| d.path.as_ref().is_some_and(|p| self.is_under(p, &folder))) {
                return;
            }
            let left: Vec<String> = self
                .online_unsaved(&folder)
                .into_iter()
                .map(|i| self.docs[i].title())
                .collect();
            if !left.is_empty() {
                self.online_not_saved(left.join(", "));
                return;
            }
        }
        // Neovim has its own files, and saves them too.
        let unsaved = saved.then(|| self.nvim_unsaved(&folder, true)).flatten();
        let next = match &mut self.online.project {
            Some(p) => std::mem::take(&mut p.publishing.next),
            None => return,
        };
        match next {
            Next::List => self.online_list(unsaved),
            next => self.online_do(next, unsaved),
        }
    }

    /// Files could not be saved: what is on the disk is not what the person
    /// sees. What was typed stays in the window, opened again after.
    fn online_not_saved(&mut self, names: String) {
        if let Some(p) = &mut self.online.project {
            p.publishing.open = false;
            p.publishing.stage = Stage::Saving;
            p.publishing.next = Next::List;
        }
        let t = self.strings();
        self.say(Level::Warn, Trouble::Unsaved(names).text(t));
    }

    /// Looks for the changes to choose from, once Neovim saved its files.
    fn online_list(&mut self, unsaved: Option<vyron_nvim::Unsaved>) {
        self.online_task(Stage::Reading, |copy, _| match left_by_neovim(unsaved) {
            Some(names) => Reply::Unsaved(names),
            None => Reply::Listed(Listing::of(copy)),
        });
    }

    /// Starts a task on the copy, the window being at `stage` meanwhile.
    pub(super) fn online_task(
        &mut self,
        stage: Stage,
        work: impl FnOnce(&mut Copy, &Worker<Progress>) -> Reply + Send + 'static,
    ) {
        self.online_task_as(stage, false, work);
    }

    /// The same, for a task that may sign in with a token.
    pub(super) fn online_task_as(
        &mut self,
        stage: Stage,
        with_token: bool,
        work: impl FnOnce(&mut Copy, &Worker<Progress>) -> Reply + Send + 'static,
    ) {
        let turn = self.online.turn;
        let t = self.strings();
        let Some(p) = &mut self.online.project else {
            return;
        };
        if p.bringing.is_some() {
            self.say(Level::Info, t.oh_past_working.to_owned());
            return;
        }
        if p.parts.is_downloading() {
            self.say(Level::Info, t.oh_busy.to_owned());
            return;
        }
        let Some(copy) = p.copy().filter(|_| p.publishing.job.is_none()) else {
            return;
        };
        p.publishing.stage = stage;
        p.publishing.progress = None;
        p.publishing.turn = turn;
        p.publishing.with_token = with_token;
        p.publishing.job = Some(Task::spawn(
            "vyron-online-publish",
            &self.repaint,
            move |w: &Worker<Progress>| {
                let mut copy = held(&copy);
                let reply = work(&mut copy, w);
                (reply, copy.pending_branch().map(str::to_owned))
            },
        ));
    }

    /// Freezes what was chosen, to be checked.
    pub(crate) fn online_check(&mut self) {
        let Some(p) = &mut self.online.project else {
            return;
        };
        let w = &mut p.publishing;
        if !w.is_ready() {
            return;
        }
        w.trouble = None;
        w.refused = None;
        let paths: Vec<PathBuf> = w
            .files
            .iter()
            .filter(|f| w.is_ticked(f))
            .map(|f| f.path.clone())
            .collect();
        let programs: Vec<PathBuf> = w.programs.iter().cloned().collect();
        let message = w.message.trim().to_owned();
        let target = if w.new {
            Target::New(w.branch.trim().to_owned())
        } else {
            Target::Current
        };
        let who = w.unknown.then(|| (w.name.clone(), w.email.clone()));
        self.online_task(Stage::Freezing, move |copy, _| {
            Reply::Frozen((|| {
                if let Some((name, email)) = who {
                    copy.set_identity(&name, &email)?;
                }
                let review = copy.review(&paths, &programs, &message, target)?;
                let warnings = warnings(copy, &review)?;
                Ok((review, warnings))
            })())
        });
    }

    /// Sends what was checked. Only the button that says what is sent, and
    /// where, calls this.
    pub(crate) fn online_send(&mut self) {
        let Some(p) = &self.online.project else {
            return;
        };
        let w = &p.publishing;
        let Some(review) = w.review.clone() else {
            return;
        };
        let Some(way) = w.sign_in.way(&p.address, &self.online, &self.state) else {
            // The token was forgotten since the check.
            if let Some(p) = &mut self.online.project {
                p.publishing.back();
                p.publishing.sign_in_open = true;
            }
            return;
        };
        let keys = self.config.keys.clone();
        let address = p.address.clone();
        let turn = self.online_turn();
        self.online_task_as(Stage::Sending, way.is_token(), move |copy, w| {
            let (access, used) = match way.access(&address, &keys) {
                Ok(both) => both,
                Err(e) => return Reply::Stopped(e),
            };
            let sent = copy.publish(review.confirm(), &access, &mut |p| {
                w.send(p);
                !w.stopped()
            });
            let accepted =
                matches!(sent, Sent::Done(_)).then(|| Accepted::new(&address, turn, used));
            Reply::Sent(Some(sent), accepted)
        });
    }

    /// Asks the host whether the last publication arrived; nothing is sent.
    pub(crate) fn online_settle(&mut self) {
        // What went wrong before says nothing of this time.
        if let Some(p) = &mut self.online.project {
            p.publishing.trouble = None;
        }
        let Some(p) = &self.online.project else {
            return;
        };
        let typed = p.publishing.open.then(|| {
            p.publishing
                .sign_in
                .way(&p.address, &self.online, &self.state)
        });
        let way = typed
            .flatten()
            .unwrap_or_else(|| self.online.usual_way(p.address.account(), &self.state));
        let keys = self.config.keys.clone();
        let address = p.address.clone();
        let turn = self.online_turn();
        self.online_task_as(Stage::Sending, way.is_token(), move |copy, w| {
            let (access, used) = match way.access(&address, &keys) {
                Ok(both) => both,
                Err(e) => return Reply::Stopped(e),
            };
            let sent = copy.settle(&access, &mut |p| {
                w.send(p);
                !w.stopped()
            });
            let known = !matches!(sent, Some(Sent::Unsure(Some(_))));
            let accepted = known.then(|| Accepted::new(&address, turn, used));
            Reply::Sent(sent, accepted)
        });
    }

    /// The person looked, and says whether the last publication arrived.
    pub(crate) fn online_decide(&mut self, arrived: bool) {
        if let Some(p) = &mut self.online.project {
            p.publishing.trouble = None;
        }
        self.online_task(Stage::Sending, move |copy, _| {
            Reply::Decided(copy.decide(arrived))
        });
    }

    /// Takes what the tasks of the window gave.
    pub(super) fn online_publish_poll(&mut self) {
        self.online_saved();
        self.online_name_branch();
        self.online_read_file();
        let Some(p) = &mut self.online.project else {
            return;
        };
        let w = &mut p.publishing;
        let Some(job) = &mut w.job else {
            return;
        };
        if let Some(progress) = job.items().pop() {
            w.progress = Some(progress);
        }
        let Some(ended) = job.poll() else {
            // Those opened since cannot be typed in either.
            self.online_hold_documents();
            return;
        };
        w.job = None;
        w.progress = None;
        // The documents first: they are read again before anything else.
        if let Some(held) = p.held.take() {
            self.online_free(held);
        }
        let Some(p) = &mut self.online.project else {
            return;
        };
        let w = &mut p.publishing;
        let (reply, pending) = match ended {
            Ended::Done(answer) => answer,
            Ended::Lost => (Reply::Stopped(Trouble::Lost), w.pending.clone()),
        };
        match reply {
            Reply::Listed(Ok(list)) => {
                w.stage = Stage::Choosing;
                if let Some(halfway) = list.halfway {
                    // Nothing can be published before that is ended.
                    w.stage = Stage::NotTaken;
                    w.refused = None;
                    w.trouble = Some(Trouble::Fault(Fault::Halfway(halfway)));
                }
                self.online_here(list);
            }
            Reply::Looked(look, main, accepted) => {
                w.main = main;
                if let Some(accepted) = accepted {
                    w.sign_in.text.clear();
                    w.sign_in.other = false;
                    self.online_accept(accepted);
                }
                self.online_looked(look, pending);
            }
            Reply::Did(did, now) => {
                if let Some(list) = now {
                    self.online_here(list);
                }
                self.online_did(did, pending);
            }
            Reply::Frozen(Ok((review, warnings))) => {
                w.stage = Stage::Checking;
                w.selected = match review.files().first() {
                    Some(f) => Some((f.path.clone(), Part::Frozen)),
                    None => review
                        .earlier()
                        .first()
                        .map(|f| (f.path.clone(), Part::Earlier)),
                };
                w.review = Some(review);
                w.warnings = warnings;
                w.looked = false;
                w.unknown = false;
            }
            Reply::Unsaved(names) => self.online_not_saved(names),
            Reply::Listed(Err(Fault::Pending)) | Reply::Frozen(Err(Fault::Pending)) => {
                w.stage = Stage::Unsure(None);
                w.pending = pending;
            }
            Reply::Listed(Err(fault)) | Reply::Frozen(Err(fault)) => {
                w.back();
                w.unknown |= fault == Fault::NoIdentity;
                w.trouble = Some(named(fault, &p.branch));
            }
            Reply::Stopped(trouble) => {
                // Before anything was sent; or it is still not known.
                let taking = w.is_taking();
                if pending.is_some() {
                    w.stage = Stage::Unsure(None);
                    w.pending = pending;
                } else {
                    w.back();
                    if taking {
                        w.stage = Stage::NotTaken;
                    }
                }
                let closed = !w.open && taking;
                let t = self.config.settings.locale().strings();
                let text = trouble.text_at(p.address.kind(), t);
                w.sign_in_open |= trouble.is_sign_in();
                let forgotten = trouble == Trouble::Forgotten;
                w.sign_in.other |= forgotten || trouble == Trouble::NoKeychain;
                w.trouble = Some(trouble);
                p.stale |= taking;
                if forgotten {
                    let (key, turn) = (p.address.account().to_owned(), w.turn);
                    self.online_token_gone(&key, turn);
                }
                if closed {
                    self.say(Level::Warn, text);
                }
            }
            Reply::Decided(Ok(Some(done))) => {
                self.online_arrived(None);
                self.online_say_kept(&done);
            }
            Reply::Decided(Ok(None)) => {
                w.stage = Stage::Saving;
                w.pending = None;
                self.online_look();
            }
            Reply::Decided(Err(fault)) => w.stage = Stage::Unsure(Some(fault)),
            Reply::Sent(sent, accepted) => {
                if let Some(accepted) = accepted {
                    // Known from now on: not in a field any more.
                    w.sign_in.text.clear();
                    w.sign_in.other = false;
                    self.online_accept(accepted);
                }
                self.online_answered(sent, pending);
            }
        }
    }

    /// The host answered: the window says what to do, or the status bar when
    /// it is closed.
    fn online_answered(&mut self, sent: Option<Sent>, pending: Option<String>) {
        let t = self.strings();
        let Some(p) = &mut self.online.project else {
            return;
        };
        p.stale = true;
        let w = &mut p.publishing;
        let settled = w.review.is_none();
        let sent = match sent {
            Some(Sent::Done(done)) => {
                let text = if settled { t.ol_settled } else { t.ol_done };
                let text = fill(text, &[&done.branch]);
                let quiet = w.open;
                self.online_arrived(Some(done.clone()));
                if !quiet {
                    self.say(Level::Info, text);
                    self.online_say_kept(&done);
                }
                return;
            }
            Some(Sent::Unsure(why)) => {
                w.stage = Stage::Unsure(why);
                w.review = None;
                w.pending = pending;
                if !w.open {
                    self.say(Level::Warn, t.ol_unsure.to_owned());
                }
                return;
            }
            Some(sent) => sent,
            // There was nothing to know.
            None => {
                w.stage = Stage::Saving;
                return;
            }
        };
        // Of the check, or of a publication before VYRON was closed.
        let (on, new) = match (&w.review, w.pending.take()) {
            (Some(r), _) => (r.branch().to_owned(), matches!(r.target(), Target::New(_))),
            (None, Some(name)) => {
                let new = name != p.branch;
                (name, new)
            }
            (None, None) => (p.branch.clone(), false),
        };
        w.back();
        match &sent {
            // Bringing the changes in comes first, or a new branch: the person
            // chooses.
            Sent::Moved => {}
            Sent::Gone | Sent::Protected(_) => w.on_new_branch(),
            Sent::NameTaken(taken) => {
                w.on_new_branch();
                w.branch = other_name(&on, taken);
                w.named = true;
            }
            _ => {}
        }
        w.refused_on = Some((on, new));
        if let Sent::NotSent(fault) = &sent {
            let trouble = Trouble::Fault(fault.clone());
            w.sign_in_open |= trouble.is_sign_in();
            w.trouble = Some(trouble);
        } else {
            w.refused = Some(sent);
        }
        if settled {
            // The choice is made again from what is there.
            w.stage = Stage::Saving;
        }
        if !w.open {
            self.say(Level::Warn, t.ol_settled_not.to_owned());
        }
    }

    /// Says where the commits made by hand meanwhile are, if there are.
    fn online_say_kept(&mut self, done: &Published) {
        if let Some(text) = super::words::kept_text(&done.kept, self.strings()) {
            self.say(Level::Warn, text);
        }
    }

    /// What was published is there: the project goes on from it, on its
    /// branch.
    fn online_arrived(&mut self, done: Option<Published>) {
        self.online_places();
        let dir = self.online.project.as_ref().map(|p| p.dir.clone());
        let branch = self
            .online
            .places
            .iter()
            .find(|p| Some(&p.known.dir) == dir.as_ref())
            .map(|p| p.known.branch.clone());
        let Some(p) = &mut self.online.project else {
            return;
        };
        let before = p.id();
        if let Some(branch) = branch {
            p.branch = branch;
        }
        // On a new branch, it goes on from what the other one had.
        let moved = (p.id() != before).then(|| p.folder.clone());
        p.stale = true;
        let open = p.publishing.open;
        // What was not ticked stays so.
        let (ticks, programs) = (
            std::mem::take(&mut p.publishing.ticks),
            std::mem::take(&mut p.publishing.programs),
        );
        p.publishing = Publishing {
            open: open && done.is_some(),
            stage: done.map_or(Stage::Saving, Stage::Done),
            ticks,
            programs,
            ..Publishing::default()
        };
        self.git.state.message.clear();
        self.git_refresh();
        if let Some(folder) = moved
            && self.open_root().as_ref() == Some(&folder)
        {
            self.identify_from(&folder, Some(before));
        }
    }

    /// The name of the new branch follows the message until the person types
    /// one.
    fn online_name_branch(&mut self) {
        let Some(p) = &mut self.online.project else {
            return;
        };
        let w = &mut p.publishing;
        if w.stage != Stage::Choosing
            || w.named
            || w.named_after.as_ref() == Some(&w.message)
            || w.job.is_some()
        {
            return;
        }
        // Held by a task: at the next frame.
        let Some(Ok(copy)) = p.copy.as_ref().map(|c| c.try_read()) else {
            return;
        };
        w.branch = match copy.suggested_target(&w.message) {
            Target::New(name) => name,
            Target::Current => "changes".to_owned(),
        };
        w.named_after = Some(w.message.clone());
    }

    /// Reads the differences of the file selected.
    fn online_read_file(&mut self) {
        let Some(p) = &mut self.online.project else {
            return;
        };
        let w = &mut p.publishing;
        if let Some(ended) = w.reading.as_mut().and_then(Task::poll) {
            w.reading = None;
            if let Ended::Done(shown) = ended {
                w.shown = Some(shown);
            }
        }
        if !matches!(w.stage, Stage::Choosing | Stage::Checking)
            || !w.open
            || w.reading.is_some()
            || w.job.is_some()
        {
            return;
        }
        let Some(key) = w.selected.clone() else {
            return;
        };
        if w.shown.as_ref().is_some_and(|s| s.key == key) {
            return;
        }
        let list: &[Changed] = match (key.1, &w.review) {
            (Part::Now, _) => &w.files,
            (Part::Aside(n), _) => match w.aside.iter().find(|kept| kept.number == n) {
                Some(kept) => &kept.files,
                None => return,
            },
            (Part::Frozen, Some(r)) => r.files(),
            (Part::Earlier, Some(r)) => r.earlier(),
            (Part::Past(i), Some(r)) => match r.past().get(i) {
                Some(past) => &past.files,
                None => return,
            },
            _ => return,
        };
        let Some(file) = list.iter().find(|f| f.path == key.0).cloned() else {
            return;
        };
        let Some(copy) = p.copy.clone() else {
            return;
        };
        p.publishing.reading = Some(Task::spawn(
            "vyron-online-differences",
            &self.repaint,
            move |_| {
                let what = differences(&seen(&copy), &file, key.1);
                Shown {
                    key,
                    what: Arc::new(what.unwrap_or_else(Differences::Failed)),
                }
            },
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_name_is_found_for_a_branch() {
        assert_eq!(next_name("fix"), "fix-2");
        assert_eq!(next_name("fix-2"), "fix-3");
        assert_eq!(next_name("fix-login"), "fix-login-2");
        assert_eq!(next_name("report-2026"), "report-2026-2");
        assert_eq!(next_name(""), "-2");
        assert_eq!(other_name("fix", "fix"), "fix-2");
        assert_eq!(other_name("fix/login", "fix"), "fix-login");
        assert_eq!(other_name("fix/login", "fix/login"), "fix/login-2");
        assert_eq!(other_name("fix", "fix/login"), "fix-2");
    }

    #[test]
    fn a_link_the_disk_cannot_have_is_read_in_its_file() {
        let dir = std::env::temp_dir().join(format!("vyron-ui-link-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // As Git writes it with `core.symlinks` off.
        let path = dir.join("latest");
        std::fs::write(&path, "releases/2").unwrap();
        assert_eq!(link(&path).unwrap(), "releases/2");
        assert!(link(&dir.join("none")).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
