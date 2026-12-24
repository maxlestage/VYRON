//! An online project opened to download only some of its folders: from the
//! window that opens it to what the server gets of it.

use super::online::{
    Bench, Window, click, close, do_not_keep, drawn, enter, host, made_up_token, message, press,
    sees, write,
};
use super::online_parts::{GUIDE, PAGE, TEXT, bench, disk, download, light, run, text};
use crate::common::*;
use egui::{Key, Role};
use egui_kittest::kittest::{NodeT, Queryable, by};
use host::{Host, Mood, Server, can_serve, told};
use vyron_core::{CommandId, Locale};
use vyron_git::online::{Access, Address, Copy, Secret};

const TITLE: &str = "Folders to download";

/// The window that opens a project, on the choice of its branch.
fn on_branches(bench: &Bench, server: &Server, token: &str) -> Window {
    let mut h = bench.window();
    h.state_mut().run(CommandId::OpenOnlineProject);
    h.run();
    write(&mut h, "Address of the project", &server.url("app.git"));
    if !sees(&h, "is in the keychain") {
        h.get_by_label("An access token").click();
        h.run();
        write(&mut h, "Token", token);
    }
    click(&mut h, "See the branches");
    assert!(sees(&h, "Open app, branch main"), "{}", message(&h));
    h
}

/// The folders drawn, as a screen reader names them, and whether each is
/// ticked.
fn folders(h: &Window) -> Vec<(String, bool)> {
    let boxes = h.query_all_by(|n| n.role() == Role::CheckBox);
    let boxes = boxes.filter_map(|n| {
        let node = n.accesskit_node();
        let ticked = node.toggled() == Some(egui::accesskit::Toggled::True);
        Some((node.label()?, ticked))
            .filter(|(name, _)| name.contains(", ") || name.contains(" — "))
    });
    boxes.collect()
}

fn names(h: &Window) -> Vec<String> {
    folders(h).into_iter().map(|(name, _)| name).collect()
}

/// Clicks on the row of a folder.
#[track_caller]
fn tick(h: &mut Window, name: &str) {
    let start = format!("{name}, ");
    let found = h.query_all_by(|n| n.role() == Role::CheckBox).find(|n| {
        let label = n.accesskit_node().label();
        label.is_some_and(|label| label.starts_with(&start))
    });
    found.unwrap_or_else(|| panic!("no {name}")).click();
    h.run_steps(2);
}

fn key(h: &mut Window, key: Key) {
    h.key_press(key);
    h.run_steps(2);
}

#[test]
fn a_project_is_opened_light_changed_and_published() {
    if !can_serve() {
        return;
    }
    let bench = bench("folders-path");
    let token = made_up_token();
    let server = Server::new(&bench.host, "git", &token);
    let mut h = on_branches(&bench, &server, &token);
    assert!(sees(&h, "For a very large project: you see everything"));
    click(&mut h, "Choose folders…");
    assert!(h.state().is_online(), "{}", message(&h));
    bench.known_to_git();
    // Only what is at the root is here, and the rest is to be chosen.
    let files = disk(&bench);
    assert_eq!(files.len(), 2, "{:?}", files.keys());
    assert!(sees(&h, TITLE));
    assert!(sees(&h, "The server does not tell their size"));
    let all = ["docs, 3 files", "solo.d, 1 file", "src, 2 files"];
    assert_eq!(names(&h), all);
    assert!(folders(&h).iter().all(|(_, ticked)| !ticked));

    // With the keyboard alone: the list, a folder that shows its own.
    key(&mut h, Key::ArrowDown);
    key(&mut h, Key::ArrowRight);
    assert_eq!(names(&h)[..2], ["docs, 3 files", "docs/old, 1 file"]);
    key(&mut h, Key::ArrowDown);
    key(&mut h, Key::Space);
    assert!(sees(&h, "Download 1 file"));
    key(&mut h, Key::ArrowLeft);
    key(&mut h, Key::Space);
    assert!(sees(&h, "Download 3 files"), "with those it has");
    assert_eq!(
        folders(&h)[..2],
        [
            ("docs, 3 files".into(), true),
            ("docs/old, 1 file".into(), true)
        ]
    );
    key(&mut h, Key::Enter);
    settle(&mut h);
    assert!(!sees(&h, TITLE), "it is done");
    let said = message(&h);
    assert!(said.starts_with("Downloaded: docs/guide.md"), "{said}");
    assert_eq!(
        std::fs::read_to_string(bench.folder().join(GUIDE)).unwrap(),
        TEXT
    );
    assert!(!bench.folder().join("src").exists());

    // Another file is seen, and is not empty.
    h.state_mut().open_path(bench.folder().join("src/lib.rs"));
    settle(&mut h);
    assert!(sees(&h, PAGE));

    // Changed and published: the others' files are as they were.
    h.state_mut().open_path(bench.folder().join(GUIDE));
    settle(&mut h);
    let doc = h.state_mut().active_document_mut().unwrap();
    doc.buffer.insert("Nora was here\n");
    run(&mut h, CommandId::Save);
    run(&mut h, CommandId::PublishOnline);
    write(&mut h, "What did you change?", "Sign the guide");
    click(&mut h, "Check before publishing");
    click(&mut h, "app, branch sign-the-guide");
    assert!(sees(&h, "Published on the branch"), "{}", message(&h));
    let says = |what: &str| bench.host.says(&["diff", "--stat=200", "main", what]);
    let changed = says("sign-the-guide");
    assert!(changed.contains("docs/guide.md"), "{changed}");
    assert!(changed.contains("1 file changed, 1 insertion"), "{changed}");
}

#[test]
fn a_copy_already_there_is_chosen_from_again() {
    if !can_serve() {
        return;
    }
    let bench = bench("folders-again");
    let token = made_up_token();
    let server = Server::new(&bench.host, "git", &token);
    let mut h = on_branches(&bench, &server, &token);
    click(&mut h, "Choose folders…");
    // What is ticked and closed is not downloaded.
    tick(&mut h, "docs");
    close(&mut h);
    assert!(!sees(&h, TITLE) && !bench.folder().join("docs").exists());
    run(&mut h, CommandId::CloseFolder);
    drop(h);
    let mut h = on_branches(&bench, &server, &token);
    click(&mut h, "Choose folders…");
    assert!(sees(&h, "is already on this computer"), "{}", message(&h));
    click(&mut h, "Resume my work");
    assert!(h.state().is_online());
    assert!(sees(&h, TITLE), "what was asked for");
    assert!(folders(&h).iter().all(|(_, ticked)| !ticked));
}

#[test]
fn a_server_that_cannot_send_in_parts_still_opens_the_project() {
    if !can_serve() {
        return;
    }
    let bench = bench("folders-no-filter");
    let key = ["config", "uploadpack.allowFilter", "false"];
    told(&bench.host.home.0, &bench.host.bare(), &key);
    let token = made_up_token();
    let server = Server::new(&bench.host, "git", &token);
    let mut h = on_branches(&bench, &server, &token);
    click(&mut h, "Choose folders…");
    assert!(sees(
        &h,
        "This server cannot send a project in parts. Open it whole."
    ));
    assert!(!h.state().is_online() && Copy::list(&bench.paths().online).is_empty());
    // The button for that is beside.
    click(&mut h, "Open app, branch main");
    assert!(h.state().is_online(), "{}", message(&h));
    assert!(bench.folder().join(GUIDE).is_file());
    assert!(!sees(&h, TITLE));
    run(&mut h, CommandId::OnlineFolders);
    assert!(message(&h).contains("are already on this computer"));
}

#[test]
fn a_download_of_folders_can_be_stopped_and_asked_again() {
    if !can_serve() {
        return;
    }
    let bench = bench("folders-stop");
    let token = made_up_token();
    let server = Server::new(&bench.host, "git", &token);
    let mut h = on_branches(&bench, &server, &token);
    click(&mut h, "Choose folders…");
    tick(&mut h, "docs");
    server.set(Mood::Stalls);
    press(&mut h, "Download 3 files");
    let stop = |h: &Window| h.query_all_by_label("Cancel").count();
    for _ in 0..200 {
        if stop(&h) > 0 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
        h.step();
    }
    // One thing at a time. The explorer says it too, behind the window.
    assert!(!sees(&h, "Download everything"));
    assert_eq!(stop(&h), 2);
    h.query_all_by_label("Cancel").last().unwrap().click();
    h.run_steps(2);
    // Over before the server answers again: what came whole would stay.
    settle(&mut h);
    server.set(Mood::Good);
    assert!(sees(&h, TITLE), "{}\n{}", message(&h), drawn(&h));
    assert!(!bench.folder().join("docs").exists(), "{}", drawn(&h));
    // What was ticked still is; without the server, the window says why.
    server.set(Mood::Down);
    click(&mut h, "Download 3 files");
    assert!(sees(&h, TITLE));
    assert!(sees(&h, "The server cannot be reached."), "{}", message(&h));
    server.set(Mood::Good);
    click(&mut h, "Download 3 files");
    assert!(!sees(&h, TITLE) && bench.folder().join(GUIDE).is_file());
}

#[test]
fn thousands_of_folders_are_searched_and_only_those_in_view_are_drawn() {
    let bench = Bench::new("folders-many");
    for n in 0..3000 {
        let file = format!("packages/part-{n:04}/src/lib.rs");
        bench.host.write(&file, Some(b"pub fn one() {}\n"));
    }
    bench.host.commit("Many");
    bench.host.send("main");
    let mut h = light(&bench, &["src"]);
    run(&mut h, CommandId::OnlineFolders);
    assert!(sees(&h, TITLE));
    assert_eq!(names(&h)[0], "packages, 3000 files");
    assert_eq!(
        folders(&h)[1],
        ("src, Already on this computer".into(), true)
    );
    // One that is here is not to be changed.
    tick(&mut h, "src");
    assert!(folders(&h)[1].1);
    key(&mut h, Key::ArrowUp);
    key(&mut h, Key::ArrowRight);
    let drawn = names(&h).len();
    assert!((8..60).contains(&drawn), "{drawn}");
    key(&mut h, Key::PageDown);
    key(&mut h, Key::PageDown);
    assert!(!names(&h).contains(&"packages, 3000 files".to_owned()));
    // The search: by its own name, wherever it is.
    write(&mut h, "Find a folder", "PART-29");
    assert_eq!(names(&h)[0], "packages/part-2900, 1 file");
    enter(&mut h, "Find a folder", "42");
    assert_eq!(names(&h), ["packages/part-2942, 1 file"]);
    key(&mut h, Key::ArrowDown);
    key(&mut h, Key::Space);
    assert!(sees(&h, "Download 1 file"));
    enter(&mut h, "Find a folder", "x");
    assert!(sees(&h, "No folder has this name.") && names(&h).is_empty());
    // Escape empties the search, and what was ticked stays.
    close(&mut h);
    assert!(sees(&h, TITLE) && names(&h)[0].starts_with("packages, "));
    click(&mut h, "Download 1 file");
    let here = bench.folder().join("packages");
    assert_eq!(std::fs::read_dir(here).unwrap().count(), 1);
    close(&mut h);
}

#[test]
fn the_card_says_what_is_online_only_and_downloads_everything() {
    let bench = bench("folders-card");
    let mut h = light(&bench, &["src"]);
    // Whether it is trusted or not: nothing is run.
    for restricted in [true, false] {
        run(&mut h, CommandId::ShowGit);
        if h.state().is_restricted() != restricted {
            run(&mut h, CommandId::TrustFolder);
        }
        assert_eq!(h.state().is_restricted(), restricted);
        assert!(sees(&h, "4 files are online only."), "{restricted}");
        click(&mut h, "Choose folders…");
        assert!(sees(&h, TITLE), "{restricted}");
        close(&mut h);
    }
    click(&mut h, "Download everything");
    assert!(!sees(&h, "are online only."));
    assert!(message(&h).starts_with("Downloaded: docs/guide.md"));
    assert!(bench.folder().join("solo.d/one/only.txt").is_file());
    // It is a project as any other.
    run(&mut h, CommandId::OnlineFolders);
    assert!(!sees(&h, TITLE));
    assert!(message(&h).contains("are already on this computer"));
    assert!(!Copy::list(&bench.paths().online)[0].light);
    run(&mut h, CommandId::ShowOnlineProjects);
    assert!(!sees(&h, "Partly on this computer"));
}

#[test]
fn the_last_folder_makes_the_project_an_ordinary_one() {
    let bench = bench("folders-last");
    let mut h = light(&bench, &["src"]);
    run(&mut h, CommandId::ShowOnlineProjects);
    assert!(sees(&h, "Partly on this computer"));
    assert!(sees(&h, "Only some of its files are on this computer."));
    close(&mut h);
    run(&mut h, CommandId::OnlineFolders);
    tick(&mut h, "docs");
    tick(&mut h, "solo.d");
    click(&mut h, "Download 4 files");
    assert!(!Copy::list(&bench.paths().online)[0].light);
    run(&mut h, CommandId::ShowGit);
    assert!(!sees(&h, "online only"));
}

#[test]
fn a_tool_that_reads_everything_leads_to_the_folders() {
    let bench = bench("folders-tool");
    let mut h = light(&bench, &["src"]);
    run(&mut h, CommandId::ShowSecretHistory);
    assert!(sees(&h, TITLE), "{}", message(&h));
    assert!(sees(&h, "This tool reads all the files of the project"));
    // Opened by the person, it says nothing of a tool.
    close(&mut h);
    run(&mut h, CommandId::OnlineFolders);
    assert!(sees(&h, "For a very large project: you see everything"));
}

#[test]
fn a_file_never_seen_is_compared_then_published() {
    let bench = bench("folders-compare");
    let mut h = light(&bench, &["src"]);
    // A program writes over one that is only online.
    let guide = bench.folder().join(GUIDE);
    std::fs::create_dir_all(guide.parent().unwrap()).unwrap();
    std::fs::write(&guide, format!("{TEXT}Mine\n")).unwrap();
    run(&mut h, CommandId::PublishOnline);
    assert!(sees(&h, "you have not seen its online version"));
    // Without the host, it says why there.
    let gone = bench.host.bare().with_extension("gone");
    std::fs::rename(bench.host.bare(), &gone).unwrap();
    let ask = "Download the online version and compare";
    click(&mut h, ask);
    assert!(sees(&h, "you have not seen its online version"));
    assert!(sees(&h, "the project"), "{}", message(&h));
    std::fs::rename(&gone, bench.host.bare()).unwrap();
    click(&mut h, ask);
    assert!(!sees(&h, "you have not seen its online version"));
    let shown = drawn(&h);
    assert!(
        shown.contains("Mine") && shown.contains("## Plan"),
        "{shown}"
    );
    assert!(
        std::fs::read_to_string(&guide).unwrap().ends_with("Mine\n"),
        "the work of the person stays"
    );
    // Now it can go, and it alone.
    write(&mut h, "What did you change?", "Mine");
    click(&mut h, "Check before publishing");
    click(&mut h, "Publish 1 file to app, branch mine");
    assert!(sees(&h, "Published on the branch"), "{}", message(&h));
    assert!(
        bench
            .host
            .says(&["show", "mine:docs/guide.md"])
            .ends_with("Mine")
    );
    assert_eq!(bench.host.says(&["show", "mine:docs/notes.md"]), "# Notes");
}

#[test]
fn what_moved_away_leads_to_the_folders_and_the_undo_is_told() {
    let bench = bench("folders-moved");
    let mut h = light(&bench, &["src"]);
    let lib = std::fs::read(bench.folder().join("src/lib.rs")).unwrap();
    let moved: [(&str, Option<&[u8]>); 2] = [("src/lib.rs", None), ("docs/lib.rs", Some(&lib))];
    bench.host.change("Moved", &moved);
    run(&mut h, CommandId::GitPull);
    assert!(sees(
        &h,
        "Moved online to a folder you did not download: docs/lib.rs"
    ));
    click(&mut h, "Choose folders…");
    assert!(sees(&h, TITLE), "{}", drawn(&h));
    let ends = "After this download, you can no longer put your work back";
    assert!(sees(&h, ends));
    tick(&mut h, "docs");
    click(&mut h, "Download 4 files");
    assert!(bench.folder().join("docs/lib.rs").is_file());
    run(&mut h, CommandId::OnlineFolders);
    assert!(!sees(&h, ends), "it is done");
}

#[test]
fn an_update_from_the_list_says_what_moved_away() {
    let bench = bench("folders-shelf");
    let h = light(&bench, &["src"]);
    drop(h);
    let lib: [(&str, Option<&[u8]>); 2] = [
        ("src/lib.rs", None),
        ("docs/lib.rs", Some(b"// See docs/guide.md:3:1.\n")),
    ];
    bench.host.change("Moved", &lib);
    let mut h = bench.window();
    run(&mut h, CommandId::ShowOnlineProjects);
    click(&mut h, "Update");
    assert!(sees(
        &h,
        "app now has the latest version. Moved online to a folder"
    ));
}

#[test]
fn a_project_with_files_at_its_root_alone_is_an_ordinary_one() {
    if !can_serve() {
        return;
    }
    let mut bench = Bench::new("folders-none");
    bench.host = Host::new("folders-root", &[("a.txt", b"a\n")]);
    let token = made_up_token();
    let server = Server::new(&bench.host, "git", &token);
    let mut h = on_branches(&bench, &server, &token);
    click(&mut h, "Choose folders…");
    assert!(h.state().is_online(), "{}", message(&h));
    assert!(!sees(&h, TITLE));
    assert!(!Copy::list(&bench.paths().online)[0].light);
}

#[test]
fn the_window_fits_a_small_screen_in_three_languages() {
    let bench = bench("folders-small");
    let long: [(&str, Option<&[u8]>); 1] = [(
        "a-very-long-name-of-a-folder-that-goes-on/and-on-for-as-long-as-one-can-write/x.txt",
        Some(b"x\n"),
    )];
    bench.host.change("Long", &long);
    let mut h = light(&bench, &["src"]);
    h.set_size(egui::vec2(700.0, 460.0));
    run(&mut h, CommandId::OnlineFolders);
    for (locale, labels) in [
        (
            Locale::En,
            [
                "Folders to download",
                "Find a folder",
                "Download everything",
            ],
        ),
        (
            Locale::Fr,
            [
                "Dossiers à télécharger",
                "Chercher un dossier",
                "Tout télécharger",
            ],
        ),
        (
            Locale::Es,
            [
                "Carpetas para descargar",
                "Buscar una carpeta",
                "Descargar todo",
            ],
        ),
    ] {
        h.state_mut()
            .change_settings(|s| s.appearance.locale = Some(locale));
        settle(&mut h);
        for label in labels {
            let node = h.query_all(by().label_contains(label)).next();
            let rect = node.unwrap_or_else(|| panic!("no {label}")).rect();
            assert!(
                rect.left() >= 0.0 && rect.right() <= 700.0 && rect.bottom() <= 460.0,
                "{label}: {rect:?}"
            );
        }
        assert!(names(&h).len() >= 3, "{locale:?}");
    }
}

#[test]
fn a_page_still_downloads_its_file_beside_the_card() {
    let bench = bench("folders-page");
    let mut h = light(&bench, &["src"]);
    run(&mut h, CommandId::ShowGit);
    h.state_mut().open_path(bench.folder().join(GUIDE));
    settle(&mut h);
    download(&mut h);
    assert_eq!(text(&h), TEXT);
    assert!(sees(&h, "3 files are online only."));
}

/// A project large enough for Git to tell how much of it came, being opened
/// from a server that stopped in the middle.
fn stalled(bench: &Bench, server: &Server, token: &str) -> Window {
    let mut h = on_branches(bench, server, token);
    server.set(Mood::Stalls);
    press(&mut h, "Open app, branch main");
    let files_come = |h: &Window| sees(h, "Receiving the files") || sees(h, " received");
    for _ in 0..500 {
        if files_come(&h) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
        h.step();
    }
    assert!(files_come(&h) && !sees(&h, HINT), "{}", drawn(&h));
    h
}

/// The same project, sent to the server.
fn make_large(bench: &Bench) {
    let mut noise = Vec::new();
    let mut n = 1u32;
    while noise.len() < 6 << 20 {
        n = n.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        noise.extend(n.to_be_bytes());
    }
    bench.host.write("film/one.bin", Some(&noise));
    // Git tells it only of what has more than a few files.
    for n in 0..150 {
        let text = format!("{n}\n");
        (bench.host).write(&format!("film/titles/{n}.txt"), Some(text.as_bytes()));
    }
    bench.host.commit("Large");
    bench.host.send("main");
}

/// What is offered of a project that takes long.
const HINT: &str = "You can stop and download only some folders.";

/// The clock of the window, 16 seconds later.
fn later(h: &mut Window) {
    let now = h.ctx.input(|i| i.time);
    h.input_mut().time = Some(now + 16.0);
    h.step();
    h.input_mut().time = None;
    h.run_steps(2);
}

/// Waits for the project to be stopped, the server still saying nothing.
fn until_stopped(h: &mut Window) {
    for _ in 0..500 {
        if !sees(h, "Stopping…") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
        h.step();
    }
    assert!(!sees(h, "Stopping…"), "{}", drawn(h));
}

#[test]
fn what_a_server_cannot_do_is_not_offered() {
    if !can_serve() {
        return;
    }
    let bench = bench("folders-hint-none");
    make_large(&bench);
    let key = ["config", "uploadpack.allowFilter", "false"];
    told(&bench.host.home.0, &bench.host.bare(), &key);
    let token = made_up_token();
    let server = Server::new(&bench.host, "git", &token);
    let mut h = stalled(&bench, &server, &token);
    later(&mut h);
    // The time for the server to say what it can do, and more.
    for _ in 0..100 {
        std::thread::sleep(std::time::Duration::from_millis(20));
        h.step();
        assert!(!sees(&h, HINT), "{}", drawn(&h));
    }
    press(&mut h, "Cancel");
    until_stopped(&mut h);
    server.set(Mood::Good);
}

#[test]
fn a_project_that_takes_long_can_be_stopped_to_choose_its_folders() {
    if !can_serve() {
        return;
    }
    let bench = bench("folders-hint");
    make_large(&bench);
    let token = made_up_token();
    let server = Server::new(&bench.host, "git", &token);
    let mut h = stalled(&bench, &server, &token);
    // Not at once: most projects come in a few seconds.
    let now = h.ctx.input(|i| i.time);
    h.input_mut().time = Some(now + 16.0);
    h.step();
    h.input_mut().time = None;
    // The server is asked first whether it can send only some of them.
    for _ in 0..500 {
        if sees(&h, HINT) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
        h.step();
    }
    assert!(sees(&h, HINT), "{}", drawn(&h));
    assert!(sees(&h, "What was already received will be lost."));
    // The window grew for it: the button is where it will be clicked.
    h.run_steps(2);
    press(&mut h, "Stop and choose folders");
    // Git is stopped before the server answers again.
    until_stopped(&mut h);
    server.set(Mood::Good);
    settle(&mut h);
    assert!(h.state().is_online(), "{}", message(&h));
    assert!(sees(&h, TITLE) && !bench.folder().join("film").exists());
    assert_eq!(names(&h)[1], "film, 151 files");
}

#[test]
fn what_was_ticked_is_found_again_after_a_token_is_given() {
    if !can_serve() {
        return;
    }
    let bench = bench("folders-token");
    let token = made_up_token();
    let server = Server::new(&bench.host, "git", &token);
    let mut h = bench.window();
    let address = Address::parse(&server.url("app.git")).unwrap();
    let access = Access::token(&address, None, Secret::new(&token).unwrap()).unwrap();
    (h.state_mut())
        .open_online_light(&address, "main", &["src".into()], &access)
        .unwrap();
    settle(&mut h);
    run(&mut h, CommandId::OnlineFolders);
    tick(&mut h, "docs");
    click(&mut h, "Download 3 files");
    assert!(sees(&h, TITLE) && sees(&h, "This server asks who you are."));
    click(&mut h, "Give a token…");
    write(&mut h, "Token", &token);
    do_not_keep(&mut h);
    click(&mut h, "See the branches");
    close(&mut h);
    run(&mut h, CommandId::OnlineFolders);
    click(&mut h, "Download 3 files");
    assert!(!sees(&h, TITLE), "{}", message(&h));
    assert!(bench.folder().join(GUIDE).is_file());
    // Once it is done, the next choice begins with nothing.
    run(&mut h, CommandId::OnlineFolders);
    assert_eq!(names(&h).len(), 3);
    assert!(!sees(&h, "Download 1 file"));
}
