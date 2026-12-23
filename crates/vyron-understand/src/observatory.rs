//! Performance Observatory: a command of the project — a build, its tests —
//! run while VYRON watches it, and every process it starts: how much of the
//! processor and of the memory they take, moment by moment, what they read
//! and write on the disk, and which of them cost the most.

use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::{Duration, Instant};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
use vyron_core::process;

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

/// What a run sends while it goes.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// What its processes take now.
    Sample(Sample),
    /// A line it wrote.
    Output(String),
    /// It ended.
    Done(Summary),
    /// It could not be watched.
    Failed(String),
}

/// A command running under watch.
pub struct Run {
    events: Receiver<Event>,
    stop: Arc<AtomicBool>,
}

impl Run {
    /// What happened since the last call.
    pub fn events(&self) -> Vec<Event> {
        self.events.try_iter().collect()
    }

    /// Stops the command and every process it started.
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// The cores of the machine.
pub fn cores() -> usize {
    static CORES: OnceLock<usize> = OnceLock::new();
    *CORES.get_or_init(|| thread::available_parallelism().map_or(1, |n| n.get()))
}

/// Runs `command` in `dir`, through the shell of the system, and watches it.
pub fn observe(command: &str, dir: &Path) -> std::io::Result<Run> {
    let mut child = process::shell(command, dir)?
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let (tx, events) = channel();
    let stop = Arc::new(AtomicBool::new(false));
    let mut readers = Vec::new();
    // Read, then watched, each on a thread of its own: a computer that
    // cannot start one gets an error, and the command does not run unread.
    let started = (|| {
        if let Some(out) = child.stdout.take() {
            readers.push(read_lines("vyron-observe-stdout", out, tx.clone())?);
        }
        if let Some(err) = child.stderr.take() {
            readers.push(read_lines("vyron-observe-stderr", err, tx.clone())?);
        }
        std::io::Result::Ok(())
    })();
    if let Err(e) = started {
        let _ = child.kill();
        let _ = child.wait();
        return Err(e);
    }
    let flag = stop.clone();
    // The command waits in a slot: if the watcher cannot start, it is
    // taken back and stopped.
    let slot = Arc::new(std::sync::Mutex::new(Some(child)));
    let given = slot.clone();
    let watched = thread::Builder::new()
        .name("vyron-observe".into())
        .spawn(move || {
            let child = given.lock().ok().and_then(|mut c| c.take());
            if let Some(child) = child {
                watch(child, flag, tx, readers);
            }
        });
    if let Err(e) = watched {
        if let Some(mut child) = slot.lock().ok().and_then(|mut c| c.take()) {
            let _ = child.kill();
            let _ = child.wait();
        }
        return Err(e);
    }
    Ok(Run { events, stop })
}

/// Sends the lines of an output as they come.
fn read_lines(
    name: &str,
    from: impl Read + Send + 'static,
    tx: Sender<Event>,
) -> std::io::Result<thread::JoinHandle<()>> {
    thread::Builder::new().name(name.into()).spawn(move || {
        let mut reader = BufReader::new(from);
        let mut line = Vec::new();
        loop {
            line.clear();
            match reader.read_until(b'\n', &mut line) {
                Ok(0) | Err(_) => break,
                Ok(_) => {
                    let text = String::from_utf8_lossy(&line);
                    let text = strip_ansi(text.trim_end_matches(['\n', '\r']));
                    // Progress bars redraw themselves with `\r`: the last state.
                    let text = text.rsplit('\r').next().unwrap_or_default().to_owned();
                    if tx.send(Event::Output(text)).is_err() {
                        break;
                    }
                }
            }
        }
    })
}

/// What is known of a process seen during the run.
#[derive(Default)]
struct Seen {
    process: Process,
    read: u64,
    written: u64,
}

/// Measures the processes of the command until it ends.
fn watch(
    mut child: Child,
    stop: Arc<AtomicBool>,
    tx: Sender<Event>,
    readers: Vec<thread::JoinHandle<()>>,
) {
    let start = Instant::now();
    let root = Pid::from_u32(child.id());
    let mut system = match System::new() {
        Ok(s) => s,
        Err(e) => {
            let _ = child.kill();
            let _ = child.wait();
            let _ = tx.send(Event::Failed(e.to_string()));
            return;
        }
    };
    let kind = ProcessRefreshKind::nothing()
        .with_cpu()
        .with_memory()
        .with_disk_usage()
        .with_cmd(UpdateKind::OnlyIfNotSet);
    let mut seen: HashMap<Pid, Seen> = HashMap::new();
    let mut samples: Vec<Sample> = Vec::new();
    let mut stopped = false;
    let status = loop {
        system.refresh_processes_specifics(ProcessesToUpdate::All, true, kind);
        let at = start.elapsed().as_secs_f32();
        let tree = descendants(
            system
                .processes()
                .iter()
                // The threads of a process (listed as processes on Linux)
                // share its memory: counted once, with it.
                .filter(|(_, p)| p.thread_kind().is_none())
                .map(|(pid, p)| (pid.as_u32(), p.parent().map(Pid::as_u32))),
            root.as_u32(),
        );
        let mut sample = Sample {
            at,
            ..Sample::default()
        };
        for pid in &tree {
            let Some(p) = system.process(Pid::from_u32(*pid)) else {
                continue;
            };
            let disk = p.disk_usage();
            sample.cpu += p.cpu_usage();
            sample.memory += p.memory();
            sample.processes += 1;
            sample.read += disk.read_bytes;
            sample.written += disk.written_bytes;
            let s = seen.entry(Pid::from_u32(*pid)).or_insert_with(|| Seen {
                process: Process {
                    name: p.name().to_string_lossy().into_owned(),
                    detail: detail(
                        &p.cmd()
                            .iter()
                            .map(|a| a.to_string_lossy().into_owned())
                            .collect::<Vec<_>>(),
                    ),
                    from: at,
                    ..Process::default()
                },
                ..Seen::default()
            });
            s.process.cpu_time = s.process.cpu_time.max(p.accumulated_cpu_time());
            s.process.peak_memory = s.process.peak_memory.max(p.memory());
            s.process.to = at;
            s.read = s.read.max(disk.total_read_bytes);
            s.written = s.written.max(disk.total_written_bytes);
        }
        // The first measure of the processor is always zero: not sent.
        if !samples.is_empty() || sample.cpu > 0.0 || at > EVERY.as_secs_f32() {
            samples.push(sample);
            if tx.send(Event::Sample(sample)).is_err() {
                stop.store(true, Ordering::Relaxed);
            }
        }
        if stop.load(Ordering::Relaxed) && !stopped {
            stopped = true;
            // The deepest first, so that none starts another.
            for pid in tree.iter().rev() {
                if let Some(p) = system.process(Pid::from_u32(*pid)) {
                    p.kill();
                }
            }
            let _ = child.kill();
        }
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {}
            Err(_) => break None,
        }
        thread::sleep(EVERY);
    };
    for reader in readers {
        let _ = reader.join();
    }
    let wall = start.elapsed();
    let mut summary = summarize(
        &samples,
        seen.into_values()
            .map(|s| (s.process, s.read, s.written))
            .collect(),
        wall,
    );
    summary.code = if stopped {
        None
    } else {
        status.and_then(|s| s.code())
    };
    summary.stopped = stopped;
    let _ = tx.send(Event::Done(summary));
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

/// A size: `512 B`, `3.4 MB`, `1.20 GB`.
pub fn bytes(n: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = n as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    match unit {
        0 => format!("{n} B"),
        _ if value >= 100.0 => format!("{value:.0} {}", UNITS[unit]),
        _ if value >= 10.0 => format!("{value:.1} {}", UNITS[unit]),
        _ => format!("{value:.2} {}", UNITS[unit]),
    }
}

/// A duration: `850 ms`, `4.2 s`, `2 min 05 s`.
pub fn duration(d: Duration) -> String {
    let ms = d.as_millis();
    if ms < 1000 {
        format!("{ms} ms")
    } else if ms < 60_000 {
        format!("{:.1} s", d.as_secs_f32())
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
    fn writes_sizes_durations_and_changes() {
        assert_eq!(bytes(512), "512 B");
        assert_eq!(bytes(3_565_158), "3.40 MB");
        assert_eq!(bytes(52_428_800), "50.0 MB");
        assert_eq!(bytes(1_288_490_189), "1.20 GB");
        assert_eq!(duration(Duration::from_millis(850)), "850 ms");
        assert_eq!(duration(Duration::from_millis(4210)), "4.2 s");
        assert_eq!(duration(Duration::from_secs(125)), "2 min 05 s");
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

    #[test]
    fn watches_a_command_to_its_end() {
        let dir = std::env::temp_dir();
        let run = observe("echo observed && exit 3", &dir).unwrap();
        let mut output = Vec::new();
        let summary = loop {
            let mut done = None;
            for event in run.events() {
                match event {
                    Event::Output(line) => output.push(line),
                    Event::Done(s) => done = Some(s),
                    Event::Failed(e) => panic!("{e}"),
                    Event::Sample(_) => {}
                }
            }
            if let Some(s) = done {
                break s;
            }
            thread::sleep(Duration::from_millis(20));
        };
        assert_eq!(
            output.iter().map(|l| l.trim()).collect::<Vec<_>>(),
            ["observed"]
        );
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
        let run = observe("echo ran> \"its mark.txt\"", &dir).unwrap();
        let start = Instant::now();
        while !run.events().iter().any(|e| matches!(e, Event::Done(_))) {
            assert!(start.elapsed() < Duration::from_secs(30), "not over");
            thread::sleep(Duration::from_millis(20));
        }
        let mark = std::fs::read_to_string(dir.join("its mark.txt")).unwrap();
        assert_eq!(mark.trim(), "ran");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn stops_a_command_and_what_it_started() {
        let command = if cfg!(windows) {
            "ping -n 30 127.0.0.1"
        } else {
            "sleep 30"
        };
        let run = observe(command, &std::env::temp_dir()).unwrap();
        thread::sleep(Duration::from_millis(400));
        run.stop();
        let start = Instant::now();
        let summary = loop {
            if let Some(Event::Done(s)) = run
                .events()
                .into_iter()
                .find(|e| matches!(e, Event::Done(_)))
            {
                break s;
            }
            assert!(start.elapsed() < Duration::from_secs(10), "not stopped");
            thread::sleep(Duration::from_millis(20));
        };
        assert!(summary.stopped);
        assert_eq!(summary.code, None);
        assert!(summary.wall < Duration::from_secs(10));
    }
}
