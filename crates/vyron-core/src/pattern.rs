//! The regular expressions written in the code of VYRON.

use regex::Regex;

/// A regular expression written in VYRON's code, compiled.
///
/// It cannot fail for a person: the pattern is a literal of the code, the
/// same at each run, and the test `every_fixed_pattern_compiles` compiles
/// every one of them, in every crate (those given here directly, and those
/// of the tables of rules, which their own tests compile whole). A pattern
/// that does not compile is a mistake of VYRON's code, found by the tests,
/// never by a person.
pub fn fixed(pattern: &str) -> Regex {
    match Regex::new(pattern) {
        Ok(re) => re,
        Err(e) => panic!("a pattern of VYRON's code does not compile: {e}"),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use regex::Regex;
    use std::path::Path;

    /// The text of the literal at the start of `s` (a string, raw or not).
    fn literal(s: &str) -> Option<String> {
        if let Some(raw) = s.strip_prefix('r') {
            let hashes = raw.len() - raw.trim_start_matches('#').len();
            let body = raw[hashes..].strip_prefix('"')?;
            let end = body.find(&format!("\"{}", "#".repeat(hashes)))?;
            return Some(body[..end].to_owned());
        }
        let body = s.strip_prefix('"')?;
        let mut out = String::new();
        let mut rest = body;
        while let Some(c) = rest.chars().next() {
            rest = &rest[c.len_utf8()..];
            match c {
                '"' => return Some(out),
                '\\' => {
                    let e = rest.chars().next()?;
                    rest = &rest[e.len_utf8()..];
                    match e {
                        'n' => out.push('\n'),
                        't' => out.push('\t'),
                        'r' => out.push('\r'),
                        '0' => out.push('\0'),
                        // A line continued: the spaces after it are dropped.
                        '\n' => rest = rest.trim_start(),
                        other => out.push(other),
                    }
                }
                c => out.push(c),
            }
        }
        None
    }

    /// The files of Rust under `dir`, by path, and their text.
    fn sources(dir: &Path, out: &mut Vec<(String, String)>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                sources(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                let text = std::fs::read_to_string(&path).unwrap();
                out.push((path.display().to_string(), text));
            }
        }
    }

    /// The sources of every crate of VYRON: those beside this one's.
    pub(crate) fn every_source() -> Vec<(String, String)> {
        let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut files = Vec::new();
        for entry in std::fs::read_dir(crates).unwrap().flatten() {
            let src = entry.path().join("src");
            if src.is_dir() {
                sources(&src, &mut files);
            }
        }
        files
    }

    #[test]
    fn every_fixed_pattern_compiles() {
        let files = every_source();
        let mut checked = 0;
        for (path, text) in &files {
            if Path::new(path).ends_with("vyron-core/src/pattern.rs") {
                continue; // Its own test of a broken pattern.
            }
            for (at, _) in text.match_indices("pattern::fixed(") {
                let after = text[at + "pattern::fixed(".len()..].trim_start();
                let Some(pattern) = literal(after) else {
                    continue; // A pattern of a table, or this file's own words.
                };
                if let Err(e) = Regex::new(&pattern) {
                    panic!("{path}: {pattern:?} does not compile: {e}");
                }
                checked += 1;
            }
        }
        assert!(checked >= 50, "only {checked} patterns found");
    }

    #[test]
    #[should_panic(expected = "does not compile")]
    fn a_broken_pattern_is_a_mistake_of_the_code() {
        super::fixed("(unclosed");
    }
}
