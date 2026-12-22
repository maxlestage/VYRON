//! Sessions with the real debuggers of the machine. Ignored by default:
//! `cargo test -p vyron-dap --test real -- --ignored`.

use std::path::Path;
use std::time::{Duration, Instant};
use vyron_core::Language;
use vyron_dap::adapters::{self, Kind};
use vyron_dap::{Incoming, Session, Value, json};

/// Waits for an event, or the answer to a request, keeping the rest.
fn wait_for(
    session: &mut Session,
    seen: &mut Vec<Incoming>,
    mut wanted: impl FnMut(&Incoming) -> bool,
) -> Incoming {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(30) {
        if let Some(i) = seen.iter().position(&mut wanted) {
            return seen.remove(i);
        }
        if let Some(m) = session.wait(Duration::from_millis(200)) {
            if let Incoming::Closed(why) = &m {
                panic!("the debugger stopped: {why}");
            }
            if let Incoming::TimedOut { command, .. } = &m {
                panic!("no answer to {command}");
            }
            seen.push(m);
        }
    }
    panic!("nothing came; seen: {seen:#?}");
}

fn answer(session: &mut Session, seen: &mut Vec<Incoming>, seq: i64) -> Value {
    match wait_for(
        session,
        seen,
        |m| matches!(m, Incoming::Response { request_seq, .. } if *request_seq == seq),
    ) {
        Incoming::Response {
            result, command, ..
        } => result.unwrap_or_else(|e| panic!("{command} failed: {e}")),
        _ => unreachable!(),
    }
}

fn event(session: &mut Session, seen: &mut Vec<Incoming>, name: &str) -> Value {
    match wait_for(
        session,
        seen,
        |m| matches!(m, Incoming::Event { event, .. } if event == name),
    ) {
        Incoming::Event { body, .. } => body,
        _ => unreachable!(),
    }
}

#[test]
#[ignore = "needs a C compiler and lldb-dap or gdb"]
fn a_c_program_stops_at_a_breakpoint_and_shows_its_variables() {
    debug_c(None, "first");
}

#[test]
#[ignore = "needs a C compiler and gdb 14 or later"]
fn gdb_does_the_same() {
    let Some(program) = vyron_core::process::which("gdb") else {
        eprintln!("no gdb here");
        return;
    };
    let gdb = adapters::Adapter {
        kind: Kind::Gdb,
        program,
        args: vec!["--interpreter=dap".into(), "-q".into()],
    };
    debug_c(Some(gdb), "gdb");
}

/// Debugs a small C program, with a given debugger or the first found.
fn debug_c(adapter: Option<adapters::Adapter>, name: &str) {
    let dir = std::env::temp_dir().join(format!("vyron-dap-real-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("count.c");
    std::fs::write(
        &file,
        "#include <stdio.h>\n\nint main(void) {\n    int total = 0;\n    for (int i = 1; i <= 4; i++) {\n        total += i;\n    }\n    printf(\"%d\\n\", total);\n    return 0;\n}\n",
    )
    .unwrap();
    let mut said = Vec::new();
    let mut plan = adapters::prepare(
        &file,
        Language::C,
        Some(&dir),
        &mut |l| said.push(l),
        &Default::default(),
    )
    .unwrap_or_else(|p| panic!("{p:?}"));
    if let Some(adapter) = adapter {
        let program = plan.launch["program"].as_str().unwrap().to_owned();
        plan.launch = adapters::launch_arguments(adapter.kind, Path::new(&program), &plan.cwd);
        plan.adapter = adapter;
    }
    stops_and_shows_total(plan, &file, 8);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "needs Rythme"]
fn a_rythme_program_stops_at_a_breakpoint_and_shows_its_variables() {
    let dir = std::env::temp_dir().join(format!("vyron-dap-real-rythme-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("count.ry");
    std::fs::write(
        &file,
        "fn count(xs)\n  total = sum(xs)\n  print(total)\nend\n\ncount([1 2 3 4])\n",
    )
    .unwrap();
    let plan = adapters::prepare(
        &file,
        Language::Rythme,
        Some(&dir),
        &mut |_| {},
        &Default::default(),
    )
    .unwrap_or_else(|p| panic!("{p:?}"));
    stops_and_shows_total(plan, &file, 3);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Debugs `file` until its breakpoint, where `total` is 10, then to its end.
fn stops_and_shows_total(plan: adapters::Plan, file: &Path, line: usize) {
    eprintln!("debugger: {:?}", plan.adapter);
    let mut session =
        Session::start(&plan.adapter.program, &plan.adapter.args, &plan.cwd, || {}).unwrap();
    let mut seen = Vec::new();

    let init = session.request(
        "initialize",
        adapters::initialize_arguments(plan.adapter.kind, "en"),
    );
    answer(&mut session, &mut seen, init);
    let kind = plan.adapter.kind;
    let launch = (!kind.launches_last()).then(|| session.request("launch", plan.launch.clone()));
    event(&mut session, &mut seen, "initialized");
    let set = session.request(
        "setBreakpoints",
        json!({
            "source": { "path": file },
            "breakpoints": [{ "line": line }],
        }),
    );
    let set = answer(&mut session, &mut seen, set);
    assert_eq!(
        set["breakpoints"].as_array().map(Vec::len),
        Some(1),
        "{set}"
    );
    // As VYRON does: GDB is asked to launch once the breakpoints are set,
    // and before `configurationDone`, which GDB 16 and later refuse before
    // `launch` (and answer `launch` only once the configuration is done).
    let launch = launch.unwrap_or_else(|| session.request("launch", plan.launch.clone()));
    let done = session.request("configurationDone", json!({}));
    answer(&mut session, &mut seen, done);
    answer(&mut session, &mut seen, launch);

    let stopped = event(&mut session, &mut seen, "stopped");
    let thread = stopped["threadId"].as_i64().unwrap_or(1);
    let trace = session.request("stackTrace", json!({ "threadId": thread, "levels": 20 }));
    let trace = answer(&mut session, &mut seen, trace);
    let top = &trace["stackFrames"][0];
    assert_eq!(top["line"], line, "{trace}");
    assert!(
        top["source"]["path"]
            .as_str()
            .unwrap_or_default()
            .ends_with(file.file_name().unwrap().to_str().unwrap())
    );
    let scopes = session.request("scopes", json!({ "frameId": top["id"] }));
    let scopes = answer(&mut session, &mut seen, scopes);
    let locals = scopes["scopes"][0]["variablesReference"].clone();
    let vars = session.request("variables", json!({ "variablesReference": locals }));
    let vars = answer(&mut session, &mut seen, vars);
    let total = vars["variables"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["name"] == "total")
        .unwrap_or_else(|| panic!("{vars}"));
    assert_eq!(total["value"], "10");
    let eval = session.request(
        "evaluate",
        json!({ "expression": "total * 2", "frameId": top["id"], "context": kind.console_context() }),
    );
    let eval = answer(&mut session, &mut seen, eval);
    assert!(
        eval["result"].as_str().unwrap_or_default().contains("20"),
        "{eval}"
    );

    let go = session.request("continue", json!({ "threadId": thread }));
    answer(&mut session, &mut seen, go);
    let exited = event(&mut session, &mut seen, "exited");
    assert_eq!(exited["exitCode"], 0);
}
