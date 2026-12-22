//! Unicode Guard: the characters of the code that are not what they look
//! like. Those that turn the text around (Trojan Source), those that
//! cannot be seen, letters of another alphabet that pass for Latin ones,
//! spaces that are not spaces; and how to put each right.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use vyron_filesystem::exclude::Exclude;

/// How grave a finding is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Severity {
    /// The text shown is not the code run (bidirectional controls).
    Critical,
    /// Hidden or disguised: a character that cannot be seen, a letter of
    /// another alphabet in a word.
    High,
    /// Likely a slip: a space that is not one, a control character.
    Low,
}

/// What kind of character it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    /// It changes the direction of the text (Trojan Source).
    Bidi,
    /// It takes no room.
    Invisible,
    /// A letter of another alphabet that looks Latin, in a Latin word.
    Lookalike(char),
    /// A space that is not the usual one.
    Space,
    /// A control character.
    Control,
}

impl Kind {
    /// How grave it is.
    pub fn severity(self) -> Severity {
        match self {
            Kind::Bidi => Severity::Critical,
            Kind::Invisible | Kind::Lookalike(_) => Severity::High,
            Kind::Space | Kind::Control => Severity::Low,
        }
    }

    /// What putting it right writes in its place.
    pub fn fix(self) -> Option<char> {
        match self {
            Kind::Bidi | Kind::Invisible | Kind::Control => None,
            Kind::Lookalike(latin) => Some(latin),
            Kind::Space => Some(' '),
        }
    }
}

/// A character found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    /// The file, relative to the project.
    pub file: PathBuf,
    /// Its line, from 0.
    pub line: usize,
    /// Its column in characters, from 0.
    pub column: usize,
    /// The character.
    pub ch: char,
    /// What it is.
    pub kind: Kind,
    /// The line, its odd characters shown as `⟦U+202E⟧`.
    pub context: String,
}

impl Finding {
    /// `U+202E RIGHT-TO-LEFT OVERRIDE`.
    pub fn label(&self) -> String {
        format!("U+{:04X} {}", u32::from(self.ch), name(self.ch))
    }
}

/// The name of a character this guard knows.
pub fn name(c: char) -> &'static str {
    match c {
        '\u{202A}' => "LEFT-TO-RIGHT EMBEDDING",
        '\u{202B}' => "RIGHT-TO-LEFT EMBEDDING",
        '\u{202C}' => "POP DIRECTIONAL FORMATTING",
        '\u{202D}' => "LEFT-TO-RIGHT OVERRIDE",
        '\u{202E}' => "RIGHT-TO-LEFT OVERRIDE",
        '\u{2066}' => "LEFT-TO-RIGHT ISOLATE",
        '\u{2067}' => "RIGHT-TO-LEFT ISOLATE",
        '\u{2068}' => "FIRST STRONG ISOLATE",
        '\u{2069}' => "POP DIRECTIONAL ISOLATE",
        '\u{200E}' => "LEFT-TO-RIGHT MARK",
        '\u{200F}' => "RIGHT-TO-LEFT MARK",
        '\u{061C}' => "ARABIC LETTER MARK",
        '\u{200B}' => "ZERO WIDTH SPACE",
        '\u{200C}' => "ZERO WIDTH NON-JOINER",
        '\u{200D}' => "ZERO WIDTH JOINER",
        '\u{2060}' => "WORD JOINER",
        '\u{FEFF}' => "ZERO WIDTH NO-BREAK SPACE",
        '\u{00AD}' => "SOFT HYPHEN",
        '\u{180E}' => "MONGOLIAN VOWEL SEPARATOR",
        '\u{115F}' | '\u{1160}' | '\u{3164}' | '\u{FFA0}' => "HANGUL FILLER",
        '\u{00A0}' => "NO-BREAK SPACE",
        '\u{2007}' => "FIGURE SPACE",
        '\u{202F}' => "NARROW NO-BREAK SPACE",
        '\u{2000}'..='\u{200A}' => "TYPOGRAPHIC SPACE",
        '\u{205F}' => "MEDIUM MATHEMATICAL SPACE",
        '\u{3000}' => "IDEOGRAPHIC SPACE",
        '\u{2028}' => "LINE SEPARATOR",
        '\u{2029}' => "PARAGRAPH SEPARATOR",
        c if is_cyrillic(c) => "CYRILLIC LETTER",
        c if is_greek(c) => "GREEK LETTER",
        c if c.is_control() => "CONTROL CHARACTER",
        _ => "CHARACTER",
    }
}

fn is_cyrillic(c: char) -> bool {
    ('\u{0400}'..='\u{04FF}').contains(&c) || ('\u{0500}'..='\u{052F}').contains(&c)
}

fn is_greek(c: char) -> bool {
    ('\u{0370}'..='\u{03FF}').contains(&c)
}

/// The Latin letter a Cyrillic or Greek one passes for.
pub fn lookalike(c: char) -> Option<char> {
    Some(match c {
        'а' => 'a',
        'е' => 'e',
        'о' => 'o',
        'р' => 'p',
        'с' => 'c',
        'у' => 'y',
        'х' => 'x',
        'і' => 'i',
        'ј' => 'j',
        'ѕ' => 's',
        'ԁ' => 'd',
        'ԛ' => 'q',
        'ԝ' => 'w',
        'һ' => 'h',
        'А' => 'A',
        'В' => 'B',
        'Е' => 'E',
        'К' => 'K',
        'М' => 'M',
        'Н' => 'H',
        'О' => 'O',
        'Р' => 'P',
        'С' => 'C',
        'Т' => 'T',
        'Х' => 'X',
        'І' => 'I',
        'Ј' => 'J',
        'Ѕ' => 'S',
        'ο' => 'o',
        'α' => 'a',
        'ν' => 'v',
        'ι' => 'i',
        'ρ' => 'p',
        'Α' => 'A',
        'Β' => 'B',
        'Ε' => 'E',
        'Ζ' => 'Z',
        'Η' => 'H',
        'Ι' => 'I',
        'Κ' => 'K',
        'Μ' => 'M',
        'Ν' => 'N',
        'Ο' => 'O',
        'Ρ' => 'P',
        'Τ' => 'T',
        'Υ' => 'Y',
        'Χ' => 'X',
        _ => return None,
    })
}

/// What a character is, alone (lookalikes need their word).
fn kind_of(c: char) -> Option<Kind> {
    match c {
        '\u{202A}'..='\u{202E}'
        | '\u{2066}'..='\u{2069}'
        | '\u{200E}'
        | '\u{200F}'
        | '\u{061C}' => Some(Kind::Bidi),
        '\u{200B}'..='\u{200D}'
        | '\u{2060}'
        | '\u{FEFF}'
        | '\u{00AD}'
        | '\u{180E}'
        | '\u{115F}'
        | '\u{1160}'
        | '\u{3164}'
        | '\u{FFA0}' => Some(Kind::Invisible),
        '\u{00A0}'
        | '\u{2000}'..='\u{200A}'
        | '\u{202F}'
        | '\u{205F}'
        | '\u{3000}'
        | '\u{2028}'
        | '\u{2029}' => Some(Kind::Space),
        '\t' | '\n' | '\r' => None,
        c if c.is_control() => Some(Kind::Control),
        _ => None,
    }
}

/// Whether a character is part of a picture (an emoji), where joiners
/// and variation selectors belong.
fn pictographic(c: char) -> bool {
    let u = u32::from(c);
    (0x1F000..=0x1FAFF).contains(&u)
        || (0x2600..=0x27BF).contains(&u)
        || (0xFE00..=0xFE0F).contains(&u)
}

/// A line with its odd characters made visible.
pub fn visible(line: &str) -> String {
    marked(line, &[])
}

/// A line with its odd characters made visible, and the letters at these
/// columns (lookalikes) put between `⟦` and `⟧`.
pub fn marked(line: &str, columns: &[usize]) -> String {
    let mut out = String::with_capacity(line.len());
    for (i, c) in line.chars().enumerate() {
        if kind_of(c).is_some() {
            out.push_str(&format!("⟦U+{:04X}⟧", u32::from(c)));
        } else if columns.contains(&i) {
            out.push('⟦');
            out.push(c);
            out.push('⟧');
        } else {
            out.push(c);
        }
    }
    out
}

/// The odd characters of a text: `(line, column, char, kind)`.
pub fn check(text: &str) -> Vec<(usize, usize, char, Kind)> {
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let chars: Vec<char> = line.chars().collect();
        for (i, &c) in chars.iter().enumerate() {
            if c.is_ascii() && !c.is_ascii_control() {
                continue;
            }
            // A byte order mark at the very start is a byte order mark.
            if c == '\u{FEFF}' && n == 0 && i == 0 {
                continue;
            }
            if let Some(kind) = kind_of(c) {
                // A joiner between two pictures draws one emoji.
                let in_emoji = matches!(c, '\u{200D}')
                    && i > 0
                    && chars.get(i + 1).is_some_and(|&n| pictographic(n))
                    && pictographic(chars[i - 1]);
                if !in_emoji {
                    out.push((n, i, c, kind));
                }
                continue;
            }
            if let Some(latin) = lookalike(c) {
                // Within a word that has Latin letters too.
                let word = |range: &mut dyn Iterator<Item = &char>| {
                    range
                        .take_while(|c| c.is_alphanumeric() || **c == '_')
                        .any(|c| c.is_ascii_alphabetic())
                };
                let before = word(&mut chars[..i].iter().rev());
                let after = word(&mut chars[i + 1..].iter());
                if before || after {
                    out.push((n, i, c, Kind::Lookalike(latin)));
                }
            }
        }
    }
    out
}

/// The text with the findings at these places put right, where that is
/// safe: the characters that cannot be seen taken out, lookalikes and odd
/// spaces replaced. `places` are `(line, column)`.
pub fn fixed(text: &str, places: &[(usize, usize)]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut line = 0;
    let mut column = 0;
    for c in text.chars() {
        if c == '\n' {
            out.push(c);
            line += 1;
            column = 0;
            continue;
        }
        let here = places.contains(&(line, column));
        column += 1;
        if here {
            match kind_of(c).or_else(|| lookalike(c).map(Kind::Lookalike)) {
                Some(kind) => {
                    if let Some(new) = kind.fix() {
                        out.push(new);
                    }
                }
                None => out.push(c),
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// What the guard found in a project.
#[derive(Debug, Clone, Default)]
pub struct Guard {
    /// The findings, the gravest first, then by file and place.
    pub findings: Vec<Finding>,
    /// How many files were read.
    pub files: usize,
    /// Whether some files were left out (too many).
    pub cut: bool,
}

impl Guard {
    /// How many findings of a severity.
    pub fn count(&self, severity: Severity) -> usize {
        self.findings
            .iter()
            .filter(|f| f.kind.severity() == severity)
            .count()
    }

    /// The files with findings, each with how many.
    pub fn files(&self) -> Vec<(&Path, usize)> {
        let mut out: Vec<(&Path, usize)> = Vec::new();
        for f in &self.findings {
            match out.iter_mut().find(|(p, _)| *p == f.file.as_path()) {
                Some(e) => e.1 += 1,
                None => out.push((&f.file, 1)),
            }
        }
        out
    }
}

/// The most files read.
const MOST_FILES: usize = 30_000;

/// The largest file read.
const LARGEST: u64 = 2 * 1024 * 1024;

/// Folders written by tools.
const NEVER_READ: &[&str] = &[
    ".git",
    "node_modules",
    ".venv",
    "venv",
    "__pycache__",
    "vendor",
    "target",
];

/// Reads the text files of the project. Blocks.
pub fn scan(root: &Path, exclude: &Exclude, cancel: &AtomicBool) -> Guard {
    let (files, mut cut) = vyron_filesystem::project::list_files(root, exclude, cancel);
    let mut guard = Guard::default();
    if files.len() > MOST_FILES {
        cut = true;
    }
    for rel in files.iter().take(MOST_FILES) {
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
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        if bytes.contains(&0) {
            continue; // Not a text.
        }
        let Ok(text) = String::from_utf8(bytes) else {
            continue;
        };
        guard.files += 1;
        let found = check(&text);
        if found.is_empty() {
            continue;
        }
        let lines: Vec<&str> = text.lines().collect();
        let lookalikes: Vec<(usize, usize)> = found
            .iter()
            .filter(|f| matches!(f.3, Kind::Lookalike(_)))
            .map(|f| (f.0, f.1))
            .collect();
        for (line, column, ch, kind) in found {
            let columns: Vec<usize> = lookalikes
                .iter()
                .filter(|l| l.0 == line)
                .map(|l| l.1)
                .collect();
            let context: String = marked(lines.get(line).copied().unwrap_or_default(), &columns)
                .chars()
                .take(240)
                .collect();
            guard.findings.push(Finding {
                file: rel.clone(),
                line,
                column,
                ch,
                kind,
                context,
            });
        }
    }
    guard.cut = cut;
    guard.findings.sort_by(|a, b| {
        a.kind
            .severity()
            .cmp(&b.kind.severity())
            .then(a.file.cmp(&b.file))
            .then((a.line, a.column).cmp(&(b.line, b.column)))
    });
    guard
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_trojan_source() {
        // The classic: the comment seems to end the line, the code goes on.
        let text =
            "if access_level != \"user\u{202E} \u{2066}// Check if admin\u{2069} \u{2066}\" {\n";
        let found = check(text);
        assert_eq!(found.len(), 4);
        assert!(found.iter().all(|f| f.3 == Kind::Bidi));
        assert_eq!(found[0].1, 24);
        assert_eq!(Kind::Bidi.severity(), Severity::Critical);
        assert!(visible(text).contains("⟦U+202E⟧"));
    }

    #[test]
    fn finds_what_cannot_be_seen_and_lookalikes() {
        let text =
            "let pаssword = 1;\nlet x\u{200B} = 2;\nconst msg = \"Привет\";\nlet a\u{00A0}= 3;\n";
        let found = check(text);
        assert_eq!(
            found,
            [
                (0, 5, 'а', Kind::Lookalike('a')),
                (1, 5, '\u{200B}', Kind::Invisible),
                (3, 5, '\u{00A0}', Kind::Space),
            ]
        );
        // A word all in Cyrillic is Russian, not a disguise.
        assert!(check("Привет мир").is_empty());
        // A byte order mark at the start, an emoji with a joiner: fine.
        assert!(check("\u{FEFF}fn main() {}").is_empty());
        assert!(check("let family = \"👩\u{200D}👧\";").is_empty());
        assert!(check("tab\tand ascii only").is_empty());
    }

    #[test]
    fn puts_things_right() {
        let text = "let pаssword = 1;\nlet x\u{200B} = 2;\nlet a\u{00A0}= 3;\nkeep \u{200B}this\n";
        let places: Vec<(usize, usize)> = check(text)
            .into_iter()
            .filter(|f| f.0 < 3)
            .map(|f| (f.0, f.1))
            .collect();
        assert_eq!(
            fixed(text, &places),
            "let password = 1;\nlet x = 2;\nlet a = 3;\nkeep \u{200B}this\n"
        );
        assert_eq!(name('\u{202E}'), "RIGHT-TO-LEFT OVERRIDE");
    }

    #[test]
    fn scans_a_project() {
        let dir = std::env::temp_dir().join(format!("vyron-unicode-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("src/a.rs"), "let ok = 1;\nlet sеcret = 2;\n").unwrap();
        std::fs::write(
            dir.join("src/b.js"),
            "/* \u{202E} */\nconst x\u{00A0}= 1;\n",
        )
        .unwrap();
        std::fs::write(dir.join("logo.png"), [0u8, 1, 2, 3]).unwrap();
        let cancel = AtomicBool::new(false);
        let guard = scan(&dir, &Exclude::default(), &cancel);
        assert_eq!(guard.files, 2);
        assert_eq!(guard.findings.len(), 3);
        assert_eq!(guard.findings[0].kind, Kind::Bidi);
        assert_eq!(guard.findings[0].file, PathBuf::from("src/b.js"));
        assert_eq!(guard.count(Severity::High), 1);
        assert_eq!(guard.count(Severity::Low), 1);
        assert_eq!(guard.files().len(), 2);
        assert_eq!(guard.findings[1].label(), "U+0435 CYRILLIC LETTER");
        assert_eq!(guard.findings[1].context, "let s⟦е⟧cret = 2;");
        std::fs::remove_dir_all(&dir).ok();
    }
}
