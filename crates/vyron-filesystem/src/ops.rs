//! What the explorer does to files: create, rename, put in the trash.
//! The name the user typed is checked first, for a message that says what
//! is wrong rather than an error of the system.

use std::path::{Component, Path, PathBuf};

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
pub fn create_file(path: &Path) -> std::io::Result<()> {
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
pub fn create_folder(path: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(path)
}

/// Renames a file or a folder.
pub fn rename(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::rename(from, to)
}

/// Puts a file or a folder in the trash of the system.
pub fn to_trash(path: &Path) -> Result<(), String> {
    trash::delete(path).map_err(|e| e.to_string())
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

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vyron-ops-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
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
    fn paths_follow_a_rename() {
        let (from, to) = (Path::new("/p/src"), Path::new("/p/lib"));
        assert_eq!(
            moved(Path::new("/p/src/a.rs"), from, to),
            Some(PathBuf::from("/p/lib/a.rs"))
        );
        assert_eq!(moved(from, from, to), Some(to.to_path_buf()));
        assert_eq!(moved(Path::new("/p/srcs/a.rs"), from, to), None);
    }
}
