//! Semantic coloring: the language server says what each name is — a
//! parameter, a field, a type, a function — and the editor colors it so,
//! over the colors of the syntax, which only see how the text is written.
//! Asked when the typing pauses, for the document shown.

use std::sync::Arc;
use vyron_editor::TextVersion;
use vyron_highlight::{Kind, Span};

/// The least time between two questions, while the text changes.
pub const PAUSE: f64 = 0.4;

/// How long before asking again when no server could answer.
pub const RETRY: f64 = 2.0;

/// How long an answer is awaited before asking again.
pub const PATIENCE: f64 = 10.0;

/// How many times in a row a refused question is asked again for the same
/// text: a minute, as for the lenses.
pub const MOST_REFUSED: u32 = 30;

/// A name colored, on its line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Token {
    /// The line, from 0.
    pub line: usize,
    /// Where it is on the line, in characters, and its color.
    pub span: Span,
    /// A variable that can change (`let mut` in Rust): underlined.
    pub mutable: bool,
}

/// The colors the server gave a document.
#[derive(Debug, Clone, Default)]
pub struct Semantic {
    /// The names, in the order of the text.
    pub list: Arc<Vec<Token>>,
    /// The version of the text they were worked out for, and its number
    /// of lines.
    pub version: Option<(TextVersion, usize)>,
    /// The lines they were asked for; None: all of them. On a big file,
    /// only those around the lines shown.
    pub window: Option<std::ops::Range<usize>>,
    /// When they were last asked, and for which version.
    pub asked: Option<(TextVersion, f64)>,
    /// An answer is awaited.
    pub waiting: bool,
    /// The server said it knows more: asked again, the answer shown meanwhile.
    pub refresh: bool,
    /// No server could answer the last time.
    pub failed: bool,
    /// How many times in a row the server refused to answer.
    pub refused: u32,
}

impl Semantic {
    /// The names of a line, as spans.
    pub fn of_line(&self, line: usize) -> Vec<Span> {
        let from = self.list.partition_point(|t| t.line < line);
        self.list[from..]
            .iter()
            .take_while(|t| t.line == line)
            .map(|t| t.span)
            .collect()
    }

    /// The names of a line that can change, to underline.
    pub fn mutable_of(&self, line: usize) -> Vec<Span> {
        let from = self.list.partition_point(|t| t.line < line);
        self.list[from..]
            .iter()
            .take_while(|t| t.line == line)
            .filter(|t| t.mutable)
            .map(|t| t.span)
            .collect()
    }

    /// The answer for a version of the text.
    pub fn answered(
        &mut self,
        version: TextVersion,
        lines: usize,
        list: Vec<Token>,
        window: Option<std::ops::Range<usize>>,
    ) {
        self.list = Arc::new(list);
        self.version = Some((version, lines));
        self.window = window;
        self.waiting = false;
        self.refused = 0;
    }

    /// The server could not answer, busy reading the project: what is shown
    /// is of before. Asked again a little later, a few times at most.
    pub fn refused(&mut self) {
        self.waiting = false;
        // Without an answer yet for this text, it is asked again anyway.
        let current = self.version.map(|(v, _)| v);
        if current.is_some() && current == self.asked.map(|(v, _)| v) {
            self.refused += 1;
            if self.refused <= MOST_REFUSED {
                self.refresh = true;
                self.failed = true;
            }
        }
    }
}

/// Whether a name can change, from what the server says of it.
pub fn is_mutable(kind: &str, modifiers: &[String]) -> bool {
    matches!(kind, "variable" | "parameter" | "selfKeyword")
        && modifiers.iter().any(|m| m == "mutable")
}

/// The color of a name, from what the server says it is; None leaves the
/// color of the syntax.
pub fn kind_of(kind: &str, modifiers: &[String]) -> Option<Kind> {
    let defined = modifiers
        .iter()
        .any(|m| m == "declaration" || m == "definition");
    Some(match kind {
        "namespace" => Kind::Namespace,
        "type" | "class" | "enum" | "interface" | "struct" | "typeParameter" | "typeAlias"
        | "builtinType" => Kind::Type,
        "parameter" => Kind::Parameter,
        "variable" if defined => Kind::Variable,
        "property" | "field" => Kind::Property,
        "enumMember" => Kind::Constant,
        "function" if defined => Kind::FunctionDef,
        "function" => Kind::Function,
        "method" if defined => Kind::FunctionDef,
        "method" => Kind::Method,
        "macro" => Kind::Macro,
        "decorator" | "attribute" => Kind::Attribute,
        "lifetime" => Kind::Lifetime,
        "selfKeyword" | "selfTypeKeyword" => Kind::Builtin,
        _ => return None,
    })
}

/// The colors of the syntax of a line with those of the server over them;
/// not in strings and comments, which the server does not see better.
pub fn overlay(syntax: &[Span], names: &[Span]) -> Vec<Span> {
    if names.is_empty() {
        return syntax.to_vec();
    }
    let len = syntax.iter().chain(names).map(|s| s.end).max().unwrap_or(0);
    let mut kinds = vec![Kind::Text; len];
    for s in syntax {
        kinds[s.start..s.end].fill(s.kind);
    }
    for n in names.iter().filter(|n| n.kind != Kind::Text) {
        let kept = kinds[n.start..n.end].iter().any(|k| {
            matches!(
                k,
                Kind::String
                    | Kind::Escape
                    | Kind::Interpolation
                    | Kind::Comment
                    | Kind::DocComment
                    | Kind::Todo
            )
        });
        if !kept {
            kinds[n.start..n.end].fill(n.kind);
        }
    }
    let mut out: Vec<Span> = Vec::new();
    for (i, k) in kinds.into_iter().enumerate() {
        match out.last_mut() {
            Some(last) if last.kind == k && last.end == i => last.end = i + 1,
            _ if k == Kind::Text => {}
            _ => out.push(Span {
                start: i,
                end: i + 1,
                kind: k,
            }),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span(start: usize, end: usize, kind: Kind) -> Span {
        Span { start, end, kind }
    }

    #[test]
    fn the_server_colors_names_not_strings() {
        // `run(path, "path") // path`
        let syntax = [
            span(0, 3, Kind::Function),
            span(10, 16, Kind::String),
            span(18, 25, Kind::Comment),
        ];
        let names = [
            span(4, 8, Kind::Parameter),
            span(11, 15, Kind::Parameter),
            span(21, 25, Kind::Parameter),
        ];
        assert_eq!(
            overlay(&syntax, &names),
            [
                span(0, 3, Kind::Function),
                span(4, 8, Kind::Parameter),
                span(10, 16, Kind::String),
                span(18, 25, Kind::Comment),
            ]
        );
        assert_eq!(overlay(&syntax, &[]), syntax);
        // A name the syntax took for something else takes its true color.
        let syntax = [span(0, 5, Kind::Function)];
        assert_eq!(
            overlay(&syntax, &[span(0, 5, Kind::Macro)]),
            [span(0, 5, Kind::Macro)]
        );
    }

    #[test]
    fn colors_of_what_the_server_says() {
        let m = |names: &[&str]| names.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(kind_of("parameter", &[]), Some(Kind::Parameter));
        assert_eq!(
            kind_of("function", &m(&["declaration"])),
            Some(Kind::FunctionDef)
        );
        assert_eq!(kind_of("method", &[]), Some(Kind::Method));
        assert_eq!(kind_of("struct", &[]), Some(Kind::Type));
        assert_eq!(kind_of("variable", &[]), None);
        assert_eq!(
            kind_of("variable", &m(&["declaration"])),
            Some(Kind::Variable)
        );
        assert_eq!(kind_of("keyword", &[]), None);
        let mut s = Semantic::default();
        s.answered(
            TextVersion::for_tests(1),
            3,
            vec![
                Token {
                    line: 0,
                    span: span(0, 2, Kind::Type),
                    mutable: false,
                },
                Token {
                    line: 2,
                    span: span(1, 3, Kind::Parameter),
                    mutable: true,
                },
                Token {
                    line: 2,
                    span: span(5, 6, Kind::Method),
                    mutable: false,
                },
            ],
            None,
        );
        assert_eq!(s.of_line(2).len(), 2);
        assert_eq!(s.mutable_of(2), [span(1, 3, Kind::Parameter)]);
        assert!(is_mutable("variable", &m(&["mutable"])));
        assert!(!is_mutable("variable", &m(&["readonly"])));
        assert!(s.of_line(1).is_empty());
    }
}
