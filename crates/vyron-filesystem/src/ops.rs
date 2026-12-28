//! What the explorer does to files: create, rename, put in the trash.
//! The name the user typed is checked first, for a message that says what
//! is wrong rather than an error of the system.

use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use vyron_core::paths::readable;

/// Why a name cannot be used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NameProblem {
    /// Nothing was typed.
    Empty,
    /// `/` or `\` in a name that must be one: that of a rename.
    Separator,
    /// `.`, `..`, or a path that leaves the folder.
    Outside,
    /// A character that the systems refuse: `< > : " | ? *` or a control.
    Character(char),
    /// Something with that name is already there.
    Exists(PathBuf),
}

/// The characters Windows refuses in a name; refused everywhere, so that
/// a project can be opened on any system.
const REFUSED: &[char] = &['<', '>', ':', '"', '|', '?', '*'];

fn check_part(part: &str) -> Result<(), NameProblem> {
    if part == "." || part == ".." {
        return Err(NameProblem::Outside);
    }
    if let Some(c) = part.chars().find(|c| REFUSED.contains(c) || c.is_control()) {
        return Err(NameProblem::Character(c));
    }
    Ok(())
}

/// Where something new named `name` goes in `dir`: `name` may hold `/` to
/// make folders on the way (`src/ui/view.rs`).
pub fn new_path(dir: &Path, name: &str) -> Result<PathBuf, NameProblem> {
    let name = name.trim();
    let parts: Vec<&str> = name.split(['/', '\\']).filter(|p| !p.is_empty()).collect();
    if parts.is_empty() {
        return Err(NameProblem::Empty);
    }
    for part in &parts {
        check_part(part)?;
    }
    let path = parts.iter().fold(dir.to_path_buf(), |p, part| p.join(part));
    if path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(NameProblem::Outside);
    }
    if path.symlink_metadata().is_ok() {
        return Err(NameProblem::Exists(path));
    }
    Ok(path)
}

/// Where `path` goes when renamed `name`, in the same folder.
pub fn renamed_path(path: &Path, name: &str) -> Result<PathBuf, NameProblem> {
    let name = name.trim();
    if name.is_empty() {
        return Err(NameProblem::Empty);
    }
    if name.contains(['/', '\\']) {
        return Err(NameProblem::Separator);
    }
    check_part(name)?;
    let to = path.with_file_name(name);
    // Only the case changes: the same file on some systems, and allowed.
    let same = to
        .to_string_lossy()
        .eq_ignore_ascii_case(&path.to_string_lossy());
    if !same && to.symlink_metadata().is_ok() {
        return Err(NameProblem::Exists(to));
    }
    Ok(to)
}

/// Creates an empty file, and the folders on its way.
pub(crate) fn create_file(path: &Path) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map(drop)
}

/// Creates a folder, and those on its way.
pub(crate) fn create_folder(path: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(path)
}

/// Renames a file or a folder.
pub(crate) fn rename(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::rename(from, to)
}

/// Why the trash did not take a file or a folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotTrashed {
    /// What the system says.
    pub why: String,
    /// A copy, whole or not, that is in the trash all the same.
    pub copy: Option<PathBuf>,
}

impl std::fmt::Display for NotTrashed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.why)?;
        match &self.copy {
            Some(copy) => write!(f, " ({})", readable(copy)),
            None => Ok(()),
        }
    }
}

/// Puts a file or a folder in the trash of the system. When it could not, and
/// a copy of it is in the trash all the same, the error says where.
pub fn to_trash(path: &Path) -> Result<(), NotTrashed> {
    let since = std::time::SystemTime::now();
    let mut left = if cfg!(windows) { 20 } else { 0 };
    let said = loop {
        match trash::delete(path) {
            Err(e) if left > 0 && is_held(&e) && path.symlink_metadata().is_ok() => left -= 1,
            said => break said,
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    };
    said.map_err(|e| NotTrashed {
        why: reason(&e),
        copy: hidden_in_trash(path, since),
    })
}

/// Deletes a file, a link and never what it leads to, or a folder and all it
/// holds. Nothing brings it back.
pub fn delete_for_good(path: &Path) -> std::io::Result<()> {
    if path.symlink_metadata()?.is_dir() {
        std::fs::remove_dir_all(path)
    } else {
        crate::inside::remove(path)
    }
}

/// Whether Windows refused because of a program that has something of it open:
/// an antivirus reads for an instant what was just written, and Windows says
/// then that access is denied, or that it is in use. It is tried again.
fn is_held(e: &trash::Error) -> bool {
    const ACCESS_DENIED: u32 = 0x8027_0021;
    const IN_USE: u32 = 0x8027_0027;
    matches!(e, trash::Error::Os { code, .. } if [ACCESS_DENIED, IN_USE].contains(&code.cast_unsigned()))
}

/// Why the trash refused, without the names its code has for it.
fn reason(e: &trash::Error) -> String {
    match e {
        trash::Error::Os { description, .. } | trash::Error::Unknown { description } => description
            .strip_prefix("windows error: ")
            .unwrap_or(description)
            .to_owned(),
        _ => e.to_string(),
    }
}

/// What a trash of another disk has of `path` after a failure: it copies
/// first, then deletes. It forgets then where the copy came from, and no
/// window of the system shows such a copy.
#[cfg(all(unix, not(target_os = "macos")))]
fn hidden_in_trash(path: &Path, since: std::time::SystemTime) -> Option<PathBuf> {
    let name = path.file_name()?;
    let folders = trash::os_limited::trash_folders().ok()?;
    folders.iter().find_map(|t| untold_copy(t, name, since))
}

#[cfg(not(all(unix, not(target_os = "macos"))))]
fn hidden_in_trash(_: &Path, _: std::time::SystemTime) -> Option<PathBuf> {
    None
}

/// In a trash folder, the copy named `name`, or `name.2`…, made since then
/// and that has no file to say where it came from.
#[cfg(all(unix, not(target_os = "macos")))]
fn untold_copy(
    trash: &Path,
    name: &std::ffi::OsStr,
    since: std::time::SystemTime,
) -> Option<PathBuf> {
    // The dates of a disk can be a little behind the clock.
    let since = since.checked_sub(std::time::Duration::from_secs(2))?;
    for entry in std::fs::read_dir(trash.join("files")).ok()?.flatten() {
        let found = entry.file_name();
        let rest = found
            .as_encoded_bytes()
            .strip_prefix(name.as_encoded_bytes());
        let is_named = rest.is_some_and(|rest| match rest {
            [] => true,
            [b'.', digits @ ..] => !digits.is_empty() && digits.iter().all(u8::is_ascii_digit),
            _ => false,
        });
        if !is_named {
            continue;
        }
        let mut info = found.clone();
        info.push(".trashinfo");
        let is_new = std::fs::symlink_metadata(entry.path())
            .and_then(|meta| meta.modified())
            .is_ok_and(|made| made >= since);
        if is_new && !trash.join("info").join(info).exists() {
            return Some(entry.path());
        }
    }
    None
}

/// The size of everything under a folder, in bytes: the links themselves,
/// not where they lead. What cannot be read is not counted, and once `stop`
/// is set, only what was counted so far is given.
pub fn folder_size(dir: &Path, stop: &AtomicBool) -> u64 {
    let mut total = 0;
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        let Ok(entries) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in entries.flatten() {
            let Ok(meta) = e.metadata() else { continue };
            if meta.is_dir() {
                todo.push(e.path());
            } else {
                total += meta.len();
            }
        }
    }
    total
}

/// Where a path was once something above it was renamed: `from` and
/// everything in it moves to `to`.
pub fn moved(path: &Path, from: &Path, to: &Path) -> Option<PathBuf> {
    let rest = path.strip_prefix(from).ok()?;
    Some(if rest.as_os_str().is_empty() {
        to.to_path_buf()
    } else {
        to.join(rest)
    })
}

/// A name free in `dir` for a copy of `name`: `notes.md` gives
/// `notes copy.md`, then `notes copy 2.md`; a folder `src` gives `src copy`.
pub fn copy_path(dir: &Path, name: &str, is_dir: bool) -> PathBuf {
    let (stem, ext) = match name.rfind('.') {
        Some(dot) if dot > 0 && !is_dir => (&name[..dot], &name[dot..]),
        _ => (name, ""),
    };
    let free = |candidate: String| {
        let p = dir.join(candidate);
        (std::fs::symlink_metadata(&p).is_err()).then_some(p)
    };
    if let Some(p) = free(name.to_owned()) {
        return p;
    }
    if let Some(p) = free(format!("{stem} copy{ext}")) {
        return p;
    }
    let mut n: u64 = 2;
    loop {
        if let Some(p) = free(format!("{stem} copy {n}{ext}")) {
            return p;
        }
        n += 1;
    }
}

/// Where a file or a folder copied or cut goes when pasted in `dir`: its
/// own name if free, else a name for a copy. `None` when it cannot go
/// there: a folder into itself, or something cut pasted where it is.
pub fn paste_path(from: &Path, dir: &Path, cut: bool) -> Option<PathBuf> {
    let name = from.file_name()?.to_string_lossy().into_owned();
    if from.is_dir() && dir.starts_with(from) {
        return None;
    }
    if cut && from.parent() == Some(dir) {
        return None;
    }
    if cut {
        let to = dir.join(&name);
        return std::fs::symlink_metadata(&to).is_err().then_some(to);
    }
    Some(copy_path(dir, &name, from.is_dir()))
}

/// Copies a file, or a folder and all it holds, to `to`, which must not
/// exist. Links are copied as links, not followed. It counts in `done` the
/// files and links copied, and stops when `cancel` becomes true: what was
/// copied is then removed, and the error is
/// [`std::io::ErrorKind::Interrupted`].
pub(crate) fn copy_all(
    from: &Path,
    to: &Path,
    done: &AtomicUsize,
    cancel: &AtomicBool,
) -> std::io::Result<()> {
    if std::fs::symlink_metadata(to).is_ok() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            readable(to),
        ));
    }
    if to.starts_with(from) && from.is_dir() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            readable(from),
        ));
    }
    let result = copy_one(from, to, done, cancel);
    if result.is_err() {
        // Nothing half copied stays behind.
        let _ = if std::fs::symlink_metadata(to).is_ok_and(|m| m.is_dir()) {
            std::fs::remove_dir_all(to)
        } else {
            std::fs::remove_file(to)
        };
    }
    result
}

fn copy_one(
    from: &Path,
    to: &Path,
    done: &AtomicUsize,
    cancel: &AtomicBool,
) -> std::io::Result<()> {
    if cancel.load(Ordering::Relaxed) {
        return Err(std::io::ErrorKind::Interrupted.into());
    }
    let meta = std::fs::symlink_metadata(from)?;
    if meta.file_type().is_symlink() {
        let target = std::fs::read_link(from)?;
        done.fetch_add(1, Ordering::Relaxed);
        #[cfg(unix)]
        return std::os::unix::fs::symlink(target, to);
        #[cfg(windows)]
        return if from.is_dir() {
            std::os::windows::fs::symlink_dir(target, to)
        } else {
            std::os::windows::fs::symlink_file(target, to)
        };
    }
    if meta.is_dir() {
        std::fs::create_dir(to)?;
        for entry in std::fs::read_dir(from)? {
            let entry = entry?;
            copy_one(&entry.path(), &to.join(entry.file_name()), done, cancel)?;
        }
        Ok(())
    } else {
        std::fs::copy(from, to)?;
        done.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vyron-ops-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn a_copy_the_trash_does_not_show_is_found() {
        let trash = temp("untold");
        for name in ["files/app", "files/app.2", "files/app.toml", "info"] {
            std::fs::create_dir_all(trash.join(name)).unwrap();
        }
        let info = |name: &str| trash.join("info").join(format!("{name}.trashinfo"));
        std::fs::write(info("app"), "").unwrap();
        let now = std::time::SystemTime::now();
        let find = |since| untold_copy(&trash, "app".as_ref(), since);
        assert_eq!(find(now), Some(trash.join("files/app.2")));
        // One of another day is not of this time.
        assert_eq!(find(now + std::time::Duration::from_secs(60)), None);
        std::fs::write(info("app.2"), "").unwrap();
        assert_eq!(find(now), None);
        let _ = std::fs::remove_dir_all(&trash);
    }

    #[test]
    fn only_what_a_program_holds_is_given_again_to_the_trash() {
        let refused = |code: u32| trash::Error::Os {
            code: code.cast_signed(),
            description: format!("windows error: C:\\app: no ({code:#010x})"),
        };
        assert!(is_held(&refused(0x8027_0021)) && is_held(&refused(0x8027_0027)));
        // Too large for the trash: waiting changes nothing.
        assert!(!is_held(&refused(0x8027_0031)));
        assert_eq!(reason(&refused(0x8027_0021)), "C:\\app: no (0x80270021)");
        let told = trash::Error::Unknown {
            description: "it is full".into(),
        };
        assert!(!is_held(&told));
        assert_eq!(reason(&told), "it is full");
    }

    #[test]
    fn new_names_are_checked() {
        let dir = temp("new");
        std::fs::write(dir.join("a.rs"), "").unwrap();
        assert_eq!(new_path(&dir, "  "), Err(NameProblem::Empty));
        assert_eq!(
            new_path(&dir, "a.rs"),
            Err(NameProblem::Exists(dir.join("a.rs")))
        );
        assert_eq!(new_path(&dir, "../b.rs"), Err(NameProblem::Outside));
        assert_eq!(new_path(&dir, "b?.rs"), Err(NameProblem::Character('?')));
        assert_eq!(new_path(&dir, "b.rs"), Ok(dir.join("b.rs")));
        assert_eq!(
            new_path(&dir, "src/ui/view.rs"),
            Ok(dir.join("src").join("ui").join("view.rs"))
        );
    }

    #[test]
    fn renames_stay_in_their_folder() {
        let dir = temp("rename");
        std::fs::write(dir.join("a.rs"), "").unwrap();
        std::fs::write(dir.join("b.rs"), "").unwrap();
        let a = dir.join("a.rs");
        assert_eq!(renamed_path(&a, "x/y.rs"), Err(NameProblem::Separator));
        assert_eq!(
            renamed_path(&a, "b.rs"),
            Err(NameProblem::Exists(dir.join("b.rs")))
        );
        assert_eq!(
            renamed_path(&a, "A.rs"),
            Ok(dir.join("A.rs")),
            "only the case"
        );
        assert_eq!(renamed_path(&a, ".."), Err(NameProblem::Outside));
        assert_eq!(renamed_path(&a, "c.rs"), Ok(dir.join("c.rs")));
    }

    #[test]
    fn create_and_rename() {
        let dir = temp("create");
        let file = dir.join("src/ui/view.rs");
        create_file(&file).unwrap();
        assert!(file.is_file());
        assert!(create_file(&file).is_err(), "never over a file");
        create_folder(&dir.join("docs/notes")).unwrap();
        assert!(dir.join("docs/notes").is_dir());
        rename(&dir.join("src"), &dir.join("lib")).unwrap();
        assert!(dir.join("lib/ui/view.rs").is_file());
    }

    #[test]
    fn the_size_of_a_folder_is_that_of_all_its_files() {
        let dir = temp("size");
        std::fs::create_dir_all(dir.join("a/b")).unwrap();
        std::fs::write(dir.join("one.bin"), [0; 1000]).unwrap();
        std::fs::write(dir.join("a/b/two.bin"), [0; 234]).unwrap();
        let go = AtomicBool::new(false);
        assert_eq!(folder_size(&dir, &go), 1234);
        assert_eq!(folder_size(&dir.join("not-there"), &go), 0);
        // What a link leads to is counted where it is.
        #[cfg(unix)]
        {
            let link = dir.join("a/link");
            std::os::unix::fs::symlink(&dir, &link).unwrap();
            let own = std::fs::symlink_metadata(&link).unwrap().len();
            assert_eq!(folder_size(&dir, &go), 1234 + own);
        }
        assert_eq!(folder_size(&dir, &AtomicBool::new(true)), 0);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn paths_follow_a_rename() {
        let (from, to) = (Path::new("/p/src"), Path::new("/p/lib"));
        assert_eq!(
            moved(Path::new("/p/src/a.rs"), from, to),
            Some(PathBuf::from("/p/lib/a.rs"))
        );
        assert_eq!(moved(from, from, to), Some(to.to_path_buf()));
        assert_eq!(moved(Path::new("/p/srcs/a.rs"), from, to), None);
    }

    #[test]
    fn copies_get_a_free_name() {
        let dir = temp("copyname");
        std::fs::write(dir.join("notes.md"), "").unwrap();
        assert_eq!(
            copy_path(&dir, "notes.md", false),
            dir.join("notes copy.md")
        );
        std::fs::write(dir.join("notes copy.md"), "").unwrap();
        assert_eq!(
            copy_path(&dir, "notes.md", false),
            dir.join("notes copy 2.md")
        );
        assert_eq!(copy_path(&dir, "new.md", false), dir.join("new.md"));
        std::fs::create_dir(dir.join("v1.2")).unwrap();
        assert_eq!(copy_path(&dir, "v1.2", true), dir.join("v1.2 copy"));
        std::fs::write(dir.join(".env"), "").unwrap();
        assert_eq!(copy_path(&dir, ".env", false), dir.join(".env copy"));
    }

    #[test]
    fn a_folder_is_copied_with_all_it_holds() {
        let dir = temp("copyall");
        std::fs::create_dir_all(dir.join("src/deep")).unwrap();
        std::fs::write(dir.join("src/a.rs"), "fn a() {}").unwrap();
        std::fs::write(dir.join("src/deep/b.rs"), "fn b() {}").unwrap();
        let copy = |from: &str, to: &str| {
            let (done, stop) = (AtomicUsize::new(0), AtomicBool::new(false));
            copy_all(&dir.join(from), &dir.join(to), &done, &stop)
        };
        copy("src", "src copy").unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.join("src copy/deep/b.rs")).unwrap(),
            "fn b() {}"
        );
        assert!(dir.join("src/a.rs").exists(), "the original stays");
        // Never over something, never into itself.
        assert!(copy("src", "src copy").is_err());
        assert!(copy("src", "src/deep/src").is_err());
    }

    #[test]
    fn a_copy_counts_its_files_and_a_stopped_copy_leaves_nothing() {
        let dir = temp("copywith");
        std::fs::create_dir_all(dir.join("out/deep")).unwrap();
        for k in 0..5 {
            std::fs::write(dir.join(format!("out/{k}.txt")), "x").unwrap();
            std::fs::write(dir.join(format!("out/deep/{k}.txt")), "y").unwrap();
        }
        let done = AtomicUsize::new(0);
        copy_all(
            &dir.join("out"),
            &dir.join("a"),
            &done,
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(done.load(Ordering::Relaxed), 10);
        assert!(dir.join("a/deep/4.txt").is_file());

        // Stopped: the error says so, and the half copy is gone.
        let done = AtomicUsize::new(0);
        let stopped = copy_all(
            &dir.join("out"),
            &dir.join("b"),
            &done,
            &AtomicBool::new(true),
        );
        assert_eq!(stopped.unwrap_err().kind(), std::io::ErrorKind::Interrupted);
        assert!(!dir.join("b").exists());
        assert!(dir.join("out/deep/4.txt").is_file(), "the original stays");
    }

    #[test]
    fn where_a_paste_goes() {
        let dir = temp("paste");
        std::fs::create_dir_all(dir.join("src/inner")).unwrap();
        std::fs::create_dir_all(dir.join("docs")).unwrap();
        std::fs::write(dir.join("src/a.rs"), "").unwrap();
        let a = dir.join("src/a.rs");
        // Copied: next to itself as a copy, elsewhere with its name.
        assert_eq!(
            paste_path(&a, &dir.join("src"), false),
            Some(dir.join("src/a copy.rs"))
        );
        assert_eq!(
            paste_path(&a, &dir.join("docs"), false),
            Some(dir.join("docs/a.rs"))
        );
        // Cut: moved elsewhere, nothing to do where it is.
        assert_eq!(
            paste_path(&a, &dir.join("docs"), true),
            Some(dir.join("docs/a.rs"))
        );
        assert_eq!(paste_path(&a, &dir.join("src"), true), None);
        // A folder never goes into itself.
        assert_eq!(
            paste_path(&dir.join("src"), &dir.join("src/inner"), false),
            None
        );
        assert_eq!(paste_path(&dir.join("src"), &dir.join("src"), true), None);
        // A cut over a name taken does not overwrite.
        std::fs::write(dir.join("docs/a.rs"), "").unwrap();
        assert_eq!(paste_path(&a, &dir.join("docs"), true), None);
    }
}
