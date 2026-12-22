//! Searching and replacing, in the file and in the project.

use crate::common::*;
use egui::{Event, Key, Modifiers, Role};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use vyron_core::CommandId;
use vyron_settings::Paths;
use vyron_ui::{Options, Workbench};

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
fn one_result_is_said_in_the_singular() {
    let dir = temp("one-result");
    std::fs::write(dir.join("a.rs"), "let nora = 1;\n").unwrap();
    std::fs::write(dir.join("b.rs"), "petit();\npetit();\n").unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_folder(dir);
    settle(&mut h);
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::F);
    h.run();
    h.event(Event::Text("nora".into()));
    settle(&mut h);
    h.get_by_label("1 result in 1 file");
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.event(Event::Text("petit".into()));
    settle(&mut h);
    h.get_by_label("2 results in 1 file");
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
