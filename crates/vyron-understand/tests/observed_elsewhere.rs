//! A command watched in another place than this computer.
#![cfg(target_os = "linux")]

#[path = "../../vyron-core/tests/elsewhere/mod.rs"]
mod elsewhere;

use elsewhere::Elsewhere;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use vyron_understand::observatory::{Event, Summary, observe};

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("vyron-seen-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("shop")).unwrap();
    dir.canonicalize().unwrap()
}

fn watched(name: &str, command: &str, stop: &AtomicBool) -> (Vec<Event>, Summary, Vec<String>) {
    let beside = folder(name);
    let root = beside.join("shop");
    let room = Arc::new(Elsewhere::of(&root, &beside));
    let mut events = Vec::new();
    let mut say = |event| events.push(event);
    let may = || true;
    let summary = observe(command, &root, Some(room.clone()), &may, stop, &mut say).unwrap();
    let asked = room.asked.lock().unwrap().clone();
    std::fs::remove_dir_all(beside).unwrap();
    (events, summary, asked)
}

#[test]
fn what_a_command_takes_there_is_told() {
    // Two at work together, and what they are told apart by.
    let work = "i=0; while [ $i -lt 2000000 ]; do i=$((i+1)); done";
    let command = format!("echo $ELSEWHERE; sh -c '{work}' & sh -c '{work}'; wait; exit 3");
    let (events, summary, asked) = watched("told", &command, &AtomicBool::new(false));
    let said = events.iter().any(|e| *e == Event::Output("yes".into()));
    assert!(said, "{events:?}");
    assert_eq!((summary.code, summary.stopped), (Some(3), false));
    assert!(summary.started >= 2, "{summary:?}");
    assert!(
        summary.cpu_time > 0 && summary.peak_memory > 0,
        "{summary:?}"
    );
    assert!(summary.peak_cpu > 0.0 && summary.cores > 0, "{summary:?}");
    let seen: Vec<_> = events
        .iter()
        .filter(|e| matches!(e, Event::Sample(_)))
        .collect();
    assert!(!seen.is_empty(), "{events:?}");
    // What looks at them is not theirs, and it ended by itself.
    let heaviest = &summary.heaviest;
    assert!(heaviest.iter().all(|p| p.name == "sh"), "{heaviest:?}");
    assert!(!asked.contains(&"end".to_owned()), "{asked:?}");
}

#[test]
fn stopped_nothing_goes_on_there() {
    let stop = AtomicBool::new(false);
    let start = Instant::now();
    let (_, summary, asked) = std::thread::scope(|scope| {
        scope.spawn(|| {
            std::thread::sleep(Duration::from_millis(700));
            stop.store(true, Ordering::Relaxed);
        });
        watched("stopped", "sleep 61", &stop)
    });
    assert!(summary.stopped && start.elapsed() < Duration::from_secs(20));
    assert!(asked.contains(&"end".to_owned()), "{asked:?}");
}
