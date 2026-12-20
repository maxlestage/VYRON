//! Keyboard shortcuts, written as text in the settings.
//!
//! A shortcut is modifiers and a key joined with `+`: `Mod+Shift+P`, `Ctrl+Tab`,
//! `F5`. `Mod` is Command on macOS and Control on Windows and Linux, so one
//! setting works everywhere.

use std::fmt;
use std::str::FromStr;

/// A keyboard shortcut: modifiers and one key.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Shortcut {
    /// Command on macOS, Control elsewhere.
    pub command: bool,
    /// Control, on every system (also on macOS).
    pub ctrl: bool,
    /// Shift.
    pub shift: bool,
    /// Alt (Option on macOS).
    pub alt: bool,
    /// The key, by its name: `A`, `0`, `F5`, `Tab`, `Plus`, `Comma`…
    pub key: String,
}

/// The text is not a shortcut.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShortcutError {
    /// Nothing was written.
    Empty,
    /// Only modifiers, no key.
    MissingKey,
    /// Two keys, such as `A+B`.
    TwoKeys(String),
    /// A key that VYRON does not know.
    UnknownKey(String),
}

impl fmt::Display for ShortcutError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ShortcutError::Empty => f.write_str("the shortcut is empty"),
            ShortcutError::MissingKey => f.write_str("the shortcut has modifiers but no key"),
            ShortcutError::TwoKeys(k) => write!(f, "the shortcut has two keys (`{k}`)"),
            ShortcutError::UnknownKey(k) => write!(f, "unknown key `{k}`"),
        }
    }
}

impl std::error::Error for ShortcutError {}

/// The symbols of the labels of macOS: its modifiers (⌃ ⌥ ⇧ ⌘) and the keys
/// it draws (the arrows, return, delete…). The fonts of the interface have
/// a glyph for each one.
pub const MAC_KEY_GLYPHS: &str = "⌃⌥⇧⌘↑↓←→↩⌫⌦⎋⇥⇞⇟↖↘";

/// The keys a shortcut can use, besides letters, digits and F1 to F24.
pub const NAMED_KEYS: &[&str] = &[
    "Tab",
    "Enter",
    "Escape",
    "Space",
    "Backspace",
    "Delete",
    "Insert",
    "Home",
    "End",
    "PageUp",
    "PageDown",
    "Up",
    "Down",
    "Left",
    "Right",
    "Plus",
    "Minus",
    "Equals",
    "Comma",
    "Period",
    "Slash",
    "Backslash",
    "Semicolon",
    "Backtick",
    "OpenBracket",
    "CloseBracket",
];

fn normalize_key(key: &str) -> Option<String> {
    let mut chars = key.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        if c.is_ascii_alphanumeric() {
            return Some(c.to_ascii_uppercase().to_string());
        }
        return match c {
            '+' => Some("Plus".into()),
            '-' => Some("Minus".into()),
            '=' => Some("Equals".into()),
            ',' => Some("Comma".into()),
            '.' => Some("Period".into()),
            '/' => Some("Slash".into()),
            ';' => Some("Semicolon".into()),
            '`' => Some("Backtick".into()),
            _ => None,
        };
    }
    if let Some(n) = key
        .strip_prefix(['F', 'f'])
        .and_then(|n| n.parse::<u8>().ok())
        && (1..=24).contains(&n)
    {
        return Some(format!("F{n}"));
    }
    let lower = key.to_ascii_lowercase();
    let alias = match lower.as_str() {
        "esc" => "escape",
        "return" => "enter",
        "del" => "delete",
        "pgup" => "pageup",
        "pgdown" => "pagedown",
        "arrowup" => "up",
        "arrowdown" => "down",
        "arrowleft" => "left",
        "arrowright" => "right",
        other => other,
    };
    NAMED_KEYS
        .iter()
        .find(|k| k.to_ascii_lowercase() == alias)
        .map(|k| (*k).to_owned())
}

impl FromStr for Shortcut {
    type Err = ShortcutError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let s = s.trim();
        if s.is_empty() {
            return Err(ShortcutError::Empty);
        }
        let mut shortcut = Shortcut {
            command: false,
            ctrl: false,
            shift: false,
            alt: false,
            key: String::new(),
        };
        // "Mod++" is Mod and the key +: split on `+` but keep a trailing one.
        let mut parts: Vec<&str> = s.split('+').map(str::trim).collect();
        if s.ends_with("++") || s == "+" {
            parts.retain(|p| !p.is_empty());
            parts.push("+");
        }
        for part in parts {
            match part.to_ascii_lowercase().as_str() {
                "mod" | "cmd" | "command" | "super" | "meta" => shortcut.command = true,
                "ctrl" | "control" => shortcut.ctrl = true,
                "shift" => shortcut.shift = true,
                "alt" | "option" | "opt" => shortcut.alt = true,
                "" => return Err(ShortcutError::MissingKey),
                _ => {
                    if !shortcut.key.is_empty() {
                        return Err(ShortcutError::TwoKeys(part.to_owned()));
                    }
                    shortcut.key = normalize_key(part)
                        .ok_or_else(|| ShortcutError::UnknownKey(part.to_owned()))?;
                }
            }
        }
        if shortcut.key.is_empty() {
            return Err(ShortcutError::MissingKey);
        }
        Ok(shortcut)
    }
}

impl Shortcut {
    /// The shortcut as the user reads it on this system: `⌘⇧P` on macOS,
    /// `Ctrl+Shift+P` elsewhere.
    pub fn label(&self, mac: bool) -> String {
        let key = match self.key.as_str() {
            "Plus" => "+",
            "Minus" => "-",
            "Comma" => ",",
            "Period" => ".",
            "Equals" => "=",
            "Slash" => "/",
            "Backslash" => "\\",
            "Semicolon" => ";",
            "Backtick" => "`",
            "OpenBracket" => "[",
            "CloseBracket" => "]",
            // The keys of a Mac, as its menus draw them.
            "Up" if mac => "↑",
            "Down" if mac => "↓",
            "Left" if mac => "←",
            "Right" if mac => "→",
            "Enter" if mac => "↩",
            "Backspace" if mac => "⌫",
            "Delete" if mac => "⌦",
            "Escape" if mac => "⎋",
            "Tab" if mac => "⇥",
            "PageUp" if mac => "⇞",
            "PageDown" if mac => "⇟",
            "Home" if mac => "↖",
            "End" if mac => "↘",
            other => other,
        };
        if mac {
            let mut s = String::new();
            if self.ctrl {
                s.push('⌃');
            }
            if self.alt {
                s.push('⌥');
            }
            if self.shift {
                s.push('⇧');
            }
            if self.command {
                s.push('⌘');
            }
            s.push_str(key);
            s
        } else {
            let mut parts = Vec::new();
            if self.command || self.ctrl {
                parts.push("Ctrl");
            }
            if self.alt {
                parts.push("Alt");
            }
            if self.shift {
                parts.push("Shift");
            }
            parts.push(key);
            parts.join("+")
        }
    }
}

impl fmt::Display for Shortcut {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.command {
            f.write_str("Mod+")?;
        }
        if self.ctrl {
            f.write_str("Ctrl+")?;
        }
        if self.alt {
            f.write_str("Alt+")?;
        }
        if self.shift {
            f.write_str("Shift+")?;
        }
        f.write_str(&self.key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(s: &str) -> Shortcut {
        s.parse().unwrap()
    }

    #[test]
    fn reads_modifiers_and_keys() {
        let s = parse("Mod+Shift+p");
        assert!(s.command && s.shift && !s.alt && !s.ctrl);
        assert_eq!(s.key, "P");
        assert_eq!(parse("ctrl + tab").key, "Tab");
        assert_eq!(parse("F5").key, "F5");
        assert_eq!(parse("Cmd+,").key, "Comma");
        assert_eq!(parse("Mod++").key, "Plus");
        assert_eq!(parse("Alt+Esc").key, "Escape");
    }

    #[test]
    fn refuses_what_is_not_a_shortcut() {
        assert_eq!("".parse::<Shortcut>(), Err(ShortcutError::Empty));
        assert_eq!(
            "Mod+Shift".parse::<Shortcut>(),
            Err(ShortcutError::MissingKey)
        );
        assert!(matches!(
            "A+B".parse::<Shortcut>(),
            Err(ShortcutError::TwoKeys(_))
        ));
        assert!(matches!(
            "Mod+Banana".parse::<Shortcut>(),
            Err(ShortcutError::UnknownKey(_))
        ));
        assert!(matches!(
            "F25".parse::<Shortcut>(),
            Err(ShortcutError::UnknownKey(_))
        ));
    }

    #[test]
    fn writes_back_what_it_reads() {
        for s in ["Mod+Shift+P", "Ctrl+Tab", "Mod+Alt+S", "F12", "Mod+Plus"] {
            assert_eq!(parse(s).to_string(), s);
            assert_eq!(parse(&parse(s).to_string()), parse(s));
        }
    }

    #[test]
    fn labels_follow_the_system() {
        assert_eq!(parse("Mod+Shift+P").label(true), "⇧⌘P");
        assert_eq!(parse("Mod+Shift+P").label(false), "Ctrl+Shift+P");
        assert_eq!(parse("Mod+Plus").label(false), "Ctrl++");
    }

    /// On a Mac the keys are drawn as its menus draw them, not written in
    /// English: ⌥↑ and not ⌥Up, ⌘↩ and not ⌘Enter.
    #[test]
    fn a_mac_draws_its_keys() {
        assert_eq!(parse("Alt+Up").label(true), "⌥↑");
        assert_eq!(parse("Alt+Shift+Down").label(true), "⌥⇧↓");
        assert_eq!(parse("Mod+Enter").label(true), "⌘↩");
        assert_eq!(parse("Mod+Shift+Enter").label(true), "⇧⌘↩");
        assert_eq!(parse("Ctrl+G").label(true), "⌃G");
        assert_eq!(parse("Mod+Backspace").label(true), "⌘⌫");
        // Elsewhere the names stay.
        assert_eq!(parse("Alt+Up").label(false), "Alt+Up");
        assert_eq!(parse("Mod+Enter").label(false), "Ctrl+Enter");
        // A key that is a sign is written as the sign.
        assert_eq!(parse("Mod+Backslash").label(false), "Ctrl+\\");
        assert_eq!(parse("Mod+OpenBracket").label(true), "⌘[");
        // Every symbol a Mac label can hold is in the list the fonts cover.
        for key in NAMED_KEYS {
            let label = parse(&format!("Ctrl+Alt+Shift+Mod+{key}")).label(true);
            for c in label.chars().filter(|c| !c.is_ascii()) {
                assert!(MAC_KEY_GLYPHS.contains(c), "{c} in {label}");
            }
        }
    }
}
