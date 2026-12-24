//! What the editor, the preview, the tasks and the assistant do with the
//! files of an online project that were not downloaded: none is taken for a
//! file that does not exist.

use super::online::{
    Window, click, close, do_not_keep, drawn, host, made_up_token, message, press, sees, write,
};
use super::online_parts::{
    GUIDE, PAGE, answering, bench, disk, download, go_to_file, light, run, text,
};
use crate::common::*;
use egui::{Event, Key, Role};
use egui_kittest::kittest::Queryable;
use host::{Mood, Server, can_serve};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::Arc;
use vyron_core::CommandId;
use vyron_git::online::{Access, Address, Secret};
use vyron_panel::host::Host as _;

const TITLE: &str = "Folders to download";

/// Opens a file of the project.
#[track_caller]
fn open(h: &mut Window, path: &Path) {
    h.state_mut().open_path(path.to_path_buf());
    settle(h);
    let shown = h.state().active_document().and_then(|d| d.path.clone());
    // Two ways to write one path, on Windows.
    let real = |path: &Path| std::fs::canonicalize(path).unwrap();
    assert_eq!(shown.map(|p| real(&p)), Some(real(path)), "{}", message(h));
}

/// Opens the project with a token the window does not keep: the next download
/// is refused.
fn without_token(bench: &super::online::Bench, server: &Server, token: &str) -> Window {
    let mut h = bench.window();
    let address = Address::parse(&server.url("app.git")).unwrap();
    let access = Access::token(&address, None, Secret::new(token).unwrap()).unwrap();
    (h.state_mut())
        .open_online_light(&address, "main", &["src".into()], &access)
        .unwrap();
    settle(&mut h);
    h
}

#[test]
fn a_pasted_picture_leaves_the_names_that_are_only_online() {
    let bench = bench("unread-picture");
    let picture: (&str, Option<&[u8]>) = ("docs/images/mine-1.png", Some(b"picture"));
    bench.host.change("Picture", &[picture]);
    let mut h = light(&bench, &["src"]);
    let docs = bench.folder().join("docs");
    std::fs::create_dir(&docs).unwrap();
    std::fs::write(docs.join("mine.md"), "").unwrap();
    open(&mut h, &docs.join("mine.md"));
    let paste = |h: &mut Window| {
        let image = egui::ColorImage::new([2, 2], vec![egui::Color32::RED; 4]);
        h.event(Event::PasteImage(Arc::new(image)));
        h.run_steps(2);
        settle(h);
    };
    h.key_press(Key::Home);
    paste(&mut h);
    assert_eq!(text(&h), "![](images/mine-2.png)", "{}", message(&h));
    assert!(docs.join("images/mine-2.png").is_file());
    assert!(!docs.join("images/mine-1.png").exists());
}

#[test]
fn a_picture_is_not_pasted_where_a_file_is_in_the_way() {
    let bench = bench("unread-picture-file");
    let file: (&str, Option<&[u8]>) = ("docs/images", Some(b"a file\n"));
    bench.host.change("Images", &[file]);
    let mut h = light(&bench, &["src"]);
    let docs = bench.folder().join("docs");
    std::fs::create_dir(&docs).unwrap();
    std::fs::write(docs.join("mine.md"), "").unwrap();
    open(&mut h, &docs.join("mine.md"));
    let before = disk(&bench);
    let image = egui::ColorImage::new([2, 2], vec![egui::Color32::RED; 4]);
    h.event(Event::PasteImage(Arc::new(image)));
    h.run_steps(2);
    settle(&mut h);
    assert!(
        message(&h).contains("docs/images already exists online"),
        "{}",
        message(&h)
    );
    assert_eq!(text(&h), "");
    assert_eq!(disk(&bench), before);
}

#[test]
fn a_tool_does_not_save_over_what_is_only_online() {
    let bench = bench("unread-save-place");
    drop(light(&bench, &["src"]));
    let folder = bench.folder();
    let free = folder.join("docs/new.md");
    let mut h = answering(&bench, &[folder.join(GUIDE), free.clone()]);
    assert_eq!(h.state_mut().save_place("guide.md"), None);
    assert!(
        message(&h).contains("docs/guide.md already exists online"),
        "{}",
        message(&h)
    );
    assert_eq!(h.state_mut().save_place("new.md"), Some(free));
}

#[test]
fn a_file_whose_online_version_is_not_here_is_not_shown_as_new() {
    let bench = bench("unread-differences");
    let mut h = light(&bench, &["src"]);
    let guide = bench.folder().join(GUIDE);
    std::fs::create_dir(bench.folder().join("docs")).unwrap();
    std::fs::write(&guide, "# Guide\n\nMine.\n").unwrap();
    open(&mut h, &guide);
    run(&mut h, CommandId::GitDiff);
    // Git is not asked anything of a project nobody trusted.
    assert!(sees(&h, "trust it (banner of the explorer) to compare"));
    assert!(!sees(&h, "in green what was added"), "{}", drawn(&h));
    run(&mut h, CommandId::TrustFolder);
    let why = "you have not seen its online version";
    assert!(sees(&h, why), "{}", drawn(&h));
    click(&mut h, "Download the online version and compare");
    assert!(!sees(&h, why), "{}", drawn(&h));
    let seen = drawn(&h);
    assert!(
        seen.contains("Written online.") && seen.contains("Mine."),
        "{seen}"
    );
    assert_eq!(
        std::fs::read_to_string(&guide).unwrap(),
        "# Guide\n\nMine.\n"
    );
    close(&mut h);
    // One that Git does not know is new, as before.
    let new = bench.folder().join("new.md");
    std::fs::write(&new, "New.\n").unwrap();
    open(&mut h, &new);
    run(&mut h, CommandId::GitDiff);
    assert!(!sees(&h, why) && drawn(&h).contains("New."));
}

/// Renames the Markdown title of a line.
fn rename_title(h: &mut Window, line: usize, name: &str) {
    let doc = h.state_mut().active_document_mut().unwrap();
    let at = doc.buffer.position_at(line, 3);
    doc.buffer.set_caret(at, false);
    h.state_mut().run(CommandId::RenameSymbol);
    h.run_steps(2);
    h.event(Event::Text(name.into()));
    h.run_steps(2);
    h.key_press(Key::Enter);
    settle(h);
}

#[test]
fn the_links_of_markdown_say_which_files_were_not_read() {
    let bench = bench("unread-links");
    let mut h = light(&bench, &["src"]);
    let folder = bench.folder();
    let start = folder.join("START.md");
    open(&mut h, &start);
    // Of the four that are only online, three are of Markdown.
    let left_out = "3 files of the project are not on this computer";
    run(&mut h, CommandId::FindReferences);
    let said = message(&h);
    assert!(
        said.starts_with("No use found.") && said.contains(left_out),
        "{said}"
    );
    std::fs::write(folder.join("here.md"), "[start](START.md#app)\n").unwrap();
    run(&mut h, CommandId::FindReferences);
    assert!(sees(&h, "Uses of"), "{}", drawn(&h));
    assert!(sees(&h, left_out), "{}", drawn(&h));
    close(&mut h);
    rename_title(&mut h, 0, "Shop");
    let said = message(&h);
    assert!(
        said.starts_with("Title renamed") && said.contains(left_out),
        "{said}"
    );
    run(&mut h, CommandId::Save);

    // The file itself, renamed in the explorer.
    let moved = |h: &mut Window, from: &str, to: &str| {
        run(h, CommandId::ShowExplorer);
        h.get_by_role_and_label(Role::Button, from)
            .click_secondary();
        h.run_steps(2);
        h.get_by_label("Rename…").click();
        h.run_steps(2);
        h.event(Event::Text(to.into()));
        h.run_steps(2);
        h.key_press(Key::Enter);
        settle(h);
    };
    moved(&mut h, "START.md", "BEGIN");
    assert!(folder.join("BEGIN.md").is_file(), "{}", message(&h));
    let said = message(&h);
    assert!(
        said.starts_with("Markdown links updated: 1") && said.contains(left_out),
        "{said}"
    );
    // Those that lead to this one can all be online.
    moved(&mut h, "here.md", "there");
    let said = message(&h);
    assert!(
        said.starts_with("No Markdown link") && said.contains(left_out),
        "{said}"
    );
}

#[test]
fn a_link_to_a_folder_that_is_only_online_is_followed() {
    let bench = bench("unread-folder-link");
    let mut h = light(&bench, &["src"]);
    let note = bench.folder().join("note.md");
    std::fs::write(&note, "[papers](docs)\n\n[none](nowhere)\n").unwrap();
    open(&mut h, &note);
    run(&mut h, CommandId::MarkdownPreview);
    h.run_steps(2);
    h.get_by_role_and_label(Role::Label, "papers").click();
    settle(&mut h);
    assert!(!message(&h).contains("leads nowhere"), "{}", message(&h));
    assert!(sees(&h, "▾ docs"), "{}", drawn(&h));
    h.get_by_role_and_label(Role::Label, "none").click();
    settle(&mut h);
    assert!(message(&h).contains("leads nowhere: nowhere"));
}

/// Asks the Live Preview for an address, as a browser.
fn visit(url: &str) -> String {
    let rest = url.trim_start_matches("http://");
    let (host, path) = rest.split_once('/').unwrap();
    let mut stream = std::net::TcpStream::connect(host).unwrap();
    let ask = format!("GET /{path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n");
    stream.write_all(ask.as_bytes()).unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    answer
}

#[test]
fn the_live_preview_says_what_is_only_online_and_downloads_it() {
    let bench = bench("unread-live");
    let page: &[u8] =
        b"<html><body><h1>Shop</h1><link rel=stylesheet href=css/site.css></body></html>\n";
    let files: [(&str, Option<&[u8]>); 3] = [
        ("index.html", Some(page)),
        ("css/site.css", Some(b"h1{color:red}")),
        ("more/index.html", Some(b"<h1>More</h1>")),
    ];
    bench.host.change("Site", &files);
    let mut h = light(&bench, &["src"]);
    if h.state().is_restricted() {
        run(&mut h, CommandId::TrustFolder);
    }
    run(&mut h, CommandId::LivePreview);
    let said = message(&h);
    let url = said.split_whitespace().find(|w| w.starts_with("http://"));
    let url = url.unwrap_or_else(|| panic!("{said}")).to_owned();
    assert!(visit(&url).contains("<h1>Shop</h1>"));
    for (asked, file) in [
        ("css/site.css", "css/site.css"),
        ("more/", "more/index.html"),
    ] {
        let answer = visit(&format!("{url}{asked}"));
        assert!(answer.starts_with("HTTP/1.1 404"), "{answer}");
        assert!(
            answer.contains(&format!("{file} exists online")),
            "{answer}"
        );
    }
    // One that exists nowhere is not said to be online.
    assert!(!visit(&format!("{url}none.css")).contains("exists online"));
    h.run_steps(2);
    let missed = "Asked for by the page, but online only: css/site.css, more/index.html";
    assert!(sees(&h, missed), "{}", drawn(&h));
    click(&mut h, missed);
    assert!(!sees(&h, missed), "{}", message(&h));
    assert!(visit(&format!("{url}css/site.css")).contains("h1{color:red}"));
    assert!(visit(&format!("{url}more/")).contains("<h1>More</h1>"));
    run(&mut h, CommandId::StopLivePreview);
}

#[test]
fn the_tasks_and_the_rules_that_are_only_online_are_told_and_downloaded() {
    let bench = bench("unread-rules");
    let files: [(&str, Option<&[u8]>); 3] = [
        (
            ".vyron/tasks.toml",
            Some(b"[[task]]\nname = \"Serve\"\ncommand = \"echo serve\"\ngroup = \"build\"\n"),
        ),
        (".cursor/rules/style.mdc", Some(b"No unwrap.\n")),
        (".github/copilot-instructions.md", Some(b"Use tabs.\n")),
    ];
    bench.host.change("Rules", &files);
    let mut h = light(&bench, &["src"]);
    if h.state().is_restricted() {
        run(&mut h, CommandId::TrustFolder);
    }
    // No other task: they are not said to be none.
    run(&mut h, CommandId::RunTask);
    assert!(
        sees(&h, "Online only, so without effect here: .vyron/tasks.toml"),
        "{}\n{}",
        message(&h),
        drawn(&h)
    );
    click(&mut h, "Download .vyron/tasks.toml");
    run(&mut h, CommandId::RunTask);
    assert!(
        sees(&h, "Serve") && !sees(&h, "without effect"),
        "{}",
        drawn(&h)
    );
    close(&mut h);

    run(&mut h, CommandId::AskAssistant);
    let rules = "without effect here: .github/copilot-instructions.md, .cursor/rules/style.mdc";
    assert!(sees(&h, rules), "{}", drawn(&h));
    click(&mut h, "Download");
    assert!(!sees(&h, "without effect"), "{}", message(&h));
    assert!(bench.folder().join(".cursor/rules/style.mdc").is_file());
}

#[test]
fn thousands_of_names_are_looked_for_beside_the_window() {
    let bench = bench("unread-many");
    for n in 0..21_000 {
        let file = format!("many/{:03}/part-{n:05}.txt", n / 100);
        bench.host.write(&file, Some(b"x\n"));
    }
    bench.host.commit("Many");
    bench.host.send("main");
    let mut h = light(&bench, &["src"]);
    run(&mut h, CommandId::GoToFile);
    for _ in 0..1000 {
        if !sees(&h, "Reading the files") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
        h.step();
    }
    // Enter at once: the best one opens when it is found.
    h.event(Event::Text("part-20999".into()));
    h.step();
    h.key_press(Key::Enter);
    h.run_steps(2);
    settle(&mut h);
    assert!(
        sees(&h, "part-20999.txt") && sees(&h, PAGE),
        "{}",
        drawn(&h)
    );
    // What was found stays while other letters are looked for.
    go_to_file(&mut h, "part-20998");
    assert!(sees(&h, "part-20998.txt — Online only"), "{}", drawn(&h));
    h.event(Event::Text("q".into()));
    h.step();
    assert!(sees(&h, "part-20998.txt"), "{}", drawn(&h));
    settle(&mut h);
    assert!(!sees(&h, "part-20998.txt — Online only"), "{}", drawn(&h));
}

#[test]
fn a_download_seen_from_the_window_that_chooses_can_be_stopped() {
    if !can_serve() {
        return;
    }
    let bench = bench("unread-window");
    let token = made_up_token();
    let server = Server::new(&bench.host, "git", &token);
    server.open_to_all();
    let mut h = without_token(&bench, &server, &token);
    server.set(Mood::Stalls);
    run(&mut h, CommandId::ShowGit);
    press(&mut h, "Download everything");
    h.state_mut().run(CommandId::OnlineFolders);
    let stop = |h: &Window| h.query_all_by_label("Cancel").count();
    for _ in 0..200 {
        if stop(&h) > 1 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
        h.step();
    }
    assert!(sees(&h, TITLE) && !sees(&h, "Loading"), "{}", drawn(&h));
    let last = h.query_all_by_label("Cancel").last();
    last.unwrap_or_else(|| panic!("{}", drawn(&h))).click();
    h.run_steps(2);
    settle(&mut h);
    server.set(Mood::Good);
    // The folders come then.
    assert!(
        sees(&h, TITLE) && sees(&h, "docs, 3 files"),
        "{}",
        drawn(&h)
    );
}

#[test]
fn a_download_that_failed_changes_nothing_of_what_was_read() {
    let bench = bench("unread-failed");
    let mut h = light(&bench, &["src"]);
    run(&mut h, CommandId::ShowUnicodeGuard);
    let left_out = "4 files of the project are not on this computer";
    assert!(sees(&h, left_out), "{}", drawn(&h));
    let gone = bench.host.bare().with_extension("gone");
    std::fs::rename(bench.host.bare(), &gone).unwrap();
    h.state_mut().run(CommandId::ShowGit);
    settle(&mut h);
    close(&mut h);
    click(&mut h, "Download everything");
    std::fs::rename(&gone, bench.host.bare()).unwrap();
    // It was read before: nothing came, nor went, since.
    run(&mut h, CommandId::ShowRadar);
    assert!(sees(&h, left_out), "{}", drawn(&h));
    let since = vyron_core::Locale::En.strings().oa_changed_since;
    assert!(!sees(&h, since), "{}", drawn(&h));
}

#[test]
fn a_token_that_is_refused_is_asked_for_from_the_card() {
    if !can_serve() {
        return;
    }
    let bench = bench("unread-token");
    let token = made_up_token();
    let server = Server::new(&bench.host, "git", &token);
    let mut h = without_token(&bench, &server, &token);
    run(&mut h, CommandId::ShowGit);
    click(&mut h, "Download everything");
    let asks = "This server asks who you are.";
    // Long after the message is gone.
    let now = h.ctx.input(|i| i.time);
    h.input_mut().time = Some(now + 60.0);
    h.step();
    h.input_mut().time = None;
    h.run_steps(2);
    assert!(sees(&h, asks), "{}", drawn(&h));
    assert!(!drawn(&h).contains(&token));
    // The window that chooses says it too, once it is open.
    click(&mut h, "Choose folders…");
    assert!(sees(&h, TITLE));
    assert_eq!(h.query_all_by_label("Give a token…").count(), 2);
    close(&mut h);
    click(&mut h, "Give a token…");
    write(&mut h, "Token", &token);
    do_not_keep(&mut h);
    click(&mut h, "See the branches");
    close(&mut h);
    run(&mut h, CommandId::ShowGit);
    assert!(!sees(&h, asks), "{}", drawn(&h));
    click(&mut h, "Download everything");
    assert!(bench.folder().join(GUIDE).is_file(), "{}", message(&h));
}

#[test]
fn a_page_says_nothing_of_a_file_that_is_empty() {
    let bench = bench("unread-empty");
    bench.host.change("Empty", &[("docs/empty.md", Some(b""))]);
    let mut h = light(&bench, &["src"]);
    let path = bench.folder().join("docs/empty.md");
    h.state_mut().open_path(path.clone());
    settle(&mut h);
    assert!(sees(&h, PAGE), "{}", drawn(&h));
    assert!(!sees(&h, "is not empty"), "nobody knows it: {}", drawn(&h));
    download(&mut h);
    assert_eq!(text(&h), "", "{}", message(&h));
}
