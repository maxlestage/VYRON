//! The colors of the code: a small lexer for each language, line by line.
//!
//! Each line is read alone, with what was left open by the line before it
//! (a comment, a string over several lines, a block of code in Markdown, how
//! deep the brackets go). What each line starts with is kept in a [`Cache`],
//! so only the lines that changed, or were never shown, are read again.
//!
//! The lexer tells apart much more than words and strings: keywords that
//! declare and keywords that steer, functions where they are defined and
//! where they are called, methods, fields, parameters, new variables,
//! namespaces, escapes and interpolations inside strings, documentation,
//! `TODO`s, links in comments, and brackets colored by how deep they are.

use vyron_core::Language;

/// What a piece of text is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    /// Anything else: a name used.
    Text,
    /// A keyword that declares or qualifies: `fn`, `let`, `pub`, `class`.
    Keyword,
    /// A keyword that steers: `if`, `for`, `return`, `match`.
    Control,
    /// `+`, `==`, `=>`, `&&`.
    Operator,
    /// `,`, `;`, `.`, `::`.
    Punct,
    /// `( [ {`, colored by how deep they are: 0, 1 or 2.
    Bracket(u8),
    /// `String`, `Vec`, `int`.
    Type,
    /// `self`, `this`, `super`.
    Builtin,
    /// A function called: `run(`.
    Function,
    /// A function where it is defined: `fn run`.
    FunctionDef,
    /// A method called: `.push(`.
    Method,
    /// A field: `.len`, a property `color:` in CSS.
    Property,
    /// A key of a data or configuration file: `"name":` in JSON, `name:`
    /// in YAML, `name =` in TOML.
    Key,
    /// A parameter where it is declared: `fn run(path: &Path)`.
    Parameter,
    /// A new variable: `let total`, `$HOME`.
    Variable,
    /// `std::`, `fs::`.
    Namespace,
    /// `true`, `None`, `MAX_SIZE`.
    Constant,
    /// `42`, `0xff`, `1.5e3`, `#fff`.
    Number,
    /// `"text"`.
    String,
    /// `\n`, `\u{1F600}`, `{{` inside a string.
    Escape,
    /// `{name}`, `${a + b}`, `%d` inside a string.
    Interpolation,
    /// `// a comment`.
    Comment,
    /// `/// documentation`.
    DocComment,
    /// `TODO`, `FIXME` in a comment.
    Todo,
    /// `println!`.
    Macro,
    /// `#[derive]`, `@decorator`, an HTML attribute, `--flag`.
    Attribute,
    /// `'a`, `'static`.
    Lifetime,
    /// An HTML tag, a CSS selector.
    Tag,
    /// A Markdown heading.
    Heading,
    /// Markdown in italics.
    Emphasis,
    /// Markdown in bold.
    Strong,
    /// The text of a link.
    Link,
    /// An address: `https://…`.
    Url,
    /// Code inside Markdown text.
    Code,
    /// A quote in Markdown.
    Quote,
}

impl Kind {
    /// Every kind, in the order of [`Kind::key`] (for the themes).
    pub const ALL: [Kind; 37] = [
        Kind::Text,
        Kind::Keyword,
        Kind::Control,
        Kind::Operator,
        Kind::Punct,
        Kind::Bracket(0),
        Kind::Bracket(1),
        Kind::Bracket(2),
        Kind::Type,
        Kind::Builtin,
        Kind::Function,
        Kind::FunctionDef,
        Kind::Method,
        Kind::Property,
        Kind::Parameter,
        Kind::Variable,
        Kind::Namespace,
        Kind::Constant,
        Kind::Number,
        Kind::String,
        Kind::Escape,
        Kind::Interpolation,
        Kind::Comment,
        Kind::DocComment,
        Kind::Todo,
        Kind::Macro,
        Kind::Attribute,
        Kind::Lifetime,
        Kind::Tag,
        Kind::Heading,
        Kind::Emphasis,
        Kind::Strong,
        Kind::Link,
        Kind::Url,
        Kind::Code,
        Kind::Quote,
        Kind::Key,
    ];

    /// The name of the kind in the `[syntax]` table of a theme.
    pub fn key(self) -> &'static str {
        match self {
            Kind::Text => "text",
            Kind::Keyword => "keyword",
            Kind::Control => "control",
            Kind::Operator => "operator",
            Kind::Punct => "punctuation",
            Kind::Bracket(0) => "bracket1",
            Kind::Bracket(1) => "bracket2",
            Kind::Bracket(_) => "bracket3",
            Kind::Type => "type",
            Kind::Builtin => "builtin",
            Kind::Function => "function",
            Kind::FunctionDef => "function_definition",
            Kind::Method => "method",
            Kind::Property => "property",
            Kind::Parameter => "parameter",
            Kind::Variable => "variable",
            Kind::Namespace => "namespace",
            Kind::Constant => "constant",
            Kind::Number => "number",
            Kind::String => "string",
            Kind::Escape => "escape",
            Kind::Interpolation => "interpolation",
            Kind::Comment => "comment",
            Kind::DocComment => "doc_comment",
            Kind::Todo => "todo",
            Kind::Macro => "macro",
            Kind::Attribute => "attribute",
            Kind::Lifetime => "lifetime",
            Kind::Tag => "tag",
            Kind::Heading => "heading",
            Kind::Emphasis => "emphasis",
            Kind::Strong => "strong",
            Kind::Link => "link",
            Kind::Url => "url",
            Kind::Code => "code",
            Kind::Quote => "quote",
            Kind::Key => "key",
        }
    }

    /// Whether the kind is written in italics.
    pub fn italic(self) -> bool {
        matches!(
            self,
            Kind::Comment
                | Kind::DocComment
                | Kind::Builtin
                | Kind::Parameter
                | Kind::Emphasis
                | Kind::Quote
        )
    }
}

/// What a line leaves open for the next one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    /// Nothing.
    #[default]
    Normal,
    /// A block comment, closed by this; documentation or not.
    Comment(&'static str, bool),
    /// A string, closed by this; a docstring or not.
    Text(&'static str, bool),
    /// A block of code in Markdown, in this language.
    Fence(Option<Language>),
}

/// What a line leaves open for the next one, and how deep its brackets go.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct State {
    /// What is left open.
    pub mode: Mode,
    /// The brackets left open.
    pub depth: u16,
}

impl State {
    /// Nothing left open.
    pub const NORMAL: State = State {
        mode: Mode::Normal,
        depth: 0,
    };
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
    /// The text they were read in.
    text: Option<vyron_editor::Rope>,
    /// Far below the lines read from the top: the states from a line
    /// [`LOOK_BACK`] lines above the one wanted, taken as starting in the
    /// normal state. A comment opened before it is not seen there, but a
    /// jump to the end of a large file costs a few milliseconds, not the
    /// reading of the whole file.
    far: Option<(usize, Vec<State>)>,
}

/// Further than this from the lines read from the top, a line is read from
/// [`LOOK_BACK`] lines above it.
pub const FAR: usize = 10_000;

/// See [`FAR`].
pub const LOOK_BACK: usize = 2_000;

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
        if let Some((base, states)) = &mut self.far {
            states.truncate((line + 1).saturating_sub(*base).max(1));
        }
    }

    /// Follows the text to `version`: the states are forgotten from the
    /// first line that changed since the text they were read in.
    pub fn follow(&mut self, version: u64, text: &vyron_editor::Rope) {
        if self.version == version && self.text.is_some() {
            return;
        }
        let line = match &self.text {
            Some(old) => text.char_to_line(old.common_prefix(text).min(text.len_chars())),
            None => 0,
        };
        self.forget_from(line);
        self.version = version;
        self.text = Some(text.clone());
    }

    /// The state at the start of a line, reading the lines before it if
    /// needed. `text(i)` gives line `i`, or `None` for a line too long to be
    /// coloured (see [`LONG_LINE`]): it is not even copied.
    pub fn start_of(
        &mut self,
        line: usize,
        language: Language,
        text: impl Fn(usize) -> Option<String>,
    ) -> State {
        if self.language != Some(language) {
            self.language = Some(language);
            self.starts.clear();
            self.far = None;
        }
        if self.starts.is_empty() {
            self.starts.push(State::NORMAL);
        }
        if line >= self.starts.len() + FAR {
            // Far below: from the states read near it, or from a little
            // above it.
            let near = self
                .far
                .as_ref()
                .is_some_and(|(base, states)| line >= *base && line < base + states.len() + FAR);
            if !near {
                self.far = Some((line - LOOK_BACK, vec![State::NORMAL]));
            }
            if let Some((base, states)) = &mut self.far {
                read_to(states, *base, line, language, &text);
                return states[line - *base];
            }
        }
        read_to(&mut self.starts, 0, line, language, &text);
        self.starts[line]
    }
}

/// Reads lines until `states` (those of the lines from `base` on) reaches
/// `line`.
fn read_to(
    states: &mut Vec<State>,
    base: usize,
    line: usize,
    language: Language,
    text: &impl Fn(usize) -> Option<String>,
) {
    while base + states.len() <= line {
        let i = base + states.len() - 1;
        let state = states[states.len() - 1];
        let next = match text(i) {
            Some(text) => spans(&text, language, state).1,
            None => state,
        };
        states.push(next);
    }
}

/// How a string of a language holds values.
#[derive(Debug, Clone, Copy, Default)]
struct Interp {
    /// `{name}`: always, or only after one of these prefixes (`f"…"`).
    braces: Option<&'static str>,
    /// `$name`.
    dollar: bool,
    /// `${expression}`.
    dollar_braces: bool,
    /// Only in `` `…` ``.
    backtick_only: bool,
    /// Only in `"…"`.
    double_only: bool,
    /// `#{expression}`.
    hash: bool,
    /// `%d`, `%-5.2f`, `%v`.
    percent: bool,
    /// `\(expression)`.
    swift: bool,
}

fn interp(language: Language) -> Interp {
    use Language as L;
    let none = Interp::default();
    match language {
        L::Rust | L::Rythme => Interp {
            braces: Some(""),
            ..none
        },
        L::Python => Interp {
            braces: Some("fF"),
            percent: true,
            ..none
        },
        L::CSharp => Interp {
            braces: Some("$"),
            ..none
        },
        L::JavaScript | L::TypeScript => Interp {
            dollar_braces: true,
            backtick_only: true,
            ..none
        },
        L::Kotlin | L::Dart => Interp {
            dollar: true,
            dollar_braces: true,
            ..none
        },
        L::Shell | L::Php => Interp {
            dollar: true,
            dollar_braces: true,
            double_only: true,
            percent: language == L::Php,
            ..none
        },
        L::Ruby => Interp {
            hash: true,
            double_only: true,
            ..none
        },
        L::Swift => Interp {
            swift: true,
            ..none
        },
        L::C | L::Cpp | L::Go | L::Java => Interp {
            percent: true,
            ..none
        },
        L::Elixir | L::Crystal => Interp {
            hash: true,
            double_only: true,
            ..none
        },
        L::Scala | L::Julia | L::Groovy | L::Dockerfile | L::Makefile => Interp {
            dollar: true,
            dollar_braces: true,
            ..none
        },
        L::Perl | L::PowerShell => Interp {
            dollar: true,
            dollar_braces: true,
            double_only: true,
            ..none
        },
        L::ObjectiveC | L::GdScript => Interp {
            percent: true,
            ..none
        },
        L::FSharp => Interp {
            braces: Some("$"),
            ..none
        },
        L::CMake | L::Nix | L::Hcl => Interp {
            dollar_braces: true,
            ..none
        },
        L::Mojo => Interp {
            braces: Some("fF"),
            percent: true,
            ..none
        },
        _ => none,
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
    /// `+ - * /` are operators; in data, `:` and `=` are only punctuation.
    operators: bool,
    /// The shell: the first word of a command is a function, `-x` a flag.
    shell: bool,
}

/// Keywords that steer, in any language.
const CONTROL: &[&str] = &[
    "if",
    "else",
    "elif",
    "elsif",
    "elseif",
    "unless",
    "then",
    "fi",
    "for",
    "foreach",
    "while",
    "until",
    "loop",
    "do",
    "done",
    "break",
    "continue",
    "return",
    "match",
    "switch",
    "case",
    "esac",
    "default",
    "when",
    "try",
    "catch",
    "except",
    "finally",
    "throw",
    "throws",
    "raise",
    "rescue",
    "ensure",
    "yield",
    "await",
    "goto",
    "guard",
    "defer",
    "select",
    "go",
    "redo",
    "retry",
    "next",
    "pass",
    "fallthrough",
    "end",
    "begin",
];

/// Keywords after which comes the name of a function.
const FUNCTION_DEF: &[&str] = &["fn", "def", "function", "func", "fun", "sub"];

/// Keywords after which comes a new variable.
const DECLARE: &[&str] = &["let", "var", "const", "val", "mut", "local", "static", "my"];

/// The object itself, in any language.
const BUILTINS: &[&str] = &["self", "Self", "this", "super", "cls", "crate"];

/// The words a comment calls attention with.
const TODO: &[&str] = &[
    "TODO", "FIXME", "FIX", "HACK", "XXX", "NOTE", "BUG", "SAFETY", "WARNING", "OPTIMIZE",
];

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
    operators: true,
    shell: false,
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
            long_strings: &[("r#\"", "\"#"), ("br#\"", "\"#")],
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
        L::Rythme => Syntax {
            line_comments: HASH,
            block_comment: None,
            keywords: &[
                "fn", "match", "end", "do", "if", "then", "else", "type", "use", "as", "let", "in",
                "for", "not", "and", "or", "return", "test", "expect", "import", "export",
            ],
            constants: &["true", "false", "nil"],
            strings_span_lines: true,
            ..BASE
        },
        L::JavaScript | L::TypeScript => Syntax {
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
            shell: true,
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
            operators: false,
            ..BASE
        },
        L::Json => Syntax {
            quotes: "\"",
            capital_types: false,
            key: Some(':'),
            operators: false,
            ..BASE
        },
        L::Yaml => Syntax {
            line_comments: HASH,
            block_comment: None,
            constants: &["true", "false", "null", "yes", "no", "on", "off", "~"],
            capital_types: false,
            dashes: true,
            key: Some(':'),
            operators: false,
            ..BASE
        },
        L::Css => Syntax {
            line_comments: &[],
            capital_types: false,
            dashes: true,
            key: Some(':'),
            css: true,
            operators: false,
            constants: &["!important", "inherit", "initial", "none", "auto"],
            ..BASE
        },
        L::Lua => Syntax {
            line_comments: &["--"],
            block_comment: Some(("--[[", "]]")),
            long_strings: &[("[[", "]]")],
            keywords: &[
                "and", "break", "do", "else", "elseif", "end", "for", "function", "goto", "if",
                "in", "local", "not", "or", "repeat", "return", "then", "until", "while",
            ],
            constants: &["true", "false", "nil", "self"],
            capital_types: false,
            ..BASE
        },
        L::Zig => Syntax {
            block_comment: None,
            keywords: &[
                "addrspace",
                "align",
                "allowzero",
                "and",
                "anyframe",
                "anytype",
                "asm",
                "async",
                "await",
                "break",
                "callconv",
                "catch",
                "comptime",
                "const",
                "continue",
                "defer",
                "else",
                "enum",
                "errdefer",
                "error",
                "export",
                "extern",
                "fn",
                "for",
                "if",
                "inline",
                "linksection",
                "noalias",
                "noinline",
                "nosuspend",
                "opaque",
                "or",
                "orelse",
                "packed",
                "pub",
                "resume",
                "return",
                "struct",
                "suspend",
                "switch",
                "test",
                "threadlocal",
                "try",
                "union",
                "unreachable",
                "usingnamespace",
                "var",
                "volatile",
                "while",
            ],
            types: &[
                "i8",
                "i16",
                "i32",
                "i64",
                "i128",
                "isize",
                "u8",
                "u16",
                "u32",
                "u64",
                "u128",
                "usize",
                "f16",
                "f32",
                "f64",
                "f80",
                "f128",
                "bool",
                "void",
                "noreturn",
                "type",
                "anyerror",
                "comptime_int",
                "comptime_float",
                "c_int",
                "c_char",
            ],
            constants: &["true", "false", "null", "undefined"],
            ..BASE
        },
        L::Haskell => Syntax {
            line_comments: &["--"],
            block_comment: Some(("{-", "-}")),
            quotes: "\"",
            keywords: &[
                "case",
                "class",
                "data",
                "default",
                "deriving",
                "do",
                "else",
                "foreign",
                "if",
                "import",
                "in",
                "infix",
                "infixl",
                "infixr",
                "instance",
                "let",
                "module",
                "newtype",
                "of",
                "then",
                "type",
                "where",
                "forall",
                "qualified",
                "as",
                "hiding",
            ],
            constants: &[
                "True",
                "False",
                "Nothing",
                "Just",
                "Left",
                "Right",
                "otherwise",
            ],
            ..BASE
        },
        L::Elixir => Syntax {
            line_comments: HASH,
            block_comment: None,
            long_strings: &[("\"\"\"", "\"\"\""), ("'''", "'''")],
            keywords: &[
                "after",
                "alias",
                "and",
                "case",
                "catch",
                "cond",
                "def",
                "defp",
                "defmacro",
                "defmacrop",
                "defmodule",
                "defprotocol",
                "defimpl",
                "defstruct",
                "do",
                "else",
                "end",
                "fn",
                "for",
                "if",
                "import",
                "in",
                "not",
                "or",
                "quote",
                "raise",
                "receive",
                "require",
                "rescue",
                "try",
                "unless",
                "unquote",
                "use",
                "when",
                "with",
            ],
            constants: &["true", "false", "nil"],
            sigils: "@:",
            ..BASE
        },
        L::Erlang => Syntax {
            line_comments: &["%"],
            block_comment: None,
            quotes: "\"",
            keywords: &[
                "after", "and", "andalso", "band", "begin", "bnot", "bor", "bsl", "bsr", "bxor",
                "case", "catch", "cond", "div", "end", "fun", "if", "let", "not", "of", "or",
                "orelse", "receive", "rem", "try", "when", "xor",
            ],
            constants: &["true", "false", "undefined", "ok", "error"],
            ..BASE
        },
        L::Scala => Syntax {
            long_strings: &[("\"\"\"", "\"\"\"")],
            keywords: &[
                "abstract",
                "case",
                "catch",
                "class",
                "def",
                "do",
                "else",
                "enum",
                "export",
                "extends",
                "extension",
                "final",
                "finally",
                "for",
                "given",
                "if",
                "implicit",
                "import",
                "lazy",
                "match",
                "new",
                "object",
                "override",
                "package",
                "private",
                "protected",
                "return",
                "sealed",
                "then",
                "throw",
                "trait",
                "try",
                "type",
                "using",
                "val",
                "var",
                "while",
                "with",
                "yield",
            ],
            types: &[
                "Int", "Long", "Short", "Byte", "Float", "Double", "Boolean", "Char", "String",
                "Unit", "Any", "AnyRef", "Nothing", "Option", "List", "Seq", "Map",
            ],
            constants: &[
                "true", "false", "null", "this", "super", "None", "Some", "Nil",
            ],
            decorators: true,
            ..BASE
        },
        L::R => Syntax {
            line_comments: HASH,
            block_comment: None,
            keywords: &[
                "if", "else", "repeat", "while", "function", "for", "in", "next", "break",
                "return", "library", "require",
            ],
            constants: &["TRUE", "FALSE", "NULL", "NA", "NaN", "Inf", "T", "F"],
            capital_types: false,
            ..BASE
        },
        L::Julia => Syntax {
            line_comments: HASH,
            block_comment: Some(("#=", "=#")),
            long_strings: &[("\"\"\"", "\"\"\"")],
            keywords: &[
                "abstract",
                "baremodule",
                "begin",
                "break",
                "catch",
                "const",
                "continue",
                "do",
                "else",
                "elseif",
                "end",
                "export",
                "finally",
                "for",
                "function",
                "global",
                "if",
                "import",
                "let",
                "local",
                "macro",
                "module",
                "mutable",
                "primitive",
                "quote",
                "return",
                "struct",
                "try",
                "type",
                "using",
                "where",
                "while",
            ],
            types: &[
                "Int", "Int8", "Int16", "Int32", "Int64", "UInt8", "UInt64", "Float32", "Float64",
                "Bool", "Char", "String", "Any", "Nothing", "Vector", "Matrix", "Array", "Dict",
            ],
            constants: &["true", "false", "nothing", "missing", "Inf", "NaN"],
            decorators: true,
            ..BASE
        },
        L::Perl => Syntax {
            line_comments: HASH,
            block_comment: None,
            keywords: &[
                "my", "our", "local", "sub", "if", "elsif", "else", "unless", "while", "until",
                "for", "foreach", "do", "last", "next", "redo", "return", "use", "no", "require",
                "package", "BEGIN", "END", "and", "or", "not", "eq", "ne", "lt", "gt", "le", "ge",
                "cmp", "print", "say",
            ],
            constants: &["undef", "__FILE__", "__LINE__", "__PACKAGE__"],
            sigils: "$@%",
            capital_types: false,
            ..BASE
        },
        L::ObjectiveC => Syntax {
            keywords: &[
                "@interface",
                "@implementation",
                "@end",
                "@property",
                "@synthesize",
                "@protocol",
                "@class",
                "@selector",
                "@autoreleasepool",
                "@try",
                "@catch",
                "@finally",
                "@import",
                "auto",
                "break",
                "case",
                "const",
                "continue",
                "default",
                "do",
                "else",
                "enum",
                "extern",
                "for",
                "goto",
                "if",
                "inline",
                "register",
                "return",
                "sizeof",
                "static",
                "struct",
                "switch",
                "typedef",
                "union",
                "volatile",
                "while",
                "nonatomic",
                "strong",
                "weak",
                "copy",
                "readonly",
                "assign",
            ],
            types: &[
                "void",
                "int",
                "long",
                "short",
                "char",
                "float",
                "double",
                "BOOL",
                "id",
                "instancetype",
                "NSInteger",
                "NSUInteger",
                "CGFloat",
                "SEL",
            ],
            constants: &[
                "YES", "NO", "nil", "Nil", "NULL", "self", "super", "true", "false",
            ],
            ..BASE
        },
        L::OCaml => Syntax {
            line_comments: &[],
            block_comment: Some(("(*", "*)")),
            quotes: "\"",
            keywords: &[
                "and",
                "as",
                "assert",
                "begin",
                "class",
                "constraint",
                "do",
                "done",
                "downto",
                "else",
                "end",
                "exception",
                "external",
                "for",
                "fun",
                "function",
                "functor",
                "if",
                "in",
                "include",
                "inherit",
                "initializer",
                "lazy",
                "let",
                "match",
                "method",
                "module",
                "mutable",
                "new",
                "nonrec",
                "object",
                "of",
                "open",
                "private",
                "rec",
                "sig",
                "struct",
                "then",
                "to",
                "try",
                "type",
                "val",
                "virtual",
                "when",
                "while",
                "with",
            ],
            types: &[
                "int", "float", "bool", "char", "string", "unit", "list", "array", "option", "ref",
            ],
            constants: &["true", "false", "None", "Some"],
            ..BASE
        },
        L::FSharp => Syntax {
            block_comment: Some(("(*", "*)")),
            long_strings: &[("\"\"\"", "\"\"\"")],
            quotes: "\"",
            keywords: &[
                "abstract",
                "and",
                "as",
                "assert",
                "base",
                "begin",
                "class",
                "default",
                "delegate",
                "do",
                "done",
                "downcast",
                "downto",
                "elif",
                "else",
                "end",
                "exception",
                "extern",
                "for",
                "fun",
                "function",
                "global",
                "if",
                "in",
                "inherit",
                "inline",
                "interface",
                "internal",
                "lazy",
                "let",
                "match",
                "member",
                "module",
                "mutable",
                "namespace",
                "new",
                "of",
                "open",
                "override",
                "private",
                "public",
                "rec",
                "return",
                "static",
                "struct",
                "then",
                "to",
                "try",
                "type",
                "upcast",
                "use",
                "val",
                "void",
                "when",
                "while",
                "with",
                "yield",
                "async",
                "task",
            ],
            types: &[
                "int", "float", "bool", "char", "string", "unit", "list", "array", "option", "seq",
                "decimal", "byte",
            ],
            constants: &["true", "false", "null", "None", "Some"],
            ..BASE
        },
        L::Clojure => Syntax {
            line_comments: &[";"],
            block_comment: None,
            quotes: "\"",
            keywords: &[
                "def",
                "defn",
                "defn-",
                "defmacro",
                "defmulti",
                "defmethod",
                "defprotocol",
                "defrecord",
                "deftype",
                "fn",
                "let",
                "letfn",
                "if",
                "if-not",
                "when",
                "when-not",
                "cond",
                "case",
                "do",
                "loop",
                "recur",
                "ns",
                "require",
                "import",
                "try",
                "catch",
                "finally",
                "throw",
                "and",
                "or",
                "not",
            ],
            constants: &["true", "false", "nil"],
            dashes: true,
            capital_types: false,
            sigils: ":",
            operators: false,
            ..BASE
        },
        L::Lisp => Syntax {
            line_comments: &[";"],
            block_comment: Some(("#|", "|#")),
            quotes: "\"",
            keywords: &[
                "defun",
                "defmacro",
                "defvar",
                "defparameter",
                "defconstant",
                "define",
                "define-syntax",
                "lambda",
                "let",
                "let*",
                "letrec",
                "if",
                "cond",
                "case",
                "when",
                "unless",
                "and",
                "or",
                "not",
                "progn",
                "begin",
                "loop",
                "do",
                "setq",
                "setf",
                "quote",
                "require",
                "provide",
            ],
            constants: &["t", "nil", "#t", "#f"],
            dashes: true,
            capital_types: false,
            operators: false,
            ..BASE
        },
        L::Nim => Syntax {
            line_comments: HASH,
            block_comment: Some(("#[", "]#")),
            long_strings: &[("\"\"\"", "\"\"\"")],
            keywords: &[
                "addr",
                "and",
                "as",
                "asm",
                "bind",
                "block",
                "break",
                "case",
                "cast",
                "concept",
                "const",
                "continue",
                "converter",
                "defer",
                "discard",
                "distinct",
                "div",
                "do",
                "elif",
                "else",
                "end",
                "enum",
                "except",
                "export",
                "finally",
                "for",
                "from",
                "func",
                "if",
                "import",
                "in",
                "include",
                "interface",
                "is",
                "isnot",
                "iterator",
                "let",
                "macro",
                "method",
                "mixin",
                "mod",
                "nil",
                "not",
                "notin",
                "object",
                "of",
                "or",
                "out",
                "proc",
                "ptr",
                "raise",
                "ref",
                "return",
                "shl",
                "shr",
                "static",
                "template",
                "try",
                "tuple",
                "type",
                "using",
                "var",
                "when",
                "while",
                "xor",
                "yield",
            ],
            types: &[
                "int", "int8", "int16", "int32", "int64", "uint", "uint8", "float", "float32",
                "float64", "bool", "char", "string", "seq", "array",
            ],
            constants: &["true", "false", "nil", "result"],
            ..BASE
        },
        L::Crystal => Syntax {
            line_comments: HASH,
            block_comment: None,
            keywords: &[
                "abstract",
                "alias",
                "annotation",
                "as",
                "begin",
                "break",
                "case",
                "class",
                "def",
                "do",
                "else",
                "elsif",
                "end",
                "ensure",
                "enum",
                "extend",
                "for",
                "fun",
                "if",
                "in",
                "include",
                "lib",
                "macro",
                "module",
                "next",
                "of",
                "out",
                "private",
                "protected",
                "require",
                "rescue",
                "return",
                "select",
                "struct",
                "super",
                "then",
                "type",
                "typeof",
                "uninitialized",
                "union",
                "unless",
                "until",
                "when",
                "while",
                "with",
                "yield",
            ],
            constants: &["true", "false", "nil", "self"],
            sigils: "@:",
            ..BASE
        },
        L::Fortran => Syntax {
            line_comments: &["!"],
            block_comment: None,
            keywords: &[
                "program",
                "end",
                "module",
                "use",
                "implicit",
                "none",
                "contains",
                "subroutine",
                "function",
                "call",
                "return",
                "if",
                "then",
                "else",
                "elseif",
                "endif",
                "do",
                "enddo",
                "while",
                "select",
                "case",
                "default",
                "stop",
                "print",
                "write",
                "read",
                "open",
                "close",
                "allocate",
                "deallocate",
                "intent",
                "in",
                "out",
                "inout",
                "parameter",
                "dimension",
                "allocatable",
                "type",
                "interface",
            ],
            types: &[
                "integer",
                "real",
                "double",
                "precision",
                "complex",
                "logical",
                "character",
            ],
            constants: &[".true.", ".false."],
            ignore_case: true,
            capital_types: false,
            ..BASE
        },
        L::Pascal => Syntax {
            block_comment: Some(("{", "}")),
            quotes: "'",
            keywords: &[
                "and",
                "array",
                "as",
                "begin",
                "case",
                "class",
                "const",
                "constructor",
                "destructor",
                "div",
                "do",
                "downto",
                "else",
                "end",
                "except",
                "exports",
                "file",
                "finally",
                "for",
                "function",
                "goto",
                "if",
                "implementation",
                "in",
                "inherited",
                "initialization",
                "interface",
                "is",
                "label",
                "mod",
                "nil",
                "not",
                "object",
                "of",
                "or",
                "packed",
                "procedure",
                "program",
                "property",
                "raise",
                "record",
                "repeat",
                "set",
                "shl",
                "shr",
                "then",
                "to",
                "try",
                "type",
                "unit",
                "until",
                "uses",
                "var",
                "while",
                "with",
                "xor",
            ],
            types: &[
                "integer", "cardinal", "byte", "word", "longint", "int64", "real", "double",
                "single", "boolean", "char", "string",
            ],
            constants: &["true", "false", "nil", "self"],
            ignore_case: true,
            ..BASE
        },
        L::Ada => Syntax {
            line_comments: &["--"],
            block_comment: None,
            quotes: "\"",
            keywords: &[
                "abort",
                "abs",
                "abstract",
                "accept",
                "access",
                "aliased",
                "all",
                "and",
                "array",
                "at",
                "begin",
                "body",
                "case",
                "constant",
                "declare",
                "delay",
                "delta",
                "digits",
                "do",
                "else",
                "elsif",
                "end",
                "entry",
                "exception",
                "exit",
                "for",
                "function",
                "generic",
                "goto",
                "if",
                "in",
                "interface",
                "is",
                "limited",
                "loop",
                "mod",
                "new",
                "not",
                "null",
                "of",
                "or",
                "others",
                "out",
                "overriding",
                "package",
                "pragma",
                "private",
                "procedure",
                "protected",
                "raise",
                "range",
                "record",
                "rem",
                "renames",
                "requeue",
                "return",
                "reverse",
                "select",
                "separate",
                "some",
                "subtype",
                "synchronized",
                "tagged",
                "task",
                "terminate",
                "then",
                "type",
                "until",
                "use",
                "when",
                "while",
                "with",
                "xor",
            ],
            types: &[
                "integer",
                "natural",
                "positive",
                "float",
                "boolean",
                "character",
                "string",
                "duration",
            ],
            constants: &["true", "false"],
            ignore_case: true,
            ..BASE
        },
        L::Cobol => Syntax {
            line_comments: &["*>"],
            block_comment: None,
            keywords: &[
                "identification",
                "division",
                "program-id",
                "environment",
                "data",
                "working-storage",
                "section",
                "procedure",
                "perform",
                "until",
                "varying",
                "display",
                "accept",
                "move",
                "to",
                "compute",
                "add",
                "subtract",
                "multiply",
                "divide",
                "giving",
                "if",
                "else",
                "end-if",
                "evaluate",
                "when",
                "end-evaluate",
                "stop",
                "run",
                "pic",
                "picture",
                "value",
                "copy",
                "call",
                "using",
                "goback",
            ],
            constants: &["zero", "zeros", "space", "spaces"],
            ignore_case: true,
            capital_types: false,
            dashes: true,
            ..BASE
        },
        L::Assembly => Syntax {
            line_comments: &[";", "#"],
            block_comment: None,
            keywords: &[
                "mov", "movl", "movq", "lea", "push", "pop", "call", "ret", "jmp", "je", "jne",
                "jz", "jnz", "jg", "jl", "jge", "jle", "ja", "jb", "cmp", "test", "add", "sub",
                "mul", "imul", "div", "idiv", "inc", "dec", "and", "or", "xor", "not", "shl",
                "shr", "sal", "sar", "nop", "int", "syscall", "section", "global", "extern", "db",
                "dw", "dd", "dq", "resb", "resq", "equ",
            ],
            types: &[
                "rax", "rbx", "rcx", "rdx", "rsi", "rdi", "rbp", "rsp", "r8", "r9", "r10", "r11",
                "r12", "r13", "r14", "r15", "eax", "ebx", "ecx", "edx", "esi", "edi", "ebp", "esp",
                "ax", "bx", "cx", "dx", "al", "bl", "cl", "dl", "x0", "x1", "x2", "x3", "sp", "lr",
                "pc",
            ],
            ignore_case: true,
            capital_types: false,
            ..BASE
        },
        L::GdScript => Syntax {
            line_comments: HASH,
            block_comment: None,
            long_strings: &[("\"\"\"", "\"\"\"")],
            keywords: &[
                "and",
                "as",
                "assert",
                "await",
                "break",
                "breakpoint",
                "class",
                "class_name",
                "const",
                "continue",
                "elif",
                "else",
                "enum",
                "extends",
                "for",
                "func",
                "if",
                "in",
                "is",
                "match",
                "not",
                "or",
                "pass",
                "preload",
                "return",
                "self",
                "signal",
                "static",
                "super",
                "var",
                "void",
                "while",
                "yield",
            ],
            types: &[
                "int",
                "float",
                "bool",
                "String",
                "Vector2",
                "Vector2i",
                "Vector3",
                "Vector3i",
                "Vector4",
                "Color",
                "Rect2",
                "Transform2D",
                "Transform3D",
                "Basis",
                "Quaternion",
                "Array",
                "Dictionary",
                "NodePath",
                "StringName",
                "Callable",
                "Signal",
                "PackedScene",
                "Node",
                "Node2D",
                "Node3D",
            ],
            constants: &["true", "false", "null", "PI", "TAU", "INF", "NAN", "self"],
            decorators: true,
            sigils: "$",
            ..BASE
        },
        L::Glsl => Syntax {
            keywords: &[
                "attribute",
                "const",
                "uniform",
                "varying",
                "buffer",
                "shared",
                "layout",
                "centroid",
                "flat",
                "smooth",
                "noperspective",
                "patch",
                "sample",
                "break",
                "continue",
                "do",
                "for",
                "while",
                "switch",
                "case",
                "default",
                "if",
                "else",
                "in",
                "out",
                "inout",
                "return",
                "discard",
                "struct",
                "precision",
                "highp",
                "mediump",
                "lowp",
                "invariant",
                "shader_type",
                "render_mode",
            ],
            types: &[
                "void",
                "bool",
                "int",
                "uint",
                "float",
                "double",
                "vec2",
                "vec3",
                "vec4",
                "ivec2",
                "ivec3",
                "ivec4",
                "uvec2",
                "uvec3",
                "uvec4",
                "bvec2",
                "bvec3",
                "bvec4",
                "mat2",
                "mat3",
                "mat4",
                "sampler2D",
                "sampler3D",
                "samplerCube",
                "texture2D",
            ],
            constants: &["true", "false"],
            ..BASE
        },
        L::Hlsl => Syntax {
            keywords: &[
                "break",
                "cbuffer",
                "const",
                "continue",
                "discard",
                "do",
                "else",
                "for",
                "if",
                "in",
                "inline",
                "inout",
                "out",
                "register",
                "return",
                "static",
                "struct",
                "switch",
                "tbuffer",
                "typedef",
                "uniform",
                "while",
                "groupshared",
                "numthreads",
                "SV_Position",
                "SV_Target",
                "SV_DispatchThreadID",
            ],
            types: &[
                "void",
                "bool",
                "int",
                "uint",
                "half",
                "float",
                "double",
                "float2",
                "float3",
                "float4",
                "float2x2",
                "float3x3",
                "float4x4",
                "int2",
                "int3",
                "int4",
                "uint2",
                "uint3",
                "uint4",
                "Texture2D",
                "Texture3D",
                "TextureCube",
                "SamplerState",
                "RWTexture2D",
                "StructuredBuffer",
                "RWStructuredBuffer",
            ],
            constants: &["true", "false"],
            ..BASE
        },
        L::Wgsl => Syntax {
            keywords: &[
                "alias",
                "break",
                "case",
                "const",
                "const_assert",
                "continue",
                "continuing",
                "default",
                "diagnostic",
                "discard",
                "else",
                "enable",
                "fn",
                "for",
                "if",
                "let",
                "loop",
                "override",
                "requires",
                "return",
                "struct",
                "switch",
                "var",
                "while",
            ],
            types: &[
                "bool",
                "i32",
                "u32",
                "f32",
                "f16",
                "vec2",
                "vec3",
                "vec4",
                "vec2f",
                "vec3f",
                "vec4f",
                "vec2i",
                "vec3i",
                "vec4i",
                "vec2u",
                "vec3u",
                "vec4u",
                "mat2x2",
                "mat3x3",
                "mat4x4",
                "mat4x4f",
                "array",
                "atomic",
                "ptr",
                "sampler",
                "texture_2d",
                "texture_3d",
                "texture_cube",
                "texture_storage_2d",
            ],
            constants: &["true", "false"],
            decorators: true,
            ..BASE
        },
        L::Solidity => Syntax {
            keywords: &[
                "abstract",
                "anonymous",
                "as",
                "assembly",
                "break",
                "catch",
                "constant",
                "constructor",
                "continue",
                "contract",
                "delete",
                "do",
                "else",
                "emit",
                "enum",
                "event",
                "external",
                "fallback",
                "for",
                "function",
                "if",
                "immutable",
                "import",
                "indexed",
                "interface",
                "internal",
                "is",
                "library",
                "mapping",
                "memory",
                "modifier",
                "new",
                "override",
                "payable",
                "pragma",
                "private",
                "public",
                "pure",
                "receive",
                "return",
                "returns",
                "revert",
                "require",
                "storage",
                "struct",
                "try",
                "type",
                "unchecked",
                "using",
                "view",
                "virtual",
                "while",
            ],
            types: &[
                "address", "bool", "string", "bytes", "bytes32", "int", "uint", "int256",
                "uint256", "uint8", "uint128",
            ],
            constants: &["true", "false", "this", "msg", "block", "tx"],
            ..BASE
        },
        L::Groovy => Syntax {
            long_strings: &[("\"\"\"", "\"\"\""), ("'''", "'''")],
            keywords: &[
                "abstract",
                "as",
                "assert",
                "break",
                "case",
                "catch",
                "class",
                "const",
                "continue",
                "def",
                "default",
                "do",
                "else",
                "enum",
                "extends",
                "final",
                "finally",
                "for",
                "goto",
                "if",
                "implements",
                "import",
                "in",
                "instanceof",
                "interface",
                "new",
                "package",
                "private",
                "protected",
                "public",
                "return",
                "static",
                "super",
                "switch",
                "throw",
                "throws",
                "trait",
                "try",
                "var",
                "void",
                "while",
            ],
            constants: &["true", "false", "null", "this"],
            decorators: true,
            ..BASE
        },
        L::PowerShell => Syntax {
            line_comments: HASH,
            block_comment: Some(("<#", "#>")),
            keywords: &[
                "begin",
                "break",
                "catch",
                "class",
                "continue",
                "data",
                "do",
                "dynamicparam",
                "else",
                "elseif",
                "end",
                "exit",
                "filter",
                "finally",
                "for",
                "foreach",
                "from",
                "function",
                "if",
                "in",
                "param",
                "process",
                "return",
                "switch",
                "throw",
                "trap",
                "try",
                "until",
                "using",
                "var",
                "while",
                "workflow",
            ],
            constants: &["$true", "$false", "$null"],
            ignore_case: true,
            sigils: "$",
            dashes: true,
            ..BASE
        },
        L::Batch => Syntax {
            line_comments: &["::"],
            block_comment: None,
            quotes: "\"",
            keywords: &[
                "rem",
                "echo",
                "set",
                "if",
                "else",
                "goto",
                "call",
                "exit",
                "for",
                "in",
                "do",
                "not",
                "exist",
                "defined",
                "errorlevel",
                "setlocal",
                "endlocal",
                "shift",
                "pause",
                "cls",
                "start",
                "cd",
                "pushd",
                "popd",
            ],
            ignore_case: true,
            capital_types: false,
            sigils: "%",
            ..BASE
        },
        L::Dockerfile => Syntax {
            line_comments: HASH,
            block_comment: None,
            keywords: &[
                "from",
                "as",
                "run",
                "cmd",
                "label",
                "maintainer",
                "expose",
                "env",
                "add",
                "copy",
                "entrypoint",
                "volume",
                "user",
                "workdir",
                "arg",
                "onbuild",
                "stopsignal",
                "healthcheck",
                "shell",
            ],
            capital_types: false,
            ignore_case: true,
            sigils: "$",
            ..BASE
        },
        L::Makefile => Syntax {
            line_comments: HASH,
            block_comment: None,
            keywords: &[
                "ifeq", "ifneq", "ifdef", "ifndef", "else", "endif", "include", "define", "endef",
                "export", "override",
            ],
            capital_types: false,
            sigils: "$",
            shell: true,
            ..BASE
        },
        L::CMake => Syntax {
            line_comments: HASH,
            block_comment: None,
            quotes: "\"",
            keywords: &[
                "if",
                "elseif",
                "else",
                "endif",
                "foreach",
                "endforeach",
                "while",
                "endwhile",
                "function",
                "endfunction",
                "macro",
                "endmacro",
                "return",
                "set",
                "unset",
                "option",
                "project",
                "cmake_minimum_required",
                "add_executable",
                "add_library",
                "target_link_libraries",
                "target_include_directories",
                "find_package",
                "include",
                "message",
                "install",
            ],
            constants: &[
                "ON",
                "OFF",
                "TRUE",
                "FALSE",
                "PUBLIC",
                "PRIVATE",
                "INTERFACE",
                "REQUIRED",
            ],
            ignore_case: true,
            capital_types: false,
            ..BASE
        },
        L::Nix => Syntax {
            line_comments: HASH,
            quotes: "\"",
            long_strings: &[("''", "''")],
            keywords: &[
                "assert", "else", "if", "in", "inherit", "let", "or", "rec", "then", "with",
                "import",
            ],
            constants: &["true", "false", "null"],
            dashes: true,
            key: Some('='),
            capital_types: false,
            ..BASE
        },
        L::Hcl => Syntax {
            line_comments: &["#", "//"],
            quotes: "\"",
            keywords: &[
                "resource",
                "data",
                "variable",
                "output",
                "locals",
                "module",
                "provider",
                "terraform",
                "for",
                "in",
                "if",
                "for_each",
                "count",
                "depends_on",
                "lifecycle",
                "dynamic",
            ],
            types: &[
                "string", "number", "bool", "list", "map", "set", "object", "tuple", "any",
            ],
            constants: &["true", "false", "null"],
            key: Some('='),
            capital_types: false,
            ..BASE
        },
        L::Protobuf => Syntax {
            keywords: &[
                "syntax",
                "edition",
                "package",
                "import",
                "option",
                "message",
                "enum",
                "service",
                "rpc",
                "returns",
                "stream",
                "oneof",
                "map",
                "repeated",
                "optional",
                "required",
                "reserved",
                "extend",
                "extensions",
                "to",
                "max",
                "public",
                "weak",
            ],
            types: &[
                "double", "float", "int32", "int64", "uint32", "uint64", "sint32", "sint64",
                "fixed32", "fixed64", "sfixed32", "sfixed64", "bool", "string", "bytes",
            ],
            constants: &["true", "false"],
            ..BASE
        },
        L::GraphQL => Syntax {
            line_comments: HASH,
            block_comment: None,
            long_strings: &[("\"\"\"", "\"\"\"")],
            quotes: "\"",
            keywords: &[
                "query",
                "mutation",
                "subscription",
                "fragment",
                "on",
                "type",
                "interface",
                "union",
                "enum",
                "input",
                "scalar",
                "schema",
                "extend",
                "implements",
                "directive",
                "repeatable",
            ],
            types: &["Int", "Float", "String", "Boolean", "ID"],
            constants: &["true", "false", "null"],
            decorators: true,
            sigils: "$",
            ..BASE
        },
        L::Ini => Syntax {
            line_comments: &["#", ";"],
            block_comment: None,
            capital_types: false,
            dashes: true,
            key: Some('='),
            sections: true,
            operators: false,
            ..BASE
        },
        L::Latex => Syntax {
            line_comments: &["%"],
            block_comment: None,
            quotes: "",
            capital_types: false,
            sigils: "\\",
            operators: false,
            ..BASE
        },
        L::VisualBasic => Syntax {
            line_comments: &["'"],
            block_comment: None,
            quotes: "\"",
            keywords: &[
                "addhandler",
                "alias",
                "and",
                "andalso",
                "as",
                "byref",
                "byval",
                "call",
                "case",
                "catch",
                "class",
                "const",
                "continue",
                "declare",
                "default",
                "delegate",
                "dim",
                "do",
                "each",
                "else",
                "elseif",
                "end",
                "enum",
                "erase",
                "error",
                "event",
                "exit",
                "for",
                "friend",
                "function",
                "get",
                "global",
                "goto",
                "handles",
                "if",
                "implements",
                "imports",
                "in",
                "inherits",
                "interface",
                "is",
                "isnot",
                "let",
                "lib",
                "like",
                "loop",
                "me",
                "mod",
                "module",
                "mustinherit",
                "mustoverride",
                "mybase",
                "namespace",
                "new",
                "next",
                "not",
                "nothing",
                "of",
                "on",
                "option",
                "optional",
                "or",
                "orelse",
                "overloads",
                "overridable",
                "overrides",
                "paramarray",
                "partial",
                "private",
                "property",
                "protected",
                "public",
                "raiseevent",
                "readonly",
                "redim",
                "removehandler",
                "resume",
                "return",
                "select",
                "set",
                "shadows",
                "shared",
                "static",
                "step",
                "stop",
                "structure",
                "sub",
                "synclock",
                "then",
                "throw",
                "to",
                "try",
                "typeof",
                "until",
                "using",
                "when",
                "while",
                "with",
                "withevents",
                "writeonly",
                "xor",
            ],
            types: &[
                "integer", "long", "short", "byte", "single", "double", "decimal", "boolean",
                "char", "string", "object", "date",
            ],
            constants: &["true", "false", "nothing"],
            ignore_case: true,
            ..BASE
        },
        L::Elm => Syntax {
            line_comments: &["--"],
            block_comment: Some(("{-", "-}")),
            long_strings: &[("\"\"\"", "\"\"\"")],
            quotes: "\"",
            keywords: &[
                "as", "case", "else", "exposing", "if", "import", "in", "infix", "let", "module",
                "of", "port", "then", "type", "alias",
            ],
            constants: &["True", "False", "Nothing", "Just", "Ok", "Err"],
            ..BASE
        },
        L::Gleam => Syntax {
            block_comment: None,
            quotes: "\"",
            keywords: &[
                "as", "assert", "case", "const", "fn", "if", "import", "let", "opaque", "panic",
                "pub", "todo", "type", "use", "echo",
            ],
            constants: &["True", "False", "Nil", "Ok", "Error"],
            ..BASE
        },
        L::Odin => Syntax {
            long_strings: &[("`", "`")],
            keywords: &[
                "asm",
                "auto_cast",
                "bit_set",
                "break",
                "case",
                "cast",
                "context",
                "continue",
                "defer",
                "distinct",
                "do",
                "dynamic",
                "else",
                "enum",
                "fallthrough",
                "for",
                "foreign",
                "if",
                "import",
                "in",
                "map",
                "matrix",
                "not_in",
                "or_else",
                "or_return",
                "package",
                "proc",
                "return",
                "struct",
                "switch",
                "transmute",
                "typeid",
                "union",
                "using",
                "when",
                "where",
            ],
            types: &[
                "int", "i8", "i16", "i32", "i64", "uint", "u8", "u16", "u32", "u64", "f32", "f64",
                "bool", "rune", "string", "cstring", "rawptr", "any",
            ],
            constants: &["true", "false", "nil"],
            decorators: true,
            ..BASE
        },
        L::Vhdl => Syntax {
            line_comments: &["--"],
            block_comment: None,
            quotes: "\"",
            keywords: &[
                "abs",
                "access",
                "after",
                "alias",
                "all",
                "and",
                "architecture",
                "array",
                "assert",
                "attribute",
                "begin",
                "block",
                "body",
                "buffer",
                "bus",
                "case",
                "component",
                "configuration",
                "constant",
                "downto",
                "else",
                "elsif",
                "end",
                "entity",
                "exit",
                "file",
                "for",
                "function",
                "generate",
                "generic",
                "if",
                "in",
                "inout",
                "is",
                "library",
                "loop",
                "map",
                "mod",
                "nand",
                "next",
                "nor",
                "not",
                "null",
                "of",
                "on",
                "open",
                "or",
                "others",
                "out",
                "package",
                "port",
                "procedure",
                "process",
                "range",
                "record",
                "register",
                "rem",
                "report",
                "return",
                "select",
                "severity",
                "signal",
                "subtype",
                "then",
                "to",
                "type",
                "units",
                "until",
                "use",
                "variable",
                "wait",
                "when",
                "while",
                "with",
                "xor",
            ],
            types: &[
                "std_logic",
                "std_logic_vector",
                "integer",
                "natural",
                "positive",
                "boolean",
                "bit",
                "bit_vector",
                "signed",
                "unsigned",
            ],
            constants: &["true", "false"],
            ignore_case: true,
            ..BASE
        },
        L::Verilog => Syntax {
            quotes: "\"",
            keywords: &[
                "always",
                "always_comb",
                "always_ff",
                "assign",
                "begin",
                "case",
                "casez",
                "default",
                "else",
                "end",
                "endcase",
                "endfunction",
                "endmodule",
                "endtask",
                "for",
                "function",
                "if",
                "initial",
                "input",
                "inout",
                "localparam",
                "module",
                "negedge",
                "output",
                "parameter",
                "posedge",
                "reg",
                "task",
                "wire",
                "logic",
                "integer",
                "genvar",
                "generate",
                "endgenerate",
                "typedef",
                "enum",
                "struct",
                "packed",
                "interface",
                "endinterface",
            ],
            ..BASE
        },
        L::Prisma => Syntax {
            block_comment: None,
            quotes: "\"",
            keywords: &["model", "enum", "datasource", "generator", "type", "view"],
            types: &[
                "String", "Int", "BigInt", "Float", "Decimal", "Boolean", "DateTime", "Json",
                "Bytes",
            ],
            constants: &["true", "false", "null"],
            decorators: true,
            ..BASE
        },
        L::Haxe => Syntax {
            keywords: &[
                "abstract",
                "break",
                "case",
                "cast",
                "catch",
                "class",
                "continue",
                "default",
                "do",
                "dynamic",
                "else",
                "enum",
                "extends",
                "extern",
                "final",
                "for",
                "function",
                "if",
                "implements",
                "import",
                "in",
                "inline",
                "interface",
                "macro",
                "new",
                "override",
                "package",
                "private",
                "public",
                "return",
                "static",
                "switch",
                "throw",
                "try",
                "typedef",
                "untyped",
                "using",
                "var",
                "while",
            ],
            types: &[
                "Int", "Float", "Bool", "String", "Void", "Dynamic", "Array", "Map",
            ],
            constants: &["true", "false", "null", "this", "super"],
            decorators: true,
            ..BASE
        },
        L::VimScript => Syntax {
            line_comments: &["\""],
            block_comment: None,
            quotes: "'",
            keywords: &[
                "if",
                "else",
                "elseif",
                "endif",
                "for",
                "endfor",
                "while",
                "endwhile",
                "function",
                "endfunction",
                "return",
                "let",
                "unlet",
                "call",
                "execute",
                "set",
                "autocmd",
                "augroup",
                "command",
                "map",
                "nnoremap",
                "inoremap",
                "vnoremap",
                "noremap",
            ],
            capital_types: false,
            ..BASE
        },
        L::Mojo => Syntax {
            line_comments: HASH,
            block_comment: None,
            long_strings: &[("\"\"\"", "\"\"\""), ("'''", "'''")],
            keywords: &[
                "and", "as", "assert", "async", "await", "break", "class", "continue", "def",
                "del", "elif", "else", "except", "finally", "fn", "for", "from", "if", "import",
                "in", "inout", "borrowed", "owned", "is", "lambda", "let", "not", "or", "pass",
                "raise", "return", "struct", "trait", "try", "var", "while", "with", "yield",
            ],
            types: &[
                "Int", "Int8", "Int32", "Int64", "UInt8", "Float32", "Float64", "Bool", "String",
                "SIMD",
            ],
            constants: &["True", "False", "None", "self"],
            decorators: true,
            ..BASE
        },
        L::Html | L::Markdown | L::Http | L::PlainText | L::Xml | L::Vue | L::Svelte | L::Astro => {
            return None;
        }
    })
}

/// The length, in bytes, from which a line is a long line (a minified
/// file): it is shown without colours, and only its part in view is laid out.
pub const LONG_LINE: usize = 64 * 1024;

/// The pieces of a line, and what it leaves open for the next one.
pub fn spans(text: &str, language: Language, state: State) -> (Vec<Span>, State) {
    // A long line is not coloured: what comes after keeps the colours it
    // had before it.
    if text.len() > LONG_LINE {
        return (Vec::new(), state);
    }
    let c: Vec<char> = text.chars().collect();
    match language {
        Language::Markdown => return markdown(&c, state),
        Language::Html | Language::Xml | Language::Vue | Language::Svelte | Language::Astro => {
            return html(&c, state);
        }
        Language::Http => return http(&c, state),
        _ => {}
    }
    let Some(syntax) = syntax(language) else {
        return (Vec::new(), State::NORMAL);
    };
    let mut lexer = Lexer {
        c,
        out: Vec::new(),
        s: syntax,
        interp: interp(language),
        depth: state.depth,
        after_def: false,
        after_declare: false,
        params: None,
        params_next: false,
        prev: None,
        command: true,
    };
    let mode = lexer.run(state.mode);
    let depth = lexer.depth;
    (lexer.out, State { mode, depth })
}

struct Lexer {
    c: Vec<char>,
    out: Vec<Span>,
    s: Syntax,
    interp: Interp,
    /// The brackets open.
    depth: u16,
    /// The last keyword defined a function: the next name is its name.
    after_def: bool,
    /// The last keyword declared a variable.
    after_declare: bool,
    /// Inside the parameters of a function defined: the depth of its `(`.
    params: Option<u16>,
    /// The next `(` opens parameters.
    params_next: bool,
    /// The last character that is not a space nor part of a name.
    prev: Option<char>,
    /// The shell: the next word is a command.
    command: bool,
}

impl Lexer {
    fn push(&mut self, start: usize, end: usize, kind: Kind) {
        push(&mut self.out, start, end, kind);
    }

    /// Reads the line; gives what it leaves open.
    fn run(&mut self, mode: Mode) -> Mode {
        let n = self.c.len();
        let mut i = 0;
        // What the line before left open.
        match mode {
            Mode::Comment(close, doc) => match find(&self.c, 0, close) {
                Some(end) => {
                    self.comment(0, end, doc);
                    i = end;
                }
                None => {
                    self.comment(0, n, doc);
                    return mode;
                }
            },
            Mode::Text(close, doc) => match find(&self.c, 0, close) {
                Some(end) => {
                    self.string(0, end, close, doc, "");
                    i = end;
                }
                None => {
                    self.string(0, n, close, doc, "");
                    return mode;
                }
            },
            Mode::Normal | Mode::Fence(_) => {}
        }
        if self.s.sections {
            let first = self.c.iter().position(|ch| !ch.is_whitespace());
            if let Some(f) = first
                && self.c[f] == '['
            {
                let end = self
                    .c
                    .iter()
                    .rposition(|&ch| ch == ']')
                    .map_or(n, |e| e + 1);
                self.push(f, end, Kind::Type);
                i = i.max(end);
            }
        }
        while i < n {
            let ch = self.c[i];
            if ch.is_whitespace() {
                i += 1;
                continue;
            }
            let at_start = self.c[..i].iter().all(|x| x.is_whitespace());
            // Block comments first: `--[[` in Lua, `#=` in Julia start
            // like line comments.
            if let Some((open, close)) = self.s.block_comment
                && starts(&self.c, i, open)
            {
                let len = open.chars().count();
                let doc = open == "/*"
                    && self.c.get(i + 2) == Some(&'*')
                    && self.c.get(i + 3) != Some(&'/');
                match find(&self.c, i + len, close) {
                    Some(end) => {
                        self.comment(i, end, doc);
                        i = end;
                        continue;
                    }
                    None => {
                        self.comment(i, n, doc);
                        return Mode::Comment(close, doc);
                    }
                }
            }
            if let Some(p) = self.s.line_comments.iter().find(|p| starts(&self.c, i, p)) {
                let len = p.chars().count();
                let next = self.c.get(i + len).copied();
                let last = p.chars().last();
                let doc = (next == last && self.c.get(i + len + 1).copied() != last)
                    || (*p == "//" && next == Some('!'));
                self.comment(i, n, doc);
                break;
            }
            if let Some(&(open, close)) = self
                .s
                .long_strings
                .iter()
                .find(|(o, _)| starts(&self.c, i, o))
            {
                let len = open.chars().count();
                // A string alone at the start of a line, in Python: a docstring.
                let doc = at_start
                    && open.len() == 3
                    && self.s.decorators
                    && self.s.line_comments == HASH;
                let prefix = self.prefix(i);
                match find(&self.c, i + len, close) {
                    Some(end) => {
                        self.string(i, end, close, doc, prefix);
                        i = end;
                        self.prev = Some('"');
                        continue;
                    }
                    None => {
                        self.string(i, n, close, doc, prefix);
                        return Mode::Text(close, doc);
                    }
                }
            }
            if self.s.quotes.contains(ch) {
                // `'a` in Rust is a lifetime.
                if self.s.lifetimes
                    && ch == '\''
                    && self.c.get(i + 1).is_some_and(|&x| is_ident(x))
                    && self.c.get(i + 2) != Some(&'\'')
                {
                    let end = ident_end(&self.c, i + 1, false);
                    self.push(i, end, Kind::Lifetime);
                    i = end;
                    continue;
                }
                let mut j = i + 1;
                let mut closed = false;
                while j < n {
                    if self.c[j] == '\\' {
                        j += 2;
                        continue;
                    }
                    j += 1;
                    if self.c[j - 1] == ch {
                        closed = true;
                        break;
                    }
                }
                let j = j.min(n);
                let close = if ch == '"' { "\"" } else { "'" };
                if self.s.key.is_some_and(|k| key_after(&self.c, j, k)) {
                    self.push(i, j, Kind::Key);
                } else {
                    let prefix = self.prefix(i);
                    self.string(i, j, close, false, prefix);
                }
                self.prev = Some('"');
                if !closed && self.s.strings_span_lines {
                    return Mode::Text(close, false);
                }
                i = j;
                continue;
            }
            if ch.is_ascii_digit()
                || (ch == '.' && self.c.get(i + 1).is_some_and(char::is_ascii_digit))
            {
                let end = self.number(i);
                self.push(i, end, Kind::Number);
                self.prev = Some('0');
                i = end;
                continue;
            }
            if self.s.css
                && let Some(end) = self.css(i)
            {
                i = end;
                continue;
            }
            if self.s.sigils.contains(ch)
                && self.c.get(i + 1).is_some_and(|&x| is_ident(x) || x == '{')
            {
                let end = if self.c[i + 1] == '{' {
                    find(&self.c, i + 2, "}").unwrap_or(n)
                } else {
                    ident_end(&self.c, i + 1, false)
                };
                self.push(i, end, Kind::Variable);
                self.prev = Some('a');
                self.command = false;
                i = end;
                continue;
            }
            if self.s.decorators && ch == '@' && self.c.get(i + 1).is_some_and(|&x| is_ident(x)) {
                let mut end = ident_end(&self.c, i + 1, false);
                while end + 1 < n && self.c[end] == '.' && is_ident(self.c[end + 1]) {
                    end = ident_end(&self.c, end + 1, false);
                }
                self.push(i, end, Kind::Attribute);
                i = end;
                continue;
            }
            if self.s.rust_macros && ch == '#' && matches!(self.c.get(i + 1), Some('[') | Some('!'))
            {
                let end = self.c[i..]
                    .iter()
                    .position(|&x| x == ']')
                    .map_or(n, |p| i + p + 1);
                self.push(i, end, Kind::Attribute);
                i = end;
                continue;
            }
            if self.s.shell
                && ch == '-'
                && self.c[..i].last().is_none_or(|x| x.is_whitespace())
                && self
                    .c
                    .get(i + 1)
                    .is_some_and(|&x| x == '-' || x.is_alphabetic())
            {
                let end = ident_end(&self.c, i + 1, true);
                self.push(i, end, Kind::Attribute);
                i = end;
                continue;
            }
            if is_ident_start(ch)
                || (ch == '#' && self.s.keywords.iter().any(|k| k.starts_with('#')))
            {
                i = self.word(i);
                continue;
            }
            i = self.symbol(i);
        }
        Mode::Normal
    }

    /// The letters right before a quote: `f`, `r`, `b`, `$`.
    fn prefix(&self, i: usize) -> &'static str {
        let before = self.c[..i]
            .iter()
            .rev()
            .take_while(|x| x.is_alphabetic() || **x == '$')
            .count();
        match before {
            0 => "",
            _ => {
                let p: String = self.c[i - before..i].iter().collect();
                if p.contains(['f', 'F']) {
                    "f"
                } else if p.contains('$') {
                    "$"
                } else if p.contains(['r', 'R']) {
                    "r"
                } else {
                    ""
                }
            }
        }
    }

    fn number(&self, i: usize) -> usize {
        let n = self.c.len();
        let mut j = i + 1;
        while j < n {
            let x = self.c[j];
            let exponent = matches!(x, '+' | '-')
                && matches!(self.c[j - 1], 'e' | 'E')
                && !self.c[i..j].iter().any(|d| matches!(d, 'x' | 'X'));
            if x.is_alphanumeric()
                || x == '_'
                || exponent
                || (x == '.' && self.c.get(j + 1).is_some_and(char::is_ascii_digit))
            {
                j += 1;
            } else {
                break;
            }
        }
        if self.s.css && j < n && self.c[j] == '%' {
            j += 1;
        }
        j
    }

    /// CSS: selectors, colors, variables, pseudo-classes, values.
    fn css(&mut self, i: usize) -> Option<usize> {
        let c = &self.c;
        let ch = c[i];
        if (ch == '#' || ch == '.') && c.get(i + 1).is_some_and(|&x| is_ident(x)) {
            let end = ident_end(c, i + 1, true);
            let hex = ch == '#'
                && matches!(end - i - 1, 3 | 4 | 6 | 8)
                && c[i + 1..end].iter().all(char::is_ascii_hexdigit);
            let kind = if hex { Kind::Number } else { Kind::Tag };
            self.push(i, end, kind);
            return Some(end);
        }
        if ch == '@' && c.get(i + 1).is_some_and(|&x| is_ident(x)) {
            let end = ident_end(c, i + 1, true);
            self.push(i, end, Kind::Keyword);
            return Some(end);
        }
        if ch == '-' && c.get(i + 1) == Some(&'-') {
            let end = ident_end(c, i + 2, true);
            let kind = if key_after(c, end, ':') {
                Kind::Property
            } else {
                Kind::Variable
            };
            self.push(i, end, kind);
            return Some(end);
        }
        if ch == ':' && self.depth == 0 && c.get(i + 1).is_some_and(|&x| x == ':' || is_ident(x)) {
            let from = if c[i + 1] == ':' { i + 2 } else { i + 1 };
            let end = ident_end(c, from, true);
            self.push(i, end, Kind::Attribute);
            return Some(end);
        }
        if ch == '!' && starts(c, i, "!important") {
            self.push(i, i + 10, Kind::Keyword);
            return Some(i + 10);
        }
        None
    }

    /// A name: what it is depends on what is around it.
    fn word(&mut self, i: usize) -> usize {
        let c = &self.c;
        let n = c.len();
        let s = &self.s;
        let end = ident_end(c, i + 1, s.dashes);
        let word: String = c[i..end].iter().collect();
        let is = |list: &[&str]| {
            if s.ignore_case {
                list.iter().any(|k| k.eq_ignore_ascii_case(&word))
            } else {
                list.contains(&word.as_str())
            }
        };
        let next_at = c[end..]
            .iter()
            .position(|x| !x.is_whitespace())
            .map(|p| end + p);
        let next = next_at.map(|p| c[p]);
        let after_next = next_at.and_then(|p| c.get(p + 1).copied());
        let path = next == Some(':') && after_next == Some(':');
        let capital = word.starts_with(char::is_uppercase);
        let all_caps = word.len() > 1
            && word
                .chars()
                .all(|x| x.is_uppercase() || x.is_ascii_digit() || x == '_')
            && word.chars().any(char::is_uppercase);
        let dot_before = self.prev == Some('.')
            && c[..i].last() == Some(&'.')
            && !(c.len() > 1 && i >= 2 && c[i - 2] == '.');
        let keyword = is(s.keywords);
        let mut end = end;
        let kind = if s.key.is_some_and(|k| key_after(c, end, k)) && !keyword && !s.css {
            Kind::Key
        } else if s.css {
            if key_after(c, end, ':') && self.depth > 0 {
                Kind::Property
            } else if next == Some('(') {
                Kind::Function
            } else if self.depth == 0 {
                Kind::Tag
            } else if is(s.constants) {
                Kind::Keyword
            } else {
                Kind::Constant
            }
        } else if keyword {
            if CONTROL.contains(&word.as_str()) {
                Kind::Control
            } else {
                Kind::Keyword
            }
        } else if is(BUILTINS) && !s.ignore_case {
            Kind::Builtin
        } else if is(s.constants) {
            Kind::Constant
        } else if is(s.types) {
            Kind::Type
        } else if s.rust_macros && c.get(end) == Some(&'!') && c.get(end + 1) != Some(&'=') {
            end += 1;
            Kind::Macro
        } else if self.after_def {
            Kind::FunctionDef
        } else if dot_before {
            if next == Some('(') || path {
                Kind::Method
            } else {
                Kind::Property
            }
        } else if path {
            if capital { Kind::Type } else { Kind::Namespace }
        } else if self.params == Some(self.depth.saturating_sub(1))
            && (matches!(self.prev, Some('(') | Some(',') | Some('*') | Some('&'))
                || self.after_declare)
            && (matches!(
                next,
                Some(':') | Some(',') | Some(')') | Some('=') | Some('?')
            ) || next.is_some_and(is_ident_start))
        {
            Kind::Parameter
        } else if s.shell && self.command {
            Kind::Function
        } else if next == Some('(') || (next == Some('<') && self.s.rust_macros && path) {
            if capital { Kind::Type } else { Kind::Function }
        } else if self.after_declare {
            Kind::Variable
        } else if all_caps {
            Kind::Constant
        } else if s.capital_types && capital {
            Kind::Type
        } else {
            Kind::Text
        };
        if keyword {
            let def = is(FUNCTION_DEF);
            self.after_def = def;
            self.params_next = def;
            self.after_declare = is(DECLARE);
            self.command = s.shell && is(&["then", "do", "else", "elif"]);
        } else {
            if kind == Kind::FunctionDef {
                self.after_def = false;
            }
            self.after_declare = false;
            self.command = false;
        }
        if kind == Kind::Parameter && self.s.rust_macros {
            // `mut x`: `mut` is a keyword, `x` the parameter.
        }
        self.push(i, end, kind);
        self.prev = Some('a');
        let _ = n;
        end
    }

    /// Operators, brackets and punctuation.
    fn symbol(&mut self, i: usize) -> usize {
        let ch = self.c[i];
        match ch {
            '(' | '[' | '{' => {
                if ch == '(' && self.params_next {
                    self.params = Some(self.depth);
                    self.params_next = false;
                }
                self.push(i, i + 1, Kind::Bracket((self.depth % 3) as u8));
                self.depth = self.depth.saturating_add(1);
                self.after_def = false;
                self.prev = Some(ch);
                self.command = self.s.shell && ch == '(';
                return i + 1;
            }
            ')' | ']' | '}' => {
                self.depth = self.depth.saturating_sub(1);
                if ch == ')' && self.params == Some(self.depth) {
                    self.params = None;
                }
                self.push(i, i + 1, Kind::Bracket((self.depth % 3) as u8));
                self.prev = Some(ch);
                return i + 1;
            }
            _ => {}
        }
        const OPS: &str = "=+-*/%<>!&|^~?:";
        if OPS.contains(ch) {
            let mut end = i + 1;
            while end < self.c.len() && OPS.contains(self.c[end]) {
                end += 1;
            }
            let run: String = self.c[i..end].iter().collect();
            let kind = if !self.s.operators || run == ":" || run == "::" {
                Kind::Punct
            } else {
                Kind::Operator
            };
            self.push(i, end, kind);
            if run.contains(['|', ';']) || run == "&&" {
                self.command = self.s.shell;
            }
            if run != "&" && run != "*" {
                self.after_declare = false;
            }
            self.prev = Some(self.c[end - 1]);
            return end;
        }
        self.push(i, i + 1, Kind::Punct);
        if ch == ';' {
            self.command = self.s.shell;
            self.after_declare = false;
        }
        if ch == ',' {
            self.after_declare = self.after_declare && self.depth > 0;
        }
        self.prev = Some(ch);
        i + 1
    }

    /// A comment from `start` to `end`: `TODO`s and addresses stand out.
    fn comment(&mut self, start: usize, end: usize, doc: bool) {
        let base = if doc { Kind::DocComment } else { Kind::Comment };
        let spans = comment_spans(&self.c, start, end, base);
        for s in spans {
            self.push(s.start, s.end, s.kind);
        }
    }

    /// A string from `start` to `end`, closed by `close`: its escapes and
    /// the values it holds stand out.
    fn string(&mut self, start: usize, end: usize, close: &str, doc: bool, prefix: &str) {
        let base = if doc { Kind::DocComment } else { Kind::String };
        if doc || prefix == "r" {
            self.push(start, end, base);
            return;
        }
        let c = &self.c;
        let it = self.interp;
        let backtick = close == "`";
        let double = close.starts_with('"');
        let braces = match it.braces {
            Some("") => true,
            Some(p) => !prefix.is_empty() && p.contains(prefix),
            None => false,
        };
        let dollar_ok = (!it.backtick_only || backtick) && (!it.double_only || double);
        let mut pieces: Vec<Span> = Vec::new();
        let mut i = start;
        let mut from = start;
        while i < end {
            let x = c[i];
            let (len, kind) = if x == '\\' && i + 1 < end {
                let y = c[i + 1];
                if it.swift && y == '(' {
                    (
                        find(c, i + 2, ")").unwrap_or(end).min(end) - i,
                        Kind::Interpolation,
                    )
                } else if y == 'u' && c.get(i + 2) == Some(&'{') {
                    (
                        find(c, i + 3, "}").unwrap_or(end).min(end) - i,
                        Kind::Escape,
                    )
                } else if y == 'x' {
                    (4.min(end - i), Kind::Escape)
                } else if y == 'u' {
                    (6.min(end - i), Kind::Escape)
                } else {
                    (2, Kind::Escape)
                }
            } else if braces && (starts(c, i, "{{") || starts(c, i, "}}")) {
                (2, Kind::Escape)
            } else if braces && x == '{' {
                match find(c, i + 1, "}") {
                    Some(e) if e <= end && e - i <= 48 && !c[i + 1..e].contains(&'"') => {
                        (e - i, Kind::Interpolation)
                    }
                    _ => (1, base),
                }
            } else if dollar_ok && it.dollar_braces && starts(c, i, "${") {
                (
                    find(c, i + 2, "}").unwrap_or(end).min(end) - i,
                    Kind::Interpolation,
                )
            } else if dollar_ok
                && it.dollar
                && x == '$'
                && c.get(i + 1).is_some_and(|&y| is_ident_start(y))
            {
                (ident_end(c, i + 1, false) - i, Kind::Interpolation)
            } else if it.hash && (!it.double_only || double) && starts(c, i, "#{") {
                (
                    find(c, i + 2, "}").unwrap_or(end).min(end) - i,
                    Kind::Interpolation,
                )
            } else if it.percent && x == '%' && i + 1 < end {
                let mut j = i + 1;
                while j < end && matches!(c[j], '-' | '+' | ' ' | '#' | '0'..='9' | '.') {
                    j += 1;
                }
                if j < end && "sdifuxXoeEgGcpqvtTb%".contains(c[j]) && j - i <= 8 {
                    (j + 1 - i, Kind::Interpolation)
                } else {
                    (1, base)
                }
            } else {
                (1, base)
            };
            if kind != base {
                push(&mut pieces, from, i, base);
                push(&mut pieces, i, (i + len).min(end), kind);
                from = (i + len).min(end);
            }
            i += len.max(1);
        }
        push(&mut pieces, from, end, base);
        for p in pieces {
            self.push(p.start, p.end, p.kind);
        }
    }
}

/// The pieces of a comment: `TODO:` and addresses stand out.
fn comment_spans(c: &[char], start: usize, end: usize, base: Kind) -> Vec<Span> {
    let mut out = Vec::new();
    let mut from = start;
    let mut i = start;
    while i < end {
        let word_start = i == 0 || !is_ident(c[i - 1]);
        if word_start && c[i].is_ascii_uppercase() {
            let e = ident_end(c, i, false).min(end);
            let word: String = c[i..e].iter().collect();
            if TODO.contains(&word.as_str()) {
                let e = if c.get(e) == Some(&':') { e + 1 } else { e };
                push(&mut out, from, i, base);
                push(&mut out, i, e, Kind::Todo);
                from = e;
                i = e;
                continue;
            }
        }
        if starts(c, i, "https://") || starts(c, i, "http://") {
            let e = c[i..end]
                .iter()
                .position(|x| x.is_whitespace() || matches!(x, ')' | '>' | '"' | '\''))
                .map_or(end, |p| i + p);
            push(&mut out, from, i, base);
            push(&mut out, i, e, Kind::Url);
            from = e;
            i = e;
            continue;
        }
        i += 1;
    }
    push(&mut out, from, end, base);
    out
}

/// The language of a block of code in Markdown: ```` ```rust ````.
pub(crate) fn fence_language(name: &str) -> Option<Language> {
    let name = name.trim().to_ascii_lowercase();
    let ext = match name.as_str() {
        "" => return None,
        "rust" => "rs",
        "python" => "py",
        "javascript" | "jsx" => "js",
        "typescript" | "tsx" => "ts",
        "bash" | "shell" | "zsh" | "console" => "sh",
        "c++" => "cpp",
        "csharp" | "c#" => "cs",
        "kotlin" => "kt",
        "ruby" => "rb",
        "rythme" => "ry",
        "markdown" => "md",
        "golang" => "go",
        other => other,
    };
    let language = Language::from_path(std::path::Path::new(&format!("x.{ext}")));
    (language != Language::PlainText).then_some(language)
}

fn markdown(c: &[char], state: State) -> (Vec<Span>, State) {
    let n = c.len();
    let mut out = Vec::new();
    let first = c.iter().position(|ch| !ch.is_whitespace()).unwrap_or(n);
    let fence = starts(c, first, "```") || starts(c, first, "~~~");
    if let Mode::Fence(language) = state.mode {
        if fence {
            push(&mut out, 0, n, Kind::Punct);
            return (out, State::NORMAL);
        }
        let text: String = c.iter().collect();
        return match language {
            Some(l) => {
                // The code, in the colors of its language; what it leaves
                // open stays inside the block.
                let (spans, inner) = spans(
                    &text,
                    l,
                    State {
                        mode: Mode::Normal,
                        depth: state.depth,
                    },
                );
                (
                    spans,
                    State {
                        mode: state.mode,
                        depth: inner.depth,
                    },
                )
            }
            None => {
                push(&mut out, 0, n, Kind::Code);
                (out, state)
            }
        };
    }
    if fence {
        push(&mut out, first, first + 3, Kind::Punct);
        let name: String = c[first + 3..].iter().collect();
        push(&mut out, first + 3, n, Kind::Keyword);
        let language = fence_language(name.split_whitespace().next().unwrap_or_default());
        return (
            out,
            State {
                mode: Mode::Fence(language),
                depth: 0,
            },
        );
    }
    if first < n && c[first] == '#' {
        let hashes = c[first..].iter().take_while(|&&x| x == '#').count();
        push(&mut out, first, first + hashes, Kind::Punct);
        let title = c[first + hashes..]
            .iter()
            .position(|x| !x.is_whitespace())
            .map_or(n, |p| first + hashes + p);
        push(&mut out, title, n, Kind::Heading);
        return (out, State::NORMAL);
    }
    if first < n && c[first] == '>' {
        push(&mut out, first, first + 1, Kind::Operator);
        push(&mut out, first + 1, n, Kind::Quote);
        return (out, State::NORMAL);
    }
    let rule: String = c.iter().filter(|x| !x.is_whitespace()).collect();
    if rule.len() >= 3 && (rule.chars().all(|x| x == '-') || rule.chars().all(|x| x == '*')) {
        push(&mut out, 0, n, Kind::Punct);
        return (out, State::NORMAL);
    }
    let mut i = first;
    // A list: `-`, `*`, `+`, `1.`, and a task: `- [ ]`.
    if i < n && matches!(c[i], '-' | '*' | '+') && c.get(i + 1) == Some(&' ') {
        push(&mut out, i, i + 1, Kind::Operator);
        i += 1;
    } else {
        let digits = c[i..].iter().take_while(|x| x.is_ascii_digit()).count();
        if digits > 0 && matches!(c.get(i + digits), Some('.') | Some(')')) {
            push(&mut out, i, i + digits + 1, Kind::Operator);
            i += digits + 1;
        }
    }
    while i < n && c[i] == ' ' {
        i += 1;
    }
    if starts(c, i, "[ ]") || starts(c, i, "[x]") || starts(c, i, "[X]") {
        push(&mut out, i, i + 3, Kind::Keyword);
        i += 3;
    }
    while i < n {
        match c[i] {
            '`' => {
                let end = find(c, i + 1, "`").unwrap_or(n);
                push(&mut out, i, end, Kind::Code);
                i = end;
            }
            '*' | '_' if c.get(i + 1) == Some(&c[i]) => {
                let mark: String = c[i..i + 2].iter().collect();
                let end = find(c, i + 2, &mark).unwrap_or(n);
                push(&mut out, i, end, Kind::Strong);
                i = end;
            }
            '*' | '_'
                if c.get(i + 1).is_some_and(|x| !x.is_whitespace())
                    && (i == 0 || !is_ident(c[i - 1])) =>
            {
                let mark = c[i].to_string();
                match find(c, i + 1, &mark) {
                    Some(end) => {
                        push(&mut out, i, end, Kind::Emphasis);
                        i = end;
                    }
                    None => i += 1,
                }
            }
            '!' | '[' => {
                let open = if c[i] == '!' { i + 1 } else { i };
                if c.get(open) != Some(&'[') {
                    i += 1;
                    continue;
                }
                let Some(close) = find(c, open + 1, "]") else {
                    i += 1;
                    continue;
                };
                push(&mut out, i, close, Kind::Link);
                i = close;
                if c.get(i) == Some(&'(') {
                    let end = find(c, i + 1, ")").unwrap_or(n);
                    push(&mut out, i, end, Kind::Url);
                    i = end;
                }
            }
            '|' => {
                push(&mut out, i, i + 1, Kind::Punct);
                i += 1;
            }
            'h' if starts(c, i, "https://") || starts(c, i, "http://") => {
                let end = c[i..]
                    .iter()
                    .position(|x| x.is_whitespace() || *x == ')')
                    .map_or(n, |p| i + p);
                push(&mut out, i, end, Kind::Url);
                i = end;
            }
            _ => i += 1,
        }
    }
    (out, State::NORMAL)
}

fn html(c: &[char], state: State) -> (Vec<Span>, State) {
    let n = c.len();
    let mut out = Vec::new();
    let mut i = 0;
    if let Mode::Comment(close, _) = state.mode {
        match find(c, 0, close) {
            Some(end) => {
                out.extend(comment_spans(c, 0, end, Kind::Comment));
                i = end;
            }
            None => {
                out.extend(comment_spans(c, 0, n, Kind::Comment));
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
                    out.extend(comment_spans(c, i, end, Kind::Comment));
                    i = end;
                    continue;
                }
                None => {
                    out.extend(comment_spans(c, i, n, Kind::Comment));
                    return (
                        out,
                        State {
                            mode: Mode::Comment("-->", false),
                            depth: 0,
                        },
                    );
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
                    push(&mut out, i, end, Kind::Attribute);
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
            push(&mut out, i, end, Kind::Escape);
            i = end;
            continue;
        }
        i += 1;
    }
    (out, State::NORMAL)
}

/// The methods of HTTP, at the start of a request line.
const METHODS: [&str; 9] = [
    "GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS", "TRACE", "CONNECT",
];

/// A line of a file of requests (`.http`, `.rest`): `###` and `#`
/// comments, `@name = value`, the request line (its method, its address,
/// its version), the headers; the rest — a body — read as JSON. The
/// `{{variables}}` show wherever they are.
fn http(c: &[char], state: State) -> (Vec<Span>, State) {
    let n = c.len();
    let lead = c.iter().take_while(|x| x.is_whitespace()).count();
    let mut out = Vec::new();
    let mut next = State::NORMAL;
    let word_end = c[lead..]
        .iter()
        .position(|x| x.is_whitespace())
        .map_or(n, |p| lead + p);
    let word: String = c[lead..word_end].iter().collect();
    let header = (lead == 0)
        .then(|| c.iter().position(|&x| x == ':'))
        .flatten()
        .filter(|&colon| colon > 0 && c[..colon].iter().all(|&x| is_ident(x) || x == '-'));
    if starts(c, lead, "#") || starts(c, lead, "//") {
        out.extend(comment_spans(c, lead, n, Kind::Comment));
        return (out, next);
    } else if starts(c, lead, "@") {
        let eq = c.iter().position(|&x| x == '=').unwrap_or(n);
        let name_end = c[..eq]
            .iter()
            .rposition(|x| !x.is_whitespace())
            .map_or(eq, |p| p + 1);
        push(&mut out, lead, name_end, Kind::Variable);
        push(&mut out, eq, (eq + 1).min(n), Kind::Operator);
        push(&mut out, (eq + 1).min(n), n, Kind::String);
    } else if METHODS.contains(&word.as_str()) {
        push(&mut out, lead, word_end, Kind::Keyword);
        let mut end = n;
        if let Some(v) = (0..n).rev().find(|&i| starts(c, i, " HTTP/")) {
            push(&mut out, v + 1, n, Kind::Constant);
            end = v;
        }
        let from = (word_end..end)
            .find(|&i| !c[i].is_whitespace())
            .unwrap_or(end);
        push(&mut out, from, end, Kind::Url);
    } else if starts(c, lead, "https://") || starts(c, lead, "http://") {
        push(&mut out, lead, n, Kind::Url);
    } else if starts(c, lead, "?") || starts(c, lead, "&") {
        push(&mut out, lead, lead + 1, Kind::Operator);
        push(&mut out, lead + 1, n, Kind::Url);
    } else if let Some(colon) = header {
        push(&mut out, 0, colon, Kind::Property);
        push(&mut out, colon, colon + 1, Kind::Punct);
    } else if starts(c, lead, "<") && c.get(lead + 1).is_some_and(|x| *x == ' ' || *x == '@') {
        // A body read from a file: `< ./body.json`.
        push(&mut out, lead, lead + 2, Kind::Operator);
        push(&mut out, lead + 2, n, Kind::String);
    } else {
        let line: String = c.iter().collect();
        (out, next) = spans(&line, Language::Json, state);
    }
    // The variables, over what is under them.
    let mut vars = Vec::new();
    let mut i = 0;
    while let Some(open) = (i..n).find(|&j| starts(c, j, "{{")) {
        let Some(close) = find(c, open + 2, "}}") else {
            break;
        };
        vars.push(open..close);
        i = close;
    }
    if !vars.is_empty() {
        let mut cut = Vec::new();
        for s in out {
            let mut from = s.start;
            for v in vars.iter().filter(|v| v.start < s.end && v.end > s.start) {
                push(&mut cut, from, v.start.max(from), s.kind);
                from = v.end.min(s.end).max(from);
            }
            push(&mut cut, from, s.end, s.kind);
        }
        for v in vars {
            cut.push(Span {
                start: v.start,
                end: v.end,
                kind: Kind::Interpolation,
            });
        }
        cut.sort_by_key(|s| s.start);
        out = cut;
    }
    (out, next)
}

fn push(out: &mut Vec<Span>, start: usize, end: usize, kind: Kind) {
    if start >= end || kind == Kind::Text {
        return;
    }
    if let Some(last) = out.last_mut()
        && last.kind == kind
        && last.end == start
        && !matches!(kind, Kind::Bracket(_))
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
        spans(text, language, State::NORMAL)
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
        let line = "pub fn main<'a>(path: &'a str, mut n: u8) -> Vec<u8> { println!(\"hi {path}\\n\"); run(42) } // done";
        let r = Language::Rust;
        has(line, r, "pub", Kind::Keyword);
        has(line, r, "fn", Kind::Keyword);
        has(line, r, "main", Kind::FunctionDef);
        has(line, r, "path", Kind::Parameter);
        has(line, r, "n", Kind::Parameter);
        has(line, r, "run", Kind::Function);
        has(line, r, "'a", Kind::Lifetime);
        has(line, r, "Vec", Kind::Type);
        has(line, r, "u8", Kind::Type);
        has(line, r, "->", Kind::Operator);
        has(line, r, "println!", Kind::Macro);
        has(line, r, "{path}", Kind::Interpolation);
        has(line, r, "\\n", Kind::Escape);
        has(line, r, "\"hi ", Kind::String);
        has(line, r, "42", Kind::Number);
        has(line, r, "// done", Kind::Comment);
        has("#[derive(Debug)]", r, "#[derive(Debug)]", Kind::Attribute);
        has("let c = 'x';", r, "'x'", Kind::String);
        has("const MAX_SIZE: usize = 1;", r, "MAX_SIZE", Kind::Variable);
        has("x = MAX_SIZE;", r, "MAX_SIZE", Kind::Constant);
        has("let total = 1;", r, "total", Kind::Variable);
        has("let mut total = 1;", r, "total", Kind::Variable);
        has("if a { return b; }", r, "if", Kind::Control);
        has("if a { return b; }", r, "return", Kind::Control);
        has("self.items.push(x)", r, "self", Kind::Builtin);
        has("self.items.push(x)", r, "items", Kind::Property);
        has("self.items.push(x)", r, "push", Kind::Method);
        has("std::fs::read(p)", r, "std", Kind::Namespace);
        has("Kind::Text", r, "Kind", Kind::Type);
        has("/// Docs here", r, "/// Docs here", Kind::DocComment);
        has("// TODO: later", r, "TODO:", Kind::Todo);
        has(
            "// see https://vyron.dev",
            r,
            "https://vyron.dev",
            Kind::Url,
        );
        has("let x = 1_000.5e-3;", r, "1_000.5e-3", Kind::Number);
        has("for i in 0..10 {}", r, "0", Kind::Number);
    }

    #[test]
    fn brackets_are_colored_by_depth_across_lines() {
        let (sp, state) = spans("fn a() {", Language::Rust, State::NORMAL);
        let brackets: Vec<Kind> = sp
            .iter()
            .filter(|s| matches!(s.kind, Kind::Bracket(_)))
            .map(|s| s.kind)
            .collect();
        assert_eq!(
            brackets,
            [Kind::Bracket(0), Kind::Bracket(0), Kind::Bracket(0)]
        );
        assert_eq!(state.depth, 1);
        let (sp, state) = spans("  (x[0])", Language::Rust, state);
        let kinds: Vec<Kind> = sp
            .iter()
            .filter(|s| matches!(s.kind, Kind::Bracket(_)))
            .map(|s| s.kind)
            .collect();
        assert_eq!(
            kinds,
            [
                Kind::Bracket(1),
                Kind::Bracket(2),
                Kind::Bracket(2),
                Kind::Bracket(1)
            ]
        );
        assert_eq!(spans("}", Language::Rust, state).1.depth, 0);
    }

    #[test]
    fn comments_and_strings_over_lines() {
        let (_, s) = spans("let a = 1; /* start", Language::Rust, State::NORMAL);
        assert_eq!(s.mode, Mode::Comment("*/", false));
        let (sp, s) = spans("still */ let b", Language::Rust, s);
        assert_eq!(s.mode, Mode::Normal);
        assert_eq!(
            sp[0],
            Span {
                start: 0,
                end: 8,
                kind: Kind::Comment
            }
        );
        let (_, s) = spans("/** Docs", Language::Java, State::NORMAL);
        assert_eq!(s.mode, Mode::Comment("*/", true));
        let (_, s) = spans("x = \"\"\"doc", Language::Python, State::NORMAL);
        assert_eq!(s.mode, Mode::Text("\"\"\"", false));
        let (_, s) = spans("    \"\"\"A docstring.", Language::Python, State::NORMAL);
        assert_eq!(s.mode, Mode::Text("\"\"\"", true));
        let (sp, s) = spans("const t = `a ${b}", Language::TypeScript, State::NORMAL);
        assert_eq!(s.mode, Mode::Text("`", false));
        assert!(sp.iter().any(|s| s.kind == Kind::Interpolation));
    }

    #[test]
    fn languages_added_for_every_kind_of_project() {
        // Lua: a block comment starts like a line comment.
        let (sp, state) = spans("local x = 1 --[[ start", Language::Lua, State::NORMAL);
        assert!(sp.iter().any(|s| s.kind == Kind::Comment));
        assert_eq!(state.mode, Mode::Comment("]]", false));
        has(
            "local function run(n)",
            Language::Lua,
            "local",
            Kind::Keyword,
        );
        has(
            "local function run(n)",
            Language::Lua,
            "run",
            Kind::FunctionDef,
        );
        has("x = nil", Language::Lua, "nil", Kind::Constant);
        // Julia, Nim: the same.
        let (_, state) = spans("#= notes", Language::Julia, State::NORMAL);
        assert_eq!(state.mode, Mode::Comment("=#", false));
        has("const n: u8 = 0; // n", Language::Zig, "u8", Kind::Type);
        has("main :: IO ()", Language::Haskell, "IO", Kind::Type);
        has(
            "defmodule Shop do",
            Language::Elixir,
            "defmodule",
            Kind::Keyword,
        );
        has(
            "val xs: List[Int] = Nil",
            Language::Scala,
            "Int",
            Kind::Type,
        );
        // Games: Godot, shaders.
        has(
            "@export var speed: float = 5.0",
            Language::GdScript,
            "@export",
            Kind::Attribute,
        );
        has(
            "@export var speed: float = 5.0",
            Language::GdScript,
            "float",
            Kind::Type,
        );
        has(
            "func _ready():",
            Language::GdScript,
            "_ready",
            Kind::FunctionDef,
        );
        has("uniform vec3 light;", Language::Glsl, "vec3", Kind::Type);
        has(
            "uniform vec3 light;",
            Language::Glsl,
            "uniform",
            Kind::Keyword,
        );
        has(
            "float4 main() : SV_Target",
            Language::Hlsl,
            "float4",
            Kind::Type,
        );
        has(
            "@vertex fn vs(@builtin(position) p: vec4f)",
            Language::Wgsl,
            "vec4f",
            Kind::Type,
        );
        // Infrastructure.
        has(
            "FROM rust:1.92 AS build",
            Language::Dockerfile,
            "FROM",
            Kind::Keyword,
        );
        has(
            "resource \"aws_s3_bucket\" \"b\" {",
            Language::Hcl,
            "resource",
            Kind::Keyword,
        );
        has("  bucket = var.name", Language::Hcl, "bucket", Kind::Key);
        has(
            "add_executable(app main.c)",
            Language::CMake,
            "add_executable",
            Kind::Keyword,
        );
        has("[core]", Language::Ini, "[core]", Kind::Type);
        has("editor = vim", Language::Ini, "editor", Kind::Key);
        has(
            "Get-Item $Path -Force",
            Language::PowerShell,
            "$Path",
            Kind::Variable,
        );
        has(
            "message User { string name = 1; }",
            Language::Protobuf,
            "string",
            Kind::Type,
        );
        has(
            "query Shop($id: ID!) {",
            Language::GraphQL,
            "ID",
            Kind::Type,
        );
        // Others.
        has(
            "PERFORM UNTIL done",
            Language::Cobol,
            "PERFORM",
            Kind::Keyword,
        );
        has(
            "program main ! start",
            Language::Fortran,
            "program",
            Kind::Keyword,
        );
        has("mov rax, 1 ; exit", Language::Assembly, "rax", Kind::Type);
        has(
            "(defn total [xs] (reduce + xs))",
            Language::Clojure,
            "defn",
            Kind::Keyword,
        );
        has(
            "contract Shop is Ownable {",
            Language::Solidity,
            "contract",
            Kind::Keyword,
        );
        has(
            "let x = 1 (* note *)",
            Language::OCaml,
            "let",
            Kind::Keyword,
        );
        has("<item id=\"1\">", Language::Xml, "item", Kind::Tag);
        has(
            "<template><div/></template>",
            Language::Vue,
            "template",
            Kind::Tag,
        );
    }

    #[test]
    fn other_languages() {
        has(
            "def run(self, path):",
            Language::Python,
            "def",
            Kind::Keyword,
        );
        has(
            "def run(self, path):",
            Language::Python,
            "run",
            Kind::FunctionDef,
        );
        has(
            "def run(self, path):",
            Language::Python,
            "path",
            Kind::Parameter,
        );
        has(
            "print(f\"{name}: %d\" % n)",
            Language::Python,
            "{name}",
            Kind::Interpolation,
        );
        has(
            "@app.route('/')",
            Language::Python,
            "@app.route",
            Kind::Attribute,
        );
        has("name = \"vyron\"", Language::Toml, "name", Kind::Key);
        has(
            "[workspace.package]",
            Language::Toml,
            "[workspace.package]",
            Kind::Type,
        );
        has("  \"key\": true,", Language::Json, "\"key\"", Kind::Key);
        has("  \"key\": true,", Language::Json, "true", Kind::Constant);
        has(
            "a { color: #ff00aa; }",
            Language::Css,
            "#ff00aa",
            Kind::Number,
        );
        has("a { color: red; }", Language::Css, "color", Kind::Property);
        has("a { color: red; }", Language::Css, "red", Kind::Constant);
        has(".card:hover { }", Language::Css, ".card", Kind::Tag);
        has(".card:hover { }", Language::Css, ":hover", Kind::Attribute);
        has(
            "a { width: var(--gap); }",
            Language::Css,
            "--gap",
            Kind::Variable,
        );
        has("SELECT id FROM t", Language::Sql, "SELECT", Kind::Keyword);
        has(
            "echo \"$HOME\" | grep -i x",
            Language::Shell,
            "echo",
            Kind::Function,
        );
        has(
            "echo \"$HOME\" | grep -i x",
            Language::Shell,
            "grep",
            Kind::Function,
        );
        has(
            "echo \"$HOME\" | grep -i x",
            Language::Shell,
            "-i",
            Kind::Attribute,
        );
        has(
            "echo \"$HOME\" | grep -i x",
            Language::Shell,
            "$HOME",
            Kind::Interpolation,
        );
        has("cd $DIR", Language::Shell, "$DIR", Kind::Variable);
        has(
            "function go(a, b) {",
            Language::JavaScript,
            "go",
            Kind::FunctionDef,
        );
        has(
            "function go(a, b) {",
            Language::JavaScript,
            "b",
            Kind::Parameter,
        );
        has(
            "const n = list.length;",
            Language::JavaScript,
            "n",
            Kind::Variable,
        );
        has(
            "const n = list.length;",
            Language::JavaScript,
            "length",
            Kind::Property,
        );
        has(
            "val s = \"Hi $name\"",
            Language::Kotlin,
            "$name",
            Kind::Interpolation,
        );
        has("puts \"#{a}\"", Language::Ruby, "#{a}", Kind::Interpolation);
        has(
            "printf(\"%5.2f\\n\", x);",
            Language::C,
            "%5.2f",
            Kind::Interpolation,
        );
        has(
            "## The view",
            Language::Rythme,
            "## The view",
            Kind::DocComment,
        );
        has(
            "p([\"{cle}\"])",
            Language::Rythme,
            "{cle}",
            Kind::Interpolation,
        );
        has("<div class=\"a\">", Language::Html, "div", Kind::Tag);
        has(
            "<div class=\"a\">",
            Language::Html,
            "class",
            Kind::Attribute,
        );
        has("&amp;", Language::Html, "&amp;", Kind::Escape);
        assert!(kinds("plain words", Language::PlainText).is_empty());
    }

    #[test]
    fn http() {
        let h = Language::Http;
        has("### Log in", h, "### Log in", Kind::Comment);
        has("POST {{host}}/login HTTP/1.1", h, "POST", Kind::Keyword);
        has(
            "POST {{host}}/login HTTP/1.1",
            h,
            "{{host}}",
            Kind::Interpolation,
        );
        has("POST {{host}}/login HTTP/1.1", h, "/login", Kind::Url);
        has(
            "POST {{host}}/login HTTP/1.1",
            h,
            "HTTP/1.1",
            Kind::Constant,
        );
        has(
            "Content-Type: application/json",
            h,
            "Content-Type",
            Kind::Property,
        );
        has(
            "Authorization: Bearer {{login.response.body.$.token}}",
            h,
            "{{login.response.body.$.token}}",
            Kind::Interpolation,
        );
        has("@host = https://example.com", h, "@host", Kind::Variable);
        has("  \"name\": \"{{user}}\",", h, "\"name\"", Kind::Key);
        has(
            "  \"name\": \"{{user}}\",",
            h,
            "{{user}}",
            Kind::Interpolation,
        );
        has("  ?page=2", h, "page=2", Kind::Url);
    }

    #[test]
    fn markdown() {
        let md = Language::Markdown;
        has("# Title", md, "Title", Kind::Heading);
        has("see `code` here", md, "`code`", Kind::Code);
        has("**bold** and *it*", md, "**bold**", Kind::Strong);
        has("**bold** and *it*", md, "*it*", Kind::Emphasis);
        has("[VYRON](https://x.dev)", md, "[VYRON]", Kind::Link);
        has("[VYRON](https://x.dev)", md, "(https://x.dev)", Kind::Url);
        has("> quoted", md, " quoted", Kind::Quote);
        has("- [x] done", md, "[x]", Kind::Keyword);
    }

    #[test]
    fn code_in_markdown_has_the_colors_of_its_language() {
        let md = Language::Markdown;
        let (_, s) = spans("```rust", md, State::NORMAL);
        assert_eq!(s.mode, Mode::Fence(Some(Language::Rust)));
        let (sp, s) = spans("let x = 1;", md, s);
        assert_eq!(sp[0].kind, Kind::Keyword);
        let (_, s) = spans("```", md, s);
        assert_eq!(s.mode, Mode::Normal);
        let (_, s) = spans("```", md, State::NORMAL);
        let (sp, _) = spans("whatever", md, s);
        assert_eq!(sp[0].kind, Kind::Code);
    }

    #[test]
    fn every_kind_has_a_key() {
        let keys: std::collections::HashSet<_> = Kind::ALL.iter().map(|k| k.key()).collect();
        assert_eq!(keys.len(), Kind::ALL.len());
    }

    #[test]
    fn a_change_made_elsewhere_colours_again_from_its_line_not_from_the_top() {
        use std::cell::Cell;
        use vyron_editor::Rope;
        let text: String = (0..1000).map(|i| format!("let v{i} = {i};\n")).collect();
        let mut rope = Rope::from(text.as_str());
        let mut cache = Cache::default();
        let read = Cell::new(0);
        let lines = |rope: &Rope| {
            let rope = rope.clone();
            let read = &read;
            move |i: usize| {
                read.set(read.get() + 1);
                Some(rope.line(i).to_string())
            }
        };
        cache.follow(1, &rope);
        cache.start_of(999, Language::Rust, lines(&rope));
        assert_eq!(read.get(), 999);
        // Line 900 changes, as a completion or a formatting would do it.
        let at = rope.line_to_char(900);
        rope.insert(at, "/* ");
        read.set(0);
        cache.follow(2, &rope);
        cache.start_of(999, Language::Rust, lines(&rope));
        assert_eq!(read.get(), 99);
        // The comment opened there colours the lines below it.
        assert_eq!(
            cache.start_of(999, Language::Rust, lines(&rope)).mode,
            Mode::Comment("*/", false)
        );
        // The same version again: nothing forgotten.
        read.set(0);
        cache.follow(2, &rope);
        cache.start_of(999, Language::Rust, lines(&rope));
        assert_eq!(read.get(), 0);
    }

    #[test]
    fn a_line_far_below_is_read_from_a_little_above_it_not_from_the_top() {
        use std::cell::Cell;
        // A comment opened on the first line, never closed, over 30 000
        // lines.
        let read = Cell::new(0);
        let text = |i: usize| {
            read.set(read.get() + 1);
            Some(if i == 0 {
                "/* a".to_owned()
            } else {
                "b".to_owned()
            })
        };
        let mut cache = Cache::default();
        // Near the top: read from the top, exactly.
        assert_eq!(
            cache.start_of(100, Language::Rust, text).mode,
            Mode::Comment("*/", false)
        );
        assert_eq!(read.take(), 100);
        // At the end: only the lines a little above are read, from the
        // normal state.
        assert_eq!(cache.start_of(29_999, Language::Rust, text), State::NORMAL);
        assert_eq!(read.take(), LOOK_BACK);
        // Near it, up or down: what was read is kept.
        cache.start_of(29_500, Language::Rust, text);
        cache.start_of(29_999, Language::Rust, text);
        assert_eq!(read.take(), 0);
        cache.start_of(30_100, Language::Rust, text);
        assert_eq!(read.take(), 101);
        // A change down there: read again from it only.
        cache.forget_from(29_900);
        cache.start_of(30_000, Language::Rust, text);
        assert_eq!(read.take(), 100);
        // Up from where the lines from the top stop, but not that far: read
        // from the top, exactly.
        assert_eq!(
            cache.start_of(FAR, Language::Rust, text).mode,
            Mode::Comment("*/", false)
        );
        assert_eq!(read.take(), FAR - 100);
    }

    #[test]
    fn cache_reads_only_what_is_needed() {
        let lines = ["a /*", "b", "c */", "d"];
        let mut cache = Cache::default();
        let text = |i: usize| Some(lines[i].to_owned());
        assert_eq!(
            cache.start_of(2, Language::Rust, text).mode,
            Mode::Comment("*/", false)
        );
        assert_eq!(cache.start_of(3, Language::Rust, text), State::NORMAL);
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
