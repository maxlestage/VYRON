//! Tabs, the split editor, the session and the way back.

use crate::common::*;
use egui::{Event, Key, Modifiers, Role};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use std::path::PathBuf;
use vyron_core::CommandId;
use vyron_settings::Paths;
use vyron_ui::{Answer, Options, Workbench};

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
    let (held, back) = if cfg!(target_os = "macos") {
        (Modifiers::CTRL, Key::Minus)
    } else {
        (Modifiers::ALT, Key::ArrowLeft)
    };
    h.key_press_modifiers(held, back);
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

    // Its frames are a thousandth of a second apart: it ends without
    // quitting, as in a crash, before the two seconds after which the texts
    // are kept aside again.
    let mut h = harness_stepped(with_paths(), vec![], 0.001);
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

    // Never saved: they come back until they are, or are thrown away.
    let mut h = harness(with_paths(), vec![]);
    settle(&mut h);
    assert_eq!(h.state().dirty_count(), 2);
    h.state_mut().change_settings(|s| s.files.hot_exit = false);
    h.state_mut().quit();
    h.run();
    h.state_mut().answer(vyron_ui::Answer::DontSave);
    h.run();
    assert!(h.state().is_closing());
    drop(h);

    // The launch after, the file is as on the disk.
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
    assert_eq!(closed, [dir.canonicalize().unwrap().join("a.txt")]);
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
fn unsaved_work_comes_back_after_a_crash() {
    let config = temp("config");
    let paths = Paths::under(&config, &config);
    // The file of a window: each has its own.
    let kept = || {
        let folder = std::fs::read_dir(paths.state.parent().unwrap());
        folder.into_iter().flatten().flatten().any(|e| {
            let name = e.file_name().into_string().unwrap();
            name.starts_with("unsaved-") && name.ends_with(".json")
        })
    };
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
        while kept() != there && start.elapsed() < std::time::Duration::from_secs(10) {
            h.run_steps(10);
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        kept() == there
    };

    let mut h = harness(with_paths(), vec![]);
    h.state_mut().open_path(notes.clone());
    settle(&mut h);
    h.event(Event::Text("draft ".into()));
    h.run();
    assert!(h.state().active_document().unwrap().is_dirty());
    // Not at once: a moment after the change.
    assert!(!kept());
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
    assert!(!kept());
}

/// A file slow to come does not take the place of the one the person went to
/// meanwhile: what they type goes where they look.
#[test]
fn a_file_that_comes_late_stays_behind() {
    let dir = project();
    let root = std::fs::canonicalize(&dir).unwrap();
    let main = root.join("src/main.rs");
    let slow = root.join("src/slow.rs");
    let asked = root.join("src/asked.rs");
    std::fs::write(&slow, "fn slow() {}\n").unwrap();
    std::fs::write(&asked, "fn asked() {}\n").unwrap();
    let mut h = harness(Options::default(), vec![Some(dir)]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().open_path(main.clone());
    settle(&mut h);
    let shown = |h: &Harness<'static, Workbench>| h.state().active_document().map(|d| d.title());

    // Asked for, then left for the one already open, before it came.
    h.state_mut().open_path(slow.clone());
    h.state_mut().open_path(main.clone());
    settle(&mut h);
    assert_eq!(h.state().documents().len(), 2);
    assert_eq!(shown(&h).as_deref(), Some("main.rs"));
    // Asked for in earnest, it is shown.
    h.state_mut().open_path(slow.clone());
    settle(&mut h);
    assert_eq!(shown(&h).as_deref(), Some("slow.rs"));

    // Left, then asked for again: the last word counts.
    h.state_mut().open_path(asked.clone());
    h.state_mut().open_path(main.clone());
    h.state_mut().open_path(asked.clone());
    settle(&mut h);
    assert_eq!(shown(&h).as_deref(), Some("asked.rs"));
}
