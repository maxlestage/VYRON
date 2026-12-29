use super::*;
use std::path::Path;

/// A folder of its own for a test.
fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("vyron-run-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn order(command: &str, folder: &Path) -> Order<'static> {
    Order {
        id: TaskId::random().unwrap(),
        command: command.to_owned(),
        through: Vec::new(),
        folder: folder.to_path_buf(),
        room: None,
        limit: None,
        env: Vec::new(),
        outputs: Outputs::Apart,
        may: &|| true,
    }
}

/// What a run said: whether it started, and its lines.
#[derive(Debug, Default, PartialEq)]
struct Said {
    started: bool,
    lines: Vec<String>,
}

impl Said {
    fn hear(&mut self, step: Step) {
        match step {
            Step::Started(pid) => {
                assert!(pid > 1 && !self.started && self.lines.is_empty());
                self.started = true;
            }
            Step::Line(line) => {
                assert!(self.started);
                let line = String::from_utf8_lossy(line);
                self.lines.push(line.trim_end().to_owned());
            }
            Step::Tick => assert!(self.started),
        }
    }
}

/// Runs it to its end.
fn done(order: Order) -> (Ended, Said) {
    let (id, mut said) = (order.id, Said::default());
    let done = run(order, &AtomicBool::new(false), &mut |step| said.hear(step));
    assert_eq!(done.id(), id);
    (done.ended().clone(), said)
}

/// A command for `sh`, or for `cmd` on Windows.
fn on(unix: &'static str, windows: &'static str) -> &'static str {
    if cfg!(windows) { windows } else { unix }
}

/// A command that lasts, and writes in `ticks`: by a program it started, that
/// left its group, where a system has them.
fn lasting() -> String {
    if cfg!(windows) {
        return ["echo tick>>ticks& ping -n 2 127.0.0.1 >NUL"; 60].join("& ");
    }
    let writes = "for i in $(seq 1200); do echo tick >> ticks; sleep 0.05; done";
    match cfg!(target_os = "linux") {
        true => format!("setsid sh -c '{writes}' & wait"),
        // This shell has no `setsid`, and gives a group to each job.
        false => format!("set -m; ({writes}) & wait"),
    }
}

fn ticks(dir: &Path) -> u64 {
    std::fs::metadata(dir.join("ticks")).map_or(0, |m| m.len())
}

/// Fails when the program of [`lasting`] still writes.
#[track_caller]
fn is_gone(dir: &Path) {
    let before = ticks(dir);
    assert!(before > 0, "it never wrote");
    std::thread::sleep(Duration::from_millis(if cfg!(windows) {
        3_000
    } else {
        600
    }));
    assert_eq!(ticks(dir), before, "what it started still runs");
}

#[test]
fn a_run_says_how_it_ended() {
    let dir = folder("ends");
    let (ended, said) = done(order("echo Nora", &dir));
    assert_eq!((ended, said.lines), (Ended::Succeeded, vec!["Nora".into()]));
    let (ended, said) = done(order(on("echo no; exit 4", "echo no& exit 4"), &dir));
    assert_eq!(
        (ended, said.lines),
        (Ended::Failed(Some(4)), vec!["no".into()])
    );
    // No code at all: a failure, not a success.
    if cfg!(unix) {
        assert_eq!(done(order("kill -9 $$", &dir)).0, Ended::Failed(None));
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn what_does_not_start_says_why_and_leaves_nothing() {
    let dir = folder("not-started");
    let write = || order("echo Nora> left.txt", &dir);
    let nothing = |ended: Ended, said: Said| {
        assert_eq!(said, Said::default(), "{ended:?}");
        assert!(!dir.join("left.txt").exists());
        let Ended::NotStarted(why) = ended else {
            panic!("{ended:?}");
        };
        assert!(!why.is_empty());
    };
    let (ended, said) = done(Order {
        may: &|| false,
        ..write()
    });
    nothing(ended, said);
    let (ended, said) = done(Order {
        folder: dir.join("gone"),
        ..write()
    });
    nothing(ended, said);
    // Asked to stop before it started.
    let mut said = Said::default();
    let over = run(write(), &AtomicBool::new(true), &mut |step| said.hear(step));
    assert_eq!(
        (over.ended(), over.took()),
        (&Ended::Stopped, Duration::ZERO)
    );
    assert_eq!(said, Said::default());
    assert!(!dir.join("left.txt").exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_limit_stops_a_run_and_all_it_started() {
    let dir = folder("limit");
    // Longer for a computer so slow that nothing was written yet.
    for limit in [1, 5, 25] {
        let (ended, _) = done(Order {
            limit: Some(Duration::from_secs(limit)),
            ..order(&lasting(), &dir)
        });
        assert_eq!(ended, Ended::TimedOut);
        if ticks(&dir) > 0 {
            break;
        }
    }
    is_gone(&dir);
    let with = |command: &str, limit| {
        let limit = Some(limit);
        done(Order {
            limit,
            ..order(command, &dir)
        })
        .0
    };
    let lasts = on("sleep 60", "ping -n 60 127.0.0.1");
    assert_eq!(with(lasts, Duration::ZERO), Ended::TimedOut);
    assert_eq!(with("exit 3", Duration::MAX), Ended::Failed(Some(3)));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_run_that_is_stopped_stops_all_it_started() {
    let dir = folder("stop");
    let stop = AtomicBool::new(false);
    let over = run(order(&lasting(), &dir), &stop, &mut |step| {
        if step == Step::Tick && ticks(&dir) > 0 {
            stop.store(true, Ordering::Relaxed);
        }
    });
    assert_eq!(over.ended(), &Ended::Stopped);
    assert!(over.took() > Duration::ZERO && over.at() < SystemTime::now());
    is_gone(&dir);
    let _ = std::fs::remove_dir_all(dir);
}

/// What listens to it panics: the program does not go on unseen.
#[test]
fn a_run_nobody_follows_any_more_is_stopped() {
    let dir = folder("panic");
    let failed = std::panic::catch_unwind(|| {
        let never = AtomicBool::new(false);
        run(order(&lasting(), &dir), &never, &mut |step| {
            assert!(
                step != Step::Tick || ticks(&dir) == 0,
                "a bug in the reader"
            );
        })
    });
    assert!(failed.is_err());
    is_gone(&dir);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_run_says_whether_something_still_holds_its_output() {
    let dir = folder("held");
    for (command, held) in [
        ("echo a", false),
        ("exit 3", false),
        (
            on(
                "sleep 20 & echo a",
                "start /b ping -n 20 127.0.0.1 & echo a",
            ),
            true,
        ),
    ] {
        let done = run(order(command, &dir), &AtomicBool::new(false), &mut |_| {});
        assert_eq!(done.left_behind(), held, "{command}");
    }
    let none = run(
        order("echo a", &dir.join("missing")),
        &AtomicBool::new(false),
        &mut |_| {},
    );
    assert!(!none.left_behind());
    let _ = std::fs::remove_dir_all(dir);
}

/// It holds the output of the command, or writes in it for ever: it is left
/// alone, and the run is over.
#[cfg(unix)]
#[test]
fn what_a_command_leaves_behind_goes_on_and_is_not_waited_for() {
    let dir = folder("behind");
    let start = Instant::now();
    let (ended, said) = done(order("sleep 60 & echo $!; printf 'the last'; exit 3", &dir));
    assert!(
        start.elapsed() < Duration::from_secs(40),
        "it was waited for"
    );
    assert_eq!(ended, Ended::Failed(Some(3)));
    let [pid, last] = &said.lines[..] else {
        panic!("{said:?}");
    };
    assert_eq!(last, "the last");
    let (left, _) = done(order(&format!("kill {pid}"), &dir));
    assert_eq!(left, Ended::Succeeded, "it was stopped");

    let start = Instant::now();
    let speaks = "(for i in $(seq 1200); do echo $i; sleep 0.05; done) & exit 0";
    let (ended, _) = done(order(speaks, &dir));
    assert!(
        start.elapsed() < Duration::from_secs(40),
        "it was waited for"
    );
    assert_eq!(ended, Ended::Succeeded);
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(unix)]
#[test]
fn a_program_that_closed_its_outputs_still_ends() {
    let dir = folder("closed");
    let (ended, said) = done(order(
        "echo one; printf two; exec >&- 2>&-; sleep 0.3; exit 5",
        &dir,
    ));
    assert_eq!(ended, Ended::Failed(Some(5)));
    assert_eq!(said.lines, ["one", "two"]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_two_outputs_read_together_keep_their_order() {
    let dir = folder("together");
    let command = on(
        "echo out a; echo err b >&2; echo out c; echo err d >&2",
        "echo out a& echo err b>&2& echo out c& echo err d>&2",
    );
    let (ended, said) = done(Order {
        outputs: Outputs::Together,
        ..order(command, &dir)
    });
    assert_eq!(ended, Ended::Succeeded);
    assert_eq!(said.lines, ["out a", "err b", "out c", "err d"]);
    let (_, mut said) = done(order(command, &dir));
    said.lines.sort();
    assert_eq!(said.lines, ["err b", "err d", "out a", "out c"]);
    let _ = std::fs::remove_dir_all(dir);
}

/// It waits for what it wrote to be read: nothing is lost, and the memory
/// does not fill up.
#[cfg(unix)]
#[test]
fn a_program_that_writes_a_lot_waits_to_be_read() {
    let dir = folder("a-lot");
    let line = "a line that is written again and again";
    let command = format!("yes '{line}' | head -n 100000; : > written");
    let (mut lines, mut early) = (0, false);
    let over = run(
        order(&command, &dir),
        &AtomicBool::new(false),
        &mut |step| {
            let Step::Line(said) = step else {
                return;
            };
            if lines == 0 {
                // More than it needs to write everything.
                std::thread::sleep(Duration::from_secs(1));
                early = dir.join("written").exists();
            }
            lines += 1;
            assert_eq!(said, format!("{line}\n").as_bytes());
        },
    );
    assert_eq!(over.ended(), &Ended::Succeeded);
    assert_eq!((lines, early), (100_000, false));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_program_that_never_stops_writing_can_be_stopped() {
    let dir = folder("endless");
    let stop = AtomicBool::new(false);
    let mut lines = 0;
    let command = on("yes", "for /L %i in (0,0,1) do @echo y");
    let over = run(order(command, &dir), &stop, &mut |step| {
        lines += usize::from(matches!(step, Step::Line(_)));
        stop.store(lines > 1_000, Ordering::Relaxed);
    });
    assert_eq!(over.ended(), &Ended::Stopped);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_program_receives_the_variables_it_is_given_and_no_other() {
    // One that Cargo gives to every test.
    const GIVEN: &str = "CARGO_MANIFEST_DIR";
    let dir = folder("variables");
    let command = on(
        "echo \"[$CARGO_MANIFEST_DIR][$NORA_CITY][$CI_OF_NORA]\"",
        "echo [%CARGO_MANIFEST_DIR%][%NORA_CITY%][%CI_OF_NORA%]",
    );
    let said = |env| {
        done(Order {
            env,
            ..order(command, &dir)
        })
        .1
        .lines
    };
    let given = std::env::var(GIVEN).unwrap();
    let (city, none) = (on("", "%NORA_CITY%"), on("", "%CI_OF_NORA%"));
    assert_eq!(said(Vec::new()), [format!("[{given}][{city}][{none}]")]);
    let env = vec![
        (GIVEN.into(), None),
        ("NORA_CITY".into(), Some("Lyon".into())),
    ];
    let removed = on("", "%CARGO_MANIFEST_DIR%");
    assert_eq!(said(env), [format!("[{removed}][Lyon][{none}]")]);
    let _ = std::fs::remove_dir_all(dir);
}

/// Opened from the desktop, VYRON has a `PATH` without the folders of the
/// person. It is that of a program that has another one: this test itself,
/// started again.
#[test]
fn a_program_of_the_person_is_found_without_the_path_of_a_terminal() {
    const AGAIN: &str = "VYRON_TEST_BARE_PATH";
    let test = "a_program_of_the_person_is_found_without_the_path_of_a_terminal";
    if std::env::var_os(AGAIN).is_some() {
        let (ended, said) = done(order("nora-build", &std::env::temp_dir()));
        assert_eq!(
            (ended, said.lines),
            (Ended::Succeeded, vec!["built".into()])
        );
        return;
    }
    let home = folder("home");
    let bin = home.join(".cargo/bin");
    std::fs::create_dir_all(&bin).unwrap();
    let program = bin.join(on("nora-build", "nora-build.cmd"));
    std::fs::write(&program, on("#!/bin/sh\necho built\n", "@echo built\r\n")).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let system = std::env::var_os("SystemRoot").map(|root| PathBuf::from(root).join("System32"));
    let mut again = Command::new(std::env::current_exe().unwrap());
    let done = process::no_window(&mut again)
        .args([test, "--nocapture"])
        .env(AGAIN, "1")
        .env("HOME", &home)
        .env("PATH", system.unwrap_or_else(|| "/usr/bin:/bin".into()))
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&done.stdout);
    assert!(done.status.success() && said.contains("1 passed"), "{said}");
    let _ = std::fs::remove_dir_all(home);
}

#[test]
fn two_runs_at_once_do_not_hear_each_other() {
    let dir = folder("two");
    let run_of = |name: &str| {
        let command = match cfg!(windows) {
            true => format!("for /L %i in (1,1,50) do @echo {name} %i"),
            false => format!("for i in $(seq 50); do echo {name} $i; done"),
        };
        let (ended, said) = done(order(&command, &dir));
        assert_eq!(ended, Ended::Succeeded);
        let expected: Vec<_> = (1..=50).map(|i| format!("{name} {i}")).collect();
        assert_eq!(said.lines, expected);
    };
    std::thread::scope(|scope| {
        for name in ["cart", "till", "shop"] {
            scope.spawn(move || run_of(name));
        }
    });
    let _ = std::fs::remove_dir_all(dir);
}

/// Without a command, what is asked for runs alone: no shell reads its words.
#[test]
#[cfg(unix)]
fn a_program_runs_without_a_shell() {
    let dir = folder("alone").canonicalize().unwrap();
    let mut order = order("", &dir);
    order.through = ["/usr/bin/printf", "%s\\n", "$HOME; `id`"]
        .map(Into::into)
        .into();
    let (ended, said) = done(order);
    assert_eq!(ended, Ended::Succeeded);
    assert_eq!(said.lines, ["$HOME; `id`"]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
#[cfg(unix)]
fn a_program_reads_the_file_it_is_given() {
    let dir = folder("input").canonicalize().unwrap();
    let file = dir.join("said.txt");
    std::fs::write(&file, "one\ntwo\n").unwrap();
    let mut order = order("", &dir);
    order.through = ["/bin/cat"].map(Into::into).into();
    let mut lines = Vec::new();
    let input = File::open(&file).unwrap();
    let done = run_on(input, order, &AtomicBool::new(false), &mut |step| {
        if let Step::Line(line) = step {
            lines.push(String::from_utf8_lossy(line).trim().to_owned());
        }
    });
    assert_eq!(done.ended(), &Ended::Succeeded);
    assert_eq!(lines, ["one", "two"]);
    let _ = std::fs::remove_dir_all(dir);
}

/// A program that starts the shell of a run in its turn gets it whole: its
/// folder, its words, its code.
#[test]
#[cfg(unix)]
fn a_run_goes_through_the_program_asked_for() {
    let dir = folder("through").canonicalize().unwrap();
    let mut order = order("pwd; echo \"$SAID\"; exit 3", &dir);
    order.through = ["/usr/bin/env", "SAID=two words"].map(Into::into).into();
    let (ended, said) = done(order);
    assert_eq!(ended, Ended::Failed(Some(3)));
    assert_eq!(said.lines, [dir.to_str().unwrap(), "two words"]);
    let _ = std::fs::remove_dir_all(dir);
}
