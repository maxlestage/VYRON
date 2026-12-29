//! The number of a project's version: which files say it, and what they say.
//! For whoever prepares a release: every one of them has to change.

use crate::release::Number;
use regex::Regex;
use std::ops::Range;
use std::path::Path;
use std::sync::LazyLock;

/// The files that say the version of what they are in, whole names.
const NAMED: [&str; 16] = [
    "cargo.toml",
    "pyproject.toml",
    "package.json",
    "composer.json",
    "setup.py",
    "setup.cfg",
    "pom.xml",
    "build.gradle",
    "build.gradle.kts",
    "gradle.properties",
    "pubspec.yaml",
    "chart.yaml",
    "mix.exs",
    "cmakelists.txt",
    "__init__.py",
    "version",
];

/// Those that have the name of the project before this.
const ENDS: [&str; 4] = ["csproj", "fsproj", "gemspec", "podspec"];

/// The files of code that are there for the version alone: `version.go`.
const ALONE: [&str; 4] = ["version", "_version", "__version__", "__about__"];

/// What a tool writes again by itself, with the versions of all it uses.
pub(crate) const LOCKS: [&str; 10] = [
    "cargo.lock",
    "package-lock.json",
    "npm-shrinkwrap.json",
    "pnpm-lock.yaml",
    "yarn.lock",
    "composer.lock",
    "gemfile.lock",
    "poetry.lock",
    "uv.lock",
    "pubspec.lock",
];

/// `version = "1.2.0"`, `"version": "1.2.0"`, `spec.version = '1.2.0'`,
/// `const Version = "1.2.0"`, `<version>1.2.0</version>`, `VERSION 1.2.0`.
static SAID: LazyLock<Regex> = LazyLock::new(|| {
    crate::pattern::fixed(
        r#"(?i)(?:^|[\s"'<.(_])version(?:__)?["'>]?\s*(?::?=>?|:)?\s*["']?v?(\d+\.\d+\.\d+(?:-[0-9a-z.]+)?)(?:$|[^\w.])"#,
    )
});

/// A number of version anywhere in a text.
static NUMBER: LazyLock<Regex> =
    LazyLock::new(|| crate::pattern::fixed(r"\d+\.\d+\.\d+(?:-[0-9A-Za-z.]*[0-9A-Za-z])?"));

pub(crate) fn name_of(rel: &Path) -> String {
    let name = rel.file_name().unwrap_or_default();
    name.to_string_lossy().to_ascii_lowercase()
}

/// Whether a file is one that says the version of a project.
pub fn holds_version(rel: &Path) -> bool {
    let name = name_of(rel);
    let (stem, end) = name.rsplit_once('.').unwrap_or((&name, ""));
    NAMED.contains(&&*name) || ENDS.contains(&end) || ALONE.contains(&stem)
}

/// Whether a release changes this file: one that says the version, one that a
/// tool writes from it, or a [document](crate::change::is_document).
pub fn is_of_release(rel: &Path) -> bool {
    holds_version(rel) || LOCKS.contains(&&*name_of(rel)) || crate::change::is_document(rel)
}

/// The version a file says, and its line from 1: that of the project, and not
/// of what it uses.
pub fn version_in(rel: &Path, text: &str) -> Option<(usize, String)> {
    place_in(rel, text).map(|(line, place)| (line, text[place].to_owned()))
}

/// Where a file says its version: the line from 1, and the bytes of the number.
pub fn place_in(rel: &Path, text: &str) -> Option<(usize, Range<usize>)> {
    let name = name_of(rel);
    if matches!(&*name, "version" | "version.txt") {
        let first = text.lines().next()?.trim_end();
        let number = first.trim_start().trim_start_matches('v');
        let from = first.len() - number.len();
        return Number::parse(number).map(|_| (1, from..first.len()));
    }
    let toml = name.ends_with(".toml");
    let (mut inside, mut of_parent) = (true, false);
    let mut next = 0;
    for (at, line) in text.split_inclusive('\n').enumerate() {
        let from = next;
        next += line.len();
        let line = line.trim_end_matches(['\n', '\r']);
        let start = line.trim_start();
        if toml && start.starts_with('[') {
            let table = start.trim_matches(|c: char| "[] \t".contains(c));
            let ours = ["package", "workspace.package", "project", "tool.poetry"];
            inside = ours.contains(&table);
        }
        of_parent = (of_parent || line.contains("<parent>")) && !line.contains("</parent>");
        // A key of a table on one line is of what the project uses.
        let other = toml && !start.starts_with("version");
        if !inside || of_parent || other || start.starts_with(['#', '/']) {
            continue;
        }
        // `rust-version`, `target_version`: `_` begins a name of Python.
        let found = SAID.captures(line).filter(|found| {
            let word = found.get(0).map_or("", |all| all.as_str());
            !word.starts_with('_') || line.contains("__version")
        });
        if let Some(number) = found.and_then(|found| found.get(1)) {
            return Some((at + 1, from + number.start()..from + number.end()));
        }
    }
    None
}

/// Whether a text names this version: `1.2.0` is not in `11.2.0`.
pub fn names_version(text: &str, version: &str) -> bool {
    NUMBER.find_iter(text).any(|found| {
        let before = text[..found.start()].chars().next_back();
        found.as_str() == version && before != Some('.')
    })
}

/// The number of a tag: `v1.2.0` and `shop-1.2.0` give `1.2.0`.
pub fn of_tag(tag: &str) -> Option<String> {
    let found = NUMBER.find(tag)?;
    let whole = found.end() == tag.trim_end().len();
    (whole && Number::parse(found.as_str()).is_some()).then(|| found.as_str().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(name: &str, text: &str) -> Option<(usize, String)> {
        assert!(holds_version(Path::new(name)), "{name}");
        version_in(Path::new(name), text)
    }

    #[test]
    fn a_file_says_the_version_of_its_project() {
        let cargo = "[dependencies]\nserde = { version = \"9.9.9\" }\n[package]\nrust-version = \"1.80.0\"\nversion = \"1.2.0\"\n";
        for (name, text, line) in [
            ("Cargo.toml", cargo, 5),
            (
                "shop/package.json",
                "{\n  \"name\": \"shop\",\n  \"version\": \"1.2.0\",\n",
                3,
            ),
            (
                "pyproject.toml",
                "[project]\nname = \"shop\"\nversion = \"1.2.0\"\n",
                3,
            ),
            (
                "setup.py",
                "setup(\n    name=\"shop\", version=\"1.2.0\",\n)\n",
                2,
            ),
            ("shop/__init__.py", "__version__ = \"1.2.0\"\n", 1),
            (
                "shop.gemspec",
                "Gem::Specification.new do |s|\n  s.version = '1.2.0'\n",
                2,
            ),
            (
                "version.go",
                "package shop\n\nconst Version = \"1.2.0\"\n",
                3,
            ),
            ("build.gradle", "group 'shop'\nversion '1.2.0'\n", 2),
            (
                "CMakeLists.txt",
                "project(shop VERSION 1.2.0 LANGUAGES C)\n",
                1,
            ),
            ("Shop.csproj", "<Project>\n<Version>1.2.0</Version>\n", 2),
            (
                "pom.xml",
                "<parent>\n<version>9.9.9</version>\n</parent>\n<version>1.2.0</version>\n",
                4,
            ),
            ("VERSION", "1.2.0\n", 1),
        ] {
            assert_eq!(of(name, text), Some((line, "1.2.0".into())), "{name}");
        }
    }

    #[test]
    fn what_a_project_uses_is_not_its_version() {
        for (name, text) in [
            (
                "Cargo.toml",
                "[package]\nversion.workspace = true\n[dependencies.serde]\nversion = \"1.2.0\"\n",
            ),
            ("Cargo.toml", "[package]\nserde = { version = \"1.2.0\" }\n"),
            ("package.json", "{ \"engines\": { \"node\": \"1.2.0\" } }"),
            (
                "setup.py",
                "min_version = \"1.2.0\"\n# version = \"1.2.0\"\n",
            ),
            ("version.py", "version = read()\n"),
        ] {
            assert_eq!(of(name, text), None, "{name}: {text}");
        }
    }

    #[test]
    fn a_release_changes_some_files_only() {
        for yes in [
            "Cargo.lock",
            "CHANGELOG.md",
            "web/package.json",
            "docs/a.txt",
        ] {
            assert!(is_of_release(Path::new(yes)), "{yes}");
        }
        for no in ["src/main.rs", "conversion.py", "data.json", "deploy.sh"] {
            assert!(!is_of_release(Path::new(no)), "{no}");
        }
    }

    #[test]
    fn a_version_is_named_whole() {
        assert!(names_version("## [1.2.0] - today", "1.2.0"));
        assert!(names_version("Since v1.2.0.", "1.2.0"));
        for no in ["11.2.0", "1.2.01", "0.1.2.0", "1.2.0-beta.1"] {
            assert!(!names_version(no, "1.2.0"), "{no}");
        }
        assert_eq!(of_tag("v1.2.0").as_deref(), Some("1.2.0"));
        assert_eq!(of_tag("shop-1.2.0-rc.1").as_deref(), Some("1.2.0-rc.1"));
        assert_eq!(of_tag("build-1.2.0-ok!"), None);
        assert_eq!(of_tag("nightly"), None);
    }
}
