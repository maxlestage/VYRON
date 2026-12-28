//! A language server that misbehaves does not freeze VYRON or bring it
//! down: the client keeps going, and every request gets an answer.
//!
//! This test program is also the server (`fake::serve`): it runs without
//! the test harness, so that what it writes is only the protocol.

mod fake;

use std::time::{Duration, Instant};
use vyron_lsp::{Client, Incoming, Value, json};

fn start(scenario: &str) -> Client {
    let me = std::env::current_exe().unwrap();
    // The server writes how many times it started in its folder.
    let dir = std::env::temp_dir().join(format!("vyron-lsp-failing-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    Client::start(&me, &[fake::ARG, scenario], &dir, |_| {}).unwrap()
}

/// Polls until `done` holds for what came, for at most `within`.
fn wait(
    client: &mut Client,
    within: Duration,
    done: impl Fn(&[Incoming]) -> bool,
) -> Vec<Incoming> {
    let start = Instant::now();
    let mut came = Vec::new();
    while start.elapsed() < within {
        came.extend(client.poll());
        if done(&came) {
            return came;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    came
}

fn answer(came: &[Incoming], id: i64) -> Option<&Result<Value, String>> {
    came.iter().find_map(|m| match m {
        Incoming::Response { id: i, result } if *i == id => Some(result),
        _ => None,
    })
}

fn closed(came: &[Incoming]) -> bool {
    came.iter().any(|m| matches!(m, Incoming::Closed(_)))
}

/// Starts a server that answers `initialize`, and asks one more thing.
fn initialized(scenario: &str) -> (Client, i64) {
    let mut client = start(scenario);
    let init = client.request("initialize", json!({}));
    let came = wait(&mut client, Duration::from_secs(10), |c| {
        answer(c, init).is_some()
    });
    assert!(
        matches!(answer(&came, init), Some(Ok(_))),
        "{scenario}: {came:?}"
    );
    let id = client.request("textDocument/hover", json!({}));
    (client, id)
}

fn invalid_json_answers_the_request_with_an_error() {
    let (mut client, id) = initialized("invalid-json");
    let came = wait(&mut client, Duration::from_secs(5), |c| {
        answer(c, id).is_some()
    });
    assert!(matches!(answer(&came, id), Some(Err(_))), "{came:?}");
}

fn a_request_without_an_answer_times_out() {
    let (mut client, _) = initialized("hang");
    let id = client.request_within("textDocument/hover", json!({}), Duration::from_millis(300));
    assert!(client.next_deadline().is_some());
    let came = wait(&mut client, Duration::from_secs(5), |c| {
        answer(c, id).is_some()
    });
    let Some(Err(why)) = answer(&came, id) else {
        panic!("{came:?}");
    };
    assert!(why.contains("0.3 s"), "{why}");
}

/// What the server says on its own may wait a little for the window: only
/// answers wake it at once, so a server telling its progress hundreds of
/// times a second does not make as many frames.
fn notifications_wake_the_window_a_little_later_answers_at_once() {
    let wakes = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let seen = wakes.clone();
    let me = std::env::current_exe().unwrap();
    let dir = std::env::temp_dir().join(format!("vyron-lsp-failing-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut client = Client::start(&me, &[fake::ARG, "chatty"], &dir, move |after| {
        seen.lock().unwrap().push(after)
    })
    .unwrap();
    let init = client.request("initialize", json!({}));
    let id = client.request("textDocument/hover", json!({}));
    let came = wait(&mut client, Duration::from_secs(10), |c| {
        answer(c, init).is_some() && answer(c, id).is_some()
    });
    let told = came
        .iter()
        .filter(|m| matches!(m, Incoming::Notification { method, .. } if method == "$/progress"))
        .count();
    assert_eq!(told, 50, "{came:?}");
    let wakes = wakes.lock().unwrap().clone();
    let at_once = wakes.iter().filter(|w| w.is_zero()).count();
    let later = wakes
        .iter()
        .filter(|w| **w == vyron_lsp::NOTICE_DELAY)
        .count();
    assert_eq!((at_once, later), (2, 50), "{wakes:?}");
}

/// A server, often busy indexing a whole project, leaves the processor to
/// the window first.
#[cfg(target_os = "linux")]
fn a_server_runs_below_the_priority_of_the_window() {
    let (mut client, id) = initialized("priority");
    let came = wait(&mut client, Duration::from_secs(5), |c| {
        answer(c, id).is_some()
    });
    let Some(Ok(v)) = answer(&came, id) else {
        panic!("{came:?}");
    };
    let mine = fake::niceness();
    assert!(mine > -100, "the priority of the test can be read");
    let nice = v["nice"].as_i64().unwrap();
    assert_eq!(nice, mine.max(vyron_lsp::NICENESS as i64), "{v}");
}

fn initialize_times_out_too() {
    let mut client = start("hang-init");
    let id = client.request_within("initialize", json!({}), Duration::from_millis(300));
    let came = wait(&mut client, Duration::from_secs(5), |c| {
        answer(c, id).is_some()
    });
    assert!(matches!(answer(&came, id), Some(Err(_))), "{came:?}");
}

fn a_huge_length_closes_the_server_without_reading_it() {
    let (mut client, id) = initialized("huge-length");
    let came = wait(&mut client, Duration::from_secs(10), closed);
    assert!(closed(&came), "{came:?}");
    assert!(
        matches!(answer(&came, id), Some(Err(_))),
        "the request is answered: {came:?}"
    );
}

fn a_huge_header_closes_the_server() {
    let (mut client, id) = initialized("huge-header");
    let came = wait(&mut client, Duration::from_secs(20), closed);
    assert!(closed(&came), "{came:?}");
    assert!(matches!(answer(&came, id), Some(Err(_))), "{came:?}");
}

fn a_crash_answers_what_was_waiting_and_says_why() {
    let (mut client, id) = initialized("crash");
    let came = wait(&mut client, Duration::from_secs(10), closed);
    assert!(matches!(answer(&came, id), Some(Err(_))), "{came:?}");
    let why = came.iter().find_map(|m| match m {
        Incoming::Closed(why) => Some(why.clone()),
        _ => None,
    });
    assert_eq!(why.as_deref(), Some("error: crashed on a request"));
}

/// A version of Rust that is not there is told, not downloaded unannounced.
fn a_version_that_is_not_there_is_not_downloaded() {
    let mut client = start("no-version");
    let came = wait(&mut client, Duration::from_secs(10), closed);
    let why = came.iter().find_map(|m| match m {
        Incoming::Closed(why) => Some(why.clone()),
        _ => None,
    });
    let why = why.expect("it stopped");
    let missing = vyron_lsp::servers::missing_component("rust-analyzer", &why);
    let missing = missing.unwrap_or_else(|| panic!("{why}"));
    assert_eq!(
        missing.command,
        "rustup toolchain install 1.99.0-nora --component rust-analyzer"
    );
}

fn a_late_answer_after_its_time_is_dropped() {
    let mut client = start("behind");
    let init = client.request("initialize", json!({}));
    wait(&mut client, Duration::from_secs(10), |c| {
        answer(c, init).is_some()
    });
    // No time at all: the error comes at once…
    let id = client.request_within("textDocument/hover", json!({}), Duration::ZERO);
    let first = client.poll();
    assert!(matches!(answer(&first, id), Some(Err(_))), "{first:?}");
    // …and the answer of the server, that comes before the next one, is
    // dropped.
    let other = client.request("textDocument/hover", json!({}));
    let came = wait(&mut client, Duration::from_secs(5), |c| {
        answer(c, other).is_some()
    });
    assert!(matches!(answer(&came, other), Some(Ok(_))), "{came:?}");
    assert!(answer(&came, id).is_none(), "{came:?}");
}

fn main() {
    fake::serve_if_asked();
    #[cfg_attr(not(target_os = "linux"), allow(unused_mut))]
    let mut tests: Vec<(&str, fn())> = vec![
        (
            "invalid_json_answers_the_request_with_an_error",
            invalid_json_answers_the_request_with_an_error,
        ),
        (
            "a_request_without_an_answer_times_out",
            a_request_without_an_answer_times_out,
        ),
        ("initialize_times_out_too", initialize_times_out_too),
        (
            "notifications_wake_the_window_a_little_later_answers_at_once",
            notifications_wake_the_window_a_little_later_answers_at_once,
        ),
        (
            "a_huge_length_closes_the_server_without_reading_it",
            a_huge_length_closes_the_server_without_reading_it,
        ),
        (
            "a_huge_header_closes_the_server",
            a_huge_header_closes_the_server,
        ),
        (
            "a_crash_answers_what_was_waiting_and_says_why",
            a_crash_answers_what_was_waiting_and_says_why,
        ),
        (
            "a_version_that_is_not_there_is_not_downloaded",
            a_version_that_is_not_there_is_not_downloaded,
        ),
        (
            "a_late_answer_after_its_time_is_dropped",
            a_late_answer_after_its_time_is_dropped,
        ),
    ];
    #[cfg(target_os = "linux")]
    tests.push((
        "a_server_runs_below_the_priority_of_the_window",
        a_server_runs_below_the_priority_of_the_window,
    ));
    // A name given on the command line runs only the tests that contain it.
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
