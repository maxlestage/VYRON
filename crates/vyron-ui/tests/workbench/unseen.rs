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
