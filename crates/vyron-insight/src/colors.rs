//! Color Studio: the colours written in the code of a project, gathered in
//! one palette; those so close they should be one, the CSS rules whose
//! text is hard to read on its background (WCAG contrast), and the
//! colours that a CSS variable already names.

use regex::Regex;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, Ordering};
use vyron_filesystem::exclude::Exclude;

/// A colour: red, green, blue, and how opaque it is (0 to 1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Color {
    /// Red.
    pub r: u8,
    /// Green.
    pub g: u8,
    /// Blue.
    pub b: u8,
    /// Opacity, from 0 to 1.
    pub a: f32,
}

impl Color {
    /// An opaque colour.
    pub const fn rgb(r: u8, g: u8, b: u8) -> Color {
        Color { r, g, b, a: 1.0 }
    }

    /// `#1e90ff`, or `#1e90ff80` when not opaque.
    pub fn hex(self) -> String {
        if self.a >= 0.999 {
            format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
        } else {
            format!(
                "#{:02x}{:02x}{:02x}{:02x}",
                self.r,
                self.g,
                self.b,
                (self.a * 255.0).round() as u8
            )
        }
    }

    /// `rgb(30, 144, 255)` or `rgba(30, 144, 255, 0.5)`.
    pub fn css_rgb(self) -> String {
        if self.a >= 0.999 {
            format!("rgb({}, {}, {})", self.r, self.g, self.b)
        } else {
            format!(
                "rgba({}, {}, {}, {})",
                self.r,
                self.g,
                self.b,
                (self.a * 100.0).round() / 100.0
            )
        }
    }

    /// Hue (0–360), saturation and lightness (0–100).
    pub fn hsl(self) -> (f32, f32, f32) {
        let (r, g, b) = (
            f32::from(self.r) / 255.0,
            f32::from(self.g) / 255.0,
            f32::from(self.b) / 255.0,
        );
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let l = (max + min) / 2.0;
        let d = max - min;
        if d < 1e-6 {
            return (0.0, 0.0, l * 100.0);
        }
        let s = d / (1.0 - (2.0 * l - 1.0).abs());
        let h = if max == r {
            60.0 * (((g - b) / d).rem_euclid(6.0))
        } else if max == g {
            60.0 * ((b - r) / d + 2.0)
        } else {
            60.0 * ((r - g) / d + 4.0)
        };
        (h, s * 100.0, l * 100.0)
    }

    /// `hsl(210, 100%, 56%)`.
    pub fn css_hsl(self) -> String {
        let (h, s, l) = self.hsl();
        format!("hsl({}, {}%, {}%)", h.round(), s.round(), l.round())
    }

    /// From hue (degrees), saturation and lightness (0–100).
    pub fn from_hsl(h: f32, s: f32, l: f32, a: f32) -> Color {
        let (s, l) = ((s / 100.0).clamp(0.0, 1.0), (l / 100.0).clamp(0.0, 1.0));
        let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
        let hp = h.rem_euclid(360.0) / 60.0;
        let x = c * (1.0 - (hp % 2.0 - 1.0).abs());
        let (r, g, b) = match hp as u32 {
            0 => (c, x, 0.0),
            1 => (x, c, 0.0),
            2 => (0.0, c, x),
            3 => (0.0, x, c),
            4 => (x, 0.0, c),
            _ => (c, 0.0, x),
        };
        let m = l - c / 2.0;
        let to = |v: f32| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8;
        Color {
            r: to(r),
            g: to(g),
            b: to(b),
            a,
        }
    }

    /// Its relative luminance (WCAG).
    pub fn luminance(self) -> f32 {
        let lin = |c: u8| {
            let c = f32::from(c) / 255.0;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * lin(self.r) + 0.7152 * lin(self.g) + 0.0722 * lin(self.b)
    }

    /// Its coordinates in CIE L*a*b* (D65).
    pub fn lab(self) -> (f32, f32, f32) {
        let lin = |c: u8| {
            let c = f32::from(c) / 255.0;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        let (r, g, b) = (lin(self.r), lin(self.g), lin(self.b));
        let x = (0.4124 * r + 0.3576 * g + 0.1805 * b) / 0.950_47;
        let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        let z = (0.0193 * r + 0.1192 * g + 0.9505 * b) / 1.088_83;
        let f = |t: f32| {
            if t > 0.008_856 {
                t.cbrt()
            } else {
                7.787 * t + 16.0 / 116.0
            }
        };
        let (fx, fy, fz) = (f(x), f(y), f(z));
        (116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz))
    }

    /// How different two colours look (ΔE 1976): under 2.3, the eye can
    /// hardly tell them apart.
    pub fn distance(self, other: Color) -> f32 {
        let (l1, a1, b1) = self.lab();
        let (l2, a2, b2) = other.lab();
        let alpha = (self.a - other.a).abs() * 100.0;
        ((l1 - l2).powi(2) + (a1 - a2).powi(2) + (b1 - b2).powi(2) + alpha.powi(2)).sqrt()
    }

    /// What tells it from the others.
    pub fn key(self) -> String {
        self.hex()
    }
}

/// The contrast between two colours, from 1 to 21 (WCAG 2).
pub fn contrast(a: Color, b: Color) -> f32 {
    let (x, y) = (a.luminance(), b.luminance());
    let (hi, lo) = if x > y { (x, y) } else { (y, x) };
    (hi + 0.05) / (lo + 0.05)
}

/// What a contrast is enough for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Grade {
    /// Under 3: hard to read.
    Fail,
    /// 3 or more: large text only (AA).
    LargeOnly,
    /// 4.5 or more: every text (AA).
    Aa,
    /// 7 or more: every text, enhanced (AAA).
    Aaa,
}

/// The grade of a contrast.
pub fn grade(ratio: f32) -> Grade {
    if ratio >= 7.0 {
        Grade::Aaa
    } else if ratio >= 4.5 {
        Grade::Aa
    } else if ratio >= 3.0 {
        Grade::LargeOnly
    } else {
        Grade::Fail
    }
}

/// How a colour was written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    /// `#1e90ff`.
    Hex,
    /// `rgb(30, 144, 255)`.
    Rgb,
    /// `hsl(210, 100%, 56%)`.
    Hsl,
    /// `from_rgb(30, 144, 255)` (Rust, egui).
    Code,
}

/// A colour written in a file.
#[derive(Debug, Clone, PartialEq)]
pub struct Use {
    /// The file, relative to the project.
    pub file: PathBuf,
    /// Its line, from 0.
    pub line: usize,
    /// Where it starts in the line, in bytes.
    pub column: usize,
    /// As written.
    pub text: String,
    /// The colour.
    pub color: Color,
    /// How it was written.
    pub form: Form,
    /// Whether it is in a style sheet or a component (where `var(--x)`
    /// can be written).
    pub style: bool,
    /// The CSS variable it defines, if it does.
    pub defines: Option<String>,
}

impl Use {
    /// How this colour would be written in its place, the same way.
    pub fn written_as(&self, color: Color) -> String {
        write_color(self.form, &self.text, color)
    }
}

/// How a colour is written in the place of `was`, written as `form`: the
/// same way, capitals kept in `#HEX`.
pub fn write_color(form: Form, was: &str, color: Color) -> String {
    match form {
        Form::Hex => {
            let hex = color.hex();
            if was.chars().any(|c| c.is_ascii_uppercase()) {
                hex.to_uppercase()
            } else {
                hex
            }
        }
        Form::Rgb => color.css_rgb(),
        Form::Hsl => color.css_hsl(),
        Form::Code => {
            let name = was.split('(').next().unwrap_or("from_rgb");
            if name.contains("rgba") {
                format!(
                    "{name}({}, {}, {}, {})",
                    color.r,
                    color.g,
                    color.b,
                    (color.a * 255.0).round() as u8
                )
            } else {
                format!("{name}({}, {}, {})", color.r, color.g, color.b)
            }
        }
    }
}

/// A colour of the palette and where it is written.
#[derive(Debug, Clone, PartialEq)]
pub struct Swatch {
    /// The colour.
    pub color: Color,
    /// Its uses, by index.
    pub uses: Vec<usize>,
    /// The CSS variables that name it.
    pub names: Vec<String>,
}

/// A CSS rule that writes text on a background.
#[derive(Debug, Clone, PartialEq)]
pub struct Pair {
    /// The file.
    pub file: PathBuf,
    /// The line of the rule, from 0.
    pub line: usize,
    /// Its selector.
    pub selector: String,
    /// The text.
    pub fg: Color,
    /// The background.
    pub bg: Color,
    /// Their contrast.
    pub ratio: f32,
}

/// What Color Studio found.
#[derive(Debug, Clone, Default)]
pub struct Studio {
    /// Every colour written.
    pub uses: Vec<Use>,
    /// The palette, the most used first.
    pub swatches: Vec<Swatch>,
    /// Colours so close they should be one: two swatches and how far.
    pub near: Vec<(usize, usize, f32)>,
    /// The rules with text on a background, the worst first.
    pub pairs: Vec<Pair>,
    /// How many files were read.
    pub files: usize,
}

/// Under this, two colours look the same (ΔE 1976).
pub const NEAR: f32 = 3.0;

impl Studio {
    /// The swatch of a colour.
    pub fn swatch_of(&self, color: Color) -> Option<usize> {
        self.swatches
            .iter()
            .position(|s| s.color.key() == color.key())
    }

    /// The colours close to this swatch, and how far.
    pub fn near_of(&self, i: usize) -> Vec<(usize, f32)> {
        self.near
            .iter()
            .filter_map(|&(a, b, d)| {
                if a == i {
                    Some((b, d))
                } else if b == i {
                    Some((a, d))
                } else {
                    None
                }
            })
            .collect()
    }

    /// The uses of a swatch in style files that do not go through the
    /// variable naming it.
    pub fn could_be_var(&self, i: usize) -> Vec<usize> {
        let s = &self.swatches[i];
        if s.names.is_empty() {
            return Vec::new();
        }
        s.uses
            .iter()
            .copied()
            .filter(|&u| self.uses[u].style && self.uses[u].defines.is_none())
            .collect()
    }

    /// The rules whose contrast is under AA for normal text.
    pub fn hard_to_read(&self) -> usize {
        self.pairs.iter().filter(|p| p.ratio < 4.5).count()
    }
}

static HEX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"#([0-9a-fA-F]{8}|[0-9a-fA-F]{6}|[0-9a-fA-F]{3,4})\b").expect("a regex")
});
static RGB: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"\brgba?\(\s*(\d{1,3}(?:\.\d+)?%?)\s*[,\s]\s*(\d{1,3}(?:\.\d+)?%?)\s*[,\s]\s*(\d{1,3}(?:\.\d+)?%?)\s*(?:[,/]\s*(\d*\.?\d+%?)\s*)?\)",
    )
    .expect("a regex")
});
static HSL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"\bhsla?\(\s*(-?\d+(?:\.\d+)?)(?:deg)?\s*[,\s]\s*(\d+(?:\.\d+)?)%\s*[,\s]\s*(\d+(?:\.\d+)?)%\s*(?:[,/]\s*(\d*\.?\d+%?)\s*)?\)",
    )
    .expect("a regex")
});
static CODE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\b(from_rgba?(?:_unmultiplied|_premultiplied)?)\(\s*(\d{1,3})\s*,\s*(\d{1,3})\s*,\s*(\d{1,3})\s*(?:,\s*(\d{1,3})\s*)?\)")
        .expect("a regex")
});
static VAR_DEF: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(--[A-Za-z0-9_-]+)\s*:\s*$").expect("a regex"));
static VAR_USE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"var\(\s*(--[A-Za-z0-9_-]+)").expect("a regex"));

/// The style files: where `#abc` and `var(--x)` are colours.
const STYLE: &[&str] = &[
    "css", "scss", "sass", "less", "styl", "html", "htm", "vue", "svelte", "astro",
];

/// Other files where colours are written.
const OTHER: &[&str] = &[
    "js", "jsx", "ts", "tsx", "mjs", "cjs", "rs", "py", "go", "swift", "kt", "kts", "dart", "java",
    "cs", "json", "toml", "yaml", "yml", "xml", "svg", "lua", "rb", "php", "c", "cpp", "h", "hpp",
    "m", "qml", "xaml", "ini", "conf",
];

fn extension(path: &Path) -> String {
    path.extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
}

/// Whether colours are looked for in this file.
pub fn readable(path: &Path) -> bool {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default();
    if name.contains(".min.") || name.ends_with(".lock") || name == "package-lock.json" {
        return false;
    }
    let e = extension(path);
    STYLE.contains(&e.as_str()) || OTHER.contains(&e.as_str())
}

/// Whether a file is a style sheet or a component.
pub fn is_style(path: &Path) -> bool {
    STYLE.contains(&extension(path).as_str())
}

/// A channel: `128`, or `50%`.
fn channel(s: &str) -> Option<u8> {
    if let Some(p) = s.strip_suffix('%') {
        let v: f32 = p.parse().ok()?;
        return Some((v.clamp(0.0, 100.0) * 2.55).round() as u8);
    }
    let v: f32 = s.parse().ok()?;
    (v <= 255.0).then(|| v.round() as u8)
}

/// An opacity: `0.5`, or `50%`.
fn alpha(s: Option<&str>) -> f32 {
    match s {
        None => 1.0,
        Some(s) => match s.strip_suffix('%') {
            Some(p) => p.parse::<f32>().map_or(1.0, |v| v / 100.0),
            None => s.parse::<f32>().unwrap_or(1.0),
        }
        .clamp(0.0, 1.0),
    }
}

/// A colour from `#rgb`, `#rgba`, `#rrggbb` or `#rrggbbaa`.
pub fn parse_hex(hex: &str) -> Option<Color> {
    let h = hex.trim_start_matches('#');
    let d = |i: usize, n: usize| u8::from_str_radix(&h[i..i + n], 16).ok();
    match h.len() {
        3 | 4 => {
            let one = |i| d(i, 1).map(|v| v * 17);
            Some(Color {
                r: one(0)?,
                g: one(1)?,
                b: one(2)?,
                a: if h.len() == 4 {
                    f32::from(one(3)?) / 255.0
                } else {
                    1.0
                },
            })
        }
        6 | 8 => Some(Color {
            r: d(0, 2)?,
            g: d(2, 2)?,
            b: d(4, 2)?,
            a: if h.len() == 8 {
                f32::from(d(6, 2)?) / 255.0
            } else {
                1.0
            },
        }),
        _ => None,
    }
}

/// The first colour written in a text, as CSS writes it.
pub fn parse_css(text: &str) -> Option<Color> {
    let t = text.trim();
    let named = match t.to_ascii_lowercase().as_str() {
        "white" => Some(Color::rgb(255, 255, 255)),
        "black" => Some(Color::rgb(0, 0, 0)),
        "red" => Some(Color::rgb(255, 0, 0)),
        "gray" | "grey" => Some(Color::rgb(128, 128, 128)),
        "transparent" => Some(Color {
            r: 0,
            g: 0,
            b: 0,
            a: 0.0,
        }),
        _ => None,
    };
    if named.is_some() {
        return named;
    }
    if t.starts_with('#') {
        let first = t
            .split(|c: char| c.is_whitespace() || c == ';' || c == ',')
            .next()?;
        return parse_hex(first);
    }
    let mut found = colors_in(t, true);
    found.sort_by_key(|f| f.0);
    found.into_iter().next().map(|f| f.2)
}

/// The colours of a line: `(start in bytes, text, colour, form)`. With
/// `style`, as in a style sheet: `#fff` too, and not the selectors.
pub fn colors_in(line: &str, style: bool) -> Vec<(usize, String, Color, Form)> {
    let mut out = Vec::new();
    for m in HEX.find_iter(line) {
        let digits = m.as_str().len() - 1;
        let before = line[..m.start()].chars().next_back();
        // `a#b`, `&#123;`, `/#anchor`: not colours.
        if before.is_some_and(|c| c.is_alphanumeric() || matches!(c, '&' | '/' | '#' | '_')) {
            continue;
        }
        // `#123` is an issue in code; three or four digits only in style.
        if digits < 6 && !style {
            continue;
        }
        if style {
            // `#main, #fade {`: selectors, not colours. A colour comes
            // after `:` (a property), `=` (an attribute) or `(`.
            let head = &line[..m.start()];
            let rest = &line[m.end()..];
            let value = head.contains([':', '=', '(']);
            let selector = rest.find('{').is_some_and(|b| !rest[..b].contains(';'));
            if !value || selector {
                continue;
            }
        }
        if let Some(c) = parse_hex(m.as_str()) {
            out.push((m.start(), m.as_str().to_owned(), c, Form::Hex));
        }
    }
    for c in RGB.captures_iter(line) {
        let m = c.get(0).expect("a match");
        if let (Some(r), Some(g), Some(b)) = (channel(&c[1]), channel(&c[2]), channel(&c[3])) {
            let color = Color {
                r,
                g,
                b,
                a: alpha(c.get(4).map(|a| a.as_str())),
            };
            out.push((m.start(), m.as_str().to_owned(), color, Form::Rgb));
        }
    }
    for c in HSL.captures_iter(line) {
        let m = c.get(0).expect("a match");
        let (Ok(h), Ok(s), Ok(l)) = (c[1].parse(), c[2].parse(), c[3].parse()) else {
            continue;
        };
        let color = Color::from_hsl(h, s, l, alpha(c.get(4).map(|a| a.as_str())));
        out.push((m.start(), m.as_str().to_owned(), color, Form::Hsl));
    }
    if !style {
        for c in CODE.captures_iter(line) {
            let m = c.get(0).expect("a match");
            let n = |i: usize| c.get(i).and_then(|v| v.as_str().parse::<u16>().ok());
            let (Some(r), Some(g), Some(b)) = (n(2), n(3), n(4)) else {
                continue;
            };
            if r > 255 || g > 255 || b > 255 {
                continue;
            }
            let a = n(5).map_or(1.0, |a| f32::from(a.min(255) as u8) / 255.0);
            let color = Color {
                r: r as u8,
                g: g as u8,
                b: b as u8,
                a,
            };
            out.push((m.start(), m.as_str().to_owned(), color, Form::Code));
        }
    }
    out
}

/// The colours written in a text.
pub fn read(text: &str, file: &Path) -> Vec<Use> {
    let style = is_style(file);
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate() {
        if line.len() > 2000 {
            continue;
        }
        for (column, written, color, form) in colors_in(line, style) {
            let defines = VAR_DEF.captures(&line[..column]).map(|c| c[1].to_owned());
            out.push(Use {
                file: file.to_path_buf(),
                line: n,
                column,
                text: written,
                color,
                form,
                style,
                defines,
            });
        }
    }
    out
}

/// The rules of a style sheet that set both a text colour and a
/// background, with `var(--x)` read through `vars`.
pub fn pairs(text: &str, file: &Path, vars: &HashMap<String, Color>) -> Vec<Pair> {
    let resolve = |value: &str| -> Option<Color> {
        if let Some(c) = VAR_USE.captures(value) {
            return vars.get(&c[1]).copied();
        }
        parse_css(value)
    };
    let mut out = Vec::new();
    let mut start = 0;
    while let Some(open) = text[start..].find('{').map(|i| i + start) {
        let Some(close) = text[open..].find('}').map(|i| i + open) else {
            break;
        };
        let body = &text[open + 1..close];
        // A nested block (`@media {`): its rules come after.
        if body.contains('{') {
            start = open + 1;
            continue;
        }
        let head_start = text[..open].rfind(['}', ';', '{']).map_or(0, |i| i + 1);
        let mut head = &text[head_start..open];
        // In a component, what comes before `<style>` is not CSS.
        if let Some(style) = head.rfind("<style") {
            head = head[style..].split_once('>').map_or("", |(_, rest)| rest);
        }
        let selector = head.trim().replace(['\n', '\r'], " ");
        let (mut fg, mut bg) = (None, None);
        for decl in body.split(';') {
            let Some((prop, value)) = decl.split_once(':') else {
                continue;
            };
            let value = value.trim().trim_end_matches("!important").trim();
            match prop.trim().to_ascii_lowercase().as_str() {
                "color" => fg = resolve(value).or(fg),
                "background-color" | "background" => bg = resolve(value).or(bg),
                _ => {}
            }
        }
        if let (Some(fg), Some(bg)) = (fg, bg)
            && bg.a > 0.99
            && !selector.starts_with("--")
        {
            let line = text[..open].matches('\n').count();
            out.push(Pair {
                file: file.to_path_buf(),
                line,
                selector,
                fg,
                bg,
                ratio: contrast(fg, bg),
            });
        }
        start = close + 1;
    }
    out
}

/// The most files read.
const MOST_FILES: usize = 20_000;

/// The largest file read.
const LARGEST: u64 = 1024 * 1024;

/// Folders written by tools.
const NEVER_READ: &[&str] = &[
    ".git",
    "node_modules",
    ".venv",
    "venv",
    "__pycache__",
    "vendor",
    "target",
    "dist",
    "build",
];

/// Reads the colours of a project. Blocks.
pub fn scan(root: &Path, exclude: &Exclude, cancel: &AtomicBool) -> Studio {
    let (files, _) = vyron_filesystem::project::list_files(root, exclude, cancel);
    let mut studio = Studio::default();
    let mut styles: Vec<(PathBuf, String)> = Vec::new();
    for rel in files.iter().filter(|f| readable(f)).take(MOST_FILES) {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        if rel
            .components()
            .any(|c| NEVER_READ.contains(&c.as_os_str().to_string_lossy().as_ref()))
        {
            continue;
        }
        let path = root.join(rel);
        if std::fs::metadata(&path).map_or(true, |m| m.len() > LARGEST) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        studio.files += 1;
        studio.uses.extend(read(&text, rel));
        if is_style(rel) {
            styles.push((rel.clone(), text));
        }
    }
    // The variables, by name.
    let mut vars: HashMap<String, Color> = HashMap::new();
    for u in &studio.uses {
        if let Some(name) = &u.defines {
            vars.entry(name.clone()).or_insert(u.color);
        }
    }
    for (rel, text) in &styles {
        studio.pairs.extend(pairs(text, rel, &vars));
    }
    studio.pairs.sort_by(|a, b| a.ratio.total_cmp(&b.ratio));
    // The palette.
    let mut by: HashMap<String, usize> = HashMap::new();
    for (i, u) in studio.uses.iter().enumerate() {
        let key = u.color.key();
        let s = *by.entry(key).or_insert_with(|| {
            studio.swatches.push(Swatch {
                color: u.color,
                uses: Vec::new(),
                names: Vec::new(),
            });
            studio.swatches.len() - 1
        });
        studio.swatches[s].uses.push(i);
        if let Some(name) = &u.defines
            && !studio.swatches[s].names.contains(name)
        {
            studio.swatches[s].names.push(name.clone());
        }
    }
    studio
        .swatches
        .sort_by_key(|s| std::cmp::Reverse(s.uses.len()));
    let n = studio.swatches.len().min(600);
    for a in 0..n {
        for b in a + 1..n {
            let d = studio.swatches[a].color.distance(studio.swatches[b].color);
            if d < NEAR {
                studio.near.push((a, b, d));
            }
        }
    }
    studio
}

/// The text with these uses written as `new`: `(line, column, old, new)`;
/// a use whose text is no longer there is left alone.
pub fn replaced(text: &str, edits: &[(usize, usize, String, String)]) -> (String, usize) {
    let mut done = 0;
    let mut out = String::with_capacity(text.len());
    for (n, line) in text.split_inclusive('\n').enumerate() {
        let mut here: Vec<&(usize, usize, String, String)> =
            edits.iter().filter(|e| e.0 == n).collect();
        if here.is_empty() {
            out.push_str(line);
            continue;
        }
        here.sort_by_key(|e| std::cmp::Reverse(e.1));
        let mut l = line.to_owned();
        for (_, column, old, new) in here {
            if l.get(*column..column + old.len()) == Some(old.as_str()) {
                l.replace_range(*column..column + old.len(), new);
                done += 1;
            }
        }
        out.push_str(&l);
    }
    (out, done)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_colours_as_written() {
        assert_eq!(parse_hex("#1E90FF"), Some(Color::rgb(30, 144, 255)));
        assert_eq!(parse_hex("#fff"), Some(Color::rgb(255, 255, 255)));
        assert_eq!(
            parse_hex("#00000080").map(|c| c.hex()),
            Some("#00000080".into())
        );
        assert_eq!(parse_hex("#12345"), None);
        assert_eq!(
            parse_css("rgb(30 144 255 / 50%)").map(|c| c.hex()),
            Some("#1e90ff80".into())
        );
        assert_eq!(
            parse_css("hsl(210, 100%, 56%)").map(|c| c.hex()),
            Some("#1f8fff".into())
        );
        assert_eq!(parse_css("white").map(|c| c.hex()), Some("#ffffff".into()));
        assert_eq!(Color::rgb(30, 144, 255).css_hsl(), "hsl(210, 100%, 56%)");
        assert_eq!(Color::rgb(30, 144, 255).css_rgb(), "rgb(30, 144, 255)");
    }

    #[test]
    fn measures_contrast_and_closeness() {
        let white = Color::rgb(255, 255, 255);
        let black = Color::rgb(0, 0, 0);
        assert!((contrast(white, black) - 21.0).abs() < 0.01);
        assert!((contrast(Color::rgb(119, 119, 119), white) - 4.48).abs() < 0.01);
        assert_eq!(grade(4.48), Grade::LargeOnly);
        assert_eq!(grade(4.6), Grade::Aa);
        assert_eq!(grade(12.0), Grade::Aaa);
        assert_eq!(grade(2.0), Grade::Fail);
        assert!(Color::rgb(30, 144, 255).distance(Color::rgb(31, 143, 255)) < 1.0);
        assert!(Color::rgb(30, 144, 255).distance(Color::rgb(255, 0, 0)) > 50.0);
    }

    #[test]
    fn finds_colours_in_files_but_not_ids_and_issues() {
        let css = ":root {\n  --brand: #1E90FF;\n}\n#main, #fade {\n  color: #333;\n  border: 1px solid rgba(0, 0, 0, 0.1);\n}\n";
        let found = read(css, Path::new("app.css"));
        let texts: Vec<&str> = found.iter().map(|u| u.text.as_str()).collect();
        assert_eq!(texts, ["#1E90FF", "#333", "rgba(0, 0, 0, 0.1)"]);
        assert_eq!(found[0].defines.as_deref(), Some("--brand"));
        assert!(found[0].style);
        let rust = "// See #123 and #abc\nlet c = Color32::from_rgb(30, 144, 255);\nlet d = \"#1e90ff\";\n";
        let found = read(rust, Path::new("theme.rs"));
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].form, Form::Code);
        assert_eq!(found[0].color, Color::rgb(30, 144, 255));
        assert_eq!(
            found[0].written_as(Color::rgb(1, 2, 3)),
            "from_rgb(1, 2, 3)"
        );
        assert_eq!(found[1].written_as(Color::rgb(1, 2, 3)), "#010203");
        assert!(read("<a href=\"/page#abcdef\">", Path::new("x.html")).is_empty());
        assert!(!readable(Path::new("app.min.css")));
    }

    #[test]
    fn checks_rules_with_text_on_a_background() {
        let css = ":root { --bg: #ffffff; }\n.muted {\n  color: #999;\n  background: var(--bg);\n}\n@media (min-width: 10px) {\n  .ok { color: #000; background-color: white; }\n}\n";
        let vars = HashMap::from([("--bg".to_owned(), Color::rgb(255, 255, 255))]);
        let p = pairs(css, Path::new("a.css"), &vars);
        assert_eq!(p.len(), 2);
        assert_eq!(p[0].selector, ".muted");
        assert_eq!(p[0].line, 1);
        assert!(p[0].ratio < 3.0);
        assert_eq!(p[1].selector, ".ok");
        assert!(p[1].ratio > 20.0);
        let vue = "<template>\n  <div :style=\"{ a: 1 }\"><slot /></div>\n</template>\n\n<style scoped>\n.toast { color: #fff; background: #30a46c; }\n</style>\n";
        let p = pairs(vue, Path::new("Toast.vue"), &HashMap::new());
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].selector, ".toast");
        assert_eq!(p[0].line, 5);
    }

    #[test]
    fn scans_and_puts_right() {
        let dir = std::env::temp_dir().join(format!("vyron-colors-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(
            dir.join("src/app.css"),
            ":root { --brand: #1e90ff; }\n.a { color: #1e90ff; }\n.b { color: #1f8fff; background: #ffffff; }\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("src/theme.ts"),
            "export const brand = '#1E90FF';\n",
        )
        .unwrap();
        let cancel = AtomicBool::new(false);
        let studio = scan(&dir, &Exclude::default(), &cancel);
        assert_eq!(studio.files, 2);
        assert_eq!(studio.uses.len(), 5);
        let brand = studio.swatch_of(Color::rgb(30, 144, 255)).unwrap();
        assert_eq!(brand, 0);
        assert_eq!(studio.swatches[brand].uses.len(), 3);
        assert_eq!(studio.swatches[brand].names, ["--brand"]);
        let near = studio.near_of(brand);
        assert_eq!(near.len(), 1);
        assert_eq!(studio.swatches[near[0].0].color.hex(), "#1f8fff");
        // In CSS, the literal could be the variable; not in TypeScript.
        assert_eq!(studio.could_be_var(brand).len(), 1);
        assert_eq!(studio.pairs.len(), 1);
        assert_eq!(studio.hard_to_read(), 1);
        // Merged into the brand colour.
        let u = &studio.uses[studio.swatches[near[0].0].uses[0]];
        let text = std::fs::read_to_string(dir.join(&u.file)).unwrap();
        let (new, n) = replaced(
            &text,
            &[(
                u.line,
                u.column,
                u.text.clone(),
                u.written_as(Color::rgb(30, 144, 255)),
            )],
        );
        assert_eq!(n, 1);
        assert!(new.contains(".b { color: #1e90ff; background"));
        let (same, n) = replaced(&text, &[(0, 0, "nope".into(), "x".into())]);
        assert_eq!((same, n), (text, 0));
        std::fs::remove_dir_all(&dir).ok();
    }
}
