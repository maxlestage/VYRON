//! What is written in one file: its definitions with their lines, and the
//! names each of them uses.

use super::Item;
use crate::symbols;
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::Path;
use std::sync::LazyLock;
use vyron_core::Language;
use vyron_core::pattern::fixed;
use vyron_highlight::{Kind, Mode, Span, State};

/// A file and the definitions in it, before its words are read.
#[derive(Default)]
pub struct Text {
    path: String,
    text: String,
    defined: Vec<Defined>,
}

/// A definition: its name, its kind and its first line, from 0.
struct Defined {
    name: String,
    kind: String,
    line: usize,
    test: bool,
}

/// What a file says.
#[derive(Default)]
pub struct Words {
    /// Its definitions, the file first; `within` counts from it.
    pub items: Vec<Item>,
    /// The names they use, in their order.
    pub uses: Vec<Use>,
    /// The names it brings from other files, each with the one it has there.
    /// An empty one: it comes from a library.
    pub imported: HashMap<String, String>,
    /// The first name of the path each of them comes from, in the languages
    /// where it tells a library from the project.
    pub origins: HashMap<String, String>,
    /// Whether it brings all the names of some file, without telling them.
    pub all: bool,
    /// The type of a variable or a field, by the definition that has it.
    pub types: HashMap<(usize, String), Typed>,
    /// The type of what a function gives, by its place in `items`.
    pub gives: HashMap<usize, String>,
    /// The name of its package, in the languages that write it.
    pub package: String,
    /// The variables of each definition: names that mean nothing else in it.
    pub bound: HashSet<(usize, String)>,
}

/// What tells the type of a variable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Typed {
    /// Its name is written: `cart: &Cart`, `cart = Cart(…)`, after what
    /// stands before it: `shop::Cart`.
    Named(String, How),
    /// It is what a function gives: `cart = open(…)`.
    By(Use),
}

/// A name used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Use {
    /// The definition that uses it, in [`Words::items`].
    pub by: usize,
    pub name: String,
    /// Its line, from 0.
    pub line: usize,
    pub how: How,
    /// Whether it is called, or named as only a definition can be.
    pub called: bool,
}

/// What stands before a name.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum How {
    /// Nothing: `total(…)`.
    Bare,
    /// The thing itself: `self.total(…)`, `Self::total(…)`.
    Own,
    /// A name: `cart.total(…)`, `Cart::new(…)`, `shop::total(…)`.
    Of(String),
    /// The field of something: `self.cart.total(…)`.
    Field(String),
    /// A key: `Total: 3`, where Go writes a constant or a field.
    Key,
    /// Something that has no name: `cart().total(…)`.
    Unnamed,
}

/// The tests that are a call with a text, not a definition.
static CALLED_TESTS: LazyLock<Regex> = LazyLock::new(|| {
    fixed(
        r#"^\s*(?:(?:it|test|specify|Deno\.test)(?:\.\w+)*\s*\(?|@test)\s*(?:"([^"]+)"|'([^']+)'|`([^`]+)`)"#,
    )
});
/// Those of C++: `TEST_F(Cart, Adds) {`.
static C_TESTS: LazyLock<Regex> =
    LazyLock::new(|| fixed(r"^TEST(?:_F|_P)?\(\s*(\w+)\s*,\s*(\w+)\s*\)"));
/// What says, above a function, that it is a test: `#[tokio::test]`,
/// `@Test`, `[Fact]`.
static MARKED: LazyLock<Regex> = LazyLock::new(|| {
    fixed(
        r"^\s*(?:#\[(?:\w+::)*(?:\w*test|test_\w+)\b|@(?:Parameterized)?Test\b|\[(?:Test|Fact|Theory|TestMethod|TestCase)\b)",
    )
});
/// `impl<T> Shape for Circle<T> {`.
static IMPL: LazyLock<Regex> = LazyLock::new(|| fixed(r"^\s*(?:unsafe\s+)?impl\b"));
/// The type a function of Go is a method of: `func (c *Cart) Add`.
static RECEIVER: LazyLock<Regex> =
    LazyLock::new(|| fixed(r"^func\s*\(\s*(?:\w+\s+)?\*?\s*(\w+)[^)]*\)"));
/// `total as sum`.
static RENAMED: LazyLock<Regex> = LazyLock::new(|| fixed(r"([\w/.*]+)\s+as\s+(\w+)"));

/// Where a file brings names from others, by language.
static RUST_USE: LazyLock<Regex> = LazyLock::new(|| {
    fixed(
        r"(?m)^[ \t]*(?:pub(?:\([^)]*\))?\s+)?(?:use\s+[^;]+;|(?:mod|extern\s+crate)\s+\w+[^;{\n]*;)",
    )
});
static PYTHON_IMPORT: LazyLock<Regex> = LazyLock::new(|| {
    fixed(
        r"(?m)^[ \t]*(?:from[ \t]+[\w. \t]+?[ \t]+import[ \t]*(?:\([^)]*\)|(?:[^\n\\#]|\\\r?\n)+)|import[ \t]+[^\n#]+)",
    )
});
static SCRIPT_IMPORT: LazyLock<Regex> = LazyLock::new(|| {
    fixed(
        r#"(?m)^[ \t]*(?:(?:import|export)\b[^;'"`()=]*?\bfrom\s*["'][^"'\n]+["']|(?:const|let|var)\s+[^=\n]+=\s*(?:await\s+)?(?:require|import)\s*\([^)\n]*\))"#,
    )
});
static RYTHME_USE: LazyLock<Regex> = LazyLock::new(|| fixed(r"(?m)^use\s+[^\n#]+"));
static OTHER_IMPORT: LazyLock<Regex> = LazyLock::new(|| {
    fixed(r"(?m)^[ \t]*(?:import|using|package|namespace\s+[\w.]+;|use)\b[^\n{(]*")
});
static WORD: LazyLock<Regex> = LazyLock::new(|| fixed(r"[\p{L}_$][\p{L}\p{N}_$]*"));

fn extension(path: &str) -> &str {
    path.rsplit_once('.').map_or("", |(_, ext)| ext)
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

/// Reads a file and finds its definitions.
pub fn file(root: &Path, rel: &Path) -> Text {
    let full = root.join(rel);
    let small = std::fs::metadata(&full).is_ok_and(|m| m.len() <= super::LARGEST);
    let bytes = small.then(|| std::fs::read(&full).unwrap_or_default());
    let text = String::from_utf8_lossy(&bytes.unwrap_or_default()).into_owned();
    of_text(rel, text)
}

/// The same, of a text that may not be on the disk yet.
fn of_text(rel: &Path, text: String) -> Text {
    let path = rel.to_string_lossy().replace('\\', "/");
    let lines: Vec<&str> = text.lines().collect();
    let mut defined: Vec<Defined> = symbols::definitions_in(&path, &text, |_| true)
        .into_iter()
        .map(|s| Defined {
            test: is_test(&path, &lines, &s),
            line: s.line - 1,
            name: s.name,
            kind: s.kind,
        })
        .collect();
    for (line, text) in lines.iter().enumerate() {
        if let Some(name) = called_test(&path, text) {
            defined.retain(|d| d.line != line);
            defined.push(Defined {
                name,
                kind: "test".into(),
                line,
                test: true,
            });
        }
    }
    defined.sort_by_key(|d| d.line);
    Text {
        path,
        defined,
        text,
    }
}

/// The name of the test that starts on this line, when it is no definition.
fn called_test(path: &str, line: &str) -> Option<String> {
    let first = line.trim_start().chars().next()?;
    match extension(path) {
        "js" | "jsx" | "mjs" | "cjs" | "ts" | "tsx" | "mts" | "cts" | "rb" | "bats"
            if matches!(first, 'i' | 't' | 's' | 'D' | '@') =>
        {
            let c = CALLED_TESTS.captures(line)?;
            let name = c.iter().skip(1).flatten().next()?;
            Some(name.as_str().to_owned())
        }
        "cc" | "cpp" | "cxx" if first == 'T' => {
            let c = C_TESTS.captures(line)?;
            Some(format!("{}.{}", &c[1], &c[2]))
        }
        _ => None,
    }
}

/// Whether a definition is a test, as the tools of its language find them.
fn is_test(path: &str, lines: &[&str], s: &symbols::Symbol) -> bool {
    let file = path.rsplit('/').next().unwrap_or(path);
    let name = s.name.as_str();
    match extension(path) {
        "ry" => s.kind == "test",
        "py" => {
            let asked = file.starts_with("test_") || file.ends_with("_test.py");
            s.kind == "def" && name.starts_with("test") && (asked || path.contains("test"))
        }
        "go" => {
            let words = ["Test", "Benchmark", "Fuzz", "Example"];
            let after = words.iter().find_map(|w| name.strip_prefix(w));
            let is = after.is_some_and(|a| !a.starts_with(char::is_lowercase));
            is && file.ends_with("_test.go") && !s.text.starts_with("func (")
        }
        "rb" => s.kind == "def" && name.starts_with("test_"),
        "php" if name.starts_with("test") => s.kind == "function" && path.contains("est"),
        _ => {
            let above = lines[..s.line - 1].iter().rev();
            let mut marks = above.map(|l| l.trim_start()).take_while(|l| {
                let marked = l.starts_with(['#', '@', '[', '/', '*', ')']);
                marked && !l.starts_with("*/ ")
            });
            marks.any(|l| MARKED.is_match(l))
        }
    }
}

/// The names defined in these files.
pub fn names(texts: &[Text]) -> HashSet<&str> {
    let all = texts.iter().flat_map(|t| &t.defined);
    all.flat_map(|d| [d.name.as_str(), last_part(&d.name)])
        .collect()
}

/// `add` in `Cart::add` of C++, or `Cart.add` of Lua.
fn last_part(name: &str) -> &str {
    name.rsplit([':', '.']).next().unwrap_or(name)
}

/// The text without what brings names from other files, which is told apart.
fn without_imports(path: &str, text: &str, words: &mut Words) -> String {
    let import = match extension(path) {
        "rs" => &RUST_USE,
        "py" | "pyi" => &PYTHON_IMPORT,
        "js" | "jsx" | "mjs" | "cjs" | "ts" | "tsx" | "mts" | "cts" => &SCRIPT_IMPORT,
        "ry" => &RYTHME_USE,
        "java" | "kt" | "kts" | "cs" | "swift" | "scala" | "dart" | "php" => &OTHER_IMPORT,
        "go" => return without_go_imports(text, words),
        _ => return text.to_owned(),
    };
    let mut out = String::with_capacity(text.len());
    let mut from = 0;
    for m in import.find_iter(text) {
        out.push_str(&text[from..m.start()]);
        // The lines keep their numbers.
        out.extend(m.as_str().chars().map(|c| match c {
            '\n' | '\r' => c,
            _ => ' ',
        }));
        from = m.end();
        let said = m.as_str();
        words.all |= said.contains('*');
        let quoted = said.find(['"', '\'']).unwrap_or(said.len());
        // The names of a script come before the file, those of others after.
        let named = match extension(path) {
            "ry" => said,
            _ => &said[..quoted],
        };
        let origin = origin(path, said);
        for w in WORD.find_iter(named) {
            let w = w.as_str();
            words.imported.insert(w.to_owned(), w.to_owned());
            if let Some(origin) = origin {
                words.origins.insert(w.to_owned(), origin.to_owned());
            }
        }
        for c in RENAMED.captures_iter(said) {
            let was = c[1].rsplit(['/', '.']).next().unwrap_or(&c[1]);
            // `* as shop from "./shop"`: the file is the name.
            let was = match was {
                "*" => {
                    let path = said.rsplit(['"', '\'']).nth(1).unwrap_or_default();
                    let file = path.rsplit('/').next().unwrap_or_default();
                    file.split('.').next().unwrap_or_default()
                }
                was => was,
            };
            words.imported.insert(c[2].to_owned(), was.to_owned());
            if let Some(origin) = origin {
                words.origins.insert(c[2].to_owned(), origin.to_owned());
            }
        }
    }
    out.push_str(&text[from..]);
    out
}

/// The first name of the path an import takes from.
fn origin<'t>(path: &str, said: &'t str) -> Option<&'t str> {
    let after = match extension(path) {
        "rs" => said.split_once("use ")?.1,
        "py" | "pyi" => said.trim_start().split_once([' ', '\t'])?.1,
        _ => return None,
    };
    let after = after.trim_start().trim_start_matches("::");
    // `from .cart import total` is of the project.
    let word = WORD.find(after).filter(|w| w.start() == 0)?;
    // `use {a::b, c::d}` and `import os, shop` have several.
    let several = path.ends_with(".rs") == after[word.end()..].trim_start().starts_with(',');
    (!several || path.ends_with(".rs")).then(|| word.as_str())
}

/// The same for Go: a name is the one of a package, the last of its path.
fn without_go_imports(text: &str, words: &mut Words) -> String {
    let mut out = String::with_capacity(text.len());
    let mut block = false;
    for line in text.split_inclusive('\n') {
        if let Some(name) = line.strip_prefix("package ") {
            let name = name.split_whitespace().next().unwrap_or_default();
            words.package = name.to_owned();
        }
        let said = line.trim_start();
        let opens = line.starts_with("import");
        if !opens && !block {
            out.push_str(line);
            continue;
        }
        block = match block {
            true => !said.starts_with(')'),
            false => said.contains('('),
        };
        if let Some(path) = said.split('"').nth(1).filter(|_| !said.starts_with("//")) {
            let mut parts = path.rsplit('/');
            let last = parts.next().unwrap_or_default();
            // `example.com/shop/v2`, `gopkg.in/yaml.v3`.
            let version = last.starts_with('v') && last[1..].parse::<u32>().is_ok();
            let name = match parts.next() {
                Some(before) if version => before,
                _ => last.split_once(".v").map_or(last, |(name, _)| name),
            };
            let before = said.split('"').next().unwrap_or_default();
            let alias = before
                .trim_start_matches("import")
                .trim_matches(['(', ' ', '\t']);
            let alias = if alias.is_empty() { name } else { alias };
            words.imported.insert(alias.to_owned(), name.to_owned());
        }
        out.push('\n');
    }
    out
}

/// What holds one thing of a type, and is used as it.
const AROUND: [&str; 15] = [
    "Arc",
    "Rc",
    "Box",
    "Option",
    "Optional",
    "Result",
    "Promise",
    "Task",
    "Awaitable",
    "Future",
    "Ref",
    "RefMut",
    "Cow",
    "Pin",
    "Nullable",
];

/// The type a function gives, from its header.
fn given(header: &str, name: &str, ext: &str) -> Option<String> {
    let at = header.find(name)?;
    let (before, after) = (&header[..at], &header[at + name.len()..]);
    // After what it takes.
    let mut depth = 0;
    let taken = after.char_indices().find(|(_, c)| {
        depth += match c {
            '(' => 1,
            ')' => -1,
            _ => return false,
        };
        depth == 0
    });
    let after = &after[taken?.0 + 1..];
    let said = match ext {
        "go" => after,
        "java" | "cs" | "dart" | "cc" | "cpp" | "cxx" | "h" | "hpp" => {
            before.split_whitespace().next_back()?
        }
        "ts" | "tsx" | "mts" | "cts" | "kt" | "kts" | "scala" | "php" => {
            after.trim_start().strip_prefix(':')?
        }
        _ => after.trim_start().strip_prefix("->")?,
    };
    let said = said.split(['{', ';', '=']).next().unwrap_or_default();
    let said = said.split(" where ").next().unwrap_or_default();
    if ext == "go" {
        let said = said.trim_start().trim_start_matches(['(', '*']);
        let word = WORD.find(said).filter(|w| w.start() == 0)?;
        let rest = &said[word.end()..];
        let of = rest.strip_prefix('.').and_then(|rest| WORD.find(rest));
        return Some(of.unwrap_or(word).as_str().to_owned());
    }
    let mut types = WORD.find_iter(said).map(|w| w.as_str());
    let named = types.find(|w| w.starts_with(char::is_uppercase) && !AROUND.contains(w));
    named.map(str::to_owned)
}

/// A line, with what each of its characters is.
struct Line {
    chars: Vec<char>,
    kinds: Vec<Kind>,
    /// How deep the brackets go before it, and after.
    depth: (u16, u16),
    /// Whether it starts inside a text or a comment.
    inside: bool,
}

impl Line {
    fn read(text: &str, language: Language, state: State) -> (Line, State) {
        let (spans, after) = vyron_highlight::spans(text, language, state);
        let chars: Vec<char> = text.chars().collect();
        let mut kinds = vec![Kind::Text; chars.len()];
        for Span { start, end, kind } in spans {
            for k in kinds.iter_mut().take(end).skip(start) {
                *k = kind;
            }
        }
        let line = Line {
            chars,
            kinds,
            depth: (state.depth, after.depth),
            inside: state.mode != Mode::Normal,
        };
        (line, after)
    }

    /// The code of the line: its characters that are no comment.
    fn code(&self) -> impl DoubleEndedIterator<Item = (char, Kind)> + '_ {
        let all = self.chars.iter().copied().zip(self.kinds.iter().copied());
        all.filter(|(c, k)| {
            !c.is_whitespace() && !matches!(k, Kind::Comment | Kind::DocComment | Kind::Todo)
        })
    }

    fn indent(&self) -> usize {
        self.chars.iter().take_while(|c| c.is_whitespace()).count()
    }

    fn opens(&self) -> bool {
        self.code()
            .any(|(c, k)| c == '{' && matches!(k, Kind::Bracket(_)))
    }
}

/// The last line of the definition that starts at `line`: where its brackets
/// close, or where the lines are not further in any more.
fn last_line(lines: &[Line], line: usize, by_brackets: bool) -> usize {
    let first = &lines[line];
    let (depth, indent) = (first.depth.0, first.indent());
    let mut opened = false;
    let mut last = line;
    for (n, l) in lines.iter().enumerate().skip(line) {
        let Some((start, _)) = l.code().next() else {
            continue;
        };
        if n > line && !l.inside && l.indent() <= indent && l.depth.0 <= depth {
            let word: String = l.code().map(|(c, _)| c).take(5).collect();
            let goes_on = match by_brackets {
                true => !opened && (")]}{:.-+|&=".contains(start) || word == "where"),
                false => {
                    let end = word == "end" && l.code().count() == 3;
                    if end || word == "end" {
                        return n;
                    }
                    ")]}".contains(start)
                }
            };
            if !goes_on {
                return last;
            }
        }
        last = n;
        opened |= l.opens();
        if by_brackets && l.depth.1 <= depth {
            let ends = l.code().next_back().is_some_and(|(c, _)| c == ';');
            if opened || ends {
                return n;
            }
        }
    }
    last
}

/// The type a header gives its methods to: `Circle` in `impl<T> Shape for
/// Circle<T> {`.
fn type_of_impl(header: &str) -> String {
    let after = header.split_once("impl").map_or(header, |(_, h)| h);
    // Without what is between `<` and `>`.
    let mut depth = 0;
    let mut plain = String::new();
    let mut before = ' ';
    for c in after.chars() {
        match c {
            '<' => depth += 1,
            '>' if before != '-' => depth -= 1,
            '{' => break,
            c if depth == 0 => plain.push(c),
            _ => {}
        }
        before = c;
    }
    let plain = plain.split(" where").next().unwrap_or_default();
    let of = plain.rsplit(" for ").next().unwrap_or_default();
    let of = of.split_whitespace().next_back().unwrap_or_default();
    let name = of.rsplit("::").next().unwrap_or_default();
    name.trim_matches(|c| !is_word(c)).to_owned()
}

/// Kinds of definitions that hold methods.
const HOLD: [&str; 11] = [
    "trait",
    "class",
    "struct",
    "interface",
    "object",
    "enum",
    "record",
    "protocol",
    "extension",
    "module",
    "union",
];

/// The definitions with their lines, and the names each uses among those
/// that are `known`.
pub fn words(rel: &Path, text: &Text, known: &HashSet<&str>) -> Words {
    let mut out = Words::default();
    let lines = lines_and_items(rel, text, &mut out);
    let ext = extension(&text.path);
    for n in 0..lines.len() {
        uses(&lines, n, ext, known, &mut out);
    }
    // The same name, used the same way in the same definition, means the same
    // thing: the first is enough. A big project has millions of them.
    let mut seen: HashSet<(usize, &str, &How, bool)> = HashSet::new();
    let uses = out.uses.iter();
    let kept: Vec<bool> = uses
        .map(|u| seen.insert((u.by, &u.name, &u.how, u.called)))
        .collect();
    let mut kept = kept.into_iter();
    out.uses.retain(|_| kept.next().unwrap_or(true));
    out.uses.shrink_to_fit();
    out
}

/// The definitions of a text, with their lines.
pub fn written(rel: &Path, text: &str) -> Vec<Item> {
    let mut out = Words::default();
    lines_and_items(rel, &of_text(rel, text.to_owned()), &mut out);
    out.items
}

fn lines_and_items(rel: &Path, text: &Text, out: &mut Words) -> Vec<Line> {
    let code = without_imports(&text.path, &text.text, out);
    let language = Language::of_file(rel, &text.text);
    let mut state = State::default();
    let mut lines = Vec::new();
    for line in code.lines() {
        let (line, after) = Line::read(line, language, state);
        lines.push(line);
        state = after;
    }
    let ext = extension(&text.path);
    let by_brackets = !matches!(ext, "py" | "pyi" | "ry" | "rb" | "lua");
    items(text, &lines, by_brackets, out);
    lines
}

fn items(text: &Text, lines: &[Line], by_brackets: bool, out: &mut Words) {
    out.items.push(Item {
        name: text.path.clone(),
        kind: "file".into(),
        file: 0,
        line: 1,
        end: lines.len().max(1),
        within: None,
        owner: String::new(),
        test: false,
    });
    let rust = text.path.ends_with(".rs");
    let source: Vec<&str> = text.text.lines().collect();
    // Where the methods of each type are: the lines of its `impl`.
    let mut impls: Vec<(Range<usize>, String)> = Vec::new();
    if rust {
        for (n, line) in lines.iter().enumerate() {
            if !line.inside && IMPL.is_match(source[n]) {
                let header = source[n..source.len().min(n + 8)].join(" ");
                let end = last_line(lines, n, true);
                impls.push((n..end + 1, type_of_impl(&header)));
            }
        }
    }
    for d in &text.defined {
        let Some(line) = lines.get(d.line).filter(|l| !l.inside || d.test) else {
            continue;
        };
        // Written in a comment, or in a text.
        let first = line.code().next();
        if first.is_none_or(|(_, k)| k == Kind::String && !d.test) {
            continue;
        }
        let end = last_line(lines, d.line, by_brackets);
        let holds = |i: &Item| i.line <= d.line + 1 && d.line < i.end;
        let within = out.items.iter().rposition(holds).unwrap_or(0);
        let outer = &out.items[within];
        let mut owner = match HOLD.contains(&outer.kind.as_str()) {
            true => outer.name.clone(),
            false => String::new(),
        };
        if outer.line <= d.line
            && let Some((lines, of)) = impls.iter().rfind(|(l, _)| l.contains(&d.line))
            && outer.line <= lines.start + 1
        {
            owner = of.clone();
        }
        if text.path.ends_with(".go")
            && let Some(c) = RECEIVER.captures(source[d.line])
        {
            owner = c[1].to_owned();
        }
        let name = last_part(&d.name);
        let header = source[d.line..source.len().min(d.line + 12)].join(" ");
        let gives = given(&header, name, extension(&text.path));
        let of = |gives: String| match gives.as_str() {
            "Self" | "self" => owner.clone(),
            _ => gives,
        };
        if let Some(gives) = gives.map(of).filter(|_| !d.test) {
            out.gives.insert(out.items.len(), gives);
        }
        if name.len() < d.name.len() && !d.test {
            let of = d.name[..d.name.len() - name.len()].trim_end_matches([':', '.']);
            owner = last_part(of).to_owned();
        }
        out.items.push(Item {
            name: if d.test { &d.name } else { name }.to_owned(),
            kind: d.kind.clone(),
            file: 0,
            line: d.line + 1,
            end: end + 1,
            within: Some(within),
            owner,
            test: d.test,
        });
    }
}

/// The word that ends right before `end`.
fn word_before(chars: &[char], end: usize) -> Option<String> {
    let start = chars[..end].iter().rposition(|c| !is_word(*c));
    let word: String = chars[start.map_or(0, |s| s + 1)..end].iter().collect();
    let named = word.chars().next().is_some_and(|c| !c.is_numeric());
    named.then_some(word)
}

/// What stands before the word that starts at `at`.
fn before(chars: &[char], at: usize, ext: &str) -> How {
    let so_far = &chars[..at];
    let marks: &[&[char]] = &[&[':', ':'], &['?', '.'], &['-', '>'], &['.'], &[':']];
    let found = marks.iter().find(|m| {
        let lone = m.len() == 1 && m[0] == ':';
        so_far.ends_with(m) && (!lone || ext == "lua")
    });
    let Some(mark) = found else {
        return How::Bare;
    };
    let end = at - mark.len();
    // `..name` is a range, or what is left of a list.
    if mark.len() == 1 && so_far[..end].ends_with(&['.']) {
        return How::Bare;
    }
    match word_before(chars, end) {
        Some(word) => match word.as_str() {
            "self" | "Self" | "this" | "$this" | "cls" | "@" | "static" => How::Own,
            _ => {
                let of = &so_far[..end - word.chars().count()];
                match of.ends_with(&['.']) || of.ends_with(&['-', '>']) {
                    true => How::Field(word),
                    false => How::Of(word),
                }
            }
        },
        None => How::Unnamed,
    }
}

/// Whether what a call gives is all of what is written after it: the
/// variable then has its type. `rest` starts at its first bracket.
fn is_whole(rest: &[char]) -> bool {
    let mut depth = 0;
    let end = rest.iter().position(|c| {
        depth += match c {
            '(' | '{' | '[' => 1,
            ')' | '}' | ']' => -1,
            _ => 0,
        };
        depth == 0
    });
    let Some(end) = end else {
        return false;
    };
    let after: String = rest[end + 1..].iter().collect();
    let mut after = after.trim();
    let goes = [".unwrap()", ".await", "?", ".clone()", "!"];
    while let Some(rest) = goes.iter().find_map(|s| after.strip_prefix(s)) {
        after = rest;
    }
    after.is_empty()
        || after.starts_with([';', '{', '#', ')', ','])
        || after.starts_with("//")
        || after.starts_with("else")
        || after.starts_with(".expect(")
}

/// Whether the names up to here are given a value together: `cart, err :=`.
fn several_given(so_far: &[char], rest: &[char], ext: &str) -> bool {
    let names = |c: &char| is_word(*c) || matches!(c, ',' | ' ' | '\t' | '*');
    if !so_far.iter().all(names) {
        return false;
    }
    let end = rest
        .iter()
        .position(|c| !is_word(*c) && !matches!(c, ',' | ' ' | '*'));
    let Some(end) = end.filter(|_| rest.first() == Some(&',')) else {
        return false;
    };
    let rest = &rest[end..];
    rest.starts_with(&[':', '=']) || rest[0] == '=' && rest.get(1) != Some(&'=') && ext != "go"
}

/// The languages where a value given for the first time makes a variable.
fn given_is_new(ext: &str) -> bool {
    matches!(
        ext,
        "py" | "pyi" | "rb" | "lua" | "ry" | "sh" | "bash" | "zsh" | "ksh" | "bats" | "php" | "ex"
    )
}

/// The languages where a method can be read as a field is.
fn reads_methods(ext: &str) -> bool {
    matches!(
        ext,
        "py" | "pyi"
            | "rb"
            | "kt"
            | "kts"
            | "cs"
            | "swift"
            | "scala"
            | "dart"
            | "js"
            | "jsx"
            | "mjs"
            | "cjs"
            | "ts"
            | "tsx"
            | "mts"
            | "cts"
    )
}

/// Whether a name is written as types are: `Cart`, `_Cart`, `$Cart`.
fn is_type_name(word: &str) -> bool {
    word.trim_start_matches(['_', '$'])
        .starts_with(char::is_uppercase)
}

/// The names a line uses.
fn uses(lines: &[Line], n: usize, ext: &str, known: &HashSet<&str>, out: &mut Words) {
    let line = &lines[n];
    let holds = |i: &Item| i.line <= n + 1 && n < i.end;
    let Some(by) = out.items.iter().rposition(holds) else {
        return;
    };
    let shell = matches!(ext, "sh" | "bash" | "zsh" | "ksh" | "bats");
    let go = ext == "go";
    let own_line = out.items[by].line == n + 1 && by > 0;
    let mut defines = own_line.then(|| out.items[by].name.clone());
    // The fields of a type of Go have no mark: `total int`.
    let mut fields = go && out.items[by].kind == "type" && !own_line;
    let chars = &line.chars;
    let mut at = 0;
    // The variable written last, whose type may come after it.
    let mut variable: Option<(usize, String)> = None;
    while at < chars.len() {
        if !is_word(chars[at]) {
            if matches!(chars[at], ',' | ';' | ')') {
                variable = None;
            }
            at += 1;
            continue;
        }
        let start = at;
        while at < chars.len() && is_word(chars[at]) {
            at += 1;
        }
        let kind = line.kinds[start];
        let word: String = chars[start..at].iter().collect();
        if word.starts_with(|c: char| c.is_numeric()) {
            continue;
        }
        let rest = &chars[at..];
        let next = rest.iter().find(|c| !c.is_whitespace()).copied();
        let last = chars[..start].iter().rposition(|c| !c.is_whitespace());
        if let Kind::Comment
        | Kind::DocComment
        | Kind::Todo
        | Kind::String
        | Kind::Escape
        | Kind::Attribute
        | Kind::Number
        | Kind::Lifetime
        | Kind::Url
        | Kind::Builtin
        | Kind::Control
        | Kind::Keyword = kind
        {
            fields = false;
            continue;
        }
        if defines.as_deref() == Some(word.as_str()) {
            defines = None;
            continue;
        }
        if std::mem::take(&mut fields) && next.is_some() && rest.first() != Some(&'.') {
            variable = Some((by, word.clone()));
            continue;
        }
        let follows = |s: &str| {
            let mut rest = rest.iter();
            s.chars().all(|c| rest.next() == Some(&c))
        };
        let how = before(chars, start, ext);
        let bare = how == How::Bare;
        let known_name = |w: &str| known.contains(out.imported.get(w).map_or(w, String::as_str));
        let after_word = last.is_some_and(|l| {
            is_word(chars[l]) && !matches!(line.kinds[l], Kind::Keyword | Kind::Control)
        });
        // `cart *Cart`: in Go, the type comes after the name.
        let type_of_go = go
            && variable.is_some()
            && (rest.first() == Some(&'{')
                || last.is_some_and(|l| after_word || matches!(chars[l], '*' | ']')))
            && known_name(&word);
        let named_type = is_type_name(&word);
        let typed = named_type || type_of_go;
        let equals = next == Some('=') && !["==", " ==", "=>", " =>"].iter().any(|s| follows(s));
        let declared = last.is_some_and(|l| {
            let before = word_before(chars, l + 1).unwrap_or_default();
            [
                "let", "const", "var", "val", "mut", "static", "final", "auto",
            ]
            .contains(&before.as_str())
        });
        let assigned = follows(" :=")
            || follows(":=")
            || equals && (given_is_new(ext) || declared)
            || bare && several_given(&chars[..start], rest, ext);
        let colon = bare && follows(":") && !follows("::") && !follows(":=");
        let bar = |c: Option<&char>| c == Some(&'|');
        // `for one in all`, `|one| …`, `func f(cart *Cart)`.
        let bound = follows(" in ")
            || !shell && (bar(rest.first()) || bar(chars[..start].last()))
            || go
                && last.is_some_and(|l| matches!(chars[l], '(' | ','))
                && rest.first() == Some(&' ')
                && next.is_some_and(|c| c.is_alphabetic() || matches!(c, '*' | '[' | '.'));
        // `Err(err) => …`, `let (total, rest) = …`.
        let pattern = ext == "rs"
            && !named_type
            && next != Some('(')
            && next != Some(':')
            && (rest.windows(2).any(|w| w == ['=', '>']) || in_let(chars, start));
        let written = matches!(kind, Kind::Parameter | Kind::Variable);
        let new = !type_of_go && (written || assigned || colon || bare && (bound || pattern));
        // `IP: ip`, the field of a value; not `case IP:`, nor `except Error:`.
        let case = last.and_then(|l| word_before(chars, l + 1));
        let key = colon
            && !matches!(ext, "py" | "pyi")
            && case.is_none_or(|w| w != "case" && w != "default");
        if named_type && key && !go {
            continue;
        }
        if new && !named_type {
            // The field of a class is written in one of its functions.
            let holder = match (&how, out.items[by].within) {
                (How::Own, Some(within)) => within,
                _ => by,
            };
            variable = Some((holder, word.clone()));
            if !(go && key) {
                if bare {
                    out.bound.insert((by, word));
                }
                continue;
            }
        } else if typed
            // In Go, a function has such a name too: `cart.New()`.
            && !(go && rest.first() == Some(&'('))
            && how != How::Unnamed
            && let Some(place) = variable.take()
        {
            let call = rest.iter().position(|c| matches!(c, '(' | '{'));
            if AROUND.contains(&word.as_str()) {
                variable = Some(place);
            } else if let Some(c) = call.filter(|_| !own_line && equals_before(chars, start)) {
                // `Cart::open(…)`, or `Cart(…)`.
                if is_whole(&rest[c..]) {
                    let made = word_before(rest, c).filter(|_| rest.starts_with(&[':', ':']));
                    let of = match made.filter(|_| rest[c] == '(') {
                        Some(name) => Typed::By(Use {
                            by,
                            name,
                            line: n,
                            how: How::Of(word.clone()),
                            called: true,
                        }),
                        None => Typed::Named(word.clone(), how.clone()),
                    };
                    out.types.entry(place).or_insert(of);
                }
            } else {
                let of = Typed::Named(word.clone(), how.clone());
                out.types.entry(place).or_insert(of);
            }
        } else if next == Some('(')
            && let Some(place) = variable.take()
            && is_whole(rest)
        {
            let of = Use {
                by,
                name: word.clone(),
                line: n,
                how: how.clone(),
                called: true,
            };
            out.types.entry(place).or_insert(Typed::By(of));
        }
        // `self.cart = cart`: the same type.
        if bare
            && !typed
            && let Some(l) = last.filter(|l| chars[*l] == '=')
            && !matches!(chars[..l].last(), Some('=' | '!' | '<' | '>'))
            && matches!(next, None | Some(';' | '#'))
            && let Some(of) = out.types.get(&(by, word.clone())).cloned()
            && let Some(place) = variable.take()
        {
            out.types.entry(place).or_insert(of);
        }
        if !known_name(&word) {
            continue;
        }
        let path = chars[..start].ends_with(&[':', ':']);
        let called = matches!(next, Some('(') if !shell)
            || ["::<", "!(", "!{", "![", "{"].iter().any(|s| follows(s))
            || shell && kind == Kind::Function
            || matches!(how, How::Of(_)) && path
            || typed;
        if kind == Kind::Interpolation && !called
            || kind == Kind::Property && !called && !reads_methods(ext)
        {
            continue;
        }
        out.uses.push(Use {
            by,
            name: word,
            line: n,
            how: if go && key { How::Key } else { how },
            called,
        });
    }
}

/// Whether this place is between `let` and what it is given.
fn in_let(chars: &[char], at: usize) -> bool {
    let let_ = chars[..at]
        .windows(4)
        .rposition(|w| w == ['l', 'e', 't', ' ']);
    let_.is_some_and(|l| !equals_before(&chars[l..], at - l) && chars[at..].contains(&'='))
}

/// Whether a value is given before this place of the line.
fn equals_before(chars: &[char], at: usize) -> bool {
    chars[..at].contains(&'=')
}
