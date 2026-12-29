//! AI Journal: what the agents did in the projects of the person, what they
//! asked and what was answered, task by task. It is kept until the person
//! erases it, and a line changed after it was written shows.
//!
//! The journal is read, checked and erased in the background. Nothing here
//! runs a program: it works in a folder that is not trusted.

use egui::{Align, Color32, Frame, Label, Layout, Margin, RichText, ScrollArea, Ui, vec2};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_core::paths::readable;
use vyron_journal::{Book, Check, Entry, Erased, Fault, Line, Search, Trouble, What, Who};
use vyron_panel::host::Host;
use vyron_panel::look::{Palette, mix};
use vyron_panel::modal;
use vyron_panel::task::{self, Task};
use vyron_panel::tool::Tool;
use vyron_panel::{icons, spinner};

/// How many lines are read at once.
const PAGE: usize = 500;
/// The height of a row of the list: all the same, so that only those in
/// sight are drawn.
const ROW: f32 = 24.0;
/// The room of the time, on the left of a line.
const TIME: f32 = 64.0;
/// How many faults are said in the window.
const SAID: usize = 4;

/// What a reading gave.
struct Page {
    lines: Vec<Line>,
    /// There are older ones.
    more: bool,
    /// The damaged file that was there, set aside.
    aside: Option<PathBuf>,
}

/// A row of the list.
enum Row<'a> {
    /// What was asked: the first line of a task.
    Head(&'a [&'a Line], bool),
    /// When, by whom, where.
    Under(&'a [&'a Line]),
    One(&'a Line),
}

/// The window of AI Journal.
#[derive(Default)]
pub struct AiJournalState {
    open: bool,
    /// What is looked for, and what the lines shown were read for.
    search: String,
    sought: String,
    /// The tasks of all the projects, not of the one open only.
    everywhere: bool,
    root: Option<PathBuf>,
    /// The newest first; none until they are read.
    lines: Option<Vec<Line>>,
    more: bool,
    /// The tasks the person opened, or closed.
    folds: HashMap<String, bool>,
    reading: Option<Task<Result<Page, Trouble>>>,
    /// What is read comes after what is there, not in its place.
    adding: bool,
    check: Option<Check>,
    checking: Option<Task<Result<Check, Trouble>>>,
    erasing: Option<Task<Result<Erased, Trouble>>>,
    /// The person is asked whether to erase it all.
    asked: bool,
    trouble: Option<String>,
    told: Option<String>,
}

/// Opens the journal, when there is one.
fn book(folder: &Path) -> Result<Option<Book>, Trouble> {
    if !folder.join("journal.sqlite").exists() {
        return Ok(None);
    }
    Book::open(folder).map(Some)
}

fn read(folder: &Path, mut search: Search) -> Result<Page, Trouble> {
    let Some(book) = book(folder)? else {
        return Ok(Page {
            lines: Vec::new(),
            more: false,
            aside: None,
        });
    };
    // One more, to know whether there are others.
    search.most += 1;
    let mut lines = book.read(&search)?;
    let more = lines.len() == search.most;
    lines.truncate(search.most - 1);
    Ok(Page {
        lines,
        more,
        aside: book.aside().map(Path::to_path_buf),
    })
}

/// Why the journal is not read, or not erased.
fn why(trouble: &Trouble, t: &Strings) -> String {
    match trouble {
        Trouble::Newer => t.aj_newer.to_owned(),
        Trouble::Damaged(why) | Trouble::Failed(why) => fill(t.aj_not_read, &[&t.plain(why)]),
    }
}

/// A fault of the chain, in words.
fn fault_text(fault: &Fault, t: &Strings) -> String {
    match fault {
        Fault::Changed(n) => fill(t.aj_changed_line, &[n]),
        Fault::Missing(a, b) if a == b => fill(t.aj_missing_line, &[a]),
        Fault::Missing(a, b) => fill(t.aj_missing_lines, &[a, b]),
        Fault::NoEnd => t.aj_no_end.to_owned(),
    }
}

/// A number of lines, as it is written here.
fn many(lines: u64, t: &Strings) -> String {
    t.count(usize::try_from(lines).unwrap_or(usize::MAX))
}

/// Lines written one under the other, on one.
fn on_one(text: &str) -> String {
    let lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    lines.collect::<Vec<_>>().join(", ")
}

/// The code a command ended with, as the agent of VYRON is told it.
fn exit_code(on: &str) -> Option<i32> {
    let code = on.strip_prefix("Exit code ")?.split(' ').next()?;
    code.parse().ok()
}

/// What an action does, in words.
fn action(word: &str, on: &str, t: &Strings) -> (&'static str, String) {
    let (icon, place) = match word {
        "list" => (icons::FOLDER, 0),
        "read" => (icons::EYE, 1),
        "search" | "symbols" | "definition" | "references" | "uses" | "meaning" | "project" => {
            (icons::SEARCH, 2)
        }
        "edit" | "change" | "file" => (icons::EDIT, 3),
        "create" => (icons::NEW_FILE, 4),
        "delete" => (icons::TRASH, 5),
        "move" => (icons::EDIT, 6),
        "run" | "command" | "measure" => (icons::TERMINAL, 7),
        "test" => (icons::BEAKER, 8),
        "network" => (icons::GLOBE, 9),
        "tool" => (icons::PLUG, 11),
        "server" => (icons::PLUG, 12),
        _ => (icons::INFO, 10),
    };
    (icon, fill(t.aj_actions[place], &[&on]))
}

/// A line: its icon, its words, and how it is shown.
fn words(entry: &Entry, t: &Strings, colors: &Palette) -> (&'static str, String, Color32) {
    let on = on_one(&entry.on);
    let with = |text: &str| {
        if on.is_empty() {
            text.to_owned()
        } else {
            format!("{text} · {on}")
        }
    };
    let said = entry.said.as_str();
    let plain = colors.text;
    match &entry.what {
        What::Asked => (icons::SPARKLE, entry.said.clone(), plain),
        What::Sent => (icons::SEND, fill(t.aj_sent, &[&on]), colors.text_muted),
        What::Did => {
            let (icon, text) = action(said, &on, t);
            (icon, text, plain)
        }
        What::Came => {
            let code = exit_code(&on);
            let text = |known: &str, words: &str| match &code {
                Some(code) => fill(known, &[code]),
                None => fill(words, &[&on]),
            };
            if entry.ok == Some(false) {
                let text = text(t.po_failed, t.aj_failed);
                (icons::ERROR, text, colors.error)
            } else {
                (icons::CHECK, text(t.tend_ok, t.aj_came), colors.success)
            }
        }
        What::Question => {
            let text = match said {
                "more" => t.aj_asks_more.to_owned(),
                "never-asks" => t.aj_asks_free.to_owned(),
                _ => fill(t.aj_asks, &[&action(said, &on, t).1]),
            };
            (icons::QUESTION, text, colors.info)
        }
        What::Answered => {
            // The words of a limit are not for the person: the question
            // just above says what it is about.
            let limits = ["steps", "tokens", "time", "files", "commands"];
            let with = |text: &str| {
                if limits.contains(&on.as_str()) {
                    text.to_owned()
                } else {
                    with(text)
                }
            };
            match said {
                "always" => (icons::CHECK, with(t.aj_yes_always), colors.success),
                _ if entry.ok == Some(true) => (icons::CHECK, with(t.aj_yes), colors.success),
                _ => (icons::CLOSE, with(t.aj_no), colors.warning),
            }
        }
        What::Held => {
            let text = match said {
                "not-trusted" => t.aj_held_trust,
                "withdrawn" => t.aj_held_left,
                "no-copy" => t.aj_held_copy,
                "no-twin" => t.aj_held_twin,
                "no-answer" => t.aj_held_answer,
                _ => t.aj_held,
            };
            (icons::WARNING, with(text), colors.warning)
        }
        What::Changed if said == "copy" => (icons::EDIT, with(t.aj_changed_copy), plain),
        What::Changed => (icons::EDIT, with(t.aj_changed), plain),
        What::Accepted => {
            let text = match said {
                "part" => t.aj_accepted_part,
                "kept" => t.aj_kept,
                _ => t.aj_accepted,
            };
            (icons::CHECK, with(text), colors.success)
        }
        What::Refused => (icons::CLOSE, with(t.aj_refused), colors.warning),
        What::Undone => (icons::HISTORY, with(t.aj_undone), colors.warning),
        What::Ended => match said {
            "done" => match entry.ok {
                Some(true) => (icons::CHECK, with(t.aj_ended_proved), colors.success),
                Some(false) => (icons::CHECK, with(t.aj_ended_unproved), colors.warning),
                None => (icons::CHECK, with(t.aj_ended), colors.success),
            },
            "answered" => (icons::CHECK, with(t.aj_answered), colors.success),
            "stopped" => (icons::STOP, t.aj_stopped.to_owned(), colors.warning),
            "limit" => (icons::STOP, t.aj_limit.to_owned(), colors.warning),
            _ => (icons::ERROR, with(t.aj_ended_badly), colors.error),
        },
        What::Erased => (icons::TRASH, fill(t.aj_erased, &[&on]), colors.warning),
        What::Restarted => (icons::WARNING, fill(t.aj_restarted, &[&on]), colors.warning),
        What::Broken => (icons::WARNING, fill(t.aj_broken, &[&on]), colors.error),
        What::Other(word) => (icons::INFO, with(word), plain),
    }
}

/// A moment here, written so.
fn time(at: u64, format: &str) -> String {
    let at = i64::try_from(at).unwrap_or(i64::MAX);
    let Ok(at) = jiff::Timestamp::from_millisecond(at) else {
        return String::new();
    };
    let at = at.to_zoned_datetime(jiff::tz::TimeZone::system());
    at.strftime(format).to_string()
}

/// The lines of each task, the newest task first, and those of a task as
/// they came. A line of no task is alone.
fn tasks(lines: &[Line]) -> Vec<Vec<&Line>> {
    let mut places: HashMap<&str, usize> = HashMap::new();
    let mut tasks: Vec<Vec<&Line>> = Vec::new();
    for line in lines {
        let id = line.entry.task.as_str();
        let new = tasks.len();
        let place = if id.is_empty() {
            new
        } else {
            *places.entry(id).or_insert(new)
        };
        if place == new {
            tasks.push(Vec::new());
        }
        tasks[place].push(line);
    }
    for task in &mut tasks {
        task.reverse();
    }
    tasks
}

impl AiJournalState {
    /// Reads the lines again, or those before them.
    fn read(&mut self, host: &mut dyn Host, older: bool) {
        let t = host.strings();
        self.root = host.root();
        self.trouble = None;
        let Some(folder) = host.ai_journal_dir() else {
            self.trouble = Some(t.fk_why_nowhere.to_owned());
            self.lines = Some(Vec::new());
            return;
        };
        let last = self.lines.iter().flatten().last().map(|l| l.n);
        self.adding = older;
        self.sought = self.search.trim().to_owned();
        let search = Search {
            project: match &self.root {
                Some(root) if !self.everywhere => Some(root.to_string_lossy().into_owned()),
                _ => None,
            },
            text: self.sought.clone(),
            before: last.filter(|_| older),
            most: PAGE,
        };
        let work = move |_: &task::Worker<()>| read(&folder, search);
        self.reading = Some(Task::spawn("vyron-ai-journal", &host.repaint(), work));
    }

    /// Checks every line, once the first ones are shown.
    fn look_over(&mut self, host: &mut dyn Host) {
        let Some(folder) = host.ai_journal_dir() else {
            return;
        };
        let work = move |_: &task::Worker<()>| match book(&folder)? {
            Some(book) => book.check(),
            None => Ok(Check::default()),
        };
        self.checking = Some(Task::spawn("vyron-ai-journal", &host.repaint(), work));
    }

    fn erase(&mut self, host: &mut dyn Host) {
        let Some(folder) = host.ai_journal_dir() else {
            return;
        };
        // What was being read is not there any more.
        self.reading = None;
        self.checking = None;
        let work = move |_: &task::Worker<()>| Book::open(&folder)?.erase();
        self.erasing = Some(Task::spawn("vyron-ai-journal", &host.repaint(), work));
    }

    /// Whether the journal is read, checked or erased.
    pub fn is_busy(&self) -> bool {
        self.reading.is_some() || self.checking.is_some() || self.erasing.is_some()
    }

    /// What the check of the lines says, and whether all is well.
    fn state(&self, t: &Strings) -> Option<(String, bool)> {
        let check = self.check.as_ref()?;
        if check.faults.is_empty() {
            return (check.lines > 0).then(|| (fill(t.aj_intact, &[&many(check.lines, t)]), true));
        }
        let mut said: Vec<_> = check.faults.iter().take(SAID).collect::<Vec<_>>();
        said.dedup();
        let mut said: Vec<String> = said.into_iter().map(|f| fault_text(f, t)).collect();
        let others = check.faults.len().saturating_sub(SAID) as u64 + check.more;
        if others > 0 {
            said.push(fill(t.aj_others, &[&others]));
        }
        Some((format!("{} {}", t.aj_altered, said.join(" ")), false))
    }

    /// The field of the search and the choice of the projects.
    fn top(&mut self, ui: &mut Ui, t: &Strings, colors: &Palette) -> bool {
        let intro = RichText::new(t.aj_intro).size(12.0);
        ui.add(Label::new(intro.color(colors.text_muted)).wrap());
        ui.add_space(6.0);
        let mut again = false;
        ui.horizontal_wrapped(|ui| {
            let field = egui::TextEdit::singleline(&mut self.search)
                .hint_text(t.aj_search)
                .desired_width(260.0);
            ui.add(field);
            if self.root.is_some() {
                let here = ui.selectable_label(!self.everywhere, t.fk_here);
                let all = ui.selectable_label(self.everywhere, t.aj_everywhere);
                if here.clicked() || all.clicked() {
                    self.everywhere = all.clicked();
                    self.lines = None;
                    again = true;
                }
            }
            if self.is_busy() {
                spinner::spinner(ui);
            }
        });
        ui.add_space(6.0);
        again
    }

    /// What is said between the search and the list. True when the person
    /// agreed to erase it all.
    fn notes(&mut self, ui: &mut Ui, t: &Strings, colors: &Palette) -> bool {
        let mut agreed = false;
        if self.asked {
            Frame::new()
                .fill(mix(colors.surface, colors.warning, 0.12))
                .corner_radius(8)
                .inner_margin(Margin::same(10))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.add(Label::new(RichText::new(t.aj_erase_sure).color(colors.text)).wrap());
                    ui.horizontal(|ui| {
                        if ui.button(t.aj_erase).clicked() {
                            agreed = true;
                            self.asked = false;
                        }
                        if ui.button(t.cancel).clicked() {
                            self.asked = false;
                        }
                    });
                });
            ui.add_space(6.0);
        }
        let told = self
            .told
            .iter()
            .map(|text| (icons::INFO, text, colors.text));
        let trouble = self.trouble.iter();
        let trouble = trouble.map(|text| (icons::WARNING, text, colors.warning));
        for (icon, text, color) in told.chain(trouble) {
            let text = RichText::new(format!("{icon}  {text}")).color(color);
            ui.add(Label::new(text).wrap());
            ui.add_space(4.0);
        }
        agreed
    }

    fn list(&mut self, ui: &mut Ui, t: &Strings, colors: &Palette) {
        let lines = self.lines.as_deref().unwrap_or_default();
        if lines.is_empty() {
            let text = match &self.lines {
                None => t.aj_loading,
                Some(_) if self.trouble.is_some() => return,
                Some(_) if !self.sought.is_empty() => t.no_matches,
                Some(_) => t.aj_empty,
            };
            ui.label(RichText::new(text).color(colors.text_muted));
            // The buttons stay at the bottom of the window.
            ui.add_space((ui.available_height() - 40.0).max(0.0));
            return;
        }
        let tasks = tasks(lines);
        let faults = self.check.iter().flat_map(|check| &check.faults);
        let altered: HashSet<u64> = faults
            .filter_map(|fault| match fault {
                Fault::Changed(n) => Some(*n),
                _ => None,
            })
            .collect();
        let mut rows = Vec::new();
        for (n, task) in tasks.iter().enumerate() {
            let id = &task[0].entry.task;
            // What VYRON says of the journal itself has no task.
            if id.is_empty() {
                rows.extend(task.iter().map(|line| Row::One(line)));
                continue;
            }
            let first = n == 0 || !self.sought.is_empty();
            let open = self.folds.get(id).copied().unwrap_or(first);
            rows.extend([Row::Head(task, open), Row::Under(task)]);
            if open {
                let lines = task.iter().filter(|l| l.entry.what != What::Asked);
                rows.extend(lines.map(|line| Row::One(line)));
            }
        }
        let mut folded = None;
        let height = (ui.available_height() - 40.0).max(ROW);
        ScrollArea::vertical()
            .id_salt(("vyron-ai-journal", self.everywhere))
            .auto_shrink([false, false])
            .max_height(height)
            .show_rows(ui, ROW, rows.len(), |ui, seen| {
                for n in seen {
                    let size = vec2(ui.available_width(), ROW);
                    ui.push_id(n, |ui| {
                        let layout = Layout::left_to_right(Align::Center);
                        ui.allocate_ui_with_layout(size, layout, |ui| {
                            ui.set_min_size(size);
                            if row(ui, &rows[n], &altered, self.everywhere, t, colors)
                                && let Row::Head(task, open) = rows[n]
                            {
                                folded = Some((task[0].entry.task.clone(), !open));
                            }
                        });
                    });
                }
            });
        if let Some((id, open)) = folded {
            self.folds.insert(id, open);
        }
    }

    /// Whether nothing was changed, and the buttons. True to read more.
    fn bottom(&mut self, ui: &mut Ui, t: &Strings, colors: &Palette) -> bool {
        let mut more = false;
        ui.separator();
        let state = self.state(t);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let any = self.check.as_ref().is_some_and(|c| c.lines > 0);
            // One that is not read can be erased, not one of a newer VYRON:
            // it says so.
            let still = self.erasing.is_none() && !self.asked;
            let button = egui::Button::new(format!("{}  {}", icons::TRASH, t.aj_erase));
            if any && ui.add_enabled(still, button).clicked() {
                self.asked = true;
                self.told = None;
            }
            if self.more {
                let button = egui::Button::new(t.aj_older);
                more = ui.add_enabled(!self.is_busy(), button).clicked();
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                if let Some((text, true)) = &state {
                    let text = RichText::new(format!("{}  {text}", icons::CHECK)).size(12.0);
                    let label = Label::new(text.color(colors.success)).truncate();
                    ui.add(label).on_hover_text(t.aj_limits);
                }
            });
        });
        more
    }
}

/// Draws a row; true when the person opens or closes its task. A line that is
/// not the one that was written stands out, and so does its task.
fn row(
    ui: &mut Ui,
    row: &Row<'_>,
    altered: &HashSet<u64>,
    everywhere: bool,
    t: &Strings,
    colors: &Palette,
) -> bool {
    match row {
        Row::Head(task, open) => {
            let asked = task.iter().find(|l| l.entry.what == What::Asked);
            let request = asked.map(|l| on_one(&l.entry.said)).unwrap_or_default();
            let request = if request.is_empty() {
                t.aj_no_request.to_owned()
            } else {
                request
            };
            let chevron = if *open {
                icons::CHEVRON_DOWN
            } else {
                icons::CHEVRON_RIGHT
            };
            let (mark, color) = if task.iter().any(|l| altered.contains(&l.n)) {
                (format!("{}  ", icons::WARNING), colors.error)
            } else {
                (String::new(), colors.text)
            };
            let text = RichText::new(format!("{chevron}  {mark}{request}")).strong();
            let label = Label::new(text.size(13.0).color(color)).truncate();
            let label = ui.add(label.selectable(false).sense(egui::Sense::click()));
            label.on_hover_text(request).clicked()
        }
        Row::Under(task) => {
            let first = &task[0].entry;
            let model = task.iter().find(|l| l.entry.what == What::Asked);
            let agent = task.iter().find_map(|l| match &l.entry.who {
                Who::External(name) => Some(name.as_str()),
                _ => None,
            });
            let by = agent.or(model.map(|l| l.entry.on.as_str())).unwrap_or("");
            let mut parts = vec![time(first.at, "%Y-%m-%d %H:%M"), by.to_owned()];
            if everywhere {
                parts.push(readable(Path::new(&first.project)));
            }
            parts.push(ending(task, t).to_owned());
            parts.retain(|p| !p.is_empty());
            ui.add_space(20.0);
            let text = RichText::new(parts.join("  ·  ")).size(11.5);
            ui.add(Label::new(text.color(colors.text_muted)).truncate());
            false
        }
        Row::One(line) => {
            let entry = &line.entry;
            let (mut icon, mut text, mut color) = words(entry, t, colors);
            if altered.contains(&line.n) {
                (icon, color) = (icons::WARNING, colors.error);
                text = format!("{} · {text}", line.n);
            }
            let left = if entry.task.is_empty() { 0.0 } else { 20.0 };
            ui.add_space(left);
            let at = time(entry.at, "%H:%M:%S");
            let at = RichText::new(at).size(11.5).color(colors.text_muted);
            let from = ui.cursor().left();
            ui.add(Label::new(at));
            ui.add_space((from + TIME - ui.cursor().left()).max(0.0));
            let line = RichText::new(format!("{icon}  {text}"))
                .size(12.5)
                .color(color);
            ui.add(Label::new(line).truncate())
                .on_hover_text(match entry.on.as_str() {
                    "" => text,
                    on => on.to_owned(),
                });
            false
        }
    }
}

/// How a task ended, in a word.
fn ending(task: &[&Line], t: &Strings) -> &'static str {
    let end = task.iter().find(|l| l.entry.what == What::Ended);
    match end.map(|l| (l.entry.said.as_str(), l.entry.ok)) {
        None => t.jn_no_end,
        Some(("done", Some(true))) => t.aj_ended_proved,
        Some(("done", Some(false))) => t.aj_ended_unproved,
        Some(("done", None)) => t.aj_ended,
        Some(("answered", _)) => t.aj_answered,
        Some(("stopped", _)) => t.aj_stopped,
        Some(("limit", _)) => t.aj_limit,
        Some(_) => t.aj_ended_badly,
    }
}

impl Tool for AiJournalState {
    fn is_open(&self) -> bool {
        self.open
    }

    fn show(&mut self, host: &mut dyn Host) {
        let erasing = self.erasing.take();
        *self = Self {
            open: true,
            erasing,
            everywhere: host.root().is_none(),
            ..Self::default()
        };
        self.read(host, false);
    }

    fn close(&mut self) {
        // What is being erased is finished.
        *self = Self {
            erasing: self.erasing.take(),
            ..Self::default()
        };
    }

    fn leave(&mut self, _host: &mut dyn Host, _left: &Path) {
        // It is of all the projects: an erasure goes on, and is told.
        self.reading = None;
        self.root = None;
        self.lines = None;
        self.folds.clear();
    }

    fn poll(&mut self, host: &mut dyn Host) {
        let t = host.strings();
        if self.reading.is_some() {
            let read = task::take(&mut self.reading, host, |t| t.aj_title);
            match read {
                Some(Ok(page)) => {
                    if !self.adding {
                        self.look_over(host);
                    }
                    let old = self.lines.take().filter(|_| self.adding);
                    let mut lines = old.unwrap_or_default();
                    lines.extend(page.lines);
                    self.lines = Some(lines);
                    self.more = page.more;
                    if let Some(aside) = page.aside {
                        self.told = Some(fill(t.aj_damaged, &[&readable(&aside)]));
                    }
                }
                Some(Err(trouble)) => {
                    self.trouble = Some(why(&trouble, t));
                    self.lines.get_or_insert_default();
                }
                None if self.reading.is_none() => {
                    self.lines.get_or_insert_default();
                }
                None => {}
            }
        }
        if let Some(Ok(check)) = task::take(&mut self.checking, host, |t| t.aj_title) {
            self.check = Some(check);
        }
        match task::take(&mut self.erasing, host, |t| t.aj_title) {
            Some(Ok(erased)) => {
                let text = fill(t.aj_erased_all, &[&many(erased.lines, t)]);
                host.say(Level::Info, text.clone());
                if self.open {
                    self.told = Some(text);
                    self.lines = None;
                    self.check = None;
                    self.read(host, false);
                }
            }
            Some(Err(trouble)) => {
                let text = why(&trouble, t);
                host.say(Level::Error, text.clone());
                self.trouble = Some(text);
            }
            None => {}
        }
        let idle = self.reading.is_none() && self.erasing.is_none();
        // The project open changed, or something else is looked for.
        let stale = self.lines.is_none() || self.sought != self.search.trim();
        if self.open && idle && stale {
            self.read(host, false);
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
        let (mut again, mut agreed, mut older) = (false, false, false);
        let header = modal::show(
            ctx,
            "vyron-ai-journal",
            t,
            colors,
            (icons::HISTORY, t.aj_title, ""),
            (780.0, 560.0),
            Some(t.pw_refresh),
            |ui| {
                again = self.top(ui, t, colors);
                if let Some((text, false)) = self.state(t) {
                    let text = RichText::new(format!("{}  {text}", icons::WARNING));
                    ui.add(Label::new(text.color(colors.error)).wrap());
                    ui.add_space(6.0);
                }
                agreed = self.notes(ui, t, colors);
                self.list(ui, t, colors);
                older = self.bottom(ui, t, colors);
            },
        );
        if agreed {
            self.erase(host);
        } else if older {
            self.read(host, true);
        } else if again || header.refresh && !self.is_busy() {
            self.told = None;
            self.read(host, false);
        }
        if header.close {
            self.close();
        }
        header.close
    }
}

#[cfg(test)]
mod tests;
