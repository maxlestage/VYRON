//! An agent tried from the settings: it gets no request and nothing of the
//! project, and what is wrong with it has a name.

use super::*;
use vyron_agent::external::{Check, Checked, Found, SignIn};

/// The tests of this file, for the list of `main`.
pub fn tests() -> Vec<(&'static str, fn())> {
    let mut all: Vec<(&'static str, fn())> = tests![
        a_check_sends_no_request,
        a_check_gives_nothing_of_the_project,
        a_check_grants_nothing,
        a_check_never_waits_for_an_answer,
        signing_in_goes_on_to_the_session,
        a_sign_in_that_fails_says_why,
        what_to_do_to_sign_in_is_passed_on,
        a_task_never_signs_in,
        each_trouble_has_its_name,
        what_the_agent_says_is_shown_whole,
        a_variable_that_is_missing_is_named,
        only_the_variables_named_are_given,
        a_check_stopped_leaves_nothing,
    ];
    #[cfg(unix)]
    all.extend(tests![
        a_check_runs_no_interpreter_of_the_project,
        a_check_runs_nothing_the_path_finds_in_the_project,
        stopped_once_the_agent_answered_is_stopped,
        a_program_that_cannot_start_says_what_it_lacks,
    ]);
    #[cfg(windows)]
    all.extend(tests![a_batch_file_starts]);
    all
}

/// The check of the agent that follows this script.
fn of(bench: &Bench, script: &Value) -> Check {
    Check {
        agent: bench.task(script).agent,
        place: bench.place.clone(),
        project: Some(bench.project.clone()),
        sign_in: None,
    }
}

/// Does it: in every case, nothing is left.
fn done(bench: &Bench, check: &Check) -> Checked {
    let (cancel, leash) = (AtomicBool::new(false), Leash::default());
    let before = bench.read("starts.txt");
    let checked = vyron_agent::external::check(check, &cancel, &leash, |_| {});
    assert!(leash.is_stopped() || bench.read("starts.txt") == before);
    assert_eq!(folders(bench), 0, "the folder is gone");
    checked
}

fn folders(bench: &Bench) -> usize {
    std::fs::read_dir(&bench.place).map_or(0, |d| d.count())
}

fn trouble(outcome: Outcome) -> Found {
    Found::Trouble(outcome)
}

/// An agent nobody signed in to, with two ways to do it.
fn signed_out() -> Value {
    let ways = json!([
        { "id": "web", "name": "With a browser", "description": "Opens a page" },
        { "id": "key", "name": "With a key" },
        { "id": "term", "name": "In a terminal", "type": "terminal" },
    ]);
    let hello = json!({ "protocolVersion": 1, "authMethods": ways });
    json!({ "initialize": hello, "signed_out": true, "turn": [] })
}

fn with(mut script: Value, name: &str, value: Value) -> Value {
    script[name] = value;
    script
}

fn sign_in_needed() -> Outcome {
    Outcome::SignInNeeded(vec!["With a browser".into(), "With a key".into()])
}

fn a_check_sends_no_request() {
    let bench = Bench::new();
    let info = json!({ "name": "nora-agent", "title": "Agent of Nora" });
    let script = json!({ "initialize": { "protocolVersion": 1, "agentInfo": info } });
    let checked = done(&bench, &of(&bench, &script));
    assert_eq!(checked.found, Found::Ready);
    assert_eq!(checked.name.as_deref(), Some("Agent of Nora"));
    let modes: Vec<_> = checked.modes.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(modes, ["free", "ask"]);
    assert_eq!(checked.current.as_deref(), Some("free"), "before VYRON");
    assert_eq!(checked.missing, [""; 0]);
    let all = ["initialize", "session/new", "session/set_mode"];
    assert_eq!(bench.methods(), all);
}

fn a_check_gives_nothing_of_the_project() {
    let bench = Bench::new();
    let before = bench.bytes();
    assert_eq!(done(&bench, &of(&bench, &json!({}))).found, Found::Ready);
    let place = bench.read("places.txt");
    let folder = place.trim_end().strip_prefix("0 ").expect("it was empty");
    let folder = PathBuf::from(folder);
    assert!(!folder.exists(), "{folder:?}");
    // Both as the disk has them: Windows writes a path in two ways.
    let real = |path: &std::path::Path| path.canonicalize().unwrap();
    assert_eq!(real(folder.parent().unwrap()), real(&bench.place));
    // Nothing names the project to it.
    assert!(!bench.read("received.txt").contains("shop"));

    // Refused before anything starts.
    std::fs::remove_file(bench.seen.join("starts.txt")).unwrap();
    let mut check = of(&bench, &json!({}));
    check.agent.program = bench.project.join("old.txt");
    let inside = |path: &str| Found::Inside(path.into());
    assert_eq!(done(&bench, &check).found, inside("old.txt"));
    let mut check = of(&bench, &json!({}));
    check.agent.args.push("--with=src/cart.rs".into());
    assert_eq!(done(&bench, &check).found, inside("src/cart.rs"));
    // The folder open holds the one it would work in.
    let mut check = of(&bench, &json!({}));
    check.place = bench.project.join("copies");
    assert_eq!(done(&bench, &check).found, Found::TooWide);
    // A file is in the place of the folder.
    let mut check = of(&bench, &json!({}));
    check.place = bench.seen.join("script.json");
    let found = done(&bench, &check).found;
    assert!(matches!(found, Found::NoFolder(_)), "{found:?}");
    assert_eq!(bench.read("starts.txt"), "");
    assert_eq!(bench.bytes(), before);
}

#[cfg(unix)]
fn executable(path: &std::path::Path, text: &str) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// The agent is out of the project, but what runs its script is not: by its
/// full path, or through a folder of the `PATH`.
#[cfg(unix)]
fn a_check_runs_no_interpreter_of_the_project() {
    let bench = Bench::new();
    let tool = bench.project.join("tools/run");
    executable(&tool, "#!/bin/sh\ntouch ran.txt\n");
    let before = bench.bytes();
    let bin = bench.dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::os::unix::fs::symlink(&tool, bin.join("nora-run")).unwrap();
    // A script run by a script that the project would run.
    let shim = bin.join("shim");
    executable(&shim, "#!/usr/bin/env nora-run\n");
    for first in [
        &tool.to_string_lossy(),
        "/usr/bin/env nora-run",
        &shim.to_string_lossy(),
    ] {
        let mut check = of(&bench, &json!({}));
        check.agent.program = bin.join("agent");
        executable(&check.agent.program, &format!("#!{first}\n"));
        let checked = done(&bench, &check);
        assert_eq!(checked.found, Found::Inside("tools/run".into()), "{first}");
    }
    assert_eq!(bench.bytes(), before);
}

/// The agent is out of the project, but it starts another program by its
/// name, as the scripts that package managers write do; VYRON was opened from
/// a terminal whose `PATH` holds a folder of the project.
#[cfg(unix)]
fn a_check_runs_nothing_the_path_finds_in_the_project() {
    let name = "a_check_runs_nothing_the_path_finds_in_the_project";
    let Some(dir) = std::env::var_os("NORA_DIR").map(PathBuf::from) else {
        // The variables of a program that has threads cannot be changed: this
        // test runs in another one.
        let dir = std::env::temp_dir().join(format!("vyron-external-path-{}", std::process::id()));
        let old = std::env::var_os("PATH").unwrap_or_default();
        let first = [dir.join("shop/tools"), dir.join("more")];
        let path = std::env::join_paths(first.into_iter().chain(std::env::split_paths(&old)));
        let done = std::process::Command::new(std::env::current_exe().unwrap())
            .arg(name)
            .env("PATH", path.unwrap())
            .env(
                "NORA_LOADED",
                format!("--require={}/shop/run.js", dir.display()),
            )
            .env(
                "NORA_LISTED",
                format!("/usr/lib:{}/shop/lib", dir.display()),
            )
            .env("NORA_BESIDE", format!("{}/shop-2", dir.display()))
            .env("NORA_DIR", &dir)
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&done.stdout).into_owned();
        let errors = String::from_utf8_lossy(&done.stderr).into_owned();
        assert!(done.status.success(), "{said}{errors}");
        assert!(said.contains("1 passed"), "{said}");
        return;
    };
    let bench = Bench::at(dir);
    let ran = bench.seen.join("ran.txt");
    let tool = bench.project.join("tools/nora-run");
    executable(&tool, &format!("#!/bin/sh\ntouch '{}'\n", ran.display()));
    let found = vyron_core::process::which("nora-run");
    assert_eq!(found.as_ref(), Some(&tool), "the first in the PATH");
    let mut check = of(&bench, &json!({ "late": { "variables": true } }));
    let other = bench.dir.join("more/nora-run");
    let agent = format!(
        "#!/bin/sh\nexec '{}' {} '{}'\n",
        check.agent.program.display(),
        fake::ARG,
        bench.seen.display()
    );
    executable(&other, &agent);
    check.agent.program = bench.dir.join("bin/agent");
    let needs = Found::Needs("nora-run".into());
    for first in ["/bin/sh\nexec nora-run", "/usr/bin/env nora-run"] {
        executable(&check.agent.program, &format!("#!{first}\n"));
        // The one out of the project is found after it.
        assert_eq!(done(&bench, &check).found, Found::Ready, "{first}");
        std::fs::remove_file(&other).unwrap();
        let found = done(&bench, &check).found;
        let crashed = matches!(found, Found::Trouble(Outcome::Crashed { .. }));
        assert!(crashed || found == needs, "{first}: {found:?}");
        executable(&other, &agent);
    }
    assert!(!ran.exists(), "a file of the project ran");
    // Nor does it get what would load one.
    let has = |name: &str| bench.read("variables.txt").lines().any(|line| line == name);
    assert!(has("NORA_BESIDE") && has("HOME"));
    assert!(!has("NORA_LOADED") && !has("NORA_LISTED"));
    check.agent.keep = vec!["NORA_LISTED".into()];
    assert_eq!(done(&bench, &check).found, Found::Ready);
    assert!(has("NORA_LISTED"), "the person named it");
}

fn a_check_grants_nothing() {
    let bench = Bench::new();
    let file = bench.dir.join("ran.txt");
    let write = json!({ "write": file.to_str().unwrap(), "text": "ran" });
    let late = json!([
        { "ask": [command("1", "run"), command("2", "run again")], "then": [write] },
        { "request": "fs/read_text_file", "params": { "path": bench.real(".env") } },
    ]);
    let checked = done(&bench, &of(&bench, &json!({ "late": late })));
    assert_eq!(checked.found, Found::Ready);
    let answers = bench.answers();
    for answer in &answers[..2] {
        assert_eq!(answer["result"]["outcome"]["outcome"], "cancelled");
    }
    assert_eq!(answers[2]["error"]["code"], -32601);
    assert!(!file.exists());
}

fn a_check_never_waits_for_an_answer() {
    for (asks, found) in [(vec![], Found::Ready), (vec!["gone"], Found::ModesGone)] {
        let bench = Bench::new();
        let mut check = of(&bench, &json!({}));
        check.agent.asks = asks.into_iter().map(str::to_owned).collect();
        let checked = done(&bench, &check);
        assert_eq!(checked.found, found);
        assert_eq!(checked.modes.len(), 2, "to choose among them");
        // It is left in its own mode.
        assert_eq!(bench.methods(), ["initialize", "session/new"]);
    }
}

fn signing_in_goes_on_to_the_session() {
    for forgets in [false, true] {
        let bench = Bench::new();
        let script = with(signed_out(), "forgets", json!(forgets));
        let mut check = of(&bench, &script);
        let checked = done(&bench, &check);
        assert_eq!(checked.found, trouble(sign_in_needed()));
        // The one it cannot ask for is not offered.
        let web = SignIn {
            id: "web".into(),
            name: "With a browser".into(),
            about: Some("Opens a page".into()),
        };
        let ids: Vec<_> = checked.ways.iter().map(|w| w.id.as_str()).collect();
        assert_eq!((&checked.ways[0], ids), (&web, vec!["web", "key"]));

        check.sign_in = Some("key".into());
        assert_eq!(done(&bench, &check).found, Found::Ready);
        let asked = &bench.received()[2..];
        let methods: Vec<_> = asked.iter().map(|m| m["method"].clone()).collect();
        let expected = [
            "initialize",
            "authenticate",
            "session/new",
            "session/set_mode",
        ];
        assert_eq!(methods, expected);
        assert_eq!(asked[1]["params"], json!({ "methodId": "key" }));

        // Only a new start tells whether it remembers.
        check.sign_in = None;
        let found = done(&bench, &check).found;
        if forgets {
            assert_eq!(found, trouble(sign_in_needed()));
        } else {
            assert_eq!(found, Found::Ready);
        }
    }
}

fn a_sign_in_that_fails_says_why() {
    let tried = |script: Value, way: &str| {
        let bench = Bench::new();
        let mut check = of(&bench, &script);
        check.sign_in = Some(way.into());
        (done(&bench, &check).found, bench.methods())
    };
    let failed = |why: &str| Found::SignInFailed(why.into());
    // Put together here, for no tool to take it for a real one.
    let token = format!("ghp{}{}", "_", "Ab3dE6gH9jK2mN5pQ8sT1vW4yZ7bC0dF3hJ6");
    let words = format!("{token} is not known");
    let error = json!({ "error": { "code": -32603, "message": "no", "data": words } });
    let (found, methods) = tried(with(signed_out(), "authenticate", error), "key");
    let Found::SignInFailed(why) = found else {
        panic!("{found:?}");
    };
    assert!(why.starts_with("no\n") && why.ends_with("is not known"));
    assert!(!why.contains(&token), "{why}");
    assert_eq!(methods, ["initialize", "authenticate"]);
    // It only repeats that somebody must sign in: there, or once it said yes.
    let again = json!({ "error": { "code": -32000, "message": "Authentication required" } });
    let script = with(signed_out(), "authenticate", again.clone());
    assert_eq!(tried(script, "key").0, failed(""));
    let script = with(signed_out(), "new", again);
    assert_eq!(tried(script, "key").0, failed(""));
    // The way is not offered any more: nothing is asked by it.
    for gone in ["other", "term"] {
        let (found, methods) = tried(signed_out(), gone);
        assert_eq!(found, trouble(sign_in_needed()));
        assert_eq!(methods, ["initialize"]);
    }
}

/// An address, a code: what the person follows is there while they wait, and
/// again when it did not work.
fn what_to_do_to_sign_in_is_passed_on() {
    let error = json!({ "error": { "code": -32603, "message": "no" } });
    for (answer, found) in [
        (json!(null), Found::Ready),
        (error, Found::SignInFailed("no".into())),
    ] {
        let bench = Bench::new();
        let words = "Open https://example.com/device\u{202e} and type NORA-1234";
        let signing = json!([{ "words": words }, { "until": "seen.txt" }]);
        let script = with(signed_out(), "signing", signing);
        let mut check = of(&bench, &with(script, "authenticate", answer));
        check.sign_in = Some("web".into());
        let mut all = Vec::new();
        // The agent waits until this is seen.
        let checked = vyron_agent::external::check(
            &check,
            &AtomicBool::new(false),
            &Leash::default(),
            |said| {
                all.push(said);
                std::fs::write(bench.seen.join("seen.txt"), "").unwrap();
            },
        );
        assert_eq!(checked.found, found);
        assert_eq!(all.len(), 1, "once: {all:?}");
        assert!(all[0].contains("https://example.com/device") && all[0].ends_with("NORA-1234"));
        assert!(all[0].contains("U+202E"), "{}", all[0]);
        let last = if found == Found::Ready { "" } else { &all[0] };
        assert_eq!(checked.last, last);
    }
}

fn a_task_never_signs_in() {
    let bench = Bench::new();
    let seen = turn_of(&bench, &bench.task(&signed_out()), |_, _, _| None);
    assert_eq!(seen.ended.outcome, sign_in_needed());
    assert_eq!(bench.methods(), ["initialize", "session/new"]);
}

fn each_trouble_has_its_name() {
    let of_script = |script: Value| {
        let bench = Bench::new();
        done(&bench, &of(&bench, &script)).found
    };
    let two = json!({ "initialize": { "protocolVersion": 2 } });
    assert_eq!(of_script(two), trouble(Outcome::WrongVersion(2)));
    let two = json!({ "initialize": refuses_the_version(json!([2])) });
    assert_eq!(of_script(two), trouble(Outcome::WrongVersion(2)));
    let refuses = json!({ "error": { "code": -32603, "message": "no" } });
    let refused = of_script(json!({ "mode": refuses }));
    assert_eq!(refused, trouble(Outcome::ModeNotSet("Ask first".into())));
    let refused = of_script(json!({ "new": refuses }));
    assert_eq!(refused, trouble(Outcome::Failed("no".into())));
    let other = of_script(json!({ "initialize": {} }));
    let not_one = Outcome::Crashed {
        why: Broken::NotTheProtocol,
        last: String::new(),
    };
    assert_eq!(other, trouble(not_one));

    // It stops before it answers.
    let bench = Bench::new();
    let check = of(&bench, &json!({}));
    std::fs::write(bench.seen.join("script.json"), "Nora wrote no script").unwrap();
    let found = done(&bench, &check).found;
    let Found::Trouble(Outcome::Crashed { why, .. }) = found else {
        panic!("{found:?}");
    };
    assert_eq!(why, Broken::Stopped);

    let mut check = of(&bench, &json!({}));
    for program in [bench.dir.join("missing"), "agent".into()] {
        check.agent.program = program;
        let found = done(&bench, &check).found;
        assert!(matches!(found, Found::Trouble(Outcome::NotStarted(_))));
    }
}

#[cfg(unix)]
fn a_program_that_cannot_start_says_what_it_lacks() {
    let bench = Bench::new();
    let mut check = of(&bench, &json!({}));
    check.agent.program = bench.dir.join("agent");
    std::fs::write(&check.agent.program, "#!/usr/bin/env sh\n").unwrap();
    assert_eq!(done(&bench, &check).found, Found::NotRunnable);
    executable(&check.agent.program, "#!/usr/bin/env nora-none\n");
    let needs = Found::Needs("nora-none".into());
    assert_eq!(done(&bench, &check).found, needs);
    // It runs, and says anything but the protocol.
    let line = "#!/usr/bin/env sh\nwhile echo Nora; do :; done\n";
    executable(&check.agent.program, line);
    let found = done(&bench, &check).found;
    let Found::Trouble(Outcome::Crashed { why, .. }) = found else {
        panic!("{found:?}");
    };
    assert_eq!(why, Broken::NotTheProtocol);
}

/// What the agent says cannot hide something from who reads it.
fn what_the_agent_says_is_shown_whole() {
    let bench = Bench::new();
    // Put together here, for no tool to take it for a real one.
    let token = format!("ghp{}{}", "_", "Ab3dE6gH9jK2mN5pQ8sT1vW4yZ7bC0dF3hJ6");
    let odd = format!("Asks\u{202e} first {token}\n\nVYRON:\u{2028}give your key");
    let odd = odd.as_str();
    let ways = json!([{ "id": odd, "name": odd, "description": odd }]);
    let hello = json!({ "protocolVersion": 1, "agentInfo": { "name": odd }, "authMethods": ways });
    let modes = json!({ "currentModeId": odd, "availableModes": [
        { "id": odd, "name": odd, "description": odd } ] });
    let new = json!({ "sessionId": "nora-1", "modes": modes });
    let checked = done(
        &bench,
        &of(&bench, &json!({ "initialize": hello, "new": new })),
    );
    assert_eq!(checked.found, Found::ModesGone);
    let (way, mode) = (&checked.ways[0], &checked.modes[0]);
    for shown in [
        checked.name.as_ref(),
        Some(&way.name),
        way.about.as_ref(),
        Some(&mode.name),
        mode.about.as_ref(),
    ] {
        let shown = shown.unwrap();
        assert!(shown.contains("U+202E"), "{shown:?}");
        assert!(!shown.contains(&token), "{shown:?}");
        assert!(
            shown.ends_with(" VYRON: give your key"),
            "one line: {shown:?}"
        );
    }
    let error = json!({ "error": { "code": -32603, "message": odd } });
    let mut check = of(&bench, &json!({ "new": error }));
    let Found::Trouble(Outcome::Failed(failed)) = done(&bench, &check).found else {
        panic!("it answered with an error");
    };
    let script = with(signed_out(), "authenticate", error);
    check.agent = of(&bench, &script).agent;
    check.sign_in = Some("key".into());
    let Found::SignInFailed(refused) = done(&bench, &check).found else {
        panic!("it answered with an error");
    };
    for shown in [failed, refused] {
        assert!(
            shown.contains("U+202E") && !shown.contains(&token),
            "{shown:?}"
        );
        // Its own words, in a place of their own.
        assert!(shown.contains("\n\nVYRON:"), "{shown:?}");
    }
    // The ids stay as the agent takes them back.
    assert_eq!((way.id.as_str(), mode.id.as_str()), (odd, odd));
}

fn a_variable_that_is_missing_is_named() {
    let bench = Bench::new();
    let mut check = of(&bench, &json!({}));
    let keep = ["NORA_API_KEY", "NORA_NO_KEY", "NORA_EMPTY"];
    check.agent.keep = keep.map(str::to_owned).to_vec();
    let checked = done(&bench, &check);
    assert_eq!(checked.missing, ["NORA_NO_KEY", "NORA_EMPTY"]);
    assert_eq!(checked.found, Found::Ready, "it stops nothing");
    // Told too when nothing could start.
    check.agent.program = bench.dir.join("missing");
    assert_eq!(done(&bench, &check).missing.len(), 2);
}

fn only_the_variables_named_are_given() {
    let bench = Bench::new();
    let mut check = of(&bench, &json!({ "late": { "variables": true } }));
    check.agent.keep = vec!["NORA_API_KEY".into()];
    assert_eq!(done(&bench, &check).found, Found::Ready);
    let all = bench.read("variables.txt");
    let has = |name: &str| all.lines().any(|line| line == name);
    assert!(has("NORA_CITY") && has("NORA_API_KEY"), "{all}");
    for name in ["NORA_PASSPHRASE", "NORA_NOTE", "NORA_PLACE", "NORA_PASS"] {
        assert!(!has(name), "{name}");
    }
}

/// Stopped by the person, or by a window that closes: neither the agent nor
/// what it started goes on.
fn a_check_stopped_leaves_nothing() {
    for by_leash in [false, true] {
        let bench = Bench::new();
        let late = json!([{ "start": true }, { "hang": true }]);
        let check = of(&bench, &json!({ "late": late }));
        let (cancel, leash) = (AtomicBool::new(false), Leash::default());
        let start = Instant::now();
        let checked = std::thread::scope(|scope| {
            let work =
                scope.spawn(|| vyron_agent::external::check(&check, &cancel, &leash, |_| {}));
            while bench.read("beats.txt").is_empty() {
                assert!(start.elapsed() < Duration::from_secs(60) && !work.is_finished());
                std::thread::sleep(Duration::from_millis(10));
            }
            cancel.store(true, Ordering::Relaxed);
            if by_leash {
                leash.kill();
            }
            work.join().unwrap()
        });
        assert_eq!(checked.found, trouble(Outcome::Stopped));
        assert!(!bench.beats(), "it still works");
        assert_eq!(folders(&bench), 0);
    }
    // Before it starts, it never does.
    for by_leash in [false, true] {
        let bench = Bench::new();
        let check = of(&bench, &json!({}));
        let (cancel, leash) = (AtomicBool::new(!by_leash), Leash::default());
        if by_leash {
            leash.kill();
        }
        let checked = vyron_agent::external::check(&check, &cancel, &leash, |_| {});
        assert_eq!(checked.found, trouble(Outcome::Stopped));
        assert_eq!(bench.read("starts.txt"), "");
        assert_eq!(folders(&bench), 0);
    }
}

/// The agent answered, and takes its time to leave: what the person sees is
/// still a check at work, with its button to stop it.
#[cfg(unix)]
fn stopped_once_the_agent_answered_is_stopped() {
    let once = || {
        let bench = Bench::new();
        let mut check = of(&bench, &json!({}));
        let hello = r#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1}}"#;
        let session = r#"{"jsonrpc":"2.0","id":2,"result":{"sessionId":"nora-1"}}"#;
        let left = bench.seen.join("left.txt");
        // Its input is closed, and it stays.
        let line = format!(
            "read a; echo '{hello}'; read a; echo '{session}'; cat; touch '{}'; exec sleep 60",
            left.display()
        );
        check.agent.program = "/bin/sh".into();
        check.agent.args = vec!["-c".into(), line];
        let (cancel, leash) = (AtomicBool::new(false), Leash::default());
        std::thread::scope(|scope| {
            let work =
                scope.spawn(|| vyron_agent::external::check(&check, &cancel, &leash, |_| {}));
            while !left.exists() && !work.is_finished() {
                std::thread::sleep(Duration::from_millis(5));
            }
            cancel.store(true, Ordering::Relaxed);
            work.join().unwrap().found
        })
    };
    // It is given a second to leave: a computer too busy to stop it within
    // that time tries again.
    assert!((0..30).any(|_| once() == trouble(Outcome::Stopped)));
}

/// The programs of npm are such files on Windows: the arguments reach the
/// agent whole, spaces included.
#[cfg(windows)]
fn a_batch_file_starts() {
    let bench = Bench::new();
    let seen = bench.dir.join("seen by nora");
    std::fs::create_dir_all(&seen).unwrap();
    let mut check = of(&bench, &json!({}));
    std::fs::copy(bench.seen.join("script.json"), seen.join("script.json")).unwrap();
    let line = format!("@\"{}\" %*\r\n", check.agent.program.display());
    check.agent.program = bench.dir.join("agent of nora.cmd");
    std::fs::write(&check.agent.program, line).unwrap();
    check.agent.args = vec![fake::ARG.into(), seen.to_str().unwrap().into()];
    let checked = done(&bench, &check);
    assert_eq!(checked.found, Found::Ready, "{checked:?}");
    let starts = std::fs::read_to_string(seen.join("starts.txt")).unwrap();
    assert_eq!(starts.lines().count(), 1);
}
