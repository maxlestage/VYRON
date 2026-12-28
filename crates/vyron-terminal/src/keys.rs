//! What a key sends to the shell: the sequences of xterm, which every
//! program of a terminal understands.

/// A key that is not plain text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// Enter.
    Enter,
    /// Backspace.
    Backspace,
    /// Tab.
    Tab,
    /// Escape.
    Escape,
    /// The arrow up.
    Up,
    /// The arrow down.
    Down,
    /// The arrow left.
    Left,
    /// The arrow right.
    Right,
    /// Home.
    Home,
    /// End.
    End,
    /// Page up.
    PageUp,
    /// Page down.
    PageDown,
    /// Insert.
    Insert,
    /// Delete.
    Delete,
    /// F1 to F12.
    F(u8),
    /// A letter, a digit or a sign, typed with Control or Alt.
    Char(char),
}

/// The modifiers held with a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Mods {
    /// Shift.
    pub shift: bool,
    /// Control.
    pub ctrl: bool,
    /// Alt (Option on a Mac).
    pub alt: bool,
}

impl Mods {
    /// The number xterm puts in a sequence: 1 + Shift + 2·Alt + 4·Control.
    fn code(self) -> u8 {
        1 + self.shift as u8 + 2 * self.alt as u8 + 4 * self.ctrl as u8
    }

    fn any(self) -> bool {
        self.shift || self.ctrl || self.alt
    }
}

/// The control character of a key held with Control: Control+C is 3.
pub fn control(c: char) -> Option<u8> {
    let c = c.to_ascii_lowercase();
    Some(match c {
        'a'..='z' => c as u8 - b'a' + 1,
        '@' | ' ' | '2' => 0,
        '[' | '3' => 0x1b,
        '\\' | '4' => 0x1c,
        ']' | '5' => 0x1d,
        '^' | '6' => 0x1e,
        '_' | '-' | '/' | '7' => 0x1f,
        '?' | '8' => 0x7f,
        _ => return None,
    })
}

/// The bytes a key sends. `app_cursor` is the mode in which full-screen
/// programs (vim, less, htop) ask for the arrows.
pub fn encode(key: Key, mods: Mods, app_cursor: bool) -> Option<Vec<u8>> {
    let esc = |rest: &str| {
        let mut v = vec![0x1b];
        v.extend_from_slice(rest.as_bytes());
        v
    };
    // CSI 1;m X for the arrows, Home, End and F1–F4; CSI n;m ~ for the others.
    let letter = |x: char| {
        if mods.any() {
            Some(esc(&format!("[1;{}{x}", mods.code())))
        } else if app_cursor {
            Some(esc(&format!("O{x}")))
        } else {
            Some(esc(&format!("[{x}")))
        }
    };
    let tilde = |n: u8| {
        if mods.any() {
            Some(esc(&format!("[{n};{}~", mods.code())))
        } else {
            Some(esc(&format!("[{n}~")))
        }
    };
    let meta = |bytes: Vec<u8>| {
        if mods.alt {
            let mut v = vec![0x1b];
            v.extend(bytes);
            v
        } else {
            bytes
        }
    };
    match key {
        Key::Enter => Some(meta(vec![b'\r'])),
        Key::Backspace => Some(meta(vec![if mods.ctrl { 0x08 } else { 0x7f }])),
        Key::Tab if mods.shift => Some(esc("[Z")),
        Key::Tab => Some(meta(vec![b'\t'])),
        Key::Escape => Some(meta(vec![0x1b])),
        Key::Up => letter('A'),
        Key::Down => letter('B'),
        Key::Right => letter('C'),
        Key::Left => letter('D'),
        Key::Home => letter('H'),
        Key::End => letter('F'),
        Key::Insert => tilde(2),
        Key::Delete => tilde(3),
        Key::PageUp => tilde(5),
        Key::PageDown => tilde(6),
        Key::F(n @ 1..=4) => {
            let x = (b'P' + n - 1) as char;
            if mods.any() {
                Some(esc(&format!("[1;{}{x}", mods.code())))
            } else {
                Some(esc(&format!("O{x}")))
            }
        }
        Key::F(n) => {
            let code = match n {
                5 => 15,
                6 => 17,
                7 => 18,
                8 => 19,
                9 => 20,
                10 => 21,
                11 => 23,
                12 => 24,
                _ => return None,
            };
            tilde(code)
        }
        Key::Char(c) if mods.ctrl => control(c).map(|b| meta(vec![b])),
        Key::Char(c) if mods.alt => {
            let mut v = vec![0x1b];
            let mut buf = [0; 4];
            v.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
            Some(v)
        }
        Key::Char(_) => None,
    }
}

/// Pasted text: inside the markers of bracketed paste when the program
/// asked for them (the shell then does not run each line as it comes).
///
/// Its control characters are left out, but for tabs and lines: a text copied
/// from a page can hide the mark that ends a paste, cut in two so that taking
/// it out makes another, or a key such as Ctrl+C, then a command that runs.
pub fn paste(text: &str, bracketed: bool) -> Vec<u8> {
    let text = text.replace("\r\n", "\r").replace('\n', "\r");
    let text: String = text
        .chars()
        .filter(|c| !c.is_control() || matches!(c, '\r' | '\t'))
        .collect();
    if bracketed {
        format!("\x1b[200~{text}\x1b[201~").into_bytes()
    } else {
        text.into_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Mods = Mods {
        shift: false,
        ctrl: false,
        alt: false,
    };
    const CTRL: Mods = Mods {
        shift: false,
        ctrl: true,
        alt: false,
    };
    const ALT: Mods = Mods {
        shift: false,
        ctrl: false,
        alt: true,
    };

    fn e(key: Key, mods: Mods) -> Vec<u8> {
        encode(key, mods, false).unwrap()
    }

    #[test]
    fn plain_keys() {
        assert_eq!(e(Key::Enter, NONE), b"\r");
        assert_eq!(e(Key::Backspace, NONE), [0x7f]);
        assert_eq!(e(Key::Tab, NONE), b"\t");
        assert_eq!(
            e(
                Key::Tab,
                Mods {
                    shift: true,
                    ..NONE
                }
            ),
            b"\x1b[Z"
        );
        assert_eq!(e(Key::Up, NONE), b"\x1b[A");
        assert_eq!(encode(Key::Up, NONE, true).unwrap(), b"\x1bOA");
        assert_eq!(e(Key::Delete, NONE), b"\x1b[3~");
        assert_eq!(e(Key::F(1), NONE), b"\x1bOP");
        assert_eq!(e(Key::F(5), NONE), b"\x1b[15~");
        assert_eq!(e(Key::F(12), NONE), b"\x1b[24~");
    }

    #[test]
    fn modifiers() {
        assert_eq!(e(Key::Right, CTRL), b"\x1b[1;5C");
        assert_eq!(e(Key::Left, ALT), b"\x1b[1;3D");
        assert_eq!(e(Key::PageUp, CTRL), b"\x1b[5;5~");
        assert_eq!(e(Key::Char('c'), CTRL), [3]);
        assert_eq!(e(Key::Char('D'), CTRL), [4]);
        assert_eq!(e(Key::Char('['), CTRL), [0x1b]);
        assert_eq!(e(Key::Char(' '), CTRL), [0]);
        assert_eq!(e(Key::Char('b'), ALT), b"\x1bb");
        assert_eq!(e(Key::Backspace, ALT), [0x1b, 0x7f]);
        assert_eq!(encode(Key::Char('a'), NONE, false), None);
    }

    #[test]
    fn pasting() {
        assert_eq!(paste("a\nb", false), b"a\rb");
        assert_eq!(paste("ls", true), b"\x1b[200~ls\x1b[201~");
        assert_eq!(paste("a\tb\r\nc", true), b"\x1b[200~a\tb\rc\x1b[201~");
        // The end of the paste, cut in two around another; the short form of
        // Escape and its bracket; keys.
        for hidden in [
            "x\x1b[201~y",
            "x\x1b[20\x1b[201~1~y",
            "x\u{9b}201~y",
            "x\x03\x04\x7fy",
        ] {
            let sent = String::from_utf8(paste(hidden, true)).unwrap();
            let inside = sent
                .strip_prefix("\x1b[200~")
                .and_then(|s| s.strip_suffix("\x1b[201~"))
                .unwrap();
            assert!(!inside.contains(char::is_control), "{hidden:?}: {sent:?}");
            let alone = String::from_utf8(paste(hidden, false)).unwrap();
            assert!(!alone.contains(char::is_control), "{hidden:?}: {alone:?}");
        }
    }
}
