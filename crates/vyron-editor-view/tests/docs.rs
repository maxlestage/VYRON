//! The documentation of the repository: in each language a short README
//! that leads to one short guide per task, the same guides in English,
//! French and Spanish, and no link that leads nowhere. Checked with the
//! link checker VYRON uses on any Markdown file.

use std::path::{Path, PathBuf};
use vyron_editor_view::markdown_links::{Broken, broken_links};

/// Each language, with its README.
const LANGUAGES: [(&str, &str); 3] = [
    ("en", "README.md"),
    ("fr", "README.fr.md"),
    ("es", "README.es.md"),
];
/// The longest README, in lines: a landing page, not a manual.
const README_LINES: usize = 110;
/// The longest guide, in lines.
const GUIDE_LINES: usize = 130;
/// The longest line, in characters: no paragraph that runs for pages.
const LINE_CHARS: usize = 600;
/// The fewest guides: the tasks the README used to tell in one breath.
const FEWEST_GUIDES: usize = 12;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

/// The names of the guides of a language, in order.
fn guides(lang: &str) -> Vec<String> {
    let dir = root().join("docs/guides").join(lang);
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".md"))
        .collect();
    names.sort();
    names
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The lines of a text longer than `LINE_CHARS`, with their number.
fn long_lines(text: &str) -> Vec<(usize, usize)> {
    text.lines()
        .enumerate()
        .map(|(i, l)| (i + 1, l.chars().count()))
        .filter(|&(_, n)| n > LINE_CHARS)
        .collect()
}

fn headings(text: &str) -> usize {
    text.lines().filter(|l| l.starts_with("## ")).count()
}

#[test]
fn every_guide_is_written_in_the_three_languages() {
    let en = guides("en");
    assert!(
        en.len() >= FEWEST_GUIDES,
        "{} guides only: {en:?}",
        en.len()
    );
    for (lang, _) in &LANGUAGES[1..] {
        assert_eq!(guides(lang), en, "the guides in {lang}");
    }
    for name in &en {
        let parts: Vec<usize> = LANGUAGES
            .iter()
            .map(|(lang, _)| headings(&read(&root().join("docs/guides").join(lang).join(name))))
            .collect();
        assert!(
            parts.iter().all(|&n| n == parts[0]),
            "{name}: not the same parts in each language: {parts:?}"
        );
    }
}

#[test]
fn the_readme_is_a_landing_page_that_leads_to_every_guide() {
    for (lang, readme) in LANGUAGES {
        let text = read(&root().join(readme));
        let lines = text.lines().count();
        assert!(lines <= README_LINES, "{readme}: {lines} lines");
        assert_eq!(long_lines(&text), [], "{readme}: (line, characters)");
        for name in guides(lang) {
            let link = format!("(docs/guides/{lang}/{name})");
            assert!(text.contains(&link), "{readme} does not lead to {link}");
        }
        for (_, other) in LANGUAGES {
            if other != readme {
                assert!(
                    text.contains(&format!("({other})")),
                    "{readme} does not lead to {other}"
                );
            }
        }
    }
}

#[test]
fn the_guides_are_short_and_lead_back() {
    for (lang, readme) in LANGUAGES {
        for name in guides(lang) {
            let path = root().join("docs/guides").join(lang).join(&name);
            let text = read(&path);
            let shown = format!("{lang}/{name}");
            assert!(text.starts_with("# "), "{shown}: no title");
            let lines = text.lines().count();
            assert!(lines <= GUIDE_LINES, "{shown}: {lines} lines");
            assert_eq!(long_lines(&text), [], "{shown}: (line, characters)");
            assert!(
                text.contains(&format!("(../../../{readme})"))
                    || text.contains(&format!("(../../../{readme}#")),
                "{shown} does not lead back to {readme}"
            );
            for (other, _) in LANGUAGES {
                if other != lang {
                    assert!(
                        text.contains(&format!("(../{other}/{name})")),
                        "{shown} does not lead to its {other} version"
                    );
                }
            }
        }
    }
}

#[test]
fn no_link_of_the_documentation_leads_nowhere() {
    let mut files: Vec<PathBuf> = LANGUAGES.iter().map(|(_, r)| root().join(r)).collect();
    for (lang, _) in LANGUAGES {
        for name in guides(lang) {
            files.push(root().join("docs/guides").join(lang).join(name));
        }
    }
    let mut broken = Vec::new();
    for file in files {
        let text = read(&file);
        for link in broken_links(&text, file.parent().unwrap(), &|_| false) {
            let what = match link.broken {
                Broken::NoFile(f) => format!("no file {f}"),
                Broken::NoTitle(a) => format!("no title #{a}"),
                Broken::NoTitleIn(a, f) => format!("no title #{a} in {f}"),
            };
            broken.push(format!("{}: {what}", file.display()));
        }
    }
    assert_eq!(broken, Vec::<String>::new());
}
