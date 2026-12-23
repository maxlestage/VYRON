//! The changes an agent made or proposes, in the panel of the assistant: the
//! agent of VYRON, and those that are programs of their own. Each file is
//! read a piece at a time, ticked or not; only what is accepted is written,
//! and it can be undone as long as nobody changed the file since.
//!
//! [`list`] draws, and says what was clicked. It writes nothing: what is
//! looked at before a writing (the project open, its trust, the text not
//! saved) is looked at when the person clicks, by the window.

use egui::{Frame, Layout, Margin, RichText, ScrollArea, Ui};
use std::path::{Path, PathBuf};
use vyron_agent::review::{Piece, Unwritten, Written};
use vyron_agent::{Change, OnDisk, Proposed};
use vyron_core::i18n::fill;
use vyron_core::{CommandId, Strings};
use vyron_filesystem::history;
use vyron_filesystem::text::decode;
use vyron_panel::diff_view::{Row, diff_rows, paint_rows};
use vyron_panel::icons;
use vyron_panel::look::{Palette, mix};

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
    pub(crate) fate: Fate,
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

    /// Writes its pieces accepted: the file to read again, if it was
    /// written. Nothing accepted refuses it, and an error ends it.
    pub(crate) fn write(&mut self, root: &Path) -> Option<PathBuf> {
        match self.put(root) {
            Ok(path) => return path,
            Err(why) => {
                if why == Unwritten::Moved {
                    self.notes.push(Note::Moved);
                }
                self.fate = Fate::Failed(why.to_string());
            }
        }
        None
    }

    /// Writes its pieces accepted, and becomes the change written; refused
    /// when there is none.
    fn put(&mut self, root: &Path) -> Result<Option<PathBuf>, Unwritten> {
        let accepted: Vec<bool> = self.pieces.iter().map(|p| p.1).collect();
        match vyron_agent::review::write(root, &self.change, &accepted)? {
            Written::Done(change) => {
                let path = root.join(&change.path);
                *self = file_change(root, change);
                self.partly = accepted.contains(&false);
                Ok(Some(path))
            }
            Written::Nothing => {
                self.refuse();
                Ok(None)
            }
        }
    }

    fn refuse(&mut self) {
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
    /// Files changed on the disk: their documents follow.
    Reload(Vec<PathBuf>),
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
            made: change.before.is_none(),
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
    let (added, removed) = vyron_agent::counts(&before, &after);
    let old: Vec<&str> = before.lines().collect();
    let new: Vec<&str> = after.lines().collect();
    FileChange {
        made: change.before.is_none(),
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
        change,
    }
}

/// The text of these bytes, if the local history can give it back: text, and
/// not too long.
fn text_to_keep(bytes: &[u8]) -> Option<String> {
    let text = decode(bytes).ok().filter(|d| !d.lossy)?.text;
    (text.len() <= history::LARGEST).then_some(text)
}

/// The changes an external agent proposes, with what the person has to know
/// of each. Those that must not be accepted without being seen start
/// unticked: a file that runs code, and one whose only copy would be lost.
/// `kept` is whether the local history is on.
///
/// The lines of large files take a while: this is for the thread of the
/// agent, and not for the window.
pub fn proposals(root: &Path, changes: Vec<Change>, kept: bool) -> Vec<FileChange> {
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
        let to_keep = (change.before.as_ref()).is_none_or(|b| text_to_keep(b).is_some());
        let mut f = file_change(root, change);
        if whole {
            f.note(Note::Whole);
        }
        if runs(f.path()) {
            f.note(Note::Runs);
            f.untick();
        }
        if f.deleted && !(to_keep && kept) {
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
}

/// Puts what a file held in the local history, before it goes: whether it is
/// there to be found again.
fn keep_before(history: Option<&Path>, path: &Path, before: &[u8]) -> bool {
    let (Some(place), Some(text)) = (history, text_to_keep(before)) else {
        return false;
    };
    history::record(place, path, &text).is_ok()
        && (history::versions(place, path).last())
            .and_then(history::Version::text)
            .is_some_and(|last| last == text)
}

/// Writes what the person accepted of the files shown to them, and gives the
/// files written, to read again.
///
/// Only a file they unticked is refused, and only one that changed since the
/// agent read it is given up. The others that are not written stay proposed,
/// with why: one nobody decided on, one with text not saved, one the disk
/// refused, one whose text would be lost for good.
pub fn write_accepted(root: &Path, files: &mut [FileChange], rules: &Rules) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    for f in files.iter_mut().take(rules.shown) {
        if f.fate != Fate::Proposed {
            continue;
        }
        f.notes.retain(Note::lasts);
        if !f.pieces.iter().any(|p| p.1) {
            if f.touched || f.pieces.is_empty() {
                f.refuse();
            }
            continue;
        }
        if (rules.typing)(f.path()) {
            f.note(Note::Typing);
            continue;
        }
        let path = root.join(f.path());
        // One that changed since is not written: its text is not the last.
        let there = (f.change.before.as_deref())
            .filter(|before| OnDisk::of(&path).ok() == Some(OnDisk::of_bytes(before)));
        let lost = there.is_some_and(|before| !keep_before(rules.history, &path, before));
        let told = Note::ShortUndo { deleted: true };
        if lost && f.deleted && !f.notes.contains(&told) {
            f.untick();
            f.note(told);
            continue;
        }
        // Without a local history, the person knows that nothing is kept.
        let to_keep = there.is_some_and(|before| text_to_keep(before).is_some());
        let short = lost && (f.deleted || !to_keep || rules.history.is_some());
        match f.put(root) {
            Ok(Some(path)) => {
                if short {
                    f.note(Note::ShortUndo { deleted: false });
                }
                paths.push(path);
            }
            Ok(None) => {}
            Err(why @ (Unwritten::Moved | Unwritten::Already)) => {
                f.notes = vec![Note::Moved];
                f.fate = Fate::Failed(why.to_string());
            }
            Err(why) => f.note(Note::NotWritten(why.to_string())),
        }
    }
    paths
}

/// Puts back as they were the files written among `which`, and gives those
/// to read again. One that is no longer as VYRON left it, or that has text
/// not saved, is left alone: undoing it would erase the work of somebody.
pub fn undo(root: &Path, files: &mut [FileChange], which: &[usize], rules: &Rules) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    // The last changes first: a file made then changed goes back to nothing.
    for i in which.iter().rev() {
        let Some(f) = files.get_mut(*i).filter(|f| f.fate == Fate::Open) else {
            continue;
        };
        f.notes.retain(Note::lasts);
        let path = root.join(f.path());
        let same = f.written.is_some() && OnDisk::of(&path).ok() == f.written;
        if !same || (rules.typing)(f.path()) {
            f.note(Note::UndoMoved);
            continue;
        }
        match vyron_agent::revert(root, &f.change) {
            Ok(()) => {
                f.fate = Fate::Undone;
                f.notes.clear();
            }
            // It can be tried again.
            Err(e) => f.note(Note::NotWritten(e.to_string())),
        }
        paths.push(path);
    }
    paths
}

/// Refuses every change proposed: nothing is written.
pub fn refuse_all(files: &mut [FileChange]) {
    let proposed = files.iter_mut().filter(|f| f.fate == Fate::Proposed);
    proposed.for_each(FileChange::refuse);
}

/// Keeps every change written: they are not to undo any more.
pub fn keep_all(files: &mut [FileChange]) {
    for f in files.iter_mut().filter(|f| f.fate == Fate::Open) {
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
    let count = |fate: Fate| files.iter().filter(|f| f.fate == fate).count();
    let (open, proposed) = (count(Fate::Open) > 0, count(Fate::Proposed));
    let writes = how.may == May::Yes;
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
                    .filter(|f| !matches!(f.fate, Fate::Refused | Fate::Undone))
                    .count();
                ui.label(
                    RichText::new(fill(t.agent_changes, &[&changed]))
                        .strong()
                        .size(12.5),
                );
            }
            if proposed > 0 || open {
                want = held(ui, how, t, colors);
            }
            if proposed > 0 {
                ui.horizontal_wrapped(|ui| {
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
                    if ui
                        .button(format!("{}  {}", icons::CHECK, t.agent_keep))
                        .clicked()
                    {
                        want = Some(Want::KeepAll);
                    }
                    if writes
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
    let absent = f.made && matches!(f.fate, Fate::Proposed | Fate::Refused);
    ui.horizontal(|ui| {
        // The buttons first, from the right: the name takes what is left.
        ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
            let small = |text: &str| RichText::new(text).size(11.0).color(colors.text_muted);
            match &f.fate {
                Fate::Open => {
                    if how.may == May::Yes
                        && vyron_panel::chrome::icon_button(
                            ui,
                            icons::DISCARD,
                            t.agent_revert,
                            20.0,
                            false,
                            colors,
                        )
                        .clicked()
                    {
                        want = Some(Want::Undo(vec![place.1]));
                    }
                }
                Fate::Proposed => {
                    let mut all = f.pieces.iter().all(|p| p.1);
                    if ui
                        .checkbox(&mut all, "")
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
        let text = RichText::new(text).size(11.5).color(color);
        ui.add(egui::Label::new(text).wrap());
    }
    if f.open && !f.pieces.is_empty() {
        let n = f.pieces.len();
        for (k, (_, yes, rows)) in f.pieces.iter_mut().enumerate() {
            let title = fill(t.agent_piece, &[&(k + 1), &n]);
            if f.fate != Fate::Proposed {
                // Refused, or given up: its lines are nowhere else.
                ui.label(RichText::new(title).color(colors.text_muted));
            } else if ui.checkbox(yes, title).changed() {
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
    use vyron_core::Locale;
    use vyron_panel::fake::Fake;

    /// The changes on stage, with the window that does what is clicked.
    struct Show {
        root: PathBuf,
        files: Vec<FileChange>,
        how: How,
        typing: Vec<String>,
        history: Option<PathBuf>,
        wanted: Vec<Want>,
        t: &'static Strings,
        wide: f32,
    }

    impl Show {
        fn of(root: &Path, files: Vec<FileChange>) -> Show {
            Show {
                root: root.to_path_buf(),
                files,
                how: How {
                    shown: PAGE,
                    may: May::Yes,
                    project: "shop".into(),
                },
                typing: Vec::new(),
                history: None,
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
            };
            match &want {
                Want::Write => drop(write_accepted(&self.root, &mut self.files, &rules)),
                Want::Undo(which) => drop(undo(&self.root, &mut self.files, which, &rules)),
                Want::RefuseAll => refuse_all(&mut self.files),
                Want::KeepAll => keep_all(&mut self.files),
                Want::More => self.how.shown += PAGE,
                Want::Open(_) | Want::OpenProject | Want::Trust => {}
            }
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
        let files = proposals(&folder.0, changes.into(), true);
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
        let files = proposals(&folder.0, changes.collect(), true);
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
        let mut show = Show::of(&folder.0, proposals(&folder.0, changes.into(), true));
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
            true,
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
        let mut stage = Show::of(&folder.0, proposals(&folder.0, changes, true)).stage();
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
        let files = proposals(&folder.0, vec![new], true);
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
    fn a_deletion_that_cannot_be_kept_waits_for_its_own_tick() {
        let long = "x".repeat(history::LARGEST + 1);
        let folder = Folder::with(&[("a.txt", "one\n"), ("b.bin", "\0one"), ("c.txt", &long)]);
        let kept = Folder::with(&[]);
        let all = ["a.txt", "b.bin", "c.txt"];
        let deletions = || all.map(|p| change(&folder, p, None)).to_vec();
        let mut show = Show::of(&folder.0, proposals(&folder.0, deletions(), true));
        show.history = Some(kept.0.clone());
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
        let show = Show::of(&folder.0, proposals(&folder.0, deletions(), false));
        assert!(show.files.iter().all(|f| !f.pieces[0].1));
        // One that is switched off since the agent ended is looked at too.
        let mut show = Show::of(&folder.0, proposals(&folder.0, deletions(), true));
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
        let mut show = Show::of(&folder.0, proposals(&folder.0, changes.into(), true));
        show.history = Some(kept.0.clone());
        assert_eq!(show.files[0].notes(), []);
        let notes = [Note::Whole, Note::ShortUndo { deleted: false }];
        assert_eq!(show.files[1].notes(), notes);
        // A replacement is accepted from the start.
        show.act(Want::Write);
        assert_eq!(show.fates(), [&Fate::Open; 2]);
        let versions = history::versions(&kept.0, &folder.0.join("a.txt"));
        assert_eq!(versions.last().unwrap().text().as_deref(), Some("one\n"));
        assert_eq!(show.files[0].notes(), []);
        assert_eq!(show.files[1].notes(), &notes[1..]);
        // A file that moved is not put there: its text is not the last.
        std::fs::write(folder.0.join("a.txt"), "one\n").unwrap();
        let stale = change(&folder, "a.txt", None);
        std::fs::write(folder.0.join("a.txt"), "of the person\n").unwrap();
        show.files = proposals(&folder.0, vec![stale], true);
        show.act(Want::Write);
        assert_eq!(read(&folder, "a.txt").as_deref(), Some("of the person\n"));
        let again = history::versions(&kept.0, &folder.0.join("a.txt"));
        assert_eq!(again.len(), versions.len());
    }

    #[test]
    fn nothing_is_written_when_the_project_cannot_be() {
        let folder = Folder::with(&[("a.txt", "one\n"), ("b.txt", "one\n")]);
        let changes = || {
            let changes = ["a.txt", "b.txt"].map(|p| change(&folder, p, Some(b"two\n")));
            proposals(&folder.0, changes.into(), true)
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
        let mut show = Show::of(&folder.0, proposals(&folder.0, changes, true));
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
            let files = proposals(&folder.0, changes, true);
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
            for may in [Yes, Elsewhere, Untrusted, NotHeld, Working] {
                stage.view().how.may = may;
                stage.draw();
                stage.assert_fits(300.0);
            }
        }
    }
}
