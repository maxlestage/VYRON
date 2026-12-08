//! JSON without a language server: the syntax checked (where it goes
//! wrong, and the keys given twice), the text formatted or put on one line
//! (the keys in their order, the numbers and the strings as written, the
//! comments of JSON with comments kept), and the path of the value under
//! the cursor (`users[3].email`).
//!
//! JSON with comments (`.jsonc`, `tsconfig.json`, the settings of editors)
//! accepts `//` and `/* */` comments and a comma before a closing bracket.

use std::path::Path;

/// What is wrong.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// The text ends before the value does.
    End,
    /// A character that cannot be there.
    Unexpected(char),
    /// A string not closed on its line.
    UnclosedString,
    /// `\q`: not an escape of JSON.
    BadEscape,
    /// A control character (a tab, a new line) inside a string.
    ControlInString,
    /// `01`, `1.`, `-`, `.5`, `+1`: not a number of JSON.
    BadNumber,
    /// A word that is not `true`, `false` or `null` (`True`, `undefined`,
    /// a key without quotes).
    BadWord,
    /// A string in single quotes.
    SingleQuotes,
    /// A key that is not a string.
    KeyNotString,
    /// No `:` after a key.
    NoColon,
    /// No `,` between two values.
    NoComma,
    /// A `,` before a closing bracket (allowed in JSON with comments).
    TrailingComma,
    /// A comment, in JSON that does not take them.
    Comment,
    /// A comment that does not end.
    UnclosedComment,
    /// More after the value.
    AfterEnd,
    /// The same key twice in one object: only the last one counts.
    DuplicateKey,
}

impl Fault {
    /// Whether the file still reads (the second key wins): a warning.
    pub fn warning(self) -> bool {
        matches!(self, Fault::DuplicateKey)
    }
}

/// A fault and where it is: characters from the start of the text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// What is wrong.
    pub fault: Fault,
    /// Where it starts.
    pub start: usize,
    /// Where it ends.
    pub end: usize,
    /// The key given twice, or the word not understood.
    pub what: Option<String>,
}

/// Whether a file is JSON with comments, from its name.
pub fn with_comments(path: &Path) -> bool {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let in_dir = |dir: &str| {
        path.parent()
            .and_then(Path::file_name)
            .is_some_and(|d| d.eq_ignore_ascii_case(dir))
    };
    name.ends_with(".jsonc")
        || name.ends_with(".json5")
        || name.ends_with(".code-workspace")
        || name.ends_with(".code-snippets")
        || name.starts_with("tsconfig")
        || name.starts_with("jsconfig")
        || name.starts_with(".eslintrc")
        || name.starts_with(".babelrc")
        || name.starts_with(".swcrc")
        || name == "devcontainer.json"
        || name == ".devcontainer.json"
        || name == "deno.json"
        || name == "biome.json"
        || name == "turbo.json"
        || in_dir(".vscode")
        || in_dir(".zed")
        || in_dir(".devcontainer")
        || in_dir(".vyron")
}

/// A piece of JSON.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tok {
    Open(char),
    Close(char),
    Colon,
    Comma,
    String,
    Number,
    Word,
    LineComment,
    BlockComment,
}

/// A token, where it is (characters), and on which line it starts.
#[derive(Debug, Clone, Copy)]
struct Token {
    tok: Tok,
    start: usize,
    end: usize,
    line: usize,
    /// For a comment: on the same line as what comes before it.
    end_line: usize,
}

/// Cuts the text into tokens; the first fault of writing stops it.
fn tokens(c: &[char], lenient: bool) -> (Vec<Token>, Option<Problem>) {
    let mut out = Vec::new();
    let mut i = 0;
    let mut line = 0;
    let fault = |fault, start, end| Problem {
        fault,
        start,
        end,
        what: None,
    };
    while i < c.len() {
        let ch = c[i];
        let start = i;
        let start_line = line;
        let tok = match ch {
            '\n' => {
                line += 1;
                i += 1;
                continue;
            }
            ' ' | '\t' | '\r' | '\u{FEFF}' => {
                i += 1;
                continue;
            }
            '{' | '[' => {
                i += 1;
                Tok::Open(ch)
            }
            '}' | ']' => {
                i += 1;
                Tok::Close(ch)
            }
            ':' => {
                i += 1;
                Tok::Colon
            }
            ',' => {
                i += 1;
                Tok::Comma
            }
            '"' => {
                i += 1;
                loop {
                    match c.get(i) {
                        None | Some('\n') => {
                            return (out, Some(fault(Fault::UnclosedString, start, i)));
                        }
                        Some('"') => {
                            i += 1;
                            break;
                        }
                        Some('\\') => match c.get(i + 1) {
                            Some('"' | '\\' | '/' | 'b' | 'f' | 'n' | 'r' | 't') => i += 2,
                            Some('u')
                                if c.len() >= i + 6
                                    && c[i + 2..i + 6].iter().all(char::is_ascii_hexdigit) =>
                            {
                                i += 6;
                            }
                            _ => {
                                let end = (i + 2).min(c.len());
                                return (out, Some(fault(Fault::BadEscape, i, end)));
                            }
                        },
                        Some(&x) if (x as u32) < 0x20 => {
                            return (out, Some(fault(Fault::ControlInString, i, i + 1)));
                        }
                        Some(_) => i += 1,
                    }
                }
                Tok::String
            }
            '\'' => {
                let end = c[i + 1..]
                    .iter()
                    .position(|&x| x == '\'' || x == '\n')
                    .map_or(c.len(), |p| i + 2 + p);
                return (
                    out,
                    Some(fault(Fault::SingleQuotes, start, end.min(c.len()))),
                );
            }
            '/' if c.get(i + 1) == Some(&'/') => {
                while i < c.len() && c[i] != '\n' {
                    i += 1;
                }
                if !lenient {
                    return (out, Some(fault(Fault::Comment, start, i)));
                }
                Tok::LineComment
            }
            '/' if c.get(i + 1) == Some(&'*') => {
                i += 2;
                loop {
                    match c.get(i) {
                        None => {
                            return (out, Some(fault(Fault::UnclosedComment, start, start + 2)));
                        }
                        Some('*') if c.get(i + 1) == Some(&'/') => {
                            i += 2;
                            break;
                        }
                        Some('\n') => {
                            line += 1;
                            i += 1;
                        }
                        Some(_) => i += 1,
                    }
                }
                if !lenient {
                    return (out, Some(fault(Fault::Comment, start, i)));
                }
                Tok::BlockComment
            }
            '-' | '0'..='9' | '+' | '.' => {
                while i < c.len() && matches!(c[i], '0'..='9' | '-' | '+' | '.' | 'e' | 'E') {
                    i += 1;
                }
                if !number(&c[start..i]) {
                    return (out, Some(fault(Fault::BadNumber, start, i)));
                }
                Tok::Number
            }
            x if x.is_alphabetic() || x == '_' || x == '$' => {
                while i < c.len() && (c[i].is_alphanumeric() || c[i] == '_' || c[i] == '$') {
                    i += 1;
                }
                let word: String = c[start..i].iter().collect();
                if !matches!(word.as_str(), "true" | "false" | "null") {
                    return (
                        out,
                        Some(Problem {
                            fault: Fault::BadWord,
                            start,
                            end: i,
                            what: Some(word),
                        }),
                    );
                }
                Tok::Word
            }
            x => return (out, Some(fault(Fault::Unexpected(x), start, start + 1))),
        };
        out.push(Token {
            tok,
            start,
            end: i,
            line: start_line,
            end_line: line,
        });
    }
    (out, None)
}

/// Whether the characters are a number as JSON writes them.
fn number(c: &[char]) -> bool {
    let mut i = 0;
    if c.first() == Some(&'-') {
        i += 1;
    }
    match c.get(i) {
        Some('0') => i += 1,
        Some('1'..='9') => {
            while c.get(i).is_some_and(char::is_ascii_digit) {
                i += 1;
            }
        }
        _ => return false,
    }
    if c.get(i) == Some(&'.') {
        i += 1;
        if !c.get(i).is_some_and(char::is_ascii_digit) {
            return false;
        }
        while c.get(i).is_some_and(char::is_ascii_digit) {
            i += 1;
        }
    }
    if matches!(c.get(i), Some('e' | 'E')) {
        i += 1;
        if matches!(c.get(i), Some('+' | '-')) {
            i += 1;
        }
        if !c.get(i).is_some_and(char::is_ascii_digit) {
            return false;
        }
        while c.get(i).is_some_and(char::is_ascii_digit) {
            i += 1;
        }
    }
    i == c.len()
}

/// Reads the value of the tokens, without the comments.
struct Reader<'a> {
    c: &'a [char],
    toks: Vec<Token>,
    at: usize,
    lenient: bool,
    warnings: Vec<Problem>,
}

impl Reader<'_> {
    fn peek(&self) -> Option<Token> {
        self.toks.get(self.at).copied()
    }

    fn end(&self) -> Problem {
        let at = self.c.len();
        Problem {
            fault: Fault::End,
            start: at.saturating_sub(1),
            end: at,
            what: None,
        }
    }

    fn unexpected(&self, t: Token) -> Problem {
        Problem {
            fault: Fault::Unexpected(self.c[t.start]),
            start: t.start,
            end: t.end.min(t.start + 1),
            what: None,
        }
    }

    fn text(&self, t: Token) -> String {
        self.c[t.start..t.end].iter().collect()
    }

    fn value(&mut self) -> Result<(), Problem> {
        let t = self.peek().ok_or_else(|| self.end())?;
        self.at += 1;
        match t.tok {
            Tok::String | Tok::Number | Tok::Word => Ok(()),
            Tok::Open('{') => self.object(),
            Tok::Open(_) => self.array(),
            _ => Err(self.unexpected(t)),
        }
    }

    /// After an item: a `,` then another, or the closing bracket. Whether
    /// the container is over.
    fn after_item(&mut self, close: char) -> Result<bool, Problem> {
        let t = self.peek().ok_or_else(|| self.end())?;
        match t.tok {
            Tok::Close(x) if x == close => {
                self.at += 1;
                Ok(true)
            }
            Tok::Comma => {
                self.at += 1;
                match self.peek() {
                    Some(n) if n.tok == Tok::Close(close) => {
                        if !self.lenient {
                            return Err(Problem {
                                fault: Fault::TrailingComma,
                                start: t.start,
                                end: t.end,
                                what: None,
                            });
                        }
                        self.at += 1;
                        Ok(true)
                    }
                    _ => Ok(false),
                }
            }
            Tok::String | Tok::Number | Tok::Word | Tok::Open(_) => {
                // Two values side by side: the comma is missing just after
                // the first one.
                let before = self.toks[self.at - 1];
                Err(Problem {
                    fault: Fault::NoComma,
                    start: before.end.saturating_sub(1),
                    end: before.end,
                    what: None,
                })
            }
            _ => Err(self.unexpected(t)),
        }
    }

    fn object(&mut self) -> Result<(), Problem> {
        if let Some(t) = self.peek()
            && t.tok == Tok::Close('}')
        {
            self.at += 1;
            return Ok(());
        }
        let mut seen: std::collections::HashMap<String, usize> = Default::default();
        loop {
            let key = self.peek().ok_or_else(|| self.end())?;
            match key.tok {
                Tok::String => {}
                Tok::Close(_) | Tok::Comma | Tok::Colon => return Err(self.unexpected(key)),
                _ => {
                    return Err(Problem {
                        fault: Fault::KeyNotString,
                        start: key.start,
                        end: key.end,
                        what: None,
                    });
                }
            }
            let name = self.text(key);
            if seen.insert(name.clone(), key.start).is_some() {
                self.warnings.push(Problem {
                    fault: Fault::DuplicateKey,
                    start: key.start,
                    end: key.end,
                    what: Some(name),
                });
            }
            self.at += 1;
            match self.peek() {
                Some(t) if t.tok == Tok::Colon => self.at += 1,
                _ => {
                    return Err(Problem {
                        fault: Fault::NoColon,
                        start: key.end.saturating_sub(1),
                        end: key.end,
                        what: None,
                    });
                }
            }
            self.value()?;
            if self.after_item('}')? {
                return Ok(());
            }
        }
    }

    fn array(&mut self) -> Result<(), Problem> {
        if let Some(t) = self.peek()
            && t.tok == Tok::Close(']')
        {
            self.at += 1;
            return Ok(());
        }
        loop {
            self.value()?;
            if self.after_item(']')? {
                return Ok(());
            }
        }
    }
}

/// The faults of a JSON text: the first error, if any, then the warnings
/// found before it. `lenient`: JSON with comments.
pub fn check(text: &str, lenient: bool) -> Vec<Problem> {
    let c: Vec<char> = text.chars().collect();
    let (toks, fault) = tokens(&c, lenient);
    let mut reader = Reader {
        c: &c,
        toks: toks
            .into_iter()
            .filter(|t| !matches!(t.tok, Tok::LineComment | Tok::BlockComment))
            .collect(),
        at: 0,
        lenient,
        warnings: Vec::new(),
    };
    let mut out = Vec::new();
    // An empty file is left alone.
    if reader.toks.is_empty() && fault.is_none() {
        return out;
    }
    match reader.value() {
        Err(e) => {
            // A fault of writing comes first in the text, unless the
            // reading went wrong before it.
            match fault {
                Some(f) if f.start <= e.start || e.fault == Fault::End => out.push(f),
                _ => out.push(e),
            }
        }
        Ok(()) => {
            if let Some(f) = fault {
                out.push(f);
            } else if let Some(t) = reader.peek() {
                out.push(Problem {
                    fault: Fault::AfterEnd,
                    start: t.start,
                    end: t.end,
                    what: None,
                });
            }
        }
    }
    out.extend(reader.warnings);
    out
}

/// The text formatted: one key or item a line, indented by `indent`, the
/// empty `{}` and `[]` kept on one line, the comments of JSON with
/// comments kept where they were. The first error if it is not JSON.
pub fn format(text: &str, indent: &str, lenient: bool) -> Result<String, Problem> {
    if let Some(e) = check(text, lenient)
        .into_iter()
        .find(|p| !p.fault.warning())
    {
        return Err(e);
    }
    let c: Vec<char> = text.chars().collect();
    let (toks, _) = tokens(&c, lenient);
    let mut out = String::with_capacity(text.len() + text.len() / 4);
    let mut depth = 0usize;
    let newline = |out: &mut String, depth: usize| {
        out.push('\n');
        for _ in 0..depth {
            out.push_str(indent);
        }
    };
    let trim = |out: &mut String| {
        let kept = out.trim_end_matches([' ', '\t', '\n']).len();
        out.truncate(kept);
    };
    let mut last_line = None::<usize>;
    for (k, t) in toks.iter().enumerate() {
        let piece: String = c[t.start..t.end].iter().collect();
        match t.tok {
            Tok::Open(open) => {
                let close = if open == '{' { '}' } else { ']' };
                let empty = toks.get(k + 1).is_some_and(|n| n.tok == Tok::Close(close));
                out.push(open);
                depth += 1;
                if !empty {
                    newline(&mut out, depth);
                }
            }
            Tok::Close(close) => {
                depth = depth.saturating_sub(1);
                let empty = k > 0 && matches!(toks[k - 1].tok, Tok::Open(_));
                if !empty {
                    trim(&mut out);
                    newline(&mut out, depth);
                }
                out.push(close);
            }
            Tok::Colon => out.push_str(": "),
            Tok::Comma => {
                out.push(',');
                newline(&mut out, depth);
            }
            Tok::String | Tok::Number | Tok::Word => out.push_str(&piece),
            Tok::LineComment | Tok::BlockComment => {
                let trailing = last_line == Some(t.line) && !out.is_empty();
                if trailing {
                    trim(&mut out);
                    out.push(' ');
                } else if !out.trim_end_matches([' ', '\t']).ends_with('\n') && !out.is_empty() {
                    trim(&mut out);
                    newline(&mut out, depth);
                }
                out.push_str(piece.trim_end());
                let next_on_line = toks.get(k + 1).is_some_and(|n| n.line == t.end_line);
                if t.tok == Tok::LineComment || !next_on_line {
                    newline(&mut out, depth);
                } else {
                    out.push(' ');
                }
            }
        }
        last_line = Some(t.end_line);
    }
    trim(&mut out);
    out.push('\n');
    Ok(out)
}

/// The text on one line, without spaces or comments. The first error if
/// it is not JSON.
pub fn minify(text: &str, lenient: bool) -> Result<String, Problem> {
    if let Some(e) = check(text, lenient)
        .into_iter()
        .find(|p| !p.fault.warning())
    {
        return Err(e);
    }
    let c: Vec<char> = text.chars().collect();
    let (toks, _) = tokens(&c, lenient);
    let mut out = String::with_capacity(text.len());
    let kept: Vec<&Token> = toks
        .iter()
        .filter(|t| !matches!(t.tok, Tok::LineComment | Tok::BlockComment))
        .collect();
    for (k, t) in kept.iter().enumerate() {
        // A comma before a closing bracket goes.
        if t.tok == Tok::Comma
            && kept
                .get(k + 1)
                .is_some_and(|n| matches!(n.tok, Tok::Close(_)))
        {
            continue;
        }
        out.extend(&c[t.start..t.end]);
    }
    Ok(out)
}

/// A value read, for sorting: its keys and items, the rest as written.
enum Node {
    Object(Vec<(String, Node)>),
    Array(Vec<Node>),
    Leaf(String),
}

/// Reads the value that starts at `toks[*i]`.
fn node(toks: &[&Token], c: &[char], i: &mut usize) -> Option<Node> {
    let text = |t: &Token| c[t.start..t.end].iter().collect::<String>();
    let t = toks.get(*i)?;
    *i += 1;
    match t.tok {
        Tok::Open('{') => {
            let mut members = Vec::new();
            while toks.get(*i)?.tok != Tok::Close('}') {
                let key = text(toks.get(*i)?);
                *i += 2; // The key and its colon.
                members.push((key, node(toks, c, i)?));
                if toks.get(*i)?.tok == Tok::Comma {
                    *i += 1;
                }
            }
            *i += 1;
            Some(Node::Object(members))
        }
        Tok::Open(_) => {
            let mut items = Vec::new();
            while toks.get(*i)?.tok != Tok::Close(']') {
                items.push(node(toks, c, i)?);
                if toks.get(*i)?.tok == Tok::Comma {
                    *i += 1;
                }
            }
            *i += 1;
            Some(Node::Array(items))
        }
        _ => Some(Node::Leaf(text(t))),
    }
}

/// Writes a value on one line, the keys of each object sorted.
fn write_sorted(n: Node, out: &mut String) {
    match n {
        Node::Object(mut members) => {
            // Stable: keys written twice keep their order.
            members.sort_by(|a, b| a.0.cmp(&b.0));
            out.push('{');
            for (k, (key, value)) in members.into_iter().enumerate() {
                if k > 0 {
                    out.push(',');
                }
                out.push_str(&key);
                out.push(':');
                write_sorted(value, out);
            }
            out.push('}');
        }
        Node::Array(items) => {
            out.push('[');
            for (k, item) in items.into_iter().enumerate() {
                if k > 0 {
                    out.push(',');
                }
                write_sorted(item, out);
            }
            out.push(']');
        }
        Node::Leaf(text) => out.push_str(&text),
    }
}

/// The text on one line, the keys of every object in alphabetical order
/// (arrays keep theirs). None when it holds comments, which would have
/// no place left; the first error if it is not JSON.
pub fn sort_keys(text: &str, lenient: bool) -> Result<Option<String>, Problem> {
    if let Some(e) = check(text, lenient)
        .into_iter()
        .find(|p| !p.fault.warning())
    {
        return Err(e);
    }
    let c: Vec<char> = text.chars().collect();
    let (toks, _) = tokens(&c, lenient);
    if toks
        .iter()
        .any(|t| matches!(t.tok, Tok::LineComment | Tok::BlockComment))
    {
        return Ok(None);
    }
    let toks: Vec<&Token> = toks.iter().collect();
    let mut i = 0;
    let mut out = String::with_capacity(text.len());
    if let Some(n) = node(&toks, &c, &mut i) {
        write_sorted(n, &mut out);
    }
    Ok(Some(out))
}

/// Whether a JSON text is crammed on too few lines to be read: worth
/// formatting.
pub fn crammed(text: &str) -> bool {
    let start = text.trim_start();
    if !(start.starts_with('{') || start.starts_with('[')) {
        return false;
    }
    let longest = text.lines().map(|l| l.chars().count()).max().unwrap_or(0);
    longest > 400 && text.lines().count() < text.len() / 120 + 2
}

/// A step of the path to a value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// A key of an object.
    Key(String),
    /// An item of an array.
    Index(usize),
}

/// The path to the value at a place of the text (characters), from the
/// top: `[Key("users"), Index(3), Key("email")]`. Read up to there only,
/// so the rest of the text may be wrong.
pub fn path_at(text: &str, at: usize) -> Vec<Step> {
    enum Frame {
        Object(Option<String>),
        Array(usize),
    }
    let c: Vec<char> = text.chars().collect();
    let (toks, _) = tokens(&c, true);
    let mut stack: Vec<Frame> = Vec::new();
    for (k, t) in toks.iter().enumerate() {
        if t.start >= at {
            break;
        }
        match t.tok {
            Tok::Open('{') => stack.push(Frame::Object(None)),
            Tok::Open(_) => stack.push(Frame::Array(0)),
            Tok::Close(_) => {
                if t.end <= at {
                    stack.pop();
                }
            }
            // A key: the path is that of its value, from the key on.
            Tok::String if toks.get(k + 1).is_some_and(|n| n.tok == Tok::Colon) => {
                if let Some(Frame::Object(key)) = stack.last_mut() {
                    let raw: String = c[t.start..t.end].iter().collect();
                    *key = Some(unescape(&raw));
                }
            }
            Tok::Comma => match stack.last_mut() {
                Some(Frame::Array(i)) => *i += 1,
                Some(Frame::Object(key)) => *key = None,
                None => {}
            },
            _ => {}
        }
    }
    let mut out = Vec::new();
    for frame in stack {
        match frame {
            Frame::Object(Some(key)) => out.push(Step::Key(key)),
            Frame::Object(None) => break,
            Frame::Array(i) => out.push(Step::Index(i)),
        }
    }
    out
}

/// A string of JSON (with its quotes) as the text it stands for.
fn unescape(raw: &str) -> String {
    let inner = raw
        .strip_prefix('"')
        .and_then(|r| r.strip_suffix('"'))
        .unwrap_or(raw);
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('b') => out.push('\u{8}'),
            Some('f') => out.push('\u{c}'),
            Some('u') => {
                let hex: String = chars.by_ref().take(4).collect();
                if let Some(x) = u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                    out.push(x);
                }
            }
            Some(x) => out.push(x),
            None => {}
        }
    }
    out
}

/// A path as JavaScript reads it: `users[3].email`, `["a key"].id`.
pub fn path_text(path: &[Step]) -> String {
    let mut out = String::new();
    for step in path {
        match step {
            Step::Index(i) => out.push_str(&format!("[{i}]")),
            Step::Key(k) => {
                let plain = !k.is_empty()
                    && !k.starts_with(|c: char| c.is_ascii_digit())
                    && k.chars()
                        .all(|c| c.is_alphanumeric() || c == '_' || c == '$');
                if plain {
                    if !out.is_empty() {
                        out.push('.');
                    }
                    out.push_str(k);
                } else {
                    let quoted = k.replace('\\', "\\\\").replace('"', "\\\"");
                    out.push_str(&format!("[\"{quoted}\"]"));
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn first(text: &str, lenient: bool) -> Option<(Fault, String)> {
        let c: Vec<char> = text.chars().collect();
        check(text, lenient)
            .into_iter()
            .next()
            .map(|p| (p.fault, c[p.start..p.end].iter().collect()))
    }

    #[test]
    fn says_where_json_goes_wrong() {
        assert_eq!(
            first(r#"{"a": [1, 2, {"b": null}], "c": "é\n"}"#, false),
            None
        );
        assert_eq!(first("", false), None);
        assert_eq!(first("  42  ", false), None);
        assert_eq!(
            first("{\"a\": 1,}", false),
            Some((Fault::TrailingComma, ",".into()))
        );
        assert_eq!(first("{\"a\": 1,}", true), None);
        assert_eq!(
            first("{\"a\" 1}", false),
            Some((Fault::NoColon, "\"".into()))
        );
        assert_eq!(
            first("{\"a\": 1 \"b\": 2}", false),
            Some((Fault::NoComma, "1".into()))
        );
        assert_eq!(
            first("[1, 2\n, 3]\n{", false),
            Some((Fault::AfterEnd, "{".into()))
        );
        assert_eq!(
            first("{name: 1}", false),
            Some((Fault::BadWord, "name".into()))
        );
        assert_eq!(
            first("{'a': 1}", false),
            Some((Fault::SingleQuotes, "'a'".into()))
        );
        assert_eq!(
            first("[True]", false),
            Some((Fault::BadWord, "True".into()))
        );
        assert_eq!(first("[01]", false), Some((Fault::BadNumber, "01".into())));
        assert_eq!(first("[1.]", false), Some((Fault::BadNumber, "1.".into())));
        assert_eq!(first("[-]", false), Some((Fault::BadNumber, "-".into())));
        assert_eq!(first("[1e5, -0.5E-3, 0]", false), None);
        assert_eq!(
            first("[\"a\\qb\"]", false),
            Some((Fault::BadEscape, "\\q".into()))
        );
        assert_eq!(
            first("[\"open\n\"]", false),
            Some((Fault::UnclosedString, "\"open".into()))
        );
        assert_eq!(
            first("[\"a\tb\"]", false),
            Some((Fault::ControlInString, "\t".into()))
        );
        assert_eq!(
            first("// settings\n{\"a\": 1}", false),
            Some((Fault::Comment, "// settings".into()))
        );
        assert_eq!(first("// settings\n{\"a\": /* one */ 1}", true), None);
        assert_eq!(
            first("{\"a\": [1, 2}", false),
            Some((Fault::Unexpected('}'), "}".into()))
        );
        assert_eq!(first("{\"a\": [1, 2", false).map(|f| f.0), Some(Fault::End));
        // A key given twice: the file reads, but the first value is lost.
        let found = check("{\"id\": 1, \"name\": \"a\", \"id\": 2}", false);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].fault, Fault::DuplicateKey);
        assert!(found[0].fault.warning());
        assert_eq!(found[0].what.as_deref(), Some("\"id\""));
        assert_eq!(found[0].start, 23);
    }

    #[test]
    fn formats_json_as_written() {
        let text = r#"{"name":"shop","price":-12.50e3,"tags":["a","b"],"empty":{},"none":[],"deep":{"list":[1,{"x":true}]},"s":"a\"bé"}"#;
        let out = format(text, "  ", false).unwrap();
        assert_eq!(
            out,
            r#"{
  "name": "shop",
  "price": -12.50e3,
  "tags": [
    "a",
    "b"
  ],
  "empty": {},
  "none": [],
  "deep": {
    "list": [
      1,
      {
        "x": true
      }
    ]
  },
  "s": "a\"bé"
}
"#
        );
        // Formatting what is formatted changes nothing.
        assert_eq!(format(&out, "  ", false).unwrap(), out);
        // On one line again, as it was.
        assert_eq!(minify(&out, false).unwrap(), text);
        // With tabs.
        assert_eq!(
            format("[1,[2]]", "\t", false).unwrap(),
            "[\n\t1,\n\t[\n\t\t2\n\t]\n]\n"
        );
        // Not JSON: nothing changes, the error is given.
        assert_eq!(
            format("{\"a\":}", "  ", false).unwrap_err().fault,
            Fault::Unexpected('}')
        );
    }

    #[test]
    fn keeps_the_comments_of_json_with_comments() {
        let text = "// The settings\n{\"a\": 1, // the first\n/* the second */\n\"b\": [2,],\n}";
        let out = format(text, "  ", true).unwrap();
        assert_eq!(
            out,
            "// The settings\n{\n  \"a\": 1, // the first\n  /* the second */\n  \"b\": [\n    2,\n  ],\n}\n"
        );
        assert_eq!(format(&out, "  ", true).unwrap(), out);
        assert_eq!(minify(text, true).unwrap(), "{\"a\":1,\"b\":[2]}");
        assert!(with_comments(Path::new("/p/tsconfig.json")));
        assert!(with_comments(Path::new("/p/.vscode/settings.json")));
        assert!(with_comments(Path::new("/p/data.jsonc")));
        assert!(!with_comments(Path::new("/p/package.json")));
    }

    #[test]
    fn finds_the_path_under_the_cursor() {
        let text =
            "{\"users\": [{\"id\": 1}, {\"id\": 2, \"e-mail\": \"x@example.com\"}], \"n\": 3}";
        let at = |needle: &str| text.find(needle).unwrap() + 1;
        assert_eq!(
            path_at(text, at("x@example")),
            vec![
                Step::Key("users".into()),
                Step::Index(1),
                Step::Key("e-mail".into())
            ]
        );
        assert_eq!(
            path_text(&path_at(text, at("x@example"))),
            "users[1][\"e-mail\"]"
        );
        assert_eq!(path_text(&path_at(text, at("1}"))), "users[0].id");
        assert_eq!(path_text(&path_at(text, at("3}"))), "n");
        assert_eq!(path_at(text, 0), vec![]);
        // On a key: the path of its value.
        assert_eq!(
            path_text(&path_at(text, text.find("\"n\"").unwrap() + 1)),
            "n"
        );
        assert_eq!(path_text(&path_at("[[0, [5, 6]]]", 9)), "[0][1][1]");
    }

    #[test]
    fn knows_json_crammed_on_one_line() {
        let long: String = format!(
            "{{\"items\":[{}]}}",
            (0..60)
                .map(|i| format!("{{\"id\":{i}}}"))
                .collect::<Vec<_>>()
                .join(",")
        );
        assert!(crammed(&long));
        assert!(!crammed(&format(&long, "  ", false).unwrap()));
        assert!(!crammed("{\"a\": 1}"));
        assert!(!crammed(&"x".repeat(2000)));
    }

    #[test]
    fn keys_are_sorted_at_every_depth() {
        let text = r#"{"name": "Nora Petit", "age": 31, "tags": ["b", "a"], "address": {"zip": "75001", "city": "Paris",}}"#;
        assert_eq!(
            sort_keys(text, true).unwrap().as_deref(),
            Some(
                r#"{"address":{"city":"Paris","zip":"75001"},"age":31,"name":"Nora Petit","tags":["b","a"]}"#
            )
        );
        assert_eq!(
            sort_keys("[3, 1]", false).unwrap().as_deref(),
            Some("[3,1]")
        );
        assert_eq!(
            sort_keys("{\"b\": 1, // two\n\"a\": 2}", true).unwrap(),
            None,
            "comments"
        );
        assert!(sort_keys("{\"a\": }", false).is_err());
    }
}
