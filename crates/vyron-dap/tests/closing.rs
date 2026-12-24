//! A debugger that hangs does not outlive VYRON, nor does the program it
//! runs, and VYRON does not wait long for them as it closes.
//!
//! This test program is also VYRON, the debugger and the program debugged:
//! it runs without the test harness, and starts itself with a role.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use vyron_dap::Session;

const ROLE: &str = "--role";

/// Shows that this program runs, for a minute at most.
fn beat(file: &Path) {
    let mut out = std::fs::File::create(file).unwrap();
    for _ in 0..1200 {
        out.write_all(b".").unwrap();
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn size(file: &Path) -> u64 {
    std::fs::metadata(file).map_or(0, |m| m.len())
}

fn runs(file: &Path) {
    let start = Instant::now();
    while size(file) == 0 {
        assert!(start.elapsed() < Duration::from_secs(30), "{file:?}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Whether what writes in `file` is gone.
fn is_gone(file: &Path) -> bool {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(10) {
        let before = size(file);
        std::thread::sleep(Duration::from_secs(1));
        if size(file) == before {
            return true;
        }
    }
    false
}

/// Plays a role; whether there was one to play.
fn played() -> bool {
    let args: Vec<String> = std::env::args().collect();
    let Some(at) = args.iter().position(|a| a == ROLE) else {
        return false;
    };
    let dir = PathBuf::from(&args[at + 2]);
    let me = std::env::current_exe().unwrap();
    match args[at + 1].as_str() {
        "program" => beat(&dir.join("program")),
        // It answers nothing, and does not see that its input is closed.
        "debugger" => {
            let mut program = Command::new(me);
            program.args([ROLE, "program", &args[at + 2]]);
            // As the debuggers do: a group of its own.
            #[cfg(unix)]
            std::os::unix::process::CommandExt::process_group(&mut program, 0);
            let mut child = program.spawn().unwrap();
            beat(&dir.join("debugger"));
            let _ = child.wait();
        }
        vyron => {
            let given = [ROLE, "debugger", &args[at + 2]].map(str::to_owned);
            let session = Session::start(&me, &given, &dir, || {}).unwrap();
            runs(&dir.join("debugger"));
            runs(&dir.join("program"));
            println!("closing");
            if vyron == "vyron" {
                // As the window does: the session is dropped with it.
                drop(session);
                vyron_core::process::finish(Duration::from_millis(500));
            } else {
                // A session that nothing dropped.
                vyron_core::process::finish(Duration::from_millis(500));
                std::mem::forget(session);
            }
        }
    }
    true
}

fn nothing_stays(role: &str) {
    let dir = std::env::temp_dir().join(format!("vyron-dap-{role}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut vyron = Command::new(std::env::current_exe().unwrap())
        .args([ROLE, role])
        .arg(&dir)
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut out = BufReader::new(vyron.stdout.take().unwrap());
    let mut line = String::new();
    out.read_line(&mut line).unwrap();
    assert_eq!(line.trim(), "closing");
    let start = Instant::now();
    out.read_to_string(&mut line).unwrap();
    assert!(vyron.wait().unwrap().success());
    let took = start.elapsed();
    assert!(took < Duration::from_secs(5), "closed after {took:?}");
    for who in ["debugger", "program"] {
        assert!(is_gone(&dir.join(who)), "{role}: the {who} still runs");
    }
    let _ = std::fs::remove_dir_all(&dir);
    println!("test nothing_stays_{role} ... ok");
}

fn main() {
    if played() {
        return;
    }
    nothing_stays("vyron");
    nothing_stays("vyron-in-a-hurry");
    println!("test result: ok. 2 passed; 0 failed; 0 ignored");
}
