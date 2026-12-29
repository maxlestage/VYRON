//! The interface: welcome screen, palette, panels, settings, languages, themes and help.

use crate::common::*;
use egui::{Event, Key, Modifiers, Role};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use vyron_core::{CommandId, Locale};
use vyron_settings::Paths;
use vyron_ui::{Answer, Confirm, Options, Workbench};

#[test]
fn starts_on_the_welcome_screen() {
    let h = harness(Options::default(), vec![]);
    h.get_by_label("The IDE that understands your code.");
    h.get_by_label("New File");
    assert!(h.state().documents().is_empty());
    assert_eq!(h.state().title(), "VYRON");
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

/// Asked for by who already knows what to type: an appearance that takes its
/// time is waited for (scripts/delais.py, the time to its whole picture).
#[test]
fn the_palette_is_there_at_once() {
    fn darkest(shape: &egui::Shape, wide: f32) -> u8 {
        match shape {
            egui::Shape::Rect(r) if (r.rect.width() - wide).abs() < 20.0 => r.fill.a(),
            egui::Shape::Vec(v) => v.iter().map(|s| darkest(s, wide)).max().unwrap_or(0),
            _ => 0,
        }
    }
    let mut h = harness(Options::default(), vec![]);
    let drawn = |h: &Harness<'static, Workbench>, wide| {
        let shapes = h.output().shapes.iter();
        shapes.map(|c| darkest(&c.shape, wide)).max().unwrap_or(0)
    };
    assert_eq!(drawn(&h, 636.0), 0, "nothing of its width before");
    // The tests have no animation: a long one, to see any.
    h.ctx.all_styles_mut(|s| s.animation_time = 100.0);
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::P);
    // One picture takes the keys and its size, the next one draws it.
    h.step();
    h.step();
    assert_eq!(drawn(&h, 636.0), 255, "the palette hides what is under it");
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

/// The caret is still in the field: nothing else says the typing is over.
#[test]
fn the_arguments_being_typed_are_kept_when_vyron_closes() {
    let dir = temp("debug-arguments");
    let paths = Paths::under(&dir.join("vyron"), &dir.join("vyron"));
    std::fs::create_dir_all(dir.join("shop")).unwrap();
    let file = dir.join("shop").join("main.py");
    std::fs::write(&file, "print(1)\n").unwrap();
    let open = || {
        let mut h = harness(
            Options {
                paths: Some(paths.clone()),
                files: vec![file.clone()],
                ..Options::default()
            },
            vec![],
        );
        settle(&mut h);
        h.state_mut().run(CommandId::ShowDebugger);
        h.run();
        h
    };
    let mut h = open();
    let field = egui::Id::unique("vyron-debug-arguments");
    h.ctx.memory_mut(|m| m.request_focus(field));
    h.run();
    h.event(Event::Text("--port 8080".into()));
    h.run();
    h.state_mut().quit();
    h.run();
    assert!(h.state().is_closing());
    drop(h);
    let h = open();
    assert!(h.query_all_by_value("--port 8080").next().is_some());
    drop(h);
    let _ = std::fs::remove_dir_all(dir);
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
fn what_is_looked_for_is_found_without_its_accents() {
    let mut h = harness(Options::default(), vec![]);
    h.state_mut()
        .change_settings(|s| s.appearance.locale = Some(Locale::Fr));
    h.run();
    let t = Locale::Fr.strings();
    // A command, also by the name it has in English.
    let title = t.command(CommandId::ShowWorkflows);
    for typed in ["workflows", "enchainements"] {
        h.state_mut().run(CommandId::CommandPalette);
        h.run();
        h.event(Event::Text(typed.into()));
        h.run();
        h.get_by_label(title);
        h.key_press(Key::Escape);
        h.run();
    }
    // A setting: « … un bloc sur le caractère suivant ».
    h.state_mut().run(CommandId::OpenSettings);
    settle(&mut h);
    assert!(h.query_all_by_label(t.d_theme).next().is_some());
    // The keyboard is in the search already; empty, Escape closes at once.
    h.key_press(Key::Escape);
    settle(&mut h);
    assert!(h.query_all_by_label(t.d_theme).next().is_none());
    h.state_mut().run(CommandId::OpenSettings);
    settle(&mut h);
    h.event(Event::Text("caractere".into()));
    h.run();
    assert!(h.query_all_by_label(t.l_cursor_style).next().is_some());
    assert!(h.query_all_by_label(t.l_auto_save).next().is_none());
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
    assert!(h.state().layout.focus);
    assert!(
        h.query_by_label("Cargo.toml").is_none(),
        "no explorer in focus mode"
    );
    h.get_by_role_and_label(Role::MultilineTextInput, "main.rs");
    h.get_by_label("Leave focus mode  (Ctrl+Alt+Z)").click();
    h.run();
    assert!(!h.state().layout.focus);
    h.get_by_label("Cargo.toml");
}

#[test]
fn breaks_are_suggested_then_taken() {
    let mut h = harness(Options::default(), vec![]);
    assert!(h.query_all_by_label("Take a Break").count() >= 2);
    // Fifty minutes of work have gone by.
    h.state_mut().layout.comfort.since = Some(-50.0 * 60.0);
    h.run();
    assert!(h.state().layout.comfort.ask);
    h.get_by_label("Time for a break");
    h.get_by_label("In 10 minutes").click();
    h.run();
    assert!(!h.state().layout.comfort.ask, "asked again later");
    h.state_mut().layout.comfort.snooze = 0.0;
    h.run();
    h.get_by_label("Take a break").click();
    h.run_steps(4);
    assert!(h.state().layout.comfort.pause_until.is_some());
    h.get_by_label("Resume").click();
    h.run_steps(2);
    assert!(h.state().layout.comfort.pause_until.is_none());
    assert_eq!(
        h.state()
            .layout
            .comfort
            .minutes(h.state().layout.comfort.since.unwrap()),
        0
    );
    h.get_by_label("The break is over. Welcome back!");
}

/// The theme follows what the system tells the window, once asked to.
#[test]
fn the_theme_follows_the_system() {
    let mut h = harness(Options::default(), Vec::new());
    let says = |h: &mut Harness<'static, Workbench>, theme| {
        h.input_mut().system_theme = Some(theme);
        settle(h);
        h.state().theme().name.clone()
    };
    // Not asked: it stays.
    assert_eq!(says(&mut h, egui::Theme::Light), "VYRON Dark");
    h.state_mut().run(CommandId::OpenSettings);
    settle(&mut h);
    assert!(h.query_by_label("Light Theme").is_none());
    h.get_by_role_and_label(Role::Switch, "Follow the System")
        .click();
    settle(&mut h);
    assert_eq!(h.state().theme().name, "VYRON Light");
    assert!(h.query_all_by_label("Light Theme").next().is_some());
    h.key_press(Key::Escape);
    settle(&mut h);
    assert_eq!(says(&mut h, egui::Theme::Dark), "VYRON Dark");
    assert_eq!(says(&mut h, egui::Theme::Light), "VYRON Light");

    // One chosen among those of the kind shown is for that kind.
    let named = |h: &Harness<'static, Workbench>, name: &str| {
        let all = vyron_settings::ThemeSet::built_in();
        let found = all.all().iter().find(|t| t.name == name).cloned();
        assert!(h.state().settings().appearance.follow_system);
        found.unwrap()
    };
    let papier = named(&h, "VYRON Papier");
    h.get_by_label(&papier.name).scroll_to_me();
    settle(&mut h);
    h.get_by_label(&papier.name).click();
    settle(&mut h);
    assert_eq!(h.state().theme().name, "VYRON Papier");
    assert_eq!(says(&mut h, egui::Theme::Dark), "VYRON Dark");
    assert_eq!(says(&mut h, egui::Theme::Light), "VYRON Papier");

    // Changed by hand: it stays, whatever the system says.
    h.state_mut().run(CommandId::ToggleTheme);
    settle(&mut h);
    assert_eq!(h.state().theme().name, "VYRON Dark");
    assert!(!h.state().settings().appearance.follow_system);
    assert_eq!(says(&mut h, egui::Theme::Light), "VYRON Dark");
}

/// The words of a search need not be the exact ones, nor in their order.
#[test]
fn a_setting_is_found_by_its_words() {
    let mut h = harness(Options::default(), Vec::new());
    h.state_mut().run(CommandId::OpenSettings);
    settle(&mut h);
    let search = |h: &mut Harness<'static, Workbench>, words: &str| {
        h.event(egui::Event::Text(words.into()));
        settle(h);
    };
    h.get_by(|n| n.placeholder() == Some("Search settings"))
        .focus();
    h.run();
    search(&mut h, "server");
    assert!(h.query_by_label("Tool servers (MCP)").is_some());
    search(&mut h, " TOOL");
    assert!(h.query_by_label("Tool servers (MCP)").is_some());
    search(&mut h, " zzz");
    assert!(h.query_by_label("Tool servers (MCP)").is_none());
    assert!(h.query_by_label("No setting matches.").is_some());
}

/// Where the window is not told, the desktop is asked, each time the window
/// comes back.
#[test]
fn the_desktop_is_asked_for_its_look() {
    use std::sync::Mutex;
    use vyron_settings::ThemeKind;
    let says = std::sync::Arc::new(Mutex::new((Some(ThemeKind::Light), 0)));
    let asked = says.clone();
    let options = Options {
        desktop: Some(std::sync::Arc::new(move || {
            let mut says = asked.lock().unwrap();
            says.1 += 1;
            says.0
        })),
        ..Options::default()
    };
    let mut h = harness(options, Vec::new());
    settle(&mut h);
    assert_eq!(says.lock().unwrap().1, 0, "asked before it was wanted");
    h.state_mut()
        .change_settings(|s| s.appearance.follow_system = true);
    h.run();
    settle(&mut h);
    assert_eq!(h.state().theme().name, "VYRON Light");
    assert_eq!(says.lock().unwrap().1, 1);

    // It changed while VYRON was behind: seen when it comes back.
    let front = |h: &mut Harness<'static, Workbench>, front: bool| {
        let id = h.input().viewport_id;
        let window = h.input_mut().viewports.get_mut(&id).unwrap();
        window.focused = Some(front);
        h.run();
        settle(h);
    };
    front(&mut h, false);
    says.lock().unwrap().0 = Some(ThemeKind::Dark);
    h.run();
    assert_eq!(h.state().theme().name, "VYRON Light");
    front(&mut h, true);
    assert_eq!(h.state().theme().name, "VYRON Dark");
    // It says nothing any more: the theme chosen.
    front(&mut h, false);
    says.lock().unwrap().0 = None;
    h.state_mut()
        .change_settings(|s| s.appearance.theme = "VYRON Ember".into());
    front(&mut h, true);
    assert_eq!(h.state().theme().name, "VYRON Ember");
}

#[test]
fn what_moves_can_go_to_its_place_at_once() {
    let mut h = harness(Options::default(), Vec::new());
    assert!(h.ctx.global_style().animation_time > 0.0);
    h.state_mut()
        .change_settings(|s| s.appearance.reduce_motion = true);
    settle(&mut h);
    let style = h.ctx.global_style();
    assert_eq!(style.animation_time, 0.0);
    assert_eq!(style.scroll_animation, egui::style::ScrollAnimation::none());
    h.state_mut()
        .change_settings(|s| s.appearance.reduce_motion = false);
    settle(&mut h);
    assert!(h.ctx.global_style().animation_time > 0.0);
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

#[test]
fn a_bug_report_shows_what_it_sends_and_opens_github() {
    let config = temp("bug-report");
    let paths = Paths::under(&config, &config);
    let log = vyron_core::log::LogBuffer::default();
    let home = std::env::var("HOME").unwrap_or_default();
    // Built here, so that this file holds no real-looking token.
    let token = format!("ghp_{}", "Zq8Xw2Lm4N".repeat(4));
    log.push(
        vyron_core::log::Level::Info,
        "vyron::files",
        format!("opened {home}/shop/notes.md"),
    );
    log.push(
        vyron_core::log::Level::Warn,
        "vyron::ai",
        format!("header token = {token}"),
    );
    let crash = vyron_core::crash::report(
        "byte index 3 is not a char boundary of `Le café de Nora`",
        "src/x.rs:1:1",
        "main",
        "0: main",
    );
    vyron_core::crash::write(&paths.logs, &crash).unwrap();
    let options = Options {
        paths: Some(paths.clone()),
        log,
        ..Options::default()
    };
    let mut h = harness(options, vec![]);
    settle(&mut h);
    h.state_mut().run(CommandId::ReportBug);
    h.run();
    assert!(h.state().app.bug_report.open);
    assert!(h.query_all_by_label_contains("Report a Bug").count() >= 1);
    // Nothing is joined until it is ticked: the version and the system.
    let r = h.state().app.bug_report.report();
    assert!(!r.body.contains("Log:"), "{}", r.body);
    assert!(!r.body.contains("crash"), "{}", r.body);
    assert!(
        r.body
            .contains(&format!("**VYRON** {}", vyron_core::VERSION))
    );
    // The description has the keyboard, and what is typed is in the
    // preview of the same frame, not of the next one.
    h.event(Event::Text("The terminal froze".into()));
    h.step();
    assert!(
        h.query_all_by_label("The terminal froze").count() >= 1,
        "the title in the preview at once"
    );
    h.run();
    h.get_by_label_contains("lines of the log").click();
    h.get_by_label("Join the last crash report").click();
    h.run();
    let r = h.state().app.bug_report.report();
    assert_eq!(r.title, "The terminal froze");
    assert!(r.body.starts_with("The terminal froze\n"), "{}", r.body);
    assert!(r.body.contains("Log: the last"), "{}", r.body);
    if home.len() > 1 {
        assert!(r.body.contains("opened ~/shop/notes.md"), "{}", r.body);
        assert!(!r.body.contains(&home), "{}", r.body);
    }
    // No key, no piece of a text.
    assert!(r.body.contains("header token = ***"), "{}", r.body);
    assert!(!r.body.contains(&token[4..]));
    assert!(
        r.body
            .contains("Message: byte index 3 is not a char boundary of `…`")
    );
    assert!(!r.body.contains("café"));
    // What will be sent is shown as it is.
    assert!(h.query_by_label_contains("header token = ***").is_some());
    h.get_by_label_contains("Open on GitHub").click();
    h.run();
    let sent = h.state().app.bug_report.sent.clone().expect("opened");
    assert!(
        sent.starts_with(
            "https://github.com/maxlestage/VYRON/issues/new?title=The%20terminal%20froze&body=The%20terminal%20froze"
        ),
        "{sent}"
    );
    assert!(!h.state().app.bug_report.open);
    let said = &h.state().message().expect("a message").text;
    assert!(said.contains("open in your browser"), "{said}");
}

#[test]
fn the_about_window_says_which_commit_it_is_and_copies_it() {
    vyron_core::origin::set(vyron_core::origin::Origin {
        commit: "0123456789abcdef0123456789abcdef01234567",
        date: "2026-12-23",
        local: false,
    });
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().run(CommandId::About);
    h.run();
    h.get_by_label("Commit 0123456 of 2026-12-23");
    h.get_by_label_contains("Copy the version").click();
    h.step();
    let copied = h
        .output()
        .platform_output
        .commands
        .iter()
        .find_map(|c| match c {
            egui::OutputCommand::CopyText(text) => Some(text.clone()),
            _ => None,
        })
        .expect("copied");
    let version = vyron_core::VERSION;
    let start = format!("VYRON {version} (0123456, 2026-12-23) · ");
    assert!(copied.starts_with(&start), "{copied}");
    // The bug report says it too, without being asked.
    h.state_mut().run(CommandId::ReportBug);
    h.run();
    let body = h.state().app.bug_report.report().body;
    let line = format!("**VYRON** {version} (0123456, 2026-12-23) · ");
    assert!(body.contains(&line), "{body}");
}

/// The titles of the menus of the title bar, in French.
const MENUS_FR: [&str; 8] = [
    "Fichier",
    "Édition",
    "Sélection",
    "Affichage",
    "Comprendre",
    "Outils",
    "Débogage",
    "Aide",
];

/// The search of the title bar (the command center), when it is shown.
fn command_center(h: &Harness<'static, Workbench>, name: &str) -> Option<egui::Rect> {
    h.query_all_by_label(name)
        .map(|n| n.rect())
        .find(|r| r.top() < 44.0)
}

/// A window as large as that of a laptop, or smaller: every menu can be
/// seen and opened, none hidden under the search of the title bar, none
/// cut by the edge of the window. When they do not all fit, they are
/// gathered in one menu.
#[test]
fn every_menu_shows_whatever_the_width_of_the_window() {
    let mut h = harness(Options::default(), vec![]);
    h.state_mut()
        .change_settings(|s| s.appearance.locale = Some(Locale::Fr));
    // Around the width where they are gathered, each one: no search missing.
    let around = (860..=920).map(|w| w as f32);
    for width in [1440.0, 1220.0, 1000.0, 860.0, 700.0]
        .into_iter()
        .chain(around)
    {
        h.set_size(egui::vec2(width, 760.0));
        h.run();
        let center = command_center(&h, "Palette de commandes");
        let titles: Vec<egui::Rect> = MENUS_FR
            .iter()
            .filter_map(|t| {
                h.query_all_by_label(t)
                    .map(|n| n.rect())
                    .find(|r| r.top() < 44.0)
            })
            .collect();
        // Eight menus fit in a window of 1000, with the search.
        assert!(
            width < 1000.0 || titles.len() == MENUS_FR.len(),
            "gathered at {width}"
        );
        if titles.len() == MENUS_FR.len() {
            for (title, r) in MENUS_FR.iter().zip(&titles) {
                assert!(r.right() <= width, "{title} cut at {width}: {r:?}");
                if let Some(c) = center {
                    assert!(
                        r.right() <= c.left(),
                        "{title} under the search at {width}: {r:?} {c:?}"
                    );
                }
            }
        } else {
            assert!(titles.is_empty(), "some menus missing at {width}");
            h.get_by_label("Menu").click();
            h.run();
            for title in MENUS_FR {
                h.get_by_label(title);
            }
            h.key_press(egui::Key::Escape);
            h.run();
        }
        match center {
            Some(c) => assert!(
                c.right() <= width - 120.0,
                "the search over the buttons at {width}"
            ),
            None => assert!(width < 860.0, "no search in the title bar at {width}"),
        }
    }
}

/// A menu taller than the window opens below the title bar and scrolls:
/// its last items can be reached, the bar stays in sight.
#[test]
fn a_long_menu_fits_the_window() {
    let mut h = harness(Options::default(), vec![]);
    h.state_mut()
        .change_settings(|s| s.appearance.locale = Some(Locale::Fr));
    h.set_size(egui::vec2(1220.0, 620.0));
    h.run();
    h.query_all_by_label("Édition")
        .find(|n| n.rect().top() < 44.0)
        .unwrap()
        .click();
    h.run();
    let menu = h.ctx.memory(|m| {
        m.layer_ids()
            .filter(|l| l.order == egui::Order::Foreground)
            .filter_map(|l| m.area_rect(l.id))
            .fold(egui::Rect::NOTHING, |a, b| a.union(b))
    });
    assert!(menu.is_positive(), "the menu is open");
    assert!(
        menu.top() >= 40.0,
        "the menu covers the title bar: {menu:?}"
    );
    assert!(
        menu.bottom() <= 620.0,
        "the menu goes past the window: {menu:?}"
    );
    // It takes the height there is, not a part of it.
    assert!(menu.height() >= 480.0, "the menu is too short: {menu:?}");
    // Its last item is there, once scrolled to.
    let last_item = Locale::Fr.strings().command(CommandId::ClearBookmarks);
    h.get_by_label(last_item).scroll_to_me();
    h.run();
    let r = h.get_by_label(last_item).rect();
    assert!(r.bottom() <= 620.0 && r.top() >= 40.0, "{r:?}");
}

/// On a small screen, both side panels open, the editor keeps the most of
/// the window: each panel takes a quarter of it at most, even after it was
/// made wider on a large screen.
#[test]
fn the_side_panels_leave_the_editor_room_on_a_small_screen() {
    let dir = project();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_folder(dir.clone());
    settle(&mut h);
    h.state_mut().open_path(dir.join("src/main.rs"));
    settle(&mut h);
    h.state_mut().change_settings(|s| {
        s.layout.left_sidebar = true;
        s.layout.right_sidebar = true;
    });
    h.set_size(egui::vec2(1000.0, 680.0));
    h.run();
    let editor = h.get_by_role(Role::MultilineTextInput).rect();
    // Both panels show, and each keeps to a quarter of the window (the
    // activity bar and the gaps besides).
    assert!(
        editor.left() > 150.0 && editor.right() < 900.0,
        "{editor:?}"
    );
    assert!(
        editor.left() <= 330.0 && editor.right() >= 720.0,
        "the editor is squeezed to {editor:?} in 1000"
    );
    // On a large screen, they keep their usual width.
    h.set_size(egui::vec2(1600.0, 900.0));
    h.run();
    let editor = h.get_by_role(Role::MultilineTextInput).rect();
    assert!(editor.right() <= 1320.0, "{editor:?}");
}

/// A long state of a language server in the status bar stops before the
/// position of the cursor, which stays readable.
#[test]
fn the_status_bar_does_not_overlap_in_a_small_window() {
    let dir = project();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_folder(dir.clone());
    settle(&mut h);
    h.state_mut().open_path(dir.join("src/main.rs"));
    settle(&mut h);
    h.set_size(egui::vec2(760.0, 600.0));
    h.run();
    let bar: Vec<(String, egui::Rect)> = h
        .query_all_by_role(Role::Label)
        .chain(h.query_all_by_role(Role::Button))
        .map(|n| {
            (
                format!(
                    "{:?}",
                    n.accesskit_node().label().or(n.accesskit_node().value())
                ),
                n.rect(),
            )
        })
        .filter(|(_, r)| r.top() > 560.0 && r.width() > 0.0)
        .collect();
    for (i, (a_name, a)) in bar.iter().enumerate() {
        for (b_name, b) in &bar[i + 1..] {
            assert!(
                !a.shrink(1.0).intersects(b.shrink(1.0)),
                "two items of the status bar overlap: {a_name} {a:?} {b_name} {b:?}"
            );
        }
    }
}

/// When the next frame is asked for, as the window would be told.
fn next_wake(h: &Harness<'static, Workbench>) -> std::time::Duration {
    h.output()
        .viewport_output
        .get(&egui::ViewportId::ROOT)
        .map_or(std::time::Duration::MAX, |v| v.repaint_delay)
}

#[test]
fn a_file_no_server_reads_leaves_vyron_asleep() {
    // A minified script of no language server here: VYRON woke up every
    // two seconds to ask a server that would never come, and drew a whole
    // frame of a long line each time.
    let dir = temp("asleep");
    std::fs::write(dir.join("notes.txt"), "Nora Petit\n".repeat(50)).unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut()
        .open_path(std::fs::canonicalize(dir.join("notes.txt")).unwrap());
    settle(&mut h);
    for _ in 0..3 {
        std::thread::sleep(std::time::Duration::from_millis(900));
        h.run();
    }
    let wake = next_wake(&h);
    assert!(
        wake > std::time::Duration::from_secs(30),
        "woken up in {wake:?}"
    );
}

#[test]
fn the_caret_glides_when_moved_not_as_one_types() {
    // The caret glided after each key typed: five frames drawn for a move
    // of one character no one sees.
    let dir = temp("glide");
    std::fs::write(dir.join("notes.txt"), "Nora Petit\n".repeat(50)).unwrap();
    // Frames as on a screen: a glide lasts a few of them.
    let mut h = harness_stepped(Options::default(), vec![], 1.0 / 60.0);
    h.state_mut()
        .open_path(std::fs::canonicalize(dir.join("notes.txt")).unwrap());
    settle(&mut h);
    // Whether the editor (`editor.rs` or one of its parts, `editor/…`)
    // asked for the frame drawn after the key's.
    let editor_asks = |h: &mut Harness<'static, Workbench>| {
        h.step();
        h.ctx.repaint_causes().iter().any(|c| {
            c.file
                .replace('\\', "/")
                .contains("vyron-editor-view/src/editor")
        })
    };
    for c in ["z", "q", "x"] {
        h.event(egui::Event::Text(c.into()));
        h.step();
        // Nor in the frames just after, while the line is laid out again.
        for _ in 0..3 {
            assert!(!editor_asks(&mut h), "{:?}", h.ctx.repaint_causes());
        }
        h.run();
    }
    // Moved with the keyboard once the typing stopped, it still glides.
    h.run_steps(12);
    h.key_press(egui::Key::End);
    h.step();
    assert!(editor_asks(&mut h), "{:?}", h.ctx.repaint_causes());
    h.run();
    let doc = h.state().active_document().unwrap();
    assert_eq!(doc.buffer.selection().head, "zqxNora Petit".len());
}

/// The area painted again in the colour it already had, with nothing
/// painted between: work for nothing, and on a computer without a
/// graphics card, as costly as text. In screens of the window.
fn painted_again(h: &Harness<'static, Workbench>) -> f32 {
    fn flat(
        shape: &egui::Shape,
        clip: egui::Rect,
        out: &mut Vec<(egui::Rect, Option<egui::Color32>)>,
    ) {
        match shape {
            egui::Shape::Vec(shapes) => {
                for s in shapes {
                    flat(s, clip, out);
                }
            }
            egui::Shape::Rect(r) => {
                let opaque = (r.fill.a() == 255).then_some(r.fill);
                out.push((r.rect.intersect(clip), opaque));
            }
            other => out.push((other.visual_bounding_rect().intersect(clip), None)),
        }
    }
    let mut painted = Vec::new();
    for c in &h.output().shapes {
        flat(&c.shape, c.clip_rect, &mut painted);
    }
    let screen = h.ctx.content_rect().area();
    let mut again = 0.0;
    for (i, &(rect, fill)) in painted.iter().enumerate() {
        let Some(fill) = fill else { continue };
        if rect.area() <= 0.0 {
            continue;
        }
        // The last thing painted under it.
        let under = painted[..i]
            .iter()
            .rposition(|(r, _)| r.intersects(rect) && r.area() > 0.0);
        if let Some(k) = under
            && painted[k].1 == Some(fill)
            && painted[k].0.contains_rect(rect)
        {
            again += rect.area();
        }
    }
    again / screen
}

#[test]
fn the_window_is_not_painted_again_in_the_colour_it_has() {
    // The base of the window was painted three times under the panels, and
    // the text area twice on its card: half of what is painted at each
    // frame, the cost of a frame where there is no graphics card.
    let dir = temp("painted");
    std::fs::write(
        dir.join("notes.rs"),
        "fn main() {\n    let nora = 1;\n}\n".repeat(40),
    )
    .unwrap();
    let mut h = harness(Options::default(), vec![]);
    assert!(painted_again(&h) < 0.01, "welcome: {}", painted_again(&h));
    h.state_mut()
        .open_path(std::fs::canonicalize(dir.join("notes.rs")).unwrap());
    settle(&mut h);
    assert!(painted_again(&h) < 0.01, "a file: {}", painted_again(&h));
    h.state_mut().run(CommandId::SplitEditor);
    h.run();
    assert!(painted_again(&h) < 0.01, "split: {}", painted_again(&h));
}

#[test]
fn the_text_follows_the_caret_at_once_as_one_types() {
    // At the end of a long file, each key scrolled the text to the caret
    // with an animation: ten frames drawn for a few pixels.
    let dir = temp("follow");
    std::fs::write(dir.join("notes.txt"), "Nora Petit\n".repeat(400)).unwrap();
    let mut h = harness_stepped(Options::default(), vec![], 1.0 / 60.0);
    h.state_mut()
        .open_path(std::fs::canonicalize(dir.join("notes.txt")).unwrap());
    settle(&mut h);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::End);
    h.run();
    h.run_steps(30);
    let scrolls = |h: &mut Harness<'static, Workbench>| {
        h.step();
        h.ctx
            .repaint_causes()
            .iter()
            .any(|c| c.file.ends_with("scroll_area.rs"))
    };
    for c in ["z", "q", "x", " ", "v"] {
        h.event(egui::Event::Text(c.into()));
        h.step();
        for _ in 0..3 {
            assert!(!scrolls(&mut h), "{c:?}: {:?}", h.ctx.repaint_causes());
        }
        h.run();
    }
    assert!(
        h.state()
            .active_document()
            .unwrap()
            .buffer
            .text()
            .ends_with("zqx v")
    );
}

#[test]
fn escape_in_the_palette_gives_the_keyboard_back_to_the_text() {
    let dir = temp("palette-escape");
    std::fs::write(dir.join("notes.txt"), "Nora\n").unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut()
        .open_path(std::fs::canonicalize(dir.join("notes.txt")).unwrap());
    settle(&mut h);
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::P);
    h.run();
    h.event(Event::Text("sa".into()));
    h.run();
    h.key_press(Key::Escape);
    h.run();
    assert!(!h.state().palette_is_open());
    // What is typed goes in the text; it was lost until a click.
    h.event(Event::Text("x".into()));
    h.run();
    let doc = h.state().active_document().unwrap();
    assert_eq!(doc.buffer.text(), "xNora\n");
}

/// A project of one file, open on its welcome screen.
fn on_the_welcome_of_a_project(name: &str) -> Harness<'static, Workbench> {
    let dir = temp(name);
    std::fs::write(dir.join("main.rs"), "fn main() {}\n").unwrap();
    let mut h = harness(Options::default(), vec![Some(dir)]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.run();
    settle(&mut h);
    h.run();
    h
}

#[test]
fn the_welcome_of_a_project_starts_with_what_understands_it() {
    let mut h = on_the_welcome_of_a_project("understand-first");
    let s = Locale::En.strings();
    let top = |h: &Harness<'static, Workbench>, label: &str| {
        h.query_all_by_label(label)
            .map(|n| n.rect())
            .filter(|r| r.top() > 44.0 && r.left() > 300.0)
            .map(|r| r.top())
            .fold(f32::INFINITY, f32::min)
    };
    // Its health, then the views, then the first steps.
    let health = h.get_by_label_contains("Health of").rect().top();
    let views = [
        CommandId::SearchByMeaning,
        CommandId::ShowHotspots,
        CommandId::ShowKnowledgeMap,
        CommandId::ShowMemory,
        CommandId::AskAgent,
    ];
    for c in views {
        let view = top(&h, s.command(c));
        assert!(view > health, "{c:?} under the health");
        assert!(view < top(&h, "New File"), "{c:?} before the first steps");
        assert!(view.is_finite(), "{c:?} is on the screen");
    }
    // The name of VYRON does not push the health down.
    assert!(health < 120.0, "at the top: {health}");
    // One click opens each.
    let opened = |h: &Harness<'static, Workbench>, c: CommandId| {
        let w = h.state();
        match c {
            CommandId::SearchByMeaning => w.understand.meaning.open,
            CommandId::ShowHotspots => w.understand.hotspots.open,
            CommandId::ShowKnowledgeMap => w.understand.knowledge.open,
            CommandId::ShowMemory => w.understand.memory.open,
            // The assistant, in the mode of the agent.
            _ => {
                let on = Some(egui::accesskit::Toggled::True);
                h.query_all_by_label_contains(s.agent)
                    .any(|n| n.accesskit_node().toggled() == on)
            }
        }
    };
    for c in views {
        let mut h = on_the_welcome_of_a_project("understand-click");
        assert!(!opened(&h, c), "{c:?} is closed at first");
        h.get_by_label(s.command(c)).click();
        h.run();
        settle(&mut h);
        assert!(opened(&h, c), "{c:?} after a click");
    }
    // Without a project, the logo and the first steps.
    let h2 = harness(Options::default(), vec![]);
    h2.get_by_label("The IDE that understands your code.");
    assert!(
        h2.query_by_label(s.command(CommandId::ShowHotspots))
            .is_none()
    );
    // The guide that explains them, from there.
    h.get_by_label_contains("Understand a project").click();
    h.run();
    h.get_by_label("VYRON guide");
    h.get_by_label(s.gi_project.split("\n\n").next().unwrap());
}

#[test]
fn the_guide_to_understand_a_project_speaks_three_languages() {
    for (locale, title, menu) in [
        (Locale::En, "Understand a project", "Understand"),
        (Locale::Fr, "Comprendre un projet", "Comprendre"),
        (Locale::Es, "Entender un proyecto", "Entender"),
    ] {
        let mut h = harness(Options::default(), vec![]);
        h.state_mut()
            .change_settings(|s| s.appearance.locale = Some(locale));
        h.state_mut().run(CommandId::ShowGuide);
        h.run();
        h.get_by_label_contains(title).click();
        h.run();
        let s = locale.strings();
        assert!(s.gi_project.contains(menu), "it names the menu");
        for paragraph in s.gi_project.split("\n\n") {
            h.get_by_label(paragraph);
        }
        h.get_by_label(s.command(CommandId::ShowProjectHealth));
    }
}

#[test]
fn the_views_that_understand_the_project_have_a_menu_and_the_tools_keep_theirs() {
    let s = Locale::En.strings();
    let shown = |title: &str, commands: &[CommandId]| {
        let mut h = harness(Options::default(), vec![]);
        h.set_size(egui::vec2(1440.0, 1200.0));
        h.run();
        h.query_all_by_label(title)
            .find(|n| n.rect().top() < 44.0)
            .unwrap_or_else(|| panic!("the menu {title}"))
            .click();
        h.run();
        commands
            .iter()
            .filter(|c| h.query_all_by_label_contains(s.command(**c)).count() > 0)
            .count()
    };
    let understand = [
        CommandId::ShowProjectHealth,
        CommandId::SearchByMeaning,
        CommandId::ShowHotspots,
        CommandId::ShowKnowledgeMap,
        CommandId::ShowGraph,
        CommandId::ShowRadar,
        CommandId::ShowTestRadar,
        CommandId::ShowDependencies,
        CommandId::ShowTimeline,
        CommandId::ShowRepoWeight,
        CommandId::ShowMemory,
        CommandId::PinNote,
        CommandId::ShowTours,
        CommandId::AddTourStep,
        CommandId::AskAgent,
    ];
    assert_eq!(shown("Understand", &understand), understand.len());
    let tools = [
        CommandId::ShowPipeline,
        CommandId::ShowObservatory,
        CommandId::ShowBuildFlow,
        CommandId::ShowBuildCenter,
        CommandId::ShowWorkflows,
        CommandId::ShowWorkspaces,
        CommandId::ShowLogLens,
        CommandId::ShowDataViewer,
        CommandId::ShowEnvInspector,
        CommandId::ShowWorkJournal,
        CommandId::ShowCodePlayground,
        CommandId::ShowUnicodeGuard,
        CommandId::ShowColorStudio,
        CommandId::ShowChangelogWriter,
        CommandId::ShowPortMonitor,
        CommandId::ShowDatabaseStudio,
        CommandId::ShowSecurityScanner,
        CommandId::ShowDecoder,
        CommandId::ShowWebSecurity,
        CommandId::ShowSecretHistory,
        CommandId::ShowThreatModel,
        CommandId::ShowSecurityLab,
        CommandId::ShowSecurityToolkit,
        CommandId::ShowGameStudio,
        CommandId::ShowModelStudio,
        CommandId::ShowRegexLab,
        CommandId::SendHttpRequest,
        CommandId::ShowExtensions,
    ];
    assert_eq!(shown("Tools", &tools), tools.len());
}

#[test]
fn the_tiles_of_a_project_hold_their_words_in_a_narrow_window() {
    for (width, locale) in [
        (640.0, Locale::Fr),
        (720.0, Locale::Es),
        (720.0, Locale::En),
    ] {
        let mut h = on_the_welcome_of_a_project("understand-narrow");
        h.state_mut().change_settings(|s| {
            s.appearance.locale = Some(locale);
            s.layout.right_sidebar = true;
        });
        h.set_size(egui::vec2(width, 760.0));
        h.run();
        h.run();
        let s = locale.strings();
        let rect = |label: &str| h.get_by_label_contains(label).rect();
        let title = rect(&s.menu_understand.to_uppercase());
        let guide = rect(s.gt_project);
        assert!(
            !title.intersects(guide),
            "the guide over the title at {width}: {title:?} {guide:?}"
        );
        // The whole card of the health is as wide as the tiles.
        let open = rect(s.ph_welcome_open);
        assert!(
            open.right() <= rect(s.command(CommandId::AskAgent)).right(),
            "{open:?}"
        );
        // The title of the explorer stops where its buttons start.
        let explorer = h
            .query_all_by_label(&s.explorer.to_uppercase())
            .map(|n| n.rect())
            .next()
            .unwrap();
        let button = h
            .query_all_by_label(s.ex_new_file)
            .map(|n| n.rect())
            .find(|r| r.top() < 100.0)
            .unwrap();
        assert!(explorer.right() <= button.left(), "{explorer:?} {button:?}");
        // A tile is as tall as its words, whatever its width.
        let tile = rect(s.command(CommandId::AskAgent));
        let words = (tile.width() - 28.0).max(1.0);
        let lines = (s.un_agent_hint.chars().count() as f32 * 5.0 / words).ceil();
        assert!(
            tile.height() >= 52.0 + lines * 13.0,
            "{lines} lines in {tile:?} at {width}"
        );
    }
}

/// Moves the keyboard with Tab, `steps` times: how many places it was on, and
/// those where no ring shows it, whole.
fn walk(h: &mut Harness<'static, Workbench>, steps: usize) -> (usize, Vec<String>) {
    let mut seen = std::collections::HashSet::new();
    let mut hidden = Vec::new();
    for _ in 0..steps {
        h.key_press(Key::Tab);
        h.run();
        let Some(id) = h.ctx.memory(|m| m.focused()) else {
            continue;
        };
        if !seen.insert(id) || h.ctx.text_edit_focused() {
            continue;
        }
        let place = h.get_by(|n| n.is_focused()).rect();
        let rings: Vec<_> = h
            .output()
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Rect(r) if r.stroke.width == 1.5 => Some(r.rect),
                _ => None,
            })
            .collect();
        let around = |ring: &egui::Rect| {
            // An area is cut by its view: the ring is inside.
            ring.contains_rect(place) || place.height() > 64.0 && place.contains_rect(*ring)
        };
        if !rings.iter().any(around) {
            hidden.push(format!("{place:?}, rings {rings:?}"));
        }
    }
    (seen.len(), hidden)
}

#[test]
fn one_sees_where_the_keyboard_is() {
    let dir = project();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    let (places, hidden) = walk(&mut h, 60);
    assert!(places > 20, "{places}");
    assert!(hidden.is_empty(), "{hidden:#?}");
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    let (places, hidden) = walk(&mut h, 120);
    assert!(places > 30, "{places}");
    assert!(hidden.is_empty(), "{hidden:#?}");
    h.state_mut().run(CommandId::OpenSettings);
    settle(&mut h);
    let (places, hidden) = walk(&mut h, 60);
    assert!(places > 10, "{places}");
    assert!(hidden.is_empty(), "{hidden:#?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn one_key_goes_from_one_area_to_the_next() {
    let dir = project();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().change_settings(|s| {
        s.layout.right_sidebar = true;
        s.layout.bottom_panel = true;
    });
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().run(CommandId::NewFile);
    settle(&mut h);
    let editor = h.get_by_role(Role::MultilineTextInput);
    editor.focus();
    h.run();
    let on = |h: &Harness<'static, Workbench>| h.ctx.memory(|m| m.focused());
    let text = on(&h).expect("the editor");
    let around = |h: &mut Harness<'static, Workbench>, back: bool| {
        let shift = if back {
            Modifiers::SHIFT
        } else {
            Modifiers::NONE
        };
        let mut stops = Vec::new();
        loop {
            h.key_press_modifiers(Modifiers::COMMAND | shift, Key::F6);
            h.run_steps(4);
            let stop = on(h).expect("an area");
            stops.push(stop);
            if stop == text || stops.len() > 10 {
                return stops;
            }
        }
    };
    // The bottom, the right, the status, the title, the activity bar, the
    // explorer, and the text again.
    let mut stops = around(&mut h, false);
    assert_eq!(stops.len(), 7, "{stops:?}");
    let tab = "\t";
    assert!(
        !h.state()
            .active_document()
            .unwrap()
            .buffer
            .text()
            .contains(tab)
    );
    // The same, the other way.
    let mut back = around(&mut h, true);
    assert_eq!((stops.pop(), back.pop()), (Some(text), Some(text)));
    back.reverse();
    assert_eq!(back, stops);
    // What is hidden is not gone to.
    h.state_mut().change_settings(|s| {
        s.layout.right_sidebar = false;
        s.layout.left_sidebar = false;
    });
    settle(&mut h);
    assert_eq!(around(&mut h, false).len(), 5);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_text_has_a_caret_and_no_ring() {
    let mut h = harness(Options::default(), vec![]);
    h.get_by_label("New File").click();
    h.run();
    h.get_by_role_and_label(Role::MultilineTextInput, "Untitled-1")
        .focus();
    h.run();
    assert_eq!(vyron_panel::chrome::keyboard_on(&h.ctx), None);
}

#[test]
fn every_setting_has_a_name_for_a_screen_reader() {
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().run(CommandId::OpenSettings);
    settle(&mut h);
    let tabs = |h: &Harness<'static, Workbench>| -> Vec<String> {
        h.query_all_by_role(Role::Tab)
            .filter_map(|n| n.accesskit_node().label())
            .collect()
    };
    let parts = tabs(&h);
    assert!(parts.len() >= 12, "{parts:?}");
    for part in parts {
        h.get_by_role_and_label(Role::Tab, &part).click();
        h.run();
        h.run();
        // The controls whose name is not told: a slider says its value only.
        h.check_accessibility();
    }
    h.get_by_role_and_label(Role::Tab, "Appearance").click();
    h.run();
    h.get_by_role_and_label(Role::Slider, "Editor text size");
}

#[test]
fn a_window_tells_its_name_to_a_screen_reader() {
    let dir = temp("window-names");
    std::fs::write(dir.join("a.txt"), "one\n").unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_folder(dir.clone());
    settle(&mut h);
    let windows = |h: &Harness<'static, Workbench>| -> Vec<Option<String>> {
        h.query_all_by_role(Role::Dialog)
            .map(|n| n.accesskit_node())
            // A list or a menu, open over the page, is one too.
            .filter(|n| n.is_modal())
            .map(|n| n.label())
            .collect()
    };
    assert!(windows(&h).is_empty());
    // One of the tools, and a question.
    h.state_mut().run(CommandId::ShowTestRadar);
    settle(&mut h);
    assert_eq!(windows(&h), [Some("Test Radar".to_owned())]);
    // Where it is, too: its title is in it, and it is not the whole page.
    let place = h
        .query_all_by_role(Role::Dialog)
        .find(|n| n.accesskit_node().is_modal());
    let place = place.unwrap().rect();
    let title = h.query_all_by_label("Test Radar");
    let within = title.filter(|n| n.accesskit_node().role() == Role::Label);
    assert!(within.map(|n| n.rect()).all(|r| place.contains_rect(r)));
    assert!(place.size().x < h.ctx.content_rect().width());
    h.key_press(egui::Key::Escape);
    settle(&mut h);
    h.get_by_label("a.txt").click_secondary();
    h.run();
    h.get_by_label("Move to Trash").click();
    h.run();
    let asked = windows(&h);
    assert_eq!(asked.len(), 1);
    assert!(
        asked[0].as_ref().is_some_and(|q| q.contains("a.txt")),
        "{asked:?}"
    );
}

/// A long line of the output is read to its end: it used to go under the bar
/// on the right, with nothing to scroll.
#[test]
fn a_long_line_of_the_output_is_read_to_its_end() {
    let options = Options::default();
    let long = format!("{}end", "the/long/path/of/a/file/".repeat(30));
    let level = vyron_core::log::Level::Warn;
    options.log.push(level, "test", long.clone());
    let mut h = harness(options, vec![]);
    h.state_mut().run(CommandId::ToggleRightSidebar);
    h.state_mut().run(CommandId::ToggleBottomPanel);
    h.run();
    h.get_by_label("Output").click();
    h.run();
    let panel = h.get_by_label("Outline").rect().left();
    let before = h.get_by_label(&long).rect();
    assert!(before.right() > panel, "it is a long one");
    h.hover_at(egui::pos2(panel - 100.0, before.center().y));
    h.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(-20_000.0, 0.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers: Modifiers::NONE,
    });
    h.run();
    h.run();
    let after = h.get_by_label(&long).rect();
    assert!(after.right() <= panel, "{after} in what ends at {panel}");
}
