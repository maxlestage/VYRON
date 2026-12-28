//! The development container of a project: its terminals and its tasks run in
//! it. `docker` is made up: what runs "in the container" runs here, with
//! `IN_THE_CONTAINER=yes`.

use crate::common::*;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use vyron_core::CommandId;
use vyron_ui::{Options, Workbench};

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
    let options = Options {
        docker: Some(docker),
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
