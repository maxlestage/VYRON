//! File nesting: `main.ts` holds `main.js` and `main.js.map`, `Cargo.toml`
//! holds `Cargo.lock`, in the explorer.
//!
//! The rules are those of Visual Studio Code's `explorer.fileNesting.patterns`,
//! so the same settings work in both:
//!
//! - a key names the parent; it may hold one `*`, whose text is `${capture}`;
//! - its value lists the children, separated by commas; they may use
//!   `${capture}`, `${basename}` (the parent's name without its extension),
//!   `${extname}` (the parent's extension, without the dot), `${dirname}`
//!   (the name of the folder) and `*` (any text).
//!
//! Only files are nested, one level deep: the children of a child go to its
//! parent. Names are compared without regard to case.

use crate::tree::Entry;
use std::collections::HashMap;

/// One rule: a parent and its children.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Rule {
    parent: Vec<char>,
    children: Vec<String>,
}

/// The nesting rules of the settings.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Nesting {
    rules: Vec<Rule>,
}

impl Nesting {
    /// The rules, from `pattern → children` pairs; an empty pattern is ignored.
    pub fn new<K: AsRef<str>, V: AsRef<str>>(
        patterns: impl IntoIterator<Item = (K, V)>,
    ) -> Nesting {
        let rules = patterns
            .into_iter()
            .filter_map(|(k, v)| {
                let parent = k.as_ref().trim();
                if parent.is_empty() {
                    return None;
                }
                let children = v
                    .as_ref()
                    .split(',')
                    .map(str::trim)
                    .filter(|c| !c.is_empty())
                    .map(String::from)
                    .collect::<Vec<_>>();
                (!children.is_empty()).then(|| Rule {
                    parent: parent.chars().collect(),
                    children,
                })
            })
            .collect();
        Nesting { rules }
    }

    /// No rule: nothing is nested.
    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }

    /// Puts the children under their parents. `entries` keep their order;
    /// `dirname` is the name of their folder.
    pub fn group(&self, entries: Vec<Entry>, dirname: &str) -> Vec<Entry> {
        if self.rules.is_empty() {
            return entries;
        }
        let names: Vec<Vec<char>> = entries.iter().map(|e| e.name.chars().collect()).collect();
        let mut exact: HashMap<String, usize> = HashMap::new();
        for (i, e) in entries.iter().enumerate() {
            if !e.is_dir {
                exact.entry(e.name.to_lowercase()).or_insert(i);
            }
        }
        let mut parent_of: Vec<Option<usize>> = vec![None; entries.len()];
        let root = |parent_of: &[Option<usize>], mut i: usize| {
            let mut steps = 0;
            while let Some(p) = parent_of[i] {
                i = p;
                steps += 1;
                if steps > parent_of.len() {
                    break;
                }
            }
            i
        };
        for (p, entry) in entries.iter().enumerate() {
            if entry.is_dir {
                continue;
            }
            let (basename, extname) = split_extension(&entry.name);
            for rule in &self.rules {
                let Some(capture) = capture(&rule.parent, &names[p]) else {
                    continue;
                };
                for child in &rule.children {
                    let pattern = child
                        .replace("${capture}", &capture)
                        .replace("${basename}", basename)
                        .replace("${extname}", extname)
                        .replace("${dirname}", dirname);
                    let mut claim = |c: usize| {
                        if c != p
                            && !entries[c].is_dir
                            && parent_of[c].is_none()
                            && root(&parent_of, p) != c
                        {
                            parent_of[c] = Some(p);
                        }
                    };
                    if pattern.contains(['*', '?']) {
                        let pattern: Vec<char> = pattern.chars().collect();
                        for (c, name) in names.iter().enumerate() {
                            if capture_any(&pattern, name) {
                                claim(c);
                            }
                        }
                    } else if let Some(&c) = exact.get(&pattern.to_lowercase()) {
                        claim(c);
                    }
                }
            }
        }
        let roots: Vec<usize> = (0..entries.len()).map(|i| root(&parent_of, i)).collect();
        let mut children: Vec<Vec<Entry>> = vec![Vec::new(); entries.len()];
        let mut slots: Vec<Option<Entry>> = entries.into_iter().map(Some).collect();
        for i in 0..slots.len() {
            if roots[i] != i {
                let child = slots[i].take().expect("each entry is taken once");
                children[roots[i]].push(child);
            }
        }
        slots
            .into_iter()
            .zip(children)
            .filter_map(|(slot, kids)| {
                slot.map(|mut e| {
                    e.children = kids;
                    e
                })
            })
            .collect()
    }
}

/// `name` without its extension, and its extension without the dot.
/// A name that starts with a dot (`.gitignore`) has no extension.
fn split_extension(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i + 1..]),
        _ => (name, ""),
    }
}

fn same(a: char, b: char) -> bool {
    a == b || a.to_lowercase().eq(b.to_lowercase())
}

/// Matches `name` against a parent pattern with at most one `*`; returns
/// what the `*` stood for (empty when there is none).
fn capture(pattern: &[char], name: &[char]) -> Option<String> {
    match pattern.iter().position(|&c| c == '*') {
        None => (pattern.len() == name.len()
            && pattern.iter().zip(name).all(|(&a, &b)| same(a, b)))
        .then(String::new),
        Some(star) => {
            let (head, tail) = (&pattern[..star], &pattern[star + 1..]);
            if tail.contains(&'*') {
                // Only one capture: the rest must match as a wildcard.
                return capture_any(pattern, name).then(String::new);
            }
            if name.len() < head.len() + tail.len() {
                return None;
            }
            let start_ok = head.iter().zip(name).all(|(&a, &b)| same(a, b));
            let end_ok = tail
                .iter()
                .zip(&name[name.len() - tail.len()..])
                .all(|(&a, &b)| same(a, b));
            (start_ok && end_ok).then(|| name[head.len()..name.len() - tail.len()].iter().collect())
        }
    }
}

/// Whether `name` matches `pattern`, with `*` (any text) and `?` (one character).
fn capture_any(pattern: &[char], name: &[char]) -> bool {
    let (mut p, mut n) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while n < name.len() {
        if p < pattern.len() && (pattern[p] == '?' || same(pattern[p], name[n])) {
            p += 1;
            n += 1;
        } else if p < pattern.len() && pattern[p] == '*' {
            star = Some((p, n));
            p += 1;
        } else if let Some((sp, sn)) = star {
            p = sp + 1;
            n = sn + 1;
            star = Some((sp, sn + 1));
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|&c| c == '*')
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn files(names: &[&str]) -> Vec<Entry> {
        names
            .iter()
            .map(|n| Entry {
                name: n.to_string(),
                path: PathBuf::from(n),
                is_dir: n.ends_with('/'),
                children: Vec::new(),
            })
            .collect()
    }

    fn shape(entries: &[Entry]) -> Vec<String> {
        entries
            .iter()
            .map(|e| {
                if e.children.is_empty() {
                    e.name.clone()
                } else {
                    let kids: Vec<_> = e.children.iter().map(|c| c.name.as_str()).collect();
                    format!("{} [{}]", e.name, kids.join(", "))
                }
            })
            .collect()
    }

    #[test]
    fn the_example_of_visual_studio_code() {
        let nesting = Nesting::new([
            ("*.ts", "${capture}.js, ${capture}.d.ts, ${capture}.js.map"),
            ("*.js", "${capture}.js.map"),
            (
                "package.json",
                "package-lock.json, yarn.lock, pnpm-lock.yaml",
            ),
        ]);
        let grouped = nesting.group(
            files(&[
                "src/",
                "app.d.ts",
                "app.js",
                "app.js.map",
                "app.ts",
                "lone.js",
                "lone.js.map",
                "package-lock.json",
                "package.json",
                "README.md",
            ]),
            "web",
        );
        assert_eq!(
            shape(&grouped),
            [
                "src/",
                "app.ts [app.d.ts, app.js, app.js.map]",
                "lone.js [lone.js.map]",
                "package.json [package-lock.json]",
                "README.md",
            ],
            "the children of app.js go up to app.ts, one level only"
        );
    }

    #[test]
    fn every_token_and_wildcards() {
        let nesting = Nesting::new([
            ("*.component.ts", "${capture}.component.*"),
            ("index.*", "${dirname}.${extname}.snap"),
            ("Cargo.toml", "Cargo.lock, rust-toolchain*"),
            ("*.tex", "${basename}.aux, ${basename}.log"),
        ]);
        let grouped = nesting.group(
            files(&[
                "Cargo.lock",
                "Cargo.toml",
                "header.component.css",
                "header.component.html",
                "header.component.ts",
                "index.js",
                "memo.aux",
                "memo.log",
                "memo.tex",
                "rust-toolchain.toml",
                "ui.js.snap",
            ]),
            "ui",
        );
        assert_eq!(
            shape(&grouped),
            [
                "Cargo.toml [Cargo.lock, rust-toolchain.toml]",
                "header.component.ts [header.component.css, header.component.html]",
                "index.js [ui.js.snap]",
                "memo.tex [memo.aux, memo.log]",
            ]
        );
    }

    #[test]
    fn case_folders_and_cycles() {
        let nesting = Nesting::new([("*.md", "${capture}.txt"), ("*.txt", "${capture}.md")]);
        let grouped = nesting.group(files(&["notes.md", "NOTES.TXT", "notes.md/"]), "x");
        assert_eq!(shape(&grouped), ["notes.md [NOTES.TXT]", "notes.md/"]);
        assert!(Nesting::new([("", "a"), ("b", " , ")]).is_empty());
        assert_eq!(split_extension(".gitignore"), (".gitignore", ""));
        assert_eq!(split_extension("a.b.c"), ("a.b", "c"));
    }
}
