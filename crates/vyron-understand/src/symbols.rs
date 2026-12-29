//! The symbols of the project: where each function, type, class or constant
//! is defined, read from the text of the files by the shape of a definition
//! in their language. No server is needed, so it works in every project, at
//! once; a language server, when one runs, knows more.

use regex::Regex;
use std::sync::LazyLock;

/// The most characters shown of a line.
pub const SHOWN_LINE: usize = 160;

/// A definition found in a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Symbol {
    /// Its name.
    pub name: String,
    /// What it is: `fn`, `struct`, `class`, `def`…, as the language says it.
    pub kind: String,
    /// The file, relative to the root, with `/`.
    pub path: String,
    /// Its line, from 1.
    pub line: usize,
    /// The line, trimmed and shortened.
    pub text: String,
}

/// A pattern of definitions: the group of the kind (or a fixed kind) and the
/// group of the name.
struct Pattern {
    regex: Regex,
    kind: Kind,
    name: usize,
}

/// Where the kind of a definition comes from.
enum Kind {
    /// From this group of the match.
    Group(usize),
    /// Always this.
    Fixed(&'static str),
}

fn pattern(re: &str, kind: Kind, name: usize) -> Pattern {
    Pattern {
        regex: Regex::new(re).expect("the patterns of definitions are valid"),
        kind,
        name,
    }
}

static RUST: LazyLock<Vec<Pattern>> = LazyLock::new(|| {
    vec![
        pattern(
            r#"^\s*(?:pub(?:\([^)]*\))?\s+)?(?:(?:async|const|unsafe|default|extern\s+"[^"]*")\s+)*(fn|struct|enum|trait|type|mod|const|static|union)\s+([A-Za-z_][A-Za-z0-9_]*)"#,
            Kind::Group(1),
            2,
        ),
        pattern(
            r"^\s*macro_rules!\s*([A-Za-z_][A-Za-z0-9_]*)",
            Kind::Fixed("macro"),
            1,
        ),
    ]
});

static PYTHON: LazyLock<Vec<Pattern>> = LazyLock::new(|| {
    vec![
        pattern(
            r"^\s*(?:async\s+)?(def|class)\s+([A-Za-z_][A-Za-z0-9_]*)",
            Kind::Group(1),
            2,
        ),
        pattern(
            r"^([A-Z][A-Z0-9_]*)\s*(?::[^=]*)?=",
            Kind::Fixed("const"),
            1,
        ),
    ]
});

static RYTHME: LazyLock<Vec<Pattern>> = LazyLock::new(|| {
    vec![
        pattern(
            r"^\s*(fn|type)\s+([\p{L}_][\p{L}\p{N}_]*)",
            Kind::Group(1),
            2,
        ),
        pattern(r#"^(test)\s+"([^"]+)""#, Kind::Group(1), 2),
        // The values of a file, not `==`.
        pattern(
            r"^([\p{L}_][\p{L}\p{N}_]*)\s*=(?:[^=]|$)",
            Kind::Fixed("value"),
            1,
        ),
    ]
});

static SCRIPT: LazyLock<Vec<Pattern>> = LazyLock::new(|| {
    vec![
        pattern(
            r"^\s*(?:export\s+)?(?:default\s+)?(?:declare\s+)?(?:abstract\s+)?(?:async\s+)?(function\*?|class|interface|type|enum|namespace)\s+([A-Za-z_$][A-Za-z0-9_$]*)",
            Kind::Group(1),
            2,
        ),
        pattern(
            r"^\s*(?:export\s+)?(?:const|let|var)\s+([A-Za-z_$][A-Za-z0-9_$]*)\s*(?::[^=]+)?=\s*(?:async\s+)?(?:function\b|\([^)]*\)\s*(?::[^=]+)?=>|[A-Za-z_$][A-Za-z0-9_$]*\s*=>)",
            Kind::Fixed("function"),
            1,
        ),
        pattern(
            r"^\s+(?:(?:public|private|protected|static|async|override|readonly|get|set)\s+)*([A-Za-z_$][A-Za-z0-9_$]*)\s*\([^)]*\)\s*(?::\s*[^{=]+)?\{\s*$",
            Kind::Fixed("method"),
            1,
        ),
    ]
});

static GO: LazyLock<Vec<Pattern>> = LazyLock::new(|| {
    vec![
        pattern(
            r"^func\s+(?:\([^)]*\)\s*)?([A-Za-z_][A-Za-z0-9_]*)",
            Kind::Fixed("func"),
            1,
        ),
        pattern(r"^type\s+([A-Za-z_][A-Za-z0-9_]*)", Kind::Fixed("type"), 1),
        pattern(
            r"^(const|var)\s+([A-Za-z_][A-Za-z0-9_]*)\s",
            Kind::Group(1),
            2,
        ),
    ]
});

/// What opens a group of definitions in Go, `const (`, then each of its
/// lines, which gofmt indents by one tab.
static GO_GROUP: LazyLock<Pattern> =
    LazyLock::new(|| pattern(r"^(const|var|type)\s*\(\s*(?://.*)?$", Kind::Group(1), 1));
static GO_GROUPED: LazyLock<Pattern> =
    LazyLock::new(|| pattern(r"^\t([A-Za-z_][A-Za-z0-9_]*)\b", Kind::Fixed("const"), 1));

static C_LIKE: LazyLock<Vec<Pattern>> = LazyLock::new(|| {
    vec![
        pattern(
            r"^\s*(?:typedef\s+)?(struct|class|enum|union|namespace)\s+([A-Za-z_][A-Za-z0-9_]*)\s*(?:[:{]|$)",
            Kind::Group(1),
            2,
        ),
        pattern(
            r"^#\s*define\s+([A-Za-z_][A-Za-z0-9_]*)",
            Kind::Fixed("define"),
            1,
        ),
        pattern(
            r"^[A-Za-z_][A-Za-z0-9_:<>,\s\*&]*?[\s\*&]([A-Za-z_][A-Za-z0-9_]*(?:::[A-Za-z_~][A-Za-z0-9_]*)*)\s*\([^;]*$",
            Kind::Fixed("function"),
            1,
        ),
    ]
});

static JVM: LazyLock<Vec<Pattern>> = LazyLock::new(|| {
    vec![
        pattern(
            r"^\s*(?:(?:public|private|protected|internal|static|final|abstract|sealed|open|data|inner|partial|override|async|virtual|readonly)\s+)*(class|interface|enum|record|object|struct|fun|func|protocol|extension)\s+([A-Za-z_][A-Za-z0-9_]*)",
            Kind::Group(1),
            2,
        ),
        pattern(
            r"^\s+(?:(?:public|private|protected|internal|static|final|abstract|synchronized|override|async|virtual)\s+)+[A-Za-z_][A-Za-z0-9_<>,\[\]?\s]*\s([A-Za-z_][A-Za-z0-9_]*)\s*\([^;]*$",
            Kind::Fixed("method"),
            1,
        ),
    ]
});

static RUBY: LazyLock<Vec<Pattern>> = LazyLock::new(|| {
    vec![pattern(
        r"^\s*(def|class|module)\s+(?:self\.)?([A-Za-z_][A-Za-z0-9_?!]*)",
        Kind::Group(1),
        2,
    )]
});

static PHP: LazyLock<Vec<Pattern>> = LazyLock::new(|| {
    vec![pattern(
        r"^\s*(?:(?:public|private|protected|static|abstract|final)\s+)*(function|class|interface|trait|enum)\s+([A-Za-z_][A-Za-z0-9_]*)",
        Kind::Group(1),
        2,
    )]
});

static LUA: LazyLock<Vec<Pattern>> = LazyLock::new(|| {
    vec![pattern(
        r"^\s*(?:local\s+)?function\s+([A-Za-z_][A-Za-z0-9_.:]*)",
        Kind::Fixed("function"),
        1,
    )]
});

static SHELL: LazyLock<Vec<Pattern>> = LazyLock::new(|| {
    vec![pattern(
        r"^\s*(?:function\s+)?([A-Za-z_][A-Za-z0-9_-]*)\s*\(\)\s*\{?",
        Kind::Fixed("function"),
        1,
    )]
});

/// Words a definition never has as its name: the `if (…) {` of a body
/// looks like a method.
const NOT_NAMES: [&str; 12] = [
    "if", "for", "while", "switch", "catch", "return", "else", "do", "try", "foreach", "with",
    "sizeof",
];

/// The patterns of a file, by its extension.
fn patterns(path: &str) -> Option<&'static [Pattern]> {
    let ext = path.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase())?;
    let list: &LazyLock<Vec<Pattern>> = match ext.as_str() {
        "rs" => &RUST,
        "py" | "pyi" => &PYTHON,
        "js" | "jsx" | "mjs" | "cjs" | "ts" | "tsx" | "mts" | "cts" => &SCRIPT,
        "ry" => &RYTHME,
        "go" => &GO,
        "c" | "h" | "cc" | "cpp" | "cxx" | "hpp" | "hh" | "hxx" => &C_LIKE,
        "java" | "kt" | "kts" | "cs" | "swift" | "scala" | "dart" => &JVM,
        "rb" => &RUBY,
        "php" => &PHP,
        "lua" => &LUA,
        "sh" | "bash" | "zsh" | "ksh" | "bats" => &SHELL,
        _ => return None,
    };
    Some(list.as_slice())
}

/// Whether the symbols of a file can be read.
pub fn knows(path: &str) -> bool {
    patterns(path).is_some()
}

/// Whether two files are in languages that use the definitions of one
/// another.
pub fn alike(one: &str, other: &str) -> bool {
    family(one).is_some_and(|one| family(other) == Some(one))
}

/// The languages a file is [`alike`] with, as one number: the same for all
/// their files. None for a file that is not read.
pub(crate) fn family(path: &str) -> Option<usize> {
    patterns(path).map(|all| all.as_ptr().addr())
}

/// The definitions of a file, in their order.
pub fn definitions(path: &str, text: &str) -> Vec<Symbol> {
    definitions_in(path, text, |_| true)
}

/// Those of the lines `worth` looking at: much faster when few are.
pub fn definitions_in(path: &str, text: &str, worth: impl Fn(&str) -> bool) -> Vec<Symbol> {
    let mut out = Vec::new();
    each(path, text, worth, |line, text, kind, name| {
        out.push(Symbol {
            name: name.to_owned(),
            kind: kind.split_whitespace().next().unwrap_or(kind).to_owned(),
            path: path.to_owned(),
            line,
            // A secret is hidden before a long line is cut: its halves
            // would not be known for one.
            text: if text.len() > SHOWN_LINE {
                let masked = vyron_security::secrets::mask(text.trim());
                vyron_core::short::shorten(&masked, SHOWN_LINE)
            } else {
                text.trim().to_owned()
            },
        });
    });
    out
}

/// The name of each definition of a file.
pub fn names_in(path: &str, text: &str, mut name: impl FnMut(&str)) {
    each(path, text, |_| true, |_, _, _, n| name(n));
}

/// Tells `found` each definition: its line, from 1, the text of the line, its
/// kind and its name.
fn each(
    path: &str,
    text: &str,
    worth: impl Fn(&str) -> bool,
    mut found: impl FnMut(usize, &str, &str, &str),
) {
    let Some(patterns) = patterns(path) else {
        return;
    };
    let go = path.ends_with(".go");
    // The word before the parenthesis of the group a line of Go is in.
    let mut group: Option<&str> = None;
    for (i, line) in text.lines().enumerate() {
        if line.len() > 2000 {
            continue;
        }
        if go
            && GO_GROUP.regex.is_match(line)
            && let Some(c) = GO_GROUP.regex.captures(line)
        {
            group = c.get(1).map(|m| m.as_str());
            continue;
        }
        if line.starts_with(')') {
            group = None;
        }
        if !worth(line) {
            continue;
        }
        let patterns = match group {
            Some(_) => std::slice::from_ref(&*GO_GROUPED),
            None => patterns,
        };
        for p in patterns {
            // Most lines define nothing, and saying so alone is far quicker
            // than looking for where each part of the pattern is.
            if !p.regex.is_match(line) {
                continue;
            }
            let Some(c) = p.regex.captures(line) else {
                continue;
            };
            let Some(name) = c.get(p.name).map(|m| m.as_str()) else {
                continue;
            };
            if NOT_NAMES.contains(&name) || name == "_" {
                continue;
            }
            let kind = group.unwrap_or(match p.kind {
                Kind::Group(g) => c.get(g).map_or("", |m| m.as_str()),
                Kind::Fixed(k) => k,
            });
            found(i + 1, line, kind, name);
            break;
        }
    }
}

/// How well a name answers a query: lower is better; none when it does not.
pub fn rank(name: &str, query: &str) -> Option<u8> {
    Query::new(query).rank(name)
}

/// A query made ready to be asked of many names: a big project has hundreds
/// of thousands of them.
pub struct Query {
    text: String,
    low: String,
}

impl Query {
    /// The query as it is written.
    pub fn new(text: &str) -> Query {
        Query {
            text: text.to_owned(),
            low: text.to_lowercase(),
        }
    }

    /// How well a name answers it, as [`rank`] says.
    pub fn rank(&self, name: &str) -> Option<u8> {
        if self.text.is_empty() {
            return Some(3);
        }
        if name == self.text {
            return Some(0);
        }
        // Most names are plain letters: no copy is made of them.
        let (found, same) = match name.is_ascii() && self.low.is_ascii() {
            true => {
                let (n, q) = (name.as_bytes(), self.low.as_bytes());
                let mut starts = n.windows(q.len());
                let found = starts.position(|part| part.eq_ignore_ascii_case(q));
                (found, n.len() == q.len())
            }
            false => {
                let low = name.to_lowercase();
                (low.find(&self.low), low.len() == self.low.len())
            }
        };
        match found {
            Some(0) if same => Some(1),
            Some(0) => Some(2),
            Some(_) => Some(3),
            None => letters(name).eq(letters(&self.low)).then_some(1),
        }
    }
}

/// The letters of a name, without its `_` and its capitals.
fn letters(name: &str) -> impl Iterator<Item = char> + '_ {
    name.chars()
        .filter(|c| *c != '_')
        .flat_map(char::to_lowercase)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(path: &str, text: &str) -> Vec<(String, String, usize)> {
        definitions(path, text)
            .into_iter()
            .map(|s| (s.kind, s.name, s.line))
            .collect()
    }

    fn own(list: &[(&str, &str, usize)]) -> Vec<(String, String, usize)> {
        list.iter()
            .map(|(k, n, l)| ((*k).to_owned(), (*n).to_owned(), *l))
            .collect()
    }

    #[test]
    fn rythme_definitions_are_found_and_uses_are_not() {
        let text = "use geometry\n\nprix = [12 30]\ntype Shape = Circle(r) | Dot\ntype Tree(a) = Leaf | Node(a)\nfn été(x) = x\nfn total(prix)\n  somme = sum(prix)\n  somme\nend\nprix == [1]\ntest \"the total\" = assert(true)\nprint(total(prix))\n";
        assert_eq!(
            names("src/main.ry", text),
            own(&[
                ("value", "prix", 3),
                ("type", "Shape", 4),
                ("type", "Tree", 5),
                ("fn", "été", 6),
                ("fn", "total", 7),
                ("test", "the total", 12),
            ])
        );
    }

    #[test]
    fn rust_definitions_are_found_and_calls_are_not() {
        let text = "pub struct Parser {\n    at: usize,\n}\n\nimpl Parser {\n    pub(crate) async fn parse(&self) -> Value {\n        parse_value(self)\n    }\n}\n\nconst LIMIT: usize = 4;\nmacro_rules! tell {\n    () => {};\n}\npub enum Kind { A }\n";
        assert_eq!(
            names("src/lib.rs", text),
            own(&[
                ("struct", "Parser", 1),
                ("fn", "parse", 6),
                ("const", "LIMIT", 11),
                ("macro", "tell", 12),
                ("enum", "Kind", 15),
            ])
        );
    }

    #[test]
    fn python_script_and_go_definitions_are_found() {
        let py = "class Invoice:\n    def total(self):\n        return sum(self.lines)\n\nasync def send(invoice):\n    pass\nRATE = 0.2\n";
        assert_eq!(
            names("app.py", py),
            own(&[
                ("class", "Invoice", 1),
                ("def", "total", 2),
                ("def", "send", 5),
                ("const", "RATE", 7)
            ])
        );
        let ts = "export class Cart {\n  add(item: Item): void {\n    if (item) {\n    }\n  }\n}\nexport const total = (cart: Cart) => cart.sum;\nfunction helper() {}\ninterface Item { id: string }\n";
        assert_eq!(
            names("cart.ts", ts),
            own(&[
                ("class", "Cart", 1),
                ("method", "add", 2),
                ("function", "total", 7),
                ("function", "helper", 8),
                ("interface", "Item", 9),
            ])
        );
        let go = "package main\n\ntype Server struct {}\n\nfunc (s *Server) Start() error {\n\treturn nil\n}\n\nfunc main() {}\n";
        assert_eq!(
            names("main.go", go),
            own(&[
                ("type", "Server", 3),
                ("func", "Start", 5),
                ("func", "main", 9)
            ])
        );
        // Most constants of Go are written in groups.
        let go = "package main\n\nconst Limit = 4\n\nconst (\n\t// The states.\n\tOpen = iota\n\t_\n\tClosed\n)\n\ntype (\n\tCart struct {\n\t\tTotal int\n\t}\n\tID string\n)\n\nvar (\n\tErrFull = errors.New(\"full\")\n)\n\nfunc run() {\n\tstart()\n}\n";
        assert_eq!(
            names("state.go", go),
            own(&[
                ("const", "Limit", 3),
                ("const", "Open", 7),
                ("const", "Closed", 9),
                ("type", "Cart", 13),
                ("type", "ID", 16),
                ("var", "ErrFull", 20),
                ("func", "run", 23),
            ])
        );
    }

    #[test]
    fn c_functions_are_found_but_not_their_declarations_or_calls() {
        let c = "#define LIMIT 4\nstruct point {\n  int x;\n};\nint add(int a, int b);\nint add(int a, int b)\n{\n  return helper(a) + b;\n}\nstatic void tidy(void) {\n}\n";
        assert_eq!(
            names("calc.c", c),
            own(&[
                ("define", "LIMIT", 1),
                ("struct", "point", 2),
                ("function", "add", 6),
                ("function", "tidy", 10),
            ])
        );
    }

    #[test]
    fn files_of_other_languages_have_no_symbols() {
        assert!(!knows("notes.md"));
        assert!(definitions("notes.md", "# fn title\n").is_empty());
    }

    #[test]
    fn names_are_ranked_exact_first() {
        assert_eq!(rank("parse", "parse"), Some(0));
        assert_eq!(rank("Parse", "parse"), Some(1));
        assert_eq!(rank("parse_value", "parse"), Some(2));
        assert_eq!(rank("reparse", "parse"), Some(3));
        assert_eq!(rank("value", "parse"), None);
        // `_` says nothing, capitals neither, and an empty query takes all.
        assert_eq!(rank("ParseValue", "parse_value"), Some(1));
        assert_eq!(rank("parse_value", "parseValue"), Some(1));
        assert_eq!(rank("parse_value", "parseval"), None);
        assert_eq!(rank("Écrire", "écrire"), Some(1));
        assert_eq!(rank("anything", ""), Some(3));
    }
}
