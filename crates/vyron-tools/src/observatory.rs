//! Performance Observatory: a command of the project run under watch — the
//! processor and the memory it takes moment by moment, drawn, what it read
//! and wrote, the processes that cost the most — and each run compared
//! with the one before it (`vyron_understand::observatory`). What the runs
//! took is kept with the state of the code, and what became slower from one
//! state to the next is told (`vyron_understand::speeds`).

use crate::measured::{self, AWAY, Away, Figures};
use crate::test_radar::name_of;
use egui::{
    Align, Color32, FontId, Frame, Layout, Margin, Rect, RichText, ScrollArea, Sense, Shape,
    Stroke, TextEdit, Ui, Widget, pos2, vec2,
};
use std::collections::{HashMap, VecDeque};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_core::process::{Room, Who, written_for};
use vyron_filesystem::tasks::{self, Task};
use vyron_panel::host::{Host, Slow};
use vyron_panel::look::{Palette, mix};
use vyron_panel::modal::{self, chip};
use vyron_panel::task::{Ended, Task as Work};
use vyron_panel::tool::Tool;
use vyron_understand::costs;
use vyron_understand::observatory::{self, Event, Sample, Summary, change, duration};
use vyron_understand::speeds::{self, Change, Compared, NEEDED, State, Taken, What};

mod by_function;
mod over_time;

use by_function::ByFunction;
use over_time::Compare;

/// The lines of output kept.
const OUTPUT: usize = 400;

/// The runs kept.
const RUNS: usize = 20;

/// A run that ended.
#[derive(Debug, Clone)]
pub struct Record {
    /// The command.
    pub command: String,
    /// What its processes took, moment by moment.
    pub samples: Vec<Sample>,
    /// The end of what it wrote.
    pub output: VecDeque<String>,
    /// How it went.
    pub summary: Summary,
    /// Who ran something else meanwhile: its figures are then not compared.
    pub beside: Vec<Who>,
    /// Whether it ran in the container of the project.
    pub contained: bool,
}

/// A command going on, and what is kept of it at its end.
type Observed = Work<(Figures, Kept), Vec<Event>>;

/// What is kept of a run.
#[derive(Default)]
struct Kept {
    /// What it took, when it can be compared with others.
    taken: Option<Taken>,
    /// The state of the code when it started.
    state: Option<String>,
    /// What its commit says it does.
    subjects: HashMap<String, String>,
    /// Why it could not be kept.
    unkept: Option<String>,
}

/// What the status bar tells of a run that is over.
type Say<'a> = &'a mut dyn FnMut(&Summary, Kept) -> Option<(Level, String)>;

/// Several runs in a row, in one state of the code.
#[derive(Clone)]
struct Series {
    /// The number of the run going on, from 1.
    at: usize,
    of: usize,
    /// The state of the code when the first one started.
    state: Option<String>,
}

/// What was read of the runs kept: what they took, and what the commits they
/// ran in say they do.
type Read = io::Result<(Vec<Taken>, HashMap<String, String>)>;

/// What is shown under the command.
#[derive(Clone, Copy, Default, PartialEq)]
enum Shown {
    #[default]
    Run,
    OverTime,
    ByFunction,
}

/// The run going on.
struct Live {
    command: String,
    run: Observed,
    series: Option<Series>,
    contained: bool,
    samples: Vec<Sample>,
    output: VecDeque<String>,
    started: Instant,
}

/// What waits in a project left.
struct Waits {
    command: String,
    runs: Vec<Record>,
    /// The command that was stopped with it, if one ran.
    stopped: Option<String>,
    /// The one that goes on, and since when its project is left.
    live: Option<(Live, Instant)>,
    /// What was recorded there, or is being, and since when it is left.
    functions: (ByFunction, Instant),
    /// Why it could not go on.
    error: Option<String>,
}

impl Waits {
    /// What goes on in this project.
    fn away<'a>(&'a self, project: &'a PathBuf) -> Option<Away<'a, (Figures, Kept)>> {
        let (live, since) = self.live.as_ref()?;
        Some(Away {
            project,
            command: &live.command,
            run: &live.run,
            since: *since,
        })
    }
}

/// The Performance Observatory window.
#[derive(Default)]
pub struct ObservatoryState {
    /// Whether it is open.
    pub open: bool,
    /// The command to observe.
    pub command: String,
    /// The runs of this session in the project, the last one last.
    pub runs: Vec<Record>,
    /// What waits in the projects opened before: only the runs of one project
    /// are compared together, and its command is not one click from running
    /// in another one.
    elsewhere: HashMap<PathBuf, Waits>,
    /// The run shown; the last one when none was chosen.
    pub shown: Option<usize>,
    /// The tasks of the project, offered as commands.
    pub tasks: Vec<Task>,
    /// Why the last command could not be run.
    pub error: Option<String>,
    /// The command field takes the keyboard at the next frame.
    pub focus: bool,
    root: Option<PathBuf>,
    /// The container its commands run in, when it was joined.
    there: Option<Arc<dyn Room>>,
    live: Option<Live>,
    /// What the runs kept took, whatever their command, oldest first.
    taken: Vec<Taken>,
    /// What the commits they ran in say they do, by their short name.
    subjects: HashMap<String, String>,
    reading: Option<Work<Read>>,
    /// They are being changed: forgotten, or one of them said to be meant.
    writing: Option<Work<io::Result<()>>>,
    clearing: bool,
    view: Shown,
    compare: Compare,
    functions: ByFunction,
}

impl ObservatoryState {
    /// Whether a command is running.
    pub fn running(&self) -> bool {
        self.live.is_some() || self.functions.live.is_some()
    }

    /// What is running, a run or a recording: its command, and since when.
    fn going(&self) -> Option<(&str, Instant)> {
        let run = self.live.as_ref().map(|r| (r.command.as_str(), r.started));
        let recording = self.functions.live.as_ref();
        run.or_else(|| recording.map(|r| (r.command.as_str(), r.started)))
    }

    /// The run shown, and the run of the same command before it, when the two
    /// can be compared.
    fn shown(&self) -> Option<(usize, Option<&Record>)> {
        let i = self
            .shown
            .filter(|i| *i < self.runs.len())
            .or_else(|| self.runs.len().checked_sub(1))?;
        let run = &self.runs[i];
        let same = |r: &Record| r.command == run.command && r.contained == run.contained;
        let alone = |r: &&Record| same(r) && r.beside.is_empty();
        let before = self.runs[..i].iter().rev().find(alone);
        let before = before.filter(|_| run.beside.is_empty());
        Some((i, before))
    }
}

impl ObservatoryState {
    /// Opens the Performance Observatory, with the tasks of the project.
    fn show_observatory(&mut self, host: &mut dyn Host) {
        let t = host.strings();
        let root = host.root();
        // A run just over is still that of the project it was started in.
        self.observatory_poll(host);
        let state = &mut *self;
        state.open = true;
        state.focus = true;
        state.error = None;
        if state.root != root {
            // One still going would be measured in the wrong project.
            state.forget(false);
            let kept = root.as_ref().and_then(|root| state.elsewhere.remove(root));
            if let Some(kept) = kept {
                state.command = kept.command;
                state.runs = kept.runs;
                let told = |command: String| fill(t.stopped_with_project, &[&command]);
                state.error = kept.stopped.map(told).or(kept.error);
                state.live = kept.live.map(|(live, _)| live);
                state.functions = kept.functions.0;
            }
            state.root = root.clone();
        }
        state.find_tasks(host);
    }

    /// Finds what can run where the commands of the project run now, and what
    /// it took there.
    fn find_tasks(&mut self, host: &mut dyn Host) {
        let state = &mut *self;
        let root = state.root.clone();
        state.there = measured::room_of(host, root.as_deref());
        if let Some(root) = &root {
            state.tasks = written_for(state.there.clone(), || tasks::detect(root)).0;
            // A project inside may not be trusted with this one.
            (state.tasks)
                .retain(|task| task.place().is_none() || !host.is_held(&root.join(&task.folder)));
            if state.command.trim().is_empty()
                && let Some(task) = tasks::default_for(&state.tasks, tasks::Group::Build)
            {
                state.command = task.line();
            }
            state.read_kept(host, root);
        }
    }

    fn read_kept(&mut self, host: &mut dyn Host, root: &Path) {
        let (dir, project) = (host.kept_file("speeds"), host.project_now(root));
        let (root, contained) = (root.to_path_buf(), self.there.is_some());
        self.reading = Some(Work::spawn("vyron-speeds", &host.repaint(), move |_| {
            let Some((dir, project)) = dir.zip(project.wait()) else {
                return Ok(Default::default());
            };
            let mut taken = speeds::History::of(&dir, &project).read()?;
            taken.retain(|run| run.contained == contained);
            let subjects = speeds::subjects(&root, &taken);
            Ok((taken, subjects))
        }));
    }

    /// Changes the runs kept.
    fn write_kept(
        &mut self,
        host: &mut dyn Host,
        change: impl FnOnce(speeds::History) -> io::Result<()> + Send + 'static,
    ) {
        let Some(root) = &self.root else {
            return;
        };
        let (dir, project) = (host.kept_file("speeds"), host.project_now(root));
        let work = move |_: &_| match dir.zip(project.wait()) {
            Some((dir, project)) => change(speeds::History::of(&dir, &project)),
            None => Ok(()),
        };
        self.writing = Some(Work::spawn("vyron-speeds-kept", &host.repaint(), work));
    }

    /// Takes what was read of the runs kept, and why they could not be.
    fn poll_kept(&mut self) {
        match self.reading.as_mut().and_then(Work::poll) {
            Some(Ended::Done(Ok((kept, subjects)))) => {
                // Those that ended meanwhile may not be in it.
                let mine = std::mem::replace(&mut self.taken, kept);
                let contained = self.there.is_some();
                let mine = (mine.into_iter())
                    .filter(|run| run.contained == contained && !self.taken.contains(run));
                let mine: Vec<Taken> = mine.collect();
                self.taken.extend(mine);
                self.subjects.extend(subjects);
                self.reading = None;
            }
            Some(Ended::Done(Err(e))) => {
                self.error = Some(e.to_string());
                self.reading = None;
            }
            Some(Ended::Lost) => self.reading = None,
            None => {}
        }
        if let Some(ended) = self.writing.as_mut().and_then(Work::poll) {
            self.writing = None;
            if let Ended::Done(Err(e)) = ended {
                self.error = Some(e.to_string());
            }
        }
    }

    /// Runs the command under watch.
    pub fn observe(&mut self, host: &mut dyn Host) {
        self.start(host, None);
    }

    /// Runs it enough times to compare this state of the code with others.
    fn measure(&mut self, host: &mut dyn Host) {
        let first = Series {
            at: 1,
            of: NEEDED + 1,
            state: None,
        };
        self.start(host, Some(first));
    }

    /// The command to run and where: none when something is running, or when
    /// it cannot.
    fn ready(&mut self, host: &mut dyn Host) -> Option<(String, PathBuf)> {
        let t = host.strings();
        let command = self.command.trim().to_owned();
        if command.is_empty() || self.running() {
            return None;
        }
        let Some(root) = self.root.clone() else {
            self.error = Some(t.po_no_folder.to_owned());
            return None;
        };
        self.error = t.no_shell_in(&root);
        self.error.is_none().then_some((command, root))
    }

    /// Records the command, to tell which functions cost.
    fn record(&mut self, host: &mut dyn Host, what: costs::What) {
        if let Some((command, root)) = self.ready(host)
            && host.may_run(&root)
        {
            self.functions.record(host, &root, &command, what);
        }
    }

    fn start(&mut self, host: &mut dyn Host, series: Option<Series>) {
        let Some((command, root)) = self.ready(host) else {
            return;
        };
        if !host.may_run(&root) {
            return;
        }
        let state = &mut *self;
        if state.view == Shown::ByFunction {
            state.view = Shown::Run;
        }
        let room = measured::room_of(host, Some(&root));
        let contained = room.is_some();
        let place = host.runs().enter(Who::Observatory, &root);
        let (dir, project) = (host.kept_file("speeds"), host.project_now(&root));
        let (line, known) = (
            command.clone(),
            series.as_ref().and_then(|s| s.state.clone()),
        );
        let run = Work::spawn("vyron-observe", &host.repaint(), move |w| {
            let before = known.or_else(|| speeds::state(&root));
            let figures = measured::watched(&line, &root, room, &place, w, &mut |_| {});
            let mut kept = Kept {
                state: before,
                ..Kept::default()
            };
            // One that failed, or that shared the computer, says nothing.
            let alone = figures
                .as_ref()
                .ok()
                .filter(|(_, beside)| beside.is_empty());
            let Some((summary, _)) = alone.filter(|(s, _)| s.ok() && !s.stopped) else {
                return (figures, kept);
            };
            // Nor does one during which the code changed.
            let still = |before: &String| {
                speeds::state(&root).is_some_and(|now| speeds::same_code(before, &now))
            };
            let state = kept.state.clone().filter(still);
            let taken = Taken {
                contained,
                ..Taken::new(&line, state, summary)
            };
            kept.subjects = speeds::subjects(&root, std::slice::from_ref(&taken));
            if let Some((dir, project)) = dir.zip(project.wait()) {
                let added = speeds::History::of(&dir, &project).add(taken.clone());
                kept.unkept = added.err().map(|e| e.to_string());
            }
            kept.taken = Some(taken);
            (figures, kept)
        });
        state.live = Some(Live {
            run,
            series,
            contained,
            command,
            samples: Vec::new(),
            output: VecDeque::new(),
            started: Instant::now(),
        });
    }

    /// Takes what the runs going on sent: that of the project, and those of
    /// the projects left.
    fn observatory_poll(&mut self, host: &mut dyn Host) {
        let ended = self.live.as_mut().and_then(Live::listen);
        if let Some((ended, live)) = ended.and_then(|ended| Some((ended, self.live.take()?))) {
            self.over(live, ended, host);
        }
        if let Some(said) = self.functions.poll(host.strings()) {
            let root = self.root.clone().unwrap_or_default();
            host.run_over(&root, said);
        }
        self.poll_away(host, AWAY);
        self.poll_kept();
    }

    /// A run of the project shown is over: the next one of its series starts,
    /// or what is known of the command now is said.
    fn over(&mut self, live: Live, ended: Ended<(Figures, Kept)>, host: &mut dyn Host) {
        let t = host.strings();
        let root = self.root.clone().unwrap_or_default();
        let (command, series) = (live.command.clone(), live.series.clone());
        let mut next = None;
        let contained = self.there.is_some();
        let (taken, subjects) = (&mut self.taken, &mut self.subjects);
        let mut said = |summary: &Summary, kept: Kept| {
            taken.extend(kept.taken.filter(|run| run.contained == contained));
            subjects.extend(kept.subjects);
            let left = series.as_ref().filter(|s| s.at < s.of && summary.ok());
            if let Some(series) = left.filter(|_| !summary.stopped) {
                next = Some(Series {
                    at: series.at + 1,
                    of: series.of,
                    state: kept.state,
                });
                return None;
            }
            over_time::slowed(&command, taken, subjects, t)
                .or_else(|| measured::said(&command, summary, t))
        };
        match live.over(ended, &mut self.runs, &root, host, &mut said) {
            Some(why) => self.error = Some(why),
            None => self.shown = None,
        }
        if next.is_some() {
            self.start(host, next);
        }
    }

    /// Takes what goes on in the projects left, and stops it after `most`.
    fn poll_away(&mut self, host: &mut dyn Host, most: Duration) {
        let t = host.strings();
        for (project, waits) in &mut self.elsewhere {
            if let Some((level, text)) = waits.away(project).and_then(|a| a.too_long(most, t)) {
                waits.error = Some(text.clone());
                host.say(level, text);
            }
            let (functions, since) = &mut waits.functions;
            let away = functions.away(project, *since);
            if let Some((level, text)) = away.and_then(|a| a.too_long(most, t)) {
                waits.error = Some(text.clone());
                host.say(level, text);
            }
            if let Some(said) = functions.poll(t) {
                host.run_over(project, said);
            }
            let ended = waits.live.as_mut().and_then(|(live, _)| live.listen());
            if let Some((ended, (live, _))) = ended.and_then(|e| Some((e, waits.live.take()?))) {
                let command = live.command.clone();
                let mut said = |summary: &Summary, _| measured::said(&command, summary, t);
                let why = live.over(ended, &mut waits.runs, project, host, &mut said);
                waits.error = why.or(waits.error.take());
            }
        }
    }
}

impl Live {
    /// Takes what it sent; how it ended, if it did.
    fn listen(&mut self) -> Option<Ended<(Figures, Kept)>> {
        let ended = self.run.poll();
        for event in self.run.items().into_iter().flatten() {
            match event {
                Event::Sample(s) => self.samples.push(s),
                Event::Output(line) => {
                    if self.output.len() == OUTPUT {
                        self.output.pop_front();
                    }
                    self.output.push_back(line);
                }
            }
        }
        ended
    }

    /// It ended: it goes to the runs of its project, or why there is none.
    /// `say` is what the status bar tells of it.
    fn over(
        self,
        ended: Ended<(Figures, Kept)>,
        runs: &mut Vec<Record>,
        root: &Path,
        host: &mut dyn Host,
        say: Say,
    ) -> Option<String> {
        let t = host.strings();
        match ended {
            Ended::Done((Ok((summary, beside)), mut kept)) => {
                let unkept = kept.unkept.take();
                host.run_over(root, say(&summary, kept));
                if let Some(why) = unkept {
                    host.say(Level::Error, why);
                }
                if runs.len() == RUNS {
                    runs.remove(0);
                }
                runs.push(Record {
                    command: self.command,
                    samples: self.samples,
                    output: self.output,
                    summary,
                    beside,
                    contained: self.contained,
                });
                None
            }
            Ended::Done((Err(e), _)) => Some(fill(t.po_error, &[&t.plain(&e)])),
            Ended::Lost => {
                let lost = fill(t.task_lost, &[&t.po_title]);
                // Its window may be closed.
                host.run_over(root, Some((Level::Error, lost.clone())));
                Some(lost)
            }
        }
    }
}

impl ObservatoryState {
    /// The functions that were measured in this project, each kind the one that
    /// costs the most first.
    pub fn slow(&self, root: &Path) -> Vec<Slow> {
        match &self.root {
            Some(here) if here == root => self.functions.slow(),
            // Its window was not opened since the person came back.
            _ => self
                .elsewhere
                .get(root)
                .map_or_else(Vec::new, |waits| waits.functions.0.slow()),
        }
    }

    /// Lets go of the project: what runs is stopped unless it `goes_on`, its
    /// command and its runs wait for it to be back.
    fn forget(&mut self, goes_on: bool) {
        // Let go of, it stops.
        let (live, stopped) = match self.live.take() {
            Some(live) if goes_on => (Some((live, Instant::now())), None),
            live => (None, live.map(|live| live.command)),
        };
        let mut functions = std::mem::take(&mut self.functions);
        let recording = functions.live.take_if(|_| !goes_on);
        let stopped = stopped.or(recording.map(|recording| recording.command));
        if let Some(before) = self.root.take() {
            let waits = Waits {
                command: std::mem::take(&mut self.command),
                runs: std::mem::take(&mut self.runs),
                stopped,
                live,
                functions: (functions, Instant::now()),
                error: None,
            };
            self.elsewhere.insert(before, waits);
        }
        self.shown = None;
        self.tasks.clear();
        self.error = None;
        self.taken.clear();
        self.subjects.clear();
        self.reading = None;
        self.clearing = false;
        self.view = Shown::Run;
    }
}

impl Tool for ObservatoryState {
    fn is_open(&self) -> bool {
        self.open
    }

    fn show(&mut self, host: &mut dyn Host) {
        self.show_observatory(host);
    }

    fn at_work(&self, _t: &'static Strings) -> Option<String> {
        self.going().map(|(command, _)| command.to_owned())
    }

    fn away(&self, left: &std::path::Path) -> Option<String> {
        let waits = self.elsewhere.get(left)?;
        let run = waits.live.as_ref().map(|(live, _)| &live.command);
        let recording = waits.functions.0.live.as_ref();
        run.or(recording.map(|live| &live.command)).cloned()
    }

    fn leave(&mut self, host: &mut dyn Host, left: &std::path::Path) {
        self.forget(host.goes_on(left));
    }

    fn close(&mut self) {
        *self = Self {
            elsewhere: std::mem::take(&mut self.elsewhere),
            ..Self::default()
        };
    }

    fn poll(&mut self, host: &mut dyn Host) {
        self.observatory_poll(host);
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

/// The color of the processor, of the memory.
fn cpu_color(colors: &Palette) -> Color32 {
    colors.accent
}

fn memory_color(colors: &Palette) -> Color32 {
    colors.info
}

/// How a run ended, in words and in color.
fn status(summary: &Summary, t: &Strings, colors: &Palette) -> (String, Color32) {
    if summary.stopped {
        (t.po_stopped.to_owned(), colors.warning)
    } else if summary.ok() {
        (t.po_ok.to_owned(), colors.success)
    } else {
        let code = summary
            .code
            .map_or_else(|| "?".to_owned(), |c| c.to_string());
        (fill(t.po_failed, &[&code]), colors.error)
    }
}

/// Shows the window.
fn window(
    me: &mut ObservatoryState,
    host: &mut dyn Host,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) -> bool {
    if !me.open {
        return false;
    }
    let there = measured::room_of(host, me.root.as_deref());
    if name_of(&there) != name_of(&me.there) {
        // The container was joined, or left: what ran elsewhere is not
        // compared with what runs now.
        me.taken.clear();
        me.compare = Compare::default();
        me.find_tasks(host);
    }
    if me.running() {
        ctx.request_repaint_after(Duration::from_millis(100));
    }
    let state = &mut *me;
    let subtitle = match (&state.live, state.shown()) {
        (Some(live), _) => {
            let since = duration(t, live.started.elapsed());
            match &live.series {
                Some(s) => fill(t.po_series, &[&s.at, &s.of, &since, &live.command]),
                None => fill(t.po_running, &[&since, &live.command]),
            }
        }
        (None, _) if state.running() => {
            let going = state.going().map(|(command, since)| {
                fill(t.po_running, &[&duration(t, since.elapsed()), &command])
            });
            going.unwrap_or_default()
        }
        (None, Some((i, _))) => {
            let r = &state.runs[i];
            format!(
                "{} · {}",
                r.command,
                status(&r.summary, t, colors).0.to_lowercase()
            )
        }
        _ => fill(t.po_cores, &[&observatory::cores()]),
    };
    let mut action = None;
    let header = modal::show(
        ctx,
        "vyron-observatory",
        t,
        colors,
        (vyron_panel::icons::PULSE, t.po_title, &subtitle),
        (1080.0, 720.0),
        None,
        |ui| action = contents(ui, state, t, colors),
    );
    match action {
        Some(Action::Observe) => me.observe(host),
        Some(Action::Measure) => me.measure(host),
        Some(Action::Record(what)) => me.record(host, what),
        Some(Action::Open(file, line)) => {
            if let Some(root) = &me.root {
                host.open_file(root.join(file), line.saturating_sub(1), 0);
                me.open = false;
            }
        }
        Some(Action::Meant) => {
            let command = me.compare.command.clone();
            if let Some(last) = speeds::last_of(&mut me.taken, &command) {
                last.meant = true;
                me.compare = Compare::default();
            }
            let contained = me.there.is_some();
            me.write_kept(host, move |history| history.meant(&command, contained));
        }
        Some(Action::Clear) => {
            me.taken.clear();
            me.view = Shown::Run;
            me.write_kept(host, |history| history.clear());
        }
        Some(Action::Stop) => {
            if let Some(live) = &me.live {
                live.run.stop();
            }
            if let Some(recording) = &me.functions.live {
                recording.run.stop();
            }
        }
        None => {}
    }
    if header.close {
        me.open = false;
    }
    header.close
}

enum Action {
    Observe,
    /// Several times.
    Measure,
    /// Tells which functions cost.
    Record(costs::What),
    /// Goes to a line of the project.
    Open(PathBuf, usize),
    Stop,
    /// How the command is now is meant.
    Meant,
    /// What the runs took is forgotten.
    Clear,
}

fn contents(
    ui: &mut Ui,
    state: &mut ObservatoryState,
    t: &Strings,
    colors: &Palette,
) -> Option<Action> {
    let mut action = None;
    let left = state.elsewhere.iter();
    let left = left.filter_map(|(project, waits)| waits.away(project));
    measured::away(ui, left, t, colors);
    let left = state.elsewhere.iter();
    let left =
        left.filter_map(|(project, waits)| waits.functions.0.away(project, waits.functions.1));
    measured::away(ui, left, t, colors);
    // The command.
    ui.horizontal(|ui| {
        let running = state.running();
        let button_w = 110.0;
        let chip_w = if state.there.is_some() { 110.0 } else { 0.0 };
        let field = TextEdit::singleline(&mut state.command)
            .font(FontId::monospace(13.0))
            .hint_text(t.po_hint)
            .desired_width(ui.available_width() - 2.0 * (button_w + 16.0) - chip_w)
            .margin(Margin::symmetric(8, 5))
            .interactive(!running)
            .ui(ui);
        if state.focus {
            field.request_focus();
            state.focus = false;
        }
        let entered = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let (icon, label, color) = if running {
            (vyron_panel::icons::STOP, t.po_stop, colors.error)
        } else {
            (vyron_panel::icons::PLAY, t.po_observe, colors.accent)
        };
        let button = egui::Button::new(
            RichText::new(format!("{icon}  {label}"))
                .size(13.0)
                .color(colors.accent_text),
        )
        .fill(color)
        .corner_radius(8)
        .min_size(vec2(button_w, 28.0));
        let enabled = running || !state.command.trim().is_empty();
        if ui.add_enabled(enabled, button).clicked() || entered && !running {
            action = Some(if running {
                Action::Stop
            } else {
                Action::Observe
            });
        }
        let times = NEEDED + 1;
        let several = egui::Button::new(RichText::new(fill(t.po_measure, &[&times])).size(13.0))
            .corner_radius(8)
            .min_size(vec2(button_w, 28.0));
        let several = ui.add_enabled(enabled && !running, several);
        if several
            .on_hover_text(fill(t.po_measure_help, &[&times]))
            .clicked()
        {
            action = Some(Action::Measure);
        }
        if state.there.is_some() {
            chip(ui, t.cn_chip, colors.success, colors).on_hover_text(t.cn_measured);
        }
    });
    // The tasks of the project.
    if !state.tasks.is_empty() {
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(t.po_tasks)
                    .size(11.0)
                    .color(colors.text_muted),
            );
            for task in state.tasks.iter().take(10) {
                let line = task.line();
                let chosen = state.command == line;
                let color = if chosen {
                    colors.accent
                } else {
                    colors.text_muted
                };
                let r = chip(ui, &task.title(), color, colors)
                    .interact(Sense::click())
                    .on_hover_text(RichText::new(&line).monospace());
                if r.clicked() && !state.running() {
                    state.command = line;
                }
            }
        });
    }
    if let Some(e) = &state.error {
        ui.add_space(4.0);
        ui.label(RichText::new(e).size(12.0).color(colors.error));
    }
    ui.add_space(8.0);
    let command = match (&state.live, state.shown()) {
        (Some(live), _) => &live.command,
        (None, Some((i, _))) => &state.runs[i].command,
        (None, None) => &state.command,
    };
    state.compare.of(command.trim(), &state.taken);
    let nothing = state.live.is_none() && state.runs.is_empty();
    if state.live.is_none()
        && let Some(said) = over_time::verdict(ui, state, t, colors)
    {
        action = Some(said);
    }
    let many = !state.compare.states.is_empty();
    // Without a run of this session, what was measured before is shown.
    let mut view = match state.view {
        Shown::Run if many && nothing => Shown::OverTime,
        Shown::OverTime if !many => Shown::Run,
        view => view,
    };
    ui.horizontal(|ui| {
        for (one, label, there) in [
            (Shown::Run, t.po_this_run, !(many && nothing)),
            (Shown::OverTime, t.po_over_time, many),
            (Shown::ByFunction, t.po_by_function, true),
        ] {
            let label = RichText::new(label).size(12.0);
            if there && ui.selectable_label(view == one, label).clicked() {
                view = one;
                state.view = one;
            }
        }
    });
    ui.add_space(4.0);
    match view {
        Shown::OverTime => return over_time::show(ui, state, t, colors).or(action),
        Shown::ByFunction => return by_function::show(ui, state, t, colors).or(action),
        Shown::Run => {}
    }
    // What is shown: the run going on, or one that ended.
    let shown = state.shown();
    let (samples, output, summary, before, live_wall) = match (&state.live, shown) {
        (Some(live), _) => (
            live.samples.as_slice(),
            &live.output,
            None,
            None,
            Some(live.started.elapsed()),
        ),
        (None, Some((i, before))) => {
            let r = &state.runs[i];
            (
                r.samples.as_slice(),
                &r.output,
                Some(&r.summary),
                before,
                None,
            )
        }
        (None, None) => {
            intro(ui, t, colors);
            return action;
        }
    };
    let beside = shown.filter(|_| state.live.is_none());
    let beside = beside.map_or(&[][..], |(i, _)| &state.runs[i].beside);
    if let Some(said) = t.ran_beside(beside) {
        ui.label(RichText::new(said).size(12.0).color(colors.warning));
        ui.add_space(4.0);
    }
    tiles(ui, samples, summary, before, live_wall, t, colors);
    ui.add_space(8.0);
    let end = live_wall
        .or(summary.map(|s| s.wall))
        .unwrap_or_default()
        .as_secs_f32()
        .max(samples.last().map_or(0.0, |s| s.at))
        .max(1.0);
    let over = summary.is_some();
    let width = ui.available_width();
    ui.horizontal_top(|ui| {
        let half = (width - 12.0) / 2.0;
        ui.allocate_ui_with_layout(vec2(half, 128.0), Layout::top_down(Align::Min), |ui| {
            chart(ui, Chart::Cpu, samples, (end, over), t, colors);
        });
        ui.add_space(4.0);
        ui.allocate_ui_with_layout(vec2(half, 128.0), Layout::top_down(Align::Min), |ui| {
            chart(ui, Chart::Memory, samples, (end, over), t, colors);
        });
    });
    ui.add_space(8.0);
    let history_h = if state.runs.len() > 1 { 34.0 } else { 0.0 };
    let height = (ui.available_height() - history_h).max(80.0);
    // As high as that and no more: the line between them would take it all.
    let both = Layout::left_to_right(Align::Min);
    ui.allocate_ui_with_layout(vec2(width, height), both, |ui| {
        ui.allocate_ui_with_layout(
            vec2(width * 0.56, height),
            Layout::top_down(Align::Min),
            |ui| {
                ui.set_min_width(width * 0.56);
                heaviest(ui, summary, end, t, colors);
            },
        );
        ui.separator();
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), height),
            Layout::top_down(Align::Min),
            |ui| output_view(ui, output, t, colors),
        );
    });
    if state.runs.len() > 1 {
        history(ui, state, t, colors);
    }
    action
}

/// What the observatory is for, before the first run.
fn intro(ui: &mut Ui, t: &Strings, colors: &Palette) {
    ui.add_space(40.0);
    ui.vertical_centered(|ui| {
        ui.label(
            RichText::new(vyron_panel::icons::PULSE)
                .size(42.0)
                .color(mix(colors.surface, colors.accent, 0.6)),
        );
        ui.add_space(8.0);
        ui.set_max_width(560.0);
        ui.label(
            RichText::new(t.po_intro)
                .size(13.0)
                .color(colors.text_muted),
        );
        ui.add_space(6.0);
        ui.label(
            RichText::new(fill(t.po_cores, &[&observatory::cores()]))
                .size(11.0)
                .color(colors.text_muted),
        );
    });
}

/// A figure and what it is, with how it changed from the run before.
fn tile(
    ui: &mut Ui,
    width: f32,
    (label, value): (&str, String),
    delta: Option<f64>,
    t: &Strings,
    colors: &Palette,
) -> egui::Response {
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
                ui.horizontal(|ui| {
                    ui.label(RichText::new(value).size(17.0).strong());
                    if let Some(d) = delta {
                        // One run against another proves nothing: no color
                        // says that it is good or bad.
                        let sign = if d < 0.0 { "−" } else { "+" };
                        ui.label(
                            RichText::new(format!("{sign}{:.0} %", d.abs()))
                                .size(11.0)
                                .color(colors.text_muted),
                        )
                        .on_hover_text(t.po_vs_previous);
                    }
                });
            });
        })
        .response
}

#[allow(clippy::too_many_arguments)]
fn tiles(
    ui: &mut Ui,
    samples: &[Sample],
    summary: Option<&Summary>,
    before: Option<&Record>,
    live_wall: Option<Duration>,
    t: &Strings,
    colors: &Palette,
) {
    let now = samples.last().copied().unwrap_or_default();
    let peak = |f: fn(&Sample) -> f32| samples.iter().map(f).fold(0.0, f32::max);
    let delta = |f: fn(&Summary) -> f64| match (summary, before) {
        (Some(s), Some(b)) => change(f(&b.summary), f(s)),
        _ => None,
    };
    // Without a measure, zero would pass for one, and a change from it too.
    let measured = !samples.is_empty();
    let compared = measured && before.is_some_and(|b| !b.samples.is_empty());
    let figure = |value: String| if measured { value } else { "—".to_owned() };
    let changed = |f: fn(&Summary) -> f64| delta(f).filter(|_| compared);
    let why = |tile: egui::Response| {
        if !measured && summary.is_some() {
            tile.on_hover_text(t.po_not_measured);
        }
    };
    let count = 6.0;
    let width = (ui.available_width() - 8.0 * (count - 1.0)) / count;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let wall = live_wall.or(summary.map(|s| s.wall)).unwrap_or_default();
        tile(
            ui,
            width,
            (t.po_wall, duration(t, wall)),
            delta(|s| s.wall.as_secs_f64()),
            t,
            colors,
        );
        let figures = match summary {
            Some(s) => [
                (t.po_cpu_peak, format!("{:.0} %", s.peak_cpu), None),
                (t.po_cpu_average, format!("{:.0} %", s.average_cpu), None),
                (
                    t.po_cpu_time,
                    duration(t, Duration::from_millis(s.cpu_time)),
                    changed(|s| s.cpu_time as f64),
                ),
                (
                    t.po_memory_peak,
                    t.size(s.peak_memory),
                    changed(|s| s.peak_memory as f64),
                ),
                (
                    t.po_disk,
                    format!("{} · {}", t.size(s.read), t.size(s.written)),
                    None,
                ),
            ],
            None => [
                (t.po_cpu_now, format!("{:.0} %", now.cpu), None),
                (t.po_cpu_peak, format!("{:.0} %", peak(|s| s.cpu)), None),
                (t.po_memory_now, t.size(now.memory), None),
                (
                    t.po_memory_peak,
                    t.size(samples.iter().map(|s| s.memory).max().unwrap_or(0)),
                    None,
                ),
                (t.po_processes, now.processes.to_string(), None),
            ],
        };
        for (label, value, delta) in figures {
            why(tile(ui, width, (label, figure(value)), delta, t, colors));
        }
    });
}

#[derive(Clone, Copy, PartialEq)]
enum Chart {
    Cpu,
    Memory,
}

/// The processor or the memory, along the run.
fn chart(
    ui: &mut Ui,
    which: Chart,
    samples: &[Sample],
    // How long the run is, and whether it is over.
    (end, over): (f32, bool),
    t: &Strings,
    colors: &Palette,
) {
    let color = match which {
        Chart::Cpu => cpu_color(colors),
        Chart::Memory => memory_color(colors),
    };
    let value = |s: &Sample| match which {
        Chart::Cpu => s.cpu as f64,
        Chart::Memory => s.memory as f64,
    };
    let peak = samples.iter().map(value).fold(0.0, f64::max);
    // The top of the chart: whole cores for the processor.
    let top = match which {
        Chart::Cpu => ((peak / 100.0).ceil() * 100.0).max(observatory::cores() as f64 * 100.0),
        Chart::Memory => (peak * 1.15).max(1.0),
    };
    let (title, top_label) = match which {
        Chart::Cpu => (t.po_cpu_chart, format!("{top:.0} %")),
        Chart::Memory => (t.po_memory_chart, t.size(top as u64)),
    };
    ui.horizontal(|ui| {
        ui.label(RichText::new("●").size(10.0).color(color));
        ui.label(RichText::new(title).size(11.0).color(colors.text_muted));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(RichText::new(top_label).size(10.0).color(colors.text_muted));
        });
    });
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), 100.0), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 8.0, colors.background);
    let plot = rect.shrink2(vec2(6.0, 8.0));
    for i in 1..4 {
        let y = plot.bottom() - plot.height() * i as f32 / 4.0;
        painter.line_segment(
            [pos2(plot.left(), y), pos2(plot.right(), y)],
            Stroke::new(1.0, mix(colors.background, colors.border, 0.6)),
        );
    }
    let point = |s: &Sample| {
        pos2(
            plot.left() + plot.width() * (s.at / end).clamp(0.0, 1.0),
            plot.bottom() - plot.height() * (value(s) / top).clamp(0.0, 1.0) as f32,
        )
    };
    if samples.len() >= 2 {
        let line: Vec<_> = samples.iter().map(point).collect();
        // The area under the line, as a strip of quads: convex pieces.
        let fill_color = mix(colors.background, color, 0.25);
        for pair in line.windows(2) {
            painter.add(Shape::convex_polygon(
                vec![
                    pair[0],
                    pair[1],
                    pos2(pair[1].x, plot.bottom()),
                    pos2(pair[0].x, plot.bottom()),
                ],
                fill_color,
                Stroke::NONE,
            ));
        }
        painter.add(Shape::line(line, Stroke::new(1.6, color)));
    } else {
        painter.text(
            plot.center(),
            egui::Align2::CENTER_CENTER,
            // Over, no other measure will come.
            if over { t.po_too_short } else { t.po_waiting },
            FontId::proportional(11.0),
            colors.text_muted,
        );
    }
    // The value at the pointer.
    if let Some(at) = response.hover_pos()
        && !samples.is_empty()
    {
        let time = (at.x - plot.left()) / plot.width() * end;
        if let Some(s) = samples
            .iter()
            .min_by(|a, b| (a.at - time).abs().total_cmp(&(b.at - time).abs()))
        {
            let p = point(s);
            painter.line_segment(
                [pos2(p.x, plot.top()), pos2(p.x, plot.bottom())],
                Stroke::new(1.0, colors.text_muted),
            );
            painter.circle_filled(p, 3.5, color);
            let text = match which {
                Chart::Cpu => format!("{:.0} %", s.cpu),
                Chart::Memory => t.size(s.memory),
            };
            response.on_hover_text(fill(
                t.po_at,
                &[
                    &duration(t, Duration::from_secs_f32(s.at)),
                    &text,
                    &s.processes,
                ],
            ));
        }
    }
}

/// The processes that cost the most, and when they ran.
fn heaviest(ui: &mut Ui, summary: Option<&Summary>, end: f32, t: &Strings, colors: &Palette) {
    ui.label(RichText::new(t.po_heaviest).size(12.0).strong());
    let Some(summary) = summary else {
        ui.label(
            RichText::new(t.po_heaviest_after)
                .size(12.0)
                .color(colors.text_muted),
        );
        return;
    };
    // Never measured, a run would have had none at once.
    if summary.peak_processes > 0 {
        ui.label(
            RichText::new(fill(
                t.po_started,
                &[&summary.started, &summary.peak_processes],
            ))
            .size(11.0)
            .color(colors.text_muted),
        );
    }
    ui.add_space(4.0);
    let most = summary.heaviest.first().map_or(1, |p| p.cpu_time.max(1)) as f32;
    let total = summary.cpu_time.max(1) as f32;
    ScrollArea::vertical()
        .id_salt("po-heaviest")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let w = ui.available_width();
            for p in &summary.heaviest {
                Frame::new()
                    .fill(colors.background)
                    .corner_radius(6)
                    .inner_margin(Margin::symmetric(8, 4))
                    .show(ui, |ui| {
                        ui.set_width(w - 16.0);
                        ui.horizontal(|ui| {
                            ui.allocate_ui_with_layout(
                                vec2(w * 0.38, 18.0),
                                Layout::left_to_right(Align::Center),
                                |ui| {
                                    ui.set_min_width(w * 0.38);
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&p.name).monospace().size(12.0),
                                        )
                                        .truncate(),
                                    );
                                    if !p.detail.is_empty() {
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(&p.detail)
                                                    .size(11.0)
                                                    .color(colors.text_muted),
                                            )
                                            .truncate(),
                                        );
                                    }
                                },
                            );
                            // Its share of the processor.
                            let (bar, _) =
                                ui.allocate_exact_size(vec2(w * 0.16, 6.0), Sense::hover());
                            ui.painter().rect_filled(bar, 3.0, colors.surface);
                            let mut full = bar;
                            full.set_width(bar.width() * p.cpu_time as f32 / most);
                            ui.painter().rect_filled(full, 3.0, cpu_color(colors));
                            ui.label(
                                RichText::new(duration(t, Duration::from_millis(p.cpu_time)))
                                    .size(11.0),
                            )
                            .on_hover_text(fill(
                                t.po_share,
                                &[&format!("{:.0}", p.cpu_time as f32 / total * 100.0)],
                            ));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                // When it ran, along the run.
                                let (when, r) =
                                    ui.allocate_exact_size(vec2(w * 0.16, 8.0), Sense::hover());
                                ui.painter().rect_filled(when, 2.0, colors.surface);
                                let x =
                                    |s: f32| when.left() + when.width() * (s / end).clamp(0.0, 1.0);
                                let span = Rect::from_min_max(
                                    pos2(x(p.from), when.top()),
                                    pos2(x(p.to).max(x(p.from) + 2.0), when.bottom()),
                                );
                                ui.painter().rect_filled(
                                    span,
                                    2.0,
                                    mix(colors.surface, colors.accent, 0.7),
                                );
                                r.on_hover_text(fill(
                                    t.po_when,
                                    &[
                                        &duration(t, Duration::from_secs_f32(p.from)),
                                        &duration(t, Duration::from_secs_f32(p.to)),
                                    ],
                                ));
                                ui.label(
                                    RichText::new(t.size(p.peak_memory))
                                        .size(11.0)
                                        .color(memory_color(colors)),
                                );
                            });
                        });
                    });
                ui.add_space(3.0);
            }
        });
}

/// The end of what the command wrote.
fn output_view(ui: &mut Ui, output: &VecDeque<String>, t: &Strings, colors: &Palette) {
    ui.label(RichText::new(t.po_output).size(12.0).strong());
    ui.add_space(4.0);
    Frame::new()
        .fill(colors.background)
        .corner_radius(8)
        .inner_margin(Margin::same(6))
        .show(ui, |ui| {
            ScrollArea::both()
                .id_salt("po-output")
                .auto_shrink([false, false])
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    if output.is_empty() {
                        ui.label(
                            RichText::new(t.po_no_output)
                                .size(11.0)
                                .color(colors.text_muted),
                        );
                    }
                    for line in output {
                        let lower = line.to_ascii_lowercase();
                        let color = if lower.starts_with("error") || lower.contains("failed") {
                            colors.error
                        } else if lower.starts_with("warning") {
                            colors.warning
                        } else {
                            colors.text
                        };
                        ui.add(
                            egui::Label::new(
                                RichText::new(line).monospace().size(11.5).color(color),
                            )
                            .extend(),
                        );
                    }
                });
        });
}

/// The runs of the session, to go back to one.
fn history(ui: &mut Ui, state: &mut ObservatoryState, t: &Strings, colors: &Palette) {
    let shown = state.shown().map(|(i, _)| i);
    ui.add_space(6.0);
    ScrollArea::horizontal()
        .id_salt("po-history")
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(t.po_runs).size(11.0).color(colors.text_muted));
                for (i, r) in state.runs.iter().enumerate().rev() {
                    let (word, color) = status(&r.summary, t, colors);
                    let text = RichText::new(format!(
                        "#{} {} · {}",
                        i + 1,
                        r.command,
                        duration(t, r.summary.wall)
                    ))
                    .size(11.0);
                    let chosen = shown == Some(i) && !state.running();
                    ui.label(RichText::new("●").size(9.0).color(color));
                    let response = ui
                        .selectable_label(chosen, text)
                        .on_hover_text(RichText::new(word).color(color));
                    if response.clicked() {
                        state.shown = Some(i);
                    }
                }
            });
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::{self, Folder, Stage};
    use vyron_panel::fake::Fake;

    /// Whether a line of the output on screen is `line`.
    fn wrote(stage: &Stage<ObservatoryState>, line: &str) -> bool {
        stage.texts().iter().any(|t| t.trim() == line)
    }

    #[test]
    fn a_project_not_trusted_is_not_observed() {
        let folder = Folder::with(&[(
            ".vyron/tasks.toml",
            "[[task]]\nname = \"pack\"\ncommand = \"echo ran> it-ran\"\ngroup = \"build\"\n",
        )]);
        let mut host = Fake::on(&folder.0);
        host.held = vec![folder.0.clone()];
        let mut stage = Stage::<ObservatoryState>::open(host);
        stage.click("Observe");
        assert!(!stage.view().running());
        let t = stage.host().strings();
        assert_eq!(
            stage.host().said,
            [(vyron_core::log::Level::Warn, t.trust_first.to_owned())]
        );
        assert!(!folder.0.join("it-ran").exists());
    }

    #[test]
    fn a_task_is_run_and_each_run_tells_how_it_ended() {
        let folder = Folder::with(&[(
            ".vyron/tasks.toml",
            "[[task]]\nname = \"pack\"\ncommand = \"echo packing && exit 3\"\ngroup = \"build\"\n\n\
             [[task]]\nname = \"greet\"\ncommand = \"echo welcome\"\n",
        )]);
        let mut stage = Stage::<ObservatoryState>::open(Fake::on(&folder.0));
        // The build of the project is offered first.
        stage.assert_shows(&["echo packing && exit 3", "pack", "greet"]);
        stage.click("Observe");
        stage.wait(|p| !p.view.running());
        stage.assert_shows(&["echo packing && exit 3 · failed (code 3)"]);
        assert!(wrote(&stage, "packing"), "{:?}", stage.texts());

        stage.click("greet");
        stage.click("Observe");
        stage.wait(|p| !p.view.running());
        stage.assert_shows(&["echo welcome · succeeded"]);
        assert!(wrote(&stage, "welcome") && !wrote(&stage, "packing"));

        // Back to the first run.
        stage.click("#1 echo packing");
        stage.assert_shows(&["echo packing && exit 3 · failed (code 3)"]);
        assert!(wrote(&stage, "packing") && !wrote(&stage, "welcome"));
    }

    #[test]
    fn nothing_is_observed_in_a_folder_not_trusted() {
        let folder = Folder::with(&[]);
        let mut host = Fake::on(&folder.0);
        host.held = vec![folder.0.clone()];
        let mut stage = Stage::<ObservatoryState>::open(host);
        stage.view().command = "echo welcome".to_owned();
        stage.draw();
        stage.click("Observe");
        assert!(!stage.view().running() && stage.view().runs.is_empty());
        let said = stage.host().said.pop().map(|(_, text)| text);
        assert_eq!(said.as_deref(), Some(stage.host().strings().trust_first));
        // Trusted: it runs.
        stage.host().held.clear();
        stage.click("Observe");
        stage.wait(|p| p.view.runs.len() == 1);
    }

    /// Its thread is gone without a result: nothing runs, and the person is
    /// told, instead of a window that says "running" for ever.
    #[test]
    fn a_run_that_was_lost_is_over_and_said() {
        let folder = Folder::with(&[]);
        let mut stage = Stage::<ObservatoryState>::open(Fake::on(&folder.0));
        stage.view().live = Some(Live {
            command: "make".to_owned(),
            series: None,
            contained: false,
            run: Observed::spawn("vyron-test-lost", &Default::default(), |_| {
                panic!("a bug in the work")
            }),
            samples: Vec::new(),
            output: VecDeque::new(),
            started: Instant::now(),
        });
        stage.wait(|p| !p.view.running());
        let lost = "\u{201c}Performance Observatory\u{201d} stopped unexpectedly.";
        let shown = stage.view().error.clone().unwrap_or_default();
        assert!(shown.starts_with(lost), "{shown}");
        assert_eq!(stage.host().said, [(Level::Error, shown)]);
        // It can start again.
        stage.view().command = "echo again".to_owned();
        stage.draw();
        stage.click("Observe");
        stage.wait(|p| p.view.runs.len() == 1);
        assert_eq!(stage.view().error, None);
    }

    #[test]
    fn a_measure_knows_what_ran_beside_it() {
        let folder = Folder::with(&[]);
        let mut stage = Stage::<ObservatoryState>::open(Fake::on(&folder.0));
        let observe = |stage: &mut Stage<ObservatoryState>, runs: usize| {
            stage.view().command = "echo welcome".to_owned();
            stage.draw();
            stage.click("Observe");
            stage.wait(|p| p.view.runs.len() == runs);
            stage.view().runs[runs - 1].beside.clone()
        };
        let other = stage.host().runs.enter(Who::TestRadar, &folder.0);
        assert_eq!(observe(&mut stage, 1), [Who::TestRadar]);
        assert_eq!(other.beside(), [Who::Observatory]);
        drop(other);
        assert_eq!(observe(&mut stage, 2), []);
    }

    #[test]
    fn a_run_belongs_to_the_project_where_it_started() {
        let (first, second) = (Folder::with(&[]), Folder::with(&[]));
        let mut stage = Stage::<ObservatoryState>::open(Fake::on(&first.0));
        let run = |stage: &mut Stage<ObservatoryState>, command: &str| {
            stage.view().command = command.to_owned();
            stage.draw();
            stage.click("Observe");
        };
        let go_to = |stage: &mut Stage<ObservatoryState>, folder: &Folder| {
            stage.host().root = Some(folder.0.clone());
            stage.wait(|p| {
                p.view.show(&mut p.host);
                true
            });
        };
        run(&mut stage, "echo welcome");
        stage.wait(|p| p.view.runs.len() == 1);
        // Still going when the project changes: it stops there.
        run(
            &mut stage,
            if cfg!(windows) {
                "ping -n 30 127.0.0.1"
            } else {
                "sleep 30"
            },
        );
        assert!(stage.view().running());
        go_to(&mut stage, &second);
        assert!(!stage.view().running());
        assert!(stage.view().runs.is_empty());
        stage.assert_hides(&["echo welcome · succeeded", "welcome"]);
        // Its own runs are compared together, and are there again after.
        run(&mut stage, "echo hello");
        stage.wait(|p| p.view.runs.len() == 1);
        go_to(&mut stage, &first);
        assert_eq!(stage.view().runs.len(), 1);
        stage.assert_shows(&["echo welcome · succeeded"]);
        assert!(!wrote(&stage, "hello"));
    }

    #[test]
    fn what_was_not_measured_is_not_said_to_be_zero() {
        let run = |samples: Vec<Sample>| {
            let process = observatory::Process {
                name: "echo".into(),
                peak_memory: 2 << 20,
                ..Default::default()
            };
            let mut summary =
                observatory::summarize(&samples, vec![(process, 0, 0)], Duration::from_millis(5));
            summary.code = Some(0);
            Record {
                command: "echo hi".into(),
                samples,
                output: VecDeque::new(),
                summary,
                beside: Vec::new(),
                contained: false,
            }
        };
        let measured = Sample {
            at: 0.3,
            cpu: 40.0,
            memory: 3 << 20,
            processes: 1,
            ..Sample::default()
        };
        let view = ObservatoryState {
            open: true,
            runs: vec![run(vec![measured]), run(Vec::new())],
            ..ObservatoryState::default()
        };
        let mut stage = Stage::of(Fake::default(), view);
        let nothing =
            |stage: &Stage<ObservatoryState>| stage.texts().iter().filter(|t| *t == "—").count();
        // All but how long it lasted; nor is it 100 % less than before.
        assert_eq!(nothing(&stage), 5, "{:?}", stage.texts());
        stage.assert_shows(&["5 ms"]);
        stage.assert_hides(&["0 B", "−100 %", "at most 0 at once"]);
        assert!(!stage.texts().iter().any(|t| t == "0 %"));
        // One measure is enough for the figures.
        stage.click("#1 echo hi");
        assert_eq!(nothing(&stage), 0);
        stage.assert_shows(&["40 %", "3.0 MB", "at most 1 at once"]);
    }

    #[test]
    fn a_run_shows_what_it_cost_and_how_it_changed_from_the_one_before() {
        let sample = |at, cpu, mb: u64| Sample {
            at,
            cpu,
            memory: mb << 20,
            processes: 2,
            ..Sample::default()
        };
        let run = |wall, cpu_time: u64, mb: u64| {
            let samples = vec![sample(0.5, 90.0, mb / 2), sample(1.0, 150.0, mb)];
            let process = |name: &str, detail: &str, cpu_time: u64| observatory::Process {
                name: name.into(),
                detail: detail.into(),
                cpu_time,
                peak_memory: mb << 20,
                ..Default::default()
            };
            let processes = vec![
                (process("cc", "zlib.c", cpu_time / 4), 0, 2048),
                (process("rustc", "shop", cpu_time * 3 / 4), 4096, 0),
            ];
            let mut summary =
                observatory::summarize(&samples, processes, Duration::from_millis(wall));
            summary.code = Some(0);
            Record {
                command: "cargo build".into(),
                samples,
                output: VecDeque::from(["Finished".to_owned()]),
                summary,
                beside: Vec::new(),
                contained: false,
            }
        };
        let view = ObservatoryState {
            open: true,
            runs: vec![run(4_000, 8_000, 100), run(5_000, 4_000, 50)],
            ..ObservatoryState::default()
        };
        let mut stage = Stage::of(Fake::default(), view);
        // Slower by a quarter, for half the processor and the memory.
        let after = |stage: &Stage<ObservatoryState>, label: &str| {
            let texts = stage.texts();
            let at = texts.iter().position(|t| t == label).expect("the label");
            texts[at + 1..at + 3].join(" ")
        };
        assert_eq!(after(&stage, "Duration"), "5.0 s +25 %");
        assert_eq!(after(&stage, "Processor time"), "4.0 s −50 %");
        assert_eq!(after(&stage, "Memory, peak"), "50.0 MB −50 %");
        stage.assert_shows(&[
            "150 %",
            "80 %",
            "4.0 KB · 2.0 KB",
            "2 processes started · at most 2 at once",
            "Finished",
        ]);
        // The costliest first.
        let texts = stage.texts();
        let place = |name: &str| texts.iter().position(|t| t == name).expect(name);
        assert!(place("rustc") < place("cc"));
        assert_eq!(
            texts[place("rustc") + 1..place("rustc") + 3],
            ["shop", "3.0 s"]
        );

        // Measured beside something else, it is compared with nothing.
        stage.assert_hides(&["at the same time"]);
        stage.view().runs[1].beside = vec![Who::TestRadar, Who::Agent];
        stage.draw();
        let said = "Something else ran at the same time (Test Radar, Agent)";
        stage.assert_shows(&[said, "5.0 s"]);
        stage.assert_hides(&["+25 %", "−50 %"]);
        stage.view().runs.swap(0, 1);
        stage.draw();
        stage.assert_hides(&[said]);
        assert!(!stage.texts().iter().any(|t| t.starts_with(['+', '−'])));
        stage.view().runs.swap(0, 1);
        stage.view().runs[1].beside.clear();

        // The first run has none before it to compare with.
        stage.click("#1 cargo build");
        stage.assert_shows(&["100 MB", "8.0 s", "200 %"]);
        stage.assert_hides(&["+25 %", "−50 %"]);
    }

    #[test]
    fn closing_gives_the_keyboard_back_to_the_editor() {
        let mut stage = Stage::<ObservatoryState>::open(Fake::default());
        stage.key(egui::Key::Escape, egui::Modifiers::NONE);
        assert!(!stage.view().is_open());
        assert!(stage.closed(), "the window is told");
    }

    #[test]
    fn what_ran_in_the_container_is_not_compared_with_this_computer() {
        let run = |contained| Record {
            command: "make".into(),
            summary: Summary::default(),
            beside: Vec::new(),
            contained,
            samples: Vec::new(),
            output: VecDeque::new(),
        };
        let mut view = ObservatoryState {
            runs: vec![run(false), run(true)],
            ..ObservatoryState::default()
        };
        assert!(view.shown().unwrap().1.is_none());
        view.runs.push(run(true));
        assert!(
            view.shown()
                .unwrap()
                .1
                .is_some_and(|before| before.contained)
        );
    }

    #[test]
    fn a_run_too_short_to_be_measured_no_longer_says_it_measures() {
        let run = |samples: Vec<Sample>| Record {
            command: "echo hi".into(),
            summary: observatory::summarize(&samples, Vec::new(), Duration::from_millis(5)),
            beside: Vec::new(),
            contained: false,
            samples,
            output: VecDeque::new(),
        };
        let view = ObservatoryState {
            open: true,
            runs: vec![run(vec![Sample::default()]), run(Vec::new())],
            ..ObservatoryState::default()
        };
        let mut stage = Stage::of(Fake::default(), view);
        let told = |stage: &Stage<ObservatoryState>| {
            stage.assert_hides(&["Measuring…"]);
            let texts = stage.texts().into_iter();
            texts
                .filter(|t| t == "The run was too short to draw it.")
                .count()
        };
        assert_eq!(told(&stage), 2, "in both charts");
        // One measure does not make a line either.
        stage.click("#1 echo hi");
        assert_eq!(told(&stage), 2);
    }

    #[test]
    fn what_is_observed_ends_with_its_project_and_its_command_stays_with_it() {
        let tasks = |name: &str| {
            format!("[[task]]\nname = \"{name}\"\ncommand = \"echo {name}\"\ngroup = \"build\"\n")
        };
        let first = Folder::with(&[(".vyron/tasks.toml", &tasks("pack"))]);
        let second = Folder::with(&[(".vyron/tasks.toml", &tasks("bake"))]);
        let mut stage = Stage::<ObservatoryState>::open(Fake::on(&first.0));
        stage.click("Observe");
        stage.wait(|p| p.view.runs.len() == 1);
        stage.view().command = stage::ticking().to_owned();
        stage.draw();
        stage.click("Observe");
        stage::ticks(&first.0);
        stage.view().open = false;
        stage.goes_to(Some(&second.0));
        assert!(!stage.view().running());
        stage::ticks_no_more(&first.0);
        // One click would have run the command of the first in the second.
        stage.wait(|p| {
            p.view.show(&mut p.host);
            true
        });
        assert_eq!(stage.view().command, "echo bake");
        assert!(stage.view().runs.is_empty());
        stage.goes_to(Some(&first.0));
        assert_eq!(stage.view().command, stage::ticking());
        assert_eq!(stage.view().runs.len(), 1);
        // The person sees there why it does not run any more, once.
        let why = stage.view().error.clone().unwrap_or_default();
        assert!(why.starts_with("Stopped with its project: "), "{why}");
        stage.goes_to(Some(&second.0));
        stage.goes_to(Some(&first.0));
        assert_eq!(stage.view().error, None);
    }

    /// The person goes to another project for a while: what is measured goes on
    /// in its own, in sight and one click from its end, and is there again.
    #[test]
    fn what_is_measured_goes_on_during_a_visit_to_another_project() {
        let (first, second) = (Folder::with(&[]), Folder::with(&[]));
        let mut stage = Stage::<ObservatoryState>::open(Fake::on(&first.0));
        stage.host().goes_on = true;
        stage.view().command = stage::ticking().to_owned();
        stage.draw();
        stage.click("Observe");
        stage::ticks(&first.0);
        stage.goes_to(Some(&second.0));
        let away = |stage: &mut Stage<ObservatoryState>| stage.view().away(&first.0);
        assert_eq!(away(&mut stage).as_deref(), Some(stage::ticking()));
        assert!(!stage.view().running() && stage.view().runs.is_empty());
        assert_ne!(stage.view().command, stage::ticking());
        stage::ticks_again(&first.0);
        stage.draw();
        let named = format!("{}: Goes on: ", vyron_core::paths::name_of(&first.0));
        stage.assert_shows(&[&named]);
        // Something can be measured here meanwhile, and says it was not alone.
        stage.view().command = "echo hello".to_owned();
        stage.draw();
        stage.click("Observe");
        stage.wait(|p| p.view.runs.len() == 1);
        assert_eq!(stage.view().runs[0].beside, [Who::Observatory]);

        stage.goes_to(Some(&first.0));
        assert!(stage.view().running() && away(&mut stage).is_none());
        stage.assert_hides(&["Goes on: "]);
        stage::ticks_again(&first.0);
        stage.goes_to(Some(&second.0));
        assert_eq!(stage.view().runs.len(), 1);
        stage.click("Stop");
        stage.wait(|p| p.view.away(&first.0).is_none());
        stage::ticks_no_more(&first.0);
        // Its end is that of its own project.
        assert_eq!(stage.view().runs.len(), 1);
        stage.goes_to(Some(&first.0));
        assert!(!stage.view().running());
        assert!(stage.view().runs[0].summary.stopped);
        assert_eq!(stage.view().runs[0].command, stage::ticking());
    }

    #[test]
    fn what_goes_on_ends_when_its_project_is_left_for_long_or_its_folder_goes() {
        let (first, second) = (Folder::with(&[]), Folder::with(&[]));
        for long in [true, false] {
            let mut stage = Stage::<ObservatoryState>::open(Fake::on(&first.0));
            stage.host().goes_on = true;
            stage.view().command = stage::ticking().to_owned();
            stage.draw();
            stage.click("Observe");
            stage::ticks_again(&first.0);
            stage.goes_to(Some(&second.0));
            stage.host().said.clear();
            if long {
                stage.wait(|p| {
                    p.view.poll_away(&mut p.host, Duration::ZERO);
                    p.view.away(&first.0).is_none()
                });
            } else {
                stage.host().runs.stop_in(&first.0);
                stage.wait(|p| p.view.away(&first.0).is_none());
            }
            stage::ticks_no_more(&first.0);
            let said = std::mem::take(&mut stage.host().said);
            stage.goes_to(Some(&first.0));
            let why = stage.view().error.clone();
            assert_eq!(said.len(), usize::from(long), "{said:?}");
            assert_eq!(why, said.first().map(|(_, text)| text.clone()));
            assert!(why.is_none_or(|why| why.contains("You had left its project")));
            assert!(stage.view().runs[0].summary.stopped);
        }
    }

    /// The runs of a state of the code, in milliseconds.
    fn ran(state: &str, times: [u64; NEEDED + 1]) -> impl Iterator<Item = Taken> {
        let state = format!("{state}:{:016x}", vyron_understand::test_radar::fnv(&[]));
        times.into_iter().enumerate().map(move |(at, time)| Taken {
            at: at as i64,
            command: "make".into(),
            state: state.clone(),
            time: time * 1000,
            ..Taken::default()
        })
    }

    fn with_runs(kept: &Folder, folder: &Folder, runs: &[Taken]) -> Stage<ObservatoryState> {
        let project = vyron_panel::fake::project_in(&kept.0, &folder.0);
        let history = speeds::History::of(&kept.0.join("speeds"), &project);
        runs.iter()
            .for_each(|run| history.add(run.clone()).unwrap());
        let host = Fake {
            kept: Some(kept.0.clone()),
            project: Some(vyron_filesystem::projects::Known::at_once(Some(project))),
            ..Fake::on(&folder.0)
        };
        let mut stage = Stage::<ObservatoryState>::open(host);
        stage.view().command = "make".into();
        stage.wait(|p| p.view.reading.is_none());
        stage
    }

    #[test]
    fn what_became_slower_is_said_from_one_session_to_the_next() {
        let (folder, kept) = (Folder::with(&[]), Folder::with(&[]));
        let runs = ran("0123456789ab", [900, 100, 101, 102, 100, 99, 103, 101]);
        let runs = runs.chain(ran(
            "fedcba987654",
            [900, 151, 149, 150, 152, 150, 400, 148],
        ));
        let runs: Vec<Taken> = runs.collect();
        let mut stage = with_runs(&kept, &folder, &runs);
        // Nothing ran in this session: the times are there at once.
        let slower = "fedcba9 takes 49 % more time than 0123456: 150 ms instead of 101 ms.";
        stage.assert_shows(&[slower, "State of the code", "101 ms", "150 ms"]);
        // It is meant: it is not said again, now nor after a restart.
        stage.click("This is meant");
        stage.wait(|p| p.view.writing.is_none());
        let alone = "fedcba9 is measured";
        stage.assert_shows(&[alone]);
        stage.assert_hides(&[slower, "0123456"]);
        let mut stage = with_runs(&kept, &folder, &[]);
        stage.assert_shows(&[alone]);
        // Another command says nothing of this one.
        stage.view().command = "make all".into();
        stage.draw();
        stage.assert_hides(&[alone, "State of the code"]);
        stage.view().command = "make".into();
        stage.draw();
        // Forgotten, for good.
        stage.click("Forget the history");
        stage.click("Sure? Click again");
        stage.wait(|p| p.view.writing.is_none());
        stage.assert_hides(&[alone, "State of the code"]);
        with_runs(&kept, &folder, &[]).assert_hides(&[alone]);
    }

    #[test]
    fn a_state_that_ran_too_little_or_as_before_raises_no_alarm() {
        let (folder, kept) = (Folder::with(&[]), Folder::with(&[]));
        let runs = ran("0123456789ab", [900, 100, 101, 102, 100, 99, 103, 101]);
        let slow = ran("fedcba987654", [900, 151, 149, 150, 152, 150, 400, 148]);
        let runs: Vec<Taken> = runs.chain(slow.take(4)).collect();
        let stage = with_runs(&kept, &folder, &runs);
        stage.assert_shows(&[
            "whether fedcba9 made the command slower",
            "still to be made: 4.",
        ]);
        stage.assert_hides(&["more time", "This is meant"]);
        let kept = Folder::with(&[]);
        let runs = ran("0123456789ab", [900, 100, 101, 102, 100, 99, 103, 101]);
        let same = ran("fedcba987654", [90, 104, 101, 103, 300, 99, 105, 102]);
        let runs: Vec<Taken> = runs.chain(same).collect();
        let stage = with_runs(&kept, &folder, &runs);
        stage.assert_shows(&["fedcba9 is neither slower nor faster than 0123456"]);
        stage.assert_hides(&["This is meant"]);
    }

    /// The whole of it, with a repository and a program that sleeps more.
    #[cfg(unix)]
    #[test]
    fn a_slowdown_put_in_the_code_is_found() {
        let (folder, kept) = (
            Folder::with(&[("work.sh", "sleep 0.05\n")]),
            Folder::with(&[]),
        );
        let git = |args: &[&str]| {
            let mut git = vyron_git::command(&folder.0).unwrap();
            let who = [
                "-c",
                "user.name=Nora Petit",
                "-c",
                "user.email=nora@example.com",
            ];
            let done = git.args(who).args(args).output().unwrap();
            assert!(done.status.success(), "{done:?}");
        };
        git(&["init", "-q"]);
        git(&["add", "."]);
        git(&["commit", "-q", "-m", "Work well"]);
        let mut stage = with_runs(&kept, &folder, &[]);
        stage.view().command = "sh work.sh".into();
        let measure = |stage: &mut Stage<ObservatoryState>, runs: usize| {
            stage.draw();
            stage.click("Measure 8 times");
            stage.wait(|p| p.view.runs.len() == runs && !p.view.running());
        };
        measure(&mut stage, 8);
        stage.assert_shows(&["(Work well) is measured"]);
        std::fs::write(folder.0.join("work.sh"), "sleep 0.15\n").unwrap();
        stage.host().said.clear();
        measure(&mut stage, 16);
        stage.assert_shows(&["(Work well) and your changes takes", "This is meant"]);
        // Said once, at the end.
        let said = std::mem::take(&mut stage.host().said);
        assert_eq!(said.len(), 1, "{said:?}");
        assert!(said[0].1.starts_with("sh work.sh: "), "{said:?}");
        stage.click("As the code changes");
        stage.assert_shows(&["State of the code"]);
        // One that fails ends its series.
        std::fs::write(folder.0.join("work.sh"), "exit 3\n").unwrap();
        measure(&mut stage, 17);
        assert_eq!(stage.view().taken.len(), 16);
    }
}
