//! The window minimized, or behind another one: nothing is drawn, and what
//! must go on goes on.

use crate::common::*;
use crate::kept::{Window, drafts, launched, tabs, types};
use egui::ViewportCommand;
use egui_kittest::kittest::Queryable;
use std::time::{Duration, Instant};
use vyron_settings::{AutoSave, Paths};

/// What the window does while it is hidden, once: what it asks the system.
pub(crate) fn hidden(h: &mut Window, asked: &[egui::ViewportEvent]) -> Vec<ViewportCommand> {
    let mut input = egui::RawInput::default();
    let window = input.viewports.entry(egui::ViewportId::ROOT).or_default();
    window.minimized = Some(true);
    window.focused = Some(false);
    window.events.extend_from_slice(asked);
    let ctx = h.ctx.clone();
    let mut out = ctx.run_logic(&input, |ctx| h.state_mut().logic(ctx));
    out.viewport_commands
        .remove(&egui::ViewportId::ROOT)
        .unwrap_or_default()
}

/// Lets a hidden window live until it did something.
pub(crate) fn hidden_until(h: &mut Window, what: &str, done: impl Fn(&Window) -> bool) {
    let start = Instant::now();
    while !done(h) {
        assert!(start.elapsed() < Duration::from_secs(60), "never: {what}");
        std::thread::sleep(Duration::from_millis(5));
        hidden(h, &[]);
    }
}

const CLOSE: egui::ViewportEvent = egui::ViewportEvent::Close;

/// Closed from the task bar while it is minimized: it asks about what would
/// be lost, and comes in view to do so.
#[test]
fn a_hidden_window_asks_before_it_closes() {
    let data = temp("unseen-asks");
    let mut h = launched(&Paths::under(&data, &data));
    h.state_mut().change_settings(|s| s.files.hot_exit = false);
    types(&mut h, "never saved");
    // Nothing to say: it stays where it is.
    let quiet = hidden(&mut h, &[]);
    assert!(!quiet.contains(&ViewportCommand::Focus), "{quiet:?}");

    let said = hidden(&mut h, &[CLOSE]);
    for command in [
        ViewportCommand::CancelClose,
        ViewportCommand::Minimized(false),
        ViewportCommand::Focus,
    ] {
        assert!(said.contains(&command), "{command:?} not in {said:?}");
    }
    assert!(!h.state().is_closing());
    settle(&mut h);
    h.get_by_label(vyron_core::i18n::EN.dont_save);
}

/// What was typed just before is kept aside, and the session with it.
#[test]
fn a_hidden_window_that_closes_loses_nothing() {
    let data = temp("unseen-keeps");
    let paths = Paths::under(&data, &data);
    let mut h = launched(&paths);
    let file = data.join("list.md");
    std::fs::write(&file, "bread\n").unwrap();
    h.state_mut().open_path_kept(file);
    settle(&mut h);
    types(&mut h, "typed at the last moment");
    let said = hidden(&mut h, &[CLOSE]);
    assert!(h.state().is_closing());
    assert!(!said.contains(&ViewportCommand::CancelClose), "{said:?}");
    drop(h);
    let h = launched(&paths);
    assert_eq!(drafts(&h), ["typed at the last moment"]);
    assert!(tabs(&h).contains(&"list.md".to_owned()), "{:?}", tabs(&h));
}

/// The time of the images stops with them: what is saved a moment after the
/// last key still is.
#[test]
fn a_hidden_window_saves_what_was_just_typed() {
    let data = temp("unseen-saves");
    let mut h = launched(&Paths::under(&data, &data));
    h.state_mut().change_settings(|s| {
        s.files.auto_save = AutoSave::AfterDelay;
        s.files.auto_save_delay_ms = 200;
    });
    let file = data.join("list.md");
    std::fs::write(&file, "bread\n").unwrap();
    h.state_mut().open_path_kept(file.clone());
    settle(&mut h);
    let doc = h.state_mut().active_document_mut().unwrap();
    doc.buffer.insert("milk and ");
    hidden_until(&mut h, "saved", |_| {
        std::fs::read_to_string(&file).unwrap() == "milk and bread\n"
    });
}

/// Another window is chosen, and hides this one at once.
#[test]
fn a_window_hidden_at_once_saves_as_it_loses_the_focus() {
    let data = temp("unseen-focus");
    let mut h = launched(&Paths::under(&data, &data));
    h.state_mut()
        .change_settings(|s| s.files.auto_save = AutoSave::OnFocusChange);
    let file = data.join("list.md");
    std::fs::write(&file, "bread\n").unwrap();
    h.state_mut().open_path_kept(file.clone());
    settle(&mut h);
    let doc = h.state_mut().active_document_mut().unwrap();
    doc.buffer.insert("milk and ");
    hidden_until(&mut h, "saved", |_| {
        std::fs::read_to_string(&file).unwrap() == "milk and bread\n"
    });
}

/// A desktop that writes down what it is told.
#[cfg(unix)]
mod told {
    use super::*;
    use crate::kept::closes;
    use std::sync::{Arc, Mutex};
    use vyron_core::CommandId;
    use vyron_core::i18n::EN;
    use vyron_ui::{Notice, Options};

    type Told = Arc<Mutex<Vec<Option<Notice>>>>;

    /// A window on a project named `shop`, whose task `work` runs `command`.
    fn shop(name: &str, command: &str) -> (Window, Told) {
        let data = temp(name);
        let root = data.join("shop");
        std::fs::create_dir_all(root.join(".vyron")).unwrap();
        let task =
            format!("[[task]]\nname = \"work\"\ncommand = \"{command}\"\ngroup = \"build\"\n");
        std::fs::write(root.join(".vyron/tasks.toml"), task).unwrap();
        let told = Told::default();
        let heard = told.clone();
        let options = Options {
            paths: Some(Paths::under(&data, &data)),
            folder: Some(root),
            tell: Some(Arc::new(move |notice: Option<&Notice>| {
                heard.lock().unwrap().push(notice.cloned());
            })),
            ..Options::default()
        };
        let mut h = harness(options, vec![]);
        settle(&mut h);
        (h, told)
    }

    /// Starts the task, then goes to another window until `done`.
    fn works(h: &mut Window, told: &Told) -> Vec<ViewportCommand> {
        h.state_mut().run(CommandId::RunBuildTask);
        h.step();
        let start = Instant::now();
        let mut said = Vec::new();
        while told.lock().unwrap().is_empty() && start.elapsed() < Duration::from_secs(30) {
            std::thread::sleep(Duration::from_millis(5));
            said.extend(hidden(h, &[]));
        }
        said
    }

    fn notice(text: &str) -> Option<Notice> {
        Some(Notice {
            title: "shop".into(),
            text: text.into(),
        })
    }

    /// A task that ends while the person is elsewhere calls them back, by the
    /// name of the project alone; once they are there, it is taken back.
    #[test]
    fn a_work_that_ends_calls_the_person_back() {
        for (name, command, text) in [
            ("called-done", "sleep 0.4", EN.nt_done),
            ("called-failed", "sleep 0.4; exit 3", EN.nt_failed),
        ] {
            let (mut h, told) = shop(name, command);
            let said = works(&mut h, &told);
            assert_eq!(*told.lock().unwrap(), [notice(text)]);
            let attention =
                ViewportCommand::RequestUserAttention(egui::UserAttentionType::Informational);
            assert!(said.contains(&attention), "{said:?}");
            let title = h.state().title().to_owned();
            assert!(title.starts_with(text), "{title}");

            // Back in the window.
            settle(&mut h);
            assert_eq!(*told.lock().unwrap(), [notice(text), None]);
            assert!(!h.state().title().contains(text));
            closes(h);
        }
    }

    /// The person sees the window, or asked for nothing: nobody is called.
    #[test]
    fn nobody_is_called_who_is_there_or_wants_none() {
        let (mut h, told) = shop("called-there", "true");
        h.state_mut().run(CommandId::RunBuildTask);
        h.step();
        until(&mut h, "the end", |wb| {
            wb.message().is_some_and(|m| m.text.contains("work"))
        });
        settle(&mut h);
        assert!(told.lock().unwrap().is_empty());

        h.state_mut()
            .change_settings(|s| s.comfort.call_back = false);
        h.state_mut().run(CommandId::RunBuildTask);
        h.step();
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(1) {
            std::thread::sleep(Duration::from_millis(5));
            let said = hidden(&mut h, &[]);
            let calls = |c: &ViewportCommand| matches!(c, ViewportCommand::RequestUserAttention(_));
            assert!(!said.iter().any(calls), "{said:?}");
        }
        assert!(told.lock().unwrap().is_empty());
        assert!(!h.state().title().contains(EN.nt_done));
    }

    /// An agent that waits for an answer calls louder than one that is done.
    #[test]
    fn an_agent_calls_when_it_waits_and_when_it_is_done() {
        let (mut h, told) = shop("called-agent", "true");
        let endpoint = script_server(vec![
            "I look.\n```json\n{\"tool\":\"run\",\"command\":\"echo one\"}\n```",
            "```json\n{\"tool\":\"done\",\"summary\":\"Nothing to do.\"}\n```",
        ]);
        h.state_mut().change_settings(|s| {
            s.ai.provider = "custom".into();
            s.ai.addresses.insert("custom".into(), endpoint);
        });
        h.state_mut().run(CommandId::AskAgent);
        h.run();
        h.run();
        h.event(egui::Event::Text("Check".into()));
        h.run();
        h.key_press(egui::Key::Enter);
        h.step();
        let calls = |h: &mut Window, text: &str| {
            let start = Instant::now();
            let mut said = Vec::new();
            while told.lock().unwrap().last() != Some(&notice(text)) {
                assert!(start.elapsed() < Duration::from_secs(60), "never: {text}");
                std::thread::sleep(Duration::from_millis(5));
                said.extend(hidden(h, &[]));
            }
            said
        };
        let attention = ViewportCommand::RequestUserAttention;
        let said = calls(&mut h, EN.nt_agent_asks);
        assert!(said.contains(&attention(egui::UserAttentionType::Critical)));
        wait_for(&mut h, "Refuse");
        settle(&mut h);
        h.get_by_label("Refuse").click_accesskit();
        h.step();
        let said = calls(&mut h, EN.nt_agent_over);
        assert!(said.contains(&attention(egui::UserAttentionType::Informational)));
    }
}
