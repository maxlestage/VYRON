//! Keyboard macros: the keys typed in the editor, recorded, then played
//! again in the same order, one key a frame, so that each command runs
//! where it was pressed.

use egui::{Event, KeyboardShortcut};
use std::collections::VecDeque;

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

    /// The events of the next key of the macro playing.
    pub fn next_step(&mut self) -> Option<Vec<Event>> {
        self.playing.pop_front()
    }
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
