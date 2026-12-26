//! EditorConfig: the `.editorconfig` files of a project say how its files
//! are indented and how they end, whatever editor opens them.
//!
//! The files are read from the folder of the file up, until one says
//! `root = true`; the nearest one wins, and in one file the last section
//! that matches wins.

use std::path::Path;

use crate::LineEnding;

/// What the `.editorconfig` files say of one file. `None`: nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Props {
    /// `indent_style`: tabs (true) or spaces (false).
    pub indent_with_tabs: Option<bool>,
    /// `indent_size`: the columns of one level.
    pub indent_size: Option<usize>,
    /// `tab_width`: the columns of a tab character.
    pub tab_width: Option<usize>,
    /// `end_of_line`.
    pub end_of_line: Option<LineEnding>,
    /// `trim_trailing_whitespace`.
    pub trim_trailing_whitespace: Option<bool>,
    /// `insert_final_newline`.
    pub insert_final_newline: Option<bool>,
}

impl Props {
    /// Whether anything is said of the indentation.
    pub fn sets_indent(&self) -> bool {
        self.indent_with_tabs.is_some() || self.indent_size.is_some() || self.tab_width.is_some()
    }

    /// Whether `other` says the same of the indentation.
    pub fn same_indent(&self, other: &Props) -> bool {
        let indent = |p: &Props| (p.indent_with_tabs, p.indent_size, p.tab_width);
        indent(self) == indent(other)
    }

    /// Whether all of the indentation is said: another program that reads
    /// these files fills what is not in its own way.
    pub fn sets_whole_indent(&self) -> bool {
        match self.indent_with_tabs {
            Some(true) => true,
            Some(false) => self.indent_size.is_some_and(|w| (1..=32).contains(&w)),
            None => false,
        }
    }

    /// The columns of one level of indentation, with tabs or spaces.
    pub fn width(&self, tabs: bool) -> Option<usize> {
        let width = if tabs {
            self.tab_width.or(self.indent_size)
        } else {
            self.indent_size.or(self.tab_width)
        };
        width.filter(|w| (1..=32).contains(w))
    }

    fn apply(&mut self, key: &str, value: &str) {
        let unset = value == "unset";
        let flag = || match value {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        };
        match key {
            "indent_style" => {
                self.indent_with_tabs = match value {
                    "tab" => Some(true),
                    "space" => Some(false),
                    _ if unset => None,
                    _ => self.indent_with_tabs,
                }
            }
            "indent_size" => {
                if unset || value == "tab" {
                    self.indent_size = None;
                } else if let Ok(n) = value.parse() {
                    self.indent_size = Some(n);
                }
            }
            "tab_width" => {
                if unset {
                    self.tab_width = None;
                } else if let Ok(n) = value.parse() {
                    self.tab_width = Some(n);
                }
            }
            "end_of_line" => {
                self.end_of_line = match value {
                    "lf" => Some(LineEnding::Lf),
                    "crlf" => Some(LineEnding::Crlf),
                    _ if unset => None,
                    _ => self.end_of_line,
                }
            }
            "trim_trailing_whitespace" => {
                if unset {
                    self.trim_trailing_whitespace = None;
                } else if let Some(b) = flag() {
                    self.trim_trailing_whitespace = Some(b);
                }
            }
            "insert_final_newline" => {
                if unset {
                    self.insert_final_newline = None;
                } else if let Some(b) = flag() {
                    self.insert_final_newline = Some(b);
                }
            }
            _ => {}
        }
    }
}

/// One `.editorconfig` file, read.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct File {
    /// `root = true`: the folders above are not read.
    pub root: bool,
    /// The sections, in their order: a pattern and its pairs.
    pub sections: Vec<(String, Vec<(String, String)>)>,
}

/// Reads the text of a `.editorconfig` file. Keys and the values of the
/// known keys are taken in lowercase, as the format asks.
pub fn parse(text: &str) -> File {
    let mut file = File::default();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if let Some(inner) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            file.sections.push((inner.to_owned(), Vec::new()));
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim().to_lowercase();
        let value = value.trim().to_lowercase();
        match file.sections.last_mut() {
            Some((_, pairs)) => pairs.push((key, value)),
            None if key == "root" => file.root = value == "true",
            None => {}
        }
    }
    file
}

/// Whether a section's pattern takes a file, its path relative to the
/// folder of the `.editorconfig` with `/` between the names.
pub fn matches(pattern: &str, path: &str) -> bool {
    expand(pattern).iter().any(|p| {
        let (p, against) = if p.contains('/') {
            (p.strip_prefix('/').unwrap_or(p), path)
        } else {
            (p.as_str(), path.rsplit('/').next().unwrap_or(path))
        };
        let p: Vec<char> = p.chars().collect();
        let s: Vec<char> = against.chars().collect();
        glob(&p, &s)
    })
}

/// Opens the braces: `*.{js,ts}` gives `*.js` and `*.ts`, `f{1..3}` gives
/// `f1`, `f2` and `f3`. Braces with neither stay as they are.
fn expand(pattern: &str) -> Vec<String> {
    const MOST: usize = 1024;
    let chars: Vec<char> = pattern.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '\\' => i += 2,
            '{' => {
                let mut depth = 0;
                let mut close = None;
                let mut j = i;
                while j < chars.len() {
                    match chars[j] {
                        '\\' => j += 1,
                        '{' => depth += 1,
                        '}' => {
                            depth -= 1;
                            if depth == 0 {
                                close = Some(j);
                                break;
                            }
                        }
                        _ => {}
                    }
                    j += 1;
                }
                let Some(close) = close else {
                    return vec![pattern.to_owned()];
                };
                let head: String = chars[..i].iter().collect();
                let inner: String = chars[i + 1..close].iter().collect();
                let tail: String = chars[close + 1..].iter().collect();
                let choices = alternatives(&inner).or_else(|| numbers(&inner));
                let Some(choices) = choices else {
                    // Literal braces: the rest may still open.
                    let start: String = chars[..=close].iter().collect();
                    return expand(&tail)
                        .into_iter()
                        .map(|t| format!("{start}{t}"))
                        .collect();
                };
                let mut out = Vec::new();
                for choice in choices {
                    for done in expand(&format!("{choice}{tail}")) {
                        if out.len() >= MOST {
                            return out;
                        }
                        out.push(format!("{head}{done}"));
                    }
                }
                return out;
            }
            _ => i += 1,
        }
    }
    vec![pattern.to_owned()]
}

/// `a,b,{c,d}` cut at its own commas, when there are any.
fn alternatives(inner: &str) -> Option<Vec<String>> {
    let mut parts = vec![String::new()];
    let mut depth = 0;
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                parts.last_mut()?.push(c);
                if let Some(n) = chars.next() {
                    parts.last_mut()?.push(n);
                }
                continue;
            }
            '{' => depth += 1,
            '}' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(String::new());
                continue;
            }
            _ => {}
        }
        parts.last_mut()?.push(c);
    }
    (parts.len() > 1).then_some(parts)
}

/// `1..3` as the numbers from 1 to 3.
fn numbers(inner: &str) -> Option<Vec<String>> {
    let (a, b) = inner.split_once("..")?;
    let (a, b): (i64, i64) = (a.parse().ok()?, b.parse().ok()?);
    let (low, high) = (a.min(b), a.max(b));
    (high - low < 1024).then(|| (low..=high).map(|n| n.to_string()).collect())
}

/// `*` (not `/`), `**` (anything), `?`, `[abc]`, `[!a-z]`, `\` before a
/// character taken as it is.
fn glob(p: &[char], s: &[char]) -> bool {
    match p.first() {
        None => s.is_empty(),
        Some('*') if p.get(1) == Some(&'*') => {
            let rest = &p[2..];
            (0..=s.len()).any(|k| glob(rest, &s[k..]))
        }
        Some('*') => {
            let rest = &p[1..];
            for k in 0..=s.len() {
                if glob(rest, &s[k..]) {
                    return true;
                }
                if s.get(k) == Some(&'/') {
                    break;
                }
            }
            false
        }
        Some('?') => s.first().is_some_and(|c| *c != '/') && glob(&p[1..], &s[1..]),
        Some('[') => match class(&p[1..]) {
            Some((set, used)) => {
                s.first().is_some_and(|c| *c != '/' && set(*c)) && glob(&p[1 + used..], &s[1..])
            }
            None => s.first() == Some(&'[') && glob(&p[1..], &s[1..]),
        },
        Some('\\') if p.len() > 1 => s.first() == Some(&p[1]) && glob(&p[2..], &s[1..]),
        Some(c) => s.first() == Some(c) && glob(&p[1..], &s[1..]),
    }
}

/// What follows `[`: the characters it takes, and how many pattern
/// characters it used, `]` included. None without a closing `]`.
#[allow(clippy::type_complexity)]
fn class(p: &[char]) -> Option<(Box<dyn Fn(char) -> bool>, usize)> {
    let negate = matches!(p.first(), Some('!' | '^'));
    let start = usize::from(negate);
    // A `]` right at the start is a member, not the end.
    let close = p
        .iter()
        .enumerate()
        .skip(start + 1)
        .find(|(_, c)| **c == ']')
        .map(|(i, _)| i)?;
    let members: Vec<char> = p[start..close].to_vec();
    if members.contains(&'/') {
        return None;
    }
    let mut ranges = Vec::new();
    let mut k = 0;
    while k < members.len() {
        if k + 2 < members.len() && members[k + 1] == '-' {
            ranges.push((members[k], members[k + 2]));
            k += 3;
        } else {
            ranges.push((members[k], members[k]));
            k += 1;
        }
    }
    let set = move |c: char| ranges.iter().any(|(a, b)| *a <= c && c <= *b) != negate;
    Some((Box::new(set), close + 1))
}

/// The largest `.editorconfig` read, in bytes.
const LARGEST: u64 = 256 * 1024;

/// What the `.editorconfig` files above a file say of it.
pub fn for_file(path: &Path) -> Props {
    let mut files = Vec::new();
    let mut folder = path.parent();
    while let Some(dir) = folder {
        let candidate = dir.join(".editorconfig");
        if let Ok(meta) = std::fs::metadata(&candidate)
            && meta.is_file()
            && meta.len() <= LARGEST
            && let Ok(text) = std::fs::read_to_string(&candidate)
        {
            let file = parse(&text);
            let root = file.root;
            files.push((dir.to_path_buf(), file));
            if root {
                break;
            }
        }
        folder = dir.parent();
    }
    let mut props = Props::default();
    for (dir, file) in files.iter().rev() {
        let Ok(relative) = path.strip_prefix(dir) else {
            continue;
        };
        let relative: Vec<String> = relative
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect();
        let relative = relative.join("/");
        for (pattern, pairs) in &file.sections {
            if matches(pattern, &relative) {
                for (key, value) in pairs {
                    props.apply(key, value);
                }
            }
        }
    }
    props
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_patterns_take_the_right_files() {
        assert!(matches("*", "src/main.rs"));
        assert!(matches("*.rs", "src/deep/main.rs"));
        assert!(!matches("*.rs", "src/main.rsx"));
        assert!(matches("*.{js,ts}", "app.ts"));
        assert!(!matches("*.{js,ts}", "app.css"));
        assert!(matches("{Makefile,*.mk}", "sub/Makefile"));
        assert!(matches("src/*.rs", "src/main.rs"));
        assert!(!matches("src/*.rs", "src/a/main.rs"));
        assert!(
            !matches("src/*.rs", "lib/src/main.rs"),
            "from the folder of the file"
        );
        assert!(matches("/src/**.rs", "src/a/b/main.rs"));
        assert!(matches("lib/**/*.py", "lib/x/y.py"));
        assert!(matches("file?.txt", "file1.txt"));
        assert!(!matches("file?.txt", "file10.txt"));
        assert!(matches("file{1..12}.txt", "file10.txt"));
        assert!(!matches("file{1..3}.txt", "file4.txt"));
        assert!(matches("[abc].md", "b.md"));
        assert!(!matches("[!abc].md", "b.md"));
        assert!(matches("[a-c]x", "cx"));
        assert!(
            matches("{single}", "{single}"),
            "braces without a choice are text"
        );
        assert!(matches("a\\*b", "a*b"));
        assert!(!matches("a\\*b", "axb"));
    }

    #[test]
    fn a_file_is_read_with_its_sections_in_order() {
        let file = parse(
            "# comment\nroot = true\n\n[*]\nIndent_Style = Space\nindent_size = 4\n\n; other\n[*.go]\nindent_style = tab\n",
        );
        assert!(file.root);
        assert_eq!(file.sections.len(), 2);
        assert_eq!(file.sections[0].0, "*");
        assert_eq!(
            file.sections[0].1[0],
            ("indent_style".to_owned(), "space".to_owned())
        );
    }

    #[test]
    fn the_nearest_file_and_the_last_section_win() {
        let dir = std::env::temp_dir().join(format!("vyron-editorconfig-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("web/src")).unwrap();
        std::fs::write(
            dir.join(".editorconfig"),
            "root = true\n[*]\nindent_style = space\nindent_size = 4\nend_of_line = lf\ninsert_final_newline = true\ntrim_trailing_whitespace = true\n[*.md]\ntrim_trailing_whitespace = false\n[Makefile]\nindent_style = tab\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("web/.editorconfig"),
            "[*.{js,ts}]\nindent_size = 2\n[src/legacy.js]\nend_of_line = crlf\ninsert_final_newline = unset\n",
        )
        .unwrap();

        let rust = for_file(&dir.join("main.rs"));
        assert_eq!(rust.indent_with_tabs, Some(false));
        assert_eq!(rust.width(false), Some(4));
        assert_eq!(rust.end_of_line, Some(LineEnding::Lf));
        assert_eq!(rust.trim_trailing_whitespace, Some(true));

        assert_eq!(
            for_file(&dir.join("README.md")).trim_trailing_whitespace,
            Some(false)
        );
        let make = for_file(&dir.join("Makefile"));
        assert_eq!(make.indent_with_tabs, Some(true));
        assert_eq!(
            make.width(true),
            Some(4),
            "indent_size stands for tab_width"
        );

        let ts = for_file(&dir.join("web/src/app.ts"));
        assert_eq!(ts.width(false), Some(2));
        assert_eq!(ts.indent_with_tabs, Some(false), "from the root file");

        let legacy = for_file(&dir.join("web/src/legacy.js"));
        assert_eq!(legacy.end_of_line, Some(LineEnding::Crlf));
        assert_eq!(legacy.insert_final_newline, None);

        let none = Props::default();
        assert!(!none.sets_indent());
        assert!(!none.sets_whole_indent());
        let whole = |pairs: &[(&str, &str)]| {
            let mut props = Props::default();
            pairs
                .iter()
                .for_each(|(key, value)| props.apply(key, value));
            assert!(props.sets_indent());
            props.sets_whole_indent()
        };
        let spaces = ("indent_style", "space");
        assert!(whole(&[("indent_style", "tab")]));
        assert!(whole(&[spaces, ("indent_size", "2")]));
        assert!(!whole(&[spaces]));
        assert!(!whole(&[("indent_size", "4")]));
        assert!(!whole(&[("tab_width", "8")]));
        assert!(!whole(&[
            spaces,
            ("indent_size", "tab"),
            ("tab_width", "3")
        ]));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
