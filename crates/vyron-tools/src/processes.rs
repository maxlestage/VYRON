//! The programs that run on this computer: whose ports they hold
//! ([`crate::ports`]), and which can be debugged.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use vyron_core::process::unmarked;

/// A program that runs.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Process {
    /// Its id.
    pub pid: u32,
    /// Its name.
    pub name: String,
    /// Its command line.
    pub command: String,
    /// The same, word by word.
    pub words: Vec<String>,
    /// The file it runs from, when the system tells it and it is still there.
    pub program: Option<PathBuf>,
    /// The folder it runs in.
    pub cwd: Option<PathBuf>,
    /// Since when it runs, in seconds since 1970.
    pub started: u64,
    /// The memory it uses, in bytes.
    pub memory: u64,
}

/// The processes of this computer, by id, and who started each.
pub(crate) fn processes() -> (HashMap<u32, Process>, HashMap<u32, u32>) {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
    let mut all = HashMap::new();
    let mut parents = HashMap::new();
    let Ok(mut sys) = System::new() else {
        return (all, parents);
    };
    sys.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing()
            .with_memory()
            .with_cwd(UpdateKind::Always)
            .with_exe(UpdateKind::Always)
            .with_cmd(UpdateKind::Always),
    );
    for (pid, p) in sys.processes() {
        // Linux tells the threads of a program as programs too.
        if p.thread_kind().is_some() {
            continue;
        }
        let pid = pid.as_u32();
        if let Some(parent) = p.parent() {
            parents.insert(pid, parent.as_u32());
        }
        let words = p.cmd().iter().map(|a| a.to_string_lossy().into_owned());
        let words: Vec<String> = words.collect();
        all.insert(
            pid,
            Process {
                pid,
                name: p.name().to_string_lossy().into_owned(),
                command: words.join(" "),
                words,
                program: p.exe().filter(|file| file.is_file()).map(Path::to_path_buf),
                cwd: p.cwd().map(Path::to_path_buf),
                started: p.start_time(),
                memory: p.memory(),
            },
        );
    }
    (all, parents)
}

/// Whether a program found before, by its id and its file, still runs.
pub fn still_runs(pid: u32, program: &Path) -> bool {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessStatus, ProcessesToUpdate, System, UpdateKind};
    let Ok(mut sys) = System::new() else {
        return true;
    };
    let pid = Pid::from_u32(pid);
    let kind = ProcessRefreshKind::nothing().with_exe(UpdateKind::Always);
    sys.refresh_processes_specifics(ProcessesToUpdate::Some(&[pid]), true, kind);
    let ended = [ProcessStatus::Zombie, ProcessStatus::Dead];
    sys.process(pid).is_some_and(|p| {
        // Its id may be given again. The file of one that runs may be gone:
        // it was built again since.
        let another = p.exe().is_some_and(|its| its != program && its.is_file());
        !ended.contains(&p.status()) && !another
    })
}

/// Whether `pid` descends from `ancestor`.
fn descends(pid: u32, ancestor: u32, parents: &HashMap<u32, u32>) -> bool {
    let mut at = pid;
    for _ in 0..64 {
        match parents.get(&at) {
            Some(&p) if p == ancestor => return true,
            Some(&p) if p != at => at = p,
            _ => return false,
        }
    }
    false
}

/// Whether a process belongs to the project.
pub(crate) fn belongs(p: &Process, root: Option<&Path>, parents: &HashMap<u32, u32>) -> bool {
    let me = std::process::id();
    if p.pid == me || descends(p.pid, me, parents) {
        return true;
    }
    let Some(root) = root else {
        return false;
    };
    // On Windows the disk writes the root `\\?\C:\shop`, a process does not.
    [root, &unmarked(root)].iter().any(|root| {
        p.cwd.as_deref().is_some_and(|c| c.starts_with(root))
            || p.command.contains(&*root.to_string_lossy())
    })
}

/// Whether a program is in a container: it has another number there, and other
/// names for its files. Only Linux shows them among its own.
fn is_in_a_container(pid: u32) -> bool {
    let of = |who: &str| std::fs::read_link(format!("/proc/{who}/ns/pid")).ok();
    let own = cfg!(target_os = "linux").then(|| of("self").zip(of(&pid.to_string())));
    own.flatten().is_some_and(|(mine, its)| mine != its)
}

/// The programs of the person that run, without VYRON nor what led to it: a
/// debugger that holds the terminal it was started from would stop both.
pub fn running() -> Vec<Process> {
    let (mut all, parents) = processes();
    let me = std::process::id();
    let mut at = me;
    for _ in 0..64 {
        let Some(&parent) = parents.get(&at) else {
            break;
        };
        all.remove(&at);
        at = parent;
    }
    all.remove(&at);
    all.retain(|pid, _| !is_in_a_container(*pid));
    let mut list: Vec<Process> = all.into_values().collect();
    // The last one started is the one just started for that.
    list.sort_by_key(|p| (std::cmp::Reverse(p.started), std::cmp::Reverse(p.pid)));
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_started_whom_is_followed() {
        let parents = HashMap::from([(30, 31), (31, 40)]);
        assert!(descends(30, 40, &parents));
        assert!(!descends(30, 99, &parents));
    }

    #[test]
    fn vyron_is_not_among_the_programs_to_debug() {
        let running = running();
        assert!(running.iter().all(|p| p.pid != std::process::id()));
        let (all, _) = processes();
        assert!(all[&std::process::id()].program.is_some());
    }
}
