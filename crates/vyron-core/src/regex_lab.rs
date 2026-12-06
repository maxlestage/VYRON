//! Regex Lab: a regular expression tried on a text — its matches and
//! groups, what a replacement gives — and read piece by piece, to be
//! explained in words. The syntax is that of the `regex` crate (that of
//! the search of VYRON): no lookaround, no backreference.

use regex::RegexBuilder;
use regex_syntax::ast::{
    self, Assertion, AssertionKind, Ast, ClassPerlKind, ClassSet, ClassSetItem, ClassUnicodeKind,
    Flag, FlagsItemKind, GroupKind, RepetitionKind, RepetitionRange,
};

/// The flags of a regular expression.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Flags {
    /// `i`: upper and lower case are the same.
    pub ignore_case: bool,
    /// `m`: `^` and `$` match at each line.
    pub multi_line: bool,
    /// `s`: `.` matches a line break too.
    pub dot_all: bool,
    /// `x`: spaces and `#` comments in the pattern are ignored.
    pub verbose: bool,
}

impl Flags {
    /// The letters of the flags set: `im`.
    pub fn letters(self) -> String {
        [
            (self.ignore_case, 'i'),
            (self.multi_line, 'm'),
            (self.dot_all, 's'),
            (self.verbose, 'x'),
        ]
        .iter()
        .filter(|(on, _)| *on)
        .map(|(_, c)| *c)
        .collect()
    }
}

/// A group of a match.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    /// Its number, from 1.
    pub index: usize,
    /// Its name, if it has one.
    pub name: Option<String>,
    /// Where it matched, in bytes, and what; None when it took no part.
    pub found: Option<(usize, usize, String)>,
}

/// A match.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// Where, in bytes of the text.
    pub start: usize,
    /// Where it ends.
    pub end: usize,
    /// What.
    pub text: String,
    /// Its groups.
    pub groups: Vec<Group>,
}

/// What a regular expression does on a text.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Trial {
    /// Its matches, the first [`MOST`] of them.
    pub found: Vec<Found>,
    /// There were more.
    pub cut: bool,
    /// The text with the replacement, when one was given.
    pub replaced: Option<String>,
}

/// The most matches listed.
pub const MOST: usize = 1000;

/// Tries a regular expression on a text; the error of the pattern, if it
/// is not one.
pub fn trial(
    pattern: &str,
    flags: Flags,
    text: &str,
    replacement: Option<&str>,
) -> Result<Trial, String> {
    if pattern.is_empty() {
        return Ok(Trial::default());
    }
    let re = RegexBuilder::new(pattern)
        .case_insensitive(flags.ignore_case)
        .multi_line(flags.multi_line)
        .dot_matches_new_line(flags.dot_all)
        .ignore_whitespace(flags.verbose)
        .size_limit(1 << 22)
        .build()
        .map_err(|e| match e {
            regex::Error::Syntax(s) => s,
            other => other.to_string(),
        })?;
    let names: Vec<Option<String>> = re.capture_names().map(|n| n.map(String::from)).collect();
    let mut found = Vec::new();
    let mut cut = false;
    for caps in re.captures_iter(text) {
        if found.len() == MOST {
            cut = true;
            break;
        }
        let whole = caps.get(0).expect("the whole match");
        let groups = (1..caps.len())
            .map(|i| Group {
                index: i,
                name: names.get(i).cloned().flatten(),
                found: caps
                    .get(i)
                    .map(|m| (m.start(), m.end(), m.as_str().to_owned())),
            })
            .collect();
        found.push(Found {
            start: whole.start(),
            end: whole.end(),
            text: whole.as_str().to_owned(),
            groups,
        });
    }
    let replaced = replacement.map(|r| re.replace_all(text, r).into_owned());
    Ok(Trial {
        found,
        cut,
        replaced,
    })
}

/// A piece of a pattern, as it is explained.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum What {
    /// This text, as it is.
    Text(String),
    /// Any character but a line break (any at all with `s`).
    Any,
    /// The start of a line (`^` with `m`) or of the text.
    Start {
        /// Of each line.
        line: bool,
    },
    /// The end of a line (`$` with `m`) or of the text.
    End {
        /// Of each line.
        line: bool,
    },
    /// The edge of a word, or (negated) anywhere but there.
    WordEdge {
        /// Not at the edge of a word.
        not: bool,
    },
    /// A digit, a space, a character of a word; or anything but.
    Perl {
        /// Which: `d`, `s` or `w`.
        kind: char,
        /// Anything but it.
        not: bool,
    },
    /// A character of a Unicode category: `\p{Greek}`.
    Unicode {
        /// Its name.
        name: String,
        /// Anything but it.
        not: bool,
    },
    /// One character among these (or, negated, any but these).
    OneOf {
        /// The characters and ranges, as written: `a–z`, `_`.
        items: Vec<String>,
        /// Any but these.
        not: bool,
    },
    /// What follows (the next piece, deeper) this many times.
    Repeat {
        /// At least.
        min: u32,
        /// At most; None for no limit.
        max: Option<u32>,
        /// As few as possible (`*?`).
        lazy: bool,
    },
    /// A group that keeps what it matched, by number and maybe by name.
    Capture {
        /// Its number.
        index: u32,
        /// Its name.
        name: Option<String>,
    },
    /// A group that only groups.
    Group,
    /// One of these alternatives (the next pieces, deeper).
    Either(usize),
    /// Flags set from here: `(?i)`.
    SetFlags(String),
    /// Nothing: matches everywhere.
    Empty,
}

/// A piece of a pattern: its text, how deep it is, what it does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Piece {
    /// The part of the pattern.
    pub source: String,
    /// 0 at the top; the pieces of a group, of a repetition, one deeper.
    pub depth: usize,
    /// What it does.
    pub what: What,
}

/// Reads a pattern into pieces to explain; the error, if it is not one.
pub fn explain(pattern: &str, verbose: bool) -> Result<Vec<Piece>, String> {
    let ast = ast::parse::ParserBuilder::new()
        .ignore_whitespace(verbose)
        .build()
        .parse(pattern)
        .map_err(|e| e.to_string())?;
    let mut pieces = Vec::new();
    walk(&ast, pattern, 0, &mut pieces);
    Ok(pieces)
}

fn source(pattern: &str, span: &ast::Span) -> String {
    pattern
        .get(span.start.offset..span.end.offset)
        .unwrap_or_default()
        .to_owned()
}

/// A character of a class, written so that it can be read: `␣` for a space.
fn shown(c: char) -> String {
    match c {
        ' ' => "␣".into(),
        '\t' => "\\t".into(),
        '\n' => "\\n".into(),
        '\r' => "\\r".into(),
        c => c.to_string(),
    }
}

fn class_items(set: &ClassSet, pattern: &str, items: &mut Vec<String>) {
    match set {
        ClassSet::Item(item) => match item {
            ClassSetItem::Empty(_) => {}
            ClassSetItem::Literal(l) => items.push(shown(l.c)),
            ClassSetItem::Range(r) => {
                items.push(format!("{}–{}", shown(r.start.c), shown(r.end.c)))
            }
            ClassSetItem::Union(u) => {
                for i in &u.items {
                    class_items(&ClassSet::Item(i.clone()), pattern, items);
                }
            }
            ClassSetItem::Ascii(a) => items.push(source(pattern, &a.span)),
            ClassSetItem::Unicode(u) => items.push(source(pattern, &u.span)),
            ClassSetItem::Perl(p) => items.push(source(pattern, &p.span)),
            ClassSetItem::Bracketed(b) => items.push(source(pattern, &b.span)),
        },
        ClassSet::BinaryOp(op) => items.push(source(pattern, &op.span)),
    }
}

fn walk(ast: &Ast, pattern: &str, depth: usize, out: &mut Vec<Piece>) {
    let mut push = |what: What, span: &ast::Span| {
        out.push(Piece {
            source: source(pattern, span),
            depth,
            what,
        });
    };
    match ast {
        Ast::Empty(span) => push(What::Empty, span),
        Ast::Flags(f) => {
            let mut letters = String::new();
            for item in &f.flags.items {
                match item.kind {
                    FlagsItemKind::Negation => letters.push('-'),
                    FlagsItemKind::Flag(flag) => letters.push(match flag {
                        Flag::CaseInsensitive => 'i',
                        Flag::MultiLine => 'm',
                        Flag::DotMatchesNewLine => 's',
                        Flag::SwapGreed => 'U',
                        Flag::Unicode => 'u',
                        Flag::CRLF => 'R',
                        Flag::IgnoreWhitespace => 'x',
                    }),
                }
            }
            push(What::SetFlags(letters), &f.span);
        }
        Ast::Literal(l) => push(What::Text(l.c.to_string()), &l.span),
        Ast::Dot(span) => push(What::Any, span),
        Ast::Assertion(a) => {
            let Assertion { kind, span } = a.as_ref();
            let what = match kind {
                AssertionKind::StartLine => What::Start { line: true },
                AssertionKind::StartText => What::Start { line: false },
                AssertionKind::EndLine => What::End { line: true },
                AssertionKind::EndText => What::End { line: false },
                AssertionKind::NotWordBoundary => What::WordEdge { not: true },
                _ => What::WordEdge { not: false },
            };
            push(what, span);
        }
        Ast::ClassPerl(p) => {
            let kind = match p.kind {
                ClassPerlKind::Digit => 'd',
                ClassPerlKind::Space => 's',
                ClassPerlKind::Word => 'w',
            };
            push(
                What::Perl {
                    kind,
                    not: p.negated,
                },
                &p.span,
            );
        }
        Ast::ClassUnicode(u) => {
            let name = match &u.kind {
                ClassUnicodeKind::OneLetter(c) => c.to_string(),
                ClassUnicodeKind::Named(n) => n.clone(),
                ClassUnicodeKind::NamedValue { name, value, .. } => format!("{name}={value}"),
            };
            push(
                What::Unicode {
                    name,
                    not: u.negated,
                },
                &u.span,
            );
        }
        Ast::ClassBracketed(b) => {
            let mut items = Vec::new();
            class_items(&b.kind, pattern, &mut items);
            push(
                What::OneOf {
                    items,
                    not: b.negated,
                },
                &b.span,
            );
        }
        Ast::Repetition(r) => {
            let (min, max) = match &r.op.kind {
                RepetitionKind::ZeroOrOne => (0, Some(1)),
                RepetitionKind::ZeroOrMore => (0, None),
                RepetitionKind::OneOrMore => (1, None),
                RepetitionKind::Range(RepetitionRange::Exactly(n)) => (*n, Some(*n)),
                RepetitionKind::Range(RepetitionRange::AtLeast(n)) => (*n, None),
                RepetitionKind::Range(RepetitionRange::Bounded(a, b)) => (*a, Some(*b)),
            };
            push(
                What::Repeat {
                    min,
                    max,
                    lazy: !r.greedy,
                },
                &r.span,
            );
            walk(&r.ast, pattern, depth + 1, out);
        }
        Ast::Group(g) => {
            let what = match &g.kind {
                GroupKind::CaptureIndex(i) => What::Capture {
                    index: *i,
                    name: None,
                },
                GroupKind::CaptureName { name, .. } => What::Capture {
                    index: name.index,
                    name: Some(name.name.clone()),
                },
                GroupKind::NonCapturing(_) => What::Group,
            };
            push(what, &g.span);
            walk(&g.ast, pattern, depth + 1, out);
        }
        Ast::Alternation(a) => {
            push(What::Either(a.asts.len()), &a.span);
            for alt in &a.asts {
                walk(alt, pattern, depth + 1, out);
            }
        }
        Ast::Concat(c) => {
            // Letters one after the other are one text.
            let mut text = String::new();
            let mut from: Option<ast::Position> = None;
            let mut to = None;
            let flush = |text: &mut String,
                         from: &mut Option<ast::Position>,
                         to: &mut Option<ast::Position>,
                         out: &mut Vec<Piece>| {
                if let (Some(a), Some(b)) = (from.take(), to.take()) {
                    out.push(Piece {
                        source: source(pattern, &ast::Span::new(a, b)),
                        depth,
                        what: What::Text(std::mem::take(text)),
                    });
                }
            };
            for part in &c.asts {
                if let Ast::Literal(l) = part {
                    text.push(l.c);
                    from.get_or_insert(l.span.start);
                    to = Some(l.span.end);
                } else {
                    flush(&mut text, &mut from, &mut to, out);
                    walk(part, pattern, depth, out);
                }
            }
            flush(&mut text, &mut from, &mut to, out);
        }
    }
}

/// How to write the pattern in code: Rust, JavaScript, Python.
pub fn snippets(pattern: &str, flags: Flags) -> [(&'static str, String); 3] {
    let inline = if flags == Flags::default() {
        String::new()
    } else {
        format!("(?{})", flags.letters())
    };
    let hashes = if pattern.contains('"') { "#" } else { "" };
    let rust = format!("Regex::new(r{hashes}\"{inline}{pattern}\"{hashes})");
    let js_flags: String = flags.letters().chars().filter(|c| *c != 'x').collect();
    let js = format!("/{}/g{js_flags}", pattern.replace('/', "\\/"));
    let py_flags: Vec<&str> = [
        (flags.ignore_case, "re.I"),
        (flags.multi_line, "re.M"),
        (flags.dot_all, "re.S"),
        (flags.verbose, "re.X"),
    ]
    .iter()
    .filter(|(on, _)| *on)
    .map(|(_, f)| *f)
    .collect();
    let quote = if pattern.contains('"') { "'" } else { "\"" };
    let py = if py_flags.is_empty() {
        format!("re.compile(r{quote}{pattern}{quote})")
    } else {
        format!(
            "re.compile(r{quote}{pattern}{quote}, {})",
            py_flags.join(" | ")
        )
    };
    [("Rust", rust), ("JavaScript", js), ("Python", py)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_matches_groups_and_replaces() {
        let text = "2024-01-15 and 2026-12-06";
        let t = trial(
            r"(?P<year>\d{4})-(\d{2})-(\d{2})",
            Flags::default(),
            text,
            Some("$3/$2/${year}"),
        )
        .unwrap();
        assert_eq!(t.found.len(), 2);
        assert_eq!(t.found[1].text, "2026-12-06");
        assert_eq!(t.found[1].start, 15);
        let g = &t.found[0].groups;
        assert_eq!(g[0].name.as_deref(), Some("year"));
        assert_eq!(g[0].found.as_ref().unwrap().2, "2024");
        assert_eq!(g[2].index, 3);
        assert_eq!(t.replaced.as_deref(), Some("15/01/2024 and 06/12/2026"));
        // A group that took no part.
        let t = trial("a(b)?", Flags::default(), "a", None).unwrap();
        assert_eq!(t.found[0].groups[0].found, None);
    }

    #[test]
    fn flags_change_the_matches_and_errors_are_told() {
        let upper = Flags {
            ignore_case: true,
            ..Flags::default()
        };
        assert_eq!(trial("abc", upper, "ABC", None).unwrap().found.len(), 1);
        assert_eq!(
            trial("abc", Flags::default(), "ABC", None)
                .unwrap()
                .found
                .len(),
            0
        );
        let lines = Flags {
            multi_line: true,
            ..Flags::default()
        };
        assert_eq!(trial("^x", lines, "x\nx", None).unwrap().found.len(), 2);
        assert!(trial("(", Flags::default(), "", None).is_err());
        assert!(
            trial("a(?=b)", Flags::default(), "", None).is_err(),
            "no lookahead"
        );
        let many = "a".repeat(MOST + 5);
        let t = trial("a", Flags::default(), &many, None).unwrap();
        assert!(t.cut && t.found.len() == MOST);
        assert_eq!(
            trial("", Flags::default(), "x", None).unwrap(),
            Trial::default()
        );
    }

    #[test]
    fn explains_a_pattern_piece_by_piece() {
        let pieces = explain(r"^(?P<user>[a-z0-9._-]+)@\w+\.(?:com|org){1,2}?$", false).unwrap();
        let whats: Vec<(usize, &What)> = pieces.iter().map(|p| (p.depth, &p.what)).collect();
        assert_eq!(whats[0], (0, &What::Start { line: true }));
        assert_eq!(
            whats[1],
            (
                0,
                &What::Capture {
                    index: 1,
                    name: Some("user".into())
                }
            )
        );
        assert_eq!(
            whats[2],
            (
                1,
                &What::Repeat {
                    min: 1,
                    max: None,
                    lazy: false
                }
            )
        );
        assert_eq!(
            whats[3],
            (
                2,
                &What::OneOf {
                    items: vec![
                        "a–z".into(),
                        "0–9".into(),
                        ".".into(),
                        "_".into(),
                        "-".into()
                    ],
                    not: false
                }
            )
        );
        assert_eq!(whats[4], (0, &What::Text("@".into())));
        assert_eq!(
            whats[6],
            (
                1,
                &What::Perl {
                    kind: 'w',
                    not: false
                }
            )
        );
        assert_eq!(
            whats[7],
            (0, &What::Text(".".into())),
            "an escaped dot is a text"
        );
        assert_eq!(pieces[7].source, r"\.");
        assert!(matches!(
            whats[8].1,
            What::Repeat {
                min: 1,
                max: Some(2),
                lazy: true
            }
        ));
        assert_eq!(whats[9], (1, &What::Group));
        assert_eq!(whats[10], (2, &What::Either(2)));
        assert_eq!(whats[11], (3, &What::Text("com".into())));
        assert_eq!(pieces.last().unwrap().what, What::End { line: true });
        assert!(explain("(", false).is_err());
        // Letters one after the other: one text.
        let p = explain("hello", false).unwrap();
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].source, "hello");
    }

    #[test]
    fn writes_the_pattern_in_code() {
        let flags = Flags {
            ignore_case: true,
            multi_line: true,
            ..Flags::default()
        };
        let [rust, js, py] = snippets(r#"a/"b""#, flags);
        assert_eq!(rust.1, r###"Regex::new(r#"(?im)a/"b""#)"###);
        assert_eq!(js.1, r#"/a\/"b"/gim"#);
        assert_eq!(py.1, r#"re.compile(r'a/"b"', re.I | re.M)"#);
        assert_eq!(
            snippets(r"\d+", Flags::default())[2].1,
            r#"re.compile(r"\d+")"#
        );
    }
}
