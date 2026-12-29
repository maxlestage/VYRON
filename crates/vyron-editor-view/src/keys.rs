//! Keyboard shortcuts: from the settings to egui.

use egui::{Event, Key, KeyboardShortcut, Modifiers};
use vyron_core::{CommandId, Shortcut};

/// A shortcut egui can recognize.
pub fn to_egui(shortcut: &Shortcut) -> Option<KeyboardShortcut> {
    let key = Key::from_name(&shortcut.key)?;
    let mut modifiers = Modifiers::NONE;
    if shortcut.command {
        modifiers |= Modifiers::COMMAND;
    }
    if shortcut.ctrl {
        modifiers |= Modifiers::CTRL;
    }
    if shortcut.shift {
        modifiers |= Modifiers::SHIFT;
    }
    if shortcut.alt {
        modifiers |= Modifiers::ALT;
    }
    Some(KeyboardShortcut::new(modifiers, key))
}

/// The shortcut these keys are; none when no shortcut has that key.
pub fn from_egui(key: Key, held: Modifiers) -> Option<Shortcut> {
    let shortcut = Shortcut {
        command: held.command,
        // Away from a Mac, Control is both.
        ctrl: held.ctrl && (held.mac_cmd || !held.command),
        shift: held.shift,
        alt: held.alt,
        key: key.name().to_owned(),
    };
    let read = shortcut.to_string().parse::<Shortcut>().ok()?;
    to_egui(&read)
        .is_some_and(|k| k.logical_key == key)
        .then_some(read)
}

/// What the window hears when these keys are pressed: copying, cutting and
/// pasting come as such, not as keys. Pasting is asked for, since only the
/// window can read what was copied: none.
pub fn pressed(shortcut: &Shortcut, mac: bool) -> Option<Event> {
    let s = to_egui(shortcut)?;
    let only = s.modifiers == Modifiers::COMMAND || (!mac && s.modifiers == Modifiers::CTRL);
    match s.logical_key {
        Key::C if only => return Some(Event::Copy),
        Key::X if only => return Some(Event::Cut),
        Key::V if only => return None,
        _ => {}
    }
    let mut modifiers = s.modifiers;
    if mac {
        modifiers.mac_cmd = modifiers.command;
    } else {
        let control = modifiers.command || modifiers.ctrl;
        (modifiers.command, modifiers.ctrl) = (control, control);
    }
    Some(Event::Key {
        key: s.logical_key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    })
}

/// The shortcuts of the commands, ready to be checked.
#[derive(Debug, Clone, Default)]
pub struct Keymap {
    /// Longest first: `Mod+Shift+S` must be checked before `Mod+S`, which
    /// egui would also find in it.
    bindings: Vec<(CommandId, KeyboardShortcut)>,
    labels: Vec<(CommandId, String)>,
}

impl Keymap {
    /// The shortcuts of the settings; a few common aliases are added.
    pub fn new(shortcuts: &[(CommandId, Shortcut)], mac: bool) -> Keymap {
        let mut bindings = Vec::new();
        let mut labels = Vec::new();
        for (command, shortcut) in shortcuts {
            if let Some(k) = to_egui(shortcut) {
                bindings.push((*command, k));
                labels.push((*command, shortcut.label(mac)));
            }
            // `+` is typed with `=` on most keyboards.
            if shortcut.key == "Plus" {
                let mut alias = shortcut.clone();
                alias.key = "Equals".into();
                if let Some(k) = to_egui(&alias) {
                    bindings.push((*command, k));
                }
            }
        }
        if !mac && labels.iter().any(|(c, _)| *c == CommandId::Redo) {
            // Control+Y, as everywhere on Windows and Linux.
            bindings.push((
                CommandId::Redo,
                KeyboardShortcut::new(Modifiers::COMMAND, Key::Y),
            ));
        }
        bindings.sort_by_key(|(_, k)| std::cmp::Reverse(count(k.modifiers)));
        Keymap { bindings, labels }
    }

    /// What to check, longest first.
    pub fn bindings(&self) -> &[(CommandId, KeyboardShortcut)] {
        &self.bindings
    }

    /// The label of the shortcut of a command, as the menus show it.
    pub fn label(&self, command: CommandId) -> Option<&str> {
        self.labels
            .iter()
            .find(|(c, _)| *c == command)
            .map(|(_, l)| l.as_str())
    }
}

fn count(m: Modifiers) -> u8 {
    m.alt as u8
        + m.shift as u8
        + (m.ctrl || m.command || m.mac_cmd) as u8
        + (m.ctrl && m.command) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sc(s: &str) -> Shortcut {
        s.parse().unwrap()
    }

    #[test]
    fn converts_shortcuts() {
        let k = to_egui(&sc("Mod+Shift+P")).unwrap();
        assert_eq!(k.logical_key, Key::P);
        assert!(k.modifiers.command && k.modifiers.shift && !k.modifiers.alt);
        assert_eq!(to_egui(&sc("F5")).unwrap().logical_key, Key::F5);
        assert_eq!(to_egui(&sc("Mod+Comma")).unwrap().logical_key, Key::Comma);
        assert_eq!(to_egui(&sc("Ctrl+Tab")).unwrap().logical_key, Key::Tab);
        assert_eq!(to_egui(&sc("Mod++")).unwrap().logical_key, Key::Plus);
    }

    /// A command of the person presses what the keyboard would.
    #[test]
    fn keys_go_to_egui_and_come_back() {
        for text in [
            "Mod+Shift+P",
            "Alt+Up",
            "F5",
            "Mod+Comma",
            "Shift+Home",
            "Mod+Alt+9",
        ] {
            for mac in [false, true] {
                let Some(Event::Key { key, modifiers, .. }) = pressed(&sc(text), mac) else {
                    panic!("{text}");
                };
                assert_eq!(from_egui(key, modifiers), Some(sc(text)), "{mac}");
                assert!(modifiers.matches_logically(to_egui(&sc(text)).unwrap().modifiers));
            }
        }
        // Control is a key of its own on a Mac only.
        let control = |mac| match pressed(&sc("Ctrl+K"), mac) {
            Some(Event::Key { key, modifiers, .. }) => from_egui(key, modifiers),
            _ => None,
        };
        assert_eq!(control(true), Some(sc("Ctrl+K")));
        assert_eq!(control(false), Some(sc("Mod+K")));
        assert_eq!(pressed(&sc("Mod+C"), true), Some(Event::Copy));
        assert_eq!(pressed(&sc("Ctrl+X"), false), Some(Event::Cut));
        assert_eq!(pressed(&sc("Mod+V"), false), None);
        assert_eq!(from_egui(Key::BrowserBack, Modifiers::NONE), None);
    }

    #[test]
    fn longest_shortcuts_come_first() {
        let map = Keymap::new(
            &[
                (CommandId::Save, sc("Mod+S")),
                (CommandId::SaveAs, sc("Mod+Shift+S")),
                (CommandId::ZoomIn, sc("Mod+Plus")),
                (CommandId::Redo, sc("Mod+Shift+Z")),
            ],
            false,
        );
        let order: Vec<_> = map.bindings().iter().map(|(c, _)| *c).collect();
        let save_as = order.iter().position(|c| *c == CommandId::SaveAs).unwrap();
        let save = order.iter().position(|c| *c == CommandId::Save).unwrap();
        assert!(save_as < save);
        assert_eq!(order.iter().filter(|c| **c == CommandId::ZoomIn).count(), 2);
        assert_eq!(order.iter().filter(|c| **c == CommandId::Redo).count(), 2);
        assert_eq!(map.label(CommandId::Save), Some("Ctrl+S"));
        assert_eq!(map.label(CommandId::Quit), None);
    }
}
