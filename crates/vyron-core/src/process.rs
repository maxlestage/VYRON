//! The programs of the computer: where one is, how to start one without a
//! window, how to give a command to the shell, how to run one to its end and
//! know how it ended, what runs at this moment, and how to stop a program with all it started, at the
//! latest when VYRON closes.

mod aim;
mod closing;
mod folder;
mod go;
mod output;
mod room;
mod run;
mod runs;
mod shell;
mod sides;

pub(crate) use aim::there;
pub use aim::{is_for_elsewhere, is_for_windows, named, written_for};
pub use closing::{Tie, descendants, finish, let_go, let_go_then, start};
pub use folder::{is_reserved, plain, unmarked, unmarked_text};
pub use output::Output;
pub use room::{Entered, Room, moved, text_here};
pub use run::{Done, Ended, Order, Outputs, Step, run, run_on};
pub use runs::{Place, Runs, Turn, Who};
pub use shell::{shell, shell_starts_in};
pub use sides::{Here, Sides};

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

/// Where a program that `go install` brings is: first where that command
/// puts it, then as [`which`]. The command that VYRON proposes to have a
/// newer one is then of use when an older one comes first in `PATH`.
pub fn which_of_go(program: &str) -> Option<PathBuf> {
    let home = home();
    let mut folders = go::tools(home.as_deref());
    folders.extend(home.map(|home| home.join("go/bin")));
    first_in(folders, program, &endings()).or_else(|| which(program))
}

/// The folder of the person.
fn home() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

/// Folders where programs are often installed but that a window opened
/// from the desktop does not always have in its `PATH`, those of the
/// managers of versions included.
pub fn usual_folders() -> Vec<PathBuf> {
    let mut folders = Vec::new();
    let home = home();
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
            // Where the person has Go put them comes before its usual place.
            if sub == "go/bin" {
                folders.extend(go::tools(Some(home)));
            }
            folders.push(home.join(sub));
        }
    } else {
        folders.extend(go::tools(None));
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
            // Where the installer of Podman for macOS puts it.
            "/opt/podman/bin",
        ] {
            folders.push(PathBuf::from(f));
        }
    }
    // Last: what was found before stays the one found.
    folders.extend(installed::folders(home.as_deref()));
    folders
}

mod installed;

pub use installed::{can_run, interpreter};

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

/// Has a program that works in the background open no window: on Windows,
/// VYRON has no console to lend, and a program of the command line would
/// open one of its own, black, over what the person types. What it starts
/// shares that hidden console. A program with a window still shows it;
/// elsewhere, this does nothing. It replaces the creation flags already
/// set: called last, or alone.
pub fn no_window(command: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

/// Stops a program and every program it started, those that moved to a group
/// of their own too.
pub fn kill_tree(child: &mut std::process::Child) {
    closing::stop(&[child.id()]);
    let _ = child.kill();
    let _ = child.wait();
}

/// Stops a program, and the group of processes it leads, if it leads one; on
/// Windows, it and what it started. Only for one that is known to run: once
/// it is gone, its number may be that of another.
pub fn kill_group(pid: u32) {
    // Not programs: `-0` is the group of VYRON, and `-1` everything.
    if pid <= 1 {
        return;
    }
    let pid = pid.to_string();
    if cfg!(unix) {
        // It leads a process group of its own: the whole group goes.
        let _ = Command::new("kill")
            // The POSIX form: `kill -KILL -<pid>` of procps does nothing.
            .args(["-s", "KILL", "--", &format!("-{pid}"), &pid])
            .stderr(Stdio::null())
            .status();
    } else if cfg!(windows) {
        let _ = no_window(&mut Command::new("taskkill"))
            .args(["/T", "/F", "/PID", &pid])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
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

    // `sh` and the folders of `PATH` of a Unix have no meaning on Windows:
    // it has its own programs, named without their ending.
    #[cfg(windows)]
    #[test]
    fn a_program_is_found_without_its_ending() {
        let cmd = find("cmd").expect("cmd is on every Windows");
        assert!(cmd.is_file() && cmd.is_absolute());
        assert!(cmd.to_string_lossy().to_lowercase().ends_with("cmd.exe"));
        assert_eq!(which("cmd.exe").as_deref(), Some(cmd.as_path()));
        assert_eq!(find("no-such-program-of-nora-petit"), None);
        assert_eq!(which("no-such-program-of-nora-petit"), None);
    }

    /// The folders are those of a program that has other ones: this test
    /// itself, started again.
    #[test]
    fn a_tool_of_go_is_first_looked_for_where_go_puts_it() {
        const ASKED: &str = "VYRON_TEST_TOOL_OF_GO";
        if std::env::var_os(ASKED).is_some() {
            let shown = |found: Option<PathBuf>| found.unwrap_or_default().display().to_string();
            println!("<{}>", shown(which_of_go("nora-dlv")));
            return;
        }
        // Windows writes a path in several ways.
        let plainly = |text: &str| text.to_lowercase().replace('\\', "/");
        let top = std::env::temp_dir().join(format!("vyron-of-go-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&top);
        let put = |folder: &str| {
            let program = format!("nora-dlv{}", std::env::consts::EXE_SUFFIX);
            let place = top.join(folder).join(program);
            std::fs::create_dir_all(place.parent().unwrap()).unwrap();
            std::fs::write(&place, "").unwrap();
            plainly(&format!("<{}>", place.display()))
        };
        let found = |place: &str| {
            let said = Command::new(std::env::current_exe().unwrap())
                .args(["a_tool_of_go_is_first_looked_for", "--nocapture"])
                .env(ASKED, "1")
                .env("PATH", top.join("system"))
                .env("HOME", &top)
                .env("GOENV", "off")
                .env("GOBIN", "")
                .env("GOPATH", top.join("path"))
                .output()
                .unwrap();
            let said = plainly(&String::from_utf8_lossy(&said.stdout));
            assert!(said.contains(place), "{place} in {said}");
        };
        // That of the system, older, is found until Go installs another.
        found(&put("system"));
        found(&put("go/bin"));
        found(&put("path/bin"));
        let _ = std::fs::remove_dir_all(&top);
    }

    /// Where VYRON starts a program: each file does it without a black
    /// window on Windows, or is here with the reason.
    #[test]
    fn no_program_of_the_background_opens_a_window() {
        const SHOWN: [(&str, &str); 4] = [
            ("vyron-sandbox/src/linux.rs", "on Linux only"),
            ("vyron-sandbox/src/macos.rs", "on macOS only"),
            ("vyron-update/src/lib.rs", "the installer has its window"),
            ("vyron-ui/src/workbench.rs", "the new VYRON has its window"),
        ];
        let mut starting = 0;
        for (path, text) in crate::pattern::tests::every_source() {
            // The tests of a file start what they want.
            let mut code = text;
            if let Some(tests) = code.find("mod tests {") {
                let end = code[tests..].find("\n}").map_or(code.len(), |n| tests + n);
                code.replace_range(tests..end, "");
            }
            if !code.contains("Command::new(") {
                continue;
            }
            starting += 1;
            // Git is started all the time: wherever it is, not only once in
            // the file, whoever does it hides its window.
            for (at, _) in code.match_indices("Command::new(\"git\")") {
                let end = code[at..].find("\n}").map_or(code.len(), |n| at + n);
                let start = at.saturating_sub(16);
                assert!(
                    code[at..end].contains("no_window(")
                        || code[at..end].contains("creation_flags(")
                        || code
                            .get(start..at)
                            .is_some_and(|b| b.contains("no_window(")),
                    "{path}: git is started with its window"
                );
            }
            let hidden = code.contains("no_window(") || code.contains("creation_flags(");
            let shown = SHOWN
                .iter()
                .any(|(file, _)| Path::new(&path).ends_with(file));
            assert!(
                hidden != shown,
                "{path}: a program started there needs `no_window`, or a reason in SHOWN"
            );
        }
        assert!(starting >= 10, "only {starting} files start a program");
    }

    #[test]
    fn a_program_without_a_window_still_answers() {
        let mut command = if cfg!(windows) {
            Command::new("cmd")
        } else {
            Command::new("sh")
        };
        command.args([if cfg!(windows) { "/C" } else { "-c" }, "echo Nora"]);
        let out = no_window(&mut command).output().unwrap();
        assert!(out.status.success());
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "Nora");
    }

    #[test]
    fn a_program_is_stopped_with_what_it_started() {
        use std::io::{BufRead, BufReader, Read};
        // A shell that starts a second program and waits for it, at the
        // head of a group of its own, as the callers start theirs. Both
        // hold the pipe: it ends when the last of them is gone.
        let mut command = if cfg!(windows) {
            let mut c = Command::new("cmd");
            c.args(["/C", "echo started& ping -n 30 127.0.0.1"]);
            c
        } else {
            let mut c = Command::new("sh");
            c.args(["-c", "sleep 30 & echo started; wait"]);
            c
        };
        no_window(&mut command).stdout(Stdio::piped());
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        let mut child = command.spawn().unwrap();
        let mut out = BufReader::new(child.stdout.take().unwrap());
        // The shell says so once the second program is started.
        let mut line = String::new();
        out.read_line(&mut line).unwrap();
        assert_eq!(line.trim(), "started");
        // `cmd` says so just before.
        if cfg!(windows) {
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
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

    /// One that moved to a session of its own is no longer in the group of
    /// the program that started it.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_program_is_stopped_with_what_left_its_group() {
        use std::io::{BufRead, BufReader, Read};
        use std::os::unix::process::CommandExt;
        let mut command = Command::new("sh");
        command.args(["-c", "setsid sh -c 'echo moved; exec sleep 60' & wait"]);
        command.stdout(Stdio::piped()).process_group(0);
        let mut child = command.spawn().unwrap();
        let mut out = BufReader::new(child.stdout.take().unwrap());
        let mut line = String::new();
        out.read_line(&mut line).unwrap();
        assert_eq!(line, "moved\n");
        let start = std::time::Instant::now();
        kill_tree(&mut child);
        // It holds the pipe for as long as it runs.
        out.read_to_end(&mut Vec::new()).unwrap();
        assert!(
            start.elapsed() < std::time::Duration::from_secs(40),
            "it still ran"
        );
    }
}
