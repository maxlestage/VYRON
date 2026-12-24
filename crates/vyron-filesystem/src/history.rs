//! The local history of files: a copy of each version saved, kept on this
//! computer, for the Code Timeline. Nothing leaves the machine.
//!
//! Each file has a folder, named after its path, that holds the path itself
//! (`path`) and one `<milliseconds>.txt` per version.

use crate::projects::Project;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Versions kept for each file; the oldest go first.
pub const KEPT: usize = 60;
/// Larger texts are not kept.
pub const LARGEST: usize = 2 * 1024 * 1024;

/// A version of a file, in its local history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    /// When it was saved, in milliseconds since 1970.
    pub time: i64,
    /// Where its text is.
    pub file: PathBuf,
}

impl Version {
    /// Its text.
    pub fn text(&self) -> Option<String> {
        std::fs::read_to_string(&self.file).ok()
    }
}

/// The folder of a file's history under `root`: a hash of its path, so that
/// any path makes a valid name.
pub fn folder(root: &Path, path: &Path) -> PathBuf {
    // FNV-1a, 64 bits: stable from one version of Rust to the next.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in path.to_string_lossy().as_bytes() {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    root.join(format!("{hash:016x}"))
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// The versions of a file, the oldest first.
pub fn versions(root: &Path, path: &Path) -> Vec<Version> {
    let dir = folder(root, path);
    // Another path with the same hash: not this file's history.
    if matches!(named(&dir, path), Ok(Named::Other)) {
        return Vec::new();
    }
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut list: Vec<Version> = entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name();
            let time = name.to_str()?.strip_suffix(".txt")?.parse().ok()?;
            Some(Version {
                time,
                file: e.path(),
            })
        })
        .collect();
    list.sort_by_key(|v| v.time);
    list
}

/// The versions of a file of a project open in `folder`, the oldest first:
/// those it had under this path, and where the project was before.
pub fn versions_since(root: &Path, path: &Path, folder: &Path, project: &Project) -> Vec<Version> {
    let mut list = versions(root, path);
    if let Ok(inside) = path.strip_prefix(folder) {
        // Another project may have been there before.
        list.retain(|v| project.since <= v.time);
        for place in &project.former {
            // Or since.
            let while_there = |v: &Version| place.since <= v.time && v.time <= place.until;
            let there = versions(root, &place.folder().join(inside));
            list.extend(there.into_iter().filter(while_there));
        }
        // It came back to a folder: once is enough.
        list.sort_by(|a, b| (a.time, &a.file).cmp(&(b.time, &b.file)));
        list.dedup();
        list.drain(..list.len().saturating_sub(KEPT));
    }
    list
}

/// Whose history a folder holds.
#[derive(Debug, PartialEq, Eq)]
enum Named {
    /// That of the path asked for.
    Yes,
    /// The name is missing, or was cut while it was written.
    Not,
    /// That of another path with the same hash.
    Other,
}

fn named(dir: &Path, path: &Path) -> std::io::Result<Named> {
    let name = path.to_string_lossy();
    match std::fs::read(dir.join("path")) {
        Ok(there) if there == name.as_bytes() => Ok(Named::Yes),
        Ok(there) if name.as_bytes().starts_with(&there) => Ok(Named::Not),
        Ok(_) => Ok(Named::Other),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Named::Not),
        Err(e) => Err(e),
    }
}

/// Keeps a version of a file, unless it is the same as the last one kept
/// or too large. Returns whether a version was added.
pub fn record(root: &Path, path: &Path, text: &str) -> std::io::Result<bool> {
    record_at(root, path, text, now_ms())
}

/// [`record`], at a given time (for the tests).
pub fn record_at(root: &Path, path: &Path, text: &str, time: i64) -> std::io::Result<bool> {
    if text.len() > LARGEST {
        return Ok(false);
    }
    let dir = folder(root, path);
    let named = named(&dir, path)?;
    if named == Named::Other {
        return Ok(false);
    }
    let list = versions(root, path);
    if list.last().and_then(Version::text).as_deref() == Some(text) {
        return Ok(false);
    }
    std::fs::create_dir_all(&dir)?;
    if named == Named::Not {
        let name = path.to_string_lossy();
        crate::io::write_atomic(&dir.join("path"), name.as_bytes())?;
    }
    let time = list.last().map_or(time, |last| time.max(last.time + 1));
    crate::io::write_atomic(&dir.join(format!("{time}.txt")), text.as_bytes())?;
    let extra = (list.len() + 1).saturating_sub(KEPT);
    for old in list.iter().take(extra) {
        let _ = std::fs::remove_file(&old.file);
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vyron-history-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn keeps_each_new_version_and_forgets_the_oldest() {
        let root = temp("keep");
        let file = Path::new("/projects/app/src/main.rs");
        assert!(versions(&root, file).is_empty());
        assert!(record_at(&root, file, "one", 1000).unwrap());
        assert!(
            !record_at(&root, file, "one", 2000).unwrap(),
            "the same text"
        );
        assert!(record_at(&root, file, "two", 3000).unwrap());
        // A clock that went back still makes a later version.
        assert!(record_at(&root, file, "three", 10).unwrap());
        let list = versions(&root, file);
        let texts: Vec<String> = list.iter().filter_map(Version::text).collect();
        assert_eq!(texts, ["one", "two", "three"]);
        assert_eq!(list[2].time, 3001);
        // Another file has its own history.
        let other = Path::new("/projects/app/src/lib.rs");
        assert!(versions(&root, other).is_empty());
        for i in 0..KEPT + 5 {
            record_at(&root, file, &format!("v{i}"), 5000 + i as i64).unwrap();
        }
        let list = versions(&root, file);
        assert_eq!(list.len(), KEPT);
        assert_eq!(
            list.last().unwrap().text().unwrap(),
            format!("v{}", KEPT + 4)
        );
        assert!(!record_at(&root, file, &"x".repeat(LARGEST + 1), 9_999_999).unwrap());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_name_cut_does_not_end_the_history() {
        let root = temp("cut");
        let file = Path::new("/projects/app/src/main.rs");
        record_at(&root, file, "one", 1000).unwrap();
        let named = folder(&root, file).join("path");
        for cut in ["", "/projects/app/s"] {
            std::fs::write(&named, cut).unwrap();
            assert!(!versions(&root, file).is_empty(), "still shown");
            let text = format!("after {cut}");
            assert!(record_at(&root, file, &text, 2000).unwrap());
            assert_eq!(std::fs::read(&named).unwrap(), b"/projects/app/src/main.rs");
        }
        assert_eq!(versions(&root, file).len(), 3);
        // Another path that has the same number is left alone.
        std::fs::write(&named, "/projects/other.rs").unwrap();
        assert!(!record_at(&root, file, "four", 9000).unwrap());
        assert!(versions(&root, file).is_empty());
        assert_eq!(std::fs::read(&named).unwrap(), b"/projects/other.rs");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_file_keeps_its_versions_when_its_project_moves() {
        use crate::projects::Former;
        let root = temp("moved");
        let (old, new) = (Path::new("/projects/app"), Path::new("/work/app"));
        let main = |at: &Path| at.join("src").join("main.rs");
        for (at, text, time) in [
            (old, "of the project before", 5),
            (old, "one", 10),
            (old, "two", 20),
            (old, "of the project after", 30),
            (new, "of the project there before", 5),
            (new, "three", 25),
        ] {
            record_at(&root, &main(at), text, time).unwrap();
        }
        let mut project = Project::new("0".repeat(32).parse().unwrap());
        project.former = vec![Former::of(old, 8, 20)];
        project.since = 21;
        let texts = |path: &Path| -> Vec<String> {
            let list = versions_since(&root, path, new, &project);
            list.iter().filter_map(Version::text).collect()
        };
        assert_eq!(texts(&main(new)), ["one", "two", "three"]);
        // A file that is not in the project.
        assert_eq!(texts(&main(old)).len(), 4);
        let _ = std::fs::remove_dir_all(&root);
    }
}
