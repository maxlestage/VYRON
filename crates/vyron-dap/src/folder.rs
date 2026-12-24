//! A folder of VYRON for one session, that only the person can enter, and
//! that goes with the session.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// How the names of these folders start.
const NAME: &str = "vyron-debug-";

/// The file in it that its VYRON keeps locked: the system lets it go with
/// that VYRON, however it ends.
const LOCK: &str = ".vyron-lock";

/// How long a folder without that file may stay.
const OLD: Duration = Duration::from_secs(24 * 3600);

/// How long a folder may take to be locked by the VYRON that makes it.
const YOUNG: Duration = Duration::from_secs(5);

/// The folders whose session is over, that could not be removed yet.
static LEFT: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

fn left() -> MutexGuard<'static, Vec<PathBuf>> {
    LEFT.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The folder; it is removed when this is dropped.
#[derive(Debug)]
pub struct Folder {
    path: PathBuf,
    /// Held as long as the folder is of use; none on a disk without locks.
    lock: Option<File>,
}

/// There are never two of the same path.
impl PartialEq for Folder {
    fn eq(&self, other: &Folder) -> bool {
        self.path == other.path
    }
}

impl Eq for Folder {}

/// Makes a folder that was not there, closed to the other people of the
/// computer.
#[cfg(unix)]
fn make(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    std::fs::DirBuilder::new().mode(0o700).create(path)
}

/// Makes a folder that was not there: on Windows, the temporary files are
/// already in the folder of the person.
#[cfg(not(unix))]
fn make(path: &Path) -> std::io::Result<()> {
    std::fs::create_dir(path)
}

impl Folder {
    /// Makes one, and removes those left by a VYRON stopped short.
    pub fn new() -> std::io::Result<Folder> {
        Folder::new_in(&std::env::temp_dir())
    }

    /// The same, in a folder for temporary files.
    pub(crate) fn new_in(top: &Path) -> std::io::Result<Folder> {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        remove_old(top);
        // A name already taken may be a trap: another one is tried.
        for _ in 0..100 {
            let number = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = top.join(format!("{NAME}{}-{number}", std::process::id()));
            match make(&path) {
                Ok(()) => {
                    let lock = File::create_new(path.join(LOCK)).ok();
                    let lock = lock.filter(|file| file.try_lock().is_ok());
                    return Ok(Folder { path, lock });
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e),
            }
        }
        Err(std::io::ErrorKind::AlreadyExists.into())
    }

    /// Where it is.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        // Windows does not remove a file that is open.
        self.lock = None;
        if gone(&self.path) {
            return;
        }
        // Windows keeps a program that still runs: the debugger stops it.
        left().push(std::mem::take(&mut self.path));
        let _ = std::thread::Builder::new()
            .name("vyron-dap-clean".into())
            .spawn(|| {
                for _ in 0..40 {
                    std::thread::sleep(Duration::from_millis(250));
                    if none_left() {
                        return;
                    }
                }
            });
    }
}

/// Removes the folders still there; whether none is left.
fn none_left() -> bool {
    let mut left = left();
    left.retain(|path| !gone(path));
    left.is_empty()
}

/// VYRON closes, and the thread that would remove the last folders ends with
/// it: waits until they are gone, at most `most`. Nothing to wait for but on
/// Windows, while a program debugged is being stopped.
pub fn finish(most: Duration) {
    let until = Instant::now() + most;
    while !none_left() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Removes a folder; whether it is no longer there.
fn gone(path: &Path) -> bool {
    match std::fs::remove_dir_all(path) {
        Ok(()) => true,
        Err(e) => e.kind() == std::io::ErrorKind::NotFound,
    }
}

/// Whether the VYRON that made a folder is gone; none when nothing says it.
fn is_left(folder: &Path) -> Option<bool> {
    let lock = folder.join(LOCK);
    // A file, and nothing that would have VYRON wait.
    if !std::fs::symlink_metadata(&lock).ok()?.is_file() {
        return None;
    }
    match File::open(&lock).ok()?.try_lock() {
        Ok(()) => Some(true),
        Err(std::fs::TryLockError::WouldBlock) => Some(false),
        Err(std::fs::TryLockError::Error(_)) => None,
    }
}

/// Removes the folders of the VYRONs that are gone: one that was stopped
/// short could not. When nothing says that it is gone, a day is waited for.
fn remove_old(top: &Path) {
    let entries = std::fs::read_dir(top).into_iter().flatten().flatten();
    for entry in entries {
        let named = entry
            .file_name()
            .to_str()
            .is_some_and(|name| name.starts_with(NAME));
        // Of the folder itself: a link leads to something else.
        let since = |entry: &std::fs::DirEntry| {
            let about = entry.metadata().ok().filter(|m| m.is_dir())?;
            about.modified().ok()?.elapsed().ok()
        };
        let Some(since) = since(&entry).filter(|_| named) else {
            continue;
        };
        let path = entry.path();
        if since > YOUNG && is_left(&path).unwrap_or(since > OLD) {
            let _ = std::fs::remove_dir_all(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_is_for_the_person_alone_and_goes_with_its_session() {
        let (one, two) = (Folder::new().unwrap(), Folder::new().unwrap());
        assert_ne!(one, two);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(one.path()).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o700);
        }
        let path = one.path().to_path_buf();
        std::fs::write(path.join("shop"), "").unwrap();
        drop(one);
        assert!(!path.exists());
        assert!(two.path().is_dir());
    }

    #[test]
    fn only_the_old_folders_of_vyron_are_removed() {
        let top = Folder::new().unwrap();
        let made = |name: &str, age: Duration| {
            let path = top.path().join(name);
            std::fs::create_dir(&path).unwrap();
            // Windows only dates a folder opened in a way of its own.
            #[cfg(unix)]
            {
                let folder = std::fs::File::open(&path).unwrap();
                let at = std::time::SystemTime::now() - age;
                folder.set_modified(at).unwrap();
            }
            #[cfg(not(unix))]
            let _ = age;
            path
        };
        let day = Duration::from_secs(48 * 3600);
        let old = made("vyron-debug-12-0", day);
        let new = made("vyron-debug-13-0", Duration::ZERO);
        let other = made("shop", day);
        // Those of a VYRON that is there, for as long as it is, and of one
        // that is not any more.
        let locked = |name: &str, age: Duration| {
            let path = made(name, age);
            let lock = File::create(path.join(LOCK)).unwrap();
            #[cfg(unix)]
            let folder = File::open(&path).unwrap();
            #[cfg(unix)]
            folder
                .set_modified(std::time::SystemTime::now() - age)
                .unwrap();
            (path, lock)
        };
        let (used, lock) = locked("vyron-debug-14-0", day);
        lock.try_lock().unwrap();
        let minute = Duration::from_secs(60);
        let (left, _) = locked("vyron-debug-15-0", minute);
        let (starting, _) = locked("vyron-debug-16-0", Duration::ZERO);
        remove_old(top.path());
        assert_eq!(old.exists(), !cfg!(unix));
        assert!(new.exists() && other.exists());
        assert!(used.exists() && starting.exists());
        assert_eq!(left.exists(), !cfg!(unix));
    }

    /// Of a VYRON that is there: another one does not take it away.
    #[test]
    fn a_folder_in_use_says_so() {
        let folder = Folder::new().unwrap();
        assert_eq!(is_left(folder.path()), Some(false));
        let other = std::env::temp_dir();
        assert_eq!(is_left(&other), None);
    }

    /// What cannot be removed yet, as a program that runs on Windows, is
    /// waited for as VYRON closes, but not for ever.
    #[test]
    fn the_last_folders_go_before_vyron() {
        let top = Folder::new().unwrap();
        // A file is no folder: it cannot be removed as one.
        let kept = top.path().join("shop");
        std::fs::write(&kept, "").unwrap();
        drop(Folder {
            path: kept.clone(),
            lock: None,
        });
        let start = Instant::now();
        finish(Duration::from_millis(100));
        assert!(start.elapsed() >= Duration::from_millis(100));
        assert!(left().contains(&kept));
        let stopped = kept.clone();
        let program = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            std::fs::remove_file(stopped).unwrap();
        });
        finish(Duration::from_secs(20));
        assert!(!left().contains(&kept) && !kept.exists());
        assert!(start.elapsed() < Duration::from_secs(10));
        program.join().unwrap();
    }

    /// The same with a program that runs, which Windows keeps.
    #[cfg(windows)]
    #[test]
    fn a_program_that_still_runs_goes_before_vyron() {
        let folder = Folder::new().unwrap();
        let path = folder.path().to_path_buf();
        let program = path.join("shop.exe");
        let system = std::env::var_os("SystemRoot").unwrap();
        std::fs::copy(Path::new(&system).join("System32/ping.exe"), &program).unwrap();
        let mut runs = std::process::Command::new(&program)
            .args(["-n", "3", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        drop(folder);
        assert!(program.exists());
        finish(Duration::from_secs(30));
        assert!(!path.exists());
        runs.wait().unwrap();
    }
}
