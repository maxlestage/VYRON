//! A copy goes from this computer: nothing changes there. Never while it
//! holds what is only here, nor while a window has it open.

use super::{COPY, Copy, Mirror, Trouble, now};
use std::borrow::Cow;
use std::fs::File;
use std::io;
use std::path::Path;
use std::time::Duration;
use vyron_platform_core::ProjectId;

/// The lock of the windows that have the copy open.
const OPEN: &str = "open";
/// How the name of a copy begins while it goes away.
pub(super) const GOING: &str = ".going-";

/// A window has the copy open, until this is dropped.
#[derive(Debug)]
pub struct Inside(#[allow(dead_code)] File);

fn lock_of(dir: &Path) -> io::Result<File> {
    let mut options = File::options();
    options.create(true).truncate(false).write(true);
    options.open(dir.join(OPEN))
}

impl Mirror {
    /// Tells the other windows that this one has it open.
    pub fn enter(&self) -> io::Result<Inside> {
        let file = lock_of(&self.dir)?;
        file.try_lock_shared()?;
        Ok(Inside(file))
    }
}

/// Takes a copy away from `shelf`. [`Trouble::Waits`] when something in it was
/// not sent, unless `all_the_same`; [`Trouble::Busy`] when a window has it.
pub fn forget(shelf: &Path, copy: &Copy, all_the_same: bool) -> Result<(), Trouble> {
    let shelf = shelf.canonicalize()?;
    let dir = copy.folder.parent().and_then(Path::parent);
    // Nothing else than a copy is ever deleted.
    let dir = dir.filter(|dir| dir.parent() == Some(&shelf) && dir.join(COPY).is_file());
    let dir = dir.ok_or(Trouble::Other)?;
    fn same(name: &str) -> Cow<'_, str> {
        Cow::Borrowed(name)
    }
    let mirror = Mirror::again(copy, same).ok_or(Trouble::Other)?;
    let open = lock_of(dir)?;
    open.try_lock().map_err(|e| match e {
        std::fs::TryLockError::WouldBlock => Trouble::Busy,
        std::fs::TryLockError::Error(e) => Trouble::Here(e),
    })?;
    let sending = mirror.sending()?;
    // A save may not have been noted.
    let waits = mirror.gather()?;
    if waits > 0 && !all_the_same {
        return Err(Trouble::Waits(waits));
    }
    // Windows renames no folder that holds an open file.
    drop((open, sending));
    let going = shelf.join(format!("{GOING}{}", ProjectId::random()?));
    std::fs::rename(dir, &going)?;
    std::fs::remove_dir_all(&going)?;
    Ok(())
}

/// Takes away the copies that were not opened for `unused`, and what a stop
/// left of those that were going. `keeps` says which ones stay all the same.
/// Gives those that went.
pub fn forget_old(shelf: &Path, unused: Duration, keeps: impl Fn(&Copy) -> bool) -> Vec<Copy> {
    let dirs = std::fs::read_dir(shelf).into_iter().flatten().flatten();
    for dir in dirs {
        if dir.file_name().to_string_lossy().starts_with(GOING) {
            let _ = std::fs::remove_dir_all(dir.path());
        }
    }
    let before = now().saturating_sub(unused.as_secs());
    let mut gone = Vec::new();
    for copy in super::copies(shelf) {
        // One whose clock was ahead waits for its time.
        if copy.opened < before && copy.waiting == 0 && !keeps(&copy) {
            match forget(shelf, &copy, false) {
                Ok(()) => gone.push(copy),
                Err(trouble) => tracing::warn!("a copy stays here: {trouble:?}"),
            }
        }
    }
    gone
}
