//! The files the agent touched: those it changed or deleted, or a command
//! it ran, each as it was before. They are found again here after VYRON was
//! closed, and put back.
//!
//! The copies are read, compared with the disk and put back in the
//! background. Nothing here runs a program: it works in a folder that is not
//! trusted.

use egui::text::LayoutJob;
use egui::{Align, Frame, Layout, Margin, RichText, ScrollArea, TextFormat, Ui, vec2};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_core::paths::readable;
use vyron_core::{Language, Strings};
use vyron_filesystem::copies::{
    Copies, Did, FileKept, Forget, Keeper, NotKept, Now, PutBack, TaskId, TaskKept,
};
use vyron_filesystem::{By, Changes, Door, inside, text};
use vyron_panel::chrome::icon_button;
use vyron_panel::host::Host;
use vyron_panel::kept::why_text;
use vyron_panel::look::{Palette, mix};
use vyron_panel::modal::{self, chip};
use vyron_panel::task::{self, Task};
use vyron_panel::tool::Tool;
use vyron_panel::{icons, spinner};

/// The largest text shown in a tab.
const LARGEST_SHOWN: u64 = 2 * 1024 * 1024;
/// The height of a line of the list: all the same, so that only those in
/// sight are drawn.
const LINE: f32 = 46.0;
/// How far the files are from the left: under their task.
const UNDER: i8 = 14;

/// A task, and those of its files that are not as they were.
struct Block {
    task: TaskKept,
    files: Vec<FileKept>,
}

/// A copy, and what is needed to use it.
#[derive(Clone)]
struct Picked {
    file: FileKept,
    /// Where it goes: the folder open when it was asked.
    root: PathBuf,
}

/// What waits for a yes.
#[derive(Clone)]
enum Question {
    /// The copy comes from another project, there.
    OtherFolder(Picked, String),
    /// The file is not as the agent left it, or as it was.
    Replace(Picked),
    /// Copies are deleted for good.
    Delete(Vec<Forget>),
}

/// What a work in the background gave.
enum Done {
    /// What is in the place of a copy.
    Looked(Picked, Now),
    /// A copy was put back, or not.
    Back(Picked, Result<PathBuf, PutBack>, Changes),
    /// The text of a copy, to be shown; none when it is not text.
    Text(PathBuf, Result<Option<String>, String>),
    /// A copy was written elsewhere, or not.
    Saved(PathBuf, Result<(), String>, Changes),
    /// Copies were deleted: how many tasks still work.
    Deleted(Result<usize, String>),
}

/// What a click asks for.
enum Asked {
    PutBack(TaskId, FileKept),
    Look(FileKept),
    SaveAs(FileKept),
    Ask(Question),
}

/// A line of the list.
enum Line<'a> {
    Task(&'a Block),
    Newer,
    File(&'a Block, &'a FileKept),
}

/// The window of the files the agent touched.
#[derive(Default)]
pub struct AgentFilesState {
    open: bool,
    /// What is looked for: in the paths and in the requests.
    search: String,
    /// The other folders are shown, not the one open.
    elsewhere: bool,
    /// The folder open when the copies were read.
    root: Option<PathBuf>,
    /// None until they are read.
    blocks: Option<Vec<Block>>,
    /// They could not be read: nobody knows what the agent did.
    unread: bool,
    reading: Option<Task<Option<Vec<Block>>>>,
    working: Option<Task<Done>>,
    /// The project where a file is being put back.
    putting: Option<PathBuf>,
    /// What is too old is removed, at the launch.
    pruning: Option<Task<()>>,
    question: Option<Question>,
    /// What was done last, told in the window: it covers the status bar.
    told: Option<String>,
}

/// Whether a file is shown: what is as it was needs nothing.
fn to_show(file: &FileKept, working: bool, root: Option<&Path>) -> bool {
    if !file.done && working {
        return false;
    }
    let Some(root) = root else {
        return true;
    };
    let now = file.now(root);
    // One the agent made was not there before.
    if file.act == Did::Make {
        now != Now::Gone
    } else {
        now != Now::Same
    }
}

/// Reads the copies, and compares them with the disk. None when the system
/// does not let them be read.
fn read(copies: &Copies, stopped: &dyn Fn() -> bool) -> Option<Vec<Block>> {
    if !copies.can_be_read() {
        return None;
    }
    let mut blocks = Vec::new();
    for mut task in copies.tasks() {
        let mut files = std::mem::take(&mut task.files);
        files.retain(|f| !stopped() && to_show(f, task.working, task.root.as_deref()));
        // The last one touched first, as the tasks.
        files.reverse();
        blocks.push(Block { task, files });
    }
    Some(blocks)
}

/// What was done to a file, in words.
fn done_text(file: &FileKept, t: &Strings) -> &'static str {
    if !file.done {
        return t.fk_perhaps;
    }
    match file.act {
        Did::Change => t.fk_changed,
        Did::Delete => t.fk_deleted,
        Did::Make => t.fk_made,
        Did::Command => t.fk_by_command,
        Did::PutBack => t.fk_replaced,
    }
}

/// Why a copy was not put back.
fn refused(name: &str, why: &PutBack, t: &Strings) -> String {
    let reason = match why {
        PutBack::Newer => return t.fk_newer.into(),
        PutBack::Damaged => return t.fk_damaged.into(),
        PutBack::Outside => return fill(t.fk_outside, &[&name]),
        PutBack::NotKept(why) => why_text(why, t),
        PutBack::Changed => why_text(&NotKept::Changing, t),
        PutBack::Disk(why) => t.plain(why).to_string(),
    };
    fill(t.fk_not_done, &[&name, &reason])
}

/// The day and the time of a task here, and how long ago.
fn when(at: i64, t: &Strings) -> String {
    let now = jiff::Timestamp::now().as_second();
    let ago = vyron_panel::ago(t, now - at.div_euclid(1000));
    let Ok(at) = jiff::Timestamp::from_millisecond(at) else {
        return ago;
    };
    let at = at.to_zoned_datetime(jiff::tz::TimeZone::system());
    format!("{} · {ago}", at.strftime("%Y-%m-%d %H:%M"))
}

impl AgentFilesState {
    /// Removes what was copied too long ago, or takes too much room. For the
    /// launch.
    pub fn prune(&mut self, host: &dyn Host) {
        let Some(store) = host.copies_dir() else {
            return;
        };
        let work = move |_: &task::Worker<()>| {
            Copies::new(store).prune(jiff::Timestamp::now().as_millisecond());
        };
        self.pruning = Some(Task::spawn("vyron-agent-copies", &host.repaint(), work));
    }

    /// Waits for what is being put back or deleted: before VYRON closes.
    pub fn finish(&mut self, within: Duration) {
        let start = Instant::now();
        while let Some(work) = &mut self.working
            && work.poll().is_none()
            && start.elapsed() < within
        {
            std::thread::sleep(Duration::from_millis(5));
        }
        self.working = None;
    }

    /// Whether the copies are read, or one is being put back.
    pub fn is_busy(&self) -> bool {
        self.reading.is_some() || self.is_working()
    }

    /// Whether something is being written or deleted.
    fn is_working(&self) -> bool {
        self.working.is_some()
    }

    /// Reads the copies again.
    fn read(&mut self, host: &mut dyn Host) {
        self.root = host.root();
        self.unread = false;
        let Some(store) = host.copies_dir() else {
            self.blocks = Some(Vec::new());
            return;
        };
        let work = move |w: &task::Worker<()>| read(&Copies::new(store), &|| w.stopped());
        self.reading = Some(Task::spawn("vyron-agent-files", &host.repaint(), work));
    }

    fn work(
        &mut self,
        host: &mut dyn Host,
        what: impl FnOnce(&Copies, PathBuf) -> Done + Send + 'static,
    ) {
        let Some(store) = host.copies_dir() else {
            return;
        };
        let work = move |_: &task::Worker<()>| what(&Copies::new(store.clone()), store);
        self.working = Some(Task::spawn("vyron-agent-files", &host.repaint(), work));
    }

    /// Whether a block is of the folder open.
    fn is_here(&self, block: &Block) -> bool {
        (self.root.as_deref()).is_some_and(|root| block.task.is_of(root))
    }

    /// The blocks of the choice shown.
    fn chosen(&self) -> impl Iterator<Item = &Block> {
        let here = !self.elsewhere;
        let all = self.blocks.iter().flatten();
        all.filter(move |b| self.is_here(b) == here)
    }

    /// What the list shows of them.
    fn lines(&self) -> Vec<Line<'_>> {
        let part = self.search.trim().to_lowercase();
        let mut lines = Vec::new();
        for block in self.chosen() {
            // Found by its request, a task shows all its files.
            let whole = block.task.request.to_lowercase().contains(&part);
            if block.task.newer {
                if whole {
                    lines.extend([Line::Task(block), Line::Newer]);
                }
                continue;
            }
            let found = |f: &&FileKept| whole || f.path.to_lowercase().contains(&part);
            let start = lines.len();
            lines.extend(
                block
                    .files
                    .iter()
                    .filter(found)
                    .map(|f| Line::File(block, f)),
            );
            if lines.len() > start {
                lines.insert(start, Line::Task(block));
            }
        }
        lines
    }

    /// A click on "Put back".
    fn put_back(&mut self, host: &mut dyn Host, id: &TaskId, file: FileKept) {
        let t = host.strings();
        let Some(root) = host.root() else {
            host.say(Level::Warn, t.fk_no_folder.into());
            return;
        };
        let block = self.blocks.iter().flatten().find(|b| b.task.id == *id);
        let Some(block) = block else { return };
        let picked = Picked { file, root };
        if block.task.is_of(&picked.root) {
            self.look_first(host, picked);
        } else {
            let from = block.task.root.as_ref();
            let from = from.map_or_else(|| "…".into(), |r| readable(r));
            self.question = Some(Question::OtherFolder(picked, from));
        }
    }

    /// Whether the copy may go there; says why not. The folder open may be
    /// another one since the question.
    fn may_go(&self, host: &mut dyn Host, picked: &Picked) -> bool {
        let t = host.strings();
        let (root, file) = (&picked.root, &picked.file);
        if host.root().as_deref() != Some(root) {
            return false;
        }
        let Ok((full, _)) = inside::inside(root, &file.place) else {
            host.say(Level::Warn, fill(t.fk_outside, &[&file.path]));
            return false;
        };
        if host.is_unsaved(&full) || host.is_unsaved(&root.join(&file.place)) {
            host.say(Level::Warn, fill(t.fk_unsaved, &[&file.path]));
            return false;
        }
        !host.keeps_from_writing(&full)
    }

    /// Looks at what is there: something else is only replaced after a yes.
    fn look_first(&mut self, host: &mut dyn Host, picked: Picked) {
        if self.may_go(host, &picked) {
            self.work(host, move |_, _| {
                let now = picked.file.now(&picked.root);
                Done::Looked(picked, now)
            });
        }
    }

    fn write_back(&mut self, host: &mut dyn Host, picked: Picked) {
        if self.may_go(host, &picked) {
            // The person wants it back: the text is theirs from now on.
            let history = host.history_dir();
            self.putting = Some(picked.root.clone());
            self.work(host, move |copies, store| {
                // What is replaced is kept too, as a task of its own.
                let keep = Keeper::new(store, &picked.root, "");
                let mut door = Door::of_project(&picked.root, By::Person, history);
                let back = copies.put_back(&picked.file.id, &picked.root, &keep, &mut door);
                keep.rest();
                Done::Back(picked, back, door.close())
            });
        }
    }

    fn save_as(&mut self, host: &mut dyn Host, file: FileKept) {
        let name = file.place.file_name().unwrap_or_default();
        let Some(to) = host.save_place(&name.to_string_lossy()) else {
            return;
        };
        if host.is_unsaved(&to) {
            let t = host.strings();
            host.say(Level::Warn, fill(t.fk_unsaved, &[&readable(&to)]));
            return;
        }
        self.work(host, move |copies, _| {
            let mode = file.mode.map(|m| m & 0o777);
            // It is a copy already: Code Timeline does not keep it.
            let mut door = Door::of_person(None);
            let saved = copies
                .content(&file.id)
                .and_then(|bytes| door.write(&to, &bytes, mode));
            Done::Saved(to, saved.map_err(|e| e.to_string()), door.close())
        });
    }

    fn asked(&mut self, host: &mut dyn Host, asked: Asked) {
        self.told = None;
        match asked {
            Asked::PutBack(id, file) => self.put_back(host, &id, file),
            Asked::SaveAs(file) => self.save_as(host, file),
            Asked::Look(file) => self.work(host, move |copies, _| {
                let text = copies.content(&file.id);
                let text = text.map(|bytes| text::decode(&bytes).ok().map(|d| d.text));
                Done::Text(file.place, text.map_err(|e| e.to_string()))
            }),
            Asked::Ask(question) => self.question = Some(question),
        }
    }

    /// The person said yes.
    fn agreed(&mut self, host: &mut dyn Host, question: Question) {
        match question {
            Question::OtherFolder(picked, _) => self.look_first(host, picked),
            Question::Replace(picked) => self.write_back(host, picked),
            Question::Delete(what) => self.work(host, move |copies, _| {
                let mut later = 0;
                for what in what {
                    match copies.forget(what) {
                        Ok(n) => later += n,
                        Err(e) => return Done::Deleted(Err(e.to_string())),
                    }
                }
                Done::Deleted(Ok(later))
            }),
        }
    }

    /// Something was written or deleted: the list follows.
    fn done(&mut self, host: &mut dyn Host, done: Done) {
        let t = host.strings();
        match done {
            // The folder was left since: nothing goes back there.
            Done::Looked(picked, _) if host.root().as_ref() != Some(&picked.root) => {}
            Done::Looked(picked, Now::Other) => self.question = Some(Question::Replace(picked)),
            Done::Looked(picked, _) => self.write_back(host, picked),
            Done::Back(picked, back, changes) => {
                match back {
                    Ok(_) => self.tell(host, fill(t.fk_done, &[&picked.file.path])),
                    Err(why) => {
                        host.say(Level::Warn, refused(&picked.file.path, &why, t));
                    }
                }
                host.changed(changes);
                self.read(host);
            }
            Done::Text(place, Ok(Some(text))) => {
                host.open_scratch(&text, Language::from_path(&place));
                self.open = false;
            }
            Done::Text(place, Ok(None)) => {
                let name = readable(&place);
                host.say(Level::Warn, fill(t.file_binary, &[&name]));
            }
            Done::Text(_, Err(_)) => host.say(Level::Warn, t.fk_damaged.into()),
            Done::Saved(to, saved, changes) => {
                match saved {
                    Ok(()) => {
                        self.tell(host, fill(t.saved, &[&readable(&to)]));
                        self.read(host);
                    }
                    Err(why) => {
                        let text = fill(t.save_error, &[&readable(&to), &t.plain(&why)]);
                        host.say(Level::Error, text);
                    }
                }
                host.changed(changes);
            }
            Done::Deleted(Ok(later)) => {
                if later > 0 {
                    self.tell(host, t.fk_forget_later.into());
                }
                self.read(host);
            }
            Done::Deleted(Err(why)) => {
                host.say(Level::Error, t.plain(&why).to_string());
                self.read(host);
            }
        }
    }

    /// Says something in the window, and in the status bar for later.
    fn tell(&mut self, host: &mut dyn Host, text: String) {
        host.say(Level::Info, text.clone());
        self.told = Some(text);
    }

    /// The question that waits, in place of the list's own buttons.
    fn ask(&mut self, ui: &mut Ui, t: &Strings, colors: &Palette) -> Option<Question> {
        let question = self.question.clone()?;
        let (text, yes) = match &question {
            Question::OtherFolder(_, from) => (fill(t.fk_other_folder, &[from]), t.fk_put_back),
            Question::Replace(p) => (fill(t.fk_replace, &[&p.file.path]), t.fk_put_back),
            Question::Delete(_) => (t.fk_forget_sure.into(), t.fk_forget),
        };
        let mut agreed = None;
        Frame::new()
            .fill(mix(colors.surface, colors.warning, 0.12))
            .corner_radius(8)
            .inner_margin(Margin::same(10))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.add(egui::Label::new(RichText::new(text).color(colors.text)).wrap());
                ui.horizontal(|ui| {
                    if ui.button(yes).clicked() {
                        agreed = Some(question);
                        self.question = None;
                    }
                    if ui.button(t.cancel).clicked() {
                        self.question = None;
                    }
                });
            });
        ui.add_space(6.0);
        agreed
    }

    /// The field of the search and the choice of the folder.
    fn top(&mut self, ui: &mut Ui, t: &Strings, colors: &Palette) {
        let intro = RichText::new(t.fk_intro).size(12.0);
        ui.add(egui::Label::new(intro.color(colors.text_muted)).wrap());
        ui.add_space(6.0);
        let elsewhere = (self.blocks.iter().flatten()).any(|b| !self.is_here(b));
        // Without a folder open, all of them are of other ones.
        self.elsewhere = elsewhere && (self.elsewhere || self.root.is_none());
        ui.horizontal_wrapped(|ui| {
            let field = egui::TextEdit::singleline(&mut self.search)
                .hint_text(t.fk_search)
                .desired_width(260.0);
            ui.add(field);
            if self.root.is_some() && elsewhere {
                let here = ui.selectable_label(!self.elsewhere, t.fk_here);
                let there = ui.selectable_label(self.elsewhere, t.fk_elsewhere);
                if here.clicked() || there.clicked() {
                    self.elsewhere = there.clicked();
                    self.question = None;
                }
            }
            if self.is_busy() {
                spinner::spinner(ui);
            }
        });
        ui.add_space(6.0);
    }

    /// Why the list is empty, without a search.
    fn nothing(&self, t: &Strings) -> &'static str {
        // Some lines of a list may be damaged: what they said is not known.
        if self.unread || self.chosen().any(|b| b.task.unread > 0) {
            t.fk_unread
        } else if self.chosen().next().is_some() {
            t.fk_as_before
        } else {
            t.fk_empty
        }
    }

    fn list(&self, ui: &mut Ui, t: &Strings, colors: &Palette, asked: &mut Option<Asked>) {
        let lines = self.lines();
        if self.blocks.is_none() || lines.is_empty() {
            let text = if self.blocks.is_none() {
                t.fk_loading
            } else if !self.search.trim().is_empty() {
                t.no_matches
            } else {
                self.nothing(t)
            };
            ui.label(RichText::new(text).color(colors.text_muted));
            return;
        }
        let height = (ui.available_height() - 34.0).max(LINE);
        ScrollArea::vertical()
            .id_salt(("vyron-agent-files", self.elsewhere))
            .auto_shrink([false, false])
            .max_height(height)
            .show_rows(ui, LINE, lines.len(), |ui, seen| {
                for (n, line) in lines.iter().enumerate() {
                    if !seen.contains(&n) {
                        continue;
                    }
                    let size = vec2(ui.available_width(), LINE);
                    let layout = Layout::right_to_left(Align::Center);
                    ui.push_id(n, |ui| {
                        ui.allocate_ui_with_layout(size, layout, |ui| {
                            ui.set_min_size(size);
                            match line {
                                Line::Task(block) => self.head(ui, block, t, colors, asked),
                                Line::Newer => {
                                    let text = RichText::new(t.fk_newer).size(13.0);
                                    let label = egui::Label::new(text.color(colors.warning));
                                    let show = |ui: &mut Ui| {
                                        ui.add(label.wrap());
                                    };
                                    two_lines(ui, UNDER, show, |_| {});
                                }
                                Line::File(block, file) => row(ui, block, file, t, colors, asked),
                            }
                        });
                    });
                }
            });
    }

    /// The title of a task: when, and what was asked.
    fn head(
        &self,
        ui: &mut Ui,
        block: &Block,
        t: &Strings,
        colors: &Palette,
        asked: &mut Option<Asked>,
    ) {
        let still = !self.is_working() && self.question.is_none();
        let trash = |ui: &mut Ui| icon_button(ui, icons::TRASH, t.fk_forget, 22.0, false, colors);
        if ui.add_enabled_ui(still, trash).inner.clicked() {
            let what = vec![Forget::Task(block.task.id.clone())];
            *asked = Some(Asked::Ask(Question::Delete(what)));
        }
        let mut under = when(block.task.at, t);
        if self.elsewhere
            && let Some(root) = &block.task.root
        {
            under = format!("{under} · {}", readable(root));
        }
        let request = block.task.request.split_whitespace();
        let request: String = request.collect::<Vec<_>>().join(" ");
        let (first, second) = if request.is_empty() {
            (under, String::new())
        } else {
            (request, under)
        };
        let line = |text: RichText| egui::Label::new(text).truncate();
        two_lines(
            ui,
            0,
            |ui| {
                if second.is_empty() {
                    // Alone, it is closer to its files.
                    ui.add_space(8.0);
                }
                ui.add(line(RichText::new(first).size(13.0).strong()));
            },
            |ui| {
                let under = RichText::new(second.as_str()).size(11.5);
                ui.add(line(under.color(colors.text_muted)));
            },
        );
    }

    /// The room the copies shown take, and the button that deletes them.
    fn bottom(&self, ui: &mut Ui, t: &Strings, colors: &Palette) -> Option<Asked> {
        let size: u64 = self.chosen().map(|b| b.task.size).sum();
        if size == 0 {
            return None;
        }
        let mut asked = None;
        ui.separator();
        ui.horizontal(|ui| {
            let room = fill(t.fk_room, &[&t.size(size)]);
            ui.label(RichText::new(room).size(12.0).color(colors.text_muted));
            // A search shows some of them: the button is about all.
            if !self.search.trim().is_empty() {
                return;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let still = !self.is_working() && self.question.is_none();
                let button = egui::Button::new(format!("{}  {}", icons::TRASH, t.fk_forget));
                if ui.add_enabled(still, button).clicked() {
                    let what = match &self.root {
                        Some(root) if !self.elsewhere => vec![Forget::Project(root.clone())],
                        _ => self
                            .chosen()
                            .map(|b| Forget::Task(b.task.id.clone()))
                            .collect(),
                    };
                    asked = Some(Asked::Ask(Question::Delete(what)));
                }
            });
        });
        asked
    }
}

/// Two lines on the left of a row, in what the buttons leave.
fn two_lines(ui: &mut Ui, left: i8, first: impl FnOnce(&mut Ui), second: impl FnOnce(&mut Ui)) {
    ui.with_layout(Layout::top_down(Align::Min), |ui| {
        let margin = Margin {
            left,
            // A task keeps its distance from the files of the one above.
            top: if left == 0 { 11 } else { 4 },
            ..Margin::ZERO
        };
        Frame::new().inner_margin(margin).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 3.0;
            first(ui);
            second(ui);
        });
    });
}

/// A path, its name first: the end of it is what tells files apart when it
/// is cut.
fn path_label(path: &str, colors: &Palette) -> LayoutJob {
    let (folder, name) = path.rsplit_once('/').map_or(("", path), |(f, n)| (f, n));
    let mut job = LayoutJob::default();
    let format = |color| TextFormat::simple(egui::FontId::proportional(13.0), color);
    job.append(name, 0.0, format(colors.text));
    if !folder.is_empty() {
        job.append(&format!("  {folder}"), 0.0, format(colors.text_muted));
    }
    job
}

/// A file, what was done to it, and what can be done with its copy.
fn row(
    ui: &mut Ui,
    block: &Block,
    file: &FileKept,
    t: &Strings,
    colors: &Palette,
    asked: &mut Option<Asked>,
) {
    if file.kept {
        // A link has no text, and is not a file to be written elsewhere.
        if file.link.is_none() {
            if ui.button(t.fk_save_as).clicked() {
                *asked = Some(Asked::SaveAs(file.clone()));
            }
            // In a tab without a name, nothing would say that a private text
            // is private: a model could be sent it.
            if !file.private && file.size <= LARGEST_SHOWN && ui.button(t.fk_look).clicked() {
                *asked = Some(Asked::Look(file.clone()));
            }
        }
        if ui.button(RichText::new(t.fk_put_back).strong()).clicked() {
            *asked = Some(Asked::PutBack(block.task.id.clone(), file.clone()));
        }
    }
    let path = |ui: &mut Ui| {
        let path = egui::Label::new(path_label(&file.path, colors)).truncate();
        ui.add(path).on_hover_text(&file.path);
    };
    two_lines(ui, UNDER, path, |ui| {
        ui.horizontal(|ui| {
            let color = match file.act {
                _ if !file.done => colors.warning,
                Did::Delete => colors.error,
                Did::Make => colors.success,
                _ => colors.info,
            };
            chip(ui, done_text(file, t), color, colors);
            if file.kept && file.link.is_none() {
                let size = RichText::new(t.size(file.size)).size(11.5);
                ui.label(size.color(colors.text_muted));
            }
        });
    });
}

impl Tool for AgentFilesState {
    fn is_open(&self) -> bool {
        self.open
    }

    fn show(&mut self, host: &mut dyn Host) {
        self.open = true;
        self.elsewhere = false;
        self.search.clear();
        self.question = None;
        self.told = None;
        // Those of another folder are not to be seen meanwhile.
        self.blocks = None;
        self.read(host);
    }

    fn leave(&mut self, _host: &mut dyn Host, _left: &std::path::Path) {
        // What is being put back or deleted is finished: it is said, and
        // nothing more is asked about it.
        self.reading = None;
        self.root = None;
        self.blocks = None;
        self.question = None;
        self.told = None;
    }

    fn poll(&mut self, host: &mut dyn Host) {
        if self.reading.is_some() {
            let read = task::take(&mut self.reading, host, |t| t.fk_title);
            if self.reading.is_none() {
                // Refused by the system, or stopped by an error.
                let blocks = read.flatten();
                self.unread = blocks.is_none();
                self.blocks = Some(blocks.unwrap_or_default());
            }
        }
        let _ = task::take(&mut self.pruning, host, |t| t.fk_title);
        let done = task::take(&mut self.working, host, |t| t.fk_title);
        let putting = self.putting.take_if(|_| self.working.is_none());
        match (done, putting) {
            (Some(done), _) => self.done(host, done),
            // Lost: nobody knows whether the file is there.
            (None, Some(root)) => host.changed(Changes::anything_in(By::Person, root)),
            (None, None) => {}
        }
    }

    fn window(
        &mut self,
        host: &mut dyn Host,
        ctx: &egui::Context,
        t: &'static Strings,
        colors: &Palette,
    ) -> bool {
        if !self.open {
            return false;
        }
        let mut asked = None;
        let mut agreed = None;
        let header = modal::show(
            ctx,
            "vyron-agent-files",
            t,
            colors,
            (icons::HISTORY, t.fk_title, ""),
            (720.0, 520.0),
            Some(t.pw_refresh),
            |ui| {
                self.top(ui, t, colors);
                agreed = self.ask(ui, t, colors);
                if let Some(told) = &self.told {
                    let told = RichText::new(format!("{}  {told}", icons::INFO));
                    ui.add(egui::Label::new(told.color(colors.text)).wrap());
                    ui.add_space(4.0);
                }
                ui.scope(|ui| {
                    if self.is_working() || self.question.is_some() {
                        ui.disable();
                    }
                    self.list(ui, t, colors, &mut asked);
                });
                if let Some(more) = self.bottom(ui, t, colors) {
                    asked = Some(more);
                }
            },
        );
        if let Some(question) = agreed {
            self.agreed(host, question);
        }
        if let Some(asked) = asked {
            self.asked(host, asked);
        }
        if header.refresh && !self.is_busy() {
            self.told = None;
            self.read(host);
        }
        if header.close {
            self.open = false;
            self.question = None;
        }
        header.close
    }
}

#[cfg(test)]
mod tests;
