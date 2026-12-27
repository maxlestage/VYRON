//! A command of the project measured in the background, for Performance
//! Observatory and Build Flow.

use std::path::Path;
use std::time::{Duration, Instant};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_core::process::{Place, Who};
use vyron_panel::task::{Repaint, Task};
use vyron_understand::observatory::{self, Event, Summary, duration};

/// How often what a command says is given to the window: drawing it at each
/// line would be measured with it.
const EVERY: Duration = Duration::from_millis(100);

/// A command going on: what it says, by handfuls, then how it went and who
/// ran something meanwhile, or why it did not run. Let go of, it is stopped.
pub(crate) type Measured = Task<Result<(Summary, Vec<Who>), String>, Vec<Event>>;

/// Runs a command under watch. Those that call it have asked the person just
/// before, and let go of it when the folder is left. `place` is its own among
/// what runs.
pub(crate) fn measure(command: &str, root: &Path, repaint: &Repaint, place: Place) -> Measured {
    let (command, root) = (command.to_owned(), root.to_path_buf());
    Task::spawn("vyron-observe", repaint, move |w| {
        let mut events = Vec::new();
        let mut given = Instant::now();
        let mut say = |event| {
            events.push(event);
            if given.elapsed() >= EVERY {
                w.send(std::mem::take(&mut events));
                given = Instant::now();
            }
        };
        let done = observatory::observe(&command, &root, &|| true, w.stop_flag(), &mut say);
        w.send(events);
        done.map(|summary| (summary, place.beside()))
    })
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
