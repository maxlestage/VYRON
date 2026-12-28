//! Where a command that is being written will run. What finds the commands of
//! a project (its tasks, its tests) looks at its files here; the shell that
//! reads the command, and the programs it names, may be those of its
//! container.

use super::Room;
use std::cell::RefCell;
use std::path::Path;
use std::sync::Arc;

thread_local! {
    static THERE: RefCell<Option<Arc<dyn Room>>> = const { RefCell::new(None) };
}

/// Puts back what was there, whatever happens in between.
struct Before(Option<Arc<dyn Room>>);

impl Drop for Before {
    fn drop(&mut self) {
        THERE.replace(self.0.take());
    }
}

/// Does `write` for this place: all the commands it makes are to run there,
/// or on this computer when there is none. For this thread alone.
pub fn written_for<T>(room: Option<Arc<dyn Room>>, write: impl FnOnce() -> T) -> T {
    let _before = Before(THERE.replace(room));
    write()
}

/// The place the commands are written for; none for this computer.
pub(crate) fn there() -> Option<Arc<dyn Room>> {
    THERE.with_borrow(Clone::clone)
}

/// Whether the commands are written for another place than this computer.
pub fn is_for_elsewhere() -> bool {
    THERE.with_borrow(Option::is_some)
}

/// Whether they are for the shells of Windows. The containers of a project
/// are of Linux, whatever this computer is.
pub fn is_for_windows() -> bool {
    cfg!(windows) && !is_for_elsewhere()
}

/// The name a file or a folder of here has in these commands.
pub fn named(path: &Path) -> String {
    let there = there().and_then(|room| room.there(path));
    there.unwrap_or_else(|| path.to_string_lossy().into_owned())
}
