//! The file of what is turned off, kept twice with the same words: whatever
//! moment the computer stops, one of the two is whole, and an extension that
//! was turned off does not come back on.
//!
//! It follows `vyron_core::safe_file`, on which this crate does not depend.

use std::fs::{File, TryLockError};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// How long another window has to finish writing the file.
const LOCKED: Duration = Duration::from_millis(200);
/// The most damaged files kept.
const DAMAGED: usize = 3;

/// What was found.
pub(crate) enum Found<T> {
    /// No file yet.
    Missing,
    /// The file.
    Good(T),
    /// The other copy: the file was damaged or gone.
    Previous(T),
    /// Neither can be read; the file was set aside.
    Damaged,
    /// A newer VYRON wrote it: it is not to be written over.
    Newer,
    /// It cannot be read, or not moved: it is not to be written over.
    Unreadable(io::Error),
}

/// The last version of the file this VYRON reads. It writes none: a number is
/// for the day an older one would misread the file.
const VERSION: i64 = 1;

fn beside(path: &Path, ending: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".");
    name.push(ending);
    PathBuf::from(name)
}

/// Whether the bytes are cut: its copy goes on where the file stops.
fn is_cut(bytes: &[u8], copy: &[u8]) -> bool {
    bytes.is_empty() || (copy != bytes && copy.starts_with(bytes))
}

/// Whether a newer VYRON wrote the file, or its copy when it is damaged.
/// Moves nothing.
pub(crate) fn is_newer(path: &Path) -> bool {
    let says = |bytes: &[u8]| {
        let table: toml::Table = toml::from_slice(bytes).ok()?;
        let version = table.get("version").and_then(toml::Value::as_integer);
        Some(version.is_some_and(|v| v > VERSION))
    };
    let copy = std::fs::read(beside(path, "previous")).unwrap_or_default();
    let there = std::fs::read(path).unwrap_or_default();
    let there = Some(there).filter(|bytes| !is_cut(bytes, &copy));
    let there = there.and_then(|bytes| says(&bytes));
    there.or_else(|| says(&copy)).unwrap_or(false)
}

/// Reads the file, or else its copy. A damaged one is given another name.
pub(crate) fn read<T>(path: &Path, parse: impl Fn(&[u8]) -> Option<T>) -> Found<T> {
    if is_newer(path) {
        return Found::Newer;
    }
    let copy = std::fs::read(beside(path, "previous")).unwrap_or_default();
    let before = || parse(&copy).filter(|_| !copy.is_empty());
    let bytes = match std::fs::read(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            return before().map_or(Found::Missing, Found::Previous);
        }
        Err(e) => return Found::Unreadable(e),
        Ok(bytes) => bytes,
    };
    // Cut at the end of a line, it still reads: its copy says it is cut.
    let whole = !is_cut(&bytes, &copy);
    if let Some(value) = parse(&bytes).filter(|_| whole) {
        return Found::Good(value);
    }
    let aside = set_aside(path);
    match (before(), aside) {
        (Some(value), _) => Found::Previous(value),
        (None, Ok(())) => Found::Damaged,
        (None, Err(e)) => Found::Unreadable(e),
    }
}

/// Gives a damaged file another name; the last ones are kept.
fn set_aside(path: &Path) -> io::Result<()> {
    let start = beside(path, "damaged-").as_os_str().to_owned();
    let number = |file: &Path| -> Option<u128> {
        let name = file.as_os_str().to_str()?;
        name.strip_prefix(start.to_str()?)?.parse().ok()
    };
    let folder = std::fs::read_dir(path.parent().unwrap_or(Path::new(".")))?;
    let mut old: Vec<(u128, PathBuf)> = folder
        .flatten()
        .filter_map(|e| Some((number(&e.path())?, e.path())))
        .collect();
    old.sort();
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let now = now.map_or(0, |d| d.as_millis());
    let at = old.last().map_or(now, |(last, _)| now.max(last + 1));
    std::fs::rename(path, beside(path, &format!("damaged-{at}")))?;
    let extra = (old.len() + 1).saturating_sub(DAMAGED);
    for (_, file) in old.iter().take(extra) {
        let _ = std::fs::remove_file(file);
    }
    Ok(())
}

/// Writes the file and its copy: both new ones are on the disk before the
/// first takes its place, the copy first.
pub(crate) fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let copy = beside(path, "previous");
    let files = [
        (beside(path, "previous.new"), &*copy),
        (beside(path, "new"), path),
    ];
    let written = (|| {
        for (new, _) in &files {
            let mut file = File::create(new)?;
            file.write_all(bytes)?;
            file.sync_all()?;
        }
        files.iter().try_for_each(|(new, to)| rename(new, to))
    })();
    if written.is_err() {
        for (new, _) in &files {
            let _ = std::fs::remove_file(new);
        }
    }
    written
}

/// Renames, with a little patience on Windows, where another program can
/// hold a file for a moment.
pub(crate) fn rename(from: &Path, to: &Path) -> io::Result<()> {
    let mut left = if cfg!(windows) { 4 } else { 0 };
    loop {
        match std::fs::rename(from, to) {
            Err(_) if left > 0 => left -= 1,
            done => return done,
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The lock of the file, which another window may change too.
pub(crate) struct Held(File);

impl Held {
    /// Takes it; none when another window keeps it too long.
    pub(crate) fn lock(path: &Path) -> Option<Held> {
        let file = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(path.with_extension("lock"))
            .ok()?;
        let start = Instant::now();
        loop {
            match file.try_lock() {
                Ok(()) => return Some(Held(file)),
                Err(TryLockError::WouldBlock) if start.elapsed() < LOCKED => {
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(_) => return None,
            }
        }
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}
