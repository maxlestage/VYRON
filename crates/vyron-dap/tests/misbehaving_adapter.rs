//! A debugger that does not answer, or answers too late: the requests of
//! VYRON never wait forever, and a late answer is dropped.
//!
//! This test program is also the debugger (see `fake`): it runs without
//! the test harness, so that what it writes is only the protocol.

mod fake;

use std::time::{Duration, Instant};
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
    let mut session = start("silent");
    session.set_timeout(Duration::from_millis(200));
    let first = session.request("threads", json!({}));
    std::thread::sleep(Duration::from_millis(100));
    let second = session.request("stackTrace", json!({ "threadId": 1 }));
    std::thread::sleep(Duration::from_millis(150));
    let late: Vec<i64> = session
        .poll()
        .into_iter()
        .filter_map(|m| match m {
            Incoming::TimedOut { request_seq, .. } => Some(request_seq),
            _ => None,
        })
        .collect();
    assert_eq!(late, vec![first]);
    std::thread::sleep(Duration::from_millis(150));
    let late: Vec<i64> = session
        .poll()
        .into_iter()
        .filter_map(|m| match m {
            Incoming::TimedOut { request_seq, .. } => Some(request_seq),
            _ => None,
        })
        .collect();
    assert_eq!(late, vec![second]);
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

fn main() {
    fake::serve_if_asked();
    let tests: [(&str, fn()); 3] = [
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
