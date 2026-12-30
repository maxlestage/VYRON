//! Build Center: the builds of the project, in any language. Each one is
//! read for what it says is wrong and where, compared with the one before,
//! and kept on this computer (`vyron_understand::builds`).

use crate::measured::{self, AWAY, Away};
use egui::{
    Align, Color32, Frame, Layout, Margin, RichText, ScrollArea, Sense, Ui, Vec2, pos2, vec2,
};
use std::collections::{HashMap, VecDeque};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_core::process::{Who, written_for};
use vyron_filesystem::projects::Known;
use vyron_filesystem::tasks::{self, Group};
use vyron_panel::host::{Host, Versions};
use vyron_panel::look::{Palette, mix};
use vyron_panel::modal::{self, chip};
use vyron_panel::task::{Ended, Task};
use vyron_panel::tool::Tool;
use vyron_panel::unread::Unread;
use vyron_understand::builds::{self, Asked, Build, Change, History, Problem, Weight};
use vyron_understand::observatory::{self, duration};

/// How often what a build says is given to the window.
const EVERY: Duration = Duration::from_millis(100);

/// How many of the last lines are shown while it builds.
const LINES: usize = 200;

/// The height of a problem in the list.
const ROW: f32 = 40.0;

/// Which problems the list shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Filter {
    #[default]
    All,
    Errors,
    Warnings,
}

/// What a build says while it goes on.
#[derive(Debug, Default)]
struct Said {
    lines: Vec<String>,
    errors: usize,
}

/// What a build gives at its end: itself, unless it was stopped, or why
/// nothing ran; and why it could not be kept.
type Over = (Result<Option<Build>, String>, Option<String>);

/// A build going on.
struct Live {
    asked: Asked,
    task: Task<Over, Said>,
    lines: VecDeque<String>,
    errors: usize,
    started: Instant,
}

/// A build that ran in a terminal, being read.
struct Reading {
    root: PathBuf,
    task: Task<(Build, Option<String>)>,
}

/// The Build Center window.
#[derive(Default)]
pub struct BuildCenterState {
    open: bool,
    root: Option<PathBuf>,
    /// What builds the project, and the projects inside it.
    found: Vec<Asked>,
    /// The one chosen, by its title: its command may change.
    chosen: Option<String>,
    /// The builds of the project, oldest first.
    builds: Vec<Build>,
    /// The one shown, by when it ended; the last one without it.
    shown: Option<i64>,
    filter: Filter,
    clearing: bool,
    error: Option<String>,
    live: Option<Live>,
    /// Whether a build starts once the versions of the languages are known.
    held: bool,
    /// Those that go on in the projects left, and since when they are.
    elsewhere: HashMap<PathBuf, (Live, Instant)>,
    /// The builds kept, being read: they were not before their project is
    /// known.
    history: Option<Task<io::Result<Vec<Build>>>>,
    /// They are being forgotten.
    forgetting: Option<Task<io::Result<()>>>,
    readings: Vec<Reading>,
    /// What the last reading of the project left out.
    unread: Unread,
}

/// Adds a build to those kept of its project. Said when it fails.
fn keep(dir: Option<PathBuf>, project: &Known, build: &Build) -> Option<String> {
    let project = project.wait()?;
    let kept = History::of(&dir?, &project).add(build);
    kept.err().map(|e| e.to_string())
}

/// Adds a build to those shown, as the history does.
fn push(builds: &mut Vec<Build>, build: Build) {
    builds.push(build);
    let beyond = builds.len().saturating_sub(builds::MOST_BUILDS);
    builds.drain(..beyond);
}

/// How a build ended, for the status bar.
fn said(build: &Build, t: &Strings) -> (Level, String) {
    let took = duration(t, Duration::from_millis(build.took));
    let errors = build.count(Weight::Error);
    if build.ok() {
        (Level::Info, fill(t.run_done, &[&build.title, &took]))
    } else if errors > 0 {
        (Level::Warn, fill(t.bc_failed, &[&build.title, &errors]))
    } else {
        let failed = [&build.title as &dyn std::fmt::Display, &code(build), &took];
        (Level::Warn, fill(t.run_failed, &failed))
    }
}

fn code(build: &Build) -> String {
    build.exit.map_or_else(|| "?".to_owned(), |c| c.to_string())
}

impl Live {
    fn listen(&mut self) -> Option<Ended<Over>> {
        let ended = self.task.poll();
        for said in self.task.items() {
            self.lines.extend(said.lines);
            self.errors = said.errors;
        }
        let beyond = self.lines.len().saturating_sub(LINES);
        self.lines.drain(..beyond);
        ended
    }

    fn away<'a>(&'a self, project: &'a PathBuf, since: Instant) -> Away<'a, Over, Said> {
        Away {
            project,
            command: &self.asked.command,
            run: &self.task,
            since,
        }
    }
}

impl BuildCenterState {
    /// Whether a build is running.
    pub fn building(&self) -> bool {
        self.live.is_some()
    }

    /// The one chosen, or the first.
    fn asked(&self) -> Option<&Asked> {
        let chosen = self.chosen.as_ref();
        let found = chosen.and_then(|c| self.found.iter().find(|a| a.title == *c));
        found.or_else(|| self.found.first())
    }

    /// The builds of what is chosen: their places among all of them.
    fn of_chosen(&self) -> Vec<usize> {
        let title = self.asked().map(|a| a.title.as_str());
        let all = self.builds.iter().enumerate();
        // What built it is no longer in the project: they are still shown.
        all.filter(|(_, b)| title.is_none_or(|title| b.title == title))
            .map(|(at, _)| at)
            .collect()
    }

    /// Opens Build Center on the project.
    fn show_build_center(&mut self, host: &mut dyn Host) {
        self.build_center_poll(host);
        let root = host.root();
        if root != self.root {
            self.forget(false);
            self.root = root;
            let left = self.root.as_ref().and_then(|r| self.elsewhere.remove(r));
            self.live = left.map(|(live, _)| live);
        }
        self.open = true;
        let Some(root) = self.root.clone() else {
            return;
        };
        self.unread = host.unread();
        let room = measured::room_of(host, Some(&root));
        let (found, _) = written_for(room, || tasks::detect(&root));
        let found = found.into_iter().filter(|task| task.group == Group::Build);
        self.found = found
            .map(|task| self::asked(&host.as_built(&task), &root))
            .collect();
        self.read_kept(host, &root);
    }

    fn read_kept(&mut self, host: &mut dyn Host, root: &Path) {
        let (dir, project) = (host.kept_file("builds"), host.project_now(root));
        self.history = Some(Task::spawn(
            "vyron-builds-kept",
            &host.repaint(),
            move |_| match dir.zip(project.wait()) {
                Some((dir, project)) => History::of(&dir, &project).read(),
                None => Ok(Vec::new()),
            },
        ));
    }

    /// Builds what is chosen, if the project may run.
    fn build(&mut self, host: &mut dyn Host) {
        let Some(asked) = self.asked().cloned() else {
            return;
        };
        if self.building() {
            return;
        }
        // One inside may not be trusted with the project.
        if !host.may_run(&asked.root) || !host.may_run(&asked.folder) {
            return;
        }
        self.error = host.strings().no_shell_in(&asked.root);
        if self.error.is_some() {
            return;
        }
        let folder = asked
            .folder
            .strip_prefix(&asked.root)
            .unwrap_or(&asked.folder);
        let command = (folder.to_path_buf(), asked.command.clone());
        let versions = host.versions(&asked.root, &[command]);
        self.held = versions == Versions::Wait;
        if versions != Versions::Good {
            return;
        }
        self.shown = None;
        let (dir, project) = (host.kept_file("builds"), host.project_now(&asked.root));
        let room = measured::room_of(host, Some(&asked.root));
        let place = host.runs().enter(Who::BuildCenter, &asked.root);
        let build = asked.clone();
        let task = Task::spawn("vyron-build", &host.repaint(), move |w| {
            let mut said = Said::default();
            let mut given = Instant::now();
            let mut say = |line, errors| {
                if place.told_to_stop() {
                    w.stop_flag().store(true, Ordering::Relaxed);
                }
                said.lines.push(line);
                said.errors = errors;
                if given.elapsed() >= EVERY {
                    let next = Said {
                        lines: Vec::new(),
                        errors,
                    };
                    w.send(std::mem::replace(&mut said, next));
                    given = Instant::now();
                }
            };
            // Asked just above, and let go of when the project is left.
            let built = builds::build(&build, room, &|| true, w.stop_flag(), &mut say);
            let kept = built.as_ref().ok().and_then(Option::as_ref);
            let unkept = kept.and_then(|build| keep(dir, &project, build));
            (built, unkept)
        });
        self.live = Some(Live {
            asked,
            task,
            lines: VecDeque::new(),
            errors: 0,
            started: Instant::now(),
        });
    }

    /// Reads a build that ended in a terminal of the project: all it said is
    /// in `text`.
    pub fn built_in_terminal(
        &mut self,
        host: &mut dyn Host,
        task: &tasks::Task,
        root: &Path,
        text: String,
        (exit, took): (Option<i32>, Duration),
    ) {
        let (dir, project) = (host.kept_file("builds"), host.project_now(root));
        let asked = asked(task, root);
        self.readings.push(Reading {
            root: root.to_path_buf(),
            task: Task::spawn("vyron-build-read", &host.repaint(), move |_| {
                let build = asked.read(&text, exit, took);
                let unkept = keep(dir, &project, &build);
                (build, unkept)
            }),
        });
    }

    fn build_center_poll(&mut self, host: &mut dyn Host) {
        if std::mem::take(&mut self.held) {
            self.build(host);
        }
        let ended = self.live.as_mut().and_then(Live::listen);
        if let Some((ended, live)) = ended.and_then(|ended| Some((ended, self.live.take()?))) {
            self.over(host, &live.asked.root, ended);
        }
        self.poll_away(host, AWAY);
        self.poll_kept(host);
    }

    /// Takes what goes on in the projects left, and stops it after `most`.
    fn poll_away(&mut self, host: &mut dyn Host, most: Duration) {
        let t = host.strings();
        for project in self.elsewhere.keys().cloned().collect::<Vec<_>>() {
            let Some((mut live, since)) = self.elsewhere.remove(&project) else {
                continue;
            };
            if let Some((level, text)) = live.away(&project, since).too_long(most, t) {
                host.say(level, text);
            }
            match live.listen() {
                Some(ended) => self.over(host, &project, ended),
                None => drop(self.elsewhere.insert(project, (live, since))),
            }
        }
    }

    fn poll_kept(&mut self, host: &mut dyn Host) {
        let mut read = Vec::new();
        self.readings.retain_mut(|reading| {
            let ended = reading.task.poll();
            let over = ended.is_some();
            read.extend(ended.map(|ended| (std::mem::take(&mut reading.root), ended)));
            !over
        });
        for (root, ended) in read {
            // How it ended is said where it ran.
            if let Ended::Done((build, unkept)) = ended {
                if let Some(why) = unkept {
                    host.say(Level::Error, why);
                }
                if build.count(Weight::Error) > 0 && host.root().as_ref() == Some(&root) {
                    let (level, text) = said(&build, host.strings());
                    host.say(level, text);
                }
                self.add(&root, build);
            }
        }
        if let Some(ended) = self.history.as_mut().and_then(Task::poll) {
            self.history = None;
            match ended {
                Ended::Done(Ok(kept)) => {
                    // Those that ended meanwhile may not be in it.
                    let mine = std::mem::replace(&mut self.builds, kept);
                    for build in mine {
                        if !self.builds.contains(&build) {
                            push(&mut self.builds, build);
                        }
                    }
                    let last = self.builds.last().map(|b| b.title.clone());
                    self.chosen = self.chosen.take().or(last);
                }
                Ended::Done(Err(e)) => self.error = Some(e.to_string()),
                Ended::Lost => {}
            }
        }
        if let Some(ended) = self.forgetting.as_mut().and_then(Task::poll) {
            self.forgetting = None;
            if let Ended::Done(Err(e)) = ended {
                self.error = Some(e.to_string());
            }
        }
    }

    /// Takes how a build of the project in `root` ended.
    fn over(&mut self, host: &mut dyn Host, root: &Path, ended: Ended<Over>) {
        let t = host.strings();
        let (built, unkept) = match ended {
            Ended::Done(over) => over,
            Ended::Lost => (Err(fill(t.task_lost, &[&t.bc_title])), None),
        };
        if let Some(why) = unkept {
            host.say(Level::Error, why);
        }
        match built {
            Ok(Some(build)) => {
                host.run_over(root, Some(said(&build, t)));
                self.add(root, build);
            }
            // The person stopped it: they know.
            Ok(None) => host.run_over(root, None),
            Err(why) => {
                host.run_over(root, Some((Level::Error, why.clone())));
                if self.root.as_deref() == Some(root) {
                    self.error = Some(why);
                }
            }
        }
    }

    fn add(&mut self, root: &Path, build: Build) {
        // Kept for its project; the one shown has its own.
        if self.root.as_deref() == Some(root) {
            self.chosen = Some(build.title.clone());
            self.shown = None;
            push(&mut self.builds, build);
        }
    }

    fn forget_kept(&mut self, host: &mut dyn Host) {
        let Some(root) = self.root.clone() else {
            return;
        };
        self.builds.clear();
        self.shown = None;
        let (dir, project) = (host.kept_file("builds"), host.project_now(&root));
        self.forgetting = Some(Task::spawn(
            "vyron-builds-forgotten",
            &host.repaint(),
            move |_| match dir.zip(project.wait()) {
                Some((dir, project)) => History::of(&dir, &project).clear(),
                None => Ok(()),
            },
        ));
    }

    /// Lets go of the project: its build is stopped unless it `goes_on`.
    fn forget(&mut self, goes_on: bool) {
        // Let go of, it stops.
        let live = self.live.take().filter(|_| goes_on);
        let root = self.root.take();
        if let (Some(live), Some(root)) = (live, root) {
            self.elsewhere.insert(root, (live, Instant::now()));
        }
        *self = Self {
            open: self.open,
            elsewhere: std::mem::take(&mut self.elsewhere),
            readings: std::mem::take(&mut self.readings),
            ..Self::default()
        };
    }
}

/// What a task builds.
fn asked(task: &tasks::Task, root: &Path) -> Asked {
    let inside = !task.folder.as_os_str().is_empty();
    Asked {
        title: task.title(),
        command: task.line(),
        root: root.to_path_buf(),
        folder: if inside {
            root.join(&task.folder)
        } else {
            root.to_path_buf()
        },
    }
}

impl Tool for BuildCenterState {
    fn is_open(&self) -> bool {
        self.open
    }

    fn unread(&self) -> Option<&Unread> {
        Some(&self.unread)
    }

    fn show(&mut self, host: &mut dyn Host) {
        self.show_build_center(host);
    }

    fn at_work(&self, t: &'static Strings) -> Option<String> {
        self.building().then(|| t.bc_title.to_owned())
    }

    fn away(&self, left: &Path) -> Option<String> {
        let (live, _) = self.elsewhere.get(left)?;
        Some(live.asked.command.clone())
    }

    fn leave(&mut self, host: &mut dyn Host, left: &Path) {
        self.forget(host.goes_on(left));
    }

    fn close(&mut self) {
        self.open = false;
    }

    fn poll(&mut self, host: &mut dyn Host) {
        self.build_center_poll(host);
    }

    fn window(
        &mut self,
        host: &mut dyn Host,
        ctx: &egui::Context,
        t: &'static Strings,
        colors: &Palette,
    ) -> bool {
        window(self, host, ctx, t, colors)
    }
}

enum Action {
    Build,
    Stop,
    Clear,
    Go(PathBuf, usize, usize),
}

fn window(
    me: &mut BuildCenterState,
    host: &mut dyn Host,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) -> bool {
    if !me.open {
        return false;
    }
    if me.building() {
        ctx.request_repaint_after(Duration::from_millis(150));
    }
    let mut action = None;
    let header = modal::show(
        ctx,
        "vyron-build-center",
        t,
        colors,
        (vyron_panel::icons::BUILD_CENTER, t.bc_title, ""),
        (1100.0, 740.0),
        None,
        |ui| action = contents(ui, me, t, colors),
    );
    let mut closed = header.close;
    match action {
        Some(Action::Build) => me.build(host),
        Some(Action::Stop) => {
            if let Some(live) = &me.live {
                live.task.stop();
            }
        }
        Some(Action::Clear) => me.forget_kept(host),
        Some(Action::Go(path, line, column)) => {
            closed = true;
            host.open_file(path, line.saturating_sub(1), column.saturating_sub(1));
        }
        None => {}
    }
    if closed {
        me.open = false;
    }
    closed
}

fn muted(text: impl Into<String>, colors: &Palette) -> RichText {
    RichText::new(text).size(12.0).color(colors.text_muted)
}

fn contents(
    ui: &mut Ui,
    state: &mut BuildCenterState,
    t: &Strings,
    colors: &Palette,
) -> Option<Action> {
    let away = state.elsewhere.iter();
    let away = away.map(|(project, (live, since))| live.away(project, *since));
    measured::away(ui, away, t, colors);
    if state.root.is_none() {
        ui.label(muted(t.tm_no_folder, colors));
        return None;
    }
    ui.label(muted(t.bc_intro, colors));
    ui.add_space(6.0);
    let mut action = head(ui, state, t, colors);
    if let Some(e) = &state.error {
        ui.add_space(4.0);
        ui.label(RichText::new(e).size(12.0).color(colors.error));
    }
    if state.found.is_empty() {
        ui.add_space(4.0);
        let none = fill(t.bc_none, &[&tasks::USER_FILE]);
        ui.label(RichText::new(none).size(12.0).color(colors.warning));
    }
    ui.add_space(8.0);
    if let Some(live) = &state.live {
        progress(ui, live, t, colors);
        return action;
    }
    let mine = state.of_chosen();
    let shown = state.shown.and_then(|at| {
        let mut mine = mine.iter().copied();
        mine.find(|i| state.builds[*i].at == at)
    });
    let Some(at) = shown.or(mine.last().copied()) else {
        if state.history.is_none() && !state.found.is_empty() {
            ui.label(muted(t.bc_never, colors));
        }
        return action;
    };
    let build = &state.builds[at];
    let change = builds::change(&state.builds, at);
    tiles(ui, build, change.as_ref(), t, colors);
    ui.add_space(8.0);
    if mine.len() > 1 {
        let picked = strip(ui, &state.builds, &mine, at, t, colors);
        if let Some(picked) = picked {
            state.shown = Some(state.builds[picked].at);
        }
        ui.add_space(8.0);
    }
    let root = state.root.as_deref();
    let went = problems(
        ui,
        (build, change.as_ref()),
        root,
        &mut state.filter,
        t,
        colors,
    );
    action = went.or(action);
    action
}

/// What to build, the button that does it, and the one that forgets.
fn head(
    ui: &mut Ui,
    state: &mut BuildCenterState,
    t: &Strings,
    colors: &Palette,
) -> Option<Action> {
    let mut action = None;
    let building = state.building();
    ui.horizontal(|ui| {
        let chosen = match &state.live {
            Some(live) => Some(&live.asked),
            None => state.asked(),
        };
        if let Some(asked) = chosen {
            let (title, command) = (asked.title.clone(), asked.command.clone());
            ui.add_enabled_ui(!building, |ui| {
                let list = egui::ComboBox::from_id_salt("vyron-build-what")
                    .selected_text(&title)
                    .width(260.0);
                let list = list.show_ui(ui, |ui| {
                    for asked in &state.found {
                        let row = ui.selectable_label(asked.title == title, &asked.title);
                        let row = row.on_hover_text(RichText::new(&asked.command).monospace());
                        if row.clicked() {
                            state.chosen = Some(asked.title.clone());
                            (state.shown, state.error) = (None, None);
                        }
                    }
                });
                let shown = list.response;
                shown.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::ComboBox, true, t.bc_what)
                });
                shown.on_hover_text(RichText::new(&command).monospace());
            });
            let (icon, label, fill_color) = if building {
                (vyron_panel::icons::STOP, t.po_stop, colors.error)
            } else {
                (vyron_panel::icons::PLAY, t.bc_build, colors.accent)
            };
            let label = RichText::new(format!("{icon}  {label}")).size(13.0);
            let button = egui::Button::new(label.color(colors.accent_text))
                .fill(fill_color)
                .corner_radius(8)
                .min_size(vec2(120.0, 26.0));
            let stopping = state.live.as_ref().is_some_and(|l| l.task.stopping());
            if ui.add_enabled(!stopping, button).clicked() {
                action = Some(if building {
                    Action::Stop
                } else {
                    Action::Build
                });
            }
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            // One still being written would come back.
            let idle = !building && state.readings.is_empty() && state.elsewhere.is_empty();
            if state.builds.is_empty() || !idle {
                state.clearing = false;
                return;
            }
            let label = match state.clearing {
                true => t.tr_clear_sure,
                false => t.tr_clear,
            };
            if ui.button(RichText::new(label).size(12.0)).clicked() {
                if state.clearing {
                    action = Some(Action::Clear);
                }
                state.clearing = !state.clearing;
            }
        });
    });
    action
}

/// While it builds: for how long, the errors until now, and what it says.
fn progress(ui: &mut Ui, live: &Live, t: &Strings, colors: &Palette) {
    ui.horizontal(|ui| {
        vyron_panel::spinner::spinner(ui);
        let took = duration(t, live.started.elapsed());
        let going = fill(t.bc_going, &[&took, &live.errors]);
        let color = if live.errors > 0 {
            colors.error
        } else {
            colors.text
        };
        ui.label(RichText::new(going).size(13.0).color(color));
    });
    ui.add_space(6.0);
    let mut text = String::new();
    for line in &live.lines {
        text.push_str(line);
        text.push('\n');
    }
    output(ui, "vyron-build-lines", &text, colors);
}

fn output(ui: &mut Ui, id: &str, text: &str, colors: &Palette) {
    Frame::new()
        .fill(colors.background)
        .corner_radius(8)
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            ScrollArea::vertical()
                .id_salt(id)
                .auto_shrink([false, true])
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    let text = RichText::new(text).monospace().size(11.5);
                    ui.add(egui::Label::new(text).wrap().selectable(true));
                });
        });
}

/// How it ended, how long it took, and what is new since the one before.
fn tiles(ui: &mut Ui, build: &Build, change: Option<&Change>, t: &Strings, colors: &Palette) {
    let width = (ui.available_width() - 8.0 * 3.0) / 4.0;
    let new = |weight| {
        let new = change.map_or(&[][..], |c| &c.new);
        let of_weight = new.iter().filter(|i| build.problems[**i].weight == weight);
        let new = of_weight.count();
        if new > 0 {
            fill(t.bc_new_ones, &[&new])
        } else {
            String::new()
        }
    };
    let when = crate::test_radar::when(build.at);
    let (result, color) = match build.ok() {
        true => (t.bc_ok, colors.success),
        false => (t.bc_bad, colors.error),
    };
    let took = Duration::from_millis(build.took);
    let slower = change.map(|c| {
        let before = duration(t, Duration::from_millis(c.took));
        // Of less than a second, a difference says nothing.
        let percent = observatory::change(c.took as f64, build.took as f64);
        match percent.filter(|_| c.took.max(build.took) >= 1000) {
            Some(percent) => fill(
                t.bc_before,
                &[&before, &format!("{percent:+.0}").replace('-', "−")],
            ),
            None => fill(t.bc_same, &[&before]),
        }
    });
    let errors = build.count(Weight::Error);
    let warnings = build.count(Weight::Warning);
    let of = |count, color| if count > 0 { color } else { colors.text };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let all = [
            (t.bc_result, result.to_owned(), when, color),
            (
                t.bc_took,
                duration(t, took),
                slower.unwrap_or_default(),
                colors.text,
            ),
            (
                t.bc_errors,
                errors.to_string(),
                new(Weight::Error),
                of(errors, colors.error),
            ),
            (
                t.bc_warnings,
                warnings.to_string(),
                new(Weight::Warning),
                of(warnings, colors.warning),
            ),
        ];
        for (title, value, more, color) in all {
            tile(ui, width, title, value, more, color, colors);
        }
    });
}

fn tile(
    ui: &mut Ui,
    width: f32,
    title: &str,
    value: String,
    more: String,
    color: Color32,
    colors: &Palette,
) {
    Frame::new()
        .fill(colors.background)
        .corner_radius(8)
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(width - 24.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(muted(title, colors).size(11.0));
                ui.label(RichText::new(value).size(18.0).color(color));
                let more = if more.is_empty() { " ".into() } else { more };
                ui.add(egui::Label::new(muted(more, colors).size(11.0)).truncate());
            });
        });
}

/// The builds one after the other, as high as they were long: the one that is
/// clicked is shown.
fn strip(
    ui: &mut Ui,
    builds: &[Build],
    mine: &[usize],
    shown: usize,
    t: &Strings,
    colors: &Palette,
) -> Option<usize> {
    const HEIGHT: f32 = 34.0;
    let mut picked = None;
    let step = (ui.available_width() / builds::MOST_BUILDS as f32).min(24.0);
    let longest = mine.iter().map(|i| builds[*i].took).max().unwrap_or(1);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        for at in mine.iter().copied() {
            let build = &builds[at];
            let (rect, bar) = ui.allocate_exact_size(vec2(step, HEIGHT), Sense::click());
            let part = build.took as f32 / longest.max(1) as f32;
            let top = rect.bottom() - (HEIGHT * part).max(4.0);
            let full = egui::Rect::from_min_max(
                pos2(rect.left() + 1.0, top),
                pos2(rect.right() - 1.0, rect.bottom()),
            );
            let color = if build.ok() {
                colors.success
            } else {
                colors.error
            };
            let strong = at == shown || bar.hovered() || bar.has_focus();
            let color = if strong {
                color
            } else {
                mix(colors.surface, color, 0.5)
            };
            ui.painter().rect_filled(full, 2.0, color);
            let result = if build.ok() { t.bc_ok } else { t.bc_bad };
            let took = duration(t, Duration::from_millis(build.took));
            let when = crate::test_radar::when(build.at);
            let name = format!("{when} · {result} · {took}");
            bar.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
            if bar.on_hover_text(name).clicked() {
                picked = Some(at);
            }
        }
    });
    picked
}

/// What is wrong, each with what leads to it.
fn problems(
    ui: &mut Ui,
    (build, change): (&Build, Option<&Change>),
    root: Option<&Path>,
    filter: &mut Filter,
    t: &Strings,
    colors: &Palette,
) -> Option<Action> {
    let mut action = None;
    ui.horizontal_wrapped(|ui| {
        let count = |weight| build.count(weight);
        for (which, label, count) in [
            (Filter::All, t.bc_all, build.problems.len()),
            (Filter::Errors, t.bc_errors, count(Weight::Error)),
            (Filter::Warnings, t.bc_warnings, count(Weight::Warning)),
        ] {
            let label = format!("{label} ({count})");
            let label = ui.selectable_label(*filter == which, label);
            if label.clicked() {
                *filter = which;
            }
        }
        if let Some(change) = change.filter(|c| c.gone > 0) {
            ui.label(RichText::new(fill(t.bc_gone, &[&change.gone])).color(colors.success));
        }
        if build.more > 0 {
            ui.label(muted(fill(t.bc_more, &[&build.more]), colors));
        }
    });
    ui.add_space(4.0);
    let rows: Vec<(usize, &Problem)> = build
        .problems
        .iter()
        .enumerate()
        .filter(|(_, p)| match filter {
            Filter::All => true,
            Filter::Errors => p.weight == Weight::Error,
            Filter::Warnings => p.weight == Weight::Warning,
        })
        .collect();
    let height = match build.tail.is_empty() {
        true => ui.available_height(),
        false => (ui.available_height() * 0.4).min(rows.len() as f32 * ROW),
    };
    if rows.is_empty() && build.tail.is_empty() {
        ui.label(muted(t.bc_nothing, colors));
        return None;
    }
    if !rows.is_empty() {
        ScrollArea::vertical()
            .id_salt("vyron-build-problems")
            .max_height(height)
            .auto_shrink([false, true])
            .show_rows(ui, ROW, rows.len(), |ui, shown| {
                for (at, problem) in &rows[shown] {
                    let new = change.is_some_and(|c| c.new.contains(at));
                    let path = root.and_then(|root| problem.path(root));
                    if row(ui, problem, new, path.is_some(), t, colors)
                        && let Some(path) = path
                    {
                        action = Some(Action::Go(path, problem.line, problem.column));
                    }
                }
            });
    }
    if !build.tail.is_empty() {
        ui.add_space(6.0);
        ui.label(muted(t.bc_no_place, colors));
        output(ui, "vyron-build-tail", &build.tail, colors);
    }
    action
}

/// One of them: whether it was clicked.
fn row(
    ui: &mut Ui,
    problem: &Problem,
    new: bool,
    leads: bool,
    t: &Strings,
    colors: &Palette,
) -> bool {
    let (color, weight) = match problem.weight {
        Weight::Error => (colors.error, t.bc_error),
        Weight::Warning => (colors.warning, t.bc_warning),
    };
    let sense = if leads {
        Sense::click()
    } else {
        Sense::hover()
    };
    let size = vec2(ui.available_width(), ROW - ui.spacing().item_spacing.y);
    let (rect, whole) = ui.allocate_exact_size(size, sense);
    if leads && (whole.hovered() || whole.has_focus()) {
        let lit = mix(colors.surface, colors.accent, 0.12);
        ui.painter().rect_filled(rect, 6.0, lit);
    }
    let edge = egui::Rect::from_min_size(rect.min, vec2(3.0, rect.height()));
    ui.painter().rect_filled(edge, 1.5, color);
    let place = match (problem.line, problem.column) {
        _ if problem.file.is_empty() => String::new(),
        (0, _) => problem.file.clone(),
        (line, 0) => format!("{}:{line}", problem.file),
        (line, column) => format!("{}:{line}:{column}", problem.file),
    };
    let inside = rect.shrink2(vec2(12.0, 2.0));
    let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(inside));
    inner.spacing_mut().item_spacing.y = 1.0;
    inner.horizontal(|ui| {
        if new {
            chip(ui, t.bc_new, colors.accent, colors);
        }
        let said = RichText::new(&problem.message).size(13.0);
        ui.add(egui::Label::new(said).truncate().selectable(false));
    });
    let below = match problem.code.is_empty() {
        true => format!("{weight}   {place}"),
        false => format!("{weight} {}   {place}", problem.code),
    };
    let below = muted(below, colors).size(11.5);
    inner.add(egui::Label::new(below).truncate().selectable(false));
    if leads {
        let name = format!("{weight} {place} {}", problem.message);
        whole.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
    }
    let whole = whole.on_hover_text(&problem.message);
    match leads {
        true => whole
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked(),
        false => false,
    }
}

#[cfg(test)]
mod tests;
