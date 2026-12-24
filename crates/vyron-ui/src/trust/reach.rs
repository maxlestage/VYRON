//! How far the trust in a folder goes. It goes to all a project holds, its
//! submodules and its packages too. But a folder that only groups projects,
//! as the home folder, a drive or `~/dev`, says nothing of each of them: one
//! of these asks for itself, also when the folder was trusted long ago.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// What a folder is, for the trust in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reach {
    /// The home folder, a drive, a disk, a root: it holds anything. It is
    /// trusted for itself, and never for a folder opened inside.
    Wide,
    /// No project of its own, it may group some: each one asks for itself.
    Group,
    /// A project without Git: what it holds is its own, but for another
    /// Git repository.
    Plain,
    /// In a Git repository: all it holds is its own, submodules included.
    Repository,
}

/// The files at the top of a project that the rest of VYRON does not name:
/// see [`signs`] for the others.
const MANIFESTS: &[&str] = &[
    "deno.json",
    "deno.jsonc",
    "setup.cfg",
    "Pipfile",
    "settings.gradle",
    "meson.build",
    "SConstruct",
    "Rakefile",
    "MODULE.bazel",
    "WORKSPACE",
    "project.godot",
    "*.uproject",
    "*.vcxproj",
    "*.xcodeproj",
];

/// Where Mercurial, Subversion, Jujutsu and Bazaar keep what is theirs.
const CHECKOUTS: [&str; 4] = [".hg", ".svn", ".jj", ".bzr"];

/// The files that make a folder a project: those the language servers look
/// for, those the tasks are read from, and the [`MANIFESTS`].
struct Signs {
    names: HashSet<String>,
    /// Without their point.
    extensions: HashSet<String>,
}

/// A name of a file as this system tells it from another.
fn named(name: &str) -> String {
    if cfg!(any(windows, target_os = "macos")) {
        name.to_lowercase()
    } else {
        name.to_owned()
    }
}

fn signs() -> &'static Signs {
    static SIGNS: OnceLock<Signs> = OnceLock::new();
    SIGNS.get_or_init(|| {
        let all = vyron_lsp::servers::markers()
            .chain(vyron_filesystem::tasks::files())
            .chain(MANIFESTS.iter().copied());
        let (extensions, names): (Vec<_>, Vec<_>) = all.partition(|m| m.starts_with("*."));
        Signs {
            names: names.into_iter().map(named).collect(),
            extensions: extensions.iter().map(|m| named(&m[2..])).collect(),
        }
    })
}

/// Whether `folder` is the top of a Git repository: its own, a worktree or
/// a submodule (where `.git` is a file), or one without files.
fn has_git(folder: &Path) -> bool {
    folder.join(".git").exists()
        || (folder.join("HEAD").is_file()
            && folder.join("objects").is_dir()
            && folder.join("refs").is_dir())
}

/// Whether another tool than Git keeps the history of `folder`.
fn is_checkout(folder: &Path) -> bool {
    CHECKOUTS.iter().any(|name| folder.join(name).exists())
}

/// Whether `folder` holds one of the [`signs`] of a project. `hidden` counts
/// the settings of a tool too, as `.luarc.json`.
fn has_manifest(folder: &Path, hidden: bool) -> bool {
    let signs = signs();
    let entries = match std::fs::read_dir(folder) {
        Ok(entries) => entries,
        // It may be one: nobody can say it is not.
        Err(e) => return e.kind() == std::io::ErrorKind::PermissionDenied,
    };
    entries.flatten().any(|entry| {
        let name = named(&entry.file_name().to_string_lossy());
        if !hidden && name.starts_with('.') {
            return false;
        }
        signs.names.contains(&name)
            || name
                .rsplit_once('.')
                .is_some_and(|(_, extension)| signs.extensions.contains(extension))
    })
}

/// Whether `folder` is a project of its own: it asks for the trust of the
/// person, wherever it is kept.
fn is_project(folder: &Path) -> bool {
    has_git(folder)
        || is_checkout(folder)
        || folder.join(vyron_filesystem::tasks::USER_FILE).exists()
        || has_manifest(folder, true)
}

/// Whether `folder`, in no Git repository, is one project with all it holds.
/// The settings of a tool are not enough: some keep theirs at the top of all
/// their projects.
fn is_whole(folder: &Path) -> bool {
    has_manifest(folder, false) || is_checkout(folder)
}

/// A path to compare: Windows and macOS see no difference between `Nora`
/// and `nora`, and Windows writes a path in two ways, with `\\?\` or not.
fn folded(path: &Path) -> PathBuf {
    if cfg!(any(windows, target_os = "macos")) {
        let path = vyron_core::process::unmarked(path);
        PathBuf::from(path.to_string_lossy().to_lowercase())
    } else {
        path.to_path_buf()
    }
}

/// Whether `folder` is where a disk, a key or a share is: `/mnt/x`,
/// `/media/nora/x`, `/Volumes/X`, or any other place one is mounted.
fn is_disk(folder: &Path) -> bool {
    let names: Vec<String> = folder
        .iter()
        .map(|n| n.to_string_lossy().to_lowercase())
        .collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let usual = match names.as_slice() {
        ["/", "mnt" | "volumes", rest @ ..] => rest.len() <= 1,
        ["/", "media", rest @ ..] | ["/", "run", "media", rest @ ..] => rest.len() <= 2,
        _ => false,
    };
    usual || is_mounted(folder)
}

/// Whether another disk begins at `folder`.
#[cfg(unix)]
fn is_mounted(folder: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let disk = |p: &Path| std::fs::metadata(p).ok().map(|m| m.dev());
    let above = folder.parent().and_then(disk);
    above.is_some() && disk(folder).is_some_and(|d| Some(d) != above)
}

/// Whether another disk begins at `folder`: on Windows it has its letter,
/// and is a root.
#[cfg(not(unix))]
fn is_mounted(_: &Path) -> bool {
    false
}

/// Whether `folder` is so wide that trusting it says nothing of the folders
/// inside. `home` is the folder of the person.
fn is_wide(folder: &Path, home: Option<&Path>) -> bool {
    // `/`, `C:\`, or `\\server\share`.
    if folder.parent().is_none() {
        return true;
    }
    let (plain, home) = (folded(folder), home.map(folded));
    // The home, and what holds it: even with a Git repository of its own,
    // where some keep their settings.
    if home.as_ref().is_some_and(|h| h.starts_with(&plain)) {
        return true;
    }
    // The home of someone else.
    let homes = home.as_deref().and_then(Path::parent);
    let beside = homes.is_some_and(|h| h.parent().is_some() && plain.parent() == Some(h));
    // A project may be a disk by itself, as in a container.
    (beside || is_disk(folder)) && !has_git(folder) && !is_whole(folder)
}

impl Reach {
    /// What `folder` is, its path canonical.
    pub(crate) fn of(folder: &Path, home: Option<&Path>) -> Reach {
        if is_wide(folder, home) {
            return Reach::Wide;
        }
        // The Git repository of a home is not that of its projects.
        let above = || folder.ancestors().take_while(|f| !is_wide(f, home));
        if above().any(has_git) {
            Reach::Repository
        } else if is_whole(folder) || above().any(is_checkout) {
            Reach::Plain
        } else {
            Reach::Group
        }
    }
}

/// The widest folder between `trusted` and `place`, itself included, that
/// `is_own` says is another project.
fn first(trusted: &Path, place: &Path, is_own: fn(&Path) -> bool) -> Option<PathBuf> {
    let mut at = trusted.to_path_buf();
    for name in place.strip_prefix(trusted).ok()? {
        at.push(name);
        if is_own(&at) {
            return Some(at);
        }
    }
    None
}

/// The project that asks for its own trust when `place` (a file, or a
/// folder) is used while `trusted` is open: none when the trust in
/// `trusted` is enough.
pub(crate) fn apart(trusted: &Path, reach: Reach, place: &Path) -> Option<PathBuf> {
    match reach {
        Reach::Repository => None,
        // The parts of one project often have a manifest each, and no
        // repository of their own: `front/package.json`, `back/go.mod`.
        Reach::Plain => first(trusted, place, has_git),
        // Nothing says that these are parts of one project.
        Reach::Group | Reach::Wide => first(trusted, place, is_project),
    }
}

/// Whether `folder` is `other` or is in it, as this system compares paths.
pub(super) fn is_in(folder: &Path, other: &Path) -> bool {
    folded(folder).starts_with(folded(other))
}

/// Whether the trust in `trusted` is enough to open `folder`, which it
/// holds.
pub(crate) fn covers(trusted: &Path, reach: Reach, folder: &Path) -> bool {
    if !folder.starts_with(trusted) {
        return false;
    }
    folder == trusted || reach != Reach::Wide && apart(trusted, reach, folder).is_none()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A home with projects, removed at the end.
    struct Home(PathBuf);

    impl Home {
        fn new(name: &str) -> Home {
            let dir =
                std::env::temp_dir().join(format!("vyron-reach-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join("nora")).unwrap();
            Home(std::fs::canonicalize(&dir).unwrap().join("nora"))
        }

        /// A folder of the home, with these files (a `/` ends a folder).
        fn folder(&self, name: &str, files: &[&str]) -> PathBuf {
            let folder = self.0.join(name);
            std::fs::create_dir_all(&folder).unwrap();
            for file in files {
                if file.ends_with('/') {
                    std::fs::create_dir_all(folder.join(file)).unwrap();
                } else {
                    std::fs::write(folder.join(file), "").unwrap();
                }
            }
            folder
        }

        fn of(&self, folder: &Path) -> Reach {
            Reach::of(folder, Some(&self.0))
        }

        fn covers(&self, trusted: &Path, folder: &Path) -> bool {
            covers(trusted, self.of(trusted), folder)
        }
    }

    impl Drop for Home {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(self.0.parent().unwrap());
        }
    }

    #[test]
    fn a_very_wide_folder_is_trusted_for_itself_only() {
        let home = Home::new("wide");
        // Even kept in Git, as some do for their settings.
        home.folder("", &[".git/", "package.json"]);
        let notes = home.folder("notes", &["a.md"]);
        let shop = home.folder("shop", &["package.json"]);
        let root = home.0.ancestors().last().unwrap();
        for wide in [home.0.as_path(), home.0.parent().unwrap(), root] {
            assert_eq!(home.of(wide), Reach::Wide, "{}", wide.display());
            assert!(home.covers(wide, wide));
            assert!(!home.covers(wide, &notes) && !home.covers(wide, &shop));
        }
        // Open, it still says nothing of the projects it holds.
        let reach = home.of(&home.0);
        assert_eq!(apart(&home.0, reach, &notes.join("a.md")), None);
        let file = shop.join("src/a.js");
        assert_eq!(apart(&home.0, reach, &file), Some(shop.clone()));
        // The repository of the home is not that of its folders.
        assert_eq!(home.of(&notes), Reach::Group);
        // Someone else's home, unless it is a project.
        let other = home.0.with_file_name("paul");
        std::fs::create_dir_all(&other).unwrap();
        assert_eq!(home.of(&other), Reach::Wide);
        std::fs::write(other.join("go.mod"), "").unwrap();
        assert_eq!(home.of(&other), Reach::Plain);
    }

    #[test]
    fn a_folder_that_groups_projects_does_not_answer_for_them() {
        let home = Home::new("group");
        let dev = home.folder("dev", &[]);
        let clone = home.folder("dev/clone", &[".git/", "src/"]);
        let app = home.folder("dev/app", &["Cargo.toml"]);
        let notes = home.folder("dev/notes/deep", &[]);
        assert_eq!(home.of(&dev), Reach::Group);
        assert!(!home.covers(&dev, &clone));
        assert!(!home.covers(&dev, &clone.join("src")));
        assert!(!home.covers(&dev, &app));
        assert!(home.covers(&dev, &notes));
        // It says no more of them while it is open: an archive extracted
        // there has no repository, and builds as well.
        let reach = home.of(&dev);
        let file = clone.join("src/a.py");
        assert_eq!(apart(&dev, reach, &file), Some(clone));
        assert_eq!(apart(&dev, reach, &app.join("build.rs")), Some(app));
        assert_eq!(apart(&dev, reach, &notes.join("a.md")), None);
        // One kept without its files is a repository too.
        let bare = home.folder("dev/kept.git", &["HEAD", "objects/", "refs/"]);
        assert!(!home.covers(&dev, &bare));
    }

    /// A file that VYRON would start something for makes a project, whatever
    /// the language: a server or a task added later is known here at once.
    #[test]
    fn whatever_vyron_starts_something_for_is_a_project() {
        let home = Home::new("signs");
        let dev = home.folder("dev", &[]);
        let user = vyron_filesystem::tasks::USER_FILE;
        let all = vyron_lsp::servers::markers()
            .chain(vyron_filesystem::tasks::files())
            .chain(MANIFESTS.iter().copied())
            .chain(CHECKOUTS)
            .chain(["Shop.csproj", "Shop.sln", user]);
        for (i, sign) in all.enumerate() {
            let shop = home.folder(&format!("dev/shop-{i}"), &[]);
            assert!(home.covers(&dev, &shop), "before {sign}");
            let file = shop.join(sign.replace('*', "Shop"));
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, "").unwrap();
            assert!(!home.covers(&dev, &shop), "{sign}");
            // Trusted, it answers for its folders, but a hidden file does
            // not make one project of all it is beside.
            let own = home.of(&shop);
            let hidden = sign.starts_with('.') && !CHECKOUTS.contains(&sign);
            assert_eq!(own == Reach::Group, hidden, "{sign}: {own:?}");
        }
    }

    #[test]
    fn a_checkout_of_another_tool_than_git_is_one_project() {
        for tool in CHECKOUTS {
            let home = Home::new(&tool[1..]);
            let mono = home.folder("dev/mono", &[&format!("{tool}/")]);
            let api = home.folder("dev/mono/services/api", &["go.mod"]);
            assert_eq!(home.of(&mono), Reach::Plain, "{tool}");
            assert!(home.covers(&mono, &api), "{tool}: it does not ask again");
            // Nor does a part of it trusted alone, for its own parts.
            assert!(home.covers(&mono.join("services"), &api), "{tool}");
            assert!(!home.covers(&home.0.join("dev"), &mono), "{tool}");
            let other = home.folder("dev/mono/vendor/lib", &[".git/"]);
            assert!(!home.covers(&mono, &other), "{tool}");
        }
    }

    #[test]
    fn a_project_answers_for_all_it_holds() {
        let home = Home::new("project");
        // A submodule, a package, a clone of the tools.
        let shop = home.folder("shop", &[".git/", "package.json"]);
        let theme = home.folder("shop/theme", &[".git", "package.json"]);
        let api = home.folder("shop/packages/api", &["go.mod"]);
        assert_eq!(home.of(&shop), Reach::Repository);
        assert!(home.covers(&shop, &theme) && home.covers(&shop, &api));
        assert_eq!(apart(&shop, home.of(&shop), &theme.join("a.js")), None);
        // A part of it, trusted alone.
        let packages = shop.join("packages");
        assert_eq!(home.of(&packages), Reach::Repository);
        assert!(home.covers(&packages, &api) && !home.covers(&packages, &shop));
        // Without Git, its packages are still its own, another repository
        // is not.
        let plain = home.folder("plain", &["Cargo.toml"]);
        let part = home.folder("plain/crates/a", &["Cargo.toml"]);
        let other = home.folder("plain/other", &[".git/"]);
        assert!(home.covers(&plain, &part) && !home.covers(&plain, &other));
        assert_eq!(home.of(&plain), Reach::Plain);
        let file = other.join("a.py");
        assert_eq!(apart(&plain, Reach::Plain, &file), Some(other));
    }

    #[cfg(unix)]
    #[test]
    fn disks_and_shares_are_wide() {
        for disk in [
            "/",
            "/mnt",
            "/mnt/x",
            "/media/nora",
            "/media/nora/KEY",
            "/run/media/nora/KEY",
            "/Volumes",
            "/Volumes/KEY",
        ] {
            assert!(is_wide(Path::new(disk), None), "{disk}");
        }
        for folder in ["/mnt/x/shop", "/media/nora/KEY/shop", "/srv/no-such/shop"] {
            assert!(!is_wide(Path::new(folder), None), "{folder}");
        }
        assert!(is_wide(Path::new("/home"), Some(Path::new("/home/nora"))));
        // `/root` is a home beside `/`, whose folders are not homes.
        let srv = Path::new("/no-such-folder");
        assert!(!is_wide(srv, Some(Path::new("/root"))));
    }

    #[cfg(windows)]
    #[test]
    fn drives_and_shares_are_wide() {
        let home = Some(Path::new(r"C:\Users\Nora"));
        for folder in [
            r"D:\",
            r"\\?\D:\",
            r"\\server\share\",
            r"\\?\UNC\server\share\",
            r"\\?\C:\users\nora",
            r"c:\USERS",
        ] {
            assert!(is_wide(Path::new(folder), home), "{folder}");
        }
        for folder in [r"D:\shop", r"\\?\UNC\server\share\shop"] {
            assert!(!is_wide(Path::new(folder), home), "{folder}");
        }
    }

    /// A folder trusted under one of its names is trusted under the other,
    /// even when programs only take the long one.
    #[cfg(windows)]
    #[test]
    fn the_two_ways_to_write_a_folder_are_compared_as_one() {
        let deep = format!(r"C:\{}\shop", "a".repeat(300));
        for (marked, usual) in [
            (r"\\?\C:\Shop", r"c:\shop"),
            (r"\\?\UNC\Server\share\shop", r"\\server\share\shop"),
            (r"\\?\C:\shop\aux", r"C:\shop\aux"),
            (&format!(r"\\?\{deep}"), &deep),
        ] {
            assert_eq!(folded(Path::new(marked)), folded(Path::new(usual)));
        }
        let other = folded(Path::new(r"\\?\D:\shop"));
        assert_ne!(other, folded(Path::new(r"C:\shop")));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_case_of_the_home_does_not_matter() {
        let home = Some(Path::new("/Users/nora"));
        assert!(is_wide(Path::new("/users/Nora"), home));
        assert!(is_wide(Path::new("/USERS"), home));
    }
}
