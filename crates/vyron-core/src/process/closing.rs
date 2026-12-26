//! The programs that must not outlive VYRON: a debugger with the program it
//! runs, a language server, a build, a command of the agent.
//!
//! Each is watched by a thread that stops it when the time comes. Those
//! threads end with VYRON, whatever they had left to do: what they watch is
//! known here too, and [`finish`] stops what is left, once, as VYRON closes.

use super::no_window;
use std::collections::{HashMap, HashSet};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError, RwLock};
use std::time::{Duration, Instant};

/// How often a program told to leave is looked at.
const LOOK: Duration = Duration::from_millis(10);

/// VYRON closes: no program starts any more.
static CLOSING: RwLock<bool> = RwLock::new(false);

/// What runs now.
static RUNNING: Mutex<Vec<Running>> = Mutex::new(Vec::new());

struct Running {
    key: u64,
    pid: u32,
    /// It was asked to leave, and is about to.
    leaving: bool,
}

fn running() -> MutexGuard<'static, Vec<Running>> {
    RUNNING.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Ties a program to VYRON, for as long as it is kept: [`finish`] stops it.
/// To keep as long as its [`Child`], and no longer.
#[derive(Debug)]
#[must_use = "dropped, it no longer ties the program"]
pub struct Tie(u64);

impl Tie {
    fn new(child: &Child) -> Tie {
        static LAST: AtomicU64 = AtomicU64::new(0);
        let key = LAST.fetch_add(1, Ordering::Relaxed);
        running().push(Running {
            key,
            pid: child.id(),
            leaving: false,
        });
        Tie(key)
    }

    fn leaves(&self) {
        for r in running().iter_mut().filter(|r| r.key == self.0) {
            r.leaving = true;
        }
    }
}

impl Drop for Tie {
    fn drop(&mut self) {
        running().retain(|r| r.key != self.0);
    }
}

/// Starts a program that does not outlive VYRON. An error when VYRON is
/// closing: nobody would stop it.
pub fn start(command: &mut Command) -> std::io::Result<(Child, Tie)> {
    // Held until the program is known: `finish` misses none.
    let closing = CLOSING.read().unwrap_or_else(PoisonError::into_inner);
    if *closing {
        return Err(std::io::Error::other("VYRON is closing"));
    }
    let child = command.spawn()?;
    let tie = Tie::new(&child);
    Ok((child, tie))
}

/// Stops a program that was asked to leave: it has `grace` to do so, then
/// it goes with all it started. Does not wait for it.
pub fn let_go(child: Child, tie: Tie, grace: Duration) {
    let_go_then(child, tie, grace, |_| {});
}

/// The same, then does `then`, on a thread, before the program is let go:
/// told whether it left in time and without an error. One that was stopped
/// short, by someone else, may have left behind what it had started.
pub fn let_go_then(
    mut child: Child,
    tie: Tie,
    grace: Duration,
    then: impl FnOnce(bool) + Send + 'static,
) {
    tie.leaves();
    let pid = child.id();
    let watched = std::thread::Builder::new()
        .name("vyron-let-go".into())
        .spawn(move || {
            let until = Instant::now() + grace;
            while Instant::now() < until {
                if let Ok(Some(status)) = child.try_wait() {
                    then(status.success());
                    drop(tie);
                    return;
                }
                std::thread::sleep(LOOK);
            }
            stop(&[pid]);
            let _ = child.kill();
            let _ = child.wait();
            then(false);
            drop(tie);
        });
    if watched.is_err() {
        // A computer that cannot start a thread: nobody would wait.
        stop(&[pid]);
    }
}

/// VYRON closes: stops every program tied to it, with all it started. Those
/// already asked to leave have `most` to do so, all together. Nothing tied
/// starts after this.
pub fn finish(most: Duration) {
    *CLOSING.write().unwrap_or_else(PoisonError::into_inner) = true;
    let pids = |leaving: bool| -> Vec<u32> {
        let running = running();
        let these = running.iter().filter(|r| r.leaving == leaving);
        these.map(|r| r.pid).collect()
    };
    stop(&pids(false));
    let until = Instant::now() + most;
    while !pids(true).is_empty() {
        if Instant::now() >= until {
            stop(&pids(true));
            return;
        }
        std::thread::sleep(LOOK);
    }
}

/// Stops these programs, which VYRON started, with all they started, also
/// what moved to a group of its own, as a debugger does with its program.
pub(super) fn stop(pids: &[u32]) {
    if pids.is_empty() {
        return;
    }
    if cfg!(windows) {
        let _ = no_window(&mut Command::new("taskkill"))
            .args(["/T", "/F"])
            .args(pids.iter().flat_map(|p| ["/PID".to_owned(), p.to_string()]))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        return;
    }
    let table = parents();
    let me = std::process::id();
    let mut targets = Vec::new();
    for pid in pids {
        // One that ended may have left its number to a program of others:
        // that one is not a child of VYRON.
        if table.iter().any(|(p, parent)| p == pid && *parent != me) {
            continue;
        }
        // Its group, when it leads one, then each by its number.
        targets.push(format!("-{pid}"));
        targets.push(pid.to_string());
        let table = table.iter().map(|(p, parent)| (*p, Some(*parent)));
        let under = descendants(table, *pid);
        targets.extend(under.iter().skip(1).map(u32::to_string));
    }
    if targets.is_empty() {
        return;
    }
    // The ones that are gone are said on the error output, and the others
    // are stopped all the same.
    let _ = Command::new("kill")
        .args(["-s", "KILL", "--"])
        .args(targets)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// Every program of the computer, with the one that started it. Empty when
/// that cannot be read.
fn parents() -> Vec<(u32, u32)> {
    if let Ok(all) = std::fs::read_dir("/proc") {
        let found: Vec<(u32, u32)> = all
            .flatten()
            .filter_map(|entry| {
                let pid = entry.file_name().to_str()?.parse().ok()?;
                let stat = std::fs::read(entry.path().join("stat")).ok()?;
                Some((pid, parent_in(&String::from_utf8_lossy(&stat))?))
            })
            .collect();
        if !found.is_empty() {
            return found;
        }
    }
    let said = Command::new("ps")
        .args(["-A", "-o", "pid=", "-o", "ppid="])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output();
    let said = said.map(|o| o.stdout).unwrap_or_default();
    String::from_utf8_lossy(&said)
        .lines()
        .filter_map(|line| {
            let mut numbers = line.split_whitespace().map(str::parse);
            Some((numbers.next()?.ok()?, numbers.next()?.ok()?))
        })
        .collect()
}

/// The parent said by a file `stat` of Linux. The name of the program comes
/// before it, in brackets, and may hold anything, brackets too.
fn parent_in(stat: &str) -> Option<u32> {
    let (_, after) = stat.rsplit_once(')')?;
    after.split_whitespace().nth(1)?.parse().ok()
}

/// The processes under `root` in a table of who started whom, `root`
/// first, each before those it started.
pub fn descendants(processes: impl IntoIterator<Item = (u32, Option<u32>)>, root: u32) -> Vec<u32> {
    let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
    let mut known = HashSet::new();
    for (pid, parent) in processes {
        known.insert(pid);
        if let Some(parent) = parent
            && parent != pid
        {
            children.entry(parent).or_default().push(pid);
        }
    }
    if !known.contains(&root) {
        return Vec::new();
    }
    let mut found = vec![root];
    let mut visited = HashSet::from([root]);
    let mut i = 0;
    while i < found.len() {
        if let Some(under) = children.get(&found[i]) {
            let mut under = under.clone();
            under.sort_unstable();
            for pid in under {
                if visited.insert(pid) {
                    found.push(pid);
                }
            }
        }
        i += 1;
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_parent_is_read_after_any_name() {
        assert_eq!(parent_in("41 (sh) S 7 41 41 0 -1"), Some(7));
        assert_eq!(parent_in("41 (a) R 9 (b)) S 7 41 41 0 -1"), Some(7));
        assert_eq!(parent_in("41"), None);
    }

    #[cfg(unix)]
    #[test]
    fn this_program_is_in_the_table_with_its_parent() {
        let me = std::process::id();
        let mine = parents().into_iter().find(|(pid, _)| *pid == me);
        assert_eq!(mine, Some((me, std::os::unix::process::parent_id())));
    }

    #[test]
    fn a_program_that_leaves_in_time_is_tied_no_more() {
        let mut command = Command::new(if cfg!(windows) { "cmd" } else { "sh" });
        command.args([if cfg!(windows) { "/C" } else { "-c" }, "exit 0"]);
        let (child, tie) = start(no_window(&mut command)).unwrap();
        let key = tie.0;
        assert!(running().iter().any(|r| r.key == key && !r.leaving));
        let_go(child, tie, Duration::from_secs(20));
        let until = Instant::now() + Duration::from_secs(10);
        while running().iter().any(|r| r.key == key) {
            assert!(Instant::now() < until, "it is still tied");
            std::thread::sleep(LOOK);
        }
    }
}
