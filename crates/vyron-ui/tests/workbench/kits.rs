//! The versions a project asks for, and its profile, seen before a task runs.

use crate::common::*;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use std::path::{Path, PathBuf};
use vyron_core::CommandId;
use vyron_ui::{Options, Workbench};

/// A project of these files, open and trusted.
fn opened(name: &str, files: &[(&str, &str)]) -> (Harness<'static, Workbench>, PathBuf) {
    // As VYRON writes it: Windows has a short name for the folder of its tests.
    let dir = temp(name).canonicalize().unwrap();
    for (path, text) in files {
        let path = dir.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    (h, dir)
}

fn shows(h: &Harness<'static, Workbench>, text: &str) -> bool {
    h.query_by_label_contains(text).is_some()
}

/// Waits for this text.
fn seen(h: &mut Harness<'static, Workbench>, text: &str) {
    let start = std::time::Instant::now();
    while !shows(h, text) {
        assert!(start.elapsed().as_secs() < 30, "no « {text} »");
        wait(h, 20);
    }
    settle(h);
}

/// A program of Rust that asks for this version.
fn cargo(version: &str) -> String {
    format!("[package]\nname = \"shop\"\nedition = \"2024\"\nrust-version = \"{version}\"\n")
}

fn titles(h: &Harness<'static, Workbench>) -> Vec<String> {
    h.state().terminals().0
}

#[test]
fn a_version_that_is_not_here_is_told_before_the_failure() {
    let main = ("src/main.rs", "fn main() {}\n");
    let (mut h, _) = opened("kits-missing", &[("Cargo.toml", &cargo("99.0")), main]);
    h.state_mut().run(CommandId::RunBuildTask);
    seen(&mut h, "The version asked for is not here");
    assert!(shows(
        &h,
        "Rust: this project asks for ≥ 99.0 (Cargo.toml)."
    ));
    assert!(shows(&h, "This computer has version 1."));
    // Nothing ran, and nothing does when it is closed.
    assert!(titles(&h).is_empty());
    h.get_by_label("Close").click();
    settle(&mut h);
    assert!(!shows(&h, "The version asked for is not here"));
    assert!(titles(&h).is_empty());

    // All the same: the next one is not asked about again.
    h.state_mut().run(CommandId::RunBuildTask);
    seen(&mut h, "Run anyway");
    h.get_by_label("Run anyway").click();
    settle(&mut h);
    assert_eq!(titles(&h), ["cargo: build"]);
    h.state_mut().run(CommandId::RunTestTask);
    settle(&mut h);
    assert_eq!(titles(&h), ["cargo: build", "cargo: test"]);
}

#[test]
fn a_version_that_is_here_starts_the_task_alone() {
    let main = ("src/main.rs", "fn main() {}\n");
    let (mut h, dir) = opened("kits-good", &[("Cargo.toml", &cargo("1.50")), main]);
    h.state_mut().run(CommandId::RunBuildTask);
    until(&mut h, "the task", |wb| !wb.terminals().0.is_empty());
    assert_eq!(titles(&h), ["cargo: build"]);
    assert!(!shows(&h, "Run anyway"));

    // The project asks for another one since: it is looked at again.
    std::fs::write(dir.join("Cargo.toml"), cargo("99.0")).unwrap();
    h.state_mut().run(CommandId::RunTestTask);
    seen(&mut h, "Run anyway");
    assert_eq!(titles(&h), ["cargo: build"]);
}

/// The tools that run something for the project ask the same question: told
/// no, they start nothing; told yes once, none asks again.
#[test]
fn the_tests_and_the_debugger_ask_too() {
    let main = ("src/main.rs", "fn main() {}\n");
    let (mut h, dir) = opened("kits-tools", &[("Cargo.toml", &cargo("99.0")), main]);
    let question = "The version asked for is not here";
    h.state_mut().run(CommandId::ShowTestRadar);
    settle(&mut h);
    h.get_by_label_contains("Run the tests").click();
    seen(&mut h, question);
    // Of the question, over the window of the tests.
    h.get_all_by_label("Close").last().unwrap().click();
    settle(&mut h);
    wait(&mut h, 200);
    assert!(!shows(&h, question) && shows(&h, "Run the tests"));
    h.key_press(egui::Key::Escape);
    settle(&mut h);

    h.state_mut().open_path(dir.join("src/main.rs"));
    settle(&mut h);
    h.state_mut().run(CommandId::StartDebugging);
    seen(&mut h, question);
    h.get_by_label("Run anyway").click();
    // It goes on to build it, and Cargo says the rest.
    seen(&mut h, "The build failed");
    // Accepted once: a task is not asked about again.
    h.state_mut().run(CommandId::RunBuildTask);
    until(&mut h, "the task", |wb| !wb.terminals().0.is_empty());
    assert!(!shows(&h, question));
}

#[test]
fn another_folder_forgets_the_task_that_waited() {
    let first = temp("kits-first");
    std::fs::write(first.join("Cargo.toml"), cargo("99.0")).unwrap();
    let second = temp("kits-second");
    let mut h = harness(
        Options::default(),
        vec![Some(first.clone()), Some(second.clone())],
    );
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().run(CommandId::RunBuildTask);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    wait(&mut h, 600);
    assert!(!shows(&h, "Run anyway"));
    assert!(titles(&h).is_empty());
}

#[test]
fn the_tools_of_the_project_and_its_profile() {
    let zig = "const std = @import(\"std\");\n";
    let files = [
        ("Cargo.toml", &*cargo("99.0")),
        ("src/main.rs", "fn main() {}\n"),
        ("site/package.json", "{\"engines\": {\"node\": \"<1\"}}"),
        ("tool/build.zig", zig),
    ];
    let (mut h, dir) = opened("kits-list", &files);
    h.state_mut().run(CommandId::ShowProjectTools);
    seen(&mut h, "Tools of the project");
    assert!(shows(&h, "asked for: ≥ 99.0 (Cargo.toml)"));
    let site = Path::new("site").join("package.json");
    assert!(shows(&h, &format!("asked for: <1 ({})", site.display())));

    // Chosen once, for this project.
    h.get_by_label_contains("Release: optimised").click();
    settle(&mut h);
    assert!(h.state().remembered().is_release(&dir));
    h.get_by_label("Close").click();
    settle(&mut h);
    h.get_by_label("Release");
    h.state_mut().run(CommandId::RunBuildTask);
    seen(&mut h, "Run anyway");
    h.get_by_label("Run anyway").click();
    settle(&mut h);
    assert_eq!(titles(&h), ["cargo: build · release"]);

    // Back in Debug, what is run again follows.
    h.state_mut().run(CommandId::ToggleReleaseProfile);
    settle(&mut h);
    assert!(!h.state().remembered().is_release(&dir));
    h.state_mut().run(CommandId::RerunLastTask);
    settle(&mut h);
    assert_eq!(titles(&h), ["cargo: build · release", "cargo: build"]);
}

#[test]
fn a_project_without_release_says_it() {
    let (mut h, dir) = opened("kits-none", &[("go.mod", "module shop\n")]);
    h.state_mut().run(CommandId::ToggleReleaseProfile);
    settle(&mut h);
    let said = h.state().message().map(|m| m.text.clone()).unwrap();
    assert!(said.contains("Release profile"), "{said}");
    assert!(!h.state().remembered().is_release(&dir));
}
