//! The windows over the workbench: while one is open, the mouse, the wheel,
//! the hints and the keyboard stay in it; closed, the keyboard goes back to
//! where it was.

use crate::common::*;
use egui::{Event, Key, Modifiers, Order, Pos2, Role, pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{Queryable, by};
use vyron_core::CommandId;
use vyron_ui::{Confirm, Options, Workbench};

type Window = Harness<'static, Workbench>;

/// The windows looked at, each with its command and its id: those of the
/// common frame, those with a frame of their own, and the palette.
const WINDOWS: [(CommandId, &str); 9] = [
    (CommandId::CommandPalette, ""),
    (CommandId::OpenOnlineProject, "vyron-online-open"),
    (CommandId::OpenSettings, "vyron-preferences"),
    (CommandId::ShowGuide, "vyron-guide"),
    (CommandId::About, "vyron-about"),
    (CommandId::ShowRegexLab, "vyron-regex-lab"),
    (CommandId::ShowPortMonitor, "vyron-port-monitor"),
    (CommandId::ShowDependencies, "vyron-guardian"),
    (CommandId::ShowTimeline, "vyron-timeline"),
];

/// A project with a long file open, and the keyboard in it.
fn with_a_file() -> Window {
    let dir = project();
    let file = dir.join("src/main.rs");
    std::fs::write(&file, "let nora = 1;\n".repeat(400)).unwrap();
    let mut h = harness(Options::default(), vec![Some(dir)]);
    // Tall: the page shows under the tallest window.
    h.set_size(vec2(1280.0, 1000.0));
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().open_path(file);
    settle(&mut h);
    h
}

fn open(h: &mut Window, command: CommandId) {
    h.state_mut().run(command);
    // Some look for something without end: a few frames, not until it is still.
    h.run_steps(6);
}

fn is_open(h: &Window, id: &str) -> bool {
    if id.is_empty() {
        return h.state().palette_is_open();
    }
    let id = egui::Id::unique(id);
    h.ctx
        .memory(|m| m.areas().visible_layer_ids().iter().any(|l| l.id == id))
}

/// Closes the window: by Escape, or by its cross for those that keep it.
fn close(h: &mut Window, id: &str) {
    h.key_press(Key::Escape);
    h.run_steps(4);
    if is_open(h, id) {
        h.get_by_label("Close window").click();
        h.run_steps(4);
    }
    assert!(!is_open(h, id), "{id} is still open");
}

fn click_at(h: &mut Window, at: Pos2) {
    h.hover_at(at);
    h.run_steps(2);
    h.drag_at(at);
    h.run_steps(2);
    h.drop_at(at);
    h.run_steps(4);
}

fn wheel(h: &mut Window, at: Pos2, modifiers: Modifiers) {
    h.event(Event::PointerMoved(at));
    h.event(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        delta: vec2(0.0, -3.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers,
    });
    h.run_steps(8);
}

/// The button of the explorer, in the bar of the left: no window covers it.
const EXPLORER: Pos2 = pos2(26.0, 68.0);

/// The bottom of the editor, which no window covers either.
fn low_in_the_editor(h: &Window) -> Pos2 {
    let editor = h.get_by_role_and_label(Role::MultilineTextInput, "main.rs");
    pos2(editor.rect().left() + 200.0, 900.0)
}

fn has_explorer(h: &Window) -> bool {
    h.state().settings().layout.left_sidebar
}

fn text(h: &Window) -> String {
    h.state().active_document().unwrap().buffer.text()
}

/// Whether what has the keyboard is in the page, under the windows.
fn keyboard_in_the_page(h: &Window) -> Option<bool> {
    let id = h.ctx.memory(|m| m.focused())?;
    let layer = h
        .ctx
        .viewport(|v| v.prev_pass.widgets.get(id).map(|w| w.layer_id))?;
    Some(layer.order == Order::Background)
}

/// How many hints are shown.
fn hints(h: &Window) -> usize {
    h.ctx.memory(|m| {
        let layers = m.areas().visible_layer_ids();
        layers.iter().filter(|l| l.order == Order::Tooltip).count()
    })
}

#[test]
fn a_click_on_the_page_behind_a_window_does_nothing() {
    let mut h = with_a_file();
    let low = low_in_the_editor(&h);
    // Without a window, they do something.
    assert!(has_explorer(&h));
    click_at(&mut h, EXPLORER);
    assert!(!has_explorer(&h));
    click_at(&mut h, EXPLORER);
    assert!(has_explorer(&h));
    h.run();
    for (command, id) in WINDOWS {
        let caret = h.state().active_document().unwrap().buffer.caret_position();
        open(&mut h, command);
        assert!(is_open(&h, id), "{command:?}");
        click_at(&mut h, EXPLORER);
        assert!(has_explorer(&h), "{command:?}: a click went through");
        click_at(&mut h, low);
        // Dragged too.
        h.drag_at(low);
        h.run_steps(2);
        h.hover_at(low - vec2(60.0, 40.0));
        h.run_steps(2);
        h.drop_at(low - vec2(60.0, 40.0));
        h.run_steps(2);
        let buffer = &h.state().active_document().unwrap().buffer;
        assert!(buffer.selection().is_empty(), "{command:?}");
        assert_eq!(
            buffer.caret_position(),
            caret,
            "{command:?}: the caret moved"
        );
        // None closes: what is being done in it would be lost.
        assert!(is_open(&h, id), "{command:?}: closed by a click outside");
        close(&mut h, id);
    }
}

#[test]
fn a_click_behind_a_window_does_not_change_the_theme() {
    let mut h = harness(Options::default(), vec![]);
    let theme = h.state().theme().name.clone();
    let tile = h.get_by_label("VYRON Ember").rect();
    // On the part of it the window leaves to be seen.
    let at = pos2(tile.right() - 4.0, tile.center().y);
    open(&mut h, CommandId::OpenOnlineProject);
    let window = h
        .ctx
        .memory(|m| m.area_rect(egui::Id::unique("vyron-online-open")))
        .unwrap();
    assert!(!window.contains(at), "{window:?} covers {at:?}");
    click_at(&mut h, at);
    assert_eq!(h.state().theme().name, theme);
}

#[test]
fn the_wheel_behind_a_window_scrolls_nothing() {
    let mut h = with_a_file();
    let low = low_in_the_editor(&h);
    let scroll = |h: &Window| h.state().active_document().unwrap().view.scroll_y;
    let size = |h: &Window| h.state().settings().appearance.editor_font_size;
    let first = size(&h);
    for (command, id) in WINDOWS {
        open(&mut h, command);
        assert!(is_open(&h, id), "{command:?}");
        wheel(&mut h, low, Modifiers::NONE);
        assert_eq!(scroll(&h), 0.0, "{command:?}");
        wheel(&mut h, low, Modifiers::COMMAND);
        assert_eq!(size(&h), first, "{command:?}");
        close(&mut h, id);
    }
    wheel(&mut h, low, Modifiers::NONE);
    assert!(scroll(&h) > 0.0, "it scrolls once they are closed");
}

#[test]
fn tab_stays_in_the_window() {
    for (command, id) in WINDOWS {
        let mut h = with_a_file();
        open(&mut h, command);
        assert!(is_open(&h, id), "{command:?}");
        let mut reached = 0;
        for modifiers in [Modifiers::NONE, Modifiers::SHIFT] {
            for _ in 0..30 {
                h.key_press_modifiers(modifiers, Key::Tab);
                h.run_steps(2);
                match keyboard_in_the_page(&h) {
                    Some(true) => panic!("{command:?}: Tab went behind the window"),
                    Some(false) => reached += 1,
                    None => {}
                }
            }
        }
        assert!(reached > 30, "{command:?}: {reached}");
        assert!(is_open(&h, id), "{command:?}");
    }
}

#[test]
fn what_is_typed_over_a_window_does_not_go_behind_and_the_text_gets_the_keyboard_back() {
    for (command, id) in WINDOWS {
        let mut h = with_a_file();
        let before = text(&h);
        open(&mut h, command);
        h.event(Event::Text("q".into()));
        h.run_steps(3);
        assert_eq!(text(&h), before, "{command:?}: typed in the page");
        close(&mut h, id);
        h.event(Event::Text("x".into()));
        h.run_steps(3);
        assert_eq!(text(&h), format!("x{before}"), "{command:?}");
    }
}

#[test]
fn the_hint_of_what_is_behind_goes_when_a_window_opens() {
    for (command, id) in WINDOWS {
        let mut h = with_a_file();
        h.hover_at(EXPLORER);
        h.run_steps(10);
        assert_eq!(hints(&h), 1, "the hint of the button");
        open(&mut h, command);
        assert!(is_open(&h, id), "{command:?}");
        assert_eq!(hints(&h), 0, "{command:?}: over the window");
        // Nor does one come while the mouse moves there.
        h.hover_at(EXPLORER + vec2(3.0, 48.0));
        h.run_steps(10);
        assert_eq!(hints(&h), 0, "{command:?}");
        close(&mut h, id);
        h.hover_at(EXPLORER);
        h.run_steps(10);
        assert_eq!(hints(&h), 1, "{command:?}: closed, it is back");
    }
}

#[test]
fn the_lists_of_a_window_answer_and_go_before_it() {
    let mut h = with_a_file();
    open(&mut h, CommandId::OpenOnlineProject);
    h.get_by_label("Address of the project").focus();
    h.run_steps(2);
    h.event(Event::Text("https://git.example.com/nora/app".into()));
    h.run_steps(4);
    let listed = |h: &Window| h.query_by_label("GitLab").is_some();
    h.get(by().role(Role::ComboBox)).click();
    h.run_steps(4);
    assert!(listed(&h));
    // A click outside closes the list, and neither the window nor its text.
    click_at(&mut h, EXPLORER);
    assert!(!listed(&h) && has_explorer(&h));
    assert!(is_open(&h, "vyron-online-open"));
    h.get(by().role(Role::ComboBox)).click();
    h.run_steps(4);
    h.get_by_label("GitLab").click();
    h.run_steps(4);
    let chosen = h.get(by().role(Role::ComboBox));
    assert!(chosen.value().is_some_and(|v| v.contains("GitLab")));
}

#[test]
fn a_question_over_a_window_is_answered_before_it() {
    let mut h = with_a_file();
    h.event(Event::Text("x".into()));
    h.run();
    open(&mut h, CommandId::ShowRegexLab);
    h.state_mut().quit();
    h.run_steps(6);
    assert_eq!(h.state().confirm(), Some(Confirm::Quit));
    // Tab goes through its buttons, not through the window under it.
    for _ in 0..6 {
        h.key_press(Key::Tab);
        h.run_steps(2);
        let id = h.ctx.memory(|m| m.focused()).expect("a button");
        let layer = h
            .ctx
            .viewport(|v| v.prev_pass.widgets.get(id).map(|w| w.layer_id));
        assert_eq!(layer.unwrap().id, egui::Id::unique("vyron-confirm"));
    }
    // One Escape answers the question, the next closes the window.
    h.key_press(Key::Escape);
    h.run_steps(4);
    assert_eq!(h.state().confirm(), None);
    assert!(is_open(&h, "vyron-regex-lab"));
    h.state_mut().quit();
    h.run_steps(6);
    h.get_by_label("Cancel").click();
    h.run_steps(4);
    assert_eq!(h.state().confirm(), None);
    assert!(is_open(&h, "vyron-regex-lab"));
    h.key_press(Key::Escape);
    h.run_steps(4);
    assert!(!is_open(&h, "vyron-regex-lab"));
}

#[test]
fn a_window_opened_from_another_is_in_front() {
    let mut h = with_a_file();
    open(&mut h, CommandId::ShowRegexLab);
    open(&mut h, CommandId::OpenSettings);
    let layer = h.ctx.memory(|m| m.layer_id_at(pos2(640.0, 400.0)));
    assert_eq!(layer.unwrap().id, egui::Id::unique("vyron-preferences"));
    // Escape is for the one in front: it does not close the one behind.
    h.key_press(Key::Escape);
    h.run_steps(4);
    assert!(!is_open(&h, "vyron-preferences"));
    assert!(is_open(&h, "vyron-regex-lab"), "one at a time");
    close(&mut h, "vyron-regex-lab");
}

#[test]
fn a_break_is_suggested_over_a_window() {
    let mut h = with_a_file();
    let ask = |h: &mut Window| {
        h.state_mut().layout.comfort.since = Some(-50.0 * 60.0);
        h.state_mut().layout.comfort.snooze = 0.0;
        h.run_steps(4);
        assert!(h.state().layout.comfort.ask);
    };
    // Before the window, then after it.
    ask(&mut h);
    open(&mut h, CommandId::ShowRegexLab);
    click_at(&mut h, EXPLORER);
    h.get_by_label("In 10 minutes").click();
    h.run_steps(4);
    assert!(!h.state().layout.comfort.ask);
    ask(&mut h);
    h.get_by_label("In 10 minutes").click();
    h.run_steps(4);
    assert!(!h.state().layout.comfort.ask);
    assert!(is_open(&h, "vyron-regex-lab"));
}

#[test]
fn a_file_dropped_on_vyron_opens_whatever_the_window() {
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
    let file = temp("dropped").join("notes.txt");
    std::fs::write(&file, "Nora\n").unwrap();
    let mut h = with_a_file();
    open(&mut h, CommandId::ShowRegexLab);
    h.input_mut()
        .dropped_files
        .push(std::sync::Arc::new(Dropped(file)));
    h.run_steps(2);
    settle(&mut h);
    assert_eq!(text(&h), "Nora\n");
}

#[test]
fn a_name_being_written_is_not_lost_by_a_click_outside() {
    let mut h = with_a_file();
    h.get_by_label("New File…").click();
    h.run_steps(4);
    assert!(is_open(&h, "vyron-name"));
    h.event(Event::Text("nora.rs".into()));
    h.run_steps(3);
    click_at(&mut h, EXPLORER);
    assert!(is_open(&h, "vyron-name"));
    h.key_press(Key::Escape);
    h.run_steps(4);
    assert!(!is_open(&h, "vyron-name"));
}

#[test]
fn a_command_of_the_palette_gives_the_keyboard_to_what_it_opens() {
    let focused = |h: &Window| h.ctx.memory(|m| m.focused());
    for (command, title) in [
        (CommandId::Find, "Find"),
        (CommandId::FindInProject, "Find in Project"),
        (CommandId::ShowExplorer, "Explorer"),
    ] {
        let mut h = with_a_file();
        open(&mut h, command);
        let wanted = focused(&h);
        assert!(wanted.is_some(), "{command:?}");

        let mut h = with_a_file();
        assert_ne!(focused(&h), wanted, "{command:?}");
        open(&mut h, CommandId::CommandPalette);
        h.event(Event::Text(title.to_owned()));
        h.run_steps(3);
        h.key_press(Key::Enter);
        h.run_steps(6);
        assert!(!h.state().palette_is_open());
        assert_eq!(focused(&h), wanted, "{command:?}");
    }
}

#[test]
fn the_explorer_shown_from_a_window_gets_the_keyboard() {
    let explorer = |h: &Window| {
        let id = egui::Id::unique("vyron-explorer-keys");
        h.ctx.memory(|m| m.has_focus(id))
    };
    // From the guide, the left panel being closed.
    let mut h = with_a_file();
    h.state_mut().run(CommandId::ToggleLeftSidebar);
    h.run();
    let before = text(&h);
    open(&mut h, CommandId::ShowGuide);
    h.get_by_label_contains("Every shortcut").scroll_to_me();
    h.run_steps(4);
    h.get_by_label_contains("Every shortcut").click();
    h.run_steps(4);
    h.event(Event::Text("Explorer".into()));
    h.run_steps(4);
    // The button of its row, the first of those found.
    h.query_all_by_label(vyron_core::Locale::En.strings().guide_try)
        .min_by(|a, b| a.rect().top().total_cmp(&b.rect().top()))
        .unwrap()
        .click();
    h.run_steps(8);
    assert!(!is_open(&h, "vyron-guide"));
    assert!(explorer(&h), "from the guide");
    h.key_press(Key::End);
    h.event(Event::Text("c".into()));
    h.run_steps(3);
    assert_eq!(text(&h), before, "typed in the text");

    // Asked while a window stays open: the window keeps the keyboard, and
    // the explorer gets it once the window closes.
    let mut h = with_a_file();
    open(&mut h, CommandId::ShowRegexLab);
    let field = h.ctx.memory(|m| m.focused());
    assert!(field.is_some());
    h.state_mut().run(CommandId::ShowExplorer);
    h.run_steps(6);
    assert_eq!(h.ctx.memory(|m| m.focused()), field);
    close(&mut h, "vyron-regex-lab");
    assert!(explorer(&h), "once the window is closed");
}

#[cfg(unix)]
#[test]
fn the_keyboard_goes_back_to_a_terminal_when_no_file_is_open() {
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().run(CommandId::ToggleTerminal);
    h.run_steps(6);
    assert!(h.state().terminal_focus().0);
    for (command, id) in WINDOWS {
        // These two are about a file, and about a project.
        if matches!(
            command,
            CommandId::ShowTimeline | CommandId::ShowDependencies
        ) {
            continue;
        }
        open(&mut h, command);
        assert!(is_open(&h, id), "{command:?}");
        assert!(!h.state().terminal_focus().0, "{command:?}");
        close(&mut h, id);
        assert!(h.state().terminal_focus().0, "{command:?}");
    }
}

#[test]
fn the_keyboard_goes_back_to_the_cell_of_a_notebook() {
    let path = temp("windows-notebook").join("nora.ipynb");
    let cell = r#"{"cell_type": "code", "id": "b", "metadata": {}, "execution_count": null,
        "outputs": [], "source": ["print(42)"]}"#;
    let book =
        format!(r#"{{"cells": [{cell}], "metadata": {{}}, "nbformat": 4, "nbformat_minor": 5}}"#);
    std::fs::write(&path, book).unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_path(path);
    settle(&mut h);
    h.get_by_role(Role::MultilineTextInput).click();
    h.run_steps(4);
    let cell = h.ctx.memory(|m| m.focused());
    assert!(cell.is_some());
    for (command, id) in [
        (CommandId::ShowRegexLab, "vyron-regex-lab"),
        (CommandId::ShowGuide, "vyron-guide"),
        (CommandId::OpenSettings, "vyron-preferences"),
        (CommandId::CommandPalette, ""),
    ] {
        open(&mut h, command);
        assert!(is_open(&h, id), "{command:?}");
        close(&mut h, id);
        assert_eq!(h.ctx.memory(|m| m.focused()), cell, "{command:?}");
    }
}

#[test]
fn the_keyboard_goes_back_to_neovim() {
    if vyron_nvim::find_program("", &vyron_nvim::NeovideConfig::default()).is_none() {
        eprintln!("no nvim: skipped");
        return;
    }
    let mut h = with_a_file();
    h.state_mut()
        .change_settings(|s| s.neovim.args = vec!["--clean".into(), "-n".into()]);
    h.state_mut().run(CommandId::ToggleNeovim);
    until(&mut h, "Neovim starts", |wb| {
        wb.neovim_screen().is_some_and(|s| s.contains("nora"))
    });
    let screen = Some(vyron_nvim_view::screen_id());
    assert_eq!(h.ctx.memory(|m| m.focused()), screen);
    for (command, id) in [
        (CommandId::ShowRegexLab, "vyron-regex-lab"),
        (CommandId::ShowGuide, "vyron-guide"),
        (CommandId::OpenSettings, "vyron-preferences"),
        (CommandId::CommandPalette, ""),
    ] {
        open(&mut h, command);
        assert!(is_open(&h, id), "{command:?}");
        close(&mut h, id);
        assert_eq!(h.ctx.memory(|m| m.focused()), screen, "{command:?}");
    }
    // Neovim leaves by itself: nothing of it is left running.
    h.state_mut().run(CommandId::ToggleNeovim);
    until(&mut h, "Neovim exits", |wb| !wb.neovim_running());
}

/// The search field of the settings, the first of their window.
pub(crate) fn search_of_the_settings(h: &Window) -> egui_kittest::Node<'_> {
    let window = h
        .ctx
        .memory(|m| m.area_rect(egui::Id::unique("vyron-preferences")))
        .unwrap();
    h.query_all_by_role(Role::TextInput)
        .filter(|n| window.contains(n.rect().center()))
        .min_by(|a, b| a.rect().left().total_cmp(&b.rect().left()))
        .unwrap()
}

#[test]
fn the_buttons_of_the_timeline_are_reached_with_the_keyboard() {
    let mut h = with_a_file();
    open(&mut h, CommandId::ShowTimeline);
    let mut reached = std::collections::HashSet::new();
    for _ in 0..4 {
        h.key_press(Key::Tab);
        h.run_steps(3);
        let node = h.get_by(|n| n.is_focused());
        let node = egui_kittest::kittest::NodeT::accesskit_node(&node);
        reached.extend(node.label());
    }
    // This file has one version, the text now, and no other button.
    assert!(reached.contains("Close"), "{reached:?}");
    assert!(reached.contains("Now"), "{reached:?}");
    // The button is pressed, and not only reached.
    while !h.get_by_label("Close").is_focused() {
        h.key_press(Key::Tab);
        h.run_steps(3);
    }
    h.key_press(Key::Enter);
    h.run_steps(4);
    assert!(!is_open(&h, "vyron-timeline"));
}

#[test]
fn what_is_behind_does_not_take_the_keyboard_from_the_window_in_front() {
    // Those two ask for the keyboard in each frame.
    for (behind, id) in [
        (CommandId::ShowTimeline, "vyron-timeline"),
        (CommandId::CommandPalette, ""),
    ] {
        let mut h = with_a_file();
        open(&mut h, behind);
        open(&mut h, CommandId::OpenSettings);
        assert!(is_open(&h, id) && is_open(&h, "vyron-preferences"));
        search_of_the_settings(&h).click();
        h.run_steps(4);
        h.event(Event::Text("nora".into()));
        h.run_steps(4);
        // Enter would run the command chosen in the palette.
        h.key_press(Key::Enter);
        h.run_steps(4);
        let field = search_of_the_settings(&h);
        assert_eq!(field.value().as_deref(), Some("nora"), "{behind:?}");
        // Tab goes through its buttons.
        let mut reached = std::collections::HashSet::new();
        for _ in 0..6 {
            h.key_press(Key::Tab);
            h.run_steps(2);
            let focused = h.ctx.memory(|m| m.focused()).expect("a button");
            let widget = h
                .ctx
                .viewport(|v| v.prev_pass.widgets.get(focused).cloned());
            assert_eq!(
                widget.unwrap().layer_id.id,
                egui::Id::unique("vyron-preferences"),
                "{behind:?}"
            );
            reached.insert(focused);
        }
        assert!(reached.len() > 3, "{behind:?}: {reached:?}");
        // Escape does not close the one behind.
        h.key_press(Key::Escape);
        h.run_steps(4);
        assert!(!is_open(&h, "vyron-preferences"), "{behind:?}");
        assert!(is_open(&h, id), "{behind:?}");
        close(&mut h, id);
        h.event(Event::Text("x".into()));
        h.run_steps(3);
        assert!(text(&h).starts_with("xlet"), "{behind:?}");
    }
}

#[test]
fn a_question_over_the_timeline_is_answered_at_the_keyboard() {
    let mut h = with_a_file();
    h.event(Event::Text("x".into()));
    h.run();
    open(&mut h, CommandId::ShowTimeline);
    h.state_mut().quit();
    h.run_steps(6);
    assert_eq!(h.state().confirm(), Some(Confirm::Quit));
    for _ in 0..4 {
        h.key_press(Key::Tab);
        h.run_steps(2);
        let id = h.ctx.memory(|m| m.focused()).expect("a button");
        let widget = h.ctx.viewport(|v| v.prev_pass.widgets.get(id).cloned());
        assert_eq!(
            widget.unwrap().layer_id.id,
            egui::Id::unique("vyron-confirm")
        );
    }
}

#[test]
fn the_settings_make_room_for_their_file() {
    let config = temp("windows-settings");
    let mut h = harness(
        Options {
            paths: Some(vyron_settings::Paths::under(&config, &config)),
            ..Default::default()
        },
        vec![],
    );
    open(&mut h, CommandId::OpenSettings);
    // The last thing of the page.
    h.get_by_label_contains("Open the file").scroll_to_me();
    h.run_steps(8);
    h.get_by_label_contains("Open the file").click();
    h.run_steps(4);
    // It was read: the file is there, whatever the window does.
    h.state_mut().wait_until_idle();
    h.run_steps(4);
    assert!(h.state().active_document().is_some());
    assert!(!is_open(&h, "vyron-preferences"));
    settle(&mut h);
    let before = text(&h);
    h.event(Event::Text("x".into()));
    h.run_steps(3);
    assert_eq!(text(&h), format!("x{before}"));
}

/// The place of the focused widget, in this window.
fn focused(h: &Window) -> Option<egui::WidgetRect> {
    let id = h.ctx.memory(|m| m.focused())?;
    h.ctx.viewport(|v| v.prev_pass.widgets.get(id).cloned())
}

#[test]
fn escape_closes_the_settings_once_nothing_else_wants_it() {
    let settings = "vyron-preferences";
    let mut h = with_a_file();
    for (command, id) in [
        (CommandId::OpenSettings, settings),
        (CommandId::About, "vyron-about"),
    ] {
        open(&mut h, command);
        assert!(is_open(&h, id));
        h.key_press(Key::Escape);
        h.run_steps(4);
        assert!(!is_open(&h, id), "{command:?}");
    }

    // In a field, it leaves the field first.
    open(&mut h, CommandId::OpenSettings);
    search_of_the_settings(&h).click();
    h.run_steps(2);
    h.event(Event::Text("theme".into()));
    h.run_steps(2);
    h.key_press(Key::Escape);
    h.run_steps(4);
    assert!(is_open(&h, settings));
    let field = search_of_the_settings(&h);
    assert_eq!(field.value().as_deref(), Some("theme"));
    assert!(focused(&h).is_none());

    // An open list closes first.
    h.query_all_by_role(Role::ComboBox).next().unwrap().click();
    h.run_steps(4);
    assert!(egui::Popup::is_any_open(&h.ctx));
    h.key_press(Key::Escape);
    h.run_steps(4);
    assert!(!egui::Popup::is_any_open(&h.ctx) && is_open(&h, settings));
    h.key_press(Key::Escape);
    h.run_steps(4);
    assert!(!is_open(&h, settings));

    // The keyboard goes back to the text.
    h.event(Event::Text("x".into()));
    h.run_steps(3);
    assert!(text(&h).starts_with("xlet"));
}

/// Whether a line in the colour of the theme goes all around `rect`.
fn is_ringed(h: &Window, rect: egui::Rect) -> bool {
    fn around(shape: &egui::Shape, rect: egui::Rect) -> bool {
        match shape {
            egui::Shape::Rect(r) => {
                r.stroke.width > 0.0
                    && r.stroke.color.a() > 0
                    && r.rect.expand(3.0).contains_rect(rect)
                    && rect.expand(8.0).contains_rect(r.rect)
            }
            egui::Shape::Vec(shapes) => shapes.iter().any(|s| around(s, rect)),
            _ => false,
        }
    }
    let shapes = &h.output().shapes;
    shapes.iter().any(|s| around(&s.shape, rect))
}

#[test]
fn the_cross_that_tab_reaches_has_a_ring() {
    for (command, id, name) in [
        (CommandId::ShowRegexLab, "vyron-regex-lab", "Close"),
        (CommandId::OpenSettings, "vyron-preferences", "Close window"),
        (CommandId::ShowGuide, "vyron-guide", "Close window"),
        (CommandId::About, "vyron-about", "Close window"),
    ] {
        let mut h = with_a_file();
        open(&mut h, command);
        let window = h.ctx.memory(|m| m.area_rect(egui::Id::unique(id))).unwrap();
        let cross = |h: &Window| {
            let nodes = h.query_all(by().role(Role::Button).label(name));
            let mut rects = nodes.map(|n| n.rect());
            rects.find(|r| window.contains(r.center())).unwrap()
        };
        assert!(!is_ringed(&h, cross(&h)), "{command:?}");
        let mut reached = false;
        for _ in 0..80 {
            h.key_press(Key::Tab);
            h.run_steps(2);
            let at = cross(&h);
            if focused(&h).is_some_and(|w| w.rect.center().distance(at.center()) < 1.0) {
                reached = true;
                break;
            }
        }
        assert!(reached, "{command:?}: Tab does not reach the cross");
        assert!(is_ringed(&h, cross(&h)), "{command:?}");
    }
}

#[test]
fn a_control_of_the_settings_never_covers_its_title() {
    for locale in vyron_core::Locale::ALL {
        let t = locale.strings();
        let mut h = with_a_file();
        h.state_mut()
            .change_settings(|s| s.appearance.locale = Some(locale));
        open(&mut h, CommandId::OpenSettings);
        for width in [1280.0, 900.0, 760.0, 700.0, 640.0] {
            h.set_size(vec2(width, 600.0));
            h.run_steps(4);
            for (row, about) in [
                (t.l_break_every, t.d_break_every),
                (t.theme, t.d_theme),
                (t.interface_language, t.d_locale),
                (t.font_size, t.d_font_size),
            ] {
                search_of_the_settings(&h).click();
                h.run_steps(2);
                h.key_press_modifiers(Modifiers::COMMAND, Key::A);
                h.event(Event::Text(row.into()));
                h.run_steps(4);
                let window = h
                    .ctx
                    .memory(|m| m.area_rect(egui::Id::unique("vyron-preferences")))
                    .unwrap();
                assert!(
                    window.width() <= (width - 80.0).min(960.0) + 0.5,
                    "{row} at {width} pushes the window: {window:?}"
                );
                let title = h.get(by().role(Role::Label).label(row)).rect();
                let about = h.get(by().role(Role::Label).label(about)).rect();
                for role in [Role::Slider, Role::SpinButton, Role::ComboBox] {
                    for control in h.query_all_by_role(role) {
                        let rect = control.rect();
                        assert!(
                            !rect.intersects(title)
                                && !rect.intersects(about)
                                && rect.right() < window.right(),
                            "{row} at {width}: {role:?} {rect:?}, {title:?}, {about:?}"
                        );
                    }
                }
            }
        }
    }
}

/// Without the mouse, the fields of several lines were left by no key, and
/// Tab wrote in them what no file is named by.
#[test]
fn tab_leaves_the_fields_of_several_lines_of_the_settings() {
    let mut h = with_a_file();
    let before = h.state().settings().clone();
    for looked_for in ["files.exclude", "files.read_only"] {
        open(&mut h, CommandId::OpenSettings);
        h.event(egui::Event::Text(looked_for.into()));
        h.run_steps(4);
        let window = egui::Id::unique("vyron-preferences");
        let window = h.ctx.memory(|m| m.area_rect(window)).unwrap();
        let field = (h.query_all_by_role(Role::MultilineTextInput))
            .find(|n| window.contains(n.rect().center()))
            .unwrap();
        let at = field.rect().center();
        field.focus();
        h.run_steps(2);
        assert!(focused(&h).is_some_and(|w| w.rect.contains(at)));
        h.key_press(Key::Tab);
        h.run_steps(2);
        assert!(!focused(&h).is_some_and(|w| w.rect.contains(at)));
        assert_eq!(*h.state().settings(), before, "{looked_for}");
        h.key_press(Key::Escape);
        h.run_steps(2);
    }
}
