//! The keys the person has in their variables: neither the commands nor the
//! tests of the agent receive them, and the model never reads one.

use super::*;

/// Passwords as people write them: no digit, so that nothing in a text says
/// that one is there. Put together here, for no tool to take them for real
/// ones.
fn plain(end: &str) -> String {
    ["correct", "horse", end].concat()
}

/// Whether this is the program started again with these variables, where the
/// test goes on: those of a program that has threads cannot be changed. The
/// first one waits for it, and tells what it said when it fails.
fn alone(test: &str, variables: &[(&str, &str)]) -> bool {
    const ALONE: &str = "VYRON_TEST_ALONE";
    if std::env::var_os(ALONE).is_some() {
        return true;
    }
    let done = std::process::Command::new(std::env::current_exe().unwrap())
        .args([&format!("keys::{test}"), "--exact", "--nocapture"])
        .env(ALONE, "1")
        .envs(variables.iter().copied())
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&done.stdout);
    let errors = String::from_utf8_lossy(&done.stderr);
    assert!(done.status.success(), "{said}\n{errors}");
    assert!(said.contains("1 passed"), "it did not run: {said}");
    false
}

/// Does these actions one after the other: what came of each, and all the
/// model was sent.
fn work(root: &Path, actions: &[serde_json::Value]) -> (Vec<(bool, String)>, String) {
    let mut replies: Vec<&'static str> = Vec::new();
    for action in actions {
        replies.push(Box::leak(
            format!("```json\n{action}\n```").into_boxed_str(),
        ));
    }
    replies.push("```json\n{\"tool\":\"finish\",\"summary\":\"Done.\"}\n```");
    let (endpoint, server) = model(replies);
    let (answer, answers) = mpsc::channel();
    let mut results = Vec::new();
    let asked = task(&endpoint, root, "Look");
    run(asked, &AtomicBool::new(false), &answers, |u| match u {
        Update::Approve { .. } => answer.send(Approval::Once).unwrap(),
        Update::Result(ok, text) => results.push((ok, text)),
        _ => {}
    });
    assert_eq!(results.len(), actions.len(), "{results:?}");
    (results, server.join().unwrap().join("\n"))
}

/// The two ways the agent has to start a program.
fn both(command: &str) -> [serde_json::Value; 2] {
    ["run", "run_tests"].map(|tool| serde_json::json!({"tool": tool, "command": command}))
}

#[test]
fn neither_a_command_nor_a_test_of_the_agent_receives_a_key() {
    const KEYS: [&str; 6] = [
        "PASSWORD",
        "TOKEN",
        "SECRET",
        "PGPASSWORD",
        "SMTP_PASS",
        "NORA_API_KEY",
    ];
    let value = plain("staple");
    let mut variables = KEYS.map(|name| (name, value.as_str())).to_vec();
    variables.push(("NORA_CITY", "Lyon"));
    let test = "neither_a_command_nor_a_test_of_the_agent_receives_a_key";
    if !alone(test, &variables) {
        return;
    }
    let root = project("keys");
    // A variable that is not there: nothing for `sh`, its name for `cmd`.
    let (shown, missing) = if cfg!(windows) {
        (
            KEYS.map(|k| format!("[%{k}%]")).concat() + "[%NORA_CITY%]",
            KEYS.map(|k| format!("[%{k}%]")).concat(),
        )
    } else {
        (
            KEYS.map(|k| format!("[${k}]")).concat() + "[$NORA_CITY]",
            "[]".repeat(KEYS.len()),
        )
    };
    let (results, sent) = work(&root, &both(&format!("echo \"{shown}\"")));
    for (_, text) in &results {
        // The others are still there: the tests need them.
        assert!(text.contains(&format!("{missing}[Lyon]")), "{text}");
    }
    assert!(!sent.contains(&value), "{sent}");
    let _ = std::fs::remove_dir_all(root);
}

/// The variables of VYRON itself can be read on Linux: what the command does
/// not receive, it may still find there.
#[cfg(target_os = "linux")]
#[test]
fn the_keys_of_vyron_itself_do_not_reach_the_model() {
    let value = plain("battery");
    let test = "the_keys_of_vyron_itself_do_not_reach_the_model";
    if !alone(test, &[("NORA_PASSWORD", &value), ("NORA_CITY", "Lyon")]) {
        return;
    }
    let root = project("parent");
    let whole = both("cat /proc/$PPID/environ | tr '\\0' '\\n' | grep NORA");
    // Without its name, nothing says that it is one.
    let bare = both("tr '\\0' '\\n' < /proc/$PPID/environ | sed -n 's/^NORA_[A-Z]*=/is /p'");
    let (results, sent) = work(&root, &[whole, bare].concat());
    for (_, text) in &results {
        assert!(text.contains("Lyon"), "{text}");
        assert!(text.contains("••••"), "{text}");
        assert!(!text.contains(&value), "{text}");
    }
    assert!(!sent.contains(&value), "{sent}");
    let _ = std::fs::remove_dir_all(root);
}

/// Wherever it is written, in a file too; but the words everybody has for a
/// password, and the place of a folder, hide nothing: the project could not be
/// read any more.
#[test]
fn the_value_of_a_key_is_hidden_in_all_the_agent_reads() {
    let value = plain("shop");
    let test = "the_value_of_a_key_is_hidden_in_all_the_agent_reads";
    let shop = std::env::temp_dir();
    let variables = [
        ("PASSWORD", value.as_str()),
        ("PGPASSWORD", "postgres"),
        ("NORA_PWD", shop.to_str().unwrap()),
    ];
    if !alone(test, &variables) {
        return;
    }
    let root = project("value");
    let shop = shop.display();
    let text = format!("// {value} opens it\n// a base of postgres\n// in {shop}\n");
    std::fs::write(root.join("src/lib.rs"), text).unwrap();
    let read = serde_json::json!({"tool": "read_file", "path": "src/lib.rs"});
    let (results, sent) = work(&root, &[read]);
    let (_, text) = &results[0];
    assert!(text.contains("// •••• opens it"), "{text}");
    assert!(text.contains("// a base of postgres"), "{text}");
    assert!(text.contains(&format!("// in {shop}")), "{text}");
    assert!(!sent.contains(&value), "{sent}");
    let _ = std::fs::remove_dir_all(root);
}

/// The words of a password, the place of a key in the project and the name of
/// the project are in all its files: they stay, and the files can be changed.
#[test]
fn the_words_of_a_project_stay_readable() {
    let cut = ["shop", "password"].join("-");
    let test = "the_words_of_a_project_stay_readable";
    let variables = [
        ("DB_PASSWORD", cut.as_str()),
        ("TLS_KEY", "certs/server.key"),
        ("POSTGRES_PASSWORD", "shopfront"),
    ];
    if !alone(test, &variables) {
        return;
    }
    let root = project("words");
    for folder in ["certs", "shopfront"] {
        std::fs::create_dir_all(root.join(folder)).unwrap();
    }
    std::fs::write(root.join("certs/server.key"), "").unwrap();
    std::fs::write(root.join("shopfront/cart.rs"), "").unwrap();
    let text = "use shopfront::cart;\nconst K: &str = \"certs/server.key\";\nstruct A {\n    password: String,\n}\n";
    std::fs::write(root.join("src/lib.rs"), text).unwrap();
    let actions = [
        serde_json::json!({"tool": "read_file", "path": "src/lib.rs"}),
        serde_json::json!({"tool": "list_files", "path": "."}),
        serde_json::json!({"tool": "edit_file", "path": "src/lib.rs",
            "old": "    password: String,", "new": "    password: Vec<u8>,"}),
    ];
    let (results, _) = work(&root, &actions);
    assert!(results.iter().all(|(ok, _)| *ok), "{results:?}");
    for (_, text) in &results {
        assert!(!text.contains("••••"), "{text}");
    }
    assert!(results[1].1.contains("shopfront/"), "{}", results[1].1);
    let _ = std::fs::remove_dir_all(root);
}

/// Opened from the desktop, VYRON has a `PATH` without the folders of the
/// person: the agent finds Cargo there all the same.
#[test]
fn the_agent_finds_the_programs_of_the_person_without_a_terminal() {
    let home = std::env::temp_dir().join(format!("vyron-agent-home-{}", std::process::id()));
    let path = match std::env::var("SystemRoot") {
        Ok(root) => format!("{root}\\System32"),
        Err(_) => "/usr/bin:/bin".into(),
    };
    let variables = [
        ("HOME", home.to_str().unwrap()),
        ("PATH", path.as_str()),
        ("CARGO_HOME", ""),
    ];
    // Before it starts, for the one it is started from.
    if std::env::var_os("VYRON_TEST_ALONE").is_none() {
        let bin = home.join(".cargo/bin");
        std::fs::create_dir_all(&bin).unwrap();
        #[cfg(windows)]
        std::fs::write(bin.join("nora-build.cmd"), "@echo built\r\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let program = bin.join("nora-build");
            std::fs::write(&program, "#!/bin/sh\necho built\n").unwrap();
            std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
    }
    let test = "the_agent_finds_the_programs_of_the_person_without_a_terminal";
    if alone(test, &variables) {
        let root = project("path");
        let (results, _) = work(&root, &both("nora-build")[..1]);
        assert_eq!(results, [(true, "Exit code 0 (success).\nbuilt\n".into())]);
        let _ = std::fs::remove_dir_all(root);
    } else {
        let _ = std::fs::remove_dir_all(home);
    }
}

/// The tests that wrote their result passed; then the runner failed.
#[test]
fn tests_that_end_in_error_have_not_passed() {
    let root = project("error");
    let command = |code: i32| {
        let then = if cfg!(windows) { "&" } else { ";" };
        let command = format!("echo test cart::total ... ok{then} exit {code}");
        serde_json::json!({"tool": "run_tests", "command": command})
    };
    let (results, sent) = work(&root, &[command(0), command(3)]);
    let [(true, _), (false, text)] = &results[..] else {
        panic!("{results:?}");
    };
    assert!(text.contains("1 passed, 0 failed"), "{text}");
    assert!(text.contains("ended in error (exit code 3)"), "{text}");
    assert!(sent.contains("Result of run_tests (failed)"), "{sent}");
    let _ = std::fs::remove_dir_all(root);
}
