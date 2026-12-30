//! The versions of the languages a project asks for: looked at before a task
//! runs, so that a missing one is told before the failure. And whether its
//! tasks build in Debug or in Release.

use crate::icons;
use crate::modal;
use crate::workbench::Workbench;
use egui::{Id, RichText};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_core::script::quote;
use vyron_core::{Language, Strings};
use vyron_filesystem::made_of;
use vyron_filesystem::tasks::{Task, has_release};
use vyron_filesystem::toolchain::{self, Asked, Fit, Here, Kit, Need};
use vyron_panel::host::Versions;
use vyron_panel::task::{self, Ended};
use vyron_terminal::shells;

/// A language of a project: what is asked, and what is here.
#[derive(Clone)]
struct Row {
    /// The project inside that uses it, from the root of the open one.
    folder: PathBuf,
    kit: Kit,
    needs: Vec<Need>,
    here: Here,
}

impl Row {
    /// What is asked and is not here.
    fn missing(&self) -> Option<&Need> {
        let missing = |need: &&Need| need.fits(&self.here) == Fit::No;
        self.needs.iter().find(missing)
    }

    fn key(&self) -> Key {
        key(self.kit, &self.needs)
    }
}

/// What was asked for, and by which files: another version asked is another
/// question, and the same one from a folder inside is not.
type Key = (Kit, Vec<(PathBuf, String)>);

fn key(kit: Kit, needs: &[Need]) -> Key {
    let asked = needs.iter().map(|n| (n.file.clone(), n.asked.clone()));
    (kit, asked.collect())
}

/// What the versions are looked at for.
#[derive(Clone)]
enum For {
    /// This task waits.
    Task(Task),
    /// A tool, or the debugger, asks again until it is answered.
    Work(Wanted),
    /// The person wants the list.
    List,
}

/// The languages of a work, each with its folder from the root.
type Wanted = Vec<(PathBuf, Kit)>;

/// How long a refusal waits for the one that asked: it asks at each frame.
const HEARD: Duration = Duration::from_secs(5);

/// A look at the versions, in the background.
struct Look {
    root: PathBuf,
    purpose: For,
    work: task::Task<Vec<Row>>,
}

/// What is shown over the window.
struct Shown {
    root: PathBuf,
    purpose: For,
    rows: Vec<Row>,
    /// Whether one of its tools can build in Release.
    profile: bool,
}

/// The versions looked at, and the question asked.
#[derive(Default)]
pub(crate) struct Kits {
    look: Option<Look>,
    shown: Option<Shown>,
    /// The answers that let a task run without looking again: what was good,
    /// or what the person accepted.
    settled: HashSet<(PathBuf, Key)>,
    /// What the person did not start, and when, until it is told.
    refused: Option<(Wanted, Instant)>,
    /// The file to debug once its version is known.
    debugs: Option<PathBuf>,
}

impl Kits {
    /// The versions a project asks for are being looked at.
    pub(crate) fn looks(&self) -> bool {
        self.look.is_some()
    }

    /// The person is asked about them.
    pub(crate) fn asks(&self) -> bool {
        self.shown.is_some()
    }

    /// Nothing more is looked at nor waited for: the folder is not trusted
    /// any more, or another is open.
    pub(crate) fn forget(&mut self) {
        *self = Kits::default();
    }
}

/// What a look needs to know, with no window.
struct Question {
    root: PathBuf,
    shell: Option<shells::Shell>,
}

impl Question {
    /// Looks at the kits of these folders.
    fn look(&self, all: Vec<(PathBuf, Kit)>, worker: &task::Worker<()>) -> Vec<Row> {
        let in_shell = |command: &str| {
            let (program, args) = shells::to_ask(self.shell.as_ref(), command)?;
            let words = std::iter::once(program).chain(args);
            Some(words.map(|w| quote(&w)).collect::<Vec<_>>().join(" "))
        };
        let row = |(folder, kit): (PathBuf, Kit)| {
            let place = self.root.join(&folder);
            let needs = toolchain::needs(&place, &self.root, kit);
            let asked = Asked {
                folder: &place,
                root: &self.root,
                kit,
                needs: &needs,
                in_shell: &in_shell,
            };
            let here = toolchain::look(&asked, worker.stop_flag(), &|| !worker.stopped());
            Row {
                folder,
                kit,
                needs,
                here,
            }
        };
        all.into_iter().map(row).collect()
    }
}

impl Workbench {
    /// Whether the open project is built in Release.
    pub(crate) fn is_release(&self) -> bool {
        let root = self.explorer.tree.as_ref().map(|t| t.root());
        root.is_some_and(|root| self.state.is_release(root))
    }

    /// A task as it runs: in Release when the project is built so.
    pub(crate) fn in_profile(&self, task: &Task) -> Task {
        match self.explorer.tree.as_ref().map(|t| t.root()) {
            Some(root) if self.is_release() => task.in_release(root),
            _ => task.clone(),
        }
    }

    /// Whether a task must wait: the project asks for a version that was not
    /// looked at yet. It then starts by itself, or the person is asked.
    pub(crate) fn kits_hold(&mut self, root: &Path, task: &Task) -> bool {
        let kit = Kit::of(task.source).or_else(|| Kit::of_command(&task.command));
        let Some(kit) = kit else {
            return false;
        };
        let place = root.join(&task.folder);
        // The terminal says why it runs nothing there.
        if self.is_ssh_folder(root) || !self.may_run_in(&place) {
            return false;
        }
        let needs = toolchain::needs(&place, root, kit);
        let key = key(kit, &needs);
        if needs.is_empty() || (self.running.kits.settled).contains(&(root.to_path_buf(), key)) {
            return false;
        }
        let all = vec![(task.folder.clone(), kit)];
        self.kits_look(root, all, For::Task(task.clone()));
        true
    }

    /// What the versions say of a work of these languages, that asks again as
    /// long as it must wait.
    pub(crate) fn kits_say(&mut self, root: &Path, mut wanted: Wanted) -> Versions {
        let kits = &mut self.running.kits;
        let is_it = |purpose: &For| matches!(purpose, For::Work(one) if *one == wanted);
        let refused = kits.refused.take_if(|(one, _)| *one == wanted);
        if refused.is_some_and(|(_, at)| at.elapsed() < HEARD) {
            return Versions::No;
        }
        let looked = kits.look.as_ref().map(|look| &look.purpose);
        if looked
            .or(kits.shown.as_ref().map(|s| &s.purpose))
            .is_some_and(is_it)
        {
            return Versions::Wait;
        }
        // In its container, the versions are those the project chose.
        if self.is_ssh_folder(root) || self.running.rooms.of(root).is_some() {
            return Versions::Good;
        }
        let all = wanted.clone();
        wanted.retain(|(folder, kit)| {
            let place = root.join(folder);
            let needs = toolchain::needs(&place, root, *kit);
            let key = (root.to_path_buf(), key(*kit, &needs));
            let known = needs.is_empty() || self.running.kits.settled.contains(&key);
            !known && !self.is_held(&place)
        });
        if wanted.is_empty() {
            return Versions::Good;
        }
        let kits = &self.running.kits;
        // One question at a time: this one comes after.
        if kits.look.is_none() && kits.shown.is_none() {
            self.kits_look(root, all.clone(), For::Work(all));
        }
        Versions::Wait
    }

    /// Whether the debugger must wait: it then starts by itself, or the
    /// person is asked.
    pub(crate) fn kits_hold_debug(&mut self, file: &Path) -> bool {
        self.running.kits.debugs = None;
        let kit = match Language::from_path(file) {
            Language::Rust => Kit::Rust,
            Language::Python => Kit::Python,
            Language::Go => Kit::Go,
            Language::JavaScript | Language::TypeScript => Kit::Node,
            _ => return false,
        };
        let Some(root) = self.open_root() else {
            return false;
        };
        let Some(folder) = file.strip_prefix(&root).ok().and_then(Path::parent) else {
            return false;
        };
        match self.kits_say(&root, vec![(folder.to_path_buf(), kit)]) {
            Versions::Good => false,
            Versions::Wait => {
                self.running.kits.debugs = Some(file.to_path_buf());
                true
            }
            Versions::No => true,
        }
    }

    /// The file whose debugging waited, to be asked about again.
    pub(crate) fn kits_debugs(&mut self) -> Option<PathBuf> {
        self.running.kits.debugs.take()
    }

    fn kits_look(&mut self, root: &Path, all: Vec<(PathBuf, Kit)>, purpose: For) {
        if !self.may_run_in(root) {
            return;
        }
        let question = Question {
            root: root.to_path_buf(),
            shell: self.default_shell(),
        };
        let work = task::Task::spawn("vyron-kits", &self.repaint, move |worker| {
            question.look(all, worker)
        });
        self.running.kits.shown = None;
        self.running.kits.look = Some(Look {
            root: root.to_path_buf(),
            purpose,
            work,
        });
    }

    /// Takes what was looked at: the task that waits starts, or the person is
    /// asked.
    pub(crate) fn kits_poll(&mut self) {
        let Some(look) = &mut self.running.kits.look else {
            return;
        };
        let Some(ended) = look.work.poll() else {
            return;
        };
        let Some(Look { root, purpose, .. }) = self.running.kits.look.take() else {
            return;
        };
        if self.open_root().as_ref() != Some(&root) {
            return;
        }
        let rows = match ended {
            Ended::Done(rows) => rows,
            // The versions are not known: the task tells the rest.
            Ended::Lost => Vec::new(),
        };
        if let For::Work(wanted) = &purpose
            && rows.is_empty()
        {
            // Not to be looked at for ever.
            let keys = wanted.iter().map(|(folder, kit)| {
                let needs = toolchain::needs(&root.join(folder), &root, *kit);
                (root.clone(), key(*kit, &needs))
            });
            let keys: Vec<_> = keys.collect();
            self.running.kits.settled.extend(keys);
            return;
        }
        let good = rows.iter().filter(|row| row.missing().is_none());
        let good: Vec<_> = good.map(|row| (root.clone(), row.key())).collect();
        self.running.kits.settled.extend(good);
        match &purpose {
            For::Task(task) if rows.iter().all(|row| row.missing().is_none()) => {
                self.start_task(task.clone());
            }
            // It asks again, and is told so.
            For::Work(_) if rows.iter().all(|row| row.missing().is_none()) => {}
            For::Task(_) | For::Work(_) | For::List => {
                self.running.kits.shown = Some(Shown {
                    profile: has_profile(&root),
                    root,
                    purpose,
                    rows,
                });
            }
        }
    }

    /// Shows what the project asks for, what is here, and its profile.
    pub(crate) fn show_kits(&mut self) {
        let Some(root) = self.open_root() else {
            let text = self.strings().tasks_no_folder;
            self.say(Level::Info, text.to_owned());
            return;
        };
        if !self.may_run_in(&root) {
            return;
        }
        let mut all: Vec<(PathBuf, Kit)> = Vec::new();
        for part in made_of::parts(&root) {
            // Its programs are not those of the open folder.
            if self.is_held(&root.join(&part.folder)) {
                continue;
            }
            for kit in part.tools.iter().filter_map(|tool| Kit::of(*tool)) {
                let one = (part.folder.clone(), kit);
                if !all.contains(&one) {
                    all.push(one);
                }
            }
        }
        let text = self.strings().kit_checking;
        self.say(Level::Info, text.to_owned());
        self.kits_look(&root, all, For::List);
    }

    /// Builds the open project in Release, or in Debug again.
    pub(crate) fn toggle_release(&mut self) {
        let t = self.strings();
        let Some(root) = self.open_root() else {
            self.say(Level::Info, t.tasks_no_folder.to_owned());
            return;
        };
        let release = !self.state.is_release(&root);
        if release && !has_profile(&root) {
            self.say(Level::Info, t.kit_no_profile.to_owned());
            return;
        }
        self.online_change_git_anyway(|state| state.set_release(&root, release));
        let text = if release {
            t.kit_now_release
        } else {
            t.kit_now_debug
        };
        self.say(Level::Info, text.to_owned());
    }
}

/// Whether a tool of a project can build in Release.
fn has_profile(root: &Path) -> bool {
    let parts = made_of::parts(root);
    parts
        .iter()
        .any(|p| p.tools.iter().any(|t| has_release(*t)))
}

/// What the person chose.
enum Answer {
    Close,
    Run,
    Install(PathBuf, String, String),
    Profile,
}

/// The question before a task, or the list of the tools of the project.
pub(crate) fn window(wb: &mut Workbench, ctx: &egui::Context, t: &'static Strings) {
    let release = wb.is_release();
    let colors = wb.colors();
    let (muted, good, bad) = (colors.text_muted, colors.success, colors.warning);
    let Some(shown) = &wb.running.kits.shown else {
        return;
    };
    let mut answer = None;
    let modal = modal::ask(ctx, Id::unique("vyron-kits"), |ui| {
        ui.set_max_width(520.0);
        let list = matches!(shown.purpose, For::List);
        let title = if list { t.kit_tools } else { t.kit_title };
        modal::is_title(&ui.heading(title));
        ui.add_space(6.0);
        if list {
            ui.label(RichText::new(t.kit_intro).color(muted));
            ui.add_space(8.0);
            egui::ScrollArea::vertical()
                .max_height(280.0)
                .show(ui, |ui| {
                    for row in &shown.rows {
                        listed(ui, row, t, (good, bad, muted));
                    }
                });
            if shown.rows.is_empty() {
                ui.label(t.kit_none);
            }
            if shown.profile {
                ui.add_space(8.0);
                ui.label(RichText::new(t.kit_profile).strong());
                let debug = ui.radio(!release, t.kit_debug).clicked();
                let optimised = ui.radio(release, t.kit_release).clicked();
                if (debug && release) || (optimised && !release) {
                    answer = Some(Answer::Profile);
                }
                ui.label(RichText::new(t.kit_profile_help).size(11.5).color(muted));
            }
        }
        for row in shown.rows.iter().filter(|_| !list) {
            if let Some(found) = missing(ui, &shown.root, row, t, muted) {
                answer = Some(found);
            }
        }
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if !list && ui.button(t.kit_run).clicked() {
                answer = Some(Answer::Run);
            }
            if ui.button(RichText::new(t.close).strong()).clicked() {
                answer = Some(Answer::Close);
            }
        });
    });
    if modal.should_close() && answer.is_none() {
        answer = Some(Answer::Close);
    }
    match answer {
        None => {}
        Some(Answer::Profile) => wb.toggle_release(),
        Some(Answer::Close) => {
            if let Some(shown) = wb.running.kits.shown.take() {
                refuse(wb, shown.purpose);
            }
        }
        Some(Answer::Install(folder, title, command)) => {
            let shown = wb.running.kits.shown.take();
            // What the person asked for is what is run again afterwards.
            let runs = wb.terminal_task_here(Some(folder), title, &[&command]);
            match shown.map(|shown| shown.purpose) {
                Some(For::Task(task)) if runs => wb.running.tasks.last = Some(task),
                Some(purpose) => refuse(wb, purpose),
                None => {}
            }
        }
        Some(Answer::Run) => {
            if let Some(shown) = wb.running.kits.shown.take() {
                // Said once: not at each build of the day.
                let keys = shown.rows.iter().map(|row| (shown.root.clone(), row.key()));
                wb.running.kits.settled.extend(keys);
                if let For::Task(task) = shown.purpose {
                    wb.start_task(task);
                }
            }
        }
    }
}

/// The person does not start it: the one that waits is told.
fn refuse(wb: &mut Workbench, purpose: For) {
    if let For::Work(wanted) = purpose {
        wb.running.kits.refused = Some((wanted, Instant::now()));
        if let Some(ctx) = wb.repaint.get() {
            ctx.request_repaint();
        }
    }
}

/// What a project asks for and is not here, with what brings it.
fn missing(
    ui: &mut egui::Ui,
    root: &Path,
    row: &Row,
    t: &'static Strings,
    muted: egui::Color32,
) -> Option<Answer> {
    let need = row.missing()?;
    let mut answer = None;
    let (name, file) = (row.kit.name(), need.file.display().to_string());
    ui.label(fill(t.kit_asks, &[&name, &need.shown(), &file]));
    if row.here.absent {
        ui.label(t.kit_absent);
    } else {
        if row.here.refused {
            ui.label(t.kit_not_here);
        }
        if let Some(version) = &row.here.version {
            ui.label(fill(t.kit_has, &[version]));
        }
    }
    if let Some(tool) = need.comes_alone(&row.here) {
        ui.add_space(4.0);
        ui.label(fill(t.kit_alone, &[&tool]));
    }
    ui.add_space(8.0);
    if let Some(command) = need.install(&row.here) {
        ui.label(RichText::new(t.kit_command).color(muted));
        ui.horizontal(|ui| {
            ui.label(RichText::new(&command).monospace());
            if ui.button(t.lsp_install).clicked() {
                let title = format!("{name} {}", need.shown());
                answer = Some(Answer::Install(root.join(&row.folder), title, command));
            }
        });
    } else {
        ui.hyperlink_to(fill(t.kit_page, &[&name]), row.kit.page());
    }
    answer
}

/// One language, in the list.
fn listed(
    ui: &mut egui::Ui,
    row: &Row,
    t: &'static Strings,
    (good, bad, muted): (egui::Color32, egui::Color32, egui::Color32),
) {
    let short = row.missing().is_some();
    ui.horizontal(|ui| {
        let (icon, color) = if short {
            (icons::WARNING, bad)
        } else {
            (icons::CHECK, good)
        };
        ui.label(RichText::new(icon).color(color));
        ui.label(RichText::new(row.kit.name()).strong());
        if !row.folder.as_os_str().is_empty() {
            ui.label(RichText::new(row.folder.display().to_string()).color(muted));
        }
        let here = match &row.here.version {
            Some(version) => fill(t.kit_here, &[version]),
            None if row.here.absent => t.kit_here_none.to_owned(),
            None if row.here.refused => t.kit_here_refused.to_owned(),
            None => t.kit_here_unknown.to_owned(),
        };
        ui.label(here);
    });
    ui.indent("vyron-kits-asked", |ui| {
        if row.needs.is_empty() {
            ui.label(RichText::new(t.kit_nothing_asked).color(muted));
        }
        for need in &row.needs {
            let color = if need.fits(&row.here) == Fit::No {
                bad
            } else {
                muted
            };
            let file = need.file.display().to_string();
            let text = fill(t.kit_asked, &[&need.shown(), &file]);
            ui.label(RichText::new(text).color(color));
        }
    });
    ui.add_space(4.0);
}
