//! Files and folders: opening, saving, encodings, the explorer, pictures and binaries.

use crate::common::*;
use egui::{Event, Key, Modifiers, Role};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use vyron_core::{CommandId, Language};
use vyron_settings::Paths;
use vyron_ui::{Options, Workbench};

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
    assert!(h.state().everyday.hex.is_open());
    h.key_press(Key::Escape);
    h.run();
    assert!(!h.state().everyday.hex.is_open());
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

/// Another program wrote a file since VYRON last looked at it: nothing saves
/// over it before the person was told.
#[test]
fn what_another_program_just_wrote_is_not_saved_over() {
    use vyron_settings::AutoSave;
    for auto in [AutoSave::AfterDelay, AutoSave::Off] {
        let dir = project();
        let main = std::fs::canonicalize(dir.join("src/main.rs")).unwrap();
        let mut h = harness(Options::default(), vec![Some(dir)]);
        h.state_mut().run(CommandId::OpenFolder);
        h.state_mut().open_path(main.clone());
        settle(&mut h);
        h.state_mut().change_settings(|s| {
            s.files.auto_save = auto;
            s.files.auto_save_delay_ms = 0;
        });
        std::fs::write(&main, "fn theirs() {}\n").unwrap();
        let doc = h.state_mut().active_document_mut().unwrap();
        doc.buffer.insert("// mine ");
        if auto == AutoSave::Off {
            h.state_mut().run(CommandId::Save);
        }
        h.run_steps(1);
        settle(&mut h);
        assert_eq!(std::fs::read_to_string(&main).unwrap(), "fn theirs() {}\n");
        assert!(h.state().active_document().unwrap().is_dirty());
        let said = h.state().message().unwrap().text.clone();
        assert!(said.contains("your changes are not saved"), "{said}");
        // They know: saved again, it is theirs.
        h.state_mut().run(CommandId::Save);
        settle(&mut h);
        let text = std::fs::read_to_string(&main).unwrap();
        assert!(text.starts_with("// mine fn main()"), "{text:?}");
    }
}

/// A file deleted while it is open with changes stays deleted: saving alone
/// used to make it again. The person can still save it.
#[test]
fn a_file_deleted_is_not_made_again_by_itself() {
    use vyron_settings::AutoSave;
    let dir = project();
    let main = std::fs::canonicalize(dir.join("src/main.rs")).unwrap();
    let mut h = harness(Options::default(), vec![Some(dir)]);
    h.state_mut().run(CommandId::OpenFolder);
    h.state_mut().open_path(main.clone());
    settle(&mut h);
    h.state_mut().change_settings(|s| {
        s.files.auto_save = AutoSave::AfterDelay;
        s.files.auto_save_delay_ms = 0;
    });
    let was = std::fs::read(&main).unwrap();
    std::fs::remove_file(&main).unwrap();
    let doc = h.state_mut().active_document_mut().unwrap();
    doc.buffer.insert("// mine ");
    h.run_steps(12);
    settle(&mut h);
    assert!(!main.exists(), "it came back");
    assert!(h.state().active_document().unwrap().is_dirty());
    let said = h.state().message().unwrap().text.clone();
    assert!(said.contains("was deleted on the disk"), "{said}");

    // Back as it was, another branch chosen for example: saved by itself again.
    std::fs::write(&main, was).unwrap();
    h.run_steps(12);
    settle(&mut h);
    h.state_mut().run(CommandId::Save);
    settle(&mut h);
    assert!(!h.state().active_document().unwrap().is_dirty());
    let doc = h.state_mut().active_document_mut().unwrap();
    doc.buffer.insert("still ");
    h.run_steps(12);
    settle(&mut h);
    let text = std::fs::read_to_string(&main).unwrap();
    assert!(text.starts_with("// mine still fn main()"), "{text:?}");

    // Asked for, it is made again.
    std::fs::remove_file(&main).unwrap();
    let doc = h.state_mut().active_document_mut().unwrap();
    doc.buffer.insert("here ");
    h.run_steps(12);
    assert!(!main.exists());
    h.state_mut().run(CommandId::Save);
    settle(&mut h);
    let text = std::fs::read_to_string(&main).unwrap();
    assert!(text.starts_with("// mine still here fn main()"), "{text:?}");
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
    h.get_by_label(&format!("Move “{}” to the trash?", native("src/core.rs")));
    h.get_by_label("Move to Trash").click();
    settle(&mut h);
    let said = h.state().message().map(|m| m.text.clone());
    assert!(!src.join("core.rs").exists(), "{said:?}");
    assert!(h.state().documents().is_empty());
    assert!(h.query_by_label("core.rs").is_none());
}

/// A build or Git writes files while the menu of a row is open: the menu stays,
/// and stays that of the same file.
#[test]
fn a_menu_of_the_explorer_stays_with_its_file() {
    let dir = project();
    let main = std::fs::canonicalize(dir.join("src/main.rs")).unwrap();
    let mut h = harness(Options::default(), vec![Some(dir)]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.get_by_label("▸ src").click();
    settle(&mut h);
    h.get_by_role_and_label(Role::Button, "main.rs")
        .click_secondary();
    h.run();
    h.get_by_label("Rename…");

    // Above it in the list.
    std::fs::write(main.with_file_name("before.rs"), "").unwrap();
    h.state_mut().run(CommandId::RefreshExplorer);
    // While the folders are read again, what they held stays shown.
    h.step();
    h.get_by_role_and_label(Role::Button, "main.rs");
    settle(&mut h);
    h.get_by_role_and_label(Role::Button, "before.rs");
    h.get_by_label("Rename…").click();
    h.run();
    h.get_by_label(&format!("Rename {}", native("src/main.rs")));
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

/// The servers of Python that come first do not format: ruff does, that of
/// the environment of the project before the one of the computer.
#[cfg(unix)]
#[test]
fn python_is_formatted_with_ruff_before_it_is_saved() {
    use std::os::unix::fs::PermissionsExt;
    let dir = project();
    let bin = dir.join(".venv/bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(dir.join(".venv/pyvenv.cfg"), "").unwrap();
    // One that is not there runs nothing: a stand-in that spaces the text.
    let ruff = bin.join("ruff");
    std::fs::write(&ruff, "#!/bin/sh\nsed 's/  */ /g'\n").unwrap();
    std::fs::set_permissions(&ruff, PermissionsExt::from_mode(0o755)).unwrap();
    let file = dir.join("shop.py");
    std::fs::write(&file, "price  =  3\nname = 'Nora'\n").unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().use_no_language_server(Language::Python);
    h.state_mut()
        .change_settings(|s| s.editor.format_on_save = true);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().open_path(file.clone());
    settle(&mut h);
    let saved = || std::fs::read_to_string(&file).unwrap();
    let save = |h: &mut Harness<'static, Workbench>, typed: &str| {
        h.event(Event::Text(typed.into()));
        h.run();
        h.state_mut().run(CommandId::Save);
        let start = std::time::Instant::now();
        while h.state().active_document().unwrap().is_dirty() {
            assert!(start.elapsed().as_secs() < 30, "never saved");
            h.run_steps(1);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    };
    save(&mut h, "a  =  1;  ");
    assert_eq!(saved(), "a = 1; price = 3\nname = 'Nora'\n");

    // The project gives its Python to another formatter: left to it.
    std::fs::write(dir.join("pyproject.toml"), "[tool.black]\n").unwrap();
    save(&mut h, "b  =  2;");
    assert!(saved().contains("b  =  2;"), "{}", saved());
}

/// The server of Shell formats with shfmt, and says nothing without it:
/// VYRON runs shfmt itself, or says that it is not there.
#[test]
fn a_script_is_formatted_with_shfmt_or_the_person_is_told_what_is_missing() {
    let dir = project();
    let file = dir.join("deploy.sh");
    std::fs::write(&file, "#!/bin/sh\nif true; then\n  echo   Nora\nfi\n").unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().use_no_language_server(Language::Shell);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().open_path(file.clone());
    settle(&mut h);
    h.state_mut().run(CommandId::FormatDocument);
    settle(&mut h);
    if vyron_core::process::which("shfmt").is_none() {
        let said = h.state().message().expect("a message").text.clone();
        assert!(said.contains("shfmt"), "{said}");
        assert!(!said.contains("ShellCheck"), "it does not format: {said}");
        return;
    }
    let start = std::time::Instant::now();
    let text = |h: &egui_kittest::Harness<'static, vyron_ui::Workbench>| {
        h.state().active_document().unwrap().buffer.text()
    };
    while text(&h) != "#!/bin/sh\nif true; then\n  echo Nora\nfi\n" {
        assert!(start.elapsed().as_secs() < 30, "{}", text(&h));
        h.run_steps(1);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

/// A project may say only a part of the indentation: shfmt would fill the
/// rest in its own way, with tabs, where the editor puts spaces.
#[test]
fn a_script_is_formatted_as_the_editor_indents_it() {
    if vyron_core::process::which("shfmt").is_none() {
        return;
    }
    for (says, wanted) in [
        ("indent_size = 3", "   echo Nora"),
        ("indent_style = space", "    echo Nora"),
        ("indent_style = space\nindent_size = 2", "  echo Nora"),
        ("indent_style = tab", "\techo Nora"),
    ] {
        let dir = project();
        let config = format!("root = true\n[*.sh]\n{says}\n");
        std::fs::write(dir.join(".editorconfig"), config).unwrap();
        let file = dir.join("deploy.sh");
        std::fs::write(&file, "#!/bin/sh\nif true; then\necho   Nora\nfi\n").unwrap();
        let mut h = harness(Options::default(), vec![Some(dir.clone())]);
        h.state_mut().use_no_language_server(Language::Shell);
        h.state_mut().run(CommandId::OpenFolder);
        settle(&mut h);
        h.state_mut().open_path(file);
        settle(&mut h);
        h.state_mut().run(CommandId::FormatDocument);
        let wanted = format!("#!/bin/sh\nif true; then\n{wanted}\nfi\n");
        let start = std::time::Instant::now();
        loop {
            h.run_steps(1);
            let text = h.state().active_document().unwrap().buffer.text();
            if text == wanted {
                break;
            }
            let late = start.elapsed().as_secs() >= 10;
            assert!(!late, "{says}: {text:?} instead of {wanted:?}");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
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
    assert_eq!(h.state().files.compare.left_name, "a.txt (saved)");
    // Edited, the window follows the document.
    let doc = h.state_mut().active_document_mut().unwrap();
    doc.buffer.select(4, 7);
    doc.buffer.insert("TWO");
    h.run();
    assert_eq!(h.state().files.compare.counts, (1, 1));
    h.get_by_label("+1");
    h.get_by_role_and_label(Role::Button, "Close").click();
    h.run();
    assert!(!h.state().files.compare.open);

    // With another file, chosen in the palette.
    h.state_mut().run(CommandId::CompareWithFile);
    h.run();
    assert!(h.state().palette_is_open());
    h.event(Event::Text("b.txt".into()));
    settle(&mut h);
    h.key_press(Key::Enter);
    h.run();
    assert!(h.state().files.compare.open);
    assert_eq!(h.state().files.compare.right_name, "b.txt");
    // The open document is compared as it is, not as saved.
    assert_eq!(h.state().files.compare.counts, (2, 1));
    h.get_by_role_and_label(Role::Button, "Swap").click();
    h.run();
    assert_eq!(h.state().files.compare.left_name, "b.txt");
    assert_eq!(h.state().files.compare.counts, (1, 2));
    h.get_by_role_and_label(Role::Button, "Close").click();
    h.run();

    // With the last copy.
    h.state_mut().editing.clipboard.push("one\nTWO\nthree\n");
    h.state_mut().run(CommandId::CompareWithClipboard);
    h.run();
    assert_eq!(h.state().files.compare.left_name, "Last copy");
    h.get_by_label_contains("Both are the same.");
    h.get_by_role_and_label(Role::Button, "Close").click();
    h.run();

    // Two files chosen in the explorer, one after the other.
    h.state_mut().compare_pick(dir.join("b.txt"));
    h.run();
    h.get_by_label_contains("b.txt is chosen");
    h.state_mut().compare_pick(dir.join("a.txt"));
    h.run();
    assert_eq!(h.state().files.compare.left_name, "b.txt");
    assert_eq!(h.state().files.compare.right_name, "a.txt");
    assert!(h.state().files.compare.picked.is_none());
}

/// A file named by a dialog, or by a link, is the one of the project: it is
/// told by its short name, and it is not compared with itself.
#[cfg(unix)]
#[test]
fn a_file_named_another_way_is_compared_as_the_one_of_the_project() {
    let dir = temp("compare-way");
    std::fs::write(dir.join("a.txt"), "one\n").unwrap();
    std::fs::write(dir.join("b.txt"), "two\n").unwrap();
    let way = other_way(&dir);
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_folder(dir.clone());
    settle(&mut h);
    h.state_mut().compare_pick(way.join("a.txt"));
    h.state_mut().compare_pick(dir.join("a.txt"));
    assert!(!h.state().files.compare.open, "with itself");
    h.state_mut().compare_pick(way.join("b.txt"));
    h.run();
    let compare = &h.state().files.compare;
    assert_eq!(
        (compare.left_name.as_str(), compare.right_name.as_str()),
        ("a.txt", "b.txt")
    );
    // Behind a link of the project, a file keeps its name there.
    let elsewhere = temp("compare-shared");
    std::fs::write(elsewhere.join("c.txt"), "three\n").unwrap();
    std::os::unix::fs::symlink(&elsewhere, dir.join("shared")).unwrap();
    h.state_mut().compare_pick(dir.join("shared/c.txt"));
    h.state_mut().compare_pick(elsewhere.join("c.txt"));
    assert!(h.state().files.compare.picked.is_some(), "with itself");
    h.state_mut().compare_pick(dir.join("shared/c.txt"));
    h.state_mut().compare_pick(dir.join("a.txt"));
    assert_eq!(h.state().files.compare.left_name, "shared/c.txt");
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
    // As the disk names it, whatever the dialog gave.
    let first = first.canonicalize().unwrap();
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
    assert_eq!(tree.root(), first);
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

/// `rythme fmt` writes two spaces: a new file starts with them.
#[test]
fn a_new_file_of_rythme_is_indented_with_two_spaces() {
    let dir = temp("two-spaces");
    let mut h = harness(Options::default(), vec![]);
    let mut indent = |name: &str, text: &str| {
        let file = dir.join(name);
        std::fs::write(&file, text).unwrap();
        h.state_mut().open_path(file);
        settle(&mut h);
        let indent = h.state().active_document().unwrap().buffer.indent;
        (indent.insert_spaces, indent.tab_size)
    };
    assert_eq!(indent("a.ry", "x = 1\n"), (true, 2));
    assert_eq!(indent("a.py", "x = 1\n"), (true, 4));
    assert_eq!(indent("b.ry", "fn a(x)\n    x\nend\n"), (true, 4));
}

/// `gofmt` writes tabs and `make` wants them: a new file starts with them,
/// whatever the preference is.
#[test]
fn a_new_file_of_go_or_make_is_indented_with_tabs() {
    let dir = temp("tabs-of-go");
    let mut h = harness(Options::default(), vec![]);
    let mut spaces = |name: &str, text: &str| {
        let file = dir.join(name);
        std::fs::write(&file, text).unwrap();
        h.state_mut().open_path(file);
        settle(&mut h);
        let doc = h.state().active_document().unwrap();
        doc.buffer.indent.insert_spaces
    };
    assert!(!spaces("main.go", "package main\n"));
    assert!(!spaces("Makefile", "all:\n"));
    assert!(spaces("main.py", "import os\n"));
    // What the file already does wins.
    assert!(spaces(
        "old.go",
        "package main\n\nfunc a() {\n    b()\n    c()\n}\n"
    ));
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
    let menu = h
        .state()
        .navigation
        .crumb_menu
        .clone()
        .expect("the list is open");
    assert_eq!(menu.folder, std::fs::canonicalize(dir.join("src")).unwrap());
    assert_eq!(menu.current.as_deref(), Some("main.rs"));
    assert_eq!(menu.entries[0].name, "ui", "folders first");

    h.get_by_role_and_label(Role::MenuItem, "ui").click();
    h.run();
    h.get_by_role_and_label(Role::MenuItem, "view.rs").click();
    settle(&mut h);
    assert!(h.state().navigation.crumb_menu.is_none());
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
fn a_folder_made_with_its_file_shows_in_the_explorer() {
    let dir = project();
    let root = std::fs::canonicalize(&dir).unwrap();
    let mut h = harness(Options::default(), vec![Some(dir)]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    // The folder is open, read already: that is when it was not read again.
    h.get_by_label("▸ src").click();
    settle(&mut h);
    h.get_by_label("▾ src").click_secondary();
    h.run();
    h.get_all_by_label("New File…").last().unwrap().click();
    h.run();
    h.event(Event::Text("docs/nora/notes.md".into()));
    h.run();
    h.key_press(Key::Enter);
    settle(&mut h);
    assert!(root.join("src/docs/nora/notes.md").is_file());
    // The folder is there at once, without reading the explorer again.
    assert!(
        h.query_all_by_label_contains("docs").count() > 0
            && h.query_by_role_and_label(Role::Button, "notes.md")
                .is_some(),
        "the new folder shows"
    );
}
