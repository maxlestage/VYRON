//! The terminal and the tasks of the project.

use crate::common::*;
use egui::{Event, Key, Modifiers, Role};
use egui_kittest::kittest::Queryable;
use vyron_core::{CommandId, Language};
use vyron_panel::tool::Tool;
use vyron_settings::Paths;
use vyron_ui::{Options, Workbench};

/// No server offers it in Python: VYRON does, without one.
#[test]
fn a_program_and_a_test_of_python_run_from_their_line() {
    let dir = temp("run-python");
    let file = dir.join("test_cart.py");
    std::fs::write(
        &file,
        "def test_total():\n    pass\n\n\nif __name__ == \"__main__\":\n    test_total()\n",
    )
    .unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().open_path(file);
    settle(&mut h);
    let start = std::time::Instant::now();
    while h.query_by_label("Run the test").is_none() {
        assert!(start.elapsed().as_secs() < 20, "no lens");
        wait(&mut h, 20);
    }
    h.get_by_label("Run");
    h.get_by_label("Run the test").click();
    h.run();
    settle(&mut h);
    let title = "test_total (test_cart.py)".to_owned();
    assert_eq!(h.state().terminals().0, [title]);
}

/// Those of the languages that Test Radar reads the reports of: in a
/// terminal from their line, or in Test Radar from the caret.
#[test]
fn a_test_of_java_runs_from_its_line_and_from_the_caret() {
    let dir = temp("run-java");
    let write = |name: &str, text: &str| {
        let file = dir.join(name);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, text).unwrap();
        file
    };
    write("build.gradle", "");
    write(
        "report.xml",
        "<testsuite><testcase name=\"adds()\" classname=\"shop.CartTest\"/></testsuite>\n",
    );
    // It says what it was asked, and tells of a test.
    write(
        "gradlew",
        "echo \"$@\" > asked\nmkdir -p build/test-results/test\n\
         cat report.xml > build/test-results/test/a.xml\n",
    );
    write(
        "gradlew.bat",
        "@echo %*> asked\r\n@mkdir build\\test-results\\test\r\n\
         @type report.xml > build\\test-results\\test\\a.xml\r\n",
    );
    let file = write(
        "src/test/java/shop/CartTest.java",
        "package shop;\n\nclass CartTest {\n    @Test\n    void adds() {\n        total();\n    }\n}\n",
    );
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().open_path(file.clone());
    settle(&mut h);
    let start = std::time::Instant::now();
    while h.query_by_label("Run the test").is_none() {
        assert!(start.elapsed().as_secs() < 20, "no lens");
        wait(&mut h, 20);
    }
    // Nothing is a test on the first line.
    h.state_mut().run(CommandId::RunTestAtCaret);
    settle(&mut h);
    assert!(!h.state().understand.test_radar.open);
    h.get_by_label_contains("No test at this line");
    // From the body of the test, saved first.
    let text = std::fs::read_to_string(&file).unwrap();
    let at = text.find("        total();").unwrap();
    let doc = h.state_mut().active_document_mut().unwrap();
    doc.buffer.set_caret(at, false);
    settle(&mut h);
    h.event(Event::Text(" ".into()));
    settle(&mut h);
    h.state_mut().run(CommandId::RunTestAtCaret);
    let start = std::time::Instant::now();
    while h.state().understand.test_radar.stats.is_empty() {
        assert!(start.elapsed().as_secs() < 60, "no test ran");
        wait(&mut h, 20);
    }
    let asked = std::fs::read_to_string(dir.join("asked")).unwrap();
    assert_eq!(
        asked.trim(),
        "cleanTest test --tests shop.CartTest.adds --continue"
    );
    let saved = std::fs::read_to_string(&file).unwrap();
    assert!(saved.contains("\n         total();"), "{saved}");
    h.get_by_label_contains("Run this test alone");
    h.key_press(Key::Escape);
    settle(&mut h);
    // The word at the end of the line runs it where one sees it.
    h.get_by_label("Run the test").click();
    h.run();
    settle(&mut h);
    let title = "adds (src/test/java/shop/CartTest.java)".to_owned();
    assert_eq!(h.state().terminals().0, [title]);
}

/// Their servers offer it; without one, VYRON does.
#[test]
fn a_program_and_a_test_of_rust_and_rythme_run_without_their_server() {
    let dir = temp("run-no-server");
    let write = |name: &str, text: &str| {
        let file = dir.join(name);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, text).unwrap();
        file
    };
    write("Cargo.toml", "[package]\nname = \"shop\"\n");
    let rust = write(
        "src/main.rs",
        "fn main() {}\n\n#[test]\nfn total() {\n    assert_eq!(1, 1);\n}\n",
    );
    let rythme = write(
        "cart.ry",
        "fn total(cart) = sum(cart)\n\ntest \"the total\" = assert_eq(total([1 2]) 3)\n",
    );
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    for language in [Language::Rust, Language::Rythme] {
        h.state_mut().use_no_language_server(language);
    }
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    let mut titles = Vec::new();
    for (file, title) in [
        (rust, "total (src/main.rs)"),
        (rythme, "the total (cart.ry)"),
    ] {
        h.state_mut().open_path(file);
        settle(&mut h);
        let start = std::time::Instant::now();
        while h.query_by_label("Run the test").is_none() {
            assert!(start.elapsed().as_secs() < 20, "no lens");
            wait(&mut h, 20);
        }
        h.get_by_label("Run the test").click();
        h.run();
        settle(&mut h);
        titles.push(title.to_owned());
        assert_eq!(h.state().terminals().0, titles);
        h.state_mut().run(CommandId::CloseTab);
        settle(&mut h);
    }
}

/// A script that says what runs it does so from its first line, known by
/// that line alone when its name says nothing; one that needs a program that
/// is not there says so, and nothing is typed.
#[test]
fn a_script_runs_from_its_first_line() {
    let dir = temp("run-script");
    std::fs::create_dir_all(dir.join("scripts")).unwrap();
    let script = dir.join("scripts/hello");
    std::fs::write(&script, "#!/bin/sh\necho \"Nora\"\n").unwrap();
    let other = dir.join("other.sh");
    std::fs::write(&other, "#!/usr/bin/env mksh\necho \"Nora\"\n").unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().use_no_language_server(Language::Shell);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    let needs = |h: &egui_kittest::Harness<'static, vyron_ui::Workbench>| {
        let said = h.state().message().map(|m| m.text.clone());
        said.filter(|text| text.contains("is not on this computer"))
    };
    for (file, program, title) in [(script, "sh", "scripts/hello"), (other, "mksh", "other.sh")] {
        let before = h.state().terminals().0;
        h.state_mut().open_path(file);
        settle(&mut h);
        assert_eq!(
            h.state().active_document().unwrap().language,
            Language::Shell
        );
        let start = std::time::Instant::now();
        while h.query_by_label("Run").is_none() {
            assert!(start.elapsed().as_secs() < 20, "no lens");
            wait(&mut h, 20);
        }
        h.get_by_label("Run").click();
        h.run();
        settle(&mut h);
        if vyron_core::script::place(program).is_some() {
            assert_eq!(h.state().terminals().0.last().unwrap(), title);
        } else {
            let said = needs(&h).expect("why nothing runs");
            assert!(said.contains(program), "{said}");
            assert_eq!(h.state().terminals().0, before);
        }
        h.state_mut().run(CommandId::CloseTab);
        settle(&mut h);
    }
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

/// The projects inside the folder are built from their own folder; with more
/// than one, the file being written says which.
#[test]
fn a_project_inside_the_folder_is_built_in_its_folder() {
    let dir = temp("task-inside");
    for name in ["api", "tool"] {
        std::fs::create_dir_all(dir.join(name).join("src")).unwrap();
        let manifest = format!("[package]\nname = \"inside-{name}\"\nedition = \"2024\"\n");
        std::fs::write(dir.join(name).join("Cargo.toml"), manifest).unwrap();
        std::fs::write(dir.join(name).join("src/main.rs"), "fn main() {}\n").unwrap();
    }
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    // It does not choose by itself: the list says the place of each.
    h.state_mut().run(CommandId::RunBuildTask);
    h.run();
    let said = h.state().message().map(|m| m.text.clone()).unwrap();
    assert!(said.contains("Several projects"), "{said}");
    assert!(h.state().palette_is_open());
    assert!(h.state().terminals().0.is_empty());
    h.key_press(Key::Escape);
    h.run();

    h.state_mut().open_path(dir.join("tool/src/main.rs"));
    settle(&mut h);
    h.state_mut().run(CommandId::RunBuildTask);
    settle(&mut h);
    let title = "cargo: build (tool)".to_owned();
    assert_eq!(h.state().terminals(), (vec![title], 0));
    // Cargo writes what it chose beside the manifest it builds.
    until(&mut h, "the build", |_| {
        dir.join("tool/Cargo.lock").is_file()
    });
    assert!(!dir.join("Cargo.lock").exists());
    assert!(!dir.join("api/Cargo.lock").exists());
    drop(h);
    std::fs::remove_dir_all(&dir).ok();
}

/// A build started in a terminal is read by Build Center, where its error leads
/// to its line; another VYRON finds it again, and what changed since.
#[test]
fn the_errors_of_a_build_lead_to_their_lines_and_are_kept() {
    let dir = project();
    std::fs::create_dir_all(dir.join(".vyron")).unwrap();
    let show = if cfg!(windows) { "type" } else { "cat" };
    std::fs::write(
        dir.join(".vyron/tasks.toml"),
        format!(
            "[[task]]\nname = \"all\"\ncommand = \"{show} said.txt; exit 3\"\ngroup = \"build\"\n"
        ),
    )
    .unwrap();
    std::fs::write(dir.join("till.c"), "int one;\nint two;\n").unwrap();
    std::fs::write(dir.join("said.txt"), "till.c:2:5: error: 'two' is wrong\n").unwrap();
    let data = temp("builds-kept");
    let shell = if cfg!(windows) {
        "powershell"
    } else {
        "/bin/sh"
    };
    let settings = format!("[terminal]\nshell = \"{shell}\"\n");
    std::fs::write(data.join("settings.toml"), settings).unwrap();
    let opened = || {
        let options = Options {
            paths: Some(Paths::under(&data, &data)),
            ..Options::default()
        };
        let mut h = harness(options, vec![Some(dir.clone())]);
        h.state_mut().run(CommandId::OpenFolder);
        settle(&mut h);
        h
    };
    let mut h = opened();
    h.state_mut().run(CommandId::RunBuildTask);
    let failed = |wb: &Workbench| {
        let said = wb.message().map(|m| m.text.as_str());
        said == Some("Failed: all · errors: 1, in Build Center")
    };
    until(&mut h, "the build is read", failed);
    drop(h);

    let mut h = opened();
    h.state_mut().run(CommandId::ShowBuildCenter);
    wait_for(&mut h, "Errors (1)");
    h.get_by_label("Error till.c:2:5 'two' is wrong");
    std::fs::write(dir.join("said.txt"), "till.c:1:5: error: 'one' is wrong\n").unwrap();
    Tool::close(&mut h.state_mut().understand.build_center);
    h.state_mut().run(CommandId::RunBuildTask);
    until(&mut h, "the build is read", failed);
    h.state_mut().run(CommandId::ShowBuildCenter);
    wait_for(&mut h, "Errors no longer there: 1");
    let row = "Error till.c:1:5 'one' is wrong";
    settle(&mut h);
    h.get_by_label(row).click();
    settle(&mut h);
    let doc = h.state().active_document().unwrap();
    assert!(
        doc.path
            .as_ref()
            .is_some_and(|path| path.ends_with("till.c"))
    );
    assert_eq!(doc.buffer.caret_position(), (0, 4));
    drop(h);
    std::fs::remove_dir_all(&dir).ok();
    std::fs::remove_dir_all(&data).ok();
}

/// Two tasks started in the same image both run, the one out of sight too; each
/// tab says how its own ended, and the explorer shows what they wrote.
#[test]
fn a_task_says_how_it_ended() {
    let dir = project();
    std::fs::create_dir_all(dir.join(".vyron")).unwrap();
    std::fs::write(
        dir.join(".vyron/tasks.toml"),
        "[[task]]\nname = \"pack\"\ncommand = \"echo done > packed.txt\"\ngroup = \"build\"\n\n\
         [[task]]\nname = \"check\"\ncommand = \"exit 4\"\ngroup = \"test\"\n",
    )
    .unwrap();
    let data = temp("task-ends");
    let paths = {
        // One that can tell on every system; that of the person may not.
        let shell = if cfg!(windows) {
            "powershell"
        } else {
            "/bin/sh"
        };
        std::fs::write(
            data.join("settings.toml"),
            format!("[terminal]\nshell = \"{shell}\"\n"),
        )
        .unwrap();
        Paths::under(&data, &data)
    };
    let options = Options {
        paths: Some(paths),
        ..Options::default()
    };
    let mut h = harness(options, vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().run(CommandId::RunBuildTask);
    h.state_mut().run(CommandId::RunTestTask);
    let names = vec!["pack".to_owned(), "check".to_owned()];
    assert_eq!(h.state().terminals(), (names.clone(), 1));
    wait_for(&mut h, "Failed (code 4) after");
    wait_for(&mut h, "Succeeded");
    assert!(dir.join("packed.txt").is_file());
    wait_for(&mut h, "packed.txt");
    // The journal has the end of each, with its start.
    let mut lines = String::new();
    for file in std::fs::read_dir(data.join("journal")).unwrap() {
        lines += &std::fs::read_to_string(file.unwrap().path()).unwrap();
    }
    assert_eq!(lines.matches(r#""kind":"task""#).count(), 2, "{lines}");
    for end in [r#""how":"succeeded""#, r#""how":"failed","code":4"#] {
        let line = lines.lines().find(|line| line.contains(end));
        let line = line.unwrap_or_else(|| panic!("{end}: {lines}"));
        let run = &line[line.find(r#""run":""#).unwrap()..][..39];
        assert_eq!(lines.matches(run).count(), 2, "{lines}");
    }
    // Nothing hears the keys there any more: they are the window's again.
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::E);
    h.run_steps(3);
    assert!(Tool::is_open(&h.state().understand.observatory));
    Tool::close(&mut h.state_mut().understand.observatory);
    h.run_steps(3);
    // `Enter` opens a shell there; the command does not run again.
    std::fs::remove_file(dir.join("packed.txt")).unwrap();
    h.state_mut().run(CommandId::RunBuildTask);
    wait_for(&mut h, "Succeeded in");
    std::fs::remove_file(dir.join("packed.txt")).unwrap();
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert!(h.query_by_label_contains("Succeeded").is_none());
    assert_eq!(h.state().terminals(), (names, 0));
    wait(&mut h, 300);
    assert!(!dir.join("packed.txt").exists());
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
    // Sixty lines, each with a mark found nowhere else: not in the line
    // typed, nor in whatever the shell of the machine prints (its prompt
    // may hold numbers).
    h.event(Event::Text("printf 'vyron-%s\\n' $(seq 1 60)".into()));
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
    h.event(Event::Text("vyron-17".into()));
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
fn the_tabs_of_the_bottom_panel_leave_their_room_to_the_buttons() {
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().change_settings(|s| {
        s.layout.bottom_panel = true;
        s.layout.right_sidebar = true;
    });
    let mut names = [0, 0];
    for width in (1000..=1600).step_by(50) {
        h.set_size(egui::vec2(width as f32, 800.0));
        settle(&mut h);
        for (view, last) in [("Terminal", 0), ("Output", 1)] {
            h.get_by_role_and_label(Role::Tab, view).click();
            h.run_steps(6);
            let tab = h.get_by_role_and_label(Role::Tab, "HTTP").rect();
            // Beside its name or not, the tab ends before any button.
            for button in h.query_all_by_role(Role::Button) {
                let rect = button.rect();
                // Not the welcome page, cut by the panel.
                if rect.height() > 40.0 {
                    continue;
                }
                assert!(
                    !tab.shrink(1.0).intersects(rect),
                    "{view}, {width}: {rect:?}"
                );
            }
            names[last] += usize::from(tab.width() > 40.0);
        }
    }
    // The names are there as soon as they have the room.
    assert!(names[0] > 2 && names[1] > names[0], "{names:?}");
}

/// Two shells and their buttons used to cover the last views: nothing opened
/// the debugger or the output any more. Their names share what is left, and
/// those without room are under the button of the others.
#[test]
fn several_terminals_do_not_cover_the_other_views() {
    let dir = temp("many-terminals");
    std::fs::create_dir_all(dir.join(".vyron")).unwrap();
    let names = [
        "Mmmmm the whole shop",
        "Wwwwww of the counter",
        "Check it",
        "Paint",
    ];
    let tasks = names.map(|name| format!("[[task]]\nname = \"{name}\"\ncommand = \"exit 3\"\n"));
    std::fs::write(dir.join(".vyron/tasks.toml"), tasks.concat()).unwrap();
    let mut h = harness(Options::default(), vec![Some(dir)]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().change_settings(|s| {
        s.layout.bottom_panel = true;
        s.layout.right_sidebar = true;
    });
    h.state_mut().run(CommandId::NewFile);
    let shown = |h: &crate::kept::Window| {
        let last = h.get_by_role_and_label(Role::Tab, "HTTP").rect();
        let tabs = h.query_all_by_label_contains("\u{ea85}").map(|n| n.rect());
        // Not the icon of the view, nor what is not in the head.
        let line = last.center().y;
        let tabs = tabs.filter(|r| (r.center().y - line).abs() < 6.0 && r.left() > last.left());
        let tabs: Vec<_> = tabs.collect();
        for tab in &tabs {
            assert!(tab.left() > last.right(), "{tab:?} {last:?}");
        }
        tabs.len()
    };
    let more = "More actions of the terminal";
    for (i, name) in names.iter().enumerate() {
        h.state_mut().run(CommandId::RunTask);
        settle(&mut h);
        h.event(Event::Text((*name).into()));
        settle(&mut h);
        h.key_press(Key::Enter);
        settle(&mut h);
        assert_eq!(h.state().terminals().0[i], *name);
        wait_for(&mut h, "Failed (code 3) after");
        h.set_size(egui::vec2(1000.0, 700.0));
        settle(&mut h);
        // One alone says no name.
        let all = if i == 0 { 0 } else { i + 1 };
        assert!((all.min(1)..=all).contains(&shown(&h)));
        h.set_size(egui::vec2(1900.0, 800.0));
        settle(&mut h);
        assert_eq!(shown(&h), all, "with the room, each is there");
        assert!(h.query_by_label(more).is_none());
    }
    h.set_size(egui::vec2(1000.0, 700.0));
    settle(&mut h);
    // The buttons are in one, with the terminals, and still work.
    let theme = "Choose Terminal Theme…";
    assert!(h.query_by_label_contains(theme).is_none());
    let open = |h: &mut crate::kept::Window| {
        h.get_by_role_and_label(Role::Button, more).click();
        settle(h);
    };
    open(&mut h);
    h.get_by_label_contains(names[0]).click();
    settle(&mut h);
    assert_eq!(h.state().terminals().1, 0);
    open(&mut h);
    h.get_by_label_contains(theme).click();
    settle(&mut h);
    h.get_by_label("Terminal Theme");
}

/// The terminal has a theme of its own: chosen in its gallery, which its
/// button opens, or in the settings. That of VYRON does not move.
#[test]
fn the_terminal_has_a_theme_of_its_own() {
    let dir = temp("term-theme");
    let config = dir.join("config");
    let options = || Options {
        paths: Some(Paths::under(&config, &config)),
        ..Options::default()
    };
    let mut h = harness(options(), vec![]);
    let vyron = h.state().theme().clone();
    let of_vyron = h.state().terminal_look();
    // The welcome screen has the same words as the gallery.
    h.state_mut().run(CommandId::NewFile);
    h.state_mut().run(CommandId::NewTerminal);
    settle(&mut h);
    let button = "Choose Terminal Theme…";
    h.get_by_role_and_label(Role::Button, button).click();
    settle(&mut h);
    h.get_by_label("Terminal Theme");
    let click = |h: &mut crate::kept::Window, label: &str| {
        h.get_by_role_and_label(Role::Button, label).click();
        settle(h);
    };
    click(&mut h, "Light");
    click(&mut h, "Solarized Light");
    let look = h.state().terminal_look();
    assert_eq!(look.background(), egui::Color32::from_rgb(0xfd, 0xf6, 0xe3));
    assert_eq!(h.state().theme(), &vyron);
    // It stays open for another try; a theme of VYRON is one too.
    click(&mut h, "All");
    click(&mut h, "Nord");
    assert_eq!(h.state().settings().terminal.theme, "Nord");
    h.key_press(Key::Escape);
    settle(&mut h);
    assert!(h.query_by_label("Terminal Theme").is_none());
    drop(h);
    // The next day.
    let mut h = harness(options(), vec![]);
    settle(&mut h);
    let look = h.state().terminal_look();
    assert_eq!(look.background(), egui::Color32::from_rgb(0x2e, 0x34, 0x40));
    // The settings say it, and give the terminal back to VYRON.
    h.state_mut().run(CommandId::OpenSettings);
    settle(&mut h);
    crate::windows::search_of_the_settings(&h).click();
    settle(&mut h);
    h.event(Event::Text("terminal.theme".into()));
    settle(&mut h);
    h.get_by_role_and_label(Role::ComboBox, "Terminal Theme")
        .click();
    settle(&mut h);
    h.get_by_label("Same as VYRON").click();
    settle(&mut h);
    assert_eq!(h.state().settings().terminal.theme, "");
    assert_eq!(h.state().terminal_look(), of_vyron);
    // One that went with its extension leaves the colors of VYRON.
    h.state_mut()
        .change_settings(|s| s.terminal.theme = "Gone".into());
    assert_eq!(h.state().terminal_look(), of_vyron);
}

/// A program that asks which color is behind it, to write in dark or in
/// light, is told that of the terminal and not of VYRON.
#[cfg(unix)]
#[test]
fn a_program_is_told_the_colors_of_the_terminal() {
    let dir = temp("term-asks");
    std::fs::create_dir_all(dir.join(".vyron")).unwrap();
    std::fs::write(
        dir.join("asks.sh"),
        "stty raw -echo min 1 time 50\nprintf '\\033]11;?\\007'\n\
         dd bs=1 count=24 2>/dev/null | tr -d '\\033\\007' > told.new\nmv told.new told\n",
    )
    .unwrap();
    std::fs::write(
        dir.join(".vyron/tasks.toml"),
        "[[task]]\nname = \"ask\"\ncommand = \"sh asks.sh\"\ngroup = \"build\"\n",
    )
    .unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut()
        .change_settings(|s| s.terminal.theme = "Solarized Light".into());
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().run(CommandId::RunBuildTask);
    until(&mut h, "the answer", |_| dir.join("told").exists());
    let told = std::fs::read_to_string(dir.join("told")).unwrap();
    assert!(told.contains("fdfd/f6f6/e3e3"), "{told}");
}
