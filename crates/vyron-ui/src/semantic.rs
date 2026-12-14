//! Semantic coloring: the language server says what each name is — a
//! parameter, a field, a type, a function — and the editor colors it so,
//! over the colors of the syntax, which only see how the text is written.
//! Asked when the typing pauses, for the document shown.

use crate::highlight::{Kind, Span};
use crate::workbench::Workbench;
use std::sync::Arc;

/// The least time between two questions, while the text changes.
const PAUSE: f64 = 0.4;
/// How long before asking again when no server could answer.
const RETRY: f64 = 2.0;
/// How long an answer is awaited before asking again.
const PATIENCE: f64 = 10.0;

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
    pub version: Option<(u64, usize)>,
    /// The lines they were asked for; None: all of them. On a big file,
    /// only those around the lines shown.
    pub window: Option<std::ops::Range<usize>>,
    /// When they were last asked, and for which version.
    asked: Option<(u64, f64)>,
    /// An answer is awaited.
    pub(crate) waiting: bool,
    /// The server said it knows more: asked again, the answer shown meanwhile.
    pub(crate) refresh: bool,
    /// No server could answer the last time.
    failed: bool,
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
    pub(crate) fn answered(
        &mut self,
        version: u64,
        lines: usize,
        list: Vec<Token>,
        window: Option<std::ops::Range<usize>>,
    ) {
        self.list = Arc::new(list);
        self.version = Some((version, lines));
        self.window = window;
        self.waiting = false;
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

impl Workbench {
    /// Asks the colors of the document shown when its text changed and the
    /// typing paused.
    pub(crate) fn semantic_tick(&mut self, ctx: &egui::Context) {
        if !self.settings.editor.semantic_highlighting {
            return;
        }
        let Some(index) = self.active else {
            return;
        };
        let now = self.now;
        let doc = &self.docs[index];
        if doc.path.is_none() {
            return;
        }
        let version = doc.buffer.version();
        let colors = &doc.view.semantic;
        // On a big file, asked again once the lines shown leave those asked.
        let seen = crate::lsp::covers(colors.window.as_ref(), &doc.view.shown);
        if colors.version.is_some_and(|(v, _)| v == version) && !colors.refresh && seen {
            return;
        }
        if let Some((asked, at)) = colors.asked {
            let since = now - at;
            if colors.waiting && asked == version && since < PATIENCE {
                return;
            }
            let wait = if colors.failed { RETRY } else { PAUSE };
            if since < wait {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(wait - since + 0.05));
                return;
            }
        }
        let Some(asked) = self.lsp_semantic_request(index) else {
            // Nothing to ask: the colors of the syntax are enough.
            let lines = self.docs[index].buffer.rope().len_lines();
            let colors = &mut self.docs[index].view.semantic;
            colors.answered(version, lines, Vec::new(), None);
            colors.asked = Some((version, now));
            colors.refresh = false;
            return;
        };
        let colors = &mut self.docs[index].view.semantic;
        colors.asked = Some((version, now));
        colors.refresh = false;
        colors.waiting = asked;
        colors.failed = !asked;
        if !asked {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(RETRY + 0.05));
        }
    }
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
            1,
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
