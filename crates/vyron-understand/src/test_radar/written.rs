//! The tests that a file of code holds, each at its line and named as its tool
//! names it, so that one can be run from where it is written. Rust, Rythme,
//! Go, Python and scripts of a shell have their own readers.

use super::{Kind, Suggestion, folder_of, suggest_all};
use regex::Regex;
use std::path::Path;
use std::sync::LazyLock;
use vyron_filesystem::made_of::Source;

/// A test where it is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Written {
    /// Its line, from 0.
    pub line: usize,
    /// Its class; none when its tool names it by its file.
    pub suite: Option<String>,
    /// Its name.
    pub name: String,
}

/// Longer texts are left alone: they are written by programs.
const LONGEST: usize = 1 << 20;

/// The tools that may run the tests of a file, by its language.
pub fn kinds_of(file: &Path) -> &'static [Kind] {
    let end = file.extension().and_then(|e| e.to_str());
    match end.unwrap_or_default() {
        "rs" => &[Kind::Cargo],
        "go" => &[Kind::Go],
        "py" | "pyi" => &[Kind::Pytest],
        "ry" => &[Kind::Rythme],
        "js" | "jsx" | "mjs" | "cjs" | "ts" | "tsx" | "mts" | "cts" | "vue" | "svelte" => {
            &[Kind::Js]
        }
        "bats" => &[Kind::Bats],
        "java" | "kt" | "scala" | "groovy" => {
            &[Kind::Other(Source::Maven), Kind::Other(Source::Gradle)]
        }
        "cs" | "fs" | "vb" => &[Kind::Other(Source::DotNet)],
        "php" => &[Kind::Other(Source::Composer)],
        "rb" => &[Kind::Other(Source::Ruby)],
        "swift" => &[Kind::Other(Source::Swift)],
        "dart" => &[Kind::Other(Source::Dart)],
        "ex" | "exs" => &[Kind::Other(Source::Mix)],
        "zig" => &[Kind::Other(Source::Zig)],
        "c" | "cc" | "cpp" | "cxx" | "h" | "hh" | "hpp" | "hxx" => &[Kind::Other(Source::CMake)],
        _ => &[],
    }
}

/// What a test of a page takes its words from.
const PAGES: &str = "@playwright/test";

/// How the project `root` tests the language of `file`, a path from it: from
/// the nearest of its projects that has the file, of those that `may` run.
/// Never with the tool of another language.
pub fn for_file(root: &Path, file: &Path, may: &dyn Fn(&Path) -> bool) -> Option<Suggestion> {
    let kinds = kinds_of(file);
    if kinds.is_empty() {
        return None;
    }
    let whole = root.join(file);
    let holds = |s: &Suggestion| {
        let folder = folder_of(&s.command, root);
        whole
            .starts_with(&folder)
            .then(|| folder.components().count())
    };
    let all = suggest_all(root, may).into_iter();
    let mut near: Vec<(usize, Suggestion)> = all
        .filter(|s| kinds.contains(&s.kind))
        .filter_map(|s| Some((holds(&s)?, s)))
        .collect();
    // The first one of the nearest folder.
    let nearest = near.iter().map(|(deep, _)| *deep).max()?;
    near.retain(|(deep, _)| *deep == nearest);
    let mut near = near.into_iter().map(|(_, s)| s);
    let first = near.next()?;
    // A test of a page says so: the other tools leave it.
    let pages = near.find(|s| super::reports::names_its_own(&s.command));
    let of_pages = || std::fs::read_to_string(&whole).is_ok_and(|text| text.contains(PAGES));
    Some(pages.filter(|_| of_pages()).unwrap_or(first))
}

/// The tests of a file, in their order.
pub fn written(file: &Path, text: &str) -> Vec<Written> {
    if text.len() > LONGEST {
        return Vec::new();
    }
    // Visual Studio starts its files with a mark.
    let text = text.trim_start_matches('\u{feff}');
    let stem = file.file_stem().and_then(|s| s.to_str());
    let stem = stem.unwrap_or_default();
    match kinds_of(file) {
        [Kind::Other(Source::Maven), ..] => classes(text, &JAVA),
        [Kind::Other(Source::DotNet)] => classes(text, &DOTNET),
        [Kind::Other(Source::Composer)] if stem.ends_with("Test") => classes(text, &PHP),
        [Kind::Other(Source::Swift)] => classes(text, &SWIFT),
        [Kind::Other(Source::Ruby)] if stem.ends_with("_spec") => said(text, &RSPEC),
        [Kind::Other(Source::Ruby)] => minitest(text),
        [Kind::Js] if is_js_test(file, stem) => said(text, &JS),
        [Kind::Other(Source::Dart)] if stem.ends_with("_test") => said(text, &DART),
        [Kind::Other(Source::Mix)] if stem.ends_with("_test") => said(text, &ELIXIR),
        [Kind::Bats] => said(text, &BATS),
        _ => Vec::new(),
    }
}

fn is_js_test(file: &Path, stem: &str) -> bool {
    let folder = |c: std::path::Component| {
        matches!(
            c.as_os_str().to_str(),
            Some("test" | "tests" | "__tests__" | "spec")
        )
    };
    stem.ends_with(".test")
        || stem.ends_with(".spec")
        || file
            .parent()
            .is_some_and(|dir| dir.components().any(folder))
}

/// The test that a line is in, among those that start `at` these lines: that
/// of its own line, the one it is in the body of, or the one it announces.
pub fn around(text: &str, at: &[usize], line: usize) -> Option<usize> {
    let lines: Vec<&str> = text.lines().collect();
    let indent = |line: &str| line.len() - line.trim_start().len();
    let above = at.iter().rposition(|start| *start <= line);
    if let Some(found) = above {
        let start = at[found];
        let own = indent(lines.get(start)?);
        let after = |text: &&str| {
            // What closes it, and what opens it on the line after.
            let closes = ["}", ")", "]", "{", "end"];
            let text_of = text.trim_start();
            !text_of.is_empty()
                && (indent(text) < own
                    || (indent(text) == own && !closes.iter().any(|c| text_of.starts_with(c))))
        };
        let last = line.min(lines.len().saturating_sub(1));
        let out = lines
            .get(start + 1..=last)
            .unwrap_or_default()
            .iter()
            .any(after);
        if !out {
            return Some(found);
        }
    }
    // Its marks are above it: `#[test]`, `@Test`, `[Fact]`, and what is said
    // of it.
    let below = at.iter().position(|start| *start > line)?;
    let announces = |text: &&str| {
        let text = text.trim_start();
        ["#[", "@", "[", "//", "/*", "*", "#"]
            .iter()
            .any(|mark| text.starts_with(mark))
    };
    let between = lines.get(line..at[below])?;
    between.iter().all(announces).then_some(below)
}

/// How a language with classes marks its tests.
struct Classes {
    /// What names the package or the namespace.
    package: LazyLock<Regex>,
    /// Between it and a class.
    of: &'static str,
    /// Between a class and one inside it.
    inside: &'static str,
    /// What marks the test that follows.
    mark: LazyLock<Regex>,
    /// A method: its name is the first group there is.
    method: LazyLock<Regex>,
    /// Whether a method is a test by its name alone, in this text.
    by_name: fn(&str, &str) -> bool,
    /// Whether the parentheses belong to the name of a test marked.
    open: bool,
}

/// `void adds(`, `public async Task Adds(`.
const TYPED: &str = r"^\s*(?:[\w<>\[\],.?$]+\s+)+([\w$]+)\s*\(";

static JAVA: Classes = Classes {
    package: LazyLock::new(|| crate::pattern::fixed(r"^package\s+([\w.]+)")),
    of: ".",
    inside: "$",
    mark: LazyLock::new(|| {
        crate::pattern::fixed(
            r"^\s*@(?:[\w.]+\.)?(?:Test|ParameterizedTest|RepeatedTest|TestFactory|TestTemplate)\b",
        )
    }),
    method: LazyLock::new(|| {
        crate::pattern::fixed(&format!(
            r"\bfun\s+(?:<[^>]*>\s*)?(?:`([^`]+)`|(\w+))\s*\(|{TYPED}"
        ))
    }),
    by_name: |_, _| false,
    open: false,
};

static DOTNET: Classes = Classes {
    package: LazyLock::new(|| crate::pattern::fixed(r"^\s*(?i:namespace)\s+([\w.]+)")),
    of: ".",
    inside: "+",
    mark: LazyLock::new(|| {
        crate::pattern::fixed(
            r"^\s*\[(?:[\w.]+\.)?(?:Fact|Theory|Test|TestCase|TestCaseSource|TestMethod|DataTestMethod|StaFact|StaTheory)\b",
        )
    }),
    method: LazyLock::new(|| crate::pattern::fixed(TYPED)),
    by_name: |_, _| false,
    open: false,
};

static PHP: Classes = Classes {
    package: LazyLock::new(|| crate::pattern::fixed(r"^\s*namespace\s+([\w\\]+)")),
    of: r"\",
    inside: "::",
    mark: LazyLock::new(|| {
        crate::pattern::fixed(r"^\s*(?:#\[(?:[\w\\]+\\)?Test\b|/?\*+\s*@test\b)")
    }),
    method: LazyLock::new(|| crate::pattern::fixed(r"\bfunction\s+(\w+)\s*\(")),
    by_name: |name, _| name.starts_with("test"),
    open: false,
};

static SWIFT: Classes = Classes {
    // It has none: a module is named by its folder.
    package: LazyLock::new(|| crate::pattern::fixed(r"^package\s+([\w.]+)$")),
    of: ".",
    inside: "/",
    mark: LazyLock::new(|| crate::pattern::fixed(r"^\s*@Test\b")),
    method: LazyLock::new(|| crate::pattern::fixed(r"\bfunc\s+`?(\w+)`?\s*\(")),
    by_name: |name, text| name.starts_with("test") && text.contains("import XCTest"),
    open: true,
};

static CLASS: LazyLock<Regex> = LazyLock::new(|| {
    crate::pattern::fixed(
        r"^\s*(?:(?:public|private|protected|internal|fileprivate|static|final|abstract|open|sealed|data|inner|partial|readonly|unsafe|non-sealed)\s+)*(?:class|record|object|struct|interface|enum|actor|extension|trait)\s+(\w+)",
    )
});

/// What follows the marks that a line starts with, `@Test(…)` or `[Fact]`, on
/// this line.
fn after_marks(line: &str) -> &str {
    let mut rest = line;
    loop {
        let text = rest.trim_start();
        let from = match text.chars().next() {
            Some('@') => {
                1 + text[1..]
                    .find(|c: char| !c.is_alphanumeric() && !"_.".contains(c))
                    .unwrap_or(text.len() - 1)
            }
            Some('[') => 0,
            Some('#') if text.starts_with("#[") => 1,
            _ => return rest,
        };
        if !text[from..].starts_with(['(', '[']) {
            rest = &text[from..];
            continue;
        }
        let mut deep = 0usize;
        let mut end = text.len();
        for (at, c) in text[from..].char_indices() {
            match c {
                '(' | '[' => deep += 1,
                ')' | ']' => deep = deep.saturating_sub(1),
                _ => {}
            }
            if deep == 0 {
                end = from + at + c.len_utf8();
                break;
            }
        }
        rest = &text[end..];
    }
}

fn indent(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

fn classes(text: &str, how: &Classes) -> Vec<Written> {
    let mut out = Vec::new();
    let mut package = String::new();
    // The classes a line is in, each with how far it is.
    let mut around: Vec<(usize, String)> = Vec::new();
    let mut marked = false;
    for (at, line) in text.lines().enumerate() {
        if let Some(found) = how.package.captures(line) {
            package = found[1].to_owned();
            continue;
        }
        marked |= how.mark.is_match(line);
        let rest = after_marks(line);
        let words = rest.trim_start();
        if words.is_empty() || words.starts_with("//") || words.starts_with('*') {
            continue;
        }
        if words.starts_with("/*") {
            continue;
        }
        if let Some(found) = CLASS.captures(rest) {
            let far = indent(line);
            around.retain(|(other, _)| *other < far);
            around.push((far, found[1].to_owned()));
            marked = false;
            continue;
        }
        let Some(found) = how.method.captures(rest) else {
            continue;
        };
        let name = found.iter().skip(1).flatten().next();
        let Some(name) = name.map(|m| m.as_str()) else {
            continue;
        };
        let by_mark = std::mem::take(&mut marked);
        if !by_mark && !(how.by_name)(name, text) {
            continue;
        }
        around.retain(|(other, _)| *other < indent(line));
        let own: Vec<&str> = around.iter().map(|(_, name)| &**name).collect();
        let mut suite = own.join(how.inside);
        if !package.is_empty() {
            suite = format!("{package}{}{suite}", how.of);
        }
        out.push(Written {
            line: at,
            suite: Some(suite),
            name: match how.open && by_mark {
                true => format!("{name}()"),
                false => name.to_owned(),
            },
        });
    }
    out
}

static RUBY_CLASS: LazyLock<Regex> =
    LazyLock::new(|| crate::pattern::fixed(r"^\s*(?:class|module)\s+([\w:]+)"));
static RUBY_TEST: LazyLock<Regex> =
    LazyLock::new(|| crate::pattern::fixed(r"^\s*(?:def\s+(test_\w+[?!]?)|test\s+(.+?)\s+do\b)"));

/// The tests of Minitest, and those that Rails names with a sentence.
fn minitest(text: &str) -> Vec<Written> {
    let mut out = Vec::new();
    let mut around: Vec<(usize, String)> = Vec::new();
    for (at, line) in text.lines().enumerate() {
        if let Some(found) = RUBY_CLASS.captures(line) {
            let far = indent(line);
            around.retain(|(other, _)| *other < far);
            around.push((far, found[1].to_owned()));
            continue;
        }
        let Some(found) = RUBY_TEST.captures(line) else {
            continue;
        };
        let name = match (found.get(1), found.get(2)) {
            (Some(name), _) => name.as_str().to_owned(),
            (_, Some(said)) => match quoted(said.as_str()) {
                Some(said) => {
                    let words: Vec<&str> = said.split_whitespace().collect();
                    format!("test_{}", words.join("_"))
                }
                None => continue,
            },
            _ => continue,
        };
        let own: Vec<&str> = around.iter().map(|(_, name)| &**name).collect();
        if own.is_empty() {
            continue;
        }
        out.push(Written {
            line: at,
            suite: Some(own.join("::")),
            name,
        });
    }
    out
}

/// How a language names its tests with sentences.
struct Said {
    /// What starts a group, up to its sentence.
    group: LazyLock<Regex>,
    /// What starts a test, up to its sentence.
    test: LazyLock<Regex>,
    /// What its tool writes before the names.
    before: &'static str,
    /// Whether a group may be named by what it is about: `describe Cart do`.
    about: bool,
}

static JS: Said = Said {
    group: LazyLock::new(|| {
        crate::pattern::fixed(
            r"^\s*(?:test\.)?(?:describe|suite|context)(?:\.(?:only|skip|concurrent|sequential|each|for|parallel|serial|fixme))*\s*\(",
        )
    }),
    test: LazyLock::new(|| {
        crate::pattern::fixed(
            r"^\s*(?:it|test|specify)(?:\.(?:only|skip|todo|concurrent|sequential|failing|fails|fail|fixme|slow))*\s*\(",
        )
    }),
    before: "",
    about: false,
};
static DART: Said = Said {
    group: LazyLock::new(|| crate::pattern::fixed(r"^\s*group\s*\(")),
    test: LazyLock::new(|| crate::pattern::fixed(r"^\s*test(?:Widgets)?\s*\(")),
    before: "",
    about: false,
};
static ELIXIR: Said = Said {
    group: LazyLock::new(|| crate::pattern::fixed(r"^\s*describe\s+")),
    test: LazyLock::new(|| crate::pattern::fixed(r"^\s*(?:test|property)\s+")),
    before: "test",
    about: false,
};
static RSPEC: Said = Said {
    group: LazyLock::new(|| {
        crate::pattern::fixed(r"^\s*(?:RSpec\.)?[xf]?(?:describe|context|feature)[ (]+")
    }),
    test: LazyLock::new(|| crate::pattern::fixed(r"^\s*[xf]?(?:it|specify|example|scenario)[ (]+")),
    before: "",
    about: true,
};
static BATS: Said = Said {
    // bats has none.
    group: LazyLock::new(|| crate::pattern::fixed(r"^\s*@group\s+")),
    test: LazyLock::new(|| crate::pattern::fixed(r"^\s*@test\s+")),
    before: "",
    about: false,
};

/// The text between quotes that `code` starts with. None when it is not whole
/// here, or when it is made as the tests run.
fn quoted(code: &str) -> Option<String> {
    let mut letters = code.trim_start().chars();
    let quote = letters.next().filter(|c| matches!(c, '"' | '\'' | '`'))?;
    let mut out = String::new();
    loop {
        match letters.next()? {
            '\\' => match letters.next()? {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                c => out.push(c),
            },
            c if c == quote => break,
            c => out.push(c),
        }
    }
    let made = quote != '\'' && (out.contains("${") || out.contains("#{"));
    (!made && !out.is_empty()).then_some(out)
}

static ABOUT: LazyLock<Regex> = LazyLock::new(|| crate::pattern::fixed(r"^([A-Z][\w:]*)"));

/// A group that a test is in.
struct Group {
    far: usize,
    /// None when nobody knows how it is named before it runs.
    name: Option<String>,
    /// Whether it is named by what it is about.
    about: bool,
}

fn said(text: &str, how: &Said) -> Vec<Written> {
    let mut out = Vec::new();
    let mut around: Vec<Group> = Vec::new();
    let mut lines = text.lines().enumerate().peekable();
    while let Some((at, line)) = lines.next() {
        // The sentence may be on the line after.
        let mut after = |found: regex::Match| {
            let rest = line[found.end()..].trim();
            match rest.is_empty() {
                true => lines.peek().map_or("", |(_, next)| next.trim()).to_owned(),
                false => rest.to_owned(),
            }
        };
        let far = indent(line);
        if let Some(found) = how.group.find(line) {
            let rest = after(found);
            let mut name = quoted(&rest);
            let mut about = false;
            if how.about
                && let Some(what) = ABOUT.captures(&rest)
            {
                about = true;
                // `describe Cart, "when it is empty" do`.
                let more = rest[what[1].len()..].trim_start().strip_prefix(',');
                name = Some(match more.and_then(quoted) {
                    Some(more) => {
                        about = false;
                        format!("{} {more}", &what[1])
                    }
                    None => what[1].to_owned(),
                });
            }
            around.retain(|group| group.far < far);
            // One made for each of a list.
            let each =
                line[..found.end()].contains(".each") || line[..found.end()].contains(".for");
            around.push(Group {
                far,
                name: name.filter(|_| !each),
                about,
            });
            continue;
        }
        let Some(found) = how.test.find(line) else {
            continue;
        };
        let Some(name) = quoted(&after(found)) else {
            continue;
        };
        around.retain(|group| group.far < far);
        let mut whole = how.before.to_owned();
        let mut about = false;
        let mut known = true;
        let own = Group {
            far,
            name: Some(name),
            about: false,
        };
        for group in around.iter().chain([&own]) {
            let Some(name) = &group.name else {
                known = false;
                break;
            };
            // `Cart#total`: RSpec puts nothing between them.
            let joined = about && name.starts_with(['#', '.']);
            if !whole.is_empty() && !joined {
                whole.push(' ');
            }
            whole.push_str(name);
            about = group.about;
        }
        if known {
            out.push(Written {
                line: at,
                suite: None,
                name: whole,
            });
        }
    }
    out
}
