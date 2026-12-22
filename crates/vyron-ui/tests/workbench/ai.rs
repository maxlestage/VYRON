//! The assistant, the agent, the models and their keys.

use crate::common::*;
use egui::{Event, Key, Modifiers};
use egui_kittest::kittest::Queryable;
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
    h.run();
    h.run();
    assert_eq!(
        std::fs::read_to_string(dir.join("src/lib.rs")).unwrap(),
        before
    );
    assert_eq!(h.state().active_document().unwrap().buffer.text(), before);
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
    h.event(Event::Text("add is wrong".into()));
    h.run();
    h.key_press(Key::Enter);
    wait_for(&mut h, "The agent wants to run this command");
    h.get_by_label("sh check.sh");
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
    h.event(Event::Text("Set up a build script".into()));
    h.run();
    h.key_press(Key::Enter);
    wait_for(&mut h, "The agent wants to change a file that runs code");
    h.get_by_label("build.rs");
    // The note, which runs nothing, was written without asking.
    assert!(dir.join("NOTES.md").exists());
    assert!(!dir.join("build.rs").exists());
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
    h.run();
    h.run();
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
    h.run();
    h.run();
    assert_eq!(
        std::fs::read_to_string(dir.join("src/lib.rs")).unwrap(),
        before
    );
    assert!(!dir.join("NOTES.md").exists());
    assert_eq!(h.state().active_document().unwrap().buffer.text(), before);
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
