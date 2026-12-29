//! The commands the person made: what they do, what stops them, the window
//! that makes them.

use crate::common::*;
use egui::{Event, Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use std::path::PathBuf;
use vyron_core::CommandId;
use vyron_settings::{OwnCommand, Paths};
use vyron_ui::{Options, Workbench};

type Window = Harness<'static, Workbench>;

fn own(name: &str, keys: &str, steps: &[&str]) -> OwnCommand {
    OwnCommand {
        name: name.into(),
        keys: keys.into(),
        steps: steps.iter().map(|s| (*s).to_owned()).collect(),
    }
}

/// A project with a text and tasks, its text open, and this command.
fn with(command: OwnCommand) -> (Window, PathBuf) {
    let dir = temp("own");
    std::fs::create_dir_all(dir.join(".vyron")).unwrap();
    std::fs::write(
        dir.join(".vyron/tasks.toml"),
        "[[task]]\nname = \"pack\"\ncommand = \"echo done > packed.txt\"\n\n\
         [[task]]\nname = \"check\"\ncommand = \"exit 4\"\n",
    )
    .unwrap();
    std::fs::write(dir.join("notes.txt"), "one\ntwo\n").unwrap();
    let data = temp("own-data");
    // One that tells how a task ends on every system.
    let shell = match cfg!(windows) {
        true => "powershell",
        false => "/bin/sh",
    };
    let settings = format!("[terminal]\nshell = \"{shell}\"\n");
    std::fs::write(data.join("settings.toml"), settings).unwrap();
    let options = Options {
        paths: Some(Paths::under(&data, &data)),
        ..Options::default()
    };
    let mut h = harness(options, vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().open_path(dir.join("notes.txt"));
    settle(&mut h);
    h.state_mut()
        .change_settings(|s| s.put_command(None, command));
    h.run();
    (h, dir)
}

fn text(h: &Window) -> String {
    h.state().active_document().unwrap().buffer.text()
}

fn said(h: &Window) -> String {
    let message = h.state().message();
    message.map(|m| m.text.clone()).unwrap_or_default()
}

const KEYS: (Modifiers, Key) = (Modifiers::COMMAND.plus(Modifiers::ALT), Key::Num9);

fn press(h: &mut Window) {
    h.key_press_modifiers(KEYS.0, KEYS.1);
    h.step();
}

/// Clicks a button, and not the name of a step that says the same.
fn click(h: &Window, label: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::Button, label)
        .click();
}

#[test]
fn its_steps_are_done_one_after_the_other() {
    let steps = [
        "keys: Down",
        "text: three (",
        "edit.duplicate_line",
        "keys: End",
        "text: \nlast",
        "file.save",
    ];
    let (mut h, dir) = with(own("Tidy", "Mod+Alt+9", &steps));
    press(&mut h);
    settle(&mut h);
    let now = "one\nthree (two\nthree (two\nlast\n";
    assert_eq!(text(&h), now, "{}", said(&h));
    // Saved once the rest was written.
    let kept = std::fs::read_to_string(dir.join("notes.txt")).unwrap();
    assert_eq!(kept, now);
    // With Shift as well, it is another shortcut.
    h.key_press_modifiers(KEYS.0 | Modifiers::SHIFT, KEYS.1);
    settle(&mut h);
    assert_eq!(text(&h), now);
    // From the palette, by its name.
    h.state_mut().run(CommandId::Undo);
    let before = text(&h);
    palette_run(&mut h, "tidy");
    settle(&mut h);
    assert_ne!(text(&h), before);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_task_is_waited_for_and_its_failure_stops_the_rest() {
    let steps = ["task: pack", "text: packed ", "task: check", "text: never"];
    let (mut h, dir) = with(own("Send", "Mod+Alt+9", &steps));
    press(&mut h);
    wait_for(&mut h, "Send");
    settle(&mut h);
    // The first one was over, and what it wrote is there.
    assert!(dir.join("packed.txt").exists());
    assert_eq!(text(&h), "packed one\ntwo\n");
    assert_eq!(
        said(&h),
        "“Send” stopped at step 3 of 4: the task “check” did not succeed."
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn what_cannot_be_done_is_said_and_stops_the_rest() {
    let (mut h, dir) = with(own("Newer", "Mod+Alt+9", &["text: a", "voice: louder"]));
    press(&mut h);
    settle(&mut h);
    // Nothing of it is done: half of it is not what was wanted.
    assert_eq!(text(&h), "one\ntwo\n");
    assert!(
        said(&h).contains("step 2 of 2: this version"),
        "{}",
        said(&h)
    );
    let tries = [
        (["task: gone", "text: a"], "no task “gone”"),
        (
            ["extension: nora.lists/sort", "text: a"],
            "not installed or is off: nora.lists/sort",
        ),
        (["view.command_palette", "text: a"], "a window waits"),
    ];
    // The step that is told is the one that could not be done.
    let next = own("Newer", "Mod+Alt+9", &["keys: End", "task: gone"]);
    h.state_mut()
        .change_settings(|s| s.put_command(Some("Newer"), next));
    press(&mut h);
    settle(&mut h);
    assert!(said(&h).contains("step 2 of 2"), "{}", said(&h));
    for (steps, why) in tries {
        let next = own("Newer", "Mod+Alt+9", &steps);
        h.state_mut()
            .change_settings(|s| s.put_command(Some("Newer"), next));
        press(&mut h);
        settle(&mut h);
        assert!(said(&h).contains(why), "{why}: {}", said(&h));
        assert!(said(&h).contains("step 1 of 2"), "{}", said(&h));
        assert_eq!(text(&h), "one\ntwo\n");
    }
    h.key_press(Key::Escape);
    h.run();
    // With no text open, there is nowhere to write.
    h.state_mut().run(CommandId::CloseTab);
    let next = own("Newer", "Mod+Alt+9", &["text: a"]);
    h.state_mut()
        .change_settings(|s| s.put_command(Some("Newer"), next));
    settle(&mut h);
    press(&mut h);
    settle(&mut h);
    assert!(said(&h).contains("no text is open"), "{}", said(&h));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// One that would press its own keys does not run for ever, and a click stops
/// one that waits.
#[test]
fn it_never_starts_itself_and_a_click_stops_it() {
    let (mut h, dir) = with(own("Echo", "Mod+Alt+9", &["keys: Mod+Alt+9", "text: a"]));
    press(&mut h);
    settle(&mut h);
    assert_eq!(text(&h), "aone\ntwo\n");
    let waits = match cfg!(windows) {
        true => "Start-Sleep 60",
        false => "sleep 60",
    };
    let tasks = format!("[[task]]\nname = \"long\"\ncommand = \"{waits}\"\n");
    std::fs::write(dir.join(".vyron/tasks.toml"), tasks).unwrap();
    let next = own("Echo", "Mod+Alt+9", &["task: long", "text: never"]);
    h.state_mut()
        .change_settings(|s| s.put_command(Some("Echo"), next));
    press(&mut h);
    wait_for(&mut h, "Echo waits for the end of “long”");
    h.get_by_label_contains("Echo waits").click();
    h.step();
    h.step();
    assert_eq!(said(&h), "“Echo” is stopped.");
    settle(&mut h);
    assert_eq!(text(&h), "aone\ntwo\n");
    h.state_mut().run(CommandId::KillTerminal);
    settle(&mut h);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_window_makes_changes_and_removes_one() {
    let (mut h, dir) = with(own("Old", "Mod+Alt+8", &["file.save"]));
    h.state_mut().run(CommandId::ShowOwnCommands);
    h.run();
    h.get_by_label_contains("New command").click();
    h.run();
    h.event(Event::Text("Sign".into()));
    h.run();
    // Keys that do something already: said, and nothing is kept.
    let press = |h: &mut Window, held: Modifiers, key: Key| {
        h.get_by_label("Choose the keys…").click();
        h.run();
        h.key_press_modifiers(held, key);
        h.run();
    };
    press(&mut h, Modifiers::COMMAND, Key::S);
    assert_eq!(text(&h), "one\ntwo\n");
    click(&h, "Save");
    h.run();
    h.get_by_label("These keys already do: Save.");
    h.get_by_label("Add at least one step.");
    press(&mut h, KEYS.0, Key::Num8);
    h.get_by_label("These keys already do: Old.");
    press(&mut h, Modifiers::SHIFT, Key::Num9);
    h.get_by_label_contains("A shortcut needs Ctrl");
    press(&mut h, KEYS.0, KEYS.1);
    // A command by its name, a task, keys, and a text.
    for (typed, chosen) in [("save all", "File: Save All"), ("pack", "Task: pack")] {
        h.get_by_label("Add a command or a task: type its name")
            .focus();
        h.run();
        h.event(Event::Text(typed.into()));
        h.run();
        h.get_by_label_contains(chosen).click();
        h.run();
    }
    h.get_by_label("Add keys…").click();
    h.run();
    h.key_press_modifiers(Modifiers::SHIFT, Key::End);
    h.run();
    h.get_by_label("Add a text…").click();
    h.run();
    h.get_by_role_and_label(egui::accesskit::Role::MultilineTextInput, "Text")
        .focus();
    h.run();
    h.event(Event::Text("Nora".into()));
    h.run();
    h.get_by_label("Add this text").click();
    h.run();
    click(&h, "Save");
    h.run();
    let kept = |h: &Window| h.state().settings().commands.clone();
    let steps = [
        "file.save_all",
        "task: pack",
        "keys: Shift+End",
        "text: Nora",
    ];
    assert_eq!(kept(&h)[1], own("Sign", "Mod+Alt+9", &steps));
    // Changed: the last step goes before the one above it.
    h.get_by_label("Change Sign").click();
    h.run();
    let last = h.query_all_by_label("Move the step up").last();
    last.unwrap().click();
    h.run();
    click(&h, "Save");
    h.run();
    let steps = [
        "file.save_all",
        "task: pack",
        "text: Nora",
        "keys: Shift+End",
    ];
    assert_eq!(kept(&h)[1], own("Sign", "Mod+Alt+9", &steps));
    // Taken away, once the person said yes.
    h.get_by_label("Delete Old").click();
    h.run();
    assert_eq!(kept(&h).len(), 2);
    h.get_by_label("Delete “Old”?");
    click(&h, "Delete");
    h.run();
    assert_eq!(kept(&h).len(), 1);
    // Run from there, the window gives its place to the text.
    h.get_by_label("Run Sign").click();
    h.step();
    settle(&mut h);
    assert!(text(&h).starts_with("Nora"), "{}", said(&h));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_macro_is_read_again_then_kept() {
    let (mut h, dir) = with(own("Old", "", &["file.save"]));
    h.state_mut().run(CommandId::KeepMacro);
    h.run();
    assert!(said(&h).contains("No macro to keep"), "{}", said(&h));
    let record = Modifiers::COMMAND | Modifiers::SHIFT | Modifiers::ALT;
    h.key_press_modifiers(record, Key::R);
    h.run();
    h.key_press(Key::End);
    h.event(Event::Text(";".into()));
    h.run();
    h.key_press(Key::ArrowDown);
    h.key_press_modifiers(Modifiers::COMMAND, Key::S);
    h.run();
    // From the palette, whose own key is no part of it.
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::P);
    h.run();
    h.event(Event::Text("keep macro".into()));
    h.run();
    h.key_press(Key::Enter);
    settle(&mut h);
    assert!(!h.state().navigation.macros.is_recording());
    h.event(Event::Text("End the line".into()));
    h.run();
    click(&h, "Save");
    h.run();
    let kept = h.state().settings().commands.last().cloned().unwrap();
    let steps = ["keys: End", "text: ;", "keys: Down", "file.save"];
    assert_eq!(kept, own("End the line", "", &steps));
    h.key_press(Key::Escape);
    h.run();
    palette_run(&mut h, "end the line");
    settle(&mut h);
    assert_eq!(text(&h), "one;\ntwo;\n");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// In a folder the person does not trust yet, nothing of it runs: the question
/// is asked, and the rest is not done meanwhile.
#[test]
fn no_task_runs_in_a_folder_that_is_not_trusted() {
    let dir = temp("own-held");
    std::fs::create_dir_all(dir.join(".vyron")).unwrap();
    std::fs::write(
        dir.join(".vyron/tasks.toml"),
        "[[task]]\nname = \"pack\"\ncommand = \"echo done > packed.txt\"\n",
    )
    .unwrap();
    std::fs::write(dir.join("notes.txt"), "one\n").unwrap();
    let options = Options {
        trust_folders: true,
        ..Options::default()
    };
    let mut h = harness(options, vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().open_path(dir.join("notes.txt"));
    settle(&mut h);
    let command = own("Pack", "Mod+Alt+9", &["task: pack", "text: never"]);
    h.state_mut()
        .change_settings(|s| s.put_command(None, command));
    press(&mut h);
    settle(&mut h);
    assert!(
        said(&h).contains("“Pack” stopped at step 1 of 2"),
        "{}",
        said(&h)
    );
    assert!(!dir.join("packed.txt").exists());
    assert_eq!(text(&h), "one\n");
    assert!(h.state().terminals().0.is_empty());
    std::fs::remove_dir_all(&dir).unwrap();
}
