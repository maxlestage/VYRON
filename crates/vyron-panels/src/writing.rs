//! What the person decided of the changes of an agent, done on the disk in
//! the background: writing what is accepted, undoing the rest. Each file is
//! copied and flushed more than once; the window does not wait for it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::changes::{Fate, FileChange, Note, Rules, Want, act, file_change, keep_before};
use crate::noted;
use vyron_agent::review::{Unwritten, Written};
use vyron_agent::{Change, NotReverted, OnDisk};
use vyron_filesystem::copies::{Keeper, NotKept};
use vyron_filesystem::{By, Changes, Door, PathFilter};
use vyron_journal::{Scribe, What};
use vyron_panel::task::{Ended, Repaint, Task, Writes};

/// What is done of a change.
pub enum Work {
    /// Its pieces accepted are written.
    Write {
        /// Each piece, accepted or not.
        accepted: Vec<bool>,
        /// The person was told that nothing keeps what it replaces, and
        /// accepted it.
        told: bool,
    },
    /// The file goes back as it was.
    Undo {
        /// The file as VYRON left it.
        left: Option<OnDisk>,
        /// Even when it changed since: what it holds is then copied first.
        over: bool,
    },
}

/// A change, and what is done of it.
pub struct Item {
    /// Its place in the list of the task.
    pub index: usize,
    /// The change.
    pub change: Change,
    /// What is done of it.
    pub work: Work,
    /// The local history, where the text replaced goes too, and the one
    /// written.
    pub history: Option<PathBuf>,
    /// The person accepts to lose what the file holds now, if it cannot be
    /// copied.
    pub sure: bool,
    /// The files their settings keep from being changed.
    pub read_only: Option<PathFilter>,
}

/// What came of an item.
enum Became {
    /// Written: the change as it is now, with its lines.
    Written(Box<FileChange>),
    /// Anything else, and what the person is told of it.
    Fate(Fate, Option<Note>),
}

/// An item done: its place, what came of it, what was written, and what the
/// journal says of it: accepted or undone, and in part or not.
type Done = (usize, Became, Changes, Option<(What, &'static str)>);

/// The files being written, or put back.
pub struct Writing {
    task: Task<(), Done>,
    /// What was written up to now, to be told once it is over.
    changes: Vec<Changes>,
    /// The project.
    root: PathBuf,
    /// All the files it is about.
    on: Vec<PathBuf>,
    /// The same, as the journal names them, by their place in the list.
    names: BTreeMap<usize, String>,
    /// Writes the journal of the task.
    scribe: Scribe,
}

/// Does an item, on the disk.
fn work(root: &Path, item: &Item, copies: &Keeper) -> Done {
    // What goes back is the choice of the person, and the text is theirs.
    let by = match item.work {
        Work::Write { .. } => By::Agent,
        Work::Undo { .. } => By::Person,
    };
    let mut door =
        Door::of_project(root, by, item.history.clone()).with_read_only(item.read_only.clone());
    let became = match &item.work {
        Work::Write { accepted, told } => write(&mut door, root, item, accepted, *told, copies),
        Work::Undo { left, over } => undo(&mut door, root, item, *left, *over, copies),
    };
    let told = match (&item.work, &became) {
        (Work::Write { accepted, .. }, Became::Written(_)) => {
            let part = accepted.contains(&false);
            Some((What::Accepted, if part { "part" } else { "" }))
        }
        (Work::Undo { .. }, Became::Fate(Fate::Undone, _)) => Some((What::Undone, "")),
        // The person said yes, and it was not done.
        (_, Became::Fate(..)) => Some((What::Held, "not-done")),
        (Work::Undo { .. }, Became::Written(_)) => None,
    };
    (item.index, became, door.close(), told)
}

/// Writes the pieces accepted of a change. Unless the person is sure, what
/// it replaces can be found again: in the copies, or in the local history.
fn write(
    door: &mut Door,
    root: &Path,
    item: &Item,
    accepted: &[bool],
    told: bool,
    copies: &Keeper,
) -> Became {
    let change = &item.change;
    let path = root.join(&change.path);
    // One that changed since is not written: its text is not the last.
    let there = (change.before.as_deref())
        .filter(|before| OnDisk::of(&path).ok() == Some(OnDisk::of_bytes(before)));
    let history = item.history.as_deref();
    let in_history =
        accepted.contains(&true) && there.is_some_and(|b| keep_before(history, &path, b));
    let mut write = |sure| vyron_agent::review::write(door, root, change, accepted, copies, sure);
    let mut done = write(false);
    let mut kept = true;
    if let Err(Unwritten::NotKept(why)) = &done {
        let nowhere = *why == NotKept::Nowhere;
        if item.sure || told || (nowhere && in_history) {
            kept = in_history;
            done = write(true);
        } else if nowhere && change.proposed == Some(vyron_agent::Proposed::Deleted) {
            let note = Note::ShortUndo { deleted: true };
            return Became::Fate(Fate::Proposed, Some(note));
        }
    }
    match done {
        Ok(Written::Done(change)) => {
            let mut written = file_change(root, change);
            written.is_written(accepted.contains(&false), kept);
            Became::Written(Box::new(written))
        }
        Ok(Written::Nothing) => Became::Fate(Fate::Refused, None),
        Err(Unwritten::NotKept(why)) => Became::Fate(Fate::NotWritten(why), None),
        Err(why @ (Unwritten::Moved | Unwritten::Already)) => {
            Became::Fate(Fate::Failed(why.to_string()), Some(Note::Moved))
        }
        // It can be tried again.
        Err(why @ (Unwritten::Disk(_) | Unwritten::NotText)) => {
            Became::Fate(Fate::Proposed, Some(Note::NotWritten(why.to_string())))
        }
    }
}

/// Puts a file back as it was. What VYRON wrote in it can go; the work of
/// somebody since is copied first when `over`, and left alone otherwise.
fn undo(
    door: &mut Door,
    root: &Path,
    item: &Item,
    left: Option<OnDisk>,
    over: bool,
    copies: &Keeper,
) -> Became {
    let change = &item.change;
    let path = root.join(&change.path);
    if !over && (left.is_none() || OnDisk::of(&path).ok() != left) {
        return Became::Fate(Fate::Open, Some(Note::UndoMoved));
    }
    // `left` was read a moment after the writing, or at the end of the task:
    // somebody may have saved in between. Only the copies know what VYRON
    // wrote, and what else is there does not go without the person's yes.
    match vyron_agent::revert(door, root, change, copies, item.sure) {
        Ok(()) => Became::Fate(Fate::Undone, None),
        Err(NotReverted::NotKept(why)) => Became::Fate(Fate::NotUndone(why), None),
        // It can be tried again.
        Err(NotReverted::Disk(why)) => Became::Fate(Fate::Open, Some(Note::NotWritten(why))),
        // Its row says that it cannot be undone.
        Err(NotReverted::Lost) => Became::Fate(Fate::Open, None),
    }
}

/// Does what a click asks of these changes: what it writes, in the
/// background, is then in `under_way`. One work at a time: nothing is done
/// while there is one.
pub fn ask(
    under_way: &mut Option<Writing>,
    (root, files): (&Path, &mut [FileChange]),
    want: &Want,
    rules: &Rules,
    (copies, scribe): (&Keeper, &Scribe),
    ctx: &egui::Context,
) {
    if under_way.is_some() {
        return;
    }
    let items = noted::decided(scribe, files, |files| act(files, want, rules));
    if !items.is_empty() {
        files.iter_mut().for_each(FileChange::seen);
        let mut writing = Writing::start(root, items, copies, ctx);
        writing.scribe = scribe.clone();
        *under_way = Some(writing);
    }
}

impl Writing {
    /// Does these items in their order; `ctx` is woken when it is over.
    pub fn start(root: &Path, items: Vec<Item>, copies: &Keeper, ctx: &egui::Context) -> Writing {
        let repaint = Repaint::default();
        let _ = repaint.set(ctx.clone());
        let (project, copies) = (root.to_path_buf(), copies.clone());
        let on = items.iter().map(|i| root.join(&i.change.path)).collect();
        let names = items.iter().map(|i| (i.index, i.change.path.clone()));
        let names = names.collect();
        let counted = Writes::begin();
        // It does not look at whether it is told to stop: what the person
        // accepted is written, all of it.
        let task = Task::spawn("vyron-agent-writes", &repaint, move |w| {
            let _counted = counted;
            for item in items {
                w.send(work(&project, &item, &copies));
            }
            copies.rest();
        });
        Writing {
            task,
            changes: Vec::new(),
            root: root.to_path_buf(),
            on,
            names,
            scribe: Scribe::nowhere(),
        }
    }

    /// The files being written, or put back.
    pub fn on(&self) -> &[PathBuf] {
        &self.on
    }

    /// Once all of it is over, what was written: for one whose conversation
    /// is gone, where nothing is left to say what came of it.
    pub fn over(&mut self) -> Option<Vec<Changes>> {
        self.poll(&mut [], "")
    }

    /// Puts what is done in `files`. Once all of it is over, what was
    /// written; `lost` is said of those nothing came of.
    pub fn poll(&mut self, files: &mut [FileChange], lost: &str) -> Option<Vec<Changes>> {
        // Asked first: all it sent is there once it ended.
        let ended = self.task.poll();
        for (i, became, changes, told) in self.task.items() {
            self.changes.push(changes);
            if let (Some((what, word)), Some(on)) = (told, self.names.get(&i)) {
                self.scribe.person(what, on, word);
            }
            let Some(file) = files.get_mut(i) else {
                continue;
            };
            match became {
                Became::Written(change) => *file = *change,
                Became::Fate(fate, note) => file.became(fate, note),
            }
        }
        let ended = ended?;
        if ended == Ended::Lost {
            // Nobody knows where it stopped.
            self.changes
                .push(Changes::anything_in(By::Agent, &self.root));
            for file in files.iter_mut().filter(|f| *f.fate() == Fate::Writing) {
                file.became(Fate::Failed(lost.to_owned()), None);
            }
        }
        Some(std::mem::take(&mut self.changes))
    }
}

/// Waits until these files are written, or put back: for the tests.
#[cfg(test)]
pub(crate) fn wait_for(under_way: &mut Option<Writing>, files: &mut [FileChange]) -> Vec<Changes> {
    let start = std::time::Instant::now();
    loop {
        let Some(writing) = under_way else {
            return Vec::new();
        };
        if let Some(changes) = writing.poll(files, "lost") {
            *under_way = None;
            return changes;
        }
        assert!(start.elapsed().as_secs() < 60, "still at work");
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}
