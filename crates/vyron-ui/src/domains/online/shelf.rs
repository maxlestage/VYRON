//! The shelf of the online projects: the copies kept on this computer, how
//! large they are, what they have that is only here, and what is done with
//! them: opened, updated, given their whole history, or taken away.
//!
//! Removing is the only thing here that can lose something, and is done in
//! two steps: the copy is looked at, then the person is asked, with the list
//! of what would go. The yes does all the looking again. What refuses comes
//! first, before anything is closed.

use super::accounts::Screen;
use super::take::sides;
use super::visits::{AtRest, neovim_is_saved};
use super::words::{Trouble, list};
use super::{Accepted, OTHERS, Shared, Used, Way, kept_by, real, seen};
use crate::workbench::Workbench;
use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::Duration;
use vyron_core::CommandId;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_filesystem::ops::folder_size;
use vyron_git::online::{
    Access, Address, Agreed, Copy, Fault, Halfway, History, How, Kind, Known, Look, Progress,
    Removed, Sides, Unpublished,
};
use vyron_panel::task::{Ended, Task, Worker};
use vyron_settings::Keys;

/// The window of the projects kept here, and what is done from it.
#[derive(Default)]
pub(crate) struct Shelf {
    /// Whether it is shown. Closing it stops only what looks: the work goes
    /// on, and the status bar tells its end.
    pub open: bool,
    /// The copies.
    pub rows: Vec<Row>,
    /// The one whose details are shown.
    pub chosen: Option<PathBuf>,
    /// The person is asked whether this one is to go, and this with it.
    pub asked: Option<(PathBuf, Agreed)>,
    /// What the window is about changed: the list, or the answer that changes
    /// nothing, takes the keyboard.
    pub focus: bool,
    /// How far the list is scrolled.
    pub scroll: f32,
    /// How the last thing asked ended, when it went well: the status bar can
    /// be behind the window.
    pub said: Option<String>,
    /// The copies this window has text typed for that is not on the disk.
    typed: HashSet<PathBuf>,
    /// The mark of the documents it was found from: the disk is only read
    /// when they change.
    typed_in: u64,
    /// What looks at the copies, one after the other.
    examining: Option<Task<(), (PathBuf, Seen)>>,
    /// What is being done to one of them. One at a time.
    acting: Option<Acting>,
}

/// A copy on the shelf.
pub(crate) struct Row {
    /// Its folder: what it is known by, and never shown.
    pub dir: PathBuf,
    /// What it is, or why VYRON cannot use it: then it is left alone.
    pub known: Result<Known, Fault>,
    /// Its size, once measured.
    pub size: Option<Size>,
    /// What it holds, once looked at, or why that is not known.
    pub work: Option<Result<Work, Trouble>>,
    /// What is typed for it and is not on the disk: kept from a window that
    /// was closed, or in Neovim.
    unsaved: Option<Trouble>,
    /// Why the last thing asked of it was not done.
    pub trouble: Option<Trouble>,
    /// To be looked at, or again.
    stale: bool,
}

impl Row {
    /// One not looked at yet.
    fn new(dir: PathBuf, known: Result<Known, Fault>) -> Row {
        Row {
            dir,
            known,
            size: None,
            work: None,
            unsaved: None,
            trouble: None,
            stale: true,
        }
    }

    /// The software of its host: some faults are told in its own words.
    pub fn kind(&self) -> Kind {
        let known = self.known.as_ref();
        known.map_or(Kind::Other, |known| known.address.kind())
    }

    /// Whether only some of its files are on this computer.
    pub fn is_light(&self) -> bool {
        self.known.as_ref().is_ok_and(|known| known.light)
    }

    /// To be looked at again. What was found is not shown meanwhile: it could
    /// be false by now, and the person decides by it.
    fn again(&mut self) {
        self.size = None;
        self.work = None;
        self.unsaved = None;
        self.stale = true;
    }
}

/// How much of the disk a copy takes, in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Size {
    /// The files of the project.
    pub files: u64,
    /// What Git keeps of it.
    pub git: u64,
}

impl Size {
    /// Both.
    pub fn total(self) -> u64 {
        self.files + self.git
    }
}

/// What a copy holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Work {
    /// What is only here.
    pub unpublished: Unpublished,
    /// Whether all its past commits are here.
    pub history: bool,
}

/// What the look at a copy finds, as it goes.
enum Seen {
    Size(Size),
    /// The last of each copy; no work when the window knows it otherwise.
    Work {
        work: Option<Box<Result<Work, Trouble>>>,
        unsaved: Option<Trouble>,
    },
}

/// What is done to a copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Doing {
    /// Looking whether something would be lost, before the person is asked.
    Checking,
    /// Taking it away.
    Removing,
    /// Bringing in what is new online.
    Updating,
    /// Bringing its past commits.
    History,
}

/// Something done to a copy.
pub(crate) struct Acting {
    /// Its folder.
    pub dir: PathBuf,
    /// The same, as the system names it.
    folder: PathBuf,
    /// The name of the project.
    name: String,
    pub what: Doing,
    /// Where it is.
    pub progress: Option<Progress>,
    /// The number of the task, to sign in.
    turn: u64,
    /// The key of its token.
    key: String,
    job: Task<Reply, Progress>,
}

impl Acting {
    /// Whether it can be stopped: a removal is over in a moment, or in the
    /// hands of the system.
    pub fn can_stop(&self) -> bool {
        matches!(self.what, Doing::Updating | Doing::History)
    }

    /// Whether it was asked to stop.
    pub fn stopping(&self) -> bool {
        self.job.stopping()
    }
}

/// What a task gives.
struct Reply {
    done: Result<Done, Trouble>,
    accepted: Option<Accepted>,
}

impl Reply {
    fn of(done: Result<Done, Trouble>) -> Reply {
        let accepted = None;
        Reply { done, accepted }
    }
}

enum Done {
    /// Nothing keeps it here: what would go with it.
    Free(Agreed),
    Removed(Removed),
    /// It already had the latest version.
    Latest,
    Updated {
        /// The files others moved to where nothing was downloaded.
        now_away: Vec<PathBuf>,
        /// The large files with a new content to download.
        to_download: Vec<PathBuf>,
    },
    /// Some of it is for the person to settle: the project is opened on it.
    ToSettle,
    Brought(History),
}

/// The past commits of the project open, being brought.
pub(crate) struct Bringing {
    /// Where it is.
    pub progress: Option<Progress>,
    turn: u64,
    job: Task<Reply, Progress>,
}

impl Bringing {
    /// Whether it was asked to stop.
    pub fn stopping(&self) -> bool {
        self.job.stopping()
    }
}

impl Shelf {
    /// Whether something is done, or looked at.
    pub fn is_busy(&self) -> bool {
        self.examining.is_some() || self.acting.is_some()
    }

    /// What is being done, if anything.
    pub fn acting(&self) -> Option<&Acting> {
        self.acting.as_ref()
    }

    /// The text typed for a copy that is not on the disk, if any: in this
    /// window, in Neovim, or kept from a window that was closed.
    pub fn unsaved<'a>(&self, row: &'a Row) -> Option<&'a Trouble> {
        let typed = self.typed.contains(&row.dir);
        typed.then_some(&Trouble::Open).or(row.unsaved.as_ref())
    }

    /// Whether the person sees what is said of this copy.
    fn shows(&self, dir: &Path) -> bool {
        self.open && self.chosen.as_deref() == Some(dir)
    }

    /// Whether this copy is being updated.
    pub(super) fn is_updating(&self, dir: &Path) -> bool {
        let acting = self.acting.as_ref();
        acting.is_some_and(|a| a.dir == dir && a.what == Doing::Updating)
    }

    /// Whether a copy is being taken away.
    pub(super) fn is_removing(&self) -> bool {
        let acting = self.acting.as_ref();
        acting.is_some_and(|a| a.what == Doing::Removing)
    }

    /// Whether something is being done to this copy.
    pub fn is_at(&self, dir: &Path) -> bool {
        self.acting.as_ref().is_some_and(|a| a.dir == dir)
    }

    /// The copy this window must not be in: it is being taken away, or its
    /// files change.
    pub(super) fn leaving(&self) -> Option<&Path> {
        let acting = self.acting.as_ref()?;
        matches!(acting.what, Doing::Removing | Doing::Updating).then_some(&acting.dir)
    }

    /// Stops looking at the copies: the person wants something done.
    pub(super) fn rest(&mut self) {
        self.examining = None;
    }

    /// The row of a copy.
    pub fn row(&self, dir: &Path) -> Option<&Row> {
        self.rows.iter().find(|r| r.dir == dir)
    }

    fn row_mut(&mut self, dir: &Path) -> Option<&mut Row> {
        self.rows.iter_mut().find(|r| r.dir == dir)
    }

    /// The size of all the copies measured, and how many of them.
    pub fn total(&self) -> (usize, u64) {
        let sizes = self.rows.iter().filter_map(|r| r.size);
        sizes.fold((0, 0), |(n, all), size| (n + 1, all + size.total()))
    }
}

/// A copy to be looked at.
struct ToSee {
    at: AtRest,
    /// The folder of its files; none when VYRON cannot use it.
    files: Option<PathBuf>,
    /// What it holds is asked too, and not its size alone.
    work: bool,
    /// An update of it was cut: opening it would write the rest.
    halfway: bool,
    /// What Neovim has not saved in it.
    neovim: Option<vyron_nvim::Unsaved>,
}

/// The size of a copy. What is beside the opened folder is not in the
/// project: it is counted with Git.
fn measure(it: &ToSee, w: &Worker<(PathBuf, Seen)>) -> Size {
    let dir = &it.at.dir;
    let files = it.files.as_ref().filter(|f| f.starts_with(dir));
    let mut size = Size { files: 0, git: 0 };
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        let of = match entry.metadata() {
            Ok(meta) if meta.is_dir() => folder_size(&path, w.stop_flag()),
            Ok(meta) => meta.len(),
            Err(_) => 0,
        };
        if files.is_none_or(|files| *files == path) {
            size.files += of;
        } else {
            size.git += of;
        }
    }
    size
}

/// The place on the host, and how to sign in there, for a task.
pub(super) struct Host {
    address: Address,
    way: Way,
    keys: Keys,
}

impl Host {
    pub(super) fn access(self) -> Result<(Address, Access, Used), Trouble> {
        let (access, used) = self.way.access(&self.address, &self.keys)?;
        Ok((self.address, access, used))
    }
}

/// Updates a copy that is not open, when it is a simple thing to do. `neovim`
/// is what it has not saved there.
fn update(
    at: &AtRest,
    neovim: Option<vyron_nvim::Unsaved>,
    host: Host,
    sides: &Sides,
    turn: u64,
    w: &Worker<Progress>,
) -> Reply {
    if !neovim_is_saved(neovim) {
        return Reply::of(Err(Trouble::Decide));
    }
    // Its files change behind the back of whoever is in it.
    let alone = match at.alone() {
        Ok(alone) => alone,
        Err(trouble) => return Reply::of(Err(trouble)),
    };
    let mut accepted = None;
    let work = || -> Result<Done, Trouble> {
        let (_noted, mut copy) = at.resume(&|| w.stopped())?;
        if copy.halfway().is_some() || at.kept().is_some() || !copy.unpublished()?.is_empty() {
            return Err(Trouble::Decide);
        }
        let on = &mut |p| {
            w.send(p);
            !w.stopped()
        };
        let (address, access, used) = host.access()?;
        let found = copy.look(None, &access, on)?;
        accepted = Some(Accepted::new(&address, turn, used));
        let incoming = match found {
            Look::Nothing => return Ok(Done::Latest),
            Look::New(incoming) if incoming.how == How::Follows => incoming,
            Look::New(_) | Look::Gone => return Err(Trouble::Decide),
        };
        match copy.take(incoming, sides, on) {
            Ok(taken) if taken.clashes.is_empty() => Ok(Done::Updated {
                now_away: taken.now_away,
                to_download: taken.to_download,
            }),
            Ok(_) => Ok(Done::ToSettle),
            Err(_) if copy.halfway().is_some() => Ok(Done::ToSettle),
            Err(fault) => Err(fault.into()),
        }
    };
    let done = work();
    drop(alone);
    Reply { done, accepted }
}

/// Brings the past commits of a copy.
fn bring(copy: &Copy, host: Host, turn: u64, w: &Worker<Progress>) -> Reply {
    let work = || -> Result<(History, Accepted), Trouble> {
        let (address, access, used) = host.access()?;
        let history = copy.bring_history(&access, &mut |p| {
            w.send(p);
            !w.stopped()
        })?;
        Ok((history, Accepted::new(&address, turn, used)))
    };
    match work() {
        Ok((history, accepted)) => Reply {
            done: Ok(Done::Brought(history)),
            accepted: Some(accepted),
        },
        Err(trouble) => Reply::of(Err(trouble)),
    }
}

impl Workbench {
    // ── The window ──────────────────────────────────────────────────────

    /// Shows the projects kept here, this one chosen; or the one open.
    pub(crate) fn online_shelf(&mut self, chosen: Option<PathBuf>) {
        let open = self.online.project.as_ref().map(|p| p.dir.clone());
        let shelf = &mut self.online.shelf;
        shelf.open = true;
        shelf.asked = None;
        shelf.said = None;
        shelf.focus = true;
        shelf.chosen = chosen.or(open);
        for row in &mut shelf.rows {
            row.trouble = None;
        }
        // What waited was asked another time.
        if let Some(p) = &mut self.online.project
            && p.bringing.is_none()
        {
            p.then = None;
        }
        self.online_shelf_refresh();
    }

    /// Closes it.
    pub(crate) fn online_shelf_close(&mut self) {
        let shelf = &mut self.online.shelf;
        shelf.open = false;
        shelf.asked = None;
        shelf.said = None;
        shelf.rest();
        // What waited for the history was asked from there.
        if let Some(p) = &mut self.online.project {
            p.then = None;
        }
    }

    /// Reads again which copies are here, and looks at each.
    pub(crate) fn online_shelf_refresh(&mut self) {
        self.online_shelf_list();
        let shelf = &mut self.online.shelf;
        let at_work = shelf.acting.as_ref().map(|a| a.dir.clone());
        for row in &mut shelf.rows {
            // One being worked on is looked at after.
            if at_work.as_ref() != Some(&row.dir) {
                row.again();
            }
        }
        // The window looks at the project open by itself, and further while
        // this is shown.
        if let Some(p) = &mut self.online.project {
            // One that began before would tell what was.
            p.looking = None;
            p.whole = None;
            p.stale = true;
        }
        self.online_examine();
    }

    /// Reads again which copies are here. What is known of those that were
    /// stays.
    fn online_shelf_list(&mut self) {
        let Some(root) = self.paths.as_ref().map(|p| p.online.clone()) else {
            return;
        };
        self.online_places();
        // Those this window is taking away have another name for a moment:
        // they are shown by their own until it is over.
        let own: Vec<PathBuf> = self.online_leaving().map(Path::to_path_buf).collect();
        let places = &self.online.places;
        let shelf = &mut self.online.shelf;
        shelf.rest();
        let chosen = shelf.chosen.as_ref();
        let at = chosen.and_then(|dir| shelf.rows.iter().position(|r| r.dir == *dir));
        let mut before: HashMap<PathBuf, Row> = std::mem::take(&mut shelf.rows)
            .into_iter()
            .map(|row| (row.dir.clone(), row))
            .collect();
        for on_disk in Copy::found(&root) {
            let dir = on_disk.dir;
            let known = match on_disk.state {
                Err(Fault::LeftAside(_)) if own.contains(&dir.with_extension("")) => continue,
                // Another window is taking it away: it was not left there.
                Err(Fault::LeftAside(_)) if Copy::is_in_use(&dir) => Err(Fault::InUse),
                state => state,
            };
            shelf.rows.push(match before.remove(&dir) {
                Some(mut row) => {
                    if row.known != known {
                        row.known = known;
                        row.again();
                    }
                    row
                }
                None => Row::new(dir, known),
            });
        }
        for dir in own {
            if shelf.row(&dir).is_none() {
                let place = places.iter().find(|p| p.known.dir == dir);
                let new = || Some(Row::new(dir.clone(), Ok(place?.known.clone())));
                shelf.rows.extend(before.remove(&dir).or_else(new));
            }
        }
        shelf.rows.sort_by(|a, b| a.dir.cmp(&b.dir));
        let here = |dir: &PathBuf| shelf.rows.iter().any(|r| r.dir == *dir);
        if !shelf.chosen.as_ref().is_some_and(here) {
            // The one that took its place under the eyes.
            let next = at.and_then(|i| shelf.rows.get(i).or(shelf.rows.last()));
            let next = next.or(shelf.rows.first());
            shelf.chosen = next.map(|r| r.dir.clone());
        }
        let asked = shelf.asked.as_ref().map(|(dir, _)| dir);
        if asked != shelf.chosen.as_ref() {
            shelf.asked = None;
        }
    }

    /// Something was done to this copy, that may be gone, or not there under
    /// the same name: all is read again of it, whatever the end was.
    pub(super) fn online_shelf_again(&mut self, dir: &Path) {
        self.online_shelf_list();
        if let Some(row) = self.online.shelf.row_mut(dir) {
            row.again();
        }
        if let Some(p) = self.online.project.as_mut().filter(|p| p.dir == dir) {
            p.whole = None;
            p.stale = true;
        }
    }

    /// The person does not want the project to go after all.
    pub(crate) fn online_remove_cancel(&mut self) {
        self.online.shelf.asked = None;
        self.online.shelf.focus = true;
    }

    /// Looks at the copies that were not, one after the other. What is done
    /// to one of them does not keep the others from being looked at.
    fn online_examine(&mut self) {
        let project = self.online.project.as_ref();
        let shelf = &self.online.shelf;
        let is_stale = |row: &&Row| row.stale && !shelf.is_at(&row.dir);
        if !shelf.open || shelf.examining.is_some() || !shelf.rows.iter().any(|r| is_stale(&r)) {
            return;
        }
        // Neovim is asked only of those it has files of.
        let in_neovim: HashSet<PathBuf> = self
            .nvim_files()
            .filter_map(|path| self.online_copy_of(path))
            .collect();
        let left: Vec<ToSee> = shelf
            .rows
            .iter()
            .filter(is_stale)
            .map(|row| ToSee {
                at: self.online_at_rest(&row.dir),
                files: row.known.as_ref().ok().map(|k| k.folder.clone()),
                // The window looks at the project open by itself.
                work: row.known.is_ok() && project.is_none_or(|p| p.dir != row.dir),
                halfway: row.known.as_ref().is_ok_and(|k| k.halfway),
                neovim: in_neovim
                    .contains(&row.dir)
                    .then(|| self.nvim_unsaved(&real(&row.dir), false))
                    .flatten(),
            })
            .collect();
        let work = move |w: &Worker<(PathBuf, Seen)>| {
            let look = |at: &AtRest| -> Result<Work, Trouble> {
                // Only looked at: the person may be using it.
                let (_noted, copy) = at.peek(Duration::ZERO, &|| w.stopped())?;
                Ok(Work {
                    unpublished: copy.all_unpublished()?,
                    history: copy.has_history()?,
                })
            };
            for mut it in left {
                let size = measure(&it, w);
                if w.stopped() {
                    return;
                }
                let dir = it.at.dir.clone();
                w.send((dir.clone(), Seen::Size(size)));
                let work = it.work.then(|| match it.halfway {
                    true => Err(Fault::Halfway(Halfway::Unfinished).into()),
                    false => look(&it.at),
                });
                let kept = it.files.is_some().then(|| it.at.kept()).flatten();
                let neovim = it.neovim.take();
                let unsaved = kept.or_else(|| {
                    // No answer is not an answer: it is told as unsaved.
                    (!neovim_is_saved(neovim)).then_some(Trouble::Open)
                });
                if w.stopped() {
                    return;
                }
                let work = work.map(Box::new);
                w.send((dir, Seen::Work { work, unsaved }));
            }
        };
        self.online.shelf.examining = Some(Task::spawn("vyron-online-shelf", &self.repaint, work));
    }

    /// Which copies this window has text typed for, while it is shown.
    fn online_typed(&mut self) {
        if !self.online.shelf.open {
            return;
        }
        let documents = self.docs.iter().filter(|d| d.is_dirty());
        let paths: Vec<&Path> = documents
            .filter_map(|d| d.path.as_deref())
            .chain(self.guard.unsaved.keys().map(PathBuf::as_path))
            .collect();
        let mut mark = DefaultHasher::new();
        paths.hash(&mut mark);
        self.online.places.len().hash(&mut mark);
        let mark = mark.finish();
        if mark == self.online.shelf.typed_in {
            return;
        }
        let typed = paths.into_iter().filter_map(|p| self.online_copy_of(p));
        let typed = typed.collect();
        let shelf = &mut self.online.shelf;
        shelf.typed = typed;
        shelf.typed_in = mark;
    }

    // ── What the person asks ────────────────────────────────────────────

    /// The copy to do something to, as it is now; none, and why in its row,
    /// when it cannot be done.
    fn online_shelf_ready(&mut self, dir: &Path) -> Option<Known> {
        if self.online.shelf.acting.is_some() {
            return None;
        }
        self.online_places();
        let shelf = &mut self.online.shelf;
        shelf.rest();
        shelf.asked = None;
        shelf.said = None;
        if let Some(row) = shelf.row_mut(dir) {
            row.trouble = None;
        }
        if self.online_shelf_gone(dir) {
            return None;
        }
        let mut places = self.online.places.iter().map(|p| &p.known);
        let Some(known) = places.find(|k| k.dir == dir).cloned() else {
            self.online_shelf_refuse(dir, Fault::Gone.into());
            return None;
        };
        if known.halfway {
            // Going on with it writes files: the project is to be opened.
            self.online_shelf_refuse(dir, Fault::Halfway(Halfway::Unfinished).into());
            return None;
        }
        Some(known)
    }

    /// Whether another window took this copy away since the list was read:
    /// then it says so, and the list is read again.
    fn online_shelf_gone(&mut self, dir: &Path) -> bool {
        if dir.exists() || self.online_leaving().any(|own| own == dir) {
            return false;
        }
        let t = self.strings();
        let name = self.online_name_of(dir);
        self.online_shelf_list();
        if Copy::is_in_use(dir) {
            // It can still come back.
            let text = Trouble::OtherWindow.text(t);
            let text = name.map_or(text.clone(), |name| fill(t.oh_about, &[&name, &text]));
            self.online_shelf_tell(text);
        } else if let Some(name) = name {
            self.online_shelf_tell(fill(t.oh_removed, &[&name]));
        } else {
            self.online_shelf_tell(Trouble::from(Fault::Gone).text(t));
        }
        true
    }

    /// The name of a project the person knows it by.
    fn online_name_of(&self, dir: &Path) -> Option<String> {
        let row = self.online.shelf.row(dir);
        let known = row.and_then(|row| row.known.as_ref().ok());
        let mut places = self.online.places.iter().map(|p| &p.known);
        let known = known.or_else(|| places.find(|k| k.dir == dir));
        known.map(|k| k.address.full_name())
    }

    /// Says how something ended: in the window, and in the status bar, that a
    /// small window hides.
    fn online_shelf_tell(&mut self, text: String) {
        let shelf = &mut self.online.shelf;
        if shelf.open {
            shelf.said = Some(text.clone());
        }
        self.say(Level::Info, text);
    }

    /// Says why something was not done: in its row, and in the status bar
    /// when the person does not see it there.
    fn online_shelf_refuse(&mut self, dir: &Path, trouble: Trouble) {
        let t = self.strings();
        let over = self.online.opening.open;
        let shelf = &mut self.online.shelf;
        let kind = shelf.row(dir).map_or(Kind::Other, Row::kind);
        let mut text = trouble.text_at(kind, t);
        let mut shown = false;
        if let Some(row) = shelf.row_mut(dir) {
            row.trouble = Some(trouble);
            shown = shelf.shows(dir) && !over;
        }
        if shown {
            return;
        }
        // It may be of another project than the one under the eyes.
        let open = self.online.project.as_ref().is_some_and(|p| p.dir == dir);
        if let Some(name) = self.online_name_of(dir).filter(|_| !open) {
            text = fill(t.oh_about, &[&name, &text]);
        }
        self.say(Level::Warn, text);
    }

    /// Does something to a copy, in a task.
    fn online_act(
        &mut self,
        known: &Known,
        what: Doing,
        turn: u64,
        work: impl FnOnce(&Worker<Progress>) -> Reply + Send + 'static,
    ) {
        self.online.shelf.acting = Some(Acting {
            dir: known.dir.clone(),
            folder: real(&known.dir),
            name: known.address.full_name(),
            what,
            progress: None,
            turn,
            key: known.address.account().to_owned(),
            job: Task::spawn("vyron-online-act", &self.repaint, work),
        });
        // It may have to leave this one.
        self.online_visits();
    }

    /// How to sign in to the host of a project, without asking.
    pub(super) fn online_host_of(&self, address: &Address) -> Host {
        Host {
            address: address.clone(),
            way: self.online.usual_way(address.account(), &self.state),
            keys: self.config.keys.clone(),
        }
    }

    /// Opens the project.
    pub(crate) fn online_shelf_open(&mut self, dir: &Path) {
        if self.online.shelf.is_at(dir) {
            self.online_shelf_refuse(dir, Trouble::Busy);
            return;
        }
        // Before the window is closed: it says it.
        if self.online_shelf_gone(dir) {
            return;
        }
        self.online_shelf_close();
        self.online_go_to(dir);
    }

    /// Opens the project, and brings in what is new once it is held: what the
    /// person has to decide of is asked there.
    pub(crate) fn online_shelf_open_update(&mut self, dir: &Path) {
        self.online_shelf_open(dir);
        if self.online.project.as_ref().is_some_and(|p| p.dir == dir) {
            self.online_take(true);
        }
    }

    /// Asks the person who they are for the host of this project, where a
    /// token is given: the same one serves here after.
    pub(crate) fn online_shelf_sign_in(&mut self, dir: &Path) {
        let known = self.online.shelf.row(dir);
        let Some(Ok(known)) = known.map(|row| &row.known) else {
            return;
        };
        let address = known.address.clone();
        self.online_give_token(&address);
    }

    /// Asks for a token for the host of a project.
    pub(super) fn online_give_token(&mut self, address: &Address) {
        if self.online.opening.working() {
            // It says what it does.
            self.online.opening.open = true;
            return;
        }
        self.run(CommandId::OpenOnlineProject);
        self.online.accounts.show(Screen::Address);
        let known = self.online.known_token(address.account(), &self.state);
        let mut sign_in = std::mem::take(&mut self.online.opening.sign_in);
        sign_in.follow(address, &self.online, &self.state);
        sign_in.token = !address.is_ssh();
        // The one VYRON has did not do.
        sign_in.other = known.is_some();
        let opening = &mut self.online.opening;
        opening.changed();
        opening.address = address.url().to_owned();
        opening.kind = Some(address.kind());
        opening.sign_in = sign_in;
    }

    /// Brings in what is new online, if that asks nothing of the person.
    pub(crate) fn online_update(&mut self, dir: &Path) {
        if self.online.project.as_ref().is_some_and(|p| p.dir == dir) {
            // The project open has its own window for it.
            self.online_shelf_close();
            self.online_take(false);
            return;
        }
        let Some(known) = self.online_shelf_ready(dir) else {
            return;
        };
        if self.online_is_in(dir) {
            self.online_shelf_refuse(dir, Trouble::Decide);
            return;
        }
        if self.online_writes_in(dir) {
            self.online_shelf_refuse(dir, Trouble::Busy);
            return;
        }
        // Its last document can have been closed a moment ago.
        self.online.visits.let_go(dir);
        let at = self.online_at_rest(dir);
        let neovim = self.nvim_unsaved(&real(dir), false);
        let host = self.online_host_of(&known.address);
        let sides = sides(self.strings());
        let turn = self.online_turn();
        self.online_act(&known, Doing::Updating, turn, move |w| {
            update(&at, neovim, host, &sides, turn, w)
        });
    }

    /// Looks whether something would be lost with this copy, then asks the
    /// person. Nothing is closed, nor changed.
    pub(crate) fn online_remove_ask(&mut self, dir: &Path) {
        let Some(known) = self.online_shelf_ready(dir) else {
            return;
        };
        if let Some(trouble) = self.online_keeps(dir) {
            self.online_shelf_refuse(dir, trouble);
            return;
        }
        let at = self.online_at_rest(dir);
        let unsaved = self.nvim_unsaved(&real(dir), false);
        let project = self.online.project.as_ref().filter(|p| p.dir == dir);
        let open: Option<Shared> = project.and_then(|p| p.copy());
        self.online_act(&known, Doing::Checking, 0, move |w| {
            let look = || -> Result<Done, Trouble> {
                if !neovim_is_saved(unsaved) {
                    return Err(Trouble::Open);
                }
                let work = match open {
                    Some(copy) => seen(&copy).all_unpublished()?,
                    None => at.peek(OTHERS, &|| w.stopped())?.1.all_unpublished()?,
                };
                match kept_by(&work) {
                    Some(trouble) => Err(trouble),
                    None => Ok(Done::Free(Agreed {
                        ignored: work.ignored,
                        apart: work.apart,
                    })),
                }
            };
            Reply::of(look())
        });
    }

    /// The person said yes: takes the copy away, unless something changed
    /// since the question.
    pub(crate) fn online_remove(&mut self) {
        self.online_remove_with(|path| {
            vyron_filesystem::ops::to_trash(path).map_err(|e| e.to_string())
        });
    }

    fn online_remove_with(
        &mut self,
        mut trash: impl FnMut(&Path) -> Result<(), String> + Send + 'static,
    ) {
        let Some((dir, agreed)) = self.online.shelf.asked.take() else {
            return;
        };
        let Some(known) = self.online_shelf_ready(&dir) else {
            return;
        };
        let project = self.online.project.as_ref();
        let project = project.filter(|p| p.dir == dir && !p.stale && p.looking.is_none());
        let work = project.and_then(|p| kept_by(p.unpublished.as_ref()?));
        if let Some(trouble) = work.or_else(|| self.online_keeps(&dir)) {
            self.online_shelf_refuse(&dir, trouble);
            return;
        }
        let at = self.online_at_rest(&dir);
        let unsaved = self.online_vacate(&dir);
        self.online_act(&known, Doing::Removing, 0, move |w| {
            if !neovim_is_saved(unsaved) {
                return Reply::of(Err(Trouble::Open));
            }
            let stopped = || w.stopped();
            let removed = at.take_away(Some(&agreed), false, &stopped, &mut trash);
            Reply::of(removed.map(Done::Removed))
        });
    }

    /// Brings all the past commits of a project; `then` is what the person
    /// wanted them for, and runs once they are here if the project is open.
    pub(crate) fn online_bring_history(&mut self, dir: &Path, then: Option<CommandId>) {
        if self.online.project.as_ref().is_some_and(|p| p.dir == dir) {
            self.online_bring_here(then);
            return;
        }
        let Some(known) = self.online_shelf_ready(dir) else {
            return;
        };
        let at = self.online_at_rest(dir);
        let host = self.online_host_of(&known.address);
        let turn = self.online_turn();
        self.online_act(&known, Doing::History, turn, move |w| {
            match at.resume(&|| w.stopped()) {
                Ok((_noted, copy)) => bring(&copy, host, turn, w),
                Err(trouble) => Reply::of(Err(trouble)),
            }
        });
    }

    /// The same, for the project open: it stays open, and its files can be
    /// changed meanwhile.
    fn online_bring_here(&mut self, then: Option<CommandId>) {
        let t = self.strings();
        let Some(p) = &mut self.online.project else {
            return;
        };
        if p.bringing.is_some() {
            p.then = then.or(p.then);
            self.say(Level::Info, t.oh_past_working.to_owned());
            return;
        }
        let (dir, address) = (p.dir.clone(), p.address.clone());
        if p.publishing.is_busy() || p.parts.is_downloading() {
            self.online_shelf_refuse(&dir, Trouble::Busy);
            return;
        }
        let Some(copy) = p.copy() else {
            // Tried again if it was not possible: that can be over.
            self.say(Level::Info, t.ol_not_ready.to_owned());
            self.online_hold();
            return;
        };
        // The one that waits already was asked before the history was.
        p.then = then.or(p.then);
        if let Some(row) = self.online.shelf.row_mut(&dir) {
            row.trouble = None;
        }
        let host = self.online_host_of(&address);
        let turn = self.online_turn();
        // It ends a moment after the project is closed.
        let noted = self.online.ours.note(&dir);
        let work = move |w: &Worker<Progress>| {
            let _noted = noted;
            bring(&seen(&copy), host, turn, w)
        };
        let job = Task::spawn("vyron-online-history", &self.repaint, work);
        if let Some(p) = &mut self.online.project {
            p.bringing = Some(Bringing {
                progress: None,
                turn,
                job,
            });
        }
    }

    /// Why the history of the project open cannot be read yet, if it cannot.
    pub(crate) fn online_lacks_history(&self) -> Option<String> {
        let t = self.strings();
        let p = self.online.project.as_ref()?;
        Some(match (p.history, &p.trouble) {
            _ if p.bringing.is_some() => t.oh_past_working.to_owned(),
            (Some(true), _) if !self.is_restricted() => return None,
            // Git reads nothing in it: the command would say there is none.
            (Some(true), _) => t.oh_trust.to_owned(),
            (Some(false), _) => t.oh_needs.to_owned(),
            // Asked from the list, before the project was opened.
            (None, None) if self.online.shelf.is_at(&p.dir) => t.oh_past_working.to_owned(),
            (None, None) => t.oh_looking.to_owned(),
            // Waiting would not help.
            (None, Some(Trouble::Fault(Fault::InUse))) => Trouble::OtherWindow.text(t),
            (None, Some(trouble)) => trouble.text_at(p.address.kind(), t),
        })
    }

    /// Whether it is not known yet if the history of the project open is here.
    pub(crate) fn online_looks_for_history(&self) -> bool {
        let project = self.online.project.as_ref();
        // Looked at once, it can still not be known.
        let looks = |p: &super::Project| {
            p.history.is_none() && p.trouble.is_none() && p.unpublished.is_none()
        };
        project.is_some_and(looks)
    }

    /// Whether a command cannot read the history of the project open yet, and
    /// says why: it runs once the history is here, if the person brings it.
    pub(crate) fn online_needs_history(&mut self, command: CommandId) -> bool {
        let Some(why) = self.online_lacks_history() else {
            return false;
        };
        if let Some(p) = &mut self.online.project {
            let absent = p.history == Some(false);
            if absent && p.bringing.is_none() {
                let dir = p.dir.clone();
                self.online_shelf(Some(dir));
            }
            if let Some(p) = &mut self.online.project
                && (absent || p.bringing.is_some())
            {
                p.then = Some(command);
            }
        }
        self.say(Level::Warn, why);
        true
    }

    /// Whether some files of the project open are only online, for what reads
    /// them all: without them it would tell of a project that is not this one.
    /// It says why.
    pub(crate) fn online_needs_files(&mut self) -> bool {
        let light = self.online.project.as_ref().is_some_and(|p| p.light);
        if light {
            // What to do about it is there.
            self.online_folders();
            if let Some(p) = &mut self.online.project {
                p.choosing_mut().needs_all = true;
            }
            let t = self.strings();
            self.say(Level::Warn, t.oa_needs_all.to_owned());
        }
        light
    }

    /// Whether a command waits for the history of this project.
    pub(crate) fn online_waits(&self, dir: &Path) -> bool {
        let project = self.online.project.as_ref().filter(|p| p.dir == dir);
        project.is_some_and(|p| p.then.is_some())
    }

    /// Asks the past commits of the project open to stop coming.
    pub(crate) fn online_stop_history(&mut self) {
        if let Some(dir) = self.online.project.as_ref().map(|p| p.dir.clone()) {
            self.online_shelf_stop(&dir);
        }
    }

    /// Asks what is done to this copy to stop.
    pub(crate) fn online_shelf_stop(&mut self, dir: &Path) {
        let acting = self.online.shelf.acting.as_ref();
        if let Some(acting) = acting.filter(|a| a.dir == dir && a.can_stop()) {
            acting.job.stop();
        }
        if let Some(p) = self.online.project.as_mut().filter(|p| p.dir == dir) {
            if let Some(bringing) = &p.bringing {
                bringing.job.stop();
            }
            p.then = None;
        }
    }

    // ── What the tasks give ─────────────────────────────────────────────

    /// Takes what the tasks found, and starts what waits.
    pub(super) fn online_shelf_poll(&mut self) {
        self.online_examined();
        self.online_acted();
        self.online_brought();
        self.online_shelf_follow();
        self.online_typed();
        self.online_examine();
    }

    fn online_examined(&mut self) {
        let shelf = &mut self.online.shelf;
        let Some(task) = &mut shelf.examining else {
            return;
        };
        // Before the items: all of them are there once it ended.
        let ended = task.poll();
        for (dir, seen) in task.items() {
            let Some(row) = shelf.rows.iter_mut().find(|r| r.dir == dir) else {
                continue;
            };
            match seen {
                Seen::Size(size) => row.size = Some(size),
                Seen::Work { work, unsaved } => {
                    row.stale = false;
                    // What this window kept aside since the look began is not
                    // of another one.
                    let mine = shelf.typed.contains(&dir);
                    let other = |t: &Trouble| *t == Trouble::OtherWindow;
                    row.unsaved = unsaved.filter(|t| !(mine && other(t)));
                    row.work = work.map(|work| *work).or(row.work.take());
                }
            }
        }
        if let Some(ended) = ended {
            shelf.examining = None;
            if matches!(ended, Ended::Lost) {
                // Not tried again and again.
                for row in shelf.rows.iter_mut().filter(|r| r.stale) {
                    row.stale = false;
                    row.work = Some(Err(Trouble::Lost));
                }
            }
        }
    }

    /// What the window knows of the project open is what its row shows.
    fn online_shelf_follow(&mut self) {
        let Some(p) = self.online.project.as_ref() else {
            return;
        };
        let shelf = &mut self.online.shelf;
        let Some(row) = shelf.row_mut(&p.dir) else {
            return;
        };
        // Only copied when it changed: this is done at each image.
        match (&p.trouble, &p.unpublished, p.history) {
            (Some(trouble), ..) => {
                let trouble = match trouble {
                    Trouble::Fault(Fault::InUse) => &Trouble::OtherWindow,
                    trouble => trouble,
                };
                if !matches!(&row.work, Some(Err(t)) if t == trouble) {
                    row.work = Some(Err(trouble.clone()));
                }
            }
            // Not all of it was read: this would say more than is known.
            _ if p.whole.is_none() => row.work = None,
            _ if let Some(Err(fault)) = &p.whole => {
                let same = |t: &Trouble| matches!(t, Trouble::Fault(f) if f == fault);
                if !matches!(&row.work, Some(Err(t)) if same(t)) {
                    row.work = Some(Err(fault.clone().into()));
                }
            }
            (None, Some(unpublished), Some(history)) => {
                let same = |w: &Work| w.history == history && w.unpublished == *unpublished;
                if !matches!(&row.work, Some(Ok(work)) if same(work)) {
                    row.work = Some(Ok(Work {
                        unpublished: unpublished.clone(),
                        history,
                    }));
                }
            }
            _ => {}
        }
    }

    fn online_acted(&mut self) {
        let Some(acting) = &mut self.online.shelf.acting else {
            return;
        };
        if let Some(p) = acting.job.items().pop() {
            acting.progress = Some(p);
        }
        let Some(ended) = acting.job.poll() else {
            return;
        };
        let Some(acting) = self.online.shelf.acting.take() else {
            return;
        };
        let reply = match ended {
            Ended::Done(reply) => reply,
            Ended::Lost => Reply::of(Err(Trouble::Lost)),
        };
        let dir = acting.dir;
        // The buttons were out of use: the keyboard was nowhere.
        self.online.shelf.focus = true;
        let left = matches!(
            reply.done,
            Ok(Done::Removed(Removed::Deleted | Removed::InTrash(_)))
        );
        if !left {
            self.online_shelf_again(&dir);
            if acting.what == Doing::Removing {
                // The person said yes, and is to see that it stays.
                self.online.closing = false;
            }
        }
        if let Some(accepted) = reply.accepted {
            self.online_accept(accepted);
        }
        let t = self.strings();
        match reply.done {
            Ok(Done::Free(agreed)) => {
                // The window closed meanwhile, nothing is to be asked.
                if self.online.shelf.open {
                    self.online_shelf_question(dir, agreed);
                }
            }
            Ok(Done::Removed(Removed::Ask(agreed))) => {
                if self.online.shelf.open {
                    self.online_shelf_question(dir, agreed);
                } else {
                    // They think it is gone.
                    self.say(Level::Warn, fill(t.oh_asked_again, &[&acting.name]));
                }
            }
            Ok(Done::Removed(removed)) => {
                self.online_forget_copy(&dir, &acting.folder);
                let text = match removed {
                    Removed::InTrash(name) => fill(t.oh_in_trash, &[&acting.name, &name]),
                    _ => fill(t.oh_removed, &[&acting.name]),
                };
                self.online_shelf_tell(text);
            }
            Ok(Done::Latest) => self.online_shelf_tell(t.ol_latest.to_owned()),
            Ok(Done::Updated {
                now_away,
                to_download,
            }) => {
                let mut text = fill(t.oh_updated, &[&acting.name]);
                if !now_away.is_empty() {
                    text = format!("{text} {}", fill(t.oa_now_away, &[&list(&now_away)]));
                }
                if !to_download.is_empty() {
                    text = format!("{text} {}", fill(t.ob_new_version, &[&list(&to_download)]));
                }
                self.online_shelf_tell(text);
            }
            Ok(Done::ToSettle) => {
                // Opening it leaves the folder open: only for who waits here.
                if self.online.shelf.shows(&dir) && self.online_can_go() {
                    self.online_shelf_open(&dir);
                } else {
                    self.online_shelf_refuse(&dir, Trouble::ToSettle);
                }
            }
            Ok(Done::Brought(History::Whole)) => {
                self.online_shelf_tell(t.oh_past_done.to_owned());
            }
            Ok(Done::Brought(History::Cut)) => self.online_shelf_refuse(&dir, Trouble::Cut),
            Err(trouble) => {
                if trouble == Trouble::Forgotten {
                    self.online_token_gone(&acting.key, acting.turn);
                }
                self.online_shelf_refuse(&dir, trouble);
            }
        }
    }

    /// Asks whether this copy is to go: it is the one shown then, whichever
    /// was meanwhile. A question nobody sees would be answered by accident.
    fn online_shelf_question(&mut self, dir: PathBuf, agreed: Agreed) {
        let shelf = &mut self.online.shelf;
        shelf.chosen = Some(dir.clone());
        shelf.asked = Some((dir, agreed));
    }

    /// Whether the folder open can be left without the person: nothing works
    /// in it, nor waits for them there.
    fn online_can_go(&self) -> bool {
        let project = self.online.project.as_ref();
        self.agent_places().next().is_none()
            && self.running.debug.run.is_none()
            && self.explorer.file_jobs.is_empty()
            && !(self.root()).is_some_and(|root| self.online_writes_in(&root))
            && !self.online.opening.open
            && project.is_none_or(|p| !p.is_at_work())
    }

    /// A copy is not here any more: nothing of it is remembered, the trust in
    /// it least of all.
    fn online_forget_copy(&mut self, dir: &Path, folder: &Path) {
        self.state.forget_folder(folder);
        self.state.forget_folder(dir);
        // What the file alone decides goes there too, or it would come back.
        self.online_change_git_anyway(|state| {
            state.forget_folder(folder);
            state.forget_folder(dir);
        });
        self.tabs.closed.retain(|tab| !tab.path.starts_with(folder));
        self.save_state();
        self.online_shelf_list();
    }

    /// The past commits of the project open came, or not.
    fn online_brought(&mut self) {
        let Some(p) = &mut self.online.project else {
            return;
        };
        let Some(bringing) = &mut p.bringing else {
            return;
        };
        if let Some(progress) = bringing.job.items().pop() {
            bringing.progress = Some(progress);
        }
        let Some(ended) = bringing.job.poll() else {
            return;
        };
        let turn = bringing.turn;
        p.bringing = None;
        // One that began before knows less than what came.
        p.looking = None;
        let then = p.then.take();
        let dir = p.dir.clone();
        let key = p.address.account().to_owned();
        let reply = match ended {
            Ended::Done(reply) => reply,
            Ended::Lost => Reply::of(Err(Trouble::Lost)),
        };
        if matches!(reply.done, Ok(Done::Brought(History::Whole))) {
            p.history = Some(true);
        }
        // Its size changed, even if only a part came.
        self.online_shelf_again(&dir);
        if let Some(accepted) = reply.accepted {
            self.online_accept(accepted);
        }
        let trouble = match reply.done {
            Ok(Done::Brought(History::Whole)) => return self.online_past_here(then),
            Ok(_) => Trouble::Cut,
            Err(trouble) => trouble,
        };
        if trouble == Trouble::Forgotten {
            self.online_token_gone(&key, turn);
        }
        self.online_shelf_refuse(&dir, trouble);
    }

    /// The history of the project open is whole: who wrote each line of the
    /// documents already open is asked again.
    pub(super) fn online_authors(&mut self) {
        let Some(folder) = self.online_trusts() else {
            return;
        };
        for i in 0..self.docs.len() {
            let path = self.docs[i].path.as_ref();
            if path.is_some_and(|p| self.is_under(p, &folder)) {
                self.docs[i].git.commit = None;
            }
        }
        self.git_refresh();
    }

    /// It just came: the command that waited for it runs.
    fn online_past_here(&mut self, then: Option<CommandId>) {
        self.online_authors();
        let t = self.strings();
        match then {
            Some(_) if self.is_restricted() => self.say(Level::Warn, t.oh_trust.to_owned()),
            Some(command) => {
                self.online_shelf_close();
                // Else what refused the command would still be said.
                self.say(Level::Info, t.oh_past_done.to_owned());
                self.run(command);
            }
            None => self.online_shelf_tell(t.oh_past_done.to_owned()),
        }
    }
}

#[cfg(test)]
mod tests;
