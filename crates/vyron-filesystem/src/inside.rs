//! What is in a project, and what is not: a path that leads out of it, its
//! `.git` folder, the copies of VYRON. Whatever a model wrote, or a line of
//! a file somebody changed by hand, goes through here before it is a place
//! to write.

use crate::copies;
use crate::stamp::Stamp;
use std::ffi::OsString;
use std::fmt;
use std::io;
use std::path::{Component, Path, PathBuf};

/// Why a path is not one of the project.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outside {
    /// It is written out of the project.
    Above,
    /// A link of it leads out of the project.
    Leads,
    /// It is in the `.git` folder.
    Git,
    /// It is in the copies VYRON keeps of what the agent changes.
    Copies,
}

impl fmt::Display for Outside {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Outside::Above => "it is outside the project",
            Outside::Leads => "it leads outside the project",
            Outside::Git => "the .git folder is not for the agent",
            Outside::Copies => "the copies of VYRON are not for the agent",
        })
    }
}

impl std::error::Error for Outside {}

/// Whether a name opens the `.git` folder on some system: macOS and Windows
/// do not tell upper case from lower case, Windows leaves out the points and
/// spaces at the end and gives a short name, macOS leaves out the characters
/// nobody sees.
pub fn is_git_folder(name: &str) -> bool {
    let seen: String = name
        .chars()
        .filter(|c| {
            !matches!(c, '\u{200c}'..='\u{200f}' | '\u{202a}'..='\u{202e}'
                | '\u{206a}'..='\u{206f}' | '\u{feff}')
        })
        .collect();
    // `.git::$INDEX_ALLOCATION` is the folder too, on Windows.
    let seen = seen.split(':').next().unwrap_or_default();
    let seen = seen.trim_end_matches(['.', ' ']);
    seen.eq_ignore_ascii_case(".git") || seen.eq_ignore_ascii_case("git~1")
}

/// The file at `relative` in the project at `root`, and its path relative to
/// the root without `.` nor `..`. No link of it leads out of the project.
pub fn inside(root: &Path, relative: &Path) -> Result<(PathBuf, PathBuf), Outside> {
    let mut parts: Vec<OsString> = Vec::new();
    for c in relative.components() {
        match c {
            Component::Normal(p) => parts.push(p.to_owned()),
            Component::CurDir => {}
            Component::ParentDir => {
                parts.pop().ok_or(Outside::Above)?;
            }
            _ => return Err(Outside::Above),
        }
    }
    if parts.iter().any(|p| is_git_folder(&p.to_string_lossy())) {
        return Err(Outside::Git);
    }
    let relative: PathBuf = parts.iter().collect();
    let full = parts
        .iter()
        .fold(root.to_path_buf(), |p, part| p.join(part));
    if copies::holds(&full) {
        return Err(Outside::Copies);
    }
    // A link must not lead out of the project.
    if let Some(real) = full.ancestors().find_map(|p| p.canonicalize().ok()) {
        let home = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
        let within = real.strip_prefix(&home).map_err(|_| Outside::Leads)?;
        if within.iter().any(|p| is_git_folder(&p.to_string_lossy())) {
            return Err(Outside::Git);
        }
        if copies::holds(&real) {
            return Err(Outside::Copies);
        }
    }
    Ok((full, relative))
}

/// Whether a file that is there is in the project, its links followed, and
/// not in its `.git`.
pub fn leads_inside(root: &Path, path: &Path) -> bool {
    path.canonicalize().is_ok_and(|real| {
        let root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
        real.strip_prefix(root)
            .is_ok_and(|p| !p.iter().any(|part| is_git_folder(&part.to_string_lossy())))
    })
}

/// Writes a file of the project at `root`, looked at a while ago. A link put
/// in its place since, that leads out of the project or in its `.git`, is
/// replaced: what it leads to is not written. `mode` gives it these
/// permissions, on Unix, from its first moment.
pub fn write_inside(root: &Path, path: &Path, bytes: &[u8], mode: Option<u32>) -> io::Result<()> {
    write_waiting(root, path, bytes, mode, true).map(|_| ())
}

/// As [`write_inside`], and as [`crate::io::write_waiting`] for the disk.
pub(crate) fn write_waiting(
    root: &Path,
    path: &Path,
    bytes: &[u8],
    mode: Option<u32>,
    wait: bool,
) -> io::Result<Option<Stamp>> {
    if leads_inside(root, path) {
        crate::io::write_waiting(path, bytes, mode, wait)
    } else {
        crate::io::replace_waiting(path, bytes, mode, wait)
    }
}

/// Puts a file in the place of a link that leads to `target`, which is left
/// alone. The file is whole beside it first: when it cannot be written, the
/// link is still there.
pub fn replace_link(link: &Path, target: &Path, bytes: &[u8], mode: Option<u32>) -> io::Result<()> {
    let put = || crate::io::replace_atomic_as(link, bytes, mode);
    let done = put();
    // Windows does not put a file in the place of a link to a folder.
    if !cfg!(windows) || done.is_ok() || !link.is_dir() {
        return done;
    }
    remove(link)?;
    put().inspect_err(|_| {
        let _ = make_link(target, link);
    })
}

/// Deletes a file, or a link and never what it leads to. A link to a folder
/// is deleted as a folder on Windows.
pub fn remove(path: &Path) -> io::Result<()> {
    let link = std::fs::symlink_metadata(path)?.is_symlink();
    match std::fs::remove_file(path) {
        Err(_) if cfg!(windows) && link => std::fs::remove_dir(path),
        done => done,
    }
}

/// Puts a link back, in the place of what is there. On Windows, only some
/// persons may make one.
pub fn make_link(target: &Path, link: &Path) -> io::Result<()> {
    let name = link
        .file_name()
        .ok_or_else(|| io::Error::other("the path names no file"))?;
    // Beside its place first: what is there stays if the system says no.
    let new = link.with_file_name(format!(
        ".{}.{}.vyron-tmp",
        name.to_string_lossy(),
        std::process::id()
    ));
    let _ = std::fs::remove_file(&new);
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, &new)?;
    #[cfg(windows)]
    {
        let there = link.parent().unwrap_or(Path::new(".")).join(target);
        if there.is_dir() {
            std::os::windows::fs::symlink_dir(target, &new)?;
        } else {
            std::os::windows::fs::symlink_file(target, &new)?;
        }
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = target;
        return Err(io::ErrorKind::Unsupported.into());
    }
    #[cfg(any(unix, windows))]
    vyron_core::safe_file::rename(&new, link).inspect_err(|_| {
        let _ = std::fs::remove_file(&new);
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_stays_in_the_project() {
        let dir = std::env::temp_dir().join(format!("vyron-inside-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let root = dir.join("project");
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("src/a.txt"), "a").unwrap();
        std::fs::write(dir.join("theirs.txt"), "theirs").unwrap();
        let look = |path: &str| inside(&root, Path::new(path)).map(|(_, rel)| rel);
        assert_eq!(look("./src/../src/a.txt"), Ok("src/a.txt".into()));
        assert_eq!(look("src/new/b.txt"), Ok("src/new/b.txt".into()));
        assert_eq!(look("../theirs.txt"), Err(Outside::Above));
        assert_eq!(look("src/../../theirs.txt"), Err(Outside::Above));
        assert_eq!(look("/etc/passwd"), Err(Outside::Above));
        assert_eq!(look(".GIT/config"), Err(Outside::Git));
        let store = format!("{}/1/2/1", copies::FOLDER);
        assert_eq!(look(&store), Err(Outside::Copies));
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            symlink(dir.join("theirs.txt"), root.join("out.txt")).unwrap();
            symlink(&dir, root.join("up")).unwrap();
            assert_eq!(look("out.txt"), Err(Outside::Leads));
            assert_eq!(look("up/new.txt"), Err(Outside::Leads));
            std::fs::create_dir_all(root.join(&store)).unwrap();
            symlink(root.join(copies::FOLDER), root.join("short")).unwrap();
            assert_eq!(look("short/1"), Err(Outside::Copies));
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}
