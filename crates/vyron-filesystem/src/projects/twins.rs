//! The folders made at the same moment as a project.
//!
//! Where the disk gives no number, on Windows, the date a folder was made is
//! all there is to know it by, and the clock of the disk only moves every
//! fifteen milliseconds or so: a clone, an archive unpacked or a new project
//! make several folders with one date. One of them must not be taken for the
//! project once that one is gone.
//!
//! So the register notes those that are near the project, and a folder found
//! elsewhere is the project only when each of them is accounted for. If one
//! is not, VYRON does not choose.

use super::mark::{Disk, LATE, Look};
use super::{Record, Written};
use std::path::{Path, PathBuf};

/// The folders near this one with its date: those above it, beside it and in
/// it. None where the date is not alone to know it by.
pub(super) fn of(folder: &Path, look: &Look, disk: &dyn Disk) -> Vec<PathBuf> {
    let Some(made) = look.mark.only_date() else {
        return Vec::new();
    };
    let above = folder.ancestors().skip(1).map(Path::to_path_buf);
    let mut twins: Vec<PathBuf> = above.filter(|up| is_from(up, made, disk)).collect();
    for dir in folder.parent().into_iter().chain([folder]) {
        twins.extend(disk.made_in(dir, made));
    }
    twins.retain(|twin| twin != folder);
    twins
}

fn is_from(folder: &Path, made: u64, disk: &dyn Disk) -> bool {
    let there = disk.look(folder);
    there.is_some_and(|there| there.mark.made == Some(made))
}

/// Whether `folder`, that has the mark of a project no longer at its place,
/// is that project and no other folder made with it. `twins` are its own.
pub(super) fn is_sure(
    record: &Record,
    folder: &Path,
    look: &Look,
    twins: &[PathBuf],
    disk: &dyn Disk,
) -> bool {
    let (Some(made), Some(old)) = (look.mark.only_date(), record.last()) else {
        return true;
    };
    let known: Vec<PathBuf> = record.twins.iter().map(Written::read).collect();
    if known.iter().any(|twin| twin == folder) {
        return false;
    }
    let (before, after) = renamed(&old, folder);
    // A folder that arrives changes the one it arrives in: `folder` was there
    // already if none changed since the project was seen at its place.
    let place = after.parent().unwrap_or(after);
    let mut above = folder.ancestors().skip(1);
    let arrived = above.any(|up| {
        let changed = |at| at + LATE >= record.seen;
        up.starts_with(place) && disk.written(up).is_none_or(changed)
    });
    // Where each one is now: moved with the project, or where it was.
    let now = |twin: &PathBuf| {
        let moved = twin.strip_prefix(before).ok().map(|end| after.join(end));
        let mut places = moved.into_iter().chain([twin.clone()]);
        places.find(|at| is_from(at, made, disk))
    };
    let (inside, near): (Vec<_>, Vec<_>) = known.iter().partition(|t| t.starts_with(&old));
    let Some(near) = near.into_iter().map(now).collect::<Option<Vec<_>>>() else {
        return false;
    };
    let (its, others): (Vec<_>, Vec<_>) = twins.iter().partition(|t| t.starts_with(folder));
    // The person can have deleted some of what the project holds, not all.
    let holds_the_same = match inside.is_empty() {
        true => its.is_empty(),
        false => inside.into_iter().any(|twin| now(twin).is_some()),
    };
    arrived && holds_the_same && others.into_iter().all(|twin| near.contains(twin))
}

/// Whether the folder of `other` is one that was near `record`'s: accounted
/// for, it is not what this one became.
pub(super) fn knows(record: &Record, other: &Record) -> bool {
    let last = other.last();
    let mut twins = record.twins.iter();
    last.is_some_and(|last| twins.any(|twin| twin.read() == last))
}

/// What was renamed between these two paths: without the names they both end
/// with, the project can have moved with a folder above it.
fn renamed<'a>(old: &'a Path, new: &'a Path) -> (&'a Path, &'a Path) {
    let (mut old, mut new) = (old, new);
    while old.file_name() == new.file_name()
        && let (Some(above), Some(new_above)) = (old.parent(), new.parent())
    {
        (old, new) = (above, new_above);
    }
    (old, new)
}

/// Notes the twins of the project, that is now in `folder` and was in `last`.
pub(super) fn note(
    record: &mut Record,
    last: Option<&Path>,
    folder: &Path,
    look: &Look,
    twins: &[PathBuf],
    disk: &dyn Disk,
) {
    let Some(made) = look.mark.only_date() else {
        return;
    };
    record.twins.retain(|twin| {
        let twin = twin.read();
        // Those in it are listed again. One that left its place is still
        // somewhere, unless it moved with the project.
        !last.is_some_and(|last| twin.starts_with(last))
            && (last == Some(folder) || is_from(&twin, made, disk))
    });
    for twin in twins.iter().map(|twin| Written::of(twin)) {
        if !record.twins.contains(&twin) {
            record.twins.push(twin);
        }
    }
}
