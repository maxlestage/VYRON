//! Markdown: the preview, tables, lists, footnotes, links and titles.

use crate::common::*;
use egui::{Event, Key, Modifiers, Role};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use vyron_core::CommandId;
use vyron_ui::{Options, Workbench};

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

/// On a narrow window, the tools go to the next line: none is over another,
/// and none is out of sight.
#[test]
fn the_tools_of_markdown_stay_apart_on_a_narrow_window() {
    let dir = temp("md-narrow");
    std::fs::write(dir.join("notes.md"), "|a|bb|\n|-|-|\n|ccc|d|\n").unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_folder(dir.clone());
    settle(&mut h);
    h.state_mut().open_path(dir.join("notes.md"));
    settle(&mut h);
    let mut lines = Vec::new();
    for wide in [1280.0, 900.0, 640.0] {
        h.set_size(egui::vec2(wide, 700.0));
        settle(&mut h);
        let tools = [
            "Markdown: Bold",
            "Markdown: Table of Contents",
            "Markdown: Sort Table by Column",
            "Preview",
        ];
        let tools = tools.map(|name| h.get_by_label(name).rect());
        for (i, a) in tools.iter().enumerate() {
            assert!(a.right() <= wide, "{wide}: {tools:?}");
            for b in &tools[i + 1..] {
                assert!(
                    !a.shrink(0.5).intersects(b.shrink(0.5)),
                    "{wide}: {tools:?}"
                );
            }
        }
        lines.push(tools[3].top() > tools[0].bottom());
    }
    assert!(!lines[0]);
    assert!(lines[2]);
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

    // Dropped by a way that is not the one of the disk: the same link.
    #[cfg(unix)]
    {
        let way = other_way(&dir).join("shot.png");
        h.input_mut()
            .dropped_files
            .push(std::sync::Arc::new(Dropped(way)));
        h.run();
        settle(&mut h);
        assert!(
            text(&h).ends_with("![shot](shot.png)![shot](shot.png)"),
            "{}",
            text(&h)
        );
        // From a folder of the project that is a link: by its name there, not
        // by where it leads, which another computer has not.
        let elsewhere = temp("md-pictures-shared");
        std::fs::write(elsewhere.join("sea.png"), b"not read here").unwrap();
        std::os::unix::fs::symlink(&elsewhere, dir.join("shared")).unwrap();
        let sea = dir.join("shared").join("sea.png");
        h.input_mut()
            .dropped_files
            .push(std::sync::Arc::new(Dropped(sea)));
        h.run();
        settle(&mut h);
        assert!(
            text(&h).ends_with("![shot](shot.png)![sea](shared/sea.png)"),
            "{}",
            text(&h)
        );
    }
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
        h.state().editing.clipboard.items().next().unwrap(),
        "```rust\nfn main() {\n```\n"
    );
    h.key_press(Key::ArrowDown);
    h.key_press(Key::ArrowDown);
    h.key_press_modifiers(Modifiers::SHIFT, Key::ArrowUp);
    h.run();
    h.state_mut().run(CommandId::CopyAsMarkdown);
    h.run();
    assert_eq!(
        h.state().editing.clipboard.items().next().unwrap(),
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
        h.state().editing.clipboard.items().next().unwrap(),
        "```rust\n    let a = 1;\n    println!(\"{a}\");\n}\n```\n"
    );
    let said = h.state().message().unwrap().text.clone();
    assert!(said.contains("Markdown code block (rust)"), "{said}");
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

/// Clicks a link, and gives what the system was asked to open.
fn opened_by(h: &mut Harness<'static, Workbench>, label: &str) -> Vec<String> {
    h.get_by_role_and_label(Role::Label, label).click();
    let mut out = Vec::new();
    for _ in 0..8 {
        h.step();
        for asked in &h.output().platform_output.commands {
            if let egui::OutputCommand::OpenUrl(url) = asked {
                out.push(url.url.clone());
            }
        }
    }
    settle(h);
    out
}

/// `[Read me](file:///…/a.exe)` started the program: a document may come
/// from anyone.
#[test]
fn a_link_of_a_document_opens_a_page_or_a_file_of_the_project_only() {
    let dir = temp("markdown-links-out");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("src/café.rs"), "one\ntwo\nthree\n").unwrap();
    std::fs::write(
        dir.join("README.md"),
        "[web](https://example.com/a)\n\n[mail](mailto:nora@example.com)\n\n[program](file:///C:/a.exe)\n\n[scheme](zoom-help://a)\n\n[computer](//server.example/share/a.md)\n\n[code](src/caf%C3%A9.rs#L3)\n\n[at](src/café.rs:2:3)\n\nhttps://example.com/b.\n",
    )
    .unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    let readme = dir.join("README.md");
    h.state_mut().open_path(readme.clone());
    settle(&mut h);
    h.state_mut().run(CommandId::MarkdownPreview);
    h.run();
    assert_eq!(opened_by(&mut h, "web"), ["https://example.com/a"]);
    assert_eq!(opened_by(&mut h, "mail"), ["mailto:nora@example.com"]);
    for label in ["program", "scheme", "computer"] {
        assert_eq!(opened_by(&mut h, label), Vec::<String>::new(), "{label}");
        assert_eq!(h.state().active_document().unwrap().title(), "README.md");
        h.get_by_label_contains("This link leads nowhere: ");
    }
    for (label, line, column) in [("code", 2, 0), ("at", 1, 2)] {
        assert_eq!(opened_by(&mut h, label), Vec::<String>::new());
        let d = h.state().active_document().unwrap();
        assert_eq!(d.title(), "café.rs", "{label}");
        assert_eq!(d.buffer.caret_position(), (line, column), "{label}");
        h.state_mut().open_path(readme.clone());
        settle(&mut h);
    }
}

/// Each quote in a quote takes some of the stack: a window has 1 MiB of it
/// on Windows.
#[test]
fn a_document_of_quotes_in_quotes_does_not_stop_the_window() {
    let dir = temp("markdown-deep");
    let deep = dir.join("deep.md");
    let text = format!(
        "{}the end\n\n{}- another end\n",
        "> ".repeat(3000),
        "- ".repeat(3000)
    );
    std::fs::write(&deep, text).unwrap();
    let window = std::thread::Builder::new().stack_size(1 << 20);
    let shown = window.spawn(move || {
        let mut h = harness(Options::default(), vec![]);
        h.state_mut().open_path(deep);
        settle(&mut h);
        h.state_mut().run(CommandId::MarkdownPreview);
        h.run();
        h.get_by_label("the end");
        h.get_by_label("another end");
    });
    shown.unwrap().join().unwrap();
}

#[test]
fn the_links_of_a_notebook_are_followed() {
    let dir = temp("notebook-links");
    std::fs::write(dir.join("notes.md"), "# Notes\n").unwrap();
    let book = r##"{"cells":[{"cell_type":"markdown","metadata":{},"source":["See [the notes](notes.md)"]},{"cell_type":"markdown","metadata":{},"source":["Plain"]}],"metadata":{},"nbformat":4,"nbformat_minor":5}"##;
    std::fs::write(dir.join("a.ipynb"), book).unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().open_path(dir.join("a.ipynb"));
    settle(&mut h);
    // Each drawing takes a quarter of a second of the time of the test, and a
    // busy computer asks for more of them: a click may last.
    h.ctx.options_mut(|o| {
        o.input_options.max_double_click_delay = 60.0;
        o.input_options.max_click_duration = 60.0;
    });
    // A double click still writes in the cell.
    let plain = h.get_by_role_and_label(Role::Label, "Plain");
    plain.click();
    plain.click();
    h.run();
    assert!(
        h.query_by_role_and_label(Role::Label, "Plain").is_none(),
        "the cell is being written"
    );
    let at = h.get_by_role_and_label(Role::Label, "See the notes").rect();
    let end = egui::pos2(at.right() - 4.0, at.center().y);
    h.hover_at(end);
    h.run();
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos: end,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::default(),
        });
        h.run();
    }
    settle(&mut h);
    assert_eq!(h.state().active_document().unwrap().title(), "notes.md");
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
    let rename = |h: &mut egui_kittest::Harness<'static, Workbench>, line: usize, name: &str| {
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
        // The files that are not open are written on a thread.
        settle(h);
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
