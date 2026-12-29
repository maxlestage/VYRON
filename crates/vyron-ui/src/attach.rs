//! Debugging a program that already runs: the list of those of this computer
//! and of the container of the project, the ones of the project first, then the session, which leaves
//! the program running once it is over.

use crate::debug::{Phase, Run, Voice};
use crate::palette::Mode;
use crate::workbench::Workbench;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use vyron_core::i18n::fill;
use vyron_core::process::Sides;
use vyron_dap::adapters::{Plan, Problem};
use vyron_dap::attach::{self, Runner, Target};
use vyron_panel::task::{Ended, Task};
use vyron_tools::processes::Process;

/// A program that can be debugged.
#[derive(Debug, Clone, PartialEq)]
pub struct Program {
    /// What the debugger needs of it.
    pub target: Target,
    /// Its file, shown from the folder of the project when it is there.
    pub name: String,
    /// Its command line, without what is secret in it.
    pub command: String,
    /// Since when it runs, in seconds since 1970.
    pub started: u64,
    /// It is of the project.
    pub here: bool,
}

/// The programs to choose from.
#[derive(Default)]
pub struct Programs {
    /// Those found; none before the first reading.
    pub list: Option<Vec<Program>>,
    reading: Option<Task<Vec<Program>>>,
}

impl Programs {
    /// Those a query finds by their file, their command or their number, best
    /// first. A number typed whole is that of a program: the digits of
    /// another's command line do not come before it.
    pub(crate) fn found(&self, query: &str) -> Vec<&Program> {
        let list = self.list.iter().flatten();
        let all: Vec<(String, &Program)> = list
            .map(|p| (format!("{} {} {}", p.name, p.command, p.target.pid), p))
            .collect();
        let found = crate::palette::filter(query, &all, |(words, _)| words.as_str());
        let mut found: Vec<&Program> = found.into_iter().map(|(_, p)| *p).collect();
        let number = query.trim().parse::<u32>().ok();
        found.sort_by_key(|p| Some(p.target.pid) != number);
        found
    }
}

/// The same where the container of a project keeps them.
const INSTALLED_THERE: &[&str] = &["/usr/", "/bin/", "/sbin/", "/lib", "/opt/"];

/// Where the systems keep their own programs, and what is installed.
const INSTALLED: &[&str] = if cfg!(target_os = "macos") {
    &[
        "/System/",
        "/usr/",
        "/bin/",
        "/sbin/",
        "/Library/",
        "/Applications/",
        "/opt/homebrew/",
    ]
} else if cfg!(windows) {
    &["c:\\windows\\", "c:\\program files"]
} else {
    &["/usr/", "/bin/", "/sbin/", "/lib", "/opt/", "/snap/"]
};

/// Whether a program was installed, rather than built by the person.
fn is_installed(target: &Target) -> bool {
    let text = target.program.to_string_lossy();
    if target.there.is_some() {
        return INSTALLED_THERE.iter().any(|f| text.starts_with(f));
    }
    let text = match cfg!(windows) {
        true => text.to_lowercase(),
        false => text.into_owned(),
    };
    INSTALLED.iter().any(|folder| text.starts_with(folder))
}

/// How much of a command line is shown.
const SHOWN: usize = 160;

/// A command line, on a line, without what is secret in it.
fn shown(command: &str) -> String {
    let masked = vyron_security::secrets::mask_text(command);
    let words: Vec<&str> = masked.split_whitespace().collect();
    let line = words.join(" ");
    match line.char_indices().nth(SHOWN) {
        Some((at, _)) => format!("{}…", &line[..at]),
        None => line,
    }
}

/// A program of this computer, and since when it runs.
fn of_here(process: Process) -> Option<(Target, u64)> {
    let target = Target {
        pid: process.pid,
        program: process.program?,
        command: process.words,
        cwd: process.cwd,
        there: None,
    };
    Some((target, process.started))
}

/// Those that can be debugged, the ones of the project first, and those of
/// its container before the others.
fn to_debug(running: Vec<(Target, u64)>, root: Option<&Path>) -> Vec<Program> {
    let mut all: Vec<Program> = running
        .into_iter()
        .filter_map(|(target, started)| {
            let here = root.is_some_and(|root| target.is_of(root));
            let built = target.runner() != Runner::Nothing || !is_installed(&target);
            if target.is_a_tool() || !(here || built) {
                return None;
            }
            let main = target.main();
            let inside = root.and_then(|root| main.strip_prefix(root).ok());
            let name = match inside {
                Some(inside) => inside.to_string_lossy().into_owned(),
                None => file_name(&main),
            };
            Some(Program {
                name,
                command: shown(&target.command.join(" ")),
                started,
                here,
                target,
            })
        })
        .collect();
    all.sort_by_key(|program| (!program.here, program.target.there.is_none()));
    all
}

fn file_name(path: &Path) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    name.to_string_lossy().into_owned()
}

/// Whether a program ended since it was listed. Asks its container when it
/// is in one: not to be called while the person waits, then.
fn is_over(target: &Target, root: Option<&Path>, stop: &AtomicBool) -> bool {
    let (Some(sides), Some(root)) = (&target.there, root) else {
        return !vyron_tools::processes::still_runs(target.pid, &target.program);
    };
    attach::running_there(sides, root, stop)
        .is_ok_and(|all| all.iter().all(|(its, _)| its.pid != target.pid))
}

/// Gets ready to debug a program that runs, unless it ended since it was
/// listed, or as it was reached.
pub(crate) fn prepare(
    target: &Target,
    root: Option<&Path>,
    stop: &AtomicBool,
) -> Result<Plan, Problem> {
    if is_over(target, root, stop) {
        return Err(Problem::Over);
    }
    attach::prepare(target, root, stop).map_err(|problem| match problem {
        Problem::Cancelled => problem,
        _ if is_over(target, root, stop) => Problem::Over,
        _ => problem,
    })
}

impl Workbench {
    /// Lists the programs that run, to debug one.
    pub(crate) fn list_programs(&mut self) {
        let shown = |p: &crate::palette::PaletteState| p.mode == Mode::Attach;
        if self.app.palette.as_ref().is_some_and(shown) {
            self.app.palette = None;
            return;
        }
        let root = self.open_root();
        self.running.programs.list = None;
        let trusted = root.clone().filter(|root| !self.is_held(root));
        let there = trusted.and_then(|root| self.debugs_in(&root));
        self.running.programs.reading =
            Some(Task::spawn("vyron-programs", &self.repaint, move |w| {
                let here = vyron_tools::processes::running();
                let mut all: Vec<_> = here.into_iter().filter_map(of_here).collect();
                if let Some((sides, root)) = there.zip(root.as_deref()) {
                    match attach::running_there(&sides, root, w.stop_flag()) {
                        Ok(inside) => all.extend(inside),
                        Err(e) => tracing::warn!("the programs of the container: {e:?}"),
                    }
                }
                to_debug(all, root.as_deref())
            }));
        self.open_palette(Mode::Attach);
    }

    /// The container where the programs of this file or folder run, unless
    /// its project is not trusted.
    pub(crate) fn debugs_in(&mut self, path: &Path) -> Option<Arc<Sides>> {
        let joined = self.running.rooms.of(path)?;
        match self.is_held(&joined.root) {
            true => None,
            false => self.lsp_place_of(&joined),
        }
    }

    /// Follows the reading of the list.
    pub(crate) fn programs_poll(&mut self) {
        let programs = &mut self.running.programs;
        if let Some(ended) = programs.reading.as_mut().and_then(Task::poll) {
            programs.reading = None;
            programs.list = Some(match ended {
                Ended::Done(list) => list,
                Ended::Lost => Vec::new(),
            });
        }
    }

    /// Debugs a program of the list: its number, and whether it is one of the
    /// container, where numbers are others.
    pub(crate) fn attach_to(&mut self, pid: u32, there: bool) {
        let list = self.running.programs.list.take().unwrap_or_default();
        let its = |p: &Program| (p.target.pid, p.target.there.is_some()) == (pid, there);
        if let Some(program) = list.into_iter().find(its) {
            self.debug_running(program.target);
        }
    }

    /// Debugs a program that runs. What the person debugged before is over.
    pub(crate) fn debug_running(&mut self, target: Target) {
        let main = target.main();
        let place: PathBuf = self.open_root().unwrap_or_else(|| main.clone());
        if !self.may_run_in(&place) {
            return;
        }
        self.stop_debugging();
        self.show_debugger();
        self.running.debug.console.clear();
        self.running.debug.unended = None;
        if target.there.is_some() {
            let said = self.strings().dbg_there;
            self.running.debug.say(Voice::Info, said);
        }
        let mut run = Run::new(main);
        run.target = Some(target);
        self.running.debug.run = Some(run);
    }

    /// The debugger holds the program: says what that means for it.
    pub(crate) fn say_attached(&mut self) {
        let Some(run) = &self.running.debug.run else {
            return;
        };
        let Some(target) = &run.target else {
            return;
        };
        let said = [&file_name(&run.file) as &dyn std::fmt::Display, &target.pid];
        let said = fill(self.strings().dbg_attached, &said);
        self.running.debug.say(Voice::Info, said);
    }

    /// A debugger that leaves a program stopped once it holds it has it go
    /// on, when it has the breakpoints.
    pub(crate) fn go_on_held(&mut self) {
        let Some(run) = self.running.debug.run.as_mut() else {
            return;
        };
        if run.ready
            && let Some(thread) = run.held.take()
        {
            let thread = vyron_dap::json!({ "threadId": thread });
            run.ask("continue", thread, crate::debug::Pending::Other);
            run.phase = Phase::Running;
        }
    }

    /// The program to attach to ended, on this computer: the debugger only
    /// says that it could not.
    pub(crate) fn attached_too_late(&self) -> bool {
        let target = self
            .running
            .debug
            .run
            .as_ref()
            .and_then(|run| run.target.as_ref());
        target.is_some_and(|target| {
            target.there.is_none()
                && !vyron_tools::processes::still_runs(target.pid, &target.program)
        })
    }

    /// The system keeps a debugger from holding what it did not start: says
    /// how to let it.
    pub(crate) fn say_forbidden(&mut self) {
        let attached = |run: &Run| run.target.is_some();
        if self.running.debug.run.as_ref().is_some_and(attached)
            && let Some(command) = attach::forbidden()
        {
            let said = fill(self.strings().dbg_forbidden, &[&command]);
            self.running.debug.say(Voice::Info, said);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_that_ended_is_not_reached() {
        let sleeps = match cfg!(windows) {
            true => ("ping", vec!["-n", "60", "127.0.0.1"]),
            false => ("sleep", vec!["60"]),
        };
        let mut command = std::process::Command::new(sleeps.0);
        command.args(sleeps.1).stdout(std::process::Stdio::null());
        let mut child = vyron_core::process::no_window(&mut command)
            .spawn()
            .unwrap();
        let running = vyron_tools::processes::running();
        let its = running.into_iter().find(|p| p.pid == child.id()).unwrap();
        let (target, _) = of_here(its).unwrap();
        let go_on = AtomicBool::new(false);
        assert!(!is_over(&target, None, &go_on));
        child.kill().unwrap();
        // Ended and not yet waited for, it is over too.
        std::thread::sleep(std::time::Duration::from_millis(200));
        if cfg!(target_os = "linux") {
            assert!(is_over(&target, None, &go_on));
        }
        child.wait().unwrap();
        assert_eq!(prepare(&target, None, &go_on), Err(Problem::Over));
        // Its number is now that of another.
        let me = Target {
            pid: std::process::id(),
            ..target
        };
        assert!(is_over(&me, None, &go_on));
    }

    #[test]
    fn a_command_is_shown_on_a_line_without_its_secrets() {
        let key = format!("ghp_{}", "a1B2c3D4e5F6".repeat(3));
        let line = shown(&format!("shop --token {key}\n  --port 80"));
        assert!(!line.contains(&key), "{line}");
        assert!(line.starts_with("shop --token ") && line.ends_with(" --port 80"));
        assert_eq!(shown(&"é".repeat(500)).chars().count(), SHOWN + 1);
    }

    #[test]
    fn a_number_typed_whole_finds_its_program() {
        let program = |pid, name: &str, command: &str| Program {
            name: name.into(),
            command: command.into(),
            started: 0,
            here: pid != 1189,
            target: Target {
                pid,
                ..Target::default()
            },
        };
        let programs = Programs {
            list: Some(vec![
                program(7, "1189", "1189 --port 1189"),
                program(1189, "shop", "shop --token 7 --port 80"),
            ]),
            reading: None,
        };
        let found = |query: &str| -> Vec<u32> {
            let found = programs.found(query).into_iter();
            found.map(|p| p.target.pid).collect()
        };
        assert_eq!(found("1189"), [1189, 7]);
        assert_eq!(found("7"), [7, 1189]);
        assert_eq!(found("port 80"), [1189]);
    }

    #[test]
    fn the_programs_of_the_project_come_first() {
        let root = std::env::temp_dir().join(format!("vyron-programs-{}", std::process::id()));
        std::fs::create_dir_all(root.join("target/debug")).unwrap();
        let root = vyron_core::process::plain(&root.canonicalize().unwrap());
        for file in ["shop.py", "server.js", "target/debug/shop"] {
            std::fs::write(root.join(file), "").unwrap();
        }
        let python = if cfg!(windows) {
            "c:\\windows\\python3.exe"
        } else {
            "/usr/bin/python3.13"
        };
        let process = |pid, program: &str, line: &str, cwd: &Path| Process {
            pid,
            program: Some(program.into()),
            command: line.to_owned(),
            words: line.split(' ').map(str::to_owned).collect(),
            cwd: Some(cwd.to_path_buf()),
            started: 100 - u64::from(pid),
            ..Process::default()
        };
        let elsewhere = std::env::temp_dir();
        let shell = if cfg!(windows) {
            "c:\\windows\\sh.exe"
        } else {
            "/usr/bin/bash"
        };
        let built = root.join("target").join("debug").join("shop");
        let other = elsewhere.join("other-tool");
        let running = vec![
            process(1, &other.to_string_lossy(), "other-tool", &elsewhere),
            process(2, python, "python3 -u shop.py --port 80", &root),
            process(3, shell, "bash", &root),
            process(4, "node", "node pyright-langserver.js --stdio", &root),
            process(5, "node", "node server.js", &root),
            process(6, &built.to_string_lossy(), "shop", &elsewhere),
            process(7, python, "python3 -m debugpy --listen 5678 shop.py", &root),
            process(8, python, "python3 nowhere.py", &elsewhere),
        ];
        let running = running.into_iter().filter_map(of_here).collect();
        let list = to_debug(running, Some(&root));
        let names: Vec<(&str, bool)> = list.iter().map(|p| (p.name.as_str(), p.here)).collect();
        let shop = Path::new("target").join("debug").join("shop");
        let shop = shop.to_string_lossy();
        let python = file_name(Path::new(python));
        assert_eq!(
            names,
            [
                ("shop.py", true),
                ("server.js", true),
                (&*shop, true),
                ("other-tool", false),
                (python.as_str(), false),
            ]
        );
        std::fs::remove_dir_all(root).unwrap();
    }
}
