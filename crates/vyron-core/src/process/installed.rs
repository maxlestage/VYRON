//! Where the tools that install programs for one person put them, and whether
//! a program found there can start.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// The folders of the installers and of the managers of versions, read in
/// their documentation on 2026-12-23: those a shell adds to its `PATH` from
/// the files of the person, that VYRON opened from the desktop does not read.
///
/// Only full paths that a `PATH` can hold: a program found in another one
/// could not be given it.
pub(super) fn folders(home: Option<&Path>) -> Vec<PathBuf> {
    let set = |name: &str| {
        let value = std::env::var_os(name).filter(|value| !value.is_empty());
        value.map(PathBuf::from)
    };
    let local = set("LOCALAPPDATA");
    // Where these tools keep their files, on this system.
    let data = if cfg!(windows) {
        local.clone()
    } else {
        home.map(|home| home.join(".local/share"))
    };
    let mut all = Vec::new();
    if cfg!(windows) {
        all.extend(local.map(|local| local.join("Volta").join("bin")));
    } else {
        all.extend(home.map(|home| home.join(".volta/bin")));
        all.extend(home.map(|home| home.join(".asdf/shims")));
    }
    all.extend(data.as_ref().map(|data| data.join("mise").join("shims")));
    let pnpm = set("PNPM_HOME").or_else(|| {
        if cfg!(target_os = "macos") {
            return home.map(|home| home.join("Library/pnpm"));
        }
        data.map(|data| data.join("pnpm"))
    });
    // Its programs are in `bin`; older versions put them beside it.
    all.extend(pnpm.into_iter().flat_map(|pnpm| [pnpm.join("bin"), pnpm]));
    if !cfg!(windows) {
        let nvm = set("NVM_DIR").or_else(|| home.map(|home| home.join(".nvm")));
        all.extend(nvm.iter().flat_map(|nvm| nodes_of(nvm)));
    }
    if cfg!(target_os = "macos") {
        all.push("/opt/local/bin".into());
    } else if cfg!(target_os = "linux") {
        all.push("/home/linuxbrew/.linuxbrew/bin".into());
    } else if cfg!(windows) {
        all.extend(set("APPDATA").map(|data| data.join("npm")));
    }
    all.extend(super::go::itself());
    all.retain(|folder| folder.is_absolute() && std::env::join_paths([folder]).is_ok());
    all
}

/// The `bin` of each Node.js that nvm installed, the newest first: a program
/// of npm is in the one it was installed with.
fn nodes_of(nvm: &Path) -> Vec<PathBuf> {
    // `v22.1.0`: compared as numbers, 9 comes before 22.
    let version = |name: &str| -> Option<[u64; 3]> {
        let mut parts = name.strip_prefix('v')?.split('.').map(|n| n.parse().ok());
        let version = [parts.next()??, parts.next()??, parts.next()??];
        parts.next().is_none().then_some(version)
    };
    let entries = std::fs::read_dir(nvm.join("versions/node"));
    let mut found: Vec<_> = (entries.into_iter().flatten().flatten())
        .filter_map(|entry| Some((version(entry.file_name().to_str()?)?, entry.path())))
        .collect();
    found.sort_unstable_by(|a, b| b.cmp(a));
    found
        .into_iter()
        .map(|(_, path)| path.join("bin"))
        .collect()
}

/// Whether the system may start this file: on Unix, somebody may run it; on
/// Windows, it has one of the endings of a program. Not all those of
/// `PATHEXT`: it names scripts that only a shell knows how to start.
pub fn can_run(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        let ending = path.extension().and_then(OsStr::to_str);
        let starts = ["exe", "com", "cmd", "bat"];
        path.is_file() && ending.is_some_and(|e| starts.iter().any(|s| e.eq_ignore_ascii_case(s)))
    }
}

/// What a script is run by, and where that is: the `X` of its first line
/// `#!/usr/bin/env X`, looked for in the full paths of `path`, or the full
/// path after `#!`. The place is `None` when it is not there.
///
/// `None` when it is no script, or when its first line has another shape:
/// something said missing by mistake would stop a program that works. Always
/// on Windows, which does not read that line.
pub fn interpreter(program: &Path, path: &OsStr) -> Option<(String, Option<PathBuf>)> {
    use std::io::Read;
    /// What the systems read of that line, at most.
    const LONGEST: u64 = 256;
    if cfg!(windows) {
        return None;
    }
    let mut start = Vec::new();
    let file = std::fs::File::open(program).ok()?;
    file.take(LONGEST).read_to_end(&mut start).ok()?;
    let line = start.strip_prefix(b"#!")?;
    // One that is longer could be cut in the middle of the name.
    let line = &line[..line.iter().position(|&b| b == b'\n')?];
    let mut words = std::str::from_utf8(line).ok()?.split_whitespace();
    let first = words.next()?;
    let full = Path::new(first);
    if !full.is_absolute() {
        return None;
    }
    if full.file_name() != Some("env".as_ref()) {
        return Some((
            first.to_owned(),
            Some(full.to_owned()).filter(|p| can_run(p)),
        ));
    }
    let name = match words.next()? {
        "-S" => words.next()?,
        name => name,
    };
    // An option, a variable, or a word that `env -S` reads its own way.
    if name.starts_with('-') || name.contains(['=', '/', '"', '\'', '\\', '$']) {
        return None;
    }
    let place = std::env::split_paths(path)
        .filter(|folder| folder.is_absolute())
        .map(|folder| folder.join(name))
        .find(|place| can_run(place));
    Some((name.to_owned(), place))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// A folder of its own for a test, removed at the end.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Folder {
            let name = format!("vyron-installed-{}-{name}", std::process::id());
            let dir = std::env::temp_dir().join(name);
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Folder(dir)
        }

        /// A file with these rights.
        fn put(&self, path: &str, text: &[u8], mode: u32) -> PathBuf {
            let path = self.0.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, text).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
            path
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_nodes_of_nvm_come_newest_first() {
        let nvm = Folder::new("nvm");
        for name in [
            "v9.11.2", "v22.1.0", "v22.10.0", "system", "v18", "v1.2.3.4", "22.0.0",
        ] {
            std::fs::create_dir_all(nvm.0.join("versions/node").join(name)).unwrap();
        }
        let node = |v: &str| nvm.0.join("versions/node").join(v).join("bin");
        let expected = ["v22.10.0", "v22.1.0", "v9.11.2"].map(node);
        assert_eq!(nodes_of(&nvm.0), expected);
        assert!(nodes_of(&nvm.0.join("none")).is_empty());
    }

    #[test]
    fn the_folders_of_the_managers_are_full_paths() {
        let home = Path::new("/home/nora");
        let found = folders(Some(home));
        assert!(found.contains(&home.join(".volta/bin")), "{found:?}");
        assert!(found.contains(&home.join(".asdf/shims")), "{found:?}");
        assert!(found.contains(&home.join(".local/share/mise/shims")));
        // One that no `PATH` can hold, or that starts from anywhere.
        for home in ["/home/no:ra", "nora"] {
            let found = folders(Some(Path::new(home)));
            let there = |f: &&PathBuf| f.starts_with(home);
            assert_eq!(found.iter().find(there), None);
        }
        assert!(super::super::usual_folders().ends_with(&folders(
            std::env::var_os("HOME").map(PathBuf::from).as_deref()
        )));
    }

    #[test]
    fn a_file_that_cannot_run_is_told_apart() {
        let folder = Folder::new("run");
        assert!(can_run(&folder.put("yes", b"", 0o755)));
        assert!(!can_run(&folder.put("no", b"", 0o644)));
        assert!(!can_run(&folder.0), "a folder is no program");
        assert!(!can_run(&folder.0.join("missing")));
    }

    #[test]
    fn a_script_says_what_it_needs() {
        let folder = Folder::new("script");
        let tool = folder.put("bin/nora-tool", b"", 0o755);
        folder.put("bin/nora-text", b"", 0o644);
        folder.put("empty/x", b"", 0o644);
        let path = std::env::join_paths([folder.0.join("empty"), folder.0.join("bin")]).unwrap();
        let needs = |first: &str| {
            let text = format!("{first}\nrest\n");
            interpreter(&folder.put("script", text.as_bytes(), 0o755), &path)
        };
        let found = Some(("nora-tool".to_owned(), Some(tool.clone())));
        assert_eq!(needs("#!/usr/bin/env nora-tool"), found);
        assert_eq!(needs("#! /usr/bin/env -S nora-tool --quiet"), found);
        let full = tool.to_str().unwrap();
        let itself = Some((full.to_owned(), Some(tool.clone())));
        assert_eq!(needs(&format!("#!{full} -x")), itself);
        // Missing, or there and not a program.
        for name in ["nora-none", "nora-text"] {
            let missing = Some((name.to_owned(), None));
            assert_eq!(needs(&format!("#!/usr/bin/env {name}")), missing);
        }
        let gone = format!("{full}-gone");
        assert_eq!(needs(&format!("#!{gone}")), Some((gone, None)));
        for other in [
            "#!/usr/bin/env -i nora-none",
            "#!/usr/bin/env A=b nora-none",
            "#!/usr/bin/env -S -i nora-none",
            "#!/usr/bin/env -S \"nora none\"",
            "#!/usr/bin/env",
            "#!nora-none",
            "#!",
            "echo Nora",
        ] {
            assert_eq!(needs(other), None, "{other}");
        }
        assert_eq!(needs(&format!("#!/usr/bin/env {}", "n".repeat(300))), None);
        let binary = folder.put("binary", b"\x7fELF\x00\xff\n", 0o755);
        assert_eq!(interpreter(&binary, &path), None);
        // Not from where VYRON was started.
        let script = folder.put("script", b"#!/usr/bin/env nora-tool\n", 0o755);
        let missing = Some(("nora-tool".to_owned(), None));
        assert_eq!(interpreter(&script, OsStr::new("bin:.:")), missing);
    }
}
