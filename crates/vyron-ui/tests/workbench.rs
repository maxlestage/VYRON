//! The workbench, driven as a person would: clicks, keys, text.

use egui::{Event, Key, Modifiers, Role, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use vyron_core::{CommandId, Locale};
use vyron_settings::Paths;
use vyron_ui::{Answer, Confirm, Dialogs, Options, Workbench};

/// Dialogs that give prepared answers.
#[derive(Default)]
struct Scripted(VecDeque<Option<PathBuf>>);

impl Dialogs for Scripted {
    fn open_file(&mut self, _: Option<&Path>) -> Option<PathBuf> {
        self.0.pop_front().flatten()
    }
    fn open_folder(&mut self, _: Option<&Path>) -> Option<PathBuf> {
        self.0.pop_front().flatten()
    }
    fn save_file(&mut self, _: Option<&Path>, _: &str) -> Option<PathBuf> {
        self.0.pop_front().flatten()
    }
}

fn temp(name: &str) -> PathBuf {
    // A folder of its own for each call: the tests run side by side.
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("vyron-ui-{name}-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn harness(mut options: Options, answers: Vec<Option<PathBuf>>) -> Harness<'static, Workbench> {
    options.dialogs = Box::new(Scripted(answers.into()));
    let mut wb = Workbench::new(options);
    wb.change_settings(|s| {
        s.appearance.locale = Some(Locale::En);
        s.editor.cursor_blink = false;
    });
    let mut h = Harness::builder()
        .with_size(vec2(1280.0, 800.0))
        .with_max_steps(32)
        .build_ui_state(|ui, wb: &mut Workbench| wb.ui(ui), wb);
    h.run();
    h
}

/// Lets the files thread (and git) finish, then draws until the window is still.
fn settle(h: &mut Harness<'static, Workbench>) {
    let start = std::time::Instant::now();
    while start.elapsed() < std::time::Duration::from_secs(10) {
        h.state_mut().wait_until_idle();
        h.run_steps(2);
        if !h.state().is_busy() {
            h.run();
            break;
        }
        // Git runs in processes of its own: give it a moment.
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

fn project() -> PathBuf {
    let dir = temp("project");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::create_dir_all(dir.join("target/debug")).unwrap();
    std::fs::write(dir.join("Cargo.toml"), "[package]\nname = \"demo\"\n").unwrap();
    std::fs::write(
        dir.join("src/main.rs"),
        "fn main() {\r\n    println!(\"hi\");\r\n}\r\n",
    )
    .unwrap();
    dir
}

#[test]
fn starts_on_the_welcome_screen() {
    let h = harness(Options::default(), vec![]);
    h.get_by_label("Code without limits.");
    h.get_by_label("New File");
    assert!(h.state().documents().is_empty());
    assert_eq!(h.state().title(), "VYRON");
}

#[test]
fn types_in_a_new_document_and_undoes() {
    let mut h = harness(Options::default(), vec![]);
    h.get_by_label("New File").click();
    h.run();
    assert_eq!(h.state().documents().len(), 1);
    h.get_by_role_and_label(Role::MultilineTextInput, "Untitled-1");
    h.event(Event::Text("fn main() {".into()));
    h.key_press(Key::Enter);
    h.event(Event::Text("x".into()));
    h.run();
    let text = h.state().active_document().unwrap().buffer.text();
    // After an opening brace, the new line is one level deeper.
    assert_eq!(text, "fn main() {\n    x");
    assert!(h.state().title().starts_with("● Untitled-1"));
    // Undo with the keyboard: the last word typed goes away.
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    assert_eq!(
        h.state().active_document().unwrap().buffer.text(),
        "fn main() {\n    "
    );
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
    h.run();
    assert_eq!(
        h.state().active_document().unwrap().buffer.text(),
        "fn main() {\n    x"
    );
    // Arrows, Home, selection.
    h.key_press(Key::Home);
    h.key_press_modifiers(Modifiers::SHIFT, Key::End);
    h.run();
    assert_eq!(
        h.state().active_document().unwrap().buffer.selected_text(),
        "x"
    );
    h.get_by_label("Ln 2, Col 6");
    h.get_by_label("1 selected");
}

#[test]
fn opens_a_project_and_saves_a_file_with_its_line_endings() {
    let dir = project();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    // A server of the computer could say something over "saved".
    h.state_mut()
        .use_no_language_server(vyron_core::Language::Rust);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    let tree = h.state().tree().expect("a project");
    assert_eq!(tree.name(), dir.file_name().unwrap().to_string_lossy());
    h.get_by_label("▸ src");
    assert!(h.query_by_label("▸ target").is_none(), "target is excluded");
    h.get_by_label("Cargo.toml");

    h.get_by_label("▸ src").click();
    settle(&mut h);
    h.get_by_label("▾ src");
    h.get_by_label("main.rs").click();
    settle(&mut h);
    let doc = h.state().active_document().expect("main.rs is open");
    assert_eq!(doc.buffer.text(), "fn main() {\n    println!(\"hi\");\n}\n");
    h.get_by_label("CRLF");
    h.get_by_label("Rust");
    // The inspector gives the path within the project.
    h.state_mut().run(CommandId::ToggleRightSidebar);
    settle(&mut h);
    // Choosing a view of the sidebar leaves the keyboard to the code.
    h.get_by_role_and_label(Role::Tab, "Inspector").click();
    settle(&mut h);
    h.get_by_label(&format!("src{}main.rs", std::path::MAIN_SEPARATOR));

    h.key_press_modifiers(Modifiers::COMMAND, Key::End);
    h.event(Event::Text("// end".into()));
    h.key_press_modifiers(Modifiers::COMMAND, Key::S);
    settle(&mut h);
    let saved = std::fs::read_to_string(dir.join("src/main.rs")).unwrap();
    assert_eq!(saved, "fn main() {\r\n    println!(\"hi\");\r\n}\r\n// end");
    assert!(!h.state().active_document().unwrap().is_dirty());
    h.get_by_label("main.rs saved.");
}

#[test]
fn asks_before_closing_a_changed_document() {
    let dir = temp("close");
    let mut h = harness(Options::default(), vec![None, Some(dir.join("notes.txt"))]);
    h.state_mut().run(CommandId::NewFile);
    h.run();
    h.event(Event::Text("draft".into()));
    h.key_press_modifiers(Modifiers::COMMAND, Key::W);
    h.run();
    let id = h.state().documents()[0].id;
    assert_eq!(h.state().confirm(), Some(Confirm::Close(id)));
    h.get_by_label("Untitled-1 has changes that are not saved.");
    h.get_by_label("Cancel").click();
    h.run();
    assert_eq!(h.state().confirm(), None);
    assert_eq!(h.state().documents().len(), 1);

    // Save, but the dialog is cancelled: nothing closes.
    h.state_mut().run(CommandId::CloseTab);
    h.run();
    h.get_by_label("Save").click();
    settle(&mut h);
    assert_eq!(h.state().documents().len(), 1);

    // Save again, with a place this time: written, then closed.
    h.state_mut().run(CommandId::CloseTab);
    h.run();
    h.get_by_label("Save").click();
    settle(&mut h);
    assert!(h.state().documents().is_empty());
    assert_eq!(
        std::fs::read_to_string(dir.join("notes.txt")).unwrap(),
        "draft"
    );
}

#[test]
fn quitting_asks_about_changes() {
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().run(CommandId::Quit);
    h.run();
    assert!(h.state().is_closing(), "nothing to lose: it closes");

    let mut h = harness(Options::default(), vec![]);
    h.state_mut().run(CommandId::NewFile);
    h.run();
    h.event(Event::Text("x".into()));
    h.run();
    h.state_mut().run(CommandId::Quit);
    h.run();
    assert_eq!(h.state().confirm(), Some(Confirm::Quit));
    h.state_mut().answer(Answer::DontSave);
    h.run();
    assert!(h.state().is_closing());
}

/// The height of the palette window (the area in front, 64 points from the
/// top of the window).
fn palette_height(h: &Harness<'static, Workbench>) -> f32 {
    h.ctx.memory(|m| {
        m.layer_ids()
            .filter(|l| l.order == egui::Order::Foreground)
            .filter_map(|l| m.area_rect(l.id))
            .filter(|r| (r.top() - 64.0).abs() < 1.0)
            .map(|r| r.height())
            .fold(0.0, f32::max)
    })
}

#[test]
fn going_to_a_file_shows_a_long_list_once_the_files_are_listed() {
    let dir = temp("many-files");
    for d in 0..30 {
        std::fs::create_dir_all(dir.join(format!("d{d}"))).unwrap();
        for f in 0..10 {
            std::fs::write(dir.join(format!("d{d}/f{f}.rs")), "fn nora() {}\n").unwrap();
        }
    }
    let mut h = harness(
        Options {
            folder: Some(dir.clone()),
            ..Options::default()
        },
        vec![],
    );
    settle(&mut h);
    // The files are listed again at each opening: the first frames show
    // that they are being listed, in a short window.
    h.state_mut().run(CommandId::GoToFile);
    h.run();
    settle(&mut h);
    h.event(Event::Text("f1.rs".into()));
    settle(&mut h);
    // 30 files: the list takes its full height, not that of the first
    // frames (two lines, then scrolled).
    let height = palette_height(&h);
    assert!(height > 300.0, "the palette is {height} points high");
    // Nothing found: said for files, not for commands.
    h.event(Event::Text("zzzz".into()));
    settle(&mut h);
    h.get_by_label("No file matches.");
    assert!(h.query_by_label("No command matches.").is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_palette_finds_and_runs_commands() {
    let mut h = harness(Options::default(), vec![]);
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::P);
    h.run();
    assert!(h.state().palette_is_open());
    h.event(Event::Text("new fi".into()));
    h.run();
    assert!(
        h.get_all_by_label_contains("New File").count() >= 2,
        "on the welcome screen and in the palette"
    );
    h.key_press(Key::Enter);
    h.run();
    h.run();
    assert_eq!(h.state().documents().len(), 1, "New file ran");
    assert!(!h.state().palette_is_open());
    // Escape closes it too.
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::P);
    h.run();
    assert!(h.state().palette_is_open());
    h.key_press(Key::Escape);
    h.run();
    assert!(!h.state().palette_is_open());
}

#[test]
fn the_palette_puts_the_commands_used_lately_first() {
    let config = temp("used-commands");
    let paths = Paths::under(&config, &config);
    let mut h = harness(
        Options {
            paths: Some(paths.clone()),
            ..Options::default()
        },
        vec![],
    );
    palette_run(&mut h, "new fi");
    h.run();
    palette_run(&mut h, "light / dark");
    h.run();
    assert_eq!(h.state().theme().name, "VYRON Light");
    assert_eq!(
        h.state().used_commands(),
        vec![CommandId::ToggleTheme, CommandId::NewFile]
    );
    // Nothing typed: the last one comes first and Enter runs it; the one
    // before comes next.
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::P);
    h.run();
    h.key_press(Key::Enter);
    h.run();
    h.run();
    assert_eq!(h.state().theme().name, "VYRON Dark");
    assert_eq!(h.state().documents().len(), 1);
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::P);
    h.run();
    h.key_press(Key::ArrowDown);
    h.run();
    h.key_press(Key::Enter);
    h.run();
    h.run();
    assert_eq!(h.state().documents().len(), 2, "New File ran again");
    assert_eq!(
        h.state().used_commands(),
        vec![CommandId::NewFile, CommandId::ToggleTheme]
    );
    // Kept for the next launch.
    let saved = std::fs::read_to_string(&paths.state).unwrap();
    assert!(saved.contains("view.toggle_theme"), "{saved}");
}

#[test]
fn panels_toggle_and_are_remembered() {
    let config = temp("config");
    let paths = Paths::under(&config, &config);
    let mut h = harness(
        Options {
            paths: Some(paths.clone()),
            ..Options::default()
        },
        vec![],
    );
    assert!(!h.state().settings().layout.right_sidebar);
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::B);
    h.run();
    assert!(h.state().settings().layout.right_sidebar);
    h.get_by_label("Inspector").click();
    h.run();
    h.get_by_label("No active document.");
    h.state_mut().run(CommandId::ToggleTheme);
    h.run();
    assert_eq!(h.state().theme().name, "VYRON Light");

    let saved = std::fs::read_to_string(&paths.settings).unwrap();
    assert!(saved.contains("right_sidebar = true"), "{saved}");
    let again = Workbench::new(Options {
        paths: Some(paths),
        ..Options::default()
    });
    assert!(again.settings().layout.right_sidebar);
    assert_eq!(again.theme().name, "VYRON Light");
}

#[test]
fn shows_problems_of_the_settings() {
    let config = temp("broken");
    let paths = Paths::under(&config, &config);
    std::fs::create_dir_all(paths.settings.parent().unwrap()).unwrap();
    std::fs::write(&paths.settings, "[appearance]\nui_scale = \"big\"\n").unwrap();
    let mut h = harness(
        Options {
            paths: Some(paths.clone()),
            ..Options::default()
        },
        vec![],
    );
    assert_eq!(h.state().problems().len(), 1);
    h.get_by_label("Errors: 0, warnings: 1").click();
    h.run();
    h.get_by_label("Problems (1)");
    // The broken file is never overwritten by a change.
    h.state_mut().run(CommandId::ToggleBottomPanel);
    h.run();
    assert!(
        std::fs::read_to_string(&paths.settings)
            .unwrap()
            .contains("\"big\"")
    );
}

#[test]
fn refuses_binary_and_large_files() {
    let dir = temp("refuse");
    std::fs::write(dir.join("data.bin"), [0x89u8, b'P', b'N', b'G', 0, 0, 0]).unwrap();
    std::fs::write(dir.join("image.png"), [0x89u8, b'P', b'N', b'G', 0, 0, 0]).unwrap();
    std::fs::write(dir.join("big.log"), vec![b'a'; 2 * 1024 * 1024]).unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().change_settings(|s| s.files.large_file_mb = 1);
    // A binary file opens in the hex viewer, not as text.
    h.state_mut().open_path(dir.join("data.bin"));
    settle(&mut h);
    assert!(h.state().documents().is_empty());
    assert!(h.state().hex.is_open());
    h.key_press(Key::Escape);
    h.run();
    assert!(!h.state().hex.is_open());
    // A broken picture goes to the viewer, which says it cannot read it.
    h.state_mut().open_path(dir.join("image.png"));
    settle(&mut h);
    assert!(h.state().documents().is_empty());
    assert!(
        h.state()
            .message()
            .unwrap()
            .text
            .contains("Cannot read the picture image.png")
    );
    h.key_press(Key::Escape);
    h.run();
    h.state_mut().open_path(dir.join("big.log"));
    settle(&mut h);
    assert!(h.state().documents().is_empty());
    assert!(h.state().message().unwrap().text.contains("too large"));
}

#[test]
fn speaks_french_and_spanish() {
    let mut h = harness(Options::default(), vec![]);
    h.state_mut()
        .change_settings(|s| s.appearance.locale = Some(Locale::Fr));
    h.run();
    h.get_by_label("Nouveau fichier");
    h.get_by_label("Fichier");
    h.state_mut()
        .change_settings(|s| s.appearance.locale = Some(Locale::Es));
    h.run();
    h.get_by_label("Archivo");
}

#[test]
fn focus_mode_shows_only_the_code() {
    let dir = project();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().open_path(dir.join("src/main.rs"));
    settle(&mut h);
    h.get_by_label("Cargo.toml");
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::Z);
    h.run();
    assert!(h.state().focus);
    assert!(
        h.query_by_label("Cargo.toml").is_none(),
        "no explorer in focus mode"
    );
    h.get_by_role_and_label(Role::MultilineTextInput, "main.rs");
    h.get_by_label("Leave focus mode  (Ctrl+Alt+Z)").click();
    h.run();
    assert!(!h.state().focus);
    h.get_by_label("Cargo.toml");
}

#[test]
fn breaks_are_suggested_then_taken() {
    let mut h = harness(Options::default(), vec![]);
    assert!(h.query_all_by_label("Take a Break").count() >= 2);
    // Fifty minutes of work have gone by.
    h.state_mut().comfort.since = Some(-50.0 * 60.0);
    h.run();
    assert!(h.state().comfort.ask);
    h.get_by_label("Time for a break");
    h.get_by_label("In 10 minutes").click();
    h.run();
    assert!(!h.state().comfort.ask, "asked again later");
    h.state_mut().comfort.snooze = 0.0;
    h.run();
    h.get_by_label("Take a break").click();
    h.run_steps(4);
    assert!(h.state().comfort.pause_until.is_some());
    h.get_by_label("Resume").click();
    h.run_steps(2);
    assert!(h.state().comfort.pause_until.is_none());
    assert_eq!(
        h.state().comfort.minutes(h.state().comfort.since.unwrap()),
        0
    );
    h.get_by_label("The break is over. Welcome back!");
}

#[test]
fn the_welcome_screen_chooses_a_theme() {
    let mut h = harness(Options::default(), vec![]);
    h.get_by_label("VYRON Ember").click();
    h.run();
    assert_eq!(h.state().theme().name, "VYRON Ember");
}

#[test]
fn the_guide_explains_each_topic_and_every_shortcut() {
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().run(CommandId::ShowGuide);
    h.run();
    h.get_by_label("VYRON guide");
    h.get_by_label_contains("Understanding the code").click();
    h.run();
    h.get_by_label("Rename Symbol");
    h.get_by_label("F2");
    // The list of the topics is long: down to its last one.
    h.get_by_label_contains("Every shortcut").scroll_to_me();
    h.run();
    h.get_by_label_contains("Every shortcut").click();
    h.run();
    h.get_by_label("Open Guide").scroll_to_me();
    h.run();
    h.get_by_label("Open Guide");
    // F1 again closes it.
    h.state_mut().run(CommandId::ShowGuide);
    h.run();
    assert!(h.query_by_label("VYRON guide").is_none());
}

#[test]
fn tasks_run_in_a_terminal_of_their_own() {
    // Without a folder, it says what to do.
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().run(CommandId::RunBuildTask);
    h.run();
    let text = &h.state().message().expect("a message").text;
    assert!(text.contains("Open a folder"), "{text}");
    assert!(h.state().terminals().0.is_empty());

    // Harmless tasks of the user, before those of Cargo.
    let dir = project();
    std::fs::create_dir_all(dir.join(".vyron")).unwrap();
    std::fs::write(
        dir.join(".vyron/tasks.toml"),
        "[[task]]\nname = \"hello\"\ncommand = \"echo hello\"\ngroup = \"build\"\n\n\
         [[task]]\nname = \"bye\"\ncommand = \"echo bye\"\n",
    )
    .unwrap();
    let mut h = harness(Options::default(), vec![Some(dir)]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::B);
    h.run();
    assert_eq!(h.state().terminals(), (vec!["hello".to_owned()], 0));

    // The list: the tasks of the user, then those of Cargo.
    h.state_mut().run(CommandId::RunTask);
    h.run();
    assert!(h.state().palette_is_open());
    h.get_by_label("bye");
    h.get_by_label("clippy");
    h.event(Event::Text("bye".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert!(!h.state().palette_is_open());
    assert_eq!(
        h.state().terminals(),
        (vec!["hello".to_owned(), "bye".to_owned()], 1)
    );

    // Running a task again replaces its terminal.
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::B);
    h.run();
    assert_eq!(
        h.state().terminals(),
        (vec!["hello".to_owned(), "bye".to_owned()], 0)
    );
    h.state_mut().run(CommandId::RerunLastTask);
    h.run();
    assert_eq!(h.state().terminals().1, 0, "the last one was hello");
}

#[test]
fn the_session_comes_back_at_the_next_launch() {
    let config = temp("config");
    let paths = Paths::under(&config, &config);
    let with_paths = || Options {
        paths: Some(paths.clone()),
        ..Options::default()
    };
    let dir = project();
    std::fs::write(dir.join("src/lib.rs"), "pub fn a() {}\n\npub fn b() {}\n").unwrap();
    let main = std::fs::canonicalize(dir.join("src/main.rs")).unwrap();
    let lib = std::fs::canonicalize(dir.join("src/lib.rs")).unwrap();

    let mut h = harness(with_paths(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().open_path(main.clone());
    settle(&mut h);
    h.state_mut().open_path(lib.clone());
    settle(&mut h);
    // Back to main.rs, line 2, column 5.
    h.state_mut().open_path(main.clone());
    h.run();
    h.key_press_modifiers(Modifiers::CTRL, Key::G);
    h.run();
    h.event(Event::Text("2:5".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    h.state_mut().quit();
    h.run();
    assert!(h.state().is_closing());
    drop(h);

    let mut h = harness(with_paths(), vec![]);
    settle(&mut h);
    h.run();
    assert_eq!(
        h.state().tree().expect("the folder").root(),
        main.parent().unwrap().parent().unwrap()
    );
    let open: Vec<_> = h
        .state()
        .documents()
        .iter()
        .filter_map(|d| d.path.clone())
        .collect();
    assert_eq!(
        open,
        [main.clone(), lib.clone()],
        "the tabs, in their order"
    );
    let shown = h.state().active_document().expect("a tab shown");
    assert_eq!(shown.path.as_ref(), Some(&main));
    assert_eq!(shown.buffer.caret_position(), (1, 4));

    // Closing the folder: the next launch opens nothing.
    h.state_mut().run(CommandId::CloseFolder);
    h.run();
    h.state_mut().run(CommandId::CloseTab);
    h.state_mut().run(CommandId::CloseTab);
    h.run();
    h.state_mut().quit();
    h.run();
    drop(h);
    let mut h = harness(with_paths(), vec![]);
    settle(&mut h);
    assert!(h.state().tree().is_none());
    assert!(h.state().documents().is_empty());

    // Opening the folder again brings back its tabs.
    h.state_mut().open_folder(dir.clone());
    settle(&mut h);
    assert_eq!(h.state().documents().len(), 2);
    drop(h);

    // Unless the setting says otherwise.
    std::fs::write(&paths.settings, "[files]\nrestore_session = false\n").unwrap();
    let mut h = harness(with_paths(), vec![]);
    settle(&mut h);
    h.state_mut().open_folder(dir);
    settle(&mut h);
    assert!(h.state().documents().is_empty());
}

#[test]
fn the_split_editor_comes_back_at_the_next_launch() {
    let config = temp("config");
    let paths = Paths::under(&config, &config);
    let with_paths = || Options {
        paths: Some(paths.clone()),
        ..Options::default()
    };
    let dir = project();
    std::fs::write(dir.join("src/lib.rs"), "pub fn a() {}\n").unwrap();
    let main = std::fs::canonicalize(dir.join("src/main.rs")).unwrap();
    let lib = std::fs::canonicalize(dir.join("src/lib.rs")).unwrap();
    let rects = |h: &Harness<'static, Workbench>| -> Vec<egui::Rect> {
        h.query_all_by_role(Role::MultilineTextInput)
            .map(|n| n.rect())
            .collect()
    };

    // main.rs above, lib.rs below and chosen.
    let mut h = harness(with_paths(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().open_path(main.clone());
    settle(&mut h);
    h.state_mut().run(CommandId::SplitEditorDown);
    settle(&mut h);
    h.state_mut().open_path(lib.clone());
    settle(&mut h);
    assert_eq!(rects(&h).len(), 2);
    h.state_mut().quit();
    h.run();
    drop(h);

    let mut h = harness(with_paths(), vec![]);
    settle(&mut h);
    h.run();
    let r = rects(&h);
    assert_eq!(r.len(), 2, "the editor, split again");
    assert!(
        (r[0].top() - r[1].top()).abs() > 100.0,
        "one above the other"
    );
    assert!((r[0].left() - r[1].left()).abs() < 1.0);
    let shown = h.state().active_document().expect("a tab shown");
    assert_eq!(shown.path.as_ref(), Some(&lib), "the side chosen");
    h.state_mut().run(CommandId::FocusLeftSide);
    settle(&mut h);
    let other = h.state().active_document().expect("the other side");
    assert_eq!(
        other.path.as_ref(),
        Some(&main),
        "main.rs on the other side"
    );

    // Joined: the next launch shows one editor.
    h.state_mut().run(CommandId::SplitEditorDown);
    settle(&mut h);
    assert_eq!(rects(&h).len(), 1);
    h.state_mut().quit();
    h.run();
    drop(h);
    let mut h = harness(with_paths(), vec![]);
    settle(&mut h);
    h.run();
    assert_eq!(rects(&h).len(), 1);
}

#[test]
fn a_value_is_inserted_at_each_caret_a_new_one_for_each() {
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().run(CommandId::NewFile);
    h.run();
    h.event(Event::Text("a: ".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    h.event(Event::Text("b: ".into()));
    h.run();
    h.state_mut().run(CommandId::AddCaretAbove);
    h.run();
    h.state_mut().run(CommandId::InsertValue);
    h.run();
    assert!(h.state().palette_is_open());
    h.event(Event::Text("uuid".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    h.run();
    let text = h.state().active_document().unwrap().buffer.text();
    let ids: Vec<&str> = text.lines().map(|l| &l[3..]).collect();
    assert_eq!(ids.len(), 2, "{text}");
    assert!(ids.iter().all(|id| id.len() == 36), "{text}");
    assert_ne!(ids[0], ids[1], "a new one for each caret");
    // The date, from the list.
    h.state_mut().run(CommandId::SingleCaret);
    h.state_mut().run(CommandId::InsertValue);
    h.run();
    h.event(Event::Text("unix timestamp (seconds".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    h.run();
    let text = h.state().active_document().unwrap().buffer.text();
    // After one of the UUIDs: ten digits.
    assert!(
        text.lines()
            .any(|l| l.len() == 39 + 10 && l[39..].chars().all(|c| c.is_ascii_digit())),
        "{text}"
    );
}

#[test]
fn the_selection_is_encoded_and_decoded_in_place() {
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().run(CommandId::NewFile);
    h.run();
    h.event(Event::Text("user: Nora Petit".into()));
    h.run();
    // Nothing selected: said, nothing done.
    h.state_mut().run(CommandId::DecodeSelection);
    h.run();
    let said = &h.state().message().expect("a message").text;
    assert!(said.contains("Select the text"), "{said}");
    assert!(!h.state().palette_is_open());

    h.state_mut()
        .active_document_mut()
        .unwrap()
        .buffer
        .select(6, 16);
    h.state_mut().run(CommandId::EncodeSelection);
    h.run();
    assert!(h.state().palette_is_open());
    h.event(Event::Text("base64".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    h.run();
    let text = h.state().active_document().unwrap().buffer.text();
    assert_eq!(text, "user: Tm9yYSBQZXRpdA==");
    // Still selected: decoded back at once.
    h.state_mut().run(CommandId::DecodeSelection);
    h.run();
    let text = h.state().active_document().unwrap().buffer.text();
    assert_eq!(text, "user: Nora Petit");
    let said = &h.state().message().expect("a message").text;
    assert!(said.contains("Base64"), "{said}");
    // Plain text: left as it is.
    h.state_mut().run(CommandId::DecodeSelection);
    h.run();
    let said = &h.state().message().expect("a message").text;
    assert!(said.contains("does not look encoded"), "{said}");
    assert_eq!(
        h.state().active_document().unwrap().buffer.text(),
        "user: Nora Petit"
    );
}

#[test]
fn the_words_of_prose_are_counted_in_the_status_bar() {
    let dir = project();
    std::fs::write(
        dir.join("notes.md"),
        "# Notes\n\nNora Petit writes a page.\n",
    )
    .unwrap();
    std::fs::write(dir.join("src/lib.rs"), "pub fn a() {}\n").unwrap();
    let notes = std::fs::canonicalize(dir.join("notes.md")).unwrap();
    let lib = std::fs::canonicalize(dir.join("src/lib.rs")).unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);

    h.state_mut().open_path(notes);
    settle(&mut h);
    h.get_by_label("6 words");
    // The selection is counted too.
    h.state_mut()
        .active_document_mut()
        .unwrap()
        .buffer
        .select(9, 19);
    h.run();
    h.get_by_label("2 of 6 words");
    // Typed: counted again.
    h.state_mut()
        .active_document_mut()
        .unwrap()
        .buffer
        .select_all();
    h.event(Event::Text("Bonjour".into()));
    h.run();
    h.get_by_label("1 word");

    // Code is not prose.
    h.state_mut().open_path(lib);
    settle(&mut h);
    assert!(h.query_by_label_contains(" word").is_none());
    h.state_mut()
        .change_settings(|s| s.editor.word_count = false);
    h.state_mut().run(CommandId::PreviousTab);
    h.run();
    assert!(h.query_by_label_contains(" word").is_none());
}

#[test]
fn read_only_files_refuse_changes_until_the_lock_is_opened() {
    let dir = project();
    std::fs::write(dir.join("Cargo.lock"), "version = 4\n").unwrap();
    std::fs::write(dir.join("src/lib.rs"), "pub fn a() {}\n").unwrap();
    let lock = std::fs::canonicalize(dir.join("Cargo.lock")).unwrap();
    let lib = std::fs::canonicalize(dir.join("src/lib.rs")).unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut()
        .change_settings(|s| s.files.read_only = vec!["*.lock".into()]);

    // Named by a pattern: read only, said in the status bar.
    h.state_mut().open_path(lock.clone());
    settle(&mut h);
    assert!(h.state().active_document().unwrap().buffer.is_read_only());
    h.event(Event::Text("x".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run_steps(2);
    let doc = h.state().active_document().unwrap();
    assert_eq!(doc.buffer.text(), "version = 4\n");
    assert!(!doc.is_dirty());
    let said = &h.state().message().expect("a message").text;
    assert!(said.contains("Cargo.lock is read-only"), "{said}");

    // The lock of the status bar opens it.
    h.get_by_role_and_label(Role::Button, "Read-only").click();
    h.run_steps(2);
    assert!(!h.state().active_document().unwrap().buffer.is_read_only());
    assert!(
        h.query_by_role_and_label(Role::Button, "Read-only")
            .is_none()
    );
    h.event(Event::Text("x".into()));
    h.run();
    assert!(h.state().active_document().unwrap().is_dirty());

    // The command closes it again.
    h.state_mut().run(CommandId::ToggleReadOnly);
    h.run();
    assert!(h.state().active_document().unwrap().buffer.is_read_only());

    // Other files stay editable; one the disk protects is read only.
    h.state_mut().open_path(lib.clone());
    settle(&mut h);
    assert!(!h.state().active_document().unwrap().buffer.is_read_only());
    let protected = dir.join("src/main.rs");
    let mut perms = std::fs::metadata(&protected).unwrap().permissions();
    perms.set_readonly(true);
    std::fs::set_permissions(&protected, perms).unwrap();
    h.state_mut()
        .open_path(std::fs::canonicalize(&protected).unwrap());
    settle(&mut h);
    assert!(h.state().active_document().unwrap().buffer.is_read_only());
    let mut perms = std::fs::metadata(&protected).unwrap().permissions();
    #[allow(clippy::permissions_set_readonly_false)]
    perms.set_readonly(false);
    std::fs::set_permissions(&protected, perms).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_text_of_the_editor_zooms_alone() {
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().run(CommandId::NewFile);
    h.run();
    h.event(Event::Paste("one\ntwo\nthree\n".into()));
    h.run();
    let size = |h: &Harness<'static, Workbench>| h.state().settings().appearance.editor_font_size;
    let scale = h.state().settings().appearance.ui_scale;
    assert_eq!(size(&h), 14.0);

    // The commands: one point at a time, then back.
    h.state_mut().run(CommandId::EditorZoomIn);
    h.state_mut().run(CommandId::EditorZoomIn);
    h.run();
    assert_eq!(size(&h), 16.0);
    assert!(h.state().message().unwrap().text.contains("16 pt"));
    h.state_mut().run(CommandId::EditorZoomOut);
    h.run();
    assert_eq!(size(&h), 15.0);
    h.state_mut().run(CommandId::EditorZoomReset);
    h.run();
    assert_eq!(size(&h), 14.0);

    // Control+wheel over the editor, up then down; the window keeps its size.
    let editor = h.get_by_role(Role::MultilineTextInput).rect();
    let wheel = |h: &mut Harness<'static, Workbench>, at: egui::Pos2, y: f32| {
        h.event(Event::PointerMoved(at));
        h.event(Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: egui::vec2(0.0, y),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: Modifiers::COMMAND,
        });
        h.run_steps(30);
    };
    wheel(&mut h, editor.center(), 1.0);
    assert_eq!(size(&h), 15.0, "one notch, one point");
    wheel(&mut h, editor.center(), -1.0);
    wheel(&mut h, editor.center(), -1.0);
    assert_eq!(size(&h), 13.0);
    // Away from the editor: nothing.
    wheel(&mut h, egui::pos2(20.0, 200.0), 1.0);
    assert_eq!(size(&h), 13.0);
    assert_eq!(h.state().settings().appearance.ui_scale, scale);

    // Off: the wheel changes nothing.
    h.state_mut().run(CommandId::EditorZoomReset);
    h.state_mut()
        .change_settings(|s| s.editor.mouse_wheel_zoom = false);
    h.run();
    let editor = h.get_by_role(Role::MultilineTextInput).rect();
    wheel(&mut h, editor.center(), 2.0);
    assert_eq!(size(&h), 14.0);
}

#[test]
fn the_searches_come_back_with_the_arrows_and_the_next_launch() {
    let config = temp("config");
    let paths = Paths::under(&config, &config);
    let with_paths = || Options {
        paths: Some(paths.clone()),
        ..Options::default()
    };
    let mut h = harness(with_paths(), vec![]);
    h.state_mut().run(CommandId::NewFile);
    h.run();
    h.event(Event::Paste("alpha beta gamma\n".into()));
    h.run();
    let query = |h: &Harness<'static, Workbench>| h.state().find_query().unwrap_or_default();
    // Two searches, each run with Enter.
    for word in ["alpha", "beta"] {
        h.key_press_modifiers(Modifiers::COMMAND, Key::F);
        h.run();
        h.key_press_modifiers(Modifiers::COMMAND, Key::A);
        h.event(Event::Text(word.into()));
        h.run();
        h.key_press(Key::Enter);
        h.run();
        h.key_press(Key::Escape);
        h.run();
    }
    // A third typed, not run: ↑ brings the searches back, ↓ what was typed.
    h.key_press_modifiers(Modifiers::COMMAND, Key::F);
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.event(Event::Text("gam".into()));
    h.run();
    h.key_press(Key::ArrowUp);
    h.run();
    assert_eq!(query(&h), "beta");
    h.key_press(Key::ArrowUp);
    h.run();
    assert_eq!(query(&h), "alpha");
    h.key_press(Key::ArrowDown);
    h.key_press(Key::ArrowDown);
    h.run();
    assert_eq!(query(&h), "gam");
    h.key_press(Key::Escape);
    h.run();
    h.state_mut().quit();
    h.run();
    drop(h);

    // Kept for the next launch, the newest first.
    let mut h = harness(with_paths(), vec![]);
    settle(&mut h);
    assert_eq!(h.state().searches()[..3], ["gam", "beta", "alpha"]);
}

#[test]
fn open_recent_lists_the_files_too_and_forgets_them_when_asked() {
    let config = temp("config");
    let paths = Paths::under(&config, &config);
    let with_paths = || Options {
        paths: Some(paths.clone()),
        ..Options::default()
    };
    let dir = project();
    std::fs::write(dir.join("src/lib.rs"), "pub fn a() {}\n").unwrap();
    let main = std::fs::canonicalize(dir.join("src/main.rs")).unwrap();
    let lib = std::fs::canonicalize(dir.join("src/lib.rs")).unwrap();
    let mut h = harness(with_paths(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().open_path(main.clone());
    settle(&mut h);
    h.state_mut().open_path(lib.clone());
    settle(&mut h);
    h.state_mut().quit();
    h.run();
    drop(h);

    // At the next launch: the folder, then the files, the one shown aside.
    let mut h = harness(with_paths(), vec![]);
    settle(&mut h);
    assert_eq!(h.state().recent_files()[..2], [lib.clone(), main.clone()]);
    h.state_mut().run(CommandId::CloseAllTabs);
    h.run();
    h.state_mut().run(CommandId::OpenRecent);
    h.run();
    // In the palette, right of the explorer, which names them too, and above
    // the closed tabs of the welcome screen.
    let in_palette = |h: &Harness<'static, Workbench>, name: &str| {
        h.query_all_by_role_and_label(Role::Button, name)
            .filter(|n| n.rect().left() > 300.0 && n.rect().top() < 300.0)
            .count()
    };
    assert_eq!(in_palette(&h, "lib.rs"), 1);
    h.query_all_by_role_and_label(Role::Button, "main.rs")
        .find(|n| n.rect().left() > 300.0 && n.rect().top() < 300.0)
        .expect("main.rs in the palette")
        .click();
    settle(&mut h);
    let shown = h.state().active_document().expect("main.rs open");
    assert_eq!(shown.path.as_ref(), Some(&main));

    // Forgotten.
    h.state_mut().run(CommandId::OpenRecent);
    h.run();
    assert_eq!(in_palette(&h, "main.rs"), 0, "the file shown is not listed");
    assert_eq!(in_palette(&h, "lib.rs"), 1);
    h.get_by_role_and_label(Role::Button, "Forget the recent folders and files")
        .click();
    h.run();
    assert!(h.state().recent_files().is_empty());
    assert!(h.state().recent_folders().is_empty());
    h.state_mut().run(CommandId::OpenRecent);
    h.run();
    h.get_by_label("No recent folder or file.");
}

#[test]
fn files_save_themselves_when_asked_to() {
    use vyron_settings::AutoSave;
    let dir = project();
    std::fs::write(dir.join("src/lib.rs"), "pub fn a() {}\n").unwrap();
    let main = std::fs::canonicalize(dir.join("src/main.rs")).unwrap();
    let lib = std::fs::canonicalize(dir.join("src/lib.rs")).unwrap();
    let mut h = harness(Options::default(), vec![Some(dir)]);
    h.state_mut().run(CommandId::OpenFolder);
    h.state_mut().open_path(main.clone());
    settle(&mut h);
    h.state_mut()
        .change_settings(|s| s.files.trim_trailing_whitespace = true);

    // Off: nothing is written.
    h.event(Event::Text("// a  ".into()));
    h.run_steps(12);
    settle(&mut h);
    assert!(h.state().active_document().unwrap().is_dirty());

    // After a delay: written once the typing stops, the spaces kept, no message.
    h.state_mut().run(CommandId::ToggleAutoSave);
    // One frame only: a longer run could reach the delay before the typing.
    h.run_steps(1);
    assert_eq!(h.state().settings().files.auto_save, AutoSave::AfterDelay);
    let said = h.state().message().unwrap().text.clone();
    assert!(said.contains("1 s after the last change"), "{said}");
    h.event(Event::Text("b  ".into()));
    assert!(h.state().active_document().unwrap().is_dirty(), "not yet");
    h.run_steps(8);
    settle(&mut h);
    assert!(!h.state().active_document().unwrap().is_dirty());
    let text = std::fs::read_to_string(&main).unwrap();
    assert!(text.starts_with("// a  b  fn main()"), "{text:?}");
    assert!(!h.state().message().unwrap().text.contains("saved"));

    // On focus change: written, tidied, when another tab is shown.
    h.state_mut()
        .change_settings(|s| s.files.auto_save = AutoSave::OnFocusChange);
    h.event(Event::Text("c  ".into()));
    h.key_press(Key::Enter);
    h.run_steps(12);
    settle(&mut h);
    assert!(
        h.state().active_document().unwrap().is_dirty(),
        "still here"
    );
    h.state_mut().open_path(lib);
    settle(&mut h);
    h.run();
    settle(&mut h);
    let text = std::fs::read_to_string(&main).unwrap();
    assert!(text.starts_with("// a  b  c\r\nfn main()"), "{text:?}");
    assert!(h.state().documents().iter().all(|d| !d.is_dirty()));

    // Off again.
    h.state_mut().run(CommandId::ToggleAutoSave);
    h.run();
    assert_eq!(h.state().settings().files.auto_save, AutoSave::Off);
}

#[test]
fn files_changed_elsewhere_are_followed() {
    let dir = project();
    let main = std::fs::canonicalize(dir.join("src/main.rs")).unwrap();
    let mut h = harness(Options::default(), vec![Some(dir)]);
    h.state_mut().run(CommandId::OpenFolder);
    h.state_mut().open_path(main.clone());
    settle(&mut h);
    let text = |h: &Harness<'static, Workbench>| h.state().active_document().unwrap().buffer.text();
    let said = |h: &Harness<'static, Workbench>| {
        h.state()
            .message()
            .map(|m| m.text.clone())
            .unwrap_or_default()
    };

    // Without changes in VYRON, the document follows its file.
    std::fs::write(&main, "fn main() {}\n").unwrap();
    h.run_steps(10);
    assert_eq!(text(&h), "fn main() {}\n");
    assert!(!h.state().active_document().unwrap().is_dirty());
    assert!(
        said(&h).contains("changed on the disk: read again"),
        "{}",
        said(&h)
    );

    // With changes, they stay, and VYRON says what to do.
    h.event(Event::Text("// mine ".into()));
    std::fs::write(&main, "fn main() { theirs(); }\n").unwrap();
    h.run_steps(10);
    assert_eq!(text(&h), "// mine fn main() {}\n");
    assert!(
        said(&h).contains("your changes are not saved"),
        "{}",
        said(&h)
    );

    // Reload from Disk takes theirs; Undo brings mine back.
    h.state_mut().run(CommandId::RevertFile);
    h.run();
    assert_eq!(text(&h), "fn main() { theirs(); }\n");
    assert!(!h.state().active_document().unwrap().is_dirty());
    assert!(
        said(&h).contains("read again from the disk"),
        "{}",
        said(&h)
    );
    h.state_mut().run(CommandId::Undo);
    h.run();
    assert_eq!(text(&h), "// mine fn main() {}\n");

    // Deleted: it stays open, and VYRON says so once.
    std::fs::remove_file(&main).unwrap();
    h.run_steps(10);
    assert!(said(&h).contains("was deleted on the disk"), "{}", said(&h));
    assert_eq!(h.state().documents().len(), 1);
}

#[test]
fn the_explorer_creates_renames_and_trashes_files() {
    let dir = project();
    let src = std::fs::canonicalize(dir.join("src")).unwrap();
    let mut h = harness(Options::default(), vec![Some(dir)]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);

    // A new file, from the menu of a folder.
    h.get_by_label("▸ src").click_secondary();
    h.run();
    // The button of the header has the same name: the menu comes last.
    h.get_all_by_label("New File…").last().unwrap().click();
    h.run();
    h.get_by_label("New file in src");
    // A name that cannot be: said, and the button waits.
    h.event(Event::Text("a?.rs".into()));
    h.run();
    h.get_by_label("The character “?” is not allowed in a file name.");
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.event(Event::Text("lib.rs".into()));
    h.run();
    h.key_press(Key::Enter);
    settle(&mut h);
    assert!(src.join("lib.rs").is_file());
    let shown = h.state().active_document().unwrap().path.clone();
    assert_eq!(shown, Some(src.join("lib.rs")), "opened");

    // Renamed: the name without its extension is selected, typed over;
    // the open document follows.
    h.get_by_role_and_label(Role::Button, "lib.rs")
        .click_secondary();
    h.run();
    h.get_by_label("Rename…").click();
    h.run();
    h.event(Event::Text("core".into()));
    h.run();
    h.key_press(Key::Enter);
    settle(&mut h);
    assert!(src.join("core.rs").is_file());
    assert!(!src.join("lib.rs").exists());
    let shown = h.state().active_document().unwrap().path.clone();
    assert_eq!(shown, Some(src.join("core.rs")));
    h.get_by_role_and_label(Role::Button, "core.rs");

    // To the trash, once confirmed: its document closes.
    h.get_by_role_and_label(Role::Button, "core.rs")
        .click_secondary();
    h.run();
    h.get_by_label("Move to Trash").click();
    h.run();
    h.get_by_label("Move “src/core.rs” to the trash?");
    h.get_by_label("Move to Trash").click();
    settle(&mut h);
    assert!(!src.join("core.rs").exists());
    assert!(h.state().documents().is_empty());
    assert!(h.query_by_label("core.rs").is_none());
}

#[test]
fn format_on_save_never_holds_a_save_back() {
    // No language server for a text file: saved at once, as it is.
    let dir = project();
    let notes = dir.join("notes.txt");
    std::fs::write(&notes, "a\n").unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut()
        .change_settings(|s| s.editor.format_on_save = true);
    h.state_mut().open_path(notes.clone());
    settle(&mut h);
    h.event(Event::Text("b  ".into()));
    h.run();
    h.state_mut().run(CommandId::Save);
    settle(&mut h);
    assert_eq!(std::fs::read_to_string(&notes).unwrap(), "b  a\n");
    assert!(!h.state().active_document().unwrap().is_dirty());
}

#[test]
fn json_is_checked_formatted_and_followed_without_a_server() {
    let dir = temp("json");
    let file = dir.join("data.json");
    let users: Vec<String> = (0..40)
        .map(|i| format!("{{\"id\":{i},\"name\":\"User {i}\",\"tags\":[\"a\",\"b\"],\"address\":{{\"city\":\"Lyon\"}}}}"))
        .collect();
    let crammed = format!("{{\"users\":[{}],\"empty\":{{}}}}", users.join(","));
    std::fs::write(&file, &crammed).unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_path(file.clone());
    settle(&mut h);
    let text = |h: &Harness<'static, Workbench>| h.state().active_document().unwrap().buffer.text();

    // One long line: a banner offers to format it, the status bar says
    // that VYRON reads JSON itself, and nothing is wrong.
    h.get_by_label_contains("crammed onto very few lines");
    h.get_by_label_contains("Built-in JSON");
    assert_eq!(h.state().problem_counts(), (0, 0));

    h.get_by_label("Format").click();
    h.run();
    let formatted = text(&h);
    assert!(
        formatted.starts_with("{\n    \"users\": [\n        {\n            \"id\": 0,"),
        "{formatted}"
    );
    assert!(formatted.contains("\"empty\": {}\n}\n"), "{formatted}");
    assert!(
        h.query_by_label_contains("crammed onto very few lines")
            .is_none()
    );

    // The path of the value under the caret, in the breadcrumbs and copied.
    let at = formatted.find("\"Lyon\"").unwrap() + 2;
    h.state_mut()
        .active_document_mut()
        .unwrap()
        .buffer
        .set_caret(at, false);
    h.run();
    h.get_by_label("users[0].address.city");
    h.state_mut().run(CommandId::CopyJsonPath);
    h.run();
    let said = h.state().message().unwrap().text.clone();
    assert_eq!(said, "Path copied: users[0].address.city");

    // Back on one line, then the formatting undone in one step.
    h.state_mut().run(CommandId::JsonMinify);
    h.run();
    assert_eq!(text(&h), crammed);
    h.state_mut().run(CommandId::Undo);
    h.run();
    assert_eq!(text(&h), formatted);

    // A mistake shows at once, where it is; formatting says where too.
    h.state_mut().run(CommandId::SelectAll);
    h.event(Event::Text("{\"a\": True, \"a\": 1}".into()));
    h.run_steps(3);
    assert_eq!(h.state().problem_counts(), (1, 0));
    h.state_mut().run(CommandId::FormatDocument);
    h.run();
    let said = h.state().message().unwrap().text.clone();
    assert!(
        said.starts_with("JSON, line 1: Unknown word: True"),
        "{said}"
    );
    assert_eq!(
        h.state().active_document().unwrap().buffer.selection().head,
        6
    );

    // Fixed: the duplicate key stays as a warning, and the save formats.
    h.state_mut().run(CommandId::SelectAll);
    h.event(Event::Text("{\"a\": true, \"a\": 1}".into()));
    h.run_steps(3);
    assert_eq!(h.state().problem_counts(), (0, 1));
    h.state_mut()
        .change_settings(|s| s.editor.format_on_save = true);
    h.state_mut().run(CommandId::Save);
    settle(&mut h);
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "{\n    \"a\": true,\n    \"a\": 1\n}\n"
    );

    // Closed: its problems go with it.
    h.state_mut().run(CommandId::CloseTab);
    h.run_steps(3);
    assert_eq!(h.state().problem_counts(), (0, 0));
}

#[test]
fn lines_are_sorted_joined_and_cleaned() {
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().run(CommandId::NewFile);
    h.run();
    for (i, line) in ["pear  ", "Apple", "pear  ", "banana "].iter().enumerate() {
        if i > 0 {
            h.key_press(Key::Enter);
        }
        h.event(Event::Text((*line).into()));
    }
    h.run();
    let text = |h: &Harness<'static, Workbench>| h.state().active_document().unwrap().buffer.text();

    // From the menu: Edit, Transform, Sort Lines Ascending.
    h.get_by_label("Edit").click();
    h.run();
    h.get_by_label("Transform").click();
    h.run();
    h.get_by_label("Sort Lines Ascending").click();
    h.run();
    assert_eq!(text(&h), "Apple\nbanana \npear  \npear  ");

    h.state_mut().run(CommandId::UniqueLines);
    h.state_mut().run(CommandId::TrimTrailingWhitespace);
    h.run();
    assert_eq!(text(&h), "Apple\nbanana\npear");
    let said = h.state().message().unwrap().text.clone();
    assert!(said.contains("2 line(s)"), "{said}");

    h.state_mut().run(CommandId::SelectAll);
    h.state_mut().run(CommandId::JoinLines);
    h.state_mut().run(CommandId::SelectAll);
    h.state_mut().run(CommandId::Uppercase);
    h.run();
    assert_eq!(text(&h), "APPLE BANANA PEAR");
    h.state_mut().run(CommandId::Undo);
    h.run();
    assert_eq!(text(&h), "Apple banana pear", "undone in one step");
}

#[test]
fn back_and_forward_follow_the_jumps() {
    let dir = temp("nav");
    let long: String = (1..=40).map(|i| format!("line {i}\n")).collect();
    std::fs::write(dir.join("a.txt"), &long).unwrap();
    std::fs::write(dir.join("b.txt"), "b\n").unwrap();
    let mut h = harness(Options::default(), vec![]);
    let caret = |h: &Harness<'static, Workbench>| {
        let d = h.state().active_document().unwrap();
        let name = d
            .path
            .as_ref()
            .unwrap()
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        (name, d.buffer.caret_position().0)
    };
    h.state_mut().open_path(dir.join("a.txt"));
    settle(&mut h);
    assert_eq!(caret(&h), ("a.txt".into(), 0));

    // Go to line 30, then to another file: two jumps.
    h.state_mut().run(CommandId::GoToLine);
    h.run();
    h.event(Event::Text("30".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(caret(&h), ("a.txt".into(), 29));
    // Typing moves the caret, but is not a jump.
    for _ in 0..12 {
        h.key_press(Key::Enter);
    }
    h.run();
    assert_eq!(caret(&h), ("a.txt".into(), 41));
    h.state_mut().open_path(dir.join("b.txt"));
    settle(&mut h);
    assert_eq!(caret(&h).0, "b.txt");

    // Back with the keyboard: where the caret was in a.txt, then the start.
    h.key_press_modifiers(Modifiers::ALT, Key::ArrowLeft);
    h.run();
    assert_eq!(caret(&h), ("a.txt".into(), 41));
    h.state_mut().run(CommandId::GoBack);
    h.run();
    assert_eq!(caret(&h), ("a.txt".into(), 0), "line 29 was left by typing");
    h.state_mut().run(CommandId::GoBack);
    h.run();
    assert_eq!(caret(&h), ("a.txt".into(), 0), "nothing further back");

    // Forward, all the way to b.txt; a new jump forgets what was ahead.
    h.state_mut().run(CommandId::GoForward);
    h.run();
    assert_eq!(caret(&h), ("a.txt".into(), 41));
    h.state_mut().run(CommandId::GoForward);
    settle(&mut h);
    assert_eq!(caret(&h).0, "b.txt");
    h.state_mut().run(CommandId::GoBack);
    h.run();
    h.state_mut().run(CommandId::GoToLine);
    h.run();
    h.event(Event::Text("5".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(caret(&h), ("a.txt".into(), 4));
    h.state_mut().run(CommandId::GoForward);
    h.run();
    assert_eq!(caret(&h), ("a.txt".into(), 4), "nothing ahead any more");
    h.state_mut().run(CommandId::GoBack);
    h.run();
    assert_eq!(caret(&h), ("a.txt".into(), 41));
    // The side buttons of the mouse.
    let tab = h.get_by_role_and_label(Role::Tab, "a.txt");
    tab.click_button(egui::PointerButton::Extra2);
    h.run();
    assert_eq!(caret(&h), ("a.txt".into(), 4));
    let tab = h.get_by_role_and_label(Role::Tab, "a.txt");
    tab.click_button(egui::PointerButton::Extra1);
    h.run();
    assert_eq!(caret(&h), ("a.txt".into(), 41));
}

#[test]
fn tabs_close_by_the_handful() {
    let dir = temp("tabs");
    for name in ["a.txt", "b.txt", "c.txt", "d.txt"] {
        std::fs::write(dir.join(name), name).unwrap();
    }
    let mut h = harness(Options::default(), vec![]);
    for name in ["a.txt", "b.txt", "c.txt", "d.txt"] {
        h.state_mut().open_path(dir.join(name));
        settle(&mut h);
    }
    let titles = |h: &Harness<'static, Workbench>| -> Vec<String> {
        h.state().documents().iter().map(|d| d.title()).collect()
    };
    assert_eq!(titles(&h), ["a.txt", "b.txt", "c.txt", "d.txt"]);

    // The menu of a tab: the tabs to its right.
    h.get_by_role_and_label(Role::Tab, "c.txt")
        .click_secondary();
    h.run();
    h.get_by_label("Close Tabs to the Right").click();
    h.run();
    assert_eq!(titles(&h), ["a.txt", "b.txt", "c.txt"]);

    // The others, from the menu of b.txt, which has changes of its own.
    h.state_mut().activate(1);
    h.run();
    h.event(Event::Text("!".into()));
    h.run();
    h.get_by_role_and_label(Role::Tab, "b.txt")
        .click_secondary();
    h.run();
    h.get_by_label("Close Other Tabs").click();
    h.run();
    assert_eq!(titles(&h), ["b.txt"]);
    assert!(h.state().confirm().is_none());

    // Closing them all asks about each change in turn; Cancel stops there.
    h.state_mut().run(CommandId::NewFile);
    h.event(Event::Text("x".into()));
    h.run();
    h.state_mut().run(CommandId::NewFile);
    h.run();
    h.state_mut().run(CommandId::CloseSavedTabs);
    h.run();
    assert_eq!(
        titles(&h),
        ["b.txt", "Untitled-1"],
        "the empty one had no changes"
    );
    h.state_mut().run(CommandId::CloseAllTabs);
    h.run();
    assert!(h.state().confirm().is_some());
    h.state_mut().answer(Answer::DontSave);
    h.run();
    assert_eq!(titles(&h), ["Untitled-1"]);
    assert!(h.state().confirm().is_some(), "the next one is asked about");
    h.state_mut().answer(Answer::Cancel);
    h.run();
    assert_eq!(titles(&h), ["Untitled-1"]);
    assert!(h.state().confirm().is_none());
}

#[test]
fn pinned_tabs_stay_at_the_left_and_come_back() {
    let config = temp("pin-config");
    let paths = Paths::under(&config, &config);
    let with_paths = || Options {
        paths: Some(paths.clone()),
        ..Options::default()
    };
    let dir = temp("pin");
    for name in ["a.txt", "b.txt", "c.txt"] {
        std::fs::write(dir.join(name), name).unwrap();
    }
    let names = |h: &Harness<'static, Workbench>| -> Vec<String> {
        h.state().documents().iter().map(|d| d.title()).collect()
    };
    let mut h = harness(with_paths(), vec![]);
    for name in ["a.txt", "b.txt", "c.txt"] {
        h.state_mut().open_path(dir.join(name));
        settle(&mut h);
    }
    // c.txt pinned: first, with a pin in place of its cross.
    h.state_mut().run(CommandId::TogglePinTab);
    h.run();
    assert_eq!(names(&h), ["c.txt", "a.txt", "b.txt"]);
    assert_eq!(h.state().active_document().unwrap().title(), "c.txt");
    h.get_by_label("Unpin c.txt");
    // From the menu of b.txt: after c.txt.
    h.get_by_role_and_label(Role::Tab, "b.txt")
        .click_secondary();
    h.run();
    h.get_by_label("Pin").click();
    h.run();
    assert_eq!(names(&h), ["c.txt", "b.txt", "a.txt"]);
    // A drag does not take a tab across the pinned ones.
    h.state_mut().move_tab(2, 0);
    assert_eq!(names(&h), ["c.txt", "b.txt", "a.txt"]);
    h.state_mut().move_tab(1, 0);
    assert_eq!(names(&h), ["b.txt", "c.txt", "a.txt"]);
    // Closing them all leaves the pinned ones.
    h.state_mut().run(CommandId::CloseAllTabs);
    h.run();
    assert_eq!(names(&h), ["b.txt", "c.txt"]);
    // The next launch pins them again.
    h.state_mut().quit();
    h.run();
    drop(h);
    let mut h = harness(with_paths(), vec![]);
    settle(&mut h);
    h.run();
    assert_eq!(names(&h), ["b.txt", "c.txt"]);
    assert!(h.state().documents().iter().all(|d| d.pinned));
    // Its pin unpins it: after the others pinned.
    h.get_by_label("Unpin b.txt").click();
    h.run();
    assert_eq!(names(&h), ["c.txt", "b.txt"]);
    assert!(!h.state().documents()[1].pinned);
}

#[test]
fn closed_tabs_come_back() {
    let dir = temp("reopen");
    let long: String = (1..=20).map(|i| format!("{i}\n")).collect();
    std::fs::write(dir.join("a.txt"), &long).unwrap();
    std::fs::write(dir.join("b.txt"), "b").unwrap();
    let mut h = harness(Options::default(), vec![]);
    for name in ["a.txt", "b.txt"] {
        h.state_mut().open_path(dir.join(name));
        settle(&mut h);
    }
    h.state_mut().activate(0);
    let d = h.state_mut().active_document_mut().unwrap();
    let at = d.buffer.position_at(12, 1);
    d.buffer.set_caret(at, false);
    h.run();
    h.state_mut().run(CommandId::CloseTab);
    h.run();
    h.state_mut().run(CommandId::CloseTab);
    h.run();
    assert!(h.state().documents().is_empty());

    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::T);
    settle(&mut h);
    assert_eq!(h.state().active_document().unwrap().title(), "b.txt");
    h.state_mut().run(CommandId::ReopenClosedTab);
    settle(&mut h);
    let d = h.state().active_document().unwrap();
    assert_eq!(d.title(), "a.txt");
    assert_eq!(d.buffer.caret_position(), (12, 1), "the caret where it was");
    h.state_mut().run(CommandId::ReopenClosedTab);
    settle(&mut h);
    assert_eq!(h.state().documents().len(), 2, "nothing more to open");
}

#[test]
fn tabs_are_dragged_into_place() {
    let dir = temp("drag");
    for name in ["a.txt", "b.txt", "c.txt"] {
        std::fs::write(dir.join(name), name).unwrap();
    }
    let mut h = harness(Options::default(), vec![]);
    for name in ["a.txt", "b.txt", "c.txt"] {
        h.state_mut().open_path(dir.join(name));
        settle(&mut h);
    }
    let titles = |h: &Harness<'static, Workbench>| -> Vec<String> {
        h.state().documents().iter().map(|d| d.title()).collect()
    };
    let from = h.get_by_role_and_label(Role::Tab, "a.txt").rect();
    let to = h.get_by_role_and_label(Role::Tab, "c.txt").rect();
    let y = from.center().y;
    let button = |x: f32, pressed| Event::PointerButton {
        pos: egui::pos2(x, y),
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    let mut x = from.center().x;
    h.event(Event::PointerMoved(egui::pos2(x, y)));
    h.event(button(x, true));
    h.run();
    // Across b.txt, then past the middle of c.txt, a little at a time.
    while x < to.center().x + 10.0 {
        x += 8.0;
        h.event(Event::PointerMoved(egui::pos2(x, y)));
        h.run();
    }
    h.event(button(x, false));
    h.run();
    assert_eq!(titles(&h), ["b.txt", "c.txt", "a.txt"]);
    assert_eq!(
        h.state().active_document().unwrap().title(),
        "a.txt",
        "the tab dragged is shown"
    );
}

#[test]
fn regular_expressions_find_and_replace() {
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().run(CommandId::NewFile);
    h.run();
    h.event(Event::Text("a=1, bé=22, c".into()));
    h.run();
    let text = |h: &Harness<'static, Workbench>| h.state().active_document().unwrap().buffer.text();

    h.state_mut().run(CommandId::Replace);
    h.run();
    h.event(Event::Text("(\\w+)=(".into()));
    h.run();
    h.get_by_role_and_label(Role::Button, "Regular expression ($1 in the replacement)")
        .click();
    h.run();
    // Not finished: the expression cannot be read, and says why.
    let bad = h.get_by_label("Invalid expression");
    assert!(bad.rect().width() > 0.0);
    // Find again: the field takes the keyboard, its text selected.
    h.state_mut().run(CommandId::Find);
    h.run();
    h.event(Event::Text("(\\w+)=(\\d+)".into()));
    h.run();
    h.get_by_label("? of 2");

    // The second field of the bar: the replacement.
    h.get_all_by_role(Role::TextInput).nth(1).unwrap().click();
    h.run();
    h.event(Event::Text("${2}:$1".into()));
    h.run();
    h.get_by_role_and_label(Role::Button, "Replace all").click();
    h.run();
    assert_eq!(text(&h), "1:a, 22:bé, c");
    h.state_mut().run(CommandId::Undo);
    h.run();
    assert_eq!(text(&h), "a=1, bé=22, c", "one step");
}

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
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "one\n");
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
    std::fs::write(&file, "edited\n").unwrap();
    h.state_mut().run(CommandId::GitRefresh);
    settle(&mut h);
    h.state_mut().run(CommandId::GitStashes);
    h.run();
    h.key_press(Key::Enter);
    h.run();
    let said = h.state().message().unwrap().text.clone();
    assert!(said.starts_with("These changes touch a.txt"), "{said}");
    assert!(!dir.join("new.txt").exists(), "nothing done");
    std::fs::write(&file, "one\n").unwrap();
    h.state_mut().run(CommandId::GitRefresh);
    settle(&mut h);
    h.state_mut().run(CommandId::GitStashes);
    h.run();
    h.key_press(Key::Enter);
    // Git works with a spinner meanwhile: steps, not a settled frame.
    h.run_steps(2);
    settle(&mut h);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "zero\none\n");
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
    h.state_mut().git_history.find = "door".into();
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
    h.state_mut().git_history.branch_name = "door-again".into();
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
        .git_history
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
    assert!(!h.state().git_history.open);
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
        let plan = h.state_mut().git_history.plan.as_mut().unwrap();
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
    assert_eq!(
        std::fs::read_to_string(dir.join("a.txt")).unwrap(),
        "three\n"
    );
}

#[test]
fn markdown_is_previewed_beside_its_text() {
    let dir = temp("preview");
    std::fs::write(
        dir.join("README.md"),
        "# Hello\n\nSome **bold** words.\n\n[the other](other.md)\n\n## Second\n\nEnd.\n",
    )
    .unwrap();
    std::fs::write(dir.join("other.md"), "# Other\n").unwrap();
    std::fs::write(dir.join("notes.txt"), "plain").unwrap();
    let mut h = harness(Options::default(), vec![]);

    // Only for Markdown.
    h.state_mut().open_path(dir.join("notes.txt"));
    settle(&mut h);
    h.state_mut().run(CommandId::MarkdownPreview);
    h.run();
    assert!(h.query_by_label("Close Preview").is_none());

    h.state_mut().open_path(dir.join("README.md"));
    settle(&mut h);
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::V);
    h.run();
    h.get_by_label("Hello");
    h.get_by_label("Some bold words.");

    // A double click goes to the passage in the text.
    // (The harness gives each event a frame of its own: time enough to
    // count two clicks as two.)
    h.ctx
        .options_mut(|o| o.input_options.max_double_click_delay = 60.0);
    let second = h.get_by_label("Second");
    second.click();
    second.click();
    h.run();
    assert_eq!(
        h.state().active_document().unwrap().buffer.caret_position(),
        (6, 0)
    );

    // A link to a file opens it.
    h.get_by_label("the other").click();
    settle(&mut h);
    assert_eq!(h.state().active_document().unwrap().title(), "other.md");
    h.get_by_label("Other");

    // The button of the title closes it.
    h.get_by_label("Close Preview").click();
    h.run();
    assert!(h.query_by_label("Other").is_none());
}

#[test]
fn text_is_replaced_in_every_file_of_the_project() {
    let dir = temp("replace");
    std::fs::write(dir.join("a.rs"), "let old = 1;\r\nold();\r\n").unwrap();
    std::fs::write(dir.join("b.rs"), "fn old() {}\n").unwrap();
    std::fs::write(dir.join("c.rs"), "fn older() {}\n").unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_folder(dir.clone());
    settle(&mut h);
    h.state_mut().open_path(dir.join("b.rs"));
    settle(&mut h);

    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::H);
    h.run();
    h.event(Event::Text("old".into()));
    h.run();
    h.get_by_role_and_label(Role::Button, "Whole word").click();
    settle(&mut h);
    h.get_by_label("3 results in 2 files");

    h.get_all_by_role(Role::TextInput).nth(1).unwrap().click();
    h.run();
    h.event(Event::Text("new".into()));
    h.run();
    h.get_by_role_and_label(Role::Button, "Replace all").click();
    h.run();
    h.get_by_label("Replace 3 matches in 2 files with “new”?");
    h.get_by_role_and_label(Role::Button, "Replace").click();
    settle(&mut h);

    // The file that is not open is written, in its own line endings.
    let a = std::fs::read_to_string(dir.join("a.rs")).unwrap();
    assert_eq!(a, "let new = 1;\r\nnew();\r\n");
    assert_eq!(
        std::fs::read_to_string(dir.join("c.rs")).unwrap(),
        "fn older() {}\n"
    );
    // The open file changes in the editor, not yet on the disk.
    let b = h.state().active_document().unwrap();
    assert_eq!(b.buffer.text(), "fn new() {}\n");
    assert!(b.is_dirty());
    assert_eq!(
        std::fs::read_to_string(dir.join("b.rs")).unwrap(),
        "fn old() {}\n"
    );
    h.get_by_label("No results");
    h.state_mut().run(CommandId::Undo);
    h.run();
    assert_eq!(
        h.state().active_document().unwrap().buffer.text(),
        "fn old() {}\n"
    );
}

#[test]
fn blocks_fold_and_the_caret_steps_over_them() {
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().run(CommandId::NewFile);
    h.run();
    h.event(Event::Paste(
        "fn main() {\n    a();\n    b();\n}\n\nfn other() {\n    c();\n}\n".into(),
    ));
    h.key_press_modifiers(Modifiers::COMMAND, Key::Home);
    h.run();
    let caret = |h: &Harness<'static, Workbench>| {
        h.state().active_document().unwrap().buffer.caret_position()
    };

    // From the menu: Edit, Folding, Fold All.
    h.get_by_label("Edit").click();
    h.run();
    h.get_by_label("Folding").click();
    h.run();
    h.get_by_label("Fold All").click();
    h.run();
    // The closing braces fold with their blocks: only the first lines stay.
    for expected in [4, 5, 8] {
        h.key_press(Key::ArrowDown);
        h.run();
        assert_eq!(caret(&h).0, expected);
    }
    h.key_press(Key::ArrowUp);
    h.run();
    assert_eq!(caret(&h), (5, 0));

    // Typing on the first line of a folded block keeps it folded.
    h.event(Event::Text("pub ".into()));
    h.run();
    h.key_press(Key::ArrowDown);
    h.run();
    assert_eq!(caret(&h).0, 8, "still folded");

    // Going to a hidden line opens its block.
    h.state_mut().run(CommandId::GoToLine);
    h.run();
    h.event(Event::Text("3".into()));
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(caret(&h).0, 2);
    h.key_press(Key::ArrowDown);
    h.run();
    assert_eq!(caret(&h).0, 3, "the block is open");

    // Folding the block of the caret brings the caret to its first line.
    h.state_mut().run(CommandId::UnfoldAll);
    h.state_mut().run(CommandId::Fold);
    h.run();
    assert_eq!(caret(&h), (0, 11));
    h.key_press(Key::ArrowDown);
    h.run();
    assert_eq!(caret(&h).0, 4);
    h.key_press(Key::ArrowUp);
    h.run();
    h.state_mut().run(CommandId::Unfold);
    h.run();
    h.key_press(Key::ArrowDown);
    h.run();
    assert_eq!(caret(&h).0, 1, "open again");
}

#[test]
fn the_first_lines_of_blocks_stay_at_the_top() {
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().run(CommandId::NewFile);
    h.run();
    let mut text = String::from("struct A;\n\nimpl A {\n    fn go(&self) {\n");
    for i in 0..200 {
        text.push_str(&format!("        let a{i} = {i};\n"));
    }
    text.push_str("    }\n}\n");
    h.event(Event::Paste(text));
    h.run();
    let sticky = |h: &Harness<'static, Workbench>| {
        h.state()
            .active_document()
            .unwrap()
            .view
            .sticky
            .as_ref()
            .map(|(_, lines)| lines.clone())
    };
    // Far into the body of `go`: `impl A {` and `fn go(&self) {` stay.
    h.state_mut().run(CommandId::GoToLine);
    h.run();
    h.event(Event::Text("150".into()));
    h.key_press(Key::Enter);
    h.run();
    h.run();
    assert_eq!(sticky(&h), Some(vec![2, 3]));
    // At the top, nothing stays.
    h.key_press_modifiers(Modifiers::COMMAND, Key::Home);
    h.run();
    h.run();
    assert_eq!(sticky(&h), None);
}

#[test]
fn the_editor_splits_in_two_sides_of_their_own() {
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().run(CommandId::NewFile);
    h.run();
    let text: String = (0..300).map(|i| format!("line {i}\n")).collect();
    h.event(Event::Paste(text));
    h.key_press_modifiers(Modifiers::COMMAND, Key::Home);
    h.run();
    let caret = |h: &Harness<'static, Workbench>| {
        h.state().active_document().unwrap().buffer.caret_position()
    };
    let editors =
        |h: &Harness<'static, Workbench>| h.query_all_by_role(Role::MultilineTextInput).count();

    // From the menu: View, Split Editor. The new side, on the right, has
    // the keyboard.
    h.get_by_label("View").click();
    h.run();
    h.get(egui_kittest::kittest::by().label_contains("Split Editor Ctrl"))
        .click();
    settle(&mut h);
    assert_eq!(editors(&h), 2);
    h.state_mut().run(CommandId::GoToLine);
    h.run();
    h.event(Event::Text("250".into()));
    h.key_press(Key::Enter);
    settle(&mut h);
    assert_eq!(caret(&h), (249, 0));

    // The left side kept its own caret; what is typed there moves the
    // caret of the right side with the text.
    h.state_mut().run(CommandId::FocusLeftSide);
    settle(&mut h);
    assert_eq!(caret(&h), (0, 0));
    h.event(Event::Text("new".into()));
    h.key_press(Key::Enter);
    settle(&mut h);
    h.state_mut().run(CommandId::FocusRightSide);
    settle(&mut h);
    assert_eq!(caret(&h), (250, 0), "still on `line 249`");
    h.event(Event::Text("!".into()));
    settle(&mut h);
    let doc = h.state().active_document().unwrap().buffer.text();
    assert!(doc.starts_with("new\nline 0\n"));
    assert!(doc.contains("\n!line 249\n"));

    // A click on the left side chooses it.
    let left = h
        .query_all_by_role(Role::MultilineTextInput)
        .min_by(|a, b| a.rect().left().total_cmp(&b.rect().left()))
        .unwrap()
        .rect();
    let pos = egui::pos2(left.left() + 120.0, 160.0);
    h.event(Event::PointerMoved(pos));
    h.run();
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        h.run();
    }
    settle(&mut h);
    assert!(caret(&h).0 < 40, "the caret of the left side");

    // Joined again: one side, the chosen one.
    h.state_mut().run(CommandId::SplitEditor);
    settle(&mut h);
    assert_eq!(editors(&h), 1);
    assert!(caret(&h).0 < 40);
}

/// A model server on this machine that answers every conversation the
/// same way, and keeps the requests it received.
fn model_server(answer: &'static str) -> (String, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}/v1", listener.local_addr().unwrap());
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let log = seen.clone();
    std::thread::spawn(move || {
        for socket in listener.incoming() {
            let Ok(mut socket) = socket else { break };
            let mut request = Vec::new();
            let mut buf = [0u8; 8192];
            while let Ok(n) = socket.read(&mut buf) {
                request.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&request).to_string();
                if let Some(end) = text.find("\r\n\r\n") {
                    let length = text[..end]
                        .lines()
                        .find_map(|l| {
                            let l = l.to_ascii_lowercase();
                            l.strip_prefix("content-length:")
                                .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                        })
                        .unwrap_or(0);
                    if request.len() >= end + 4 + length {
                        break;
                    }
                }
                if n == 0 {
                    break;
                }
            }
            let text = String::from_utf8_lossy(&request).to_string();
            let (kind, body) = if text.starts_with("GET /v1/models") {
                (
                    "application/json",
                    r#"{"data":[{"id":"tiny"},{"id":"zeta"}]}"#.to_owned(),
                )
            } else {
                let mut events = String::from(
                    "data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"The user wants a greeting.\"}}]}\n\n",
                );
                for piece in answer.split_inclusive(' ') {
                    let piece = format!(
                        "\"{}\"",
                        piece
                            .replace('\\', "\\\\")
                            .replace('"', "\\\"")
                            .replace('\n', "\\n")
                    );
                    events.push_str(&format!(
                        "data: {{\"choices\":[{{\"delta\":{{\"content\":{piece}}}}}]}}\n\n"
                    ));
                }
                events.push_str("data: [DONE]\n\n");
                ("text/event-stream", events)
            };
            log.lock().unwrap().push(text);
            let _ = socket.write_all(
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .as_bytes(),
            );
        }
    });
    (endpoint, seen)
}

#[test]
fn the_assistant_answers_with_the_file_and_its_code_goes_in() {
    let (endpoint, seen) =
        model_server("Here is a greeting:\n\n```rust\nprintln!(\"hello\");\n```\n");
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().change_settings(|s| {
        s.ai.provider = "custom".into();
        s.ai.addresses.insert("custom".into(), endpoint);
        s.ai.level = "high".into();
    });
    h.state_mut().run(CommandId::NewFile);
    h.run();
    h.event(Event::Paste("fn main() {\n\n}\n".into()));
    h.run();

    // Mod+L opens the assistant, the keyboard in its question.
    h.key_press_modifiers(Modifiers::COMMAND, Key::L);
    h.run();
    h.run();
    h.event(Event::Text("Write a greeting".into()));
    h.run();
    h.key_press(Key::Enter);
    let start = std::time::Instant::now();
    while start.elapsed() < std::time::Duration::from_secs(10) {
        h.run();
        let done = h
            .query(egui_kittest::kittest::by().label_contains("Insert at the caret"))
            .is_some()
            && h.query(egui_kittest::kittest::by().label_contains("Stop the answer"))
                .is_none()
            && h.query(egui_kittest::kittest::by().label_contains("tiny · ≈ "))
                .is_some();
        if done {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    h.run();
    assert!(
        h.query(egui_kittest::kittest::by().label_contains("Here is a greeting"))
            .is_some()
    );
    // The server did not count the tokens: they are estimated.
    assert!(
        h.query(egui_kittest::kittest::by().label_contains("tiny · ≈ "))
            .is_some()
    );
    // The question went with the file, to the first model of the server.
    let chat = seen
        .lock()
        .unwrap()
        .iter()
        .find(|r| r.starts_with("POST /v1/chat/completions"))
        .cloned()
        .expect("a conversation was sent");
    assert!(chat.contains("Write a greeting"), "{chat}");
    assert!(chat.contains("fn main() {"), "{chat}");
    assert!(chat.contains("\"model\":\"tiny\""), "{chat}");
    // A server with no setting of its own for thinking is told in words.
    assert!(chat.contains("step by step"), "{chat}");
    // The reasoning of the model, folded above its answer.
    h.get(egui_kittest::kittest::by().label_contains("Reasoning"))
        .click();
    h.run();
    assert!(
        h.query(egui_kittest::kittest::by().label_contains("The user wants a greeting"))
            .is_some()
    );

    // The code of the answer goes at the caret.
    h.state_mut()
        .active_document_mut()
        .unwrap()
        .buffer
        .set_caret(12, false);
    h.get(egui_kittest::kittest::by().label_contains("Insert at the caret"))
        .click();
    h.run();
    let text = h.state().active_document().unwrap().buffer.text();
    assert_eq!(text, "fn main() {\nprintln!(\"hello\");\n}\n");
}

#[test]
fn the_assistant_follows_the_project_rules_and_takes_files_named_with_at() {
    let (endpoint, seen) = model_server("Noted.");
    let dir = temp("at-mentions");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("src/main.rs"), "fn main() { greet(); }\n").unwrap();
    std::fs::write(dir.join("AGENTS.md"), "Always answer in short sentences.\n").unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().change_settings(|s| {
        s.ai.provider = "custom".into();
        s.ai.addresses.insert("custom".into(), endpoint);
    });
    h.state_mut().open_folder(dir.clone());
    settle(&mut h);

    h.key_press_modifiers(Modifiers::COMMAND, Key::L);
    h.run();
    h.run();
    // The rules of the project are said under the question.
    assert!(
        h.query(egui_kittest::kittest::by().label_contains("Project rules: AGENTS.md"))
            .is_some()
    );
    // After @, the files of the project are proposed; Tab takes the first.
    h.event(Event::Text("Explain @mai".into()));
    let start = std::time::Instant::now();
    while start.elapsed() < std::time::Duration::from_secs(10) {
        settle(&mut h);
        if h.query(egui_kittest::kittest::by().label_contains("@src/main.rs"))
            .is_some()
        {
            break;
        }
    }
    h.key_press(Key::Tab);
    h.run();
    h.event(Event::Text("and @problems".into()));
    h.run();
    // A name typed whole: Enter sends.
    h.key_press(Key::Enter);
    let start = std::time::Instant::now();
    while start.elapsed() < std::time::Duration::from_secs(10) {
        h.run();
        if h.query(egui_kittest::kittest::by().label_contains("Noted."))
            .is_some()
        {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let chat = seen
        .lock()
        .unwrap()
        .iter()
        .find(|r| r.starts_with("POST /v1/chat/completions"))
        .cloned()
        .expect("a conversation was sent");
    assert!(
        chat.contains("Explain @src/main.rs and @problems"),
        "{chat}"
    );
    assert!(chat.contains("fn main() { greet(); }"), "{chat}");
    assert!(chat.contains("Always answer in short sentences."), "{chat}");
    assert!(chat.contains("@problems"), "{chat}");
    // What the question named is shown with it.
    assert!(
        h.query_all(egui_kittest::kittest::by().label_contains("@src/main.rs"))
            .count()
            >= 2
    );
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
fn a_provider_that_needs_a_key_says_where_to_put_it() {
    if std::env::var("SAMBANOVA_API_KEY").is_ok() {
        return;
    }
    let mut h = harness(Options::default(), vec![]);
    h.state_mut()
        .change_settings(|s| s.ai.provider = "sambanova".into());
    h.key_press_modifiers(Modifiers::COMMAND, Key::L);
    h.run();
    h.run();
    assert!(
        h.query(egui_kittest::kittest::by().label_contains("are sent to SambaNova"))
            .is_some()
    );
    h.event(Event::Text("Hello".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    h.run();
    assert!(
        h.query(egui_kittest::kittest::by().label_contains("SAMBANOVA_API_KEY"))
            .is_some()
    );
    assert!(
        h.query(egui_kittest::kittest::by().label_contains("Get a key"))
            .is_some()
    );
}

#[test]
fn a_key_pasted_in_the_settings_is_saved_and_tested() {
    let (endpoint, seen) = model_server("Hi");
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().change_settings(|s| {
        s.ai.provider = "groq".into();
        s.ai.addresses.insert("groq".into(), endpoint);
    });
    h.key_press_modifiers(Modifiers::COMMAND, Key::L);
    h.run();
    h.run();
    h.get(egui_kittest::kittest::by().label("Assistant settings"))
        .click();
    h.run();
    h.run();
    h.get(egui_kittest::kittest::by().role(egui::Role::PasswordInput))
        .click();
    h.run();
    h.event(Event::Text("gsk_secret".into()));
    h.run();
    h.get(egui_kittest::kittest::by().label("Save and test"))
        .click();
    let start = std::time::Instant::now();
    while h
        .query(egui_kittest::kittest::by().label_contains("It works: 2 models"))
        .is_none()
    {
        assert!(start.elapsed() < std::time::Duration::from_secs(10));
        h.run();
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    // The key went to the provider, and is kept: the field says so.
    let asked = seen.lock().unwrap().join("\n");
    assert!(asked.contains("Bearer gsk_secret"), "{asked}");
    assert!(
        h.query(egui_kittest::kittest::by().label("Forget"))
            .is_some()
    );
}

#[test]
fn the_assistant_rewrites_the_selected_lines_once_accepted() {
    let (endpoint, seen) =
        model_server("Here:\n```rust\n    let total = 1;\n    let twice = total * 2;\n```\n");
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().change_settings(|s| {
        s.ai.provider = "custom".into();
        s.ai.addresses.insert("custom".into(), endpoint);
    });
    h.state_mut().run(CommandId::NewFile);
    h.run();
    let before = "fn main() {\n    let x = 1;\n}\n";
    h.event(Event::Paste(before.into()));
    h.run();
    h.state_mut()
        .active_document_mut()
        .unwrap()
        .buffer
        .select(14, 22);
    // Mod+Shift+I: the bar, the keyboard in its instruction.
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::I);
    h.run();
    h.run();
    h.event(Event::Text("Rename x and double it".into()));
    h.run();
    h.key_press(Key::Enter);
    let start = std::time::Instant::now();
    loop {
        h.run();
        let accept = h.query(egui_kittest::kittest::by().label_contains("Accept"));
        if accept.is_some_and(|a| !egui_kittest::kittest::NodeT::accesskit_node(&a).is_disabled()) {
            break;
        }
        assert!(
            start.elapsed() < std::time::Duration::from_secs(10),
            "no change came"
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    // The change, line by line; the document as it was until accepted.
    assert!(
        h.query(egui_kittest::kittest::by().label_contains("−     let x = 1;"))
            .is_some()
    );
    assert!(
        h.query(egui_kittest::kittest::by().label_contains("+     let twice = total * 2;"))
            .is_some()
    );
    assert!(
        h.query(egui_kittest::kittest::by().label_contains("+2  −1"))
            .is_some()
    );
    assert_eq!(h.state().active_document().unwrap().buffer.text(), before);
    let chat = seen
        .lock()
        .unwrap()
        .iter()
        .find(|r| r.starts_with("POST /v1/chat/completions"))
        .cloned()
        .unwrap();
    assert!(chat.contains("Rename x and double it"), "{chat}");
    assert!(chat.contains("Lines 2 to 2, to rewrite"), "{chat}");

    h.get(egui_kittest::kittest::by().label_contains("Accept"))
        .click();
    h.run();
    let after = "fn main() {\n    let total = 1;\n    let twice = total * 2;\n}\n";
    assert_eq!(h.state().active_document().unwrap().buffer.text(), after);
    assert!(
        h.query(egui_kittest::kittest::by().label_contains("Accept"))
            .is_none()
    );
    // One undo takes it all back.
    h.state_mut().run(CommandId::Undo);
    h.run();
    assert_eq!(h.state().active_document().unwrap().buffer.text(), before);

    // Escape leaves the document as it is.
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::I);
    h.run();
    h.run();
    h.key_press(Key::Escape);
    h.run();
    assert!(
        h.query(egui_kittest::kittest::by().label_contains("Describe the"))
            .is_none()
    );
}

/// The suggestion after the caret, once it is there.
fn wait_for_ghost(h: &mut egui_kittest::Harness<'_, Workbench>) -> (usize, String) {
    let start = std::time::Instant::now();
    loop {
        if let Some(ghost) = h.state().active_document().unwrap().view.ghost.clone() {
            return ghost;
        }
        assert!(
            start.elapsed() < std::time::Duration::from_secs(10),
            "no suggestion came"
        );
        h.step();
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

#[test]
fn the_assistant_suggests_what_follows_and_tab_takes_it() {
    let (endpoint, seen) = model_server("a + b");
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().change_settings(|s| {
        s.ai.provider = "custom".into();
        s.ai.addresses.insert("custom".into(), endpoint);
    });
    h.state_mut().run(CommandId::NewFile);
    h.run();
    let start = "fn add(a: i32, b: i32) -> i32 {\n    \n}\n";
    h.event(Event::Paste(start.into()));
    h.run();
    let caret = start.find("    \n").unwrap() + 4;
    h.state_mut()
        .active_document_mut()
        .unwrap()
        .buffer
        .set_caret(caret, false);
    h.run();

    // Off by default: what is typed asks nothing.
    h.event(Event::Text("a".into()));
    for _ in 0..60 {
        h.step();
    }
    assert!(h.state().active_document().unwrap().view.ghost.is_none());
    assert!(seen.lock().unwrap().iter().all(|r| !r.starts_with("POST")));

    // On: a moment after the key, what is missing, after the caret.
    h.state_mut().run(CommandId::ToggleInlineSuggestions);
    h.run();
    assert!(h.state().settings().ai.inline);
    h.event(Event::Text(" ".into()));
    let (at, text) = wait_for_ghost(&mut h);
    assert_eq!((at, text.as_str()), (caret + 2, "+ b"));
    let chat = seen
        .lock()
        .unwrap()
        .iter()
        .find(|r| r.starts_with("POST"))
        .cloned()
        .unwrap();
    assert!(chat.contains("i32 {\\n    a <CURSOR>\\n}"), "{chat}");

    // What is typed of it keeps the rest.
    h.event(Event::Text("+".into()));
    h.run();
    let ghost = h.state().active_document().unwrap().view.ghost.clone();
    assert_eq!(ghost, Some((caret + 3, " b".into())));

    // Tab takes it, the caret after it.
    h.key_press(Key::Tab);
    h.run();
    let doc = h.state().active_document().unwrap();
    assert_eq!(
        doc.buffer.text(),
        "fn add(a: i32, b: i32) -> i32 {\n    a + b\n}\n"
    );
    assert_eq!(doc.buffer.selection().head, caret + 5);
    assert!(doc.view.ghost.is_none());

    // On a new line, it comes again; Escape leaves it.
    h.key_press(Key::Enter);
    let (_, text) = wait_for_ghost(&mut h);
    assert_eq!(text, "a + b");
    h.key_press(Key::Escape);
    h.run();
    let doc = h.state().active_document().unwrap();
    assert!(doc.view.ghost.is_none());
    assert_eq!(
        doc.buffer.text(),
        "fn add(a: i32, b: i32) -> i32 {\n    a + b\n    \n}\n"
    );

    // Asked with its command, even off.
    h.state_mut().run(CommandId::ToggleInlineSuggestions);
    h.run();
    assert!(!h.state().settings().ai.inline);
    h.state_mut().run(CommandId::SuggestCode);
    let (_, text) = wait_for_ghost(&mut h);
    assert_eq!(text, "a + b");
}

/// An Ollama on this machine: two models, one more downloaded on demand,
/// and the requests it received.
fn ollama_server() -> (String, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let log = seen.clone();
    std::thread::spawn(move || {
        let mut models = vec!["small:1b".to_owned(), "big:70b".to_owned()];
        for socket in listener.incoming() {
            let Ok(mut socket) = socket else { break };
            let mut request = Vec::new();
            let mut buf = [0u8; 8192];
            while let Ok(n) = socket.read(&mut buf) {
                request.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&request).to_string();
                if let Some(end) = text.find("\r\n\r\n") {
                    let length = text[..end]
                        .lines()
                        .find_map(|l| {
                            l.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                        })
                        .unwrap_or(0);
                    if request.len() >= end + 4 + length {
                        break;
                    }
                }
                if n == 0 {
                    break;
                }
            }
            let text = String::from_utf8_lossy(&request).to_string();
            let body = if text.starts_with("GET /api/tags") {
                let list: Vec<String> = models
                    .iter()
                    .map(|m| format!("{{\"name\":\"{m}\",\"size\":1000000}}"))
                    .collect();
                format!("{{\"models\":[{}]}}", list.join(","))
            } else if text.starts_with("POST /api/pull") {
                models.push("qwen3:8b".into());
                [
                    r#"{"status":"pulling manifest"}"#,
                    r#"{"status":"pulling 1234","total":100,"completed":40}"#,
                    r#"{"status":"pulling 1234","total":100,"completed":100}"#,
                    r#"{"status":"success"}"#,
                ]
                .join("\n")
                    + "\n"
            } else if text.starts_with("DELETE /api/delete") {
                models.retain(|m| !text.contains(&format!("\"{m}\"")));
                String::new()
            } else {
                "{}".to_owned()
            };
            log.lock().unwrap().push(text);
            let _ = socket.write_all(
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .as_bytes(),
            );
        }
    });
    (endpoint, seen)
}

/// Draws frames until a label shows, for ten seconds at most.
fn wait_for(h: &mut egui_kittest::Harness<'_, Workbench>, label: &str) {
    let start = std::time::Instant::now();
    while h
        .query(egui_kittest::kittest::by().label_contains(label))
        .is_none()
    {
        assert!(
            start.elapsed() < std::time::Duration::from_secs(10),
            "{label} never showed"
        );
        // A spinner repaints without end: one frame at a time.
        h.step();
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

#[test]
fn ollama_models_are_downloaded_and_removed_from_the_panel() {
    let (endpoint, seen) = ollama_server();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().change_settings(|s| {
        s.ai.provider = "ollama".into();
        s.ai.addresses.insert("ollama".into(), endpoint);
    });
    h.key_press_modifiers(Modifiers::COMMAND, Key::L);
    h.run();
    wait_for(&mut h, "small:1b");

    // A model offered is downloaded, then chosen.
    h.get(egui_kittest::kittest::by().label_contains("small:1b"))
        .click();
    h.run();
    h.get(egui_kittest::kittest::by().label("qwen3:8b")).click();
    h.run();
    h.get(egui_kittest::kittest::by().label("Download")).click();
    h.run();
    wait_for(&mut h, "qwen3:8b is ready.");
    assert_eq!(h.state().settings().ai.model(), "qwen3:8b");
    assert!(
        seen.lock()
            .unwrap()
            .iter()
            .any(|r| r.starts_with("POST /api/pull") && r.contains("qwen3:8b"))
    );

    // A model is removed once confirmed.
    wait_for(&mut h, "qwen3:8b  ");
    h.get(egui_kittest::kittest::by().label_contains("qwen3:8b  "))
        .click();
    h.run();
    h.get_all(egui_kittest::kittest::by().label("Remove this model from the machine"))
        .next()
        .unwrap()
        .click();
    h.run();
    h.run();
    assert!(
        h.query(egui_kittest::kittest::by().label("Remove small:1b?"))
            .is_some()
    );
    h.get(egui_kittest::kittest::by().label("Remove this model from the machine"))
        .click();
    let start = std::time::Instant::now();
    while !seen
        .lock()
        .unwrap()
        .iter()
        .any(|r| r.starts_with("DELETE /api/delete") && r.contains("small:1b"))
    {
        assert!(start.elapsed() < std::time::Duration::from_secs(10));
        h.run();
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// A model that gives each reply in turn, and lists one model.
fn script_server(replies: Vec<&'static str>) -> String {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}/v1", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        let mut replies = replies.into_iter();
        for socket in listener.incoming() {
            let Ok(mut socket) = socket else { break };
            let mut request = Vec::new();
            let mut buf = [0u8; 8192];
            while let Ok(n) = socket.read(&mut buf) {
                request.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&request).to_string();
                if let Some(end) = text.find("\r\n\r\n") {
                    let length = text[..end]
                        .lines()
                        .find_map(|l| {
                            l.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                        })
                        .unwrap_or(0);
                    if request.len() >= end + 4 + length {
                        break;
                    }
                }
                if n == 0 {
                    break;
                }
            }
            let text = String::from_utf8_lossy(&request).to_string();
            let (kind, body) = if text.starts_with("GET") {
                ("application/json", r#"{"data":[{"id":"tiny"}]}"#.to_owned())
            } else {
                let reply = replies.next().unwrap_or("Nothing more.");
                let content = format!(
                    "\"{}\"",
                    reply
                        .replace('\\', "\\\\")
                        .replace('"', "\\\"")
                        .replace('\n', "\\n")
                );
                (
                    "text/event-stream",
                    format!(
                        "data: {{\"choices\":[{{\"delta\":{{\"content\":{content}}}}}]}}\n\ndata: [DONE]\n\n"
                    ),
                )
            };
            let _ = socket.write_all(
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .as_bytes(),
            );
        }
    });
    endpoint
}

#[test]
fn the_agent_changes_the_project_runs_what_is_allowed_and_undoes_it() {
    let dir = temp("agent");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    let before = "pub fn add(a: i32, b: i32) -> i32 {\n    a - b\n}\n";
    std::fs::write(dir.join("src/lib.rs"), before).unwrap();
    let endpoint = script_server(vec![
        "I read it.\n```json\n{\"tool\":\"read_file\",\"path\":\"src/lib.rs\"}\n```",
        "It subtracts.\n```json\n{\"tool\":\"edit_file\",\"path\":\"src/lib.rs\",\"old\":\"a - b\",\"new\":\"a + b\"}\n```",
        "I check.\n```json\n{\"tool\":\"run\",\"command\":\"echo checked\"}\n```",
        "```json\n{\"tool\":\"finish\",\"summary\":\"Fixed **add**.\"}\n```",
    ]);
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().change_settings(|s| {
        s.ai.provider = "custom".into();
        s.ai.addresses.insert("custom".into(), endpoint);
    });
    h.state_mut().open_folder(dir.clone());
    settle(&mut h);
    h.state_mut().open_path(dir.join("src/lib.rs"));
    settle(&mut h);

    h.state_mut().run(CommandId::AskAgent);
    h.run();
    h.run();
    h.event(Event::Text("Fix add".into()));
    h.run();
    h.key_press(Key::Enter);
    wait_for(&mut h, "The agent wants to run this command");
    assert!(
        h.query(egui_kittest::kittest::by().label_contains("Edits src/lib.rs"))
            .is_some()
    );
    // The editor follows the file the agent changed.
    let text = h.state().active_document().unwrap().buffer.text();
    assert!(text.contains("a + b"), "{text}");
    h.get(egui_kittest::kittest::by().label_contains("Allow"))
        .click();
    wait_for(&mut h, "Fixed");
    wait_for(&mut h, "Files changed: 1");
    assert!(
        h.query(egui_kittest::kittest::by().label_contains("Runs echo checked"))
            .is_some()
    );

    // Every change is undone, the editor with it.
    h.run();
    h.get(egui_kittest::kittest::by().label_contains("Undo all"))
        .click();
    h.run();
    h.run();
    assert_eq!(
        std::fs::read_to_string(dir.join("src/lib.rs")).unwrap(),
        before
    );
    assert_eq!(h.state().active_document().unwrap().buffer.text(), before);
    let _ = std::fs::remove_dir_all(dir);
}

/// Draws until the command of an extension has answered.
fn wait_for_extension(
    h: &mut egui_kittest::Harness<'_, Workbench>,
    what: impl Fn(&Workbench) -> bool,
) {
    let start = std::time::Instant::now();
    while !what(h.state()) {
        assert!(
            start.elapsed() < std::time::Duration::from_secs(30),
            "the extension did not answer"
        );
        h.step();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    h.run();
}

/// Types in the palette and runs what comes first.
fn palette_run(h: &mut egui_kittest::Harness<'_, Workbench>, query: &str) {
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::P);
    h.run();
    h.event(Event::Text(query.into()));
    h.run();
    h.key_press(Key::Enter);
    h.step();
}

#[test]
fn extensions_install_with_their_permissions_and_run_from_the_palette() {
    let config = temp("extensions");
    let paths = Paths::under(&config, &config);
    let stats = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../extensions/stats");
    let mut h = harness(
        Options {
            paths: Some(paths.clone()),
            ..Options::default()
        },
        vec![Some(stats)],
    );
    h.state_mut().run(CommandId::ShowExtensions);
    // The modules of the catalog are compiled beside the interface: the
    // first frame only starts it.
    h.step();
    assert!(h.state().is_busy());
    settle(&mut h);
    h.get_by_label("INSTALLED · 0");
    h.get_by_label("CATALOG");

    // From the catalog: its permissions are asked for first.
    h.get_all_by_label("Install").next().unwrap().click();
    h.run();
    h.get_by_label("Install “Case”?");
    // In the question and in the catalog.
    assert_eq!(
        h.get_all_by_label_contains("Change the text of the editor")
            .count(),
        3
    );
    h.get_by_label("Allow and install").click();
    h.run();
    assert_eq!(h.state().message().unwrap().text, "“Case” 1.0.0 installed.");
    h.get_by_label("INSTALLED · 1");
    assert!(paths.extensions.join("vyron.case/extension.wasm").is_file());

    // Its commands are in the palette: on the word at the caret.
    h.state_mut().run(CommandId::NewFile);
    h.run();
    h.event(Event::Paste("let parseHttpRequest = 1;".into()));
    h.run();
    h.state_mut()
        .active_document_mut()
        .unwrap()
        .buffer
        .set_caret(8, false);
    palette_run(&mut h, "snake");
    wait_for_extension(&mut h, |wb| {
        wb.active_document()
            .unwrap()
            .buffer
            .text()
            .contains("parse_http")
    });
    let doc = h.state().active_document().unwrap();
    assert_eq!(doc.buffer.text(), "let parse_http_request = 1;");
    assert_eq!(doc.buffer.selected_text(), "parse_http_request");

    // From a folder, the same way; its message is shown.
    h.state_mut().run(CommandId::InstallExtension);
    // Its module is compiled beside the interface, then offered.
    assert!(h.state().is_busy());
    settle(&mut h);
    h.get_by_label("Install “Text statistics”?");
    assert!(h.get_all_by_label_contains("Show messages").count() >= 2);
    h.get_by_label("Allow and install").click();
    h.run();
    h.get_by_label("INSTALLED · 2");
    h.state_mut()
        .active_document_mut()
        .unwrap()
        .buffer
        .select(0, 0);
    palette_run(&mut h, "count words");
    wait_for_extension(&mut h, |wb| {
        wb.message()
            .is_some_and(|m| m.text.starts_with("Text statistics"))
    });
    assert_eq!(
        h.state().message().unwrap().text,
        "Text statistics · 4 words · 1 lines · 27 characters (24 not blank) · 1 min to read"
    );

    // Turned off, its commands leave the palette; off it stays.
    h.get_by_label("Enabled Case").click();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::P);
    h.run();
    h.event(Event::Text("snake".into()));
    h.run();
    assert!(h.query_by_label_contains("To snake_case").is_none());
    h.key_press(Key::Escape);
    h.run();
    let again = vyron_extensions_state(&paths);
    assert!(again.contains("vyron.case"), "{again}");

    // Uninstalled, it is gone from the disk.
    h.get_all_by_label("Uninstall").next().unwrap().click();
    h.run();
    assert_eq!(h.state().message().unwrap().text, "“Case” uninstalled.");
    h.get_by_label("INSTALLED · 1");
    assert!(!paths.extensions.join("vyron.case").exists());

    // Changed on the disk behind its back: it is off, until installed again,
    // and its permissions are asked for again.
    let module = paths.extensions.join("vyron.text-stats/extension.wasm");
    let mut bytes = std::fs::read(&module).unwrap();
    bytes.push(0);
    std::fs::write(&module, bytes).unwrap();
    drop(h);
    let mut h = harness(
        Options {
            paths: Some(paths.clone()),
            ..Options::default()
        },
        vec![],
    );
    h.state_mut().run(CommandId::ShowExtensions);
    settle(&mut h);
    h.get_by_label_contains("Modified on the disk since it was installed");
    assert!(h.query_by_label("Enabled Text statistics").is_none());
    h.get_by_label("Install again").click();
    h.run();
    h.get_by_label("Install “Text statistics”?");
    h.get_by_label("Allow and install").click();
    h.run();
    assert!(h.query_by_label_contains("Modified on the disk").is_none());
    h.get_by_label("Enabled Text statistics");
}

fn vyron_extensions_state(paths: &Paths) -> String {
    std::fs::read_to_string(paths.extensions.join("state.toml")).unwrap_or_default()
}

/// Draws until `ok`, five seconds at most: Neovim answers from another process.
fn until(h: &mut Harness<'static, Workbench>, what: &str, ok: impl Fn(&Workbench) -> bool) {
    let start = std::time::Instant::now();
    while !ok(h.state()) {
        assert!(
            start.elapsed() < std::time::Duration::from_secs(10),
            "{what}: {:?}",
            h.state().neovim_screen()
        );
        h.step();
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

#[test]
fn neovim_mode_edits_with_a_real_neovim() {
    if vyron_nvim::find_program("", &vyron_nvim::NeovideConfig::default()).is_none() {
        eprintln!("no nvim: skipped");
        return;
    }
    let dir = project();
    let mut h = harness(
        Options {
            folder: Some(dir.clone()),
            ..Default::default()
        },
        vec![],
    );
    settle(&mut h);
    h.state_mut()
        .change_settings(|s| s.neovim.args = vec!["--clean".into(), "-n".into()]);
    h.state_mut().run(CommandId::ToggleNeovim);
    until(&mut h, "Neovim starts", |wb| {
        wb.neovim_screen().is_some_and(|s| s.contains('~'))
    });
    assert!(h.state().settings().neovim.enabled, "the choice is kept");
    h.get_by_role_and_label(Role::MultilineTextInput, "Neovim");
    // The explorer opens files in Neovim.
    h.get_by_label("▸ src").click();
    settle(&mut h);
    h.get_by_label("main.rs").click();
    until(&mut h, "the file in Neovim", |wb| {
        wb.neovim_screen().is_some_and(|s| s.contains("println!"))
    });
    // Keys go to Neovim, even those that are shortcuts of VYRON.
    h.get_by_role_and_label(Role::MultilineTextInput, "Neovim")
        .click();
    h.step();
    h.event(Event::Text("ggOhello <vyron>".into()));
    h.key_press(Key::Escape);
    until(&mut h, "the typed text", |wb| {
        wb.neovim_screen()
            .is_some_and(|s| s.starts_with("hello <vyron>"))
    });
    // Ctrl+A is "select all" in VYRON, "increment" in Neovim.
    h.event(Event::Text("Otask 41".into()));
    h.key_press(Key::Escape);
    h.key_press_modifiers(Modifiers::CTRL, Key::A);
    until(&mut h, "Ctrl+A goes to Neovim", |wb| {
        wb.neovim_screen().is_some_and(|s| s.starts_with("task 42"))
    });
    // Back to VYRON: Neovim asks about the changed buffer.
    h.state_mut().run(CommandId::ToggleNeovim);
    until(&mut h, "the question", |wb| {
        wb.neovim_screen()
            .is_some_and(|s| s.contains("Save changes"))
    });
    h.event(Event::Text("N".into()));
    until(&mut h, "Neovim exits", |wb| !wb.neovim_running());
    assert!(!h.state().settings().neovim.enabled);
    assert!(
        std::fs::read_to_string(dir.join("src/main.rs"))
            .unwrap()
            .starts_with("fn main"),
        "nothing saved"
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
    let versions = &h.state().timeline.versions;
    assert_eq!(versions.len(), 3, "{versions:?}");
    // The last version that differs from the text now: the save is the
    // same, so the commit before it.
    assert_eq!(h.state().timeline.selected, 1);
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
    assert_eq!(h.state().timeline.selected, 0);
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
    assert!(h.state().timeline.path.is_none(), "closed");
    assert_eq!(h.state().active_document().unwrap().buffer.text(), "one\n");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "one\ntwo\nthree");
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    assert_eq!(
        h.state().active_document().unwrap().buffer.text(),
        "one\ntwo\nthree"
    );
}

/// A small server that answers like crates.io, PyPI and OSV.
fn registries() -> String {
    use std::io::{BufRead, BufReader, Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut first = String::new();
            reader.read_line(&mut first).unwrap();
            let mut length = 0;
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = v.trim().parse().unwrap();
                }
                if line == "\r\n" || line.is_empty() {
                    break;
                }
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            let answer = match first.split_whitespace().nth(1).unwrap_or_default() {
                "/crates/serde" => r#"{"crate":{"max_stable_version":"1.0.228"}}"#,
                "/crates/rand" => r#"{"crate":{"max_stable_version":"0.9.2"}}"#,
                "/pypi/requests/json" => r#"{"info":{"version":"2.32.3"}}"#,
                // rand, serde, requests: only requests is vulnerable.
                "/osv/querybatch" => {
                    r#"{"results":[{},{},{"vulns":[{"id":"GHSA-9wx4-h78v-vm56"}]}]}"#
                }
                "/osv/vulns/GHSA-9wx4-h78v-vm56" => {
                    r#"{"id":"GHSA-9wx4-h78v-vm56","summary":"Requests leaks a header","database_specific":{"severity":"MODERATE"},"affected":[{"package":{"name":"requests","ecosystem":"PyPI"},"ranges":[{"type":"ECOSYSTEM","events":[{"introduced":"0"},{"fixed":"2.32.0"}]}]}]}"#
                }
                _ => "{}",
            };
            let mut stream = stream;
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}",
                answer.len()
            );
        }
    });
    address
}

#[test]
fn dependency_guardian_lists_the_dependencies_and_finds_what_to_update() {
    let dir = temp("guardian");
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n\n[dependencies]\nserde = \"1.0\"\nrand = \"0.8\"\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("Cargo.lock"),
        "version = 4\n\n[[package]]\nname = \"serde\"\nversion = \"1.0.100\"\n\n[[package]]\nname = \"rand\"\nversion = \"0.8.5\"\n",
    )
    .unwrap();
    std::fs::write(dir.join("requirements.txt"), "requests==2.31.0\n").unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::G);
    h.run();
    assert!(h.state().guardian.open);
    let names: Vec<&str> = h
        .state()
        .guardian
        .deps
        .iter()
        .map(|d| d.name.as_str())
        .collect();
    assert_eq!(names, ["rand", "serde", "requests"]);
    h.get_by_value("3 dependencies in 2 manifests");
    h.get_by_value("requirements.txt");

    // Checked against the small server, never the real registries.
    let address = registries();
    h.state_mut().guardian.sources = Some(vyron_deps::Sources {
        crates: format!("{address}/crates"),
        npm: format!("{address}/npm"),
        pypi: format!("{address}/pypi"),
        go: format!("{address}/go"),
        osv: format!("{address}/osv"),
    });
    h.get_by_label("Check online").click();
    h.run_steps(2);
    settle(&mut h);
    h.run();
    assert!(h.state().guardian.findings.is_some());
    h.get_by_value("1 vulnerable · 2 to update · 0 up to date");
    h.get_by_value("1.0.228");
    h.get_by_value("0.9.2");
    h.get_by_value("Requests leaks a header");
    h.get_by_value("fixed in 2.32.0");
    // The bill of materials, with the vulnerability found.
    h.get_by_label(&format!("{}  Export the SBOM", vyron_ui::icons::SAVE))
        .click();
    h.run();
    let bom: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("sbom.cdx.json")).unwrap()).unwrap();
    assert_eq!(bom["bomFormat"], "CycloneDX");
    let purls: Vec<&str> = bom["components"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["purl"].as_str().unwrap())
        .collect();
    assert_eq!(
        purls,
        [
            "pkg:cargo/rand@0.8.5",
            "pkg:cargo/serde@1.0.100",
            "pkg:pypi/requests@2.31.0"
        ]
    );
    assert_eq!(
        bom["vulnerabilities"][0]["affects"][0]["ref"],
        "pkg:pypi/requests@2.31.0"
    );
    // Only the vulnerable one.
    // The filter comes before the chip of the row.
    h.get_all_by_label("Vulnerable").next().unwrap().click();
    h.run();
    assert_eq!(
        h.state().guardian.filter,
        vyron_ui::guardian::Filter::Vulnerable
    );
    assert!(h.query_by_label("serde").is_none());
    h.get_by_label("requests");
    // The name opens the manifest at its line.
    h.get_by_label("requests").click();
    h.run();
    settle(&mut h);
    assert!(!h.state().guardian.open);
    let doc = h.state().active_document().unwrap();
    assert!(doc.path.as_ref().unwrap().ends_with("requirements.txt"));
}

#[test]
fn code_radar_gathers_the_notes_and_the_secrets_of_the_project() {
    let dir = temp("radar");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("src/main.rs"),
        "fn main() {\n    // TODO: read the arguments\n    run(); // FIXME: too slow\n}\n",
    )
    .unwrap();
    // Built here, so that this file holds no real-looking token.
    let token = format!("ghp_{}", "Zq8Xw2Lm4N".repeat(4));
    std::fs::write(dir.join("config.toml"), format!("token = \"{token}\"\n")).unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::R);
    h.run_steps(2);
    settle(&mut h);
    h.run();
    let radar = h.state().radar.radar.as_ref().expect("read");
    assert_eq!(radar.markers.len(), 2);
    h.get_by_label("Notes (2)");
    h.get_by_value("src/main.rs");
    h.get_by_label("read the arguments");
    h.get_by_label("too slow");
    // The secrets: only the start of the token is shown.
    h.get_by_label("Secrets (1)").click();
    h.run();
    h.get_by_value("GitHub token");
    h.get_by_value("ghp_Zq8X…");
    assert!(h.query_by_value(&token).is_none());
    h.get_by_value("Out of Git");
    // A click opens the line.
    h.get_by_label("config.toml:1").click();
    h.run();
    settle(&mut h);
    assert!(!h.state().radar.open);
    let doc = h.state().active_document().unwrap();
    assert!(doc.path.as_ref().unwrap().ends_with("config.toml"));
}

#[test]
fn hotspots_draws_the_code_and_ranks_what_changes_most() {
    let dir = temp("hotspots");
    std::fs::create_dir_all(dir.join("src")).unwrap();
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
    std::fs::write(dir.join("src/stable.rs"), "fn a() {}\n".repeat(40)).unwrap();
    std::fs::write(dir.join("src/busy.rs"), "fn b() {}\n".repeat(10)).unwrap();
    git(&["add", "-A"]).unwrap();
    git(&["commit", "-q", "-m", "First"]).unwrap();
    for i in 0..4 {
        std::fs::write(
            dir.join("src/busy.rs"),
            format!("fn b{i}() {{}}\n").repeat(10),
        )
        .unwrap();
        git(&["commit", "-q", "-am", "Again"]).unwrap();
    }
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().run(CommandId::ShowHotspots);
    h.run();
    settle(&mut h);
    h.run();
    let data = h.state().hotspots.data.as_ref().expect("read");
    assert_eq!(data.files.len(), 2);
    h.get_by_value("2 code files · 50 lines");
    h.get_by_value("Look here first");
    // The busy file first, then the stable one.
    h.get_by_value("10 lines · commits: 5 · src");
    h.get_by_value("40 lines · commits: 1 · src");
    // Another period reads again.
    h.get_by_label("30 days").click();
    h.run();
    settle(&mut h);
    assert_eq!(h.state().hotspots.days, 30);
    // A click opens the file.
    h.get_by_label("busy.rs").click();
    h.run();
    settle(&mut h);
    assert!(!h.state().hotspots.open);
    let doc = h.state().active_document().unwrap();
    assert!(doc.path.as_ref().unwrap().ends_with("busy.rs"));
}

#[test]
fn project_graph_links_the_files_and_finds_the_cycles() {
    let dir = temp("graph");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    for (file, text) in [
        (
            "src/app.js",
            "import { a } from './a.js';\nimport { b } from './b.js';\n",
        ),
        (
            "src/a.js",
            "import { b } from './b.js';\nexport const a = 1;\n",
        ),
        (
            "src/b.js",
            "import { a } from './a.js';\nexport const b = 2;\n",
        ),
        ("src/lone.js", "export const c = 3;\n"),
    ] {
        std::fs::write(dir.join(file), text).unwrap();
    }
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::P);
    h.run();
    settle(&mut h);
    h.run();
    let layout = h.state().project_graph.layout.as_ref().expect("read");
    assert_eq!(layout.graph.nodes.len(), 4);
    assert_eq!(layout.graph.edges.len(), 4);
    h.get_by_value("4 files · 4 links");
    // a.js and b.js use each other.
    h.get_by_value("Cycles (1)");
    h.get_by_label("a.js");
    // The search picks a file: what it uses, what uses it.
    h.get_by_role(egui::accesskit::Role::TextInput).focus();
    h.run();
    h.event(Event::Text("app".into()));
    h.run();
    h.run();
    h.get_by_value("src/app.js");
    h.get_by_value("Uses (2)");
    h.get_by_value("Used by (0)");
    // By folder: one folder, no link.
    h.get_by_label("Folders").click();
    h.run();
    h.run();
    assert_eq!(
        h.state()
            .project_graph
            .layout
            .as_ref()
            .unwrap()
            .graph
            .nodes
            .len(),
        1
    );
    h.get_by_label("Files").click();
    h.run();
    h.run();
    // Another search; Open opens the file.
    h.state_mut().project_graph.search.clear();
    h.get_by_role(egui::accesskit::Role::TextInput).focus();
    h.event(Event::Text("lone".into()));
    h.run();
    h.run();
    h.get_by_label("Open").click();
    h.run();
    settle(&mut h);
    assert!(!h.state().project_graph.open);
    let doc = h.state().active_document().unwrap();
    assert!(doc.path.as_ref().unwrap().ends_with("lone.js"));
}

#[test]
fn project_memory_keeps_notes_pinned_to_lines_that_move() {
    let dir = temp("memory");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::create_dir_all(dir.join(".vyron")).unwrap();
    std::fs::write(dir.join("src/main.rs"), "fn main() {\n    start();\n}\n").unwrap();
    // Written by someone else: the line moved since.
    std::fs::write(
        dir.join(".vyron/memory.json"),
        r#"{"version":1,"entries":[
            {"id":1,"kind":"decision","title":"Start before the window","body":"The window needs the engine.","pin":{"file":"src/main.rs","line":1,"code":"start();"},"author":"Ada","time":1700000000},
            {"id":2,"kind":"warning","title":"Never block the interface"}
        ]}"#,
    )
    .unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    let main = std::fs::canonicalize(dir.join("src/main.rs")).unwrap();
    h.state_mut().open_path(main.clone());
    settle(&mut h);
    h.run();
    // The entry is found at its line, shown at its end.
    let pins = &h.state().active_document().unwrap().pins.marks;
    assert_eq!(pins.len(), 1);
    assert_eq!(pins[0].line, 1);
    h.get_by_label("Start before the window");
    // The assistant is told about it, the warnings first.
    let brief = h.state().memory.memory.brief(6000);
    assert!(
        brief.find("Warning: Never block").unwrap()
            < brief.find("Decision: Start before the window").unwrap()
    );

    // A new note, pinned to the line of the caret.
    h.state_mut()
        .active_document_mut()
        .unwrap()
        .buffer
        .set_caret(0, false);
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::K);
    h.run();
    h.run();
    assert!(h.state().memory.open);
    h.get_by_value("Pinned to src/main.rs:1");
    h.event(Event::Text("Keep main small".into()));
    h.run();
    h.get_by_label("Save").click();
    h.run();
    h.run();
    let text = std::fs::read_to_string(dir.join(".vyron/memory.json")).unwrap();
    assert!(text.contains("\"title\": \"Keep main small\""), "{text}");
    assert!(text.contains("\"code\": \"fn main() {\""), "{text}");
    // The search keeps what matches.
    h.get_by_value("3 entries · in .vyron/memory.json");
    h.state_mut().memory.search = "engine".into();
    h.run();
    // In the window and at the end of its line; the other one only at
    // the end of its line.
    assert_eq!(h.get_all_by_label("Start before the window").count(), 2);
    assert_eq!(h.get_all_by_label("Keep main small").count(), 1);
    h.key_press(Key::Escape);
    h.run();
    assert!(!h.state().memory.open);

    // Lines come above: the pins follow, and are written where they are
    // once the file is saved.
    {
        let doc = h.state_mut().active_document_mut().unwrap();
        doc.buffer.set_caret(0, false);
        doc.buffer.insert("// The program.\n\n");
    }
    h.run();
    let lines: Vec<usize> = h
        .state()
        .active_document()
        .unwrap()
        .pins
        .marks
        .iter()
        .map(|m| m.line)
        .collect();
    assert_eq!(lines, [2, 3]);
    h.state_mut().run(CommandId::Save);
    settle(&mut h);
    h.run();
    let m = vyron_insight::memory::Memory::load(&dir).unwrap();
    let line_of = |id: u64| m.get(id).unwrap().pin.as_ref().unwrap().line;
    assert_eq!(line_of(1), 4);
    let note = m
        .entries
        .iter()
        .find(|e| e.title == "Keep main small")
        .unwrap();
    assert_eq!(line_of(note.id), 3);

    // Changed elsewhere (a pull): read again.
    std::fs::write(
        dir.join(".vyron/memory.json"),
        r#"{"entries":[{"id":9,"title":"Only this one"}]}"#,
    )
    .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(2100));
    h.run();
    assert_eq!(h.state().memory.memory.entries.len(), 1);
    assert!(h.state().active_document().unwrap().pins.marks.is_empty());
}

#[test]
fn visual_pipeline_draws_the_jobs_of_the_ci_and_what_they_wait_for() {
    let dir = temp("pipeline");
    std::fs::create_dir_all(dir.join(".github/workflows")).unwrap();
    std::fs::write(
        dir.join(".github/workflows/ci.yml"),
        "name: CI\non: [push]\njobs:\n  test:\n    name: Tests\n    runs-on: ubuntu-latest\n    steps:\n      - uses: actions/checkout@v4\n      - name: Unit tests\n        run: cargo test\n  build:\n    needs: test\n    runs-on: ${{ matrix.os }}\n    strategy:\n      matrix:\n        os: [ubuntu-latest, macos-latest]\n    steps:\n      - run: cargo build\n",
    )
    .unwrap();
    std::fs::write(dir.join(".gitlab-ci.yml"), "deploy:\n  script: [./go]\n").unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().run(CommandId::ShowPipeline);
    h.run();
    h.run();
    h.get_by_value("2 workflows · 3 jobs");
    h.get_by_value("push");
    // A job: its steps, what it waits for, where it runs.
    h.get_by_label("build").click();
    h.run();
    h.run();
    h.get_by_value("2 runs (matrix)");
    h.get_by_value("‹matrix.os›");
    h.get_by_value("Steps (1)");
    h.get_by_value("Tests").click();
    h.run();
    h.run();
    h.get_by_value("Unit tests");
    h.get_by_value("actions/checkout@v4");
    // The other workflow.
    h.get_by_label("\u{EC6F} GitLab CI").click();
    h.run();
    h.get_by_label("deploy");
    // Open in the file: at the line of the job.
    h.get_by_label("deploy").click();
    h.run();
    h.get_by_label("Open in the file").click();
    h.run();
    settle(&mut h);
    assert!(!h.state().pipeline.open);
    let doc = h.state().active_document().unwrap();
    assert!(doc.path.as_ref().unwrap().ends_with(".gitlab-ci.yml"));
}

#[test]
fn visual_pipeline_shows_how_the_last_run_went() {
    use vyron_insight::runs::{Run, RunJob, State};
    let dir = temp("pipeline-run");
    std::fs::create_dir_all(dir.join(".github/workflows")).unwrap();
    std::fs::write(
        dir.join(".github/workflows/ci.yml"),
        "jobs:\n  test:\n    name: Tests\n    steps: []\n  build:\n    name: Build ${{ matrix.os }}\n    needs: test\n    steps: []\n",
    )
    .unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().run(CommandId::ShowPipeline);
    h.run();
    // As if read on GitHub.
    let job = |name: &str, state, seconds| RunJob {
        name: name.into(),
        state,
        url: String::new(),
        seconds,
    };
    let run = Run {
        id: 1,
        number: 7,
        state: State::Failure,
        url: String::new(),
        branch: "main".into(),
        sha: "0123456789".into(),
        event: "push".into(),
        started: 0,
        jobs: vec![
            job("Tests", State::Success, Some(150)),
            job("Build ubuntu", State::Success, Some(60)),
            job("Build macos", State::Failure, Some(90)),
        ],
    };
    {
        let p = &mut h.state_mut().pipeline;
        p.github = Some(("acme".into(), "app".into()));
        p.runs.insert(
            std::path::PathBuf::from(".github/workflows/ci.yml"),
            (
                vyron_ui::pipeline::Last::Found(run),
                std::time::Instant::now(),
            ),
        );
    }
    h.run();
    h.run();
    h.get_by_value("failed");
    h.get_by_value("0123456");
    // The build of the matrix: the failed run counts.
    h.get_by_label("Build ${{ matrix.os }}").click();
    h.run();
    h.run();
    h.get_by_value("Last run");
    h.get_by_value("Build macos");
    h.get_by_value("1m 30s");
}

#[test]
fn regex_lab_tries_explains_and_hands_a_pattern_to_the_search() {
    let dir = temp("regex-lab");
    std::fs::write(
        dir.join("dates.txt"),
        "Released 2024-01-15.\nFixed 2026-12-06.\n",
    )
    .unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    let file = std::fs::canonicalize(dir.join("dates.txt")).unwrap();
    h.state_mut().open_path(file);
    settle(&mut h);
    h.state_mut().run(CommandId::ShowRegexLab);
    h.run();
    h.run();
    // The open file is the text to try; the field of the pattern has the
    // keyboard.
    assert!(h.state().regex_lab.open);
    assert!(h.state().regex_lab.text.starts_with("Released 2024"));
    h.event(Event::Text(r"(?P<year>\d{4})-(\d\d)-(\d\d)".into()));
    h.run();
    h.run();
    assert_eq!(
        h.state().regex_lab.pattern,
        r"(?P<year>\d{4})-(\d\d)-(\d\d)"
    );
    h.get_by_value("2 matches");
    h.get_by_value("2026-12-06");
    assert_eq!(h.get_all_by_value("Group 1 «year»").count(), 2);
    h.get_by_value("line 2, column 7");
    // The replacement, as it would be.
    h.state_mut().regex_lab.replace = "$3/$2/${year}".into();
    h.run();
    h.get_by_value("After replacement");
    h.get_by_value("Released 15/01/2024.\nFixed 06/12/2026.\n");
    // Piece by piece.
    h.get_by_label("Explanation").click();
    h.run();
    h.get_by_value("capture group 1 “year”:");
    h.get_by_value("exactly 4 times:");
    assert_eq!(h.get_all_by_value("a digit").count(), 5);
    // In code.
    h.get_by_label("Code").click();
    h.run();
    h.get_by_value(r#"re.compile(r"(?P<year>\d{4})-(\d\d)-(\d\d)")"#);
    // Not a pattern: why.
    h.state_mut().regex_lab.pattern = "(unclosed".into();
    h.run();
    assert!(matches!(h.state().regex_lab.trial(), Some(Err(_))));
    // To the search of the file, with its flags.
    h.state_mut().regex_lab.pattern = r"^fixed \d+".into();
    h.state_mut().regex_lab.flags.multi_line = true;
    h.state_mut().regex_lab.flags.ignore_case = true;
    h.run();
    h.get_by_value("1 match");
    h.get_by_label("\u{EA6D}  Find in the File").click();
    h.run();
    assert!(!h.state().regex_lab.open);
    let find = h.state().find_bar().expect("the search bar is open");
    assert_eq!(find.query, r"(?m)^fixed \d+");
    assert!(find.regex && !find.case_sensitive);
}

/// A server for one request after the other: each answer is made from
/// what was asked (its head, its body); what it was asked is given back.
fn http_server(
    answers: usize,
    answer: impl Fn(&str, &str) -> String + Send + 'static,
) -> (u16, std::thread::JoinHandle<Vec<String>>) {
    use std::io::{BufRead, BufReader, Read, Write};
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = server.local_addr().unwrap().port();
    let seen = std::thread::spawn(move || {
        let mut seen = Vec::new();
        for _ in 0..answers {
            let (stream, _) = server.accept().unwrap();
            let mut reader = BufReader::new(stream);
            let mut head = String::new();
            let mut length = 0;
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = v.trim().parse().unwrap();
                }
                if line == "\r\n" || line.is_empty() {
                    break;
                }
                head.push_str(&line);
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            let body = String::from_utf8(body).unwrap();
            let reply = answer(&head, &body);
            write!(
                reader.get_mut(),
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                reply.len()
            )
            .unwrap();
            seen.push(head);
        }
        seen
    });
    (port, seen)
}

#[test]
fn http_client_sends_the_request_it_depends_on_first() {
    let (port, seen) = http_server(2, |head, body| {
        if head.starts_with("POST /login") {
            assert_eq!(body, "{\"user\": \"ada\"}");
            r#"{"token":"abc"}"#.into()
        } else {
            let auth = head
                .lines()
                .find(|l| l.to_ascii_lowercase().starts_with("authorization"))
                .unwrap_or("")
                .to_owned();
            format!(r#"{{"name":"Ada","seen":"{}"}}"#, auth.trim())
        }
    });
    let dir = temp("http-client");
    std::fs::write(
        dir.join("http-client.env.json"),
        format!(r#"{{"local": {{"host": "127.0.0.1:{port}"}}}}"#),
    )
    .unwrap();
    std::fs::write(
        dir.join("api.http"),
        "### Log in\n# @name login\nPOST http://{{host}}/login\nContent-Type: application/json\n\n{\"user\": \"ada\"}\n\n### Me\nGET http://{{host}}/me\nAuthorization: Bearer {{login.response.body.$.token}}\n",
    )
    .unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    let file = std::fs::canonicalize(dir.join("api.http")).unwrap();
    h.state_mut().open_path(file);
    settle(&mut h);
    h.run();
    // A pill to send each request.
    assert_eq!(h.get_all_by_label("Send").count(), 2);
    // The second one, at the caret: it needs the token of the first.
    {
        let doc = h.state_mut().active_document_mut().unwrap();
        assert_eq!(doc.language, vyron_core::Language::Http);
        let at = doc.buffer.rope().line_to_char(9);
        doc.buffer.set_caret(at, false);
    }
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::Enter);
    let start = std::time::Instant::now();
    while start.elapsed() < std::time::Duration::from_secs(10) {
        h.run();
        let http = &h.state().http;
        if http.history.len() == 2 && !http.sending() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    h.run();
    let seen = seen.join().unwrap();
    assert!(seen[0].starts_with("POST /login"), "{seen:?}");
    assert!(seen[1].starts_with("GET /me"), "{seen:?}");
    let http = &h.state().http;
    assert_eq!(http.env.as_deref(), Some("local"));
    assert_eq!(http.history[0].name.as_deref(), Some("login"));
    let me = http.history[1].result.as_ref().unwrap().as_ref().unwrap();
    let auth = me.json().unwrap()["seen"]
        .as_str()
        .unwrap()
        .to_ascii_lowercase();
    assert_eq!(auth, "authorization: bearer abc");
    // The response, in the bottom panel.
    h.get_by_value("200 OK");
    h.get_by_label("Headers (3)");
    h.get_by_label("Open in a Tab").click();
    h.run();
    let doc = h.state().active_document().unwrap();
    assert_eq!(doc.language, vyron_core::Language::Json);
    assert!(doc.buffer.text().starts_with("{\n  \"name\": \"Ada\""));
}

#[test]
fn code_tours_walk_through_the_code_and_record_new_steps() {
    let dir = temp("code-tours");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::create_dir_all(dir.join(".tours")).unwrap();
    std::fs::write(
        dir.join(".tours/intro.tour"),
        r#"{"title": "Intro", "steps": [
            {"file": "src/main.rs", "line": 2, "title": "The engine", "description": "The **engine** starts.", "pattern": "^\\s*start\\(\\);"},
            {"directory": "src", "title": "All the code", "description": "Here."},
            {"file": "src/main.rs", "line": 2, "title": "The loop", "description": "Then it runs."}
        ]}"#,
    )
    .unwrap();
    // A line came above the first step since the tour was written.
    std::fs::write(
        dir.join("src/main.rs"),
        "// The program.\nfn main() {\n    start();\n    run();\n}\n",
    )
    .unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().run(CommandId::ShowTours);
    h.run();
    h.get_by_value("1 tour · in .tours/");
    h.get_by_value("3 steps");
    h.get_by_label("\u{EB2C}  Start").click();
    h.run();
    settle(&mut h);
    h.run();
    let selected = |h: &Harness<'static, Workbench>| {
        h.state()
            .active_document()
            .map(|d| d.buffer.selected_text())
            .unwrap_or_default()
    };
    // Found again by its text.
    assert_eq!(selected(&h), "    start();");
    h.get_by_value("The engine");
    h.get_by_value("1 / 3");
    h.get_by_label("Next  →").click();
    h.run();
    h.get_by_value("All the code");
    h.get_by_label("Next  →").click();
    h.run();
    settle(&mut h);
    h.run();
    h.get_by_value("3 / 3");
    // No pattern: where it was.
    assert_eq!(selected(&h), "fn main() {");
    h.get_by_label("Finish").click();
    h.run();
    assert!(h.state().tours.playing.is_none());

    // A new tour, recorded from the editor.
    h.state_mut().run(CommandId::ShowTours);
    h.run();
    h.state_mut().tours.new_title = "Getting started".into();
    h.run();
    h.get_by_label("\u{EA60}  Create and Record").click();
    h.run();
    assert!(dir.join(".tours/getting-started.tour").is_file());
    h.get_by_value("Recording “Getting started” · 0 steps");
    {
        let doc = h.state_mut().active_document_mut().unwrap();
        let at = doc.buffer.rope().line_to_char(3);
        doc.buffer.set_caret(at + 4, false);
    }
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::J);
    h.run();
    h.run();
    h.get_by_value("Getting started · src/main.rs:4");
    h.event(Event::Text("The loop".into()));
    h.run();
    h.get_by_label("Save Step").click();
    h.run();
    let text = std::fs::read_to_string(dir.join(".tours/getting-started.tour")).unwrap();
    assert!(text.contains("\"title\": \"The loop\""), "{text}");
    assert!(text.contains("\"file\": \"src/main.rs\""), "{text}");
    assert!(text.contains("\"line\": 4"), "{text}");
    assert!(text.contains(r#""pattern": "^\\s*run\\(\\);""#), "{text}");
    h.get_by_value("Recording “Getting started” · 1 step");
}

#[test]
fn the_observatory_measures_a_command_and_compares_its_runs() {
    let dir = temp("observatory");
    std::fs::create_dir_all(dir.join(".vyron")).unwrap();
    std::fs::write(
        dir.join(".vyron/tasks.toml"),
        "[[task]]\nname = \"greet\"\ncommand = \"echo observed\"\ngroup = \"build\"\n\n\
         [[task]]\nname = \"fail\"\ncommand = \"echo broken && exit 4\"\n",
    )
    .unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::E);
    h.run();
    // The build task of the project is the command to observe.
    assert!(h.state().observatory.open);
    assert_eq!(h.state().observatory.command, "echo observed");
    h.get_by_value("Project tasks");
    h.get_by_value("greet");
    let wait = |h: &mut Harness<'static, Workbench>, runs: usize| {
        let start = std::time::Instant::now();
        while start.elapsed() < std::time::Duration::from_secs(15) {
            h.run();
            let o = &h.state().observatory;
            if o.runs.len() == runs && !o.running() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        h.run();
    };
    h.get_by_label_contains("Observe").click();
    wait(&mut h, 1);
    {
        let o = &h.state().observatory;
        let run = &o.runs[0];
        assert!(run.summary.ok(), "{:?}", run.summary);
        assert_eq!(
            run.output.iter().map(|l| l.trim()).collect::<Vec<_>>(),
            ["observed"]
        );
    }
    h.get_by_value("echo observed · succeeded");
    h.get_by_value("The costliest operations");
    h.get_by_value("Duration");
    h.get_by_value("Memory, peak");
    h.get_by_value("observed");
    // The other task: it fails, and the runs of the session are listed.
    h.get_by_value("fail").click();
    h.run();
    assert_eq!(h.state().observatory.command, "echo broken && exit 4");
    h.get_by_label_contains("Observe").click();
    wait(&mut h, 2);
    assert_eq!(h.state().observatory.runs[1].summary.code, Some(4));
    h.get_by_value("echo broken && exit 4 · failed (code 4)");
    h.get_by_value("Runs");
    // Back to the first run.
    h.get_by_label_contains("#1 echo observed").click();
    h.run();
    h.get_by_value("echo observed · succeeded");
    h.key_press(Key::Escape);
    h.run();
    assert!(!h.state().observatory.open);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn build_flow_draws_the_build_and_its_critical_path() {
    // Not a Rust project: it says so.
    let plain = temp("build-flow-plain");
    let mut h = harness(Options::default(), vec![Some(plain.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::U);
    h.run();
    h.get_by_value("Build Flow reads the builds of Cargo: this folder has no Cargo.toml.");

    // A Rust project, built before: its last report opens.
    let dir = temp("build-flow");
    std::fs::write(dir.join("Cargo.toml"), "[workspace]\n").unwrap();
    let timings = dir.join("target/cargo-timings");
    std::fs::create_dir_all(&timings).unwrap();
    std::fs::write(
        timings.join("cargo-timing-20261206T120000Z.html"),
        r#"<table><tr><td>Profile:</td><td>dev</td></tr>
<tr><td>Max concurrency:</td><td>3 (jobs=4 ncpu=4)</td></tr>
<tr><td>rustc:</td><td>rustc 1.97.0</td></tr></table>
<script>
DURATION = 6;
const UNIT_DATA = [
  {"i": 0, "name": "app", "version": "0.1.0", "mode": "todo", "target": " app \"bin\"", "features": [], "start": 5.0, "duration": 1.0, "unblocked_units": [], "unblocked_rmeta_units": [], "sections": null},
  {"i": 1, "name": "geometry", "version": "0.1.0", "mode": "todo", "target": "", "features": [], "start": 0.1, "duration": 2.0, "unblocked_units": [], "unblocked_rmeta_units": [3], "sections": [["frontend", {"start": 0.0, "end": 0.5}], ["codegen", {"start": 0.5, "end": 2.0}]]},
  {"i": 2, "name": "parser", "version": "0.1.0", "mode": "todo", "target": "", "features": [], "start": 0.1, "duration": 1.0, "unblocked_units": [0], "unblocked_rmeta_units": [], "sections": null},
  {"i": 3, "name": "render", "version": "0.1.0", "mode": "todo", "target": "", "features": ["simd"], "start": 0.6, "duration": 4.4, "unblocked_units": [0], "unblocked_rmeta_units": [], "sections": [["frontend", {"start": 0.0, "end": 1.0}], ["codegen", {"start": 1.0, "end": 4.4}]]},
  {"i": 4, "name": "serde", "version": "1.0.0", "mode": "todo", "target": "", "features": [], "start": 0.0, "duration": 0.0, "unblocked_units": [], "unblocked_rmeta_units": [], "sections": null}
];
const CONCURRENCY_DATA = [{"t": 0.1, "active": 3, "waiting": 0, "inactive": 1}, {"t": 5.0, "active": 1, "waiting": 0, "inactive": 0}];
const CPU_USAGE = [];
</script>"#,
    )
    .unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().run(CommandId::ShowBuildFlow);
    h.run();
    let flow = &h.state().build_flow;
    assert!(flow.open);
    let report = flow.report.as_ref().expect("the last report");
    assert_eq!(report.critical_path(), [1, 3, 0]);
    h.get_by_value("dev · rustc 1.97.0");
    h.get_by_value("Critical path");
    h.get_by_value("3 crates");
    // render is most of the build, on the critical path: split it.
    h.get_by_value(
        "render takes 73 % of the build, on the critical path (units depending on it: 1): splitting it into several crates would let its parts compile in parallel.",
    );
    // The slowest, and what one waited for.
    h.get_by_label("render").click();
    h.run();
    assert_eq!(h.state().build_flow.selected, Some(3));
    h.get_by_value("Features: simd");
    h.get_by_value("The chain that leads to it (1):");
    h.get_by_label("↳ geometry").click();
    h.run();
    assert_eq!(h.state().build_flow.selected, Some(1));
    // The up-to-date crates are hidden, unless asked for.
    assert!(!h.state().build_flow.show_fresh);
    h.get_by_label("Up-to-date units").click();
    h.run();
    assert!(h.state().build_flow.show_fresh);
    h.key_press(Key::Escape);
    h.run();
    assert!(!h.state().build_flow.open);
    std::fs::remove_dir_all(&dir).ok();
    std::fs::remove_dir_all(&plain).ok();
}

#[test]
fn parallel_workspaces_keep_the_tabs_of_each_branch() {
    let dir = temp("workspaces");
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
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    let main = std::fs::canonicalize(&main).unwrap();
    h.state_mut().open_path(main.join("a.txt"));
    settle(&mut h);
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::W);
    h.run();
    let wait = |h: &mut Harness<'static, Workbench>| {
        let start = std::time::Instant::now();
        while h.state().workspaces.reading() && start.elapsed() < std::time::Duration::from_secs(10)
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
    h.state_mut().workspaces.branch = "feature/login".into();
    h.run();
    let other = dir.canonicalize().unwrap().join("app-feature-login");
    h.get_by_value(&format!("New branch, checked out in {}", other.display()));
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
    assert_eq!(
        std::fs::read_to_string(other.join("a.txt")).unwrap(),
        "changed on main\n"
    );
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
        "{} has uncommitted changes: they will be lost. Remove anyway?",
        other.display()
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
fn the_knowledge_map_tells_who_knows_what() {
    let dir = temp("knowledge");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    let commit = |who: &str, date: &str, message: &str| {
        let out = std::process::Command::new("git")
            .current_dir(&dir)
            .args(["-c", &format!("user.name={who}")])
            .args([
                "-c",
                &format!("user.email={}@example.com", who.to_lowercase()),
            ])
            .args(["-c", "commit.gpgsign=false"])
            .args(["commit", "-qm", message])
            .env("GIT_AUTHOR_DATE", date)
            .env("GIT_COMMITTER_DATE", date)
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
    };
    let add = || {
        let out = std::process::Command::new("git")
            .current_dir(&dir)
            .args(["add", "-A"])
            .output()
            .unwrap();
        assert!(out.status.success());
    };
    let init = std::process::Command::new("git")
        .current_dir(&dir)
        .args(["init", "-q", "-b", "main"])
        .output()
        .unwrap();
    assert!(init.status.success());
    // Bob wrote old.rs long ago, and left.
    std::fs::write(dir.join("src/old.rs"), "fn old() {}\n".repeat(40)).unwrap();
    add();
    commit("Bob", "2020-01-01T10:00:00", "Old");
    // Ada writes the rest, today.
    std::fs::write(dir.join("src/core.rs"), "fn core() {}\n".repeat(60)).unwrap();
    std::fs::write(dir.join("src/ui.rs"), "fn ui() {}\n".repeat(20)).unwrap();
    add();
    let now = chrono_now();
    commit("Ada", &now, "Core");
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    let root = std::fs::canonicalize(&dir).unwrap();
    h.state_mut().open_path(root.join("src/core.rs"));
    settle(&mut h);
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::H);
    h.run();
    let start = std::time::Instant::now();
    while h.state().knowledge.reading() && start.elapsed() < std::time::Duration::from_secs(10) {
        h.run_steps(1);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    h.run();
    assert!(h.state().knowledge.open);
    let data = h.state().knowledge.data.clone().unwrap();
    assert!(data.in_git);
    let names: Vec<&str> = data.people.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["Ada", "Bob"]);
    // Ada alone knows the most: if she leaves, nobody knows anything.
    assert_eq!(data.bus_factor().0, 1);
    h.get_by_label("Who knows core.rs");
    h.get_by_label("People: 2 · files: 3");
    // Bob is gone, and with him what he knew of old.rs.
    assert!(h.get_all_by_label("gone").next().is_some());
    assert_eq!(h.get_all_by_label("Knowledge gone").count(), 2);
    assert_eq!(data.gone().len(), 1);
    assert_eq!(data.islands().len(), 2);
    assert!(
        h.get_all_by_label("Known by one person alone")
            .next()
            .is_some()
    );
    // Lighting up what Bob knows.
    h.get_all_by_label("Bob").next().unwrap().click();
    h.run();
    assert_eq!(h.state().knowledge.selected, Some(1));
    // The lost file opens from the list.
    h.get_all_by_label("old.rs").last().unwrap().click();
    h.run();
    settle(&mut h);
    assert!(!h.state().knowledge.open);
    assert_eq!(
        h.state().active_document().unwrap().path.as_deref(),
        Some(root.join("src/old.rs").as_path())
    );
}

/// Now, as Git reads dates.
fn chrono_now() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    format!("@{secs} +0000")
}

#[test]
fn log_lens_reads_groups_and_follows_a_log() {
    let dir = temp("log-lens");
    std::fs::create_dir_all(dir.join("logs")).unwrap();
    let log = dir.join("logs/app.log");
    std::fs::write(
        &log,
        "2024-05-01 12:00:00 INFO server started on port 8080\n\
         2024-05-01 12:00:01 ERROR Timeout after 30s on job 1\n\
         java.lang.RuntimeException: timeout\n\
         \tat app.Jobs.run(Jobs.java:12)\n\
         2024-05-01 12:00:02 WARN Timeout after 31s on job 2\n\
         2024-05-01 12:00:03 ERROR Timeout after 9s on job 3\n",
    )
    .unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::L);
    h.run();
    let wait = |h: &mut Harness<'static, Workbench>| {
        let start = std::time::Instant::now();
        while (h.state().log_lens.reading() || h.state().log_lens.log.is_none())
            && start.elapsed() < std::time::Duration::from_secs(10)
        {
            h.run();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        h.run();
    };
    wait(&mut h);
    assert!(h.state().log_lens.open);
    // Four entries: the stack trace stays with its error.
    h.get_by_label("Entries: 4 · lines: 6");
    h.get_by_label("ERROR 2");
    h.get_by_label("+2");
    // Only the errors.
    h.get_by_label("INFO 1").click();
    h.get_by_label("WARN 1").click();
    h.run();
    assert_eq!(h.state_mut().log_lens.shown(), [1, 3]);
    // Similar messages: the three timeouts are one.
    h.get_by_label("WARN 1").click();
    h.get_by_label("Similar messages").click();
    h.run();
    h.get_by_label("Timeout after <n>s on job <n>").click();
    h.run();
    assert_eq!(
        h.state().log_lens.pattern.as_deref(),
        Some("Timeout after <n>s on job <n>")
    );
    assert_eq!(h.state_mut().log_lens.shown(), [1, 2, 3]);
    // An entry, whole, then in the editor at its line.
    h.state_mut().log_lens.selected = Some(1);
    h.run();
    h.get_by_label("Open at line 2").click();
    h.run();
    settle(&mut h);
    assert!(!h.state().log_lens.open);
    let doc = h.state().active_document().unwrap();
    assert!(doc.path.as_ref().unwrap().ends_with("logs/app.log"));
    // Followed: what the file gains comes in.
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::L);
    h.run();
    wait(&mut h);
    h.state_mut().log_lens.follow = true;
    use std::io::Write;
    let mut f = std::fs::OpenOptions::new().append(true).open(&log).unwrap();
    f.write_all(b"2024-05-01 12:00:04 FATAL out of memory\n")
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(600));
    h.run();
    h.run();
    let entries = h.state().log_lens.log.as_ref().unwrap().entries.len();
    assert_eq!(entries, 5);
}

#[test]
fn the_data_viewer_shows_a_csv_as_a_table_and_json_as_a_tree() {
    let dir = temp("data-viewer");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("sales.csv"),
        "city;amount;date\nLyon;1 200,50;2024-05-01\nParis;980;2024-05-02\nNantes;;2024-05-03\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("settings.json"),
        r#"{"server": {"port": 8080, "hosts": ["a", "b"]}, "debug": true}"#,
    )
    .unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    let root = std::fs::canonicalize(&dir).unwrap();
    h.state_mut().open_path(root.join("sales.csv"));
    settle(&mut h);
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::D);
    h.run();
    let wait = |h: &mut Harness<'static, Workbench>| {
        let start = std::time::Instant::now();
        while h.state().data_viewer.reading()
            && start.elapsed() < std::time::Duration::from_secs(10)
        {
            h.run_steps(1);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        h.run();
    };
    wait(&mut h);
    assert!(h.state().data_viewer.open);
    h.get_by_label("Rows: 3 · columns: 3");
    h.get_by_label("Separator: ;");
    h.get_by_label("Rows shown: 3 of 3");
    h.get_by_label("Click the name of a column to sort it and see what it holds.");
    // The amounts, sorted as numbers: the empty one last.
    h.state_mut().data_viewer.click_column(1);
    h.run();
    assert_eq!(h.state_mut().data_viewer.rows(), [1, 0, 2]);
    h.get_by_label("numbers");
    h.get_by_label("Cells filled: 67 %");
    h.get_by_label("From 980 to 1200.5");
    // Filtered.
    h.state_mut().data_viewer.filter = "paris".into();
    h.run();
    h.get_by_label("Rows shown: 1 of 3");
    // JSON that is not a table: a tree.
    h.key_press(Key::Escape);
    h.run();
    h.state_mut().open_path(root.join("settings.json"));
    settle(&mut h);
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::D);
    h.run();
    wait(&mut h);
    h.get_by_label_contains("server  {2}");
    h.get_by_label_contains("hosts  [2]");
    h.get_by_label("true");
}

#[test]
fn the_env_inspector_compares_env_files_with_the_code() {
    let dir = temp("env-inspector");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(&dir)
        .args(["init", "-q"])
        .output();
    if !out.is_ok_and(|o| o.status.success()) {
        return;
    }
    std::fs::write(
        dir.join(".env"),
        "API_KEY=s3cr3t\nDB_URL=postgres://${DB_HOST}/app\n",
    )
    .unwrap();
    std::fs::write(
        dir.join(".env.example"),
        "API_KEY=\nDB_URL=\nLOG_LEVEL=info\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("src/main.rs"),
        "fn main() {\n    let key = std::env::var(\"API_KEY\");\n    let level = std::env::var(\"LOG_LEVEL\");\n    let x = std::env::var(\"MISSING_ONE\");\n}\n",
    )
    .unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    let root = std::fs::canonicalize(&dir).unwrap();
    let wait = |h: &mut Harness<'static, Workbench>| {
        let start = std::time::Instant::now();
        h.run_steps(2);
        while h.state().env_inspector.reading()
            && start.elapsed() < std::time::Duration::from_secs(10)
        {
            h.run_steps(1);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        h.run();
    };
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::V);
    wait(&mut h);
    assert!(h.state().env_inspector.open);
    h.get_by_label("Files: 2 · variables: 4");
    h.get_by_label(".env is not ignored by Git: its secrets would leave with the next commit.");
    h.get_by_label(".env lacks these keys of the example: LOG_LEVEL");
    h.get_by_label("Read by the code, defined in no file: MISSING_ONE");
    h.get_by_label(".env: DB_URL refers to DB_HOST, defined nowhere.");
    h.get_by_label("Defined, but read by no code: DB_URL");
    // The secret is masked, until asked.
    assert!(h.query_by_label("s3cr3t").is_none());
    h.get_all_by_label("••••••").next().unwrap();
    h.state_mut().env_inspector.reveal = true;
    h.run();
    h.get_by_label("s3cr3t");
    // Where the code reads a key.
    h.get_by_label("API_KEY").click();
    h.run();
    h.get_by_label("src/main.rs:2");
    // Fixed from the window.
    h.get_by_label("Add it to .gitignore").click();
    wait(&mut h);
    wait(&mut h);
    assert_eq!(
        std::fs::read_to_string(root.join(".gitignore")).unwrap(),
        "/.env\n"
    );
    assert!(
        h.query_by_label(
            ".env is not ignored by Git: its secrets would leave with the next commit."
        )
        .is_none()
    );
    h.get_by_label("Add them").click();
    wait(&mut h);
    wait(&mut h);
    assert!(
        std::fs::read_to_string(root.join(".env"))
            .unwrap()
            .contains("LOG_LEVEL=info")
    );
    assert!(h.query_by_label_contains("lacks these keys").is_none());
}

#[test]
fn the_work_journal_writes_down_the_day_and_makes_the_standup() {
    let dir = temp("work-journal");
    let app = dir.join("app");
    std::fs::create_dir_all(app.join("src")).unwrap();
    let git = |args: &[&str]| {
        std::process::Command::new("git")
            .current_dir(&app)
            .args(args)
            .output()
            .is_ok_and(|o| o.status.success())
    };
    if !git(&["init", "-q"]) {
        return;
    }
    git(&["config", "user.name", "Dev"]);
    git(&["config", "user.email", "dev@example.com"]);
    // Plain text: no language server starts, whose notices (a server that
    // stops and starts again) would take the place of the messages read here.
    std::fs::write(app.join("src/app.txt"), "The first notes\n").unwrap();
    git(&["add", "."]);
    assert!(git(&["commit", "-qm", "Start the app"]));
    let config = dir.join("config");
    let paths = Paths::under(&config, &config);
    let mut h = harness(
        Options {
            paths: Some(paths.clone()),
            ..Options::default()
        },
        vec![Some(app.clone())],
    );
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    let root = std::fs::canonicalize(&app).unwrap();
    h.state_mut().open_path(root.join("src/app.txt"));
    settle(&mut h);
    h.key_press_modifiers(Modifiers::COMMAND, Key::End);
    h.event(Event::Text("// more".into()));
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::S);
    settle(&mut h);
    let journal = config.join("journal");
    let written: String = std::fs::read_dir(&journal)
        .unwrap()
        .map(|f| std::fs::read_to_string(f.unwrap().path()).unwrap())
        .collect();
    assert!(written.contains(r#""kind":"edit""#), "{written}");
    assert!(written.contains(r#""kind":"save""#), "{written}");
    assert!(written.contains(r#""file":"src/app.txt""#), "{written}");
    let wait = |h: &mut Harness<'static, Workbench>| {
        let start = std::time::Instant::now();
        h.run_steps(2);
        while h.state().work_journal.reading()
            && start.elapsed() < std::time::Duration::from_secs(10)
        {
            h.run_steps(1);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        h.run();
    };
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::A);
    wait(&mut h);
    assert!(h.state().work_journal.open);
    h.get_by_label("Files changed");
    h.get_by_label("src/app.txt");
    h.get_by_label("Start the app");
    h.get_by_label("Stand-up");
    h.get_by_label_contains("**Today**\n- Start the app\n- Worked on: app.txt (1 min)");
    // A note for today, in the day and in the stand-up.
    h.state_mut().work_journal.note = "Ask about the API".into();
    h.get_by_label("Add the note").click();
    wait(&mut h);
    wait(&mut h);
    h.get_by_label("Ask about the API");
    h.get_by_label_contains("- Ask about the API\n");
    // Paused: nothing more is written down.
    h.get_by_label("Record my activity (it stays on this computer)")
        .click();
    h.run();
    assert!(h.state().remembered().journal_paused);
    h.get_by_label("Activity is no longer recorded; commits still show.");
    // Forgotten, after a second click.
    h.get_by_label("Forget everything").click();
    h.run();
    assert!(journal.exists());
    h.get_by_label("Click again to erase it all").click();
    h.run();
    // Said at once: the message goes away after 8 s, and reading the
    // journal again can take that many frames on a slow machine.
    assert!(!journal.exists());
    h.get_by_label("The journal is erased.");
    wait(&mut h);
    wait(&mut h);
    // The commits still show: they come from Git.
    h.get_by_label("Start the app");
    assert!(h.query_by_label("src/app.txt").is_none());
}

#[test]
fn the_code_playground_runs_a_snippet_and_takes_the_selection() {
    let shell = vyron_insight::playground::runner(vyron_core::Language::Shell).unwrap();
    if vyron_insight::playground::available(shell).is_none() {
        return;
    }
    let dir = temp("playground");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("hello.sh"),
        "echo \"hello $(cat)\"\necho oops >&2\nexit 2\n",
    )
    .unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    let root = std::fs::canonicalize(&dir).unwrap();
    h.state_mut().open_path(root.join("hello.sh"));
    settle(&mut h);
    let wait = |h: &mut Harness<'static, Workbench>| {
        let start = std::time::Instant::now();
        h.run_steps(2);
        while h.state().playground.running() && start.elapsed() < std::time::Duration::from_secs(20)
        {
            h.run_steps(1);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        h.run();
    };
    // Nothing selected: the language of the file, and its example.
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::X);
    h.run();
    assert!(h.state().playground.open);
    assert_eq!(h.state().playground.language, vyron_core::Language::Shell);
    assert_eq!(h.state().playground.code, shell.example);
    h.get_by_label("Ctrl+Enter runs the code.");
    h.key_press_modifiers(Modifiers::COMMAND, Key::Enter);
    wait(&mut h);
    h.get_by_label("rope 4\ncaret 5\ncursor 6");
    h.get_by_label_contains("Exit code 0 · ");
    // Closed, then opened again with the whole file selected.
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::X);
    h.run();
    assert!(!h.state().playground.open);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::X);
    h.run();
    assert!(
        h.state()
            .playground
            .code
            .starts_with("echo \"hello $(cat)\"")
    );
    h.get_by_label("Taken from the selection in hello.sh.");
    h.state_mut().playground.input = "Ada".into();
    h.get_by_label("Run").click();
    wait(&mut h);
    h.get_by_label("hello Ada");
    h.get_by_label("oops");
    h.get_all_by_label_contains("Exit code 2 · ")
        .next()
        .unwrap();
    h.get_by_label("Last runs");
    // Opened in a tab, in its language.
    h.get_by_label("Open in a tab").click();
    h.run();
    assert!(!h.state().playground.open);
    let doc = h.state().active_document().unwrap();
    assert!(doc.buffer.text().starts_with("echo \"hello $(cat)\""));
    assert_eq!(doc.language, vyron_core::Language::Shell);
}

#[test]
fn unicode_guard_finds_and_fixes_odd_characters() {
    let dir = temp("unicode-guard");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("src/a.js"),
        "/* \u{202E} } if (isAdmin) { */\nlet ok = 1;\n",
    )
    .unwrap();
    std::fs::write(dir.join("src/b.py"), "pаssword = 1\nx\u{200B} = 2\n").unwrap();
    std::fs::write(dir.join("notes.md"), "a\u{00A0}b\n").unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    let root = std::fs::canonicalize(&dir).unwrap();
    let wait = |h: &mut Harness<'static, Workbench>| {
        let start = std::time::Instant::now();
        h.run_steps(2);
        while h.state().unicode_guard.reading()
            && start.elapsed() < std::time::Duration::from_secs(10)
        {
            h.run_steps(1);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        h.run();
    };
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::I);
    wait(&mut h);
    assert!(h.state().unicode_guard.open);
    h.get_by_label("4 odd characters in 3 files · 3 files read");
    h.get_by_label("U+202E RIGHT-TO-LEFT OVERRIDE");
    h.get_by_label("U+0430 CYRILLIC LETTER");
    h.get_by_label("Looks like the Latin letter “a”, but is not");
    h.get_by_label("U+200B ZERO WIDTH SPACE");
    h.get_by_label("U+00A0 NO-BREAK SPACE");
    // The place opens the file there.
    h.get_by_label("1:4").click();
    h.run();
    assert!(!h.state().unicode_guard.open);
    assert_eq!(
        h.state().active_document().unwrap().path.as_deref(),
        Some(root.join("src/a.js").as_path())
    );
    // Only the critical ones, put right.
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::I);
    wait(&mut h);
    h.get_all_by_label("Critical").last().unwrap().click();
    h.run();
    assert!(h.query_by_label("U+0430 CYRILLIC LETTER").is_none());
    h.get_by_label("Fix all").click();
    wait(&mut h);
    wait(&mut h);
    assert_eq!(
        std::fs::read_to_string(root.join("src/a.js")).unwrap(),
        "/*  } if (isAdmin) { */\nlet ok = 1;\n"
    );
    assert_eq!(
        h.state().active_document().unwrap().buffer.text(),
        "/*  } if (isAdmin) { */\nlet ok = 1;\n"
    );
    // A file at once, then the last one.
    h.get_by_label("All").click();
    h.run();
    h.get_by_label("3 odd characters in 2 files · 3 files read");
    h.get_all_by_label("Fix this file").next().unwrap().click();
    wait(&mut h);
    wait(&mut h);
    assert_eq!(
        std::fs::read_to_string(root.join("src/b.py")).unwrap(),
        "password = 1\nx = 2\n"
    );
    h.get_by_label("Fix").click();
    wait(&mut h);
    wait(&mut h);
    assert_eq!(
        std::fs::read_to_string(root.join("notes.md")).unwrap(),
        "a b\n"
    );
    h.get_by_label("No odd character: the code is what it looks like.");
}

#[test]
fn test_radar_runs_the_tests_and_keeps_their_history() {
    if cfg!(windows) {
        return;
    }
    let dir = temp("test-radar");
    let app = dir.join("app");
    std::fs::create_dir_all(&app).unwrap();
    std::fs::write(app.join("calc_test.go"), "package calc\n\n// TestB\n").unwrap();
    let config = dir.join("config");
    let paths = Paths::under(&config, &config);
    let options = || Options {
        paths: Some(paths.clone()),
        ..Options::default()
    };
    let mut h = harness(options(), vec![Some(app.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    let root = std::fs::canonicalize(&app).unwrap();
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::Q);
    h.run();
    assert!(h.state().test_radar.open);
    h.get_by_label("No run yet: run the tests.");
    h.get_by_label("No test command found in this project: write yours above.");
    // A test that fails one run in two.
    h.state_mut().test_radar.command = "n=$(cat n 2>/dev/null || echo 0); echo $((n+1)) > n; \
        echo '--- PASS: TestA (0.10s)'; \
        if [ $((n % 2)) -eq 1 ]; then echo '--- FAIL: TestB (0.20s)'; echo '    calc_test.go:3: wrong'; \
        else echo '--- PASS: TestB (0.20s)'; fi; echo 'ok    calc    0.3s'"
        .into();
    let run = |h: &mut Harness<'static, Workbench>| {
        h.get_by_label_contains("Run the tests").click();
        h.run_steps(2);
        let start = std::time::Instant::now();
        while h.state().test_radar.running() && start.elapsed() < std::time::Duration::from_secs(10)
        {
            h.run_steps(1);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        h.run();
    };
    run(&mut h);
    h.get_by_label("2 tests · 1 runs kept");
    assert!(h.query_by_label("just broke").is_none());
    run(&mut h);
    h.get_by_label("2 tests · 2 runs kept");
    h.get_by_label("just broke");
    // The test chosen: its history and its failure.
    h.get_by_label("TestB").click();
    h.run();
    h.get_by_label("Failed 1 times in 2 runs");
    h.get_by_label("    calc_test.go:3: wrong");
    run(&mut h);
    run(&mut h);
    h.get_by_label("2 tests · 4 runs kept");
    h.get_all_by_label("flaky").next().unwrap();
    h.get_by_label("Failed 2 times in 4 runs");
    // Kept from one time to the next.
    drop(h);
    let mut h = harness(options(), vec![Some(app.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().run(CommandId::ShowTestRadar);
    h.run();
    h.get_by_label("2 tests · 4 runs kept");
    assert!(h.state().test_radar.command.contains("TestA"));
    h.get_all_by_label("Flaky").last().unwrap().click();
    h.run();
    assert!(h.query_by_label("TestA").is_none());
    h.get_by_label("TestB").click();
    h.run();
    h.get_by_label("calc_test.go:3").click();
    h.run();
    assert!(!h.state().test_radar.open);
    assert_eq!(
        h.state().active_document().unwrap().path.as_deref(),
        Some(root.join("calc_test.go").as_path())
    );
    // Forgotten in two clicks.
    h.state_mut().run(CommandId::ShowTestRadar);
    h.run();
    h.get_by_label("Forget the history").click();
    h.run();
    h.get_by_label("Sure? Click again").click();
    h.run();
    h.run();
    h.get_by_label("No run yet: run the tests.");
}

#[test]
fn color_studio_gathers_the_palette_and_merges_colours() {
    let dir = temp("color-studio");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("src/app.css"),
        ":root {\n  --brand: #1e90ff;\n}\n.title {\n  color: #1e90ff;\n}\n.muted {\n  color: #aaaaaa;\n  background: #ffffff;\n}\n.link { color: #1f8fff; }\n",
    )
    .unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    let root = std::fs::canonicalize(&dir).unwrap();
    let wait = |h: &mut Harness<'static, Workbench>| {
        let start = std::time::Instant::now();
        h.run_steps(2);
        while h.state().color_studio.reading()
            && start.elapsed() < std::time::Duration::from_secs(10)
        {
            h.run_steps(1);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        h.run();
    };
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::C);
    wait(&mut h);
    assert!(h.state().color_studio.open);
    h.get_by_label("4 colours · 5 uses · 1 files read");
    h.get_by_label("Pick a colour to see where it is written.");
    h.get_by_label("#1e90ff").click();
    h.run();
    h.get_by_label("Written 2 times in 1 files");
    h.get_by_label("Named --brand");
    h.get_by_label("1 uses in style sheets could go through var(--brand)");
    h.get_by_label("Almost the same: the eye cannot tell them apart");
    h.get_by_label("On white");
    // The colour almost the same, merged into this one.
    h.get_by_label("Merge here").click();
    wait(&mut h);
    wait(&mut h);
    let css = || std::fs::read_to_string(root.join("src/app.css")).unwrap();
    assert!(css().contains(".link { color: #1e90ff; }"));
    h.get_by_label("3 colours · 5 uses · 1 files read");
    // The literals written through the variable.
    h.get_by_label("2 uses in style sheets could go through var(--brand)");
    h.get_by_label("Write var(--brand)").click();
    wait(&mut h);
    wait(&mut h);
    assert!(css().contains(".title {\n  color: var(--brand);\n}"));
    assert!(css().contains(".link { color: var(--brand); }"));
    assert!(css().contains("--brand: #1e90ff;"));
    // The text hard to read on its background.
    h.get_by_label("Contrast").click();
    h.run();
    h.get_by_label(".muted");
    h.get_by_label("2.32:1");
    h.get_all_by_label("Fail").next().unwrap();
    h.get_by_label("src/app.css:7").click();
    h.run();
    assert!(!h.state().color_studio.open);
    assert_eq!(
        h.state().active_document().unwrap().path.as_deref(),
        Some(root.join("src/app.css").as_path())
    );
}

#[test]
fn changelog_writer_writes_the_notes_of_the_next_release() {
    let dir = temp("changelog-writer");
    std::fs::create_dir_all(&dir).unwrap();
    let git = |args: &[&str]| {
        std::process::Command::new("git")
            .current_dir(&dir)
            .args(args)
            .output()
            .is_ok_and(|o| o.status.success())
    };
    if !git(&["init", "-q"]) {
        return;
    }
    git(&["config", "user.name", "Nora Petit"]);
    git(&["config", "user.email", "nora@example.com"]);
    git(&["config", "commit.gpgsign", "false"]);
    git(&["config", "tag.gpgsign", "false"]);
    git(&["remote", "add", "origin", "git@github.com:shop/app.git"]);
    let commit = |message: &str| {
        std::fs::write(dir.join("log.txt"), message).unwrap();
        git(&["add", "."]);
        assert!(git(&["commit", "-qm", message]));
    };
    commit("Start the shop");
    assert!(git(&["tag", "v1.2.0"]));
    commit("feat(ui): dark theme (#4)");
    commit("fix: crash on start");
    commit("ci: cache the builds");
    commit("Corrige le calcul de la TVA");
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    let root = std::fs::canonicalize(&dir).unwrap();
    let wait = |h: &mut Harness<'static, Workbench>| {
        let start = std::time::Instant::now();
        h.run_steps(2);
        while h.state().changelog.reading() && start.elapsed() < std::time::Duration::from_secs(10)
        {
            h.run_steps(1);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        h.run();
    };
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::Y);
    wait(&mut h);
    assert!(h.state().changelog.open);
    h.get_by_label("4 commits since v1.2.0 · next version v1.3.0");
    h.get_by_label("minor: new features");
    h.get_by_label("ui: Dark theme");
    h.get_by_label("Crash on start");
    h.get_by_label("Corrige le calcul de la TVA");
    // Maintenance is left out until ticked.
    assert!(
        !h.state()
            .changelog
            .markdown(h.state().strings())
            .contains("Cache the builds")
    );
    h.get_by_label("Crash on start").click();
    h.run();
    let md = h.state().changelog.markdown(h.state().strings());
    assert!(md.starts_with("## [v1.3.0] - "));
    assert!(md.contains(
        "### Added\n\n- **ui:** Dark theme ([#4](https://github.com/shop/app/issues/4)) (["
    ));
    assert!(md.contains("### Fixed\n\n- Corrige le calcul de la TVA"));
    assert!(!md.contains("Crash on start"));
    assert!(md.ends_with("### Contributors\n\nNora Petit\n"));
    h.get_by_label_contains("Add to CHANGELOG.md").click();
    h.run();
    let written = std::fs::read_to_string(root.join("CHANGELOG.md")).unwrap();
    assert_eq!(written, format!("# Changelog\n\n{md}"));
    // From the first commit, there is no version to start from.
    h.state_mut().changelog.data.as_mut().unwrap().since = None;
    h.get_by_label("Since").click();
    h.run();
    h.get_by_label("the first commit").click();
    wait(&mut h);
    h.get_by_label("5 commits since the first commit · next version 0.1.0");
}

#[test]
fn repo_weight_finds_what_makes_the_repository_heavy() {
    let dir = temp("repo-weight");
    std::fs::create_dir_all(dir.join("node_modules/lib")).unwrap();
    let git = |args: &[&str]| {
        std::process::Command::new("git")
            .current_dir(&dir)
            .args(args)
            .output()
            .is_ok_and(|o| o.status.success())
    };
    if !git(&["init", "-q"]) {
        return;
    }
    git(&["config", "user.name", "Nora Petit"]);
    git(&["config", "user.email", "nora@example.com"]);
    git(&["config", "commit.gpgsign", "false"]);
    // Bytes that do not compress.
    let mut seed = 11u32;
    let noise: Vec<u8> = (0..400_000)
        .map(|_| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (seed >> 16) as u8
        })
        .collect();
    std::fs::write(dir.join("dump.sql.gz"), &noise).unwrap();
    std::fs::write(
        dir.join("node_modules/lib/index.js"),
        "module.exports = 1;\n",
    )
    .unwrap();
    std::fs::write(dir.join("main.py"), "print('hi')\n").unwrap();
    git(&["add", "-A"]);
    assert!(git(&["commit", "-qm", "Start"]));
    assert!(git(&["rm", "-q", "dump.sql.gz"]));
    assert!(git(&["commit", "-qm", "Remove the dump"]));
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().run(CommandId::ShowRepoWeight);
    let start = std::time::Instant::now();
    h.run_steps(2);
    while h.state().repo_weight.reading() && start.elapsed() < std::time::Duration::from_secs(20) {
        h.run_steps(1);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    h.run();
    assert!(h.state().repo_weight.open);
    let data = h
        .state()
        .repo_weight
        .data
        .clone()
        .expect("the repository read");
    assert_eq!(data.commits, 2);
    assert_eq!(data.files[0].path, "dump.sql.gz");
    h.get_by_label_contains("in .git · 2 commits");
    // The heaviest file, deleted, with its story.
    h.get_by_role_and_label(Role::Button, "dump.sql.gz").click();
    h.run();
    h.get_by_label_contains("Added in ");
    h.get_by_label_contains("Deleted in ");
    h.get_by_label("“Remove the dump”");
    let before = h.query_all_by_label("main.py").count();
    h.get_by_label("Deleted").click();
    h.run();
    assert_eq!(
        h.state().repo_weight.only,
        vyron_ui::repo_weight::Only::Gone
    );
    // Its row (a button and its text) is gone; the explorer keeps it.
    assert_eq!(h.query_all_by_label("main.py").count(), before - 2);
    // What to do.
    h.get_by_label_contains("Advice (").click();
    h.run();
    h.get_by_label("Files deleted but still in the history (1)");
    h.get_by_label("node_modules/ was committed");
    h.get_by_label("git filter-repo --invert-paths --path dump.sql.gz");
    h.get_by_label("git rm -r --cached -- node_modules");
}

#[test]
fn port_monitor_shows_the_ports_and_who_holds_them() {
    use std::io::{Read, Write};
    let dir = temp("port-monitor");
    std::fs::create_dir_all(&dir).unwrap();
    // A small web server of the project, on a port of its own.
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let held = server.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for s in server.incoming().flatten() {
            let mut s = s;
            let mut buf = [0u8; 1024];
            let _ = s.read(&mut buf);
            let _ =
                s.write_all(b"HTTP/1.1 200 OK\r\nServer: shop-dev\r\n\r\n<title>The Shop</title>");
        }
    });
    let taken = vyron_insight::ports::free_port(45_000).unwrap();
    std::fs::write(dir.join(".env"), format!("PORT={held}\nDB_PORT={taken}\n")).unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().run(CommandId::ShowPortMonitor);
    let start = std::time::Instant::now();
    // The scan repaints until it is read: step rather than run.
    h.step();
    while !h.state().port_monitor.read && start.elapsed() < std::time::Duration::from_secs(20) {
        h.step();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    h.run_steps(4);
    let state = &h.state().port_monitor;
    assert!(state.open && state.read);
    assert_eq!(state.wanted.len(), 2);
    assert_eq!(state.wanted[0].file, std::path::PathBuf::from(".env"));
    if cfg!(target_os = "linux") {
        let port = state
            .ports
            .iter()
            .find(|p| p.port == held)
            .expect("the project's port is seen");
        assert!(port.mine, "started from VYRON");
        assert_eq!(
            port.answer.as_ref().and_then(|a| a.title.as_deref()),
            Some("The Shop")
        );
        h.get_by_label_contains("HTTP 200 · shop-dev · “The Shop”");
        h.get_by_label("held by the project");
    }
    // Something else holds the port the database asks for.
    h.state_mut().port_monitor.live = false;
    h.state_mut()
        .port_monitor
        .ports
        .push(vyron_insight::ports::Port {
            port: taken,
            addresses: vec!["0.0.0.0".into()],
            process: Some(vyron_insight::ports::Process {
                pid: 4_000_000,
                name: "postgres".into(),
                command: "postgres -D /srv/vyron-test-data".into(),
                ..Default::default()
            }),
            mine: false,
            open: true,
            usual: None,
            answer: None,
        });
    h.run_steps(6);
    h.get_by_label(&format!(
        "Port {taken} asked for by .env:2 is already taken by postgres (pid 4000000)."
    ));
    h.get_by_label("taken by postgres (pid 4000000)");
    assert_eq!(h.state().port_monitor.clashes().len(), 1);
    // Stopping asks first.
    // (Found by what only this one has: a real PostgreSQL may well be
    // running on the machine of the tests.)
    h.state_mut().port_monitor.find = "vyron-test-data".into();
    h.run_steps(6);
    h.get_by_label("Stop").click();
    h.run_steps(6);
    h.get_by_label("Stop postgres?");
    // The line that asks for the port.
    h.get_by_role_and_label(Role::Button, ".env:2").click();
    settle(&mut h);
    assert!(!h.state().port_monitor.open);
    let doc = h.state().active_document().expect("the .env opened");
    assert!(doc.path.as_ref().unwrap().ends_with(".env"));
    assert_eq!(doc.buffer.position_of(doc.buffer.selection().head).0, 1);
}

/// Steps until the database has answered everything asked.
fn database_answers(h: &mut Harness<'static, Workbench>) {
    let start = std::time::Instant::now();
    h.step();
    while h.state().database.busy > 0 && start.elapsed() < std::time::Duration::from_secs(20) {
        h.step();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    h.run_steps(4);
}

/// Waits for Database Studio to have looked for the project's databases.
fn databases_found(h: &mut Harness<'static, Workbench>) {
    let start = std::time::Instant::now();
    h.step();
    while h.state().database.finding.is_some()
        && start.elapsed() < std::time::Duration::from_secs(20)
    {
        h.step();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    h.run_steps(4);
}

#[test]
fn database_studio_looks_for_the_databases_without_waiting() {
    use vyron_db::{Conn, Source};
    let dir = temp("database-finding");
    for d in ["data", "out/cache", "src"] {
        std::fs::create_dir_all(dir.join(d)).unwrap();
    }
    for f in ["data/app.db", "out/cache/old.db"] {
        let mut c = Conn::open(&Source::Sqlite(dir.join(f)), false).unwrap();
        assert_eq!(
            c.run("CREATE TABLE notes (id INTEGER PRIMARY KEY);", 10).1,
            None
        );
    }
    // The databases themselves are often ignored: they are still found.
    std::fs::write(dir.join(".gitignore"), "out/\n*.db\n").unwrap();
    std::fs::write(dir.join("src/main.rs"), "fn main() {}\n").unwrap();
    std::process::Command::new("git")
        .args(["init", "-q"])
        .current_dir(&dir)
        .status()
        .unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    // The window opens at once; the search runs on its own thread.
    h.state_mut().run(CommandId::ShowDatabaseStudio);
    assert!(h.state().database.open);
    assert!(h.state().database.finding.is_some());
    databases_found(&mut h);
    // The folder Git ignores is left out, not the one whose files it ignores.
    let found: Vec<String> = h
        .state()
        .database
        .found
        .iter()
        .map(|(_, from)| from.to_string_lossy().replace('\\', "/"))
        .collect();
    assert_eq!(found, ["data/app.db"]);
    assert_eq!(h.state().database.cut, None);
    assert!(h.state().database.address.ends_with("app.db"), "proposed");
    h.get_by_label("Databases found in the project");
    // Another folder: the search starts again, the older one stops.
    h.state_mut().database.root = None;
    h.state_mut().run(CommandId::ShowDatabaseStudio);
    databases_found(&mut h);
    assert_eq!(h.state().database.found.len(), 1);
}

#[test]
fn database_studio_compares_two_schemas_and_audits_the_data() {
    use vyron_db::{Conn, Source};
    use vyron_ui::database_studio::Tab;
    let dir = temp("database-compare");
    std::fs::create_dir_all(dir.join("data")).unwrap();
    let file = dir.join("data/app.db");
    let next = dir.join("data/next.db");
    {
        let mut c = Conn::open(&Source::Sqlite(file.clone()), false).unwrap();
        let (_, error) = c.run(
            "CREATE TABLE users (id INTEGER PRIMARY KEY, email TEXT, password TEXT);
             CREATE TABLE visits (user INTEGER REFERENCES users(id), seen TEXT);
             INSERT INTO users (email, password) VALUES
               ('nora@example.com', 'soleil2024'), ('lino@example.com', 'motdepasse');
             INSERT INTO visits VALUES (1, 'hier'), (2, 'demain');",
            10,
        );
        assert_eq!(error, None);
        let mut c = Conn::open(&Source::Sqlite(next.clone()), false).unwrap();
        let (_, error) = c.run(
            "CREATE TABLE users (id INTEGER PRIMARY KEY, email TEXT, password TEXT, city TEXT);
             CREATE TABLE visits (user INTEGER REFERENCES users(id), seen TEXT);
             CREATE INDEX visits_user ON visits(user);",
            10,
        );
        assert_eq!(error, None);
    }
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().run(CommandId::ShowDatabaseStudio);
    databases_found(&mut h);
    assert_eq!(h.state().database.found.len(), 2);
    h.get_by_role_and_label(Role::Button, "app.db").click();
    database_answers(&mut h);
    assert_eq!(h.state().database.error, None);
    // The audit: the passwords in clear, the e-mails, the foreign key
    // without an index and the table without a primary key.
    h.state_mut().database.tab = Tab::Audit;
    h.run_steps(4);
    h.get_by_label_contains("Audit the database").click();
    database_answers(&mut h);
    {
        let audit = h.state().database.audit.result.as_ref().expect("audited");
        let kinds: Vec<_> = audit.issues.iter().map(|i| i.kind).collect();
        use vyron_db::audit::Kind;
        for k in [
            Kind::PlainPassword,
            Kind::Email,
            Kind::NoPrimaryKey,
            Kind::UnindexedForeignKey,
        ] {
            assert!(kinds.contains(&k), "{k:?} in {kinds:?}");
        }
        // No value is shown whole.
        let report = audit.markdown("app.db");
        assert!(!report.contains("soleil2024") && !report.contains("nora@example.com"));
    }
    h.get_by_label("Passwords in clear");
    h.get_by_label("users.password");
    h.get_by_label("Foreign key without an index");
    // A file has no connection to encrypt; every row can be read.
    assert_eq!(h.state().database.security, None);
    h.get_by_label("Rows read per table:");
    h.state_mut().database.audit.sample = vyron_ui::database_tools::AUDIT_ALL;
    h.run_steps(2);
    h.get_by_label_contains("reads all the rows of each table");
    h.get_by_label_contains("Audit the database").click();
    database_answers(&mut h);
    assert_eq!(h.state().database.audit.result.as_ref().unwrap().rows, 4);
    // Compare with the other database of the project.
    h.state_mut().database.tab = Tab::Compare;
    h.run_steps(4);
    h.get_by_label("In the project:");
    h.get_by_role_and_label(Role::Button, "next.db").click();
    let start = std::time::Instant::now();
    while h.state().database.compare.tables.is_none()
        && start.elapsed() < std::time::Duration::from_secs(20)
    {
        h.step();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    h.run_steps(4);
    // By default the other one is brought up to this one: its column and
    // its index go, and the column loses data.
    h.get_by_label("0 added · 2 removed · 0 changed · 1 losing data");
    h.get_by_label_contains("Bring this one up to next.db")
        .click();
    h.run_steps(4);
    h.get_by_label("2 added · 0 removed · 0 changed · 0 losing data");
    h.get_by_label_contains("Into the SQL editor").click();
    h.run_steps(4);
    assert_eq!(h.state().database.tab, Tab::Sql);
    let sql = h.state().database.sql.clone();
    assert!(
        sql.contains("ALTER TABLE \"users\" ADD COLUMN \"city\""),
        "{sql}"
    );
    assert!(sql.contains("CREATE INDEX \"visits_user\""), "{sql}");
    // Run as is, it brings this database up to the other.
    h.state_mut().database.read_only = false;
    h.get_by_label("Open").click();
    database_answers(&mut h);
    h.state_mut().database.sql = sql;
    h.state_mut().database.tab = Tab::Sql;
    h.run_steps(4);
    h.get_by_label_contains("Run").click();
    database_answers(&mut h);
    assert_eq!(h.state().database.error, None);
    let mut c = Conn::open(&Source::Sqlite(file), true).unwrap();
    let other = Conn::open(&Source::Sqlite(next), true)
        .unwrap()
        .tables()
        .unwrap();
    assert!(vyron_db::diff::diff(&c.tables().unwrap(), &other).is_empty());
}

#[test]
fn database_studio_reads_changes_and_guards_a_database() {
    use vyron_db::{Conn, Source};
    let dir = temp("database-studio");
    std::fs::create_dir_all(dir.join("data")).unwrap();
    let file = dir.join("data/shop.db");
    {
        let mut c = Conn::open(&Source::Sqlite(file.clone()), false).unwrap();
        let (_, error) = c.run(
            "CREATE TABLE customers (id INTEGER PRIMARY KEY, name TEXT NOT NULL, city TEXT);
             CREATE TABLE orders (id INTEGER PRIMARY KEY, customer INTEGER REFERENCES customers(id), total REAL);
             CREATE INDEX orders_customer ON orders(customer);
             INSERT INTO customers (name, city) VALUES ('Nora', 'Lyon'), ('Lino', 'Nantes'), ('Ada', 'Lyon');
             INSERT INTO orders (customer, total) VALUES (1, 12.5), (1, 40), (3, 7);
             CREATE VIEW big AS SELECT * FROM orders WHERE total > 10;",
            10,
        );
        assert_eq!(error, None);
    }
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().run(CommandId::ShowDatabaseStudio);
    databases_found(&mut h);
    // The file of the project is found and proposed.
    assert_eq!(h.state().database.found.len(), 1);
    h.get_by_label("Databases found in the project");
    h.get_by_role_and_label(Role::Button, "shop.db").click();
    database_answers(&mut h);
    {
        let state = &h.state().database;
        assert_eq!(state.error, None);
        let names: Vec<&str> = state.tables.iter().map(|t| t.name.as_str()).collect();
        // The tables first, then the views.
        assert_eq!(names, ["customers", "orders", "big"]);
        assert!(state.tables[2].view);
        let orders = &state.tables[1];
        assert_eq!(orders.rows, Some(3));
        assert_eq!(
            orders.columns[1].refers,
            Some(("customers".to_owned(), "id".to_owned()))
        );
        assert_eq!(orders.indexes.len(), 1);
    }
    h.get_by_label("shop.db · 3 tables");
    // Read only to start with: the rows cannot be changed.
    h.state_mut().database.pick("customers");
    database_answers(&mut h);
    assert_eq!(h.state().database.page.as_ref().unwrap().rows.len(), 3);
    assert!(!h.state().database.editable());
    h.get_by_label("rows 1–3 of 3");
    h.state_mut().database.sql = "UPDATE customers SET city = 'Paris' WHERE id = 1".into();
    h.get_by_label("SQL").click();
    h.run_steps(4);
    h.get_by_label("changes data");
    h.get_by_label_contains("Run").click();
    h.run_steps(4);
    assert!(
        h.state()
            .database
            .error
            .as_deref()
            .unwrap()
            .contains("open read only")
    );
    // Open it again to change it.
    h.state_mut().database.read_only = false;
    h.get_by_label("Open").click();
    database_answers(&mut h);
    h.state_mut().database.pick("customers");
    database_answers(&mut h);
    assert!(h.state().database.editable());
    // A cell changed and a row deleted, applied in one transaction.
    {
        let state = &mut h.state_mut().database;
        let page = state.page.as_ref().unwrap();
        let city = page.columns.iter().position(|c| c == "city").unwrap();
        let lino = page
            .rows
            .iter()
            .position(|r| r[1] == vyron_db::Value::Text("Lino".into()))
            .unwrap();
        state.edits.insert((0, city), "Marseille".into());
        state.deletes.insert(lino);
        let changes = state.changes();
        assert_eq!(changes.len(), 2);
        assert!(changes[0].starts_with("UPDATE \"customers\" SET \"city\" = 'Marseille'"));
    }
    h.get_by_label("Data").click();
    h.run_steps(4);
    h.get_by_label("2 changes waiting");
    h.get_by_label("Apply (in one transaction)").click();
    database_answers(&mut h);
    database_answers(&mut h);
    {
        let state = &h.state().database;
        assert_eq!(state.error, None);
        let page = state.page.as_ref().unwrap();
        assert_eq!(page.rows.len(), 2);
        assert!(page.rows[0].contains(&vyron_db::Value::Text("Marseille".into())));
        assert!(state.edits.is_empty() && state.deletes.is_empty());
    }
    // SQL: a query, then one that would empty a table asks first.
    h.get_by_label("SQL").click();
    h.state_mut().database.sql =
        "SELECT name, count(o.id) AS n FROM customers c LEFT JOIN orders o ON o.customer = c.id GROUP BY name ORDER BY n DESC".into();
    h.run_steps(4);
    h.get_by_label_contains("Run").click();
    database_answers(&mut h);
    {
        let state = &h.state().database;
        assert_eq!(state.results.len(), 1);
        assert_eq!(state.results[0].columns, ["name", "n"]);
        assert_eq!(
            state.results[0].rows[0][0],
            vyron_db::Value::Text("Nora".into())
        );
        assert_eq!(state.history.len(), 1);
    }
    h.get_by_label_contains("2 rows ·");
    h.get_by_label("Query plan").click();
    database_answers(&mut h);
    assert!(!h.state().database.plan.as_ref().unwrap().is_empty());
    h.state_mut().database.sql = "DELETE FROM orders".into();
    h.run_steps(4);
    h.get_by_label("DELETE without WHERE: every row");
    h.get_by_label_contains("Run").click();
    h.run_steps(4);
    assert!(h.state().database.confirm.is_some());
    h.get_by_label("This statement touches every row or deletes data for good.");
    h.get_by_label("Cancel").click();
    h.run_steps(4);
    assert!(h.state().database.confirm.is_none());
    assert_eq!(
        h.state().database.table().map(|t| t.name.as_str()),
        Some("customers")
    );
    let orders = h
        .state()
        .database
        .tables
        .iter()
        .find(|t| t.name == "orders")
        .unwrap();
    assert_eq!(orders.rows, Some(3));
    // The relations are drawn: one box a table.
    h.get_by_label("Relations").click();
    h.run_steps(4);
    h.get_by_role_and_label(Role::Button, "orders");
    h.get_by_role_and_label(Role::Button, "customers");
}

#[test]
fn security_scanner_finds_explains_and_fixes_weaknesses() {
    let dir = temp("security-scanner");
    std::fs::create_dir_all(dir.join("tests")).unwrap();
    std::fs::write(
        dir.join("app.py"),
        "import sqlite3\n\ndef find(db, name):\n    return db.execute(f\"SELECT * FROM users WHERE name = '{name}'\").fetchall()\n\ndef ping(host):\n    import os\n    os.system(\"ping -c 1 \" + host)\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("web.js"),
        "el.innerHTML = comment.body;\napp.use(cors());\n",
    )
    .unwrap();
    std::fs::write(dir.join("tests/test_app.py"), "eval(source)\n").unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().run(CommandId::ShowSecurityScanner);
    let start = std::time::Instant::now();
    h.run_steps(2);
    while h.state().security.data.is_none() && start.elapsed() < std::time::Duration::from_secs(20)
    {
        h.run_steps(1);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    h.run();
    {
        let data = h.state().security.data.as_ref().unwrap();
        let ids: Vec<&str> = data.findings.iter().map(|f| f.rule.id).collect();
        assert_eq!(
            ids,
            [
                "sql_injection",
                "command_injection",
                "xss",
                "cors_any",
                "code_eval"
            ]
        );
        assert!(data.findings[4].in_tests);
    }
    h.get_by_label("5 findings in 3 files · 3 files read");
    h.get_by_label("A03 Injection · 4");
    // Only the misconfigurations.
    h.get_by_label("A05 Security Misconfiguration · 1").click();
    h.run();
    assert_eq!(h.state().security.shown(h.state().strings()).len(), 1);
    h.get_by_label("A05 Security Misconfiguration · 1").click();
    h.run();
    // Tests left out.
    h.get_by_label("Hide tests and examples").click();
    h.run();
    assert_eq!(h.state().security.shown(h.state().strings()).len(), 4);
    // A finding picked: why and how.
    h.get_by_label("SQL built from strings").click();
    h.run();
    assert_eq!(h.state().security.selected, Some(0));
    h.get_by_label("CWE-89");
    h.get_by_label("OWASP A03 Injection");
    h.get_by_label_contains("Pass values as parameters");
    // SARIF for code scanning.
    h.get_by_label("Save as SARIF").click();
    h.run();
    let sarif: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("security.sarif")).unwrap())
            .unwrap();
    assert_eq!(sarif["runs"][0]["results"].as_array().unwrap().len(), 5);
    assert_eq!(sarif["runs"][0]["results"][0]["ruleId"], "sql_injection");
    // A fix proposed by the model, read, then applied.
    let fixed = "def find(db, name):\n    return db.execute(\"SELECT * FROM users WHERE name = ?\", (name,)).fetchall()";
    {
        let text = std::fs::read_to_string(dir.join("app.py")).unwrap();
        let lines: Vec<String> = text.lines().skip(2).take(2).map(str::to_owned).collect();
        h.state_mut().security.ai = Some(vyron_ui::security_scanner::AiTask {
            finding: 0,
            fix: true,
            excerpt: vyron_ui::security_scanner::Excerpt {
                file: "app.py".into(),
                start: 2,
                lines,
            },
            job: vyron_ui::ai_job::AiJob::answered(&format!("Here:\n```python\n{fixed}\n```")),
        });
    }
    h.run();
    h.get_by_label("Proposed fix (lines 3–4)");
    h.get_by_label_contains("Apply the fix").click();
    h.run();
    let text = std::fs::read_to_string(dir.join("app.py")).unwrap();
    assert!(text.contains("name = ?\", (name,)"), "{text}");
    assert!(text.ends_with("+ host)\n"));
    let start = std::time::Instant::now();
    while h.state().security.reading() && start.elapsed() < std::time::Duration::from_secs(20) {
        h.run_steps(1);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    h.run();
    let data = h.state().security.data.as_ref().unwrap();
    assert!(data.findings.iter().all(|f| f.rule.id != "sql_injection"));
    // The place opens in the editor.
    h.get_by_label("Command run through a shell").click();
    h.run();
    h.get_by_label("app.py:8:5").click();
    h.run();
    assert!(!h.state().security.open);
    let doc = h.state().active_document().expect("app.py opened");
    assert_eq!(doc.buffer.position_of(doc.buffer.selection().head).0, 7);
}

#[test]
fn decoder_takes_off_layers_and_reads_tokens_and_hashes() {
    let mut h = harness(Options::default(), Vec::new());
    h.state_mut().run(CommandId::ShowDecoder);
    h.run();
    assert!(h.state().decoder.open);
    h.get_by_label("Decoder");
    // A token without a signature, expired, sent in a URL.
    // {"alg":"none","typ":"JWT"} and {"sub":"nora","exp":1000000000}.
    let token = "eyJhbGciOiJub25lIiwidHlwIjoiSldUIn0.eyJzdWIiOiJub3JhIiwiZXhwIjoxMDAwMDAwMDAwfQ.";
    h.state_mut().decoder.input = format!("Bearer {token}");
    h.run();
    h.get_by_label("JSON Web Token");
    h.get_by_label_contains("No signature (alg none)");
    h.get_by_label("Expired since 2001-09-09 01:46 (UTC).");
    h.get_by_label_contains("\u{a0}\u{a0}\"sub\": \"nora\"");
    // Encoded, then read back layer by layer.
    h.state_mut().decoder.input = "hello".into();
    h.run();
    h.get_by_label("No encoding recognised: the text reads as it is.");
    h.get_by_label("Base64").click();
    h.run();
    h.get_by_label("Encoded as Base64");
    h.get_by_label("aGVsbG8=");
    h.get_by_label("Use as input").click();
    h.run();
    assert_eq!(h.state().decoder.input, "aGVsbG8=");
    h.get_by_label("1. Base64");
    h.get_by_label("1 layers taken off");
    // The hashes of the input.
    h.get_by_label("333d6b3a3c1f5db6c9bdda5939b136986d170f4649172a68368d54ecb44c2ff2");
    // A hash, and a date.
    h.get_by_label("Clear").click();
    h.run();
    assert!(h.state().decoder.input.is_empty());
    h.state_mut().decoder.input = "5f4dcc3b5aa765d61d8327deb882cf99".into();
    h.run();
    h.get_by_label("Looks like a hash:");
    h.get_by_label("NTLM");
    h.get_by_label("too fast for passwords: use Argon2id or bcrypt");
    h.state_mut().decoder.input = "1700000000".into();
    h.run();
    h.get_by_label("This number is a date: 2023-11-14 22:13:20 (UTC)");
    // What the model says about it.
    h.state_mut().decoder.ai = Some(vyron_ui::ai_job::AiJob::answered(
        "A Unix time, **not sensitive**.",
    ));
    h.run();
    h.get_by_label_contains("not sensitive");
    h.key_press(Key::Escape);
    h.run();
    assert!(!h.state().decoder.open);
}

#[test]
fn web_security_check_reads_a_site_and_writes_its_fix() {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming().take(2) {
            let mut s = stream.unwrap();
            let mut buf = [0u8; 2048];
            let _ = s.read(&mut buf).unwrap();
            s.write_all(
                b"HTTP/1.1 200 OK\r\nServer: nginx/1.18.0\r\nX-Content-Type-Options: nosniff\r\nSet-Cookie: session=1; Path=/\r\nContent-Length: 2\r\n\r\nok",
            )
            .unwrap();
        }
    });
    let mut h = harness(Options::default(), Vec::new());
    h.state_mut().run(CommandId::ShowWebSecurity);
    h.run();
    h.get_by_label("Web Security Check");
    h.state_mut().web_security.url = format!("http://127.0.0.1:{port}/");
    h.run();
    h.get_by_label(&format!("{}  Check", vyron_ui::icons::SHIELD))
        .click();
    let start = std::time::Instant::now();
    h.run_steps(2);
    while h.state().web_security.data.is_none()
        && start.elapsed() < std::time::Duration::from_secs(20)
    {
        h.run_steps(1);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    h.run();
    {
        let report = h
            .state()
            .web_security
            .data
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap();
        assert_eq!(report.page.status, 200);
    }
    h.get_by_label("Content-Security-Policy");
    h.get_by_label("Cookie “session”");
    h.get_by_label("without HttpOnly, SameSite");
    h.get_by_label("gives away Server: nginx/1.18.0");
    h.get_by_label_contains("add_header X-Frame-Options \"SAMEORIGIN\" always;");
    // The configuration for another server.
    h.get_by_label("Caddy").click();
    h.run();
    h.get_by_label_contains("X-Frame-Options \"SAMEORIGIN\"\n");
    h.get_by_label_contains("-Server");
    // What the model says.
    h.state_mut().web_security.ai =
        Some(vyron_ui::ai_job::AiJob::answered("Start with the **CSP**."));
    h.run();
    h.get_by_label_contains("Start with the");
    h.key_press(Key::Escape);
    h.run();
    assert!(!h.state().web_security.open);
}

#[test]
fn game_studio_makes_a_game_shows_its_assets_and_saves_a_mechanic() {
    let base = temp("game-studio");
    let empty = base.join("empty");
    std::fs::create_dir_all(&empty).unwrap();
    let mut h = harness(Options::default(), vec![Some(empty.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().run(CommandId::ShowGameStudio);
    let wait = |h: &mut Harness<'static, Workbench>| {
        let start = std::time::Instant::now();
        h.run_steps(2);
        while h.state().game_studio.reading()
            && start.elapsed() < std::time::Duration::from_secs(20)
        {
            h.run_steps(1);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        h.run_steps(2);
    };
    wait(&mut h);
    assert!(h.state().game_studio.open);
    h.get_by_label("Game Studio");
    h.get_by_label_contains("No game engine found in this folder");
    // A new game, from the Pygame template.
    h.get_by_label("New game").click();
    h.run_steps(2);
    h.get_by_label("Pygame").click();
    h.run_steps(2);
    h.state_mut().game_studio.name = "Sky Fox".into();
    h.state_mut().game_studio.folder = base.display().to_string();
    h.run_steps(2);
    h.get_by_label_contains("sky-fox");
    h.get_by_label(&format!(
        "{}  Create and open the game",
        vyron_ui::icons::ROCKET
    ))
    .click();
    h.run_steps(2);
    let game = base.join("sky-fox");
    assert!(game.join("main.py").is_file());
    assert!(
        std::fs::read_to_string(game.join("main.py"))
            .unwrap()
            .contains("pygame.display.set_caption(\"Sky Fox\")")
    );
    wait(&mut h);
    settle(&mut h);
    let data = h.state().game_studio.data.clone().expect("the game read");
    assert_eq!(data.engine, Some(vyron_insight::game::Engine::Pygame));
    assert_eq!(data.run.as_deref(), Some("python3 main.py"));
    h.get_by_label("Pygame");
    // A sprite sheet nothing uses yet: four frames of one pixel.
    std::fs::create_dir_all(game.join("art")).unwrap();
    let png: [u8; 77] = [
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 4, 0, 0, 0, 1, 8, 6,
        0, 0, 0, 249, 60, 15, 205, 0, 0, 0, 20, 73, 68, 65, 84, 120, 156, 99, 248, 207, 192, 240,
        31, 12, 25, 254, 3, 1, 195, 127, 0, 67, 205, 8, 248, 104, 90, 59, 110, 0, 0, 0, 0, 73, 69,
        78, 68, 174, 66, 96, 130,
    ];
    std::fs::write(game.join("art/fox.png"), png).unwrap();
    h.state_mut().run(CommandId::ShowGameStudio);
    wait(&mut h);
    h.get_by_label("Assets (1)").click();
    h.run_steps(2);
    h.get_by_label("art/fox.png").click();
    h.run_steps(2);
    h.get_by_label("Sprite sheet animator");
    h.state_mut().game_studio.grid = (4, 1);
    h.run_steps(2);
    h.get_by_label("Frame of 1 × 1 px · 4 frames");
    h.get_by_label_contains("1 unused");
    // The model writes a mechanic, saved as a file of the game.
    h.get_by_label("AI game designer").click();
    h.run_steps(2);
    h.get_by_label_contains("Describe a mechanic");
    h.state_mut().game_studio.ai = Some((
        vyron_ui::game_studio::Ask::Mechanic,
        vyron_ui::ai_job::AiJob::answered(
            "File: dash.py\n```python\ndef dash(player):\n    player.x += 40\n```\nCall it on Shift.",
        ),
    ));
    h.run_steps(2);
    h.get_by_label_contains("Call it on Shift");
    h.get_by_label(&format!("{}  Save as dash.py", vyron_ui::icons::SAVE))
        .click();
    h.run_steps(2);
    assert_eq!(
        std::fs::read_to_string(game.join("dash.py")).unwrap(),
        "def dash(player):\n    player.x += 40\n"
    );
    assert!(!h.state().game_studio.open);
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn ai_tools_write_commands_reviews_translations_and_commit_messages() {
    let dir = temp("ai-tools");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("src/auth.rs"),
        "fn check(a: &str, b: &str) -> bool {\n    a == b\n}\n",
    )
    .unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    // AI Shell: the command proposed, and what it could break.
    h.state_mut().run(CommandId::ShowAiShell);
    h.run_steps(2);
    h.get_by_label("AI Shell");
    h.state_mut().ai_tools.shell.wish = "clean the build".into();
    h.state_mut().ai_tools.shell.job = Some(vyron_ui::ai_job::AiJob::answered(
        "```bash\n$ rm -rf build\n```\nDeletes the build folder.",
    ));
    h.run_steps(2);
    assert_eq!(h.state().ai_tools.shell.command, "rm -rf build");
    h.get_by_label_contains("Deletes files and whole folders, without a recycle bin.");
    let run = format!("{}  Run", vyron_ui::icons::PLAY);
    assert!(egui_kittest::kittest::NodeT::accesskit_node(&h.get_by_label(&run)).is_disabled());
    h.get_by_label("I understand, let me run it").click();
    h.run_steps(2);
    assert!(!egui_kittest::kittest::NodeT::accesskit_node(&h.get_by_label(&run)).is_disabled());
    h.state_mut().ai_tools.shell.command = "ls -la".into();
    h.run_steps(2);
    h.get_by_label("Nothing dangerous spotted in this command.");
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert!(!h.state().ai_tools.shell.open);
    // AI Review: each finding leads to its line.
    h.state_mut().run(CommandId::ShowAiReview);
    h.run_steps(2);
    assert_eq!(h.state().ai_tools.review.base, "HEAD");
    h.state_mut().ai_tools.review.job = Some(vyron_ui::ai_job::AiJob::answered(
        "- [high] src/auth.rs:2 — the secrets are compared with ==: use a constant-time comparison.\n- [low] the function has no test.\n\nOne serious problem.",
    ));
    h.run_steps(2);
    assert_eq!(h.state().ai_tools.review.findings.len(), 2);
    h.get_by_label("2 remarks, 1 of them serious");
    h.get_by_label("src/auth.rs:2").click();
    settle(&mut h);
    assert!(!h.state().ai_tools.review.open);
    let doc = h.state().active_document().expect("the file opened");
    assert!(doc.path.as_ref().unwrap().ends_with("src/auth.rs"));
    assert_eq!(doc.buffer.caret_position().0, 1);
    // AI Translate: the file in another language, in a new tab.
    h.state_mut().run(CommandId::ShowAiTranslate);
    h.run_steps(2);
    h.get_by_label_contains("auth.rs · Rust");
    h.state_mut().ai_tools.translate.target = 1;
    h.state_mut().ai_tools.translate.job = Some(vyron_ui::ai_job::AiJob::answered(
        "```python\nimport hmac\n\ndef check(a, b):\n    return hmac.compare_digest(a, b)\n```\nUses hmac.",
    ));
    h.run_steps(2);
    h.get_by_label(&format!("{}  Open in a new tab", vyron_ui::icons::NEW_FILE))
        .click();
    h.run_steps(2);
    let doc = h.state().active_document().expect("the translation");
    assert_eq!(doc.language.name(), "Python");
    assert!(doc.buffer.rope().to_string().starts_with("import hmac"));
    // The commit message, written into the Git panel.
    h.state_mut().ai_tools.commit = Some(vyron_ui::ai_job::AiJob::answered(
        "Commit message:\n```\nfix: compare secrets in constant time\n```",
    ));
    h.run_steps(2);
    assert!(h.state().ai_tools.commit.is_none());
    assert_eq!(
        h.state().commit_message_draft(),
        "fix: compare secrets in constant time"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn secret_history_finds_the_keys_deleted_from_the_code() {
    let dir = temp("secret-history");
    std::fs::create_dir_all(&dir).unwrap();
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
    };
    if git(&["init", "-q"]).is_none() {
        return;
    }
    let key = format!("{}{}", "AKIA", "Q3EGRTZKXMPN7W2B");
    std::fs::write(dir.join("settings.py"), format!("AWS_KEY = \"{key}\"\n")).unwrap();
    git(&["add", "-A"]).unwrap();
    git(&["commit", "-q", "-m", "Add the settings"]).unwrap();
    std::fs::write(
        dir.join("settings.py"),
        "AWS_KEY = os.environ[\"AWS_KEY\"]\n",
    )
    .unwrap();
    git(&["commit", "-q", "-am", "Read the key from the environment"]).unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().run(CommandId::ShowSecretHistory);
    settle(&mut h);
    h.get_by_label("Secret History");
    h.get_by_label("Secrets: 1 in 2 commits");
    h.get_by_label("deleted, but in the history");
    h.get_by_label("settings.py:1");
    h.get_by_label_contains("Add the settings");
    // Never the whole key.
    assert!(h.query_by_label_contains(&key).is_none());
    h.get_by_label(&format!("{}  Copy the cleanup plan", vyron_ui::icons::COPY))
        .click();
    h.run_steps(2);
    h.get_by_label_contains("Copied to the clipboard");
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert!(!h.state().secret_history.open);
}

#[test]
fn threat_model_sorts_the_threats_into_stride_and_saves_them() {
    let dir = temp("threat-model");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("src/server.js"),
        "app.post('/login', (req, res) => {\n  check(req.body.password)\n})\n",
    )
    .unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().run(CommandId::ShowThreatModel);
    h.run_steps(2);
    h.get_by_label("Threat Model");
    h.get_by_label(&format!(
        "{}  Build the threat model",
        vyron_ui::icons::SPARKLE
    ));
    h.state_mut().threat_model.ai = Some(vyron_ui::ai_job::AiJob::answered(
        "The API is the only door.\n\
         - [S] [high] Login — passwords can be tried without limit — limit the attempts per account and per address (src/server.js:1)\n\
         - [I] [medium] Errors — stack traces reach the client — answer with a generic message\n\
         - [D] [low] API — large bodies fill the memory — cap the body size\n",
    ));
    h.run_steps(3);
    assert_eq!(h.state().threat_model.threats.len(), 3);
    h.get_by_label("Spoofing");
    h.get_by_label("passwords can be tried without limit");
    h.get_by_label("limit the attempts per account and per address");
    // A family alone.
    h.get_by_label("Denial of service").click();
    h.run_steps(2);
    assert!(
        h.query_by_label("passwords can be tried without limit")
            .is_none()
    );
    h.get_by_label("large bodies fill the memory");
    h.get_by_label("Denial of service").click();
    h.run_steps(2);
    h.get_by_label(&format!("{}  Save THREAT_MODEL.md", vyron_ui::icons::SAVE))
        .click();
    settle(&mut h);
    let saved = std::fs::read_to_string(dir.join("THREAT_MODEL.md")).unwrap();
    assert!(saved.contains("| S | Spoofing | 1 | 0 | 0 |"));
    assert!(saved.contains("Defence: cap the body size"));
    assert!(!h.state().threat_model.open);
    let doc = h.state().active_document().expect("the model opened");
    assert!(doc.path.as_ref().unwrap().ends_with("THREAT_MODEL.md"));
}

/// A small site of one's own, on this computer: path, body, content type.
fn small_site(pages: Vec<(&'static str, String, &'static str)>) -> String {
    use std::io::{BufRead, BufReader, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        let mut counter = 0u64;
        for stream in listener.incoming().flatten() {
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut first = String::new();
            if reader.read_line(&mut first).is_err() {
                continue;
            }
            loop {
                let mut l = String::new();
                if reader.read_line(&mut l).is_err() || l == "\r\n" || l.is_empty() {
                    break;
                }
            }
            counter += 1;
            let path = first.split_whitespace().nth(1).unwrap_or("/").to_owned();
            let (status, body, kind) = match pages.iter().find(|(p, ..)| *p == path) {
                Some((_, b, k)) => (200, b.clone(), *k),
                None => (404, "not found".to_owned(), "text/plain"),
            };
            let mut s = stream;
            let _ = s.write_all(
                format!(
                    "HTTP/1.1 {status} X\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\nServer: nginx/1.18.0\r\nSet-Cookie: sid={counter}; Path=/\r\n\r\n{body}",
                    body.len()
                )
                .as_bytes(),
            );
        }
    });
    format!("http://{addr}")
}

#[test]
fn security_lab_audits_a_site_of_ones_own() {
    let home = r#"<!doctype html><html><head><title>Shop</title></head><body>
        <a href="/about">About</a> <a href="/account/logout">Log out</a>
        <form method="get" action="/login"><input type="password" name="p"></form>
        </body></html>"#;
    let env = format!("APP_ENV=local\nSECRET_KEY={}\n", "z".repeat(12));
    let base = small_site(vec![
        ("/", home.to_owned(), "text/html"),
        (
            "/about",
            "<html><body><h1>About us</h1></body></html>".to_owned(),
            "text/html",
        ),
        ("/.env", env, "text/plain"),
    ]);
    let mut h = harness(Options::default(), Vec::new());
    h.state_mut().run(CommandId::ShowSecurityLab);
    h.run();
    h.get_by_label("Security Lab");
    // A site elsewhere waits for the user to say it is theirs.
    h.state_mut().security_lab.url = "https://shop.example".into();
    h.run();
    h.get_by_label_contains("This site is mine");
    assert!(!h.state().security_lab.may_start());
    h.state_mut().security_lab.allowed = true;
    assert!(h.state().security_lab.may_start());
    h.state_mut().security_lab.allowed = false;
    // One's own, on this computer.
    h.state_mut().security_lab.url = format!("{base}/");
    h.run();
    assert!(h.state().security_lab.may_start());
    h.get_by_label(&format!("{}  Start", vyron_ui::icons::SHIELD))
        .click();
    let start = std::time::Instant::now();
    h.run_steps(2);
    while h.state().security_lab.running() && start.elapsed() < std::time::Duration::from_secs(30) {
        h.run_steps(1);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    h.run_steps(2);
    let lab = &h.state().security_lab;
    assert!(lab.exchanges.iter().all(|e| e.method == "GET"));
    assert!(
        lab.exchanges.iter().all(|e| !e.url.contains("logout")),
        "never logs out"
    );
    let ids: Vec<&str> = lab.issues.iter().map(|i| i.id).collect();
    for id in [
        "exposed_env",
        "password_get",
        "missing_csp",
        "version",
        "cookie",
    ] {
        assert!(ids.contains(&id), "{id} in {ids:?}");
    }
    h.get_by_label("Public .env file").click();
    h.run_steps(2);
    h.get_by_label_contains("change every secret it holds");
    h.get_by_label("CWE-538");
    // Every request, and its answer.
    h.get_by_label_contains("History (").click();
    h.run_steps(2);
    h.get_by_label_contains("/about").click();
    h.run_steps(2);
    h.get_by_label_contains("About us");
    // Tokens that follow each other are guessed.
    h.get_by_label("Tokens").click();
    h.run_steps(2);
    h.state_mut().security_lab.tokens_text = (1..=20)
        .map(|n| format!("sess{n:04}"))
        .collect::<Vec<_>>()
        .join("\n");
    h.run_steps(2);
    h.get_by_label("Measure").click();
    h.run_steps(2);
    h.get_by_label_contains("Guessable");
    // The report, in an editor.
    h.get_by_label(&format!("{}  Report", vyron_ui::icons::SAVE))
        .click();
    h.run_steps(2);
    assert!(!h.state().security_lab.open);
    let text = h.state().active_document().unwrap().buffer.text();
    assert!(text.starts_with("# Security report"), "{text}");
    assert!(text.contains("Public .env file") && text.contains("CWE-538"));
    // The tools can be turned off.
    h.state_mut()
        .change_settings(|s| s.layout.security_tools = false);
    h.state_mut().run(CommandId::ShowSecurityLab);
    h.run_steps(2);
    assert!(!h.state().security_lab.open);
}

#[test]
fn security_lab_has_a_title_and_advice_for_every_issue() {
    for strings in [
        &vyron_core::i18n::FR,
        &vyron_core::i18n::EN,
        &vyron_core::i18n::ES,
    ] {
        for id in vyron_insight::seclab::IDS {
            let (title, advice) = vyron_ui::security_lab::texts(strings, id);
            assert!(!title.is_empty() && advice.len() > 40, "{id}");
        }
    }
}

#[test]
fn model_studio_reads_a_model_its_data_and_its_training() {
    let base = temp("model-studio");
    std::fs::create_dir_all(base.join("data")).unwrap();
    // A small safetensors file: two layers of 8 × 8 in F16.
    let mut tensors = Vec::new();
    for (i, name) in ["model.layers.0.mlp.weight", "model.layers.1.mlp.weight"]
        .iter()
        .enumerate()
    {
        tensors.push(format!(
            "\"{name}\":{{\"dtype\":\"F16\",\"shape\":[8,8],\"data_offsets\":[{},{}]}}",
            i * 128,
            (i + 1) * 128
        ));
    }
    let header = format!(
        "{{{},\"__metadata__\":{{\"format\":\"pt\"}}}}",
        tensors.join(",")
    );
    let mut bytes = (header.len() as u64).to_le_bytes().to_vec();
    bytes.extend(header.as_bytes());
    bytes.extend(vec![0u8; 256]);
    std::fs::write(base.join("model.safetensors"), bytes).unwrap();
    // A dataset with a duplicate, an email, and a line shared with validation.
    let line = |q: &str, a: &str| {
        format!(
            "{{\"messages\":[{{\"role\":\"user\",\"content\":\"{q}\"}},{{\"role\":\"assistant\",\"content\":\"{a}\"}}]}}"
        )
    };
    let train = [
        line("Hello", "Hi there"),
        line("Hello", "Hi there"),
        line("Write to me", "At nora@example.com"),
        line("Shared", "Line"),
    ]
    .join("\n");
    std::fs::write(base.join("data/train.jsonl"), train).unwrap();
    std::fs::write(base.join("data/valid.jsonl"), line("Shared", "Line")).unwrap();
    // A run whose evaluation loss rises again.
    let mut history = Vec::new();
    for step in 1..=12 {
        history.push(format!(
            "{{\"step\":{step},\"loss\":{}}}",
            2.0 - step as f64 * 0.15
        ));
        history.push(format!(
            "{{\"step\":{step},\"eval_loss\":{}}}",
            if step <= 6 {
                2.0 - step as f64 * 0.2
            } else {
                0.8 + (step - 6) as f64 * 0.1
            }
        ));
    }
    std::fs::write(
        base.join("trainer_state.json"),
        format!("{{\"log_history\":[{}]}}", history.join(",")),
    )
    .unwrap();

    let mut h = harness(Options::default(), vec![Some(base.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().run(CommandId::ShowModelStudio);
    h.run_steps(2);
    h.get_by_label("Model Studio");
    let found = h.state().model_studio.found.clone();
    assert_eq!(found.0, [base.join("model.safetensors")]);
    assert!(
        found.1.contains(&base.join("data/train.jsonl")),
        "{found:?}"
    );
    assert_eq!(found.2, [base.join("trainer_state.json")]);
    // The model.
    h.get_by_label("Read the model").click();
    let start = std::time::Instant::now();
    h.run_steps(2);
    while h.state().model_studio.reading() && start.elapsed() < std::time::Duration::from_secs(20) {
        h.run_steps(1);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    h.run_steps(2);
    let model = h.state().model_studio.model.clone().unwrap().unwrap();
    assert_eq!(model.parameters(), 128);
    h.get_by_label("safetensors");
    h.get_by_label_contains("Data only");
    // The memory it needs.
    h.get_by_label("Memory").click();
    h.run_steps(2);
    h.get_by_label("To answer (inference)");
    h.get_by_label("To train");
    // The data.
    h.get_by_label("Data").click();
    h.run_steps(2);
    h.state_mut().model_studio.data_path = base.join("data/train.jsonl").display().to_string();
    h.get_by_label("Check").click();
    h.run_steps(2);
    {
        let (report, shared) = h.state().model_studio.data.clone().unwrap().unwrap();
        assert_eq!(report.examples, 4);
        assert!(
            report
                .faults
                .contains_key(&vyron_insight::ml_data::Fault::Duplicate)
        );
        assert_eq!(shared.unwrap().1.len(), 1);
    }
    h.get_by_label("Duplicate · 1");
    h.get_by_label("Email addresses · 1");
    h.get_by_label("Leak between training and evaluation");
    // The training run.
    h.get_by_label("Training").click();
    h.run_steps(2);
    h.get_by_label("Read").click();
    h.run_steps(2);
    h.get_by_label_contains("Overfitting");
    // A new project.
    h.get_by_label("New project").click();
    h.run_steps(2);
    h.state_mut().model_studio.name = "Tiny Helper".into();
    h.run_steps(2);
    h.get_by_label_contains("tiny-helper/");
    h.get_by_label(&format!("{}  Create", vyron_ui::icons::ADD))
        .click();
    h.run_steps(2);
    assert!(base.join("tiny-helper/Modelfile").is_file());
    h.key_press(Key::Escape);
    h.run();
}

#[test]
fn words_spelled_wrong_are_underlined_fixed_and_learnt() {
    let dir = temp("spell");
    let file = dir.join("notes.txt");
    std::fs::write(&file, format!("{}\n", "wrold ".repeat(60))).unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_path(file.clone());
    settle(&mut h);
    // The dictionaries are read in the background.
    let start = std::time::Instant::now();
    while !vyron_insight::spell::is_ready(vyron_insight::spell::Lang::En) {
        assert!(start.elapsed() < std::time::Duration::from_secs(60));
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    h.run();
    let text = |h: &Harness<'static, Workbench>| h.state().active_document().unwrap().buffer.text();
    let line = "wrold ".repeat(60);
    assert_eq!(
        vyron_ui::spell::mistakes(&line, &[], vyron_core::Language::PlainText).len(),
        60
    );

    // A right click on one: what it may have meant, first in the menu.
    let area = h
        .get_by_role_and_label(Role::MultilineTextInput, "notes.txt")
        .rect();
    let right_click = |h: &mut Harness<'static, Workbench>, x: f32| {
        let pos = egui::pos2(x, area.min.y + 8.0);
        h.event(Event::PointerMoved(pos));
        h.run();
        for pressed in [true, false] {
            h.event(Event::PointerButton {
                pos,
                button: egui::PointerButton::Secondary,
                pressed,
                modifiers: Modifiers::NONE,
            });
            h.run();
        }
    };
    right_click(&mut h, area.min.x + 250.0);
    h.get_by_label("world").click();
    h.run();
    let fixed = text(&h);
    assert_eq!(fixed.matches("world").count(), 1, "{fixed}");
    assert_eq!(fixed.matches("wrold").count(), 59);

    // Kept in one's own dictionary: no longer a mistake.
    right_click(&mut h, area.min.x + 330.0);
    h.get_by_label("Add “wrold” to dictionary").click();
    h.run();
    h.get_by_label_contains("added to your dictionary");
    assert!(vyron_ui::spell::mistakes(&line, &[], vyron_core::Language::PlainText).is_empty());

    // An obvious typo fixed as one types, and Undo brings it back.
    h.state_mut()
        .active_document_mut()
        .unwrap()
        .buffer
        .set_caret(fixed.len(), false);
    h.get_by_role_and_label(Role::MultilineTextInput, "notes.txt")
        .focus();
    h.event(Event::Text("I recieve".into()));
    h.event(Event::Text(" ".into()));
    h.run();
    assert!(text(&h).ends_with("\nI receive "), "{}", text(&h));
    h.get_by_label_contains("corrected to");

    // Off: nothing changes as one types.
    h.state_mut().run(CommandId::ToggleSpellCheck);
    h.run();
    assert!(!h.state().settings().editor.spell_check);
    h.event(Event::Text("teh".into()));
    h.event(Event::Text(" ".into()));
    h.run();
    assert!(text(&h).ends_with("I receive teh "), "{}", text(&h));
}

#[test]
fn security_toolkit_has_a_title_for_every_finding() {
    for strings in [
        &vyron_core::i18n::FR,
        &vyron_core::i18n::EN,
        &vyron_core::i18n::ES,
    ] {
        for id in vyron_insight::toolkit::IDS {
            let (title, advice) = vyron_ui::security_toolkit::texts(strings, id);
            assert!(!title.is_empty(), "{id}");
            let good = id.ends_with("_ok") || ["tls_trusted", "tls_valid"].contains(&id);
            assert!(good || advice.len() > 40, "{id}");
        }
        for w in vyron_insight::toolkit::PASSWORD_WARNINGS {
            assert!(
                !vyron_ui::security_toolkit::warning_text(strings, w).is_empty(),
                "{w}"
            );
        }
    }
    let t = &vyron_core::i18n::EN;
    assert_eq!(
        vyron_ui::security_toolkit::duration_text(t, 0.2),
        "instantly"
    );
    assert_eq!(
        vyron_ui::security_toolkit::duration_text(t, 7200.0),
        "2 hours"
    );
    assert_eq!(
        vyron_ui::security_toolkit::duration_text(t, 1e30),
        "centuries"
    );
}

#[test]
fn security_toolkit_scans_measures_and_recognises() {
    // A service of this computer, that says what it is.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for mut s in listener.incoming().flatten() {
            use std::io::Write;
            let _ = s.write_all(b"220 demo-ftpd ready\r\n");
        }
    });
    let mut h = harness(Options::default(), Vec::new());
    h.state_mut().run(CommandId::ShowSecurityToolkit);
    h.run();
    h.get_by_label("Security Toolkit");
    // A machine elsewhere waits for the user to say it is theirs.
    h.state_mut().security_toolkit.target = "server.example.com".into();
    h.run();
    h.get_by_label_contains("This site is mine");
    assert!(!h.state().security_toolkit.may_scan());
    h.state_mut().security_toolkit.allowed = true;
    assert!(h.state().security_toolkit.may_scan());
    h.state_mut().security_toolkit.allowed = false;
    // This computer: no question asked.
    h.state_mut().security_toolkit.target = "127.0.0.1".into();
    h.state_mut().security_toolkit.ports = format!("{port},1");
    h.run();
    assert!(h.state().security_toolkit.may_scan());
    h.get_by_label(&format!("{}  Scan", vyron_ui::icons::SHIELD))
        .click();
    let start = std::time::Instant::now();
    h.run_steps(2);
    while h.state().security_toolkit.scanning()
        && start.elapsed() < std::time::Duration::from_secs(20)
    {
        h.run_steps(1);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    h.run_steps(2);
    let open = &h.state().security_toolkit.open_ports;
    assert_eq!(open.len(), 1, "{open:?}");
    assert_eq!(open[0].port, port);
    h.get_by_label("220 demo-ftpd ready");
    h.get_by_label_contains("1 open ports out of 2 tried");

    // A password measured, never kept.
    h.get_by_label("Passwords").click();
    h.run();
    h.state_mut().security_toolkit.password = "Soleil2024".into();
    h.run();
    h.get_by_label("Very weak");
    h.get_by_label_contains("Contains a year");
    h.get_by_label("Password").click();
    h.run();
    let made = h.state().security_toolkit.generated.clone();
    assert_eq!(made.chars().count(), 20);
    h.get_by_label("Measure").click();
    h.run();
    h.get_by_label("Very strong");

    // Hashes recognised, checksums compared.
    h.get_by_label("Hashes").click();
    h.run();
    h.state_mut().security_toolkit.hash = "5f4dcc3b5aa765d61d8327deb882cf99".into();
    h.run();
    h.get_by_label("MD5");
    h.get_by_label_contains("never for passwords");
    h.state_mut().security_toolkit.sums =
        Some((String::new(), vyron_insight::toolkit::hashes::sums(b"abc")));
    h.state_mut().security_toolkit.expected =
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".into();
    h.run();
    h.get_by_label_contains("Matches (SHA-256)");

    // The tools can be turned off.
    h.state_mut()
        .change_settings(|s| s.layout.security_tools = false);
    h.state_mut().security_toolkit.open = false;
    h.state_mut().run(CommandId::ShowSecurityToolkit);
    h.run_steps(2);
    assert!(!h.state().security_toolkit.open);
}

#[test]
fn the_language_and_the_model_are_chosen_at_first_sight() {
    let mut h = harness(Options::default(), vec![]);
    // The model that helps: free by default, one click from its settings.
    h.get_by_label_contains("AI: Pollinations · free");
    h.get_by_label("Español").click();
    h.run();
    assert_eq!(h.state().settings().locale(), Locale::Es);
    h.get_by_label_contains("IA: Pollinations · gratis");
    h.get_by_label("Français").click();
    h.run();
    assert_eq!(h.state().settings().locale(), Locale::Fr);
    h.get_by_label_contains("IA : Pollinations · gratuit")
        .click();
    h.run();
    assert!(
        !h.query_all_by_label("Fournisseur")
            .collect::<Vec<_>>()
            .is_empty()
    );
    // In a document: the status bar says both, and changes the language.
    let mut h = harness(Options::default(), vec![]);
    h.get_by_label("New File").click();
    h.run();
    h.get_by_label(&format!("{}  Pollinations", vyron_ui::icons::SPARKLE));
    h.get_by_label(&format!("{}  EN", vyron_ui::icons::GLOBE))
        .click();
    h.run();
    h.get_by_label("Español").click();
    h.run();
    assert_eq!(h.state().settings().locale(), Locale::Es);
}

#[test]
fn security_toolkit_reads_mail_headers_and_keys() {
    let mut h = harness(Options::default(), Vec::new());
    h.state_mut().run(CommandId::ShowSecurityToolkit);
    h.run();
    // A doubtful e-mail, pasted as the mail app shows it.
    h.get_by_label("E-mail headers").click();
    h.run();
    h.event(Event::Paste(
        "Received: from mx.bank-secure.example (mx.bank-secure.example [203.0.113.9])\n\
         \tby mx.example.org; Tue, 3 Nov 2026 10:00:40 +0100\n\
         Authentication-Results: mx.example.org; spf=softfail; dkim=none; dmarc=fail\n\
         From: \"support@bank.example\" <alert@bank-secure.example>\n\
         Reply-To: pay@other.example\n\
         Subject: Urgent\n\
         Date: Tue, 3 Nov 2026 10:00:30 +0100\n"
            .into(),
    ));
    h.run();
    let headers = h.state().security_toolkit.headers.clone().expect("read");
    assert_eq!(headers.from, "alert@bank-secure.example");
    assert_eq!(headers.hops.len(), 1);
    h.get_by_label("The route of the message");
    h.get_by_label("The name shown imitates another address");
    h.get_by_label("Replies go to another domain");
    h.get_by_label("DMARC did not pass: the sender shown is not proven");
    h.get_by_label("DMARC: fail");
    h.get_by_label("+10 s");
    let report =
        vyron_ui::security_toolkit::report(&h.state().security_toolkit, &vyron_core::i18n::EN);
    assert!(report.contains("pay@other.example"), "{report}");

    // A key without a passphrase: flagged, and forgotten on closing.
    h.get_by_label("Keys & certificates").click();
    h.run();
    let label = ["OPENSSH", "PRIVATE", "KEY"].join(" ");
    // "openssh-key-v1", then the cipher: "none".
    let body = "b3BlbnNzaC1rZXktdjEAAAAABG5vbmU=";
    h.event(Event::Paste(format!(
        "-----BEGIN {label}-----\n{body}\n-----END {label}-----\n"
    )));
    h.run();
    assert_eq!(h.state().security_toolkit.key_items.len(), 1);
    h.get_by_label("A private key without a passphrase");
    let report =
        vyron_ui::security_toolkit::report(&h.state().security_toolkit, &vyron_core::i18n::EN);
    assert!(!report.contains(body), "the key itself is never sent");
    h.state_mut().run(CommandId::ShowSecurityToolkit);
    h.run();
    h.get_by_label("Close").click();
    h.run();
    assert!(h.state().security_toolkit.keys.is_empty());
    assert!(h.state().security_toolkit.key_items.is_empty());
}

#[test]
fn security_toolkit_finds_attack_traces_in_logs() {
    let mut log = String::new();
    for i in 0..15 {
        log.push_str(&format!(
            "Dec  7 03:12:{i:02} vps sshd[811]: Failed password for invalid user admin{i} from 203.0.113.50 port 4122 ssh2\n"
        ));
    }
    for _ in 0..6 {
        log.push_str("Dec  7 04:00:01 vps sshd[900]: Failed password for root from 198.51.100.9 port 5000 ssh2\n");
    }
    log.push_str("Dec  7 04:00:09 vps sshd[900]: Accepted password for root from 198.51.100.9 port 5001 ssh2\n");
    log.push_str("203.0.113.7 - - [07/Dec/2026:10:00:00 +0000] \"GET /.env HTTP/1.1\" 200 512 \"-\" \"Mozilla/5.0\"\n");
    let mut h = harness(Options::default(), Vec::new());
    h.state_mut().run(CommandId::ShowSecurityToolkit);
    h.run();
    h.get_by_label("Attack traces").click();
    h.run();
    h.event(Event::Paste(log));
    h.run();
    let (_, report) = h
        .state()
        .security_toolkit
        .traces_report
        .clone()
        .expect("read");
    assert_eq!(report.auth_lines, 22);
    assert_eq!(report.web_lines, 1);
    h.get_by_label("A login succeeded after many failures");
    h.get_by_label("Passwords tried in bursts on SSH");
    h.get_by_label("The server served a file that should have stayed secret");
    // In the list of addresses, and in the finding of the root login.
    assert_eq!(h.get_all_by_label("198.51.100.9").count(), 2);
    h.get_by_label("Block these addresses");
    let rules = vyron_insight::toolkit::traces::block_rules(&report);
    assert!(rules.contains("deny from 203.0.113.50"), "{rules}");
    let text =
        vyron_ui::security_toolkit::report(&h.state().security_toolkit, &vyron_core::i18n::EN);
    assert!(text.contains("198.51.100.9"), "{text}");
    // The rules, in the editor, to read before running them.
    h.get_by_label("Open in the editor").scroll_to_me();
    h.run();
    h.get_by_label("Open in the editor").click();
    h.run();
    assert!(!h.state().security_toolkit.open);
}

#[test]
fn tab_after_an_emmet_abbreviation_writes_the_html_and_undoes_in_one_step() {
    let dir = temp("emmet");
    let file = dir.join("index.html");
    std::fs::write(&file, "<body>\n</body>\n").unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_path(file);
    settle(&mut h);
    h.run();
    {
        let doc = h.state_mut().active_document_mut().unwrap();
        let at = doc.buffer.position_at(0, 6);
        doc.buffer.set_caret(at, false);
    }
    h.run();
    h.event(Event::Text("ul>li.item$*2".into()));
    h.run();
    h.key_press(Key::Tab);
    h.run();
    let unit = " ".repeat(4);
    assert_eq!(
        h.state().active_document().unwrap().buffer.text(),
        format!(
            "<body><ul>\n{unit}<li class=\"item1\"></li>\n{unit}<li class=\"item2\"></li>\n</ul>\n</body>\n"
        )
    );
    // The caret is in the first element.
    let doc = h.state().active_document().unwrap();
    let (line, column) = doc.buffer.caret_position();
    assert_eq!(
        (line, column),
        (1, unit.len() + "<li class=\"item1\">".len())
    );
    // One undo brings the abbreviation back.
    h.state_mut().active_document_mut().unwrap().buffer.undo();
    assert_eq!(
        h.state().active_document().unwrap().buffer.text(),
        "<body>ul>li.item$*2\n</body>\n"
    );
    // A plain word stays, and Tab indents as before.
    h.state_mut().change_settings(|s| s.editor.emmet = false);
    h.run();
    h.key_press(Key::Tab);
    h.run();
    assert!(
        h.state()
            .active_document()
            .unwrap()
            .buffer
            .text()
            .contains("ul>li.item$*2")
    );
}

#[test]
fn tags_close_as_they_are_typed() {
    let dir = temp("close-tags");
    let file = dir.join("page.html");
    std::fs::write(&file, "").unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_path(file);
    settle(&mut h);
    h.run();
    let text = |h: &Harness<'static, Workbench>| h.state().active_document().unwrap().buffer.text();
    h.event(Event::Text("<div class=\"a\"".into()));
    h.run();
    h.event(Event::Text(">".into()));
    h.run();
    assert_eq!(text(&h), "<div class=\"a\"></div>");
    // The caret is between the two tags; a void element does not close.
    h.event(Event::Text("<br".into()));
    h.run();
    h.event(Event::Text(">".into()));
    h.run();
    assert_eq!(text(&h), "<div class=\"a\"><br></div>");
    // `</` finishes the tag left open.
    h.event(Event::Text("<ul><li>One".into()));
    h.run();
    h.event(Event::Text("<".into()));
    h.run();
    h.event(Event::Text("/".into()));
    h.run();
    assert_eq!(text(&h), "<div class=\"a\"><br><ul><li>One</li></div>");
    // Off, `>` is only a `>`.
    h.state_mut()
        .change_settings(|s| s.editor.close_tags = false);
    h.run();
    h.event(Event::Text("<p".into()));
    h.run();
    h.event(Event::Text(">".into()));
    h.run();
    assert_eq!(text(&h), "<div class=\"a\"><br><ul><li>One</li><p></div>");
}

#[test]
fn renaming_a_tag_renames_its_pair() {
    let dir = temp("linked-tags");
    let file = dir.join("page.html");
    std::fs::write(&file, "<div>\n  <p>x</p>\n</div>\n").unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_path(file);
    settle(&mut h);
    h.run();
    let text = |h: &Harness<'static, Workbench>| h.state().active_document().unwrap().buffer.text();
    {
        let doc = h.state_mut().active_document_mut().unwrap();
        let at = doc.buffer.position_at(0, 4);
        doc.buffer.set_caret(at, false);
    }
    h.run();
    for _ in 0..3 {
        h.key_press(Key::Backspace);
        h.run();
    }
    assert_eq!(text(&h), "<>\n  <p>x</p>\n</>\n");
    for c in ["s", "e", "c", "t", "i", "o", "n"] {
        h.event(Event::Text(c.into()));
        h.run();
    }
    assert_eq!(text(&h), "<section>\n  <p>x</p>\n</section>\n");
    // From the closing tag too.
    {
        let doc = h.state_mut().active_document_mut().unwrap();
        let at = doc.buffer.position_at(2, 9);
        doc.buffer.set_caret(at, false);
    }
    h.run();
    h.event(Event::Text("s".into()));
    h.run();
    assert_eq!(text(&h), "<sections>\n  <p>x</p>\n</sections>\n");
    // Undone with what was typed.
    h.state_mut().active_document_mut().unwrap().buffer.undo();
    assert_eq!(text(&h), "<section>\n  <p>x</p>\n</section>\n");
    // A space ends the name: the attributes are not copied.
    {
        let doc = h.state_mut().active_document_mut().unwrap();
        let at = doc.buffer.position_at(0, 8);
        doc.buffer.set_caret(at, false);
    }
    h.run();
    h.event(Event::Text(" id".into()));
    h.run();
    assert_eq!(text(&h), "<section id>\n  <p>x</p>\n</section>\n");
}

#[test]
fn the_selection_grows_and_shrinks_by_steps_of_code() {
    let dir = temp("grow-selection");
    let file = dir.join("main.rs");
    std::fs::write(&file, "fn main() {\n    greet(\"Nora Petit\", 2);\n}\n").unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_path(file);
    settle(&mut h);
    h.run();
    {
        let doc = h.state_mut().active_document_mut().unwrap();
        let at = doc.buffer.position_at(1, 17);
        doc.buffer.set_caret(at, false);
    }
    h.run();
    let selected = |h: &Harness<'static, Workbench>| {
        h.state().active_document().unwrap().buffer.selected_text()
    };
    let grow = Modifiers::ALT | Modifiers::SHIFT;
    for expected in ["Petit", "Nora Petit", "\"Nora Petit\"", "\"Nora Petit\", 2"] {
        h.key_press_modifiers(grow, Key::ArrowRight);
        h.run();
        assert_eq!(selected(&h), expected);
    }
    h.key_press_modifiers(grow, Key::ArrowLeft);
    h.run();
    assert_eq!(selected(&h), "\"Nora Petit\"");
    h.key_press_modifiers(grow, Key::ArrowLeft);
    h.key_press_modifiers(grow, Key::ArrowLeft);
    h.key_press_modifiers(grow, Key::ArrowLeft);
    h.run();
    assert_eq!(selected(&h), "");
    assert_eq!(
        h.state().active_document().unwrap().buffer.caret_position(),
        (1, 17)
    );
}

#[test]
fn a_snippet_is_written_from_its_prefix_and_its_places_filled_with_tab() {
    let dir = temp("snippets");
    std::fs::create_dir_all(dir.join(".vscode")).unwrap();
    std::fs::write(
        dir.join(".vscode/team.code-snippets"),
        r#"{ "Hello": { "scope": "rust", "prefix": "hey", "body": "println!(\"Hello ${1:Nora} from $TM_FILENAME_BASE\");$0" } }"#,
    )
    .unwrap();
    let file = dir.join("main.rs");
    std::fs::write(&file, "").unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_folder(dir.clone());
    h.state_mut().open_path(file);
    settle(&mut h);
    h.run();
    let text = |h: &Harness<'static, Workbench>| h.state().active_document().unwrap().buffer.text();
    let selected = |h: &Harness<'static, Workbench>| {
        h.state().active_document().unwrap().buffer.selected_text()
    };
    // `fn` then Tab: the name is selected.
    h.event(Event::Text("fn".into()));
    h.run();
    h.key_press(Key::Tab);
    h.run();
    assert_eq!(text(&h), "fn name() {\n    \n}");
    assert_eq!(selected(&h), "name");
    h.event(Event::Text("greet".into()));
    h.run();
    // Tab: on to the parameters, then the body.
    h.key_press(Key::Tab);
    h.run();
    h.event(Event::Text("who: &str".into()));
    h.run();
    h.key_press(Key::Tab);
    h.run();
    assert_eq!(text(&h), "fn greet(who: &str) {\n    \n}");
    assert_eq!(
        h.state().active_document().unwrap().buffer.caret_position(),
        (1, 4)
    );
    // The snippet of the project, with its variable.
    h.event(Event::Text("hey".into()));
    h.run();
    h.key_press(Key::Tab);
    h.run();
    assert_eq!(selected(&h), "Nora");
    assert!(text(&h).contains("    println!(\"Hello Nora from main\");\n}"));
    // Shift+Tab stays on the first place; Escape leaves; Tab indents again.
    h.key_press_modifiers(Modifiers::SHIFT, Key::Tab);
    h.run();
    assert_eq!(selected(&h), "Nora");
    h.key_press(Key::Escape);
    h.run();
    assert!(
        !h.state()
            .active_document()
            .unwrap()
            .view
            .snippet
            .is_active()
    );
}

#[test]
fn a_place_used_twice_is_typed_once() {
    let dir = temp("snippets-mirror");
    let file = dir.join("app.js");
    std::fs::write(&file, "").unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_path(file);
    settle(&mut h);
    h.run();
    h.event(Event::Text("for".into()));
    h.run();
    h.key_press(Key::Tab);
    h.run();
    h.event(Event::Text("k".into()));
    h.run();
    assert_eq!(
        h.state().active_document().unwrap().buffer.text(),
        "for (let k = 0; k < items.length; k++) {\n    \n}"
    );
    h.key_press(Key::Tab);
    h.run();
    h.event(Event::Text("users".into()));
    h.run();
    assert_eq!(
        h.state().active_document().unwrap().buffer.text(),
        "for (let k = 0; k < users.length; k++) {\n    \n}"
    );
}

#[test]
fn bookmarks_lead_from_file_to_file_and_come_back_with_the_session() {
    let config = temp("bookmarks-config");
    let paths = Paths::under(&config, &config);
    let with_paths = || Options {
        paths: Some(paths.clone()),
        ..Options::default()
    };
    let dir = project();
    std::fs::write(dir.join("src/lib.rs"), "pub fn a() {}\n\npub fn b() {}\n").unwrap();
    std::fs::write(
        dir.join("src/main.rs"),
        "fn main() {\n    one();\n    two();\n}\n",
    )
    .unwrap();
    let main = std::fs::canonicalize(dir.join("src/main.rs")).unwrap();
    let lib = std::fs::canonicalize(dir.join("src/lib.rs")).unwrap();
    let mut h = harness(with_paths(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    let caret_at = |h: &mut Harness<'static, Workbench>, line: usize| {
        let doc = h.state_mut().active_document_mut().unwrap();
        let at = doc.buffer.position_at(line, 0);
        doc.buffer.set_caret(at, false);
    };
    h.state_mut().open_path(main.clone());
    settle(&mut h);
    // Mod+F2 on two lines of main.rs, then one of lib.rs.
    caret_at(&mut h, 1);
    h.key_press_modifiers(Modifiers::COMMAND, Key::F2);
    h.run();
    caret_at(&mut h, 2);
    h.key_press_modifiers(Modifiers::COMMAND, Key::F2);
    h.run();
    h.state_mut().open_path(lib.clone());
    settle(&mut h);
    caret_at(&mut h, 2);
    h.state_mut().run(CommandId::ToggleBookmark);
    h.run();
    let at = |h: &Harness<'static, Workbench>| {
        let d = h.state().active_document().unwrap();
        (d.path.clone().unwrap(), d.buffer.caret_position().0)
    };
    // Shift+F2: past the last one of lib.rs, on to main.rs, round again.
    caret_at(&mut h, 0);
    h.key_press_modifiers(Modifiers::SHIFT, Key::F2);
    h.run();
    assert_eq!(at(&h), (lib.clone(), 2));
    h.key_press_modifiers(Modifiers::SHIFT, Key::F2);
    h.run();
    assert_eq!(at(&h), (main.clone(), 1));
    h.key_press_modifiers(Modifiers::SHIFT, Key::F2);
    h.run();
    assert_eq!(at(&h), (main.clone(), 2));
    // And back.
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::F2);
    h.run();
    assert_eq!(at(&h), (main.clone(), 1));
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::F2);
    h.run();
    assert_eq!(at(&h), (lib.clone(), 2));
    // A line written above: the bookmarks of main.rs follow their lines.
    h.state_mut().open_path(main.clone());
    h.run();
    caret_at(&mut h, 0);
    h.state_mut()
        .active_document_mut()
        .unwrap()
        .buffer
        .insert("// Nora Petit\n");
    h.run();
    h.run();
    assert_eq!(
        h.state().active_document().unwrap().bookmarks.lines(),
        [2, 3]
    );
    // Taking one away, the same way it was put.
    caret_at(&mut h, 3);
    h.key_press_modifiers(Modifiers::COMMAND, Key::F2);
    h.run();
    assert_eq!(h.state().active_document().unwrap().bookmarks.lines(), [2]);
    h.state_mut().run(CommandId::Save);
    settle(&mut h);
    h.state_mut().quit();
    h.run();
    assert!(h.state().is_closing());
    drop(h);

    // The next launch: they are back, where they were.
    let mut h = harness(with_paths(), vec![]);
    settle(&mut h);
    h.run();
    let marks = |h: &Harness<'static, Workbench>, path: &PathBuf| {
        h.state()
            .documents()
            .iter()
            .find(|d| d.path.as_ref() == Some(path))
            .map(|d| d.bookmarks.lines())
    };
    assert_eq!(marks(&h, &main), Some(vec![2]));
    assert_eq!(marks(&h, &lib), Some(vec![2]));
    h.state_mut().run(CommandId::ClearBookmarks);
    h.run();
    assert_eq!(marks(&h, &main), Some(vec![]));
    assert_eq!(marks(&h, &lib), Some(vec![]));
}

#[test]
fn lines_are_inserted_copied_and_commented_from_the_keyboard() {
    let dir = temp("line-keys");
    let file = dir.join("main.rs");
    std::fs::write(&file, "fn main() {\n    go(a);\n}\n").unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_path(file);
    settle(&mut h);
    h.run();
    let caret_at = |h: &mut Harness<'static, Workbench>, line: usize, column: usize| {
        let doc = h.state_mut().active_document_mut().unwrap();
        let at = doc.buffer.position_at(line, column);
        doc.buffer.set_caret(at, false);
    };
    let text = |h: &Harness<'static, Workbench>| h.state().active_document().unwrap().buffer.text();
    // Mod+Enter in the middle of a line: a new line below, indented.
    caret_at(&mut h, 1, 6);
    h.key_press_modifiers(Modifiers::COMMAND, Key::Enter);
    h.run();
    h.event(Event::Text("x".into()));
    h.run();
    assert_eq!(text(&h), "fn main() {\n    go(a);\n    x\n}\n");
    // Mod+Shift+Enter: above.
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::Enter);
    h.run();
    h.event(Event::Text("w".into()));
    h.run();
    assert_eq!(text(&h), "fn main() {\n    go(a);\n    w\n    x\n}\n");
    // Alt+Shift+Down: the line copied below.
    h.key_press_modifiers(Modifiers::ALT | Modifiers::SHIFT, Key::ArrowDown);
    h.run();
    assert_eq!(
        text(&h),
        "fn main() {\n    go(a);\n    w\n    w\n    x\n}\n"
    );
    // Alt+Shift+A: the line in a block comment, and out again.
    caret_at(&mut h, 1, 5);
    h.key_press_modifiers(Modifiers::ALT | Modifiers::SHIFT, Key::A);
    h.run();
    assert!(text(&h).contains("    /* go(a); */\n"), "{}", text(&h));
    h.key_press_modifiers(Modifiers::ALT | Modifiers::SHIFT, Key::A);
    h.run();
    assert!(text(&h).contains("\n    go(a);\n"));
    // Mod+Shift+\: from a bracket to the one that matches it.
    caret_at(&mut h, 0, 10);
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::Backslash);
    h.run();
    assert_eq!(
        h.state().active_document().unwrap().buffer.caret_position(),
        (5, 1)
    );
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::Backslash);
    h.run();
    assert_eq!(
        h.state().active_document().unwrap().buffer.caret_position(),
        (0, 10)
    );
    // Title case, from the palette's command.
    caret_at(&mut h, 1, 5);
    h.state_mut().run(CommandId::TitleCase);
    h.run();
    assert!(text(&h).contains("\n    Go(a);\n"));
}

#[test]
fn a_path_in_the_code_leads_to_its_file_and_line() {
    let dir = project();
    std::fs::create_dir_all(dir.join("docs")).unwrap();
    std::fs::write(
        dir.join("docs/notes.md"),
        "# Notes\n\nNora Petit wrote this.\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("src/main.rs"),
        "// See docs/notes.md:3:6 and https://example.com/a.\nfn main() {}\n",
    )
    .unwrap();
    let main = std::fs::canonicalize(dir.join("src/main.rs")).unwrap();
    let notes = std::fs::canonicalize(dir.join("docs/notes.md")).unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().open_path(main.clone());
    settle(&mut h);
    let caret_at = |h: &mut Harness<'static, Workbench>, line: usize, column: usize| {
        let doc = h.state_mut().active_document_mut().unwrap();
        let at = doc.buffer.position_at(line, column);
        doc.buffer.set_caret(at, false);
    };
    // Not on a link: nothing opens.
    caret_at(&mut h, 1, 3);
    h.state_mut().run(CommandId::OpenLink);
    settle(&mut h);
    assert_eq!(
        h.state().active_document().unwrap().path.as_deref(),
        Some(main.as_path())
    );
    // On the path, found from the root of the project: line 3, column 6.
    caret_at(&mut h, 0, 12);
    h.state_mut().run(CommandId::OpenLink);
    settle(&mut h);
    let doc = h.state().active_document().unwrap();
    assert_eq!(doc.path.as_deref(), Some(notes.as_path()));
    assert_eq!(doc.buffer.caret_position(), (2, 5));
}

#[test]
fn word_wrap_cuts_the_long_lines_to_the_editor() {
    let dir = project();
    let long = "Nora Petit wrote the first lines of the guide. ".repeat(12);
    std::fs::write(
        dir.join("src/main.rs"),
        format!("// {long}\nfn main() {{}}\n"),
    )
    .unwrap();
    let main = std::fs::canonicalize(dir.join("src/main.rs")).unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().open_path(main);
    settle(&mut h);
    // Off by default: the long line is one row.
    assert!(!h.state().settings().editor.word_wrap);
    let doc = h.state().active_document().unwrap();
    assert_eq!(doc.view.wrap.columns(), None);
    // Alt+Z: the line goes on over several rows, as wide as the editor.
    h.state_mut().run(CommandId::ToggleWordWrap);
    settle(&mut h);
    assert!(h.state().settings().editor.word_wrap);
    let doc = h.state().active_document().unwrap();
    let cols = doc.view.wrap.columns().expect("the lines are cut");
    assert!(cols >= vyron_ui::wrap::MIN_COLUMNS && cols < long.len());
    assert!(doc.view.wrap.extra(0) >= 1);
    assert_eq!(doc.view.wrap.extra(1), 0);
    // And back.
    h.state_mut().run(CommandId::ToggleWordWrap);
    settle(&mut h);
    assert!(!h.state().settings().editor.word_wrap);
    assert_eq!(
        h.state().active_document().unwrap().view.wrap.columns(),
        None
    );
}

#[test]
fn names_change_case_and_indentation_turns_into_tabs() {
    let dir = project();
    std::fs::write(
        dir.join("src/main.rs"),
        "fn main() {\n    let total_price = 1;\n}\n",
    )
    .unwrap();
    let main = std::fs::canonicalize(dir.join("src/main.rs")).unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().open_path(main);
    settle(&mut h);
    let doc = h.state_mut().active_document_mut().unwrap();
    let at = doc.buffer.position_at(1, 10);
    doc.buffer.set_caret(at, false);
    h.state_mut().run(CommandId::CamelCase);
    settle(&mut h);
    assert_eq!(
        h.state().active_document().unwrap().buffer.text(),
        "fn main() {\n    let totalPrice = 1;\n}\n"
    );
    h.state_mut().run(CommandId::IndentWithTabs);
    settle(&mut h);
    let doc = h.state().active_document().unwrap();
    assert_eq!(doc.buffer.text(), "fn main() {\n\tlet totalPrice = 1;\n}\n");
    assert!(!doc.buffer.indent.insert_spaces);
}

#[test]
fn columns_line_ends_and_numbers_from_the_keyboard() {
    let mut h = harness(Options::default(), vec![]);
    h.get_by_label("New File").click();
    h.run();
    let doc = h.state_mut().active_document_mut().unwrap();
    doc.buffer.insert("let a = 1;\nlet b = 2;\nlet c = 3;");
    let at = doc.buffer.position_at(0, 8);
    doc.buffer.set_caret(at, false);
    // Two lines down, one column right: the three numbers.
    let all = Modifiers::COMMAND | Modifiers::SHIFT | Modifiers::ALT;
    h.key_press_modifiers(all, Key::ArrowDown);
    h.key_press_modifiers(all, Key::ArrowDown);
    h.key_press_modifiers(all, Key::ArrowRight);
    h.run();
    let doc = h.state().active_document().unwrap();
    assert_eq!(doc.buffer.caret_count(), 3);
    assert_eq!(doc.buffer.selected_text(), "3");
    // Ten times up, once down, at the three carets.
    for _ in 0..10 {
        h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::Equals);
    }
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::Minus);
    h.run();
    assert_eq!(
        h.state().active_document().unwrap().buffer.text(),
        "let a = 10;\nlet b = 11;\nlet c = 12;"
    );
    // The whole text, then a caret at the end of each line.
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.key_press_modifiers(Modifiers::SHIFT | Modifiers::ALT, Key::I);
    h.run();
    h.event(Event::Text(" // n".into()));
    h.run();
    assert_eq!(
        h.state().active_document().unwrap().buffer.text(),
        "let a = 10; // n\nlet b = 11; // n\nlet c = 12; // n"
    );
}

#[test]
fn an_older_copy_is_pasted_from_the_history() {
    let mut h = harness(Options::default(), vec![]);
    h.get_by_label("New File").click();
    h.run();
    let doc = h.state_mut().active_document_mut().unwrap();
    doc.buffer.insert("alpha beta");
    doc.buffer.select(0, 5);
    h.event(Event::Copy);
    h.run();
    let doc = h.state_mut().active_document_mut().unwrap();
    doc.buffer.select(6, 10);
    h.event(Event::Cut);
    h.run();
    let firsts: Vec<String> = h.state().clipboard.items().cloned().collect();
    assert_eq!(firsts, ["beta", "alpha"]);
    // The list, then the second copy: "alpha", pasted at the caret.
    h.key_press_modifiers(
        Modifiers::COMMAND | Modifiers::SHIFT | Modifiers::ALT,
        Key::V,
    );
    h.run();
    assert!(h.state().palette_is_open());
    assert!(h.get_all_by_label_contains("alpha").count() >= 1);
    h.key_press(Key::ArrowDown);
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(
        h.state().active_document().unwrap().buffer.text(),
        "alpha alpha"
    );
    // Used again, it goes back on top.
    assert_eq!(h.state().clipboard.items().next().unwrap(), "alpha");
}

#[test]
fn a_keyboard_macro_is_recorded_then_played_again() {
    let mut h = harness(Options::default(), vec![]);
    h.get_by_label("New File").click();
    h.run();
    let doc = h.state_mut().active_document_mut().unwrap();
    doc.buffer.insert("one\ntwo\nthree");
    doc.buffer.set_caret(0, false);
    let macro_keys = Modifiers::COMMAND | Modifiers::SHIFT | Modifiers::ALT;
    h.key_press_modifiers(macro_keys, Key::R);
    h.run();
    assert!(h.state().macros.is_recording());
    // At the end of the line, a `;`, then down to the next line.
    h.key_press(Key::End);
    h.event(Event::Text(";".into()));
    h.key_press(Key::ArrowDown);
    h.run();
    h.key_press_modifiers(macro_keys, Key::R);
    h.run();
    assert!(!h.state().macros.is_recording());
    assert_eq!(h.state().macros.keys(), 2);
    assert_eq!(
        h.state().active_document().unwrap().buffer.text(),
        "one;\ntwo\nthree"
    );
    // Twice: the two lines left.
    for _ in 0..2 {
        h.key_press_modifiers(macro_keys, Key::P);
        h.run();
        for _ in 0..4 {
            h.run();
        }
    }
    assert!(!h.state().macros.is_playing());
    assert_eq!(
        h.state().active_document().unwrap().buffer.text(),
        "one;\ntwo;\nthree;"
    );
}

#[test]
fn a_language_without_its_server_offers_to_install_it() {
    // Nobody has a Lua server in the test machines.
    if vyron_lsp::servers::which("lua-language-server").is_some() {
        return;
    }
    let dir = project();
    std::fs::write(dir.join("init.lua"), "local name = \"Nora\"\nprint(name)\n").unwrap();
    let file = std::fs::canonicalize(dir.join("init.lua")).unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().open_path(file);
    settle(&mut h);
    h.get_by_label_contains("No language server for Lua: with Lua Language Server");
    h.get_by_label("How?");
    h.get_by_label("Later").click();
    settle(&mut h);
    assert_eq!(
        h.query_all_by_label_contains("No language server for Lua")
            .count(),
        0
    );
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
    // The file itself is not touched.
    assert_eq!(
        std::fs::read_to_string(dir.join("a.txt")).unwrap(),
        "one\ntwo\nthree\n"
    );
}

#[test]
fn a_notebook_shows_its_cells_runs_them_and_saves() {
    let dir = temp("notebook");
    let path = dir.join("sales.ipynb");
    std::fs::write(
        &path,
        r##"{
 "cells": [
  {"cell_type": "markdown", "id": "a", "metadata": {}, "source": ["# Sales of Nora"]},
  {"cell_type": "code", "id": "b", "metadata": {}, "execution_count": null,
   "outputs": [], "source": ["print(6 * 7)"]}
 ],
 "metadata": {"kernelspec": {"name": "python3", "display_name": "Python 3", "language": "python"}},
 "nbformat": 4,
 "nbformat_minor": 5
}
"##,
    )
    .unwrap();
    let mut h = harness(Options::default(), Vec::new());
    h.state_mut()
        .open_path(std::fs::canonicalize(&path).unwrap());
    settle(&mut h);
    // The cells, not the JSON: the title is drawn, the toolbar is there.
    assert!(h.query_by_label_contains("Sales of Nora").is_some());
    assert!(h.query_by_label_contains("Run All").is_some());
    // A text cell more, after the selected one, then saved: the file is
    // still a notebook.
    h.get_by_label(&format!("{}  Text", vyron_ui::icons::ADD))
        .click();
    settle(&mut h);
    h.state_mut().run(CommandId::Save);
    settle(&mut h);
    let saved: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let cells = saved["cells"].as_array().unwrap();
    assert_eq!(cells.len(), 3);
    assert_eq!(cells[1]["cell_type"], "markdown");
    assert_eq!(cells[2]["source"][0], "print(6 * 7)");
    assert_eq!(saved["nbformat"], 4);
    assert_eq!(saved["metadata"]["kernelspec"]["name"], "python3");

    // With a Python on this machine, the code runs and its output is kept.
    let python = ["python3", "python"].into_iter().any(|p| {
        std::process::Command::new(p)
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success())
    });
    if !python {
        return;
    }
    // "42" may already be on screen elsewhere (a path, a time): the output
    // is one more.
    let fours =
        |h: &egui_kittest::Harness<'_, Workbench>| h.query_all_by_label_contains("42").count();
    let before = fours(&h);
    h.get_by_label_contains("Run All").click();
    let start = std::time::Instant::now();
    while start.elapsed() < std::time::Duration::from_secs(30)
        && (fours(&h) <= before || h.query_by_label("[1]").is_none())
    {
        std::thread::sleep(std::time::Duration::from_millis(50));
        // A step, not a run: the spinner turns while Python works.
        h.step();
    }
    assert!(fours(&h) > before, "the cell ran");
    h.state_mut().run(CommandId::Save);
    settle(&mut h);
    let saved: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let code = &saved["cells"][2];
    assert_eq!(code["execution_count"], 1);
    assert_eq!(code["outputs"][0]["output_type"], "stream");
    assert_eq!(code["outputs"][0]["text"][0], "42\n");
}

#[test]
fn the_live_preview_serves_the_page_as_it_is_typed() {
    let dir = temp("live-preview");
    let page = dir.join("index.html");
    std::fs::write(&page, "<html><body><h1>Nora</h1>\n</body></html>\n").unwrap();
    let mut h = harness(Options::default(), Vec::new());
    h.state_mut()
        .open_path(std::fs::canonicalize(&page).unwrap());
    settle(&mut h);
    h.state_mut().run(CommandId::LivePreview);
    settle(&mut h);
    let said = h.state().message().unwrap().text.clone();
    let url = said
        .split_whitespace()
        .find(|w| w.starts_with("http://127.0.0.1:"))
        .unwrap_or_else(|| panic!("{said}"))
        .to_owned();
    let get = |url: &str| -> String {
        use std::io::{Read, Write};
        let rest = url.trim_start_matches("http://");
        let (host, path) = rest.split_once('/').unwrap();
        let mut s = std::net::TcpStream::connect(host).unwrap();
        write!(
            s,
            "GET /{path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n"
        )
        .unwrap();
        let mut text = String::new();
        s.read_to_string(&mut text).unwrap();
        text
    };
    let first = get(&url);
    assert!(first.contains("<h1>Nora</h1>"), "{first}");
    assert!(
        first.contains("/__vyron/live"),
        "the page listens for changes"
    );
    // Typed, not saved: the page has it.
    h.key_press_modifiers(Modifiers::COMMAND, Key::End);
    h.event(Event::Text("<p>Petit</p>".into()));
    let start = std::time::Instant::now();
    while !get(&url).contains("<p>Petit</p>") {
        assert!(start.elapsed().as_secs() < 10, "the page follows the text");
        std::thread::sleep(std::time::Duration::from_millis(20));
        h.step();
    }
    assert!(!std::fs::read_to_string(&page).unwrap().contains("Petit"));
    h.state_mut().run(CommandId::StopLivePreview);
    settle(&mut h);
    let said = h.state().message().unwrap().text.clone();
    assert!(said.contains("stopped"), "{said}");
}

#[test]
fn a_file_is_compared_with_the_disk_the_copy_and_another_file() {
    let dir = temp("compare");
    std::fs::write(dir.join("a.txt"), "one\ntwo\nthree\n").unwrap();
    std::fs::write(dir.join("b.txt"), "one\n2\nthree\nfour\n").unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_folder(dir.clone());
    settle(&mut h);
    h.state_mut().open_path(dir.join("a.txt"));
    settle(&mut h);

    // Nothing changed yet: both sides are the same.
    h.state_mut().run(CommandId::CompareWithSaved);
    h.run();
    h.get_by_label_contains("Both are the same.");
    assert_eq!(h.state().compare.left_name, "a.txt (saved)");
    // Edited, the window follows the document.
    let doc = h.state_mut().active_document_mut().unwrap();
    doc.buffer.select(4, 7);
    doc.buffer.insert("TWO");
    h.run();
    assert_eq!(h.state().compare.counts, (1, 1));
    h.get_by_label("+1");
    h.get_by_role_and_label(Role::Button, "Close").click();
    h.run();
    assert!(!h.state().compare.open);

    // With another file, chosen in the palette.
    h.state_mut().run(CommandId::CompareWithFile);
    h.run();
    assert!(h.state().palette_is_open());
    h.event(Event::Text("b.txt".into()));
    settle(&mut h);
    h.key_press(Key::Enter);
    h.run();
    assert!(h.state().compare.open);
    assert_eq!(h.state().compare.right_name, "b.txt");
    // The open document is compared as it is, not as saved.
    assert_eq!(h.state().compare.counts, (2, 1));
    h.get_by_role_and_label(Role::Button, "Swap").click();
    h.run();
    assert_eq!(h.state().compare.left_name, "b.txt");
    assert_eq!(h.state().compare.counts, (1, 2));
    h.get_by_role_and_label(Role::Button, "Close").click();
    h.run();

    // With the last copy.
    h.state_mut().clipboard.push("one\nTWO\nthree\n");
    h.state_mut().run(CommandId::CompareWithClipboard);
    h.run();
    assert_eq!(h.state().compare.left_name, "Last copy");
    h.get_by_label_contains("Both are the same.");
    h.get_by_role_and_label(Role::Button, "Close").click();
    h.run();

    // Two files chosen in the explorer, one after the other.
    h.state_mut().compare_pick(dir.join("b.txt"));
    h.run();
    h.get_by_label_contains("b.txt is chosen");
    h.state_mut().compare_pick(dir.join("a.txt"));
    h.run();
    assert_eq!(h.state().compare.left_name, "b.txt");
    assert_eq!(h.state().compare.right_name, "a.txt");
    assert!(h.state().compare.picked.is_none());
}

#[test]
fn a_picture_opens_in_the_image_viewer() {
    let dir = temp("image");
    let mut picture = image::RgbaImage::new(4, 3);
    picture.put_pixel(1, 1, image::Rgba([200, 10, 10, 255]));
    picture.save(dir.join("a.png")).unwrap();
    image::RgbaImage::new(7, 5).save(dir.join("b.png")).unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_folder(dir.clone());
    settle(&mut h);
    h.state_mut().open_path(dir.join("a.png"));
    settle(&mut h);

    // Not a tab: the viewer, with what the picture is.
    assert!(h.state().active_document().is_none());
    assert!(h.state().image.is_open());
    h.get_by_label("4 × 3");
    h.get_by_label_contains("a.png  ·  1 / 2");
    let d = h.state().image.image.as_ref().unwrap();
    assert_eq!(d.pixel(1, 1), Some([200, 10, 10, 255]));

    // The next picture of the folder, and back with the arrow.
    h.get_by_label("Next Picture (→)").click();
    settle(&mut h);
    h.get_by_label("7 × 5");
    h.key_press(Key::ArrowLeft);
    settle(&mut h);
    h.get_by_label("4 × 3");

    // At actual size, then fitted again.
    h.get_by_role_and_label(Role::Button, "1:1").click();
    h.run();
    assert_eq!(h.state().image.zoom, Some(1.0));
    h.get_by_role_and_label(Role::Button, "Fit").click();
    h.run();
    assert_eq!(h.state().image.zoom, None);

    h.get_by_role_and_label(Role::Button, "Close").click();
    h.run();
    assert!(!h.state().image.is_open());
}

#[test]
fn a_binary_file_is_shown_byte_by_byte() {
    let dir = temp("hex");
    let mut data = vec![0u8; 4096];
    data[..4].copy_from_slice(b"\x7fELF");
    data[0x1F0..0x1F4].copy_from_slice(&[0xDE, 0xAD, 0xBE, 0xEF]);
    data[0x300..0x305].copy_from_slice(b"hello");
    std::fs::write(dir.join("program.bin"), &data).unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_folder(dir.clone());
    settle(&mut h);
    h.state_mut().open_path(dir.join("program.bin"));
    settle(&mut h);
    assert!(h.state().hex.is_open());
    h.get_by_label_contains("4096 bytes");
    h.get_by_label_contains("00000000  7F 45 4C 46");
    h.get_by_label_contains("Click a byte");

    // To an offset typed in hex.
    h.state_mut().hex.goto = "0x1F0".into();
    h.get_all_by_role(Role::TextInput).next().unwrap().click();
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(h.state().hex.selected, Some(0x1F0));
    h.get_by_label("0x1F0  (496)");
    h.get_by_label("3735928559");

    // Bytes then text are found after the byte chosen.
    h.state_mut().hex.selected = Some(0);
    h.state_mut().hex.query = "DE AD BE EF".into();
    h.get_by_role_and_label(Role::Button, "Next").click();
    settle(&mut h);
    assert_eq!(h.state().hex.selected, Some(0x1F0));
    h.get_by_label("Found at 0x1F0");
    h.state_mut().hex.query = "hello".into();
    h.get_by_role_and_label(Role::Button, "Next").click();
    settle(&mut h);
    assert_eq!(h.state().hex.selected, Some(0x300));
    h.state_mut().hex.query = "nowhere".into();
    h.get_by_role_and_label(Role::Button, "Next").click();
    settle(&mut h);
    h.get_by_label("Not found in the file.");
    // The arrows move the byte chosen.
    h.key_press(Key::ArrowDown);
    h.run();
    assert_eq!(h.state().hex.selected, Some(0x310));

    // A text file can be opened in it too.
    std::fs::write(dir.join("notes.txt"), "abc").unwrap();
    h.get_by_role_and_label(Role::Button, "Close").click();
    h.run();
    h.state_mut().open_path(dir.join("notes.txt"));
    settle(&mut h);
    h.state_mut().run(CommandId::OpenInHexViewer);
    h.run();
    h.get_by_label_contains("3 bytes");
}

#[test]
fn markdown_is_written_with_its_bar() {
    let dir = temp("markdown");
    std::fs::write(dir.join("notes.md"), "# Notes\n\nbuy milk\n").unwrap();
    std::fs::write(dir.join("main.rs"), "fn main() {}\n").unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_folder(dir.clone());
    settle(&mut h);
    h.state_mut().open_path(dir.join("main.rs"));
    settle(&mut h);
    // Not for code.
    assert!(h.query_by_label("Markdown: Bold").is_none());
    h.state_mut().open_path(dir.join("notes.md"));
    settle(&mut h);
    let text = |h: &Harness<'static, Workbench>| h.state().active_document().unwrap().buffer.text();

    // The word at the caret in bold, then a list.
    let doc = h.state_mut().active_document_mut().unwrap();
    let at = doc.buffer.position_at(2, 5);
    doc.buffer.set_caret(at, false);
    h.get_by_label("Markdown: Bold").click();
    h.run();
    assert_eq!(text(&h), "# Notes\n\nbuy **milk**\n");
    h.get_by_label("Markdown: Bulleted List").click();
    h.run();
    assert_eq!(text(&h), "# Notes\n\n- buy **milk**\n");

    // Enter goes on with the list; on an empty item, it ends it.
    let doc = h.state_mut().active_document_mut().unwrap();
    let at = doc.buffer.position_at(2, 14);
    doc.buffer.set_caret(at, false);
    h.key_press(Key::Enter);
    h.event(Event::Text("eggs".into()));
    h.key_press(Key::Enter);
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(text(&h), "# Notes\n\n- buy **milk**\n- eggs\n\n");

    // An address pasted over words makes a link.
    h.event(Event::Text("see the shop".into()));
    h.run();
    let doc = h.state_mut().active_document_mut().unwrap();
    let end = doc.buffer.text().chars().count();
    doc.buffer.select(end - 5, end - 1);
    h.event(Event::Paste("https://example.com".into()));
    h.run();
    assert!(text(&h).ends_with("see the [shop](https://example.com)\n"));

    // A table laid out, and a table of contents.
    let doc = h.state_mut().active_document_mut().unwrap();
    doc.buffer
        .set_text("# Notes\n\n## Food\n\n|a|bb|\n|-|-|\n|ccc|d|\n");
    let at = doc.buffer.position_at(4, 1);
    doc.buffer.set_caret(at, false);
    h.state_mut().run(CommandId::MarkdownTable);
    h.run();
    assert!(text(&h).contains("| a   | bb  |\n| --- | --- |\n| ccc | d   |"));
    let doc = h.state_mut().active_document_mut().unwrap();
    let at = doc.buffer.position_at(2, 0);
    doc.buffer.set_caret(at, false);
    h.get_by_label("Markdown: Table of Contents").click();
    h.run();
    assert!(text(&h).contains("<!-- toc -->\n\n- [Food](#food)\n\n<!-- /toc -->\n\n## Food"));

    // Off in the preferences.
    h.state_mut()
        .change_settings(|s| s.editor.markdown_toolbar = false);
    h.run();
    assert!(h.query_by_label("Markdown: Bold").is_none());
}

#[test]
fn files_keep_their_encoding_and_change_it_on_demand() {
    let dir = temp("encodings");
    let latin = b"Le caf\xE9 est pr\xEAt, la for\xEAt \xE9t\xE9 comme l'\xE9l\xE8ve.\r\n";
    std::fs::write(dir.join("latin.txt"), latin).unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_folder(dir.clone());
    settle(&mut h);
    h.state_mut().open_path(dir.join("latin.txt"));
    settle(&mut h);
    let text = |h: &Harness<'static, Workbench>| h.state().active_document().unwrap().buffer.text();
    // Guessed, shown, and written back the way it was.
    assert!(text(&h).starts_with("Le café est prêt"));
    h.get_by_label("Windows-1252");
    h.get_by_label("CRLF");
    let doc = h.state_mut().active_document_mut().unwrap();
    let at = doc.buffer.position_at(0, 2);
    doc.buffer.set_caret(at, false);
    h.run();
    h.event(Event::Text(" bon".into()));
    h.run();
    assert!(text(&h).starts_with("Le bon café"), "{}", text(&h));
    h.state_mut().run(CommandId::Save);
    settle(&mut h);
    let saved = std::fs::read(dir.join("latin.txt")).unwrap();
    assert!(saved.starts_with(b"Le bon caf\xE9"), "{saved:?}");
    assert!(saved.ends_with(b"\xE9l\xE8ve.\r\n"));

    // A character the encoding cannot write: nothing is saved.
    h.event(Event::Text("😀".into()));
    h.state_mut().run(CommandId::Save);
    settle(&mut h);
    assert_eq!(std::fs::read(dir.join("latin.txt")).unwrap(), saved);
    assert!(h.state().active_document().unwrap().is_dirty());
    // Saved in UTF-8 instead, from the status bar.
    h.get_by_label("Windows-1252").click();
    h.run();
    h.get_by_label("Save with Encoding").click();
    settle(&mut h);
    h.get_by_label("UTF-8").click();
    settle(&mut h);
    let utf8 = std::fs::read_to_string(dir.join("latin.txt")).unwrap();
    assert!(utf8.starts_with("Le bon😀 café"), "{utf8}");
    assert!(!h.state().active_document().unwrap().is_dirty());

    // Read again as something else, then line endings changed.
    h.get_by_label("UTF-8").click();
    h.run();
    h.get_by_label("Reopen with Encoding").click();
    settle(&mut h);
    // Every encoding listed, the older ones too.
    h.get_by_label("Windows-1252").click();
    settle(&mut h);
    assert!(text(&h).starts_with("Le bonðŸ˜€ cafÃ©"), "{}", text(&h));
    h.get_by_label("CRLF").click();
    h.run();
    h.get_by_label("LF").click();
    settle(&mut h);
    assert!(h.state().active_document().unwrap().is_dirty());
    h.state_mut().run(CommandId::ReopenWithEncoding);
    settle(&mut h);
    h.get_by_label("UTF-8").click();
    settle(&mut h);
    // Refused: the change of line endings would be lost.
    assert!(text(&h).starts_with("Le bonð"));
    h.state_mut().run(CommandId::Save);
    settle(&mut h);
    let bytes = std::fs::read(dir.join("latin.txt")).unwrap();
    assert!(!bytes.contains(&b'\r'));
}

#[test]
fn pictures_go_into_markdown() {
    let dir = temp("md-pictures");
    std::fs::write(dir.join("notes.md"), "# Notes\n\n").unwrap();
    std::fs::write(dir.join("shot.png"), b"not read here").unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_folder(dir.clone());
    settle(&mut h);
    h.state_mut().open_path(dir.join("notes.md"));
    settle(&mut h);
    let text = |h: &Harness<'static, Workbench>| h.state().active_document().unwrap().buffer.text();
    let doc = h.state_mut().active_document_mut().unwrap();
    let end = doc.buffer.text().chars().count();
    doc.buffer.set_caret(end, false);
    h.run();
    // A picture pasted: saved beside the document, a link at the caret.
    let image = egui::ColorImage::new([4, 3], vec![egui::Color32::BLUE; 12]);
    h.event(Event::PasteImage(std::sync::Arc::new(image)));
    h.run();
    settle(&mut h);
    assert_eq!(text(&h), "# Notes\n\n![](images/notes-1.png)");
    let saved = image::open(dir.join("images/notes-1.png")).unwrap();
    assert_eq!((saved.width(), saved.height()), (4, 3));
    assert_eq!(
        h.state().message().unwrap().text,
        "Picture saved: images/notes-1.png."
    );

    // A picture dropped: a link to where it is.
    #[derive(Debug)]
    struct Dropped(std::path::PathBuf);
    impl egui::DroppedFile for Dropped {
        fn path(&self) -> &std::path::Path {
            &self.0
        }
        fn bytes(&self) -> Result<Vec<u8>, String> {
            std::fs::read(&self.0).map_err(|e| e.to_string())
        }
    }
    h.input_mut()
        .dropped_files
        .push(std::sync::Arc::new(Dropped(dir.join("shot.png"))));
    h.run();
    settle(&mut h);
    assert!(
        text(&h).ends_with("![](images/notes-1.png)![shot](shot.png)"),
        "{}",
        text(&h)
    );
    assert_eq!(h.state().documents().len(), 1, "not opened");
}

#[test]
fn open_recent_brings_back_a_folder_by_its_name() {
    let first = temp("recent-alpha");
    let second = temp("recent-beta");
    std::fs::create_dir_all(&first).unwrap();
    std::fs::create_dir_all(&second).unwrap();
    let mut h = harness(Options::default(), vec![Some(first.clone()), Some(second)]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    assert!(h.state().recent_folders().contains(&first));
    h.state_mut().run(CommandId::OpenRecent);
    h.run();
    assert!(h.state().palette_is_open());
    h.event(Event::Text("alpha".into()));
    h.run();
    h.key_press(Key::Enter);
    settle(&mut h);
    assert!(!h.state().palette_is_open());
    let tree = h.state().tree().expect("a project");
    assert_eq!(tree.root(), first.as_path());
}

#[test]
fn editorconfig_sets_the_indentation_and_tidies_the_save() {
    let dir = temp("editorconfig");
    std::fs::write(
        dir.join(".editorconfig"),
        "root = true\n[*]\nindent_style = tab\ntab_width = 8\nend_of_line = crlf\ntrim_trailing_whitespace = true\ninsert_final_newline = true\n[*.md]\nindent_style = space\nindent_size = 3\n",
    )
    .unwrap();
    // Indented with four spaces: the file alone would say spaces.
    let code = dir.join("main.c");
    std::fs::write(&code, "int main() {\n    return 0;\n}").unwrap();
    let notes = dir.join("notes.md");
    std::fs::write(&notes, "# Notes\n").unwrap();
    let mut h = harness(Options::default(), vec![]);

    h.state_mut().open_path(notes.clone());
    settle(&mut h);
    let indent = h.state().active_document().unwrap().buffer.indent;
    assert!(indent.insert_spaces);
    assert_eq!(indent.tab_size, 3);

    h.state_mut().open_path(code.clone());
    settle(&mut h);
    let doc = h.state().active_document().unwrap();
    assert!(!doc.buffer.indent.insert_spaces, "the file asks for tabs");
    assert_eq!(doc.buffer.indent.tab_size, 8);
    assert!(doc.indent_from_editorconfig);
    h.event(Event::Text("x  ".into()));
    h.run();
    h.state_mut().run(CommandId::Save);
    settle(&mut h);
    assert_eq!(
        std::fs::read_to_string(&code).unwrap(),
        "x  int main() {\r\n    return 0;\r\n}\r\n",
        "CRLF and a final line break; the spaces inside the line stay"
    );

    // Turned off: the preferences and the file speak again.
    h.state_mut()
        .change_settings(|s| s.files.editorconfig = false);
    h.run();
    let doc = h.state().active_document().unwrap();
    assert!(doc.buffer.indent.insert_spaces);
    assert!(!doc.indent_from_editorconfig);
}

#[test]
fn one_click_opens_a_preview_tab_that_the_next_takes_over() {
    let dir = temp("preview");
    for name in ["a.txt", "b.txt", "c.txt"] {
        std::fs::write(dir.join(name), format!("{name}\n")).unwrap();
    }
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    let titles = |h: &Harness<'static, Workbench>| -> Vec<(String, bool)> {
        h.state()
            .documents()
            .iter()
            .map(|d| (d.title(), d.preview))
            .collect()
    };

    h.get_by_label("a.txt").click();
    settle(&mut h);
    assert_eq!(titles(&h), [("a.txt".to_owned(), true)]);
    h.get_by_label("b.txt").click();
    settle(&mut h);
    assert_eq!(titles(&h), [("b.txt".to_owned(), true)], "takes its place");

    // An edit keeps it.
    h.event(Event::Text("x".into()));
    h.run();
    h.get_by_label("c.txt").click();
    settle(&mut h);
    assert_eq!(
        titles(&h),
        [("b.txt".to_owned(), false), ("c.txt".to_owned(), true)]
    );
    // Asked for in earnest (the palette, a search…): kept as well.
    h.state_mut().open_path(dir.join("c.txt"));
    settle(&mut h);
    assert_eq!(
        titles(&h),
        [("b.txt".to_owned(), false), ("c.txt".to_owned(), false)]
    );
    h.state_mut().open_path_preview(dir.join("a.txt"));
    settle(&mut h);
    assert_eq!(h.state().documents().len(), 3);
    // A double click while the first click still opens it.
    std::fs::write(dir.join("e.txt"), "e\n").unwrap();
    h.state_mut().open_path_preview(dir.join("e.txt"));
    h.state_mut().open_path_kept(dir.join("e.txt"));
    settle(&mut h);
    let e = h.state().documents().iter().find(|d| d.title() == "e.txt");
    assert!(e.is_some_and(|d| !d.preview));

    // Turned off: one click opens for good.
    h.state_mut()
        .change_settings(|s| s.explorer.preview_tabs = false);
    let d = dir.join("d.txt");
    std::fs::write(&d, "d\n").unwrap();
    h.state_mut().open_path_preview(d);
    settle(&mut h);
    assert!(
        h.state()
            .documents()
            .iter()
            .all(|d| d.title() != "d.txt" || !d.preview)
    );
    h.state_mut().answer(Answer::DontSave);
}

#[test]
fn a_part_of_the_breadcrumbs_lists_its_folder() {
    let dir = temp("crumbs");
    std::fs::create_dir_all(dir.join("src/ui")).unwrap();
    std::fs::write(dir.join("src/main.rs"), "fn main() {}\n").unwrap();
    std::fs::write(dir.join("src/ui/view.rs"), "// view\n").unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().open_path(dir.join("src/main.rs"));
    settle(&mut h);

    h.get_by_role_and_label(Role::Link, "main.rs").click();
    h.run();
    let menu = h.state().crumb_menu.clone().expect("the list is open");
    assert_eq!(menu.folder, std::fs::canonicalize(dir.join("src")).unwrap());
    assert_eq!(menu.current.as_deref(), Some("main.rs"));
    assert_eq!(menu.entries[0].name, "ui", "folders first");

    h.get_by_role_and_label(Role::MenuItem, "ui").click();
    h.run();
    h.get_by_role_and_label(Role::MenuItem, "view.rs").click();
    settle(&mut h);
    assert!(h.state().crumb_menu.is_none());
    assert_eq!(h.state().active_document().unwrap().title(), "view.rs");
}

#[test]
fn the_explorer_copies_cuts_pastes_and_duplicates() {
    let dir = std::fs::canonicalize(temp("clip")).unwrap();
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::create_dir_all(dir.join("docs")).unwrap();
    std::fs::write(dir.join("notes.md"), "# Notes\n").unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    let menu = |h: &mut Harness<'static, Workbench>, row: &str, item: &str| {
        h.get_by_role_and_label(Role::Button, row).click_secondary();
        h.run();
        h.get_by_label(item).click();
        settle(h);
    };

    // Duplicated: a copy next to it, its name asked at once.
    menu(&mut h, "notes.md", "Duplicate…");
    h.get_by_label("Rename notes copy.md");
    h.event(Event::Text("draft".into()));
    h.run();
    h.key_press(Key::Enter);
    settle(&mut h);
    assert_eq!(
        std::fs::read_to_string(dir.join("draft.md")).unwrap(),
        "# Notes\n"
    );
    assert!(!dir.join("notes copy.md").exists());

    // Cut, then pasted in a folder: moved, its open document with it.
    h.state_mut().open_path(dir.join("notes.md"));
    settle(&mut h);
    menu(&mut h, "notes.md", "Cut");
    menu(&mut h, "▸ src", "Paste “notes.md”");
    assert!(dir.join("src/notes.md").is_file());
    assert!(!dir.join("notes.md").exists());
    let shown = h.state().active_document().unwrap().path.clone();
    assert_eq!(shown, Some(dir.join("src/notes.md")));

    // Copied: pasted as often as wanted, the original stays.
    menu(&mut h, "draft.md", "Copy");
    menu(&mut h, "▸ docs", "Paste “draft.md”");
    assert!(dir.join("docs/draft.md").is_file());
    menu(&mut h, "▾ docs", "Paste “draft.md”");
    assert!(dir.join("docs/draft copy.md").is_file());
    assert!(dir.join("draft.md").is_file());
}

#[test]
fn a_file_dragged_onto_a_folder_of_the_explorer_moves_there() {
    let dir = std::fs::canonicalize(temp("dragfile")).unwrap();
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("notes.md"), "# Notes\n").unwrap();
    std::fs::write(dir.join("todo.md"), "- a\n").unwrap();
    std::fs::write(dir.join("plan.md"), "1. b\n").unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    let drag_to = |h: &mut Harness<'static, Workbench>, from: &str, to: egui::Pos2, modifiers| {
        let from = h.get_by_role_and_label(Role::Button, from).rect().center();
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers,
        };
        h.event(Event::ModifiersChanged(modifiers));
        h.event(Event::PointerMoved(from));
        h.event(button(from, true));
        h.run();
        let steps = 8;
        for k in 1..=steps {
            let p = from + (to - from) * (k as f32 / steps as f32);
            h.event(Event::PointerMoved(p));
            h.run();
        }
        h.event(button(to, false));
        h.event(Event::ModifiersChanged(Modifiers::NONE));
        settle(h);
    };

    let drag = |h: &mut Harness<'static, Workbench>, from: &str, to: &str, modifiers| {
        let to = h.get_by_role_and_label(Role::Button, to).rect().center();
        drag_to(h, from, to, modifiers);
    };

    // Moved, its open document with it.
    h.state_mut().open_path(dir.join("notes.md"));
    settle(&mut h);
    drag(&mut h, "notes.md", "▸ src", Modifiers::NONE);
    assert!(dir.join("src/notes.md").is_file());
    assert!(!dir.join("notes.md").exists());
    let shown = h.state().active_document().unwrap().path.clone();
    assert_eq!(shown, Some(dir.join("src/notes.md")));

    // With Ctrl held: a copy, the original stays.
    drag(&mut h, "todo.md", "▾ src", Modifiers::COMMAND);
    assert!(dir.join("src/todo.md").is_file());
    assert!(dir.join("todo.md").is_file());

    // Let go over the editor: opened, and nothing moves.
    drag_to(&mut h, "plan.md", egui::pos2(900.0, 400.0), Modifiers::NONE);
    let shown = h.state().active_document().unwrap().path.clone();
    assert_eq!(shown, Some(dir.join("plan.md")));
    assert!(dir.join("plan.md").is_file());
}

#[test]
fn go_to_last_edit_location_walks_back_through_the_changes() {
    let dir = temp("lastedit");
    let long: String = (1..=60).map(|n| format!("line {n}\n")).collect();
    for name in ["a.txt", "b.txt", "c.txt"] {
        std::fs::write(dir.join(name), &long).unwrap();
    }
    let mut h = harness(Options::default(), vec![]);
    let go = |h: &mut Harness<'static, Workbench>, name: &str, line: usize| {
        h.state_mut().open_path(dir.join(name));
        settle(h);
        let d = h.state_mut().active_document_mut().unwrap();
        let at = d.buffer.position_at(line, 0);
        d.buffer.set_caret(at, false);
        h.run();
    };
    let place = |h: &Harness<'static, Workbench>| {
        let d = h.state().active_document().unwrap();
        (d.title(), d.buffer.caret_position().0)
    };
    // A change at line 5 of a.txt, then at line 40 of b.txt.
    for (name, line) in [("a.txt", 5), ("b.txt", 40)] {
        go(&mut h, name, line);
        h.event(Event::Text("x".into()));
        h.run();
    }
    // Elsewhere, then back to them, the latest first.
    go(&mut h, "c.txt", 20);
    h.state_mut().run(CommandId::GoLastEdit);
    settle(&mut h);
    assert_eq!(place(&h), ("b.txt".to_owned(), 40));
    h.state_mut().run(CommandId::GoLastEdit);
    settle(&mut h);
    assert_eq!(place(&h), ("a.txt".to_owned(), 5));
    // Nothing before: it stays, and says so.
    h.state_mut().run(CommandId::GoLastEdit);
    settle(&mut h);
    assert_eq!(place(&h), ("a.txt".to_owned(), 5));
    // A new change starts again from the latest.
    go(&mut h, "c.txt", 50);
    h.event(Event::Text("y".into()));
    h.run();
    go(&mut h, "c.txt", 2);
    h.state_mut().run(CommandId::GoLastEdit);
    settle(&mut h);
    assert_eq!(place(&h), ("c.txt".to_owned(), 50));
}

#[test]
fn long_lists_draw_only_the_rows_in_view() {
    let dir = std::fs::canonicalize(temp("longlists")).unwrap();
    std::fs::create_dir_all(dir.join("big")).unwrap();
    for i in 0..2000 {
        std::fs::write(dir.join(format!("big/f{i:04}.rs")), "fn nora() {}\n").unwrap();
    }
    let mut notes = String::from("# Notes\n\n");
    for i in 1..=600 {
        notes.push_str(&format!("## Section {i}\n\nText of Nora {i}.\n\n"));
    }
    std::fs::write(dir.join("notes.md"), notes).unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);

    // A folder of 2 000 files: the first rows are drawn, not the last.
    h.state_mut().toggle_folder(&dir.join("big"));
    settle(&mut h);
    h.get_by_label("f0000.rs");
    assert!(h.query_by_label("f1999.rs").is_none());
    // The keyboard still goes through all of them, and brings the last one
    // into view.
    h.state_mut().run(CommandId::ShowExplorer);
    settle(&mut h);
    h.key_press(Key::ArrowDown);
    settle(&mut h);
    h.key_press(Key::End);
    settle(&mut h);
    assert_eq!(
        h.state().explorer_cursor(),
        Some(dir.join("notes.md")),
        "the last row"
    );
    h.key_press(Key::ArrowUp);
    settle(&mut h);
    assert_eq!(h.state().explorer_cursor(), Some(dir.join("big/f1999.rs")));
    h.get_by_label("f1999.rs");
    assert!(h.query_by_label("f0000.rs").is_none());

    // A preview of 600 sections: the top is drawn, not the bottom, until
    // the caret goes there.
    h.state_mut().open_path(dir.join("notes.md"));
    settle(&mut h);
    h.state_mut().run(CommandId::MarkdownPreview);
    settle(&mut h);
    h.get_by_label("Section 1");
    assert!(h.query_by_label("Section 590").is_none());
    let d = h.state_mut().active_document_mut().unwrap();
    let at = d.buffer.position_at(2 + 589 * 4, 0);
    d.buffer.set_caret(at, false);
    d.view.scroll_to_caret = true;
    settle(&mut h);
    h.get_by_label("Section 590");
    h.get_by_label("Text of Nora 590.");
    assert!(h.query_by_label("Section 1").is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_explorer_works_at_the_keyboard() {
    let dir = std::fs::canonicalize(temp("explorerkeys")).unwrap();
    std::fs::create_dir_all(dir.join("docs")).unwrap();
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("src/lib.rs"), "pub fn a() {}\n").unwrap();
    std::fs::write(dir.join("src/main.rs"), "fn main() {}\n").unwrap();
    std::fs::write(dir.join("README.md"), "# Demo\n").unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    let cursor = |h: &Harness<'static, Workbench>| h.state().explorer_cursor();
    let press = |h: &mut Harness<'static, Workbench>, key: Key| {
        h.key_press(key);
        settle(h);
    };

    // Ctrl+Shift+E gives it the keyboard; the arrows go through the rows.
    h.state_mut().run(CommandId::ShowExplorer);
    settle(&mut h);
    press(&mut h, Key::ArrowDown);
    assert_eq!(cursor(&h), Some(dir.join("docs")));
    press(&mut h, Key::ArrowDown);
    assert_eq!(cursor(&h), Some(dir.join("src")));
    // → opens the folder, then goes into it; ← goes back up.
    press(&mut h, Key::ArrowRight);
    press(&mut h, Key::ArrowRight);
    assert_eq!(cursor(&h), Some(dir.join("src/lib.rs")));
    press(&mut h, Key::ArrowLeft);
    assert_eq!(cursor(&h), Some(dir.join("src")));

    // Letters typed go to a name; Space shows it, the explorer keeps the
    // keyboard.
    h.event(Event::Text("m".into()));
    settle(&mut h);
    assert_eq!(cursor(&h), Some(dir.join("src/main.rs")));
    press(&mut h, Key::Space);
    assert_eq!(
        h.state().active_document().unwrap().path,
        Some(dir.join("src/main.rs"))
    );
    press(&mut h, Key::ArrowUp);
    assert_eq!(cursor(&h), Some(dir.join("src/lib.rs")));

    // Copied, then pasted on a folder.
    h.event(Event::Copy);
    settle(&mut h);
    press(&mut h, Key::Home);
    assert_eq!(cursor(&h), Some(dir.join("docs")));
    h.event(Event::Paste(String::new()));
    settle(&mut h);
    assert!(dir.join("docs/lib.rs").is_file());

    // F2 renames.
    press(&mut h, Key::End);
    assert_eq!(cursor(&h), Some(dir.join("README.md")));
    press(&mut h, Key::F2);
    h.get_by_label("Rename README.md");
    h.key_press(Key::Escape);
    settle(&mut h);

    // Enter opens and gives the keyboard to the editor.
    press(&mut h, Key::Enter);
    let d = h.state().active_document().unwrap();
    assert_eq!(d.path, Some(dir.join("README.md")));
    assert!(!d.preview);
    h.event(Event::Text("x".into()));
    settle(&mut h);
    assert_eq!(
        h.state().active_document().unwrap().buffer.text(),
        "x# Demo\n"
    );
}

#[test]
fn quitting_keeps_the_unsaved_changes_for_the_next_launch() {
    let config = temp("hotexit-config");
    let paths = Paths::under(&config, &config);
    let with_paths = || Options {
        paths: Some(paths.clone()),
        ..Options::default()
    };
    let dir = temp("hotexit");
    let notes = std::fs::canonicalize({
        std::fs::write(dir.join("notes.md"), "# Notes\n").unwrap();
        dir.join("notes.md")
    })
    .unwrap();

    let mut h = harness(with_paths(), vec![]);
    h.state_mut().open_path(notes.clone());
    settle(&mut h);
    h.key_press(Key::End);
    h.event(Event::Text(" (draft)".into()));
    h.run();
    h.state_mut().run(CommandId::NewFile);
    h.run();
    h.event(Event::Text("to do".into()));
    h.run();
    // No question: kept aside, and the file itself is untouched.
    h.state_mut().quit();
    h.run();
    assert!(h.state().is_closing());
    assert_eq!(std::fs::read_to_string(&notes).unwrap(), "# Notes\n");
    drop(h);

    let mut h = harness(with_paths(), vec![]);
    settle(&mut h);
    let docs: Vec<(String, String, bool)> = h
        .state()
        .documents()
        .iter()
        .map(|d| (d.title(), d.buffer.text(), d.is_dirty()))
        .collect();
    assert!(
        docs.contains(&("notes.md".into(), "# Notes (draft)\n".into(), true)),
        "{docs:?}"
    );
    assert!(
        docs.iter()
            .any(|(_, text, dirty)| text == "to do" && *dirty),
        "{docs:?}"
    );
    drop(h);

    // Read once: the launch after, the file is as on the disk.
    let mut h = harness(with_paths(), vec![]);
    settle(&mut h);
    assert!(h.state().documents().iter().all(|d| !d.is_dirty()));

    // Turned off: the question again.
    h.state_mut().change_settings(|s| s.files.hot_exit = false);
    h.state_mut().open_path(notes.clone());
    settle(&mut h);
    h.event(Event::Text("x".into()));
    h.run();
    h.state_mut().quit();
    h.run();
    assert!(!h.state().is_closing());
}

#[test]
fn single_folders_share_one_row_of_the_explorer() {
    let dir = temp("compact");
    std::fs::create_dir_all(dir.join("src/main/java")).unwrap();
    std::fs::create_dir_all(dir.join("lib")).unwrap();
    std::fs::write(dir.join("src/main/java/App.java"), "class App {}\n").unwrap();
    std::fs::write(dir.join("lib/a.rs"), "").unwrap();
    std::fs::write(dir.join("lib/b.rs"), "").unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    // One click opens the whole chain: src, then main, then java, as they are read.
    h.get_by_label("▸ src").click();
    settle(&mut h);
    h.get_by_label("▾ src / main / java");
    h.get_by_label("App.java");
    // A folder holding more than one thing keeps its own row.
    h.get_by_label("▸ lib").click();
    settle(&mut h);
    h.get_by_label("▾ lib");
    h.get_by_label("a.rs");
    // Closed as one row, opened again at once.
    h.get_by_label("▾ src / main / java").click();
    settle(&mut h);
    h.get_by_label("▸ src / main / java");
    assert!(h.query_by_label("App.java").is_none());
    h.get_by_label("▸ src / main / java").click();
    settle(&mut h);
    h.get_by_label("App.java");
    // Without compact folders, each folder is a row of its own.
    h.state_mut()
        .change_settings(|s| s.explorer.compact_folders = false);
    settle(&mut h);
    h.get_by_label("▾ src");
    h.get_by_label("▾ main");
    h.get_by_label("▾ java");
}

#[test]
fn ctrl_tab_goes_through_the_tabs_by_use() {
    let dir = temp("switcher");
    for f in ["a.rs", "b.rs", "c.rs"] {
        std::fs::write(dir.join(f), format!("// {f}\n")).unwrap();
    }
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    for f in ["a.rs", "b.rs", "c.rs"] {
        h.state_mut().open_path(dir.join(f));
        settle(&mut h);
    }
    let active = |h: &Harness<'static, Workbench>| h.state().active_document().unwrap().title();
    assert_eq!(active(&h), "c.rs");
    // A quick Ctrl+Tab: back to the tab used before, and again to this one.
    h.key_press_modifiers(Modifiers::CTRL, Key::Tab);
    h.run();
    assert_eq!(active(&h), "b.rs");
    assert!(!h.state().tab_switcher_open());
    h.key_press_modifiers(Modifiers::CTRL, Key::Tab);
    h.run();
    assert_eq!(active(&h), "c.rs");
    // Held: the list, the last used first; each Tab one further.
    let tab = |h: &mut Harness<'static, Workbench>, key| {
        for pressed in [true, false] {
            h.event(Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Modifiers::CTRL,
            });
        }
        h.run();
    };
    h.event(Event::ModifiersChanged(Modifiers::CTRL));
    tab(&mut h, Key::Tab);
    assert!(h.state().tab_switcher_open());
    h.get_by_label("Recent tabs");
    assert_eq!(
        active(&h),
        "c.rs",
        "nothing changes while the keys are held"
    );
    tab(&mut h, Key::Tab);
    // Let go: the one picked, a.rs (c, b, then a).
    h.event(Event::ModifiersChanged(Modifiers::NONE));
    h.run();
    assert!(!h.state().tab_switcher_open());
    assert_eq!(active(&h), "a.rs");
    // Escape leaves things as they were.
    h.event(Event::ModifiersChanged(Modifiers::CTRL));
    tab(&mut h, Key::Tab);
    tab(&mut h, Key::Escape);
    h.event(Event::ModifiersChanged(Modifiers::NONE));
    h.run();
    assert!(!h.state().tab_switcher_open());
    assert_eq!(active(&h), "a.rs");
}

#[cfg(unix)]
#[test]
fn the_terminal_search_shows_what_the_shell_writes_after_it() {
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().run(CommandId::ToggleTerminal);
    h.run();
    h.run();
    // The text comes a second after the search is typed.
    h.event(Event::Text("sleep 1; seq 1 60".into()));
    h.key_press(Key::Enter);
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::F);
    h.run();
    h.event(Event::Text("17".into()));
    h.run();
    let start = std::time::Instant::now();
    while start.elapsed() < std::time::Duration::from_secs(15)
        && h.query_by_label("1 of 1").is_none()
    {
        std::thread::sleep(std::time::Duration::from_millis(25));
        h.run();
    }
    h.get_by_label("1 of 1");
}

#[cfg(unix)]
#[test]
fn the_terminal_finds_text_in_its_output() {
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().run(CommandId::ToggleTerminal);
    h.run();
    h.run();
    assert_eq!(h.state().terminal_focus(), (true, false));
    h.event(Event::Text("seq 1 60".into()));
    h.key_press(Key::Enter);
    h.run();
    // Ctrl+F in the terminal: its own search, not the editor's.
    h.key_press_modifiers(Modifiers::COMMAND, Key::F);
    h.run();
    assert_eq!(h.state().terminal_focus(), (false, true));
    h.event(Event::Text("zz".into()));
    h.run();
    h.get_by_label_contains("No results");
    h.key_press(Key::Backspace);
    h.key_press(Key::Backspace);
    h.event(Event::Text("17".into()));
    // Once the shell has written it: the search follows the text.
    let start = std::time::Instant::now();
    while start.elapsed() < std::time::Duration::from_secs(15)
        && h.query_by_label("1 of 1").is_none()
    {
        std::thread::sleep(std::time::Duration::from_millis(25));
        h.run();
    }
    h.get_by_label("1 of 1");
    // Enter goes from one place to the next, the field keeping the keyboard.
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(h.state().terminal_focus(), (false, true));
    // Escape: closed, the keyboard back to the shell.
    h.key_press(Key::Escape);
    h.run();
    assert_eq!(h.state().terminal_focus(), (true, false));
}

#[test]
#[cfg(unix)]
fn terminals_get_a_name_and_change_places() {
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().run(CommandId::NewTerminal);
    h.state_mut().run(CommandId::NewTerminal);
    h.state_mut().run(CommandId::NewTerminal);
    h.run();
    let (names, shown) = h.state().terminals();
    assert_eq!((names.len(), shown), (3, 2));
    // The one shown is named in its place; Enter keeps the name.
    h.state_mut().run(CommandId::RenameTerminal);
    h.run();
    h.run();
    h.event(Event::Text("serveur".into()));
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(h.state().terminals().0[2], "serveur");
    // In the head of the panel, cut to the room there is.
    h.get_by_label_contains("serv");
    // Escape leaves the name as it was.
    h.state_mut().run(CommandId::RenameTerminal);
    h.run();
    h.run();
    h.event(Event::Text("autre".into()));
    h.key_press(Key::Escape);
    h.run();
    assert_eq!(h.state().terminals().0[2], "serveur");
    // Moved to the front, it stays the one shown.
    h.state_mut().terminal_move(2, 0);
    let (names, shown) = h.state().terminals();
    assert_eq!((names[0].as_str(), shown), ("serveur", 0));
    // An empty name gives back the shell's.
    h.state_mut().run(CommandId::RenameTerminal);
    h.run();
    h.run();
    h.key_press(Key::Backspace);
    h.key_press(Key::Enter);
    h.run();
    assert_ne!(h.state().terminals().0[0], "serveur");
}

#[test]
#[cfg(unix)]
fn the_terminal_splits_in_two() {
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().run(CommandId::ToggleTerminal);
    h.run();
    // Split: a second shell beside the first, with the keyboard.
    h.state_mut().run(CommandId::SplitTerminal);
    h.run();
    h.run();
    assert_eq!(h.state().terminals().0.len(), 2);
    assert_eq!(h.state().terminals().1, 1);
    assert_eq!(h.state().terminal_beside(), Some(0));
    // Moved, the two sides follow their tabs.
    h.state_mut().terminal_move(1, 0);
    assert_eq!(h.state().terminals().1, 0);
    assert_eq!(h.state().terminal_beside(), Some(1));
    // Closing a side ends the split.
    h.state_mut().run(CommandId::KillTerminal);
    h.run();
    assert_eq!(h.state().terminals().0.len(), 1);
    assert_eq!(h.state().terminal_beside(), None);
    // Split again, then again: joined back into tabs.
    h.state_mut().run(CommandId::SplitTerminal);
    h.run();
    assert_eq!(h.state().terminal_beside(), Some(0));
    h.state_mut().run(CommandId::SplitTerminal);
    h.run();
    assert_eq!(h.state().terminal_beside(), None);
    assert_eq!(h.state().terminals().0.len(), 2);
}

#[test]
#[cfg(unix)]
fn new_terminals_start_the_shell_chosen() {
    let mut h = harness(Options::default(), vec![]);
    h.state_mut()
        .change_settings(|s| s.terminal.shell = "/bin/sh".into());
    h.state_mut().run(CommandId::NewTerminal);
    assert_eq!(h.state().terminals().0, ["sh"]);
    // Split, the other side runs the same shell.
    h.state_mut().run(CommandId::SplitTerminal);
    assert_eq!(h.state().terminals().0, ["sh", "sh"]);
    // Back to the system's.
    h.state_mut().change_settings(|s| s.terminal.shell.clear());
    h.state_mut().run(CommandId::NewTerminal);
    h.run();
    assert_eq!(h.state().terminals().0.len(), 3);
}

#[test]
#[cfg(unix)]
fn the_terminals_come_back_at_the_next_launch() {
    let config = temp("terminals");
    let paths = Paths::under(&config, &config);
    let with_paths = || Options {
        paths: Some(paths.clone()),
        ..Options::default()
    };
    let dir = project();
    let mut h = harness(with_paths(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().run(CommandId::NewTerminal);
    h.state_mut().run(CommandId::RenameTerminal);
    h.run();
    h.run();
    h.event(Event::Text("serveur".into()));
    h.key_press(Key::Enter);
    h.run();
    h.state_mut().run(CommandId::SplitTerminal);
    h.run();
    let (names, shown) = h.state().terminals();
    assert_eq!((names[0].as_str(), shown), ("serveur", 1));
    h.state_mut().quit();
    h.run();
    drop(h);

    let mut h = harness(with_paths(), vec![]);
    settle(&mut h);
    let (names, shown) = h.state().terminals();
    assert_eq!(names.len(), 2, "both terminals");
    assert_eq!((names[0].as_str(), shown), ("serveur", 1));
    assert_eq!(h.state().terminal_beside(), Some(0), "still split");
}

#[test]
#[cfg(unix)]
fn the_output_of_the_terminal_opens_in_the_editor() {
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().run(CommandId::ToggleTerminal);
    h.run();
    h.run();
    h.event(Event::Text("echo bonjour-$((6*7))".into()));
    h.key_press(Key::Enter);
    let start = std::time::Instant::now();
    let mut text = String::new();
    while start.elapsed() < std::time::Duration::from_secs(15) && !text.contains("bonjour-42") {
        std::thread::sleep(std::time::Duration::from_millis(25));
        h.run();
        h.state_mut().run(CommandId::TerminalOutputToEditor);
        h.run();
        text = h
            .state()
            .active_document()
            .map(|d| d.buffer.text())
            .unwrap_or_default();
    }
    assert!(text.contains("bonjour-42"), "{text}");
    assert!(
        text.ends_with('\n') && !text.ends_with("\n\n"),
        "no empty lines at the end"
    );
}

#[test]
fn the_path_of_a_picture_shows_the_picture() {
    let dir = project();
    std::fs::create_dir_all(dir.join("assets")).unwrap();
    // A picture of four pixels by one.
    let png: [u8; 77] = [
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 4, 0, 0, 0, 1, 8, 6,
        0, 0, 0, 249, 60, 15, 205, 0, 0, 0, 20, 73, 68, 65, 84, 120, 156, 99, 248, 207, 192, 240,
        31, 12, 25, 254, 3, 1, 195, 127, 0, 67, 205, 8, 248, 104, 90, 59, 110, 0, 0, 0, 0, 73, 69,
        78, 68, 174, 66, 96, 130,
    ];
    std::fs::write(dir.join("assets/logo.png"), png).unwrap();
    std::fs::write(dir.join("page.html"), "<img src=\"assets/logo.png\">\n").unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().open_path(dir.join("page.html"));
    settle(&mut h);
    h.state_mut()
        .active_document_mut()
        .expect("the page")
        .buffer
        .set_caret(15, false);
    h.state_mut().run(CommandId::ShowHover);
    h.run_steps(3);
    h.get_by_label("logo.png  ·  4 × 1  ·  PNG  ·  77 B");
    // A word that names no picture shows none.
    h.key_press(Key::Escape);
    h.state_mut()
        .active_document_mut()
        .expect("the page")
        .buffer
        .set_caret(2, false);
    h.state_mut().run(CommandId::ShowHover);
    h.run_steps(3);
    assert!(h.query_by_label_contains("logo.png  ·").is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_path_typed_lists_the_files_of_its_folder() {
    let dir = project();
    std::fs::create_dir_all(dir.join("assets/icons")).unwrap();
    std::fs::write(dir.join("assets/logo.png"), "png").unwrap();
    std::fs::write(dir.join("assets/.hidden"), "").unwrap();
    std::fs::write(dir.join("page.html"), "\n").unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().open_path(dir.join("page.html"));
    settle(&mut h);
    h.state_mut()
        .active_document_mut()
        .expect("the page")
        .buffer
        .set_caret(0, false);
    for c in "<img src=\"./".chars() {
        h.event(Event::Text(c.to_string()));
        h.run();
    }
    // The folder of the page: its folders first, then its files.
    h.get_by_role_and_label(Role::ListItem, "assets/");
    h.get_by_role_and_label(Role::ListItem, "src/");
    h.get_by_role_and_label(Role::ListItem, "Cargo.toml");
    h.get_by_role_and_label(Role::ListItem, "page.html");
    // A folder chosen lists its own files; the hidden ones stay hidden.
    h.event(Event::Text("as".into()));
    h.run();
    h.key_press(Key::Tab);
    h.run_steps(2);
    h.get_by_role_and_label(Role::ListItem, "icons/");
    h.get_by_role_and_label(Role::ListItem, "logo.png");
    assert!(
        h.query_by_role_and_label(Role::ListItem, ".hidden")
            .is_none()
    );
    h.event(Event::Text("lo".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run_steps(2);
    let text = h.state().active_document().unwrap().buffer.text();
    assert!(text.starts_with("<img src=\"./assets/logo.png\""), "{text}");
    // Not in a path: no list of files.
    h.state_mut()
        .active_document_mut()
        .unwrap()
        .buffer
        .set_text("say(\"hello");
    h.state_mut()
        .active_document_mut()
        .unwrap()
        .buffer
        .set_caret(10, false);
    h.event(Event::Text("o".into()));
    h.run_steps(2);
    assert!(
        h.query_by_role_and_label(Role::ListItem, "assets/")
            .is_none()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_file_dragged_into_the_editor_is_written_as_the_language_wants() {
    let dir = project();
    std::fs::create_dir_all(dir.join("assets")).unwrap();
    std::fs::write(dir.join("assets/logo.png"), "png").unwrap();
    std::fs::write(dir.join("page.html"), "<p>Hi</p>\n").unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().open_path(dir.join("page.html"));
    settle(&mut h);
    h.get_by_label("▸ assets").click();
    // The folder is read in the background.
    settle(&mut h);
    let from = h.get_by_label("logo.png").rect().center();
    let to = h
        .get_by_role_and_label(Role::MultilineTextInput, "page.html")
        .rect();
    // Low in the editor: after the last line.
    let target = egui::pos2(to.left() + 120.0, to.bottom() - 20.0);
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::SHIFT,
    };
    // Shift held: written in the file, not opened.
    h.event(Event::ModifiersChanged(Modifiers::SHIFT));
    h.event(Event::PointerMoved(from));
    h.run();
    h.event(button(from, true));
    h.run();
    for k in 1..=20 {
        let pos = from + (target - from) * (k as f32 / 20.0);
        h.event(Event::PointerMoved(pos));
        h.run();
    }
    h.event(button(target, false));
    h.event(Event::ModifiersChanged(Modifiers::NONE));
    h.run_steps(2);
    let text = h.state().active_document().unwrap().buffer.text();
    assert_eq!(
        text,
        "<p>Hi</p>\n<img src=\"assets/logo.png\" alt=\"logo\">"
    );
    // The file stays where it was, and the page stays shown.
    assert!(dir.join("assets/logo.png").exists());
    assert_eq!(h.state().active_document().unwrap().title(), "page.html");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_editor_splits_down_turns_and_shares_its_room() {
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().run(CommandId::NewFile);
    h.run();
    h.event(Event::Paste("one\ntwo\nthree\n".into()));
    h.run();
    let rects = |h: &Harness<'static, Workbench>| -> Vec<egui::Rect> {
        h.query_all_by_role(Role::MultilineTextInput)
            .map(|n| n.rect())
            .collect()
    };

    // One above the other.
    h.state_mut().run(CommandId::SplitEditorDown);
    settle(&mut h);
    let r = rects(&h);
    assert_eq!(r.len(), 2);
    let (top, bottom) = if r[0].top() < r[1].top() {
        (r[0], r[1])
    } else {
        (r[1], r[0])
    };
    assert!(bottom.top() > top.top() + 200.0, "{top:?} {bottom:?}");
    assert!((top.left() - bottom.left()).abs() < 1.0);

    // The line between them, dragged up: the top side gets smaller.
    let line_y = top.bottom() - 40.0;
    let x = top.center().x;
    let mut found = None;
    for dy in 0..80 {
        let y = line_y + dy as f32;
        h.event(Event::PointerMoved(egui::pos2(x, y)));
        h.run();
        if h.output().platform_output.cursor_icon == egui::CursorIcon::ResizeRow {
            found = Some(y);
            break;
        }
    }
    let y = found.expect("the line between the sides");
    let button = |y: f32, pressed| Event::PointerButton {
        pos: egui::pos2(x, y),
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    h.event(button(y, true));
    h.run();
    for k in 1..=10 {
        h.event(Event::PointerMoved(egui::pos2(x, y - 8.0 * k as f32)));
        h.run();
    }
    h.event(button(y - 80.0, false));
    settle(&mut h);
    let r = rects(&h);
    let smaller = r.iter().map(|r| r.height()).fold(f32::MAX, f32::min);
    assert!(
        smaller < top.height() - 40.0,
        "{smaller} vs {}",
        top.height()
    );

    // Turned: side by side.
    h.state_mut().run(CommandId::ToggleSplitOrientation);
    settle(&mut h);
    let r = rects(&h);
    assert_eq!(r.len(), 2);
    assert!((r[0].top() - r[1].top()).abs() < 1.0);
    assert!((r[0].left() - r[1].left()).abs() > 100.0);

    // Split Editor Down while side by side turns them again; twice, joins.
    h.state_mut().run(CommandId::SplitEditorDown);
    settle(&mut h);
    assert_eq!(rects(&h).len(), 2);
    h.state_mut().run(CommandId::SplitEditorDown);
    settle(&mut h);
    assert_eq!(rects(&h).len(), 1);
}

#[test]
fn rewrap_lays_a_paragraph_out_again_to_the_width() {
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().run(CommandId::NewFile);
    h.run();
    let long = "Nora Petit writes words ".repeat(8);
    h.event(Event::Text(long.trim_end().into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    h.key_press(Key::Enter);
    h.run();
    h.event(Event::Text("next".into()));
    h.run();
    h.key_press(Key::ArrowUp);
    h.key_press(Key::ArrowUp);
    h.run();
    h.state_mut().run(CommandId::Rewrap);
    h.run();
    let text = h.state().active_document().unwrap().buffer.text();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 5, "{text}");
    assert!(lines[..3].iter().all(|l| l.len() <= 80), "{text}");
    assert_eq!(lines[..3].join(" "), long.trim_end(), "the words kept");
    assert_eq!(&lines[3..], ["", "next"], "the next paragraph left");
    // Once more: nothing changes.
    h.state_mut().run(CommandId::Rewrap);
    h.run();
    assert_eq!(h.state().active_document().unwrap().buffer.text(), text);
}

#[test]
fn calculate_writes_the_value_after_the_caret_or_in_the_selection() {
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().run(CommandId::NewFile);
    h.run();
    h.event(Event::Text("price: 19.99 * 3".into()));
    h.run();
    h.state_mut().run(CommandId::Calculate);
    h.run();
    let text = |h: &Harness<'static, Workbench>| h.state().active_document().unwrap().buffer.text();
    assert_eq!(text(&h), "price: 19.99 * 3 = 59.97");
    // Not a calculation: nothing changes.
    h.state_mut().run(CommandId::SelectAll);
    h.state_mut().run(CommandId::Calculate);
    h.run();
    assert_eq!(text(&h), "price: 19.99 * 3 = 59.97");
    // A selection takes its value.
    h.state_mut().run(CommandId::NewFile);
    h.run();
    h.event(Event::Text("(1_000 + 0x18) / 8".into()));
    h.run();
    h.state_mut().run(CommandId::SelectAll);
    h.state_mut().run(CommandId::Calculate);
    h.run();
    assert_eq!(text(&h), "128");
}

#[test]
fn toggle_quotes_turns_the_string_at_the_caret() {
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().run(CommandId::NewFile);
    h.run();
    h.event(Event::Paste(r#"name = "it's Nora""#.into()));
    h.run();
    h.key_press(Key::ArrowLeft);
    h.key_press(Key::ArrowLeft);
    h.run();
    let text = |h: &Harness<'static, Workbench>| h.state().active_document().unwrap().buffer.text();
    h.state_mut().run(CommandId::ToggleQuotes);
    h.run();
    assert_eq!(text(&h), r#"name = 'it\'s Nora'"#);
    h.state_mut().run(CommandId::ToggleQuotes);
    h.run();
    assert_eq!(
        text(&h),
        r#"name = "it's Nora""#,
        "back, plain text has two"
    );
    // Outside a string: nothing.
    h.key_press(Key::Home);
    h.run();
    h.state_mut().run(CommandId::ToggleQuotes);
    h.run();
    assert_eq!(text(&h), r#"name = "it's Nora""#);
}

#[test]
fn numbers_are_inserted_one_for_each_caret() {
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().run(CommandId::NewFile);
    h.run();
    h.event(Event::Paste("a\nb\nc".into()));
    h.run();
    h.state_mut().run(CommandId::SelectAll);
    h.state_mut().run(CommandId::CaretsAtLineEnds);
    h.run();
    h.state_mut().run(CommandId::InsertValue);
    h.run();
    h.event(Event::Text("numbers".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    h.run();
    let text = h.state().active_document().unwrap().buffer.text();
    assert_eq!(text, "a1\nb2\nc3");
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
fn the_keys_of_a_json_document_are_sorted() {
    let dir = temp("json-sort");
    let file = dir.join("person.json");
    std::fs::write(
        &file,
        "{\n  \"name\": \"Nora Petit\",\n  \"email\": \"nora@example.com\",\n  \"address\": {\"zip\": \"75001\", \"city\": \"Paris\"}\n}\n",
    )
    .unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_path(file);
    settle(&mut h);
    h.state_mut().run(CommandId::JsonSortKeys);
    h.run();
    let text = h.state().active_document().unwrap().buffer.text();
    assert_eq!(
        text,
        "{\n  \"address\": {\n    \"city\": \"Paris\",\n    \"zip\": \"75001\"\n  },\n  \"email\": \"nora@example.com\",\n  \"name\": \"Nora Petit\"\n}\n"
    );
    h.state_mut().run(CommandId::JsonSortKeys);
    h.run();
    assert!(h.state().message().unwrap().text.contains("already"));
    // Undone in one step.
    h.state_mut().run(CommandId::Undo);
    h.run();
    assert!(
        h.state()
            .active_document()
            .unwrap()
            .buffer
            .text()
            .starts_with("{\n  \"name\"")
    );
}

#[test]
fn the_block_of_the_caret_is_aligned_on_its_equals_signs() {
    let dir = temp("align");
    let file = dir.join("config.py");
    std::fs::write(
        &file,
        "def setup():\n    name = \"Nora Petit\"\n    email = \"nora@example.com\"\n    n += 1\n\nx = 1\n",
    )
    .unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_path(file);
    settle(&mut h);
    h.key_press(Key::ArrowDown);
    h.run();
    h.state_mut().run(CommandId::AlignLines);
    h.run();
    let text = h.state().active_document().unwrap().buffer.text();
    assert_eq!(
        text,
        "def setup():\n    name   = \"Nora Petit\"\n    email  = \"nora@example.com\"\n    n     += 1\n\nx = 1\n"
    );
    h.state_mut().run(CommandId::AlignLines);
    h.run();
    assert!(h.state().message().unwrap().text.contains("already"));
    // A line alone: nothing to align.
    h.key_press_modifiers(Modifiers::COMMAND, Key::End);
    h.key_press(Key::ArrowUp);
    h.run();
    h.state_mut().run(CommandId::AlignLines);
    h.run();
    assert!(
        h.state()
            .message()
            .unwrap()
            .text
            .contains("Nothing to align")
    );
    // Undone in one step.
    h.state_mut().run(CommandId::Undo);
    h.run();
    assert!(
        h.state()
            .active_document()
            .unwrap()
            .buffer
            .text()
            .contains("    name = \"Nora")
    );
}

#[test]
fn the_lines_found_by_the_search_are_kept_or_deleted() {
    let dir = temp("filter-lines");
    let file = dir.join("app.log");
    std::fs::write(
        &file,
        "INFO start\nERROR disk full\nINFO mail to nora@example.com\nerror retry\n",
    )
    .unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_path(file);
    settle(&mut h);
    let text = |h: &egui_kittest::Harness<'_, Workbench>| {
        h.state().active_document().unwrap().buffer.text()
    };
    // No search yet.
    h.state_mut().run(CommandId::KeepMatchingLines);
    h.run();
    assert!(h.state().message().unwrap().text.contains("First search"));
    h.state_mut().run(CommandId::Find);
    h.run();
    h.event(Event::Text("error".into()));
    h.run();
    h.state_mut().run(CommandId::KeepMatchingLines);
    h.run();
    assert_eq!(text(&h), "ERROR disk full\nerror retry\n");
    assert!(
        h.state()
            .message()
            .unwrap()
            .text
            .contains("kept: 2; removed: 2")
    );
    h.state_mut().run(CommandId::Undo);
    h.run();
    h.state_mut().run(CommandId::DeleteMatchingLines);
    h.run();
    assert_eq!(text(&h), "INFO start\nINFO mail to nora@example.com\n");
    // No line found any more: nothing changes, kept or deleted.
    for c in [CommandId::DeleteMatchingLines, CommandId::KeepMatchingLines] {
        h.state_mut().run(c);
        h.run();
        let said = h.state().message().unwrap().text.clone();
        assert!(said.contains("No line changes"), "{said}");
    }
    assert_eq!(text(&h), "INFO start\nINFO mail to nora@example.com\n");
    // Every line found and deleted: an empty file, no line break left.
    h.state_mut().run(CommandId::Find);
    h.run();
    h.event(Event::Text("INFO".into()));
    h.run();
    h.state_mut().run(CommandId::DeleteMatchingLines);
    h.run();
    assert_eq!(text(&h), "");
}

#[test]
fn blank_lines_are_removed_and_the_case_swapped() {
    let dir = temp("blank-swap");
    let file = dir.join("notes.txt");
    std::fs::write(&file, "Nora Petit\n\n   \nnora@example.com\n\n\nParis\n").unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_path(file);
    settle(&mut h);
    let text = |h: &egui_kittest::Harness<'_, Workbench>| {
        h.state().active_document().unwrap().buffer.text()
    };
    h.state_mut().run(CommandId::RemoveBlankLines);
    h.run();
    assert_eq!(text(&h), "Nora Petit\nnora@example.com\nParis\n");
    let said = h.state().message().unwrap().text.clone();
    assert!(said.contains("removed: 4"), "{said}");
    h.state_mut().run(CommandId::RemoveBlankLines);
    h.run();
    assert!(h.state().message().unwrap().text.contains("No blank line"));
    // The case of the word of the caret, then undone.
    h.key_press_modifiers(Modifiers::COMMAND, Key::Home);
    h.run();
    h.state_mut().run(CommandId::SwapCase);
    h.run();
    assert_eq!(text(&h), "nORA Petit\nnora@example.com\nParis\n");
    h.state_mut().run(CommandId::Undo);
    h.run();
    assert_eq!(text(&h), "Nora Petit\nnora@example.com\nParis\n");
}

#[test]
fn the_value_at_each_caret_is_toggled() {
    let dir = temp("toggle-value");
    let file = dir.join("config.py");
    std::fs::write(&file, "debug = True\nverbose = False\nok = a == b\n").unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_path(file);
    settle(&mut h);
    let text = |h: &egui_kittest::Harness<'_, Workbench>| {
        h.state().active_document().unwrap().buffer.text()
    };
    // A caret at the end of the first line, another below it.
    h.key_press(Key::End);
    h.run();
    h.state_mut().run(CommandId::AddCaretBelow);
    h.run();
    h.state_mut().run(CommandId::ToggleValue);
    h.run();
    assert_eq!(text(&h), "debug = False\nverbose = True\nok = a == b\n");
    // Undone in one step, for both carets.
    h.state_mut().run(CommandId::Undo);
    h.run();
    assert_eq!(text(&h), "debug = True\nverbose = False\nok = a == b\n");
    // An operator, then nothing to toggle.
    h.key_press(Key::Escape);
    h.key_press_modifiers(Modifiers::COMMAND, Key::End);
    h.key_press(Key::ArrowUp);
    h.key_press(Key::End);
    h.key_press(Key::ArrowLeft);
    h.key_press(Key::ArrowLeft);
    h.key_press(Key::ArrowLeft);
    h.run();
    h.state_mut().run(CommandId::ToggleValue);
    h.run();
    assert_eq!(text(&h), "debug = True\nverbose = False\nok = a != b\n");
    h.key_press(Key::Home);
    h.run();
    h.state_mut().run(CommandId::ToggleValue);
    h.run();
    let said = h.state().message().unwrap().text.clone();
    assert!(said.contains("Nothing to toggle"), "{said}");
}

#[test]
fn the_number_at_each_caret_changes_base() {
    let dir = temp("number-base");
    let file = dir.join("flags.rs");
    std::fs::write(&file, "const MASK: u32 = 255;\nconst MODE: u32 = 493;\n").unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_path(file);
    settle(&mut h);
    let text = |h: &egui_kittest::Harness<'_, Workbench>| {
        h.state().active_document().unwrap().buffer.text()
    };
    h.key_press(Key::End);
    h.key_press(Key::ArrowLeft);
    h.run();
    h.state_mut().run(CommandId::AddCaretBelow);
    h.run();
    h.state_mut().run(CommandId::ConvertNumberBase);
    h.run();
    assert_eq!(
        text(&h),
        "const MASK: u32 = 0xFF;\nconst MODE: u32 = 0x1ED;\n"
    );
    let said = h.state().message().unwrap().text.clone();
    assert!(said.contains("255 = 0xFF = 0b11111111 = 0o377"), "{said}");
    h.state_mut().run(CommandId::ConvertNumberBase);
    h.run();
    assert_eq!(
        text(&h),
        "const MASK: u32 = 0b11111111;\nconst MODE: u32 = 0b111101101;\n"
    );
    h.state_mut().run(CommandId::Undo);
    h.run();
    assert_eq!(
        text(&h),
        "const MASK: u32 = 0xFF;\nconst MODE: u32 = 0x1ED;\n"
    );
    // On a word: nothing to convert.
    h.key_press(Key::Escape);
    h.key_press(Key::Home);
    h.run();
    h.state_mut().run(CommandId::ConvertNumberBase);
    h.run();
    let said = h.state().message().unwrap().text.clone();
    assert!(said.contains("No whole number"), "{said}");
}

#[test]
fn the_selection_is_copied_as_a_markdown_code_block() {
    let dir = temp("markdown-copy");
    let file = dir.join("main.rs");
    std::fs::write(
        &file,
        "fn main() {\n    let a = 1;\n    println!(\"{a}\");\n}\n",
    )
    .unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_path(file);
    settle(&mut h);
    h.state_mut().run(CommandId::CopyAsMarkdown);
    h.run();
    assert_eq!(
        h.state().clipboard.items().next().unwrap(),
        "```rust\nfn main() {\n```\n"
    );
    h.key_press(Key::ArrowDown);
    h.key_press(Key::ArrowDown);
    h.key_press_modifiers(Modifiers::SHIFT, Key::ArrowUp);
    h.run();
    h.state_mut().run(CommandId::CopyAsMarkdown);
    h.run();
    assert_eq!(
        h.state().clipboard.items().next().unwrap(),
        "```rust\nlet a = 1;\n```\n"
    );
    // From after the indentation of a line: its lines keep their places.
    h.key_press(Key::Home);
    h.key_press_modifiers(Modifiers::SHIFT, Key::ArrowDown);
    h.key_press_modifiers(Modifiers::SHIFT, Key::ArrowDown);
    h.key_press_modifiers(Modifiers::SHIFT, Key::End);
    h.run();
    h.state_mut().run(CommandId::CopyAsMarkdown);
    h.run();
    assert_eq!(
        h.state().clipboard.items().next().unwrap(),
        "```rust\n    let a = 1;\n    println!(\"{a}\");\n}\n```\n"
    );
    let said = h.state().message().unwrap().text.clone();
    assert!(said.contains("Markdown code block (rust)"), "{said}");
}

#[test]
fn the_line_is_removed_up_to_its_start_or_its_end() {
    let dir = temp("delete-line-edges");
    let file = dir.join("main.py");
    std::fs::write(&file, "def a():\n    total = price * 2\n").unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_path(file);
    settle(&mut h);
    let text = |h: &egui_kittest::Harness<'_, Workbench>| {
        h.state().active_document().unwrap().buffer.text()
    };
    h.key_press(Key::ArrowDown);
    for _ in 0..12 {
        h.key_press(Key::ArrowRight);
    }
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::Delete);
    h.run();
    assert_eq!(text(&h), "def a():\n    total = \n");
    h.state_mut().run(CommandId::DeleteToLineStart);
    h.run();
    assert_eq!(text(&h), "def a():\n    \n");
    h.state_mut().run(CommandId::DeleteToLineStart);
    h.run();
    assert_eq!(text(&h), "def a():\n\n");
    h.state_mut().run(CommandId::Undo);
    h.run();
    assert_eq!(text(&h), "def a():\n    \n");
}

#[test]
fn accents_are_removed_and_characters_transposed() {
    let dir = temp("accents");
    let file = dir.join("noms.txt");
    std::fs::write(&file, "Hélène Garçon\nteh\n").unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_path(file);
    settle(&mut h);
    let text = |h: &egui_kittest::Harness<'_, Workbench>| {
        h.state().active_document().unwrap().buffer.text()
    };
    h.key_press_modifiers(Modifiers::SHIFT, Key::End);
    h.run();
    h.state_mut().run(CommandId::RemoveAccents);
    h.run();
    assert_eq!(text(&h), "Helene Garcon\nteh\n");
    h.key_press(Key::ArrowDown);
    h.key_press(Key::End);
    h.run();
    h.state_mut().run(CommandId::TransposeCharacters);
    h.run();
    assert_eq!(text(&h), "Helene Garcon\nthe\n");
    h.state_mut().run(CommandId::Undo);
    h.run();
    assert_eq!(text(&h), "Helene Garcon\nteh\n");
}

#[test]
fn a_list_is_split_into_lines_and_lines_shuffled() {
    let dir = temp("split-items");
    let file = dir.join("app.py");
    std::fs::write(&file, "send(nora, \"a, b\", 3)\n").unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_path(file);
    settle(&mut h);
    let text = |h: &egui_kittest::Harness<'_, Workbench>| {
        h.state().active_document().unwrap().buffer.text()
    };
    for _ in 0..6 {
        h.key_press(Key::ArrowRight);
    }
    h.run();
    h.state_mut().run(CommandId::SplitIntoLines);
    h.run();
    assert_eq!(text(&h), "send(\n    nora,\n    \"a, b\",\n    3\n)\n");
    // Join Lines gives the list back on one line.
    h.state_mut().run(CommandId::Undo);
    h.run();
    assert_eq!(text(&h), "send(nora, \"a, b\", 3)\n");
    // Nothing to split: said so.
    h.key_press(Key::End);
    h.run();
    h.state_mut().run(CommandId::SplitIntoLines);
    h.run();
    let said = h.state().message().unwrap().text.clone();
    assert!(said.contains("No list to split"), "{said}");
    // Shuffled: the same lines, in another order.
    h.state_mut().run(CommandId::SelectAll);
    h.event(egui::Event::Paste("one\ntwo\nthree\nfour".into()));
    h.run();
    h.state_mut().run(CommandId::ShuffleLines);
    h.run();
    let shuffled = text(&h);
    assert_ne!(shuffled, "one\ntwo\nthree\nfour");
    let mut lines: Vec<&str> = shuffled.lines().collect();
    lines.sort();
    assert_eq!(lines, ["four", "one", "three", "two"]);
}

#[test]
fn a_selection_is_escaped_into_a_string_and_back() {
    let dir = temp("escape-string");
    let file = dir.join("main.rs");
    std::fs::write(&file, "").unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_path(file);
    settle(&mut h);
    let text = |h: &egui_kittest::Harness<'_, Workbench>| {
        h.state().active_document().unwrap().buffer.text()
    };
    // Nothing selected: said so.
    h.state_mut().run(CommandId::EscapeString);
    h.run();
    let said = h.state().message().unwrap().text.clone();
    assert!(said.contains("Select the text"), "{said}");
    h.event(egui::Event::Paste("Bonjour \"Nora\",\nprix :\t12 €".into()));
    h.run();
    h.state_mut().run(CommandId::SelectAll);
    h.state_mut().run(CommandId::EscapeString);
    h.run();
    assert_eq!(text(&h), "Bonjour \\\"Nora\\\",\\nprix :\\t12 €");
    h.state_mut().run(CommandId::UnescapeString);
    h.run();
    assert_eq!(text(&h), "Bonjour \"Nora\",\nprix :\t12 €");
    h.state_mut().run(CommandId::UnescapeString);
    h.run();
    let said = h.state().message().unwrap().text.clone();
    assert!(said.contains("No escape"), "{said}");
}

#[test]
fn a_selection_is_summed_and_its_quotes_straightened() {
    let dir = temp("sum-straighten");
    let file = dir.join("notes.txt");
    std::fs::write(&file, "").unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_path(file);
    settle(&mut h);
    let text = |h: &egui_kittest::Harness<'_, Workbench>| {
        h.state().active_document().unwrap().buffer.text()
    };
    // Nothing to add up: said so.
    h.state_mut().run(CommandId::SumSelection);
    h.run();
    let said = h.state().message().unwrap().text.clone();
    assert!(said.contains("No number"), "{said}");
    h.event(egui::Event::Paste(
        "loyer 1,200.50\ncourses -45\nv2 bonus 10\n“Nora” dit « oui »…".into(),
    ));
    h.run();
    // No selection: the whole file is read; the sum is copied.
    h.state_mut().run(CommandId::SumSelection);
    h.run();
    let said = h.state().message().unwrap().text.clone();
    assert!(said.starts_with("3 numbers: sum 1165.5"), "{said}");
    assert_eq!(h.state().clipboard.items().next().unwrap(), "1165.5");
    h.state_mut().run(CommandId::StraightenQuotes);
    h.run();
    assert_eq!(
        text(&h),
        "loyer 1,200.50\ncourses -45\nv2 bonus 10\n\"Nora\" dit \"oui\"..."
    );
    let said = h.state().message().unwrap().text.clone();
    assert!(said.starts_with("5 typographic"), "{said}");
    h.state_mut().run(CommandId::StraightenQuotes);
    h.run();
    let said = h.state().message().unwrap().text.clone();
    assert!(said.contains("No curly quote"), "{said}");
}

#[test]
fn brackets_are_removed_and_a_tag_put_around() {
    let dir = temp("enclose");
    let file = dir.join("index.html");
    std::fs::write(&file, "").unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_path(file);
    settle(&mut h);
    let text = |h: &egui_kittest::Harness<'_, Workbench>| {
        h.state().active_document().unwrap().buffer.text()
    };
    h.event(egui::Event::Paste("<p>Bonjour Nora</p>".into()));
    h.run();
    // Nothing around the caret: said so.
    h.state_mut().run(CommandId::RemoveBrackets);
    h.run();
    let said = h.state().message().unwrap().text.clone();
    assert!(said.contains("No bracket"), "{said}");
    // The caret's line in a div, both names selected: typing renames both.
    h.state_mut().run(CommandId::WrapWithTag);
    h.run();
    assert_eq!(text(&h), "<div>\n    <p>Bonjour Nora</p>\n</div>");
    let said = h.state().message().unwrap().text.clone();
    assert!(said.contains("change together"), "{said}");
    h.event(egui::Event::Text("main".into()));
    h.run();
    assert_eq!(text(&h), "<main>\n    <p>Bonjour Nora</p>\n</main>");
    // Brackets in a script: the closest pair goes.
    h.state_mut().run(CommandId::SelectAll);
    h.event(egui::Event::Paste("total((prix * 2))".into()));
    h.run();
    h.key_press(Key::ArrowLeft);
    h.key_press(Key::ArrowLeft);
    h.key_press(Key::ArrowLeft);
    h.run();
    h.state_mut().run(CommandId::RemoveBrackets);
    h.run();
    assert_eq!(text(&h), "total(prix * 2)");
}

#[test]
fn a_tag_is_removed_and_its_partner_reached() {
    let dir = temp("remove-tag");
    let file = dir.join("index.html");
    std::fs::write(
        &file,
        "<main>\n    <div>\n        <p>Nora <b>Petit</b></p>\n    </div>\n</main>\n",
    )
    .unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_path(file);
    settle(&mut h);
    let text = |h: &egui_kittest::Harness<'_, Workbench>| {
        h.state().active_document().unwrap().buffer.text()
    };
    let caret = |h: &egui_kittest::Harness<'_, Workbench>| {
        let b = &h.state().active_document().unwrap().buffer;
        b.position_of(b.selection().head)
    };
    // Line 2, on `div`: to its closing tag, and back.
    h.key_press(Key::ArrowDown);
    h.key_press(Key::End);
    h.key_press(Key::ArrowLeft);
    h.run();
    h.state_mut().run(CommandId::GoToMatchingTag);
    h.run();
    assert_eq!(caret(&h), (3, 6));
    h.state_mut().run(CommandId::GoToMatchingTag);
    h.run();
    assert_eq!(caret(&h), (1, 5));
    // The div goes, its lines come back one level.
    h.state_mut().run(CommandId::RemoveTag);
    h.run();
    assert_eq!(text(&h), "<main>\n    <p>Nora <b>Petit</b></p>\n</main>\n");
    h.state_mut().run(CommandId::Undo);
    h.run();
    assert!(text(&h).contains("<div>"));
    // Outside every element: said so.
    h.state_mut().run(CommandId::SelectAll);
    h.event(egui::Event::Paste("texte".into()));
    h.run();
    h.state_mut().run(CommandId::RemoveTag);
    h.run();
    let said = h.state().message().unwrap().text.clone();
    assert!(said.contains("No pair of tags"), "{said}");
}

#[test]
fn the_path_is_copied_with_its_lines() {
    let dir = temp("copy-path-line");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    let file = dir.join("src").join("main.rs");
    std::fs::write(&file, "fn main() {\n    let a = 1;\n    let b = 2;\n}\n").unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_folder(dir.clone());
    h.state_mut().open_path(file);
    settle(&mut h);
    let copied = |h: &egui_kittest::Harness<'_, Workbench>| {
        h.state().clipboard.items().next().unwrap().to_owned()
    };
    h.state_mut().run(CommandId::CopyRelativePath);
    h.run();
    assert_eq!(copied(&h), "src/main.rs");
    h.key_press(Key::ArrowDown);
    h.run();
    h.state_mut().run(CommandId::CopyPathAndLine);
    h.run();
    assert_eq!(copied(&h), "src/main.rs:2");
    // Two lines selected down to the start of the next one (Home twice:
    // past the indentation, to the start of the line).
    h.key_press(Key::Home);
    h.key_press(Key::Home);
    h.key_press_modifiers(Modifiers::SHIFT, Key::ArrowDown);
    h.key_press_modifiers(Modifiers::SHIFT, Key::ArrowDown);
    h.run();
    h.state_mut().run(CommandId::CopyPathAndLine);
    h.run();
    assert_eq!(copied(&h), "src/main.rs:2-3");
    let said = h.state().message().unwrap().text.clone();
    assert!(said.contains("Copied: src/main.rs:2-3"), "{said}");
}

#[test]
fn the_selection_grows_over_an_element() {
    let dir = temp("grow-element");
    let file = dir.join("index.html");
    std::fs::write(&file, "<p>Bonjour <b>Nora</b> Petit</p>\n").unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_path(file);
    settle(&mut h);
    let selected = |h: &egui_kittest::Harness<'_, Workbench>| {
        h.state().active_document().unwrap().buffer.selected_text()
    };
    for _ in 0..16 {
        h.key_press(Key::ArrowRight);
    }
    h.run();
    let mut steps = Vec::new();
    for _ in 0..4 {
        h.state_mut().run(CommandId::ExpandSelection);
        h.run();
        steps.push(selected(&h));
    }
    assert_eq!(
        steps,
        [
            "Nora",
            "<b>Nora</b>",
            "Bonjour <b>Nora</b> Petit",
            "<p>Bonjour <b>Nora</b> Petit</p>"
        ]
    );
}

#[test]
fn rows_are_sorted_by_a_column_and_lines_numbered() {
    let dir = temp("sort-column");
    let file = dir.join("clients.csv");
    std::fs::write(
        &file,
        "nom,ville,commandes\nNora,Lyon,12\nLéa,Paris,3\nZoé,Annecy,40\n",
    )
    .unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_path(file);
    settle(&mut h);
    let text = |h: &egui_kittest::Harness<'_, Workbench>| {
        h.state().active_document().unwrap().buffer.text()
    };
    // The caret in the orders of Nora: by their number, the header on top.
    h.key_press(Key::ArrowDown);
    h.key_press(Key::End);
    h.run();
    h.state_mut().run(CommandId::SortLinesByColumn);
    h.run();
    assert_eq!(
        text(&h),
        "nom,ville,commandes\nLéa,Paris,3\nNora,Lyon,12\nZoé,Annecy,40\n"
    );
    // The town, from the menu: Edit, Transform.
    h.key_press(Key::ArrowDown);
    h.key_press(Key::Home);
    h.key_press(Key::ArrowRight);
    h.key_press(Key::ArrowRight);
    h.key_press(Key::ArrowRight);
    h.key_press(Key::ArrowRight);
    h.key_press(Key::ArrowRight);
    h.key_press(Key::ArrowRight);
    h.run();
    h.state_mut().run(CommandId::SortLinesByColumn);
    h.run();
    assert_eq!(
        text(&h),
        "nom,ville,commandes\nZoé,Annecy,40\nNora,Lyon,12\nLéa,Paris,3\n"
    );
    // One value only: said so.
    h.state_mut().run(CommandId::SelectAll);
    h.event(egui::Event::Paste("a,1\nb,1".into()));
    h.run();
    h.state_mut().run(CommandId::SortLinesByColumn);
    h.run();
    let said = h.state().message().unwrap().text.clone();
    assert!(said.contains("same value"), "{said}");
    // Numbered, then numbered again.
    h.state_mut().run(CommandId::SelectAll);
    h.event(egui::Event::Paste("Lait\nPain\n3. Œufs".into()));
    h.run();
    h.state_mut().run(CommandId::SelectAll);
    h.state_mut().run(CommandId::NumberLines);
    h.run();
    assert_eq!(text(&h), "1. Lait\n2. Pain\n3. Œufs");
}

#[test]
fn the_columns_of_a_csv_line_up_and_close_up() {
    let dir = temp("align-columns");
    let file = dir.join("clients.csv");
    std::fs::write(
        &file,
        "nom,ville,commandes\nNora Petit,Lyon,12\nLéa,Saint-Étienne,3\n",
    )
    .unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_path(file);
    settle(&mut h);
    let text = |h: &egui_kittest::Harness<'_, Workbench>| {
        h.state().active_document().unwrap().buffer.text()
    };
    h.state_mut().run(CommandId::AlignColumns);
    h.run();
    assert_eq!(
        text(&h),
        "nom,        ville,         commandes\nNora Petit, Lyon,          12\nLéa,        Saint-Étienne, 3\n"
    );
    h.state_mut().run(CommandId::ShrinkColumns);
    h.run();
    assert_eq!(
        text(&h),
        "nom,ville,commandes\nNora Petit,Lyon,12\nLéa,Saint-Étienne,3\n"
    );
    // Prose has no columns: said so.
    h.state_mut().run(CommandId::SelectAll);
    h.event(egui::Event::Paste("Bonjour".into()));
    h.run();
    h.state_mut().run(CommandId::AlignColumns);
    h.run();
    let said = h.state().message().unwrap().text.clone();
    assert!(said.contains("No columns"), "{said}");
}

#[test]
fn csv_rows_become_a_markdown_table_and_back() {
    let dir = temp("markdown-table");
    let file = dir.join("ventes.md");
    let csv =
        "Nos ventes :\n\nclient,ville,montant\nNora Petit,Lyon,1480.50\nLéa,Paris,9\n\nFin.\n";
    std::fs::write(&file, csv).unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_path(file);
    settle(&mut h);
    let text = |h: &egui_kittest::Harness<'_, Workbench>| {
        h.state().active_document().unwrap().buffer.text()
    };
    // The caret in the rows: only they become a table.
    let at = csv.find("Nora").unwrap();
    let d = h.state_mut().active_document_mut().unwrap();
    d.buffer.set_caret(at, false);
    h.state_mut().run(CommandId::ToMarkdownTable);
    h.run();
    assert_eq!(
        text(&h),
        "Nos ventes :\n\n| client     | ville | montant |\n| ---------- | ----- | ------: |\n| Nora Petit | Lyon  | 1480.50 |\n| Léa        | Paris |       9 |\n\nFin.\n"
    );
    // A table already: said so.
    h.state_mut().run(CommandId::ToMarkdownTable);
    h.run();
    let said = h.state().message().unwrap().text.clone();
    assert!(said.contains("No columns"), "{said}");
    // And back to CSV from inside the table.
    let at = text(&h).find("Léa").unwrap();
    let d = h.state_mut().active_document_mut().unwrap();
    d.buffer.set_caret(at, false);
    h.state_mut().run(CommandId::MarkdownTableToCsv);
    h.run();
    assert_eq!(text(&h), csv);
    // Prose is no table.
    let d = h.state_mut().active_document_mut().unwrap();
    d.buffer.set_caret(0, false);
    h.state_mut().run(CommandId::MarkdownTableToCsv);
    h.run();
    let said = h.state().message().unwrap().text.clone();
    assert!(said.contains("No Markdown table"), "{said}");
    assert_eq!(text(&h), csv);
}

#[test]
fn a_markdown_table_gets_rows_and_columns() {
    let dir = temp("markdown-table-edit");
    let file = dir.join("clients.md");
    let start = "Clients :\n\n| Nom | Ville |\n| --- | --- |\n| Nora Petit | Lyon |\n";
    std::fs::write(&file, start).unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_path(file);
    settle(&mut h);
    let text = |h: &egui_kittest::Harness<'_, Workbench>| {
        h.state().active_document().unwrap().buffer.text()
    };
    // The caret in « Nora Petit »: a row under it, the caret in it.
    let d = h.state_mut().active_document_mut().unwrap();
    let at = d.buffer.position_at(4, 4);
    d.buffer.set_caret(at, false);
    h.state_mut().run(CommandId::MarkdownTableInsertRow);
    h.run();
    assert_eq!(
        text(&h),
        "Clients :\n\n| Nom        | Ville |\n| ---------- | ----- |\n| Nora Petit | Lyon  |\n|            |       |\n"
    );
    h.event(egui::Event::Text("Léa".into()));
    h.run();
    assert!(text(&h).contains("\n| Léa  "), "{}", text(&h));
    // A column after the first, its title typed over; the table laid out
    // again.
    h.state_mut().run(CommandId::MarkdownTableInsertColumn);
    h.run();
    h.event(egui::Event::Text("E-mail".into()));
    h.run();
    assert_eq!(
        text(&h),
        "Clients :\n\n| Nom        | E-mail | Ville |\n| ---------- | ------ | ----- |\n| Nora Petit |        | Lyon  |\n| Léa        |        |       |\n"
    );
    // The caret in « Ville »: that column goes.
    let d = h.state_mut().active_document_mut().unwrap();
    let at = d.buffer.position_at(2, 25);
    d.buffer.set_caret(at, false);
    h.state_mut().run(CommandId::MarkdownTableDeleteColumn);
    h.run();
    assert_eq!(
        text(&h),
        "Clients :\n\n| Nom        | E-mail |\n| ---------- | ------ |\n| Nora Petit |        |\n| Léa        |        |\n"
    );
    // Out of the table: said so.
    let d = h.state_mut().active_document_mut().unwrap();
    d.buffer.set_caret(0, false);
    h.state_mut().run(CommandId::MarkdownTableInsertColumn);
    h.run();
    let said = h.state().message().unwrap().text.clone();
    assert!(said.contains("No Markdown table"), "{said}");
}

#[test]
fn tab_fills_a_markdown_table_cell_after_cell() {
    let dir = temp("markdown-table-tab");
    let file = dir.join("equipe.md");
    std::fs::write(
        &file,
        "| Nom | Ville |\n| --- | --- |\n| Nora Petit | Lyon |\n\nFin.\n",
    )
    .unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_path(file);
    settle(&mut h);
    let text = |h: &egui_kittest::Harness<'_, Workbench>| {
        h.state().active_document().unwrap().buffer.text()
    };
    // At the end of the last cell: Tab makes a row, typing fills it.
    let d = h.state_mut().active_document_mut().unwrap();
    let at = d.buffer.position_at(2, 19);
    d.buffer.set_caret(at, false);
    h.run();
    h.key_press(Key::Tab);
    h.event(Event::Text("Léa Martin".into()));
    h.key_press(Key::Tab);
    h.event(Event::Text("Paris".into()));
    h.key_press(Key::Tab);
    h.run();
    assert_eq!(
        text(&h),
        "| Nom        | Ville |\n| ---------- | ----- |\n| Nora Petit | Lyon  |\n| Léa Martin | Paris |\n|            |       |\n\nFin.\n"
    );
    // Shift+Tab goes back and selects the cell: typing replaces it.
    h.key_press_modifiers(Modifiers::SHIFT, Key::Tab);
    h.event(Event::Text("Nice".into()));
    h.run();
    assert!(text(&h).contains("| Léa Martin | Nice |"), "{}", text(&h));
    // Out of a table, Tab indents as before.
    let d = h.state_mut().active_document_mut().unwrap();
    let end = d.buffer.text().chars().count();
    d.buffer.set_caret(end - 5, false);
    h.run();
    h.key_press(Key::Tab);
    h.run();
    assert!(text(&h).ends_with("\n    Fin.\n"), "{}", text(&h));
}

#[test]
fn a_markdown_column_is_aligned_and_moved() {
    let dir = temp("markdown-table-align");
    let file = dir.join("ventes.md");
    std::fs::write(
        &file,
        "| Montant | Client |\n| --- | --- |\n| 1480.50 | Nora Petit |\n| 9 | Léa |\n",
    )
    .unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_path(file);
    settle(&mut h);
    let text = |h: &egui_kittest::Harness<'_, Workbench>| {
        h.state().active_document().unwrap().buffer.text()
    };
    // The caret in « Montant »: left, center, then right.
    let d = h.state_mut().active_document_mut().unwrap();
    let at = d.buffer.position_at(0, 3);
    d.buffer.set_caret(at, false);
    for _ in 0..3 {
        h.state_mut().run(CommandId::MarkdownTableAlignColumn);
        h.run();
    }
    assert_eq!(
        text(&h),
        "| Montant | Client     |\n| ------: | ---------- |\n| 1480.50 | Nora Petit |\n|       9 | Léa        |\n"
    );
    // Moved to the right, its alignment with it; the caret follows.
    h.state_mut().run(CommandId::MarkdownTableMoveColumnRight);
    h.run();
    assert_eq!(
        text(&h),
        "| Client     | Montant |\n| ---------- | ------: |\n| Nora Petit | 1480.50 |\n| Léa        |       9 |\n"
    );
    h.state_mut().run(CommandId::MarkdownTableMoveColumnRight);
    h.run();
    let said = h.state().message().unwrap().text.clone();
    assert!(said.contains("edge"), "{said}");
    h.state_mut().run(CommandId::MarkdownTableMoveColumnLeft);
    h.run();
    assert!(
        text(&h).starts_with("| Montant | Client     |"),
        "{}",
        text(&h)
    );
}

#[test]
fn a_markdown_table_is_sorted_by_its_column() {
    let dir = temp("markdown-table-sort");
    let file = dir.join("ventes.md");
    std::fs::write(&file, "| Client | Montant |\n| --- | ---: |\n| Nora Petit | 1480.50 |\n| Sam Leroy | 240 |\n| Tom Bernard | 9 |\n\nFin.\n").unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_path(file);
    settle(&mut h);
    let text = |h: &egui_kittest::Harness<'_, Workbench>| {
        h.state().active_document().unwrap().buffer.text()
    };
    // The caret in « Montant »: smallest first, then the other way.
    let d = h.state_mut().active_document_mut().unwrap();
    let at = d.buffer.position_at(3, 15);
    d.buffer.set_caret(at, false);
    h.state_mut().run(CommandId::MarkdownTableSortByColumn);
    h.run();
    assert_eq!(
        text(&h),
        "| Client      | Montant |\n| ----------- | ------: |\n| Tom Bernard |       9 |\n| Sam Leroy   |     240 |\n| Nora Petit  | 1480.50 |\n\nFin.\n"
    );
    h.state_mut().run(CommandId::MarkdownTableSortByColumn);
    h.run();
    assert!(
        text(&h).contains(
            "| Nora Petit  | 1480.50 |\n| Sam Leroy   |     240 |\n| Tom Bernard |       9 |"
        ),
        "{}",
        text(&h)
    );
    // Escape leaves the keys to the text: typing goes on in the editor.
    h.run();
    h.key_press(Key::Escape);
    h.event(Event::Text("Total ".into()));
    h.run();
    assert!(text(&h).contains("Total "), "{}", text(&h));
}

#[test]
fn markdown_tasks_are_ticked_in_the_text_and_in_the_preview() {
    let dir = temp("markdown-tasks");
    let file = dir.join("courses.md");
    std::fs::write(&file, "# Courses\n\n- [ ] pain\n- [x] lait\n- [ ] beurre\n").unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_path(file);
    settle(&mut h);
    let text = |h: &egui_kittest::Harness<'_, Workbench>| {
        h.state().active_document().unwrap().buffer.text()
    };
    // The command ticks the task of the caret, then unticks it.
    let d = h.state_mut().active_document_mut().unwrap();
    let at = d.buffer.position_at(2, 8);
    d.buffer.set_caret(at, false);
    h.state_mut().run(CommandId::MarkdownToggleTask);
    h.run();
    assert_eq!(
        text(&h),
        "# Courses\n\n- [x] pain\n- [x] lait\n- [ ] beurre\n"
    );
    let caret = h.state().active_document().unwrap().buffer.caret_position();
    assert_eq!(caret, (2, 8));
    h.state_mut().run(CommandId::MarkdownToggleTask);
    h.run();
    assert_eq!(
        text(&h),
        "# Courses\n\n- [ ] pain\n- [x] lait\n- [ ] beurre\n"
    );
    // On a title, nothing changes.
    let d = h.state_mut().active_document_mut().unwrap();
    d.buffer.set_caret(0, false);
    h.state_mut().run(CommandId::MarkdownToggleTask);
    h.run();
    assert_eq!(
        text(&h),
        "# Courses\n\n- [ ] pain\n- [x] lait\n- [ ] beurre\n"
    );
    // A click on a box of the preview ticks it in the text; the caret stays.
    h.state_mut().run(CommandId::MarkdownPreview);
    h.run();
    h.run();
    h.get(
        egui_kittest::kittest::by()
            .role(Role::CheckBox)
            .label("beurre"),
    )
    .click();
    h.run();
    assert_eq!(
        text(&h),
        "# Courses\n\n- [ ] pain\n- [x] lait\n- [x] beurre\n"
    );
    h.get(
        egui_kittest::kittest::by()
            .role(Role::CheckBox)
            .label("lait"),
    )
    .click();
    h.run();
    assert_eq!(
        text(&h),
        "# Courses\n\n- [ ] pain\n- [ ] lait\n- [x] beurre\n"
    );
    let caret = h.state().active_document().unwrap().buffer.caret_position();
    assert_eq!(caret, (0, 0));
    // Undone one click at a time.
    h.state_mut().active_document_mut().unwrap().buffer.undo();
    assert_eq!(
        text(&h),
        "# Courses\n\n- [ ] pain\n- [x] lait\n- [x] beurre\n"
    );
}

#[test]
fn a_markdown_list_is_renumbered_and_titles_change_level() {
    let dir = temp("markdown-renumber");
    let file = dir.join("plan.md");
    std::fs::write(
        &file,
        "## Plan\n\n1. Ouvrir\n3. Lire\n2. Fermer\n\n### Notes\n\nNora Petit\n",
    )
    .unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_path(file);
    settle(&mut h);
    let text = |h: &egui_kittest::Harness<'_, Workbench>| {
        h.state().active_document().unwrap().buffer.text()
    };
    // The list is numbered again; the caret stays in its word.
    let d = h.state_mut().active_document_mut().unwrap();
    let at = d.buffer.position_at(4, 5);
    d.buffer.set_caret(at, false);
    h.state_mut().run(CommandId::MarkdownRenumberList);
    h.run();
    assert_eq!(
        text(&h),
        "## Plan\n\n1. Ouvrir\n2. Lire\n3. Fermer\n\n### Notes\n\nNora Petit\n"
    );
    assert_eq!(
        h.state().active_document().unwrap().buffer.caret_position(),
        (4, 5)
    );
    // Not in a list: nothing changes.
    let d = h.state_mut().active_document_mut().unwrap();
    let at = d.buffer.position_at(8, 0);
    d.buffer.set_caret(at, false);
    h.state_mut().run(CommandId::MarkdownRenumberList);
    h.run();
    assert!(text(&h).contains("3. Fermer"));
    // All the titles of the document, one level up, then down again.
    let d = h.state_mut().active_document_mut().unwrap();
    let end = d.buffer.text().chars().count();
    d.buffer.select(0, end);
    h.state_mut().run(CommandId::MarkdownPromoteHeading);
    h.run();
    assert!(text(&h).starts_with("# Plan\n"), "{}", text(&h));
    assert!(text(&h).contains("\n## Notes\n"));
    // # can go no higher: nothing moves.
    h.state_mut().run(CommandId::MarkdownPromoteHeading);
    h.run();
    assert!(text(&h).starts_with("# Plan\n"));
    assert!(text(&h).contains("\n## Notes\n"));
    h.state_mut().run(CommandId::MarkdownDemoteHeading);
    h.run();
    assert!(text(&h).starts_with("## Plan\n"));
    assert!(text(&h).contains("\n### Notes\n"));
}

#[test]
fn a_footnote_is_inserted_and_shown_at_the_bottom_of_the_preview() {
    let dir = temp("markdown-footnote");
    let file = dir.join("lettre.md");
    std::fs::write(&file, "# Lettre\n\nNora Petit écrit.\n").unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_path(file);
    settle(&mut h);
    let text = |h: &egui_kittest::Harness<'_, Workbench>| {
        h.state().active_document().unwrap().buffer.text()
    };
    // The reference after the word, the note at the end, the caret in it.
    let d = h.state_mut().active_document_mut().unwrap();
    let at = d.buffer.position_at(2, 10);
    d.buffer.set_caret(at, false);
    h.state_mut().run(CommandId::MarkdownInsertFootnote);
    h.run();
    assert_eq!(text(&h), "# Lettre\n\nNora Petit[^1] écrit.\n\n[^1]: \n");
    let caret = h.state().active_document().unwrap().buffer.caret_position();
    assert_eq!(caret, (4, 6));
    h.state_mut()
        .active_document_mut()
        .unwrap()
        .buffer
        .insert("nora@example.com");
    // A second one takes the next number, under the first.
    let d = h.state_mut().active_document_mut().unwrap();
    let at = d.buffer.position_at(0, 8);
    d.buffer.set_caret(at, false);
    h.state_mut().run(CommandId::MarkdownInsertFootnote);
    h.run();
    assert_eq!(
        text(&h),
        "# Lettre[^2]\n\nNora Petit[^1] écrit.\n\n[^1]: nora@example.com\n[^2]: \n"
    );
    // In the preview, the notes are at the bottom; ↩ goes back to where
    // the note is referred to.
    h.state_mut().run(CommandId::MarkdownPreview);
    h.run();
    h.run();
    h.get_by_label("nora@example.com");
    let back = h.state().strings().markdown_footnote_back;
    // Numbered in the order they are referred to: the note of the title
    // first, its ↩ back to line 0; then the other, back to line 2.
    let links: Vec<_> = h
        .query_all(egui_kittest::kittest::by().role(Role::Link).label(back))
        .collect();
    assert_eq!(links.len(), 2);
    links[1].click();
    h.run();
    let caret = h.state().active_document().unwrap().buffer.caret_position();
    assert_eq!(caret.0, 2);
}

#[test]
fn broken_markdown_links_are_among_the_problems() {
    let dir = temp("markdown-links");
    std::fs::create_dir_all(dir.join("docs")).unwrap();
    std::fs::write(dir.join("docs/guide.md"), "# Guide\n\n## Installer\n").unwrap();
    let file = dir.join("notes.md");
    std::fs::write(
        &file,
        "# Notes de Nora Petit\n\n[guide](docs/guide.md#installer) [plan](#plan) [contact](mailto:nora@example.com)\n",
    )
    .unwrap();
    let replace_all = |h: &mut egui_kittest::Harness<'_, Workbench>, text: &str| {
        let d = h.state_mut().active_document_mut().unwrap();
        let end = d.buffer.text().chars().count();
        d.buffer.select(0, end);
        d.buffer.insert(text);
    };
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_path(file);
    settle(&mut h);
    h.run_steps(3);
    // A title this document does not have.
    assert_eq!(h.state().problem_counts(), (0, 1));
    // Written, the title is found; a file that is not there is not.
    replace_all(
        &mut h,
        "# Notes\n\n## Plan\n\n[plan](#plan) [guide](docs/guide.md#installer) [vieux](docs/ancien.md) [fin](docs/guide.md#fin)\n",
    );
    h.run_steps(3);
    assert_eq!(h.state().problem_counts(), (0, 2));
    replace_all(&mut h, "# Notes\n\n[guide](docs/guide.md)\n");
    h.run_steps(3);
    assert_eq!(h.state().problem_counts(), (0, 0));
    // Broken again, then closed: its problems go with it.
    replace_all(&mut h, "[perdu](#nulle-part)\n");
    h.run_steps(3);
    assert_eq!(h.state().problem_counts(), (0, 1));
    h.state_mut().run(CommandId::Save);
    settle(&mut h);
    h.state_mut().run(CommandId::CloseTab);
    h.run_steps(3);
    assert_eq!(h.state().problem_counts(), (0, 0));
}

#[test]
fn a_broken_markdown_link_is_fixed_from_its_actions() {
    let dir = temp("markdown-link-fix");
    std::fs::create_dir_all(dir.join("docs")).unwrap();
    std::fs::write(dir.join("docs/guide.md"), "# Guide\n\n## Installer\n").unwrap();
    let file = dir.join("notes.md");
    std::fs::write(
        &file,
        "# Notes de Nora Petit\n\n## Plan\n\nVoir le [plan](#pln), le [guide](docs/gide.md) et [la suite](suite.md).\n",
    )
    .unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_path(file);
    settle(&mut h);
    h.run_steps(3);
    assert_eq!(h.state().problem_counts(), (0, 3));
    let text = |h: &egui_kittest::Harness<'_, Workbench>| {
        h.state().active_document().unwrap().buffer.text()
    };
    let caret_on = |h: &mut egui_kittest::Harness<'_, Workbench>, word: &str| {
        let d = h.state_mut().active_document_mut().unwrap();
        let t = d.buffer.text();
        let at = t[..t.find(word).unwrap()].chars().count() + 1;
        d.buffer.set_caret(at, false);
    };
    // The closest title, then the closest file: the first fix of each.
    caret_on(&mut h, "#pln");
    h.state_mut().run(CommandId::CodeAction);
    h.run();
    assert!(h.state().palette_is_open());
    h.get_by_label("Link to #plan");
    h.key_press(Key::Enter);
    h.run();
    caret_on(&mut h, "docs/gide.md");
    h.state_mut().run(CommandId::CodeAction);
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(
        text(&h),
        "# Notes de Nora Petit\n\n## Plan\n\nVoir le [plan](#plan), le [guide](docs/guide.md) et [la suite](suite.md).\n"
    );
    // A page that is not there is made.
    caret_on(&mut h, "suite.md");
    h.state_mut().run(CommandId::CodeAction);
    h.run();
    h.get_by_label("Create the file suite.md").click();
    h.run_steps(3);
    assert_eq!(
        std::fs::read_to_string(dir.join("suite.md")).unwrap(),
        "# suite\n"
    );
    assert_eq!(h.state().problem_counts(), (0, 0));
}

#[test]
fn markdown_links_follow_a_file_renamed_in_the_explorer() {
    let dir = std::fs::canonicalize(temp("markdown-follow")).unwrap();
    std::fs::create_dir_all(dir.join("docs")).unwrap();
    std::fs::write(dir.join("docs/guide.md"), "# Guide\n\n## Installer\n").unwrap();
    std::fs::write(
        dir.join("README.md"),
        "# Projet de Nora Petit\n\nLire le [guide](docs/guide.md#installer).\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("docs/notes.md"),
        "Voir [le guide](guide.md) et [le projet](../README.md).\n",
    )
    .unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().open_path(dir.join("docs/notes.md"));
    settle(&mut h);
    // The folder of the open document is open in the explorer.
    h.get_by_role_and_label(Role::Button, "guide.md")
        .click_secondary();
    h.run();
    h.get_by_label("Rename…").click();
    h.run();
    h.event(Event::Text("manuel".into()));
    h.run();
    h.key_press(Key::Enter);
    settle(&mut h);
    assert!(dir.join("docs/manuel.md").is_file());
    // On the disk, and in the open document.
    assert_eq!(
        std::fs::read_to_string(dir.join("README.md")).unwrap(),
        "# Projet de Nora Petit\n\nLire le [guide](docs/manuel.md#installer).\n"
    );
    let notes = h.state().active_document().unwrap().buffer.text();
    assert_eq!(
        notes,
        "Voir [le guide](manuel.md) et [le projet](../README.md).\n"
    );
    let said = h.state().message().unwrap().text.clone();
    assert_eq!(said, "Markdown links updated: 2 (files: 2).");
}

#[test]
fn the_titles_are_offered_after_a_hash_in_a_markdown_link() {
    let dir = temp("markdown-anchors");
    std::fs::create_dir_all(dir.join("docs")).unwrap();
    std::fs::write(
        dir.join("docs/guide.md"),
        "# Guide\n\n## Installer\n\n## Configurer\n",
    )
    .unwrap();
    let file = dir.join("notes.md");
    std::fs::write(
        &file,
        "# Notes de Nora Petit\n\n## Plan\n\n## Plan\n\nVoir le [plan](",
    )
    .unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_path(file);
    settle(&mut h);
    let end = |h: &mut egui_kittest::Harness<'_, Workbench>| {
        let d = h.state_mut().active_document_mut().unwrap();
        let n = d.buffer.text().chars().count();
        d.buffer.set_caret(n, false);
    };
    end(&mut h);
    // The titles of the document, the repeated one numbered as GitHub does.
    h.event(Event::Text("#".into()));
    h.run();
    h.get_by_role_and_label(Role::ListItem, "notes-de-nora-petit");
    h.get_by_role_and_label(Role::ListItem, "plan");
    h.get_by_role_and_label(Role::ListItem, "plan-1");
    h.event(Event::Text("pla".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run_steps(2);
    let text = h.state().active_document().unwrap().buffer.text();
    assert!(text.ends_with("Voir le [plan](#plan"), "{text}");
    // Those of another Markdown file.
    h.state_mut()
        .active_document_mut()
        .unwrap()
        .buffer
        .insert(") et [guide](docs/guide.md");
    h.run();
    end(&mut h);
    h.event(Event::Text("#".into()));
    h.run();
    h.get_by_role_and_label(Role::ListItem, "installer");
    h.get_by_role_and_label(Role::ListItem, "configurer");
    h.event(Event::Text("conf".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run_steps(2);
    let text = h.state().active_document().unwrap().buffer.text();
    assert!(text.contains("[guide](docs/guide.md#configurer"), "{text}");
}

#[test]
fn a_markdown_link_leads_to_its_title_and_shows_it() {
    let dir = temp("markdown-follow");
    std::fs::create_dir_all(dir.join("docs")).unwrap();
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("docs/guide.md"),
        "# Guide\n\n## Installer\n\n## Configurer\n\nLe fichier de Nora Petit.\n",
    )
    .unwrap();
    std::fs::write(dir.join("src/main.rs"), "fn main() {\n    run();\n}\n").unwrap();
    let file = dir.join("notes.md");
    let text = "# Notes de Nora Petit\n\n## Plan\n\nUn texte.\n\n## Contact\n\nnora@example.com\n\nVoir le [plan](#plan), le [guide](docs/guide.md#configurer), la note[^1] et [main](src/main.rs#L2).\n\n[^1]: Une note.\n";
    std::fs::write(&file, text).unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_path(file.clone());
    settle(&mut h);
    let caret_on = |h: &mut egui_kittest::Harness<'_, Workbench>, what: &str| {
        let at = text[..text.find(what).unwrap()].chars().count() + 1;
        let d = h.state_mut().active_document_mut().unwrap();
        d.buffer.set_caret(at, false);
    };
    let line = |h: &egui_kittest::Harness<'_, Workbench>| {
        let d = h.state().active_document().unwrap();
        d.buffer.rope().char_to_line(d.buffer.selection().head)
    };
    // The passage of the title, when the caret rests on the link.
    caret_on(&mut h, "[plan]");
    h.state_mut().run(CommandId::ShowHover);
    h.run();
    h.get_by_label_contains("Un texte.");
    // F12 leads to the title of this document, then to the note.
    h.state_mut().run(CommandId::GoToDefinition);
    h.run();
    assert_eq!(line(&h), 2);
    caret_on(&mut h, "[^1] et");
    h.state_mut().run(CommandId::GoToDefinition);
    h.run();
    assert_eq!(line(&h), 12);
    // To the title of another file, opened.
    caret_on(&mut h, "[guide]");
    h.state_mut().run(CommandId::OpenLink);
    settle(&mut h);
    let d = h.state().active_document().unwrap();
    assert!(d.path.as_ref().unwrap().ends_with("docs/guide.md"));
    assert_eq!(line(&h), 4);
    // To a line of code, written as GitHub writes it.
    h.state_mut().open_path(file);
    settle(&mut h);
    caret_on(&mut h, "[main]");
    h.state_mut().run(CommandId::GoToDefinition);
    settle(&mut h);
    let d = h.state().active_document().unwrap();
    assert!(d.path.as_ref().unwrap().ends_with("src/main.rs"));
    assert_eq!(line(&h), 1);
}

#[test]
fn the_links_to_a_markdown_title_are_listed_and_the_preview_opens_them_there() {
    let dir = temp("markdown-uses");
    std::fs::create_dir_all(dir.join("docs")).unwrap();
    let guide = dir.join("guide.md");
    std::fs::write(
        &guide,
        "# Guide de Nora Petit\n\n## Installer\n\n## Configurer\n\nPlus haut : [installer](#installer).\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("README.md"),
        "# Projet\n\nLire [la configuration](guide.md#configurer) et [le guide](guide.md).\n\n```\n[pas un lien](guide.md#configurer)\n```\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("docs/notes.md"),
        "# Notes\n\n[ici](../guide.md#Configurer)\n\nEt [là](https://example.com/guide.md#configurer).\n",
    )
    .unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().open_path(guide.clone());
    settle(&mut h);
    let go_to = |h: &mut egui_kittest::Harness<'_, Workbench>, line: usize| {
        let d = h.state_mut().active_document_mut().unwrap();
        let at = d.buffer.position_at(line, 3);
        d.buffer.set_caret(at, false);
    };
    // On a title: the links that lead to it, in the whole project.
    go_to(&mut h, 4);
    h.state_mut().run(CommandId::FindReferences);
    h.run();
    h.get_by_label("Uses of “Configurer” (2)");
    h.get_by_label_contains("Lire [la configuration](guide.md#configurer)");
    h.get_by_label_contains("[ici](../guide.md#Configurer)");
    h.key_press(Key::Escape);
    h.run();
    // Elsewhere: the links that lead to the file.
    go_to(&mut h, 1);
    h.state_mut().run(CommandId::FindReferences);
    h.run();
    h.get_by_label("Uses of “guide.md” (3)");
    h.get_by_label_contains("[ici]").click();
    settle(&mut h);
    let d = h.state().active_document().unwrap();
    assert!(d.path.as_ref().unwrap().ends_with("docs/notes.md"));
    assert_eq!(d.buffer.caret_position().0, 2);
    // In the preview, a link to a title of another file opens it there.
    h.state_mut().run(CommandId::MarkdownPreview);
    h.run();
    h.run();
    h.get_by_role_and_label(Role::Label, "ici").click();
    settle(&mut h);
    let d = h.state().active_document().unwrap();
    assert!(d.path.as_ref().unwrap().ends_with("guide.md"));
    assert_eq!(d.buffer.caret_position().0, 4);
}

#[test]
fn renaming_a_markdown_title_writes_its_links_again() {
    let dir = temp("markdown-rename-title");
    std::fs::create_dir_all(dir.join("docs")).unwrap();
    let guide = dir.join("guide.md");
    std::fs::write(
        &guide,
        "# Guide de Nora Petit\n\n## Plan\n\n## Plan ##\n\nVoir [le plan](#plan-1) et [plus haut](#plan).\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("README.md"),
        "Lire [le plan](guide.md#plan), [la suite](guide.md#plan-1) et [le guide](guide.md).\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("docs/notes.md"),
        "Voir [ici](../guide.md#Plan).\n\n```\n[pas un lien](../guide.md#plan)\n```\n",
    )
    .unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().open_path(guide.clone());
    settle(&mut h);
    let rename = |h: &mut egui_kittest::Harness<'_, Workbench>, line: usize, name: &str| {
        let d = h.state_mut().active_document_mut().unwrap();
        let at = d.buffer.position_at(line, 4);
        d.buffer.set_caret(at, false);
        h.state_mut().run(CommandId::RenameSymbol);
        h.run();
        h.run();
        h.event(Event::Text(name.into()));
        h.run();
        h.key_press(Key::Enter);
        h.run();
    };
    // The first "Plan" becomes "Introduction": its anchor changes, and the
    // second one, numbered after it before, loses its number.
    rename(&mut h, 2, "Introduction");
    let text = h.state().active_document().unwrap().buffer.text();
    assert_eq!(
        text,
        "# Guide de Nora Petit\n\n## Introduction\n\n## Plan ##\n\nVoir [le plan](#plan) et [plus haut](#introduction).\n"
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("README.md")).unwrap(),
        "Lire [le plan](guide.md#introduction), [la suite](guide.md#plan) et [le guide](guide.md).\n"
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("docs/notes.md")).unwrap(),
        "Voir [ici](../guide.md#introduction).\n\n```\n[pas un lien](../guide.md#plan)\n```\n"
    );
    let said = h.state().message().unwrap().text.clone();
    assert_eq!(said, "Title renamed; links updated: 5 (files: 3).");
    // A closing "##" stays; Ctrl+Z gives the title back.
    rename(&mut h, 4, "Suite");
    let text = h.state().active_document().unwrap().buffer.text();
    assert!(text.contains("## Suite ##\n"), "{text}");
    assert!(text.contains("[le plan](#suite)"), "{text}");
}

#[test]
fn a_file_is_saved_as_it_is_and_the_text_scrolls_a_line_at_a_time() {
    let dir = temp("save-as-it-is");
    let file = dir.join("notes.txt");
    std::fs::write(&file, "Nora Petit\n").unwrap();
    let mut h = harness(Options::default(), vec![]);
    // Only the trimming is checked here, not a formatter that may answer
    // later.
    h.state_mut().change_settings(|s| {
        s.files.trim_trailing_whitespace = true;
        s.editor.format_on_save = false;
    });
    h.state_mut().open_path(file.clone());
    settle(&mut h);
    let d = h.state_mut().active_document_mut().unwrap();
    d.buffer.set_caret(10, false);
    d.buffer.insert("   ");
    // As it is: the spaces at the end of the line stay.
    h.state_mut().run(CommandId::SaveWithoutFormatting);
    settle(&mut h);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "Nora Petit   \n");
    assert!(!h.state().active_document().unwrap().is_dirty());
    // A plain save trims them, as the settings ask.
    h.state_mut()
        .active_document_mut()
        .unwrap()
        .buffer
        .insert("!  ");
    h.state_mut().run(CommandId::Save);
    settle(&mut h);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "Nora Petit   !\n");

    // Ctrl+Down and Ctrl+Up move the text a line, not the caret.
    let long: String = (1..=200).map(|n| format!("ligne {n}\n")).collect();
    let file = dir.join("long.txt");
    std::fs::write(&file, &long).unwrap();
    h.state_mut().open_path(file);
    settle(&mut h);
    let caret = |h: &egui_kittest::Harness<'_, Workbench>| {
        h.state().active_document().unwrap().buffer.caret_position()
    };
    let scrolled = |h: &egui_kittest::Harness<'_, Workbench>| {
        h.state().active_document().unwrap().view.scroll_y
    };
    assert_eq!(scrolled(&h), 0.0);
    for _ in 0..3 {
        h.key_press_modifiers(Modifiers::CTRL, Key::ArrowDown);
        h.run();
    }
    h.run();
    let three = scrolled(&h);
    assert!(three > 0.0, "{three}");
    assert_eq!(caret(&h), (0, 0));
    h.key_press_modifiers(Modifiers::CTRL, Key::ArrowUp);
    h.run();
    h.run();
    let two = scrolled(&h);
    assert!((two - three * 2.0 / 3.0).abs() < 0.5, "{two} {three}");
    assert_eq!(caret(&h), (0, 0));
    // Never above the first line.
    for _ in 0..5 {
        h.state_mut().run(CommandId::ScrollLineUp);
        h.run();
    }
    h.run();
    assert_eq!(scrolled(&h), 0.0);
}

#[test]
fn the_caret_line_comes_to_the_middle_top_and_bottom_and_the_caret_into_the_view() {
    let dir = temp("recenter");
    let file = dir.join("journal.txt");
    let text: String = (1..=300)
        .map(|n| format!("Jour {n} : Nora Petit écrit.\n"))
        .collect();
    std::fs::write(&file, &text).unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_path(file);
    settle(&mut h);
    let view = |h: &egui_kittest::Harness<'_, Workbench>| {
        let v = &h.state().active_document().unwrap().view;
        (v.scroll_y, v.page_height)
    };
    let line = |h: &egui_kittest::Harness<'_, Workbench>| {
        h.state()
            .active_document()
            .unwrap()
            .buffer
            .caret_position()
            .0
    };
    {
        let d = h.state_mut().active_document_mut().unwrap();
        let at = d.buffer.position_at(150, 4);
        d.buffer.set_caret(at, false);
    }
    let press = |h: &mut egui_kittest::Harness<'_, Workbench>, shift: bool| {
        let m = if shift {
            Modifiers::ALT | Modifiers::SHIFT
        } else {
            Modifiers::ALT
        };
        h.key_press_modifiers(m, Key::L);
        h.run();
        h.run();
    };
    // Alt+L: the line of the caret in the middle, at the top, at the bottom.
    press(&mut h, false);
    let (middle, page) = view(&h);
    assert!(page > 100.0, "{page}");
    press(&mut h, false);
    let (top, _) = view(&h);
    let row = top / 150.0;
    assert!(row > 5.0 && row < 40.0, "{row}");
    assert!(
        (middle - (top - (page - row) / 2.0)).abs() < 1.0,
        "{middle} {top}"
    );
    press(&mut h, false);
    let (bottom, _) = view(&h);
    assert!((bottom - (top - page + row)).abs() < 1.0, "{bottom} {top}");
    assert_eq!(line(&h), 150);
    // Then the middle again.
    press(&mut h, false);
    assert!((view(&h).0 - middle).abs() < 1.0);

    // Alt+Shift+L: the caret in the middle of the view, at its top, at its
    // bottom; the text does not move, the column stays.
    let (y, page) = view(&h);
    let first = (y / row).ceil() as usize;
    let last = ((y + page) / row).floor() as usize - 1;
    press(&mut h, true);
    assert_eq!(line(&h), (first + last) / 2);
    press(&mut h, true);
    assert_eq!(line(&h), first);
    press(&mut h, true);
    assert_eq!(line(&h), last);
    assert_eq!(
        h.state()
            .active_document()
            .unwrap()
            .buffer
            .caret_position()
            .1,
        4
    );
    assert!((view(&h).0 - y).abs() < 1.0);
}

#[test]
fn the_caret_jumps_from_paragraph_to_paragraph_and_half_a_page() {
    let dir = temp("paragraphs");
    let file = dir.join("journal.txt");
    // Paragraphs of three lines, a blank line between them: 0-2, 4-6…
    let text: String = (0..100)
        .map(|n| format!("Nora Petit, jour {n}\nelle écrit.\nfin\n\n"))
        .collect();
    std::fs::write(&file, &text).unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_path(file);
    settle(&mut h);
    let caret = |h: &egui_kittest::Harness<'_, Workbench>| {
        h.state().active_document().unwrap().buffer.caret_position()
    };
    let press = |h: &mut egui_kittest::Harness<'_, Workbench>, m: Modifiers, k: Key| {
        h.key_press_modifiers(m, k);
        h.run();
        h.run();
    };
    {
        let d = h.state_mut().active_document_mut().unwrap();
        let at = d.buffer.position_at(1, 3);
        d.buffer.set_caret(at, false);
    }
    // Alt+]: to the blank line after the paragraph, then after the next.
    press(&mut h, Modifiers::ALT, Key::CloseBracket);
    assert_eq!(caret(&h), (3, 0));
    press(&mut h, Modifiers::ALT, Key::CloseBracket);
    assert_eq!(caret(&h), (7, 0));
    // Alt+[: back to the blank line before, then to the start of the text.
    press(&mut h, Modifiers::ALT, Key::OpenBracket);
    assert_eq!(caret(&h), (3, 0));
    press(&mut h, Modifiers::ALT, Key::OpenBracket);
    assert_eq!(caret(&h), (0, 0));
    // With Shift, the paragraph is selected; nothing was typed.
    press(&mut h, Modifiers::ALT | Modifiers::SHIFT, Key::CloseBracket);
    let d = h.state().active_document().unwrap();
    assert_eq!(
        d.buffer.selected_text(),
        "Nora Petit, jour 0\nelle écrit.\nfin\n"
    );
    assert!(!d.is_dirty());
    // Through the palette as well.
    h.state_mut().run(CommandId::NextParagraph);
    h.run();
    assert_eq!(caret(&h), (7, 0));

    // Alt+PageDown: the text and the caret go down half a page together.
    let view = |h: &egui_kittest::Harness<'_, Workbench>| {
        let v = &h.state().active_document().unwrap().view;
        (v.scroll_y, v.page_height)
    };
    let file = dir.join("long.txt");
    let long: String = (0..300)
        .map(|n| format!("ligne {n} de Nora Petit\n"))
        .collect();
    std::fs::write(&file, &long).unwrap();
    h.state_mut().open_path(file);
    settle(&mut h);
    {
        let d = h.state_mut().active_document_mut().unwrap();
        let at = d.buffer.position_at(0, 4);
        d.buffer.set_caret(at, false);
    }
    h.run();
    let (y0, page) = view(&h);
    assert_eq!(y0, 0.0);
    press(&mut h, Modifiers::ALT, Key::PageDown);
    let (y1, _) = view(&h);
    let (line, column) = caret(&h);
    assert!(line > 0 && column == 4, "{line}:{column}");
    let row = y1 / line as f32;
    assert!(
        ((page / row / 2.0).floor() - line as f32).abs() < 0.5,
        "{page} {row} {line}"
    );
    press(&mut h, Modifiers::ALT, Key::PageDown);
    assert_eq!(caret(&h).0, 2 * line);
    assert!((view(&h).0 - 2.0 * y1).abs() < 1.0);
    // And back up; never above the first line.
    press(&mut h, Modifiers::ALT, Key::PageUp);
    press(&mut h, Modifiers::ALT, Key::PageUp);
    press(&mut h, Modifiers::ALT, Key::PageUp);
    assert_eq!(caret(&h), (0, 4));
    assert_eq!(view(&h).0, 0.0);
    assert!(!h.state().active_document().unwrap().is_dirty());
}

#[test]
fn a_paragraph_is_selected_and_moved_above_or_below_its_neighbour() {
    let dir = temp("paragraph-swap");
    let file = dir.join("plan.md");
    std::fs::write(
        &file,
        "Nora Petit\nrelit les notes.\n\nPuis elle\ncorrige un test.\n\nFin.\n",
    )
    .unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_path(file);
    settle(&mut h);
    let text = |h: &egui_kittest::Harness<'_, Workbench>| {
        h.state().active_document().unwrap().buffer.text()
    };
    let press = |h: &mut egui_kittest::Harness<'_, Workbench>, m: Modifiers, k: Key| {
        h.key_press_modifiers(m, k);
        h.run();
        h.run();
    };
    {
        let d = h.state_mut().active_document_mut().unwrap();
        let at = d.buffer.position_at(4, 3);
        d.buffer.set_caret(at, false);
    }
    // Alt+P: the paragraph, then the next one with it; nothing typed.
    press(&mut h, Modifiers::ALT, Key::P);
    let d = h.state().active_document().unwrap();
    assert_eq!(d.buffer.selected_text(), "Puis elle\ncorrige un test.\n");
    press(&mut h, Modifiers::ALT, Key::P);
    let d = h.state().active_document().unwrap();
    assert_eq!(
        d.buffer.selected_text(),
        "Puis elle\ncorrige un test.\n\nFin.\n"
    );
    assert!(!d.is_dirty());

    // Ctrl+Shift+↑: the paragraph goes above the first, the caret with it.
    {
        let d = h.state_mut().active_document_mut().unwrap();
        let at = d.buffer.position_at(4, 3);
        d.buffer.set_caret(at, false);
    }
    press(&mut h, Modifiers::CTRL | Modifiers::SHIFT, Key::ArrowUp);
    assert_eq!(
        text(&h),
        "Puis elle\ncorrige un test.\n\nNora Petit\nrelit les notes.\n\nFin.\n"
    );
    let caret = h.state().active_document().unwrap().buffer.caret_position();
    assert_eq!(caret, (1, 3));
    // Ctrl+Shift+↓ twice: down below the second, then the last.
    press(&mut h, Modifiers::CTRL | Modifiers::SHIFT, Key::ArrowDown);
    h.state_mut().run(CommandId::MoveParagraphDown);
    h.run();
    assert_eq!(
        text(&h),
        "Nora Petit\nrelit les notes.\n\nFin.\n\nPuis elle\ncorrige un test.\n"
    );
    // One step to undo each.
    h.state_mut().run(CommandId::Undo);
    h.run();
    assert!(text(&h).starts_with("Nora Petit\nrelit les notes.\n\nPuis elle"));

    // The search field has the keyboard: the keys are its own, the text
    // of the editor does not move.
    let before = text(&h);
    h.key_press_modifiers(Modifiers::COMMAND, Key::F);
    h.run();
    press(&mut h, Modifiers::CTRL | Modifiers::SHIFT, Key::ArrowUp);
    press(&mut h, Modifiers::ALT, Key::CloseBracket);
    assert_eq!(text(&h), before);
    assert!(h.state().find_query().is_some());
}

#[test]
fn tabs_move_with_the_keyboard_and_those_to_the_right_close() {
    let dir = temp("tabs-move");
    let mut h = harness(Options::default(), vec![]);
    for name in ["a.txt", "b.txt", "c.txt", "d.txt"] {
        let file = dir.join(name);
        std::fs::write(&file, format!("Nora Petit, {name}\n")).unwrap();
        h.state_mut().open_path(file);
        settle(&mut h);
        // Kept as tabs of their own, not previews.
        let i = h.state().documents().len() - 1;
        h.state_mut().keep_tab(i);
    }
    let names = |h: &egui_kittest::Harness<'_, Workbench>| {
        h.state()
            .documents()
            .iter()
            .map(|d| d.title())
            .collect::<Vec<_>>()
            .join(" ")
    };
    let shown =
        |h: &egui_kittest::Harness<'_, Workbench>| h.state().active_document().unwrap().title();
    assert_eq!(names(&h), "a.txt b.txt c.txt d.txt");
    h.state_mut().activate(1);
    h.run();
    // Ctrl+Shift+PageDown: b goes right, and stays shown.
    h.key_press_modifiers(Modifiers::CTRL | Modifiers::SHIFT, Key::PageDown);
    h.run();
    assert_eq!(names(&h), "a.txt c.txt b.txt d.txt");
    assert_eq!(shown(&h), "b.txt");
    // Ctrl+Shift+PageUp three times: to the first place, no further.
    for _ in 0..3 {
        h.key_press_modifiers(Modifiers::CTRL | Modifiers::SHIFT, Key::PageUp);
        h.run();
    }
    assert_eq!(names(&h), "b.txt a.txt c.txt d.txt");
    // A pinned tab is not passed.
    h.state_mut().activate(2);
    h.state_mut().run(CommandId::TogglePinTab);
    h.run();
    assert_eq!(names(&h), "c.txt b.txt a.txt d.txt");
    h.state_mut().activate(1);
    h.state_mut().run(CommandId::MoveTabLeft);
    h.run();
    assert_eq!(names(&h), "c.txt b.txt a.txt d.txt");

    // From the palette: the tabs to the right of b close, not the others.
    h.state_mut().run(CommandId::CloseTabsToRight);
    settle(&mut h);
    assert_eq!(names(&h), "c.txt b.txt");
    assert_eq!(shown(&h), "b.txt");
}

#[test]
fn a_tab_is_reached_by_its_number_and_a_paragraph_duplicated_or_deleted() {
    let dir = temp("tab-number");
    let mut h = harness(Options::default(), vec![]);
    for name in ["a.txt", "b.txt", "c.txt"] {
        let file = dir.join(name);
        std::fs::write(&file, "Nora Petit\nrelit.\n\nFin.\n").unwrap();
        h.state_mut().open_path(file);
        settle(&mut h);
        let i = h.state().documents().len() - 1;
        h.state_mut().keep_tab(i);
    }
    let shown =
        |h: &egui_kittest::Harness<'_, Workbench>| h.state().active_document().unwrap().title();
    let digit = if cfg!(target_os = "macos") {
        Modifiers::CTRL
    } else {
        Modifiers::ALT
    };
    h.key_press_modifiers(digit, Key::Num2);
    h.run();
    assert_eq!(shown(&h), "b.txt");
    // 9: the last tab; a place with no tab changes nothing.
    h.key_press_modifiers(digit, Key::Num9);
    h.run();
    assert_eq!(shown(&h), "c.txt");
    h.key_press_modifiers(digit, Key::Num5);
    h.run();
    assert_eq!(shown(&h), "c.txt");
    h.state_mut().run(CommandId::GoToTab1);
    h.run();
    assert_eq!(shown(&h), "a.txt");
    // Nothing typed in the text by these keys.
    assert!(!h.state().active_document().unwrap().is_dirty());

    // The paragraph doubled below itself, then deleted twice.
    {
        let d = h.state_mut().active_document_mut().unwrap();
        let at = d.buffer.position_at(1, 2);
        d.buffer.set_caret(at, false);
    }
    let text = |h: &egui_kittest::Harness<'_, Workbench>| {
        h.state().active_document().unwrap().buffer.text()
    };
    h.state_mut().run(CommandId::DuplicateParagraph);
    h.run();
    assert_eq!(
        text(&h),
        "Nora Petit\nrelit.\n\nNora Petit\nrelit.\n\nFin.\n"
    );
    let caret = h.state().active_document().unwrap().buffer.caret_position();
    assert_eq!(caret, (4, 2));
    h.state_mut().run(CommandId::DeleteParagraph);
    h.run();
    h.state_mut().run(CommandId::DeleteParagraph);
    h.run();
    assert_eq!(text(&h), "Nora Petit\nrelit.\n");
    h.state_mut().run(CommandId::Undo);
    h.run();
    assert_eq!(text(&h), "Nora Petit\nrelit.\n\nFin.\n");
}

#[test]
fn a_closed_tab_comes_back_in_its_place_and_paragraphs_are_sorted_or_merged() {
    let dir = temp("reopen-place");
    let mut h = harness(Options::default(), vec![]);
    for name in ["a.txt", "b.txt", "c.txt", "d.txt"] {
        let file = dir.join(name);
        std::fs::write(&file, "pear\nnut\n\napple\n\nfig\n").unwrap();
        h.state_mut().open_path(file);
        settle(&mut h);
        let i = h.state().documents().len() - 1;
        h.state_mut().keep_tab(i);
    }
    let names = |h: &egui_kittest::Harness<'_, Workbench>| {
        h.state()
            .documents()
            .iter()
            .map(|d| format!("{}{}", d.title(), if d.pinned { "*" } else { "" }))
            .collect::<Vec<_>>()
            .join(" ")
    };
    // The third tab closed comes back third, not last.
    h.state_mut().activate(2);
    h.state_mut().run(CommandId::CloseTab);
    settle(&mut h);
    assert_eq!(names(&h), "a.txt b.txt d.txt");
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::T);
    settle(&mut h);
    assert_eq!(names(&h), "a.txt b.txt c.txt d.txt");
    assert_eq!(h.state().active_document().unwrap().title(), "c.txt");
    // A pinned tab comes back pinned.
    h.state_mut().run(CommandId::TogglePinTab);
    h.run();
    assert_eq!(names(&h), "c.txt* a.txt b.txt d.txt");
    h.state_mut().run(CommandId::CloseTab);
    settle(&mut h);
    h.state_mut().activate(2);
    h.state_mut().run(CommandId::ReopenClosedTab);
    settle(&mut h);
    assert_eq!(names(&h), "c.txt* a.txt b.txt d.txt");

    // From the palette: the paragraphs of the file are sorted, then the
    // other way; the caret's paragraph joins the next one.
    let text = |h: &egui_kittest::Harness<'_, Workbench>| {
        h.state().active_document().unwrap().buffer.text()
    };
    h.state_mut().activate(1);
    h.state_mut().run(CommandId::SortParagraphs);
    h.run();
    assert_eq!(text(&h), "apple\n\nfig\n\npear\nnut\n");
    let d = h.state_mut().active_document_mut().unwrap();
    d.buffer.set_caret(0, false);
    h.state_mut().run(CommandId::SortParagraphs);
    h.run();
    assert_eq!(text(&h), "pear\nnut\n\nfig\n\napple\n");
    let d = h.state_mut().active_document_mut().unwrap();
    d.buffer.set_caret(1, false);
    h.state_mut().run(CommandId::MergeParagraphs);
    h.run();
    assert_eq!(text(&h), "pear\nnut\nfig\n\napple\n");
    h.state_mut().run(CommandId::Undo);
    h.run();
    assert_eq!(text(&h), "pear\nnut\n\nfig\n\napple\n");
}

#[test]
fn tabs_closed_together_come_back_together_and_one_is_picked_from_a_list() {
    let dir = temp("reopen-group");
    let mut h = harness(Options::default(), vec![]);
    for name in ["a.txt", "b.txt", "c.txt", "d.txt"] {
        let file = dir.join(name);
        std::fs::write(&file, "Nora Petit\nnora@example.com\n").unwrap();
        h.state_mut().open_path(file);
        settle(&mut h);
        let i = h.state().documents().len() - 1;
        h.state_mut().keep_tab(i);
    }
    let names = |h: &egui_kittest::Harness<'_, Workbench>| {
        h.state()
            .documents()
            .iter()
            .map(|d| d.title())
            .collect::<Vec<_>>()
            .join(" ")
    };
    h.state_mut().activate(2);
    let d = h.state_mut().active_document_mut().unwrap();
    let at = d.buffer.position_at(1, 4);
    d.buffer.set_caret(at, false);
    // Close Others from b: a, c and d go at once…
    h.state_mut().activate(1);
    h.state_mut().run(CommandId::CloseOtherTabs);
    settle(&mut h);
    assert_eq!(names(&h), "b.txt");
    // …and come back at once, each in its place, the caret of c as it was.
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::T);
    settle(&mut h);
    assert_eq!(names(&h), "a.txt b.txt c.txt d.txt");
    let c = &h.state().documents()[2];
    assert_eq!(c.buffer.caret_position(), (1, 4), "the caret where it was");
    h.state_mut().run(CommandId::ReopenClosedTab);
    settle(&mut h);
    assert_eq!(names(&h), "a.txt b.txt c.txt d.txt", "nothing more to open");

    // Tabs closed one by one come back one by one.
    h.state_mut().activate(0);
    h.state_mut().run(CommandId::CloseTab);
    settle(&mut h);
    h.state_mut().activate(1);
    h.state_mut().run(CommandId::CloseTab);
    settle(&mut h);
    assert_eq!(names(&h), "b.txt d.txt");
    // From the list of the tabs closed, a: back first, where it was.
    h.state_mut().run(CommandId::ReopenClosedTabFrom);
    h.run();
    h.get_by_role_and_label(Role::Button, "a.txt").click();
    settle(&mut h);
    assert_eq!(names(&h), "a.txt b.txt d.txt");
    assert_eq!(h.state().active_document().unwrap().title(), "a.txt");
    // c was second in "b c d" when it closed: second it comes back.
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::T);
    settle(&mut h);
    assert_eq!(names(&h), "a.txt c.txt b.txt d.txt");
    h.state_mut().run(CommandId::ReopenClosedTabFrom);
    h.run();
    h.get_by_label("No closed tab to reopen.");
}

#[test]
fn the_closed_tabs_come_back_with_the_session_and_from_the_tab_menu() {
    let config = temp("closed-config");
    let paths = Paths::under(&config, &config);
    let with_paths = || Options {
        paths: Some(paths.clone()),
        ..Options::default()
    };
    let dir = project();
    for name in ["a.txt", "b.txt", "c.txt"] {
        std::fs::write(dir.join(name), "Nora Petit\nnora@example.com\n").unwrap();
    }
    let titles = |h: &Harness<'static, Workbench>| -> Vec<String> {
        h.state().documents().iter().map(|d| d.title()).collect()
    };
    let mut h = harness(with_paths(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    for name in ["a.txt", "b.txt", "c.txt"] {
        h.state_mut().open_path(dir.join(name));
        settle(&mut h);
    }
    // Nothing closed yet: the menu of a tab offers no tab to open again.
    h.get_by_role_and_label(Role::Tab, "a.txt")
        .click_secondary();
    h.run();
    assert!(
        egui_kittest::kittest::NodeT::accesskit_node(&h.get_by_label("Reopen Closed Tab"))
            .is_disabled(),
        "nothing to reopen yet"
    );
    h.key_press(Key::Escape);
    h.run();
    // b closes with its caret on line 2, then the window.
    h.state_mut().activate(1);
    let d = h.state_mut().active_document_mut().unwrap();
    let at = d.buffer.position_at(1, 4);
    d.buffer.set_caret(at, false);
    h.state_mut().run(CommandId::CloseTab);
    settle(&mut h);
    assert_eq!(titles(&h), ["a.txt", "c.txt"]);
    h.state_mut().quit();
    h.run();
    drop(h);

    // At the next launch, b can come back, from the menu of a tab, where
    // it was and with its caret.
    let mut h = harness(with_paths(), vec![]);
    settle(&mut h);
    assert_eq!(titles(&h), ["a.txt", "c.txt"]);
    h.get_by_role_and_label(Role::Tab, "c.txt")
        .click_secondary();
    h.run();
    h.get_by_label("Reopen Closed Tab").click();
    settle(&mut h);
    assert_eq!(titles(&h), ["a.txt", "b.txt", "c.txt"]);
    let shown = h.state().active_document().unwrap();
    assert_eq!(shown.title(), "b.txt");
    assert_eq!(shown.buffer.caret_position(), (1, 4));

    // The list of the tabs closed, from the same menu.
    h.state_mut().run(CommandId::CloseTab);
    settle(&mut h);
    h.get_by_role_and_label(Role::Tab, "a.txt")
        .click_secondary();
    h.run();
    h.get_by_label("Reopen a Closed Tab…").click();
    h.run();
    // In the palette, right of the explorer, which lists b.txt too.
    h.query_all_by_role_and_label(Role::Button, "b.txt")
        .find(|n| n.rect().left() > 300.0)
        .expect("b.txt in the palette")
        .click();
    settle(&mut h);
    assert_eq!(titles(&h), ["a.txt", "b.txt", "c.txt"]);

    // Another folder has closed tabs of its own: none here.
    let other = temp("closed-other");
    std::fs::write(other.join("d.txt"), "Nora Petit\n").unwrap();
    h.state_mut().run(CommandId::CloseTab);
    settle(&mut h);
    h.state_mut().open_folder(other);
    settle(&mut h);
    h.state_mut().run(CommandId::ReopenClosedTabFrom);
    h.run();
    h.get_by_label("No closed tab to reopen.");
}

#[test]
fn tabs_to_the_left_close_and_paragraphs_are_reversed_or_shuffled() {
    let dir = temp("close-left");
    let mut h = harness(Options::default(), vec![]);
    for name in ["a.txt", "b.txt", "c.txt", "d.txt"] {
        let file = dir.join(name);
        std::fs::write(&file, "Nora\n\nPetit\n\nnora@example.com\n").unwrap();
        h.state_mut().open_path(file);
        settle(&mut h);
        let i = h.state().documents().len() - 1;
        h.state_mut().keep_tab(i);
    }
    let titles = |h: &Harness<'static, Workbench>| -> Vec<String> {
        h.state().documents().iter().map(|d| d.title()).collect()
    };
    // a is pinned: it stays when the tabs left of c close, from c's menu.
    h.state_mut().activate(0);
    h.state_mut().run(CommandId::TogglePinTab);
    h.run();
    h.get_by_role_and_label(Role::Tab, "c.txt")
        .click_secondary();
    h.run();
    h.get_by_label("Close Tabs to the Left").click();
    settle(&mut h);
    assert_eq!(titles(&h), ["a.txt", "c.txt", "d.txt"]);
    // From the palette, from d: c goes too.
    h.state_mut().activate(2);
    h.state_mut().run(CommandId::CloseTabsToLeft);
    settle(&mut h);
    assert_eq!(titles(&h), ["a.txt", "d.txt"]);
    // From the first tab not pinned, nothing to close.
    h.state_mut().activate(1);
    h.state_mut().run(CommandId::CloseTabsToLeft);
    settle(&mut h);
    assert_eq!(titles(&h), ["a.txt", "d.txt"]);

    // The paragraphs of d the other way round, then back with an undo.
    let text = |h: &Harness<'static, Workbench>| h.state().active_document().unwrap().buffer.text();
    h.state_mut().run(CommandId::ReverseParagraphs);
    h.run();
    assert_eq!(text(&h), "nora@example.com\n\nPetit\n\nNora\n");
    h.state_mut().run(CommandId::Undo);
    h.run();
    assert_eq!(text(&h), "Nora\n\nPetit\n\nnora@example.com\n");
    // Shuffled: the same paragraphs, never in the same order.
    h.state_mut().run(CommandId::ShuffleParagraphs);
    h.run();
    let shuffled = text(&h);
    assert_ne!(shuffled, "Nora\n\nPetit\n\nnora@example.com\n");
    let mut paragraphs: Vec<&str> = shuffled.split("\n\n").map(str::trim).collect();
    paragraphs.sort();
    assert_eq!(paragraphs, ["Nora", "Petit", "nora@example.com"]);
}

#[test]
fn the_closed_tabs_are_counted_at_the_end_of_the_row_and_paragraphs_sorted_by_length() {
    let dir = temp("closed-count");
    let mut h = harness(Options::default(), vec![]);
    for name in ["a.txt", "b.txt", "c.txt"] {
        let file = dir.join(name);
        std::fs::write(&file, "nora@example.com\n\nNora\n\nNora Petit\n").unwrap();
        h.state_mut().open_path(file);
        settle(&mut h);
        let i = h.state().documents().len() - 1;
        h.state_mut().keep_tab(i);
    }
    let titles = |h: &Harness<'static, Workbench>| -> Vec<String> {
        h.state().documents().iter().map(|d| d.title()).collect()
    };
    // Nothing closed: no counter.
    assert!(h.query_by_label_contains("Closed tabs:").is_none());
    h.state_mut().activate(0);
    h.state_mut().run(CommandId::CloseTab);
    settle(&mut h);
    h.state_mut().activate(0);
    h.state_mut().run(CommandId::CloseTab);
    settle(&mut h);
    assert_eq!(titles(&h), ["c.txt"]);
    // Two closed: a click on the counter lists them, b first.
    h.get_by_label("Closed tabs: 2 — click to reopen one")
        .click();
    h.run();
    h.query_all_by_role_and_label(Role::Button, "a.txt")
        .find(|n| n.rect().left() > 300.0)
        .expect("a.txt in the list")
        .click();
    settle(&mut h);
    assert_eq!(titles(&h), ["a.txt", "c.txt"]);
    h.get_by_label("Closed tabs: 1 — click to reopen one");
    // b was first in "b c" when it closed: first it comes back.
    h.state_mut().run(CommandId::ReopenClosedTab);
    settle(&mut h);
    assert_eq!(titles(&h), ["b.txt", "a.txt", "c.txt"]);
    assert!(h.query_by_label_contains("Closed tabs:").is_none());

    // The paragraphs of b, from the shortest to the longest, then back.
    let text = |h: &Harness<'static, Workbench>| h.state().active_document().unwrap().buffer.text();
    h.state_mut().run(CommandId::SortParagraphsByLength);
    h.run();
    assert_eq!(text(&h), "Nora\n\nNora Petit\n\nnora@example.com\n");
    h.state_mut().run(CommandId::SortParagraphsByLength);
    h.run();
    assert_eq!(text(&h), "nora@example.com\n\nNora Petit\n\nNora\n");
}

#[test]
fn the_closed_tabs_wait_on_the_welcome_screen_to_come_back_all_or_be_forgotten() {
    let dir = temp("closed-welcome");
    let mut h = harness(Options::default(), vec![]);
    for name in ["a.txt", "b.txt", "c.txt"] {
        let file = dir.join(name);
        std::fs::write(&file, "Nora Petit\n").unwrap();
        h.state_mut().open_path(file);
        settle(&mut h);
        let i = h.state().documents().len() - 1;
        h.state_mut().keep_tab(i);
    }
    let titles = |h: &Harness<'static, Workbench>| -> Vec<String> {
        h.state().documents().iter().map(|d| d.title()).collect()
    };
    // Nothing closed yet: no list on the welcome screen.
    assert!(
        h.query_by_label_contains("Reopen All Closed Tabs")
            .is_none()
    );
    // Closed one by one: all three wait on the welcome screen.
    for _ in 0..3 {
        h.state_mut().activate(0);
        h.state_mut().run(CommandId::CloseTab);
        settle(&mut h);
    }
    assert!(titles(&h).is_empty());
    h.get_by_label("CLOSED TABS");
    for name in ["a.txt", "b.txt", "c.txt"] {
        h.get_by_role_and_label(Role::Button, name);
    }
    // All of them come back, each in its place.
    h.get_by_label_contains("Reopen All Closed Tabs").click();
    settle(&mut h);
    assert_eq!(titles(&h), ["a.txt", "b.txt", "c.txt"]);
    assert!(h.state().closed_tabs().is_empty());

    // Closed together, one is picked from the welcome screen.
    h.state_mut().run(CommandId::CloseAllTabs);
    settle(&mut h);
    assert!(titles(&h).is_empty());
    h.get_by_role_and_label(Role::Button, "b.txt").click();
    settle(&mut h);
    assert_eq!(titles(&h), ["b.txt"]);
    assert_eq!(h.state().closed_tabs().len(), 2);
    // From the palette too, then the list is forgotten from the screen.
    // c goes back to the place it closed at, the first one, then a; b came
    // back before them.
    h.state_mut().run(CommandId::ReopenAllClosedTabs);
    settle(&mut h);
    assert_eq!(titles(&h), ["a.txt", "c.txt", "b.txt"]);
    h.state_mut().run(CommandId::CloseAllTabs);
    settle(&mut h);
    h.get_by_role_and_label(Role::Button, "Forget").click();
    settle(&mut h);
    assert!(h.state().closed_tabs().is_empty());
    assert!(h.query_by_label("CLOSED TABS").is_none());
    h.state_mut().run(CommandId::ReopenClosedTab);
    settle(&mut h);
    assert!(titles(&h).is_empty());
}

#[test]
fn past_the_limit_the_tab_used_the_longest_ago_closes_and_tabs_sort_by_name() {
    let dir = temp("tab-limit");
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().change_settings(|s| s.explorer.tab_limit = 3);
    let open = |h: &mut Harness<'static, Workbench>, name: &str| {
        let file = dir.join(name);
        std::fs::write(&file, "Nora Petit\n").unwrap();
        h.state_mut().open_path(file);
        settle(h);
        let i = h
            .state()
            .documents()
            .iter()
            .position(|d| d.title() == name)
            .unwrap();
        h.state_mut().keep_tab(i);
        h.run();
    };
    let titles = |h: &Harness<'static, Workbench>| -> Vec<String> {
        h.state().documents().iter().map(|d| d.title()).collect()
    };
    for name in ["c.txt", "a.txt", "b.txt"] {
        open(&mut h, name);
    }
    assert_eq!(titles(&h), ["c.txt", "a.txt", "b.txt"]);
    // c is shown again: a is now the one used the longest ago.
    h.state_mut().activate(0);
    h.run();
    open(&mut h, "d.txt");
    assert_eq!(titles(&h), ["c.txt", "b.txt", "d.txt"]);
    // It waits with the closed tabs.
    let closed: Vec<_> = h
        .state()
        .closed_tabs()
        .iter()
        .map(|t| t.path.clone())
        .collect();
    assert_eq!(closed, [dir.join("a.txt")]);
    // A pinned tab and one with changes stay: d goes.
    h.state_mut().toggle_pin(0);
    h.state_mut().activate(1);
    h.state_mut()
        .active_document_mut()
        .unwrap()
        .buffer
        .insert("Nora ");
    h.run();
    h.state_mut().activate(2);
    h.run();
    h.state_mut().activate(1);
    h.run();
    open(&mut h, "e.txt");
    assert_eq!(titles(&h), ["c.txt", "b.txt", "e.txt"]);

    // No limit: the tabs sort by name, the pinned one first, the tab shown
    // still shown; once more, the other way.
    h.state_mut().change_settings(|s| s.explorer.tab_limit = 0);
    open(&mut h, "a.txt");
    assert_eq!(titles(&h), ["c.txt", "b.txt", "e.txt", "a.txt"]);
    h.state_mut().run(CommandId::SortTabsByName);
    h.run();
    assert_eq!(titles(&h), ["c.txt", "a.txt", "b.txt", "e.txt"]);
    assert_eq!(h.state().active_document().unwrap().title(), "a.txt");
    h.state_mut().run(CommandId::SortTabsByName);
    h.run();
    assert_eq!(titles(&h), ["c.txt", "e.txt", "b.txt", "a.txt"]);
    assert_eq!(h.state().active_document().unwrap().title(), "a.txt");
}

#[test]
fn a_session_keeps_its_tab_shown_under_the_limit_and_tabs_sort_by_folder_or_type() {
    let config = temp("limit-config");
    let paths = Paths::under(&config, &config);
    let with_paths = || Options {
        paths: Some(paths.clone()),
        ..Options::default()
    };
    let dir = project();
    std::fs::create_dir_all(dir.join("notes")).unwrap();
    let files = ["z.md", "b.txt", "notes/a.txt", "notes/c.md"];
    for name in files {
        std::fs::write(dir.join(name), "gamma beta alpha\nNORA PETIT. HELLO\n").unwrap();
    }
    let titles = |h: &Harness<'static, Workbench>| -> Vec<String> {
        h.state().documents().iter().map(|d| d.title()).collect()
    };
    let mut h = harness(with_paths(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    for name in files {
        h.state_mut().open_path(dir.join(name));
        settle(&mut h);
    }
    // The first tab shown, and from now on three tabs at most.
    h.state_mut().activate(0);
    h.run();
    h.state_mut().change_settings(|s| s.explorer.tab_limit = 3);
    h.state_mut().quit();
    h.run();
    drop(h);

    // The session comes back whole first: the tab shown stays, another goes.
    let mut h = harness(with_paths(), vec![]);
    settle(&mut h);
    assert_eq!(h.state().active_document().unwrap().title(), "z.md");
    assert_eq!(titles(&h), ["z.md", "a.txt", "c.md"]);
    assert_eq!(h.state().closed_tabs().len(), 1);

    // By folder: the project first, then notes; then by type.
    h.state_mut().change_settings(|s| s.explorer.tab_limit = 0);
    h.state_mut().open_path(dir.join("b.txt"));
    settle(&mut h);
    h.state_mut().run(CommandId::SortTabsByFolder);
    h.run();
    assert_eq!(titles(&h), ["b.txt", "z.md", "a.txt", "c.md"]);
    h.state_mut().run(CommandId::SortTabsByType);
    h.run();
    assert_eq!(titles(&h), ["c.md", "z.md", "a.txt", "b.txt"]);
    assert_eq!(h.state().active_document().unwrap().title(), "b.txt");

    // The words of the line of the caret, then sentences.
    let text = |h: &Harness<'static, Workbench>| h.state().active_document().unwrap().buffer.text();
    h.state_mut().run(CommandId::SortWords);
    h.run();
    assert_eq!(text(&h), "alpha beta gamma\nNORA PETIT. HELLO\n");
    h.state_mut().run(CommandId::SelectAll);
    h.state_mut().run(CommandId::SentenceCase);
    h.run();
    assert_eq!(text(&h), "Alpha beta gamma\nnora petit. Hello\n");
}

#[test]
fn lines_are_selected_one_by_one_and_a_selection_is_duplicated() {
    let dir = temp("select-lines");
    let file = dir.join("notes.txt");
    std::fs::write(&file, "Nora Petit\nnora@example.com\nLyon\n").unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_path(file);
    settle(&mut h);
    let doc = |h: &Harness<'static, Workbench>| {
        let b = &h.state().active_document().unwrap().buffer;
        (b.text(), b.selected_text())
    };
    h.state_mut()
        .active_document_mut()
        .unwrap()
        .buffer
        .set_caret(3, false);
    h.state_mut().run(CommandId::SelectLines);
    h.run();
    assert_eq!(doc(&h).1, "Nora Petit\n");
    h.state_mut().run(CommandId::SelectLines);
    h.run();
    assert_eq!(doc(&h).1, "Nora Petit\nnora@example.com\n");
    // The two lines once more, after them, the copy selected.
    h.state_mut().run(CommandId::DuplicateSelection);
    h.run();
    assert_eq!(
        doc(&h),
        (
            "Nora Petit\nnora@example.com\nNora Petit\nnora@example.com\nLyon\n".to_owned(),
            "Nora Petit\nnora@example.com\n".to_owned()
        )
    );
    h.state_mut().run(CommandId::Undo);
    h.run();
    assert_eq!(doc(&h).0, "Nora Petit\nnora@example.com\nLyon\n");
}

#[test]
fn the_selection_grows_through_the_brackets_and_lines_are_tidied() {
    let dir = temp("inside-brackets");
    let file = dir.join("code.rs");
    std::fs::write(&file, "f(a, [b, c], d)\n").unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_path(file);
    settle(&mut h);
    let sel = |h: &Harness<'static, Workbench>| {
        h.state().active_document().unwrap().buffer.selected_text()
    };
    let text = |h: &Harness<'static, Workbench>| h.state().active_document().unwrap().buffer.text();
    // The caret inside the inner list: its content, then the brackets,
    // then the content of the next pair out.
    h.state_mut()
        .active_document_mut()
        .unwrap()
        .buffer
        .set_caret(7, false);
    h.state_mut().run(CommandId::SelectInsideBrackets);
    h.run();
    assert_eq!(sel(&h), "b, c");
    h.state_mut().run(CommandId::SelectInsideBrackets);
    h.run();
    assert_eq!(sel(&h), "[b, c]");
    h.state_mut().run(CommandId::SelectInsideBrackets);
    h.run();
    assert_eq!(sel(&h), "a, [b, c], d");

    // Transpose the two words at the caret.
    let file2 = dir.join("words.txt");
    std::fs::write(&file2, "alpha beta gamma\n").unwrap();
    h.state_mut().open_path(file2);
    settle(&mut h);
    h.state_mut()
        .active_document_mut()
        .unwrap()
        .buffer
        .set_caret(0, false);
    h.state_mut().run(CommandId::TransposeWords);
    h.run();
    assert_eq!(text(&h), "beta alpha gamma\n");

    // Sort the lines by their first number, then tidy the final blanks.
    let file3 = dir.join("nums.txt");
    std::fs::write(&file3, "item 10\nitem 2\nitem 1\n\n\n").unwrap();
    h.state_mut().open_path(file3);
    settle(&mut h);
    h.state_mut()
        .active_document_mut()
        .unwrap()
        .buffer
        .set_caret(0, false);
    h.state_mut().run(CommandId::SortLinesByNumber);
    h.run();
    assert_eq!(text(&h), "item 1\nitem 2\nitem 10\n\n\n");
    h.state_mut().run(CommandId::TrimFinalNewlines);
    h.run();
    assert_eq!(text(&h), "item 1\nitem 2\nitem 10\n");
}

#[test]
fn a_selection_goes_to_a_new_file_and_text_is_reversed() {
    let dir = temp("new-from-selection");
    let file = dir.join("main.rs");
    std::fs::write(&file, "fn main() {}\nlet nora = 1;\n").unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_path(file);
    settle(&mut h);
    let text = |h: &Harness<'static, Workbench>| h.state().active_document().unwrap().buffer.text();
    // The second line, selected, opens in a new tab, in Rust too.
    h.state_mut()
        .active_document_mut()
        .unwrap()
        .buffer
        .select(13, 27);
    h.state_mut().run(CommandId::NewFileFromSelection);
    h.run();
    assert_eq!(h.state().documents().len(), 2);
    assert_eq!(text(&h), "let nora = 1;\n");
    assert_eq!(
        h.state().active_document().unwrap().language,
        vyron_core::Language::Rust
    );
    // Moved: it leaves the file it came from.
    h.state_mut().activate(0);
    h.state_mut()
        .active_document_mut()
        .unwrap()
        .buffer
        .select(13, 27);
    h.state_mut().run(CommandId::MoveSelectionToNewFile);
    h.run();
    assert_eq!(h.state().documents().len(), 3);
    assert_eq!(text(&h), "let nora = 1;\n");
    h.state_mut().activate(0);
    assert_eq!(text(&h), "fn main() {}\n");
    // The word of the caret, backwards.
    h.state_mut()
        .active_document_mut()
        .unwrap()
        .buffer
        .set_caret(4, false);
    h.state_mut().run(CommandId::ReverseText);
    h.run();
    assert_eq!(text(&h), "fn niam() {}\n");
    // Letters, one per caret, from the list of values.
    h.state_mut().run(CommandId::NewFile);
    h.run();
    for k in 0..3 {
        if k > 0 {
            h.key_press(Key::Enter);
            h.run();
        }
        h.event(Event::Text("- ".into()));
        h.run();
    }
    h.state_mut().run(CommandId::AddCaretAbove);
    h.state_mut().run(CommandId::AddCaretAbove);
    h.run();
    h.state_mut().run(CommandId::InsertValue);
    h.run();
    h.event(Event::Text("letters".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    h.run();
    assert_eq!(text(&h), "- a\n- b\n- c");
}

#[test]
fn copies_are_gathered_one_after_the_other() {
    let dir = temp("copy-append");
    let file = dir.join("notes.txt");
    std::fs::write(&file, "Nora Petit\nLyon\nnora@example.com\n").unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_path(file);
    settle(&mut h);
    let last = |h: &Harness<'static, Workbench>| h.state().clipboard.items().next().cloned();
    let caret = |h: &mut Harness<'static, Workbench>, at: usize| {
        h.state_mut()
            .active_document_mut()
            .unwrap()
            .buffer
            .set_caret(at, false);
    };
    // The first line, then the third added to it.
    caret(&mut h, 0);
    h.state_mut().run(CommandId::CopyAppend);
    h.run();
    assert_eq!(last(&h).as_deref(), Some("Nora Petit\n"));
    caret(&mut h, 17);
    h.state_mut().run(CommandId::CopyAppend);
    h.run();
    assert_eq!(last(&h).as_deref(), Some("Nora Petit\nnora@example.com\n"));
    // Cut: the line leaves the file and joins the copy.
    caret(&mut h, 12);
    h.state_mut().run(CommandId::CutAppend);
    h.run();
    assert_eq!(
        last(&h).as_deref(),
        Some("Nora Petit\nnora@example.com\nLyon\n")
    );
    assert_eq!(
        h.state().active_document().unwrap().buffer.text(),
        "Nora Petit\nnora@example.com\n"
    );
}

/// The bytes of the triangles of the last frame: what goes to the graphics
/// card in one buffer, which has a limit (256 MB on many cards).
fn frame_bytes(h: &Harness<'static, Workbench>) -> usize {
    let out = h.output();
    let shapes = out.shapes.clone();
    h.ctx
        .tessellate(shapes, out.pixels_per_point)
        .iter()
        .map(|p| match &p.primitive {
            egui::epaint::Primitive::Mesh(m) => {
                m.vertices.len() * std::mem::size_of::<egui::epaint::Vertex>() + m.indices.len() * 4
            }
            _ => 0,
        })
        .sum()
}

#[test]
fn a_very_long_line_is_drawn_without_flooding_the_graphics_card() {
    // A minified file: one line of three million characters.
    let dir = temp("long-line");
    let file = dir.join("bundle.min.js");
    let line: String = (0..400_000).map(|i| format!("{i},")).collect();
    std::fs::write(&file, format!("var a=[{line}];\n")).unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_path(file);
    settle(&mut h);
    let len = h.state().active_document().unwrap().buffer.text().len();
    assert!(len > 2_000_000);
    let start = frame_bytes(&h);
    assert!(start < 16 << 20, "{start} bytes for the start of the line");
    // At the end of the line, far to the right.
    h.key_press_modifiers(Modifiers::NONE, Key::End);
    h.run();
    let end = frame_bytes(&h);
    assert!(end < 16 << 20, "{end} bytes for the end of the line");
    // Typing there still works.
    h.event(Event::Text("0".into()));
    h.run();
    let text = h.state().active_document().unwrap().buffer.text();
    assert_eq!(text.len(), len + 1);
    assert!(text.ends_with("399999,];0\n"));
}

#[test]
fn on_a_very_long_line_a_click_lands_in_the_part_in_view() {
    // A minified file: a line of three million characters, under a few
    // short ones. Only its part in view is laid out, and read: a click there
    // puts the caret under the pointer.
    let dir = temp("long-line-click");
    let file = dir.join("bundle.min.js");
    let line: String = (0..400_000).map(|i| format!("{i},")).collect();
    std::fs::write(&file, format!("a\nb\nc\nd\nvar a=[{line}];\n")).unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_path(file);
    settle(&mut h);
    let len = format!("var a=[{line}];").chars().count();
    // At its end, far to the right.
    h.key_press_modifiers(Modifiers::COMMAND, Key::End);
    h.key_press(Key::ArrowUp);
    h.key_press(Key::End);
    settle(&mut h);
    let caret = |h: &Harness<'static, Workbench>| {
        let doc = h.state().active_document().unwrap();
        doc.buffer.position_of(doc.buffer.selection().head)
    };
    assert_eq!(caret(&h), (4, len));
    let click = |h: &mut Harness<'static, Workbench>, x: f32, y: f32| {
        let at = egui::pos2(x, y);
        h.event(Event::PointerMoved(at));
        for pressed in [true, false] {
            h.event(Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            });
        }
        h.run();
        // Apart in time: not a double click.
        h.run_steps(4);
    };
    // Down the editor, where the pointer is over text, until a click
    // lands on the long line.
    let mut y = 40.0;
    loop {
        assert!(y < 600.0, "the line is not found");
        h.event(Event::PointerMoved(egui::pos2(500.0, y)));
        h.run();
        if h.output().platform_output.cursor_icon == egui::CursorIcon::Text {
            click(&mut h, 500.0, y);
            if caret(&h).0 == 4 {
                break;
            }
        }
        y += 6.0;
    }
    // The clicks above, on the short lines, brought the view back to the
    // left: back at the end of the line, a click there lands near the end.
    h.key_press(Key::End);
    settle(&mut h);
    assert_eq!(caret(&h), (4, len));
    click(&mut h, 500.0, y);
    let mut last = caret(&h).1;
    assert!(len - last < 2_000, "{last} for {len}");
    for x in [560.0, 620.0, 680.0] {
        click(&mut h, x, y);
        let (line, column) = caret(&h);
        assert_eq!(line, 4);
        assert!(column > last && column <= len, "{column} after {last}");
        last = column;
    }
    // Typing there works.
    h.event(Event::Text("7".into()));
    h.run();
    let doc = h.state().active_document().unwrap();
    let start = doc.buffer.rope().line_to_char(4);
    assert_eq!(doc.buffer.rope().char_at(start + last), Some('7'));
}

#[test]
fn unsaved_work_comes_back_after_a_crash() {
    let config = temp("config");
    let paths = Paths::under(&config, &config);
    let kept = paths.state.with_file_name("unsaved.json");
    let with_paths = || Options {
        paths: Some(paths.clone()),
        ..Options::default()
    };
    let dir = temp("crash");
    let notes = dir.join("notes.md");
    std::fs::write(&notes, "# Notes\n").unwrap();
    // Draws until the file kept aside is there (or gone), at most ten
    // seconds: it is written in the background, a moment after the change.
    let wait = |h: &mut Harness<'static, Workbench>, there: bool| {
        let start = std::time::Instant::now();
        while kept.exists() != there && start.elapsed() < std::time::Duration::from_secs(10) {
            h.run_steps(10);
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        kept.exists() == there
    };

    let mut h = harness(with_paths(), vec![]);
    h.state_mut().open_path(notes.clone());
    settle(&mut h);
    h.event(Event::Text("draft ".into()));
    h.run();
    assert!(h.state().active_document().unwrap().is_dirty());
    // Not at once: a moment after the change.
    assert!(!kept.exists());
    assert!(wait(&mut h, true), "the unsaved text is kept aside");
    // VYRON stops on a panic, without quitting: the hook writes a report.
    drop(h);
    let report = vyron_core::crash::report("boom", "src/x.rs:1:1", "main", "0: main");
    vyron_core::crash::write(&paths.logs, &report).unwrap();

    let mut h = harness(with_paths(), vec![]);
    settle(&mut h);
    let said = &h.state().message().expect("a message").text;
    assert!(said.contains("internal error"), "{said}");
    assert!(said.contains("1 document"), "{said}");
    // The report is open, and read: it does not come back.
    let open = h
        .state()
        .documents()
        .iter()
        .any(|d| d.title().ends_with(".read.txt") && d.buffer.text().contains("Message: boom"));
    assert!(open);
    assert_eq!(vyron_core::crash::pending(&paths.logs), None);
    let doc = h
        .state()
        .documents()
        .iter()
        .find(|d| d.title() == "notes.md")
        .map(|d| (d.buffer.text(), d.is_dirty()));
    assert_eq!(doc, Some(("draft # Notes\n".to_string(), true)));
    // The file on the disk was never touched.
    assert_eq!(std::fs::read_to_string(&notes).unwrap(), "# Notes\n");
    // Saved: nothing is kept aside any more.
    h.state_mut().open_path(notes.clone());
    settle(&mut h);
    h.state_mut().run(CommandId::Save);
    settle(&mut h);
    assert_eq!(std::fs::read_to_string(&notes).unwrap(), "draft # Notes\n");
    assert!(wait(&mut h, false), "nothing is left aside once saved");

    // Changes thrown away when quitting do not come back.
    h.event(Event::Text("more ".into()));
    h.run();
    assert!(wait(&mut h, true));
    h.state_mut().change_settings(|s| s.files.hot_exit = false);
    h.state_mut().quit();
    h.run();
    h.state_mut().answer(vyron_ui::Answer::DontSave);
    h.run();
    assert!(h.state().is_closing());
    assert!(!kept.exists());
}

/// An extension in a folder that logs a line, then fails or answers.
fn logging_extension(dir: &Path) -> PathBuf {
    let folder = dir.join("logger");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(
        folder.join("extension.toml"),
        "id = \"test.logger\"\nname = \"Logger\"\nversion = \"1.0.0\"\nauthor = \"Nora Petit\"\nvyron = \">=0.1\"\ndescription = \"Logs.\"\npermissions = [\"notify\"]\n\n[[commands]]\nid = \"fail\"\ntitle = \"Log and fail\"\n\n[[commands]]\nid = \"ok\"\ntitle = \"Log and answer\"\n",
    )
    .unwrap();
    // The command id starts at byte 12 of the request: "f" fails.
    let wat = r#"(module
  (import "vyron" "log" (func $log (param i32 i32)))
  (memory (export "memory") 2)
  (func (export "vyron_alloc") (param i32) (result i32) (i32.const 4096))
  (data (i32.const 16) "Nora Petit was here")
  (data (i32.const 64) "{\"notify\":\"Done\"}")
  (func (export "vyron_run") (param $p i32) (param i32) (result i64)
    (call $log (i32.const 16) (i32.const 19))
    (if (i32.eq (i32.load8_u (i32.add (local.get $p) (i32.const 12))) (i32.const 102))
      (then unreachable))
    (i64.or (i64.shl (i64.const 64) (i64.const 32)) (i64.const 17))))"#;
    std::fs::write(folder.join("extension.wasm"), wat::parse_str(wat).unwrap()).unwrap();
    folder
}

#[test]
fn what_an_extension_logs_shows_in_its_card_even_when_it_fails() {
    let config = temp("extension-log");
    let paths = Paths::under(&config, &config);
    let folder = logging_extension(&config);
    let mut h = harness(
        Options {
            paths: Some(paths.clone()),
            ..Options::default()
        },
        vec![Some(folder)],
    );
    h.state_mut().run(CommandId::InstallExtension);
    settle(&mut h);
    h.get_by_label("Allow and install").click();
    h.run();
    h.get_by_label("INSTALLED · 1");
    assert!(h.query_by_label_contains("Log · ").is_none());

    // It fails: what it logged before is kept, in its card.
    palette_run(&mut h, "log and fail");
    wait_for_extension(&mut h, |wb| {
        wb.message().is_some_and(|m| m.text.starts_with("“Logger”"))
    });
    h.get_by_label("Log · 1 lines").click();
    h.run();
    h.get_by_label("Nora Petit was here");

    // It answers: one more line.
    palette_run(&mut h, "log and answer");
    wait_for_extension(&mut h, |wb| {
        wb.message().is_some_and(|m| m.text == "Logger · Done")
    });
    h.get_by_label("Log · 2 lines");
    assert_eq!(h.get_all_by_label("Nora Petit was here").count(), 2);

    // Cleared, it is gone.
    h.get_by_label("Clear the log").click();
    h.run();
    assert!(h.query_by_label_contains("Log · ").is_none());
}

#[test]
fn the_time_of_the_frames_is_shown_once_asked_for() {
    let mut h = harness(Options::default(), vec![]);
    settle(&mut h);
    // Frames of 3 ms, over more than a second: nothing shown by default.
    let frames = |h: &mut Harness<'static, Workbench>| {
        for _ in 0..120 {
            h.state_mut().frame_took(Some(0.003));
            h.step();
        }
        h.run();
    };
    frames(&mut h);
    assert!(h.query_by_label_contains(" fps · p50 ").is_none());
    // Asked for: the frames of the last second, and their time.
    h.state_mut()
        .change_settings(|s| s.layout.frame_times = true);
    frames(&mut h);
    // A second of frames: at least one, and the 3 ms of each.
    let shown = (1..=200).find(|n| {
        h.query_by_label(&format!("{n} fps · p50 3.0 ms · p95 3.0 ms"))
            .is_some()
    });
    assert!(shown.is_some(), "no second of frames shown");
    // Turned off: gone.
    h.state_mut()
        .change_settings(|s| s.layout.frame_times = false);
    frames(&mut h);
    assert!(h.query_by_label_contains(" fps · p50 ").is_none());
}
