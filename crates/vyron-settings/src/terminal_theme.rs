//! The themes of the terminal: palettes well known from other terminals, that
//! may be chosen without changing the theme of VYRON.
//!
//! They are written in `terminal/themes.toml`, in this crate. The themes of VYRON, and
//! those the person or an extension adds, may dress the terminal as well: who
//! wants colors of their own writes a theme as usual.

use crate::theme::{Color, ThemeKind};
use serde::Deserialize;
use std::sync::OnceLock;

/// The colors of a terminal, under the name they are known by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalTheme {
    /// Its name.
    pub name: String,
    /// Dark or light.
    pub kind: ThemeKind,
    /// The text.
    pub text: Color,
    /// Behind the text.
    pub background: Color,
    /// The caret.
    pub caret: Color,
    /// Behind the selected text.
    pub selection: Color,
    /// Black, red, green, yellow, blue, magenta, cyan, white, then their
    /// bright forms.
    pub ansi: [Color; 16],
    /// Whether a bold text takes the bright form of its color. Not where the
    /// bright forms are the greys of the palette, as in Solarized: the folders
    /// that `ls` writes in bold would lose their color.
    pub bold_is_bright: bool,
}

/// The same, as the file of the repository writes it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Written {
    name: String,
    kind: ThemeKind,
    text: String,
    background: String,
    caret: String,
    selection: String,
    normal: [String; 8],
    bright: [String; 8],
    #[serde(default = "usual")]
    bold_is_bright: bool,
}

fn usual() -> bool {
    true
}

#[derive(Deserialize)]
struct File {
    theme: Vec<Written>,
}

/// The file of the repository.
const FILE: &str = include_str!("../terminal/themes.toml");

fn made(w: Written) -> Result<TerminalTheme, String> {
    let mut ansi = [Color::rgb(0, 0, 0); 16];
    for (to, from) in ansi.iter_mut().zip(w.normal.iter().chain(&w.bright)) {
        *to = from.parse()?;
    }
    Ok(TerminalTheme {
        name: w.name,
        kind: w.kind,
        text: w.text.parse()?,
        background: w.background.parse()?,
        caret: w.caret.parse()?,
        selection: w.selection.parse()?,
        ansi,
        bold_is_bright: w.bold_is_bright,
    })
}

fn read(text: &str) -> Result<Vec<TerminalTheme>, String> {
    let file: File = toml::from_str(text).map_err(|e| e.message().to_owned())?;
    file.theme.into_iter().map(made).collect()
}

impl TerminalTheme {
    /// Every palette, the dark ones first. One file that could not be read
    /// would leave none: the test `the_palettes_are_complete` counts them.
    pub fn all() -> &'static [TerminalTheme] {
        static ALL: OnceLock<Vec<TerminalTheme>> = OnceLock::new();
        ALL.get_or_init(|| read(FILE).unwrap_or_default())
    }

    /// The one of this name.
    pub fn get(name: &str) -> Option<&'static TerminalTheme> {
        Self::all().iter().find(|t| t.name == name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How far apart two colors are for the eye: 1 is the same, 21 is black
    /// on white (the ratio of WCAG).
    fn contrast(a: Color, b: Color) -> f64 {
        let light = |c: Color| {
            let part = |v: u8| {
                let v = f64::from(v) / 255.0;
                if v <= 0.040_45 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * part(c.r) + 0.7152 * part(c.g) + 0.0722 * part(c.b)
        };
        let (a, b) = (light(a), light(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn the_palettes_are_complete() {
        let all = read(FILE).unwrap();
        assert_eq!(all.len(), 33);
        assert_eq!(TerminalTheme::all(), all);
        for theme in &all {
            let same = all.iter().filter(|t| t.name == theme.name).count();
            assert_eq!(same, 1, "{} is there twice", theme.name);
            assert_eq!(TerminalTheme::get(&theme.name), Some(theme));
        }
        assert_eq!(TerminalTheme::get("Nobody"), None);
    }

    /// The name says dark or light as the eye does, and the text is read.
    #[test]
    fn the_palettes_are_read_without_effort() {
        for t in TerminalTheme::all() {
            let dark = contrast(t.background, Color::rgb(0, 0, 0)) < 4.0;
            assert_eq!(dark, t.kind == ThemeKind::Dark, "{}", t.name);
            // Solarized is soft on purpose: 4.1.
            let text = contrast(t.text, t.background);
            assert!(text >= 4.0, "{}: the text, {text:.1}", t.name);
            // The bright black writes what counts less, as what a shell
            // proposes: less seen, and still seen.
            let quiet = contrast(t.ansi[8], t.background);
            assert!(quiet >= 1.5, "{}: the bright black, {quiet:.1}", t.name);
            assert_ne!(t.selection, t.background, "{}", t.name);
            assert_ne!(t.caret, t.background, "{}", t.name);
        }
    }

    #[test]
    fn a_palette_badly_written_says_why() {
        let whole = FILE.split("[[theme]]").nth(1).unwrap();
        let of = |text: String| read(&format!("[[theme]]{text}"));
        assert_eq!(of(whole.to_owned()).unwrap().len(), 1);
        let why = of(whole.replacen("#282a36", "282a36", 1)).unwrap_err();
        assert!(why.contains("282a36"), "{why}");
        assert!(of(whole.replacen("\"#21222c\", ", "", 1)).is_err());
        assert!(of(whole.replacen("caret", "carot", 1)).is_err());
    }
}
