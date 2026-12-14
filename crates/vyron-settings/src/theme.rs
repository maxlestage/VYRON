//! The themes of VYRON.
//!
//! A theme is a TOML file: a name, a kind (dark or light) and colors. A theme
//! can extend another one and only write the colors it changes. The built-in
//! themes live in the `themes/` folder of the repository; the user adds their
//! own in the themes folder of their settings.

use serde::Deserialize;
use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;
use std::str::FromStr;

/// A color, with its opacity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Color {
    /// Red.
    pub r: u8,
    /// Green.
    pub g: u8,
    /// Blue.
    pub b: u8,
    /// Opacity: 255 is opaque.
    pub a: u8,
}

impl Color {
    /// An opaque color.
    pub const fn rgb(r: u8, g: u8, b: u8) -> Color {
        Color { r, g, b, a: 255 }
    }
}

impl FromStr for Color {
    type Err = String;

    /// Reads `#rgb`, `#rrggbb` or `#rrggbbaa`.
    fn from_str(s: &str) -> Result<Color, String> {
        let hex = s
            .strip_prefix('#')
            .ok_or_else(|| format!("`{s}` is not a color (write it #rrggbb)"))?;
        let digit = |i: usize, n: usize| {
            u8::from_str_radix(&hex[i..i + n], 16).map_err(|_| format!("`{s}` is not a color"))
        };
        if !hex.is_ascii() {
            return Err(format!("`{s}` is not a color"));
        }
        match hex.len() {
            3 => Ok(Color::rgb(
                digit(0, 1)? * 17,
                digit(1, 1)? * 17,
                digit(2, 1)? * 17,
            )),
            6 => Ok(Color::rgb(digit(0, 2)?, digit(2, 2)?, digit(4, 2)?)),
            8 => Ok(Color {
                r: digit(0, 2)?,
                g: digit(2, 2)?,
                b: digit(4, 2)?,
                a: digit(6, 2)?,
            }),
            _ => Err(format!("`{s}` is not a color (write it #rrggbb)")),
        }
    }
}

impl fmt::Display for Color {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{:02x}{:02x}{:02x}", self.r, self.g, self.b)?;
        if self.a != 255 {
            write!(f, "{:02x}", self.a)?;
        }
        Ok(())
    }
}

/// Whether a theme is dark or light.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeKind {
    /// Light text on a dark background.
    Dark,
    /// Dark text on a light background.
    Light,
}

macro_rules! colors {
    ($($name:ident: $doc:literal),* $(,)?) => {
        /// The colors of a theme.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub struct ThemeColors {
            $(#[doc = $doc] pub $name: Color,)*
        }

        impl ThemeColors {
            /// The names of the colors, as written in a theme file.
            pub const NAMES: &'static [&'static str] = &[$(stringify!($name)),*];

            fn set(&mut self, name: &str, color: Color) -> bool {
                match name {
                    $(stringify!($name) => self.$name = color,)*
                    _ => return false,
                }
                true
            }

            fn from_map(map: &BTreeMap<String, Color>) -> Option<ThemeColors> {
                Some(ThemeColors { $($name: *map.get(stringify!($name))?,)* })
            }
        }
    };
}

colors! {
    background: "The background of the editor.",
    surface: "The background of the sidebars and the panels.",
    surface_alt: "The background of the bars (top, status, tabs).",
    border: "The lines between the parts of the window.",
    text: "The text.",
    text_muted: "Secondary text.",
    accent: "The color of VYRON: buttons, the active tab, links.",
    accent_text: "Text on the accent color.",
    selection: "Selected text.",
    caret: "The caret.",
    line_highlight: "The line of the caret.",
    gutter: "Line numbers.",
    gutter_active: "The number of the line of the caret.",
    error: "Errors.",
    warning: "Warnings.",
    success: "Success.",
    info: "Information.",
}

/// A theme: a name, a kind, colors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Theme {
    /// The name, as shown in the preferences.
    pub name: String,
    /// Dark or light.
    pub kind: ThemeKind,
    /// The colors.
    pub colors: ThemeColors,
    /// The colors of the code, by kind (`keyword`, `string`, `bracket1`…);
    /// a kind without a color takes one made from the colors of the theme.
    pub syntax: BTreeMap<String, Color>,
}

/// The kinds of code a theme can color, in its `[syntax]` table.
pub const SYNTAX_NAMES: &[&str] = &[
    "text",
    "keyword",
    "control",
    "operator",
    "punctuation",
    "bracket1",
    "bracket2",
    "bracket3",
    "type",
    "builtin",
    "function",
    "function_definition",
    "method",
    "property",
    "parameter",
    "variable",
    "namespace",
    "constant",
    "number",
    "string",
    "escape",
    "interpolation",
    "comment",
    "doc_comment",
    "todo",
    "macro",
    "attribute",
    "lifetime",
    "tag",
    "heading",
    "emphasis",
    "strong",
    "link",
    "url",
    "code",
    "quote",
    "key",
];

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ThemeFile {
    name: String,
    kind: Option<ThemeKind>,
    extends: Option<String>,
    #[serde(default)]
    colors: BTreeMap<String, String>,
    #[serde(default)]
    syntax: BTreeMap<String, String>,
}

const BUILT_IN: [&str; 35] = [
    include_str!("../../../themes/vyron-dark.toml"),
    include_str!("../../../themes/vyron-light.toml"),
    include_str!("../../../themes/vyron-ember.toml"),
    include_str!("../../../themes/vyron-aurora.toml"),
    include_str!("../../../themes/vyron-nuit.toml"),
    include_str!("../../../themes/vyron-aube.toml"),
    include_str!("../../../themes/vyron-neon.toml"),
    include_str!("../../../themes/vyron-papier.toml"),
    include_str!("../../../themes/vyron-foret.toml"),
    include_str!("../../../themes/vyron-abyss.toml"),
    include_str!("../../../themes/vyron-nebula.toml"),
    include_str!("../../../themes/vyron-sylve.toml"),
    include_str!("../../../themes/vyron-dune.toml"),
    include_str!("../../../themes/vyron-sakura.toml"),
    include_str!("../../../themes/vyron-ocean.toml"),
    include_str!("../../../themes/vyron-carbone.toml"),
    include_str!("../../../themes/vyron-graphite.toml"),
    include_str!("../../../themes/vyron-ardoise.toml"),
    include_str!("../../../themes/vyron-crepuscule.toml"),
    include_str!("../../../themes/vyron-givre.toml"),
    include_str!("../../../themes/vyron-contraste.toml"),
    include_str!("../../../themes/vyron-volcan.toml"),
    include_str!("../../../themes/vyron-cacao.toml"),
    include_str!("../../../themes/vyron-bordeaux.toml"),
    include_str!("../../../themes/vyron-phosphore.toml"),
    include_str!("../../../themes/vyron-encre.toml"),
    include_str!("../../../themes/vyron-prisme.toml"),
    include_str!("../../../themes/vyron-lavande.toml"),
    include_str!("../../../themes/vyron-menthe.toml"),
    include_str!("../../../themes/vyron-corail.toml"),
    include_str!("../../../themes/vyron-brume.toml"),
    include_str!("../../../themes/ayu-dark.toml"),
    include_str!("../../../themes/ayu-mirage.toml"),
    include_str!("../../../themes/ayu-light.toml"),
    include_str!("../../../themes/dracula.toml"),
];

/// Every theme VYRON can use.
#[derive(Debug, Clone)]
pub struct ThemeSet {
    themes: Vec<Theme>,
}

impl ThemeSet {
    /// The built-in themes only.
    pub fn built_in() -> ThemeSet {
        let mut set = ThemeSet { themes: Vec::new() };
        for text in BUILT_IN {
            // One that could not be read would be missing from the names the
            // test `the_built_in_themes_are_complete` lists.
            let _ = set.add_text(text);
        }
        set
    }

    /// The built-in themes and those of a folder, with the problems met.
    pub fn load(folder: &Path) -> (ThemeSet, Vec<String>) {
        let mut set = ThemeSet::built_in();
        let mut problems = Vec::new();
        let Ok(entries) = std::fs::read_dir(folder) else {
            return (set, problems);
        };
        let mut files: Vec<_> = entries
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "toml"))
            .collect();
        files.sort();
        for path in files {
            let result = std::fs::read_to_string(&path)
                .map_err(|e| e.to_string())
                .and_then(|text| set.add_text(&text));
            if let Err(e) = result {
                problems.push(format!("{}: {e}", path.display()));
            }
        }
        (set, problems)
    }

    /// Adds a theme written in TOML; one with the same name is replaced.
    pub fn add_text(&mut self, text: &str) -> Result<(), String> {
        let file: ThemeFile = toml::from_str(text).map_err(|e| e.message().to_owned())?;
        let base = match &file.extends {
            Some(parent) => Some(
                self.get(parent)
                    .ok_or_else(|| format!("the theme `{parent}` to extend does not exist"))?
                    .clone(),
            ),
            None => None,
        };
        let mut parsed = BTreeMap::new();
        for (name, value) in &file.colors {
            if !ThemeColors::NAMES.contains(&name.as_str()) {
                return Err(format!(
                    "unknown color `{name}` (the colors are: {})",
                    ThemeColors::NAMES.join(", ")
                ));
            }
            parsed.insert(name.clone(), value.parse::<Color>()?);
        }
        let colors = match &base {
            Some(base) => {
                let mut colors = base.colors;
                for (name, color) in &parsed {
                    colors.set(name, *color);
                }
                colors
            }
            None => ThemeColors::from_map(&parsed).ok_or_else(|| {
                let missing: Vec<_> = ThemeColors::NAMES
                    .iter()
                    .filter(|n| !parsed.contains_key(**n))
                    .copied()
                    .collect();
                format!("missing colors: {} (or use `extends`)", missing.join(", "))
            })?,
        };
        let mut syntax = base.as_ref().map(|b| b.syntax.clone()).unwrap_or_default();
        for (name, value) in &file.syntax {
            if !SYNTAX_NAMES.contains(&name.as_str()) {
                return Err(format!(
                    "unknown kind of code `{name}` (the kinds are: {})",
                    SYNTAX_NAMES.join(", ")
                ));
            }
            syntax.insert(name.clone(), value.parse::<Color>()?);
        }
        let kind = file
            .kind
            .or(base.as_ref().map(|b| b.kind))
            .ok_or("a theme needs a `kind`: \"dark\" or \"light\"")?;
        let theme = Theme {
            name: file.name,
            kind,
            colors,
            syntax,
        };
        match self.themes.iter_mut().find(|t| t.name == theme.name) {
            Some(existing) => *existing = theme,
            None => self.themes.push(theme),
        }
        Ok(())
    }

    /// The theme of this name.
    pub fn get(&self, name: &str) -> Option<&Theme> {
        self.themes.iter().find(|t| t.name == name)
    }

    /// The theme of this name, or the first one.
    pub fn get_or_default(&self, name: &str) -> &Theme {
        self.get(name).unwrap_or(&self.themes[0])
    }

    /// Every theme, in order.
    pub fn all(&self) -> &[Theme] {
        &self.themes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_colors() {
        assert_eq!("#fff".parse::<Color>(), Ok(Color::rgb(255, 255, 255)));
        assert_eq!("#8b7cff".parse::<Color>(), Ok(Color::rgb(0x8b, 0x7c, 0xff)));
        assert_eq!("#8b7cff45".parse::<Color>().unwrap().a, 0x45);
        assert!("8b7cff".parse::<Color>().is_err());
        assert!("#12345".parse::<Color>().is_err());
        assert!("#zzzzzz".parse::<Color>().is_err());
        assert!("#ééé".parse::<Color>().is_err());
        assert_eq!(
            Color {
                r: 1,
                g: 2,
                b: 3,
                a: 4
            }
            .to_string(),
            "#01020304"
        );
    }

    #[test]
    fn the_built_in_themes_are_complete() {
        let set = ThemeSet::built_in();
        let names: Vec<_> = set.all().iter().map(|t| t.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "VYRON Dark",
                "VYRON Light",
                "VYRON Ember",
                "VYRON Aurora",
                "VYRON Nuit",
                "VYRON Aube",
                "VYRON Néon",
                "VYRON Papier",
                "VYRON Forêt",
                "VYRON Abyss",
                "VYRON Nebula",
                "VYRON Sylve",
                "VYRON Dune",
                "VYRON Sakura",
                "VYRON Océan",
                "VYRON Carbone",
                "VYRON Graphite",
                "VYRON Ardoise",
                "VYRON Crépuscule",
                "VYRON Givre",
                "VYRON Contraste",
                "VYRON Volcan",
                "VYRON Cacao",
                "VYRON Bordeaux",
                "VYRON Phosphore",
                "VYRON Encre",
                "VYRON Prisme",
                "VYRON Lavande",
                "VYRON Menthe",
                "VYRON Corail",
                "VYRON Brume",
                "Ayu Dark",
                "Ayu Mirage",
                "Ayu Light",
                "Dracula",
            ]
        );
        for theme in set.all() {
            for name in SYNTAX_NAMES {
                assert!(
                    theme.syntax.contains_key(*name),
                    "{} has no color for {name}",
                    theme.name
                );
            }
        }
        let aurora = set.get("VYRON Aurora").unwrap();
        let dark = set.get("VYRON Dark").unwrap();
        assert_eq!(aurora.kind, ThemeKind::Dark);
        assert_eq!(
            aurora.colors.text, dark.colors.text,
            "taken from VYRON Dark"
        );
        assert_ne!(aurora.colors.accent, dark.colors.accent);
    }

    /// The contrast of two colors, from 1 to 21 (WCAG).
    fn contrast(a: Color, b: Color) -> f32 {
        let lum = |c: Color| {
            let ch = |v: u8| {
                let v = v as f32 / 255.0;
                if v <= 0.03928 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * ch(c.r) + 0.7152 * ch(c.g) + 0.0722 * ch(c.b)
        };
        let (x, y) = (lum(a), lum(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    #[test]
    fn every_built_in_theme_can_be_read_for_hours() {
        let mut problems = Vec::new();
        for theme in ThemeSet::built_in().all() {
            let bg = theme.colors.background;
            let text = contrast(theme.colors.text, bg);
            if text < 4.5 {
                problems.push(format!("{}: text {text:.1}", theme.name));
            }
            for (name, color) in &theme.syntax {
                // Comments and punctuation may be quiet, never invisible.
                let quiet = matches!(
                    name.as_str(),
                    "comment" | "doc_comment" | "punctuation" | "quote"
                );
                // The themes of others keep their own colors, Ayu Light's
                // pastels included: only VYRON's are held to 3:1.
                let own = theme.name.starts_with("VYRON");
                let least = match (own, quiet) {
                    (true, false) => 3.0,
                    (true, true) => 2.2,
                    (false, _) => 1.8,
                };
                let c = contrast(*color, bg);
                if c < least {
                    problems.push(format!("{}: {name} {c:.1}", theme.name));
                }
            }
        }
        assert!(problems.is_empty(), "{problems:#?}");
    }

    #[test]
    fn user_themes_extend_and_report_problems() {
        let dir = std::env::temp_dir().join(format!("vyron-themes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("a.toml"),
            "name = \"Mine\"\nextends = \"VYRON Light\"\n[colors]\naccent = \"#ff0000\"\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("b.toml"),
            "name = \"Bad\"\nextends = \"VYRON Dark\"\n[colors]\naccnt = \"#ff0000\"\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("c.toml"),
            "name = \"Partial\"\nkind = \"dark\"\n[colors]\ntext = \"#fff\"\n",
        )
        .unwrap();
        let (set, problems) = ThemeSet::load(&dir);
        let mine = set.get("Mine").unwrap();
        assert_eq!(mine.kind, ThemeKind::Light);
        assert_eq!(mine.colors.accent, Color::rgb(255, 0, 0));
        assert_eq!(problems.len(), 2, "{problems:?}");
        assert!(problems[0].contains("accnt"));
        assert!(problems[1].contains("missing colors"));
        assert_eq!(set.get_or_default("Nope").name, "VYRON Dark");
    }
}
