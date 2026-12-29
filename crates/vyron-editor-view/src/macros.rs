//! Keyboard macros: the keys typed in the editor, recorded, then played
//! again in the same order, one key a frame, so that each command runs
//! where it was pressed.

use egui::{Event, KeyboardShortcut};
use std::collections::VecDeque;
use vyron_core::steps::Step;

use crate::keys::{Keymap, from_egui};

/// The most events a macro keeps.
pub const LONGEST: usize = 10_000;

/// The macro being recorded, the last one, and the one playing.
#[derive(Debug, Default)]
pub struct Macros {
    recording: Option<Vec<Event>>,
    last: Vec<Event>,
    playing: VecDeque<Vec<Event>>,
}

impl Macros {
    /// Keys are being recorded.
    pub fn is_recording(&self) -> bool {
        self.recording.is_some()
    }

    /// A macro is being played.
    pub fn is_playing(&self) -> bool {
        !self.playing.is_empty()
    }

    /// Starts to record a new macro.
    pub fn start(&mut self) {
        self.playing.clear();
        self.recording = Some(Vec::new());
    }

    /// Stops recording: the keys recorded become the macro, unless there
    /// are none (the one before stays). Returns how many keys it holds.
    pub fn stop(&mut self) -> usize {
        let recorded = self.recording.take().unwrap_or_default();
        if !recorded.is_empty() {
            self.last = recorded;
        }
        self.keys()
    }

    /// How many keys (or pastes) the macro holds.
    pub fn keys(&self) -> usize {
        steps(&self.last).len()
    }

    /// Keeps the events of a frame that a macro can play again, but those
    /// of the shortcuts of the macros themselves.
    pub fn record(&mut self, events: &[Event], skip: &[KeyboardShortcut]) {
        let Some(recorded) = &mut self.recording else {
            return;
        };
        for e in events {
            if recorded.len() < LONGEST && kept(e) && !is_shortcut(e, skip) {
                recorded.push(e.clone());
            }
        }
    }

    /// Plays the macro: returns false when there is none, or while one
    /// is being recorded.
    pub fn play(&mut self) -> bool {
        if self.last.is_empty() || self.is_recording() {
            return false;
        }
        self.playing.extend(steps(&self.last));
        true
    }

    /// The macro as the steps of a command of the person, and how many of its
    /// keys no step can say. What is a shortcut of `keymap` becomes its
    /// command: it then does the same whatever its shortcut is later.
    pub fn as_steps(&self, keymap: &Keymap) -> (Vec<Step>, usize) {
        let mut out: Vec<Step> = Vec::new();
        let mut lost = 0;
        // Whether the last text is still being typed.
        let mut typing = false;
        let mut events = self.last.iter().peekable();
        while let Some(event) = events.next() {
            if let Some(text) = typed(event) {
                // A bracket or a quote may bring the one that closes it, when
                // it is typed alone: it stays so.
                let plain = !text.chars().any(|c| "()[]{}\"'`<>*$".contains(c));
                match out.last_mut() {
                    Some(Step::Text(before)) if typing && plain => before.push_str(text),
                    _ => out.push(Step::Text(text.to_owned())),
                }
                typing = plain;
                continue;
            }
            let step = match event {
                // The key of the text that comes with it.
                Event::Key { key, modifiers, .. }
                    if writes(*key, *modifiers)
                        && events.peek().is_some_and(|e| typed(e).is_some()) =>
                {
                    continue;
                }
                Event::Paste(text) => Some(Step::Text(text.clone())),
                Event::Copy => "Mod+C".parse().ok().map(Step::Keys),
                Event::Cut => "Mod+X".parse().ok().map(Step::Keys),
                key => said(key, keymap),
            };
            typing = false;
            match step {
                Some(step) => out.push(step),
                None => lost += 1,
            }
        }
        (out, lost)
    }

    /// The events of the next key of the macro playing.
    pub fn next_step(&mut self) -> Option<Vec<Event>> {
        self.playing.pop_front()
    }
}

/// What this event writes.
fn typed(e: &Event) -> Option<&str> {
    match e {
        Event::Text(text) | Event::Ime(egui::ImeEvent::Commit(text)) => Some(text),
        _ => None,
    }
}

/// Whether this key can write something: a text that comes right after
/// another one, as an accent made of two keys, is not its own.
fn writes(key: egui::Key, held: egui::Modifiers) -> bool {
    use egui::Key as K;
    let name = key.name();
    let function = name.starts_with('F') && name[1..].parse::<u8>().is_ok();
    let moves = matches!(
        key,
        K::ArrowDown
            | K::ArrowLeft
            | K::ArrowRight
            | K::ArrowUp
            | K::Home
            | K::End
            | K::PageUp
            | K::PageDown
            | K::Insert
            | K::Delete
            | K::Backspace
            | K::Escape
            | K::Enter
            | K::Tab
    );
    // Control and Alt together are AltGr, which writes.
    let commands = (held.ctrl || held.command) && !held.alt;
    !function && !moves && !commands
}

/// The step that presses this key.
fn said(e: &Event, keymap: &Keymap) -> Option<Step> {
    let Event::Key { key, modifiers, .. } = e else {
        return None;
    };
    let mut bindings = keymap.bindings().iter();
    if let Some((command, _)) = bindings.find(|(_, s)| is_shortcut(e, std::slice::from_ref(s))) {
        return Some(Step::Command(*command));
    }
    from_egui(*key, *modifiers).map(Step::Keys)
}

/// What a macro plays again: keys pressed (Control, Shift and the like
/// only with another key), text, pastes, copies and cuts.
fn kept(e: &Event) -> bool {
    use egui::Key as K;
    if let Event::Key { key, .. } = e
        && matches!(
            key,
            K::ShiftLeft
                | K::ShiftRight
                | K::ControlLeft
                | K::ControlRight
                | K::AltLeft
                | K::AltRight
                | K::SuperLeft
                | K::SuperRight
                | K::CapsLock
                | K::NumLock
        )
    {
        return false;
    }
    matches!(
        e,
        Event::Key { pressed: true, .. }
            | Event::Text(_)
            | Event::Paste(_)
            | Event::Copy
            | Event::Cut
            | Event::Ime(egui::ImeEvent::Commit(_))
    )
}

/// A key of one of these shortcuts.
fn is_shortcut(e: &Event, shortcuts: &[KeyboardShortcut]) -> bool {
    let Event::Key {
        key,
        physical_key,
        modifiers,
        ..
    } = e
    else {
        return false;
    };
    shortcuts.iter().any(|s| {
        (s.logical_key == *key || Some(s.logical_key) == *physical_key)
            && modifiers.matches_logically(s.modifiers)
    })
}

/// The events cut into steps, one a key: a key goes with the text it
/// writes.
fn steps(events: &[Event]) -> Vec<Vec<Event>> {
    let mut out: Vec<Vec<Event>> = Vec::new();
    for e in events {
        match (e, out.last_mut()) {
            (Event::Text(_) | Event::Ime(_), Some(step)) => step.push(e.clone()),
            _ => out.push(vec![e.clone()]),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Key, Modifiers};

    fn key(key: Key, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    #[test]
    fn a_macro_becomes_steps_that_do_the_same() {
        use vyron_core::{CommandId, Shortcut};
        let shortcut = |s: &str| s.parse::<Shortcut>().unwrap();
        let map = [
            (CommandId::Save, shortcut("Mod+S")),
            (CommandId::SaveAs, shortcut("Mod+Shift+S")),
        ];
        let keymap = Keymap::new(&map, false);
        let control = Modifiers::CTRL | Modifiers::COMMAND;
        let mut m = Macros::default();
        m.start();
        m.record(
            &[
                key(Key::Home, Modifiers::SHIFT),
                // An accent made of two keys comes without its key.
                Event::Text("é".into()),
                key(Key::S, control),
                Event::Text("à".into()),
                key(Key::End, Modifiers::NONE),
                key(Key::N, Modifiers::SHIFT),
                Event::Text("N".into()),
                key(Key::O, Modifiers::NONE),
                Event::Text("o".into()),
                Event::Text("(".into()),
                Event::Text("r".into()),
                Event::Text("a".into()),
                key(Key::Enter, Modifiers::NONE),
                Event::Paste("a\nb".into()),
                Event::Text("c".into()),
                Event::Copy,
                key(Key::S, control | Modifiers::SHIFT),
                key(Key::S, control),
                key(Key::BrowserBack, Modifiers::NONE),
            ],
            &[],
        );
        m.stop();
        let (steps, lost) = m.as_steps(&keymap);
        let steps: Vec<String> = steps.iter().map(Step::to_string).collect();
        assert_eq!(
            steps,
            [
                "keys: Shift+Home",
                "text: é",
                "file.save",
                "text: à",
                "keys: End",
                "text: No",
                "text: (",
                "text: ra",
                "keys: Enter",
                "text: a\nb",
                "text: c",
                "keys: Mod+C",
                "file.save_as",
                "file.save",
            ]
        );
        assert_eq!(lost, 1);
    }

    #[test]
    fn a_macro_keeps_the_keys_and_their_text() {
        let record = KeyboardShortcut::new(Modifiers::COMMAND | Modifiers::SHIFT, Key::R);
        let mut m = Macros::default();
        assert!(!m.play());
        m.start();
        assert!(!m.play());
        m.record(
            &[
                key(Key::Home, Modifiers::NONE),
                Event::Text("x".into()),
                Event::PointerGone,
                Event::Key {
                    key: Key::A,
                    physical_key: None,
                    pressed: false,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                },
                Event::Paste("Nora".into()),
                key(Key::ControlLeft, Modifiers::NONE),
                key(Key::R, Modifiers::COMMAND | Modifiers::SHIFT),
            ],
            &[record],
        );
        // Home and its text, then the paste: not the pointer, not the key
        // let go, not Control alone, not the shortcut that stops the
        // recording.
        assert_eq!(m.stop(), 2);
        assert!(m.play());
        assert!(m.is_playing());
        assert_eq!(
            m.next_step(),
            Some(vec![
                key(Key::Home, Modifiers::NONE),
                Event::Text("x".into())
            ])
        );
        assert_eq!(m.next_step(), Some(vec![Event::Paste("Nora".into())]));
        assert_eq!(m.next_step(), None);
        // Nothing recorded: the macro before stays.
        m.start();
        assert_eq!(m.stop(), 2);
    }
}
