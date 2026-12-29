//! A command of the project measured in the background, for Performance
//! Observatory and Build Flow.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_core::paths::name_of;
use vyron_core::process::{Place, Room, Who};
use vyron_panel::host::Host;
use vyron_panel::look::Palette;
use vyron_panel::task::{Repaint, Task, Worker};
use vyron_platform_core::TaskId;
use vyron_understand::build_flow::{self, Report};
use vyron_understand::observatory::{self, Event, Summary, duration};

/// How often what a command says is given to the window: drawing it at each
/// line would be measured with it.
const EVERY: Duration = Duration::from_millis(100);

/// What a command gives at its end: the figures, and what ran beside it; or
/// why there is none.
pub(crate) type Figures = Result<(Summary, Vec<Who>), String>;

/// The container the commands of the project run in, when it was joined.
pub(crate) fn room_of(host: &dyn Host, root: Option<&Path>) -> Option<Arc<dyn Room>> {
    host.rooms().and_then(|rooms| rooms.room(root?))
}

/// How a build went, and its report when this computer did not see it.
pub(crate) type Built = (Figures, Option<Report>);

/// A build going on; let go of, it is stopped.
pub(crate) type Measured = Task<Built, Vec<Event>>;

/// Runs a build under watch, in `room` when there is one: see [`watched`].
pub(crate) fn measure(
    command: &str,
    root: &Path,
    room: Option<Arc<dyn Room>>,
    repaint: &Repaint,
    place: Place,
) -> Measured {
    let (command, root) = (command.to_owned(), root.to_path_buf());
    Task::spawn("vyron-build-flow", repaint, move |w| {
        let mut saved = None;
        let mut heard = |line: &str| saved = build_flow::saved_to(line).or(saved.take());
        let there = room.clone();
        let figures = watched(&command, &root, there, &place, w, &mut heard);
        let report = room.zip(saved);
        let report = report.and_then(|(room, path)| brought(room.as_ref(), &path));
        (figures, report)
    })
}

/// The report a build wrote in the container, out of the project.
fn brought(room: &dyn Room, path: &Path) -> Option<Report> {
    if path.is_file() {
        return None;
    }
    let name = format!("vyron-timings-{}.html", TaskId::random().ok()?);
    let here = std::env::temp_dir().join(name);
    let copied = room.copy(path.to_str()?, &here);
    let report = copied.ok().and_then(|()| build_flow::load(&here).ok());
    let _ = std::fs::remove_file(here);
    report
}

/// Runs a command under watch on the thread of `w`, in `room` when there is
/// one. Those that call it have asked the person just before, and let go of it
/// when the folder is left. `place` is its own among what runs; `heard` hears
/// each line it writes.
pub(crate) fn watched(
    command: &str,
    root: &Path,
    room: Option<Arc<dyn Room>>,
    place: &Place,
    w: &Worker<Vec<Event>>,
    heard: &mut dyn FnMut(&str),
) -> Figures {
    let mut events = Vec::new();
    let mut given = Instant::now();
    let mut say = |event| {
        if place.told_to_stop() {
            w.stop_flag().store(true, Ordering::Relaxed);
        }
        if let Event::Output(line) = &event {
            heard(line);
        }
        events.push(event);
        if given.elapsed() >= EVERY {
            w.send(std::mem::take(&mut events));
            given = Instant::now();
        }
    };
    let done = observatory::observe(command, root, room, &|| true, w.stop_flag(), &mut say);
    w.send(events);
    done.map(|summary| (summary, place.beside()))
}

/// How long a command goes on once its project is left: one that never ends, a
/// server, would hold its folder and this computer for ever.
pub(crate) const AWAY: Duration = Duration::from_secs(30 * 60);

/// A command that goes on for a project left.
pub(crate) struct Away<'a, T = Figures, P = Vec<Event>> {
    pub(crate) project: &'a PathBuf,
    pub(crate) command: &'a str,
    pub(crate) run: &'a Task<T, P>,
    pub(crate) since: Instant,
}

impl<T, P> Away<'_, T, P> {
    /// Stops it when its project was left for `most`; what to say then, once.
    pub(crate) fn too_long(&self, most: Duration, t: &Strings) -> Option<(Level, String)> {
        if self.since.elapsed() < most || self.run.stopping() {
            return None;
        }
        self.run.stop();
        let minutes = most.as_secs() / 60;
        let text = fill(t.stopped_away, &[&self.command, &minutes]);
        Some((
            Level::Warn,
            fill(t.in_project, &[&name_of(self.project), &text]),
        ))
    }
}

/// What goes on in the projects left, each with what stops it: a program that
/// runs is never out of sight.
pub(crate) fn away<'a, T: 'a, P: 'a>(
    ui: &mut egui::Ui,
    all: impl Iterator<Item = Away<'a, T, P>>,
    t: &Strings,
    colors: &Palette,
) {
    let mut all: Vec<_> = all.collect();
    all.sort_by_key(|away| away.since);
    for away in all {
        ui.horizontal(|ui| {
            let said = fill(t.goes_on, &[&away.command]);
            let said = fill(t.in_project, &[&name_of(away.project), &said]);
            let stop = ui.add_enabled(!away.run.stopping(), egui::Button::new(t.po_stop).small());
            if stop.clicked() {
                away.run.stop();
            }
            let said = egui::RichText::new(said)
                .size(12.0)
                .color(colors.text_muted);
            ui.add(egui::Label::new(said).truncate());
        });
        ui.add_space(4.0);
    }
}

/// How a command measured ended, for the status bar. None when the person
/// stopped it: they know.
pub(crate) fn said(command: &str, summary: &Summary, t: &Strings) -> Option<(Level, String)> {
    let took = duration(t, summary.wall);
    if summary.stopped {
        None
    } else if summary.ok() {
        Some((Level::Info, fill(t.run_done, &[&command, &took])))
    } else {
        let code = summary
            .code
            .map_or_else(|| "?".to_owned(), |c| c.to_string());
        let failed = fill(t.run_failed, &[&command, &code, &took]);
        Some((Level::Warn, failed))
    }
}
