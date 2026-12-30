//! Test Radar: the tests of the project run from here, read as they pass,
//! and kept run after run: what broke, what is slow, what is flaky
//! (`vyron-understand`).

mod lines;
mod pictures;

use crate::measured::room_of;
use egui::{Color32, Frame, Margin, RichText, ScrollArea, Sense, Ui};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_core::process::{Room, Who, written_for};
use vyron_filesystem::projects::Known;
use vyron_panel::host::{Host, Versions};
use vyron_panel::look::Palette;
use vyron_panel::modal::{self, chip};
use vyron_panel::task::{Ended, Task};
use vyron_panel::took;
use vyron_panel::tool::Tool;
use vyron_panel::unread::Unread;
use vyron_understand::covered::{Covered, Lack};
use vyron_understand::test_radar::{self as radar, History, Outcome, Progress, Run, Stats};

/// Which tests the list shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Filter {
    /// Every test.
    #[default]
    All,
    /// Those that failed last.
    Failed,
    /// Those that pass or fail by chance.
    Flaky,
    /// The slowest first.
    Slow,
    /// Not the tests: the lines that none of them runs.
    Never,
}

/// A run going.
struct Going {
    /// The project where it started: another one may be open when it ends.
    root: PathBuf,
    /// Which project it is: another one may be in this folder then.
    project: Known,
    task: Task<Over, Progress>,
    /// How far it is.
    progress: Progress,
}

/// What a run gives.
struct Over {
    /// The run, and it as it is kept: none when the tests did not run.
    run: Option<(Run, Run)>,
    /// The lines it ran, when they were asked for.
    lines: Option<Result<Covered, Lack>>,
    /// Why something of it could not be kept.
    unkept: Option<String>,
}

/// Some tests to run again: their command, and that of all of them.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Part {
    command: String,
    of: String,
}

/// The Test Radar window.
#[derive(Default)]
pub struct TestRadarState {
    /// Whether it is open.
    pub open: bool,
    /// The project.
    pub root: Option<PathBuf>,
    /// The command that runs the tests.
    pub command: String,
    /// Those the person wrote in the projects left.
    commands: HashMap<PathBuf, String>,
    /// The commands found in the project.
    pub found: Vec<String>,
    /// Where these commands run, when it is not on this computer.
    place: Option<Arc<dyn Room>>,
    /// The runs kept, oldest first.
    pub runs: Vec<Run>,
    /// The tests across the runs.
    pub stats: Vec<Stats>,
    /// Where the tests are, with those run again since the last whole run.
    now: Option<Run>,
    /// How to run those that failed again, and how many they are.
    failed: Option<(Part, usize)>,
    /// How to run the test chosen alone.
    alone: Option<Part>,
    /// A test asked from its line, which is chosen once it ran.
    choose: bool,
    /// Which tests the list shows.
    pub filter: Filter,
    /// Only the tests whose name holds this.
    pub find: String,
    /// The test chosen, by its key.
    pub selected: Option<String>,
    /// Whether forgetting the history waits for a second click.
    pub clearing: bool,
    going: Option<Going>,
    /// What starts once the versions of the languages are known: some tests
    /// alone, and whether the lines are measured.
    held: Option<(Option<Part>, bool)>,
    /// Whether the runs kept were read: not before the project is known.
    read: bool,
    /// The runs ended before that, each with its project.
    waiting: Vec<(Known, Run)>,
    /// The project whose runs are to be forgotten, once it is known.
    forgetting: Option<Known>,
    /// What the last reading of the project left out.
    unread: Unread,
    /// The lines the tests ran, when they were last measured.
    measured: lines::Measured,
    /// What was on the screen when the test chosen failed.
    pictures: pictures::Pictures,
}

impl TestRadarState {
    /// Whether the tests are running.
    pub fn running(&self) -> bool {
        self.going.is_some()
    }

    /// Reads the runs kept again: the folder is another project, or it was
    /// joined to another one.
    pub fn read_again(&mut self) {
        self.read = false;
        self.measured.read_again();
    }

    /// The lines that the tests of the project of the window run, when they
    /// were measured.
    pub fn covered(&self) -> Option<&Arc<Covered>> {
        self.measured.covered.as_ref()
    }

    fn set_runs(&mut self, runs: Vec<Run>) {
        self.stats = radar::analyse(&runs);
        self.now = radar::now(&runs);
        self.runs = runs;
        let now = self.now.as_ref();
        let failed = now.into_iter().flat_map(|now| &now.results);
        let failed: Vec<radar::Named> = failed
            .filter(|r| r.outcome == Outcome::Failed)
            .map(|r| (&*r.suite, &*r.name))
            .collect();
        self.failed = self.part(&failed).map(|part| (part, failed.len()));
        self.choose_test(self.selected.clone());
    }

    /// What runs these tests alone, from the last command that ran the first
    /// one with all the others.
    fn part(&self, tests: &[radar::Named]) -> Option<Part> {
        let (suite, name) = tests.first()?;
        let ran = self.runs.iter().rev().find(|run| {
            let mut results = run.results.iter();
            results.any(|r| r.suite == *suite && r.name == *name)
        })?;
        // One kept with a secret hidden is not one to run.
        let of = ran
            .command_again()
            .unwrap_or(self.command.trim())
            .to_owned();
        let root = self.root.as_deref()?;
        let again = || radar::again(&of, root, tests);
        let command = written_for(self.place.clone(), again)?;
        Some(Part { command, of })
    }

    fn choose_test(&mut self, key: Option<String>) {
        self.selected = key;
        let chosen = self.selected.as_ref();
        let chosen = chosen.and_then(|key| self.stats.iter().find(|s| s.key() == **key));
        self.alone = chosen.and_then(|s| self.part(&[(&s.suite, &s.name)]));
    }

    /// The tests the list shows.
    fn shown(&self) -> Vec<&Stats> {
        let find = self.find.to_lowercase();
        let mut out: Vec<&Stats> = self
            .stats
            .iter()
            .filter(|s| find.is_empty() || s.name.to_lowercase().contains(&find))
            .filter(|s| match self.filter {
                Filter::All | Filter::Slow | Filter::Never => true,
                Filter::Failed => s.last == Outcome::Failed,
                Filter::Flaky => s.flaky,
            })
            .collect();
        match self.filter {
            Filter::Slow => {
                out.retain(|s| s.median_ms.is_some());
                out.sort_by_key(|s| std::cmp::Reverse(s.median_ms));
            }
            // What needs care first.
            _ => out.sort_by_key(|s| (!(s.last == Outcome::Failed), !s.broke, !s.flaky)),
        }
        out
    }
}

/// What the window asks the workbench to do.
#[derive(Default)]
struct Asked {
    run: bool,
    /// Some of them alone.
    part: Option<Part>,
    /// All of them, and the lines they run.
    lines: bool,
    /// What installs a tool, in the terminal.
    get: Option<String>,
    /// A picture to look at.
    picture: Option<PathBuf>,
    stop: bool,
    clear: bool,
    goto: Option<(PathBuf, usize)>,
}

/// Where the tests of a project run, when it is not on this computer.
pub(crate) fn name_of(room: &Option<Arc<dyn Room>>) -> Option<String> {
    room.as_ref().map(|room| room.name())
}

/// The commands that run the tests of the project, and where they run.
fn ways_in(host: &dyn Host, root: Option<&Path>) -> (Vec<String>, Option<Arc<dyn Room>>) {
    let room = room_of(host, root);
    let found = written_for(room.clone(), || {
        // A project inside may not be trusted with this one.
        root.map(|root| radar::suggest_all(root, &|inside| !host.is_held(inside)))
    });
    let commands = found.into_iter().flatten().map(|s| s.command);
    (commands.collect(), room)
}

/// The runs kept for a project: none in it when VYRON keeps nothing of it,
/// none at all while it is not known yet.
fn history_of(host: &dyn Host, project: &Known) -> Option<Option<History>> {
    let Some(dir) = host.kept_file("test-radar") else {
        return Some(None);
    };
    let project = project.now()?;
    Some(project.map(|project| History::of_project(&dir, &project)))
}

/// The tests of the project in `root` across the runs kept: none when the
/// project is not known yet, or when nothing is kept of it.
pub(crate) fn known_tests(host: &mut dyn Host, root: &Path) -> Vec<Stats> {
    host.project_now(root);
    let history = history_of(host, &host.project(root)).flatten();
    let runs = history.and_then(|history| history.read().ok());
    radar::analyse(&runs.unwrap_or_default())
}

impl TestRadarState {
    /// Keeps the runs that waited, and reads those kept, once the project is
    /// known.
    fn read_runs(&mut self, host: &mut dyn Host) {
        for (project, run) in std::mem::take(&mut self.waiting) {
            self.keep_run(host, project, run);
        }
        self.forget_runs(host);
        if self.read {
            return;
        }
        let Some(root) = &self.root else {
            return;
        };
        let Some(history) = history_of(host, &host.project(root)) else {
            return;
        };
        self.read = true;
        let Some(history) = history else {
            return;
        };
        let runs = history.read().unwrap_or_default();
        // The command the person wrote meanwhile is theirs.
        let untouched = self.command == self.found.first().cloned().unwrap_or_default();
        if untouched && let Some(command) = runs.last().and_then(Run::command_again) {
            self.command = command.to_owned();
        }
        self.set_runs(runs);
    }

    fn forget_runs(&mut self, host: &mut dyn Host) {
        let project = self.forgetting.as_ref();
        let Some(history) = project.and_then(|project| history_of(host, project)) else {
            return;
        };
        let project = history.is_some().then(|| project?.now()?).flatten();
        self.forgetting = None;
        if let Some(history) = history {
            let gone = history.clear();
            let shots = project.map(|project| pictures::forget(host, &project));
            if let Err(e) = gone.and(shots.unwrap_or(Ok(()))) {
                host.say(Level::Error, e.to_string());
            }
        }
    }

    fn keep_run(&mut self, host: &mut dyn Host, project: Known, run: Run) {
        match history_of(host, &project) {
            None => self.waiting.push((project, run)),
            Some(None) => {}
            Some(Some(history)) => {
                if let Err(e) = history.add(&run) {
                    host.say(Level::Error, e.to_string());
                }
            }
        }
    }

    /// Opens Test Radar on the project.
    fn show_test_radar(&mut self, host: &mut dyn Host) {
        let root = host.root();
        if root != self.root {
            self.forget();
            let state = &mut *self;
            state.root = root.clone();
            state.unread = host.unread();
            (state.found, state.place) = ways_in(host, root.as_deref());
            let written = root.as_ref().and_then(|root| state.commands.remove(root));
            let command = written.or_else(|| state.found.first().cloned());
            state.command = command.unwrap_or_default();
        } else if name_of(&self.place) != name_of(&room_of(host, root.as_deref())) {
            // Its container was joined or left since: it has other programs.
            // What the person wrote stays.
            let (found, place) = ways_in(host, root.as_deref());
            let at = self.found.iter().position(|one| *one == self.command);
            if let Some(command) = at.and_then(|at| found.get(at)) {
                self.command.clone_from(command);
            }
            (self.found, self.place) = (found, place);
        }
        if let Some(root) = &self.root {
            host.project_now(root);
        }
        self.read_runs(host);
        self.open = true;
    }

    /// Opens Test Radar on a test of a file of the project, and runs it alone.
    pub fn run_one(&mut self, host: &mut dyn Host, file: &Path, suite: &str, name: &str) {
        self.show_test_radar(host);
        let Some(root) = self.root.clone() else {
            return;
        };
        let part = written_for(room_of(host, Some(&root)), || {
            let tool = radar::for_file(&root, file, &|inside| !host.is_held(inside))?;
            let command = radar::again(&tool.command, &root, &[(suite, name)])?;
            Some(Part {
                command,
                of: tool.command,
            })
        });
        match part {
            Some(part) => {
                self.choose = true;
                self.run_tests(host, Some(part), false);
            }
            None => host.say(Level::Warn, host.strings().tr_not_alone.to_owned()),
        }
    }

    /// Opens Test Radar and measures the lines that all the tests run.
    pub fn measure(&mut self, host: &mut dyn Host) {
        self.show_test_radar(host);
        self.measured.follow(host);
        let root = self.root.clone().unwrap_or_default();
        // Without a command, the window says so.
        if self.measured.can(self.command.trim(), &root) {
            self.run_tests(host, None, true);
        } else if !self.command.trim().is_empty() {
            host.say(Level::Warn, host.strings().tl_cannot.to_owned());
        }
    }

    /// Runs the tests with the command chosen, or these ones alone, if the
    /// project may run; and measures the `lines` they run.
    fn run_tests(&mut self, host: &mut dyn Host, part: Option<Part>, lines: bool) {
        let Some(root) = self.root.clone() else {
            return;
        };
        if !host.may_run(&root) {
            return;
        }
        if let Some(why) = host.strings().no_shell_in(&root) {
            host.say(Level::Warn, why);
            return;
        }
        let command = match &part {
            Some(part) => part.command.clone(),
            None => self.command.trim().to_owned(),
        };
        if command.is_empty() {
            self.stop_tests();
            return;
        }
        self.held = None;
        match host.versions(&root, &[(PathBuf::new(), command.clone())]) {
            Versions::Good => {}
            Versions::Wait => {
                self.held = Some((part, lines));
                return;
            }
            Versions::No => {
                self.choose = false;
                return;
            }
        }
        self.stop_tests();
        let part_of = part.map(|part| part.of);
        // The tests are those of the folder there now.
        let project = host.project_now(&root);
        let folder = root.clone();
        let (known, dir) = (project.clone(), host.kept_file("tried-lines"));
        let shots = pictures::folder(host);
        let room = room_of(host, Some(&root));
        let place = host.runs().enter(Who::TestRadar, &root);
        let task = Task::spawn("vyron-tests", &host.repaint(), move |w| {
            // Kept until they are over, even when they are stopped.
            let _place = place;
            let mut said = |progress| w.send(progress);
            // Started by the person, for them alone to read: nothing is kept
            // from their tests. They were asked just above, and leaving the
            // folder stops this.
            let (may, stop) = (|| true, w.stop_flag());
            // What is kept of it is made here, off the window.
            let both = |run: Run| {
                let kept = run.masked();
                (run, kept)
            };
            if !lines {
                let mut run = radar::run(&folder, &command, room, &may, stop, &mut said);
                run.part_of = part_of;
                return Over {
                    unkept: pictures::keep(shots, &known, &mut run),
                    run: Some(both(run)),
                    lines: None,
                };
            }
            let found = radar::run_measured(&folder, &command, room, &may, stop, &mut said);
            let (run, lines) = found;
            let stopped = run.as_ref().is_some_and(|run| run.stopped);
            let covered = lines.as_ref().ok();
            Over {
                unkept: covered.and_then(|covered| lines::keep(dir, &known, covered)),
                // One stopped was never to say all of them.
                lines: (!stopped).then_some(lines),
                run: run.map(both),
            }
        });
        self.going = Some(Going {
            root,
            project,
            task,
            progress: Progress::default(),
        });
    }

    fn stop_tests(&mut self) {
        if let Some(g) = &self.going {
            g.task.stop();
        }
    }

    /// Takes what the run read.
    fn test_radar_poll(&mut self, host: &mut dyn Host) {
        self.read_runs(host);
        if let Some((part, lines)) = self.held.take() {
            self.run_tests(host, part, lines);
        }
        let Some(going) = &mut self.going else {
            return;
        };
        let ended = going.task.poll();
        if let Some(progress) = going.task.items().pop() {
            going.progress = progress;
        }
        if let Some(ctx) = host.repaint().get() {
            ctx.request_repaint_after(Duration::from_millis(150));
        }
        let Some(ended) = ended else {
            return;
        };
        let root = std::mem::take(&mut going.root);
        let project = going.project.clone();
        self.going = None;
        let t = host.strings();
        let over = match ended {
            Ended::Done(over) => over,
            Ended::Lost => {
                let lost = fill(t.task_lost, &[&t.tr_title]);
                host.run_over(&root, Some((Level::Error, lost)));
                return;
            }
        };
        if let Some(why) = over.unkept {
            host.say(Level::Error, why);
        }
        if let Some(lines) = over.lines {
            self.measured.take(&root, lines);
        }
        let Some((run, kept)) = over.run else {
            // Why, the window says.
            host.run_over(&root, Some((Level::Warn, t.tl_not_run.to_owned())));
            return;
        };
        host.run_over(&root, said(&run, t));
        // Some tests alone, stopped before one ended, say nothing.
        if run.part_of.is_some() && run.stopped && run.results.is_empty() {
            return;
        }
        self.keep_run(host, project, kept);
        // They were over before they could be stopped with it.
        if self.root.as_ref() != Some(&root) {
            // Kept for its project; the one shown has its own runs.
            return;
        }
        let mut runs = std::mem::take(&mut self.runs);
        let asked = std::mem::take(&mut self.choose);
        if let Some(one) = run.results.first().filter(|_| asked) {
            self.selected = Some(one.key());
        }
        radar::push(&mut runs, run);
        self.set_runs(runs);
    }

    fn act_on_tests(&mut self, host: &mut dyn Host, asked: Asked) {
        if asked.stop {
            self.stop_tests();
        }
        if asked.run || asked.lines || asked.part.is_some() {
            self.run_tests(host, asked.part, asked.lines);
        }
        if let Some(command) = asked.get {
            self.open = false;
            host.run_in_terminal(host.strings().tr_title.to_owned(), command);
        }
        if asked.clear {
            self.forgetting = self.root.as_deref().map(|root| host.project_now(root));
            self.forget_runs(host);
            self.selected = None;
            self.set_runs(Vec::new());
            self.measured.forget(host);
        }
        if let Some(picture) = asked.picture {
            self.open = false;
            host.open_path(picture);
        }
        if let Some((rel, line)) = asked.goto
            && let Some(root) = self.root.clone()
        {
            self.open = false;
            host.open_file(root.join(rel), line.saturating_sub(1), 0);
        }
    }
}

impl TestRadarState {
    /// Lets go of the project: its tests are stopped; what they gave until
    /// then is kept for it.
    fn forget(&mut self) {
        self.stop_tests();
        self.held = None;
        let command = std::mem::take(&mut self.command);
        // One the tool proposed is proposed again.
        if let Some(root) = self.root.take()
            && !command.trim().is_empty()
            && self.found.first() != Some(&command)
        {
            self.commands.insert(root, command);
        }
        self.unread = Unread::default();
        self.selected = None;
        self.clearing = false;
        self.choose = false;
        self.found.clear();
        self.set_runs(Vec::new());
        self.read = false;
    }
}

impl Tool for TestRadarState {
    fn is_open(&self) -> bool {
        self.open
    }

    fn unread(&self) -> Option<&Unread> {
        Some(&self.unread)
    }

    fn show(&mut self, host: &mut dyn Host) {
        self.show_test_radar(host);
    }

    fn at_work(&self, t: &'static Strings) -> Option<String> {
        // One already asked to stop was not stopped by this.
        let going = self.going.as_ref()?;
        (!going.task.stopping()).then(|| t.tr_title.to_owned())
    }

    fn leave(&mut self, _host: &mut dyn Host, _left: &std::path::Path) {
        self.forget();
    }

    fn poll(&mut self, host: &mut dyn Host) {
        self.measured.follow(host);
        self.test_radar_poll(host);
        if self.open
            && let Some(root) = &self.root
        {
            let chosen = self.selected.as_ref();
            let chosen = chosen.and_then(|key| self.stats.iter().find(|s| s.key() == *key));
            let project = host.project(root);
            self.pictures.follow(host, chosen, &project);
        }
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

/// How the tests ended, for the status bar. None when the person stopped them:
/// they know.
fn said(run: &Run, t: &Strings) -> Option<(Level, String)> {
    let counts = [run.count(Outcome::Passed), run.count(Outcome::Failed)];
    let [passed, failed] = &counts;
    if run.stopped {
        return None;
    }
    // They did not build, or something else than a test went wrong.
    if *failed == 0 && run.exit != Some(0) {
        let code = run.exit.map_or_else(|| "?".to_owned(), |c| c.to_string());
        let badly = fill(t.tr_ended_badly, &[&code, passed, failed]);
        return Some((Level::Warn, badly));
    }
    Some((Level::Info, fill(t.tr_done, &[passed, failed])))
}

/// The colour of an outcome.
fn colour(outcome: Option<Outcome>, colors: &Palette) -> Color32 {
    match outcome {
        Some(Outcome::Passed) => colors.success,
        Some(Outcome::Failed) => colors.error,
        Some(Outcome::Skipped) => colors.text_muted,
        None => colors.border,
    }
}

/// When a run was, as `2026-12-06 14:03`.
pub(crate) fn when(at: i64) -> String {
    let z = jiff::Timestamp::from_second(at)
        .unwrap_or(jiff::Timestamp::UNIX_EPOCH)
        .to_zoned_datetime(jiff::tz::TimeZone::system());
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}",
        z.year(),
        z.month(),
        z.day(),
        z.hour(),
        z.minute()
    )
}

/// The window of Test Radar.
fn window(
    me: &mut TestRadarState,
    host: &mut dyn Host,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) -> bool {
    if !me.open {
        return false;
    }
    let mut closed = false;
    let mut asked = Asked::default();
    let subtitle = if me.runs.is_empty() {
        String::new()
    } else {
        fill(t.tr_summary, &[&me.stats.len(), &me.runs.len()])
    };
    let state = &mut *me;
    let header = modal::show(
        ctx,
        "vyron-test-radar",
        t,
        colors,
        (vyron_panel::icons::PASS, t.tr_title, &subtitle),
        (1200.0, 760.0),
        None,
        |ui| {
            if state.root.is_none() {
                ui.label(RichText::new(t.tm_no_folder).color(colors.text_muted));
                return;
            }
            ui.label(
                RichText::new(t.tr_intro)
                    .size(12.0)
                    .color(colors.text_muted),
            );
            ui.add_space(6.0);
            command_row(ui, state, t, colors, &mut asked);
            if state.command.trim().is_empty() && state.found.is_empty() {
                ui.label(
                    RichText::new(t.tr_no_command)
                        .size(12.0)
                        .color(colors.warning),
                );
            }
            ui.add_space(6.0);
            lines::row(ui, state, t, colors, &mut asked);
            ui.add_space(6.0);
            if let Some(g) = &state.going {
                ui.horizontal(|ui| {
                    vyron_panel::spinner::spinner(ui);
                    let p = &g.progress;
                    let running = fill(t.tr_running, &[&p.passed, &p.failed, &p.skipped]);
                    ui.label(RichText::new(running).color(if p.failed > 0 {
                        colors.error
                    } else {
                        colors.text
                    }));
                });
                ui.add(
                    egui::Label::new(
                        RichText::new(&g.progress.line)
                            .monospace()
                            .size(11.5)
                            .color(colors.text_muted),
                    )
                    .truncate(),
                );
                ui.add_space(4.0);
            }
            let Some(last) = state.runs.last() else {
                if state.going.is_none() {
                    ui.add_space(12.0);
                    ui.label(RichText::new(t.tr_never).color(colors.text_muted));
                }
                return;
            };
            tiles(
                ui,
                state.now.as_ref().unwrap_or(last),
                state.stats.iter().filter(|s| s.flaky).count(),
                t,
                colors,
            );
            ui.add_space(6.0);
            strip(ui, &state.runs, t, colors);
            ui.add_space(6.0);
            if last.results.is_empty() {
                ui.label(RichText::new(t.tr_no_tests).color(colors.warning));
                Frame::new()
                    .fill(colors.background)
                    .corner_radius(8)
                    .inner_margin(Margin::same(8))
                    .show(ui, |ui| {
                        ScrollArea::vertical()
                            .id_salt("vyron-tests-tail")
                            .auto_shrink([false, true])
                            .stick_to_bottom(true)
                            .show(ui, |ui| {
                                ui.label(RichText::new(&last.tail).monospace().size(11.5));
                            });
                    });
                return;
            }
            // The tests read passed: something else did not.
            if last.count(Outcome::Failed) == 0 && !last.tail.is_empty() && !last.stopped {
                let code = last.exit.map_or_else(|| "?".to_owned(), |c| c.to_string());
                let badly = fill(t.tr_rest_badly, &[&code]);
                ui.label(RichText::new(badly).color(colors.warning));
                Frame::new()
                    .fill(colors.background)
                    .corner_radius(8)
                    .inner_margin(Margin::same(8))
                    .show(ui, |ui| {
                        ScrollArea::vertical()
                            .id_salt("vyron-tests-rest")
                            .max_height(110.0)
                            .auto_shrink([false, true])
                            .stick_to_bottom(true)
                            .show(ui, |ui| {
                                ui.label(RichText::new(&last.tail).monospace().size(11.5));
                            });
                    });
                ui.add_space(6.0);
            }
            filters(ui, state, t, colors, &mut asked);
            ui.add_space(4.0);
            if state.filter == Filter::Never {
                lines::list(ui, state, t, colors, &mut asked);
                return;
            }
            let avail = ui.available_size();
            let side = 420.0_f32.min(avail.x * 0.42);
            let mut pick = None;
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(avail.x - side - 12.0);
                    ui.set_max_height(avail.y);
                    list(ui, state, t, colors, &mut pick);
                });
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    ui.set_width(side);
                    let chosen = state
                        .selected
                        .as_ref()
                        .and_then(|k| state.stats.iter().find(|s| &s.key() == k));
                    let alone = state.alone.as_ref().filter(|_| !state.running());
                    detail(
                        ui,
                        chosen,
                        alone,
                        state.root.as_deref(),
                        &mut state.pictures,
                        t,
                        colors,
                        &mut asked,
                    );
                });
            });
            if let Some(k) = pick {
                state.choose_test(Some(k));
            }
        },
    );
    if header.close && asked.goto.is_none() && asked.picture.is_none() {
        me.open = false;
        closed = true;
    }
    me.act_on_tests(host, asked);
    closed
}

/// The command, the commands found, and the button that runs them.
fn command_row(
    ui: &mut Ui,
    state: &mut TestRadarState,
    t: &Strings,
    colors: &Palette,
    asked: &mut Asked,
) {
    ui.horizontal(|ui| {
        let name = ui.label(RichText::new(t.tr_command).color(colors.text_muted));
        let running = state.running();
        let width = ui.available_width() - 200.0 - if state.found.len() > 1 { 40.0 } else { 0.0 };
        let edit = ui.add_enabled(
            !running,
            egui::TextEdit::singleline(&mut state.command)
                .font(egui::TextStyle::Monospace)
                .desired_width(width.max(200.0)),
        );
        let edit = edit.labelled_by(name.id);
        if edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !running {
            asked.run = true;
        }
        if state.found.len() > 1 {
            egui::ComboBox::from_id_salt("vyron-tests-found")
                .selected_text("")
                .width(24.0)
                .show_ui(ui, |ui| {
                    for c in &state.found {
                        if ui.selectable_label(state.command == *c, c).clicked() {
                            state.command = c.clone();
                        }
                    }
                });
        }
        if running {
            if ui
                .button(format!("{}  {}", vyron_panel::icons::STOP, t.tr_stop))
                .clicked()
            {
                asked.stop = true;
            }
        } else if ui
            .add_enabled(
                !state.command.trim().is_empty(),
                egui::Button::new(format!("{}  {}", vyron_panel::icons::PLAY, t.tr_run)),
            )
            .clicked()
        {
            asked.run = true;
        }
    });
}

/// A figure and what it is.
fn tile(ui: &mut Ui, width: f32, label: &str, value: String, colour: Color32, colors: &Palette) {
    Frame::new()
        .fill(colors.background)
        .corner_radius(10)
        .inner_margin(Margin::symmetric(10, 7))
        .show(ui, |ui| {
            ui.set_width(width - 20.0);
            ui.vertical(|ui| {
                ui.add(
                    egui::Label::new(RichText::new(label).size(11.0).color(colors.text_muted))
                        .truncate(),
                );
                ui.label(RichText::new(value).size(18.0).strong().color(colour));
            });
        });
}

/// The figures of the last run.
fn tiles(ui: &mut Ui, last: &Run, flaky: usize, t: &Strings, colors: &Palette) {
    let width = ((ui.available_width() - 5.0 * 8.0) / 6.0).max(110.0);
    let failed = last.count(Outcome::Failed);
    let mut duration = took(t, Duration::from_millis(last.took_ms));
    if last.stopped {
        duration = format!("{duration} ({})", t.tr_stopped);
    }
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        tile(
            ui,
            width,
            t.tr_tests,
            last.results.len().to_string(),
            colors.text,
            colors,
        );
        tile(
            ui,
            width,
            t.tr_passed,
            last.count(Outcome::Passed).to_string(),
            colors.success,
            colors,
        );
        tile(
            ui,
            width,
            t.tr_failed,
            failed.to_string(),
            if failed > 0 {
                colors.error
            } else {
                colors.text_muted
            },
            colors,
        );
        tile(
            ui,
            width,
            t.tr_skipped,
            last.count(Outcome::Skipped).to_string(),
            colors.text_muted,
            colors,
        );
        tile(
            ui,
            width,
            t.tr_flaky,
            flaky.to_string(),
            if flaky > 0 {
                colors.warning
            } else {
                colors.text_muted
            },
            colors,
        );
        tile(ui, width, t.tr_took, duration, colors.text, colors);
    });
}

/// The runs, one bar each: green for what passed, red for what failed.
fn strip(ui: &mut Ui, runs: &[Run], t: &Strings, colors: &Palette) {
    let height = 30.0;
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), height), Sense::hover());
    let n = radar::MOST_RUNS as f32;
    let step = rect.width() / n;
    let painter = ui.painter_at(rect);
    let start = runs.len().saturating_sub(radar::MOST_RUNS);
    for (i, run) in runs[start..].iter().enumerate() {
        let x = rect.left() + i as f32 * step;
        let bar = egui::Rect::from_min_size(
            egui::pos2(x + 1.0, rect.top()),
            egui::vec2((step - 2.0).max(2.0), height),
        );
        let (p, f) = (run.count(Outcome::Passed), run.count(Outcome::Failed));
        let total = (p + f).max(1) as f32;
        painter.rect_filled(bar, 3.0, colors.background);
        if p + f == 0 {
            painter.rect_filled(bar.shrink(1.0), 3.0, colors.warning.gamma_multiply(0.5));
        } else {
            let red = bar.height() * f as f32 / total;
            let red = if f > 0 { red.max(3.0) } else { 0.0 };
            let top = egui::Rect::from_min_max(bar.min, egui::pos2(bar.max.x, bar.min.y + red));
            let bottom = egui::Rect::from_min_max(egui::pos2(bar.min.x, bar.min.y + red), bar.max);
            painter.rect_filled(bottom, 3.0, colors.success.gamma_multiply(0.8));
            if f > 0 {
                painter.rect_filled(top, 3.0, colors.error);
            }
        }
        let id = ui.scope_id().with(("vyron-tests-run", i));
        let r = ui.interact(bar, id, Sense::hover());
        r.on_hover_text(fill(
            t.tr_run_at,
            &[
                &when(run.at),
                &p,
                &f,
                &took(t, Duration::from_millis(run.took_ms)),
            ],
        ));
    }
}

/// The filters, the search, and forgetting the history.
fn filters(
    ui: &mut Ui,
    state: &mut TestRadarState,
    t: &Strings,
    colors: &Palette,
    asked: &mut Asked,
) {
    ui.horizontal(|ui| {
        for (value, label) in [
            (Filter::All, t.tr_all),
            (Filter::Failed, t.tr_failed),
            (Filter::Flaky, t.tr_flaky),
            (Filter::Slow, t.tr_slow),
            (Filter::Never, t.tl_filter),
        ] {
            if ui.selectable_label(state.filter == value, label).clicked() {
                state.filter = value;
            }
        }
        ui.add_space(8.0);
        ui.add(
            egui::TextEdit::singleline(&mut state.find)
                .hint_text(t.tr_find)
                .desired_width(220.0),
        );
        if let Some((part, count)) = &state.failed {
            let label = fill(t.tr_run_failed, &[count]);
            let label = format!("{}  {label}", vyron_panel::icons::REFRESH);
            let free = !state.running();
            if ui.add_enabled(free, egui::Button::new(label)).clicked() {
                asked.part = Some(part.clone());
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let text = if state.clearing {
                RichText::new(t.tr_clear_sure).color(colors.error)
            } else {
                RichText::new(t.tr_clear).color(colors.text_muted)
            };
            if ui.small_button(text).clicked() {
                if state.clearing {
                    asked.clear = true;
                }
                state.clearing = !state.clearing;
            }
        });
    });
}

/// Dots, one per run, oldest first.
fn dots(ui: &mut Ui, outcomes: &[Option<Outcome>], most: usize, size: f32, colors: &Palette) {
    let shown = &outcomes[outcomes.len().saturating_sub(most)..];
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(most as f32 * (size + 2.0), size), Sense::hover());
    let right = rect.right();
    for (i, o) in shown.iter().rev().enumerate() {
        let x = right - (i as f32 + 0.5) * (size + 2.0);
        ui.painter().circle_filled(
            egui::pos2(x, rect.center().y),
            size / 2.0,
            colour(*o, colors),
        );
    }
}

/// The tests, those that need care first.
fn list(
    ui: &mut Ui,
    state: &TestRadarState,
    t: &Strings,
    colors: &Palette,
    pick: &mut Option<String>,
) {
    let shown = state.shown();
    ScrollArea::vertical()
        .id_salt("vyron-tests-list")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for s in shown {
                let key = s.key();
                let on = state.selected.as_deref() == Some(key.as_str());
                let row = Frame::new()
                    .fill(if on {
                        colors.selection
                    } else {
                        colors.background
                    })
                    .corner_radius(6)
                    .inner_margin(Margin::symmetric(8, 4))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            let (r, _) =
                                ui.allocate_exact_size(egui::vec2(8.0, 8.0), Sense::hover());
                            ui.painter().circle_filled(
                                r.center(),
                                4.0,
                                colour(Some(s.last), colors),
                            );
                            ui.vertical(|ui| {
                                ui.horizontal(|ui| {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&s.name).monospace().size(12.5),
                                        )
                                        .truncate()
                                        .sense(Sense::click()),
                                    );
                                    if s.broke {
                                        chip(ui, t.tr_broke_chip, colors.error, colors);
                                    }
                                    if s.flaky {
                                        chip(ui, t.tr_flaky_chip, colors.warning, colors);
                                    }
                                });
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(&s.suite).size(11.0).color(colors.text_muted),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if let Some(ms) = s.median_ms {
                                                ui.label(
                                                    RichText::new(took(
                                                        t,
                                                        Duration::from_millis(ms),
                                                    ))
                                                    .size(11.0)
                                                    .color(colors.text_muted),
                                                );
                                            }
                                            dots(ui, &s.outcomes, 20, 7.0, colors);
                                        },
                                    );
                                });
                            });
                        });
                    });
                let r = ui.interact(
                    row.response.rect,
                    ui.scope_id().with(("vyron-test", &key)),
                    Sense::click(),
                );
                if r.clicked() {
                    *pick = Some(key);
                }
                ui.add_space(3.0);
            }
        });
}

/// The test chosen: its history, how long it takes, its last failure.
#[allow(clippy::too_many_arguments)]
fn detail(
    ui: &mut Ui,
    chosen: Option<&Stats>,
    alone: Option<&Part>,
    root: Option<&std::path::Path>,
    pictures: &mut pictures::Pictures,
    t: &Strings,
    colors: &Palette,
    asked: &mut Asked,
) {
    let Some(s) = chosen else {
        ui.add_space(8.0);
        ui.label(RichText::new(t.tr_pick).size(12.0).color(colors.text_muted));
        return;
    };
    Frame::new()
        .fill(colors.background)
        .corner_radius(8)
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(egui::Label::new(RichText::new(&s.name).monospace().strong().size(14.0)).wrap());
            ui.label(RichText::new(&s.suite).size(11.5).color(colors.text_muted));
            if let Some(part) = alone {
                ui.add_space(6.0);
                let label = format!("{}  {}", vyron_panel::icons::PLAY, t.tr_run_one);
                let shown = radar::to_read(&part.command);
                if ui.button(label).on_hover_text(shown).clicked() {
                    asked.part = Some(part.clone());
                }
            }
            ui.add_space(6.0);
            dots(ui, &s.outcomes, 30, 10.0, colors);
            ui.add_space(4.0);
            ui.label(
                RichText::new(fill(t.tr_failed_of, &[&s.failures, &s.runs]))
                    .size(12.0)
                    .color(colors.text),
            );
            if let Some(ms) = s.median_ms {
                ui.label(
                    RichText::new(fill(t.tr_median, &[&took(t, Duration::from_millis(ms))]))
                        .size(12.0)
                        .color(colors.text),
                );
            }
            if s.flaky {
                ui.add_space(4.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(t.tr_flaky_why)
                            .size(12.0)
                            .color(colors.warning),
                    )
                    .wrap(),
                );
            }
            ui.add_space(8.0);
            pictures.show(ui, t, colors, asked);
            if s.message.is_empty() {
                // Some tools do not say why one failed.
                if s.failures == 0 {
                    ui.label(
                        RichText::new(t.tr_never_failed)
                            .size(12.0)
                            .color(colors.text_muted),
                    );
                }
                return;
            }
            ui.label(
                RichText::new(t.tr_last_failure)
                    .size(11.5)
                    .color(colors.text_muted),
            );
            if let Some(root) = root {
                for (rel, line) in radar::places(&s.message, root).into_iter().take(6) {
                    let link = ui
                        .add(
                            egui::Label::new(
                                RichText::new(format!("{}:{line}", rel.display()))
                                    .monospace()
                                    .size(12.0)
                                    .color(colors.accent),
                            )
                            .sense(Sense::click()),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    if link.clicked() {
                        asked.goto = Some((rel, line));
                    }
                }
            }
            ScrollArea::both()
                .id_salt("vyron-tests-failure")
                .max_height(ui.available_height())
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(&s.message)
                            .monospace()
                            .size(11.5)
                            .color(colors.error),
                    );
                });
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::{self, Folder, Stage};
    use vyron_panel::fake::{Fake, project_in};
    use vyron_understand::test_radar::TestResult;

    /// A run kept: how each test ended, and how long it took.
    fn kept(command: &str, results: &[(&str, Outcome, u64)]) -> Run {
        Run {
            at: 1_790_000_000,
            command: command.to_owned(),
            took_ms: 900,
            results: results
                .iter()
                .map(|(name, outcome, ms)| TestResult {
                    suite: "tests/test_cart.py".into(),
                    name: (*name).into(),
                    outcome: *outcome,
                    ms: Some(*ms),
                    message: String::new(),
                    shots: Vec::new(),
                })
                .collect(),
            ..Run::default()
        }
    }

    #[test]
    fn the_tests_of_a_project_not_trusted_do_not_run() {
        let folder = Folder::with(&[("tests/test_cart.py", "def test_total(): pass\n")]);
        let mut host = Fake::on(&folder.0);
        host.held = vec![folder.0.clone()];
        let mut stage = Stage::<TestRadarState>::open(host);
        stage.view().command = "echo ran> it-ran".to_owned();
        stage.click("Run the tests");
        assert!(!stage.view().running());
        let t = stage.host().strings();
        assert_eq!(stage.host().said, [(Level::Warn, t.trust_first.to_owned())]);
        assert!(!folder.0.join("it-ran").exists());
    }

    /// The versions the project asks for are looked at first: the tests wait
    /// for the answer, and start by themselves, or not.
    #[test]
    fn the_tests_wait_for_the_versions_of_the_project() {
        let folder = Folder::with(&[]);
        let mut stage = Stage::<TestRadarState>::open(Fake::on(&folder.0));
        stage.view().command = "echo ran> it-ran".to_owned();
        for (answer, ran) in [(Versions::No, false), (Versions::Good, true)] {
            stage.host().versions = Versions::Wait;
            stage.click("Run the tests");
            stage.draw();
            assert!(stage.view().held.is_some() && !stage.view().running());
            stage.host().versions = answer;
            stage.draw();
            assert!(stage.view().held.is_none());
            stage.wait(|p| !p.view.running());
            assert_eq!(folder.0.join("it-ran").exists(), ran);
        }
        let asked = stage.host().versions_of.pop();
        assert_eq!(
            asked,
            Some(vec![(PathBuf::new(), "echo ran> it-ran".into())])
        );
    }

    #[test]
    fn a_run_says_what_broke_what_is_flaky_and_where_it_failed() {
        use Outcome::{Failed, Passed};
        let folder = Folder::with(&[(
            "tests/test_cart.py",
            "def test_total():\n    assert total([1, 2]) == 4\n",
        )]);
        let private = Folder::with(&[]);
        // What pytest writes, by the only command every shell has.
        let command = [
            "tests/test_cart.py::test_adds PASSED",
            "tests/test_cart.py::test_total FAILED",
            "tests/test_cart.py::test_stock FAILED",
            "tests/test_cart.py::test_later SKIPPED",
            "_____ test_total _____",
            "E assert 3 == 4",
            "tests/test_cart.py:2: AssertionError",
            "===== slowest durations =====",
            "0.25s call tests/test_cart.py::test_total",
            "0.01s call tests/test_cart.py::test_adds",
        ]
        .map(|line| format!("echo {line}"))
        .join("&&");
        // An older VYRON named them after the folder.
        let before = History::of(&private.0.join("test-radar"), &folder.0);
        for (stock, total_ms) in [(Passed, 300), (Failed, 200), (Passed, 900)] {
            let run = kept(
                &command,
                &[
                    ("test_adds", Passed, 10),
                    ("test_total", Passed, total_ms),
                    ("test_stock", stock, 40),
                ],
            );
            before.add(&run).unwrap();
        }
        let mut host = Fake::on(&folder.0);
        host.kept = Some(private.0.clone());
        let mut stage = Stage::<TestRadarState>::open(host);
        stage.assert_shows(&["Tests: 3 · runs kept: 3"]);

        stage.click("Run the tests");
        stage.wait(|p| !p.view.running());
        let shop = project_in(&private.0, &folder.0);
        let history = History::of_project(&private.0.join("test-radar"), &shop);
        assert_eq!(history.read().unwrap().len(), 4, "the run is kept");
        stage.assert_shows(&["Tests: 4 · runs kept: 4", "just broke", "flaky"]);
        let texts = stage.texts().join("\n");
        assert!(
            texts.contains("Tests\n4\nPassed\n1\nFailed\n2\nSkipped\n1\nFlaky\n1\nTook\n"),
            "{texts}"
        );
        assert_eq!(
            stage.host().said,
            [(Level::Info, "Tests done: 1 passed, 2 failed.".to_owned())]
        );

        let listed = |stage: &Stage<TestRadarState>| {
            let texts = stage.texts().into_iter();
            texts
                .filter(|text| text.starts_with("test_"))
                .collect::<Vec<_>>()
        };
        // What just broke comes first, and of these what is flaky.
        assert_eq!(
            listed(&stage),
            ["test_stock", "test_total", "test_adds", "test_later"]
        );
        // The first "Flaky" is a figure, the last one the filter.
        let placed = stage.placed();
        let filter = |name: &str| {
            let found = placed.iter().rfind(|(text, _)| text == name);
            found.unwrap().1.center()
        };
        stage.click_at(filter("Flaky"));
        assert_eq!(listed(&stage), ["test_stock"]);
        stage.click_at(filter("Failed"));
        assert_eq!(listed(&stage), ["test_stock", "test_total"]);
        stage.click("Slowest");
        assert_eq!(listed(&stage), ["test_total", "test_stock", "test_adds"]);

        stage.click("test_total");
        stage.assert_shows(&[
            "Failed 1 time in 4 runs",
            "Median time: 300 ms",
            "E assert 3 == 4",
        ]);
        stage.click("tests/test_cart.py:2");
        let file = folder.0.join("tests/test_cart.py");
        assert_eq!(stage.host().places, [(file, 1, 0)]);
    }

    #[test]
    fn a_test_of_a_page_shows_what_was_on_the_screen() {
        // One pixel.
        const PNG: [u8; 69] = [
            137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1,
            8, 2, 0, 0, 0, 144, 119, 83, 222, 0, 0, 0, 12, 73, 68, 65, 84, 120, 156, 99, 248, 207,
            192, 0, 0, 3, 1, 1, 0, 201, 254, 146, 239, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96,
            130,
        ];
        let (folder, private) = (Folder::with(&[]), Folder::with(&[]));
        let shot = folder.0.join("test-failed-1.png");
        std::fs::write(&shot, PNG).unwrap();
        let mut run = kept(
            "npx playwright test",
            &[
                ("the cart empties", Outcome::Failed, 40),
                ("the cart adds", Outcome::Passed, 40),
            ],
        );
        run.results[0].message = "Expected: 0".into();
        run.results[0].shots = vec![shot.display().to_string()];
        let shop = project_in(&private.0, &folder.0);
        let shots = radar::Shots::of(&private.0.join("test-shots"), &shop);
        shots.keep(&mut run).unwrap();
        let file = shots.file(&run.results[0].shots[0]).unwrap();
        // The tool makes its own again.
        std::fs::remove_file(&shot).unwrap();
        History::of_project(&private.0.join("test-radar"), &shop)
            .add(&run)
            .unwrap();
        let mut host = Fake::on(&folder.0);
        host.kept = Some(private.0.clone());
        let mut stage = Stage::<TestRadarState>::open(host);
        let there = |stage: &Stage<TestRadarState>| {
            let texts = stage.texts();
            texts.contains(&"On the screen when it failed".to_owned())
        };
        stage.click("the cart adds");
        stage.wait(|p| p.view.selected.is_some());
        assert!(!there(&stage), "it passed");
        stage.click("the cart empties");
        stage.wait(|p| p.view.pictures.are_shown());
        assert!(there(&stage));
        stage.assert_shows(&["Expected: 0"]);
        assert!(file.exists());
        stage.click("Forget the history");
        stage.click("Sure? Click again");
        stage.wait(|p| p.view.runs.is_empty());
        assert!(!file.exists(), "the pictures go with the history");
    }

    #[test]
    fn the_tests_of_a_folder_not_trusted_do_not_run() {
        let (folder, other) = (Folder::with(&[]), Folder::with(&[]));
        let mut host = Fake::on(&folder.0);
        host.held = vec![folder.0.clone()];
        let mut stage = Stage::<TestRadarState>::open(host);
        stage.view().command = "echo tests/test_a.py::test_of_a PASSED".to_owned();
        stage.draw();
        stage.click("Run");
        assert!(!stage.view().running());
        let refused = (Level::Warn, vyron_core::Locale::En.strings().trust_first);
        assert_eq!(stage.host().said, [(refused.0, refused.1.to_owned())]);
        // Another project is opened under the window, which still shows
        // the first: its tests are still those of a folder not trusted.
        stage.host().root = Some(other.0.clone());
        stage.click("Run");
        assert!(!stage.view().running());
        // Trusted: they run.
        stage.host().held.clear();
        stage.click("Run");
        stage.wait(|p| p.view.runs.len() == 1);
    }

    #[test]
    fn a_run_belongs_to_the_project_where_it_started() {
        let (first, second) = (Folder::with(&[]), Folder::with(&[]));
        let private = Folder::with(&[]);
        let of = |folder: &Folder| {
            let project = project_in(&private.0, &folder.0);
            History::of_project(&private.0.join("test-radar"), &project)
        };
        let on_first = || {
            let mut host = Fake::on(&first.0);
            host.kept = Some(private.0.clone());
            host
        };
        let mut stage = Stage::<TestRadarState>::open(on_first());
        let go_to = |stage: &mut Stage<TestRadarState>, folder: &Folder| {
            stage.host().root = Some(folder.0.clone());
            stage.wait(|p| {
                p.view.show(&mut p.host);
                true
            });
        };
        // Started without an image drawn: its end is not taken yet when the
        // project changes.
        stage.view().command = "echo tests/test_a.py::test_of_a PASSED".to_owned();
        stage.view().run_tests(&mut on_first(), None, false);
        go_to(&mut stage, &second);
        stage.wait(|p| !p.view.running());
        assert_eq!(of(&second).read().unwrap(), []);
        stage.assert_hides(&["runs kept", "test_of_a"]);
        let kept = of(&first).read().unwrap();
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].command, "echo tests/test_a.py::test_of_a PASSED");

        go_to(&mut stage, &first);
        stage.assert_shows(&["runs kept: 1"]);
    }

    /// The folder is the same, and another project is in it when the run ends.
    #[test]
    fn a_run_is_kept_for_the_project_that_was_there_when_it_started() {
        let (folder, private) = (Folder::with(&[]), Folder::with(&[]));
        let (before, after) = (Folder::with(&[]), Folder::with(&[]));
        let project = |folder: &Folder| project_in(&private.0, &folder.0);
        let runs = |folder: &Folder| {
            let history = History::of_project(&private.0.join("test-radar"), &project(folder));
            history.read().unwrap().len()
        };
        let host = || {
            let mut host = Fake::on(&folder.0);
            host.kept = Some(private.0.clone());
            host.project = Some(Known::at_once(Some(project(&before))));
            host
        };
        let mut stage = Stage::<TestRadarState>::open(host());
        stage.view().command = "echo tests/test_a.py::test_of_a PASSED".to_owned();
        stage.draw();
        // Started without an image drawn: its end, soon there, is not taken
        // yet when the project changes.
        stage.view().run_tests(&mut host(), None, false);
        assert!(stage.view().running());
        // It is looked for, then found to be another one.
        let (known, teller) = Known::later();
        stage.host().project = Some(known);
        stage.view().read_again();
        stage.wait(|p| !p.view.running());
        assert_eq!((runs(&before), runs(&after)), (1, 0));
        teller.tell(Some(project(&after)));
        stage.wait(|p| p.view.runs.is_empty());

        // What is forgotten is of the one there now, even known late.
        let kept_run = || kept("echo after", &[]);
        let history = History::of_project(&private.0.join("test-radar"), &project(&after));
        history.add(&kept_run()).unwrap();
        let (known, teller) = Known::later();
        stage.host().project = Some(known);
        stage.wait(|p| {
            let clear = Asked {
                clear: true,
                ..Asked::default()
            };
            p.view.act_on_tests(&mut p.host, clear);
            true
        });
        assert_eq!((runs(&before), runs(&after)), (1, 1));
        teller.tell(Some(project(&after)));
        stage.wait(|_| runs(&after) == 0);
        assert_eq!(runs(&before), 1);
    }

    #[test]
    fn a_run_waits_for_its_project_to_be_known() {
        let (folder, private) = (Folder::with(&[]), Folder::with(&[]));
        let dir = private.0.join("test-radar");
        let before = History::of(&dir, &folder.0);
        before.add(&kept("echo before", &[])).unwrap();
        let (known, teller) = vyron_filesystem::projects::Known::later();
        let mut host = Fake::on(&folder.0);
        host.kept = Some(private.0.clone());
        host.project = Some(known);
        let mut stage = Stage::<TestRadarState>::open(host);
        stage.assert_shows(&["No run yet"]);
        let command = "echo tests/test_a.py::test_of_a PASSED";
        stage.view().command = command.to_owned();
        stage.draw();
        stage.click("Run");
        stage.wait(|p| !p.view.running());
        stage.assert_shows(&["runs kept: 1"]);

        let project = project_in(&private.0, &folder.0);
        let history = History::of_project(&dir, &project);
        assert_eq!(history.read().unwrap().len(), 1, "only the one before");
        teller.tell(Some(project));
        stage.wait(|p| p.view.runs.len() == 2);
        assert_eq!(history.read().unwrap(), stage.view().runs);
        assert_eq!(stage.view().command, command, "the person wrote it");

        // Forgotten, it does not come back from what an older VYRON kept.
        stage.view().runs.clear();
        let asked = Asked {
            clear: true,
            ..Asked::default()
        };
        let mut host = Fake::on(&folder.0);
        host.kept = Some(private.0.clone());
        stage.view().act_on_tests(&mut host, asked);
        assert!(!before.file.exists() && !history.file.exists());
        project_in(&private.0, &folder.0);
        assert!(!history.file.exists());
    }

    #[test]
    fn the_tests_stop_with_their_project_and_are_kept_for_it() {
        let (first, second) = (Folder::with(&[]), Folder::with(&[]));
        let private = Folder::with(&[]);
        let kept_of = |folder: &Folder| {
            let project = project_in(&private.0, &folder.0);
            let history = History::of_project(&private.0.join("test-radar"), &project);
            history.read().unwrap()
        };
        let mut stage = Stage::<TestRadarState>::open(Fake {
            kept: Some(private.0.clone()),
            ..Fake::on(&first.0)
        });
        stage.view().command = stage::ticking().to_owned();
        stage.draw();
        stage.click("Run");
        stage::ticks(&first.0);
        stage.view().open = false;
        let named = stage.view().at_work(&vyron_core::i18n::EN);
        assert_eq!(named.as_deref(), Some("Test Radar"));
        stage.goes_to(Some(&second.0));
        // Asked to stop, it is not said to be stopped once more.
        assert_eq!(stage.view().at_work(&vyron_core::i18n::EN), None);
        stage::ticks_no_more(&first.0);
        stage.wait(|p| !p.view.running());
        assert!(stage.view().runs.is_empty() && stage.view().command.is_empty());
        assert_eq!((kept_of(&first).len(), kept_of(&second).len()), (1, 0));
        assert!(kept_of(&first)[0].stopped);
    }

    /// The agent waits for the tests of the person, until they are really
    /// over.
    #[test]
    fn the_tests_have_their_place_among_what_runs() {
        let folder = Folder::with(&[]);
        let mut stage = Stage::<TestRadarState>::open(Fake::on(&folder.0));
        let runs = stage.host().runs.clone();
        let other = runs.enter(Who::Observatory, &folder.0);
        stage.view().command = stage::ticking().to_owned();
        stage.draw();
        stage.click("Run");
        stage::ticks(&folder.0);
        assert_eq!(other.beside(), [Who::TestRadar]);
        drop(other);
        let mut told = Vec::new();
        let now = Duration::ZERO;
        let turn = runs.in_turn(Who::Agent, &folder.0, now, &|| true, &mut |_| {});
        assert_eq!(turn.unwrap().place.beside(), [Who::TestRadar]);
        stage.click("Stop");
        let long = Duration::from_secs(60);
        let mut waits = |who| told.push(who);
        let turn = runs.in_turn(Who::Agent, &folder.0, long, &|| true, &mut waits);
        assert_eq!(turn.unwrap().place.beside(), []);
        stage::ticks_no_more(&folder.0);
        stage.wait(|p| !p.view.running());
    }

    /// Its thread is gone without a result: nothing runs, and the person is
    /// told, instead of a window that says "running" for ever.
    #[test]
    fn a_run_that_was_lost_is_over_and_said() {
        let folder = Folder::with(&[]);
        let mut stage = Stage::<TestRadarState>::open(Fake::on(&folder.0));
        stage.view().going = Some(Going {
            root: folder.0.clone(),
            project: Known::at_once(None),
            task: Task::spawn("vyron-test-lost", &Default::default(), |_| {
                panic!("a bug in the work")
            }),
            progress: Progress::default(),
        });
        stage.wait(|p| !p.view.running());
        let lost = "\u{201c}Test Radar\u{201d} stopped unexpectedly.";
        let said = &stage.host().said;
        assert!(
            said[0].0 == Level::Error && said[0].1.starts_with(lost),
            "{said:?}"
        );
        // Another run can start.
        stage.view().command = "echo tests/test_a.py::test_of_a PASSED".to_owned();
        stage.draw();
        stage.click("Run");
        stage.wait(|p| p.view.runs.len() == 1);
    }

    /// The person reads them alone: they receive what a terminal would give
    /// them, keys included.
    #[test]
    fn the_tests_of_the_person_receive_all_their_variables() {
        // One that Cargo gives to every test.
        const GIVEN: &str = "CARGO_MANIFEST_DIR";
        let folder = Folder::with(&[]);
        let mut stage = Stage::<TestRadarState>::open(Fake::on(&folder.0));
        stage.view().command = if cfg!(windows) {
            format!("echo [%{GIVEN}%]")
        } else {
            format!("echo \"[${GIVEN}]\"")
        };
        stage.draw();
        stage.click("Run");
        stage.wait(|p| p.view.runs.len() == 1);
        let said = &stage.view().runs[0].tail;
        assert!(said.contains(&std::env::var(GIVEN).unwrap()), "{said}");
    }

    /// One test, or those that failed, run without the others: what is known
    /// of these stays.
    #[test]
    fn some_tests_run_again_alone() {
        use Outcome::{Failed, Passed};
        // They say what they were asked, and stand for the tests here.
        let folder = Folder::with(&[
            ("tests/test_cart.py", ""),
            ("pytest", "echo \"asked $@\"\n"),
            ("pytest.cmd", "@echo asked %*\r\n"),
        ]);
        let private = Folder::with(&[]);
        let tool = match cfg!(windows) {
            true => "pytest",
            false => "sh ./pytest",
        };
        let command = &*format!("{tool} tests");
        let shop = project_in(&private.0, &folder.0);
        let history = History::of_project(&private.0.join("test-radar"), &shop);
        let results = [
            ("test_adds", Passed, 10),
            ("test_total", Failed, 20),
            ("test_stock", Failed, 30),
        ];
        history.add(&kept(command, &results)).unwrap();
        let mut host = Fake::on(&folder.0);
        host.kept = Some(private.0.clone());
        let mut stage = Stage::<TestRadarState>::open(host);
        stage.assert_hides(&["Run this test alone"]);
        stage.click("test_total");
        stage.assert_hides(&["It never failed."]);
        stage.click("Run this test alone");
        stage.wait(|p| !p.view.running());
        let ran = history.read().unwrap().pop().unwrap();
        let alone = &*format!("{tool} tests/test_cart.py::test_total");
        assert_eq!(
            (&*ran.command, ran.part_of.as_deref()),
            (alone, Some(command))
        );

        // It told of no test: the end of what it said shows. The list comes
        // back with the next ones.
        stage.assert_shows(&["asked tests/test_cart.py::test_total"]);
        let mut runs = stage.view().runs.clone();
        runs.pop();
        let mut part = kept(alone, &[("test_total", Passed, 5)]);
        part.part_of = Some(command.to_owned());
        runs.push(part);
        stage.view().set_runs(runs);
        stage.draw();
        // The figures are of all the tests, whatever ran last.
        let texts = stage.texts().join("\n");
        assert!(
            texts.contains("Tests\n3\nPassed\n2\nFailed\n1\n"),
            "{texts}"
        );
        stage.click("Run the failed ones again (1)");
        stage.wait(|p| !p.view.running());
        let ran = history.read().unwrap().pop().unwrap();
        assert_eq!(
            ran.command,
            format!("{tool} tests/test_cart.py::test_stock")
        );
        // From all of them each time, not from the part that ran last.
        assert_eq!(ran.part_of.as_deref(), Some(command));
        // The box has what runs them all.
        assert_eq!(stage.view().command, command);
    }

    #[test]
    fn no_test_is_offered_alone_when_its_tool_cannot() {
        let folder = Folder::with(&[]);
        let private = Folder::with(&[]);
        let shop = project_in(&private.0, &folder.0);
        let history = History::of_project(&private.0.join("test-radar"), &shop);
        let results = [("test_total", Outcome::Failed, 20)];
        history.add(&kept("make check", &results)).unwrap();
        let mut host = Fake::on(&folder.0);
        host.kept = Some(private.0.clone());
        let mut stage = Stage::<TestRadarState>::open(host);
        stage.click("test_total");
        stage.assert_hides(&["Run this test alone", "Run the failed ones again (1)"]);
    }

    /// A test asked from its line: its tool runs it, and it is chosen.
    #[test]
    fn a_test_runs_from_where_it_is_written() {
        let folder = Folder::with(&[
            ("build.gradle", ""),
            (
                "gradlew",
                "echo \"$@\" > asked\nmkdir -p build/test-results/test\ncat report.xml > build/test-results/test/a.xml\n",
            ),
            (
                "gradlew.bat",
                "@echo %*> asked\r\n@mkdir build\\test-results\\test\r\n@type report.xml > build\\test-results\\test\\a.xml\r\n",
            ),
            (
                "report.xml",
                "<testsuite><testcase name=\"adds()\" classname=\"shop.CartTest\"/></testsuite>\n",
            ),
            ("src/test/java/shop/CartTest.java", ""),
        ]);
        let mut stage = Stage::<TestRadarState>::open(Fake::on(&folder.0));
        stage.view().open = false;
        let file = Path::new("src/test/java/shop/CartTest.java");
        let mut host = Fake::on(&folder.0);
        stage
            .view()
            .run_one(&mut host, file, "shop.CartTest", "adds");
        assert!(stage.view().open && stage.view().running());
        stage.wait(|p| !p.view.running());
        let asked = std::fs::read_to_string(folder.0.join("asked")).unwrap();
        assert_eq!(
            asked.trim(),
            "cleanTest test --tests shop.CartTest.adds --continue"
        );
        let key = stage.view().stats[0].key();
        assert_eq!(stage.view().selected, Some(key));
        stage.assert_shows(&["adds()", "Run this test alone"]);

        // Not in a project nobody trusts, nor a language nothing tests.
        host.held = vec![folder.0.clone()];
        stage
            .view()
            .run_one(&mut host, file, "shop.CartTest", "adds");
        assert!(!stage.view().running());
        let swift = Path::new("a.swift");
        stage.view().run_one(&mut host, swift, "", "adds()");
        let t = host.strings();
        let wrong = |why: &str| (Level::Warn, why.to_owned());
        assert_eq!(host.said, [wrong(t.trust_first), wrong(t.tr_not_alone)]);
    }

    /// The tests read passed, and the rest did not: it is said.
    #[test]
    fn a_command_that_ends_badly_shows_why() {
        let folder = Folder::with(&[]);
        let mut stage = Stage::<TestRadarState>::open(Fake::on(&folder.0));
        let mut run = kept("cargo test", &[("test_adds", Outcome::Passed, 1)]);
        run.exit = Some(101);
        run.tail = "error: no such module".into();
        stage.view().set_runs(vec![run]);
        stage.draw();
        stage.assert_shows(&["error: no such module", "test_adds"]);
    }
}
