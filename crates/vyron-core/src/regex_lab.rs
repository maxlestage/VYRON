//! Regex Lab: a regular expression tried on a text — its matches and
//! groups, what a replacement gives — and read piece by piece, to be
//! explained in words. The syntax is that of the `regex` crate (that of
//! the search of VYRON): no lookaround, no backreference.

use regex::RegexBuilder;
use regex_syntax::ast::{
    self, Assertion, AssertionKind, Ast, ClassAsciiKind, ClassPerlKind, ClassSet, ClassSetItem,
    ClassUnicode, ClassUnicodeKind, Flag, FlagsItemKind, GroupKind, Literal, LiteralKind,
    RepetitionKind, RepetitionRange,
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
        let whole = caps.get_match();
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

/// The scripts JavaScript wants named as such: `\p{Script=Greek}`.
const SCRIPTS: &[&str] = &[
    "Arabic",
    "Armenian",
    "Bengali",
    "Cyrillic",
    "Devanagari",
    "Georgian",
    "Greek",
    "Han",
    "Hangul",
    "Hebrew",
    "Hiragana",
    "Katakana",
    "Latin",
    "Tamil",
    "Thai",
];

/// The categories and properties with the same name in JavaScript.
const PROPERTIES: &[&str] = &[
    "L",
    "Lu",
    "Ll",
    "Lt",
    "Lm",
    "Lo",
    "M",
    "Mn",
    "Mc",
    "Me",
    "N",
    "Nd",
    "Nl",
    "No",
    "P",
    "Pc",
    "Pd",
    "Ps",
    "Pe",
    "Pi",
    "Pf",
    "Po",
    "S",
    "Sm",
    "Sc",
    "Sk",
    "So",
    "Z",
    "Zs",
    "Zl",
    "Zp",
    "Letter",
    "Uppercase_Letter",
    "Lowercase_Letter",
    "Mark",
    "Number",
    "Decimal_Number",
    "Punctuation",
    "Symbol",
    "Separator",
    "Alphabetic",
    "Uppercase",
    "Lowercase",
    "White_Space",
    "Emoji",
];

/// Writes a pattern read by [`ast`] as JavaScript has it. An error is the
/// part it has no known equivalent for.
struct JavaScript<'a> {
    pattern: &'a str,
    /// The flags, those set at the start of the pattern with them.
    flags: Flags,
    /// Where those were set: `(?i)` at the start.
    start: Option<ast::Span>,
    /// Whether it needs the `u` flag.
    unicode: bool,
    out: String,
}

impl JavaScript<'_> {
    /// The part of the pattern that cannot be written.
    fn no(&self, span: &ast::Span) -> Result<(), String> {
        Err(source(self.pattern, span))
    }

    /// Takes the flags set at the very start, for the whole pattern:
    /// JavaScript has no others.
    fn leading_flags(&mut self, ast: &Ast) {
        let set = match ast {
            Ast::Flags(set) => set,
            Ast::Concat(c) if !c.asts.is_empty() => return self.leading_flags(&c.asts[0]),
            Ast::Alternation(a) if !a.asts.is_empty() => return self.leading_flags(&a.asts[0]),
            _ => return,
        };
        let mut flags = self.flags;
        for item in &set.flags.items {
            match item.kind {
                FlagsItemKind::Flag(Flag::CaseInsensitive) => flags.ignore_case = true,
                FlagsItemKind::Flag(Flag::MultiLine) => flags.multi_line = true,
                FlagsItemKind::Flag(Flag::DotMatchesNewLine) => flags.dot_all = true,
                FlagsItemKind::Flag(Flag::IgnoreWhitespace) => {}
                _ => return,
            }
        }
        self.flags = flags;
        self.start = Some(set.span);
    }

    /// A character, alone or `in_class`.
    fn character(&mut self, l: &Literal, in_class: bool) {
        // What has a meaning there; a slash ends the whole pattern.
        let special = if in_class {
            matches!(l.c, '\\' | ']' | '[' | '/')
        } else {
            "\\^$.*+?()[]{}|/".contains(l.c)
        };
        let typed = source(self.pattern, &l.span);
        match l.c {
            c if u32::from(c) > 0xffff => {
                self.unicode = true;
                if l.kind == LiteralKind::Verbatim {
                    self.out.push(c);
                } else {
                    self.out.push_str(&format!("\\u{{{:x}}}", u32::from(c)));
                }
            }
            c if special => self.out.extend(['\\', c]),
            // Written by its code, as JavaScript can read it.
            _ if matches!(
                typed.as_bytes(),
                [b'\\', b'x', _, _] | [b'\\', b'u', _, _, _, _]
            ) && !typed.contains('{') =>
            {
                self.out.push_str(&typed);
            }
            '\t' => self.out.push_str("\\t"),
            '\n' => self.out.push_str("\\n"),
            '\r' => self.out.push_str("\\r"),
            c if c.is_control() || matches!(c, '\u{2028}' | '\u{2029}') => {
                self.out.push_str(&format!("\\u{:04x}", u32::from(c)));
            }
            c => self.out.push(c),
        }
    }

    /// `\p{…}`.
    fn property(&mut self, u: &ClassUnicode) -> Result<(), String> {
        let name = match &u.kind {
            ClassUnicodeKind::OneLetter(c) => c.to_string(),
            ClassUnicodeKind::Named(n) => n.clone(),
            ClassUnicodeKind::NamedValue { .. } => return self.no(&u.span),
        };
        let same = |list: &[&'static str]| {
            let found = list.iter().find(|p| p.eq_ignore_ascii_case(&name));
            found.copied()
        };
        let written = if let Some(p) = same(PROPERTIES) {
            p.to_owned()
        } else if let Some(s) = same(SCRIPTS) {
            format!("Script={s}")
        } else {
            return self.no(&u.span);
        };
        self.unicode = true;
        let letter = if u.is_negated() { 'P' } else { 'p' };
        self.out.push_str(&format!("\\{letter}{{{written}}}"));
        Ok(())
    }

    /// What is between the brackets of a class. `edge` when it is the first
    /// or the last thing there: a dash is then only a dash.
    fn item(&mut self, item: &ClassSetItem, edge: bool) -> Result<(), String> {
        match item {
            ClassSetItem::Empty(_) => {}
            ClassSetItem::Literal(l) if l.c == '-' && !edge => self.out.push_str("\\-"),
            // Right after the bracket, it would mean anything but the rest.
            ClassSetItem::Literal(l) if l.c == '^' && self.out.ends_with('[') => {
                self.out.push_str("\\^");
            }
            ClassSetItem::Literal(l) => self.character(l, true),
            ClassSetItem::Range(r) => {
                for (l, dash) in [(&r.start, "-"), (&r.end, "")] {
                    if matches!(l.c, '-' | '^') {
                        self.out.extend(['\\', l.c]);
                    } else {
                        self.character(l, true);
                    }
                    self.out.push_str(dash);
                }
            }
            ClassSetItem::Ascii(a) if !a.negated => self.out.push_str(match a.kind {
                ClassAsciiKind::Alnum => "0-9A-Za-z",
                ClassAsciiKind::Alpha => "A-Za-z",
                ClassAsciiKind::Ascii => r"\x00-\x7f",
                ClassAsciiKind::Blank => r"\t ",
                ClassAsciiKind::Cntrl => r"\x00-\x1f\x7f",
                ClassAsciiKind::Digit => "0-9",
                ClassAsciiKind::Graph => "!-~",
                ClassAsciiKind::Lower => "a-z",
                ClassAsciiKind::Print => " -~",
                ClassAsciiKind::Punct => r"!-\/:-@\[-`{-~",
                ClassAsciiKind::Space => r"\t\n\v\f\r ",
                ClassAsciiKind::Upper => "A-Z",
                ClassAsciiKind::Word => "0-9A-Za-z_",
                ClassAsciiKind::Xdigit => "0-9A-Fa-f",
            }),
            ClassSetItem::Ascii(a) => return self.no(&a.span),
            ClassSetItem::Unicode(u) => self.property(u)?,
            ClassSetItem::Perl(p) => self.out.push_str(&source(self.pattern, &p.span)),
            // JavaScript has no class in a class: this one is opened.
            ClassSetItem::Bracketed(b) if !b.negated => match &b.kind {
                ClassSet::Item(inner) => self.item(inner, false)?,
                ClassSet::BinaryOp(op) => return self.no(&op.span),
            },
            ClassSetItem::Bracketed(b) => return self.no(&b.span),
            ClassSetItem::Union(u) => {
                for (i, inner) in u.items.iter().enumerate() {
                    let ends = i == 0 || i + 1 == u.items.len();
                    self.item(inner, edge && ends)?;
                }
            }
        }
        Ok(())
    }

    fn write(&mut self, ast: &Ast) -> Result<(), String> {
        match ast {
            Ast::Empty(_) => {}
            Ast::Flags(f) if self.start.as_ref() == Some(&f.span) => {}
            Ast::Flags(f) => return self.no(&f.span),
            Ast::Literal(l) => self.character(l, false),
            Ast::Dot(_) => self.out.push('.'),
            Ast::Assertion(a) => self.out.push_str(match a.kind {
                AssertionKind::StartLine => "^",
                AssertionKind::EndLine => "$",
                AssertionKind::StartText if !self.flags.multi_line => "^",
                AssertionKind::EndText if !self.flags.multi_line => "$",
                AssertionKind::StartText => r"(?<![\s\S])",
                AssertionKind::EndText => r"(?![\s\S])",
                AssertionKind::WordBoundary => r"\b",
                AssertionKind::NotWordBoundary => r"\B",
                _ => return self.no(&a.span),
            }),
            Ast::ClassPerl(p) => self.out.push_str(&source(self.pattern, &p.span)),
            Ast::ClassUnicode(u) => self.property(u)?,
            Ast::ClassBracketed(b) => {
                self.out.push_str(if b.negated { "[^" } else { "[" });
                match &b.kind {
                    ClassSet::Item(item) => self.item(item, true)?,
                    ClassSet::BinaryOp(op) => return self.no(&op.span),
                }
                self.out.push(']');
            }
            Ast::Repetition(r) => {
                // JavaScript repeats neither a repetition nor an edge.
                let wrap = matches!(*r.ast, Ast::Repetition(_) | Ast::Assertion(_));
                self.out.push_str(if wrap { "(?:" } else { "" });
                self.write(&r.ast)?;
                self.out.push_str(if wrap { ")" } else { "" });
                self.out.push_str(&match &r.op.kind {
                    RepetitionKind::ZeroOrOne => "?".to_owned(),
                    RepetitionKind::ZeroOrMore => "*".to_owned(),
                    RepetitionKind::OneOrMore => "+".to_owned(),
                    RepetitionKind::Range(RepetitionRange::Exactly(n)) => format!("{{{n}}}"),
                    RepetitionKind::Range(RepetitionRange::AtLeast(n)) => format!("{{{n},}}"),
                    RepetitionKind::Range(RepetitionRange::Bounded(a, b)) => {
                        format!("{{{a},{b}}}")
                    }
                });
                self.out.push_str(if r.greedy { "" } else { "?" });
            }
            Ast::Group(g) => {
                match &g.kind {
                    GroupKind::CaptureIndex(_) => self.out.push('('),
                    // Its names hold no dot nor bracket.
                    GroupKind::CaptureName { name, .. }
                        if name
                            .name
                            .chars()
                            .all(|c| c == '_' || c.is_ascii_digit() || c.is_alphabetic()) =>
                    {
                        self.out.push_str(&format!("(?<{}>", name.name));
                    }
                    GroupKind::NonCapturing(f) if f.items.is_empty() => self.out.push_str("(?:"),
                    _ => return self.no(&g.span),
                }
                self.write(&g.ast)?;
                self.out.push(')');
            }
            Ast::Alternation(a) => {
                for (i, one) in a.asts.iter().enumerate() {
                    self.out.push_str(if i == 0 { "" } else { "|" });
                    self.write(one)?;
                }
            }
            Ast::Concat(c) => {
                for one in &c.asts {
                    self.write(one)?;
                }
            }
        }
        Ok(())
    }
}

/// The pattern in JavaScript: its groups named as there, without the spaces
/// and comments of `x`, which it does not have. The error is the part of
/// the pattern it has no known equivalent for.
pub fn javascript(pattern: &str, flags: Flags) -> Result<String, String> {
    let read = ast::parse::ParserBuilder::new()
        .ignore_whitespace(flags.verbose)
        .build()
        .parse(pattern);
    let Ok(ast) = read else {
        // Not a pattern yet: as it is typed.
        let letters = flags.letters().replace('x', "");
        return Ok(format!("/{}/g{letters}", pattern.replace('/', "\\/")));
    };
    let mut js = JavaScript {
        pattern,
        flags,
        start: None,
        unicode: false,
        out: String::new(),
    };
    js.leading_flags(&ast);
    js.write(&ast)?;
    let letters = js.flags.letters().replace('x', "");
    let unicode = if js.unicode { "u" } else { "" };
    // Nothing between the slashes would be a comment.
    let body = if js.out.is_empty() { "(?:)" } else { &js.out };
    Ok(format!("/{body}/g{letters}{unicode}"))
}

/// How to write the pattern in code: Rust, JavaScript, Python. Nothing for
/// JavaScript when it cannot be: [`javascript`] says why.
pub fn snippets(pattern: &str, flags: Flags) -> [(&'static str, String); 3] {
    let inline = if flags == Flags::default() {
        String::new()
    } else {
        format!("(?{})", flags.letters())
    };
    let hashes = if pattern.contains('"') { "#" } else { "" };
    let rust = format!("Regex::new(r{hashes}\"{inline}{pattern}\"{hashes})");
    let js = javascript(pattern, flags).unwrap_or_default();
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

    /// The pattern as JavaScript has it, with these flags.
    fn js(pattern: &str, letters: &str) -> String {
        let flags = Flags {
            ignore_case: letters.contains('i'),
            multi_line: letters.contains('m'),
            dot_all: letters.contains('s'),
            verbose: letters.contains('x'),
        };
        let [_, js, _] = snippets(pattern, flags);
        js.1
    }

    #[test]
    fn the_named_groups_are_written_as_javascript_has_them() {
        assert_eq!(
            js(r"(?P<year>\d{4})-(?<m>\d\d)", ""),
            r"/(?<year>\d{4})-(?<m>\d\d)/g"
        );
        // A text that only looks like a group.
        assert_eq!(js(r"\(\?P<year>", ""), r"/\(\?P<year>/g");
    }

    #[test]
    fn the_spaces_and_comments_of_a_pattern_are_left_out_of_javascript() {
        assert_eq!(
            js("(\\d+) \\  [a-z \\# _]{2, 3}? # a/b\n | \\# $", "xi"),
            r"/(\d+) [a-z#_]{2,3}?|#$/gi"
        );
        assert_eq!(js("# nothing", "x"), "/(?:)/g");
    }

    #[test]
    fn javascript_gets_what_it_can_say_and_the_rest_is_told() {
        for (pattern, letters, expected) in [
            // Flags at the start are for the whole pattern.
            ("(?ix) a b | c", "", "/ab|c/gi"),
            (r"\A\w+\z", "", r"/^\w+$/g"),
            (r"\A\w+\z", "m", r"/(?<![\s\S])\w+(?![\s\S])/gm"),
            (
                r"\p{Lu}\pL\P{greek}",
                "",
                r"/\p{Lu}\p{L}\P{Script=Greek}/gu",
            ),
            (r"\x{41}\x41\u{1F600}", "", r"/A\x41\u{1f600}/gu"),
            (
                r"[\]/^a-z_-][^-\w][+\-*]",
                "",
                r"/[\]\/^a-z_-][^-\w][+\-*]/g",
            ),
            ("[[:alpha:][0-9-]_]", "", r"/[A-Za-z0-9\-_]/g"),
            (r"[[\^a]b]", "", r"/[\^ab]/g"),
            (r"a\/b\-c\#", "", r"/a\/b-c#/g"),
            (
                "(?:a+)+^*(a{2}){3,}?b{1,2}{3}",
                "",
                "/(?:a+)+(?:^)*(a{2}){3,}?(?:b{1,2}){3}/g",
            ),
        ] {
            assert_eq!(js(pattern, letters), expected, "{pattern}");
        }
        for (pattern, part) in [
            ("[a-z&&[^aeiou]]", "a-z&&[^aeiou]"),
            ("a(?i)b", "(?i)"),
            ("a(?i:b)c", "(?i:b)"),
            (r"\b{start}a", r"\b{start}"),
            (r"\p{Osage}", r"\p{Osage}"),
            ("(?<a.b>c)", "(?<a.b>c)"),
        ] {
            let told = javascript(pattern, Flags::default());
            assert_eq!(told, Err(part.to_owned()), "{pattern}");
            assert_eq!(js(pattern, ""), "", "{pattern}");
        }
    }
}
