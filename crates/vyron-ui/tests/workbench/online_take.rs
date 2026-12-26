//! Bringing in what others changed in an online project, as a person would:
//! from a refusal to the publication, the conflicts, going back, and what an
//! open document holds meanwhile.

use super::online::{Bench, Window, click, close, drawn, message, press, publish, sees, write};
use crate::common::*;
use egui_kittest::kittest::{NodeT, Queryable, by};
use std::path::Path;
use vyron_core::CommandId;
use vyron_filesystem::{By, Changes};
use vyron_git::online::{Access, Copy, Look, Sides};

const LIB: &str = "src/lib.rs";

fn run(h: &mut Window, command: CommandId) {
    h.state_mut().run(command);
    h.run_steps(2);
    settle(h);
}

fn read(bench: &Bench, file: &str) -> String {
    std::fs::read_to_string(bench.folder().join(file)).unwrap()
}

/// A colleague publishes `text` as the file, on `main`.
fn theirs(bench: &Bench, file: &str, text: &str) {
    bench
        .host
        .change("Theirs", &[(file, Some(text.as_bytes()))]);
}

/// The text of the document in front.
fn shown(h: &Window) -> String {
    h.state().active_document().unwrap().buffer.text()
}

/// A window with the first line changed here and online.
fn torn(bench: &Bench) -> Window {
    let mut h = bench.opened();
    bench.change(&mut h, "// Nora\n");
    theirs(bench, LIB, "// Theirs\npub fn one() {}\n");
    run(&mut h, CommandId::GitPull);
    assert!(sees(&h, "To settle: 1"), "{}", message(&h));
    h
}

/// A bringing in cut after its journal and a file were written, the window
/// being closed: `more` is done before it opens again.
fn cut(bench: &Bench, more: impl FnOnce(&Path)) -> Window {
    let mut h = bench.opened();
    bench.change(&mut h, "// Nora\n");
    let new: Option<&[u8]> = Some(b"theirs\n");
    bench
        .host
        .change("Theirs", &[("a.txt", new), ("b.txt", new)]);
    let folder = bench.folder();
    drop(h);
    let mut copy = Copy::resume(folder.parent().unwrap()).unwrap();
    let on = &mut |_| true;
    let Look::New(new) = copy.look(None, &Access::Own, on).unwrap() else {
        panic!("nothing new");
    };
    let sides = Sides {
        mine: "mine".into(),
        before: "before".into(),
        online: "online".into(),
    };
    copy.cut_after(5);
    assert!(copy.take(new, &sides, on).is_err());
    assert!(copy.halfway().is_some());
    drop(copy);
    more(&folder);
    bench.again()
}

#[test]
fn nothing_new_is_said() {
    let bench = Bench::new("latest");
    let mut h = bench.opened();
    // From the Git view, in a project that is not trusted.
    run(&mut h, CommandId::ShowGit);
    click(&mut h, "Bring in what changed online");
    assert!(
        sees(&h, "You already have the latest version."),
        "{}",
        message(&h)
    );
    close(&mut h);
    assert!(!sees(&h, "You already have"));
}

#[test]
fn from_the_refusal_to_the_publication_in_the_same_window() {
    let bench = Bench::new("refusal");
    let mut h = bench.opened();
    bench.change(&mut h, "// Nora\n");
    theirs(&bench, "other.txt", "theirs\n");
    publish(&mut h);
    write(&mut h, "What did you change?", "Mine");
    h.get_by_label("On the branch main").click();
    h.run();
    click(&mut h, "Check before publishing");
    click(&mut h, "Publish 1 file to app, branch main");
    assert!(sees(&h, "Someone changed the branch main"));
    click(&mut h, "Bring these changes in");
    assert!(
        sees(&h, "The online changes are here, with yours."),
        "{}",
        message(&h)
    );
    assert!(sees(&h, "Files changed here: 1"));
    assert_eq!(read(&bench, "other.txt"), "theirs\n");
    assert!(read(&bench, LIB).starts_with("// Nora\n"));
    click(&mut h, "Go on to publish");
    // What was chosen and written is still there.
    click(&mut h, "Check before publishing");
    click(&mut h, "Publish 1 file to app, branch main");
    assert!(sees(&h, "Published on the branch main."), "{}", message(&h));
    let log = bench.host.says(&["log", "--format=%s", "main"]);
    assert_eq!(log.lines().take(2).collect::<Vec<_>>(), ["Mine", "Theirs"]);
    assert!(
        bench
            .host
            .says(&["show", "main:src/lib.rs"])
            .contains("// Nora")
    );
}

#[test]
fn a_conflict_is_opened_solved_with_the_bar_and_published() {
    let bench = Bench::new("clash");
    let mut h = torn(&bench);
    assert!(sees(&h, "The same lines changed on both sides."));
    assert!(!sees(&h, "Go on to publish"));
    // Nothing is published before it is settled.
    close(&mut h);
    publish(&mut h);
    let check = h.get_by_label("Check before publishing");
    assert!(check.accesskit_node().is_disabled());
    click(&mut h, "Open · src/lib.rs");
    assert!(!sees(&h, "Check before publishing"));
    assert!(shown(&h).contains("<<<<<<< your version"), "{}", shown(&h));
    // The bar of the conflicts names both sides.
    assert!(sees(&h, "Keep current (your version)"));
    click(&mut h, "Keep incoming (online)");
    run(&mut h, CommandId::Save);
    settle(&mut h);
    assert_eq!(shown(&h), "// Theirs\npub fn one() {}\n");
    publish(&mut h);
    assert!(!sees(&h, "To settle"), "{}", message(&h));
    assert!(sees(&h, "Nothing to publish"));
}

#[test]
fn a_conflict_is_settled_by_a_button() {
    let bench = Bench::new("button");
    let mut h = torn(&bench);
    click(&mut h, "Keep mine · src/lib.rs");
    assert!(!sees(&h, "To settle"), "{}", message(&h));
    assert!(read(&bench, LIB).starts_with("// Nora\n"));
    // The document says the same.
    assert_eq!(shown(&h), read(&bench, LIB));
    click(&mut h, "Go on to publish");
    h.get_by_label("On the branch main").click();
    h.run();
    write(&mut h, "What did you change?", "Mine");
    click(&mut h, "Check before publishing");
    click(&mut h, "Publish 1 file to app, branch main");
    assert!(sees(&h, "Published on the branch main."), "{}", message(&h));
}

#[test]
fn a_branch_rewritten_is_asked_about_and_not_now_changes_nothing() {
    let bench = Bench::new("rewritten");
    theirs(&bench, "secret.txt", "to be removed\n");
    let mut h = bench.opened();
    bench.change(&mut h, "// Nora\n");
    // The last commit is taken out, and another made.
    bench.host.git(&["reset", "-q", "--hard", "HEAD~1"]);
    bench.host.write("other.txt", Some(b"theirs\n"));
    bench.host.commit("Without it");
    bench.host.rewrite("main");
    let mine = read(&bench, LIB);
    run(&mut h, CommandId::GitPull);
    assert!(
        sees(&h, "The branch main was rewritten online"),
        "{}",
        message(&h)
    );
    assert!(sees(&h, "secret.txt"));
    click(&mut h, "Not now");
    assert!(!sees(&h, "was rewritten online"));
    assert_eq!(read(&bench, "secret.txt"), "to be removed\n");
    assert!(!bench.folder().join("other.txt").exists());
    assert_eq!(read(&bench, LIB), mine);
    // Then it is taken.
    run(&mut h, CommandId::GitPull);
    click(&mut h, "Take this new version");
    assert!(sees(&h, "The online changes are here"), "{}", message(&h));
    assert!(!bench.folder().join("secret.txt").exists());
    assert_eq!(read(&bench, "other.txt"), "theirs\n");
    assert_eq!(read(&bench, LIB), mine);
}

#[test]
fn what_the_host_no_longer_has_is_brought_in_then_published() {
    let bench = Bench::new("other-past");
    let mut h = bench.opened();
    bench.change(&mut h, "// Nora\n");
    bench.host.git(&["switch", "-q", "--orphan", "again"]);
    bench.host.write("other.txt", Some(b"theirs\n"));
    bench.host.write(LIB, Some(b"pub fn one() {}\n"));
    bench.host.commit("Another history");
    bench.host.rewrite("again:main");
    publish(&mut h);
    write(&mut h, "What did you change?", "Mine");
    click(&mut h, "Check before publishing");
    click(&mut h, "branch mine");
    assert!(sees(&h, "no longer has the version you started from"));
    // Another branch would be refused as well.
    assert!(!sees(&h, "Publish on a new branch"));
    click(&mut h, "Bring these changes in");
    assert!(!drawn(&h).contains("shallow"));
    click(&mut h, "Take this new version");
    assert!(sees(&h, "The online changes are here"), "{}", message(&h));
    click(&mut h, "Go on to publish");
    click(&mut h, "Check before publishing");
    click(&mut h, "branch mine");
    assert!(sees(&h, "Published on the branch mine."), "{}", drawn(&h));
}

#[test]
fn fetching_changes_nothing() {
    let bench = Bench::new("fetch");
    let mut h = bench.opened();
    h.state_mut().open_path(bench.folder().join(LIB));
    settle(&mut h);
    let doc = h.state_mut().active_document_mut().unwrap();
    doc.buffer.insert("// not saved\n");
    theirs(&bench, "other.txt", "theirs\n");
    run(&mut h, CommandId::GitFetch);
    assert!(sees(&h, "New on the branch main"), "{}", message(&h));
    assert!(sees(&h, "Files changed online"));
    assert!(sees(&h, "Theirs"));
    // Not even the documents are saved.
    assert!(h.state().active_document().unwrap().is_dirty());
    assert_eq!(read(&bench, LIB), "pub fn one() {}\n");
    assert!(!bench.folder().join("other.txt").exists());
    // From there it can be brought in: they are saved then.
    click(&mut h, "Bring these changes in");
    assert!(sees(&h, "The online changes are here"), "{}", message(&h));
    assert!(read(&bench, LIB).starts_with("// not saved\n"));
    assert_eq!(read(&bench, "other.txt"), "theirs\n");
}

#[test]
fn an_open_document_is_read_again_and_cannot_be_typed_in_meanwhile() {
    let bench = Bench::new("open");
    let mut h = bench.opened();
    h.state_mut().open_path(bench.folder().join(LIB));
    settle(&mut h);
    let text = "// Theirs\npub fn one() {}\n";
    theirs(&bench, LIB, text);
    h.state_mut().run(CommandId::GitPull);
    let held = |h: &Window| {
        let doc = h.state().active_document().unwrap();
        doc.buffer.is_read_only()
    };
    let start = std::time::Instant::now();
    while !held(&h) {
        assert!(
            start.elapsed() < std::time::Duration::from_secs(10),
            "{}",
            message(&h)
        );
        h.step();
    }
    // The files are being written: neither typed, nor saved over them.
    let doc = h.state_mut().active_document_mut().unwrap();
    doc.buffer.insert("// typed\n");
    assert!(!h.state().active_document().unwrap().is_dirty());
    h.state_mut().run(CommandId::Save);
    h.state_mut().run(CommandId::ToggleReadOnly);
    assert!(held(&h));
    settle(&mut h);
    assert_eq!(shown(&h), text);
    assert!(!held(&h));
    // Told once, as Git writes: anything in the project.
    let folder = bench.folder().canonicalize().unwrap();
    let whole = Changes::anything_in(By::Git, folder);
    let told = h.state().files_told();
    assert_eq!(told.iter().filter(|c| c.by == By::Git).count(), 1);
    assert_eq!(**told.last().unwrap(), whole);
    close(&mut h);
    // What is saved after does not take the work of the colleague away.
    bench.change(&mut h, "// Nora\n");
    assert!(read(&bench, LIB).contains("// Theirs\n"));
    assert!(read(&bench, LIB).contains("// Nora\n"));
}

#[test]
fn the_window_closed_meanwhile_leaves_the_result_in_the_bar() {
    let bench = Bench::new("closed-meanwhile");
    let mut h = bench.opened();
    theirs(&bench, "other.txt", "theirs\n");
    h.state_mut().run(CommandId::GitPull);
    h.run_steps(1);
    close(&mut h);
    assert!(!sees(&h, "Files changed here"));
    assert!(
        message(&h).contains("The online changes are here"),
        "{}",
        message(&h)
    );
    assert_eq!(read(&bench, "other.txt"), "theirs\n");
}

#[test]
fn a_project_closed_meanwhile_gives_its_documents_back() {
    let bench = Bench::new("project-closed");
    let mut h = bench.opened();
    h.state_mut().open_path(bench.folder().join(LIB));
    settle(&mut h);
    let text = "// Theirs\npub fn one() {}\n";
    theirs(&bench, LIB, text);
    h.state_mut().run(CommandId::GitPull);
    let read_only = |h: &Window| {
        let docs = h.state().documents();
        docs.iter().any(|d| d.buffer.is_read_only())
    };
    let start = std::time::Instant::now();
    while !read_only(&h) {
        assert!(start.elapsed() < std::time::Duration::from_secs(10));
        h.step();
    }
    h.state_mut().close_folder();
    settle(&mut h);
    assert!(!h.state().is_online());
    assert!(!read_only(&h));
    assert_eq!(shown(&h), text);
    assert_eq!(read(&bench, LIB), text);
}

#[test]
fn nothing_is_brought_in_while_the_agent_works() {
    let endpoint = script_server(vec![
        "I check.\n```json\n{\"tool\":\"run\",\"command\":\"echo checked\"}\n```",
    ]);
    let bench = Bench::new("agent-works");
    let mut h = bench.opened();
    h.state_mut().run(CommandId::TrustFolder);
    h.state_mut().change_settings(|s| {
        s.ai.provider = "custom".into();
        s.ai.addresses.insert("custom".into(), endpoint);
    });
    settle(&mut h);
    theirs(&bench, "other.txt", "theirs\n");
    h.state_mut().run(CommandId::AskAgent);
    h.run_steps(3);
    h.event(egui::Event::Text("Look".into()));
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    wait_for(&mut h, "The agent wants to run this command");
    h.state_mut().run(CommandId::GitPull);
    h.run_steps(3);
    assert!(
        message(&h).contains("The agent is still working"),
        "{}",
        message(&h)
    );
    assert!(!bench.folder().join("other.txt").exists());
}

#[test]
fn the_work_goes_back_and_forth_in_two_clicks_each() {
    let bench = Bench::new("back-forth");
    let mut h = torn(&bench);
    let marked = read(&bench, LIB);
    assert!(marked.contains("<<<<<<<"));
    click(&mut h, "Put my work back as it was");
    assert_eq!(read(&bench, LIB), marked);
    click(&mut h, "Click again to go back to before");
    assert!(sees(&h, "Your work is as it was."), "{}", message(&h));
    assert!(!sees(&h, "To settle"));
    assert_eq!(read(&bench, LIB), "// Nora\npub fn one() {}\n");
    assert_eq!(shown(&h), read(&bench, LIB));
    click(&mut h, "Go back to the version brought in");
    click(&mut h, "Click again to go back to the version");
    assert!(sees(&h, "is here again"), "{}", message(&h));
    assert_eq!(read(&bench, LIB), marked);
    assert!(sees(&h, "To settle: 1"));
}

#[test]
fn work_kept_aside_is_shown_then_forgotten_in_two_clicks() {
    let bench = Bench::new("forgotten");
    let mut h = bench.opened();
    theirs(&bench, "other.txt", "theirs\n");
    run(&mut h, CommandId::GitPull);
    close(&mut h);
    // Work made since, then the way back: it is nowhere else.
    std::fs::write(bench.folder().join("since.txt"), "since\n").unwrap();
    publish(&mut h);
    click(&mut h, "Put my work back as it was");
    click(&mut h, "Click again to go back to before");
    assert!(!bench.folder().join("since.txt").exists());
    close(&mut h);
    publish(&mut h);
    assert!(!sees(&h, "Forget it"));
    click(&mut h, "Kept aside: 1");
    assert!(sees(&h, "This work is nowhere else."));
    click(&mut h, "since.txt");
    assert!(drawn(&h).contains("since"), "{}", drawn(&h));
    click(&mut h, "Forget it");
    assert!(sees(&h, "Kept aside: 1"));
    click(&mut h, "this work will be lost");
    assert!(!sees(&h, "Kept aside"), "{}", message(&h));
}

#[test]
fn a_file_git_ignored_is_not_ticked_once_kept() {
    let bench = Bench::new("ignored-kept");
    theirs(&bench, ".gitignore", "*.log\n");
    let mut h = bench.opened();
    std::fs::write(bench.folder().join("private.log"), "mine\n").unwrap();
    bench.host.write("private.log", Some(b"theirs\n"));
    bench.host.git(&["add", "-f", "private.log"]);
    bench.host.git(&["commit", "-q", "-m", "A log"]);
    bench.host.send("main");
    run(&mut h, CommandId::GitPull);
    assert!(sees(&h, "Git ignored this file here"), "{}", message(&h));
    assert_eq!(read(&bench, "private.log"), "mine\n");
    click(&mut h, "Keep mine · private.log");
    click(&mut h, "Go on to publish");
    assert!(sees(&h, "0 / 1"), "{}", drawn(&h));
    assert_eq!(read(&bench, "private.log"), "mine\n");
}

#[test]
fn what_was_cut_is_ended_when_the_project_opens() {
    let bench = Bench::new("cut-ended");
    let mut h = cut(&bench, |_| {});
    assert!(!message(&h).contains("halfway"), "{}", message(&h));
    assert_eq!(read(&bench, "a.txt"), "theirs\n");
    assert_eq!(read(&bench, "b.txt"), "theirs\n");
    assert!(read(&bench, LIB).starts_with("// Nora\n"));
    // It can still be undone.
    publish(&mut h);
    click(&mut h, "Put my work back as it was");
    click(&mut h, "Click again to go back to before");
    assert!(!bench.folder().join("b.txt").exists());
    assert!(read(&bench, LIB).starts_with("// Nora\n"));
}

#[test]
fn what_could_not_be_ended_is_told_and_tried_again() {
    let bench = Bench::new("cut-told");
    // Another program holds the names of Git.
    let lock = |folder: &Path| folder.parent().unwrap().join("vyron-git/index.lock");
    let mut h = cut(&bench, |folder| std::fs::write(lock(folder), "").unwrap());
    assert!(message(&h).contains("stopped halfway"), "{}", message(&h));
    run(&mut h, CommandId::ShowGit);
    assert!(sees(&h, "Bringing the changes in stopped halfway"));
    // Nor is anything published from there.
    publish(&mut h);
    assert!(!sees(&h, "Check before publishing"));
    std::fs::remove_file(lock(&bench.folder())).unwrap();
    h.get_all(by().role(egui::Role::Button).label("Try again"))
        .last()
        .unwrap()
        .click();
    settle(&mut h);
    assert!(sees(&h, "The online changes are here"), "{}", drawn(&h));
    assert_eq!(read(&bench, "a.txt"), "theirs\n");
    assert_eq!(read(&bench, "b.txt"), "theirs\n");
    close(&mut h);
    // What the status bar said when the project opened stays eight seconds.
    h.run_steps(33);
    assert!(!sees(&h, "stopped halfway"));
}

#[test]
fn a_branch_changed_meanwhile_leaves_only_the_way_back() {
    let bench = Bench::new("cut-moved");
    let mut h = cut(&bench, |folder| {
        let git = |args: &[&str]| super::online::host::told(&bench.host.home.0, folder, args);
        git(&["add", LIB]);
        git(&["commit", "-q", "-m", "By hand"]);
    });
    assert!(
        message(&h).contains("A command changed the branch"),
        "{}",
        message(&h)
    );
    publish(&mut h);
    assert!(sees(&h, "A command changed the branch"));
    assert!(!sees(&h, "Try again"));
    click(&mut h, "Put my work back as it was");
    click(&mut h, "Click again to go back to before");
    assert!(sees(&h, "Your work is as it was."), "{}", drawn(&h));
    assert!(read(&bench, LIB).starts_with("// Nora\n"));
}

#[test]
fn a_branch_gone_online_goes_on_from_the_main_one() {
    let bench = Bench::new("gone-on");
    let mut h = bench.opened();
    bench.change(&mut h, "// Nora\n");
    publish(&mut h);
    write(&mut h, "What did you change?", "Mine");
    click(&mut h, "Check before publishing");
    click(&mut h, "branch mine");
    close(&mut h);
    // Accepted, then deleted, as hosts do.
    bench.host.git(&["pull", "-q", "../app.git", "mine"]);
    bench.host.send("main");
    bench.host.git(&["push", "-q", "../app.git", ":mine"]);
    bench.change(&mut h, "// More\n");
    run(&mut h, CommandId::GitPull);
    assert!(
        sees(&h, "The branch mine is no longer online"),
        "{}",
        message(&h)
    );
    click(&mut h, "Go on from the branch main");
    assert!(
        sees(&h, "This project now continues on the branch main."),
        "{}",
        drawn(&h)
    );
    let text = read(&bench, LIB);
    assert!(
        text.contains("// More\n") && text.contains("// Nora\n"),
        "{text}"
    );
    close(&mut h);
    settle(&mut h);
    assert!(h.state().title().contains("app · main"));
}

#[test]
fn every_button_stays_inside_a_narrow_window() {
    let bench = Bench::new("narrow-take");
    let mut h = torn(&bench);
    h.set_size(egui::vec2(700.0, 560.0));
    h.run_steps(3);
    let inside = |h: &Window, label: &str| {
        let node = h.get(by().role(egui::Role::Button).label_contains(label));
        let rect = node.rect();
        assert!(
            rect.left() >= 0.0 && rect.right() <= 700.0 && rect.bottom() <= 560.0,
            "{label}: {rect:?}"
        );
    };
    for label in [
        "Open · src/lib.rs",
        "Keep mine · src/lib.rs",
        "Keep the online one · src/lib.rs",
        "Put my work back",
    ] {
        inside(&h, label);
    }
    press(&mut h, "Put my work back");
    inside(&h, "Click again to go back");
    // The bar of the conflicts, on several rows, stays above the status bar.
    click(&mut h, "Open · src/lib.rs");
    h.run_steps(3);
    let last = h.get_by_label_contains("Merge with AI").rect();
    assert!(last.bottom() <= 560.0 - 28.0, "{last:?}");
}

/// A notebook of two cells, as VYRON writes them.
fn notebook(first: &str, second: &str) -> String {
    let cell = |source: &str| {
        serde_json::json!({"cell_type": "code", "execution_count": null, "metadata": {},
            "outputs": [], "source": [source]})
    };
    let book = serde_json::json!({"cells": [cell(first), cell(second)], "metadata": {},
        "nbformat": 4, "nbformat_minor": 5});
    vyron_panels::ipynb::Notebook::parse(&book.to_string())
        .unwrap()
        .to_json()
}

/// Types in the cell that holds `text`, and draws once: it is not yet in the
/// text of the document.
fn type_in_cell(h: &mut Window, text: &str, typed: &str) {
    let cell = by()
        .role(egui::Role::MultilineTextInput)
        .predicate(move |n| n.value().is_some_and(|v| v.contains(text)));
    h.get(cell).focus();
    h.run_steps(2);
    h.event(egui::Event::Text(typed.to_owned()));
    h.step();
}

#[test]
fn what_was_just_typed_in_a_notebook_is_not_lost() {
    let bench = Bench::new("notebook-typed");
    theirs(&bench, "sales.ipynb", &notebook("print(1)", "print(2)"));
    let mut h = bench.opened();
    h.state_mut().open_path(bench.folder().join("sales.ipynb"));
    settle(&mut h);
    theirs(&bench, "other.txt", "theirs\n");
    type_in_cell(&mut h, "print(1)", "# Nora ");
    assert!(!h.state().active_document().unwrap().is_dirty());
    run(&mut h, CommandId::GitPull);
    assert!(sees(&h, "The online changes are here"), "{}", message(&h));
    assert_eq!(read(&bench, "other.txt"), "theirs\n");
    assert!(read(&bench, "sales.ipynb").contains("# Nora "));
    // Nor is it left out of what is to be published.
    close(&mut h);
    type_in_cell(&mut h, "print(2)", "# Too ");
    publish(&mut h);
    assert!(sees(&h, "1 / 1"), "{}", drawn(&h));
    assert!(read(&bench, "sales.ipynb").contains("# Too "));
    // Read again when the same file changed on both sides.
    close(&mut h);
    let last = notebook("print(1)", "print(2)").replace("}\n ],", "}\n ],\n \"extra\": 1,");
    theirs(&bench, "sales.ipynb", &last);
    type_in_cell(&mut h, "print(1)", "# Again ");
    run(&mut h, CommandId::GitPull);
    let text = read(&bench, "sales.ipynb");
    assert!(text.contains("# Again "), "{text}");
    assert!(text.contains("\"extra\": 1"), "{text}");
    assert_eq!(shown(&h), text);
}

#[test]
fn an_open_notebook_is_read_again_and_cannot_be_typed_in_meanwhile() {
    let bench = Bench::new("notebook-held");
    theirs(&bench, "sales.ipynb", &notebook("print(1)", "print(2)"));
    let mut h = bench.opened();
    h.state_mut().open_path(bench.folder().join("sales.ipynb"));
    settle(&mut h);
    let text = notebook("print(1)", "print(3)");
    theirs(&bench, "sales.ipynb", &text);
    h.state_mut().run(CommandId::GitPull);
    let held = |h: &Window| {
        let doc = h.state().active_document().unwrap();
        doc.buffer.is_read_only()
    };
    let start = std::time::Instant::now();
    while !held(&h) {
        assert!(
            start.elapsed() < std::time::Duration::from_secs(10),
            "{}",
            message(&h)
        );
        h.step();
    }
    type_in_cell(&mut h, "print(1)", "# typed ");
    settle(&mut h);
    assert!(sees(&h, "The online changes are here"), "{}", drawn(&h));
    close(&mut h);
    h.run_steps(4);
    // The cells of before are not written over what a colleague did.
    assert_eq!(read(&bench, "sales.ipynb"), text, "{}", message(&h));
    assert_eq!(shown(&h), text, "{}", message(&h));
    assert!(!h.state().active_document().unwrap().is_dirty());
    assert!(drawn(&h).contains("print(3)"), "{}", drawn(&h));
    assert!(!drawn(&h).contains("# typed"), "{}", drawn(&h));
}

#[test]
fn a_file_git_ignored_is_still_not_ticked_the_next_day() {
    let bench = Bench::new("ignored-later");
    theirs(&bench, ".gitignore", "*.log\n");
    let mut h = bench.opened();
    std::fs::write(bench.folder().join("private.log"), "mine\n").unwrap();
    bench.host.write("private.log", Some(b"theirs\n"));
    bench.host.git(&["add", "-f", "private.log"]);
    bench.host.git(&["commit", "-q", "-m", "A log"]);
    bench.host.send("main");
    run(&mut h, CommandId::GitPull);
    click(&mut h, "Keep mine · private.log");
    drop(h);
    let mut h = bench.again();
    publish(&mut h);
    assert!(sees(&h, "0 / 1"), "{}", drawn(&h));
    // The person can tick it all the same.
    h.get(by().role(egui::Role::CheckBox).label("private.log"))
        .click();
    settle(&mut h);
    assert!(sees(&h, "1 / 1"), "{}", drawn(&h));
}

#[test]
fn the_window_says_why_it_does_not_bring_in_what_it_shows() {
    let endpoint = script_server(vec![
        "I check.\n```json\n{\"tool\":\"run\",\"command\":\"echo checked\"}\n```",
    ]);
    let bench = Bench::new("agent-shown");
    let mut h = bench.opened();
    h.state_mut().run(CommandId::TrustFolder);
    h.state_mut().change_settings(|s| {
        s.ai.provider = "custom".into();
        s.ai.addresses.insert("custom".into(), endpoint);
    });
    settle(&mut h);
    theirs(&bench, "other.txt", "theirs\n");
    h.state_mut().run(CommandId::AskAgent);
    h.run_steps(3);
    h.event(egui::Event::Text("Look".into()));
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    wait_for(&mut h, "The agent wants to run this command");
    h.state_mut().run(CommandId::GitFetch);
    wait_for(&mut h, "New on the branch main");
    assert!(!sees(&h, "The agent is still working"));
    press(&mut h, "Bring these changes in");
    h.run_steps(2);
    assert!(sees(&h, "The agent is still working"), "{}", drawn(&h));
    assert!(sees(&h, "New on the branch main"));
    assert!(!bench.folder().join("other.txt").exists());
}

#[test]
fn once_the_last_file_is_settled_the_window_goes_on() {
    let bench = Bench::new("goes-on");
    let mut h = torn(&bench);
    close(&mut h);
    theirs(&bench, "other.txt", "theirs\n");
    // Refused, for a file is left to settle.
    run(&mut h, CommandId::GitPull);
    assert!(sees(&h, "To settle: 1"), "{}", message(&h));
    assert!(!bench.folder().join("other.txt").exists());
    click(&mut h, "Keep mine · src/lib.rs");
    assert!(sees(&h, "All the files are settled."), "{}", drawn(&h));
    assert!(sees(&h, "Go on to publish"));
    click(&mut h, "Bring these changes in");
    assert!(sees(&h, "The online changes are here"), "{}", drawn(&h));
    assert_eq!(read(&bench, "other.txt"), "theirs\n");
    assert!(read(&bench, LIB).starts_with("// Nora\n"));
}

#[test]
fn the_main_branch_gone_leaves_the_way_to_a_new_one() {
    let bench = Bench::new("main-gone");
    let mut h = bench.opened();
    bench.change(&mut h, "// Nora\n");
    bench.host.says(&["branch", "next", "main"]);
    bench.host.says(&["update-ref", "-d", "refs/heads/main"]);
    run(&mut h, CommandId::GitPull);
    let text = "The branch main is no longer online. Nothing was sent";
    assert!(sees(&h, text), "{}", message(&h));
    // There is no main branch to go on from.
    assert!(!sees(&h, "Go on from"));
    click(&mut h, "Publish on a new branch");
    write(&mut h, "What did you change?", "Mine");
    click(&mut h, "Check before publishing");
    click(&mut h, "branch mine");
    assert!(sees(&h, "Published on the branch mine."), "{}", drawn(&h));
}

#[test]
fn a_conflict_of_another_command_is_told_with_no_button_of_vyron() {
    let bench = Bench::new("stash");
    let mut h = bench.opened();
    let folder = bench.folder();
    let git = |args: &[&str]| super::online::host::told(&bench.host.home.0, &folder, args);
    std::fs::write(folder.join(LIB), "// Stashed\n").unwrap();
    git(&["stash", "-q"]);
    std::fs::write(folder.join(LIB), "// Mine\n").unwrap();
    git(&["commit", "-q", "-am", "Mine"]);
    let mut pop = super::online::host::git(&bench.host.home.0, &folder);
    assert!(
        !pop.args(["stash", "pop"])
            .output()
            .unwrap()
            .status
            .success()
    );
    theirs(&bench, "other.txt", "theirs\n");
    run(&mut h, CommandId::GitPull);
    assert!(sees(&h, "This file has a conflict"), "{}", drawn(&h));
    assert!(!sees(&h, "To settle") && !sees(&h, "Keep online"));
    assert!(!folder.join("other.txt").exists());
    assert!(read(&bench, LIB).contains("<<<<<<<"));
}
