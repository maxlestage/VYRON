//! A command of the project measured in the background, for Performance
//! Observatory and Build Flow.

use std::path::Path;
use std::time::{Duration, Instant};
use vyron_panel::task::{Repaint, Task};
use vyron_understand::observatory::{self, Event, Summary};

/// How often what a command says is given to the window: drawing it at each
/// line would be measured with it.
const EVERY: Duration = Duration::from_millis(100);

/// A command going on: what it says, by handfuls, then how it went or why it
/// did not run. Let go of, it is stopped.
pub(crate) type Measured = Task<Result<Summary, String>, Vec<Event>>;

/// Runs a command under watch. Those that call it have asked the person just
/// before, and let go of it when the folder is left.
pub(crate) fn measure(command: &str, root: &Path, repaint: &Repaint) -> Measured {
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
        done
    })
}
