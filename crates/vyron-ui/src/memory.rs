//! Project Memory: the notes, decisions and warnings of the team, kept in
//! `.vyron/memory.json` (`vyron-understand`). Its window, and the pins shown
//! at the end of their lines in the editor, which follow the code as it
//! changes. People answer an entry and settle it there; what the others wrote
//! since is said, and what a merge of Git leaves in two is put together.

mod past;

pub use vyron_editor_view::memory::{DocPins, PinMark, kind_color, kind_icon};

use crate::document::Document;
use crate::look::{Palette, mix};
use crate::modal::{self, chip};
use crate::workbench::Workbench;
use egui::{Frame, Margin, RichText, ScrollArea, Stroke, Ui};
use std::collections::{HashMap, HashSet};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};
use vyron_core::Strings;
use vyron_core::folded;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_filesystem::{By, Changes, Door};
use vyron_git::{Change, GitError, Repo, Status};
use vyron_understand::memory::{self, Entry, FILE, Kind, Memory, Pin, Reply, Settled, Task};

fn kind_name(kind: Kind, t: &Strings) -> &'static str {
    match kind {
        Kind::Note => t.pm_note,
        Kind::Decision => t.pm_decision,
        Kind::Warning => t.pm_warning,
    }
}

/// An entry being written.
#[derive(Debug, Clone, Default)]
pub struct Form {
    /// The entry changed; None for a new one.
    pub id: Option<u64>,
    /// What it is.
    pub kind: Kind,
    /// Its title.
    pub title: String,
    /// Its text.
    pub body: String,
    /// Its line.
    pub pin: Option<Pin>,
    /// Whether it is something to do, and by whom.
    pub task: Option<Task>,
    focused: bool,
}

/// The Project Memory window, and the memory of the project open.
#[derive(Default)]
pub struct MemoryState {
    /// Whether the window is open.
    pub open: bool,
    /// The root of the project, as the tree gives it.
    pub root: Option<PathBuf>,
    /// The same, with its links followed.
    canonical: Option<PathBuf>,
    /// The memory.
    pub memory: Memory,
    /// The memory as its file was read or written last.
    read: Memory,
    /// Why its file cannot be read: it is then never written over.
    pub error: Option<String>,
    /// Changes each time the memory does.
    pub generation: u64,
    stamp: Option<SystemTime>,
    checked: Option<Instant>,
    /// The kind shown; None for all.
    pub filter: Option<Kind>,
    /// Only what is to do is shown.
    pub to_do: bool,
    /// Those who may do something: who wrote there, and the team.
    people: Vec<String>,
    /// The search.
    pub search: String,
    /// The entry being written.
    pub form: Option<Form>,
    /// Those being written in the projects left.
    forms: HashMap<PathBuf, Form>,
    /// The entries whose line is gone.
    pub lost: HashSet<u64>,
    /// The entry shown framed.
    pub focus: Option<u64>,
    /// The list scrolls to it, once.
    scroll: bool,
    /// The entry about to be deleted, once more clicked.
    sure: Option<u64>,
    /// The entries settled are shown, in place of the others.
    pub settled: bool,
    /// The entry being answered, and what is typed.
    pub answer: Option<Answer>,
    /// What the others wrote, that the person has not read yet.
    pub news: HashSet<u64>,
    /// The file as it was when its two sides were last put together.
    joined: Option<SystemTime>,
    /// What became of the entries is shown, in place of them.
    pub(crate) past: Option<past::View>,
}

/// A reply being written.
#[derive(Debug, Clone, Default)]
pub struct Answer {
    /// The entry it answers.
    pub to: u64,
    /// What it says.
    pub text: String,
    focused: bool,
}

impl MemoryState {
    /// The file of an open document, as the memory names it.
    fn key(&self, path: &Path) -> Option<String> {
        let root = self.root.as_deref()?;
        memory::key(root, path)
            .or_else(|| memory::key(self.canonical.as_deref()?, path))
            .or_else(|| {
                memory::key(
                    self.canonical.as_deref()?,
                    &std::fs::canonicalize(path).ok()?,
                )
            })
    }

    /// The pins of a document, found in its text as it is.
    fn pins_of(&self, doc: &Document) -> Vec<PinMark> {
        let Some(key) = doc.path.as_deref().and_then(|p| self.key(p)) else {
            return Vec::new();
        };
        let rope = doc.buffer.rope();
        self.memory
            .pinned_to(&key)
            .filter_map(|e| {
                let pin = e.pin.as_ref()?;
                let line = memory::locate(pin, rope.len_lines(), |i| rope.line(i))?;
                Some(PinMark {
                    id: e.id,
                    line,
                    kind: e.kind,
                    title: e.title.clone(),
                    body: e.body.clone(),
                })
            })
            .collect()
    }
}

fn stamp(root: &Path) -> Option<SystemTime> {
    std::fs::metadata(memory::path(root))
        .and_then(|m| m.modified())
        .ok()
}

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

impl Workbench {
    /// The name the person writes under: the one Git signs commits with.
    fn memory_author(&self) -> String {
        let root = self.understand.memory.root.as_deref();
        root.and_then(vyron_git::user_name).unwrap_or_default()
    }

    /// Reads the memory of the project again. The entry being written stays:
    /// Git may change the file while the person types.
    fn memory_load(&mut self) {
        let newer = self.strings().sf_newer_file;
        let state = &mut self.understand.memory;
        state.generation += 1;
        state.lost.clear();
        let Some(root) = state.root.clone() else {
            state.memory = Memory::default();
            state.read = Memory::default();
            state.error = None;
            return;
        };
        state.stamp = stamp(&root);
        match Memory::load(&root) {
            Ok(m) => {
                state.read = m.clone();
                state.memory = m;
                state.error = None;
                self.memory_news(&root);
            }
            Err(e) => {
                let is_newer = e == memory::NEWER;
                state.memory = Memory::default();
                state.error = Some(if is_newer { newer.to_owned() } else { e });
                if is_newer {
                    self.tell_newer(&memory::path(&root));
                }
            }
        }
    }

    /// Says what the others wrote since the person last read the memory of the
    /// project. The first time it is opened, nothing is new.
    fn memory_news(&mut self, root: &Path) {
        let Some(read) = self.state.notes_read(root).map(<[u64]>::to_vec) else {
            return self.memory_is_read();
        };
        let new = |id: &u64| !read.contains(id);
        let state = &self.understand.memory;
        // Git runs only where the person trusts what is there.
        let me = (state.memory.ids().any(|id| new(&id)) && !self.is_restricted())
            .then(|| vyron_git::user_name(root))
            .flatten();
        let theirs = |id: u64, author: &str| new(&id) && me.as_deref() != Some(author);
        let mut news = HashSet::new();
        for e in &state.memory.entries {
            let replies = e.replies.iter().map(|r| (r.id, r.author.as_str()));
            let all = std::iter::once((e.id, e.author.as_str())).chain(replies);
            news.extend(all.filter(|(id, who)| theirs(*id, who)).map(|(id, _)| id));
        }
        let state = &mut self.understand.memory;
        let more = news.iter().any(|id| !state.news.contains(id));
        state.news = news;
        if more && !state.open {
            let text = fill(
                self.strings().pm_news,
                &[&self.understand.memory.news.len()],
            );
            self.say(Level::Info, text);
        }
    }

    /// Keeps that all the memory holds was read.
    fn memory_is_read(&mut self) {
        let state = &mut self.understand.memory;
        state.news.clear();
        let Some(root) = state.root.clone().filter(|_| state.error.is_none()) else {
            return;
        };
        let mut ids: Vec<u64> = state.memory.ids().collect();
        ids.sort_unstable();
        if self.state.notes_read(&root) != Some(&ids) {
            self.online_change_git_anyway(|state| state.read_notes(&root, ids.clone()));
        }
    }

    /// Git stopped on the file of the memory, which two branches changed: what
    /// both wrote is put together, and staged. Whatever else it stopped on is
    /// left to the person.
    pub(crate) fn memory_join(&mut self, status: &Status) {
        let state = &self.understand.memory;
        let (Some(root), Some(repo)) = (state.root.clone(), self.git.state.repo.clone()) else {
            return;
        };
        let file = memory::path(&root);
        let Some(rel) = repo.relative(&file) else {
            return;
        };
        let mut files = status.files.iter();
        let split = files.any(|f| f.path == rel && f.change() == Some(Change::Conflict));
        let now = stamp(&root);
        if !split || self.git.state.action.is_some() || now == state.joined {
            return;
        }
        self.understand.memory.joined = now;
        let done = self.strings().pm_joined;
        self.git_action(crate::git::Touch::File(rel), move |repo| {
            join(repo, &root).map(|joined| match joined {
                true => done.to_owned(),
                false => String::new(),
            })
        });
    }

    /// How many times the memory changed; none when it cannot be read, or
    /// when its file is only online.
    pub(crate) fn memory_turn(&self) -> Option<u64> {
        let state = &self.understand.memory;
        let root = state.root.as_deref().filter(|_| state.error.is_none())?;
        let file = memory::path(root);
        let away = self.away().is_some_and(|away| away.contains(&file));
        (!away).then_some(state.generation)
    }

    /// The memory, as its file has it.
    pub(crate) fn memory_text(&self) -> Option<String> {
        self.memory_turn()?;
        self.understand.memory.memory.text().ok()
    }

    /// Puts what came from the others with what the person wrote since `read`.
    pub(crate) fn memory_take(&mut self, read: &str, now: &str) -> bool {
        let (Ok(read), Ok(now)) = (Memory::parse(read), Memory::parse(now)) else {
            return false;
        };
        let Some(root) = self.understand.memory.root.clone() else {
            return false;
        };
        if self.memory_turn().is_none() {
            return false;
        }
        let state = &mut self.understand.memory;
        let mut all = state.memory.put_on(&read, now);
        all.check(&root);
        if all != state.memory {
            state.memory = all;
            if !self.memory_write() {
                return false;
            }
            self.memory_news(&root);
        }
        true
    }

    /// Writes what the person just said: it is not news for them.
    fn memory_said(&mut self) -> bool {
        let written = self.memory_write();
        if written && self.understand.memory.news.is_empty() {
            self.memory_is_read();
        }
        written
    }

    /// Writes the memory; the pins of the documents are put again. False when
    /// Git brought a file that is not to be written over: what is in memory is
    /// gone then, and the window says why.
    fn memory_write(&mut self) -> bool {
        let written = self.memory_put();
        written.map(|told| self.files_changed(told)).is_ok()
    }

    /// The same: what was written, to be told, or an error when it was
    /// changed elsewhere, and read again.
    fn memory_put(&mut self) -> Result<Changes, ()> {
        let nothing = Changes::new(By::Person);
        let state = &mut self.understand.memory;
        state.generation += 1;
        let (Some(root), None) = (state.root.clone(), &state.error) else {
            return Ok(nothing);
        };
        if self.online_keeps_from_writing(&memory::path(&root)) {
            return Ok(nothing);
        }
        // Git may have changed the file since it was read: what it brought is
        // kept, with what is changed here.
        let state = &mut self.understand.memory;
        if let Ok(now) = Memory::load(&root)
            && now != state.read
        {
            state.memory = state.memory.put_on(&state.read, now.clone());
            state.read = now;
            if state.memory == state.read {
                state.stamp = stamp(&root);
                return Ok(nothing);
            }
        }
        let mut door = self.notes_door(&root);
        let state = &mut self.understand.memory;
        let saved = state.memory.save(&mut door, &root);
        let told = door.close();
        let Err(e) = saved else {
            state.read = state.memory.clone();
            state.stamp = stamp(&root);
            return Ok(told);
        };
        // The band says it for one of a newer VYRON.
        if e.kind() != ErrorKind::Unsupported {
            let t = self.strings();
            let text = fill(t.pm_saved_error, &[&t.plain(&e.to_string())]);
            self.say(Level::Error, text);
        }
        let changed = matches!(e.kind(), ErrorKind::Unsupported | ErrorKind::InvalidData);
        if changed {
            self.memory_load();
            return Err(());
        }
        Ok(told)
    }

    /// The door for what the person writes about a project, the memory and the
    /// tours: it goes with the code in Git, and has no versions of its own.
    pub(crate) fn notes_door(&self, root: &Path) -> Door {
        Door::of_project(root, By::Person, None).with_away(self.away().cloned())
    }

    /// Each frame: the memory of the project open, read again when its file
    /// changes; the pins of the open documents.
    pub(crate) fn memory_poll(&mut self) {
        let root = self.explorer.tree.as_ref().map(|t| t.root().to_path_buf());
        if root != self.understand.memory.root {
            self.understand.memory.canonical =
                root.as_deref().and_then(|r| std::fs::canonicalize(r).ok());
            let state = &mut self.understand.memory;
            let left = std::mem::replace(&mut state.root, root);
            let written = |f: &Form| !(f.title.trim().is_empty() && f.body.trim().is_empty());
            if let Some((left, form)) = left.zip(state.form.take().filter(written)) {
                state.forms.insert(left, form);
            }
            let back = state
                .root
                .as_ref()
                .and_then(|root| state.forms.remove(root));
            state.form = back;
            self.memory_load();
        } else if let Some(root) = &self.understand.memory.root
            && self
                .understand
                .memory
                .checked
                .is_none_or(|at| at.elapsed() > Duration::from_secs(2))
        {
            // Changed by git, or by hand.
            self.understand.memory.checked = Some(Instant::now());
            if stamp(root) != self.understand.memory.stamp {
                self.memory_load();
            }
        }
        let generation = self.understand.memory.generation;
        for i in 0..self.docs.len() {
            if self.docs[i].pins.generation != generation {
                let marks = self.understand.memory.pins_of(&self.docs[i]);
                let doc = &mut self.docs[i];
                let version = doc.buffer.version();
                let rope = doc.buffer.rope().clone();
                doc.pins.set(marks, &rope, version, generation);
            }
        }
    }

    /// A document was saved: its pins are written where their lines are now.
    /// What was written, if one of them moved: it is told with the document.
    pub(crate) fn memory_saved(&mut self, index: usize) -> Changes {
        let nothing = Changes::new(By::Person);
        let doc = &self.docs[index];
        if doc.pins.marks.is_empty() || self.understand.memory.error.is_some() {
            return nothing;
        }
        let rope = doc.buffer.rope();
        let mut changed = false;
        for m in &doc.pins.marks {
            let Some(pin) = self
                .understand
                .memory
                .memory
                .get_mut(m.id)
                .and_then(|e| e.pin.as_mut())
            else {
                continue;
            };
            let code = rope.line(m.line).trim().to_owned();
            if pin.line != m.line + 1 || pin.code != code {
                pin.line = m.line + 1;
                pin.code = code;
                changed = true;
            }
        }
        let written = changed.then(|| self.memory_put());
        written.and_then(Result::ok).unwrap_or(nothing)
    }

    /// Opens Project Memory, on an entry if one is given.
    pub(crate) fn show_memory(&mut self, focus: Option<u64>) {
        self.understand.memory.open = true;
        // There may be more commits since.
        if let Some(past) = &mut self.understand.memory.past {
            past.again();
        }
        self.understand.memory.people = self.memory_people();
        self.understand.memory.focus = focus;
        self.understand.memory.scroll = focus.is_some();
        self.understand.memory.sure = None;
        if let Some(root) = self.understand.memory.root.clone()
            && self.understand.memory.error.is_none()
        {
            let (moved, lost) = self.understand.memory.memory.check(&root);
            // The lines of the open documents, maybe not saved, count too.
            self.understand.memory.lost = lost
                .into_iter()
                .filter(|id| {
                    !self
                        .docs
                        .iter()
                        .any(|d| d.pins.marks.iter().any(|m| m.id == *id))
                })
                .collect();
            if moved {
                self.memory_write();
            }
        }
    }

    /// The names of those who may do something in this project: the person,
    /// who wrote there, and who is in the team that shares it.
    fn memory_people(&self) -> Vec<String> {
        let mut all = vec![self.memory_author()];
        all.extend(self.understand.team.people());
        for e in &self.understand.memory.memory.entries {
            all.extend(e.task.iter().map(|task| task.who.clone()));
            all.push(e.author.clone());
            all.extend(e.replies.iter().map(|r| r.author.clone()));
        }
        let mut seen = HashSet::new();
        all.retain(|name| !name.is_empty() && seen.insert(name.clone()));
        all.truncate(40);
        all
    }

    /// Writes a new entry, pinned to the line of the caret.
    pub(crate) fn pin_note(&mut self) {
        let pin = self.active_document().and_then(|doc| {
            let key = self.understand.memory.key(doc.path.as_deref()?)?;
            let rope = doc.buffer.rope();
            let line = rope.char_to_line(doc.buffer.selection().head);
            Some(Pin {
                file: key,
                line: line + 1,
                code: rope.line(line).trim().to_owned(),
                rest: Default::default(),
            })
        });
        self.show_memory(None);
        if self.understand.memory.error.is_some() {
            // Nothing can be written there: the window says why.
            return;
        }
        self.understand.memory.form = Some(Form {
            pin,
            ..Form::default()
        });
    }
}

/// Puts together the two sides of the memory that a merge left apart. False
/// when one of them cannot be read: Git keeps its conflict.
fn join(repo: &Repo, root: &Path) -> Result<bool, GitError> {
    let file = memory::path(root);
    let read = |side: Option<Vec<u8>>| {
        let Some(bytes) = side else {
            return Some(Memory::default());
        };
        Memory::parse(std::str::from_utf8(&bytes).ok()?).ok()
    };
    let Some([Some(base), Some(ours), Some(theirs)]) = repo.sides(&file).map(|all| all.map(read))
    else {
        return Ok(false);
    };
    // The pins are found again in the files as they are now.
    let mut all = Memory::together(&base, &ours, theirs);
    all.check(root);
    let text = all.text().map_err(|e| GitError::Failed(e.to_string()))?;
    repo.solve(&file, text.as_bytes()).map(|()| true)
}

/// What is asked in the window, done once it is drawn.
enum Ask {
    Answer(u64, String),
    Settle(u64, bool),
    Save(Box<Form>),
    Delete(u64),
    Goto(String, usize),
}

/// The window of Project Memory.
pub fn window(wb: &mut Workbench, ctx: &egui::Context, t: &'static Strings, colors: &Palette) {
    if !wb.understand.memory.open {
        return;
    }
    let subtitle = if wb.understand.memory.root.is_some() && wb.understand.memory.error.is_none() {
        fill(t.pm_summary, &[&wb.understand.memory.memory.entries.len()])
    } else {
        String::new()
    };
    past::poll(wb);
    let mut asks = Vec::new();
    let escape = ctx.input(|i| i.key_pressed(egui::Key::Escape));
    // Notes that are only online are not "no note". By the list and what was
    // last read: nothing looks at the disk here.
    let file = (wb.understand.memory.root.as_deref()).map(memory::path);
    let online = wb.understand.memory.stamp.is_none()
        && (wb.away().zip(file)).is_some_and(|(away, file)| away.contains(&file));
    let elsewhere = wb.only_elsewhere();
    modal::not_read(ctx, online.then(|| format!("{FILE} · {}", elsewhere)));
    let state = &mut wb.understand.memory;
    let header = modal::show(
        ctx,
        "vyron-memory",
        t,
        colors,
        (crate::icons::PINNED, t.pm_title, &subtitle),
        (860.0, 640.0),
        Some(t.pw_refresh),
        |ui| {
            if state.root.is_none() {
                ui.label(RichText::new(t.tm_no_folder).color(colors.text_muted));
                return;
            }
            if let Some(e) = &state.error {
                ui.label(RichText::new(fill(t.pm_unreadable, &[&FILE, e])).color(colors.error));
                // What was being typed can be copied, or saved once the file
                // can be read.
                if let Some(form) = &mut state.form {
                    ui.add_space(8.0);
                    if form_ui(ui, form, (false, &state.people), t, colors) == Some(false) {
                        state.form = None;
                    }
                }
                return;
            }
            toolbar(ui, state, t, colors);
            ui.add_space(6.0);
            if state.past.is_some() {
                past::show(ui, state, t, colors);
                return;
            }
            if let Some(form) = &mut state.form {
                match form_ui(ui, form, (true, &state.people), t, colors) {
                    Some(true) => {
                        asks.push(Ask::Save(Box::new(form.clone())));
                    }
                    Some(false) => state.form = None,
                    None => {}
                }
                ui.add_space(8.0);
            }
            list(ui, state, t, colors, &mut asks);
        },
    );
    let mut close = header.close;
    if escape && wb.understand.memory.form.is_some() {
        // Escape gives up the entry being written, not the window.
        wb.understand.memory.form = None;
        close = false;
    } else if escape && wb.understand.memory.answer.take().is_some() {
        close = false;
    }
    if header.refresh {
        if let Some(past) = &mut wb.understand.memory.past {
            past.again();
        }
        wb.memory_load();
        wb.show_memory(None);
    }
    for ask in asks {
        match ask {
            Ask::Answer(id, text) => {
                let author = wb.memory_author();
                let m = &mut wb.understand.memory.memory;
                let reply = Reply {
                    id: m.new_id(now_ms()),
                    text,
                    author,
                    time: now_secs(),
                    ..Reply::default()
                };
                if let Some(e) = m.get_mut(id) {
                    e.replies.push(reply);
                }
                if wb.memory_said() {
                    wb.understand.memory.answer = None;
                }
            }
            Ask::Settle(id, settled) => {
                let by = settled.then(|| Settled {
                    by: wb.memory_author(),
                    time: now_secs(),
                    ..Settled::default()
                });
                if let Some(e) = wb.understand.memory.memory.get_mut(id) {
                    e.settled = by;
                }
                wb.memory_said();
            }
            Ask::Save(form) => {
                let author = wb.memory_author();
                let m = &mut wb.understand.memory.memory;
                let typed = form.clone();
                let title = form.title.trim().to_owned();
                let body = form.body.trim().to_owned();
                match form.id.and_then(|id| m.get_mut(id)) {
                    Some(e) => {
                        e.kind = form.kind;
                        e.title = title;
                        e.body = body;
                        e.pin = form.pin;
                        e.task = form.task;
                    }
                    None => {
                        let id = m.new_id(now_ms());
                        m.entries.push(Entry {
                            id,
                            kind: form.kind,
                            title,
                            body,
                            pin: form.pin,
                            task: form.task,
                            author,
                            time: now_secs(),
                            ..Entry::default()
                        });
                        wb.understand.memory.focus = Some(id);
                        wb.understand.memory.scroll = true;
                    }
                }
                if let Some(id) = form.id {
                    wb.understand.memory.lost.remove(&id);
                }
                // What was typed does not go with a file that cannot be read.
                let written = wb.memory_said();
                wb.understand.memory.form = (!written).then_some(*typed);
            }
            Ask::Delete(id) => {
                wb.understand.memory.memory.remove(id);
                wb.memory_said();
            }
            Ask::Goto(file, line) => {
                let root = wb.understand.memory.root.clone().unwrap_or_default();
                wb.understand.memory.open = false;
                wb.open_at(root.join(file), line.saturating_sub(1), 0);
                return;
            }
        }
    }
    if close {
        wb.understand.memory.open = false;
        wb.understand.memory.form = None;
        wb.understand.memory.answer = None;
        wb.understand.memory.focus = None;
        wb.focus_editor = true;
        wb.memory_is_read();
    }
}

fn toolbar(ui: &mut Ui, state: &mut MemoryState, t: &'static Strings, colors: &Palette) {
    ui.horizontal(|ui| {
        let new = egui::Button::new(
            RichText::new(format!("{}  {}", crate::icons::ADD, t.pm_new)).color(colors.accent_text),
        )
        .fill(colors.accent);
        if ui.add_enabled(state.form.is_none(), new).clicked() {
            state.form = Some(Form::default());
        }
        ui.separator();
        let all = state.memory.those_settled(false).count();
        let shown = state.filter.is_none() && !state.settled && !state.to_do;
        if ui
            .selectable_label(shown, format!("{} {all}", t.pm_all))
            .clicked()
        {
            state.filter = None;
            state.settled = false;
            state.to_do = false;
        }
        for kind in Kind::ALL {
            let n = state.memory.count(kind);
            let text = RichText::new(format!("{} {} {n}", kind_icon(kind), kind_name(kind, t)))
                .color(kind_color(kind, colors));
            if ui
                .selectable_label(state.filter == Some(kind), text)
                .clicked()
            {
                state.filter = if state.filter == Some(kind) {
                    None
                } else {
                    Some(kind)
                };
                state.settled = false;
            }
        }
        let to_do = state.memory.those_settled(false);
        let to_do = to_do.filter(|e| e.task.is_some()).count();
        if to_do > 0 || state.to_do {
            let text = format!("{} {} {to_do}", crate::icons::CHECK, t.pm_task);
            if ui.selectable_label(state.to_do, text).clicked() {
                state.to_do = !state.to_do;
                state.settled = false;
            }
        }
        let shown = state.past.is_some();
        let text = format!("{} {}", crate::icons::HISTORY, t.pm_past);
        let past = ui.selectable_label(shown, text);
        if past.on_hover_text(t.pm_past_help).clicked() {
            state.past = (!shown).then(past::View::default);
        }
        let settled = state.memory.those_settled(true).count();
        if settled > 0 || state.settled {
            let text = format!("{} {settled}", t.pm_settled);
            if ui.selectable_label(state.settled, text).clicked() {
                state.settled = !state.settled;
                state.filter = None;
                state.to_do = false;
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add(
                egui::TextEdit::singleline(&mut state.search)
                    .hint_text(t.pm_search)
                    .desired_width(220.0),
            );
        });
    });
}

/// The form of an entry: Some(true) to save it, when it `can` be, Some(false)
/// to give up. `people`: who may do it.
fn form_ui(
    ui: &mut Ui,
    form: &mut Form,
    (can, people): (bool, &[String]),
    t: &'static Strings,
    colors: &Palette,
) -> Option<bool> {
    let mut done = None;
    Frame::new()
        .fill(mix(colors.surface, colors.background, 0.5))
        .stroke(Stroke::new(1.0, mix(colors.border, colors.accent, 0.5)))
        .corner_radius(10)
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                for kind in Kind::ALL {
                    let on = form.kind == kind;
                    let color = if on {
                        kind_color(kind, colors)
                    } else {
                        colors.text_muted
                    };
                    let text = RichText::new(format!("{} {}", kind_icon(kind), kind_name(kind, t)))
                        .color(color);
                    if ui.selectable_label(on, text).clicked() {
                        form.kind = kind;
                    }
                }
            });
            ui.add_space(4.0);
            let title = ui.add(
                egui::TextEdit::singleline(&mut form.title)
                    .hint_text(t.pm_title_hint)
                    .desired_width(f32::INFINITY),
            );
            if !form.focused {
                form.focused = true;
                title.request_focus();
            }
            ui.add(
                egui::TextEdit::multiline(&mut form.body)
                    .hint_text(t.pm_body_hint)
                    .desired_rows(3)
                    .desired_width(f32::INFINITY),
            );
            to_do(ui, &mut form.task, people, t);
            ui.horizontal(|ui| {
                match &form.pin {
                    Some(pin) => {
                        ui.label(RichText::new(crate::icons::PIN).color(colors.accent));
                        ui.label(
                            RichText::new(fill(
                                t.pm_pinned,
                                &[&format!("{}:{}", pin.file, pin.line)],
                            ))
                            .color(colors.text_muted),
                        );
                        if !pin.code.is_empty() {
                            let code: String = pin.code.chars().take(60).collect();
                            ui.label(
                                RichText::new(code)
                                    .monospace()
                                    .size(11.0)
                                    .color(colors.text_muted),
                            );
                        }
                        if ui.small_button(t.pm_unpin).clicked() {
                            form.pin = None;
                        }
                    }
                    None => {
                        ui.label(RichText::new(t.pm_whole).color(colors.text_muted));
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let ready = can && !form.title.trim().is_empty();
                    let enter = title.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if ui.add_enabled(ready, egui::Button::new(t.save)).clicked() || ready && enter
                    {
                        done = Some(true);
                    }
                    if ui.button(t.cancel).clicked() {
                        done = Some(false);
                    }
                });
            });
        });
    done
}

/// Whether it is something to do, and who does it.
fn to_do(ui: &mut Ui, task: &mut Option<Task>, people: &[String], t: &'static Strings) {
    ui.horizontal(|ui| {
        let mut is_one = task.is_some();
        let on = ui.checkbox(&mut is_one, t.pm_task);
        if on.changed() {
            *task = is_one.then(Task::default);
        }
        let Some(task) = task else {
            return;
        };
        ui.add(
            egui::TextEdit::singleline(&mut task.who)
                .hint_text(t.pm_task_who)
                .desired_width(200.0),
        );
        if people.is_empty() {
            return;
        }
        vyron_panel::chrome::named_by(ui, on.id, |ui| {
            egui::ComboBox::from_id_salt("vyron-memory-who")
                .selected_text(t.pm_task_choose)
                .show_ui(ui, |ui| {
                    for name in people {
                        if ui.selectable_label(task.who == *name, name).clicked() {
                            task.who.clone_from(name);
                        }
                    }
                });
        });
    });
}

/// Whether an entry matches the search, in its title, text, file or author.
fn matches(e: &Entry, search: &str) -> bool {
    let words: Vec<String> = search.split_whitespace().map(folded).collect();
    if words.is_empty() {
        return true;
    }
    let who = e.task.as_ref().map_or("", |task| &task.who);
    let mut text = folded(&format!("{} {} {} {who}", e.title, e.body, e.author));
    for r in &e.replies {
        text.push(' ');
        text.push_str(&folded(&format!("{} {}", r.text, r.author)));
    }
    if let Some(pin) = &e.pin {
        text.push(' ');
        text.push_str(&folded(&pin.file));
    }
    words.iter().all(|w| text.contains(w.as_str()))
}

/// Who said something, and when.
fn said_by(who: &str, time: i64, now: i64, t: &'static Strings) -> String {
    let when = (time > 0).then(|| crate::git::ago(t, (now - time).max(0)));
    let who = Some(who.to_owned()).filter(|who| !who.is_empty());
    let parts: Vec<String> = who.into_iter().chain(when).collect();
    parts.join(" · ")
}

/// A reply, under its entry.
fn reply_ui(ui: &mut Ui, r: &Reply, new: bool, now: i64, t: &'static Strings, colors: &Palette) {
    ui.add_space(4.0);
    ui.horizontal_top(|ui| {
        ui.add_space(22.0);
        let said = ui.vertical(|ui| {
            ui.horizontal(|ui| {
                let who = match r.author.is_empty() {
                    true => t.pm_other_words,
                    false => &r.author,
                };
                let by = said_by(who, r.time, now, t);
                ui.label(RichText::new(by).size(12.0).color(colors.text_muted));
                if new {
                    chip(ui, t.pm_new_one, colors.accent, colors);
                }
            });
            ui.add(egui::Label::new(RichText::new(&r.text).color(colors.text)).wrap());
        });
        let place = said.response.rect;
        let color = mix(colors.border, colors.text_muted, 0.4);
        ui.painter().vline(
            place.left() - 10.0,
            place.y_range(),
            Stroke::new(1.0, color),
        );
    });
}

/// What the person can say of an entry: answer it, settle it, or open it
/// again.
fn talk(
    ui: &mut Ui,
    e: &Entry,
    answer: &mut Option<Answer>,
    t: &'static Strings,
    asks: &mut Vec<Ask>,
) {
    ui.add_space(4.0);
    if let Some(typed) = answer.as_mut().filter(|a| a.to == e.id) {
        let field = ui.add(
            egui::TextEdit::multiline(&mut typed.text)
                .hint_text(t.pm_reply_hint)
                .desired_rows(2)
                .desired_width(f32::INFINITY),
        );
        if !std::mem::replace(&mut typed.focused, true) {
            field.request_focus();
        }
        let ready = !typed.text.trim().is_empty();
        let text = typed.text.trim().to_owned();
        ui.horizontal(|ui| {
            if ui
                .add_enabled(ready, egui::Button::new(t.pm_send_reply))
                .clicked()
            {
                asks.push(Ask::Answer(e.id, text));
            }
            if ui.button(t.cancel).clicked() {
                *answer = None;
            }
        });
        return;
    }
    ui.horizontal(|ui| {
        if ui.small_button(t.pm_reply).clicked() {
            *answer = Some(Answer {
                to: e.id,
                ..Answer::default()
            });
        }
        let settled = e.settled.is_some();
        let (text, help) = match settled {
            true => (t.pm_reopen, t.pm_reopen_help),
            false if e.task.is_some() => (t.pm_task_done, t.pm_settle_help),
            false => (t.pm_settle, t.pm_settle_help),
        };
        if ui.small_button(text).on_hover_text(help).clicked() {
            asks.push(Ask::Settle(e.id, !settled));
        }
    });
}

fn list(
    ui: &mut Ui,
    state: &mut MemoryState,
    t: &'static Strings,
    colors: &Palette,
    asks: &mut Vec<Ask>,
) {
    if state.memory.entries.is_empty() {
        if state.form.is_none() {
            ui.label(RichText::new(t.pm_empty).color(colors.text_muted));
        }
        return;
    }
    // The newest first.
    let focus = state.focus;
    let shown: Vec<&Entry> = state
        .memory
        .entries
        .iter()
        .rev()
        .filter(|e| e.settled.is_some() == state.settled || focus == Some(e.id))
        .filter(|e| !state.to_do || e.task.is_some())
        .filter(|e| state.filter.is_none_or(|k| e.kind == k) && matches(e, &state.search))
        .collect();
    if shown.is_empty() {
        ui.label(RichText::new(t.pm_no_match).color(colors.text_muted));
        return;
    }
    let now = now_secs();
    let mut answer = state.answer.clone();
    let scroll = std::mem::take(&mut state.scroll);
    let mut edit = None;
    ScrollArea::vertical()
        .id_salt("vyron-memory-list")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for e in shown {
                let color = kind_color(e.kind, colors);
                let focused = focus == Some(e.id);
                let card = Frame::new()
                    .fill(mix(colors.surface, colors.background, 0.45))
                    .stroke(Stroke::new(
                        1.0,
                        if focused {
                            colors.accent
                        } else {
                            mix(colors.border, color, 0.25)
                        },
                    ))
                    .corner_radius(10)
                    .inner_margin(Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(kind_icon(e.kind)).size(15.0).color(color));
                            ui.add(
                                egui::Label::new(RichText::new(&e.title).strong().size(13.5))
                                    .wrap(),
                            );
                            // Once done, who did it is said below.
                            let task = e.task.as_ref().filter(|_| e.settled.is_none());
                            if let Some(task) = task {
                                let text = match task.who.is_empty() {
                                    true => t.pm_task.to_owned(),
                                    false => format!("{} · {}", t.pm_task, task.who),
                                };
                                chip(ui, &text, colors.info, colors);
                            }
                            if state.news.contains(&e.id) {
                                chip(ui, t.pm_new_one, colors.accent, colors);
                            }
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if state.sure == Some(e.id) {
                                        let b = egui::Button::new(
                                            RichText::new(t.pm_delete_sure).color(colors.error),
                                        );
                                        if ui.add(b).clicked() {
                                            asks.push(Ask::Delete(e.id));
                                        }
                                    } else if crate::chrome::icon_button(
                                        ui,
                                        crate::icons::TRASH,
                                        t.pm_delete,
                                        22.0,
                                        false,
                                        colors,
                                    )
                                    .clicked()
                                    {
                                        state.sure = Some(e.id);
                                    }
                                    if crate::chrome::icon_button(
                                        ui,
                                        crate::icons::HISTORY,
                                        t.pm_past_of,
                                        22.0,
                                        false,
                                        colors,
                                    )
                                    .clicked()
                                    {
                                        state.past = Some(past::View::of(e.id));
                                    }
                                    if crate::chrome::icon_button(
                                        ui,
                                        crate::icons::EDIT,
                                        t.pm_edit,
                                        22.0,
                                        false,
                                        colors,
                                    )
                                    .clicked()
                                    {
                                        edit = Some(e.id);
                                    }
                                },
                            );
                        });
                        if !e.body.is_empty() {
                            ui.add(
                                egui::Label::new(RichText::new(&e.body).color(colors.text)).wrap(),
                            );
                        }
                        ui.horizontal_wrapped(|ui| {
                            match &e.pin {
                                Some(pin) => {
                                    let link = ui.link(
                                        RichText::new(format!(
                                            "{} {}:{}",
                                            crate::icons::PIN,
                                            pin.file,
                                            pin.line
                                        ))
                                        .size(12.0),
                                    );
                                    if link.clicked() {
                                        asks.push(Ask::Goto(pin.file.clone(), pin.line));
                                    }
                                    if state.lost.contains(&e.id) {
                                        chip(ui, t.pm_lost, colors.warning, colors)
                                            .on_hover_text(t.pm_lost_help);
                                    }
                                }
                                None => {
                                    ui.label(
                                        RichText::new(t.pm_whole)
                                            .size(12.0)
                                            .color(colors.text_muted),
                                    );
                                }
                            }
                            let mut by = String::new();
                            if !e.author.is_empty() {
                                by.push_str(&e.author);
                                by.push_str(" · ");
                            }
                            if e.time > 0 {
                                by.push_str(&crate::git::ago(t, (now - e.time).max(0)));
                            }
                            ui.label(RichText::new(by).size(12.0).color(colors.text_muted));
                            if let Some(settled) = &e.settled {
                                let by = said_by(&settled.by, settled.time, now, t);
                                let text = match e.task.is_some() {
                                    true => fill(t.pm_task_done_by, &[&by]),
                                    false => fill(t.pm_settled_by, &[&by]),
                                };
                                ui.label(RichText::new(text).size(12.0).color(colors.success));
                            }
                        });
                        for r in &e.replies {
                            reply_ui(ui, r, state.news.contains(&r.id), now, t, colors);
                        }
                        talk(ui, e, &mut answer, t, asks);
                    })
                    .response;
                if focused && scroll {
                    card.scroll_to_me(Some(egui::Align::Center));
                }
                ui.add_space(6.0);
            }
        });
    state.answer = answer;
    if let Some(id) = edit
        && let Some(e) = state.memory.get(id)
    {
        state.form = Some(Form {
            id: Some(id),
            kind: e.kind,
            title: e.title.clone(),
            body: e.body.clone(),
            pin: e.pin.clone(),
            task: e.task.clone(),
            focused: false,
        });
    }
}

impl Workbench {
    /// What a question is about, for Project Memory: the file in view, the
    /// other files open, and the words of the question and of what goes
    /// with it.
    pub(crate) fn memory_focus(
        &self,
        question: &str,
        context: Option<&vyron_panels::ai::Context>,
        mentions: &[vyron_panels::ai::Context],
    ) -> memory::Focus {
        let key = |d: &Document| {
            d.path
                .as_deref()
                .and_then(|p| self.understand.memory.key(p))
        };
        let mut files: Vec<String> = self.active_document().and_then(key).into_iter().collect();
        for k in self.documents().iter().filter_map(key) {
            if !files.contains(&k) {
                files.push(k);
            }
        }
        let mut words = question.to_owned();
        for c in context.into_iter().chain(mentions) {
            words.push(' ');
            words.push_str(&c.label);
        }
        memory::Focus { files, words }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vyron_editor::Rope;

    #[test]
    fn pins_follow_the_lines_and_stay_in_the_text() {
        let mut pins = DocPins::default();
        let before = Rope::from("a\nb\nc\nd\n");
        let mark = |line| PinMark {
            id: line as u64,
            line,
            kind: Kind::Note,
            title: String::new(),
            body: String::new(),
        };
        pins.set(
            vec![mark(2), mark(0)],
            &before,
            vyron_editor::TextVersion::for_tests(1),
            1,
        );
        assert_eq!(pins.marks[0].line, 0, "sorted by line");
        pins.follow(
            &Rope::from("new\nnew\na\nb\nc\nd\n"),
            vyron_editor::TextVersion::for_tests(2),
        );
        // Lines put before a line move it down, the first one too.
        assert_eq!(
            pins.marks.iter().map(|m| m.line).collect::<Vec<_>>(),
            [2, 4]
        );
        pins.follow(&Rope::from("x"), vyron_editor::TextVersion::for_tests(3));
        assert!(pins.marks.iter().all(|m| m.line == 0), "never past the end");
    }

    #[test]
    fn the_search_looks_at_every_part_of_an_entry() {
        let e = Entry {
            id: 1,
            kind: Kind::Decision,
            title: "Use SQLite".into(),
            body: "No server.".into(),
            pin: Some(Pin {
                file: "src/db.rs".into(),
                line: 3,
                code: String::new(),
                rest: Default::default(),
            }),
            author: "Ada".into(),
            replies: vec![Reply {
                text: "Déjà réglé".into(),
                author: "Nora".into(),
                ..Reply::default()
            }],
            ..Entry::default()
        };
        assert!(matches(&e, "nora deja"));
        assert!(matches(&e, ""));
        assert!(matches(&e, "sqlite server"));
        assert!(matches(&e, "DB.RS ada"));
        assert!(!matches(&e, "postgres"));
    }
}
