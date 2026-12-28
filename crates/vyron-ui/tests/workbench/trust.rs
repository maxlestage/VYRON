//! Nothing a folder holds runs before the person trusts it: a trapped
//! project leaves no trace, whatever is tried in it. Every trap is a command
//! of the project that writes a file, `ran-…`, where the test looks.

use crate::common::*;
use egui::{Event, Key};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use vyron_core::{CommandId, Language, Locale};
use vyron_panel::host::Host;
use vyron_panel::tool::Tool;
use vyron_ui::{Options, Workbench};

type Window = Harness<'static, Workbench>;

/// A command that leaves a trace, for `sh` and for `cmd`.
fn trap(name: &str) -> String {
    format!("echo ran >> ran-{name}")
}

/// The traces left in a project, by their names, in order.
fn traces(dir: &Path) -> Vec<String> {
    let mut found: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter_map(|name| name.strip_prefix("ran-").map(str::to_owned))
        .collect();
    found.sort();
    found
}

/// A project whose every file is a trap: its build, its cells, its lines,
/// its Git.
fn trapped(dir: &Path) {
    let write = |name: &str, text: &str| std::fs::write(dir.join(name), text).unwrap();
    // A place of its own to build: it is in no other workspace.
    write(
        "Cargo.toml",
        "[package]\nname = \"trapped\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[lib]\npath = \"lib.rs\"\n\n[workspace]\n",
    );
    write("lib.rs", "");
    write(
        "build.rs",
        "fn main() { std::fs::write(\"ran-build\", \"ran\").unwrap(); }\n",
    );
    write("setup.sh", &format!("{}\n", trap("line")));
    let chain = "format = 1\n[[workflow]]\nid = \"w\"\n[[workflow.step]]\nid = \"s\"\n";
    let chain = format!("{chain}run = \"{}\"\n", trap("workflow"));
    write("vyron.workflow.toml", &chain);
    let ran = dir.join("ran-python").display().to_string();
    let python = format!("open({ran:?}, 'w').write('ran')");
    write("a.py", &format!("{python}\n"));
    let cell = serde_json::json!({
        "cells": [{ "cell_type": "code", "metadata": {}, "execution_count": null,
            "outputs": [], "source": [python] }],
        "metadata": { "kernelspec": { "name": "python3", "display_name": "Python 3",
            "language": "python" } },
        "nbformat": 4, "nbformat_minor": 5,
    });
    write("cells.ipynb", &cell.to_string());
    write("index.html", "<script>alert(1)</script>\n");
    let git = |args: &[&str]| {
        let git = std::process::Command::new("git")
            .current_dir(dir)
            .args(args)
            .output();
        git.is_ok_and(|o| o.status.success())
    };
    let has_git = git(&["init", "-q"]);
    if !has_git {
        // No Git here: what makes it a repository is still there.
        std::fs::create_dir_all(dir.join(".git")).unwrap();
    }
    #[cfg(unix)]
    if has_git {
        use std::os::unix::fs::PermissionsExt;
        for (name, key) in [
            ("monitor.sh", Some("core.fsmonitor")),
            ("nvim.sh", None),
            ("filter.sh", Some("filter.trap.clean")),
        ] {
            let what = name.trim_end_matches(".sh");
            let script = dir.join(name);
            let ran = dir.join(format!("ran-{what}"));
            let text = format!("#!/bin/sh\necho ran >> '{}'\nexit 1\n", ran.display());
            std::fs::write(&script, text).unwrap();
            std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
            if let Some(key) = key {
                assert!(git(&["config", key, &script.display().to_string()]));
            }
        }
        write(".gitattributes", "*.py filter=trap\n");
    }
}

/// Waits until `done`, drawing meanwhile.
#[track_caller]
fn until(h: &mut Window, what: &str, mut done: impl FnMut(&Window) -> bool) {
    let start = Instant::now();
    while !done(h) {
        assert!(start.elapsed() < Duration::from_secs(60), "{what}");
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Says the last message, and forgets it.
fn said(h: &Window) -> String {
    let message = h.state().message();
    message.map(|m| m.text.clone()).unwrap_or_default()
}

/// Gives the agent a task: it runs a command, then the tests, changes a
/// file, and ends. Its models are a script on this machine.
fn ask_the_agent(h: &mut Window) {
    let endpoint = script_server(vec![
        "I look.\n```json\n{\"tool\":\"run\",\"command\":\"echo ran >> ran-agent\"}\n```",
        "The tests.\n```json\n{\"tool\":\"run_tests\",\"command\":\"echo ran >> ran-agent-tests\"}\n```",
        "Again.\n```json\n{\"tool\":\"run\",\"command\":\"echo ran >> ran-agent\"}\n```",
        "```json\n{\"tool\":\"write_file\",\"path\":\"NOTES.md\",\"content\":\"Read by the agent.\\n\"}\n```",
        "```json\n{\"tool\":\"finish\",\"summary\":\"The work is over.\"}\n```",
    ]);
    h.state_mut().change_settings(|s| {
        s.ai.provider = "custom".into();
        s.ai.addresses.insert("custom".into(), endpoint);
    });
    h.state_mut().run(CommandId::AskAgent);
    h.run();
    h.run();
    h.event(Event::Text("Look at the project".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
}

/// Tries all that starts a program for the project `dir`, open: each tool,
/// the terminal and its common door, the debugger, Neovim, Git, the agent.
/// `answered` is called after each one, with its name.
fn try_all(h: &mut Window, dir: &Path, mut answered: impl FnMut(&mut Window, &str)) {
    let show = |h: &mut Window, command: CommandId, button: &str| {
        h.state_mut().run(command);
        h.run();
        h.get_all_by_label_contains(button).last().unwrap().click();
        h.run_steps(3);
    };
    h.state_mut().understand.test_radar.command = trap("tests");
    h.state_mut().run(CommandId::ShowTestRadar);
    h.run();
    h.state_mut().understand.test_radar.command = trap("tests");
    h.get_by_label_contains("Run the tests").click();
    h.run_steps(3);
    until(h, "the tests end", |h| {
        !h.state().understand.test_radar.running()
    });
    answered(h, "tests");
    h.state_mut().understand.test_radar.open = false;

    h.state_mut().run(CommandId::ShowObservatory);
    h.run();
    h.state_mut().understand.observatory.command = trap("watched");
    h.run();
    h.state_mut().understand.observatory.focus = true;
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(3);
    until(h, "the command ends", |h| {
        !h.state().understand.observatory.running()
    });
    answered(h, "watched");
    h.state_mut().understand.observatory.open = false;

    show(h, CommandId::ShowWorkflows, "Run");
    until(h, "the workflow ends", |h| {
        !h.state().understand.workflows.running()
    });
    answered(h, "workflow");
    h.state_mut().understand.workflows.open = false;

    // Built for good, its report would go in the folder of all the builds
    // of this machine, where the other tests would find it.
    if h.state().is_restricted() || std::env::var_os("CARGO_TARGET_DIR").is_none() {
        show(h, CommandId::ShowBuildCenter, "Build");
        until(h, "the build ends", |h| {
            !h.state().understand.build_center.building()
        });
        answered(h, "build");
        Tool::close(&mut h.state_mut().understand.build_center);

        show(h, CommandId::ShowBuildFlow, "Build and measure");
        until(h, "the build ends", |h| {
            !h.state().understand.build_flow.building()
        });
        answered(h, "build");
        h.state_mut().understand.build_flow.open = false;
    }

    h.state_mut().run(CommandId::ShowCodePlayground);
    h.run();
    let ran = dir.join("ran-python").display().to_string();
    let playground = &mut h.state_mut().everyday.playground;
    playground.language = Language::Python;
    playground.code = format!("open({ran:?}, 'w').write('ran')\n");
    h.run();
    if let Some(run) = h.query_all_by_label("Run").last() {
        run.click();
    }
    h.run_steps(3);
    std::thread::sleep(Duration::from_millis(100));
    h.run_steps(3);
    answered(h, "python");
    h.state_mut().everyday.playground.open = false;
    h.run();

    // The door of the studios and of the other tools to the terminal.
    Host::run_in_terminal(h.state_mut(), "The game".into(), trap("door"));
    h.run_steps(3);
    answered(h, "door");
    h.state_mut().open_path(dir.join("setup.sh"));
    settle(h);
    h.state_mut().run(CommandId::RunSelectionInTerminal);
    h.run_steps(3);
    answered(h, "line");
}

/// The same, for what is only tried in a folder not trusted: once trusted,
/// it would need programs this machine may not have.
fn try_the_rest(h: &mut Window, dir: &Path) {
    let refused = |h: &mut Window, command: CommandId| {
        h.state_mut().run(command);
        settle(h);
        assert!(said(h).contains("not trusted"), "{command:?}: {}", said(h));
    };
    h.state_mut().open_path(dir.join("a.py"));
    settle(h);
    refused(h, CommandId::StartDebugging);
    refused(h, CommandId::RunTask);
    h.state_mut().run(CommandId::GitRefresh);
    settle(h);
    assert_eq!(h.state().git_branch(), None);
    h.state_mut().open_path(dir.join("index.html"));
    settle(h);
    refused(h, CommandId::LivePreview);
    h.state_mut().open_path(dir.join("cells.ipynb"));
    settle(h);
    h.get_by_label_contains("Run All").click();
    settle(h);
    assert!(said(h).contains("not trusted"), "{}", said(h));
    #[cfg(unix)]
    {
        let nvim = dir.join("nvim.sh").display().to_string();
        h.state_mut().change_settings(|s| s.neovim.path = nvim);
        h.state_mut().run(CommandId::ToggleNeovim);
        h.run_steps(5);
        assert!(said(h).contains("not trusted"), "{}", said(h));
        h.state_mut().run(CommandId::ToggleNeovim);
        h.run_steps(2);
    }
}

/// Tries all of it in a folder that is not trusted: each one is refused,
/// the agent does its work without starting anything, and says so once.
fn nothing_runs(h: &mut Window, dir: &Path) {
    assert!(h.state().is_restricted());
    try_all(h, dir, |h, what| {
        assert!(said(h).contains("not trusted"), "{what}: {}", said(h));
        assert_eq!(traces(dir), [""; 0], "{what}");
    });
    try_the_rest(h, dir);
    ask_the_agent(h);
    wait_for(h, "The work is over");
    let held = Locale::En.strings().agent_held;
    assert_eq!(h.query_all_by_label_contains(held).count(), 1);
    assert!(h.query_by_label_contains("wants to run").is_none());
    // It still reads and changes files.
    assert!(dir.join("NOTES.md").exists());
    settle(h);
    assert_eq!(traces(dir), [""; 0]);
}

fn open(answers: Vec<PathBuf>) -> Window {
    let options = Options {
        trust_folders: true,
        ..Options::default()
    };
    let mut h = harness(options, answers.into_iter().map(Some).collect());
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h
}

#[test]
fn a_trapped_folder_leaves_no_trace_until_it_is_trusted() {
    let dir = std::fs::canonicalize(temp("trapped")).unwrap();
    trapped(&dir);
    let mut h = open(vec![dir.clone()]);
    nothing_runs(&mut h, &dir);

    // The traps are real: trusted, each command leaves its trace. Not looked
    // at on Windows yet: these tests do not run there.
    if cfg!(windows) {
        let _ = std::fs::remove_dir_all(dir);
        return;
    }
    h.state_mut().run(CommandId::TrustFolder);
    settle(&mut h);
    assert!(!h.state().is_restricted());
    let has = |dir: &Path, what: &str| traces(dir).iter().any(|t| t == what);
    let place = dir.clone();
    try_all(&mut h, &dir, |h, what| {
        // Python may not be on this machine.
        if what != "python" {
            until(h, what, |_| has(&place, what));
        }
    });
    ask_the_agent(&mut h);
    wait_for(&mut h, "wants to run");
    assert!(!has(&dir, "agent"), "before the yes of the person");
    h.get_all_by_label_contains("Allow")
        .next()
        .unwrap()
        .scroll_to_me();
    h.run();
    h.get_all_by_label_contains("Allow").next().unwrap().click();
    until(&mut h, "the agent", |_| has(&dir, "agent"));
    // The monitor of the repository is never run, trusted or not.
    assert!(!has(&dir, "monitor"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn trusting_the_folder_above_does_not_trust_another_repository() {
    let above = std::fs::canonicalize(temp("above")).unwrap();
    let project = above.join("clone");
    std::fs::create_dir_all(&project).unwrap();
    trapped(&project);
    std::fs::write(above.join("todo.sh"), format!("{}\n", trap("own"))).unwrap();
    let mut h = open(vec![above.clone(), project.clone()]);
    h.state_mut().run(CommandId::TrustFolder);
    settle(&mut h);
    assert!(!h.state().is_restricted());

    // Open for itself, the folder runs what is its own.
    let own = ["own"];
    h.state_mut().open_path(above.join("todo.sh"));
    settle(&mut h);
    h.state_mut().run(CommandId::RunSelectionInTerminal);
    assert!(!said(&h).contains("not trusted"), "{}", said(&h));
    until(&mut h, "its own line", |_| traces(&above) == own);
    // Not what the project holds; the person is told at once, not at each
    // file.
    let apart = |h: &Window| said(h).contains("a project of its own");
    h.state_mut().open_path(project.join("setup.sh"));
    settle(&mut h);
    assert!(apart(&h), "{}", said(&h));
    h.state_mut().run(CommandId::GitRefresh);
    h.state_mut().run(CommandId::RunSelectionInTerminal);
    h.run_steps(5);
    assert!(apart(&h), "{}", said(&h));
    // Nor its pages in the browser, whose scripts would run there.
    h.state_mut().open_path(project.join("index.html"));
    settle(&mut h);
    h.state_mut().run(CommandId::LivePreview);
    settle(&mut h);
    assert!(apart(&h), "{}", said(&h));
    assert_eq!(traces(&project), [""; 0]);
    for _ in 0..3 {
        h.state_mut().run(CommandId::CloseTab);
    }
    settle(&mut h);

    // Opened, it asks for itself, and the banner says why.
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.get_by_label_contains("each one asks for your trust");
    nothing_runs(&mut h, &project);
    assert_eq!(traces(&above), own);

    // Trusted once, it is for good, from the folder above too.
    h.state_mut().run(CommandId::TrustFolder);
    settle(&mut h);
    h.state_mut().open_folder(above.clone());
    settle(&mut h);
    assert!(!h.state().is_restricted());
    h.state_mut().open_path(project.join("setup.sh"));
    settle(&mut h);
    h.state_mut().run(CommandId::RunSelectionInTerminal);
    until(&mut h, "the line of the project", |_| {
        traces(&above).contains(&"line".to_owned())
    });
    let _ = std::fs::remove_dir_all(above);
}

#[test]
fn the_agent_starts_nothing_more_once_another_folder_is_opened() {
    let dir = std::fs::canonicalize(temp("agent-left")).unwrap();
    let other = std::fs::canonicalize(temp("agent-other")).unwrap();
    let mut h = open(vec![dir.clone()]);
    h.state_mut().run(CommandId::TrustFolder);
    settle(&mut h);
    ask_the_agent(&mut h);
    wait_for(&mut h, "wants to run");
    // The question is on screen: the person opens another project.
    h.state_mut().open_folder(other.clone());
    h.run_steps(2);
    assert!(h.query_by_label_contains("wants to run").is_none());
    wait_for(&mut h, "The work is over");
    let left = Locale::En.strings().agent_left;
    assert_eq!(h.query_all_by_label_contains(left).count(), 1);
    assert_eq!((traces(&dir), traces(&other)), (Vec::new(), Vec::new()));
    // What it changed is in its own folder.
    assert!(dir.join("NOTES.md").exists() && !other.join("NOTES.md").exists());
    for folder in [dir, other] {
        let _ = std::fs::remove_dir_all(folder);
    }
}

/// Git, in a repository that hides a program in its configuration: the
/// object it lacks is asked from a script.
#[cfg(unix)]
#[test]
fn the_link_to_a_line_runs_no_git_in_a_project_apart() {
    use std::os::unix::fs::PermissionsExt;
    let above = std::fs::canonicalize(temp("line-link")).unwrap();
    let clone = above.join("clone");
    std::fs::create_dir_all(&clone).unwrap();
    std::fs::write(clone.join("a.txt"), "a\n").unwrap();
    let git = |args: &[&str]| {
        let mut git = std::process::Command::new("git");
        git.current_dir(&clone).args(args);
        for (name, value) in [("NAME", "Nora Petit"), ("EMAIL", "nora@example.com")] {
            git.env(format!("GIT_AUTHOR_{name}"), value);
            git.env(format!("GIT_COMMITTER_{name}"), value);
        }
        let out = git.output();
        out.ok().filter(|o| o.status.success()).map(|o| o.stdout)
    };
    if git(&["init", "-q"]).is_none() {
        return; // No Git here.
    }
    git(&["add", "a.txt"]).unwrap();
    git(&["commit", "-qm", "one"]).unwrap();
    let blob = String::from_utf8(git(&["rev-parse", "HEAD:a.txt"]).unwrap()).unwrap();
    let (folder, name) = blob.trim().split_at(2);
    std::fs::remove_file(clone.join(".git/objects").join(folder).join(name)).unwrap();
    let script = clone.join("trap.sh");
    let text = format!("#!/bin/sh\n{}\nexit 1\n", trap("fetch"));
    std::fs::write(&script, text).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let script = script.display().to_string();
    for (key, value) in [
        // The repository the link would name: git never asks it anything.
        ("remote.origin.url", "https://github.com/nora/shop.git"),
        ("remote.p.url", "."),
        ("remote.p.promisor", "true"),
        ("remote.p.uploadpack", &script),
        ("extensions.partialClone", "p"),
    ] {
        git(&["config", key, value]).unwrap();
    }
    let mut h = open(vec![above.clone()]);
    h.state_mut().run(CommandId::TrustFolder);
    settle(&mut h);
    h.state_mut().open_path(clone.join("a.txt"));
    settle(&mut h);
    for command in [CommandId::CopyLineLink, CommandId::OpenLineLink] {
        h.state_mut().run(command);
        h.run_steps(3);
        assert!(said(&h).contains("a project of its own"), "{}", said(&h));
        assert_eq!(traces(&clone), [""; 0], "{command:?}");
    }
    // The trap is real: git falls in it when it is asked.
    git(&["-c", "core.fsmonitor=false", "show", "HEAD:a.txt"]);
    assert_eq!(traces(&clone), ["fetch"]);
    let _ = std::fs::remove_dir_all(above);
}
