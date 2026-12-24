//! The window of the online projects kept on this computer, as a person
//! drives it: what it refuses to take away and why, the question it asks,
//! the history it brings and the commands that waited for it.

use super::online::*;
use crate::common::*;
use egui::Key;
use egui_kittest::kittest::{NodeT, Queryable, by};
use host::{Server, can_serve};
use std::path::{Path, PathBuf};
use vyron_core::{CommandId, Locale};
use vyron_git::online::{Access, Address, Copy};

const LIB: &str = "src/lib.rs";

/// Opens the window.
fn shelf(h: &mut Window) {
    h.state_mut().run(CommandId::ShowOnlineProjects);
    h.run_steps(2);
    settle(h);
}

fn key(h: &mut Window, key: Key) {
    h.key_press(key);
    h.run_steps(2);
    settle(h);
}

fn focused(h: &Window, label: &str) -> bool {
    let mut found = h.query_all_by_label_contains(label);
    found.any(|n| n.accesskit_node().is_focused())
}

/// Puts a text in the document shown, without saving it.
fn type_text(h: &mut Window, text: &str) {
    let doc = h.state_mut().active_document_mut().unwrap();
    doc.buffer.set_text(text);
    h.run_steps(2);
}

fn save(h: &mut Window) {
    h.state_mut().run(CommandId::Save);
    settle(h);
    assert!(!h.state().active_document().unwrap().is_dirty());
}

fn shown_text(h: &Window) -> String {
    h.state().active_document().unwrap().buffer.text()
}

/// The folder of the only copy.
fn copy_dir(bench: &Bench) -> PathBuf {
    let list = Copy::list(&bench.paths().online);
    assert_eq!(list.len(), 1);
    list[0].dir.clone()
}

/// The host changes `src/lib.rs` this many times.
fn changes(bench: &Bench, count: usize) {
    for n in 0..count {
        let text = format!("pub fn change_{n}() {{}}\n");
        bench
            .host
            .change("Change it", &[(LIB, Some(text.as_bytes()))]);
    }
}

/// Every file of the project and its bytes, but what Git keeps.
fn files(folder: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut found = Vec::new();
    let mut folders = vec![folder.to_path_buf()];
    while let Some(dir) = folders.pop() {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else {
                found.push((path.clone(), std::fs::read(&path).unwrap()));
            }
        }
    }
    found.sort();
    found
}

#[test]
fn work_only_here_keeps_a_project_and_its_history_brings_hotspots() {
    let bench = Bench::new("shelf-done");
    changes(&bench, 4);
    let tip = bench.host.says(&["rev-parse", "main"]);
    let mut h = bench.opened();
    h.state_mut().run(CommandId::TrustFolder);
    settle(&mut h);
    let folder = bench.folder();
    let lib = folder.join(LIB);
    let online = std::fs::read_to_string(&lib).unwrap();
    let dir = copy_dir(&bench);

    // A document that is not saved.
    h.state_mut().open_path(lib.clone());
    settle(&mut h);
    type_text(&mut h, "typed\n");
    shelf(&mut h);
    assert!(sees(&h, "Open in this window"));
    click(&mut h, "Remove…");
    assert!(sees(&h, "Save your open files first."), "{}", drawn(&h));
    assert!(h.state().is_online());
    assert_eq!(shown_text(&h), "typed\n");
    assert_eq!(std::fs::read_to_string(&lib).unwrap(), online);

    // Saved, it is work that is not published.
    save(&mut h);
    let before = files(&folder);
    click(&mut h, "Remove…");
    assert!(sees(&h, "work that is not published"), "{}", drawn(&h));
    assert!(h.state().is_online());
    assert_eq!(files(&folder), before);

    // As online again, it is asked. What is typed meanwhile still keeps it.
    type_text(&mut h, &online);
    save(&mut h);
    click(&mut h, "Remove…");
    assert!(sees(&h, "Remove app from this computer?"), "{}", drawn(&h));
    type_text(&mut h, "one more thing\n");
    click(&mut h, "Remove from this computer");
    assert!(sees(&h, "Save your open files first."), "{}", drawn(&h));
    assert!(h.state().is_online() && lib.is_file());
    assert_eq!(shown_text(&h), "one more thing\n");
    type_text(&mut h, &online);
    save(&mut h);
    close(&mut h);
    assert!(!sees(&h, "Remove…"));

    // Hotspots waits for the history.
    h.state_mut().run(CommandId::ShowHotspots);
    h.run_steps(2);
    settle(&mut h);
    assert!(sees(&h, "VYRON needs the history of the project"));
    assert!(!h.state().understand.hotspots.open);
    click(&mut h, "Get the whole history");
    settle(&mut h);
    let hotspots = &h.state().understand.hotspots;
    assert!(hotspots.open, "{}", message(&h));
    let data = hotspots.data.as_ref().expect("read");
    let busy = data.files.iter().find(|f| f.file.ends_with("lib.rs"));
    assert_eq!(busy.unwrap().commits, 5);
    assert!(drawn(&h).contains("commits: 5"), "{}", drawn(&h));
    assert!(!sees(&h, "Remove…"), "the shelf is behind");
    assert!(!message(&h).contains("needs the history"));
    close(&mut h);

    // And it goes, with nothing left of it here.
    shelf(&mut h);
    assert!(sees(&h, "With its whole history"));
    click(&mut h, "Remove…");
    click(&mut h, "Remove from this computer");
    assert!(message(&h).contains("app is no longer on this computer"));
    assert!(sees(&h, "No online project on this computer."));
    assert!(!h.state().is_online() && h.state().documents().is_empty());
    let name = dir.file_name().unwrap().to_str().unwrap().to_owned();
    for ending in ["", ".lock", ".visit"] {
        let path = dir.with_file_name(format!("{name}{ending}"));
        assert!(!path.exists(), "{}", path.display());
    }
    assert_eq!(bench.host.says(&["rev-parse", "main"]), tip);
    let state = std::fs::read_to_string(bench.paths().state).unwrap();
    assert!(!state.contains(&name), "{state}");
}

#[test]
fn what_would_go_with_a_project_is_told_line_by_line() {
    let bench = Bench::new("shelf-also");
    bench
        .host
        .change("Logs", &[(".gitignore", Some(b"*.log\n"))]);
    let mut h = bench.opened();
    let (dir, folder) = (copy_dir(&bench), bench.folder());
    let git = |args: &[&str]| host::told(&bench.host.home.0, &folder, args);
    git(&["tag", "mine"]);
    git(&["notes", "add", "-m", "seen"]);
    std::fs::write(folder.join("staged.txt"), "staged\n").unwrap();
    git(&["add", "staged.txt"]);
    std::fs::remove_file(folder.join("staged.txt")).unwrap();
    std::fs::write(folder.join("debug.log"), "log\n").unwrap();
    std::fs::write(dir.join("beside.txt"), "beside\n").unwrap();
    shelf(&mut h);
    click(&mut h, "Remove…");
    for text in [
        "and they would go with the project",
        "debug.log",
        "mine (tag)",
        "refs/notes/commits (Git notes)",
        "staged.txt (staged, then deleted from the folder)",
        "../beside.txt",
        "The space is freed when you empty it",
        "VYRON cannot see text not saved in other programs",
    ] {
        assert!(sees(&h, text), "{text}: {}", drawn(&h));
    }
    // The answer that changes nothing has the keyboard. Escape answers the
    // same, and closes the window only then.
    assert!(focused(&h, "Cancel"));
    key(&mut h, Key::Escape);
    assert!(!sees(&h, "Move to Trash") && sees(&h, "Remove…"));
    click(&mut h, "Remove…");
    key(&mut h, Key::Enter);
    assert!(!sees(&h, "Move to Trash") && sees(&h, "Remove…"));
    assert!(h.state().is_online() && dir.join("beside.txt").exists());

    click(&mut h, "Remove…");
    click(&mut h, "Move to Trash");
    assert!(
        message(&h).contains("app is in the Trash"),
        "{} {}{}",
        message(&h),
        drawn(&h),
        super::online::why_not_trashed(&dir)
    );
    assert!(!dir.exists() && !h.state().is_online());
}

#[test]
fn the_shelf_is_driven_by_the_keyboard_and_named() {
    let bench = Bench::new("shelf-keys");
    let root = bench.paths().online;
    std::fs::create_dir_all(&root).unwrap();
    bench.host.git(&["branch", "other"]);
    bench.host.send("other");
    let address = Address::for_tests(&bench.host.bare());
    for branch in ["main", "other"] {
        drop(Copy::open(&root, &address, branch, &Access::Own, &mut |_| true).unwrap());
    }
    // One VYRON cannot read is shown, and only that.
    let broken = root.join("broken-1a2b3c4d");
    std::fs::create_dir_all(broken.join("vyron-git")).unwrap();
    std::fs::write(broken.join("online.toml"), "cut in the mid").unwrap();
    let mut h = bench.window();
    shelf(&mut h);
    assert!(focused(&h, "My Online Projects"));
    let chosen = |h: &Window| {
        let rows = h.query_all(by().role(egui::Role::RadioButton));
        let rows = rows.map(|n| n.accesskit_node());
        let on: Vec<String> = rows
            .filter(|n| n.toggled() == Some(egui::accesskit::Toggled::True))
            .filter_map(|n| n.label())
            .collect();
        assert_eq!(on.len(), 1, "{on:?}");
        on[0].clone()
    };
    let mut seen = vec![chosen(&h)];
    for _ in 0..2 {
        key(&mut h, Key::ArrowDown);
        seen.push(chosen(&h));
    }
    // Never past the last one.
    key(&mut h, Key::ArrowDown);
    assert_eq!(chosen(&h), seen[2]);
    for branch in ["main", "other"] {
        let row = seen.iter().find(|r| r.contains(&format!("app, {branch}")));
        let row = row.unwrap_or_else(|| panic!("{seen:?}"));
        assert!(row.contains("B") && row.contains("Everything is published"));
    }
    let at = seen.iter().position(|r| r.contains("broken-1a2b3c4d"));
    let at = at.unwrap_or_else(|| panic!("{seen:?}"));
    for _ in 0..2 {
        key(&mut h, Key::ArrowUp);
    }
    for _ in 0..at {
        key(&mut h, Key::ArrowDown);
    }
    assert!(sees(&h, "will not remove it"));
    assert!(!sees(&h, "Remove…"));
    key(&mut h, Key::Delete);
    key(&mut h, Key::Enter);
    assert!(broken.is_dir() && sees(&h, "will not remove it"));

    // Delete asks, and the answer that has the keyboard changes nothing.
    let other = seen.iter().position(|r| r.contains("app, other")).unwrap();
    for _ in 0..2 {
        key(&mut h, Key::ArrowUp);
    }
    for _ in 0..other {
        key(&mut h, Key::ArrowDown);
    }
    key(&mut h, Key::Delete);
    assert!(focused(&h, "Cancel"), "{}", drawn(&h));
    key(&mut h, Key::Enter);
    assert!(focused(&h, "My Online Projects"));
    assert_eq!(Copy::list(&root).len(), 2);
    // Another one chosen, the question is not of it any more.
    key(&mut h, Key::Delete);
    assert!(sees(&h, "Remove app from this computer?"));
    h.get(
        by().role(egui::Role::RadioButton)
            .label_contains("app, main"),
    )
    .click();
    h.run_steps(2);
    settle(&mut h);
    assert!(!sees(&h, "Remove app from this computer?"));
    assert!(chosen(&h).contains("app, main"));
    // One that could not be done is told in its row, behind another one.
    let other = Copy::list(&root).into_iter().find(|k| k.branch == "other");
    let held = Copy::resume(&other.unwrap().dir).unwrap();
    let choose = |h: &mut Window, row: &str| {
        let row = by().role(egui::Role::RadioButton).label_contains(row);
        h.get(row).click();
        h.run_steps(2);
        settle(h);
    };
    choose(&mut h, "app, other");
    click(&mut h, "Remove…");
    choose(&mut h, "app, main");
    let row = by().role(egui::Role::RadioButton);
    let row = row.label_contains("app, other");
    let row = h.get(row).accesskit_node().label().unwrap();
    assert!(row.contains("Another window of VYRON uses"), "{row}");
    drop(held);
    // Enter opens it.
    let list = h.get_by_role_and_label(egui::Role::ListBox, "My Online Projects…");
    list.focus();
    h.run_steps(2);
    key(&mut h, Key::Enter);
    assert!(h.state().is_online(), "{}", message(&h));
    assert!(h.state().title().contains("app · main"));
    assert!(!sees(&h, "Remove…"));
}

#[test]
fn the_shelf_holds_its_words_in_a_narrow_window() {
    let bench = Bench::new("shelf-narrow");
    bench
        .host
        .change("Logs", &[(".gitignore", Some(b"*.log\n"))]);
    let mut h = bench.opened();
    std::fs::write(bench.folder().join("debug.log"), "log\n").unwrap();
    for locale in Locale::ALL {
        let t = locale.strings();
        h.state_mut()
            .change_settings(|s| s.appearance.locale = Some(locale));
        for size in [egui::vec2(700.0, 840.0), egui::vec2(700.0, 560.0)] {
            h.set_size(size);
            shelf(&mut h);
            let inside = |h: &Window, labels: &[&str]| {
                let mut before: Vec<egui::Rect> = Vec::new();
                for label in labels {
                    let button = by().role(egui::Role::Button).label(label);
                    let rect = h.get(button).rect();
                    assert!(
                        rect.left() >= 0.0 && rect.right() <= size.x && rect.bottom() <= size.y,
                        "{label}: {rect:?}"
                    );
                    let over = before.iter().any(|r| r.shrink(1.0).intersects(rect));
                    assert!(!over, "{label} is over another: {rect:?}");
                    before.push(rect);
                }
            };
            inside(&h, &[t.oh_open, t.oh_update, t.oh_past, t.oh_remove]);
            click(&mut h, t.oh_remove);
            inside(&h, &[t.oh_trash_go, t.cancel]);
            key(&mut h, Key::Escape);
            key(&mut h, Key::Escape);
        }
    }
}

#[test]
fn a_history_brought_waits_for_the_trust_then_serves_everywhere() {
    let bench = Bench::new("shelf-past");
    changes(&bench, 2);
    let mut h = bench.opened();
    let button = h.state().strings().command(CommandId::ShowHotspots);
    assert_eq!(
        h.query_all_by_label(button).count(),
        0,
        "a tile for nothing"
    );
    // Not trusted yet: the history comes, and nothing reads it.
    h.state_mut().run(CommandId::ShowHotspots);
    h.run_steps(2);
    settle(&mut h);
    click(&mut h, "Get the whole history");
    settle(&mut h);
    assert!(message(&h).contains("Trust this project first"));
    assert!(!h.state().understand.hotspots.open);
    close(&mut h);
    h.state_mut().run(CommandId::ShowHotspots);
    settle(&mut h);
    assert!(message(&h).contains("Trust this project first"));
    assert!(!h.state().understand.hotspots.open);
    h.state_mut().run(CommandId::TrustFolder);
    settle(&mut h);
    assert!(h.query_all_by_label(button).count() > 0, "no tile");
    h.state_mut().run(CommandId::ShowHotspots);
    h.run_steps(2);
    settle(&mut h);
    assert!(h.state().understand.hotspots.open, "{}", message(&h));
    close(&mut h);
    h.state_mut().run(CommandId::ShowGitHistory);
    h.run_steps(2);
    settle(&mut h);
    assert!(sees(&h, "Change it"), "{}", drawn(&h));
    // What is published is still not redone from here.
    assert!(!sees(&h, "Trust this project first"));
    close(&mut h);
    // Its tags did not come.
    h.state_mut().run(CommandId::ShowChangelogWriter);
    assert!(message(&h).contains("does not bring its versions"));
}

#[test]
fn who_wrote_each_line_is_known_once_the_history_is_here() {
    let bench = Bench::new("shelf-authors");
    changes(&bench, 2);
    let mut h = bench.opened();
    h.state_mut().run(CommandId::TrustFolder);
    h.state_mut().open_path(bench.folder().join(LIB));
    settle(&mut h);
    let blame = |h: &Window| h.state().active_document().unwrap().git.blame.is_some();
    // It would name who made the last commit for every line.
    assert!(!blame(&h));
    // From the Git view, that shows no other window before.
    h.state_mut().run(CommandId::ShowGit);
    h.run_steps(2);
    settle(&mut h);
    click(&mut h, "Get the whole history…");
    assert!(sees(&h, "VYRON cannot know their size beforehand"));
    let ask = by().role(egui::Role::Button).label("Get the whole history");
    h.get(ask).click();
    h.run_steps(2);
    settle(&mut h);
    assert!(message(&h).contains("The history is here."));
    assert!(blame(&h));
    close(&mut h);
    assert!(!sees(&h, "Get the whole history"));
    drop(h);
    // The next day too, without asking.
    let mut h = bench.again();
    h.state_mut().open_path(bench.folder().join(LIB));
    settle(&mut h);
    assert!(blame(&h));
}

#[test]
fn an_update_that_needs_the_person_is_opened_from_the_shelf() {
    let bench = Bench::new("shelf-decide");
    let mut h = bench.opened();
    let folder = bench.folder();
    h.state_mut().run(CommandId::CloseFolder);
    settle(&mut h);
    std::fs::write(folder.join("mine.txt"), "mine\n").unwrap();
    bench
        .host
        .change("Theirs", &[("theirs.txt", Some(b"theirs\n"))]);
    shelf(&mut h);
    assert!(sees(&h, "Has work that is not published"));
    assert!(sees(&h, "1 unpublished file"));
    click(&mut h, "Update");
    assert!(sees(&h, "This update needs you to decide."));
    assert!(!folder.join("theirs.txt").exists());
    click(&mut h, "Open and update");
    settle(&mut h);
    assert!(h.state().is_online(), "{}", message(&h));
    assert_eq!(
        std::fs::read_to_string(folder.join("theirs.txt")).unwrap(),
        "theirs\n"
    );
    assert_eq!(
        std::fs::read_to_string(folder.join("mine.txt")).unwrap(),
        "mine\n"
    );
}

#[test]
fn a_host_that_asks_who_one_is_is_answered_from_the_shelf() {
    if !can_serve() {
        return;
    }
    let bench = Bench::new("shelf-token");
    changes(&bench, 2);
    let token = made_up_token();
    let server = Server::new(&bench.host, "git", &token);
    let mut h = bench.window();
    h.state_mut().run(CommandId::OpenOnlineProject);
    h.run();
    write(&mut h, "Address of the project", &server.url("app.git"));
    h.get_by_label("An access token").click();
    h.run();
    write(&mut h, "Token", &token);
    do_not_keep(&mut h);
    click(&mut h, "See the branches");
    click(&mut h, "Open app, branch main");
    assert!(h.state().is_online(), "{}", message(&h));
    drop(h);
    // The next day, nobody knows the token any more.
    let mut h = bench.window();
    shelf(&mut h);
    click(&mut h, "Get the whole history");
    assert!(sees(&h, "This server asks who you are."), "{}", drawn(&h));
    assert!(!drawn(&h).contains(&token));
    click(&mut h, "Give a token…");
    // The window of the projects waits behind it, with the address there.
    assert!(!sees(&h, "Remove…"));
    write(&mut h, "Token", &token);
    do_not_keep(&mut h);
    click(&mut h, "See the branches");
    assert!(sees(&h, "Open app, branch main"), "{}", drawn(&h));
    close(&mut h);
    assert!(sees(&h, "Remove…"));
    click(&mut h, "Get the whole history");
    settle(&mut h);
    assert!(
        message(&h).contains("The history is here."),
        "{}",
        drawn(&h)
    );
    assert!(sees(&h, "With its whole history"));
}

#[test]
fn a_project_removed_then_opened_again_is_not_trusted() {
    let bench = Bench::new("shelf-trust");
    let mut h = bench.opened();
    h.state_mut().run(CommandId::TrustFolder);
    settle(&mut h);
    let before = bench.folder();
    // Open since before the removal: it knows the folder as a trusted one.
    let mut other = bench.window();
    shelf(&mut h);
    click(&mut h, "Remove…");
    click(&mut h, "Remove from this computer");
    assert!(!before.exists(), "{}", drawn(&h));
    close(&mut h);
    let address = Address::for_tests(&bench.host.bare());
    h.state_mut().open_online(address, "main", Access::Own);
    settle(&mut h);
    assert!(h.state().is_online() && h.state().is_restricted());
    assert_ne!(bench.folder(), before);
    drop(h);
    // It writes all it remembers.
    let near = bench.place.0.join("near");
    std::fs::create_dir_all(&near).unwrap();
    other.state_mut().open_folder(near);
    settle(&mut other);
    drop(other);
    let h = bench.again();
    assert!(h.state().is_restricted());
}

#[cfg(unix)]
#[test]
fn a_terminal_in_a_project_keeps_it_on_the_shelf() {
    let bench = Bench::new("shelf-terminal");
    let mut h = bench.opened();
    h.state_mut().run(CommandId::TrustFolder);
    settle(&mut h);
    h.state_mut().run(CommandId::NewTerminal);
    h.run_steps(5);
    settle(&mut h);
    shelf(&mut h);
    click(&mut h, "Remove…");
    assert!(sees(&h, "A terminal is open in this project."));
    assert!(h.state().is_online());
    h.state_mut().run(CommandId::KillTerminal);
    settle(&mut h);
    click(&mut h, "Remove…");
    assert!(sees(&h, "Remove app from this computer?"), "{}", drawn(&h));
}

#[test]
fn a_neovim_that_does_not_answer_keeps_the_project() {
    if vyron_nvim::find_program("", &vyron_nvim::NeovideConfig::default()).is_none() {
        eprintln!("no nvim: skipped");
        return;
    }
    let bench = Bench::new("shelf-neovim");
    let mut h = bench.opened();
    let lib = bench.folder().join(LIB);
    h.state_mut().run(CommandId::TrustFolder);
    settle(&mut h);
    h.state_mut()
        .change_settings(|s| s.neovim.args = vec!["--clean".into(), "-n".into()]);
    h.state_mut().run(CommandId::ToggleNeovim);
    until(&mut h, "Neovim starts", |wb| {
        wb.neovim_screen().is_some_and(|s| s.contains('~'))
    });
    h.state_mut().open_path(lib.clone());
    until(&mut h, "the file", |wb| {
        wb.neovim_screen().is_some_and(|s| s.contains("pub fn one"))
    });
    shelf(&mut h);
    click(&mut h, "Remove…");
    assert!(sees(&h, "Remove app from this computer?"), "{}", drawn(&h));
    close(&mut h);
    close(&mut h);
    // It is busy with something of its own.
    h.get_by_role_and_label(egui::Role::MultilineTextInput, "Neovim")
        .click();
    h.step();
    h.event(egui::Event::Text(":lua vim.uv.sleep(20000)".into()));
    h.run_steps(3);
    h.key_press(Key::Enter);
    h.run_steps(5);
    std::thread::sleep(std::time::Duration::from_millis(300));
    shelf(&mut h);
    click(&mut h, "Remove…");
    let start = std::time::Instant::now();
    while !sees(&h, "Save your open files first.") {
        assert!(start.elapsed().as_secs() < 15, "{}", drawn(&h));
        h.run_steps(2);
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(h.state().is_online() && lib.is_file());
}

#[test]
fn the_list_says_all_that_is_only_here() {
    let bench = Bench::new("shelf-says");
    bench
        .host
        .change("Logs", &[(".gitignore", Some(b"*.log\n"))]);
    let mut h = bench.opened();
    let folder = bench.folder();
    shelf(&mut h);
    assert!(sees(&h, "Everything is published"), "{}", drawn(&h));
    close(&mut h);
    std::fs::write(folder.join("debug.log"), "log\n").unwrap();
    for open in [true, false] {
        if !open {
            h.state_mut().run(CommandId::CloseFolder);
            settle(&mut h);
        }
        shelf(&mut h);
        assert!(!sees(&h, "Everything is published"), "{}", drawn(&h));
        assert!(sees(&h, "Nothing to publish, but not everything is online"));
        assert!(sees(&h, "which is only on this computer: debug.log"));
        close(&mut h);
    }
    std::fs::remove_file(folder.join("debug.log")).unwrap();
    h.state_mut().open_path(folder.join(LIB));
    settle(&mut h);
    type_text(&mut h, "typed\n");
    shelf(&mut h);
    assert!(!sees(&h, "Everything is published"), "{}", drawn(&h));
    assert!(sees(&h, "Has text that is not saved"), "{}", drawn(&h));
    // How it ended is in the window too: the status bar is behind it.
    click(&mut h, "Get the whole history");
    settle(&mut h);
    let said = h.query_all_by_label_contains("The history is here.");
    assert!(said.count() > 0, "{}", drawn(&h));
}

#[test]
fn a_file_neovim_keeps_out_of_sight_keeps_the_project() {
    if vyron_nvim::find_program("", &vyron_nvim::NeovideConfig::default()).is_none() {
        eprintln!("no nvim: skipped");
        return;
    }
    let bench = Bench::new("shelf-hidden");
    let mut h = bench.opened();
    let lib = bench.folder().join(LIB);
    let dir = copy_dir(&bench);
    h.state_mut().run(CommandId::TrustFolder);
    settle(&mut h);
    // Its files are only looked at: another project is the one open.
    let near = bench.place.0.join("near");
    std::fs::create_dir_all(&near).unwrap();
    h.state_mut().open_folder(near.clone());
    h.state_mut().run(CommandId::TrustFolder);
    settle(&mut h);
    let near = near.join("near.txt");
    std::fs::write(&near, "near this one\n").unwrap();
    h.state_mut()
        .change_settings(|s| s.neovim.args = vec!["--clean".into(), "-n".into()]);
    h.state_mut().run(CommandId::ToggleNeovim);
    until(&mut h, "Neovim starts", |wb| {
        wb.neovim_screen().is_some_and(|s| s.contains('~'))
    });
    h.state_mut().open_path(lib.clone());
    until(&mut h, "the file", |wb| {
        wb.neovim_screen().is_some_and(|s| s.contains("pub fn one"))
    });
    h.get_by_role_and_label(egui::Role::MultilineTextInput, "Neovim")
        .click();
    h.step();
    h.event(egui::Event::Text("ityped".into()));
    until(&mut h, "the text", |wb| {
        wb.neovim_screen().is_some_and(|s| s.contains("typed"))
    });
    h.key_press(Key::Escape);
    h.run_steps(5);
    // Behind another file, then with Neovim set aside.
    h.state_mut().open_path(near);
    until(&mut h, "the other file", |wb| {
        wb.neovim_screen()
            .is_some_and(|s| s.contains("near this one"))
    });
    let mut other = bench.window();
    // It opens what was open the last time.
    other.state_mut().run(CommandId::CloseFolder);
    settle(&mut other);
    assert!(!other.state().is_online());
    shelf(&mut other);
    for aside in [false, true] {
        if aside {
            // Nobody trusted this folder.
            let new = bench.place.0.join("new");
            std::fs::create_dir_all(&new).unwrap();
            h.state_mut().open_folder(new);
            settle(&mut h);
            assert!(!h.state().neovim_running());
        }
        click(&mut other, "Remove…");
        assert!(
            sees(&other, "Another window of VYRON uses this project"),
            "{}",
            drawn(&other)
        );
        assert!(dir.is_dir());
    }
    // This window knows it too.
    shelf(&mut h);
    assert!(sees(&h, "Has text that is not saved"), "{}", drawn(&h));
    click(&mut h, "Update");
    assert!(
        sees(&h, "This update needs you to decide."),
        "{}",
        drawn(&h)
    );
    click(&mut h, "Remove…");
    assert!(sees(&h, "Save your open files first."), "{}", drawn(&h));
    assert!(lib.is_file());
}
