//! Performance Observatory: a command of the project — a build, its tests —
//! run while VYRON watches it, and every process it starts: how much of the
//! processor and of the memory they take, moment by moment, what they read
//! and write on the disk, and which of them cost the most.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::{Duration, Instant};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
use vyron_core::i18n::Strings;
use vyron_core::process::{self, Ended, Order, Outputs, Room, Step, descendants};
use vyron_platform_core::TaskId;

mod elsewhere;

/// How often the processes are measured.
pub const EVERY: Duration = Duration::from_millis(250);

/// The processes that cost the most, kept at the end of a run.
const KEPT: usize = 12;

/// What the processes of the command take at a moment.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Sample {
    /// Seconds since the start.
    pub at: f32,
    /// Of the processor, in percent of one core: 400 is four cores full.
    pub cpu: f32,
    /// Memory in use, in bytes.
    pub memory: u64,
    /// How many processes are running.
    pub processes: usize,
    /// Bytes read from the disk since the last sample.
    pub read: u64,
    /// Bytes written since the last sample.
    pub written: u64,
}

/// A process the command started, and what it cost.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Process {
    /// The name of its program.
    pub name: String,
    /// What it worked on: the crate a `rustc` compiles, the file a program
    /// was given.
    pub detail: String,
    /// The time it took of the processor, in milliseconds.
    pub cpu_time: u64,
    /// The most memory it held, in bytes.
    pub peak_memory: u64,
    /// When it was first seen, in seconds since the start.
    pub from: f32,
    /// When it was last seen.
    pub to: f32,
}

/// How a run went.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Summary {
    /// How long it took.
    pub wall: Duration,
    /// Its exit code; none when it was stopped or killed by a signal.
    pub code: Option<i32>,
    /// Whether it was stopped from VYRON.
    pub stopped: bool,
    /// The most of the processor it took, in percent of one core.
    pub peak_cpu: f32,
    /// On average.
    pub average_cpu: f32,
    /// The most memory its processes held together.
    pub peak_memory: u64,
    /// The time of the processor it took, all its processes together, in
    /// milliseconds.
    pub cpu_time: u64,
    /// The bytes read from the disk.
    pub read: u64,
    /// And written.
    pub written: u64,
    /// The most processes at once.
    pub peak_processes: usize,
    /// How many processes it started in all.
    pub started: usize,
    /// The processes that cost the most, the most first.
    pub heaviest: Vec<Process>,
    /// The cores of the machine.
    pub cores: usize,
}

impl Summary {
    /// Whether it went well.
    pub fn ok(&self) -> bool {
        self.code == Some(0)
    }
}

/// What a run says while it goes.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// What its processes take now.
    Sample(Sample),
    /// A line it wrote.
    Output(String),
}

/// The cores of the machine.
pub fn cores() -> usize {
    static CORES: OnceLock<usize> = OnceLock::new();
    *CORES.get_or_init(|| thread::available_parallelism().map_or(1, |n| n.get()))
}

/// Runs `command` in `dir`, through the shell of the system, and watches it
/// to its end, on the thread that calls it; in `room`, when the commands of
/// the project run there. `may` is asked again just before it starts. An
/// error when nothing ran, and why.
pub fn observe(
    command: &str,
    dir: &Path,
    room: Option<Arc<dyn Room>>,
    may: &dyn Fn() -> bool,
    stop: &AtomicBool,
    say: &mut dyn FnMut(Event),
) -> Result<Summary, String> {
    // Before it starts: on a computer that cannot be measured, it does not
    // run for nothing.
    let mut watch = Watch::new()?;
    let order = Order {
        id: TaskId::random().map_err(|e| e.to_string())?,
        command: command.to_owned(),
        through: Vec::new(),
        folder: dir.to_path_buf(),
        room: room.clone(),
        limit: None,
        // Nothing is set: `CI`, for one, would change what is measured.
        env: Vec::new(),
        outputs: Outputs::Apart,
        may,
    };
    let done = match &room {
        Some(room) => elsewhere::run(order, room, stop, &mut watch, say)?,
        None => process::run(order, stop, &mut |step| match step {
            Step::Started(pid) => watch.start(pid, say),
            Step::Line(line) => say(Event::Output(said(line))),
            Step::Tick => watch.look(say),
        }),
    };
    let (code, stopped) = match done.ended() {
        Ended::NotStarted(why) => return Err(why.clone()),
        Ended::Succeeded => (Some(0), false),
        Ended::Failed(code) => (*code, false),
        Ended::Stopped | Ended::TimedOut => (None, true),
        Ended::Lost => (None, false),
    };
    Ok(Summary {
        code,
        stopped,
        ..watch.sum_up(done.took())
    })
}

fn said(line: &[u8]) -> String {
    shown(&String::from_utf8_lossy(line))
}

/// A line of an output, as it is shown.
pub fn shown(line: &str) -> String {
    let text = strip_ansi(line.trim_end_matches(['\n', '\r']));
    // Progress bars redraw themselves with `\r`: the last state.
    text.rsplit('\r').next().unwrap_or_default().to_owned()
}

/// What is known of a process seen during the run.
#[derive(Default)]
struct Seen {
    process: Process,
    read: u64,
    written: u64,
}

/// What a process of the command takes at a moment.
struct Look {
    pid: u32,
    name: String,
    detail: String,
    /// In percent of one core, since the last look.
    cpu: f32,
    /// In milliseconds, since it started.
    cpu_time: u64,
    memory: u64,
    /// Bytes, since the last look.
    read: u64,
    written: u64,
    /// Bytes, since it started.
    read_in_all: u64,
    written_in_all: u64,
}

/// Measures the processes of a command while it runs.
struct Watch {
    system: System,
    kind: ProcessRefreshKind,
    /// The number of the command here.
    root: Option<u32>,
    /// When it started.
    began: Instant,
    /// The cores of the place it runs in, when it is not this computer.
    cores: Option<usize>,
    /// When its processes are measured again.
    next: Instant,
    seen: HashMap<u32, Seen>,
    samples: Vec<Sample>,
}

impl Watch {
    fn new() -> Result<Watch, String> {
        Ok(Watch {
            system: System::new().map_err(|e| e.to_string())?,
            kind: ProcessRefreshKind::nothing()
                .with_cpu()
                .with_memory()
                .with_disk_usage()
                .with_cmd(UpdateKind::OnlyIfNotSet),
            root: None,
            began: Instant::now(),
            cores: None,
            next: Instant::now(),
            seen: HashMap::new(),
            samples: Vec::new(),
        })
    }

    fn begins(&mut self) {
        self.began = Instant::now();
    }

    fn start(&mut self, pid: u32, say: &mut dyn FnMut(Event)) {
        self.root = Some(pid);
        self.begins();
        self.look(say);
    }

    /// Measures them, when it is time to.
    fn look(&mut self, say: &mut dyn FnMut(Event)) {
        let Some(root) = self.root else {
            return;
        };
        if Instant::now() < self.next {
            return;
        }
        self.system
            .refresh_processes_specifics(ProcessesToUpdate::All, true, self.kind);
        let tree = descendants(
            self.system
                .processes()
                .iter()
                // The threads of a process (listed as processes on Linux)
                // share its memory: counted once, with it.
                .filter(|(_, p)| p.thread_kind().is_none())
                .map(|(pid, p)| (pid.as_u32(), p.parent().map(Pid::as_u32))),
            root,
        );
        let looks = tree.iter().filter_map(|pid| {
            let p = self.system.process(Pid::from_u32(*pid))?;
            let disk = p.disk_usage();
            let words = p.cmd().iter().map(|a| a.to_string_lossy().into_owned());
            Some(Look {
                pid: *pid,
                name: p.name().to_string_lossy().into_owned(),
                detail: detail(&words.collect::<Vec<_>>()),
                cpu: p.cpu_usage(),
                cpu_time: p.accumulated_cpu_time(),
                memory: p.memory(),
                read: disk.read_bytes,
                written: disk.written_bytes,
                read_in_all: disk.total_read_bytes,
                written_in_all: disk.total_written_bytes,
            })
        });
        self.take(looks.collect(), say);
        self.next = Instant::now() + EVERY;
    }

    /// What its processes take now.
    fn take(&mut self, looks: Vec<Look>, say: &mut dyn FnMut(Event)) {
        let at = self.began.elapsed().as_secs_f32();
        let mut sample = Sample {
            at,
            ..Sample::default()
        };
        for look in looks {
            sample.cpu += look.cpu;
            sample.memory += look.memory;
            sample.processes += 1;
            sample.read += look.read;
            sample.written += look.written;
            let s = self.seen.entry(look.pid).or_insert_with(|| Seen {
                process: Process {
                    from: at,
                    ..Process::default()
                },
                ..Seen::default()
            });
            // It is another program once the shell that made it is gone.
            if s.process.name != look.name {
                (s.process.name, s.process.detail) = (look.name, look.detail);
            }
            s.process.cpu_time = s.process.cpu_time.max(look.cpu_time);
            s.process.peak_memory = s.process.peak_memory.max(look.memory);
            s.process.to = at;
            s.read = s.read.max(look.read_in_all);
            s.written = s.written.max(look.written_in_all);
        }
        // The first measure of the processor is always zero: not sent.
        if !self.samples.is_empty() || sample.cpu > 0.0 || at > EVERY.as_secs_f32() {
            self.samples.push(sample);
            say(Event::Sample(sample));
        }
    }

    fn sum_up(self, wall: Duration) -> Summary {
        let processes = self.seen.into_values();
        let summary = summarize(
            &self.samples,
            processes.map(|s| (s.process, s.read, s.written)).collect(),
            wall,
        );
        Summary {
            cores: self.cores.unwrap_or(summary.cores),
            ..summary
        }
    }
}

/// What a process worked on, from its arguments: the crate a `rustc`
/// compiles, or the first thing it was given that is not an option.
pub fn detail(cmd: &[String]) -> String {
    let args = cmd.get(1..).unwrap_or_default();
    if let Some(i) = args.iter().position(|a| a == "--crate-name")
        && let Some(name) = args.get(i + 1)
    {
        return name.clone();
    }
    for arg in args {
        if arg.starts_with('-') || arg.contains('=') && !arg.contains('/') {
            continue;
        }
        let path = Path::new(arg);
        let short = path
            .file_name()
            .map(|f| f.to_string_lossy().into_owned())
            .unwrap_or_else(|| arg.clone());
        return short.chars().take(60).collect();
    }
    String::new()
}

/// What a run cost, from its samples and the processes it started, each with
/// what it read and wrote.
pub fn summarize(
    samples: &[Sample],
    processes: Vec<(Process, u64, u64)>,
    wall: Duration,
) -> Summary {
    let mut summary = Summary {
        wall,
        cores: cores(),
        started: processes.len(),
        ..Summary::default()
    };
    for s in samples {
        summary.peak_cpu = summary.peak_cpu.max(s.cpu);
        summary.peak_memory = summary.peak_memory.max(s.memory);
        summary.peak_processes = summary.peak_processes.max(s.processes);
    }
    let mut heaviest = Vec::with_capacity(processes.len());
    for (process, read, written) in processes {
        summary.cpu_time += process.cpu_time;
        summary.read += read;
        summary.written += written;
        heaviest.push(process);
    }
    let secs = wall.as_secs_f32();
    if secs > 0.0 {
        summary.average_cpu = summary.cpu_time as f32 / 10.0 / secs;
    }
    heaviest.sort_by(|a, b| {
        b.cpu_time
            .cmp(&a.cpu_time)
            .then(b.peak_memory.cmp(&a.peak_memory))
            .then(a.from.total_cmp(&b.from))
    });
    heaviest.truncate(KEPT);
    summary.heaviest = heaviest;
    summary
}

/// The text without the escape sequences of terminals: colors, cursor.
pub fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\u{1b}' {
            out.push(c);
            continue;
        }
        match chars.peek() {
            Some('[') => {
                chars.next();
                for c in chars.by_ref() {
                    if ('@'..='~').contains(&c) {
                        break;
                    }
                }
            }
            Some(']') => {
                // Until the bell or the string terminator.
                chars.next();
                while let Some(c) = chars.next() {
                    if c == '\u{7}' || c == '\u{1b}' && chars.next_if_eq(&'\\').is_some() {
                        break;
                    }
                }
            }
            Some(_) => {
                chars.next();
            }
            None => {}
        }
    }
    out
}

/// A duration: `850 ms`, `4.2 s` (`4,2 s` in French), `2 min 05 s`.
pub fn duration(t: &Strings, d: Duration) -> String {
    let ms = d.as_millis();
    if ms < 1000 {
        format!("{ms} ms")
    } else if ms < 60_000 {
        format!("{} s", t.tenths(d.as_secs_f64()))
    } else {
        let s = d.as_secs();
        format!("{} min {:02} s", s / 60, s % 60)
    }
}

/// How a value changed from a run to the next: `+12 %`, `−30 %`; none when
/// the change is too small to say.
pub fn change(before: f64, now: f64) -> Option<f64> {
    if before <= 0.0 {
        return None;
    }
    let percent = (now - before) / before * 100.0;
    (percent.abs() >= 3.0).then_some(percent)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_every_process_the_command_started() {
        let table = [
            (1, None),
            (10, Some(1)),
            (11, Some(10)),
            (12, Some(10)),
            (13, Some(12)),
            (20, Some(1)),
            (21, Some(21)),
        ];
        assert_eq!(descendants(table, 10), [10, 11, 12, 13]);
        assert_eq!(descendants(table, 13), [13]);
        assert_eq!(descendants(table, 99), Vec::<u32>::new());
    }

    #[test]
    fn says_what_a_process_worked_on() {
        let args = |s: &str| s.split(' ').map(str::to_owned).collect::<Vec<_>>();
        assert_eq!(
            detail(&args(
                "rustc --crate-name vyron_ui --edition=2024 crates/vyron-ui/src/lib.rs"
            )),
            "vyron_ui"
        );
        assert_eq!(
            detail(&args("node /app/node_modules/.bin/vite build")),
            "vite"
        );
        assert_eq!(detail(&args("cc -O2 -c src/zlib/deflate.c")), "deflate.c");
        assert_eq!(detail(&args("sleep")), "");
        assert_eq!(detail(&[]), "");
    }

    #[test]
    fn sums_up_a_run() {
        let samples = [
            Sample {
                at: 0.25,
                cpu: 150.0,
                memory: 300,
                processes: 3,
                ..Sample::default()
            },
            Sample {
                at: 0.5,
                cpu: 380.0,
                memory: 200,
                processes: 5,
                ..Sample::default()
            },
        ];
        let process = |name: &str, cpu_time, peak_memory| Process {
            name: name.into(),
            cpu_time,
            peak_memory,
            ..Process::default()
        };
        let summary = summarize(
            &samples,
            vec![
                (process("sh", 10, 5), 0, 0),
                (process("rustc", 1500, 900), 4096, 100),
                (process("cc", 490, 50), 10, 20),
            ],
            Duration::from_secs(1),
        );
        assert_eq!(summary.peak_cpu, 380.0);
        assert_eq!(summary.peak_memory, 300);
        assert_eq!(summary.peak_processes, 5);
        assert_eq!(summary.started, 3);
        assert_eq!(summary.cpu_time, 2000);
        assert_eq!(summary.average_cpu, 200.0);
        assert_eq!((summary.read, summary.written), (4106, 120));
        let names: Vec<&str> = summary.heaviest.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["rustc", "cc", "sh"]);
    }

    #[test]
    fn writes_durations_and_changes() {
        use vyron_core::i18n::Locale;
        let t = Locale::En.strings();
        let took = Duration::from_millis(4210);
        assert_eq!(duration(Locale::Fr.strings(), took), "4,2 s");
        assert_eq!(duration(Locale::Es.strings(), took), "4,2 s");
        assert_eq!(duration(t, Duration::from_millis(850)), "850 ms");
        assert_eq!(duration(t, Duration::from_millis(4210)), "4.2 s");
        assert_eq!(duration(t, Duration::from_secs(125)), "2 min 05 s");
        assert_eq!(change(10.0, 12.0), Some(20.0));
        assert_eq!(change(10.0, 10.1), None);
        assert_eq!(change(0.0, 5.0), None);
        assert_eq!(
            strip_ansi(
                "\u{1b}[1m\u{1b}[32m   Compiling\u{1b}[0m vyron \u{1b}]8;;http://x\u{1b}\\link"
            ),
            "   Compiling vyron link"
        );
    }

    /// Runs a command to its end, and tells what it said.
    fn watched(command: &str, dir: &Path) -> (Vec<Event>, Summary) {
        let mut events = Vec::new();
        let never = AtomicBool::new(false);
        let summary = observe(command, dir, None, &|| true, &never, &mut |e| {
            events.push(e)
        });
        (events, summary.unwrap())
    }

    #[test]
    fn watches_a_command_to_its_end() {
        let (events, summary) = watched("echo observed && exit 3", &std::env::temp_dir());
        let output: Vec<&str> = events
            .iter()
            .filter_map(|e| match e {
                Event::Output(line) => Some(line.trim()),
                Event::Sample(_) => None,
            })
            .collect();
        assert_eq!(output, ["observed"]);
        assert_eq!(summary.code, Some(3));
        assert!(!summary.ok() && !summary.stopped);
        assert!(summary.started >= 1, "{summary:?}");
    }

    #[test]
    fn a_command_runs_in_the_folder_as_the_disk_names_it() {
        let dir = std::env::temp_dir().join(format!("vyron-observed-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        let _ = watched("echo ran> \"its mark.txt\"", &dir);
        let mark = std::fs::read_to_string(dir.join("its mark.txt")).unwrap();
        assert_eq!(mark.trim(), "ran");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Many tools of JavaScript turn their warnings into errors when `CI` is
    /// set: what is measured would not be the build of the person.
    #[test]
    fn nothing_is_added_to_what_a_command_receives() {
        let command = if cfg!(windows) {
            "echo [%CI%%NO_COLOR%]"
        } else {
            "echo \"[$CI$NO_COLOR]\""
        };
        // One that is not there stays as it was written, for `cmd`.
        let told = |name: &str| match std::env::var(name) {
            Err(_) if cfg!(windows) => format!("%{name}%"),
            own => own.unwrap_or_default(),
        };
        let (events, _) = watched(command, &std::env::temp_dir());
        let line = format!("[{}{}]", told("CI"), told("NO_COLOR"));
        assert!(events.contains(&Event::Output(line)), "{events:?}");
    }

    #[test]
    fn a_command_that_may_no_longer_start_is_said() {
        let never = AtomicBool::new(false);
        let dir = std::env::temp_dir();
        let mut events = Vec::new();
        let ran = observe("echo ran", &dir, None, &|| false, &never, &mut |e| {
            events.push(e)
        });
        assert!(ran.unwrap_err().contains("Nothing was run"));
        assert!(events.is_empty(), "{events:?}");
    }

    /// A program the command left behind holds its output open: the command
    /// is over all the same, and its last words are not lost.
    #[cfg(unix)]
    #[test]
    fn does_not_wait_for_what_a_command_left_behind() {
        let start = Instant::now();
        let (events, summary) = watched("sleep 25 & printf 'one\\nlast'", &std::env::temp_dir());
        assert!(start.elapsed() < Duration::from_secs(15), "it waited");
        let said = |line: &str| events.contains(&Event::Output(line.into()));
        assert!(said("one") && said("last"), "{events:?}");
        assert_eq!(summary.code, Some(0));
        assert!(!summary.stopped);
    }

    #[test]
    fn stops_a_command_and_what_it_started() {
        let command = if cfg!(windows) {
            "ping -n 30 127.0.0.1"
        } else {
            "sleep 30"
        };
        let stop = AtomicBool::new(false);
        let start = Instant::now();
        let summary = thread::scope(|scope| {
            scope.spawn(|| {
                thread::sleep(Duration::from_millis(400));
                stop.store(true, std::sync::atomic::Ordering::Relaxed);
            });
            observe(
                command,
                &std::env::temp_dir(),
                None,
                &|| true,
                &stop,
                &mut |_| {},
            )
        });
        assert!(start.elapsed() < Duration::from_secs(10), "not stopped");
        let summary = summary.unwrap();
        assert!(summary.stopped);
        assert_eq!(summary.code, None);
        assert!(summary.wall < Duration::from_secs(10));
    }
}
