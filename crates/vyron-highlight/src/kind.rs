//! What a piece of code is, for its color.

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
