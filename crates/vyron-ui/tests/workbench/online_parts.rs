//! An online project of which only some files were downloaded: what is only
//! online is seen, is never shown as empty, and nothing takes its place.

use super::online::{
    Bench, Window, click, close, do_not_keep, drawn, host, made_up_token, message, sees, write,
};
use crate::common::*;
use egui::{Event, Key, Modifiers, Role};
use egui_kittest::kittest::{NodeT, Queryable, by};
use host::{Folder, Host, Server, can_serve, told};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use vyron_core::{CommandId, Locale};
use vyron_git::online::{Access, Address, Copy, Secret};
use vyron_settings::MemoryVault;

pub(super) const GUIDE: &str = "docs/guide.md";
pub(super) const TEXT: &str = "# Guide\n\nWritten online.\n\n## Plan\n";
pub(super) const PAGE: &str = "Its content is not on this computer yet.";
const ONLY: &str = "Online only: this file";

pub(super) fn bench(name: &str) -> Bench {
    let files: [(&str, &[u8]); 7] = [
        ("START.md", b"# App\n\n[guide](docs/old/../guide.md#plan)\n"),
        ("src/lib.rs", b"// See docs/guide.md:3:1.\n"),
        ("src/more/deep.rs", b"pub fn deep() {}\n"),
        (GUIDE, TEXT.as_bytes()),
        ("docs/notes.md", b"# Notes\n"),
        ("docs/old/first.md", b"# First\n"),
        ("solo.d/one/only.txt", b"only\n"),
    ];
    Bench {
        host: Host::new(name, &files),
        place: Folder::new(name),
        vault: Arc::new(MemoryVault::default()),
        watched: None,
    }
}

/// A window with the project open, these folders alone being here.
pub(super) fn light(bench: &Bench, folders: &[&str]) -> Window {
    let mut h = bench.window();
    let address = Address::for_tests(&bench.host.bare());
    let folders: Vec<PathBuf> = folders.iter().map(PathBuf::from).collect();
    let opened = (h.state_mut()).open_online_light(&address, "main", &folders, &Access::Own);
    opened.unwrap();
    settle(&mut h);
    assert!(h.state().is_online(), "{}", message(&h));
    bench.known_to_git();
    h
}

/// All that is in the folder of the project, but what Git keeps.
pub(super) fn disk(bench: &Bench) -> BTreeMap<PathBuf, Vec<u8>> {
    fn read(dir: &Path, found: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.file_name().is_some_and(|n| n == ".git") {
                continue;
            }
            if path.is_dir() {
                read(&path, found);
                found.insert(path, Vec::new());
            } else {
                let bytes = std::fs::read(&path).unwrap();
                found.insert(path, bytes);
            }
        }
    }
    let mut found = BTreeMap::new();
    read(&bench.folder(), &mut found);
    found
}

pub(super) fn row<'a>(h: &'a Window, name: &'a str) -> egui_kittest::Node<'a> {
    (h.query_all_by_label_contains(name))
        .find(|n| n.accesskit_node().role() == Role::Button)
        .unwrap_or_else(|| panic!("no row {name}"))
}

/// Opens the folder of the explorer that is only online.
pub(super) fn unfold(h: &mut Window, name: &str) {
    row(h, &format!("▸ {name}")).click();
    settle(h);
}

/// The button of the page.
pub(super) fn download(h: &mut Window) {
    h.get_by_role_and_label(Role::Button, "Download").click();
    h.run_steps(2);
    settle(h);
}

/// Chooses in the menu of a row.
#[track_caller]
fn choose(h: &mut Window, of: &str, what: &str) {
    row(h, of).click_secondary();
    h.run_steps(2);
    let items = h.query_all_by_label(what);
    items.last().unwrap_or_else(|| panic!("no {what}")).click();
    h.run_steps(2);
    settle(h);
}

/// The page is there in place of an editor, and nothing was made.
#[track_caller]
fn on_page(h: &Window, bench: &Bench, how: &str) {
    assert!(sees(h, PAGE), "{how}: {}", message(h));
    assert!(sees(h, "Download"), "{how}");
    assert!(h.state().active_document().is_none(), "{how}");
    assert_eq!(h.state().dirty_count(), 0, "{how}");
    let of_it = |d: &vyron_ui::Document| d.path.as_ref().is_some_and(|p| p.ends_with(GUIDE));
    assert!(!h.state().documents().iter().any(of_it), "{how}");
    assert!(!bench.folder().join(GUIDE).exists(), "{how}");
}

/// Types in Go to File, once the files are listed.
pub(super) fn go_to_file(h: &mut Window, name: &str) {
    run(h, CommandId::GoToFile);
    h.event(Event::Text(name.into()));
    h.run_steps(2);
    settle(h);
}

pub(super) fn text(h: &Window) -> String {
    h.state().active_document().unwrap().buffer.text()
}

pub(super) fn run(h: &mut Window, command: CommandId) {
    h.state_mut().run(command);
    h.run_steps(2);
    settle(h);
}

pub(super) fn caret_at(h: &mut Window, line: usize, column: usize) {
    let doc = h.state_mut().active_document_mut().unwrap();
    let at = doc.buffer.position_at(line, column);
    doc.buffer.set_caret(at, false);
}

#[test]
fn a_file_not_downloaded_is_never_shown_as_empty() {
    let bench = bench("parts-page");
    let mut h = light(&bench, &["src"]);
    let guide = bench.folder().join(GUIDE);
    let before = disk(&bench);

    // A click on its row, then two.
    unfold(&mut h, "docs");
    row(&h, "guide.md").click();
    settle(&mut h);
    on_page(&h, &bench, "a click");
    row(&h, "guide.md").click();
    row(&h, "guide.md").click();
    settle(&mut h);
    on_page(&h, &bench, "two clicks");
    run(&mut h, CommandId::Save);
    on_page(&h, &bench, "saved");
    run(&mut h, CommandId::CloseTab);
    assert!(!sees(&h, PAGE));

    // As Go to File, the palette or a tool do.
    h.state_mut().open_path(guide.clone());
    settle(&mut h);
    on_page(&h, &bench, "opened by its path");
    run(&mut h, CommandId::CloseTab);

    // Go to File itself: greyed, and named as such.
    go_to_file(&mut h, "guide");
    assert!(sees(&h, "guide.md — Online only"));
    h.key_press(Key::Enter);
    h.run_steps(2);
    settle(&mut h);
    on_page(&h, &bench, "Go to File");
    run(&mut h, CommandId::CloseTab);

    // The agent that reads it is told so; it never gets an empty text, and
    // does not make it.
    let (endpoint, asked) = script_server_asked(vec![
        "```json\n{\"tool\":\"read_file\",\"path\":\"docs/guide.md\"}\n```",
        "```json\n{\"tool\":\"write_file\",\"path\":\"docs/guide.md\",\"content\":\"mine\"}\n```",
        "```json\n{\"tool\":\"finish\",\"summary\":\"It must be downloaded.\"}\n```",
    ]);
    h.state_mut().change_settings(|s| {
        s.ai.provider = "custom".into();
        s.ai.addresses.insert("custom".into(), endpoint);
    });
    h.state_mut().run(CommandId::AskAgent);
    h.run_steps(4);
    h.event(Event::Text("What does the guide say?".into()));
    h.run_steps(2);
    h.key_press(Key::Enter);
    wait_for(&mut h, "It must be downloaded.");
    settle(&mut h);
    {
        let asked = asked.lock().unwrap();
        let posts: Vec<&String> = asked.iter().filter(|r| r.starts_with("POST")).collect();
        assert!(posts[0].contains("4 files of the project are online only"));
        let refused = "docs/guide.md exists in the online project but is not on this computer";
        assert_eq!(posts[1].matches(refused).count(), 1, "read");
        assert_eq!(posts[2].matches(refused).count(), 2, "written");
    }
    assert_eq!(disk(&bench), before, "the agent made nothing");
    h.state_mut().run(CommandId::AskAssistant);
    h.run_steps(4);

    // A link of a page, and a path in the code.
    for (file, line, column, command) in [
        ("START.md", 2, 3, CommandId::GoToDefinition),
        ("src/lib.rs", 0, 12, CommandId::OpenLink),
    ] {
        h.state_mut().open_path(bench.folder().join(file));
        settle(&mut h);
        caret_at(&mut h, line, column);
        run(&mut h, command);
        on_page(&h, &bench, file);
        // Going back leads to where the link was.
        run(&mut h, CommandId::CloseTab);
        let shown = h.state().active_document().unwrap();
        assert!(shown.path.as_ref().unwrap().ends_with(file), "{file}");
    }

    // The session of last time.
    h.state_mut().open_path(guide.clone());
    settle(&mut h);
    h.state_mut().quit();
    h.run_steps(2);
    drop(h);
    let mut h = bench.again();
    on_page(&h, &bench, "the session of last time");
    assert_eq!(disk(&bench), before, "nothing was made");

    // Downloaded, it is the text of the host.
    download(&mut h);
    assert_eq!(text(&h), TEXT, "{}", message(&h));
    assert!(!sees(&h, PAGE));
    assert!(!sees(&h, "guide.md · Online only"));
    assert_eq!(std::fs::read_to_string(&guide).unwrap(), TEXT);
    // The others of its folder stay where they are.
    assert!(!bench.folder().join("docs/notes.md").exists());
    assert_eq!(h.state().dirty_count(), 0);
}

#[test]
fn neovim_does_not_edit_a_file_that_was_not_downloaded() {
    if vyron_nvim::find_program("", &vyron_nvim::NeovideConfig::default()).is_none() {
        eprintln!("no nvim: skipped");
        return;
    }
    let bench = bench("parts-nvim");
    let mut h = light(&bench, &["src"]);
    h.state_mut()
        .change_settings(|s| s.neovim.args = vec!["--clean".into(), "-n".into()]);
    h.state_mut().run(CommandId::TrustFolder);
    h.state_mut().run(CommandId::ToggleNeovim);
    until(&mut h, "Neovim starts", |wb| {
        wb.neovim_screen().is_some_and(|s| s.contains('~'))
    });
    h.state_mut().open_path(bench.folder().join("src/lib.rs"));
    until(&mut h, "the first file", |wb| {
        wb.neovim_screen().is_some_and(|s| s.contains("// See"))
    });
    let edit = |h: &mut Window| {
        h.get_by_role_and_label(Role::MultilineTextInput, "Neovim")
            .click();
        h.step();
        h.key_press(Key::Escape);
        h.step();
        h.event(Event::Text(format!(":e {GUIDE}")));
        h.key_press(Key::Enter);
        wait_for(h, PAGE);
        settle(h);
    };
    edit(&mut h);
    on_page(&h, &bench, ":e");
    // The keyboard gives Neovim back, on the file before.
    close(&mut h);
    assert!(!sees(&h, PAGE));
    until(&mut h, "the file before", |wb| {
        wb.neovim_screen().is_some_and(|s| s.contains("// See"))
    });
    // Asked by the window.
    h.state_mut().open_path(bench.folder().join(GUIDE));
    settle(&mut h);
    on_page(&h, &bench, "opened by its path");
    close(&mut h);

    edit(&mut h);
    download(&mut h);
    until(&mut h, "the text of the host", |wb| {
        (wb.neovim_screen()).is_some_and(|s| s.contains("Written online."))
    });
    assert!(!sees(&h, PAGE));
}

#[test]
fn what_is_only_online_is_seen_in_the_explorer() {
    let bench = bench("parts-tree");
    let mut h = light(&bench, &["src"]);
    // A folder that is here has no cloud; the others do, chains too.
    assert!(h.query_by_label("▸ src").is_some());
    let folder = "Online only: this folder is not on this computer.";
    assert!(h.query_by_label(&format!("▸ docs · {folder}")).is_some());
    assert!(sees(&h, "solo.d"));
    unfold(&mut h, "docs");
    let file = "Online only: this file is not on this computer.";
    assert!(h.query_by_label(&format!("guide.md · {file}")).is_some());
    assert!(h.query_by_label("START.md").is_some(), "a file at the top");
    assert!(drawn(&h).contains(vyron_panel::icons::CLOUD));

    // Its menu has what can be done, and nothing else.
    row(&h, "guide.md").click_secondary();
    h.run_steps(2);
    for item in [
        "Download",
        "Download its folder",
        "Copy Path",
        "Copy Relative Path",
    ] {
        assert!(h.query_all_by_label(item).count() > 0, "{item}");
    }
    for item in ["Rename…", "Move to Trash", "Duplicate…", "Cut"] {
        assert_eq!(h.query_all_by_label(item).count(), 0, "{item}");
    }

    // One file, then all that its folder holds.
    (h.query_all_by_label("Download").last().unwrap()).click();
    h.run_steps(2);
    settle(&mut h);
    assert!(
        message(&h).contains("Downloaded: docs/guide.md."),
        "{}",
        message(&h)
    );
    assert!(h.query_by_label("guide.md").is_some());
    assert!(h.query_by_label("▾ docs").is_some(), "the folder is here");
    assert!(sees(&h, "notes.md · Online only"));
    assert!(h.state().documents().is_empty(), "only downloaded");
    choose(&mut h, "▾ docs", "Download");
    assert!(!sees(&h, "notes.md · Online only"));
    assert!(bench.folder().join("docs/old/first.md").is_file());
    assert!(h.query_by_label("▸ old").is_some());
    // Nothing is left to download there.
    row(&h, "▾ docs").click_secondary();
    h.run_steps(2);
    assert_eq!(h.query_all_by_label("Download").count(), 0);
    assert!(h.query_all_by_label("Rename…").count() > 0);
}

#[test]
fn nothing_is_made_nor_moved_over_what_is_only_online() {
    let bench = bench("parts-refused");
    let mut h = light(&bench, &["src/more"]);
    let folder = bench.folder();
    let mine = folder.join("mine.md");
    std::fs::write(&mine, "mine\n").unwrap();
    h.state_mut().refresh_explorer();
    settle(&mut h);
    let before = disk(&bench);
    let refused = |h: &Window, why: &str, what: &str| {
        assert!(message(h).contains(why), "{what}: {}", message(h));
        assert_eq!(disk(&bench), before, "{what}");
    };
    let exists = "docs/guide.md already exists online. Download it first";

    // Made: said while it is typed, and the button waits.
    row(&h, "mine.md").click_secondary();
    h.run_steps(2);
    h.query_all_by_label("New File…").last().unwrap().click();
    h.run_steps(2);
    h.event(Event::Text(GUIDE.into()));
    h.run_steps(2);
    assert!(sees(&h, exists));
    assert!(h.get_by_label("Create").accesskit_node().is_disabled());
    h.key_press(Key::Enter);
    settle(&mut h);
    assert_eq!(disk(&bench), before, "a new file");
    // Nor a file where a folder is, nor the reverse.
    for name in ["docs", "docs/guide.md/more"] {
        h.key_press_modifiers(Modifiers::COMMAND, Key::A);
        h.event(Event::Text(name.into()));
        h.run_steps(2);
        assert!(sees(&h, "already exists online"), "{name}");
    }
    close(&mut h);

    // Renamed.
    row(&h, "mine.md").click_secondary();
    h.run_steps(2);
    h.get_by_label("Rename…").click();
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.event(Event::Text("docs".into()));
    h.run_steps(2);
    assert!(sees(&h, "docs already exists online"));
    h.key_press(Key::Enter);
    settle(&mut h);
    assert_eq!(disk(&bench), before, "renamed");
    close(&mut h);

    // The keys of the explorer, on a row that is only online, and on a folder
    // of which some files are.
    for name in ["docs", "src"] {
        let not_whole = format!("{name} is not entirely on this computer");
        run(&mut h, CommandId::ShowExplorer);
        h.key_press(Key::Home);
        settle(&mut h);
        while (h.state().explorer_cursor()).is_none_or(|c| !c.ends_with(name)) {
            h.key_press(Key::ArrowDown);
            h.run_steps(2);
        }
        let keys: [(&str, Event); 2] = [("copied", Event::Copy), ("cut", Event::Cut)];
        for (what, event) in keys {
            h.event(event);
            settle(&mut h);
            refused(&h, &not_whole, what);
        }
        for key in [Key::F2, Key::Delete] {
            h.key_press(key);
            settle(&mut h);
            refused(&h, &not_whole, "renamed or deleted");
            assert!(!sees(&h, "to the trash?"));
        }
    }
}

/// A window with the same project, whose dialogs answer these paths.
pub(super) fn answering(bench: &Bench, answers: &[PathBuf]) -> Window {
    let vault: Arc<dyn vyron_settings::Vault> = bench.vault.clone();
    let options = vyron_ui::Options {
        paths: Some(bench.paths()),
        vault: Some(vault),
        trust_folders: true,
        ..Default::default()
    };
    let mut h = harness(options, answers.iter().cloned().map(Some).collect());
    settle(&mut h);
    h.state_mut().open_folder(bench.folder());
    settle(&mut h);
    assert!(h.state().is_online());
    h
}

#[test]
fn nothing_is_saved_pasted_nor_copied_over_what_is_only_online() {
    let bench = bench("parts-save");
    let docs: [(&str, Option<&[u8]>); 1] = [("START copy.md", Some(b"online\n"))];
    bench.host.change("Another", &docs);
    drop(light(&bench, &["src"]));
    let folder = bench.folder();
    // One of the root that is not here: as an update leaves it.
    let copied = folder.join("START copy.md");
    let mut h = answering(&bench, &[folder.join(GUIDE), folder.join("docs/new.md")]);
    let before = disk(&bench);

    // Saved as.
    run(&mut h, CommandId::NewFile);
    let doc = h.state_mut().active_document_mut().unwrap();
    doc.buffer.insert("mine\n");
    run(&mut h, CommandId::SaveAs);
    assert!(
        message(&h).contains("docs/guide.md already exists online"),
        "{}",
        message(&h)
    );
    assert_eq!(disk(&bench), before);
    let doc = h.state().active_document().unwrap();
    assert!(doc.is_dirty() && doc.path.is_none(), "it stays as it was");
    // A place that is free, in a folder that is only online, can be taken.
    std::fs::create_dir(folder.join("docs")).unwrap();
    run(&mut h, CommandId::SaveAs);
    let saved = std::fs::read_to_string(folder.join("docs/new.md")).unwrap();
    // A new file has the line ends of the system.
    assert_eq!(saved.replace("\r\n", "\n"), "mine\n", "{}", message(&h));

    // Pasted in its folder: the one of that name is only online.
    let mine = folder.join("src/guide.md");
    std::fs::write(&mine, "mine\n").unwrap();
    h.state_mut().refresh_explorer();
    settle(&mut h);
    let before = disk(&bench);
    let to = |h: &mut Window, name: &str| {
        run(h, CommandId::ShowExplorer);
        h.key_press(Key::Home);
        settle(h);
        while (h.state().explorer_cursor()).is_none_or(|c| !c.ends_with(name)) {
            h.key_press(Key::ArrowDown);
            h.run_steps(2);
        }
    };
    unfold(&mut h, "src");
    for event in [Event::Copy, Event::Cut] {
        to(&mut h, "src/guide.md");
        h.event(event);
        settle(&mut h);
        to(&mut h, "docs");
        h.event(Event::Paste(String::new()));
        settle(&mut h);
        assert!(
            message(&h).contains("docs/guide.md already exists online"),
            "{}",
            message(&h)
        );
        assert_eq!(disk(&bench), before);
    }
    assert!(copied.is_file(), "the root is here");
}

#[test]
fn the_tab_of_a_file_follows_it_when_it_goes_and_when_it_comes() {
    let bench = bench("parts-tab");
    let mut h = light(&bench, &["src"]);
    let folder = bench.folder();
    h.state_mut().open_path(folder.join("START.md"));
    settle(&mut h);
    h.state_mut().open_path(folder.join("src/lib.rs"));
    settle(&mut h);
    caret_at(&mut h, 0, 7);
    // Others move it where nothing was downloaded.
    let lib = std::fs::read(folder.join("src/lib.rs")).unwrap();
    let moved: [(&str, Option<&[u8]>); 2] = [("src/lib.rs", None), ("docs/lib.rs", Some(&lib))];
    bench.host.change("Moved", &moved);
    run(&mut h, CommandId::GitPull);
    assert!(
        sees(
            &h,
            "Moved online to a folder you did not download: docs/lib.rs"
        ),
        "{}",
        message(&h)
    );
    close(&mut h);
    assert!(sees(&h, PAGE), "{}", message(&h));
    assert!(sees(&h, "lib.rs · Online only"));
    assert_eq!(h.state().documents().len(), 1, "the other one");

    // The keys go through the tabs, pages among them.
    run(&mut h, CommandId::PreviousTab);
    assert!(text(&h).starts_with("# App"), "{:?}", text(&h));
    run(&mut h, CommandId::NextTab);
    assert!(sees(&h, PAGE));
    // The whole folder, asked from the page: it opens where it was.
    click(&mut h, "Download its folder");
    let shown = h.state().active_document().unwrap();
    assert!(shown.path.as_ref().unwrap().ends_with("docs/lib.rs"));
    assert_eq!(shown.buffer.caret_position(), (0, 7));
    assert!(folder.join(GUIDE).is_file());
    assert!(!sees(&h, PAGE));
}

#[test]
fn a_page_is_a_preview_until_it_is_asked_to_stay() {
    let bench = bench("parts-preview");
    let mut h = light(&bench, &["src"]);
    unfold(&mut h, "docs");
    for name in ["guide.md", "notes.md"] {
        row(&h, name).click();
        settle(&mut h);
    }
    let tabs = |h: &Window| {
        let tabs = h.query_all_by(|n| n.role() == Role::Tab);
        tabs.filter_map(|n| n.accesskit_node().label())
            .collect::<Vec<_>>()
    };
    let shown = tabs(&h);
    assert_eq!(
        shown.iter().filter(|t| t.contains(ONLY)).count(),
        1,
        "{shown:?}"
    );
    assert!(shown.iter().any(|t| t.starts_with("notes.md")), "{shown:?}");
    // Enter keeps it, and its button takes the keyboard.
    h.state_mut()
        .open_path_kept(bench.folder().join("docs/notes.md"));
    settle(&mut h);
    row(&h, "guide.md").click();
    settle(&mut h);
    assert_eq!(tabs(&h).iter().filter(|t| t.contains(ONLY)).count(), 2);
    h.state_mut().open_path_kept(bench.folder().join(GUIDE));
    settle(&mut h);
    let button = h.get_by_role_and_label(Role::Button, "Download");
    assert!(button.accesskit_node().is_focused());
    h.key_press(Key::Enter);
    h.run_steps(2);
    settle(&mut h);
    assert_eq!(text(&h), TEXT);
    // Closed one after the other, the pages leave the welcome screen.
    run(&mut h, CommandId::CloseAllTabs);
    assert!(!sees(&h, PAGE));
    assert!(tabs(&h).iter().all(|t| !t.contains(ONLY)));
}

#[test]
fn what_could_not_be_downloaded_is_said_on_the_page() {
    let bench = bench("parts-failed");
    let mut h = light(&bench, &["src"]);
    h.state_mut().open_path(bench.folder().join(GUIDE));
    settle(&mut h);
    let gone = bench.host.bare().with_extension("gone");
    std::fs::rename(bench.host.bare(), &gone).unwrap();
    download(&mut h);
    on_page(&h, &bench, "without the host");
    assert!(!drawn(&h).contains("fatal"));
    std::fs::rename(&gone, bench.host.bare()).unwrap();
    download(&mut h);
    assert_eq!(text(&h), TEXT, "{}", message(&h));
}

#[test]
fn the_page_fits_a_small_window_in_three_languages() {
    let bench = bench("parts-small");
    let mut h = light(&bench, &["src"]);
    h.state_mut().open_path(bench.folder().join(GUIDE));
    settle(&mut h);
    h.set_size(egui::vec2(700.0, 560.0));
    for (locale, page, download) in [
        (Locale::En, PAGE, "Download its folder"),
        (
            Locale::Fr,
            "Son contenu n'est pas encore",
            "Télécharger son dossier",
        ),
        (
            Locale::Es,
            "Su contenido todavía no está",
            "Descargar su carpeta",
        ),
    ] {
        h.state_mut()
            .change_settings(|s| s.appearance.locale = Some(locale));
        settle(&mut h);
        for label in [page, download] {
            let rect = h.get(by().label_contains(label)).rect();
            assert!(
                rect.left() >= 0.0 && rect.right() <= 700.0 && rect.bottom() <= 560.0,
                "{label}: {rect:?}"
            );
        }
    }
}

#[test]
fn a_changed_document_whose_file_went_away_is_kept_and_not_written() {
    let bench = bench("parts-kept");
    let mut h = light(&bench, &["src"]);
    let folder = bench.folder();
    let lib = folder.join("src/lib.rs");
    h.state_mut().open_path(lib.clone());
    settle(&mut h);
    let doc = h.state_mut().active_document_mut().unwrap();
    doc.buffer.insert("// Nora\n");
    // By a command of the terminal: Git keeps it online only.
    let mark = ["update-index", "--skip-worktree", "src/lib.rs"];
    told(&bench.host.home.0, &folder, &mark);
    std::fs::remove_file(&lib).unwrap();
    h.state_mut().run(CommandId::GitRefresh);
    h.state_mut().refresh_explorer();
    settle(&mut h);
    assert!(sees(&h, "lib.rs · Online only"), "{}", message(&h));
    assert!(text(&h).starts_with("// Nora\n"));
    run(&mut h, CommandId::Save);
    assert!(
        message(&h).contains("src/lib.rs already exists online"),
        "{}",
        message(&h)
    );
    assert!(!lib.exists());
    assert_eq!(h.state().dirty_count(), 1, "what was typed is kept");
    // Its page does not take its place, and the version online comes beside.
    h.state_mut().open_path(lib.clone());
    settle(&mut h);
    assert!(!sees(&h, PAGE));
    choose(&mut h, "lib.rs · Online only", "Download");
    assert!(std::fs::read_to_string(&lib).unwrap().starts_with("// See"));
    assert!(text(&h).starts_with("// Nora\n"));
}

#[test]
fn a_project_held_elsewhere_makes_nothing_and_says_why() {
    let bench = bench("parts-held");
    drop(light(&bench, &["src"]));
    let held = Copy::resume(&Copy::list(&bench.paths().online)[0].dir).unwrap();
    let mut h = answering(&bench, &[bench.folder().join("new.md")]);
    let before = disk(&bench);
    h.state_mut().open_path(bench.folder().join(GUIDE));
    settle(&mut h);
    assert!(sees(&h, "Another window of VYRON uses this project"));
    assert!(h.state().documents().is_empty());
    assert!(h.query_by_label("Download").is_none());
    run(&mut h, CommandId::NewFile);
    run(&mut h, CommandId::SaveAs);
    assert!(
        message(&h).contains("Which files already exist online is not known"),
        "{}",
        message(&h)
    );
    assert_eq!(disk(&bench), before);
    // Closed there, it is only to ask again.
    drop(held);
    run(&mut h, CommandId::NextTab);
    click(&mut h, "Try again");
    on_page(&h, &bench, "once the other window is closed");
}

#[test]
fn a_host_that_asks_who_one_is_is_answered_from_the_page() {
    if !can_serve() {
        return;
    }
    let bench = bench("parts-token");
    let token = made_up_token();
    let server = Server::new(&bench.host, "git", &token);
    let mut h = bench.window();
    let address = Address::parse(&server.url("app.git")).unwrap();
    let secret = Secret::new(&token).unwrap();
    let access = Access::token(&address, None, secret).unwrap();
    (h.state_mut())
        .open_online_light(&address, "main", &["src".into()], &access)
        .unwrap();
    settle(&mut h);
    h.state_mut().open_path(bench.folder().join(GUIDE));
    settle(&mut h);
    download(&mut h);
    on_page(&h, &bench, "without a token");
    assert!(sees(&h, "This server asks who you are."), "{}", drawn(&h));
    assert!(!drawn(&h).contains(&token));
    click(&mut h, "Give a token…");
    write(&mut h, "Token", &token);
    do_not_keep(&mut h);
    click(&mut h, "See the branches");
    close(&mut h);
    download(&mut h);
    assert_eq!(text(&h), TEXT, "{}", message(&h));
}

/// The line of the windows, for the four files of the project that
/// are only online when `src` alone is here.
const LEFT_OUT: &str =
    "4 files of the project are not on this computer: they are not included here.";

#[test]
fn a_search_of_the_project_says_what_it_did_not_read() {
    let bench = bench("parts-search");
    let mut h = light(&bench, &["src"]);
    run(&mut h, CommandId::FindInProject);
    h.event(Event::Text("Written online".into()));
    h.run_steps(2);
    settle(&mut h);
    assert!(sees(&h, LEFT_OUT), "{}", drawn(&h));
    assert!(!sees(&h, "Written online."));

    // Once they are here, they are searched without a word.
    run(&mut h, CommandId::ShowExplorer);
    unfold(&mut h, "docs");
    choose(&mut h, "▾ docs", "Download");
    run(&mut h, CommandId::FindInProject);
    settle(&mut h);
    let one = "One file of the project is not on this computer: it is not included here.";
    assert!(sees(&h, one), "{}", drawn(&h));
    assert!(sees(&h, "1 result in 1 file"), "{}", drawn(&h));
}

#[test]
fn go_to_file_shows_those_here_first_and_compares_none_that_is_not() {
    let bench = bench("parts-goto");
    let mut h = light(&bench, &["src"]);
    go_to_file(&mut h, "md");
    assert!(sees(&h, "START.md"));
    assert!(sees(&h, "guide.md — Online only"));
    assert!(!sees(&h, "START.md — Online only"));
    assert!(drawn(&h).contains(vyron_panel::icons::CLOUD));
    close(&mut h);
    // Nothing is compared with a text that is not here.
    h.state_mut().open_path(bench.folder().join("START.md"));
    settle(&mut h);
    run(&mut h, CommandId::CompareWithFile);
    h.event(Event::Text("guide".into()));
    h.run_steps(2);
    settle(&mut h);
    assert!(!sees(&h, "guide.md"));
    assert!(sees(&h, LEFT_OUT), "{}", drawn(&h));
}

#[test]
fn the_tools_say_what_they_did_not_read() {
    let bench = bench("parts-tools");
    let mut h = light(&bench, &["src"]);
    // The welcome page says it too, of the health of the project.
    assert!(sees(&h, LEFT_OUT), "{}", drawn(&h));
    h.state_mut().open_path(bench.folder().join("START.md"));
    settle(&mut h);
    assert!(!sees(&h, LEFT_OUT));
    for command in [
        CommandId::ShowRadar,
        CommandId::ShowSecurityScanner,
        CommandId::ShowUnicodeGuard,
        CommandId::ShowProjectHealth,
        CommandId::SearchByMeaning,
    ] {
        run(&mut h, command);
        assert!(sees(&h, LEFT_OUT), "{command:?}: {}", drawn(&h));
        close(&mut h);
        assert!(!sees(&h, LEFT_OUT), "{command:?} is closed");
    }
    // Of a part of the files, the health is not said to be good.
    let good = vyron_core::Locale::En.strings().ph_all_good;
    run(&mut h, CommandId::ShowProjectHealth);
    assert!(!sees(&h, good));
    close(&mut h);

    // Opened again, what was read before the list came is told by it.
    run(&mut h, CommandId::CloseTab);
    h.state_mut().quit();
    h.run_steps(2);
    drop(h);
    let h = bench.again();
    assert!(sees(&h, LEFT_OUT), "{}", drawn(&h));

    // Nothing is said once all is here.
    let mut whole = light(
        &self::bench("parts-tools-whole"),
        &["src", "docs", "solo.d"],
    );
    run(&mut whole, CommandId::ShowUnicodeGuard);
    assert!(!sees(&whole, "not included here"));
    let since = vyron_core::Locale::En.strings().oa_changed_since;
    assert!(!sees(&whole, since));
}

#[test]
fn the_notes_of_the_team_that_are_only_online_are_neither_empty_nor_replaced() {
    let bench = bench("parts-memory");
    let notes: &[u8] =
        br#"{"version":1,"entries":[{"id":1,"kind":"warning","title":"Never block"}]}"#;
    let file = ".vyron/memory.json";
    bench.host.change("Notes", &[(file, Some(notes))]);
    let mut h = light(&bench, &["src"]);
    h.state_mut().open_path(bench.folder().join("START.md"));
    settle(&mut h);
    run(&mut h, CommandId::ShowMemory);
    let only = format!("{file} · {ONLY}");
    assert!(sees(&h, &only), "{}", drawn(&h));
    close(&mut h);
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::K);
    h.run_steps(4);
    h.event(Event::Text("Mine".into()));
    h.run_steps(2);
    h.get_by_label("Save").click();
    h.run_steps(2);
    settle(&mut h);
    assert!(
        message(&h).contains(".vyron/memory.json already exists online"),
        "{}",
        message(&h)
    );
    assert!(!bench.folder().join(".vyron").exists());
}

#[test]
fn a_link_to_what_is_only_online_is_not_broken() {
    let bench = bench("parts-links");
    let mut h = light(&bench, &["src"]);
    h.state_mut().open_path(bench.folder().join("START.md"));
    settle(&mut h);
    assert_eq!(h.state().problem_counts(), (0, 0));
    let doc = h.state_mut().active_document_mut().unwrap();
    let text = "[a](docs/notes.md) [b](docs) [c](docs/none.md)\n\n";
    doc.buffer.insert(text);
    h.run_steps(3);
    settle(&mut h);
    assert_eq!(h.state().problem_counts(), (0, 1), "the last one alone");
}

#[test]
fn no_agent_starts_before_what_is_only_online_is_known() {
    let bench = bench("parts-agents");
    drop(light(&bench, &["src"]));
    let held = Copy::resume(&Copy::list(&bench.paths().online)[0].dir).unwrap();
    let mut h = answering(&bench, &[]);
    let (endpoint, asked) = model_server("Done.");
    h.state_mut().change_settings(|s| {
        s.ai.provider = "custom".into();
        s.ai.addresses.insert("custom".into(), endpoint);
    });
    let ask = |h: &mut Window| {
        h.state_mut().run(CommandId::AskAgent);
        h.run_steps(4);
        h.event(Event::Text("Write the guide".into()));
        h.run_steps(2);
        h.key_press(Key::Enter);
        h.run_steps(4);
    };
    let sent = || {
        let asked = asked.lock().unwrap();
        asked.iter().filter(|r| r.starts_with("POST")).count()
    };
    ask(&mut h);
    settle(&mut h);
    let why = "Which files already exist online is not known";
    assert!(sees(&h, why), "{}", drawn(&h));
    assert_eq!(sent(), 0);
    let words = |n: &egui_kittest::Node| {
        let node = n.accesskit_node();
        node.role() == Role::MultilineTextInput
            && node.value().is_some_and(|v| v == "Write the guide")
    };
    let field =
        |h: &Window| (h.query_all_by_value("Write the guide").find(words)).map(|n| n.focus());
    assert!(field(&h).is_some(), "the words are given back");

    // Nor another program: it is said on the card, and the words are kept.
    let program = std::env::current_exe().unwrap().display().to_string();
    h.state_mut().change_settings(|s| {
        s.ai.external = vec![vyron_settings::ExternalAgent {
            name: "Agent of Nora".into(),
            program,
            // Never started; if it were, it would only list its tests.
            args: vec!["--list".into()],
            ..Default::default()
        }];
        s.ai.agent = "Agent of Nora".into();
    });
    h.state_mut().trust_folder();
    settle(&mut h);
    assert!(field(&h).is_some());
    h.run_steps(4);
    h.key_press(Key::Enter);
    h.run_steps(4);
    settle(&mut h);
    let kept = "Nothing was started. Your request is waiting for you below.";
    assert!(sees(&h, kept), "{}", drawn(&h));
    assert!(sees(&h, why), "{}", drawn(&h));
    assert!(!sees(&h, "Start Agent of Nora"));
    drop(held);
}
