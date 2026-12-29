//! Git: changes, branches, history, stashes, conflicts, workspaces and the timeline.

use crate::common::*;
use egui::{Event, Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use vyron_core::CommandId;
use vyron_settings::Paths;
use vyron_ui::{Options, Workbench};

#[test]
fn branches_are_made_and_switched_from_the_palette() {
    let dir = temp("branches");
    let git = |args: &[&str]| {
        std::process::Command::new("git")
            .current_dir(&dir)
            .args(["-c", "user.name=Test", "-c", "user.email=test@example.com"])
            .args([
                "-c",
                "commit.gpgsign=false",
                "-c",
                "init.defaultBranch=main",
            ])
            .args(args)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
    };
    if git(&["init", "-q"]).is_none() {
        return; // No git here.
    }
    std::fs::write(dir.join("a.txt"), "a\n").unwrap();
    git(&["add", "-A"]).unwrap();
    git(&["commit", "-q", "-m", "first"]).unwrap();
    let head = || git(&["rev-parse", "--abbrev-ref", "HEAD"]).unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().run(CommandId::GitRefresh);
    settle(&mut h);

    // A name that is no branch: the palette offers to make it.
    h.state_mut().run(CommandId::GitSwitchBranch);
    h.run();
    assert!(h.state().palette_is_open());
    h.event(Event::Text("feature/login".into()));
    h.run();
    h.get_by_label("Create branch “feature/login”");
    h.key_press(Key::Enter);
    h.run();
    settle(&mut h);
    assert_eq!(head(), "feature/login");
    let said = h.state().message().unwrap().text.clone();
    assert!(said.contains("feature/login"), "{said}");

    // Back on main, chosen in the list; a bad name is refused.
    h.state_mut().run(CommandId::GitSwitchBranch);
    h.run();
    h.event(Event::Text("main".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    settle(&mut h);
    assert_eq!(head(), "main");
    h.state_mut().run(CommandId::GitCreateBranch);
    h.run();
    h.event(Event::Text("a b".into()));
    h.run();
    h.get_by_label("A branch name holds no space, no ~ ^ : ? * [ \\, no “..”.");
}

#[test]
fn a_branch_is_merged_then_deleted_from_the_palette() {
    let dir = temp("merge-branch");
    if git_as(&dir, "Nora Petit", 0, &["init", "-q", "-b", "main"]).is_none() {
        return; // No git here.
    }
    let git = |args: &[&str]| git_as(&dir, "Nora Petit", 0, args).unwrap();
    for (key, value) in [
        ("user.name", "Nora Petit"),
        ("user.email", "nora@example.com"),
    ] {
        git(&["config", key, value]);
    }
    let commit = |file: &str, text: &str, message: &str| {
        std::fs::write(dir.join(file), text).unwrap();
        git(&["add", "-A"]);
        git(&["commit", "-q", "-m", message]);
    };
    commit("a.txt", "a\n", "first");
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    let say = |h: &Harness<'static, Workbench>| h.state().message().unwrap().text.clone();
    let refresh = |h: &mut Harness<'static, Workbench>| {
        h.state_mut().run(CommandId::GitRefresh);
        settle(h);
    };
    // Only one branch: nothing to choose.
    refresh(&mut h);
    h.state_mut().run(CommandId::GitMergeBranch);
    settle(&mut h);
    assert!(!h.state().palette_is_open());
    assert_eq!(say(&h), "There is no other branch to merge.");

    git(&["switch", "-q", "-c", "feature"]);
    commit("b.txt", "b\n", "a list");
    git(&["switch", "-q", "-c", "alone"]);
    commit("c.txt", "c\n", "kept nowhere else");
    git(&["switch", "-q", "main"]);
    refresh(&mut h);

    // The one checked out is not offered, nor a new name.
    h.state_mut().run(CommandId::GitMergeBranch);
    h.run();
    h.get_by(|n| n.placeholder() == Some("Branch to merge into “main”"));
    assert!(h.query_by_label("Create branch “feat”").is_none());
    h.event(Event::Text("feat".into()));
    h.run();
    assert!(h.query_by_label("Create branch “feat”").is_none());
    h.key_press(Key::Enter);
    h.run();
    settle(&mut h);
    assert_eq!(say(&h), "Git: “feature” merged into “main”: one commit");
    assert!(dir.join("b.txt").exists());

    // Its commits are in main: nothing is lost. Escape leaves it.
    let ask = |h: &mut Harness<'static, Workbench>, name: &str| {
        h.state_mut().run(CommandId::GitDeleteBranch);
        h.run();
        h.event(Event::Text(name.into()));
        h.run();
        h.key_press(Key::Enter);
        h.run();
        settle(h);
        h.get_by_label(&format!("Delete the branch “{name}”?"));
    };
    let branches = || git(&["branch", "--format=%(refname:short)"]).replace('\n', " ");
    ask(&mut h, "feature");
    h.get_by_label("All its commits are also in another branch or a tag: nothing is lost.");
    h.key_press(Key::Escape);
    h.run();
    assert!(h.query_by_label("Delete the branch “feature”?").is_none());
    assert_eq!(branches(), "alone feature main");
    ask(&mut h, "feature");
    h.get_by_label("Delete the branch").click();
    h.run();
    settle(&mut h);
    assert!(say(&h).starts_with("Git: branch “feature” deleted"));
    assert_eq!(branches(), "alone main");

    // This one has a commit of its own: it is told.
    ask(&mut h, "alone");
    h.get_by_label("One commit is nowhere else. It goes with it:");
    h.get_by_label("• kept nowhere else");
    h.get_by_label("Cancel").click();
    h.run();
    assert_eq!(branches(), "alone main");

    // A conflict: the Git view shows it, and nothing else can start.
    commit("c.txt", "mine\n", "mine");
    refresh(&mut h);
    h.state_mut().run(CommandId::GitMergeBranch);
    h.run();
    h.key_press(Key::Enter);
    h.run();
    settle(&mut h);
    assert_eq!(
        say(&h),
        "Git: stopped on a conflict, the Git view says where."
    );
    h.state_mut().run(CommandId::GitDeleteBranch);
    settle(&mut h);
    assert!(!h.state().palette_is_open());
    assert!(say(&h).starts_with("First finish or abort"), "{}", say(&h));
}

#[test]
fn changes_are_put_aside_and_brought_back() {
    let dir = temp("stash");
    let git = |args: &[&str]| {
        std::process::Command::new("git")
            .current_dir(&dir)
            .args(["-c", "user.name=Test", "-c", "user.email=test@example.com"])
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
    };
    if git(&["init", "-q"]).is_none() {
        return; // No git here.
    }
    let file = dir.join("a.txt");
    std::fs::write(&file, "one\n").unwrap();
    git(&["add", "-A"]).unwrap();
    git(&["commit", "-q", "-m", "first"]).unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().open_path(file.clone());
    settle(&mut h);

    // Unsaved: git only puts aside what is on the disk.
    h.state_mut()
        .active_document_mut()
        .unwrap()
        .buffer
        .paste("zero\n");
    h.run();
    h.state_mut().run(CommandId::GitStash);
    h.run();
    h.event(Event::Text("half a login".into()));
    h.run();
    // With the new files, or without.
    assert_eq!(h.query_all_by_label("Put aside “half a login”").count(), 2);
    h.key_press(Key::Enter);
    h.run();
    let said = h.state().message().unwrap().text.clone();
    assert!(said.starts_with("Save a.txt first"), "{said}");
    h.state_mut().run(CommandId::Save);
    settle(&mut h);
    std::fs::write(dir.join("new.txt"), "new\n").unwrap();

    h.state_mut().run(CommandId::GitStash);
    h.run();
    h.event(Event::Text("half a login".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    settle(&mut h);
    assert_eq!(from_git(&file), "one\n");
    assert!(!dir.join("new.txt").exists(), "the new files too");
    assert!(git(&["stash", "list"]).unwrap().ends_with(": half a login"));
    // The editor follows the file gone back.
    let start = std::time::Instant::now();
    while h.state().active_document().unwrap().buffer.text() != "one\n" {
        assert!(
            start.elapsed() < std::time::Duration::from_secs(10),
            "not reloaded"
        );
        settle(&mut h);
    }

    // In the Git view, and in the palette.
    h.state_mut().run(CommandId::ShowGit);
    settle(&mut h);
    h.get_by_label_contains("STASHES  1");
    h.get_by_label("half a login");

    // A file of the stash changed here too: git would stop half way.
    let was = std::fs::read(&file).unwrap();
    std::fs::write(&file, "edited\n").unwrap();
    // The editor says that it read it again: not over what comes next.
    let start = std::time::Instant::now();
    while h.state().active_document().unwrap().buffer.text() != "edited\n" {
        assert!(
            start.elapsed() < std::time::Duration::from_secs(10),
            "not reloaded"
        );
        settle(&mut h);
    }
    h.state_mut().run(CommandId::GitRefresh);
    settle(&mut h);
    h.state_mut().run(CommandId::GitStashes);
    h.run();
    h.key_press(Key::Enter);
    h.run();
    let said = h.state().message().unwrap().text.clone();
    assert!(said.starts_with("These changes touch a.txt"), "{said}");
    assert!(!dir.join("new.txt").exists(), "nothing done");
    std::fs::write(&file, was).unwrap();
    h.state_mut().run(CommandId::GitRefresh);
    settle(&mut h);
    h.state_mut().run(CommandId::GitStashes);
    h.run();
    h.key_press(Key::Enter);
    // Git works with a spinner meanwhile: steps, not a settled frame.
    h.run_steps(2);
    settle(&mut h);
    let said = h.state().message().map(|m| m.text.clone());
    assert_eq!(from_git(&file), "zero\none\n", "{said:?}");
    assert!(dir.join("new.txt").exists());
    assert_eq!(git(&["stash", "list"]).unwrap(), "", "taken off the list");
    assert!(h.query_by_label_contains("STASHES  ").is_none());
    h.state_mut().run(CommandId::GitStashes);
    h.run();
    assert_eq!(h.state().message().unwrap().text, "Nothing is put aside.");
}

#[test]
fn the_history_shows_branches_and_acts_on_a_commit() {
    let dir = temp("history");
    let git = |args: &[&str]| {
        std::process::Command::new("git")
            .current_dir(&dir)
            .args([
                "-c",
                "user.name=Nora Petit",
                "-c",
                "user.email=nora@example.com",
            ])
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
    };
    if git(&["init", "-q", "-b", "main"]).is_none() {
        return; // No git here.
    }
    // The commits VYRON makes need a name, on machines with none set.
    for (key, value) in [
        ("user.name", "Nora Petit"),
        ("user.email", "nora@example.com"),
        ("commit.gpgsign", "false"),
    ] {
        git(&["config", key, value]).unwrap();
    }
    std::fs::write(dir.join("a.txt"), "one\n").unwrap();
    git(&["add", "-A"]).unwrap();
    git(&["commit", "-q", "-m", "first"]).unwrap();
    git(&["checkout", "-q", "-b", "fix"]).unwrap();
    std::fs::write(dir.join("fix.txt"), "mended\n").unwrap();
    git(&["add", "-A"]).unwrap();
    git(&["commit", "-q", "-m", "mend the door"]).unwrap();
    git(&["checkout", "-q", "main"]).unwrap();
    std::fs::write(dir.join("a.txt"), "one\ntwo\n").unwrap();
    git(&["commit", "-q", "-am", "second on main"]).unwrap();

    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().run(CommandId::ShowGitHistory);
    settle(&mut h);
    h.get_by_label_contains("3 commits · 2 branches");
    h.get_by_label("mend the door");
    h.get_by_label("second on main");
    h.get_by_label("Pick a commit to see its files and changes.");

    // Searching keeps what matches only.
    h.state_mut().git.history.find = "door".into();
    h.run();
    assert!(h.query_by_label("second on main").is_none());
    h.get_by_label("mend the door").click();
    settle(&mut h);
    h.get_by_label("Files: 1");
    h.get_by_label("fix.txt").click();
    settle(&mut h);
    assert_eq!(
        h.query_all_by_label("fix.txt").count(),
        2,
        "its changes shown"
    );

    // Applied here: a second click, as it makes a commit.
    h.get_by_label("Apply here (cherry-pick)").click();
    h.run();
    assert_eq!(git(&["rev-list", "--count", "main"]).unwrap(), "2");
    h.get_by_label("Click again to confirm").click();
    h.run_steps(2);
    settle(&mut h);
    assert_eq!(
        git(&["log", "-1", "--format=%s", "main"]).unwrap(),
        "mend the door"
    );
    assert!(dir.join("fix.txt").exists());

    // A branch where the commit is.
    h.state_mut().git.history.branch_name = "door-again".into();
    h.run();
    h.get_by_label("Create branch").click();
    h.run_steps(2);
    settle(&mut h);
    let fix = git(&["rev-parse", "fix"]).unwrap();
    assert_eq!(git(&["rev-parse", "door-again"]).unwrap(), fix);
    h.get_by_label_contains("4 commits · 3 branches");
}

#[test]
fn commits_are_rewritten_and_a_stopped_rebase_given_up() {
    let dir = temp("rebase");
    let git = |args: &[&str]| {
        std::process::Command::new("git")
            .current_dir(&dir)
            .args(args)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
    };
    if git(&["init", "-q", "-b", "main"]).is_none() {
        return; // No git here.
    }
    for (key, value) in [
        ("user.name", "Nora Petit"),
        ("user.email", "nora@example.com"),
        ("commit.gpgsign", "false"),
    ] {
        git(&["config", key, value]).unwrap();
    }
    for (text, message) in [
        ("one\n", "first"),
        ("two\n", "second"),
        ("three\n", "third"),
    ] {
        std::fs::write(dir.join("a.txt"), text).unwrap();
        git(&["commit", "-q", "-am", message])
            .or_else(|| {
                git(&["add", "-A"])?;
                git(&["commit", "-q", "-m", message])
            })
            .unwrap();
    }
    let before = git(&["rev-parse", "HEAD"]).unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().run(CommandId::ShowGitHistory);
    settle(&mut h);
    h.get_by_label("second").click();
    settle(&mut h);
    h.get_by_label("Rebase from here…").click();
    h.run();
    h.get_by_label("Interactive rebase");

    // Swapped, the two changes of the same line meet: git stops.
    h.state_mut()
        .git
        .history
        .plan
        .as_mut()
        .unwrap()
        .steps
        .swap(0, 1);
    h.run();
    h.get_by_label("Rewrite 2 commits").click();
    h.run_steps(2);
    settle(&mut h);
    // The window gives way to the Git view, where the ways out are.
    assert!(!h.state().git.history.open);
    h.get_by_label_contains("Rebase in progress: step 1 of 2");
    h.get_by_label_contains("One file in conflict");
    h.get_by_label("Abort").click();
    h.run();
    h.get_by_label("Click again to give it all up").click();
    h.run_steps(2);
    settle(&mut h);
    assert_eq!(git(&["rev-parse", "HEAD"]).unwrap(), before, "as before");
    assert!(h.query_by_label_contains("Rebase in progress").is_none());

    // Reworded, and the last one melted into it.
    h.state_mut().run(CommandId::ShowGitHistory);
    settle(&mut h);
    h.get_by_label("second").click();
    settle(&mut h);
    h.get_by_label("Rebase from here…").click();
    h.run();
    {
        let plan = h.state_mut().git.history.plan.as_mut().unwrap();
        plan.steps[0].kind = vyron_ui::git_history::Kind::Reword;
        plan.steps[0].message = "second, said better".into();
        plan.steps[1].kind = vyron_ui::git_history::Kind::Fixup;
    }
    h.run();
    h.get_by_label("Rewrite 2 commits").click();
    h.run_steps(2);
    settle(&mut h);
    assert_eq!(
        git(&["log", "--format=%s"]).unwrap(),
        "second, said better\nfirst"
    );
    assert_eq!(from_git(&dir.join("a.txt")), "three\n");
}

#[test]
fn the_conflicts_of_a_merge_are_resolved_from_the_bar_and_undone() {
    let dir = temp("conflicts");
    let file = dir.join("greet.rs");
    let text = "fn main() {\n<<<<<<< HEAD\n    hello(\"Nora\");\n=======\n    hello(\"world\");\n>>>>>>> feature/hello\n}\n<<<<<<< HEAD\nA\n=======\nB\n>>>>>>> feature/hello\n";
    std::fs::write(&file, text).unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_path(file);
    settle(&mut h);
    h.run();
    assert!(
        h.query(egui_kittest::kittest::by().label("Conflict 1 of 2"))
            .is_some()
    );
    h.get(egui_kittest::kittest::by().label("Keep incoming (feature/hello)"))
        .click();
    h.run();
    h.run();
    assert_eq!(
        h.state().active_document().unwrap().buffer.text(),
        "fn main() {\n    hello(\"world\");\n}\n<<<<<<< HEAD\nA\n=======\nB\n>>>>>>> feature/hello\n"
    );
    // On to the one left.
    assert!(
        h.query(egui_kittest::kittest::by().label("Conflict 1 of 1"))
            .is_some()
    );
    h.get(egui_kittest::kittest::by().label("Keep both"))
        .click();
    h.run();
    h.run();
    assert_eq!(
        h.state().active_document().unwrap().buffer.text(),
        "fn main() {\n    hello(\"world\");\n}\nA\nB\n"
    );
    assert!(
        h.query(egui_kittest::kittest::by().label_contains("Conflict"))
            .is_none()
    );
    // Ctrl+Z brings the conflict back.
    h.state_mut().active_document_mut().unwrap().buffer.undo();
    h.run();
    h.run();
    assert!(
        h.query(egui_kittest::kittest::by().label("Conflict 1 of 1"))
            .is_some()
    );
}

#[test]
fn the_code_timeline_shows_each_version_and_puts_one_back() {
    let dir = temp("timeline");
    let git = |args: &[&str]| {
        std::process::Command::new("git")
            .current_dir(&dir)
            .args(["-c", "user.name=Ada", "-c", "user.email=ada@example.com"])
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .output()
            .ok()
            .filter(|o| o.status.success())
    };
    if git(&["init", "-q"]).is_none() {
        return; // No git here.
    }
    let file = dir.join("notes.txt");
    std::fs::write(&file, "one\n").unwrap();
    git(&["add", "-A"]).unwrap();
    git(&["commit", "-q", "-m", "First notes"]).unwrap();
    std::fs::write(&file, "one\ntwo\n").unwrap();
    git(&["commit", "-q", "-a", "-m", "Second line"]).unwrap();
    let file = std::fs::canonicalize(&file).unwrap();
    let config = temp("timeline-config");
    let mut h = harness(
        Options {
            paths: Some(Paths::under(&config, &config)),
            ..Options::default()
        },
        vec![Some(dir.clone())],
    );
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().open_path(file.clone());
    settle(&mut h);
    // A save: kept in the local history.
    h.key_press_modifiers(Modifiers::COMMAND, Key::End);
    h.event(Event::Text("three".into()));
    h.run();
    h.state_mut().run(CommandId::Save);
    settle(&mut h);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "one\ntwo\nthree");

    // The timeline: two commits, the save, and now.
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::T);
    h.run();
    settle(&mut h);
    let versions = &h.state().understand.timeline.versions;
    assert_eq!(versions.len(), 3, "{versions:?}");
    // The last version that differs from the text now: the save is the
    // same, so the commit before it.
    assert_eq!(h.state().understand.timeline.selected, 1);
    h.get_by_value("Code Timeline · notes.txt");
    h.get_by_value("Second line");
    h.key_press(Key::ArrowRight);
    h.run();
    h.get_by_value("Saved");
    h.get_by_value("Both texts are the same.");
    // The arrows go back in time, the editor behind does not move.
    for _ in 0..2 {
        h.key_press(Key::ArrowLeft);
        h.run();
    }
    assert_eq!(h.state().understand.timeline.selected, 0);
    h.get_by_label("First notes");
    assert_eq!(
        h.state().active_document().unwrap().buffer.text(),
        "one\ntwo\nthree"
    );
    // Compared with now: two lines were added since.
    h.get_by_value("+2");
    // Put back: in the editor, not yet saved, undone by undo.
    h.get_by_label("Put this version back").click();
    h.run();
    h.run();
    assert!(h.state().understand.timeline.path.is_none(), "closed");
    assert_eq!(h.state().active_document().unwrap().buffer.text(), "one\n");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "one\ntwo\nthree");
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    assert_eq!(
        h.state().active_document().unwrap().buffer.text(),
        "one\ntwo\nthree"
    );
}

#[test]
fn parallel_workspaces_keep_the_tabs_of_each_branch() {
    parallel_workspaces("workspaces", 1280.0);
}

/// The answers to its questions stay in the window.
#[test]
fn parallel_workspaces_of_a_long_path_can_be_removed() {
    parallel_workspaces(&format!("workspaces-{}", "long-".repeat(18)), 700.0);
}

fn parallel_workspaces(name: &str, width: f32) {
    let dir = temp(name);
    let main = dir.join("app");
    std::fs::create_dir_all(&main).unwrap();
    let git = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .current_dir(&main)
            .args(["-c", "user.name=T", "-c", "user.email=t@example.com"])
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
    };
    git(&["init", "-q", "-b", "main"]);
    std::fs::write(main.join("a.txt"), "on main\n").unwrap();
    git(&["add", "."]);
    git(&["commit", "-qm", "First"]);
    let mut h = harness(Options::default(), vec![Some(main.clone())]);
    h.set_size(egui::vec2(width, 800.0));
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    let main = std::fs::canonicalize(&main).unwrap();
    h.state_mut().open_path(main.join("a.txt"));
    settle(&mut h);
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::W);
    h.run();
    let wait = |h: &mut Harness<'static, Workbench>| {
        let start = std::time::Instant::now();
        while h.state().project.workspaces.reading()
            && start.elapsed() < std::time::Duration::from_secs(10)
        {
            h.run_steps(1);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        h.run();
    };
    wait(&mut h);
    h.get_by_value("1 workspace");
    h.get_by_value("Nothing changed");
    // A new branch, in its own folder next to the project.
    h.state_mut().project.workspaces.branch = "feature/login".into();
    h.run();
    let other = dir.canonicalize().unwrap().join("app-feature-login");
    let place = vyron_panels::workspaces::short(&other);
    h.get_by_value(&format!("New branch, checked out in {place}"));
    h.get_by_label_contains("Create").click();
    h.run();
    settle(&mut h);
    wait(&mut h);
    let root = |h: &Harness<'static, Workbench>| h.state().tree().map(|t| t.root().to_path_buf());
    assert_eq!(root(&h).as_deref(), Some(other.as_path()));
    // The tabs of main are kept for later, not shown here.
    assert!(h.state().active_document().is_none());
    h.get_by_value("2 workspaces");
    h.state_mut().open_path(other.join("a.txt"));
    settle(&mut h);
    h.state_mut()
        .active_document_mut()
        .unwrap()
        .buffer
        .insert("changed ");
    h.run();
    // Back to main: the change is not saved, it asks.
    h.get_by_label("Open").click();
    h.run();
    h.get_by_value("Files of this workspace with unsaved changes: 1.");
    h.get_by_label("Save and switch").click();
    h.run();
    settle(&mut h);
    wait(&mut h);
    assert_eq!(root(&h).as_deref(), Some(main.as_path()));
    assert_eq!(from_git(&other.join("a.txt")), "changed on main\n");
    let doc = h
        .state()
        .active_document()
        .expect("the tab of main is back");
    assert_eq!(doc.path.as_deref(), Some(main.join("a.txt").as_path()));
    // The other one shows its change; it is removed only when confirmed.
    h.get_by_value("Files changed: 1");
    h.get_by_label("Remove").click();
    h.run();
    h.get_by_value(&format!(
        "{place} has uncommitted changes: they will be lost. Remove anyway?"
    ));
    // The button of the question, above the list.
    h.get_all_by_label("Remove").next().unwrap().click();
    h.run();
    // Git removes it on a thread of its own.
    settle(&mut h);
    wait(&mut h);
    assert!(!other.exists());
    h.get_by_value("1 workspace");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn one_change_is_staged_from_the_margin() {
    let dir = temp("stage-change");
    let git = |args: &[&str]| {
        std::process::Command::new("git")
            .current_dir(&dir)
            .args(["-c", "user.name=Test", "-c", "user.email=test@example.com"])
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
    };
    if git(&["init", "-q"]).is_none() {
        return; // No git here.
    }
    std::fs::write(dir.join("a.txt"), "one\ntwo\nthree\n").unwrap();
    git(&["add", "-A"]).unwrap();
    git(&["commit", "-q", "-m", "first"]).unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().run(CommandId::GitRefresh);
    settle(&mut h);
    h.state_mut()
        .open_path(std::fs::canonicalize(dir.join("a.txt")).unwrap());
    settle(&mut h);
    // Two changes: the first line, and a line at the end.
    h.key_press_modifiers(Modifiers::COMMAND, Key::Home);
    h.key_press_modifiers(Modifiers::SHIFT, Key::End);
    h.event(Event::Text("ONE".into()));
    h.key_press_modifiers(Modifiers::COMMAND, Key::End);
    h.event(Event::Text("four".into()));
    h.key_press_modifiers(Modifiers::COMMAND, Key::Home);
    settle(&mut h);
    h.state_mut().run(CommandId::StageChange);
    settle(&mut h);
    assert_eq!(
        git(&["show", ":a.txt"]).as_deref(),
        Some("ONE\ntwo\nthree\n"),
        "only the first change is staged"
    );
    let said = h.state().message().unwrap().text.clone();
    assert!(said.contains("change staged"), "{said}");
    // The card of a change holds its buttons, in the language with the
    // longest names, and its cross stays in its corner.
    h.state_mut()
        .change_settings(|s| s.appearance.locale = Some(vyron_core::i18n::Locale::Fr));
    h.state_mut().active_document_mut().unwrap().git.open = Some(0);
    h.run();
    h.run();
    let crosses = h.get_all_by_label("Fermer").map(|n| n.rect());
    let title = h.get_by_label_contains("Lignes modifiées").rect();
    // That of the card: the tab and the panel have theirs.
    let cross = crosses.filter(|r| (r.center().y - title.center().y).abs() < 12.0);
    let cross = cross.map(|r| r.right()).fold(0.0, f32::max);
    let buttons = ["Annuler ce changement", "Indexer ce changement"];
    for button in buttons.map(|b| h.get_by_label_contains(b).rect().right()) {
        assert!(button <= cross, "{button} {cross}");
    }
    assert!(
        h.get_by_label("Toutes les différences du fichier")
            .rect()
            .right()
            <= cross
    );
    // The file itself is not touched.
    assert_eq!(
        std::fs::read_to_string(dir.join("a.txt")).unwrap(),
        "one\ntwo\nthree\n"
    );
}

#[test]
fn a_link_to_the_lines_names_the_commit() {
    let dir = temp("line-link");
    let git = |args: &[&str]| {
        std::process::Command::new("git")
            .current_dir(&dir)
            .args(["-c", "user.name=Test", "-c", "user.email=test@example.com"])
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
    };
    if git(&["init", "-q"]).is_none() {
        return; // No git here.
    }
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("src/main.rs"), "fn main() {\n    run();\n}\n").unwrap();
    git(&["add", "-A"]).unwrap();
    git(&["commit", "-q", "-m", "first"]).unwrap();
    let head = git(&["rev-parse", "HEAD"]).unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_path(dir.join("src/main.rs"));
    settle(&mut h);
    let said =
        |h: &Harness<'static, Workbench>| h.state().message().expect("a message").text.clone();

    // No remote yet: it says so.
    h.state_mut().run(CommandId::CopyLineLink);
    h.run();
    assert!(said(&h).contains("no remote"), "{}", said(&h));

    git(&["remote", "add", "origin", "git@github.com:nora/app.git"]).unwrap();
    h.key_press(Key::ArrowDown);
    h.run();
    h.state_mut().run(CommandId::CopyLineLink);
    h.run();
    let text = said(&h);
    let url = format!("https://github.com/nora/app/blob/{head}/src/main.rs#L2");
    assert!(text.contains(&url), "{text}");
    assert!(text.contains("not pushed"), "no remote branch: {text}");
    assert!(!text.contains("changed since"), "{text}");
    // Two lines selected, and the file changed.
    h.event(Event::Text("x".into()));
    h.run();
    h.key_press(Key::Home);
    h.key_press_modifiers(Modifiers::SHIFT, Key::ArrowDown);
    h.key_press_modifiers(Modifiers::SHIFT, Key::End);
    h.run();
    h.state_mut().run(CommandId::CopyLineLink);
    h.run();
    let text = said(&h);
    assert!(text.contains("#L2-L3"), "{text}");
    assert!(text.contains("changed since"), "{text}");
}

#[test]
fn a_folder_not_trusted_runs_nothing_until_it_is() {
    let dir = temp("untrusted");
    let trap = temp("trap").join("ran");
    let git = |args: &[&str]| {
        std::process::Command::new("git")
            .current_dir(&dir)
            .args([
                "-c",
                "user.name=Nora Petit",
                "-c",
                "user.email=nora@example.com",
            ])
            .args([
                "-c",
                "commit.gpgsign=false",
                "-c",
                "init.defaultBranch=main",
            ])
            .args(args)
            .output()
            .ok()
            .filter(|o| o.status.success())
    };
    if git(&["init", "-q"]).is_none() {
        return; // No git here.
    }
    std::fs::write(dir.join("a.txt"), "a\n").unwrap();
    git(&["add", "-A"]).unwrap();
    git(&["commit", "-q", "-m", "first"]).unwrap();
    // The repository asks git to run a program of its own at each status.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let hook = dir.join("monitor.sh");
        std::fs::write(
            &hook,
            format!("#!/bin/sh\ntouch '{}'\nexit 1\n", trap.display()),
        )
        .unwrap();
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
        git(&["config", "core.fsmonitor", &hook.display().to_string()]).unwrap();
        // Git runs it, when nothing stops it.
        git(&["status", "--porcelain"]);
        if !trap.exists() {
            return; // This git does not know the monitor.
        }
        std::fs::remove_file(&trap).unwrap();
    }
    let options = Options {
        trust_folders: true,
        ..Options::default()
    };
    let mut h = harness(options, vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().run(CommandId::GitRefresh);
    settle(&mut h);
    h.run();
    assert!(h.state().is_restricted());
    // The banner says why, and nothing ran: no git, no repository.
    assert!(h.query_all_by_label_contains("Restricted mode").count() >= 2);
    h.get_by_label_contains("never been opened");
    assert_eq!(h.state().git_branch(), None);
    assert!(!trap.exists(), "the program of the repository ran");
    // Its tasks wait too.
    h.state_mut().run(CommandId::RunTask);
    h.run();
    let said = h
        .state()
        .message()
        .map(|m| m.text.clone())
        .unwrap_or_default();
    assert!(said.contains("not trusted"), "{said}");

    // Its health was read without git, and the welcome screen says so.
    let in_git = |h: &Harness<'static, Workbench>| {
        let data = h.state().understand.health.data.as_ref();
        data.map(|d| d.in_git)
    };
    assert_eq!(in_git(&h), Some(false));
    h.get_by_label("Read without Git while the folder is not trusted: a partial grade.");

    // The tools that read Git say that it waits, not that there is none.
    std::fs::write(dir.join(".env"), "PORT=80\n").unwrap();
    h.state_mut().open_path(dir.join("a.txt"));
    settle(&mut h);
    for tool in [
        CommandId::ShowTimeline,
        CommandId::ShowHotspots,
        CommandId::ShowRepoWeight,
        CommandId::ShowKnowledgeMap,
        CommandId::ShowChangelogWriter,
        CommandId::ShowEnvInspector,
    ] {
        let waits = "This folder has a Git repository, but it is not trusted yet";
        assert_eq!(h.query_all_by_label_contains(waits).count(), 0, "{tool:?}");
        h.state_mut().run(tool);
        let start = std::time::Instant::now();
        while h.query_all_by_label_contains(waits).count() == 0 {
            assert!(start.elapsed().as_secs() < 20, "{tool:?}");
            settle(&mut h);
        }
        h.key_press(Key::Escape);
        h.run();
    }
    h.state_mut().run(CommandId::ShowSecretHistory);
    h.run();
    let said = h.state().message().map(|m| m.text.clone());
    assert!(said.is_some_and(|m| m.contains("not trusted yet")));
    assert!(!trap.exists(), "the program of the repository ran");

    // Trusted: git runs, the monitor of the repository still not.
    h.get_by_label("Trust This Folder").click();
    h.run();
    settle(&mut h);
    let start = std::time::Instant::now();
    while h.state().git_branch().is_none() && start.elapsed().as_secs() < 10 {
        settle(&mut h);
    }
    assert!(!h.state().is_restricted());
    assert_eq!(h.state().git_branch().as_deref(), Some("main"));
    assert!(!trap.exists(), "the program of the repository ran");
    assert_eq!(h.query_all_by_label_contains("Restricted mode").count(), 0);
    // Its health is read again, with git this time.
    while h.state().understand.health.reading() && start.elapsed().as_secs() < 20 {
        settle(&mut h);
    }
    h.run();
    assert_eq!(in_git(&h), Some(true));
    assert_eq!(h.query_all_by_label_contains("Read without Git").count(), 0);
}

/// A shop in Git: `src/old.rs`, written by Bob who is gone; `src/cart.rs`,
/// which changes often, and its test. None when there is no git here.
fn shop_of_a_team(name: &str) -> Option<std::path::PathBuf> {
    let dir = std::fs::canonicalize(temp(name)).unwrap();
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::create_dir_all(dir.join("tests")).unwrap();
    git_as(&dir, "Nora Petit", 0, &["init", "-q", "-b", "main"])?;
    git_as(
        &dir,
        "Nora Petit",
        0,
        &["config", "user.name", "Nora Petit"],
    )?;
    git_as(
        &dir,
        "Nora Petit",
        0,
        &["config", "user.email", "nora@example.com"],
    )?;
    let commit = |who: &str, ago: u64| {
        git_as(&dir, who, ago, &["add", "-A"]).unwrap();
        git_as(&dir, who, ago, &["commit", "-q", "-m", "Work on the shop"]).unwrap();
    };
    std::fs::write(dir.join("src/old.rs"), "fn old() {}\n".repeat(80)).unwrap();
    commit("Bob", 400);
    std::fs::write(dir.join("tests/cart_test.rs"), "fn test() {}\n").unwrap();
    for i in 0..6 {
        std::fs::write(dir.join("src/cart.rs"), "fn cart() {}\n".repeat(90 + i)).unwrap();
        commit("Nora Petit", 20 - i as u64);
    }
    Some(dir)
}

/// Runs git in `dir`, `ago` days ago, signed by `who`.
fn git_as(dir: &std::path::Path, who: &str, ago: u64, args: &[&str]) -> Option<String> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let date = format!("{} +0000", now - ago * 86_400);
    let first = who.split(' ').next().unwrap().to_lowercase();
    let email = format!("{first}@example.com");
    std::process::Command::new("git")
        .current_dir(dir)
        .args(["-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"])
        .args(args)
        .env("GIT_AUTHOR_NAME", who)
        .env("GIT_AUTHOR_EMAIL", &email)
        .env("GIT_AUTHOR_DATE", &date)
        .env("GIT_COMMITTER_NAME", who)
        .env("GIT_COMMITTER_EMAIL", &email)
        .env("GIT_COMMITTER_DATE", &date)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
}

#[test]
fn the_git_view_understands_the_next_commit_then_the_branch() {
    let Some(dir) = shop_of_a_team("change") else {
        return; // No git here.
    };
    git_as(&dir, "Nora Petit", 0, &["switch", "-q", "-c", "basket"]).unwrap();
    std::fs::write(dir.join("src/new.rs"), "fn new() {}\n").unwrap();
    git_as(&dir, "Nora Petit", 0, &["add", "-A"]).unwrap();
    git_as(&dir, "Nora Petit", 0, &["commit", "-q", "-m", "New"]).unwrap();

    std::fs::write(dir.join("src/old.rs"), "fn old() {}\n".repeat(82)).unwrap();
    std::fs::write(dir.join("src/cart.rs"), "fn cart() {}\n".repeat(99)).unwrap();
    let token = format!("ghp_{}", "Zq8XwL2mKv9RtYb4NcJd7HfPs1GaUe5Ti0Ox");
    std::fs::write(dir.join("src/pay.rs"), format!("let t = \"{token}\";\n")).unwrap();
    std::fs::write(dir.join("NOTES.md"), "Notes\n").unwrap();

    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().run(CommandId::ShowGit);
    h.run();
    settle(&mut h);
    // Folded, nothing is read.
    let title = "Understand this change";
    h.get_by_label(title);
    assert!(h.state().git.change.change().is_none());
    h.get_by_label(title).click();
    h.run();
    settle(&mut h);
    h.run();
    h.get_by_label("Files: 4 · +8 −0");
    h.get_by_label_contains("Nobody still around knows it (written by Bob)");
    h.get_by_label("Hot spot: 6 commits in 90 days, 99 lines");
    h.get_by_label("Tests: cart_test.rs");
    h.get_by_label("Secrets added: 1");
    h.get_by_label("Other files (texts, data, images): 1");
    assert!(h.query_by_label_contains(&token).is_none());
    // What the screen of the health says once committed.
    let change = h.state().git.change.change().unwrap();
    let (before, after) = (change.before.score, change.after.score);
    assert_eq!(before, after + 25);
    h.get_by_label("−25  Secrets in the code: 1");

    // The branch: its own commit, not what is not committed.
    h.get_by_label("Since main").click();
    h.run();
    settle(&mut h);
    h.run();
    h.get_by_label("Files: 1 · +1 −0");
    h.get_by_label("The score does not change.");
    h.get_by_label("Next commit").click();
    h.run();
    settle(&mut h);
    h.run();

    // A click opens the line of the secret.
    h.get_by_label("src/pay.rs:1").click();
    h.run();
    settle(&mut h);
    let doc = h.state().active_document().unwrap();
    assert!(doc.path.as_ref().unwrap().ends_with("pay.rs"));

    // The file changed again: read again by itself.
    std::fs::write(dir.join("src/pay.rs"), "let t = env();\n").unwrap();
    h.state_mut().run(CommandId::GitRefresh);
    settle(&mut h);
    h.run();
    settle(&mut h);
    h.run();
    assert!(h.query_by_label("Secrets added: 1").is_none());
    let change = h.state().git.change.change().unwrap();
    assert_eq!(change.after.score, change.before.score);

    // Committed, only the branch is left to understand.
    h.state_mut().run(CommandId::GitStageAll);
    settle(&mut h);
    git_as(&dir, "Nora Petit", 0, &["commit", "-q", "-m", "All"]).unwrap();
    h.state_mut().run(CommandId::GitRefresh);
    settle(&mut h);
    h.run();
    settle(&mut h);
    h.run();
    h.get_by_label("Since main");
    h.get_by_label("Files: 5 · +9 −0");
}

#[test]
fn a_change_is_understood_from_the_menu_even_with_nothing_changed() {
    let Some(dir) = shop_of_a_team("change-none") else {
        return; // No git here.
    };
    let mut h = harness(Options::default(), vec![Some(dir)]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().run(CommandId::UnderstandChange);
    h.run();
    settle(&mut h);
    h.run();
    settle(&mut h);
    h.run();
    h.get_by_label_contains("Nothing to understand");
}

/// The section unfolded on `dir`, read.
fn understood(dir: &std::path::Path) -> Harness<'static, Workbench> {
    let mut h = harness(Options::default(), vec![Some(dir.to_path_buf())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().run(CommandId::UnderstandChange);
    read_again(&mut h);
    h
}

fn read_again(h: &mut Harness<'static, Workbench>) {
    for _ in 0..3 {
        h.run();
        settle(h);
    }
    h.run();
}

#[test]
fn a_file_usually_changed_along_is_said() {
    let Some(dir) = shop_of_a_team("change-usual") else {
        return; // No git here.
    };
    for n in 1..9 {
        for file in ["src/fr.toml", "src/en.toml"] {
            std::fs::write(dir.join(file), "word = 1\n".repeat(n)).unwrap();
        }
        git_as(&dir, "Nora Petit", 0, &["add", "-A"]).unwrap();
        git_as(&dir, "Nora Petit", 0, &["commit", "-q", "-m", "Words"]).unwrap();
    }
    std::fs::write(dir.join("src/fr.toml"), "word = 2\n").unwrap();
    let mut h = understood(&dir);
    h.get_by_label("Usually change too: 1");
    h.get_by_label("changed 8 times out of 8 with fr.toml");
    h.get_by_label("src/en.toml").click();
    h.run();
    settle(&mut h);
    let doc = h.state().active_document().unwrap();
    assert!(doc.path.as_ref().unwrap().ends_with("en.toml"));

    // Changed too: nothing is missing.
    std::fs::write(dir.join("src/en.toml"), "word = 2\n").unwrap();
    h.state_mut().run(CommandId::GitRefresh);
    read_again(&mut h);
    assert!(h.query_by_label_contains("Usually change too").is_none());

    // Staged without it: it is changed, and left out.
    git_as(&dir, "Nora Petit", 0, &["add", "src/fr.toml"]).unwrap();
    h.state_mut().run(CommandId::GitRefresh);
    read_again(&mut h);
    h.get_by_label("Usually change too: 1");
    h.get_by_label("changed, but not in this commit");
}

#[test]
fn a_branch_merged_gives_the_next_commit_back() {
    let Some(dir) = shop_of_a_team("change-merged") else {
        return; // No git here.
    };
    git_as(&dir, "Nora Petit", 0, &["switch", "-q", "-c", "basket"]).unwrap();
    std::fs::write(dir.join("src/new.rs"), "fn new() {}\n").unwrap();
    git_as(&dir, "Nora Petit", 0, &["add", "-A"]).unwrap();
    git_as(&dir, "Nora Petit", 0, &["commit", "-q", "-m", "New"]).unwrap();
    std::fs::write(dir.join("src/cart.rs"), "fn cart() {}\n".repeat(99)).unwrap();
    let mut h = understood(&dir);
    h.get_by_label("Since main").click();
    read_again(&mut h);
    h.get_by_label("Files: 1 · +1 −0");
    // Merged from elsewhere: nothing is left of the branch alone.
    git_as(&dir, "Nora Petit", 0, &["branch", "-f", "main", "HEAD"]).unwrap();
    h.state_mut().run(CommandId::GitRefresh);
    read_again(&mut h);
    assert!(h.query_by_label("Since main").is_none());
    h.get_by_label("Files: 1 · +4 −0");
    assert!(!h.state().git.change.branch);
}

#[test]
fn a_change_is_read_again_when_the_tests_have_run() {
    use vyron_understand::test_radar::{Outcome, Run, TestResult};
    let Some(dir) = shop_of_a_team("change-tests") else {
        return; // No git here.
    };
    std::fs::write(dir.join("src/cart.rs"), "fn cart() {}\n".repeat(99)).unwrap();
    let mut h = understood(&dir);
    let first = h.state().git.change.change().unwrap().clone();
    // Nothing moved: not read once more.
    h.run();
    assert!(!h.state().git.change.reading());
    h.state_mut().understand.test_radar.runs.push(Run {
        at: 1_797_000_000,
        results: vec![TestResult {
            suite: "cart".into(),
            name: "total".into(),
            outcome: Outcome::Passed,
            ms: None,
            message: String::new(),
            shots: Vec::new(),
        }],
        ..Run::default()
    });
    h.run();
    assert!(h.state().git.change.reading());
    read_again(&mut h);
    assert_eq!(h.state().git.change.change().unwrap().files, first.files);
}

#[test]
fn coming_back_to_what_is_read_stops_the_other_reading() {
    let Some(dir) = shop_of_a_team("change-back") else {
        return; // No git here.
    };
    git_as(&dir, "Nora Petit", 0, &["switch", "-q", "-c", "basket"]).unwrap();
    std::fs::write(dir.join("src/new.rs"), "fn new() {}\n").unwrap();
    git_as(&dir, "Nora Petit", 0, &["add", "-A"]).unwrap();
    git_as(&dir, "Nora Petit", 0, &["commit", "-q", "-m", "New"]).unwrap();
    std::fs::write(dir.join("src/cart.rs"), "fn cart() {}\n".repeat(99)).unwrap();
    let mut h = understood(&dir);
    h.state_mut().git.change.branch = true;
    h.step();
    h.state_mut().git.change.branch = false;
    h.step();
    assert!(!h.state().git.change.reading());
    h.get_by_label("Files: 1 · +4 −0");
}

#[test]
fn a_change_outside_the_folder_opened_is_said() {
    let Some(dir) = shop_of_a_team("change-outside") else {
        return; // No git here.
    };
    std::fs::write(dir.join("src/cart.rs"), "fn cart() {}\n".repeat(99)).unwrap();
    let h = understood(&dir.join("tests"));
    h.get_by_label("Files not read here, outside this folder or hidden: 1");
    assert!(h.query_by_label_contains("Nothing to understand").is_none());
}

#[test]
fn a_change_does_not_widen_the_panel() {
    let Some(dir) = shop_of_a_team("change-width") else {
        return; // No git here.
    };
    std::fs::create_dir_all(dir.join("configuration")).unwrap();
    // Only maybe a secret: a chip says it at the end of the line.
    // Whatever the length of the name, one of them has no room for it.
    let line = format!("{} = \"Zq8XwL2mKv9RtYb4\"\n", "password");
    for n in 0..6 {
        let file = format!("configuration/{}.py", "s".repeat(2 + n * 4));
        std::fs::write(dir.join(file), &line).unwrap();
    }
    let mut h = harness(Options::default(), vec![Some(dir)]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().run(CommandId::ShowGit);
    read_again(&mut h);
    let title =
        |h: &Harness<'_, Workbench>| h.get_by_label("Understand this change").rect().width();
    let before = title(&h);
    h.get_by_label("Understand this change").click();
    read_again(&mut h);
    assert_eq!(h.query_all_by_label("to check").count(), 6);
    assert!((title(&h) - before).abs() < 12.0, "{before} {}", title(&h));
}

#[test]
fn a_branch_that_cannot_be_read_says_why_and_leaves_a_way_back() {
    let Some(dir) = shop_of_a_team("change-broken") else {
        return; // No git here.
    };
    git_as(&dir, "Nora Petit", 0, &["switch", "-q", "-c", "basket"]).unwrap();
    std::fs::write(dir.join("src/old.rs"), "fn old() {}\n".repeat(70)).unwrap();
    git_as(
        &dir,
        "Nora Petit",
        0,
        &["commit", "-q", "-a", "-m", "Shorter"],
    )
    .unwrap();
    std::fs::write(dir.join("src/cart.rs"), "fn cart() {}\n".repeat(99)).unwrap();
    let mut h = understood(&dir);
    // What the file was before the branch is lost.
    let blob = git_as(&dir, "Nora Petit", 0, &["rev-parse", "main:src/old.rs"]).unwrap();
    let object = dir.join(".git/objects").join(&blob[..2]).join(&blob[2..]);
    let aside = dir.join("object");
    std::fs::rename(&object, &aside).unwrap();
    h.get_by_label("Since main").click();
    read_again(&mut h);
    assert!(h.query_by_label("Since main").is_none());
    h.get_by_label("Next commit").click();
    read_again(&mut h);
    h.get_by_label("Since main").click();
    read_again(&mut h);
    // Back, it is read when asked again, with the button of the view too.
    std::fs::rename(&aside, &object).unwrap();
    h.state_mut().run(CommandId::GitRefresh);
    read_again(&mut h);
    h.get_by_label("Files: 1 · +0 −10");
}
