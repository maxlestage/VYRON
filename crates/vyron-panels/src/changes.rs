//! The changes an agent made or proposes, in the panel of the assistant: the
//! agent of VYRON, and those that are programs of their own. Each file is
//! read a piece at a time, ticked or not; only what is accepted is written,
//! what it replaces is copied first, and it can be undone.
//!
//! [`list`] draws, and says what was clicked. It writes nothing: what is
//! looked at before a writing (the project open, its trust, the text not
//! saved) is looked at when the person clicks, by the window. [`act`] then
//! gives what is to be done on the disk, for [`crate::writing`].

use egui::{Frame, Layout, Margin, RichText, ScrollArea, Ui};
use std::path::{Path, PathBuf};
use vyron_agent::review::Piece;
use vyron_agent::solutions::Part;
use vyron_agent::{Change, OnDisk, Proposed};
use vyron_core::i18n::fill;
use vyron_core::{CommandId, Strings};
use vyron_filesystem::PathFilter;
use vyron_filesystem::copies::{self, NotKept};
use vyron_filesystem::history;
use vyron_filesystem::text::decode;
use vyron_panel::diff_view::{Row, diff_rows, paint_rows};
use vyron_panel::icons;
use vyron_panel::kept::why_text;
use vyron_panel::look::{Palette, mix};

use crate::writing::{Item, Work};

/// How many files are shown at a time: the list, and each time more are
/// asked for.
pub const PAGE: usize = 200;

/// What became of a change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fate {
    /// Proposed, not written: the person accepts or refuses its pieces.
    Proposed,
    /// Refused: nothing was written.
    Refused,
    /// Written, waiting for the person.
    Open,
    /// Kept.
    Kept,
    /// Undone.
    Undone,
    /// Could not be written, and will not be: why.
    Failed(String),
    /// Being written, or put back.
    Writing,
    /// Accepted, and not written: what it replaces could not be copied.
    NotWritten(NotKept),
    /// Not undone: what the file holds now could not be copied.
    NotUndone(NotKept),
}

/// What the person is told of a file, under it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Note {
    /// It is not text: it is taken whole, or not.
    Whole,
    /// It can run code: it waits for a tick of its own.
    Runs,
    /// What was there goes away with the conversation: nothing else keeps it.
    ShortUndo {
        /// The file is deleted, and waits for a tick of its own.
        deleted: bool,
    },
    /// It has text that is not saved: it was not written.
    Typing,
    /// It is no longer as the agent read it: it was not written.
    Moved,
    /// The disk said no: why. It can be tried again.
    NotWritten(String),
    /// It is no longer as VYRON wrote it: it was not undone.
    UndoMoved,
}

impl Note {
    /// It says what the change is, and not what became of the last try.
    fn lasts(&self) -> bool {
        matches!(self, Note::Whole | Note::Runs | Note::ShortUndo { .. })
    }

    /// Its text, and whether it is to be seen first.
    fn text(&self, t: &Strings) -> (String, bool) {
        match self {
            Note::Whole => (t.xa_whole.to_owned(), false),
            Note::Runs => (t.xa_runs.to_owned(), true),
            Note::ShortUndo { deleted: true } => (t.xa_short_undo[0].to_owned(), true),
            Note::ShortUndo { deleted: false } => (t.xa_short_undo[1].to_owned(), false),
            Note::Typing => (t.xa_typing.to_owned(), true),
            Note::Moved => (t.xa_moved.to_owned(), true),
            Note::NotWritten(why) => (fill(t.xa_not_written, &[&t.plain(why)]), true),
            Note::UndoMoved => (t.xa_undo_moved.to_owned(), true),
        }
    }
}

/// A file the agent changed.
pub struct FileChange {
    change: Change,
    added: usize,
    removed: usize,
    /// The agent made it, deleted it.
    made: bool,
    deleted: bool,
    fate: Fate,
    rows: Vec<Row>,
    /// Its lines are shown.
    open: bool,
    /// When it is proposed: its pieces, each accepted or not, with its
    /// lines.
    pieces: Vec<(Piece, bool, Vec<Row>)>,
    /// The person ticked or unticked something of it: nothing accepted is
    /// then a refusal, and not a file nobody looked at.
    touched: bool,
    /// What is told under it.
    notes: Vec<Note>,
    /// The file as VYRON left it, once written: to undo only that.
    written: Option<OnDisk>,
    /// Some of its pieces were refused when it was written.
    partly: bool,
    /// The last time, what the person asked of it was not done.
    missed: bool,
}

impl FileChange {
    /// The file, relative to the root of the project.
    pub fn path(&self) -> &str {
        &self.change.path
    }

    /// What became of it.
    pub fn fate(&self) -> &Fate {
        &self.fate
    }

    /// Whether nothing of it is in the project, nor waits: refused, undone
    /// or not written.
    pub fn is_gone(&self) -> bool {
        matches!(
            self.fate,
            Fate::Refused | Fate::Undone | Fate::Failed(_) | Fate::NotWritten(_)
        )
    }

    /// Whether some of it is not in the project, or all of it.
    pub fn is_left_out(&self) -> bool {
        self.is_gone() || self.partly
    }

    /// How many lines it adds, and takes away.
    pub fn lines(&self) -> (usize, usize) {
        (self.added, self.removed)
    }

    /// As the person would write it now.
    pub(crate) fn part(&self) -> Part {
        Part {
            change: self.change.clone(),
            accepted: self.accepted(),
        }
    }

    /// Its pieces, accepted or not.
    pub(crate) fn accepted(&self) -> Vec<bool> {
        self.pieces.iter().map(|p| p.1).collect()
    }

    /// Its lines, as they are shown: those of the pieces that are not refused
    /// when it is proposed.
    pub fn told_rows(&self) -> Vec<&Row> {
        if self.pieces.is_empty() {
            return self.rows.iter().collect();
        }
        static BETWEEN: Row = Row::Skipped(0);
        let mut all: Vec<&Row> = Vec::new();
        for (_, _, rows) in &self.pieces {
            if !all.is_empty() {
                all.push(&BETWEEN);
            }
            all.extend(rows);
        }
        all
    }

    /// What the person is told of it.
    pub fn notes(&self) -> &[Note] {
        &self.notes
    }

    /// Whether only some of its pieces were written.
    pub fn partly(&self) -> bool {
        self.partly
    }

    /// How many pieces it is cut into, when it is proposed.
    pub fn pieces(&self) -> usize {
        self.pieces.len()
    }

    /// Accepts or refuses a piece of it.
    pub fn accept(&mut self, piece: usize, yes: bool) {
        if let Some(p) = self.pieces.get_mut(piece) {
            p.1 = yes;
            self.touched = true;
        }
    }

    /// What it proposes is not on the disk.
    fn waits(&self) -> bool {
        self.change.proposed.is_some() && self.fate != Fate::Refused
    }

    /// The person can still accept its pieces, or refuse them.
    pub(crate) fn undecided(&self) -> bool {
        matches!(self.fate, Fate::Proposed | Fate::NotWritten(_))
    }

    /// What it proposes would be lost with the conversation: the person has
    /// not decided, or accepted it and it is not written yet.
    pub(crate) fn at_stake(&self) -> bool {
        self.undecided() || self.fate == Fate::Writing && self.waits()
    }

    /// What the person asked of it the last time was not done, or not yet.
    pub fn not_done(&self) -> bool {
        self.missed || self.fate == Fate::Writing
    }

    /// Something else is asked: what was not done before was seen.
    pub(crate) fn seen(&mut self) {
        self.missed = false;
    }

    /// Written, and neither kept nor undone.
    pub(crate) fn is_open(&self) -> bool {
        matches!(self.fate, Fate::Open | Fate::NotUndone(_))
    }

    /// Written, and it can go back as it was.
    fn can_undo(&self) -> bool {
        self.is_open() && !self.change.lost
    }

    /// Takes what came of it, and what is told of that.
    pub(crate) fn became(&mut self, fate: Fate, note: Option<Note>) {
        if !matches!(
            fate,
            Fate::Proposed | Fate::NotWritten(_) | Fate::Open | Fate::NotUndone(_)
        ) {
            self.notes.clear();
        }
        self.missed = !matches!(fate, Fate::Refused | Fate::Undone | Fate::Writing);
        self.fate = fate;
        if note == Some(Note::ShortUndo { deleted: true }) {
            self.untick();
        }
        if let Some(note) = note {
            self.note(note);
        }
    }

    /// It was just written: some of its pieces refused, or not, and whether
    /// what it replaced can be found again.
    pub(crate) fn is_written(&mut self, partly: bool, kept: bool) {
        self.partly = partly;
        if !kept {
            self.note(Note::ShortUndo { deleted: false });
        }
    }

    /// Hands it over to be written, or put back.
    fn hand(&mut self, index: usize, work: Work, rules: &Rules, sure: bool) -> Item {
        self.notes.retain(Note::lasts);
        self.fate = Fate::Writing;
        Item {
            index,
            change: self.change.clone(),
            work,
            history: rules.history.map(Path::to_path_buf),
            sure,
            read_only: rules.read_only.clone(),
        }
    }

    /// Hands it over to write its pieces accepted; not one with text that is
    /// not saved.
    fn hand_to_write(&mut self, index: usize, rules: &Rules, sure: bool) -> Option<Item> {
        self.notes.retain(Note::lasts);
        if (rules.typing)(self.path()) {
            self.note(Note::Typing);
            return None;
        }
        let work = Work::Write {
            accepted: self.accepted(),
            told: (self.notes.iter()).any(|n| matches!(n, Note::ShortUndo { .. })),
        };
        Some(self.hand(index, work, rules, sure))
    }

    /// Hands it over to go back as it was; not one with text that is not
    /// saved.
    fn hand_to_undo(&mut self, index: usize, rules: &Rules, sure: bool) -> Option<Item> {
        self.notes.retain(Note::lasts);
        if (rules.typing)(self.path()) {
            self.note(Note::UndoMoved);
            return None;
        }
        let (left, over) = (self.written, rules.over);
        Some(self.hand(index, Work::Undo { left, over }, rules, sure))
    }

    pub(crate) fn refuse(&mut self) {
        self.fate = Fate::Refused;
        self.notes.clear();
    }

    /// Unticks all of it: it waits for the person.
    fn untick(&mut self) {
        self.pieces.iter_mut().for_each(|p| p.1 = false);
        self.touched = false;
    }

    fn note(&mut self, note: Note) {
        if !self.notes.contains(&note) {
            self.notes.push(note);
        }
    }
}

/// The lines of a piece, with three lines around it.
fn piece_rows(old: &[&str], new: &[&str], p: &Piece) -> Vec<Row> {
    let line = |l: &&str| l.trim_end_matches(['\n', '\r']).to_owned();
    let from = p.old.start.saturating_sub(3);
    let to = (p.old.end + 3).min(old.len());
    let mut rows: Vec<Row> = old[from..p.old.start]
        .iter()
        .map(|l| Row::Same(line(l)))
        .collect();
    rows.extend(old[p.old.clone()].iter().map(|l| Row::Removed(line(l))));
    rows.extend(new[p.new.clone()].iter().map(|l| Row::Added(line(l))));
    rows.extend(old[p.old.end..to].iter().map(|l| Row::Same(line(l))));
    rows
}

/// What a click in a task asks for.
pub enum Asked {
    /// Open a file.
    Open(PathBuf),
    /// Show the files the agent touched, and their copies.
    FindAgain,
    /// Open the project the changes are for.
    OpenProject(PathBuf),
    /// Resume the mission that the end of VYRON interrupted.
    Resume,
    /// Give it up.
    GiveUp,
}

/// A change, with its lines.
pub fn file_change(root: &Path, change: Change) -> FileChange {
    if let Some(proposed) = &change.proposed {
        let (before, after) = vyron_agent::review::texts(&change);
        let (added, removed) = vyron_agent::counts(&before, &after);
        let (old, new) = (
            vyron_agent::review::lines(&before),
            vyron_agent::review::lines(&after),
        );
        let pieces = vyron_agent::review::pieces(&change)
            .into_iter()
            .map(|p| {
                let rows = piece_rows(&old, &new, &p);
                (p, true, rows)
            })
            .collect();
        return FileChange {
            made: change.made(),
            deleted: *proposed == Proposed::Deleted,
            added,
            removed,
            fate: Fate::Proposed,
            rows: Vec::new(),
            open: false,
            pieces,
            touched: false,
            notes: Vec::new(),
            written: None,
            partly: false,
            missed: false,
            change,
        };
    }
    let before = change.before_text().unwrap_or_default();
    let full = root.join(&change.path);
    // Looked at first: what is written after it is seen by an undo.
    let written = OnDisk::of(&full).ok();
    let now = std::fs::read(&full)
        .ok()
        .map(|b| decode(&b).map_or_else(|_| String::new(), |d| d.text));
    let after = now.clone().unwrap_or_default();
    let (mut added, mut removed) = vyron_agent::counts(&before, &after);
    let mut old: Vec<&str> = before.lines().collect();
    let mut new: Vec<&str> = after.lines().collect();
    if change.lost {
        // What was there is not known: nothing is to be compared.
        (added, removed) = (0, 0);
        old.clear();
        new.clear();
    }
    FileChange {
        made: change.made(),
        deleted: now.is_none(),
        added,
        removed,
        fate: Fate::Open,
        rows: diff_rows(&old, &new),
        open: false,
        pieces: Vec::new(),
        touched: false,
        notes: Vec::new(),
        written,
        partly: false,
        missed: false,
        change,
    }
}

/// Where what a file held goes before it is written over, or deleted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kept {
    /// In the copies of the files the agent touches.
    Copied,
    /// Only its text, in the local history.
    Text,
    /// Nowhere.
    Nothing,
}

/// The changes an external agent proposes, with what the person has to know
/// of each. Those that must not be accepted without being seen start
/// unticked: a file that runs code, and one whose only copy would be lost.
/// `kept` is what keeps the others.
///
/// The lines of large files take a while: this is for the thread of the
/// agent, and not for the window.
pub fn proposals(root: &Path, changes: Vec<Change>, kept: Kept) -> Vec<FileChange> {
    // What the workflows run in the project runs code too.
    let leads = vyron_understand::ci::leads(root);
    let runs =
        |path: &str| vyron_agent::runs_code(path) || vyron_understand::ci::is_led_to(path, &leads);
    let look = |change: Change| {
        let after = match &change.proposed {
            Some(Proposed::Bytes(bytes)) => Some(bytes),
            _ => None,
        };
        let is_text = |bytes: &Vec<u8>| decode(bytes).is_ok_and(|d| !d.lossy);
        let whole = !change.before.iter().chain(after).all(is_text);
        let to_keep = (change.before.as_ref()).is_none_or(|b| match kept {
            Kept::Copied => b.len() as u64 <= copies::LARGEST,
            Kept::Text | Kept::Nothing => history::text_to_keep(b).is_some(),
        });
        let mut f = file_change(root, change);
        if whole {
            f.note(Note::Whole);
        }
        if runs(f.path()) {
            f.note(Note::Runs);
            f.untick();
        }
        if f.deleted && !(to_keep && kept != Kept::Nothing) {
            f.note(Note::ShortUndo { deleted: true });
            f.untick();
        } else if !to_keep {
            f.note(Note::ShortUndo { deleted: false });
        }
        f
    };
    changes.into_iter().map(look).collect()
}

/// What a writing, or an undo, has to look at.
pub struct Rules<'a> {
    /// The files shown to the person, the first ones: the others are not
    /// written.
    pub shown: usize,
    /// Whether a file, by its path in the project, has text that is not
    /// saved.
    pub typing: &'a dyn Fn(&str) -> bool,
    /// The local history, when it is on.
    pub history: Option<&'a Path>,
    /// Whether an undo puts back a file that changed since VYRON wrote it,
    /// once what it holds is copied. It is left alone otherwise.
    pub over: bool,
    /// The files the settings of the person keep from being changed.
    pub read_only: Option<PathFilter>,
}

/// Puts what a file held in the local history, before it goes: whether it is
/// there to be found again.
pub(crate) fn keep_before(history: Option<&Path>, path: &Path, before: &[u8]) -> bool {
    let (Some(place), Some(text)) = (history, history::text_to_keep(before)) else {
        return false;
    };
    history::record(place, path, &text, history::Origin::Before).is_ok()
        && (history::versions(place, path).last())
            .and_then(history::Version::text)
            .is_some_and(|last| last == text)
}

/// Does what a click asks, but for the disk: what is to be written there, or
/// put back, is handed over. Only when nothing is under way already.
pub fn act(files: &mut [FileChange], want: &Want, rules: &Rules) -> Vec<Item> {
    match want {
        Want::Write => return to_write(files, rules),
        Want::Undo(which) => return to_undo(files, which, rules),
        Want::Anyway(i) => {
            let Some(f) = files.get_mut(*i) else {
                return Vec::new();
            };
            let item = match f.fate {
                Fate::NotWritten(_) if f.pieces.iter().any(|p| p.1) => {
                    f.hand_to_write(*i, rules, true)
                }
                Fate::NotWritten(_) => {
                    f.refuse();
                    None
                }
                Fate::NotUndone(_) => f.hand_to_undo(*i, rules, true),
                _ => None,
            };
            return item.into_iter().collect();
        }
        Want::RefuseAll => refuse_all(files),
        Want::KeepAll => keep_all(files),
        Want::Open(_) | Want::FindAgain | Want::More | Want::OpenProject | Want::Trust => {}
    }
    Vec::new()
}

/// Hands over what the person accepted of the files shown to them.
///
/// Only a file they unticked is refused, and only one that changed since the
/// agent read it is given up. The others that are not written stay proposed,
/// with why: one nobody decided on, one with text not saved, one the disk
/// refused, one whose text would be lost for good.
fn to_write(files: &mut [FileChange], rules: &Rules) -> Vec<Item> {
    let mut items = Vec::new();
    for (i, f) in files.iter_mut().enumerate().take(rules.shown) {
        if f.fate != Fate::Proposed {
            continue;
        }
        if !f.pieces.iter().any(|p| p.1) {
            f.notes.retain(Note::lasts);
            if f.touched || f.pieces.is_empty() {
                f.refuse();
            }
            continue;
        }
        items.extend(f.hand_to_write(i, rules, false));
    }
    items
}

/// Hands over the files written among `which`, to go back as they were. The
/// last changes first: a file made then changed goes back to nothing.
fn to_undo(files: &mut [FileChange], which: &[usize], rules: &Rules) -> Vec<Item> {
    let mut which = which.to_vec();
    which.sort_unstable();
    let last_first = which.iter().rev();
    last_first
        .filter_map(|i| {
            let f = files.get_mut(*i).filter(|f| f.can_undo())?;
            f.hand_to_undo(*i, rules, false)
        })
        .collect()
}

/// Refuses every change proposed: nothing is written.
pub fn refuse_all(files: &mut [FileChange]) {
    let proposed = files.iter_mut().filter(|f| f.undecided());
    proposed.for_each(FileChange::refuse);
}

/// Keeps every change written: they are not to undo any more.
pub fn keep_all(files: &mut [FileChange]) {
    for f in files.iter_mut().filter(|f| f.is_open()) {
        f.fate = Fate::Kept;
        f.notes.clear();
    }
}

/// Whether the project of the changes can be written now, and if not, why.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum May {
    /// It can.
    Yes,
    /// Another project is open, or none.
    Elsewhere,
    /// It is open, and the person does not trust it.
    Untrusted,
    /// It is online, and this window does not hold its copy.
    NotHeld,
    /// An agent works from it, or its files are being saved for one.
    Working,
}

/// How the changes are shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct How {
    /// How many files, the first ones.
    pub shown: usize,
    /// Whether they can be written.
    pub may: May,
    /// The name of their project.
    pub project: String,
    /// Some are being written, or put back: the buttons wait for the end.
    pub writing: bool,
}

/// What a click in the changes asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Want {
    /// Open the file of this place in the list.
    Open(usize),
    /// Write what is accepted.
    Write,
    /// Refuse all that is proposed.
    RefuseAll,
    /// Keep all that is written.
    KeepAll,
    /// Undo the files of these places.
    Undo(Vec<usize>),
    /// Write the file of this place, or undo it, though what it holds has no
    /// copy.
    Anyway(usize),
    /// Show the files the agents touched, and their copies.
    FindAgain,
    /// Show more files.
    More,
    /// Open their project.
    OpenProject,
    /// Trust their project.
    Trust,
}

/// Why nothing can be written, in place of the buttons that write, with the
/// one that changes it.
fn held(ui: &mut Ui, how: &How, t: &Strings, colors: &Palette) -> Option<Want> {
    let (text, button) = match how.may {
        May::Yes => return None,
        May::Elsewhere => {
            let open = (t.xa_open_project, Want::OpenProject, None);
            (fill(t.xa_for, &[&how.project]), Some(open))
        }
        May::Untrusted => {
            let trust = t.command(CommandId::TrustFolder);
            let trust = (trust, Want::Trust, Some(t.trust_help));
            (t.xa_for_untrusted.to_owned(), Some(trust))
        }
        May::NotHeld => (t.xa_for_waits.to_owned(), None),
        May::Working => (t.xa_wait_end.to_owned(), None),
    };
    let text = RichText::new(text).size(12.0).color(colors.warning);
    ui.add(egui::Label::new(text).wrap());
    let (label, want, hint) = button?;
    let mut button = ui.button(label);
    if let Some(hint) = hint {
        button = button.on_hover_text(hint);
    }
    button.clicked().then_some(want)
}

/// Draws the changes, `index` telling them from those of another turn. What
/// was clicked is for the caller to do.
pub fn list(
    ui: &mut Ui,
    files: &mut [FileChange],
    index: usize,
    how: &How,
    t: &Strings,
    colors: &Palette,
) -> Option<Want> {
    if files.is_empty() {
        return None;
    }
    // One that is being written is counted where it was.
    let busy = |f: &FileChange| f.fate == Fate::Writing;
    let (mut proposed, mut open, mut undoable, mut stuck) = (0, false, false, false);
    for f in files.iter() {
        proposed += usize::from(f.fate == Fate::Proposed || busy(f) && f.waits());
        open |= f.is_open() || busy(f) && !f.waits();
        undoable |= f.can_undo() || busy(f) && !f.waits();
        stuck |= matches!(f.fate, Fate::NotWritten(_));
    }
    let writes = how.may == May::Yes;
    let still = !how.writing;
    let mut want = None;
    Frame::new()
        .fill(colors.surface_alt)
        .corner_radius(8.0)
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            // A box to tick is seen on this card, which has its colour.
            ui.visuals_mut().widgets.inactive.bg_stroke.color =
                mix(colors.surface_alt, colors.text_muted, 0.6);
            if proposed > 0 {
                ui.add(
                    egui::Label::new(
                        RichText::new(fill(t.agent_proposed, &[&proposed]))
                            .strong()
                            .size(12.5),
                    )
                    .wrap(),
                );
            } else {
                // What was refused or undone is not a change on the disk.
                let changed = files
                    .iter()
                    .filter(|f| !matches!(f.fate, Fate::Refused | Fate::Undone) && !f.waits())
                    .count();
                ui.label(
                    RichText::new(fill(t.agent_changes, &[&changed]))
                        .strong()
                        .size(12.5),
                );
            }
            if proposed > 0 || open || stuck {
                want = held(ui, how, t, colors);
            }
            if proposed > 0 {
                ui.horizontal_wrapped(|ui| {
                    disabled_unless(ui, still);
                    if writes
                        && ui
                            .button(
                                RichText::new(format!(
                                    "{}  {}",
                                    icons::CHECK,
                                    t.agent_write_accepted
                                ))
                                .strong(),
                            )
                            .clicked()
                    {
                        want = Some(Want::Write);
                    }
                    if ui
                        .button(format!("{}  {}", icons::DISCARD, t.agent_refuse_all))
                        .clicked()
                    {
                        want = Some(Want::RefuseAll);
                    }
                });
            }
            if open {
                ui.horizontal_wrapped(|ui| {
                    disabled_unless(ui, still);
                    if ui
                        .button(format!("{}  {}", icons::CHECK, t.agent_keep))
                        .clicked()
                    {
                        want = Some(Want::KeepAll);
                    }
                    if writes
                        && undoable
                        && ui
                            .button(format!("{}  {}", icons::DISCARD, t.agent_revert_all))
                            .clicked()
                    {
                        want = Some(Want::Undo((0..files.len()).collect()));
                    }
                });
            }
            for (i, f) in files.iter_mut().enumerate().take(how.shown) {
                if let Some(clicked) = file(ui, f, (index, i), how, t, colors) {
                    want = Some(clicked);
                }
            }
            let more = files.len().saturating_sub(how.shown);
            if more > 0 {
                let text = RichText::new(fill(t.xa_more_files, &[&more])).size(12.0);
                if ui.add(egui::Button::new(text).wrap()).clicked() {
                    want = Some(Want::More);
                }
            }
            // Written, they can be found again once this card is gone.
            if files.iter().any(|f| f.change.proposed.is_none()) {
                let again = RichText::new(t.fk_find_again).size(11.5);
                if ui.add(egui::Link::new(again)).clicked() {
                    want = Some(Want::FindAgain);
                }
            }
            if !open && files.iter().all(|f| f.fate == Fate::Kept) {
                ui.label(
                    RichText::new(format!("{}  {}", icons::CHECK, t.agent_kept))
                        .size(11.5)
                        .color(colors.success),
                );
            }
        });
    want
}

/// Nothing more of `ui` can be clicked while files are written.
fn disabled_unless(ui: &mut Ui, still: bool) {
    if !still {
        ui.disable();
    }
}

/// What is told under a file.
fn told(ui: &mut Ui, text: impl Into<String>, color: egui::Color32) {
    ui.add(egui::Label::new(RichText::new(text).size(11.5).color(color)).wrap());
}

/// Under a file that was neither written nor undone, because what it holds
/// has no copy: why, and what the person can still ask.
fn no_copy(
    ui: &mut Ui,
    f: &mut FileChange,
    place: (usize, usize),
    how: &How,
    t: &Strings,
    colors: &Palette,
) -> Option<Want> {
    let (why, anyway) = match &f.fate {
        Fate::NotWritten(why) => (why_text(why, t), t.fk_write_anyway),
        Fate::NotUndone(why) => {
            let why = format!("{} {}", t.fk_undo_not_kept, why_text(why, t));
            (why, t.fk_undo_anyway)
        }
        _ => return None,
    };
    told(ui, why, colors.warning);
    let mut want = None;
    ui.push_id(("vyron-agent-anyway", place.0, place.1), |ui| {
        disabled_unless(ui, !how.writing);
        ui.horizontal_wrapped(|ui| {
            if how.may == May::Yes && ui.button(anyway).clicked() {
                want = Some(Want::Anyway(place.1));
            }
            if f.undecided() && ui.button(t.agent_refuse).clicked() {
                f.refuse();
            }
        });
    });
    want
}

/// Draws one file: its line, what is told of it, its lines once opened.
fn file(
    ui: &mut Ui,
    f: &mut FileChange,
    place: (usize, usize),
    how: &How,
    t: &Strings,
    colors: &Palette,
) -> Option<Want> {
    let mut want = None;
    let still = !how.writing;
    let mut name = format!("{}  +{} −{}", f.change.path, f.added, f.removed);
    if f.made {
        name = format!("{name}  · {}", t.agent_new);
    } else if f.deleted {
        name = format!("{name}  · {}", t.agent_deleted);
    }
    let undone = matches!(f.fate, Fate::Undone | Fate::Refused);
    let color = if undone {
        colors.text_muted
    } else {
        colors.text
    };
    let absent = f.made && f.change.proposed.is_some();
    ui.horizontal(|ui| {
        // The buttons first, from the right: the name takes what is left.
        ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
            let small = |text: &str| RichText::new(text).size(11.0).color(colors.text_muted);
            match &f.fate {
                Fate::Open if f.change.lost || how.may != May::Yes => {}
                Fate::Open => {
                    let button = |ui: &mut Ui| {
                        disabled_unless(ui, still);
                        let (icon, about) = (icons::DISCARD, t.agent_revert);
                        vyron_panel::chrome::icon_button(ui, icon, about, 20.0, false, colors)
                    };
                    if ui.scope(button).inner.clicked() {
                        want = Some(Want::Undo(vec![place.1]));
                    }
                }
                Fate::Writing => drop(vyron_panel::spinner::spinner(ui)),
                Fate::NotWritten(_) | Fate::NotUndone(_) => {
                    ui.label(RichText::new(icons::WARNING).color(colors.warning));
                }
                Fate::Proposed => {
                    let mut all = f.pieces.iter().all(|p| p.1);
                    let all_of_it = egui::Checkbox::new(&mut all, "");
                    if ui
                        .add_enabled(still, all_of_it)
                        .on_hover_text(t.agent_write_accepted)
                        .changed()
                    {
                        f.pieces.iter_mut().for_each(|p| p.1 = all);
                        f.touched = true;
                    }
                }
                Fate::Refused => drop(ui.label(small(t.agent_refused))),
                Fate::Undone => drop(ui.label(small(t.agent_reverted))),
                Fate::Failed(why) => {
                    let mark = ui.label(RichText::new(icons::WARNING).color(colors.error));
                    // Said under the file otherwise.
                    if f.notes.is_empty() {
                        mark.on_hover_text(why.as_str());
                    }
                }
                Fate::Kept => {}
            }
            if !f.deleted
                && !undone
                && !absent
                && how.may != May::Elsewhere
                && vyron_panel::chrome::icon_button(
                    ui,
                    icons::LINK,
                    t.agent_open,
                    20.0,
                    false,
                    colors,
                )
                .clicked()
            {
                want = Some(Want::Open(place.1));
            }
            ui.with_layout(Layout::left_to_right(egui::Align::Center), |ui| {
                crate::agent::fold(ui, &mut f.open, &name, color, undone);
            });
        });
    });
    for note in &f.notes {
        let (text, first) = note.text(t);
        let color = if first {
            colors.warning
        } else {
            colors.text_muted
        };
        told(ui, text, color);
    }
    if f.change.lost && f.is_open() {
        told(ui, t.fk_no_undo, colors.text_muted);
    }
    want = no_copy(ui, f, place, how, t, colors).or(want);
    if f.open && !f.pieces.is_empty() {
        let ticks = f.undecided();
        let n = f.pieces.len();
        for (k, (_, yes, rows)) in f.pieces.iter_mut().enumerate() {
            let title = fill(t.agent_piece, &[&(k + 1), &n]);
            if !ticks {
                // Refused, given up, or being written: its lines are
                // nowhere else.
                ui.label(RichText::new(title).color(colors.text_muted));
            } else if ui
                .add_enabled(still, egui::Checkbox::new(yes, title))
                .changed()
            {
                f.touched = true;
            }
            ScrollArea::both()
                .id_salt(("vyron-agent-piece", place.0, place.1, k))
                .max_height(220.0)
                .min_scrolled_height(220.0)
                .auto_shrink([false, true])
                .show(ui, |ui| paint_rows(ui, rows, true, colors));
        }
    } else if f.open {
        ScrollArea::both()
            .id_salt(("vyron-agent-diff", place.0, place.1))
            .max_height(260.0)
            .min_scrolled_height(260.0)
            .auto_shrink([false, true])
            .show(ui, |ui| paint_rows(ui, &f.rows, true, colors));
    }
    want
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::{Folder, Stage};
    use crate::writing::{Writing, ask, wait_for};
    use vyron_core::Locale;
    use vyron_filesystem::copies::Keeper;
    use vyron_filesystem::history::Origin;
    use vyron_filesystem::{By, Changes};
    use vyron_journal::Scribe;
    use vyron_panel::fake::Fake;

    /// The changes on stage, with the window that does what is clicked.
    struct Show {
        root: PathBuf,
        files: Vec<FileChange>,
        how: How,
        typing: Vec<String>,
        history: Option<PathBuf>,
        over: bool,
        copies: Keeper,
        /// What was written, and by whom.
        written: Vec<Changes>,
        /// Where the copies are: gone with the show.
        _store: Folder,
        wanted: Vec<Want>,
        t: &'static Strings,
        wide: f32,
    }

    impl Show {
        fn of(root: &Path, files: Vec<FileChange>) -> Show {
            let store = Folder::with(&[]);
            let copies = Keeper::new(store.0.join(copies::FOLDER), root, "");
            Show {
                root: root.to_path_buf(),
                files,
                how: How {
                    shown: PAGE,
                    may: May::Yes,
                    project: "shop".into(),
                    writing: false,
                },
                typing: Vec::new(),
                history: None,
                over: false,
                copies,
                written: Vec::new(),
                _store: store,
                wanted: Vec::new(),
                t: Locale::En.strings(),
                wide: 560.0,
            }
        }

        fn act(&mut self, want: Want) {
            let typing = |path: &str| self.typing.iter().any(|p| p == path);
            let rules = Rules {
                shown: self.how.shown,
                typing: &typing,
                history: self.history.as_deref(),
                over: self.over,
                read_only: None,
            };
            if want == Want::More {
                self.how.shown += PAGE;
            }
            let ctx = egui::Context::default();
            let mut writing: Option<Writing> = None;
            let changes = (self.root.as_path(), self.files.as_mut_slice());
            let kept = (&self.copies, &Scribe::nowhere());
            ask(&mut writing, changes, &want, &rules, kept, &ctx);
            let changes = wait_for(&mut writing, &mut self.files);
            self.written.extend(changes);
            self.wanted.push(want);
        }

        fn stage(self) -> Stage<Show> {
            Stage::with(Fake::default(), self, |ui, show, _, _, colors| {
                ui.set_max_width(show.wide);
                let how = show.how.clone();
                if let Some(want) = list(ui, &mut show.files, 0, &how, show.t, colors) {
                    show.act(want);
                }
                false
            })
        }

        fn fates(&self) -> Vec<&Fate> {
            self.files.iter().map(FileChange::fate).collect()
        }
    }

    /// A change of `path` from what the folder holds to `after`.
    fn change(folder: &Folder, path: &str, after: Option<&[u8]>) -> Change {
        Change {
            path: path.into(),
            before: std::fs::read(folder.0.join(path)).ok(),
            proposed: Some(match after {
                Some(bytes) => Proposed::Bytes(bytes.to_vec()),
                None => Proposed::Deleted,
            }),
            ..Change::default()
        }
    }

    fn read(folder: &Folder, path: &str) -> Option<String> {
        let bytes = std::fs::read(folder.0.join(path)).ok()?;
        Some(String::from_utf8_lossy(&bytes).into_owned())
    }

    const WRITE: &str = "Write what is accepted";

    #[test]
    fn a_file_that_runs_code_waits_for_its_own_tick() {
        let workflow = "jobs:\n  a:\n    steps:\n      - uses: ./tools/deploy\n";
        let folder = Folder::with(&[
            ("a.txt", "one\n"),
            ("build.rs", "one\n"),
            ("tools/deploy/main.js", "one\n"),
            (".github/workflows/ci.yml", workflow),
        ]);
        let paths = ["a.txt", "build.rs", "tools/deploy/main.js"];
        let changes = paths.map(|p| change(&folder, p, Some(b"two\n")));
        let files = proposals(&folder.0, changes.into(), Kept::Text);
        let mut stage = Show::of(&folder.0, files).stage();
        stage.assert_shows(&["Changes proposed: 3", "This file can run code"]);
        stage.click(WRITE);
        assert_eq!(read(&folder, "a.txt").as_deref(), Some("two\n"));
        assert_eq!(read(&folder, "build.rs").as_deref(), Some("one\n"));
        // Named by a workflow, it runs too.
        let script = "tools/deploy/main.js";
        assert_eq!(read(&folder, script).as_deref(), Some("one\n"));
        // They wait, and are written once ticked.
        stage.assert_shows(&["Changes proposed: 2", "This file can run code"]);
        stage.click("build.rs  +1 −1");
        stage.assert_shows(&["− one", "+ two"]);
        stage.click("Piece 1 of 1");
        stage.click(WRITE);
        assert_eq!(read(&folder, "build.rs").as_deref(), Some("two\n"));
        assert_eq!(read(&folder, script).as_deref(), Some("one\n"));
        // Ticked, then unticked by the person: that is a no.
        stage.click("tools/deploy/main.js  +1 −1");
        stage.click("Piece 1 of 1");
        stage.click("Piece 1 of 1");
        stage.click(WRITE);
        assert_eq!(read(&folder, script).as_deref(), Some("one\n"));
        let fates = [&Fate::Open, &Fate::Open, &Fate::Refused];
        assert_eq!(stage.view().fates(), fates);
        stage.assert_hides(&["This file can run code"]);
    }

    #[test]
    fn a_file_not_shown_is_not_written() {
        let folder = Folder::with(&[]);
        let names: Vec<String> = (0..PAGE + 3).map(|i| format!("{i:03}.txt")).collect();
        let changes = names.iter().map(|n| change(&folder, n, Some(b"new\n")));
        let files = proposals(&folder.0, changes.collect(), Kept::Text);
        let mut show = Show::of(&folder.0, files);
        show.act(Want::Write);
        assert_eq!(read(&folder, "199.txt").as_deref(), Some("new\n"));
        assert_eq!(read(&folder, "200.txt"), None);
        assert_eq!(show.files[PAGE].fate(), &Fate::Proposed);
        // The first ones out of the way, the button is on screen.
        show.files.drain(..PAGE - 2);
        show.how.shown = 2;
        let mut stage = show.stage();
        stage.assert_shows(&["Changes proposed: 3", "Show more files (3)."]);
        stage.assert_hides(&["200.txt"]);
        stage.click("Show more files (3).");
        stage.assert_shows(&["200.txt", "202.txt"]);
        stage.click(WRITE);
        assert_eq!(read(&folder, "202.txt").as_deref(), Some("new\n"));
    }

    #[test]
    fn a_file_being_typed_in_waits() {
        let folder = Folder::with(&[("a.txt", "one\n"), ("b.txt", "one\n")]);
        let changes = ["a.txt", "b.txt"].map(|p| change(&folder, p, Some(b"two\n")));
        let mut show = Show::of(&folder.0, proposals(&folder.0, changes.into(), Kept::Text));
        show.typing = vec!["a.txt".into()];
        let mut stage = show.stage();
        stage.click(WRITE);
        assert_eq!(read(&folder, "a.txt").as_deref(), Some("one\n"));
        assert_eq!(read(&folder, "b.txt").as_deref(), Some("two\n"));
        stage.assert_shows(&["Changes proposed: 1", "unsaved changes in VYRON"]);
        // Saved as it was, it is written.
        stage.view().typing.clear();
        stage.click(WRITE);
        assert_eq!(read(&folder, "a.txt").as_deref(), Some("two\n"));
        stage.assert_hides(&["unsaved changes in VYRON"]);
        // One that was saved with something else is given up, and says it.
        let files = proposals(
            &folder.0,
            vec![change(&folder, "b.txt", Some(b"three\n"))],
            Kept::Text,
        );
        std::fs::write(folder.0.join("b.txt"), "of the person\n").unwrap();
        stage.view().files = files;
        stage.draw();
        stage.click(WRITE);
        assert_eq!(read(&folder, "b.txt").as_deref(), Some("of the person\n"));
        stage.assert_shows(&["This file has changed since. VYRON wrote nothing"]);
        assert!(matches!(stage.view().fates()[..], [Fate::Failed(_)]));
        stage.assert_hides(&[WRITE]);
        // What the agent had written can still be read, and copied from.
        stage.click("b.txt  +1 −1");
        stage.assert_shows(&["Piece 1 of 1", "− two", "+ three"]);
        stage.click("Piece 1 of 1");
        assert!(matches!(stage.view().fates()[..], [Fate::Failed(_)]));
    }

    #[test]
    fn what_was_refused_can_still_be_read() {
        let folder = Folder::with(&[("a.txt", "one\n")]);
        let changes = vec![change(&folder, "a.txt", Some(b"two\n"))];
        let mut stage = Show::of(&folder.0, proposals(&folder.0, changes, Kept::Text)).stage();
        stage.click("Refuse all");
        stage.click("a.txt  +1 −1");
        stage.assert_shows(&["− one", "+ two"]);
        assert_eq!(read(&folder, "a.txt").as_deref(), Some("one\n"));
    }

    #[test]
    fn the_note_on_a_file_being_typed_in_says_what_saving_does() {
        for (locale, keeps) in [
            (Locale::En, "VYRON keeps your version"),
            (Locale::Fr, "VYRON garde votre version"),
            (Locale::Es, "VYRON conserva tu versión"),
        ] {
            let (text, first) = Note::Typing.text(locale.strings());
            assert!(first && text.contains(keeps), "{text}");
        }
    }

    #[test]
    fn a_disk_that_says_no_can_be_tried_again() {
        let folder = Folder::with(&[]);
        // Its folder is a file for now.
        let new = change(&folder, "place/new.txt", Some(b"new\n"));
        std::fs::write(folder.0.join("place"), "in the way").unwrap();
        let files = proposals(&folder.0, vec![new], Kept::Text);
        let mut stage = Show::of(&folder.0, files).stage();
        stage.click(WRITE);
        stage.assert_shows(&["Changes proposed: 1", "VYRON could not write this file"]);
        std::fs::remove_file(folder.0.join("place")).unwrap();
        stage.click(WRITE);
        assert_eq!(read(&folder, "place/new.txt").as_deref(), Some("new\n"));
        stage.assert_hides(&["VYRON could not write this file"]);
        // Undone, it can be tried again too.
        stage.click("Undo all");
        assert_eq!(read(&folder, "place/new.txt"), None);
    }

    #[test]
    fn what_is_replaced_or_deleted_has_a_copy_and_one_that_has_none_is_asked_for() {
        let long = "x".repeat(history::LARGEST + 1);
        let folder = Folder::with(&[("a.txt", "one\n"), ("b.bin", "\0one"), ("c.txt", &long)]);
        let changes = || {
            vec![
                change(&folder, "a.txt", Some(b"two\n")),
                change(&folder, "b.bin", None),
                change(&folder, "c.txt", None),
            ]
        };
        let mut show = Show::of(&folder.0, proposals(&folder.0, changes(), Kept::Copied));
        // All of them can be found again, text or not, long or not.
        assert!(show.files.iter().all(|f| f.pieces[0].1));
        assert_eq!(show.files[1].notes(), [Note::Whole]);
        let keeper = show.copies.clone();
        show.copies = Keeper::nowhere();
        // Nothing keeps them at the moment of the writing: nothing is lost.
        show.act(Want::Write);
        let nowhere = Fate::NotWritten(NotKept::Nowhere);
        assert_eq!(
            show.fates(),
            [&nowhere, &Fate::Proposed, &Fate::Proposed],
            "a deletion waits for its own tick"
        );
        assert!(["a.txt", "b.bin", "c.txt"].map(|p| read(&folder, p).is_some()) == [true; 3]);
        let mut stage = show.stage();
        stage.assert_shows(&["VYRON has no folder for its data here.", "Refuse"]);
        // Where it cannot be written, it is not even without a copy.
        stage.view().how.may = May::Untrusted;
        stage.draw();
        stage.assert_hides(&["Write without a copy"]);
        stage.view().how.may = May::Yes;
        stage.draw();
        stage.click("Write without a copy");
        assert_eq!(read(&folder, "a.txt").as_deref(), Some("two\n"));
        stage.assert_shows(&["VYRON can put the old file back only as long as"]);

        // With the copies, all go, and each has its own.
        std::fs::write(folder.0.join("a.txt"), "one\n").unwrap();
        stage.view().files = proposals(&folder.0, changes(), Kept::Copied);
        stage.view().copies = keeper;
        stage.draw();
        stage.click(WRITE);
        assert_eq!(stage.view().fates(), [&Fate::Open; 3]);
        assert_eq!(read(&folder, "b.bin"), None);
        stage.assert_hides(&["VYRON can put the old file back only as long as"]);
        let store = stage.view()._store.0.join(copies::FOLDER);
        let tasks = copies::Copies::new(store).tasks();
        let files = tasks.iter().flat_map(|t| &t.files);
        let mut kept: Vec<&str> = files.map(|f| f.path.as_str()).collect();
        kept.sort_unstable();
        assert_eq!(kept, ["a.txt", "b.bin", "c.txt"]);
        stage.click("Find these files again later");
        assert_eq!(stage.view().wanted.last(), Some(&Want::FindAgain));
        stage.click("Undo all");
        assert_eq!(read(&folder, "c.txt"), Some(long));
        assert_eq!(read(&folder, "b.bin").as_deref(), Some("\0one"));
    }

    #[test]
    fn nothing_is_clicked_while_files_are_written() {
        let folder = Folder::with(&[("a.txt", "one\n")]);
        let changes = vec![change(&folder, "a.txt", Some(b"two\n"))];
        let mut show = Show::of(&folder.0, proposals(&folder.0, changes, Kept::Copied));
        show.how.writing = true;
        let mut stage = show.stage();
        for button in [WRITE, "Refuse all"] {
            stage.click(button);
        }
        assert!(stage.view().wanted.is_empty());
        assert_eq!(read(&folder, "a.txt").as_deref(), Some("one\n"));
        // One being written is still counted among those proposed.
        stage.view().files[0].became(Fate::Writing, None);
        stage.draw();
        stage.assert_shows(&["Changes proposed: 1"]);
    }

    #[test]
    fn a_deletion_that_cannot_be_kept_waits_for_its_own_tick() {
        let long = "x".repeat(history::LARGEST + 1);
        let folder = Folder::with(&[("a.txt", "one\n"), ("b.bin", "\0one"), ("c.txt", &long)]);
        let kept = Folder::with(&[]);
        let all = ["a.txt", "b.bin", "c.txt"];
        let deletions = || all.map(|p| change(&folder, p, None)).to_vec();
        let mut show = Show::of(&folder.0, proposals(&folder.0, deletions(), Kept::Text));
        show.history = Some(kept.0.clone());
        show.copies = Keeper::nowhere();
        let mut stage = show.stage();
        stage.assert_shows(&["This file will be deleted", "This is not text"]);
        stage.click(WRITE);
        // The one whose text is kept goes; its text is found again.
        assert_eq!(read(&folder, "a.txt"), None);
        let versions = history::versions(&kept.0, &folder.0.join("a.txt"));
        assert_eq!(versions.last().unwrap().text().as_deref(), Some("one\n"));
        assert!(read(&folder, "b.bin").is_some() && read(&folder, "c.txt").is_some());
        stage.assert_shows(&["Changes proposed: 2"]);
        // Knowing it, the person can.
        stage.view().files[1].accept(0, true);
        stage.click(WRITE);
        assert_eq!(read(&folder, "b.bin"), None);
        stage.assert_shows(&["VYRON can put the old file back only as long as"]);
        stage.click("Undo all");
        assert_eq!(read(&folder, "b.bin").as_deref(), Some("\0one"));
        assert_eq!(read(&folder, "a.txt").as_deref(), Some("one\n"));

        // Without a local history, all of them wait.
        let show = Show::of(&folder.0, proposals(&folder.0, deletions(), Kept::Nothing));
        assert!(show.files.iter().all(|f| !f.pieces[0].1));
        // One that is switched off since the agent ended is looked at too.
        let mut show = Show::of(&folder.0, proposals(&folder.0, deletions(), Kept::Text));
        show.copies = Keeper::nowhere();
        for _ in 0..2 {
            show.act(Want::Write);
            assert_eq!(show.fates(), [&Fate::Proposed; 3]);
        }
        assert!(all.iter().all(|p| read(&folder, p).is_some()));
        show.files[0].accept(0, true);
        show.act(Want::Write);
        assert_eq!(read(&folder, "a.txt"), None);
    }

    #[test]
    fn the_text_replaced_is_kept_and_what_is_no_text_says_so() {
        let folder = Folder::with(&[("a.txt", "one\r\n"), ("b.bin", "\0one")]);
        let kept = Folder::with(&[]);
        let changes = ["a.txt", "b.bin"].map(|p| change(&folder, p, Some(b"two\n")));
        let mut show = Show::of(&folder.0, proposals(&folder.0, changes.into(), Kept::Text));
        show.history = Some(kept.0.clone());
        show.copies = Keeper::nowhere();
        assert_eq!(show.files[0].notes(), []);
        let notes = [Note::Whole, Note::ShortUndo { deleted: false }];
        assert_eq!(show.files[1].notes(), notes);
        // A replacement is accepted from the start.
        show.act(Want::Write);
        assert_eq!(show.fates(), [&Fate::Open; 2]);
        // What was there, then what the agent wrote: neither is said to be a
        // save of the person.
        let versions = history::versions(&kept.0, &folder.0.join("a.txt"));
        let held = |v: &history::Version| (v.origin, v.text().unwrap());
        assert_eq!(
            versions.iter().map(held).collect::<Vec<_>>(),
            [
                (Origin::Before, "one\n".to_owned()),
                (Origin::Agent, "two\n".to_owned())
            ]
        );
        let by: Vec<By> = show.written.iter().map(|c| c.by).collect();
        assert_eq!(by, [By::Agent; 2]);
        assert_eq!(show.files[0].notes(), []);
        assert_eq!(show.files[1].notes(), &notes[1..]);
        // A file that moved is not put there: its text is not the last.
        std::fs::write(folder.0.join("a.txt"), "one\n").unwrap();
        let stale = change(&folder, "a.txt", None);
        std::fs::write(folder.0.join("a.txt"), "of the person\n").unwrap();
        show.files = proposals(&folder.0, vec![stale], Kept::Text);
        show.act(Want::Write);
        assert_eq!(read(&folder, "a.txt").as_deref(), Some("of the person\n"));
        let again = history::versions(&kept.0, &folder.0.join("a.txt"));
        assert_eq!(again.len(), versions.len());
    }

    /// What a private file held is kept as it always was when the person
    /// accepts to replace it; what is written in it is not.
    #[test]
    fn a_private_file_accepted_leaves_what_it_held_and_nothing_more() {
        let folder = Folder::with(&[(".env", "CITY=Lyon\n")]);
        let kept = Folder::with(&[]);
        let env = change(&folder, ".env", Some(b"CITY=Paris\n"));
        let mut show = Show::of(&folder.0, proposals(&folder.0, vec![env], Kept::Text));
        show.history = Some(kept.0.clone());
        show.act(Want::Write);
        assert_eq!(read(&folder, ".env").as_deref(), Some("CITY=Paris\n"));
        let versions = history::versions(&kept.0, &folder.0.join(".env"));
        let held = |v: &history::Version| (v.origin, v.text().unwrap());
        assert_eq!(
            versions.iter().map(held).collect::<Vec<_>>(),
            [(Origin::Before, "CITY=Lyon\n".to_owned())]
        );
        // Undone: nothing more is kept either.
        show.act(Want::Undo(vec![0]));
        assert_eq!(read(&folder, ".env").as_deref(), Some("CITY=Lyon\n"));
        assert_eq!(show.written.last().unwrap().by, By::Person);
        let after = history::versions(&kept.0, &folder.0.join(".env"));
        assert_eq!(after.len(), 1);
    }

    #[test]
    fn nothing_is_written_when_the_project_cannot_be() {
        let folder = Folder::with(&[("a.txt", "one\n"), ("b.txt", "one\n")]);
        let changes = || {
            let changes = ["a.txt", "b.txt"].map(|p| change(&folder, p, Some(b"two\n")));
            proposals(&folder.0, changes.into(), Kept::Text)
        };
        let trust = Locale::En.strings().command(CommandId::TrustFolder);
        for (may, line, button) in [
            (
                May::Elsewhere,
                "for the project shop",
                Some("Open this project"),
            ),
            (May::Untrusted, "This project is not trusted.", Some(trust)),
            (May::NotHeld, "is not ready yet", None),
            (May::Working, "Wait for the agent to finish", None),
        ] {
            let mut show = Show::of(&folder.0, changes());
            // One is written already.
            show.files.truncate(1);
            show.act(Want::Write);
            show.files.extend(changes().into_iter().skip(1));
            show.wanted.clear();
            show.how.may = may;
            let mut stage = show.stage();
            stage.assert_shows(&[line, "Changes proposed: 1"]);
            stage.assert_hides(&[WRITE, "Undo all"]);
            let undo = |text: &String| text == icons::DISCARD;
            assert!(!stage.texts().iter().any(undo), "nor for one file");
            for other in ["Open this project", trust] {
                assert_eq!(stage.shows(other), button == Some(other), "{may:?} {other}");
            }
            if let Some(button) = button {
                stage.click(button);
                let want = [Want::OpenProject, Want::Trust];
                let want = &want[usize::from(may == May::Untrusted)];
                assert_eq!(stage.view().wanted, std::slice::from_ref(want));
            }
            // It is read all the same, and can be refused.
            stage.click("b.txt  +1 −1");
            stage.assert_shows(&["− one", "+ two"]);
            stage.click("Refuse all");
            assert_eq!(stage.view().fates(), [&Fate::Open, &Fate::Refused]);
            assert_eq!(read(&folder, "a.txt").as_deref(), Some("two\n"));
            assert_eq!(read(&folder, "b.txt").as_deref(), Some("one\n"));
            stage.view().how.may = May::Yes;
            stage.draw();
            stage.assert_hides(&[line]);
            stage.click("Undo all");
            assert_eq!(read(&folder, "a.txt").as_deref(), Some("one\n"));
        }
    }

    #[test]
    fn undo_does_not_erase_what_was_typed_since() {
        let folder = Folder::with(&[("a.txt", "one\n"), ("b.txt", "one\n"), ("c.txt", "one\n")]);
        let changes = vec![
            change(&folder, "a.txt", Some(b"two\n")),
            change(&folder, "b.txt", Some(b"two\n")),
            change(&folder, "c.txt", None),
            change(&folder, "new.txt", Some(b"two\n")),
        ];
        let kept = Folder::with(&[]);
        let mut show = Show::of(&folder.0, proposals(&folder.0, changes, Kept::Text));
        show.history = Some(kept.0.clone());
        let mut stage = show.stage();
        stage.click(WRITE);
        // Changed since, open with text not saved, made again.
        std::fs::write(folder.0.join("a.txt"), "of the person\n").unwrap();
        stage.view().typing = vec!["b.txt".into()];
        std::fs::write(folder.0.join("c.txt"), "a new one\n").unwrap();
        stage.click("Undo all");
        assert_eq!(read(&folder, "a.txt").as_deref(), Some("of the person\n"));
        assert_eq!(read(&folder, "b.txt").as_deref(), Some("two\n"));
        assert_eq!(read(&folder, "c.txt").as_deref(), Some("a new one\n"));
        assert_eq!(read(&folder, "new.txt"), None, "nobody touched it");
        let told = |stage: &Stage<Show>| {
            let texts = stage.texts();
            let told = texts.iter().filter(|t| t.contains("did not put it back"));
            told.count()
        };
        assert_eq!(told(&stage), 3);
        stage.assert_shows(&["Undo all"]);
        // As VYRON left them again: undone.
        std::fs::write(folder.0.join("a.txt"), "two\n").unwrap();
        stage.view().typing.clear();
        std::fs::remove_file(folder.0.join("c.txt")).unwrap();
        stage.click("Undo all");
        for path in ["a.txt", "b.txt", "c.txt"] {
            assert_eq!(read(&folder, path).as_deref(), Some("one\n"), "{path}");
        }
        assert_eq!(told(&stage), 0);
        stage.assert_hides(&["Undo all"]);
    }

    #[test]
    fn the_changes_fit_a_narrow_panel_in_every_language() {
        let folder = Folder::with(&[("build.rs", "one\n"), ("b.bin", "\0one"), ("c.txt", "o\n")]);
        for locale in Locale::ALL {
            let changes = vec![
                change(&folder, "build.rs", Some(b"two\n")),
                change(&folder, "b.bin", None),
                change(&folder, "c.txt", Some(b"\0two")),
            ];
            let files = proposals(&folder.0, changes, Kept::Text);
            let mut show = Show::of(&folder.0, files);
            show.t = locale.strings();
            show.wide = 300.0;
            show.how.shown = 3;
            for note in [Note::Typing, Note::Moved, Note::NotWritten("no".into())] {
                show.files[2].note(note);
            }
            show.files
                .push(file_change(&folder.0, change(&folder, "d.txt", Some(b""))));
            let mut stage = show.stage();
            use May::{Elsewhere, NotHeld, Untrusted, Working, Yes};
            let why = || NotKept::Disk("no space left on this disk".into());
            for fate in [
                None,
                Some(Fate::NotWritten(why())),
                Some(Fate::NotUndone(why())),
            ] {
                if let Some(fate) = fate {
                    stage.view().files[2].became(fate, None);
                }
                for may in [Yes, Elsewhere, Untrusted, NotHeld, Working] {
                    stage.view().how.may = may;
                    stage.draw();
                    stage.assert_fits(300.0);
                }
            }
        }
    }
}
