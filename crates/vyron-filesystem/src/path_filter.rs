//! Which files of the project a search goes through: the patterns typed in
//! "files to include" and "files to exclude".
//!
//! Patterns are separated by commas and matched against the path of a file
//! relative to the root, with `/` between folders: `*` is any part of a
//! name, `?` one character, `**` any number of folders, `{a,b}` either.
//! A pattern names a file or a folder anywhere in the project (`*.rs`,
//! `tests`), unless it starts with `./`: then from the root only
//! (`./src`). A folder takes all it holds.

use std::path::Path;

/// The files to include and those to exclude.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PathFilter {
    include: Vec<Vec<String>>,
    exclude: Vec<Vec<String>>,
}

impl PathFilter {
    /// The filter of what was typed in the two fields.
    pub fn new(include: &str, exclude: &str) -> PathFilter {
        PathFilter {
            include: patterns(include),
            exclude: patterns(exclude),
        }
    }

    /// Whether it lets every file through.
    pub fn is_empty(&self) -> bool {
        self.include.is_empty() && self.exclude.is_empty()
    }

    /// Whether a file, relative to the root, is searched.
    pub fn allows(&self, path: &Path) -> bool {
        let parts: Vec<String> = path
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect();
        let parts: Vec<&str> = parts.iter().map(String::as_str).collect();
        let hit = |list: &[Vec<String>]| list.iter().any(|p| matches(p, &parts));
        (self.include.is_empty() || hit(&self.include)) && !hit(&self.exclude)
    }
}

/// The patterns of a field, each as its folders, with the braces opened.
fn patterns(field: &str) -> Vec<Vec<String>> {
    split_commas(field)
        .iter()
        .flat_map(|p| braces(p))
        .filter_map(|p| {
            let p = p.trim().replace('\\', "/");
            let p = p.trim_end_matches('/');
            if p.is_empty() || p == "." {
                return None;
            }
            let mut parts: Vec<String> = match p.strip_prefix("./") {
                Some(rest) => rest.split('/').map(str::to_owned).collect(),
                None => {
                    let mut v = vec!["**".to_owned()];
                    v.extend(p.trim_start_matches('/').split('/').map(str::to_owned));
                    v
                }
            };
            parts.retain(|s| !s.is_empty());
            // A folder takes what it holds.
            parts.push("**".to_owned());
            Some(parts)
        })
        .collect()
}

/// The patterns between the commas that are not in braces.
fn split_commas(field: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut current = String::new();
    for c in field.chars() {
        match c {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                out.push(std::mem::take(&mut current));
                continue;
            }
            _ => {}
        }
        current.push(c);
    }
    out.push(current);
    out
}

/// `a{b,c}d` as `abd` and `acd`, the first braces first.
fn braces(pattern: &str) -> Vec<String> {
    let Some(open) = pattern.find('{') else {
        return vec![pattern.to_owned()];
    };
    let mut depth = 0;
    let mut close = None;
    for (i, c) in pattern[open..].char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    close = Some(open + i);
                    break;
                }
            }
            _ => {}
        }
    }
    let Some(close) = close else {
        return vec![pattern.to_owned()];
    };
    let (before, inside, after) = (
        &pattern[..open],
        &pattern[open + 1..close],
        &pattern[close + 1..],
    );
    split_commas(inside)
        .iter()
        .flat_map(|choice| braces(&format!("{before}{choice}{after}")))
        .collect()
}

/// Whether the folders of a path match those of a pattern.
fn matches(pattern: &[String], path: &[&str]) -> bool {
    match pattern.split_first() {
        None => path.is_empty(),
        Some((first, rest)) if first == "**" => {
            (0..=path.len()).any(|skip| matches(rest, &path[skip..]))
        }
        Some((first, rest)) => match path.split_first() {
            Some((name, others)) => name_matches(first, name) && matches(rest, others),
            None => false,
        },
    }
}

/// Whether a name matches a part of a pattern, with `*` and `?`.
fn name_matches(pattern: &str, name: &str) -> bool {
    let pattern: Vec<char> = pattern.chars().collect();
    let name: Vec<char> = name.chars().collect();
    let (mut p, mut n) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while n < name.len() {
        if p < pattern.len() && (pattern[p] == '?' || pattern[p] == name[n]) {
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
    pattern[p..].iter().all(|c| *c == '*')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(f: &PathFilter, path: &str) -> bool {
        f.allows(Path::new(path))
    }

    #[test]
    fn nothing_typed_lets_all_through() {
        let f = PathFilter::new("", " , ");
        assert!(f.is_empty());
        assert!(ok(&f, "src/main.rs"));
    }

    #[test]
    fn names_and_folders_anywhere() {
        let f = PathFilter::new("*.rs, docs", "");
        assert!(ok(&f, "main.rs"));
        assert!(ok(&f, "crates/core/src/lib.rs"));
        assert!(ok(&f, "docs/guide.md"));
        assert!(ok(&f, "site/docs/index.html"));
        assert!(!ok(&f, "README.md"));
        assert!(!ok(&f, "src/main.rs.bak"));
    }

    #[test]
    fn from_the_root_with_a_dot() {
        let f = PathFilter::new("./src", "");
        assert!(ok(&f, "src/a/b.rs"));
        assert!(!ok(&f, "crates/src/b.rs"));
        let f = PathFilter::new("./src/*.rs", "");
        assert!(ok(&f, "src/b.rs"));
        assert!(!ok(&f, "src/a/b.rs"));
    }

    #[test]
    fn stars_braces_and_exclusions() {
        let f = PathFilter::new("src/**/*.{ts,tsx}", "*.test.*, generated/");
        assert!(ok(&f, "src/app.ts"));
        assert!(ok(&f, "web/src/ui/button.tsx"));
        assert!(!ok(&f, "src/app.js"));
        assert!(!ok(&f, "src/app.test.ts"));
        assert!(!ok(&f, "src/generated/api.ts"));
        let f = PathFilter::new("", "{target,node_modules}, ?.txt");
        assert!(!ok(&f, "target/debug/x"));
        assert!(!ok(&f, "web/node_modules/a/index.js"));
        assert!(!ok(&f, "a.txt"));
        assert!(ok(&f, "ab.txt"));
        assert!(ok(&f, "src/targets.rs"));
    }
}
