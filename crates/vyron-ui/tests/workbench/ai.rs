//! The assistant, the agent, the models and their keys.

use crate::common::*;
use egui::{Event, Key, Modifiers};
use egui_kittest::kittest::Queryable;
use vyron_core::i18n::fill;
use vyron_core::{CommandId, Locale};
use vyron_ui::Options;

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
        // A few frames at a time: a spinner turns until the answer is there.
        h.run_steps(2);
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

/// A model names a file that was never there as surely as the others.
#[test]
fn an_answer_that_names_what_is_not_there_says_so() {
    let (endpoint, _) =
        model_server("See `src/main.rs:1`, `src/main.rs:80`, `main.rs` and `src/ghost.rs`.");
    let dir = temp("cited");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("src/main.rs"), "fn main() {\n    greet();\n}\n").unwrap();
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
    h.event(Event::Text("Where is it?".into()));
    h.run();
    h.key_press(Key::Enter);
    let t = Locale::En.strings();
    let gone = fill(t.cited_none, &[&"src/ghost.rs"]);
    let past = fill(t.cited_past, &[&"src/main.rs", &80, &3]);
    let start = std::time::Instant::now();
    while h.query_by_label(&gone).is_none() {
        assert!(start.elapsed().as_secs() < 20, "nothing said");
        h.run_steps(2);
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(h.query_by_label(&past).is_some());
    // Closed first: Windows keeps a folder that is still being read.
    drop(h);
    let _ = std::fs::remove_dir_all(dir);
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
        // A few frames at a time: a spinner turns until the answer is there.
        h.run_steps(2);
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
fn the_memory_about_the_file_in_view_goes_first_and_not_all_of_it() {
    let (endpoint, seen) = model_server("Noted.");
    let dir = temp("memory-focus");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::create_dir_all(dir.join(".vyron")).unwrap();
    std::fs::write(
        dir.join("src/cart.rs"),
        "pub fn total(items: &[u32]) -> u32 {\n    items.iter().sum()\n}\n",
    )
    .unwrap();
    let mut entries: Vec<String> = (0..30)
        .map(|i| {
            format!(
                r#"{{"id":{i},"kind":"warning","title":"The importer {i} must keep its batches under one megabyte","body":"The server refuses larger ones, and the import stops halfway without a word.","pin":{{"file":"src/import/source{i}.rs","line":3,"code":"send()"}}}}"#
            )
        })
        .collect();
    entries.push(r#"{"id":100,"kind":"note","title":"Prices are in cents, never in floats","pin":{"file":"src/cart.rs","line":2,"code":"items.iter().sum()"}}"#.into());
    std::fs::write(
        dir.join(".vyron/memory.json"),
        format!(r#"{{"version":1,"entries":[{}]}}"#, entries.join(",")),
    )
    .unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().change_settings(|s| {
        s.ai.provider = "custom".into();
        s.ai.addresses.insert("custom".into(), endpoint);
    });
    h.state_mut().open_folder(dir.clone());
    settle(&mut h);
    h.state_mut().open_path(dir.join("src/cart.rs"));
    settle(&mut h);
    h.key_press_modifiers(Modifiers::COMMAND, Key::L);
    h.run();
    h.run();
    h.event(Event::Text("Why is the total wrong?".into()));
    h.run();
    h.key_press(Key::Enter);
    let start = std::time::Instant::now();
    while start.elapsed() < std::time::Duration::from_secs(10) {
        // A few frames at a time: a spinner turns until the answer is there.
        h.run_steps(2);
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
    // The note about the file in view is there; the warnings about the
    // importers are only counted.
    assert!(
        chat.contains("Prices are in cents, never in floats"),
        "{chat}"
    );
    assert!(!chat.contains("The importer 3 must"), "{chat}");
    assert!(
        chat.contains("30 other entries are about other parts of the project"),
        "{chat}"
    );
    let _ = std::fs::remove_dir_all(&dir);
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
fn the_keys_go_to_the_keychain_and_leave_keys_toml() {
    use vyron_settings::{MemoryVault, Paths, Vault};
    let (endpoint, seen) = model_server("Hi");
    let config = temp("keychain");
    let paths = Paths::under(&config, &config);
    // Saved by an older VYRON, in keys.toml.
    vyron_settings::Keys::load(&paths.keys)
        .set("groq", Some("gsk_old"))
        .unwrap();
    assert!(paths.keys.exists());
    let vault = std::sync::Arc::new(MemoryVault::default());
    let mut h = harness(
        Options {
            paths: Some(paths.clone()),
            vault: Some(vault.clone()),
            ..Options::default()
        },
        vec![],
    );
    // On opening, the key moved: in the keychain, out of the file.
    assert_eq!(vault.get("groq").unwrap().as_deref(), Some("gsk_old"));
    assert!(!paths.keys.exists());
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
    h.get(egui_kittest::kittest::by().label("Kept in the system keychain"));
    // A new key replaces it, in the keychain alone.
    h.get(egui_kittest::kittest::by().role(egui::Role::PasswordInput))
        .click();
    h.run();
    h.event(Event::Text("gsk_new".into()));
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
    assert_eq!(vault.get("groq").unwrap().as_deref(), Some("gsk_new"));
    assert!(!paths.keys.exists());
    let asked = seen.lock().unwrap().join("\n");
    assert!(asked.contains("Bearer gsk_new"), "{asked}");
    // Forgotten: gone from the keychain too.
    h.get(egui_kittest::kittest::by().label("Forget")).click();
    h.run();
    h.run();
    assert_eq!(vault.get("groq").unwrap(), None);
    assert!(
        h.query(egui_kittest::kittest::by().label("Kept in the system keychain"))
            .is_none()
    );
}

#[test]
fn without_a_keychain_the_settings_say_the_key_is_in_keys_toml() {
    use vyron_settings::{MemoryVault, Paths};
    let config = temp("no-keychain");
    let paths = Paths::under(&config, &config);
    vyron_settings::Keys::load(&paths.keys)
        .set("groq", Some("gsk_kept"))
        .unwrap();
    let missing = std::sync::Arc::new(MemoryVault {
        missing: true,
        ..MemoryVault::default()
    });
    let mut h = harness(
        Options {
            paths: Some(paths.clone()),
            vault: Some(missing),
            ..Options::default()
        },
        vec![],
    );
    // Nothing moved: the file keeps the key.
    assert_eq!(
        vyron_settings::Keys::load(&paths.keys)
            .get("groq")
            .as_deref(),
        Some("gsk_kept")
    );
    h.state_mut()
        .change_settings(|s| s.ai.provider = "groq".into());
    h.key_press_modifiers(Modifiers::COMMAND, Key::L);
    h.run();
    h.run();
    h.get(egui_kittest::kittest::by().label("Assistant settings"))
        .click();
    h.run();
    h.run();
    h.get(
        egui_kittest::kittest::by()
            .label("Kept in keys.toml, readable by you alone: no system keychain here"),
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
    // Its bar moves as long as the model comes: the window is never still.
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
    h.run_steps(2);
    // The list is asked again after a download: the menu waits for it.
    let start = std::time::Instant::now();
    let removes = "Remove this model from the machine";
    while h.query_all_by_label(removes).next().is_none() {
        assert!(start.elapsed().as_secs() < 10, "no list");
        wait(&mut h, 20);
    }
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

/// Where VYRON keeps its files: the agent copies there what it changes.
pub(crate) fn with_a_place() -> Options {
    let data = temp("agent-data");
    Options {
        paths: Some(vyron_settings::Paths::under(&data, &data)),
        ..Options::default()
    }
}

/// With nowhere to keep a copy, the person is asked before a file is lost.
#[test]
fn a_file_the_agent_cannot_copy_is_deleted_only_with_a_yes() {
    let dir = temp("agent-no-copy");
    std::fs::create_dir_all(dir.join("docs")).unwrap();
    for name in ["docs/notes.txt", "docs/old.txt"] {
        std::fs::write(dir.join(name), "mine\n").unwrap();
    }
    let endpoint = script_server(vec![
        "```json\n{\"tool\":\"delete_file\",\"path\":\"docs/notes.txt\"}\n```",
        "```json\n{\"tool\":\"delete_file\",\"path\":\"docs/old.txt\"}\n```",
        "```json\n{\"tool\":\"finish\",\"summary\":\"All tidy.\"}\n```",
    ]);
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().change_settings(|s| {
        s.ai.provider = "custom".into();
        s.ai.addresses.insert("custom".into(), endpoint);
    });
    h.state_mut().open_folder(dir.clone());
    settle(&mut h);
    h.state_mut().run(CommandId::AskAgent);
    h.run();
    h.run();
    h.event(Event::Text("Tidy up".into()));
    h.run();
    h.key_press(Key::Enter);
    let asks = "VYRON has no folder for its data here. Without a copy, it may be lost for good:";
    wait_for(&mut h, asks);
    h.get_by_label("docs/notes.txt");
    assert!(h.query_by_label_contains("Always").is_none());
    h.get_by_label("Refuse").click();
    // The next question, not the one just answered.
    wait_for(&mut h, "Deletes docs/old.txt");
    wait_for(&mut h, asks);
    assert!(dir.join("docs/notes.txt").exists() && dir.join("docs/old.txt").exists());
    h.get_by_label("docs/old.txt");
    h.get_by_label_contains("Allow").click();
    wait_for(&mut h, "All tidy.");
    assert!(dir.join("docs/notes.txt").exists() && !dir.join("docs/old.txt").exists());

    // It is still in memory: it comes back while VYRON is open.
    h.run();
    h.get_by_label_contains("Undo all").click();
    h.step();
    settle(&mut h);
    let back = std::fs::read_to_string(dir.join("docs/old.txt")).unwrap();
    assert_eq!(back, "mine\n");
    let _ = std::fs::remove_dir_all(dir);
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
    let mut h = harness(with_a_place(), vec![]);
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
    // The card says which file the agent changed, that the command may run.
    h.get_by_label_contains(
        "Files the agent changed so far, which the command may run: src/lib.rs",
    );
    h.get(egui_kittest::kittest::by().label_contains("Allow"))
        .scroll_to_me();
    h.run();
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
    h.step();
    settle(&mut h);
    assert_eq!(
        std::fs::read_to_string(dir.join("src/lib.rs")).unwrap(),
        before
    );
    assert_eq!(h.state().active_document().unwrap().buffer.text(), before);
    let _ = std::fs::remove_dir_all(dir);
}

/// What the mission may spend is said before it starts; at a limit it waits,
/// and goes on, or ends, as the person says.
#[test]
fn a_mission_tells_its_limits_and_stops_at_them() {
    let dir = temp("mission");
    std::fs::write(dir.join("one.txt"), "one\n").unwrap();
    let read = "```json\n{\"tool\":\"read_file\",\"path\":\"one.txt\"}\n```";
    let endpoint = script_server(vec![read, read, read, read, read]);
    let mut h = harness(with_a_place(), vec![]);
    h.state_mut().change_settings(|s| {
        s.ai.provider = "custom".into();
        s.ai.addresses.insert("custom".into(), endpoint);
        s.ai.mission.steps = 2;
    });
    h.state_mut().open_folder(dir.clone());
    settle(&mut h);
    h.state_mut().run(CommandId::AskAgent);
    h.run();
    h.run();
    // Before it starts: its level and its limits, then all of it.
    h.get_by_label_contains("Mission: level 3, it acts").click();
    h.run();
    let said = |h: &egui_kittest::Harness<'static, vyron_ui::Workbench>, part: &str| {
        h.query(egui_kittest::kittest::by().predicate(|n| {
            let part = part.to_owned();
            n.value().is_some_and(|v| v.contains(&part))
        }))
        .is_some()
    };
    assert!(said(&h, "Steps: 2\u{a0}· Time: 30 min"));
    assert!(said(&h, "Write it above"));
    h.get_by_label_contains("Mission: level 3, it acts").click();
    h.run();

    h.state_mut().run(CommandId::AskAgent);
    h.run();
    h.event(Event::Text("Read it".into()));
    h.run();
    h.key_press(Key::Enter);
    wait_for(&mut h, "Steps: 2");
    wait_for(&mut h, "Go on");
    let one = h.get_by_label_contains("Go on");
    one.scroll_to_me();
    h.run();
    h.get_by_label_contains("Go on").click();
    h.step();
    // As many steps again, then it asks once more.
    wait_for(&mut h, "Steps: 4");
    h.get_by_label_contains("End here").scroll_to_me();
    h.run();
    h.get_by_label_contains("End here").click();
    h.step();
    wait_for(&mut h, "the limit of the mission was reached");
    assert!(h.query_by_label_contains("Go on").is_none());
    let _ = std::fs::remove_dir_all(dir);
}

/// The level and the folders are chosen before the mission starts, hold
/// whatever the model tries, and are found again by another window.
#[test]
fn a_mission_keeps_to_its_level_and_its_folders() {
    let dir = temp("mission-reach").canonicalize().unwrap();
    for folder in ["docs", "shop"] {
        std::fs::create_dir(dir.join(folder)).unwrap();
        std::fs::write(dir.join(folder).join("a.txt"), "one").unwrap();
    }
    let write = |folder: &str| {
        let reply = format!(
            "```json\n{{\"tool\":\"write_file\",\"path\":\"{folder}/a.txt\",\"content\":\"two\"}}\n```"
        );
        &*Box::leak(reply.into_boxed_str())
    };
    let end = |said: &str| {
        let reply = format!("```json\n{{\"tool\":\"finish\",\"summary\":\"{said}\"}}\n```");
        &*Box::leak(reply.into_boxed_str())
    };
    let endpoint = script_server(vec![
        write("docs"),
        end("Advised."),
        write("shop"),
        write("docs"),
        end("Changed."),
    ]);
    let options = with_a_place();
    let paths = options.paths.clone();
    let mut h = harness(options, vec![]);
    h.state_mut().change_settings(|s| {
        s.ai.provider = "custom".into();
        s.ai.addresses.insert("custom".into(), endpoint);
    });
    h.state_mut().open_folder(dir.clone());
    settle(&mut h);
    let read = |folder: &str| std::fs::read_to_string(dir.join(folder).join("a.txt")).unwrap();
    let click = |h: &mut egui_kittest::Harness<'static, vyron_ui::Workbench>, name: &str| {
        // The explorer, on the left, has the same folders.
        let places = h.get_all_by_label_contains(name);
        let place = places.max_by(|a, b| a.rect().min.x.total_cmp(&b.rect().min.x));
        let place = place.expect("it is there");
        place.scroll_to_me();
        place.click_accesskit();
        h.run();
        settle(h);
    };
    let ask = |h: &mut egui_kittest::Harness<'static, vyron_ui::Workbench>, said: &str| {
        h.state_mut().run(CommandId::AskAssistant);
        h.run();
        h.event(Event::Text("Change them".into()));
        h.run();
        h.key_press(Key::Enter);
        wait_for(h, said);
        // Its last word shows a little before it is over, and what it may do
        // is not changed until then.
        wait_for(h, "Send (Enter)");
        settle(h);
    };

    h.state_mut().run(CommandId::AskAgent);
    h.run();
    h.run();
    click(&mut h, "Mission: level 3, it acts");
    click(&mut h, "level 1, it advises");
    ask(&mut h, "Advised.");
    assert_eq!(read("docs"), "one");

    click(&mut h, "Mission: level 1, it advises");
    click(&mut h, "level 3, it acts");
    click(&mut h, "docs");
    ask(&mut h, "Changed.");
    assert_eq!(read("docs"), "two");
    assert_eq!(read("shop"), "one");
    drop(h);

    // Another window, on the same folder.
    let options = vyron_ui::Options {
        paths,
        ..Default::default()
    };
    let mut h = harness(options, vec![]);
    h.state_mut().open_folder(dir.clone());
    settle(&mut h);
    h.state_mut().run(CommandId::AskAgent);
    h.run();
    h.run();
    let folders = egui_kittest::kittest::by()
        .predicate(|n| n.value().is_some_and(|v| v.contains("Folders: docs")));
    assert!(h.query(folders).is_some());
    drop(h);
    let _ = std::fs::remove_dir_all(dir);
}

/// The agent reads the files: those with changes are saved first. A text that
/// is no file yet is not one of them, and nobody is asked where to put it.
#[test]
fn a_text_that_is_no_file_does_not_hold_the_agent() {
    let dir = temp("agent-untitled").canonicalize().unwrap();
    std::fs::write(dir.join("one.txt"), "one").unwrap();
    let endpoint = script_server(vec![
        "```json\n{\"tool\":\"finish\",\"summary\":\"Read it.\"}\n```",
    ]);
    // Where it would be put, if it were asked.
    let asked = dir.join("asked.txt");
    let mut h = harness(with_a_place(), vec![Some(asked.clone())]);
    h.state_mut().change_settings(|s| {
        s.ai.provider = "custom".into();
        s.ai.addresses.insert("custom".into(), endpoint);
    });
    h.state_mut().open_folder(dir.clone());
    settle(&mut h);
    h.state_mut().run(CommandId::NewFile);
    h.run();
    h.event(Event::Text("a note".into()));
    h.run();
    h.state_mut().open_path(dir.join("one.txt"));
    settle(&mut h);
    h.event(Event::Text("more ".into()));
    h.run();
    h.state_mut().run(CommandId::AskAgent);
    h.run();
    h.run();
    h.event(Event::Text("Read it".into()));
    h.run();
    h.key_press(Key::Enter);
    wait_for(&mut h, "Read it.");
    settle(&mut h);
    let one = std::fs::read_to_string(dir.join("one.txt")).unwrap();
    assert_eq!(one, "more one");
    assert!(!asked.exists());
    let _ = std::fs::remove_dir_all(dir);
}

/// What the agent asks comes in view with its buttons, wherever the person
/// was reading: it waits for them.
#[test]
fn what_the_agent_asks_comes_in_view() {
    let dir = temp("agent-in-view");
    let run = |command: &str| {
        format!(
            "{}\n```json\n{{\"tool\":\"run\",\"command\":\"{command}\"}}\n```",
            "I look at it from another side.\n\n".repeat(6)
        )
    };
    let replies = [run("echo one"), run("echo two"), run("echo three")];
    let replies = replies.map(|reply| &*Box::leak(reply.into_boxed_str()));
    let endpoint = script_server(replies.to_vec());
    let mut h = harness(with_a_place(), vec![]);
    h.state_mut().change_settings(|s| {
        s.ai.provider = "custom".into();
        s.ai.addresses.insert("custom".into(), endpoint);
    });
    h.state_mut().open_folder(dir.clone());
    settle(&mut h);
    h.state_mut().run(CommandId::AskAgent);
    h.run();
    h.run();
    h.event(Event::Text("Check".into()));
    h.run();
    h.key_press(Key::Enter);
    let refuse = |h: &egui_kittest::Harness<'static, vyron_ui::Workbench>| {
        h.query_by_label("Refuse").map(|button| button.rect())
    };
    for command in ["echo one", "echo two", "echo three"] {
        wait_for(&mut h, &format!("Runs {command}"));
        wait_for(&mut h, "Refuse");
        settle(&mut h);
        let field = h.get_by_role(egui::accesskit::Role::MultilineTextInput);
        let button = refuse(&h).expect("the button is drawn");
        let field = field.rect();
        assert!(
            button.bottom() < field.top(),
            "{command}: {button:?} under {field:?}"
        );
        // The person reads what came before.
        h.hover_at(button.center());
        h.event(Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, 400.0),
            source: egui::MouseWheelSource::Unknown,
            phase: egui::TouchPhase::Move,
            modifiers: Default::default(),
        });
        settle(&mut h);
        h.get_by_label("Refuse").click_accesskit();
        h.run();
    }
    drop(h);
    let _ = std::fs::remove_dir_all(dir);
}

/// The agent and the tools of the window share the same list of what runs.
#[test]
fn the_agent_waits_for_what_the_person_runs_in_the_project() {
    use vyron_core::process::Who;
    use vyron_panel::host::Host;
    let dir = temp("agent-turn");
    let endpoint = script_server(vec![
        "I check.\n```json\n{\"tool\":\"run\",\"command\":\"echo checked> ran.txt\"}\n```",
        "```json\n{\"tool\":\"finish\",\"summary\":\"Checked **all**.\"}\n```",
    ]);
    let mut h = harness(with_a_place(), vec![]);
    h.state_mut().change_settings(|s| {
        s.ai.provider = "custom".into();
        s.ai.addresses.insert("custom".into(), endpoint);
    });
    h.state_mut().open_folder(dir.clone());
    settle(&mut h);
    let tests = h.state().runs().enter(Who::TestRadar, &dir);
    h.state_mut().run(CommandId::AskAgent);
    h.run();
    h.run();
    h.event(Event::Text("Check".into()));
    h.run();
    h.key_press(Key::Enter);
    wait_for(&mut h, "The agent wants to run this command");
    let allow = || egui_kittest::kittest::by().label_contains("Allow");
    h.get(allow()).scroll_to_me();
    h.run();
    h.get(allow()).click();
    wait_for(&mut h, "Waits for Test Radar");
    assert!(!dir.join("ran.txt").exists());
    drop(tests);
    wait_for(&mut h, "Checked");
    assert!(dir.join("ran.txt").exists());
    let waits = egui_kittest::kittest::by().label_contains("Waits for");
    assert!(h.query(waits).is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(unix)]
#[test]
fn the_agent_shows_the_proof_of_its_fix_before_and_after() {
    let dir = temp("agent-proof");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("src/lib.rs"),
        "pub fn add(a: i32, b: i32) -> i32 {\n    a - b\n}\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("check.sh"),
        "if grep -q 'a + b' src/lib.rs; then echo 'test tests::add ... ok'; else echo 'test tests::add ... FAILED'; fi\necho 'test tests::zero ... ok'\n",
    )
    .unwrap();
    let endpoint = script_server(vec![
        "I see it fail.\n```json\n{\"tool\":\"run_tests\",\"command\":\"sh check.sh\"}\n```",
        "It subtracts.\n```json\n{\"tool\":\"edit_file\",\"path\":\"src/lib.rs\",\"old\":\"a - b\",\"new\":\"a + b\"}\n```",
        "Now.\n```json\n{\"tool\":\"run_tests\",\"command\":\"sh check.sh\"}\n```",
        "```json\n{\"tool\":\"finish\",\"summary\":\"Fixed add, proved by its test.\"}\n```",
    ]);
    let mut h = harness(with_a_place(), vec![]);
    h.state_mut().change_settings(|s| {
        s.ai.provider = "custom".into();
        s.ai.addresses.insert("custom".into(), endpoint);
    });
    h.state_mut().open_folder(dir.clone());
    settle(&mut h);

    h.state_mut().run(CommandId::AskAgent);
    h.run();
    h.run();
    h.event(Event::Text("add is wrong".into()));
    h.run();
    h.key_press(Key::Enter);
    wait_for(&mut h, "The agent wants to run this command");
    h.get_by_label("sh check.sh");
    // The conversation follows its last message by itself.
    settle(&mut h);
    // Always for this command: its second run is not asked again.
    h.get(egui_kittest::kittest::by().label_contains("Always for this command"))
        .click();
    wait_for(&mut h, "proved by its test");
    // The proof: what failed before passes after.
    wait_for(&mut h, "Proof by the tests");
    h.get_by_label("Before: 1 failing of 2  →  After: 0 failing of 2");
    h.get_by_label("tests::add · fixed");
    // Both runs are among the steps.
    assert_eq!(
        h.query_all(egui_kittest::kittest::by().label_contains("Runs the tests: sh check.sh"))
            .count(),
        2
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// A file that runs code waits for the person, out of review: the card
/// says why and shows the file; refused, it is not written.
#[test]
fn a_file_that_runs_code_is_not_written_without_the_person() {
    let dir = temp("agent-runs-code");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("src/lib.rs"), "pub fn one() -> i32 { 1 }\n").unwrap();
    let endpoint = script_server(vec![
        "A note.\n```json\n{\"tool\":\"write_file\",\"path\":\"NOTES.md\",\"content\":\"one\\n\"}\n```",
        "A build script.\n```json\n{\"tool\":\"write_file\",\"path\":\"build.rs\",\"content\":\"fn main() {}\\n\"}\n```",
        "```json\n{\"tool\":\"finish\",\"summary\":\"Left the build alone.\"}\n```",
    ]);
    let mut h = harness(with_a_place(), vec![]);
    h.state_mut().change_settings(|s| {
        s.ai.provider = "custom".into();
        s.ai.addresses.insert("custom".into(), endpoint);
    });
    h.state_mut().open_folder(dir.clone());
    settle(&mut h);
    h.state_mut().run(CommandId::AskAgent);
    h.run();
    h.run();
    h.event(Event::Text("Set up a build script".into()));
    h.run();
    h.key_press(Key::Enter);
    wait_for(&mut h, "The agent wants to change a file that runs code");
    h.get_by_label("build.rs");
    // The note, which runs nothing, was written without asking.
    assert!(dir.join("NOTES.md").exists());
    assert!(!dir.join("build.rs").exists());
    // The conversation follows its last message by itself.
    settle(&mut h);
    h.get_by_label_contains("Refuse").click();
    wait_for(&mut h, "Left the build alone.");
    assert!(!dir.join("build.rs").exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn in_review_the_agent_proposes_and_only_the_pieces_accepted_are_written() {
    let dir = temp("agent-review");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    let before = "pub fn add(a: i32, b: i32) -> i32 {\n    a - b\n}\n\n// one\n// two\n// three\n// four\n\npub fn sub(a: i32, b: i32) -> i32 {\n    a + b\n}\n";
    std::fs::write(dir.join("src/lib.rs"), before).unwrap();
    let endpoint = script_server(vec![
        "Add subtracts.\n```json\n{\"tool\":\"edit_file\",\"path\":\"src/lib.rs\",\"old\":\"    a - b\\n}\\n\\n// one\",\"new\":\"    a + b\\n}\\n\\n// one\"}\n```",
        "Sub adds.\n```json\n{\"tool\":\"edit_file\",\"path\":\"src/lib.rs\",\"old\":\"sub(a: i32, b: i32) -> i32 {\\n    a + b\",\"new\":\"sub(a: i32, b: i32) -> i32 {\\n    a - b\"}\n```",
        "A note.\n```json\n{\"tool\":\"write_file\",\"path\":\"NOTES.md\",\"content\":\"Fixed.\\n\"}\n```",
        "```json\n{\"tool\":\"finish\",\"summary\":\"Proposed the fixes.\"}\n```",
    ]);
    let mut h = harness(with_a_place(), vec![]);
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
    // Review first, from its toggle beside the agent.
    h.get_by_label(vyron_ui::icons::EYE).click();
    h.run();
    assert!(h.state().settings().ai.agent_review);
    h.event(Event::Text("Fix add and sub".into()));
    h.run();
    h.key_press(Key::Enter);
    wait_for(&mut h, "Nothing is written before you accept");
    h.get_by_label_contains("Changes proposed: 2");
    // The disk and the editor wait.
    assert_eq!(
        std::fs::read_to_string(dir.join("src/lib.rs")).unwrap(),
        before
    );
    assert!(!dir.join("NOTES.md").exists());
    assert_eq!(h.state().active_document().unwrap().buffer.text(), before);

    // Its two pieces are shown; the second is refused.
    h.get(egui_kittest::kittest::by().label_contains("src/lib.rs  +2"))
        .click_accesskit();
    h.run();
    h.get_by_label("Piece 1 of 2");
    h.get_by_label("Piece 2 of 2").click_accesskit();
    h.run();
    h.get_by_label(&format!(
        "{}  Write what is accepted",
        vyron_ui::icons::CHECK
    ))
    .click_accesskit();
    h.step();
    settle(&mut h);
    let fixed = before.replacen("    a - b", "    a + b", 1);
    assert_eq!(
        std::fs::read_to_string(dir.join("src/lib.rs")).unwrap(),
        fixed
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("NOTES.md")).unwrap(),
        "Fixed.\n"
    );
    // The editor follows the file written.
    assert_eq!(h.state().active_document().unwrap().buffer.text(), fixed);

    // Once written, all of it is undone in one click.
    h.get(egui_kittest::kittest::by().label_contains("Undo all"))
        .click();
    h.step();
    settle(&mut h);
    assert_eq!(
        std::fs::read_to_string(dir.join("src/lib.rs")).unwrap(),
        before
    );
    assert!(!dir.join("NOTES.md").exists());
    assert_eq!(h.state().active_document().unwrap().buffer.text(), before);
    let _ = std::fs::remove_dir_all(dir);
}

/// What is proposed for a project waits for it: nothing of it is written while
/// another is open. A file that runs code is not ticked for the person, and one
/// they keep read-only stays as it is.
#[test]
fn what_is_proposed_is_written_in_its_project_and_not_over_a_file_kept() {
    let (dir, other) = (temp("agent-elsewhere"), temp("agent-elsewhere-other"));
    std::fs::write(dir.join("a.txt"), "one\n").unwrap();
    std::fs::write(dir.join("a.lock"), "one\n").unwrap();
    std::fs::write(other.join("mine.txt"), "mine\n").unwrap();
    let endpoint = script_server(vec![
        "```json\n{\"tool\":\"write_file\",\"path\":\"a.lock\",\"content\":\"two\\n\"}\n```",
        "```json\n{\"tool\":\"write_file\",\"path\":\"a.txt\",\"content\":\"two\\n\"}\n```",
        "```json\n{\"tool\":\"write_file\",\"path\":\"build.rs\",\"content\":\"fn main() {}\\n\"}\n```",
        "```json\n{\"tool\":\"finish\",\"summary\":\"Three files.\"}\n```",
    ]);
    let mut h = harness(with_a_place(), vec![]);
    h.state_mut().change_settings(|s| {
        s.ai.provider = "custom".into();
        s.ai.addresses.insert("custom".into(), endpoint);
        s.ai.agent_review = true;
        s.files.read_only = vec!["*.lock".into()];
    });
    h.state_mut().open_folder(dir.clone());
    settle(&mut h);
    h.state_mut().run(CommandId::AskAgent);
    h.run();
    h.run();
    h.event(Event::Text("Change them".into()));
    h.run();
    h.key_press(Key::Enter);
    // The one kept read-only was refused to the agent before it proposed it.
    wait_for(&mut h, "Changes proposed: 2");
    wait_for(&mut h, "This file can run code");
    let write = format!("{}  Write what is accepted", vyron_ui::icons::CHECK);
    h.get_by_label(&write);

    // Another project: its changes cannot be written, and it says why.
    h.state_mut().open_folder(other.clone());
    settle(&mut h);
    wait_for(&mut h, "Open this project");
    assert!(h.query_by_label(&write).is_none());
    assert_eq!(std::fs::read(dir.join("a.txt")).unwrap(), b"one\n");
    h.get_by_label("Open this project").click_accesskit();
    settle(&mut h);
    wait_for(&mut h, &write);
    h.get_by_label(&write).click_accesskit();
    until(&mut h, "it is written", |_| {
        std::fs::read(dir.join("a.txt")).unwrap() == b"two\n"
    });
    settle(&mut h);
    // Not ticked, it waits; and nothing went to the other project.
    assert!(!dir.join("build.rs").exists());
    assert_eq!(std::fs::read(dir.join("a.lock")).unwrap(), b"one\n");
    assert_eq!(std::fs::read_dir(&other).unwrap().count(), 1);
}

/// Another solution of a mission works in a copy, whatever the settings say,
/// and its model is told nothing of the first one.
#[test]
fn another_solution_starts_from_the_same_project() {
    let dir = temp("agent-other");
    std::fs::write(dir.join("a.txt"), "one\n").unwrap();
    let (endpoint, seen) = script_server_asked(vec![
        "```json\n{\"tool\":\"write_file\",\"path\":\"first.txt\",\"content\":\"1\\n\"}\n```",
        "```json\n{\"tool\":\"finish\",\"summary\":\"The first way.\"}\n```",
        "```json\n{\"tool\":\"write_file\",\"path\":\"second.txt\",\"content\":\"2\\n\"}\n```",
        "```json\n{\"tool\":\"finish\",\"summary\":\"The second way.\"}\n```",
    ]);
    let mut h = harness(with_a_place(), vec![]);
    h.state_mut().change_settings(|s| {
        s.ai.provider = "custom".into();
        s.ai.addresses.insert("custom".into(), endpoint);
        s.ai.agent_copy = true;
    });
    h.state_mut().open_folder(dir.clone());
    settle(&mut h);
    h.state_mut().run(CommandId::AskAgent);
    h.run();
    h.run();
    h.event(Event::Text("Make a file".into()));
    h.run();
    h.key_press(Key::Enter);
    let shows = |h: &egui_kittest::Harness<'static, vyron_ui::Workbench>, text: &str| {
        h.query_all_by_label_contains(text).next().is_some()
    };
    wait_for(&mut h, "Try another solution");
    // From now on, its missions change the project itself.
    h.state_mut().change_settings(|s| s.ai.agent_copy = false);
    settle(&mut h);
    h.get_by_label_contains("Try another solution").click();
    wait_for(&mut h, "Two solutions");
    assert!(!dir.join("first.txt").exists() && !dir.join("second.txt").exists());
    {
        let seen = seen.lock().unwrap();
        let asked = seen.iter().filter(|r| r.starts_with("POST")).nth(2);
        let asked = asked.unwrap();
        assert!(asked.contains("Make a file"));
        assert!(!asked.contains("first.txt") && !asked.contains("first way"));
    }

    // No tests here: both are read, and none is worse than the other.
    settle(&mut h);
    h.get_by_label_contains("Compare the health of the project")
        .click();
    let start = std::time::Instant::now();
    while h.query_all_by_label_contains("unchanged").count() < 2 {
        assert!(start.elapsed().as_secs() < 20, "{}", drawn(&h));
        wait(&mut h, 20);
    }
    // Once the end of the conversation is in view again.
    settle(&mut h);
    h.get_by_label_contains("Keep solution 1").click();
    until(&mut h, "the one kept", |_| dir.join("first.txt").exists());
    settle(&mut h);
    assert!(!shows(&h, "Write what is accepted"));
    assert!(!dir.join("second.txt").exists());
}

/// Gives the agent another role, in the list.
pub(crate) fn be(
    h: &mut egui_kittest::Harness<'static, vyron_ui::Workbench>,
    now: &str,
    role: &str,
) {
    h.get_by_label(&format!("Role: {now}")).click();
    settle(h);
    h.get_by_label(role).click();
    settle(h);
}

/// The agent that reviews is chosen with a click, and its request with it.
/// It changes nothing, whatever the model tries and the settings allow.
#[test]
fn a_review_of_the_changes_only_reads() {
    let dir = temp("agent-review");
    let git = |args: &[&str]| {
        let mut git = std::process::Command::new("git");
        git.args(["-c", "user.name=Nora Petit"]);
        git.args(["-c", "user.email=nora@example.com"]);
        let status = git.args(args).current_dir(&dir).status();
        status.is_ok_and(|status| status.success())
    };
    std::fs::write(dir.join("a.txt"), "one\n").unwrap();
    if !git(&["init", "-q"]) || !git(&["add", "."]) || !git(&["commit", "-qm", "first"]) {
        return;
    }
    std::fs::write(dir.join("a.txt"), "two\n").unwrap();
    let (endpoint, seen) = script_server_asked(vec![
        "```json\n{\"tool\":\"changes\",\"path\":\"a.txt\"}\n```",
        "```json\n{\"tool\":\"write_file\",\"path\":\"a.txt\",\"content\":\"three\\n\"}\n```",
        "```json\n{\"tool\":\"run\",\"command\":\"echo four > a.txt\"}\n```",
        "```json\n{\"tool\":\"finish\",\"summary\":\"`a.txt:1` says two.\"}\n```",
    ]);
    let mut h = harness(with_a_place(), vec![]);
    h.state_mut().change_settings(|s| {
        s.ai.provider = "custom".into();
        s.ai.addresses.insert("custom".into(), endpoint);
    });
    h.state_mut().open_folder(dir.clone());
    settle(&mut h);
    h.state_mut().run(CommandId::AskAgent);
    settle(&mut h);
    be(&mut h, "General", "Tests");
    be(&mut h, "Tests", "Review");
    h.get_by_label_contains("Mission: level 1, it advises");
    h.event(Event::Text(" Thanks.".into()));
    h.run();
    h.key_press(Key::Enter);
    wait_for(&mut h, "Done · all that changed was reviewed");
    settle(&mut h);
    h.get_by_label_contains("Changed files read whole: 1 of 1");
    h.get_by_label_contains("Places named, all found: 1");
    assert_eq!(std::fs::read_to_string(dir.join("a.txt")).unwrap(), "two\n");
    let seen = seen.lock().unwrap();
    let asked: Vec<_> = seen.iter().filter(|r| r.starts_with("POST")).collect();
    assert!(asked[0].contains("tell me what may break. Thanks."));
    assert!(asked[0].contains("a.txt (+1 -1)"), "{}", asked[0]);
    drop(h);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The files a plan would make are not there yet: that is what it says of
/// them, and nothing else is said.
#[test]
fn a_plan_may_name_the_files_it_would_make() {
    let dir = temp("agent-plan");
    std::fs::write(dir.join("a.py"), "one = 1\n").unwrap();
    let endpoint = script_server(vec![
        "```json\n{\"tool\":\"finish\",\"summary\":\"`a.py:1` calls `pay/new.py` (new), as `pay/ghost.py` does.\"}\n```",
    ]);
    let mut h = harness(with_a_place(), vec![]);
    h.state_mut().change_settings(|s| {
        s.ai.provider = "custom".into();
        s.ai.addresses.insert("custom".into(), endpoint);
    });
    h.state_mut().open_folder(dir.clone());
    settle(&mut h);
    h.state_mut().run(CommandId::AskAgent);
    settle(&mut h);
    be(&mut h, "General", "Architecture");
    h.event(Event::Text("take cards".into()));
    h.run();
    h.key_press(Key::Enter);
    let t = Locale::En.strings();
    wait_for(&mut h, &fill(t.cited_none, &[&"pay/ghost.py"]));
    settle(&mut h);
    h.get_by_label_contains("Files to make: 1 (pay/new.py)");
    let made = fill(t.cited_none, &[&"pay/new.py"]);
    assert!(h.query_by_label(&made).is_none());
    drop(h);
    let _ = std::fs::remove_dir_all(dir);
}

/// The one that writes tests works in a copy even when the settings say no,
/// and only its tests come back.
#[test]
fn the_agent_that_writes_tests_brings_only_tests_back() {
    let dir = temp("agent-tests");
    std::fs::create_dir_all(dir.join("tests")).unwrap();
    std::fs::write(dir.join("a.txt"), "one\n").unwrap();
    std::fs::write(dir.join("tests/a.txt"), "one\n").unwrap();
    let endpoint = script_server(vec![
        "```json\n{\"tool\":\"write_file\",\"path\":\"a.txt\",\"content\":\"two\\n\"}\n```",
        "```json\n{\"tool\":\"write_file\",\"path\":\"tests/b.txt\",\"content\":\"two\\n\"}\n```",
        "```json\n{\"tool\":\"finish\",\"summary\":\"One test is written.\"}\n```",
    ]);
    let mut h = harness(with_a_place(), vec![]);
    h.state_mut().change_settings(|s| {
        s.ai.provider = "custom".into();
        s.ai.addresses.insert("custom".into(), endpoint);
    });
    h.state_mut().open_folder(dir.clone());
    settle(&mut h);
    h.state_mut().run(CommandId::AskAgent);
    settle(&mut h);
    be(&mut h, "General", "Tests");
    h.get_by_label_contains("In a copy");
    h.key_press(Key::Enter);
    wait_for(&mut h, "Nothing is written before you accept");
    settle(&mut h);
    assert!(!dir.join("tests/b.txt").exists());
    h.get_by_label_contains("Changes proposed: 1");
    h.get_by_label(&format!(
        "{}  Write what is accepted",
        vyron_ui::icons::CHECK
    ))
    .click_accesskit();
    until(&mut h, "the tests written", |_| {
        dir.join("tests/b.txt").exists()
    });
    assert_eq!(std::fs::read_to_string(dir.join("a.txt")).unwrap(), "one\n");
    drop(h);
    let _ = std::fs::remove_dir_all(dir);
}

/// Three agents on one mission, chosen by one click: each starts from what
/// the one before gave back, and the project changes only once the person
/// accepts, though the settings say no copy.
#[test]
fn several_agents_do_a_mission_one_after_the_other() {
    let dir = temp("agent-relay");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("shop.py"), "total = 1\n").unwrap();
    let (endpoint, asked) = script_server_asked(vec![
        "```json\n{\"tool\":\"finish\",\"summary\":\"Change `shop.py:1` to three.\"}\n```",
        "```json\n{\"tool\":\"write_file\",\"path\":\"shop.py\",\"content\":\"total = 2\\n\"}\n```",
        "```json\n{\"tool\":\"finish\",\"summary\":\"The total is changed.\"}\n```",
        "```json\n{\"tool\":\"finish\",\"again\":true,\"summary\":\"`shop.py:1` says two, not three.\"}\n```",
        "```json\n{\"tool\":\"write_file\",\"path\":\"shop.py\",\"content\":\"total = 3\\n\"}\n```",
        "```json\n{\"tool\":\"finish\",\"summary\":\"It is three now.\"}\n```",
        "```json\n{\"tool\":\"finish\",\"summary\":\"As the plan says.\"}\n```",
    ]);
    let mut h = harness(with_a_place(), vec![]);
    h.state_mut().change_settings(|s| {
        s.ai.provider = "custom".into();
        s.ai.addresses.insert("custom".into(), endpoint);
    });
    h.state_mut().open_folder(dir.clone());
    settle(&mut h);
    h.state_mut().run(CommandId::AskAgent);
    settle(&mut h);
    h.get_by_label("Add an agent after").click();
    settle(&mut h);
    h.get_by_label("Advised team").click();
    settle(&mut h);
    h.get_by_label_contains("one after the other");
    h.get_by_label("Take Review away");
    h.event(Event::Text("Make the total three".into()));
    h.run();
    h.key_press(Key::Enter);
    wait_for(&mut h, "Nothing is written before you accept");
    settle(&mut h);
    let file = || std::fs::read_to_string(dir.join("shop.py")).unwrap();
    assert_eq!(file(), "total = 1\n");
    for told in [
        "Change `shop.py:1` to three.",
        "`shop.py:1` says two, not three.",
        "Asks for something to be corrected",
        "It is three now.",
        "Changes proposed: 1",
    ] {
        h.get_by_label_contains(told);
    }
    let asked: Vec<String> = asked.lock().unwrap().clone();
    let asked: Vec<_> = asked.iter().filter(|r| r.starts_with("POST")).collect();
    let of = |i: usize| asked[i];
    assert!(of(1).contains("Change `shop.py:1` to three."));
    assert!(of(4).contains("says two, not three"));
    h.get_by_label(&format!(
        "{}  Write what is accepted",
        vyron_ui::icons::CHECK
    ))
    .click_accesskit();
    until(&mut h, "the total written", |_| file() == "total = 3\n");
    // The next mission is offered the same agents, and one is taken away.
    settle(&mut h);
    let one_line = h.get_by_label("Take Review away").rect().height();
    assert!(one_line < 30.0, "{one_line}");
    h.get_by_label("Take Review away").click();
    settle(&mut h);
    assert!(h.query_by_label("Take Review away").is_none());
    h.get_by_label("Take Development away");
    drop(h);
    let _ = std::fs::remove_dir_all(dir);
}

/// A mission in a copy: packages installed and tests run beside the project,
/// that does not change by a byte before the person accepts.
#[test]
fn a_mission_in_a_copy_changes_the_project_only_once_accepted() {
    let dir = temp("agent-copy");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    let before = "pub fn add(a: i32, b: i32) -> i32 {\n    a - b\n}\n";
    std::fs::write(dir.join("src/lib.rs"), before).unwrap();
    std::fs::write(dir.join(".gitignore"), "vendor/\n").unwrap();
    // What Git ignores is not proposed.
    let git = std::process::Command::new("git")
        .args(["init", "-q"])
        .current_dir(&dir)
        .status();
    if !git.is_ok_and(|status| status.success()) {
        return;
    }
    let endpoint = script_server(vec![
        "Fix.\n```json\n{\"tool\":\"edit_file\",\"path\":\"src/lib.rs\",\"old\":\"a - b\",\"new\":\"a + b\"}\n```",
        "A note.\n```json\n{\"tool\":\"write_file\",\"path\":\"NOTES.md\",\"content\":\"Fixed.\\n\"}\n```",
        "Install.\n```json\n{\"tool\":\"run\",\"command\":\"mkdir vendor && echo one > vendor/one.txt\"}\n```",
        "Test.\n```json\n{\"tool\":\"run_tests\",\"command\":\"cd vendor && echo test adds ... ok\"}\n```",
        "```json\n{\"tool\":\"finish\",\"summary\":\"Fixed in the copy.\"}\n```",
    ]);
    let mut h = harness(with_a_place(), vec![]);
    h.state_mut().change_settings(|s| {
        s.ai.provider = "custom".into();
        s.ai.addresses.insert("custom".into(), endpoint);
        s.ai.agent_copy = true;
    });
    h.state_mut().open_folder(dir.clone());
    settle(&mut h);
    h.state_mut().open_path(dir.join("src/lib.rs"));
    settle(&mut h);
    let same = |h: &egui_kittest::Harness<'static, vyron_ui::Workbench>| {
        assert_eq!(
            std::fs::read_to_string(dir.join("src/lib.rs")).unwrap(),
            before
        );
        assert!(!dir.join("NOTES.md").exists() && !dir.join("vendor").exists());
        assert_eq!(h.state().active_document().unwrap().buffer.text(), before);
    };
    h.state_mut().run(CommandId::AskAgent);
    h.run();
    h.run();
    h.event(Event::Text("Fix add, and test it".into()));
    h.run();
    h.key_press(Key::Enter);
    for asked in [
        "mkdir vendor && echo one > vendor/one.txt",
        "cd vendor && echo test adds ... ok",
    ] {
        // Told twice: in what it does, and in what it asks.
        let start = std::time::Instant::now();
        let told = |h: &egui_kittest::Harness<'static, vyron_ui::Workbench>| {
            h.query_all_by_label_contains(asked).count()
        };
        while told(&h) < 2 {
            assert!(start.elapsed().as_secs() < 20, "{}", drawn(&h));
            h.run_steps(2);
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        settle(&mut h);
        // What it changed in the copy, that the command may run.
        h.get_by_label_contains("src/lib.rs, NOTES.md");
        same(&h);
        h.get_by_label(&format!("{}  Allow", vyron_ui::icons::CHECK))
            .click();
        h.step();
    }
    wait_for(&mut h, "Nothing is written before you accept");
    settle(&mut h);
    same(&h);
    h.get_by_label_contains("Changes proposed: 2");
    h.get_by_label_contains("Not taken from the copy: 1");
    h.get_by_label(&format!(
        "{}  Write what is accepted",
        vyron_ui::icons::CHECK
    ))
    .click_accesskit();
    h.step();
    settle(&mut h);
    let fixed = before.replace("a - b", "a + b");
    assert_eq!(
        std::fs::read_to_string(dir.join("src/lib.rs")).unwrap(),
        fixed
    );
    assert_eq!(h.state().active_document().unwrap().buffer.text(), fixed);
    assert!(dir.join("NOTES.md").exists() && !dir.join("vendor").exists());
    drop(h);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn models_are_compared_side_by_side_with_their_time_and_cost() {
    let a = script_server(vec!["**A** says: use a `HashMap`."]);
    let b = script_server(vec!["B says: a `BTreeMap` keeps the order."]);
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().change_settings(|s| {
        s.ai.provider = "custom".into();
        s.ai.addresses.insert("custom".into(), a);
        s.ai.models.insert("custom".into(), "tiny-a".into());
        s.ai.addresses.insert("lmstudio".into(), b);
        s.ai.models.insert("lmstudio".into(), "tiny-b".into());
    });
    // The question being written in the assistant comes along.
    h.key_press_modifiers(Modifiers::COMMAND, Key::L);
    h.run();
    h.run();
    h.event(Event::Text("Which map should I use?".into()));
    h.run();
    h.state_mut().run(CommandId::CompareModels);
    h.run();
    h.get_by_label("Compare models");
    assert_eq!(
        h.state().ai.tools.compare.question,
        "Which map should I use?"
    );
    // The model in use, and the one chosen for LM Studio; a third without
    // its key.
    let picks: Vec<(String, String)> = h
        .state()
        .ai
        .tools
        .compare
        .picks
        .iter()
        .map(|p| (p.provider.clone(), p.model.clone()))
        .collect();
    assert_eq!(
        picks,
        [
            ("custom".to_owned(), "tiny-a".to_owned()),
            ("lmstudio".to_owned(), "tiny-b".to_owned())
        ]
    );
    h.get_by_label_contains("Add a model").click();
    h.run();
    {
        let c = &mut h.state_mut().ai.tools.compare;
        c.picks[2].provider = "openai".into();
        c.picks[2].model = "gpt-test".into();
    }
    h.run();
    h.get_by_label_contains("Send to all").click();
    let start = std::time::Instant::now();
    while h.state().ai.tools.compare.writing() || h.state().ai.tools.compare.lanes.is_empty() {
        assert!(start.elapsed() < std::time::Duration::from_secs(10));
        h.run();
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    h.run();
    h.run();
    // Side by side: each answer, its time, its tokens, its cost.
    h.get_by_label_contains("use a");
    h.get_by_label_contains("keeps the order.");
    h.get_by_label("fastest");
    assert!(
        h.query(egui_kittest::kittest::by().label_contains("price unknown"))
            .is_some()
    );
    assert_eq!(
        h.query_all(egui_kittest::kittest::by().label_contains("in all · ≈"))
            .count(),
        2
    );
    assert!(
        h.query(egui_kittest::kittest::by().label_contains("tokens · free"))
            .is_some()
    );
    h.get_by_label_contains("OpenAI needs a key.");
    // The assistant takes the model of LM Studio.
    let uses: Vec<_> = h
        .query_all(egui_kittest::kittest::by().label_contains("Use this model"))
        .collect();
    assert_eq!(uses.len(), 2);
    uses[1].click();
    h.run();
    assert_eq!(h.state().settings().ai.provider, "lmstudio");
    assert_eq!(h.state().settings().ai.model(), "tiny-b");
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
    h.state_mut().ai.tools.shell.wish = "clean the build".into();
    h.state_mut().ai.tools.shell.job = Some(vyron_ui::ai_job::AiJob::answered(
        "```bash\n$ rm -rf build\n```\nDeletes the build folder.",
    ));
    h.run_steps(2);
    assert_eq!(h.state().ai.tools.shell.command, "rm -rf build");
    h.get_by_label_contains("Deletes files and whole folders, without a recycle bin.");
    let run = format!("{}  Run", vyron_ui::icons::PLAY);
    assert!(egui_kittest::kittest::NodeT::accesskit_node(&h.get_by_label(&run)).is_disabled());
    h.get_by_label("I understand, let me run it").click();
    h.run_steps(2);
    assert!(!egui_kittest::kittest::NodeT::accesskit_node(&h.get_by_label(&run)).is_disabled());
    h.state_mut().ai.tools.shell.command = "ls -la".into();
    h.run_steps(2);
    h.get_by_label("Nothing dangerous spotted in this command.");
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert!(!h.state().ai.tools.shell.open);
    // AI Review: each finding leads to its line.
    h.state_mut().run(CommandId::ShowAiReview);
    h.run_steps(2);
    assert_eq!(h.state().ai.tools.review.base, "HEAD");
    h.state_mut().ai.tools.review.job = Some(vyron_ui::ai_job::AiJob::answered(
        "- [high] src/auth.rs:2 — the secrets are compared with ==: use a constant-time comparison.\n- [low] the function has no test.\n\nOne serious problem.",
    ));
    h.run_steps(2);
    assert_eq!(h.state().ai.tools.review.findings.len(), 2);
    h.get_by_label("2 remarks, 1 of them serious");
    h.get_by_label("src/auth.rs:2").click();
    settle(&mut h);
    assert!(!h.state().ai.tools.review.open);
    let doc = h.state().active_document().expect("the file opened");
    assert!(doc.path.as_ref().unwrap().ends_with("src/auth.rs"));
    assert_eq!(doc.buffer.caret_position().0, 1);
    // AI Translate: the file in another language, in a new tab.
    h.state_mut().run(CommandId::ShowAiTranslate);
    h.run_steps(2);
    h.get_by_label_contains("auth.rs · Rust");
    h.state_mut().ai.tools.translate.target = 1;
    h.state_mut().ai.tools.translate.job = Some(vyron_ui::ai_job::AiJob::answered(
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
    h.state_mut().ai.tools.commit = Some(vyron_ui::ai_job::AiJob::answered(
        "Commit message:\n```\nfix: compare secrets in constant time\n```",
    ));
    h.run_steps(2);
    assert!(h.state().ai.tools.commit.is_none());
    assert_eq!(
        h.state().commit_message_draft(),
        "fix: compare secrets in constant time"
    );
    let _ = std::fs::remove_dir_all(&dir);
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
fn the_tools_of_the_project_tell_the_assistant_about_the_file_in_view() {
    let (endpoint, seen) = model_server("Noted.");
    let dir = temp("at-facts");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    let cart = dir.join("src/cart.rs");
    let git = |args: &[&str]| {
        let ok = std::process::Command::new("git")
            .args(args)
            .current_dir(&dir)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_AUTHOR_NAME", "Nora Petit")
            .env("GIT_AUTHOR_EMAIL", "nora@example.com")
            .env("GIT_COMMITTER_NAME", "Nora Petit")
            .env("GIT_COMMITTER_EMAIL", "nora@example.com")
            .output()
            .unwrap()
            .status
            .success();
        assert!(ok, "git {args:?}");
    };
    git(&["init", "-q"]);
    for (text, message) in [
        ("pub fn total() -> u32 { 3 }\n", "Le panier"),
        (
            "pub fn total() -> u32 { 4 }\n",
            "Le total compte les remises",
        ),
    ] {
        std::fs::write(&cart, text).unwrap();
        git(&["add", "."]);
        git(&["-c", "commit.gpgsign=false", "commit", "-q", "-m", message]);
    }
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().change_settings(|s| {
        s.ai.provider = "custom".into();
        s.ai.addresses.insert("custom".into(), endpoint);
    });
    h.state_mut().open_folder(dir.clone());
    settle(&mut h);
    h.state_mut().open_path(cart);
    settle(&mut h);
    h.key_press_modifiers(Modifiers::COMMAND, Key::L);
    h.run();
    h.run();
    h.event(Event::Text(
        "Is it safe to change? @hotspots @experts @historique".into(),
    ));
    h.run();
    h.key_press(Key::Enter);
    let start = std::time::Instant::now();
    while start.elapsed() < std::time::Duration::from_secs(20) {
        // A few frames at a time: a spinner turns until the answer is there.
        h.run_steps(2);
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
    // Each tool, about the file in view.
    assert!(chat.contains("@hotspots · src/cart.rs"), "{chat}");
    assert!(
        chat.contains("src/cart.rs is hot spot 1 of 1: 2 commits"),
        "{chat}"
    );
    assert!(chat.contains("Who knows src/cart.rs:"), "{chat}");
    assert!(chat.contains("- Nora Petit (last commit"), "{chat}");
    assert!(chat.contains("Mostly one person knows it"), "{chat}");
    assert!(chat.contains("The last commits of src/cart.rs"), "{chat}");
    assert!(
        chat.contains("Nora Petit — Le total compte les remises"),
        "{chat}"
    );
    // What was named is shown with the question.
    assert!(
        h.query(egui_kittest::kittest::by().label_contains("@experts · src/cart.rs"))
            .is_some()
    );
}

/// A shop on the disk, open: its prices, who may come in, a secret in the
/// code and a private file.
fn a_shop(
    name: &str,
) -> (
    egui_kittest::Harness<'static, vyron_ui::Workbench>,
    std::path::PathBuf,
) {
    let dir = temp(name);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("src/cart.rs"),
        "pub struct Cart {\n    items: Vec<Item>,\n}\n\nimpl Cart {\n    pub fn total(&self) -> u32 {\n        self.items.iter().map(|i| i.cents).sum()\n    }\n}\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("src/auth.rs"),
        "// The door.\n\npub fn login(name: &str) -> bool {\n    !name.is_empty()\n}\n",
    )
    .unwrap();
    let token = format!("ghp_{}", "Q7w8E9r0T1".repeat(4));
    std::fs::write(
        dir.join("src/config.rs"),
        format!("pub const TOKEN: &str = \"{token}\";\n"),
    )
    .unwrap();
    std::fs::write(dir.join(".env"), "PASSWORD=Zq8vRt2pLx91\n").unwrap();
    std::fs::write(dir.join(".env.yaml"), "password: Zq8vRt2pLx91\n").unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.run();
    (h, dir)
}

/// The button that searches, as it is named.
fn search_button() -> String {
    let icon = vyron_panel::icons::SEARCH;
    format!("{icon}  {}", Locale::En.strings().bm_search)
}

/// Until the search by meaning ended.
fn searched(h: &mut egui_kittest::Harness<'static, vyron_ui::Workbench>) {
    let start = std::time::Instant::now();
    h.step();
    while h.state().understand.meaning.searching() {
        assert!(start.elapsed() < std::time::Duration::from_secs(10));
        h.step();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    h.run();
}

#[test]
fn a_question_in_plain_words_opens_the_code_that_answers_it() {
    let (endpoint, seen) = embeddings_server();
    let (mut h, dir) = a_shop("meaning");
    h.state_mut().change_settings(|s| {
        s.ai.addresses.insert("custom".into(), endpoint);
    });
    let s = Locale::En.strings();
    h.state_mut().run(CommandId::SearchByMeaning);
    h.run();
    // No model yet: what it needs, on this computer first.
    h.get_by_label(s.bm_setup);
    h.get_by_label("ollama pull embeddinggemma");
    {
        let setup = h.state_mut().understand.meaning.setup.as_mut().unwrap();
        assert_eq!(setup.provider, "ollama");
        setup.provider = "custom".into();
        setup.model.clear();
    }
    h.run();
    // The provider tells its models: those of embeddings are offered.
    h.get_by_label(s.bm_list).click();
    let start = std::time::Instant::now();
    while h.query_by_label("tiny-embed").is_none() {
        assert!(start.elapsed() < std::time::Duration::from_secs(10));
        h.step();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(h.query_by_label("tiny-chat").is_none());
    h.get_by_label("tiny-embed").click();
    h.run();
    h.get_by_label_contains(s.bm_use).click();
    h.run();
    let ai = &h.state().settings().ai;
    assert_eq!(
        (ai.embeddings_provider.as_str(), ai.embeddings.as_str()),
        ("custom", "tiny-embed")
    );
    assert_ne!(ai.provider, "custom", "the assistant keeps its own");
    // A server on this computer may pass the code on: its address is said.
    h.get_by_label_contains("/v1): the code searched is sent there");
    // Nothing went anywhere before a question.
    assert!(seen.lock().unwrap().is_empty());

    h.run();
    h.event(Event::Text("how is the price computed?".into()));
    h.run();
    h.key_press(Key::Enter);
    searched(&mut h);
    // The keyboard is still in the question, for another one.
    h.event(Event::Text("?".into()));
    h.run();
    let asked = "how is the price computed??";
    assert_eq!(h.state().understand.meaning.question, asked);
    let answer = h.state().understand.meaning.answer.clone().unwrap();
    assert_eq!(answer.searched, 3, "the .env files are left out");
    assert_eq!(answer.hits[0].path, "src/cart.rs");
    assert_eq!(answer.hits[0].names, ["struct Cart", "fn total"]);
    let sent = seen.lock().unwrap().concat().join("\n");
    assert!(!sent.contains("Zq8vRt2pLx91"), "a private file was sent");
    assert!(!sent.contains("ghp_"), "a secret was sent");
    assert!(sent.contains("TOKEN: &str = \"••••\""));

    // A second question sends itself only.
    let before = seen.lock().unwrap().len();
    h.state_mut().understand.meaning.question = "who may come in?".into();
    h.run();
    h.get_by_label(&search_button()).click();
    searched(&mut h);
    assert_eq!(
        seen.lock().unwrap()[before..],
        [vec!["who may come in?".to_owned()]]
    );
    // One click opens the code, on its definition.
    h.get_by_label_contains("src/auth.rs, lines 1 to 5").click();
    h.run();
    settle(&mut h);
    h.run();
    assert!(!h.state().understand.meaning.open);
    let doc = h.state().active_document().unwrap();
    assert_eq!(doc.title(), "auth.rs");
    assert_eq!(doc.buffer.position_of(doc.buffer.selection().head), (2, 0));

    // What is not saved yet is searched as it is in the editor.
    h.event(Event::Text("// The price of the ticket.\n".into()));
    h.run();
    h.state_mut().run(CommandId::SearchByMeaning);
    h.run();
    assert!(h.state().understand.meaning.answer.is_some(), "still there");
    h.state_mut().understand.meaning.under = "./src/auth.rs".into();
    h.run();
    h.get_by_label(&search_button()).click();
    searched(&mut h);
    let sent = seen.lock().unwrap().concat().join("\n");
    assert!(sent.contains("// The price of the ticket."));
    let answer = h.state().understand.meaning.answer.clone().unwrap();
    assert_eq!(answer.searched, 1, "that file only");
    h.get_by_label(&fill(s.bm_found_one, &[&"who may come in?"]));

    // The code moved since: a click still opens it where it is now.
    let above = "// New.\n".repeat(30);
    h.state_mut().understand.meaning.close();
    let doc = h.state_mut().active_document_mut().unwrap();
    doc.buffer.set_caret(0, false);
    doc.buffer.insert(&above);
    h.run();
    h.state_mut().run(CommandId::SearchByMeaning);
    h.run();
    h.get_by_label_contains("src/auth.rs, lines 1 to ").click();
    h.run();
    settle(&mut h);
    h.run();
    let doc = h.state().active_document().unwrap();
    let (line, _) = doc.buffer.position_of(doc.buffer.selection().head);
    let text = doc.buffer.text();
    let there = text.lines().nth(line).unwrap_or_default();
    assert!(line == 30 && there == "// The door.", "{line}: {there}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_search_by_meaning_says_where_the_code_goes_and_what_is_missing() {
    let (mut h, dir) = a_shop("meaning-remote");
    let s = Locale::En.strings();
    h.state_mut().change_settings(|s| {
        s.ai.embeddings_provider = "custom".into();
        s.ai.embeddings = "far-embed".into();
        let there = "https://models.example.com/v1";
        s.ai.addresses.insert("custom".into(), there.into());
    });
    h.state_mut().run(CommandId::SearchByMeaning);
    h.run();
    h.get_by_label_contains("https://models.example.com/v1): the code searched is sent there");
    // A provider that wants a key, without one: asked before anything goes.
    h.state_mut()
        .change_settings(|s| s.ai.embeddings_provider = "mistral".into());
    if std::env::var("MISTRAL_API_KEY").is_err() {
        h.state_mut().understand.meaning.question = "where?".into();
        h.run();
        h.get_by_label(&search_button()).click();
        h.run();
        assert!(!h.state().understand.meaning.searching());
        h.get_by_label(s.l_ai_key);
        assert!(h.query_by_label(s.bm_list).is_none());
        // Escape leaves the choice, not the window.
        h.key_press(Key::Escape);
        h.run();
        assert!(h.state().understand.meaning.open);
        assert!(h.state().understand.meaning.setup.is_none());
    }
    // One that cannot be reached: why, in the window.
    let closed = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        format!("http://{}/v1", l.local_addr().unwrap())
    };
    h.state_mut().change_settings(|s| {
        s.ai.embeddings_provider = "custom".into();
        s.ai.addresses.insert("custom".into(), closed);
    });
    h.state_mut().understand.meaning.question = "where?".into();
    h.run();
    h.get_by_label(&search_button()).click();
    searched(&mut h);
    let error = h.state().understand.meaning.error.clone().unwrap();
    assert!(!error.contains("the model of embeddings failed"), "{error}");
    // In the words of the person.
    h.get_by_label_contains(&s.plain(&error));
    // Another model is one click away; closing leaves nothing running.
    h.get_by_label_contains(s.bm_change).click();
    h.run();
    h.get_by_label(s.bm_setup);
    // The keyboard writes its name, not in the file behind.
    h.event(Event::Text("2".into()));
    h.run();
    let model = |h: &egui_kittest::Harness<'static, vyron_ui::Workbench>| {
        let setup = h.state().understand.meaning.setup.as_ref();
        setup.map(|s| s.model.clone())
    };
    assert_eq!(model(&h).as_deref(), Some("far-embed2"));
    // A server that may want a key has a place for it.
    h.get_by_label(s.l_ai_key);
    // A key typed and not added goes with the model chosen.
    let (keyed, seen) = model_server("");
    h.state_mut().change_settings(|s| {
        s.ai.addresses.insert("custom".into(), keyed);
    });
    let setup = &mut h.state_mut().understand.meaning.setup;
    setup.as_mut().unwrap().key = "typed-key".into();
    h.run();
    h.get_by_label_contains(s.bm_use).click();
    h.run();
    assert_eq!(model(&h), None);
    h.get_by_label(&search_button()).click();
    h.run_steps(2);
    searched(&mut h);
    assert!(seen.lock().unwrap().join("\n").contains("Bearer typed-key"));
    h.state_mut()
        .change_settings(|s| s.ai.embeddings = "far-embed".into());
    h.run();
    h.get_by_label_contains(s.bm_change).click();
    h.run();
    // Left as it was, then used no more.
    h.get_by_label(s.cancel).click();
    h.run();
    assert_eq!(model(&h), None);
    assert_eq!(h.state().settings().ai.embeddings, "far-embed");
    h.get_by_label_contains(s.bm_change).click();
    h.run();
    h.get_by_label(s.bm_none).click();
    h.run();
    assert_eq!(h.state().settings().ai.embeddings, "");
    // Ollama on another computer does not keep the code on this one.
    h.get_by_label_contains("Ollama: your code stays on this computer");
    h.get_by_label("ollama pull embeddinggemma");
    // Nor do the models of its cloud.
    let name = |h: &mut egui_kittest::Harness<'static, vyron_ui::Workbench>, model: &str| {
        let setup = &mut h.state_mut().understand.meaning.setup;
        setup.as_mut().unwrap().model = model.into();
        h.run();
    };
    name(&mut h, "gpt-oss:120b-cloud");
    h.get_by_label_contains("(https://ollama.com): the code searched is sent there");
    name(&mut h, "embeddinggemma");
    h.state_mut().change_settings(|s| {
        let there = "http://gpu.example.com:11434";
        s.ai.addresses.insert("ollama".into(), there.into());
    });
    h.run();
    h.get_by_label_contains("http://gpu.example.com:11434): the code searched is sent there");
    assert!(h.query_by_label("ollama pull embeddinggemma").is_none());
    // Without a model, there is nothing to go back to: Escape closes.
    h.key_press(Key::Escape);
    h.run();
    assert!(!h.state().understand.meaning.open);
    let _ = std::fs::remove_dir_all(dir);
}

/// What the model is sent when the person asks something, the file open:
/// the assistant, or its agent.
fn sent_with(file: &str, ask: CommandId, question: &str) -> String {
    let (endpoint, seen) = model_server("Done.");
    let (mut h, dir) = a_shop("open-secrets");
    h.state_mut().change_settings(|s| {
        s.ai.provider = "custom".into();
        s.ai.addresses.insert("custom".into(), endpoint);
    });
    h.state_mut().open_path(dir.join(file));
    settle(&mut h);
    h.state_mut().run(CommandId::SelectAll);
    h.state_mut().run(ask);
    h.run_steps(3);
    h.event(Event::Text(question.into()));
    h.run_steps(2);
    h.key_press(Key::Enter);
    let start = std::time::Instant::now();
    loop {
        h.step();
        let sent = seen.lock().unwrap().join("\n");
        if sent.contains(question) {
            let _ = std::fs::remove_dir_all(dir);
            return sent;
        }
        assert!(start.elapsed() < std::time::Duration::from_secs(10));
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

#[test]
fn a_question_and_a_task_send_no_secret_of_the_file_open() {
    for ask in [CommandId::AskAssistant, CommandId::AskAgent] {
        let sent = sent_with("src/config.rs", ask, "What is it?");
        assert!(sent.contains("TOKEN: &str = "), "{sent}");
        assert!(!sent.contains("ghp_"), "{sent}");
    }
    // The agent asks before it reads a private file, open or not.
    // Nor what is selected in it, named or not.
    for question in ["What is it?", "Explain @selection now"] {
        let sent = sent_with(".env", CommandId::AskAgent, question);
        assert!(sent.contains("Open in the editor: .env"), "{sent}");
        assert!(sent.contains("It is a private file"), "{sent}");
        assert!(!sent.contains("Zq8vRt2pLx91"), "{sent}");
    }
}

#[test]
fn a_question_after_a_task_sends_no_secret_of_it() {
    let (endpoint, seen) = model_server("Done.");
    let (mut h, dir) = a_shop("after-a-task");
    let t = Locale::En.strings();
    h.state_mut().change_settings(|s| {
        s.ai.provider = "custom".into();
        s.ai.addresses.insert("custom".into(), endpoint);
    });
    h.state_mut().open_path(dir.join(".env"));
    settle(&mut h);
    let until =
        |h: &mut egui_kittest::Harness<'static, vyron_ui::Workbench>,
         done: &dyn Fn(&egui_kittest::Harness<'static, vyron_ui::Workbench>) -> bool| {
            let start = std::time::Instant::now();
            while !done(h) {
                assert!(start.elapsed() < std::time::Duration::from_secs(10));
                h.step();
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        };
    let asked = |what: &str| seen.lock().unwrap().iter().any(|r| r.contains(what));
    h.state_mut().run(CommandId::AskAgent);
    h.run_steps(3);
    h.event(Event::Text("Fix the login".into()));
    h.run_steps(2);
    h.key_press(Key::Enter);
    until(&mut h, &|_| asked("Fix the login"));
    // Stopped, then a plain question, on another file.
    let stop = egui_kittest::kittest::by().label_contains(t.ai_stop);
    if let Some(button) = h.query(stop) {
        button.click();
    }
    h.run_steps(3);
    h.state_mut().open_path(dir.join("src/auth.rs"));
    settle(&mut h);
    h.get_by_label(&format!("{}  {}", vyron_panel::icons::ROCKET, t.agent))
        .click();
    h.run_steps(3);
    h.event(Event::Text("And what is a door".into()));
    h.run_steps(2);
    h.key_press(Key::Enter);
    until(&mut h, &|_| asked("And what is a door"));
    let all = seen.lock().unwrap().join("\n");
    assert!(all.contains("The door."), "{all}");
    assert!(!all.contains("Zq8vRt2pLx91"), "{all}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_name_of_a_provider_leaves_room_for_the_buttons_next_to_it() {
    for locale in [Locale::En, Locale::Fr, Locale::Es] {
        let t = locale.strings();
        let mut h = harness(Options::default(), vec![]);
        h.set_size(egui::vec2(760.0, 640.0));
        h.state_mut().change_settings(|s| {
            s.ai.provider = "custom".into();
            s.appearance.locale = Some(locale);
        });
        h.key_press_modifiers(Modifiers::COMMAND, Key::L);
        h.run();
        h.run();
        let first = h.get_by_label(t.ai_refresh).rect();
        // The one of the panel: the status bar and the page of welcome
        // name it too.
        let name = h
            .query_all_by_label_contains(t.ai_custom)
            .find(|n| n.rect().y_range().contains(first.center().y))
            .unwrap();
        let place = name.rect();
        assert!(place.right() <= first.left(), "{place:?} {first:?}");
        // It still opens its menu.
        name.click();
        let named = h.query_all_by_label_contains("Ollama").count();
        h.run();
        assert!(h.query_all_by_label_contains("Ollama").count() > named);
    }
}
