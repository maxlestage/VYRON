//! A debugger that does not answer, or answers too late: the requests of
//! VYRON never wait forever, and a late answer is dropped.
//!
//! This test program is also the debugger (see `fake`): it runs without
//! the test harness, so that what it writes is only the protocol.

mod fake;

use std::time::{Duration, Instant};
use vyron_dap::adapters::{Adapter, Kind, Plan};
use vyron_dap::{Incoming, Session, json};

fn start(scenario: &str) -> Session {
    let exe = std::env::current_exe().unwrap();
    let args = vec![fake::ARG.to_owned(), scenario.to_owned()];
    Session::start(&exe, &args, &std::env::temp_dir(), || {}).unwrap()
}

fn a_silent_debugger_runs_out_of_time() {
    let mut session = start("silent");
    let start = Instant::now();
    let seq = session.request_within("initialize", json!({}), Duration::from_millis(300));
    assert!(session.next_deadline().is_some());
    let m = session.wait(Duration::from_secs(10));
    let waited = start.elapsed();
    match m {
        Some(Incoming::TimedOut {
            request_seq,
            command,
            after,
        }) => {
            assert_eq!(request_seq, seq);
            assert_eq!(command, "initialize");
            assert_eq!(after, Duration::from_millis(300));
        }
        other => panic!("{other:?}"),
    }
    assert!(waited < Duration::from_secs(3), "{waited:?}");
    assert!(session.next_deadline().is_none());
    // Nothing more comes, and poll gives nothing either.
    assert!(session.poll().is_empty());
}

fn every_request_runs_out_of_time_on_its_own() {
    const WITHIN: Duration = Duration::from_millis(200);
    let mut session = start("silent");
    session.set_timeout(WITHIN);
    // The deadline of each request is between these two: a busy machine can
    // sleep much longer than asked, so nothing is said of the time it takes.
    let mut waiting = Vec::new();
    for command in ["threads", "stackTrace"] {
        let before = Instant::now();
        let seq = session.request(command, json!({ "threadId": 1 }));
        waiting.push((seq, before + WITHIN, Instant::now() + WITHIN));
        std::thread::sleep(WITHIN / 2);
    }
    while !waiting.is_empty() {
        let before = Instant::now();
        let late: Vec<i64> = session
            .poll()
            .into_iter()
            .filter_map(|m| match m {
                Incoming::TimedOut { request_seq, .. } => Some(request_seq),
                _ => None,
            })
            .collect();
        let after = Instant::now();
        for seq in late {
            // In the order they were asked, each once, none too early.
            let (first, soonest, _) = waiting.remove(0);
            assert_eq!(seq, first);
            assert!(after >= soonest, "{seq} did not have its own time");
        }
        // And none is forgotten.
        for (seq, _, latest) in &waiting {
            assert!(before < *latest, "{seq} still waits");
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(session.next_deadline().is_none());
}

fn a_late_answer_is_dropped() {
    let mut session = start("late");
    let early = session.request_within("threads", json!({}), Duration::from_millis(100));
    assert!(matches!(
        session.wait(Duration::from_secs(5)),
        Some(Incoming::TimedOut { request_seq, .. }) if request_seq == early
    ));
    // Its answer comes after half a second: nobody waits for it.
    assert_eq!(session.wait(Duration::from_millis(1500)), None);
    // A request that waits long enough has its answer.
    let patient = session.request_within("threads", json!({}), Duration::from_secs(10));
    assert!(matches!(
        session.wait(Duration::from_secs(10)),
        Some(Incoming::Response { request_seq, result: Ok(_), .. }) if request_seq == patient
    ));
}

/// The same debugger, which calls VYRON as Delve does.
fn called_by(scenario: &str) -> Session {
    let plan = Plan {
        adapter: Adapter {
            kind: Kind::Delve,
            program: std::env::current_exe().unwrap(),
            args: vec![fake::ARG.to_owned(), scenario.to_owned()],
        },
        launch: json!({}),
        cwd: std::env::temp_dir(),
        built: None,
        attached: false,
        there: None,
    };
    Session::start_for(&plan, || {}).unwrap()
}

fn a_debugger_that_calls_is_heard() {
    let mut session = called_by("late");
    let seq = session.request("threads", json!({}));
    let m = session.wait(Duration::from_secs(20));
    assert!(
        matches!(m, Some(Incoming::Response { request_seq, result: Ok(_), .. }) if request_seq == seq),
        "{m:?}"
    );
}

fn a_debugger_that_leaves_without_a_call_is_told_at_once() {
    let start = Instant::now();
    let mut session = called_by("no-call");
    session.request("initialize", json!({}));
    assert_eq!(
        session.wait(Duration::from_secs(20)),
        Some(Incoming::Closed("this debugger does not start".into()))
    );
    assert!(start.elapsed() < Duration::from_secs(20));
}

/// Delve that is killed, or falls, leaves its program running.
fn the_program_debugged_does_not_outlive_its_session() {
    let written = |scenario: &str| {
        std::env::temp_dir().join(format!("vyron-dap-{scenario}-{}", std::process::id()))
    };
    let scenarios = ["left-hanging", "left-dead"];
    for scenario in scenarios {
        let file = written(scenario);
        let _ = std::fs::remove_file(&file);
        let mut session = called_by(scenario);
        session.request("launch", json!({ "program": file }));
        let m = session.wait(Duration::from_secs(20));
        assert!(
            matches!(&m, Some(Incoming::Event { event, .. }) if event == "process"),
            "{m:?}"
        );
    }
    std::thread::sleep(fake::RUNS + Duration::from_secs(2));
    for scenario in scenarios {
        assert!(!written(scenario).exists(), "{scenario}: it went on");
    }
}

fn main() {
    fake::serve_if_asked();
    let tests: [(&str, fn()); 6] = [
        (
            "a_debugger_that_calls_is_heard",
            a_debugger_that_calls_is_heard,
        ),
        (
            "a_debugger_that_leaves_without_a_call_is_told_at_once",
            a_debugger_that_leaves_without_a_call_is_told_at_once,
        ),
        (
            "the_program_debugged_does_not_outlive_its_session",
            the_program_debugged_does_not_outlive_its_session,
        ),
        (
            "a_silent_debugger_runs_out_of_time",
            a_silent_debugger_runs_out_of_time,
        ),
        (
            "every_request_runs_out_of_time_on_its_own",
            every_request_runs_out_of_time_on_its_own,
        ),
        ("a_late_answer_is_dropped", a_late_answer_is_dropped),
    ];
    let filter: Vec<String> = std::env::args()
        .skip(1)
        .filter(|a| !a.starts_with('-'))
        .collect();
    let (mut passed, mut failed) = (0, 0);
    for (name, test) in tests {
        if !filter.is_empty() && !filter.iter().any(|f| name.contains(f.as_str())) {
            continue;
        }
        let start = Instant::now();
        match std::panic::catch_unwind(test) {
            Ok(()) => {
                println!(
                    "test {name} ... ok ({:.1} s)",
                    start.elapsed().as_secs_f32()
                );
                passed += 1;
            }
            Err(_) => {
                println!("test {name} ... FAILED");
                failed += 1;
            }
        }
    }
    // The same line as the test harness, for the tools that read it.
    let verdict = if failed > 0 { "FAILED" } else { "ok" };
    println!("test result: {verdict}. {passed} passed; {failed} failed; 0 ignored");
    if failed > 0 {
        std::process::exit(1);
    }
}
