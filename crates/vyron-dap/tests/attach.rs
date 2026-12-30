//! The real debuggers of the machine, on programs that already run: they
//! stop there, and the programs go on once the session is over. Ignored by
//! default: `cargo test -p vyron-dap --test attach -- --ignored`.

#[cfg(target_os = "linux")]
#[path = "../../vyron-core/tests/elsewhere/mod.rs"]
mod elsewhere;

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};
use vyron_dap::adapters::{self, Kind, Plan};
use vyron_dap::attach::{self, Target};
use vyron_dap::{Incoming, Session, Value, json};

/// Nothing stops what gets ready.
static GO_ON: AtomicBool = AtomicBool::new(false);

/// A program that counts for ever, and what it writes; it ends with this.
struct Counts {
    child: Child,
    lines: Receiver<String>,
    target: Target,
    dir: PathBuf,
}

impl Drop for Counts {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A folder with these files.
fn folder(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("vyron-attach-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let dir = vyron_core::process::plain(&dir.canonicalize().unwrap());
    for (file, text) in files {
        std::fs::write(dir.join(file), text).unwrap();
    }
    dir
}

impl Counts {
    fn start(dir: PathBuf, program: &Path, args: &[&str]) -> Counts {
        let mut child = Command::new(program)
            .args(args)
            .current_dir(&dir)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let (to, lines) = channel();
        let from = BufReader::new(child.stdout.take().unwrap());
        std::thread::spawn(move || {
            for line in from.lines().map_while(Result::ok) {
                let _ = to.send(line);
            }
        });
        let mut command = vec![program.to_string_lossy().into_owned()];
        command.extend(args.iter().map(|&a| a.to_owned()));
        let target = Target {
            pid: child.id(),
            program: program.to_path_buf(),
            command,
            cwd: Some(dir.clone()),
            there: None,
        };
        let counts = Counts {
            child,
            lines,
            target,
            dir,
        };
        counts.goes_on();
        counts
    }

    /// It writes more than what was already there.
    fn goes_on(&self) {
        let _ = self.lines.try_iter().count();
        for _ in 0..3 {
            let line = self.lines.recv_timeout(Duration::from_secs(20));
            assert!(line.is_ok(), "it no longer counts");
        }
    }
}

/// Waits for what is wanted, keeping the rest.
fn wait_for(
    session: &mut Session,
    seen: &mut Vec<Incoming>,
    mut wanted: impl FnMut(&Incoming) -> bool,
) -> Incoming {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(40) {
        if let Some(at) = seen.iter().position(&mut wanted) {
            return seen.remove(at);
        }
        if let Some(m) = session.wait(Duration::from_millis(200)) {
            if let Incoming::Closed(why) = &m {
                panic!("the debugger left: {why}; {seen:#?}");
            }
            seen.push(m);
        }
    }
    panic!("nothing came; seen: {seen:#?}");
}

fn answer(session: &mut Session, seen: &mut Vec<Incoming>, seq: i64) -> Value {
    let its =
        |m: &Incoming| matches!(m, Incoming::Response { request_seq, .. } if *request_seq == seq);
    match wait_for(session, seen, its) {
        Incoming::Response {
            result, command, ..
        } => result.unwrap_or_else(|e| panic!("{command}: {e}")),
        _ => unreachable!(),
    }
}

fn event(session: &mut Session, seen: &mut Vec<Incoming>, name: &str) -> Value {
    let its = |m: &Incoming| matches!(m, Incoming::Event { event, .. } if event == name);
    match wait_for(session, seen, its) {
        Incoming::Event { body, .. } => body,
        _ => unreachable!(),
    }
}

/// Holds the program, stopped where it counts; `twice` is there the double
/// of `n`.
fn stopped(plan: &Plan, file: &Path, line: i64) -> Session {
    let kind = plan.adapter.kind;
    assert!(plan.attached);
    let mut session = Session::start_for(plan, || {}).unwrap();
    let mut seen = Vec::new();
    let able = session.request("initialize", adapters::initialize_arguments(kind, "en"));
    answer(&mut session, &mut seen, able);
    let attach = session.request("attach", plan.launch.clone());
    event(&mut session, &mut seen, "initialized");
    let points = json!({ "source": { "path": file }, "breakpoints": [{ "line": line }] });
    let points = session.request("setBreakpoints", points);
    answer(&mut session, &mut seen, points);
    let done = session.request("configurationDone", json!({}));
    answer(&mut session, &mut seen, done);
    answer(&mut session, &mut seen, attach);
    let mut stop = event(&mut session, &mut seen, "stopped");
    if adapters::holds_first(kind, &stop) {
        session.request("continue", json!({ "threadId": stop["threadId"] }));
        stop = event(&mut session, &mut seen, "stopped");
    }
    let trace = session.request("stackTrace", json!({ "threadId": stop["threadId"] }));
    let trace = answer(&mut session, &mut seen, trace);
    let top = &trace["stackFrames"][0];
    assert_eq!(top["line"], line, "{trace}");
    let value = |session: &mut Session, seen: &mut Vec<Incoming>, name: &str| -> i64 {
        let asked = json!({
            "expression": name, "frameId": top["id"], "context": "watch",
        });
        let asked = session.request("evaluate", asked);
        let told = answer(session, seen, asked);
        let text = told["result"].as_str().unwrap();
        let number = text.rsplit(' ').next().unwrap();
        number.parse().unwrap_or_else(|_| panic!("{name}: {text}"))
    };
    let n = value(&mut session, &mut seen, "n");
    assert_eq!(value(&mut session, &mut seen, "twice"), 2 * n);
    session
}

/// Stops it, lets it go, twice.
fn is_debugged(counts: &Counts, file: &str, line: i64, kind: Option<Kind>) {
    let file = counts.dir.join(file);
    for _ in 0..2 {
        let plan = attach::prepare(&counts.target, Some(&counts.dir), &GO_ON);
        let mut plan = plan.unwrap_or_else(|p| panic!("{p:?}"));
        if let Some(kind) = kind
            && plan.adapter.kind != kind
        {
            plan = Plan {
                adapter: gdb(),
                launch: json!({ "pid": counts.target.pid }),
                ..plan
            };
        }
        let session = stopped(&plan, &file, line);
        let _ = counts.lines.try_iter().count();
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(counts.lines.try_iter().count(), 0, "it is stopped");
        drop(session);
        let_go();
        counts.goes_on();
    }
}

fn gdb() -> adapters::Adapter {
    adapters::Adapter {
        kind: Kind::Gdb,
        program: vyron_core::process::which("gdb").unwrap(),
        args: vec!["--interpreter=dap".into(), "-q".into()],
    }
}

const C: &str = "#include <stdio.h>\n#include <time.h>\n\nstatic int turn(int n) {\n  \
    int twice = n * 2;\n  return twice;\n}\n\nint main(void) {\n  \
    struct timespec pause = {0, 50000000};\n  for (int i = 0;; i++) {\n    \
    printf(\"%d\\n\", turn(i));\n    fflush(stdout);\n    nanosleep(&pause, 0);\n  }\n}\n";

fn of_c(name: &str) -> Counts {
    let dir = folder(name, &[("count.c", C)]);
    let program = dir.join("count");
    let made = Command::new("cc")
        .args(["-g", "-O0", "count.c", "-o", "count"])
        .current_dir(&dir)
        .status();
    assert!(made.unwrap().success());
    Counts::start(dir, &program, &[])
}

#[test]
#[ignore = "needs a C compiler and lldb-dap or gdb, on Linux or macOS"]
fn a_c_program_that_runs_is_debugged() {
    is_debugged(&of_c("c"), "count.c", 6, None);
}

#[test]
#[ignore = "needs a C compiler and gdb 14 or later, on Linux"]
fn a_c_program_that_runs_is_debugged_with_gdb() {
    is_debugged(&of_c("gdb"), "count.c", 6, Some(Kind::Gdb));
}

#[test]
#[ignore = "needs Python with debugpy, and gdb on Linux"]
fn a_python_program_that_runs_is_debugged() {
    is_debugged(&of_python("python"), "count.py", 6, None);
}

fn of_python(name: &str) -> Counts {
    let text = "import time\n\n\ndef turn(n):\n    twice = n * 2\n    return twice\n\n\n\
        i = 0\nwhile True:\n    print(turn(i), flush=True)\n    i += 1\n    time.sleep(0.05)\n";
    let dir = folder(name, &[("count.py", text)]);
    let python = vyron_core::process::which("python3").unwrap();
    let python = python.canonicalize().unwrap();
    Counts::start(dir, &python, &["count.py"])
}

#[test]
#[ignore = "needs Go and Delve"]
fn a_go_program_that_runs_is_debugged() {
    is_debugged(&of_go("go"), "count.go", 10, None);
}

fn of_go(name: &str) -> Counts {
    let text = "package main\n\nimport (\n\t\"fmt\"\n\t\"time\"\n)\n\nfunc turn(n int) int {\n\t\
        twice := n * 2\n\treturn twice\n}\n\nfunc main() {\n\tfor i := 0; ; i++ {\n\t\t\
        fmt.Println(turn(i))\n\t\ttime.Sleep(50 * time.Millisecond)\n\t}\n}\n";
    let dir = folder(name, &[("count.go", text), ("go.mod", "module count\n")]);
    let program = dir.join(format!("count{}", std::env::consts::EXE_SUFFIX));
    let made = Command::new("go")
        .args(["build", "-gcflags=all=-N -l", "-o"])
        .arg(&program)
        .arg(".")
        .current_dir(&dir)
        .status();
    assert!(made.unwrap().success());
    Counts::start(dir, &program, &[])
}

const JS: &str = "function turn(n) {\n  const twice = n * 2;\n  return twice;\n}\n\n\
    let i = 0;\nsetInterval(() => console.log(turn(i++)), 50);\n";

fn of_node(name: &str, args: &[&str]) -> Counts {
    let dir = folder(name, &[("count.js", JS)]);
    let node = vyron_core::process::which("node").unwrap();
    let mut args = args.to_vec();
    args.push("count.js");
    Counts::start(dir, &node, &args)
}

/// Waits until the program is let go, before the time VYRON leaves for it.
fn let_go() {
    let (start, most) = (Instant::now(), Duration::from_secs(20));
    attach::let_go(most);
    assert!(start.elapsed() < most, "still held");
}

/// Waits until nothing listens on `port` any more.
fn closes(port: u16) {
    let start = Instant::now();
    while std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
        assert!(start.elapsed() < Duration::from_secs(10), "still open");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Its inspector is opened for the session, and closed after it.
#[test]
#[ignore = "needs Node"]
fn a_javascript_program_that_runs_is_debugged() {
    let counts = of_node("node", &["--inspect-port=9341"]);
    is_debugged(&counts, "count.js", 3, None);
    closes(9341);
    counts.goes_on();
}

/// One that computes for long closes its inspector late: whoever comes back at
/// once does not take the one that is about to close.
#[test]
#[ignore = "needs Node"]
fn a_busy_javascript_program_is_debugged_again_at_once() {
    let text = JS.replace(
        "=> console.log(turn(i++))",
        "=> {\n  console.log(turn(i++));\n  const end = Date.now() + 300;\n  \
         while (Date.now() < end);\n}",
    );
    let dir = folder("node-busy", &[("count.js", &text)]);
    let node = vyron_core::process::which("node").unwrap();
    let counts = Counts::start(dir, &node, &["--inspect-port=9344", "count.js"]);
    let file = counts.dir.join("count.js");
    for _ in 0..4 {
        let plan =
            attach::prepare(&counts.target, None, &GO_ON).unwrap_or_else(|p| panic!("{p:?}"));
        assert_eq!(plan.launch["closes"], true, "it is a new one");
        drop(stopped(&plan, &file, 3));
    }
    let_go();
    closes(9344);
    counts.goes_on();
}

/// Whenever the next session comes, the one before may be closing the
/// inspector: the program hears it, and survives it.
#[test]
#[ignore = "needs Node"]
fn a_javascript_program_survives_whoever_comes_back() {
    let counts = of_node("node-back", &["--inspect-port=9346"]);
    let file = counts.dir.join("count.js");
    for pause in (0..=600).step_by(75) {
        let plan = attach::prepare(&counts.target, None, &GO_ON);
        let plan = plan.unwrap_or_else(|p| panic!("after {pause} ms: {p:?}"));
        drop(stopped(&plan, &file, 3));
        let_go();
        std::thread::sleep(Duration::from_millis(pause));
    }
    closes(9346);
    counts.goes_on();
}

/// One that the person opened stays open, and the port of another program is
/// not taken for its own.
#[test]
#[ignore = "needs Node"]
fn the_inspector_of_someone_else_stays_as_it_is() {
    let first = of_node("node-first", &["--inspect=9342"]);
    is_debugged(&first, "count.js", 3, None);
    std::thread::sleep(Duration::from_millis(500));
    assert!(std::net::TcpStream::connect(("127.0.0.1", 9342)).is_ok());
    let second = of_node("node-second", &["--inspect-port=9342"]);
    let plan = attach::prepare(&second.target, Some(&second.dir), &GO_ON);
    assert_eq!(plan, Err(adapters::Problem::PortTaken(9342)));
    first.goes_on();
    second.goes_on();
}

/// The session is over once the program is.
#[test]
#[ignore = "needs Node"]
fn the_end_of_a_javascript_program_is_told() {
    let dir = folder(
        "node-end",
        &[(
            "count.js",
            "setInterval(() => console.log(1), 50);\nsetTimeout(() => process.exit(3), 4000);\n",
        )],
    );
    let node = vyron_core::process::which("node").unwrap();
    let mut counts = Counts::start(dir, &node, &["--inspect-port=9343", "count.js"]);
    let plan = attach::prepare(&counts.target, None, &GO_ON).unwrap();
    let mut session = Session::start_for(&plan, || {}).unwrap();
    let mut seen = Vec::new();
    session.request("attach", plan.launch.clone());
    session.request("configurationDone", json!({}));
    event(&mut session, &mut seen, "terminated");
    assert_eq!(counts.child.wait().unwrap().code(), Some(3));
}

/// The same programs, that run in the container of the project: made up, its
/// files have other names.
#[cfg(target_os = "linux")]
mod there {
    use super::*;
    use elsewhere::Elsewhere;
    use std::sync::Arc;
    use vyron_core::process::Sides;

    /// The program, with the names it has there: found among those that run,
    /// and debugged by the names of here.
    fn is_debugged_there(counts: Counts, file: &str, line: i64) {
        let beside = counts.dir.with_extension("beside");
        let _ = std::fs::remove_dir_all(&beside);
        std::fs::create_dir_all(&beside).unwrap();
        // The project here is a link to that of there.
        let root = beside.join("shop");
        std::os::unix::fs::symlink(&counts.dir, &root).unwrap();
        std::os::unix::fs::symlink(&counts.dir, beside.join("there")).unwrap();
        let mut room = Elsewhere::of(&root, &beside);
        room.there = counts.dir.to_string_lossy().into_owned();
        let sides = Arc::new(Sides::new(Arc::new(room), beside.join("shelf")));

        let running = attach::running_there(&sides, &root, &GO_ON).unwrap();
        let its = |(target, _): &&(Target, u64)| target.pid == counts.target.pid;
        let (target, started) = running.iter().find(its).expect("it runs there");
        assert_eq!(target.cwd.as_deref(), Some(&*root));
        assert!(target.is_of(&root), "{target:?}");
        let now = std::time::SystemTime::now();
        let now = now.duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
        assert!(now.abs_diff(*started) < 120, "{started}, and it is {now}");
        let me = std::process::id();
        assert!(running.iter().any(|(target, _)| target.pid == me));

        for _ in 0..2 {
            let plan = attach::prepare(target, Some(&root), &GO_ON);
            let plan = plan.unwrap_or_else(|p| panic!("{p:?}"));
            assert_eq!(plan.there.as_ref(), Some(&sides));
            // Else it waits for the symbols of the system, on the Internet.
            let first = plan.launch["initCommands"][0].as_str();
            let quiet = first.is_some_and(|first| first.contains("debuginfod"));
            assert_eq!(quiet, plan.adapter.kind == Kind::Lldb, "{first:?}");
            let session = stopped(&plan, &root.join(file), line);
            let _ = counts.lines.try_iter().count();
            std::thread::sleep(Duration::from_millis(500));
            assert_eq!(counts.lines.try_iter().count(), 0, "it is stopped");
            drop(session);
            let_go();
            counts.goes_on();
        }
        drop(counts);
        std::fs::remove_dir_all(&beside).unwrap();
    }

    #[test]
    #[ignore = "needs a C compiler and lldb-dap or gdb, on Linux"]
    fn a_c_program_of_the_container_is_debugged() {
        is_debugged_there(of_c("there-c"), "count.c", 6);
    }

    #[test]
    #[ignore = "needs Python with debugpy, and gdb"]
    fn a_python_program_of_the_container_is_debugged() {
        is_debugged_there(of_python("there-python"), "count.py", 6);
    }

    #[test]
    #[ignore = "needs Go and Delve"]
    fn a_go_program_of_the_container_is_debugged() {
        is_debugged_there(of_go("there-go"), "count.go", 10);
    }

    #[test]
    #[ignore = "needs Node"]
    fn a_javascript_program_of_the_container_is_debugged() {
        let counts = of_node("there-node", &["--inspect-port=9345"]);
        is_debugged_there(counts, "count.js", 3);
        closes(9345);
    }
}
