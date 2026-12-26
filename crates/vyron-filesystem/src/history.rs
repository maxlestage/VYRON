//! The local history of files: a copy of each version saved, kept on this
//! computer, for the Code Timeline. Nothing leaves the machine.
//!
//! Each file has a folder, named after its path, that holds the path itself
//! (`path`) and one `<milliseconds>.txt` per version. Those the person did
//! not save say what they are: `<milliseconds>.agent.txt`. A VYRON that does
//! not know them leaves them alone.

use crate::projects::Project;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Versions kept for each file; the oldest go first.
pub const KEPT: usize = 60;
/// Those the person did not save, among them: a long task of the agent must
/// not take the place of what the person saved.
pub const KEPT_OF_OTHERS: usize = 30;
/// Larger texts are not kept.
pub const LARGEST: usize = 2 * 1024 * 1024;

/// Where a version comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// The person saved it, or put it back.
    Saved,
    /// A model wrote it.
    Agent,
    /// A tool of VYRON wrote it.
    Tool,
    /// It was there when one of them wrote over it, or deleted it.
    Before,
}

impl Origin {
    const ALL: [Origin; 4] = [Origin::Saved, Origin::Agent, Origin::Tool, Origin::Before];

    /// What it adds to the name of the version.
    fn mark(self) -> &'static str {
        match self {
            Origin::Saved => "",
            Origin::Agent => ".agent",
            Origin::Tool => ".tool",
            Origin::Before => ".before",
        }
    }
}

/// A version of a file, in its local history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    /// When it was written, in milliseconds since 1970.
    pub time: i64,
    /// Where it comes from.
    pub origin: Origin,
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
            let name = name.to_str()?.strip_suffix(".txt")?;
            let (time, mark) = name.split_at(name.find('.').unwrap_or(name.len()));
            Some(Version {
                time: time.parse().ok()?,
                origin: Origin::ALL.into_iter().find(|o| o.mark() == mark)?,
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

/// The text of these bytes, if the history can give it back: text, and not
/// too long.
pub fn text_to_keep(bytes: &[u8]) -> Option<String> {
    let text = crate::text::decode(bytes).ok().filter(|d| !d.lossy)?.text;
    (text.len() <= LARGEST).then_some(text)
}

/// Keeps a version of a file, unless it is the same as the last one kept
/// or too large. Returns whether a version was added.
pub fn record(root: &Path, path: &Path, text: &str, origin: Origin) -> std::io::Result<bool> {
    record_with(root, path, text, origin, now_ms(), true)
}

/// [`record`] what the person saved, at a given time (for the tests).
pub fn record_at(root: &Path, path: &Path, text: &str, time: i64) -> std::io::Result<bool> {
    record_with(root, path, text, Origin::Saved, time, true)
}

/// [`record`], without waiting for the disk.
pub(crate) fn record_soon(
    root: &Path,
    path: &Path,
    text: &str,
    origin: Origin,
) -> std::io::Result<bool> {
    record_with(root, path, text, origin, now_ms(), false)
}

fn record_with(
    root: &Path,
    path: &Path,
    text: &str,
    origin: Origin,
    time: i64,
    wait: bool,
) -> std::io::Result<bool> {
    if text.len() > LARGEST {
        return Ok(false);
    }
    let dir = folder(root, path);
    let named = named(&dir, path)?;
    if named == Named::Other {
        return Ok(false);
    }
    let mut list = versions(root, path);
    if list.last().and_then(Version::text).as_deref() == Some(text) {
        return Ok(false);
    }
    std::fs::create_dir_all(&dir)?;
    if named == Named::Not {
        let name = path.to_string_lossy();
        crate::io::write_waiting(&dir.join("path"), name.as_bytes(), None, wait)?;
    }
    let time = list.last().map_or(time, |last| time.max(last.time + 1));
    let file = dir.join(format!("{time}{}.txt", origin.mark()));
    crate::io::write_waiting(&file, text.as_bytes(), only_for_the_person(path), wait)?;
    list.push(Version { time, origin, file });
    forget(list);
    Ok(true)
}

/// Forgets the oldest versions the person did not save, then the oldest of
/// all, once there are too many.
fn forget(mut list: Vec<Version>) {
    let is_other = |v: &Version| v.origin != Origin::Saved;
    let others = list.iter().filter(|v| is_other(v)).count();
    let mut extra = others.saturating_sub(KEPT_OF_OTHERS);
    list.retain(|v| {
        let goes = extra > 0 && is_other(v);
        if goes {
            extra -= 1;
            let _ = std::fs::remove_file(&v.file);
        }
        !goes
    });
    for old in &list[..list.len().saturating_sub(KEPT)] {
        let _ = std::fs::remove_file(&old.file);
    }
}

/// The permissions of a version, when its file can only be read by the
/// person: what it holds is not shown to others by its history.
fn only_for_the_person(path: &Path) -> Option<u32> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(path).ok()?.permissions().mode();
        (mode & 0o077 == 0).then_some(0o600)
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        None
    }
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

    /// Keeps a version of this origin, and gives those that are left.
    fn kept(root: &Path, file: &Path, text: &str, origin: Origin) -> Vec<Version> {
        record_with(root, file, text, origin, 1000, false).unwrap();
        versions(root, file)
    }

    #[test]
    fn a_version_says_where_it_comes_from() {
        let root = temp("origin");
        let file = Path::new("/projects/app/src/main.rs");
        for (text, origin) in [
            ("one", Origin::Saved),
            ("two", Origin::Before),
            ("three", Origin::Agent),
            ("four", Origin::Tool),
        ] {
            let last = kept(&root, file, text, origin).pop().unwrap();
            assert_eq!((last.origin, last.text().as_deref()), (origin, Some(text)));
        }
        let names = versions(&root, file)
            .iter()
            .map(|v| v.file.file_name().unwrap().to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        assert_eq!(
            names,
            [
                "1000.txt",
                "1001.before.txt",
                "1002.agent.txt",
                "1003.tool.txt"
            ]
        );
        // One of a later VYRON is neither read nor deleted.
        let later = folder(&root, file).join("2000.later.txt");
        std::fs::write(&later, "later").unwrap();
        assert_eq!(kept(&root, file, "five", Origin::Saved).len(), 5);
        assert!(later.exists());
        // Before what is there already, nothing is added.
        assert_eq!(kept(&root, file, "five", Origin::Before).len(), 5);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_long_task_leaves_what_the_person_saved() {
        let root = temp("others");
        let file = Path::new("/projects/app/src/main.rs");
        for i in 0..10 {
            kept(&root, file, &format!("saved {i}"), Origin::Saved);
        }
        for i in 0..2 * KEPT {
            kept(&root, file, &format!("agent {i}"), Origin::Agent);
        }
        let list = versions(&root, file);
        assert_eq!(list.len(), 10 + KEPT_OF_OTHERS);
        assert!(list[..10].iter().all(|v| v.origin == Origin::Saved));
        let last = format!("agent {}", 2 * KEPT - 1);
        assert_eq!(list.last().unwrap().text(), Some(last));
        // The oldest of all go once there are too many in all.
        for i in 10..KEPT {
            kept(&root, file, &format!("saved {i}"), Origin::Saved);
        }
        let list = versions(&root, file);
        assert_eq!(list.len(), KEPT);
        assert_eq!(list[0].text().as_deref(), Some("agent 110"));
        assert_eq!(list[KEPT - 1].text(), Some(format!("saved {}", KEPT - 1)));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A file only the person can read is not shown by its history.
    #[cfg(unix)]
    #[test]
    fn the_versions_of_a_private_file_are_private() {
        use std::os::unix::fs::PermissionsExt;
        let root = temp("mode");
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join("notes.txt");
        for mode in [0o600, 0o644] {
            std::fs::write(&file, "x").unwrap();
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(mode)).unwrap();
            let last = kept(&root, &file, &format!("{mode}"), Origin::Saved).pop();
            let meta = std::fs::metadata(last.unwrap().file).unwrap();
            let others = meta.permissions().mode() & 0o077;
            assert_eq!(others == 0, mode == 0o600);
        }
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
