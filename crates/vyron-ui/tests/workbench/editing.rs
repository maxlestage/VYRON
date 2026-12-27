//! Writing and changing text: carets, selections, lines, paragraphs, snippets, transformations.

use crate::common::*;
use egui::{Event, Key, Modifiers, Role};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use vyron_core::CommandId;
use vyron_ui::{Options, Workbench};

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
    // One line with no end of its own: those added are of this system.
    let end = if cfg!(windows) { "\r\n" } else { "\n" };
    let formatted = "{\n    \"a\": true,\n    \"a\": 1\n}\n";
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        formatted.replace('\n', end)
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
    // The menu scrolls in a window lower than it: down to the item.
    h.get_by_label("Transform").scroll_to_me();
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
    // The menu scrolls in a window lower than it: down to the item.
    h.get_by_label("Folding").scroll_to_me();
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
fn words_spelled_wrong_are_underlined_fixed_and_learnt() {
    let dir = temp("spell");
    let file = dir.join("notes.txt");
    std::fs::write(&file, format!("{}\n", "wrold ".repeat(60))).unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_path(file.clone());
    settle(&mut h);
    // The dictionaries are read in the background.
    let start = std::time::Instant::now();
    while !vyron_editor_view::spelling::is_ready(vyron_editor_view::spelling::Lang::En) {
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
    // macOS keeps Option and Shift for the words.
    let grow = if cfg!(target_os = "macos") {
        Modifiers::COMMAND | Modifiers::CTRL | Modifiers::SHIFT
    } else {
        Modifiers::ALT | Modifiers::SHIFT
    };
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
    let firsts: Vec<String> = h.state().editing.clipboard.items().cloned().collect();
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
    assert_eq!(h.state().editing.clipboard.items().next().unwrap(), "alpha");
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
    assert!(h.state().navigation.macros.is_recording());
    // At the end of the line, a `;`, then down to the next line.
    h.key_press(Key::End);
    h.event(Event::Text(";".into()));
    h.key_press(Key::ArrowDown);
    h.run();
    h.key_press_modifiers(macro_keys, Key::R);
    h.run();
    assert!(!h.state().navigation.macros.is_recording());
    assert_eq!(h.state().navigation.macros.keys(), 2);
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
    assert!(!h.state().navigation.macros.is_playing());
    assert_eq!(
        h.state().active_document().unwrap().buffer.text(),
        "one;\ntwo;\nthree;"
    );
}

#[test]
fn a_language_without_its_server_offers_to_install_it() {
    // Nobody has a Lua server in the test machines.
    if vyron_core::process::which("lua-language-server").is_some() {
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
    assert_eq!(
        h.state().editing.clipboard.items().next().unwrap(),
        "1165.5"
    );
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
        h.state()
            .editing
            .clipboard
            .items()
            .next()
            .unwrap()
            .to_owned()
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
    let last =
        |h: &Harness<'static, Workbench>| h.state().editing.clipboard.items().next().cloned();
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
fn a_word_no_file_completes_is_not_read_again_at_each_letter() {
    // With no language server, each letter of a word nothing completes
    // read the open files again: a million characters on a big file.
    let dir = temp("no-words");
    std::fs::write(dir.join("notes.txt"), "Nora Petit\n".repeat(2000)).unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut()
        .open_path(std::fs::canonicalize(dir.join("notes.txt")).unwrap());
    settle(&mut h);
    h.key_press_modifiers(Modifiers::COMMAND, Key::End);
    let typed = |h: &mut Harness<'static, Workbench>, text: &str| {
        for c in text.chars() {
            h.event(Event::Text(c.to_string()));
            h.run();
        }
    };
    typed(&mut h, "\nzquvwxy");
    // Read once, at the second letter; the next ones find nothing either.
    assert_eq!(h.state().words_read(), 1);
    assert!(h.query_by_label("Petit").is_none());
    // A letter erased, another typed: the word is not the same, it is
    // read again.
    h.key_press(Key::Backspace);
    h.run();
    typed(&mut h, "q");
    assert_eq!(h.state().words_read(), 2);
    // A new word is read, and what the files hold is still offered.
    typed(&mut h, " Pe");
    assert_eq!(h.state().words_read(), 3);
    h.get_by_label("Petit");
}

#[test]
fn a_name_or_a_word_already_written_is_not_corrected_as_one_types() {
    // « Nora Petit » typed in a note became « Nora Petite »: the name taken
    // for a typo of the English word.
    let dir = temp("no-autocorrect");
    let file = dir.join("notes.txt");
    std::fs::write(&file, "Ask about the wrold map.\n").unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_path(file);
    settle(&mut h);
    let start = std::time::Instant::now();
    while !vyron_editor_view::spelling::is_ready(vyron_editor_view::spelling::Lang::En) {
        assert!(start.elapsed() < std::time::Duration::from_secs(60));
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::End);
    let text = |h: &Harness<'static, Workbench>| h.state().active_document().unwrap().buffer.text();
    // A name in the middle of a sentence.
    h.event(Event::Text("Nora Petit ".into()));
    h.event(Event::Text("wrote".into()));
    h.run();
    assert!(text(&h).ends_with("\nNora Petit wrote"), "{}", text(&h));
    // A word the text already holds.
    h.event(Event::Text(" the wrold".into()));
    h.event(Event::Text(" ".into()));
    h.run();
    assert!(text(&h).ends_with("wrote the wrold "), "{}", text(&h));
    // A real typo is still fixed, a capital at the start of a sentence too.
    h.event(Event::Text("I recieve".into()));
    h.event(Event::Text(" ".into()));
    h.run();
    assert!(text(&h).ends_with("wrold I receive "), "{}", text(&h));
    h.event(Event::Text(". Recieve".into()));
    h.event(Event::Text(" ".into()));
    h.run();
    assert!(text(&h).ends_with(". Receive "), "{}", text(&h));

    // A text in another language than the dictionaries': « vite » is
    // not a typo of « vie ».
    let french = dir.join("note.txt");
    std::fs::write(&french, "Nora Petit écrit à Lyon chaque matin.\n").unwrap();
    h.state_mut().open_path(french);
    settle(&mut h);
    h.key_press_modifiers(Modifiers::COMMAND, Key::End);
    h.event(Event::Text("Elle tape vite".into()));
    h.event(Event::Text(".".into()));
    h.run();
    assert!(text(&h).ends_with("\nElle tape vite."), "{}", text(&h));
}

#[test]
fn a_word_of_another_language_is_not_corrected_as_one_types() {
    // The interface in English: « maison » became « mason », « merci »
    // « mercy ».
    let dir = temp("autocorrect-languages");
    let mut h = harness(Options::default(), vec![]);
    for lang in vyron_editor_view::spelling::Lang::ALL {
        assert!(vyron_editor_view::spelling::dictionary(lang).is_some());
    }
    let mut typed_in = |name: &str, typed: &str| {
        let file = dir.join(name);
        std::fs::write(&file, "").unwrap();
        h.state_mut().open_path(file);
        settle(&mut h);
        h.run();
        for word in typed.split_inclusive(' ') {
            let (word, space) = word.split_at(word.trim_end().len());
            h.event(Event::Text(word.into()));
            h.event(Event::Text(space.into()));
            h.run();
        }
        h.state().active_document().unwrap().buffer.text()
    };
    // Its first words are English ones too: « Son », « pays », « a ».
    for (n, text) in [
        "Pomme de terre ",
        "Son pays a une pomme ",
        "Merci pour la maison quand elle porte un livre ",
        // The first word of a text does not tell its language.
        "Immer ",
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(typed_in(&format!("note{n}.txt"), text), text);
    }
    // A typo in an English sentence is still fixed.
    assert_eq!(
        typed_in("english.txt", "She left the house becuase "),
        "She left the house because "
    );
}

/// What a screen reader reads of the document in front: all it is given, the
/// line of the caret, and what is selected.
fn read_aloud(h: &Harness<'static, Workbench>, name: &str) -> (String, String, String) {
    let area = h.get_by_role_and_label(Role::MultilineTextInput, name);
    let node = area.accesskit_node();
    assert!(node.supports_text_ranges(), "nothing to read");
    let caret = node.text_selection_focus().expect("a caret");
    let mut line = caret.to_degenerate_range();
    if !caret.is_line_start() {
        line.set_start(caret.backward_to_line_start());
    }
    if !caret.is_line_end() {
        line.set_end(caret.forward_to_line_end());
    }
    let selected = node.text_selection().map(|range| range.text());
    (
        node.document_range().text(),
        // Its end is a character of it.
        line.text().trim_end_matches('\n').to_owned(),
        selected.unwrap_or_default(),
    )
}

#[test]
fn a_screen_reader_reads_the_text_the_line_and_the_selection() {
    let dir = temp("reader");
    let file = dir.join("lines.txt");
    std::fs::write(&file, "the first line\n\tsecond, été\n\nthe last").unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_path(file);
    settle(&mut h);
    h.get_by_role_and_label(Role::MultilineTextInput, "lines.txt")
        .focus();
    h.run();
    let all = "the first line\n\tsecond, été\n\nthe last";
    assert_eq!(
        read_aloud(&h, "lines.txt"),
        (all.into(), "the first line".into(), String::new())
    );
    h.key_press(Key::ArrowDown);
    h.run();
    assert_eq!(read_aloud(&h, "lines.txt").1, "\tsecond, été");
    h.key_press_modifiers(Modifiers::SHIFT, Key::End);
    h.run();
    assert_eq!(read_aloud(&h, "lines.txt").2, "\tsecond, été");
    h.key_press(Key::ArrowDown);
    h.run();
    assert_eq!(read_aloud(&h, "lines.txt").1, "");
    // What is typed is there at once.
    h.event(Event::Text("typed".into()));
    h.run();
    let (text, line, _) = read_aloud(&h, "lines.txt");
    assert_eq!(line, "typed");
    assert_eq!(text, "the first line\n\tsecond, été\ntyped\nthe last");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_screen_reader_puts_the_caret_where_it_asks() {
    use egui::accesskit::{Action, ActionData, ActionRequest, TreeId};
    let dir = temp("reader-caret");
    let file = dir.join("caret.txt");
    let text = format!("one\n{} two three\nlast", "x".repeat(300));
    std::fs::write(&file, &text).unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_path(file);
    settle(&mut h);
    let wanted = {
        let area = h.get_by_role_and_label(Role::MultilineTextInput, "caret.txt");
        let node = area.accesskit_node();
        let second = node.document_start().forward_to_line_start();
        let mut word = second.to_degenerate_range();
        word.set_end(second.forward_to_line_end());
        word.set_start(second.forward_to_word_start());
        assert_eq!(word.text(), "two three\n");
        ActionRequest {
            action: Action::SetTextSelection,
            target_tree: TreeId::ROOT,
            target_node: node.locate().0,
            data: Some(ActionData::SetTextSelection(word.to_text_selection())),
        }
    };
    h.event(Event::AccessKitActionRequest(wanted));
    h.run();
    let selection = h.state().active_document().unwrap().buffer.selection();
    let from = text.find("two").unwrap();
    assert_eq!(
        (selection.anchor, selection.head),
        (from, from + "two three\n".len())
    );
    assert_eq!(read_aloud(&h, "caret.txt").2, "two three\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_screen_reader_follows_the_rows_and_the_folds() {
    let dir = temp("reader-rows");
    let file = dir.join("rows.rs");
    let words = "word ".repeat(400);
    let text = format!("fn a() {{\n    one();\n}}\n// {words}end\nlast\n");
    std::fs::write(&file, &text).unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_path(file);
    settle(&mut h);
    h.get_by_role_and_label(Role::MultilineTextInput, "rows.rs")
        .focus();
    h.state_mut().run(CommandId::ToggleWordWrap);
    h.run();
    h.run();
    // Cut where the editor cuts it, and nothing lost.
    assert_eq!(read_aloud(&h, "rows.rs").0, text);
    let caret = |h: &mut Harness<'static, Workbench>, at: usize| {
        let doc = h.state_mut().active_document_mut().unwrap();
        doc.buffer.set_caret(at, false);
        h.run();
    };
    let long = text.find("//").unwrap();
    caret(&mut h, long);
    let row = read_aloud(&h, "rows.rs").1;
    assert!(row.starts_with("// word") && row.len() < 400, "{row}");
    caret(&mut h, long + words.len());
    let row = read_aloud(&h, "rows.rs").1;
    assert!(row.ends_with("word end") && row.len() < 400, "{row}");
    // What is folded is not read.
    caret(&mut h, 0);
    h.state_mut().run(CommandId::Fold);
    h.run();
    h.run();
    let (folded, line, _) = read_aloud(&h, "rows.rs");
    assert!(!folded.contains("one();"), "{folded}");
    assert_eq!(line, "fn a() {");
    caret(&mut h, text.len() - 2);
    assert_eq!(read_aloud(&h, "rows.rs").1, "last");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_screen_reader_is_given_the_lines_around_the_caret_of_a_large_file() {
    let dir = temp("reader-large");
    let file = dir.join("large.txt");
    let text: String = (1..=5000).map(|n| format!("line {n}\n")).collect();
    std::fs::write(&file, &text).unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_path(file);
    settle(&mut h);
    h.get_by_role_and_label(Role::MultilineTextInput, "large.txt")
        .focus();
    h.run();
    let (first, line, _) = read_aloud(&h, "large.txt");
    assert!(text.starts_with(&first) && first.lines().count() <= 400);
    assert_eq!(line, "line 1");
    h.key_press_modifiers(Modifiers::COMMAND, Key::End);
    h.key_press(Key::ArrowUp);
    h.run();
    let (last, line, _) = read_aloud(&h, "large.txt");
    assert!(text.ends_with(&last) && last.lines().count() <= 600);
    assert_eq!(line, "line 5000");
    // From the end to the top: the selection starts where the text given does.
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::Home);
    h.run();
    let (first, _, selected) = read_aloud(&h, "large.txt");
    assert_eq!(selected, first);
    let _ = std::fs::remove_dir_all(&dir);
}
