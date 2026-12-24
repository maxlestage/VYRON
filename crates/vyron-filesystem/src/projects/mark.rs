//! The mark the disk gives a folder: the same once the folder is renamed or
//! moved, another one for its copy, its clone, or the folder made in its
//! place.
//!
//! On Unix it is the number of the folder with the date it was made. Neither
//! is enough: the number of a folder deleted is given to the next one, and a
//! copy can keep the date. On Windows the number cannot be read yet: the date
//! serves alone, where it is precise.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// What tells a folder from the others.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Mark {
    /// Its number on the disk; none on Windows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) file: Option<u64>,
    /// When it was made, in nanoseconds since 1970, if the disk says it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) made: Option<u64>,
}

/// A date of a disk that counts in hundredths of a second or more: two
/// folders can have the same.
const ROUND: u64 = 10_000_000;
/// How late the clock of a disk can be, in milliseconds.
pub(super) const LATE: i64 = 20;

impl Mark {
    /// Whether two folders with these marks are the same one, wherever they
    /// are.
    pub(super) fn proves(&self, other: &Mark) -> bool {
        let Some(made) = self.made.filter(|_| self.made == other.made) else {
            return false;
        };
        match (self.file, other.file) {
            (Some(a), Some(b)) => a == b,
            (None, None) => made % ROUND != 0,
            _ => false,
        }
    }

    /// Whether the folder with this mark can be the one `seen` at the same
    /// path. Some disks give another number each time; some say no date: the
    /// path then decides, as it always did.
    pub(super) fn could_be(&self, seen: &Mark, disk: &dyn Disk) -> bool {
        let (Some(made), Some(now)) = (self.made, seen.made) else {
            return true;
        };
        let same_number = self.file.is_some() && self.file == seen.file;
        made == now || (now < made && same_number && disk.dates_go_back())
    }

    /// When it was made, in milliseconds since 1970.
    pub(super) fn made_ms(&self) -> Option<i64> {
        i64::try_from(self.made? / 1_000_000).ok()
    }
}

/// A folder, as the disk shows it now.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Look {
    pub(super) mark: Mark,
    /// The disk it is on: a number that changes when the computer starts
    /// again, good only to compare two folders there together.
    pub(super) disk: Option<u64>,
    /// No earlier than its last move, in milliseconds since 1970; none on
    /// Windows. Something added in it changes this date too.
    pub(super) changed: Option<i64>,
}

/// What is asked of the disk: another one in the tests, for what cannot be
/// made there.
pub(super) trait Disk {
    /// The folder there; none when there is none.
    fn look(&self, folder: &Path) -> Option<Look>;
    /// The path as the disk writes it.
    fn real(&self, folder: &Path) -> Option<PathBuf>;
    /// Whether the date a folder was made can become an earlier one: macOS
    /// does it when a copy or an unpacking gives the folder an older date.
    fn dates_go_back(&self) -> bool {
        cfg!(target_os = "macos")
    }
}

/// The disk of the computer.
pub(super) struct RealDisk;

impl Disk for RealDisk {
    fn look(&self, folder: &Path) -> Option<Look> {
        let meta = std::fs::metadata(folder).ok().filter(|m| m.is_dir())?;
        let made = meta.created().ok();
        let made = made.and_then(|at| at.duration_since(UNIX_EPOCH).ok());
        // A disk that does not know says 1970.
        let made = made.and_then(|at| u64::try_from(at.as_nanos()).ok());
        let made = made.filter(|at| *at > 0);
        #[cfg(unix)]
        let (file, disk, changed) = {
            use std::os::unix::fs::MetadataExt;
            // The clock of the disk is late by some milliseconds; some disks
            // only count seconds, two by two.
            let late = if meta.ctime_nsec() == 0 { 2_000 } else { LATE };
            let changed = meta.ctime() * 1_000 + meta.ctime_nsec() / 1_000_000 + late;
            (Some(meta.ino()), Some(meta.dev()), Some(changed))
        };
        #[cfg(not(unix))]
        let (file, disk, changed) = (None, None, None);
        Some(Look {
            mark: Mark { file, made },
            disk,
            changed,
        })
    }

    fn real(&self, folder: &Path) -> Option<PathBuf> {
        std::fs::canonicalize(folder).ok()
    }
}

/// What is now where a project was, whose mark is that of `folder`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Where {
    /// Its folder is no longer there.
    Gone,
    /// It is there, and `folder` is another way to it.
    Twice,
    /// It is there, and `folder` is another one.
    Another,
}

/// Looks where a project was, now that `folder` could be it.
pub(super) fn place(
    there: &Path,
    folder: &Path,
    look: Look,
    mark: &Mark,
    disk: &dyn Disk,
) -> Where {
    let Some(old) = disk
        .look(there)
        .filter(|old| mark.could_be(&old.mark, disk))
    else {
        return Where::Gone;
    };
    let real = disk.real(there);
    if real.is_some() && real == disk.real(folder) {
        // `Shop` was renamed `shop`, and still answers to its old name. Or
        // `folder` is a link.
        return if same_letters(there, folder) {
            Where::Gone
        } else {
            Where::Twice
        };
    }
    // The same disk, shown at two places.
    if old.mark == look.mark && old.disk == look.disk && look.disk.is_some() {
        return Where::Twice;
    }
    Where::Another
}

/// Whether two paths are one folder whose name changed only by its case. The
/// disk is asked only for names that could be.
pub(super) fn same_but_case(before: &Path, now: &Path, disk: &dyn Disk) -> bool {
    let real = |path| disk.real(path);
    before != now && same_letters(before, now) && real(before).is_some_and(|r| Some(r) == real(now))
}

fn same_letters(a: &Path, b: &Path) -> bool {
    let lower = |path: &Path| path.to_string_lossy().to_lowercase();
    lower(a) == lower(b)
}
