//! Debugging a program that already runs, started by the person or by
//! anything else: the debugger holds it, and lets it go on once the session
//! is over. Nothing is built and nothing is started again.
//!
//! In the container of a project, both are asked there: its programs have
//! other numbers than here.

use crate::adapters::{self, Adapter, Kind, Plan, Problem};
use crate::node::RELAY;
use crate::there::There;
use serde_json::{Value, json};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use vyron_core::Language;
use vyron_core::process::Sides;

/// A program: the container it runs in, if any, and its number there.
type Its = (Option<String>, u32);

/// The programs a debugger holds.
static HELD: Mutex<Vec<Its>> = Mutex::new(Vec::new());

fn held() -> MutexGuard<'static, Vec<Its>> {
    HELD.lock().unwrap_or_else(PoisonError::into_inner)
}

/// How long the session before may take to say goodbye.
const GOODBYE: Duration = Duration::from_secs(2);

/// The programs that were let go lately, and until when they are left in
/// peace: see [`SETTLES`] and [`CLOSES`].
static LEFT: Mutex<Vec<(Its, Instant)>> = Mutex::new(Vec::new());

/// How long debugpy may take to leave a program once its session is over:
/// half a second for what it still has to say, as much for its threads.
/// Whoever comes back before that is taken for the session that ends: it
/// never gets an answer, and nothing tells it why.
const SETTLES: Duration = Duration::from_millis(1500);

/// How long Node takes to close the inspector VYRON had it open, once the
/// session is over: twice what it waits for. Whoever comes right when it
/// closes is not heard, and Node itself may not survive it.
const CLOSES: Duration = Duration::from_millis(500);

/// A program held by a debugger, until this is dropped.
pub(crate) struct Held {
    its: Its,
    /// How long it is left in peace after its session.
    peace: Duration,
}

impl Held {
    /// From what its session was asked.
    pub(crate) fn of(plan: &Plan) -> Held {
        let number = |name: &str| plan.launch[name].as_u64();
        let pid = number("processId").or_else(|| number("pid"));
        let pid = pid.and_then(|pid| u32::try_from(pid).ok());
        let its = its(plan.there.as_ref(), pid.unwrap_or_default());
        held().push(its.clone());
        Held {
            its,
            peace: match plan.adapter.kind {
                Kind::Debugpy => SETTLES,
                Kind::Node if plan.launch["closes"] == true => CLOSES,
                _ => Duration::ZERO,
            },
        }
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        if !self.peace.is_zero() {
            let mut left = LEFT.lock().unwrap_or_else(PoisonError::into_inner);
            let now = Instant::now();
            left.retain(|(_, until)| *until > now);
            left.push((self.its.clone(), now + self.peace));
        }
        let mut held = held();
        if let Some(at) = held.iter().position(|its| *its == self.its) {
            held.swap_remove(at);
        }
    }
}

fn its(there: Option<&Arc<Sides>>, pid: u32) -> Its {
    (there.map(|sides| sides.room().name()), pid)
}

/// How long until the last session has left a program.
fn still_leaving(program: &Its) -> Duration {
    let left = LEFT.lock().unwrap_or_else(PoisonError::into_inner);
    let last = left.iter().rev().find(|(its, _)| its == program);
    last.map_or(Duration::ZERO, |(_, until)| {
        until.saturating_duration_since(Instant::now())
    })
}

/// VYRON closes, its sessions are over: waits until the programs that ran
/// before them are let go, at most `most`. A debugger that is stopped short
/// takes with it the program it holds.
pub fn let_go(most: Duration) {
    let until = Instant::now() + most;
    while !held().is_empty() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// A program that runs, as the system tells it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Target {
    /// Its number.
    pub pid: u32,
    /// The file it runs from. In a container, those that are not of the
    /// project have their names of there.
    pub program: PathBuf,
    /// Its command line, word by word.
    pub command: Vec<String>,
    /// The folder it runs in.
    pub cwd: Option<PathBuf>,
    /// The container it runs in, when it is not on this computer.
    pub there: Option<Arc<Sides>>,
}

/// What runs the program.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Runner {
    /// Python.
    Python,
    /// Node.
    Node,
    /// Nothing: it is machine code, from Rust, C, C++, Go…
    Nothing,
}

/// What every program of Go holds, before what it was built with.
const OF_GO: &[u8] = b"\xff Go buildinf:";

impl Target {
    /// What runs it, from the name of its file.
    pub fn runner(&self) -> Runner {
        let stem = self.program.file_stem().unwrap_or_default();
        let stem = stem.to_string_lossy().to_lowercase();
        let version = |rest: &str| {
            rest.chars()
                .all(|c| c.is_ascii_digit() || c == '.' || c == 'w')
        };
        if stem.strip_prefix("python").is_some_and(version) {
            Runner::Python
        } else if stem == "node" || stem == "nodejs" {
            Runner::Node
        } else {
            Runner::Nothing
        }
    }

    /// A word of its command line, as a file.
    fn file(&self, word: &str) -> Option<PathBuf> {
        let path = match &self.cwd {
            Some(cwd) => cwd.join(word),
            None => PathBuf::from(word),
        };
        path.is_file().then_some(path)
    }

    /// The file of the program: the script that Python or Node runs, else
    /// the program itself.
    pub fn main(&self) -> PathBuf {
        let mut words = self.command.iter().skip(1);
        let script = match self.runner() {
            Runner::Nothing => None,
            _ => words.find_map(|word| (!word.starts_with('-')).then(|| self.file(word))?),
        };
        script.unwrap_or_else(|| self.program.clone())
    }

    fn its(&self) -> Its {
        its(self.there.as_ref(), self.pid)
    }

    /// The folder of its file, when it is in the folder open.
    fn folder(&self, top: &Path) -> PathBuf {
        let main = self.main();
        let own = main.parent().filter(|p| p.starts_with(top));
        own.unwrap_or(top).to_path_buf()
    }

    /// Whether it is a program of the project in `root`: its file is there,
    /// or one that Python or Node was given.
    pub fn is_of(&self, root: &Path) -> bool {
        let root = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
        let there = |path: &Path| {
            let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
            path.starts_with(&root)
        };
        if self.runner() == Runner::Nothing {
            return there(&self.program);
        }
        // `python -m shop` names no file.
        let module = self.command.iter().any(|word| word == "-m");
        (module && self.cwd.as_deref().is_some_and(there))
            || (self.command.iter().skip(1))
                .filter_map(|word| self.file(word))
                .any(|file| there(&file))
    }

    /// Whether another debugger, or an editor, speaks with it: a program
    /// that nobody wants to stop.
    pub fn is_a_tool(&self) -> bool {
        let its_adapter = |word: &String| {
            word == "debugpy"
                || word.contains("debugpy/adapter")
                || word.contains("debugpy\\adapter")
                || word.contains("debugpy.adapter")
        };
        let mut words = self.command.iter();
        words.any(|word| word == "--stdio" || its_adapter(word))
    }

    /// Whether it was made by Go. Reads its whole file: not to be asked
    /// while the person waits.
    fn is_of_go(&self) -> bool {
        std::fs::File::open(&self.program).is_ok_and(|file| holds(file, OF_GO))
    }
}

/// Whether `from` holds `words` somewhere.
fn holds(mut from: impl Read, words: &[u8]) -> bool {
    let mut bytes = vec![0; 1 << 16];
    let mut kept = 0;
    while let Ok(n @ 1..) = from.read(&mut bytes[kept..]) {
        let full = kept + n;
        let mut rest = &bytes[..full];
        while let Some(at) = rest.iter().position(|b| *b == words[0]) {
            if rest[at..].starts_with(words) {
                return true;
            }
            rest = &rest[at + 1..];
        }
        // It may begin at the end of what was read.
        let end = full.saturating_sub(words.len() - 1);
        bytes.copy_within(end..full, 0);
        kept = full - end;
    }
    false
}

/// Tells the programs that run, one by line: its number, its file, its folder,
/// since when it runs, and its words. Those of someone else do not tell their
/// file. This shell and what it starts are not to be debugged.
const RUNNING: &str = r#"
tick=$(getconf CLK_TCK 2>/dev/null || echo 100)
boot=$(sed -n 's/^btime //p' /proc/stat)
for at in /proc/[0-9]*
do file=$(readlink "$at/exe" 2>/dev/null) && test -e "$file" || continue
test "${at#/proc/}" = $$ && continue
set -- $(sed 's/.*) //' "$at/stat" 2>/dev/null)
test -n "${20}" || continue
printf '%s\001' "${at#/proc/}" "$file" "$(readlink "$at/cwd" 2>/dev/null)" $((boot + ${20} / tick))
tr '\n\000' ' \001' < "$at/cmdline" 2>/dev/null
echo
done
"#;

/// The programs that run in the container of the project open in `root`, and
/// since when, in seconds since 1970.
pub fn running_there(
    sides: &Arc<Sides>,
    root: &Path,
    cancel: &AtomicBool,
) -> Result<Vec<(Target, u64)>, Problem> {
    let there = There { sides, cancel };
    let said = there.answer(RUNNING, root)?;
    let one = |line: &String| {
        let mut fields = line.trim_end_matches('\u{1}').split('\u{1}');
        let pid = fields.next()?.parse().ok()?;
        let program = PathBuf::from(fields.next()?);
        let cwd = fields.next().filter(|cwd| !cwd.is_empty());
        let cwd = cwd.map(PathBuf::from);
        let started = fields.next()?.parse().ok()?;
        let command: Vec<String> = fields.map(str::to_owned).collect();
        // What VYRON has there for its own needs.
        if program.starts_with(crate::there::RELAY_AT) || command.iter().any(|w| w == RELAY) {
            return None;
        }
        let target = Target {
            pid,
            program,
            command,
            cwd,
            there: Some(sides.clone()),
        };
        Some((target, started))
    };
    let mut found: Vec<(Target, u64)> = said.iter().filter_map(one).collect();
    found.sort_by_key(|(target, started)| std::cmp::Reverse((*started, target.pid)));
    Ok(found)
}

/// Gets ready to debug a program that runs. `top` is the folder open. Blocks:
/// run it on a thread of its own, that `cancel` stops when it asks a
/// container.
pub fn prepare(target: &Target, top: Option<&Path>, cancel: &AtomicBool) -> Result<Plan, Problem> {
    let folder = target.cwd.clone().or_else(|| top.map(Path::to_path_buf));
    let folder = folder.unwrap_or_else(std::env::temp_dir);
    let cwd = top.map_or_else(|| folder.clone(), Path::to_path_buf);
    let until = Instant::now() + GOODBYE;
    while held().contains(&target.its()) && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10));
    }
    let there = target.there.as_ref();
    if let Some(there) = there.map(|sides| There { sides, cancel }) {
        return prepare_there(target, &there, cwd);
    }
    let (adapter, launch) = match target.runner() {
        Runner::Node => {
            std::thread::sleep(still_leaving(&target.its()));
            return crate::node::reach::reach(target, &cwd, None);
        }
        Runner::Python => python(target, top.unwrap_or(&folder))?,
        Runner::Nothing if target.is_of_go() => (crate::go::delve()?, of_go(target.pid)),
        Runner::Nothing => {
            let adapter = adapters::native()?;
            let first = adapters::first_commands_here();
            let asked = of_native(adapter.kind, target.pid, &first);
            (adapter, asked)
        }
    };
    Ok(Plan {
        adapter,
        launch,
        cwd,
        built: None,
        attached: true,
        there: None,
    })
}

/// The same in the container of the project, open in `top`.
fn prepare_there(target: &Target, there: &There, top: PathBuf) -> Result<Plan, Problem> {
    let pid = target.pid;
    let (adapter, launch) = match target.runner() {
        Runner::Node => {
            std::thread::sleep(still_leaving(&target.its()));
            return crate::node::reach::reach(target, &top, Some(there));
        }
        Runner::Python => {
            there.gdb(&top)?;
            let (adapter, _) = there.debugpy(&target.folder(&top), &top)?;
            std::thread::sleep(still_leaving(&target.its()));
            (adapter, of_python(pid))
        }
        Runner::Nothing if there.is_of_go(pid, &top)? => {
            let (_, adapter) = there.go(&top)?;
            (adapter, of_go(pid))
        }
        Runner::Nothing => {
            let adapter = there.native(&top)?;
            let asked = of_native(adapter.kind, pid, &[adapters::NO_DOWNLOAD]);
            (adapter, asked)
        }
    };
    Ok(Plan {
        adapter,
        launch,
        cwd: top,
        built: None,
        attached: true,
        there: Some(there.sides.clone()),
    })
}

/// What LLDB or GDB is asked. What LLDB does `first` keeps it from waiting for
/// the symbols of the system, on the Internet, while the program is held.
fn of_native(kind: Kind, pid: u32, first: &[&str]) -> Value {
    let mut asked = json!({ "pid": pid });
    if kind == Kind::Lldb {
        asked["initCommands"] = json!(first);
    }
    asked
}

/// What Delve is asked.
fn of_go(pid: u32) -> Value {
    json!({ "mode": "local", "processId": pid, "stopOnEntry": false })
}

/// What debugpy is asked.
fn of_python(pid: u32) -> Value {
    json!({
        "processId": pid, "justMyCode": true, "redirectOutput": true,
        "subProcess": false,
    })
}

/// debugpy enters a Python that runs with the help of the debugger of the
/// system, except on Windows.
fn python(target: &Target, top: &Path) -> Result<(Adapter, Value), Problem> {
    if cfg!(target_os = "linux") && vyron_core::process::find("gdb").is_none() {
        return Err(Problem::Missing {
            adapter: "GDB",
            install: "sudo apt install gdb".into(),
        });
    }
    let (adapter, _) = adapters::debugpy(&target.folder(top), top)?;
    std::thread::sleep(still_leaving(&target.its()));
    Ok((adapter, of_python(target.pid)))
}

/// The language of what is debugged, when its program tells it.
pub fn language(target: &Target, plan: &Plan) -> Language {
    match plan.adapter.kind {
        Kind::Delve => Language::Go,
        Kind::Debugpy => Language::Python,
        Kind::Node => Language::from_path(&target.main()),
        _ => Language::Cpp,
    }
}

/// How to let a debugger hold a program that it did not start, where the
/// system keeps it from doing so.
pub fn forbidden() -> Option<&'static str> {
    let scope = std::fs::read_to_string("/proc/sys/kernel/yama/ptrace_scope").ok()?;
    (scope.trim() != "0").then_some("sudo sysctl kernel.yama.ptrace_scope=0")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(program: &str, line: &str, cwd: Option<&Path>) -> Target {
        Target {
            pid: 7,
            program: program.into(),
            command: line.split(' ').map(str::to_owned).collect(),
            cwd: cwd.map(Path::to_path_buf),
            there: None,
        }
    }

    #[test]
    fn what_runs_a_program_is_known_from_its_name() {
        let of = |program: &str| target(program, "x", None).runner();
        for python in [
            "python",
            "python3",
            "python3.13",
            "Python3.14.exe",
            "pythonw.exe",
        ] {
            assert_eq!(of(python), Runner::Python, "{python}");
        }
        assert_eq!(of("node"), Runner::Node);
        assert_eq!(of("node.exe"), Runner::Node);
        for other in ["pythonic", "nodemon", "shop", ""] {
            assert_eq!(of(other), Runner::Nothing, "{other}");
        }
    }

    #[test]
    fn a_program_is_left_in_peace_after_its_session() {
        let plan = |kind, asked| Plan {
            launch: asked,
            adapter: Adapter {
                kind,
                program: "x".into(),
                args: Vec::new(),
            },
            cwd: PathBuf::new(),
            built: None,
            attached: true,
            there: None,
        };
        let python = plan(Kind::Debugpy, json!({ "processId": 4_000_000_001_u32 }));
        let held = Held::of(&python);
        assert_eq!(still_leaving(&(None, 4_000_000_001)), Duration::ZERO);
        drop(held);
        let wait = still_leaving(&(None, 4_000_000_001));
        assert!(
            wait > SETTLES / 2 && wait <= SETTLES,
            "{wait:?} right after it"
        );
        assert_eq!(still_leaving(&(None, 4_000_000_002)), Duration::ZERO);
        // Node closes the inspector that VYRON had it open, and no other.
        for (pid, closes) in [(4_000_000_004_u32, true), (4_000_000_005, false)] {
            let asked = json!({ "processId": pid, "closes": closes });
            drop(Held::of(&plan(Kind::Node, asked)));
            let wait = still_leaving(&(None, pid));
            assert_eq!(wait > CLOSES / 2, closes, "{wait:?}");
        }
        // The others leave at once.
        let go = plan(Kind::Delve, json!({ "processId": 4_000_000_003_u32 }));
        drop(Held::of(&go));
        assert_eq!(still_leaving(&(None, 4_000_000_003)), Duration::ZERO);
    }

    #[test]
    fn a_script_is_what_python_or_node_was_given() {
        let dir = std::env::temp_dir().join(format!("vyron-attach-main-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("shop.py"), "").unwrap();
        let script = target("python3", "python3 -u shop.py shop.py", Some(&dir));
        assert_eq!(script.main(), dir.join("shop.py"));
        assert!(script.is_of(&dir));
        assert!(!script.is_of(&dir.join("other")));
        let module = target("python3", "python3 -m shop", Some(&dir));
        assert_eq!(module.main(), Path::new("python3"));
        assert!(module.is_of(&dir));
        let elsewhere = target("python3", "python3 gone.py", Some(&dir));
        assert!(!elsewhere.is_of(&dir));
        // What a program of its own was given says nothing of it.
        let built = target("/opt/shop", "shop shop.py", Some(&dir));
        assert!(!built.is_of(&dir));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn what_another_tool_speaks_with_is_left_out() {
        let of = |line: &str| target("x", line, None).is_a_tool();
        assert!(of("node pyright-langserver.js --stdio"));
        assert!(of("python3 -m debugpy --listen 5678 shop.py"));
        assert!(of("python3 /env/debugpy/adapter --port 80"));
        assert!(!of("python3 shop.py --port 80"));
    }

    #[test]
    fn words_are_found_across_what_is_read_at_once() {
        for at in [0, 1, 65_530, 65_536, 131_070] {
            let mut bytes = vec![b'.'; at];
            bytes.extend_from_slice(OF_GO);
            assert!(holds(&bytes[..], OF_GO), "{at}");
            bytes.pop();
            assert!(!holds(&bytes[..], OF_GO), "{at}");
        }
    }
}
