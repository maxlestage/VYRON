//! A command of the project measured in the background, for Performance
//! Observatory and Build Flow.

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_core::paths::name_of;
use vyron_core::process::{Place, Who};
use vyron_panel::look::Palette;
use vyron_panel::task::{Repaint, Task, Worker};
use vyron_understand::observatory::{self, Event, Summary, duration};

/// How often what a command says is given to the window: drawing it at each
/// line would be measured with it.
const EVERY: Duration = Duration::from_millis(100);

/// A command going on: what it says, by handfuls, then how it went and who
/// ran something meanwhile, or why it did not run. Let go of, it is stopped.
pub(crate) type Measured = Task<Figures, Vec<Event>>;

/// What it gives at its end: the figures, and what ran beside it; or why there
/// is none.
pub(crate) type Figures = Result<(Summary, Vec<Who>), String>;

/// Runs a command under watch. Those that call it have asked the person just
/// before, and let go of it when the folder is left. `place` is its own among
/// what runs.
pub(crate) fn measure(command: &str, root: &Path, repaint: &Repaint, place: Place) -> Measured {
    let (command, root) = (command.to_owned(), root.to_path_buf());
    Task::spawn("vyron-observe", repaint, move |w| {
        watched(&command, &root, &place, w)
    })
}

/// The same, on the thread of `w`.
pub(crate) fn watched(
    command: &str,
    root: &Path,
    place: &Place,
    w: &Worker<Vec<Event>>,
) -> Figures {
    let mut events = Vec::new();
    let mut given = Instant::now();
    let mut say = |event| {
        if place.told_to_stop() {
            w.stop_flag().store(true, Ordering::Relaxed);
        }
        events.push(event);
        if given.elapsed() >= EVERY {
            w.send(std::mem::take(&mut events));
            given = Instant::now();
        }
    };
    let done = observatory::observe(command, root, &|| true, w.stop_flag(), &mut say);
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
