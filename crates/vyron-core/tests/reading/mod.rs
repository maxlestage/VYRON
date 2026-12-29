//! How the rules of the sources read them: the code without its comments, the
//! text of its strings and its tests; its functions; whole words. No compiler
//! is asked: a rule finds what was forgotten, not what somebody hides.

#[allow(dead_code)]
pub mod played;

use std::path::Path;

/// The code of a file, without its comments and the text of its strings; the
/// lines stay where they are.
pub fn bare_with_tests(source: &str) -> String {
    let c: Vec<char> = source.chars().collect();
    let mut out: Vec<char> = Vec::with_capacity(c.len());
    let blank = |out: &mut Vec<char>, part: &[char]| {
        out.extend(part.iter().map(|&x| if x == '\n' { '\n' } else { ' ' }));
    };
    let mut i = 0;
    while i < c.len() {
        let next = c.get(i + 1).copied();
        let end = match c[i] {
            '/' if next == Some('/') => (i..c.len()).find(|&j| c[j] == '\n'),
            '/' if next == Some('*') => {
                let (mut depth, mut j) = (1, i + 2);
                while j < c.len() && depth > 0 {
                    match (c[j], c.get(j + 1)) {
                        ('/', Some('*')) => (depth, j) = (depth + 1, j + 2),
                        ('*', Some('/')) => (depth, j) = (depth - 1, j + 2),
                        _ => j += 1,
                    }
                }
                Some(j)
            }
            '"' => {
                // A raw string has its `r` and its `#` just before.
                let hashes = c[..i].iter().rev().take_while(|&&x| x == '#').count();
                let raw = i > hashes && c[i - hashes - 1] == 'r';
                let mut j = i + 1;
                while j < c.len() {
                    if raw {
                        let close = c[j + 1..].iter().take_while(|&&x| x == '#').count();
                        if c[j] == '"' && close >= hashes {
                            break;
                        }
                    } else if c[j] == '\\' {
                        j += 1;
                    } else if c[j] == '"' {
                        break;
                    }
                    j += 1;
                }
                Some(j + 1)
            }
            // A character, and not the name of a lifetime.
            '\'' if next == Some('\\') => (i + 3..c.len()).find(|&j| c[j] == '\'').map(|j| j + 1),
            '\'' if c.get(i + 2) == Some(&'\'') => Some(i + 3),
            _ => {
                out.push(c[i]);
                i += 1;
                continue;
            }
        };
        let end = end.unwrap_or(c.len()).min(c.len());
        blank(&mut out, &c[i..end]);
        i = end;
    }
    out.into_iter().collect()
}

/// The same, without its tests: what follows `#[cfg(test)]`, to the end of
/// its block.
pub fn bare(source: &str) -> String {
    let mut out: Vec<char> = bare_with_tests(source).chars().collect();
    let mut from = 0;
    while let Some(at) = find(&out, "#[cfg(", from) {
        from = at + 1;
        let attribute: String = out[at..].iter().take_while(|&&x| x != ']').collect();
        if !is_for_tests(&attribute) {
            continue;
        }
        let open = (at..out.len()).find(|&j| matches!(out[j], '{' | ';'));
        let Some(open) = open else { break };
        let end = if out[open] == '{' {
            close(&out, open)
        } else {
            open + 1
        };
        for x in &mut out[at..end] {
            if *x != '\n' {
                *x = ' ';
            }
        }
        from = end;
    }
    out.into_iter().collect()
}

/// Whether an attribute keeps what follows for the tests: `#[cfg(test)]`,
/// or `#[cfg(all(test, unix))]`.
fn is_for_tests(attribute: &str) -> bool {
    attribute.starts_with("#[cfg(test)") || attribute.starts_with("#[cfg(all(test,")
}

pub fn find(text: &[char], wanted: &str, from: usize) -> Option<usize> {
    let wanted: Vec<char> = wanted.chars().collect();
    let last = text.len().checked_sub(wanted.len())?;
    (from..=last).find(|&i| text[i..].starts_with(&wanted))
}

/// Just after the `}` that closes the block opened at `open`.
fn close(text: &[char], open: usize) -> usize {
    let mut depth = 0;
    for (i, &x) in text.iter().enumerate().skip(open) {
        match x {
            '{' => depth += 1,
            '}' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return i + 1;
        }
    }
    text.len()
}

/// A function: its name, whether another file can call it, where its body
/// is in the bare text.
#[derive(Debug)]
pub struct Function {
    pub name: String,
    pub public: bool,
    pub body: std::ops::Range<usize>,
}

pub fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

pub fn functions(text: &[char]) -> Vec<Function> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(at) = find(text, "fn ", from) {
        from = at + 3;
        if at > 0 && is_word(text[at - 1]) {
            continue;
        }
        let name: String = text[from..].iter().take_while(|&&c| is_word(c)).collect();
        if name.is_empty() {
            continue; // The type of a function.
        }
        // To its body, past `[u8; 4]` in its arguments.
        let mut depth = 0;
        let mut end = from;
        while let Some(&x) = text.get(end) {
            match x {
                '(' | '[' => depth += 1,
                ')' | ']' => depth -= 1,
                '{' | ';' if depth == 0 => break,
                _ => {}
            }
            end += 1;
        }
        if text.get(end) != Some(&'{') {
            continue;
        }
        let before: String = {
            let start = text[..at]
                .iter()
                .rposition(|&c| matches!(c, ';' | '{' | '}' | ']'));
            text[start.map_or(0, |s| s + 1)..at].iter().collect()
        };
        found.push(Function {
            name,
            // `pub(crate)` too: another file of the engine must ask as well.
            public: before.trim_start().starts_with("pub"),
            body: end..close(text, end),
        });
    }
    found
}

/// Where `wanted` is called or named in the text, as whole words.
pub fn places(text: &[char], wanted: &str) -> Vec<usize> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(at) = find(text, wanted, from) {
        from = at + 1;
        let end = at + wanted.chars().count();
        let starts = !wanted.starts_with(is_word) || at == 0 || !is_word(text[at - 1]);
        let ends = !wanted.ends_with(is_word) || text.get(end).is_none_or(|&c| !is_word(c));
        if starts && ends {
            found.push(at);
        }
    }
    found
}

/// Whether a place is in a `use`.
pub fn in_import(text: &[char], at: usize) -> bool {
    let start = text[..at].iter().rposition(|&c| matches!(c, ';' | '}'));
    let head: String = text[start.map_or(0, |s| s + 1)..at].iter().collect();
    let head = head.trim_start();
    ["use ", "pub use ", "pub(crate) use ", "pub(super) use "]
        .iter()
        .any(|u| head.starts_with(u))
}

/// Every source of the application, by its path from `crates/`; the files
/// that are only tests are left out.
pub fn sources() -> Vec<(String, String)> {
    fn read(dir: &Path, top: &Path, files: &mut Vec<(String, String)>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                read(&path, top, files);
            } else if path.extension().is_some_and(|e| e == "rs") {
                let name = path.strip_prefix(top).unwrap().to_string_lossy();
                let name = name.replace('\\', "/");
                files.push((name, std::fs::read_to_string(&path).unwrap()));
            }
        }
    }
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files = Vec::new();
    for entry in std::fs::read_dir(&crates).unwrap().flatten() {
        let src = entry.path().join("src");
        if src.is_dir() {
            read(&src, &crates, &mut files);
        }
    }
    // `#[cfg(test)] mod tests;`: the file of the module, and its folder.
    let mut tests: Vec<String> = Vec::new();
    for (name, text) in &files {
        let lines: Vec<&str> = text.lines().map(str::trim).collect();
        for pair in lines.windows(2) {
            let module = pair[1].strip_suffix(';').and_then(|l| {
                let l = l.strip_prefix("pub(crate) ").unwrap_or(l);
                l.strip_prefix("mod ")
            });
            if let (true, Some(module)) = (is_for_tests(pair[0]), module) {
                let (dir, file) = name.rsplit_once('/').unwrap();
                let stem = file.trim_end_matches(".rs");
                let dir = if matches!(stem, "lib" | "main" | "mod") {
                    dir.to_owned()
                } else {
                    format!("{dir}/{stem}")
                };
                tests.push(format!("{dir}/{module}"));
            }
        }
    }
    files.retain(|(name, _)| {
        !tests.iter().any(|t| {
            name.strip_prefix(t.as_str())
                .is_some_and(|rest| rest == ".rs" || rest.starts_with('/'))
        })
    });
    files.sort();
    files
}
