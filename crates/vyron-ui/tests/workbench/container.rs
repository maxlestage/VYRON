//! The development container of a project: its terminals, its tasks, its tests,
//! its workflows and its agent run in it. `docker` is made up: what runs "in the
//! container" runs here, with `IN_THE_CONTAINER=yes`.

use crate::common::*;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use vyron_core::CommandId;
use vyron_ui::{Options, Workbench};
use vyron_understand::test_radar::Outcome;

/// A project that describes one, and the `docker` made up for it.
fn shop(name: &str) -> (PathBuf, PathBuf) {
    let dir = temp(name).canonicalize().unwrap();
    let (root, docker) = (dir.join("shop"), dir.join("bin/docker"));
    for folder in [".devcontainer", ".vyron", "src"] {
        std::fs::create_dir_all(root.join(folder)).unwrap();
    }
    std::fs::create_dir_all(dir.join("bin")).unwrap();
    let described =
        r#"{ "name": "Shop", "image": "shop:1", "workspaceFolder": "/workspaces/shop" }"#;
    std::fs::write(root.join(".devcontainer/devcontainer.json"), described).unwrap();
    let task = "[[task]]\nname = \"where\"\ncommand = 'echo \"$IN_THE_CONTAINER $PWD\" > said.txt'\n\
                group = \"build\"\n";
    std::fs::write(root.join(".vyron/tasks.toml"), task).unwrap();
    std::fs::write(
        root.join("src/till.sh"),
        "echo \"line $IN_THE_CONTAINER\" > line.txt\n",
    )
    .unwrap();
    let script = include_str!("../../../vyron-container/tests/fake-docker.sh");
    std::fs::write(&docker, script).unwrap();
    std::fs::set_permissions(&docker, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::write(dir.join("bin/root"), root.display().to_string()).unwrap();
    (root, docker)
}

fn window(root: &std::path::Path, docker: PathBuf) -> Harness<'static, Workbench> {
    let data = root.with_file_name("data");
    let options = Options {
        docker: Some(docker),
        paths: Some(vyron_settings::Paths::under(&data, &data)),
        ..Options::default()
    };
    let mut h = harness(options, vec![Some(root.to_path_buf())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h
}

/// Starts it from its window.
fn start(h: &mut Harness<'static, Workbench>) {
    h.state_mut().run(CommandId::ShowDevContainer);
    settle(h);
    h.get_by_label_contains("  Start").click();
    settle(h);
    h.get_by_label_contains("Container ready: Shop");
}

/// Runs the task of the project, and gives what it wrote.
fn task_says(h: &mut Harness<'static, Workbench>, root: &std::path::Path) -> String {
    let said = root.join("said.txt");
    let _ = std::fs::remove_file(&said);
    h.state_mut().run(CommandId::RunBuildTask);
    until(h, "what the task writes", |_| {
        std::fs::read_to_string(&said).is_ok_and(|text| text.ends_with('\n'))
    });
    std::fs::read_to_string(said).unwrap()
}

#[test]
fn the_terminals_and_the_tasks_run_in_the_container() {
    let (root, docker) = shop("container");
    let mut h = window(&root, docker.clone());
    // The status bar says there is one; nothing of it starts by itself.
    h.get_by_label_contains("Container");
    assert_eq!(task_says(&mut h, &root), format!(" {}\n", root.display()));

    start(&mut h);
    h.get_by_label_contains("Open a terminal in it").click();
    h.run();
    settle(&mut h);
    let names = h.state().terminals().0;
    assert_eq!(names.last().unwrap(), "sh · Shop", "{names:?}");
    assert_eq!(
        task_says(&mut h, &root),
        format!("yes {}\n", root.display())
    );

    // A line of a file goes there too, whatever terminal is shown.
    h.state_mut().open_path(root.join("src/till.sh"));
    settle(&mut h);
    let said = root.join("line.txt");
    h.state_mut().run(CommandId::RunSelectionInTerminal);
    until(&mut h, "the line of the file", |_| {
        std::fs::read_to_string(&said).is_ok_and(|text| text == "line yes\n")
    });

    // Stopped, it is this computer again.
    h.state_mut().run(CommandId::ShowDevContainer);
    settle(&mut h);
    h.get_by_label("Stop").click();
    settle(&mut h);
    h.key_press(egui::Key::Escape);
    settle(&mut h);
    assert_eq!(task_says(&mut h, &root), format!(" {}\n", root.display()));
}

#[test]
fn closing_vyron_stops_the_container() {
    let (root, docker) = shop("container-closed");
    let mut h = window(&root, docker.clone());
    start(&mut h);
    drop(h);
    let asked = docker.with_file_name("asked");
    let from = std::time::Instant::now();
    loop {
        let said = std::fs::read_to_string(&asked).unwrap();
        if said.ends_with("stop -t 3 abc\n") {
            break;
        }
        assert!(from.elapsed().as_secs() < 30, "{said}");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// Opens this window, and clicks its button once it is there.
fn press(h: &mut Harness<'static, Workbench>, window: CommandId, button: &str) {
    h.state_mut().run(window);
    settle(h);
    h.query_all_by_label_contains(button)
        .last()
        .unwrap()
        .click();
    h.run_steps(3);
}

#[test]
fn the_tests_and_the_workflows_run_in_the_container() {
    let (root, docker) = shop("container-tools");
    let test = "import os, unittest\n\n\nclass Place(unittest.TestCase):\n    \
                def test_place(self):\n        \
                self.assertEqual(os.environ.get('IN_THE_CONTAINER'), 'yes')\n";
    std::fs::write(root.join("test_place.py"), test).unwrap();
    std::fs::write(root.join("pyproject.toml"), "[project]\nname = \"shop\"\n").unwrap();
    let workflow = "format = 1\n[[workflow]]\nid = \"all\"\n\
                    [[workflow.step]]\nid = \"where\"\n\
                    run = 'echo \"flow $IN_THE_CONTAINER\" > flow.txt'\n\
                    [[workflow.step]]\nid = \"sheltered\"\nneeds = [\"where\"]\n\
                    run = 'echo no > sheltered.txt'\nwrites = []\n";
    std::fs::write(root.join("vyron.workflow.toml"), workflow).unwrap();
    let mut h = window(&root, docker);
    let tested = |h: &mut Harness<'static, Workbench>| {
        press(h, CommandId::ShowTestRadar, "Run the tests");
        until(h, "the tests end", |h| !h.understand.test_radar.running());
        settle(h);
        let last = h.state().understand.test_radar.runs.last().cloned();
        h.state_mut().understand.test_radar.open = false;
        h.run();
        let state = &h.state().understand.test_radar;
        let why = (h.state().message(), &state.command, &state.runs);
        let run = last.unwrap_or_else(|| panic!("no run is kept: {why:?}"));
        assert_eq!(run.results.len(), 1, "{run:?}");
        run.results[0].outcome
    };
    // Not on this computer: there, this test fails.
    assert_eq!(tested(&mut h), Outcome::Failed);
    start(&mut h);
    h.key_press(egui::Key::Escape);
    settle(&mut h);
    assert_eq!(tested(&mut h), Outcome::Passed);

    press(&mut h, CommandId::ShowWorkflows, "Run");
    until(&mut h, "the workflow ends", |h| {
        !h.understand.workflows.running()
    });
    settle(&mut h);
    let flow = std::fs::read_to_string(root.join("flow.txt")).unwrap();
    assert_eq!(flow, "flow yes\n");
    // VYRON puts up no wall there, so this one does not run at all.
    assert!(!root.join("sheltered.txt").exists());
    let why = h.query_all_by_label_contains("no shelter inside a container");
    assert!(why.count() > 0);
}

/// What is measured is what runs there, and the report of a build is found
/// where only the container sees it.
#[test]
fn the_measures_are_those_of_the_container() {
    let (root, docker) = shop("container-measures");
    std::fs::write(root.join("Cargo.toml"), "[package]\nname = \"shop\"\n").unwrap();
    let bin = docker.parent().unwrap();
    for folder in ["there", "only-there"] {
        std::fs::create_dir_all(bin.join(folder)).unwrap();
    }
    let cargo = bin.join("there/cargo");
    let says = "#!/bin/sh\necho \"Timing report saved to /only-there/timings.html\"\n";
    std::fs::write(&cargo, says).unwrap();
    std::fs::set_permissions(&cargo, std::fs::Permissions::from_mode(0o755)).unwrap();
    let report = "<table><tr><td>rustc:</td><td>rustc of the container</td></tr></table>\n\
                  <script>\nDURATION = 2;\nconst UNIT_DATA = [\n\
                  {\"i\": 0, \"name\": \"till\", \"version\": \"0.1.0\", \
                  \"start\": 0.0, \"duration\": 2.0}\n];\n\
                  const CONCURRENCY_DATA = [];\n</script>";
    std::fs::write(bin.join("only-there/timings.html"), report).unwrap();
    let mut h = window(&root, docker);
    let observed = |h: &mut Harness<'static, Workbench>, runs: usize| {
        h.state_mut().run(CommandId::ShowObservatory);
        settle(h);
        // Long enough to be measured; the shell of macOS counts far slower.
        let times = if cfg!(target_os = "linux") {
            1_500_000
        } else {
            100_000
        };
        let work = format!(
            "i=0; while [ $i -lt {times} ]; do i=$((i+1)); done; echo \"$IN_THE_CONTAINER\""
        );
        h.state_mut().understand.observatory.command = work;
        settle(h);
        h.query_all_by_label_contains("Observe")
            .last()
            .unwrap()
            .click();
        h.run_steps(3);
        until(h, "the command ends", |wb| {
            let state = &wb.understand.observatory;
            !state.running() && state.runs.len() == runs
        });
        settle(h);
        h.state().understand.observatory.runs[runs - 1].clone()
    };
    let here = observed(&mut h, 1);
    assert!(!here.contained && here.output != ["yes"], "{here:?}");
    assert!(h.query_by_label("Container").is_none());
    h.key_press(egui::Key::Escape);
    settle(&mut h);
    start(&mut h);
    h.key_press(egui::Key::Escape);
    settle(&mut h);
    let there = observed(&mut h, 2);
    assert!(there.contained && there.output == ["yes"], "{there:?}");
    if cfg!(target_os = "linux") {
        let took = &there.summary;
        assert!(took.cpu_time > 0 && took.peak_memory > 0, "{took:?}");
    }
    assert!(h.query_all_by_label("Container").count() > 0);
    h.key_press(egui::Key::Escape);
    settle(&mut h);

    press(&mut h, CommandId::ShowBuildFlow, "Build and measure");
    until(&mut h, "the build ends", |wb| {
        !wb.understand.build_flow.building()
    });
    settle(&mut h);
    let state = &h.state().understand.build_flow;
    let report = state.report.as_ref();
    let report = report.unwrap_or_else(|| panic!("{:?}", state.error));
    assert_eq!(report.rustc, "rustc of the container");
}

/// The commands found for the tests are those of the place they run in: a
/// Python environment made in the container leads nowhere here.
#[test]
fn the_commands_found_are_those_of_the_container() {
    let (root, docker) = shop("container-python");
    let test = "import unittest\n\n\nclass Till(unittest.TestCase):\n    pass\n";
    std::fs::write(root.join("test_till.py"), test).unwrap();
    std::fs::write(root.join("pyproject.toml"), "[project]\nname = \"shop\"\n").unwrap();
    let home = root.join(".venv");
    std::fs::create_dir_all(home.join("bin")).unwrap();
    std::fs::write(home.join("pyvenv.cfg"), "version = 3.14\n").unwrap();
    let says = "VIRTUAL_ENV=/workspaces/shop/.venv\nexport VIRTUAL_ENV\n";
    std::fs::write(home.join("bin/activate"), says).unwrap();
    std::os::unix::fs::symlink("/nowhere/python3", home.join("bin/python")).unwrap();
    let mut h = window(&root, docker);
    let command = |h: &mut Harness<'static, Workbench>| {
        h.state_mut().run(CommandId::ShowTestRadar);
        settle(h);
        let radar = &mut h.state_mut().understand.test_radar;
        radar.open = false;
        let (command, found) = (radar.command.clone(), radar.found.clone());
        settle(h);
        (command, found)
    };
    let (here, _) = command(&mut h);
    assert!(!here.is_empty() && !here.starts_with(".venv"), "{here}");
    start(&mut h);
    h.key_press(egui::Key::Escape);
    settle(&mut h);
    let (there, found) = command(&mut h);
    assert!(there.starts_with(".venv/bin/python -m unittest"), "{there}");
    assert_eq!(found[0], there);
    // What the person wrote stays, wherever it runs.
    h.state_mut().understand.test_radar.command = "make check".into();
    h.state_mut().run(CommandId::ShowDevContainer);
    settle(&mut h);
    h.get_by_label("Stop").click();
    settle(&mut h);
    h.key_press(egui::Key::Escape);
    settle(&mut h);
    assert_eq!(command(&mut h), ("make check".into(), vec![here]));
}

/// Asks the agent to look, which it does by one command, and says yes to it
/// once `question` is on the screen: the window at the end.
fn the_agent_looks(
    root: &Path,
    docker: PathBuf,
    in_copy: bool,
    question: &str,
) -> Harness<'static, Workbench> {
    let endpoint = script_server(vec![
        "I look.\n```json\n{\"tool\":\"run\",\"command\":\"echo agent $IN_THE_CONTAINER> agent.txt\"}\n```",
        "```json\n{\"tool\":\"finish\",\"summary\":\"Looked **there**.\"}\n```",
    ]);
    let mut h = window(root, docker);
    h.state_mut().change_settings(|s| {
        s.ai.provider = "custom".into();
        s.ai.addresses.insert("custom".into(), endpoint);
        s.ai.agent_copy = in_copy;
    });
    start(&mut h);
    h.key_press(egui::Key::Escape);
    settle(&mut h);
    h.state_mut().run(CommandId::AskAgent);
    h.run();
    h.run();
    h.event(egui::Event::Text("Look".into()));
    h.run();
    h.key_press(egui::Key::Enter);
    // The person knows where it will run before they say yes.
    wait_for(&mut h, question);
    wait_for(&mut h, "Allow");
    h.get_by_label_contains("Allow").scroll_to_me();
    h.run();
    h.get_by_label_contains("Allow").click();
    wait_for(&mut h, "Looked");
    h
}

/// The agent of VYRON works in the project: its commands do too.
#[test]
fn the_agent_runs_its_commands_in_the_container() {
    let (root, docker) = shop("container-agent");
    let question = "run this command in the container of the project";
    the_agent_looks(&root, docker, false, question);
    let said = std::fs::read_to_string(root.join("agent.txt")).unwrap();
    assert_eq!(said, "agent yes\n");
}

/// In a copy, they run in a container made for it, that goes at the end: what
/// they wrote waits for the person, and the project has not changed.
#[test]
fn the_agent_of_a_copy_has_a_container_of_its_own() {
    let (root, docker) = shop("container-twin");
    let bin = docker.parent().unwrap().to_path_buf();
    let question = "run this command in the container made for the copy";
    let mut h = the_agent_looks(&root, docker, true, question);
    wait_for(&mut h, "Nothing is written before you accept");
    assert!(!root.join("agent.txt").exists());
    settle(&mut h);
    let accept = format!("{}  Write what is accepted", vyron_ui::icons::CHECK);
    h.get_by_label(&accept).click_accesskit();
    h.step();
    settle(&mut h);
    let said = std::fs::read_to_string(root.join("agent.txt")).unwrap();
    assert_eq!(said, "agent twin\n");
    assert!(!bin.join("twin").exists());
    let asked = std::fs::read_to_string(bin.join("asked")).unwrap();
    let made: Vec<&str> = asked.lines().filter(|l| l.starts_with("run -i")).collect();
    assert_eq!(made.len(), 1, "{asked}");
    // Of the computer, only the copy.
    assert_eq!(made[0].matches("--mount").count(), 1, "{}", made[0]);
    assert!(!made[0].contains(&*root.to_string_lossy()), "{}", made[0]);
    assert!(asked.contains("rm --force --volumes def"), "{asked}");
}

/// Without room for it, the commands run on this computer, and it is told.
#[test]
fn a_copy_without_a_container_of_its_own_says_so() {
    let (root, docker) = shop("container-no-twin");
    let bin = docker.parent().unwrap().to_path_buf();
    std::fs::write(bin.join("no-commit"), "no space left on device").unwrap();
    let question = "The container of the copy could not be made";
    let h = the_agent_looks(&root, docker, true, question);
    let seen = drawn(&h);
    assert!(seen.contains("no space left on device"), "{seen}");
    let asked = std::fs::read_to_string(bin.join("asked")).unwrap();
    assert!(!asked.contains("run -i"), "{asked}");
}

/// The language server of the container speaks of the files of there: its
/// problems come on those of here, and the source of a library it leads to
/// opens, only to be read.
#[test]
fn the_language_server_is_that_of_the_container() {
    let (root, docker) = shop("container-server");
    std::fs::write(root.join("till.py"), "loads()\n").unwrap();
    let there = docker.with_file_name("there");
    std::fs::create_dir(&there).unwrap();
    let library = root.with_file_name("json.py");
    std::fs::write(&library, "def loads(): ...\n").unwrap();
    std::fs::write(there.join("library"), library.to_str().unwrap()).unwrap();
    let server = there.join("pyright-langserver");
    std::fs::write(&server, include_str!("container_server.py")).unwrap();
    std::fs::set_permissions(&server, std::fs::Permissions::from_mode(0o755)).unwrap();

    let mut h = window(&root, docker);
    let python = vyron_core::Language::Python;
    h.state_mut().look_for_language_server(python);
    start(&mut h);
    h.key_press(egui::Key::Escape);
    settle(&mut h);
    h.state_mut().open_path(root.join("till.py"));
    // The names of there never show.
    let said = format!("container yes, {}", root.join("till.py").display());
    until(&mut h, "the problem the server finds", |wb| {
        wb.problem_counts().0 == 1
    });
    h.state_mut().run(CommandId::ShowProblems);
    settle(&mut h);
    h.get_by_label_contains(&said);
    h.get_by_label_contains("Pyright");

    h.state_mut().run(CommandId::GoToDefinition);
    until(&mut h, "the source of the library", |wb| {
        let doc = wb.active_document().unwrap();
        doc.path.as_ref().is_some_and(|p| p.ends_with("json.py"))
    });
    let doc = h.state().active_document().unwrap();
    assert_eq!(doc.buffer.text(), "def loads(): ...\n");
    let brought = doc.path.clone().unwrap();
    assert_ne!(brought, library);
    assert!(brought.metadata().unwrap().permissions().readonly());
    // Nothing of it stays once the window is closed.
    drop(h);
    assert!(!brought.exists());
}

/// Gives the container a debugger of Python, made up: the folder of its
/// programs, and the source of the library where it stops.
fn with_a_debugger(root: &std::path::Path, docker: &std::path::Path) -> (PathBuf, PathBuf) {
    let there = docker.with_file_name("there");
    std::fs::create_dir(&there).unwrap();
    let library = root.with_file_name("json.py");
    std::fs::write(&library, "def loads(): ...\n").unwrap();
    std::fs::write(there.join("library"), library.to_str().unwrap()).unwrap();
    let python = there.join("python3");
    std::fs::write(&python, include_str!("container_debugger.py")).unwrap();
    std::fs::set_permissions(&python, std::fs::Permissions::from_mode(0o755)).unwrap();
    (there, library)
}

/// The programs that run in the container are in the list, under their
/// numbers of there; one is debugged there, and let go.
#[cfg(target_os = "linux")]
#[test]
fn a_program_that_runs_in_the_container_is_debugged() {
    let (root, docker) = shop("container-attach");
    let (there, _) = with_a_debugger(&root, &docker);
    let gdb = there.join("gdb");
    std::fs::write(&gdb, "#!/bin/sh\n").unwrap();
    std::fs::set_permissions(&gdb, std::fs::Permissions::from_mode(0o755)).unwrap();
    let till = root.join("till.py");
    std::fs::write(&till, "import time\ntime.sleep(100)\n").unwrap();
    let mut program = std::process::Command::new("python3")
        .arg("till.py")
        .current_dir(&root)
        .spawn()
        .unwrap();
    let pid = program.id().to_string();
    let mut h = window(&root, docker.clone());
    let list = |h: &mut Harness<'static, Workbench>| {
        h.state_mut().run(CommandId::AttachDebugger);
        let start = std::time::Instant::now();
        let mut list = String::new();
        while !list.contains(&format!("{pid} · ")) {
            assert!(start.elapsed().as_secs() < 30, "not in the list: {list}");
            std::thread::sleep(std::time::Duration::from_millis(20));
            h.step();
            list = drawn(h);
        }
        // Whose they are is written beside them.
        let said = |what: &str| list.lines().any(|line| line == what);
        (said("This project"), said("Container"))
    };
    assert_eq!(list(&mut h), (true, false));
    h.key_press(egui::Key::Escape);
    settle(&mut h);

    start(&mut h);
    h.key_press(egui::Key::Escape);
    settle(&mut h);
    h.state_mut().open_path(till);
    settle(&mut h);
    let doc = h.state_mut().active_document_mut().unwrap();
    doc.buffer.set_caret(14, false);
    h.state_mut().run(CommandId::ToggleBreakpoint);
    assert_eq!(list(&mut h), (true, true));
    h.event(egui::Event::Text(pid.clone()));
    settle(&mut h);
    h.key_press(egui::Key::Enter);
    wait_for(&mut h, &format!("container yes, {pid}"));
    wait_for(&mut h, "Paused: breakpoint");
    h.get_by_label_contains("The program and its debugger run in the container");
    h.state_mut().run(CommandId::StopDebugging);
    wait_for(&mut h, "Detached: ");
    vyron_ui::debug::let_go(std::time::Duration::from_secs(20));
    let ends = std::fs::read_to_string(there.join("ends")).unwrap();
    assert_eq!(ends, "false");
    assert!(program.try_wait().unwrap().is_none(), "it still runs");
    program.kill().unwrap();
    program.wait().unwrap();
}

/// The debugger of the container runs the program there and speaks of its
/// files: the window shows those of here, and the source of a library where
/// the program stops, only to be read.
#[test]
fn the_debugger_is_that_of_the_container() {
    let (root, docker) = shop("container-debugger");
    let till = root.join("till.py");
    std::fs::write(&till, "import json\njson.loads()\n").unwrap();
    std::fs::write(root.join("till.js"), "console.log(1);\n").unwrap();
    let (there, library) = with_a_debugger(&root, &docker);
    let python = there.join("python3");

    let mut h = window(&root, docker.clone());
    start(&mut h);
    h.key_press(egui::Key::Escape);
    settle(&mut h);
    h.state_mut().open_path(till.clone());
    settle(&mut h);
    let doc = h.state_mut().active_document_mut().unwrap();
    doc.buffer.set_caret(14, false);
    h.state_mut().run(CommandId::ToggleBreakpoint);
    h.state_mut().run(CommandId::StartDebugging);
    until(&mut h, "the source of the library", |wb| {
        let doc = wb.active_document().unwrap();
        doc.path.as_ref().is_some_and(|p| p.ends_with("json.py"))
    });
    settle(&mut h);
    h.get_by_label_contains("The program and its debugger run in the container");
    h.get_by_label_contains(&format!("container yes, {}", till.display()));
    // What the program holds stays as it is there.
    h.query_all_by_label_contains("/workspaces/shop/till.py")
        .next()
        .unwrap();
    let doc = h.state().active_document().unwrap();
    assert_eq!(doc.buffer.text(), "def loads(): ...\n");
    let brought = doc.path.clone().unwrap();
    assert_ne!(brought, library);
    h.state_mut().run(CommandId::StopDebugging);
    settle(&mut h);

    // A container without a debugger says how to have one.
    std::fs::write(&python, "#!/bin/sh\nexit 3\n").unwrap();
    std::fs::copy(&python, there.join("python")).unwrap();
    h.state_mut().open_path(till);
    settle(&mut h);
    h.state_mut().run(CommandId::StartDebugging);
    wait_for(&mut h, "python3 -m pip install debugpy");
    h.get_by_label_contains("debugpy is not in the container of the project");

    // The Node there too: that of this computer has nothing to say.
    let node = there.join("node");
    std::fs::write(
        &node,
        "#!/bin/sh\necho \"Node of there $IN_THE_CONTAINER\" >&2\nexit 3\n",
    )
    .unwrap();
    std::fs::set_permissions(&node, std::fs::Permissions::from_mode(0o755)).unwrap();
    h.state_mut().open_path(root.join("till.js"));
    settle(&mut h);
    h.state_mut().run(CommandId::StartDebugging);
    wait_for(&mut h, "Node of there yes");
    h.state_mut().run(CommandId::StopDebugging);
    drop(h);
    assert!(!brought.exists());
}
