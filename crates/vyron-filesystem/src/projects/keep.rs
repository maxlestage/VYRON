//! What VYRON keeps of each project, and how a project takes over what was
//! kept under another name: the number of its path, for an older VYRON, or
//! the identity of a project the person said it is.
//!
//! The files taken over are copied, never moved: an older VYRON still finds
//! them, and what it adds is joined the next time.

use super::{Record, Source, cut_here};
use serde_json::{Map, Value};
use std::io;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;
use vyron_core::safe_file::{self, How};
use vyron_platform_core::ProjectId;

/// The size of a file, and when it was written, in nanoseconds since 1970.
pub(super) type Stamp = [u64; 2];

/// Something kept of each project, in a file of its own.
struct Kind {
    /// The folder of these files.
    dir: &'static str,
    /// Whether a name ends as they do, after what says the project.
    ends: fn(&str) -> bool,
    /// What to write, from what the project has and what it takes; none when
    /// there is nothing to change.
    join: fn(&[u8], &[u8]) -> Option<Vec<u8>>,
}

const HEALTH: &str = "health";
const TESTS: &str = "test-radar";
const VECTORS: &str = "embeddings";

/// Everything named after a project. A new kind is named after the identity
/// from its first day, and has nothing to take over from a path.
const KINDS: [Kind; 4] = [
    Kind {
        dir: HEALTH,
        ends: |end| end == ".jsonl",
        // One line a day: that of the project itself is the newer.
        join: |ours, theirs| join_lines(ours, theirs, "day", true),
    },
    Kind {
        dir: TESTS,
        ends: |end| end == ".jsonl",
        join: |ours, theirs| join_lines(ours, theirs, "at", false),
    },
    Kind {
        dir: "dependencies",
        ends: |end| end == ".json",
        join: |ours, theirs| (checked_at(theirs) > checked_at(ours)).then(|| theirs.to_vec()),
    },
    Kind {
        // Vectors, one file a model: they are made again when they lack.
        dir: VECTORS,
        ends: |end| end.starts_with('-') && end.ends_with(".json"),
        join: |_, _| None,
    },
];

/// The names an older VYRON gave to what it kept of the project in this
/// folder: a number made from the path. Never to be changed.
pub(super) fn names(folder: &Path) -> Vec<Source> {
    let number = |bytes: &[u8]| {
        let mut n: u64 = 0xcbf2_9ce4_8422_2325;
        for b in bytes {
            n = (n ^ u64::from(*b)).wrapping_mul(0x100_0000_01b3);
        }
        format!("{n:016x}")
    };
    let path = folder.as_os_str();
    // The vectors were named after the path as text.
    let mut names = vec![
        number(path.as_encoded_bytes()),
        number(path.to_string_lossy().as_bytes()),
    ];
    names.dedup();
    names.into_iter().map(Source::named).collect()
}

/// A name that files can have: written by VYRON, but it is made a path.
fn is_name(name: &str) -> bool {
    let of_path = name.len() == 16 && name.bytes().all(|b| b.is_ascii_hexdigit());
    of_path || name.parse::<ProjectId>().is_ok()
}

/// The ends of the files of `kind` that have this name.
fn ends(data: &Path, kind: &Kind, name: &str) -> io::Result<Vec<String>> {
    let entries = match std::fs::read_dir(data.join(kind.dir)) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        entries => entries?,
    };
    let names = entries
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok());
    let mut ends: Vec<String> = names
        .filter_map(|file| Some(file.strip_prefix(name)?.to_owned()))
        .filter(|end| (kind.ends)(end))
        .collect();
    ends.sort();
    Ok(ends)
}

fn stamp(file: &Path) -> io::Result<Stamp> {
    let meta = std::fs::metadata(file)?;
    let at = meta.modified()?.duration_since(UNIX_EPOCH);
    let at = at.map_or(0, |d| u64::try_from(d.as_nanos()).unwrap_or(u64::MAX));
    Ok([meta.len(), at])
}

/// Takes over what the sources of the project have that was not taken yet.
/// One that fails is tried again the next time. Whether something was taken.
///
/// The register lists the sources before the first copy: stopped at any
/// moment, it starts again, and a file already copied is found the same.
pub(super) fn take_over(data: &Path, record: &mut Record) -> bool {
    let id = record.id.to_string();
    let mut any = false;
    for source in &mut record.from {
        let once = source.left || source.name.parse::<ProjectId>().is_ok();
        if !is_name(&source.name) || (source.done && once) {
            continue;
        }
        match take(data, &id, source) {
            Ok(taken) => {
                any |= taken;
                source.done = true;
            }
            Err(e) => tracing::warn!("could not take over what is named {}: {e}", source.name),
        }
    }
    any
}

fn take(data: &Path, id: &str, source: &mut Source) -> io::Result<bool> {
    let mut any = false;
    let mut failed = None;
    for kind in &KINDS {
        for end in ends(data, kind, &source.name)? {
            let what = format!("{}/{end}", kind.dir);
            let dir = data.join(kind.dir);
            let old = dir.join(format!("{}{end}", source.name));
            let done = stamp(&old).and_then(|now| {
                if source.taken.get(&what) != Some(&now) {
                    copy(&old, &dir.join(format!("{id}{end}")), kind)?;
                    source.taken.insert(what, now);
                    any = true;
                }
                Ok(())
            });
            // The others do not wait for this one.
            failed = failed.or(done.err());
        }
    }
    failed.map_or(Ok(any), Err)
}

fn copy(old: &Path, new: &Path, kind: &Kind) -> io::Result<()> {
    let theirs = std::fs::read(old)?;
    let bytes = match std::fs::read(new) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Some(theirs),
        ours => (kind.join)(&ours?, &theirs),
    };
    let Some(bytes) = bytes else {
        return Ok(());
    };
    cut_here("copy");
    safe_file::write(new, &bytes, How::default(), |_| false)?;
    cut_here("copied");
    if std::fs::read(new)? != bytes {
        return Err(io::Error::other("it was not written as it is"));
    }
    Ok(())
}

/// What an older VYRON kept of the project and that could be taken again.
pub(super) fn older(data: &Path, record: &Record) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let paths = record.from.iter().filter(|s| is_name(&s.name));
    for source in paths.filter(|s| s.name.parse::<ProjectId>().is_err()) {
        for kind in &KINDS {
            for end in ends(data, kind, &source.name).unwrap_or_default() {
                let file = data.join(kind.dir).join(format!("{}{end}", source.name));
                let taken = source.taken.get(&format!("{}/{end}", kind.dir));
                // Written since the project left: it is about another one.
                if taken.is_some() && (!source.left || stamp(&file).ok().as_ref() == taken) {
                    files.push(file);
                }
            }
        }
    }
    files
}

/// Whether something of the project cannot be made again: its health day
/// after day, the runs of its tests.
pub(super) fn is_worth_it(data: &Path, id: ProjectId) -> bool {
    [HEALTH, TESTS].iter().any(|dir| {
        let file = data.join(dir).join(format!("{id}.jsonl"));
        std::fs::metadata(file).is_ok_and(|m| m.len() > 0)
    })
}

/// Deletes the vectors of a project, whatever the model.
pub(super) fn forget_vectors(data: &Path, id: ProjectId) -> io::Result<()> {
    let id = id.to_string();
    for kind in KINDS.iter().filter(|kind| kind.dir == VECTORS) {
        for end in ends(data, kind, &id)? {
            std::fs::remove_file(data.join(kind.dir).join(format!("{id}{end}")))?;
        }
    }
    Ok(())
}

/// When the dependencies were checked.
fn checked_at(bytes: &[u8]) -> Option<i64> {
    serde_json::from_slice::<Value>(bytes)
        .ok()?
        .get("at")?
        .as_i64()
}

/// The place of a line in time: a number of seconds, or a day.
type When = (i64, String);

fn when(line: &[u8], field: &str) -> Option<When> {
    let line: Map<String, Value> = serde_json::from_slice(line).ok()?;
    match line.get(field)? {
        Value::String(day) => Some((0, day.clone())),
        at => Some((at.as_i64()?, String::new())),
    }
}

/// The lines of both, in the order of `field`, each once. With `one`, there
/// is one line for a value of the field: ours. A line that is not understood
/// follows the one it was after.
fn join_lines(ours: &[u8], theirs: &[u8], field: &str, one: bool) -> Option<Vec<u8>> {
    fn split(bytes: &[u8]) -> impl Iterator<Item = &[u8]> {
        let lines = bytes.split(|b| *b == b'\n').map(<[u8]>::trim_ascii);
        lines.filter(|line| !line.is_empty())
    }
    let mut seen = std::collections::HashSet::new();
    let mut known = std::collections::HashSet::new();
    let mut lines: Vec<(When, &[u8])> = Vec::new();
    let mut added = false;
    for (bytes, new) in [(ours, false), (theirs, true)] {
        let mut last = When::default();
        for line in split(bytes) {
            let at = when(line, field);
            let there = one && at.as_ref().is_some_and(|at| !known.insert(at.clone()));
            last = at.unwrap_or(last);
            // Ours stay as they are, even twice the same.
            let first = seen.insert(line);
            if !new || (first && !there) {
                lines.push((last.clone(), line));
                added |= new;
            }
        }
    }
    if !added {
        return None;
    }
    lines.sort_by(|a, b| a.0.cmp(&b.0));
    let mut text = Vec::new();
    for (_, line) in lines {
        text.extend_from_slice(line);
        text.push(b'\n');
    }
    Some(text)
}
