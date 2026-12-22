//! The programs of the computer: where one is, and how to stop one with
//! all it started.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The endings of the programs on this system, in their order: none but on
/// Windows.
fn endings() -> Vec<String> {
    if !cfg!(windows) {
        return vec![String::new()];
    }
    let known = std::env::var("PATHEXT").unwrap_or_else(|_| ".EXE;.CMD;.BAT;.COM".into());
    known.split(';').map(str::to_ascii_lowercase).collect()
}

/// The first file of `folders` named `program`, with one of `endings`.
fn first_in(
    folders: impl IntoIterator<Item = PathBuf>,
    program: &str,
    endings: &[String],
) -> Option<PathBuf> {
    folders
        .into_iter()
        .flat_map(|dir| {
            endings
                .iter()
                .map(move |e| dir.join(format!("{program}{e}")))
        })
        .find(|p| p.is_file())
}

/// The folders of `PATH`.
fn path_folders() -> Vec<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path).collect()
}

/// Where `program` is, from the folders of `PATH` alone: what a command
/// typed in a terminal would find.
pub fn find(program: &str) -> Option<PathBuf> {
    first_in(path_folders(), program, &endings())
}

/// Where `program` is, in `PATH` or else in the usual folders: opened from
/// the desktop, VYRON may not know those a terminal knows. The name may
/// carry its ending, or be a full path.
pub fn which(program: &str) -> Option<PathBuf> {
    let given = Path::new(program);
    if given.is_absolute() {
        return given.is_file().then(|| given.to_path_buf());
    }
    let mut endings = endings();
    if cfg!(windows) {
        endings.push(String::new());
    }
    let folders = path_folders().into_iter().chain(usual_folders());
    first_in(folders, program, &endings)
}

/// Folders where programs are often installed but that a window opened
/// from the desktop does not always have in its `PATH`.
pub fn usual_folders() -> Vec<PathBuf> {
    let mut folders = Vec::new();
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from);
    if let Some(home) = &home {
        for sub in [
            ".cargo/bin",
            ".local/bin",
            "go/bin",
            ".npm-global/bin",
            ".dotnet/tools",
            ".bun/bin",
            ".deno/bin",
        ] {
            folders.push(home.join(sub));
        }
    }
    // Where the installer of Rythme puts it: the `PATH` it changes is only
    // that of the programs started later.
    if cfg!(windows)
        && let Some(local) = std::env::var_os("LOCALAPPDATA")
    {
        folders.push(PathBuf::from(local).join("Programs/Rythme/bin"));
    }
    if !cfg!(windows) {
        for f in [
            "/opt/homebrew/bin",
            "/usr/local/bin",
            "/usr/bin",
            "/snap/bin",
        ] {
            folders.push(PathBuf::from(f));
        }
    }
    folders
}

/// The `PATH` of the computer, then the usual folders it lacks: for a
/// command that a person would run from their own terminal.
pub fn wide_path() -> Option<std::ffi::OsString> {
    let mut folders = path_folders();
    for folder in usual_folders() {
        if !folders.contains(&folder) {
            folders.push(folder);
        }
    }
    std::env::join_paths(folders).ok()
}

/// Stops a program and every program it started.
pub fn kill_tree(child: &mut std::process::Child) {
    let pid = child.id().to_string();
    if cfg!(unix) {
        // It leads a process group of its own: the whole group goes.
        let _ = Command::new("kill")
            // The POSIX form: `kill -KILL -<pid>` of procps does nothing.
            .args(["-s", "KILL", "--", &format!("-{pid}")])
            .stderr(Stdio::null())
            .status();
    } else if cfg!(windows) {
        let _ = Command::new("taskkill")
            .args(["/T", "/F", "/PID", &pid])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn a_program_of_the_path_is_found_and_another_is_not() {
        let sh = find("sh").expect("sh is on every Unix");
        assert!(sh.is_file());
        assert!(sh.is_absolute());
        assert_eq!(find("no-such-program-of-nora-petit"), None);
        assert_eq!(which("no-such-program-of-nora-petit"), None);
        // `PATH` comes before the usual folders; a full path is itself.
        assert_eq!(which("sh"), Some(sh.clone()));
        assert_eq!(which(&sh.to_string_lossy()), Some(sh));
        assert_eq!(which("/no/such/folder/sh"), None);
        // The folders of `PATH` stay first, in their order.
        let wide: Vec<_> = std::env::split_paths(&wide_path().unwrap()).collect();
        let path = std::env::var_os("PATH").unwrap();
        let own: Vec<_> = std::env::split_paths(&path).collect();
        assert_eq!(wide[..own.len()], own);
        assert!(usual_folders().iter().all(|f| wide.contains(f)));
    }

    #[cfg(unix)]
    #[test]
    fn a_program_is_stopped_with_what_it_started() {
        use std::io::{BufRead, BufReader, Read};
        // A shell that starts a second program and waits for it, at the
        // head of a group of its own, as the callers start theirs. Both
        // hold the pipe: it ends when the last of them is gone.
        let mut command = Command::new("sh");
        command
            .args(["-c", "sleep 30 & echo started; wait"])
            .stdout(Stdio::piped());
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        let mut child = command.spawn().unwrap();
        let mut out = BufReader::new(child.stdout.take().unwrap());
        // The shell says so once the second program is started.
        let mut line = String::new();
        out.read_line(&mut line).unwrap();
        assert_eq!(line.trim(), "started");
        let start = std::time::Instant::now();
        kill_tree(&mut child);
        // Were the second program still there, the pipe would stay open
        // until it ends by itself, thirty seconds later.
        let mut rest = Vec::new();
        out.read_to_end(&mut rest).unwrap();
        assert!(
            start.elapsed() < std::time::Duration::from_secs(10),
            "the second program outlived the first"
        );
    }
}
