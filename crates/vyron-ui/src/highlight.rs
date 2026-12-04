//! The colors of the code: a small lexer for each language, line by line.
//!
//! Each line is read alone, with what was left open by the line before it
//! (a comment, a string over several lines, a block of code in Markdown).
//! What each line starts with is kept in a [`Cache`], so only the lines that
//! changed, or were never shown, are read again.

use vyron_core::Language;

/// What a piece of text is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Anything else.
    Text,
    /// `fn`, `if`, `return`.
    Keyword,
    /// `String`, `Vec`, `int`.
    Type,
    /// A name followed by `(`.
    Function,
    /// `"text"`.
    String,
    /// `42`, `0xff`, `#fff`.
    Number,
    /// `// a comment`.
    Comment,
    /// `true`, `None`, `MAX`, `$var`, `'a`.
    Constant,
    /// `println!`, `@decorator`, `#[derive]`.
    Macro,
    /// `{ } ( ) ; + =`.
    Punct,
    /// A key: `name =` in TOML, `"name":` in JSON.
    Property,
    /// An HTML tag.
    Tag,
    /// A Markdown heading.
    Heading,
    /// Markdown in bold or italics.
    Emphasis,
}

/// What a line leaves open for the next one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum State {
    /// Nothing.
    #[default]
    Normal,
    /// A block comment, closed by this.
    Comment(&'static str),
    /// A string, closed by this.
    Text(&'static str),
    /// A block of code in Markdown.
    Fence,
}

/// A piece of a line, in characters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    /// The first character.
    pub start: usize,
    /// One past the last character.
    pub end: usize,
    /// What it is.
    pub kind: Kind,
}

/// The state at the start of each line of a document, as far as it was read.
#[derive(Debug, Clone, Default)]
pub struct Cache {
    /// The version of the buffer these states are for.
    pub version: u64,
    /// The language they are for.
    pub language: Option<Language>,
    /// `starts[i]` is the state at the start of line `i`.
    starts: Vec<State>,
}

impl Cache {
    /// Keeps the state at the start of a line, read while painting.
    pub fn note(&mut self, line: usize, state: State) {
        if self.starts.len() == line && line > 0 {
            self.starts.push(state);
        }
    }

    /// Forgets the lines from `line` on: they changed.
    pub fn forget_from(&mut self, line: usize) {
        self.starts.truncate(line + 1);
    }

    /// The state at the start of a line, reading the lines before it if
    /// needed. `text(i)` gives line `i`.
    pub fn start_of(
        &mut self,
        line: usize,
        language: Language,
        text: impl Fn(usize) -> String,
    ) -> State {
        if self.language != Some(language) {
            self.language = Some(language);
            self.starts.clear();
        }
        if self.starts.is_empty() {
            self.starts.push(State::Normal);
        }
        while self.starts.len() <= line {
            let i = self.starts.len() - 1;
            let state = self.starts[i];
            let (_, next) = spans(&text(i), language, state);
            self.starts.push(next);
        }
        self.starts[line]
    }
}

/// The rules of a language.
struct Syntax {
    line_comments: &'static [&'static str],
    block_comment: Option<(&'static str, &'static str)>,
    /// Strings over several lines: what opens them, and what closes them.
    long_strings: &'static [(&'static str, &'static str)],
    /// What opens a string on one line.
    quotes: &'static str,
    /// Plain strings may go on to the next line.
    strings_span_lines: bool,
    keywords: &'static [&'static str],
    types: &'static [&'static str],
    constants: &'static [&'static str],
    ignore_case: bool,
    /// Names starting with a capital are types.
    capital_types: bool,
    /// `name!` is a macro, `#[...]` an attribute.
    rust_macros: bool,
    /// `'a` is a lifetime, not a character.
    lifetimes: bool,
    /// `@name` is a decorator.
    decorators: bool,
    /// What starts a variable: `$name`.
    sigils: &'static str,
    /// Names may hold dashes (CSS).
    dashes: bool,
    /// A name or string followed by this is a key.
    key: Option<char>,
    /// CSS: `#fff` is a color, `.name` a class.
    css: bool,
    /// TOML: `[section]`.
    sections: bool,
}

const C_LINE: &[&str] = &["//"];
const HASH: &[&str] = &["#"];
const C_BLOCK: Option<(&str, &str)> = Some(("/*", "*/"));

const BASE: Syntax = Syntax {
    line_comments: C_LINE,
    block_comment: C_BLOCK,
    long_strings: &[],
    quotes: "\"'",
    strings_span_lines: false,
    keywords: &[],
    types: &[],
    constants: &["true", "false", "null"],
    ignore_case: false,
    capital_types: true,
    rust_macros: false,
    lifetimes: false,
    decorators: false,
    sigils: "",
    dashes: false,
    key: None,
    css: false,
    sections: false,
};

const JS_KEYWORDS: &[&str] = &[
    "async",
    "await",
    "break",
    "case",
    "catch",
    "class",
    "const",
    "continue",
    "debugger",
    "default",
    "delete",
    "do",
    "else",
    "export",
    "extends",
    "finally",
    "for",
    "from",
    "function",
    "get",
    "if",
    "import",
    "in",
    "instanceof",
    "let",
    "new",
    "of",
    "return",
    "set",
    "static",
    "super",
    "switch",
    "throw",
    "try",
    "typeof",
    "var",
    "void",
    "while",
    "with",
    "yield",
    "as",
    "interface",
    "type",
    "enum",
    "implements",
    "private",
    "public",
    "protected",
    "readonly",
    "declare",
    "namespace",
    "abstract",
    "keyof",
    "satisfies",
];

fn syntax(language: Language) -> Option<Syntax> {
    use Language as L;
    Some(match language {
        L::Rust => Syntax {
            keywords: &[
                "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else",
                "enum", "extern", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod",
                "move", "mut", "pub", "ref", "return", "static", "struct", "super", "trait",
                "type", "unsafe", "use", "where", "while", "yield",
            ],
            types: &[
                "i8", "i16", "i32", "i64", "i128", "isize", "u8", "u16", "u32", "u64", "u128",
                "usize", "f32", "f64", "bool", "char", "str",
            ],
            constants: &["true", "false", "self", "Self", "None", "Some", "Ok", "Err"],
            strings_span_lines: true,
            rust_macros: true,
            lifetimes: true,
            ..BASE
        },
        L::Python => Syntax {
            line_comments: HASH,
            block_comment: None,
            long_strings: &[("\"\"\"", "\"\"\""), ("'''", "'''")],
            keywords: &[
                "and", "as", "assert", "async", "await", "break", "case", "class", "continue",
                "def", "del", "elif", "else", "except", "finally", "for", "from", "global", "if",
                "import", "in", "is", "lambda", "match", "nonlocal", "not", "or", "pass", "raise",
                "return", "try", "while", "with", "yield",
            ],
            types: &[
                "int", "float", "str", "bool", "list", "dict", "set", "tuple", "bytes", "object",
            ],
            constants: &["True", "False", "None", "self", "cls"],
            decorators: true,
            ..BASE
        },
        L::JavaScript | L::TypeScript | L::Rythme => Syntax {
            long_strings: &[("`", "`")],
            keywords: JS_KEYWORDS,
            types: &[
                "string", "number", "boolean", "any", "unknown", "never", "object", "bigint",
                "symbol",
            ],
            constants: &[
                "true",
                "false",
                "null",
                "undefined",
                "NaN",
                "this",
                "Infinity",
            ],
            decorators: true,
            ..BASE
        },
        L::C | L::Cpp | L::CSharp | L::Java | L::Kotlin | L::Swift | L::Dart => Syntax {
            keywords: &[
                "auto",
                "break",
                "case",
                "catch",
                "class",
                "const",
                "continue",
                "default",
                "delete",
                "do",
                "else",
                "enum",
                "explicit",
                "extends",
                "extern",
                "final",
                "finally",
                "for",
                "friend",
                "fun",
                "func",
                "goto",
                "guard",
                "if",
                "implements",
                "import",
                "in",
                "inline",
                "interface",
                "internal",
                "is",
                "let",
                "namespace",
                "new",
                "object",
                "operator",
                "override",
                "package",
                "private",
                "protected",
                "public",
                "return",
                "sealed",
                "sizeof",
                "static",
                "struct",
                "switch",
                "template",
                "throw",
                "throws",
                "try",
                "typedef",
                "typename",
                "union",
                "using",
                "val",
                "var",
                "virtual",
                "volatile",
                "when",
                "where",
                "while",
                "async",
                "await",
                "late",
                "required",
                "extension",
                "protocol",
                "init",
                "deinit",
                "mutating",
                "#include",
                "#define",
                "#if",
                "#ifdef",
                "#ifndef",
                "#endif",
                "#pragma",
                "#else",
            ],
            types: &[
                "void", "int", "long", "short", "char", "float", "double", "bool", "boolean",
                "byte", "unsigned", "signed", "string", "size_t", "uint8_t", "int32_t", "int64_t",
                "uint32_t", "uint64_t", "dynamic",
            ],
            constants: &[
                "true", "false", "null", "nullptr", "NULL", "this", "self", "nil", "super",
            ],
            decorators: true,
            long_strings: &[("\"\"\"", "\"\"\"")],
            ..BASE
        },
        L::Go => Syntax {
            long_strings: &[("`", "`")],
            keywords: &[
                "break",
                "case",
                "chan",
                "const",
                "continue",
                "default",
                "defer",
                "else",
                "fallthrough",
                "for",
                "func",
                "go",
                "goto",
                "if",
                "import",
                "interface",
                "map",
                "package",
                "range",
                "return",
                "select",
                "struct",
                "switch",
                "type",
                "var",
            ],
            types: &[
                "bool", "byte", "error", "float32", "float64", "int", "int8", "int16", "int32",
                "int64", "rune", "string", "uint", "uint8", "uint16", "uint32", "uint64", "any",
            ],
            constants: &["true", "false", "nil", "iota"],
            ..BASE
        },
        L::Php => Syntax {
            line_comments: &["//", "#"],
            keywords: &[
                "abstract",
                "as",
                "break",
                "case",
                "catch",
                "class",
                "const",
                "continue",
                "declare",
                "default",
                "do",
                "echo",
                "else",
                "elseif",
                "enum",
                "extends",
                "final",
                "finally",
                "fn",
                "for",
                "foreach",
                "function",
                "global",
                "if",
                "implements",
                "include",
                "instanceof",
                "interface",
                "match",
                "namespace",
                "new",
                "private",
                "protected",
                "public",
                "readonly",
                "require",
                "require_once",
                "return",
                "static",
                "switch",
                "throw",
                "trait",
                "try",
                "use",
                "while",
                "yield",
            ],
            constants: &["true", "false", "null", "TRUE", "FALSE", "NULL"],
            sigils: "$",
            ..BASE
        },
        L::Ruby => Syntax {
            line_comments: HASH,
            block_comment: None,
            keywords: &[
                "alias",
                "and",
                "begin",
                "break",
                "case",
                "class",
                "def",
                "defined?",
                "do",
                "else",
                "elsif",
                "end",
                "ensure",
                "for",
                "if",
                "in",
                "module",
                "next",
                "not",
                "or",
                "redo",
                "rescue",
                "retry",
                "return",
                "super",
                "then",
                "undef",
                "unless",
                "until",
                "when",
                "while",
                "yield",
                "require",
                "attr_reader",
                "attr_accessor",
            ],
            constants: &["true", "false", "nil", "self"],
            sigils: "@$:",
            ..BASE
        },
        L::Shell => Syntax {
            line_comments: HASH,
            block_comment: None,
            keywords: &[
                "if", "then", "else", "elif", "fi", "for", "while", "until", "do", "done", "case",
                "esac", "in", "function", "return", "local", "export", "readonly", "source",
                "exit", "set", "unset", "shift", "trap", "eval", "exec",
            ],
            capital_types: false,
            sigils: "$",
            ..BASE
        },
        L::Sql => Syntax {
            line_comments: &["--"],
            keywords: &[
                "select",
                "from",
                "where",
                "insert",
                "into",
                "values",
                "update",
                "set",
                "delete",
                "create",
                "table",
                "drop",
                "alter",
                "add",
                "join",
                "left",
                "right",
                "inner",
                "outer",
                "full",
                "on",
                "group",
                "by",
                "order",
                "having",
                "limit",
                "offset",
                "as",
                "and",
                "or",
                "not",
                "is",
                "in",
                "like",
                "between",
                "distinct",
                "primary",
                "key",
                "foreign",
                "references",
                "index",
                "union",
                "all",
                "case",
                "when",
                "then",
                "else",
                "end",
                "default",
                "unique",
                "view",
                "with",
                "returning",
                "asc",
                "desc",
                "exists",
                "if",
                "begin",
                "commit",
                "rollback",
            ],
            types: &[
                "int",
                "integer",
                "bigint",
                "smallint",
                "varchar",
                "char",
                "text",
                "boolean",
                "date",
                "time",
                "timestamp",
                "serial",
                "real",
                "numeric",
                "decimal",
                "json",
                "jsonb",
                "uuid",
                "blob",
            ],
            constants: &["true", "false", "null"],
            ignore_case: true,
            capital_types: false,
            ..BASE
        },
        L::Toml => Syntax {
            line_comments: HASH,
            block_comment: None,
            long_strings: &[("\"\"\"", "\"\"\""), ("'''", "'''")],
            capital_types: false,
            dashes: true,
            key: Some('='),
            sections: true,
            ..BASE
        },
        L::Json => Syntax {
            quotes: "\"",
            capital_types: false,
            key: Some(':'),
            ..BASE
        },
        L::Yaml => Syntax {
            line_comments: HASH,
            block_comment: None,
            constants: &["true", "false", "null", "yes", "no", "on", "off", "~"],
            capital_types: false,
            dashes: true,
            key: Some(':'),
            ..BASE
        },
        L::Css => Syntax {
            line_comments: &[],
            capital_types: false,
            dashes: true,
            key: Some(':'),
            css: true,
            constants: &["!important", "inherit", "initial", "none", "auto"],
            ..BASE
        },
        L::Html | L::Markdown | L::PlainText => return None,
    })
}

/// The pieces of a line, and what it leaves open for the next one.
pub fn spans(text: &str, language: Language, state: State) -> (Vec<Span>, State) {
    let c: Vec<char> = text.chars().collect();
    match language {
        Language::Markdown => return markdown(&c, state),
        Language::Html => return html(&c, state),
        _ => {}
    }
    let Some(s) = syntax(language) else {
        return (Vec::new(), State::Normal);
    };
    let n = c.len();
    let mut out: Vec<Span> = Vec::new();
    let mut i = 0;
    // What the line before left open.
    match state {
        State::Comment(close) | State::Text(close) => {
            let kind = if matches!(state, State::Comment(_)) {
                Kind::Comment
            } else {
                Kind::String
            };
            match find(&c, 0, close) {
                Some(end) => {
                    push(&mut out, 0, end, kind);
                    i = end;
                }
                None => {
                    push(&mut out, 0, n, kind);
                    return (out, state);
                }
            }
        }
        State::Normal | State::Fence => {}
    }
    if s.sections {
        let first = c.iter().position(|ch| !ch.is_whitespace());
        if let Some(f) = first
            && c[f] == '['
        {
            let end = c.iter().rposition(|&ch| ch == ']').map_or(n, |e| e + 1);
            push(&mut out, f, end, Kind::Type);
            i = i.max(end);
        }
    }
    while i < n {
        let ch = c[i];
        if ch.is_whitespace() {
            i += 1;
            continue;
        }
        if s.line_comments.iter().any(|p| starts(&c, i, p)) {
            push(&mut out, i, n, Kind::Comment);
            break;
        }
        if let Some((open, close)) = s.block_comment
            && starts(&c, i, open)
        {
            match find(&c, i + open.chars().count(), close) {
                Some(end) => {
                    push(&mut out, i, end, Kind::Comment);
                    i = end;
                    continue;
                }
                None => {
                    push(&mut out, i, n, Kind::Comment);
                    return (out, State::Comment(close));
                }
            }
        }
        if let Some(&(open, close)) = s.long_strings.iter().find(|(o, _)| starts(&c, i, o)) {
            match find(&c, i + open.chars().count(), close) {
                Some(end) => {
                    push(&mut out, i, end, Kind::String);
                    i = end;
                    continue;
                }
                None => {
                    push(&mut out, i, n, Kind::String);
                    return (out, State::Text(close));
                }
            }
        }
        if s.quotes.contains(ch) {
            // `'a` in Rust is a lifetime.
            if s.lifetimes
                && ch == '\''
                && c.get(i + 1).is_some_and(|&x| is_ident(x))
                && c.get(i + 2) != Some(&'\'')
            {
                let end = ident_end(&c, i + 1, false);
                push(&mut out, i, end, Kind::Constant);
                i = end;
                continue;
            }
            let mut j = i + 1;
            let mut closed = false;
            while j < n {
                if c[j] == '\\' {
                    j += 2;
                    continue;
                }
                j += 1;
                if c[j - 1] == ch {
                    closed = true;
                    break;
                }
            }
            let j = j.min(n);
            let kind = if s.key.is_some_and(|k| key_after(&c, j, k)) {
                Kind::Property
            } else {
                Kind::String
            };
            push(&mut out, i, j, kind);
            if !closed && s.strings_span_lines {
                return (out, State::Text(if ch == '"' { "\"" } else { "'" }));
            }
            i = j;
            continue;
        }
        if ch.is_ascii_digit() || (ch == '.' && c.get(i + 1).is_some_and(char::is_ascii_digit)) {
            let mut j = i + 1;
            while j < n && (c[j].is_alphanumeric() || c[j] == '_' || c[j] == '.') {
                j += 1;
            }
            if s.css && j < n && c[j] == '%' {
                j += 1;
            }
            push(&mut out, i, j, Kind::Number);
            i = j;
            continue;
        }
        if s.css && (ch == '#' || ch == '.') && c.get(i + 1).is_some_and(|&x| is_ident(x)) {
            let end = ident_end(&c, i + 1, true);
            let hex = ch == '#'
                && matches!(end - i - 1, 3 | 4 | 6 | 8)
                && c[i + 1..end].iter().all(char::is_ascii_hexdigit);
            push(
                &mut out,
                i,
                end,
                if hex { Kind::Number } else { Kind::Type },
            );
            i = end;
            continue;
        }
        if s.css && ch == '@' && c.get(i + 1).is_some_and(|&x| is_ident(x)) {
            let end = ident_end(&c, i + 1, true);
            push(&mut out, i, end, Kind::Keyword);
            i = end;
            continue;
        }
        if s.sigils.contains(ch) && c.get(i + 1).is_some_and(|&x| is_ident(x) || x == '{') {
            let end = if c[i + 1] == '{' {
                find(&c, i + 2, "}").unwrap_or(n)
            } else {
                ident_end(&c, i + 1, false)
            };
            push(&mut out, i, end, Kind::Constant);
            i = end;
            continue;
        }
        if s.decorators && ch == '@' && c.get(i + 1).is_some_and(|&x| is_ident(x)) {
            let mut end = ident_end(&c, i + 1, false);
            while end + 1 < n && c[end] == '.' && is_ident(c[end + 1]) {
                end = ident_end(&c, end + 1, false);
            }
            push(&mut out, i, end, Kind::Macro);
            i = end;
            continue;
        }
        if s.rust_macros && ch == '#' && matches!(c.get(i + 1), Some('[') | Some('!')) {
            let end = c[i..]
                .iter()
                .position(|&x| x == ']')
                .map_or(n, |p| i + p + 1);
            push(&mut out, i, end, Kind::Macro);
            i = end;
            continue;
        }
        if is_ident_start(ch) || (ch == '#' && s.keywords.iter().any(|k| k.starts_with('#'))) {
            let end = ident_end(&c, i + 1, s.dashes);
            let word: String = c[i..end].iter().collect();
            let is = |list: &[&str]| {
                if s.ignore_case {
                    list.iter().any(|k| k.eq_ignore_ascii_case(&word))
                } else {
                    list.contains(&word.as_str())
                }
            };
            let next = c[end..]
                .iter()
                .position(|x| !x.is_whitespace())
                .map(|p| c[end + p]);
            let (kind, end) = if s.key.is_some_and(|k| key_after(&c, end, k)) && !is(s.keywords) {
                (Kind::Property, end)
            } else if is(s.keywords) {
                (Kind::Keyword, end)
            } else if is(s.constants) {
                (Kind::Constant, end)
            } else if is(s.types) {
                (Kind::Type, end)
            } else if s.rust_macros && c.get(end) == Some(&'!') {
                (Kind::Macro, end + 1)
            } else if next == Some('(') {
                (Kind::Function, end)
            } else if word.len() > 1
                && word
                    .chars()
                    .all(|x| x.is_uppercase() || x.is_ascii_digit() || x == '_')
                && word.chars().any(char::is_uppercase)
            {
                (Kind::Constant, end)
            } else if s.capital_types && word.starts_with(char::is_uppercase) {
                (Kind::Type, end)
            } else {
                (Kind::Text, end)
            };
            push(&mut out, i, end, kind);
            i = end;
            continue;
        }
        push(&mut out, i, i + 1, Kind::Punct);
        i += 1;
    }
    (out, State::Normal)
}

fn markdown(c: &[char], state: State) -> (Vec<Span>, State) {
    let n = c.len();
    let mut out = Vec::new();
    let first = c.iter().position(|ch| !ch.is_whitespace()).unwrap_or(n);
    let fence = starts(c, first, "```") || starts(c, first, "~~~");
    if state == State::Fence {
        push(&mut out, 0, n, Kind::String);
        return (out, if fence { State::Normal } else { State::Fence });
    }
    if fence {
        push(&mut out, 0, n, Kind::String);
        return (out, State::Fence);
    }
    if first < n && c[first] == '#' {
        push(&mut out, 0, n, Kind::Heading);
        return (out, State::Normal);
    }
    if first < n && c[first] == '>' {
        push(&mut out, 0, n, Kind::Comment);
        return (out, State::Normal);
    }
    let mut i = first;
    // A list: `-`, `*`, `+`, `1.`.
    if i < n && matches!(c[i], '-' | '*' | '+') && c.get(i + 1) == Some(&' ') {
        push(&mut out, i, i + 1, Kind::Punct);
        i += 1;
    } else {
        let digits = c[i..].iter().take_while(|x| x.is_ascii_digit()).count();
        if digits > 0 && matches!(c.get(i + digits), Some('.') | Some(')')) {
            push(&mut out, i, i + digits + 1, Kind::Punct);
            i += digits + 1;
        }
    }
    while i < n {
        match c[i] {
            '`' => {
                let end = find(c, i + 1, "`").unwrap_or(n);
                push(&mut out, i, end, Kind::String);
                i = end;
            }
            '*' | '_' if c.get(i + 1) == Some(&c[i]) => {
                let mark: String = c[i..i + 2].iter().collect();
                let end = find(c, i + 2, &mark).unwrap_or(n);
                push(&mut out, i, end, Kind::Emphasis);
                i = end;
            }
            '[' => {
                let Some(close) = find(c, i + 1, "]") else {
                    i += 1;
                    continue;
                };
                push(&mut out, i, close, Kind::Function);
                i = close;
                if c.get(i) == Some(&'(') {
                    let end = find(c, i + 1, ")").unwrap_or(n);
                    push(&mut out, i, end, Kind::Comment);
                    i = end;
                }
            }
            _ => i += 1,
        }
    }
    (out, State::Normal)
}

fn html(c: &[char], state: State) -> (Vec<Span>, State) {
    let n = c.len();
    let mut out = Vec::new();
    let mut i = 0;
    if let State::Comment(close) = state {
        match find(c, 0, close) {
            Some(end) => {
                push(&mut out, 0, end, Kind::Comment);
                i = end;
            }
            None => {
                push(&mut out, 0, n, Kind::Comment);
                return (out, state);
            }
        }
    }
    let mut in_tag = false;
    while i < n {
        let ch = c[i];
        if starts(c, i, "<!--") {
            match find(c, i + 4, "-->") {
                Some(end) => {
                    push(&mut out, i, end, Kind::Comment);
                    i = end;
                    continue;
                }
                None => {
                    push(&mut out, i, n, Kind::Comment);
                    return (out, State::Comment("-->"));
                }
            }
        }
        if ch == '<'
            && c.get(i + 1)
                .is_some_and(|&x| x == '/' || x == '!' || is_ident(x))
        {
            let start = i;
            i += 1;
            if matches!(c[i], '/' | '!') {
                i += 1;
            }
            push(&mut out, start, i, Kind::Punct);
            let end = ident_end(c, i, true);
            push(&mut out, i, end, Kind::Tag);
            i = end;
            in_tag = true;
            continue;
        }
        if in_tag {
            match ch {
                '>' | '/' | '=' => {
                    push(&mut out, i, i + 1, Kind::Punct);
                    if ch == '>' {
                        in_tag = false;
                    }
                    i += 1;
                }
                '"' | '\'' => {
                    let end = find(c, i + 1, if ch == '"' { "\"" } else { "'" }).unwrap_or(n);
                    push(&mut out, i, end, Kind::String);
                    i = end;
                }
                x if is_ident(x) => {
                    let end = ident_end(c, i, true);
                    push(&mut out, i, end, Kind::Property);
                    i = end;
                }
                _ => i += 1,
            }
            continue;
        }
        if ch == '&'
            && let Some(end) = find(c, i + 1, ";")
            && end - i <= 10
        {
            push(&mut out, i, end, Kind::Constant);
            i = end;
            continue;
        }
        i += 1;
    }
    (out, State::Normal)
}

fn push(out: &mut Vec<Span>, start: usize, end: usize, kind: Kind) {
    if start >= end || kind == Kind::Text {
        return;
    }
    if let Some(last) = out.last_mut()
        && last.kind == kind
        && last.end == start
    {
        last.end = end;
        return;
    }
    out.push(Span { start, end, kind });
}

fn starts(c: &[char], i: usize, pattern: &str) -> bool {
    (i..)
        .zip(pattern.chars())
        .all(|(j, p)| c.get(j) == Some(&p))
}

/// Where `close` ends, from `from` on.
fn find(c: &[char], from: usize, close: &str) -> Option<usize> {
    let len = close.chars().count();
    let mut i = from;
    while i + len <= c.len() {
        if c[i] == '\\' && close != "*/" && close != "-->" {
            i += 2;
            continue;
        }
        if starts(c, i, close) {
            return Some(i + len);
        }
        i += 1;
    }
    None
}

fn is_ident_start(c: char) -> bool {
    c.is_alphabetic() || c == '_' || c == '$'
}

fn is_ident(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

fn ident_end(c: &[char], mut i: usize, dashes: bool) -> usize {
    while i < c.len() && (is_ident(c[i]) || (dashes && c[i] == '-')) {
        i += 1;
    }
    i
}

/// Whether, after spaces, `key` comes at `i`.
fn key_after(c: &[char], i: usize, key: char) -> bool {
    let next = c[i..]
        .iter()
        .position(|x| !x.is_whitespace())
        .map(|p| c[i + p]);
    next == Some(key) && !(key == ':' && c.get(i + 1) == Some(&':'))
}

/// The name of a section of a file: `// #region Name`, `// MARK: - Name`,
/// `#pragma mark Name`, `// ── Name ──`.
pub fn region(line: &str) -> Option<String> {
    let t = line.trim();
    let t = ["#pragma", "//", "#", "--", "/*", "<!--", ";"]
        .iter()
        .find_map(|p| t.strip_prefix(p))
        .map(str::trim)?;
    let t = t.trim_end_matches("*/").trim_end_matches("-->").trim();
    let name = if let Some(r) = t
        .strip_prefix("#region")
        .or_else(|| t.strip_prefix("region "))
    {
        r
    } else if let Some(r) = t.strip_prefix("MARK:").or_else(|| t.strip_prefix("mark ")) {
        r.trim_start_matches(['-', ' '])
    } else if t.starts_with("──") || t.starts_with("==") && t.ends_with("==") {
        t.trim_matches(['─', '=', ' '])
    } else {
        return None;
    };
    let name = name.trim();
    (!name.is_empty()).then(|| name.chars().take(40).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(text: &str, language: Language) -> Vec<(String, Kind)> {
        let c: Vec<char> = text.chars().collect();
        spans(text, language, State::Normal)
            .0
            .into_iter()
            .filter(|s| s.kind != Kind::Punct)
            .map(|s| (c[s.start..s.end].iter().collect(), s.kind))
            .collect()
    }

    fn has(text: &str, language: Language, word: &str, kind: Kind) {
        let k = kinds(text, language);
        assert!(
            k.iter().any(|(w, kk)| w == word && *kk == kind),
            "{word} should be {kind:?} in {k:?}"
        );
    }

    #[test]
    fn rust() {
        let line =
            "pub fn main<'a>(x: &'a str) -> Vec<u8> { println!(\"hi {x}\"); run(42) } // done";
        has(line, Language::Rust, "pub", Kind::Keyword);
        has(line, Language::Rust, "fn", Kind::Keyword);
        has(line, Language::Rust, "run", Kind::Function);
        has(line, Language::Rust, "'a", Kind::Constant);
        has(line, Language::Rust, "Vec", Kind::Type);
        has(line, Language::Rust, "u8", Kind::Type);
        has(line, Language::Rust, "println!", Kind::Macro);
        has(line, Language::Rust, "\"hi {x}\"", Kind::String);
        has(line, Language::Rust, "42", Kind::Number);
        has(line, Language::Rust, "// done", Kind::Comment);
        has(
            "#[derive(Debug)]",
            Language::Rust,
            "#[derive(Debug)]",
            Kind::Macro,
        );
        has("let c = 'x';", Language::Rust, "'x'", Kind::String);
        has(
            "const MAX_SIZE: usize = 1;",
            Language::Rust,
            "MAX_SIZE",
            Kind::Constant,
        );
    }

    #[test]
    fn comments_and_strings_over_lines() {
        let (_, s) = spans("let a = 1; /* start", Language::Rust, State::Normal);
        assert_eq!(s, State::Comment("*/"));
        let (sp, s) = spans("still */ let b", Language::Rust, s);
        assert_eq!(s, State::Normal);
        assert_eq!(
            sp[0],
            Span {
                start: 0,
                end: 8,
                kind: Kind::Comment
            }
        );
        let (_, s) = spans("x = \"\"\"doc", Language::Python, State::Normal);
        assert_eq!(s, State::Text("\"\"\""));
        let (_, s) = spans("const t = `a ${b}", Language::TypeScript, State::Normal);
        assert_eq!(s, State::Text("`"));
    }

    #[test]
    fn other_languages() {
        has("def run(self):", Language::Python, "def", Kind::Keyword);
        has(
            "@app.route('/')",
            Language::Python,
            "@app.route",
            Kind::Macro,
        );
        has("name = \"vyron\"", Language::Toml, "name", Kind::Property);
        has(
            "[workspace.package]",
            Language::Toml,
            "[workspace.package]",
            Kind::Type,
        );
        has(
            "  \"key\": true,",
            Language::Json,
            "\"key\"",
            Kind::Property,
        );
        has("  \"key\": true,", Language::Json, "true", Kind::Constant);
        has("color: #ff00aa;", Language::Css, "#ff00aa", Kind::Number);
        has("SELECT id FROM t", Language::Sql, "SELECT", Kind::Keyword);
        has("echo $HOME", Language::Shell, "$HOME", Kind::Constant);
        has("<div class=\"a\">", Language::Html, "div", Kind::Tag);
        has("<div class=\"a\">", Language::Html, "class", Kind::Property);
        has("# Title", Language::Markdown, "# Title", Kind::Heading);
        has(
            "see `code` here",
            Language::Markdown,
            "`code`",
            Kind::String,
        );
        assert!(kinds("plain words", Language::PlainText).is_empty());
    }

    #[test]
    fn markdown_fences() {
        let (_, s) = spans("```rust", Language::Markdown, State::Normal);
        assert_eq!(s, State::Fence);
        let (sp, s) = spans("let x = 1;", Language::Markdown, s);
        assert_eq!(sp[0].kind, Kind::String);
        let (_, s) = spans("```", Language::Markdown, s);
        assert_eq!(s, State::Normal);
    }

    #[test]
    fn cache_reads_only_what_is_needed() {
        let lines = ["a /*", "b", "c */", "d"];
        let mut cache = Cache::default();
        let text = |i: usize| lines[i].to_owned();
        assert_eq!(
            cache.start_of(2, Language::Rust, text),
            State::Comment("*/")
        );
        assert_eq!(cache.start_of(3, Language::Rust, text), State::Normal);
        cache.forget_from(1);
        assert_eq!(cache.starts.len(), 2);
    }

    #[test]
    fn regions() {
        assert_eq!(
            region("// #region update tag").as_deref(),
            Some("update tag")
        );
        assert_eq!(region("    // MARK: - Network").as_deref(), Some("Network"));
        assert_eq!(
            region("// ── Title bar ─────").as_deref(),
            Some("Title bar")
        );
        assert_eq!(region("#pragma mark Drawing").as_deref(), Some("Drawing"));
        assert_eq!(region("// a comment"), None);
        assert_eq!(region("let x = 1;"), None);
    }
}
