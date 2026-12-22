//! The programs of the computer: where one is, and how to stop one with
//! all it started.

use std::path::PathBuf;
use std::process::{Command, Stdio};

/// Where `program` is, from the folders of `PATH`.
pub fn find(program: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    let suffixes: Vec<String> = if cfg!(windows) {
        let exts = std::env::var("PATHEXT").unwrap_or_else(|_| ".EXE;.CMD;.BAT".into());
        exts.split(';').map(|e| e.to_ascii_lowercase()).collect()
    } else {
        vec![String::new()]
    };
    for dir in std::env::split_paths(&path) {
        for s in &suffixes {
            let p = dir.join(format!("{program}{s}"));
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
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
    }

    #[cfg(unix)]
    #[test]
    fn a_program_is_stopped_with_what_it_started() {
        // A shell that starts a second program and waits for it, at the
        // head of a group of its own, as the callers start theirs.
        let mut command = Command::new("sh");
        command
            .args(["-c", "sleep 30 & wait"])
            .stdout(Stdio::null());
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        let mut child = command.spawn().unwrap();
        let group = child.id().to_string();
        let alive = |group: &str| {
            Command::new("pgrep")
                .args(["-g", group])
                .stdout(Stdio::null())
                .status()
                .is_ok_and(|s| s.success())
        };
        // The second program has the time to start.
        let start = std::time::Instant::now();
        while !alive(&group) && start.elapsed() < std::time::Duration::from_secs(5) {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(alive(&group), "the programs did not start");
        kill_tree(&mut child);
        let start = std::time::Instant::now();
        while alive(&group) && start.elapsed() < std::time::Duration::from_secs(5) {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(!alive(&group), "a program of the group is still there");
    }
}
