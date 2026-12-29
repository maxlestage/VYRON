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
use vyron_editor::TextVersion;

mod kind;
mod shell;
pub use kind::Kind;
pub use shell::Shell;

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
    /// A string where a backslash is only a backslash, closed by this.
    Raw(&'static str),
    /// A block of code in Markdown, in this language.
    Fence(Option<Language>),
    /// A string or a heredoc of the shell.
    Shell(Shell),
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
    pub version: TextVersion,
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
    pub fn follow(&mut self, version: TextVersion, text: &vyron_editor::Rope) {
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

/// Whether the word of a line is one of Rythme there, and not a name: these six
/// came after programs that use them as names (`break = 5`, `requires(x)`).
fn is_at_its_place(word: &str, before: &[char], after: &[char]) -> bool {
    let last = before.iter().rev().find(|c| !c.is_whitespace());
    let spaced = after.first().is_some_and(|c| c.is_whitespace());
    let next = after.iter().position(|c| !c.is_whitespace());
    let rest = next.map_or(&[][..], |at| &after[at..]);
    match word {
        // `requires n > 0`, alone on its line.
        "requires" | "ensures" | "invariant" => {
            let begins = |c: &char| is_ident(*c) || "\"[(".contains(*c);
            let value = match rest {
                ['-', second, ..] => is_ident(*second) || *second == '(',
                _ => rest.first().is_some_and(begins),
            };
            last.is_none() && spaced && value
        }
        // `type Age = Age(value: Int) where value >= 0`.
        "where" => last == Some(&')') && spaced && !rest.is_empty(),
        // `if n > 9 then break`: what they leave ends there.
        "break" | "continue" => {
            let word: String = rest.iter().take_while(|c| is_ident(**c)).collect();
            let ends = matches!(rest.first(), None | Some('#' | ';'))
                || matches!(word.as_str(), "end" | "else");
            ends && !last.is_some_and(|c| ".=(,[{".contains(*c))
        }
        _ => false,
    }
}

/// The rules of a language, given in `languages.toml`.
struct Syntax {
    /// What starts a comment that goes to the end of the line.
    line_comments: &'static [&'static str],
    /// What opens a comment that may span lines, and what closes it.
    block_comment: Option<(&'static str, &'static str)>,
    /// Strings over several lines: what opens them, and what closes them.
    long_strings: &'static [(&'static str, &'static str)],
    /// The same, where a backslash is only a backslash: `r"C:\"` in Rust.
    raw_strings: &'static [(&'static str, &'static str)],
    /// What opens a string on one line.
    quotes: &'static str,
    /// Those of `quotes` where a backslash is only a backslash.
    raw_quotes: &'static str,
    /// Plain strings may go on to the next line.
    strings_span_lines: bool,
    /// The words of the language. One listed twice is a keyword first.
    keywords: &'static [&'static str],
    /// The keywords that are names too, unless another word or a block
    /// follows: `type` in TypeScript, `match` in Python.
    soft: &'static [&'static str],
    /// `requires`, `ensures`, `invariant`, `where`, `break` and `continue` are
    /// words at one place of a line, and names elsewhere (Rythme).
    promises: bool,
    /// The types it comes with.
    types: &'static [&'static str],
    /// The values it comes with: `true`, `nil`.
    constants: &'static [&'static str],
    /// Its words are read whatever their case (SQL).
    ignore_case: bool,
    /// Names starting with a capital are types.
    capital_types: bool,
    /// `name!` is a macro.
    rust_macros: bool,
    /// `#[...]` is an attribute.
    attributes: bool,
    /// `'a` is a lifetime, not a character.
    lifetimes: bool,
    /// `@name` is a decorator.
    decorators: bool,
    /// `/.../` is a regular expression, where a value can begin.
    regexes: bool,
    /// `a->b` gives a member of `a`.
    arrows: bool,
    /// What starts a variable: `$name`.
    sigils: &'static str,
    /// Names may hold dashes (CSS).
    dashes: bool,
    /// A name or string followed by this is a key.
    key: Option<char>,
    /// Its values are plain words: `it's` opens no string, `a#b` no comment,
    /// and `on` in a sentence is not a constant.
    prose: bool,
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

const HASH: &[&str] = &["#"];
// `syntax`, the rules of each language, written from `languages.toml`.
include!(concat!(env!("OUT_DIR"), "/languages.rs"));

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
        steers: false,
        command: true,
        shell: Shell::default(),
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
    /// The last word was a keyword: `return`, after which a value begins.
    steers: bool,
    /// The shell: the next word is a command.
    command: bool,
    /// The shell: what is open.
    shell: Shell,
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
            Mode::Raw(close) => match find_raw(&self.c, 0, close) {
                Some(end) => {
                    self.push(0, end, Kind::String);
                    self.prev = Some('"');
                    i = end;
                }
                None => {
                    self.push(0, n, Kind::String);
                    return mode;
                }
            },
            Mode::Shell(open) => {
                self.shell = open;
                if self.in_heredoc() {
                    return self.shell.mode();
                }
            }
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
            if self.s.shell
                && let Some(end) = self.shell(i)
            {
                i = end;
                continue;
            }
            if ch.is_whitespace() {
                i += 1;
                continue;
            }
            let at_start = self.c[..i].iter().all(|x| x.is_whitespace());
            // `#[route("/")]` in PHP, where `#` alone starts a comment.
            let bang = usize::from(self.c.get(i + 1) == Some(&'!'));
            if self.s.attributes && ch == '#' && self.c.get(i + 1 + bang) == Some(&'[') {
                let end = closing(&self.c, i + 1 + bang).unwrap_or(n);
                self.push(i, end, Kind::Attribute);
                i = end;
                continue;
            }
            // Block comments first: `--[[` in Lua, `#=` in Julia start
            // like line comments.
            if let Some((open, close)) = self.s.block_comment
                && starts(&self.c, i, open)
                // `=begin` opens one at the start of a line only.
                && (i == 0 || !open.starts_with('='))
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
            if let Some(p) = self.s.line_comments.iter().find(|p| starts(&self.c, i, p))
                && !(self.s.prose && i > 0 && !self.c[i - 1].is_whitespace())
            {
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
                .raw_strings
                .iter()
                .find(|(o, _)| starts(&self.c, i, o))
            {
                let Some(end) = find_raw(&self.c, i + open.chars().count(), close) else {
                    self.push(i, n, Kind::String);
                    return Mode::Raw(close);
                };
                self.push(i, end, Kind::String);
                self.prev = Some('"');
                i = end;
                continue;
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
            if self.s.quotes.contains(ch) && self.s.prose && !self.value_begins(i) {
                i += 1;
                continue;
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
                let raw = self.s.raw_quotes.contains(ch);
                let mut j = i + 1;
                let mut closed = false;
                while j < n {
                    if self.c[j] == '\\' && !raw {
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
                    let prefix = if raw { "r" } else { self.prefix(i) };
                    self.string(i, j, close, false, prefix);
                }
                self.prev = Some('"');
                if !closed && self.s.strings_span_lines {
                    return Mode::Text(close, false);
                }
                i = j;
                continue;
            }
            // `pair.0` is a member, not `.0`.
            let of_a_value = i > 0 && (is_ident(self.c[i - 1]) || ")]".contains(self.c[i - 1]));
            if ch.is_ascii_digit()
                || (ch == '.' && !of_a_value && self.c.get(i + 1).is_some_and(char::is_ascii_digit))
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
            if self.s.regexes
                && ch == '/'
                && let Some(end) = self.regex(i)
            {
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
        self.shell.mode()
    }

    /// In plain words, whether a value begins at `i`: `key: "a"`, not `it's`.
    fn value_begins(&self, i: usize) -> bool {
        let before = self.c[..i].iter().rev();
        let Some(near) = before.clone().find(|x| !x.is_whitespace()) else {
            return true;
        };
        !is_ident(self.c[i - 1]) && ":-[{(,=?>|&*!".contains(*near)
    }

    /// In plain words, whether a value ends at `i`.
    fn value_ends(&self, i: usize) -> bool {
        let mut after = self.c[i..].iter().skip_while(|x| x.is_whitespace());
        after.next().is_none_or(|x| ",]}#;".contains(*x))
    }

    /// `/a+/g`, where a value can begin; else `/` divides.
    fn regex(&mut self, i: usize) -> Option<usize> {
        let arrow = self.c[..i].iter().rev().skip_while(|x| x.is_whitespace());
        let arrow = arrow.take(2).eq(['>', '='].iter());
        let begins = match self.prev {
            None => true,
            Some('a') => self.steers,
            Some(x) => arrow || "(,=:[!&|?{;+-*%~^".contains(x),
        };
        if !begins || matches!(self.c.get(i + 1), Some('/' | '*' | '>')) {
            return None;
        }
        let (mut j, mut class) = (i + 1, false);
        let mut pieces = Vec::new();
        loop {
            match *self.c.get(j)? {
                '\\' => {
                    pieces.push(j);
                    j += 1;
                }
                '[' => class = true,
                ']' => class = false,
                '/' if !class => break,
                _ => {}
            }
            j += 1;
        }
        let end = ident_end(&self.c, j + 1, false);
        let mut from = i;
        for at in pieces {
            self.push(from, at, Kind::String);
            self.push(at, at + 2, Kind::Escape);
            from = at + 2;
        }
        self.push(from, end, Kind::String);
        self.prev = Some('"');
        Some(end)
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
            // `1'000'000` in C++.
            let apart = x == '\''
                && self.c[j - 1].is_ascii_hexdigit()
                && self.c.get(j + 1).is_some_and(char::is_ascii_hexdigit);
            if x.is_alphanumeric()
                || x == '_'
                || apart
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
        // `a->b`, not `fn a() -> b`.
        let arrow_before = s.arrows
            && i > 2
            && c[i - 2..i] == ['-', '>']
            && (is_ident(c[i - 3]) || ")]?".contains(c[i - 3]));
        // Alone, a dot starts the name of a directive in assembly.
        let alone = s.ignore_case && (i < 2 || c[i - 2].is_whitespace());
        let member = arrow_before || (dot_before && word != "await" && !alone);
        // `{ class: "wide" }`, but `default:` in a `switch`.
        let key_of_object = s.regexes && word != "default" && next == Some(':');
        let named = is(s.soft)
            && (self.after_declare
                || self.after_def
                || matches!(c.get(end), Some('(' | '[' | '<'))
                || match next {
                    None => self.prev.is_some(),
                    Some(x) => "=.,);:]}?!/%>&|".contains(x),
                });
        // In plain words, `on` is one when it is the whole value.
        let whole = !s.prose || (self.value_begins(i) && self.value_ends(end));
        let placed = s.promises && is_at_its_place(&word, &c[..i], &c[end..]);
        let keyword = (is(s.keywords) || placed)
            && !named
            && !(member && !s.css)
            && !(key_of_object && after_next != Some(':'));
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
        } else if is(BUILTINS) && !s.ignore_case && !member {
            Kind::Builtin
        } else if is(s.constants) && whole && !member {
            Kind::Constant
        } else if is(s.types) && !member {
            Kind::Type
        } else if s.rust_macros && c.get(end) == Some(&'!') && c.get(end + 1) != Some(&'=') {
            end += 1;
            Kind::Macro
        } else if self.after_def {
            Kind::FunctionDef
        } else if member || dot_before {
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
            self.command = s.shell && is(&["then", "do", "else", "elif", "if", "while", "until"]);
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
        self.steers = keyword;
        // `#include <stdio.h>`.
        if keyword
            && matches!(word.as_str(), "#include" | "#import")
            && next == Some('<')
            && let (Some(from), Some(close)) = (next_at, find_raw(&self.c, end, ">"))
        {
            self.push(from, close, Kind::String);
            return close;
        }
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
                // `{ cmd; }`, not `{a,b}`.
                let block = ch == '{' && self.c.get(i + 1) == Some(&' ');
                self.command = self.s.shell && (ch == '(' || block);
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
            } else if self.s.shell
                && dollar_ok
                && x == '$'
                && let Some(e) = shell::value_in_string(c, i)
            {
                (e.min(end) - i, Kind::Interpolation)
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
pub fn fence_language(name: &str) -> Option<Language> {
    // `rust,ignore`, `{.python}`, `ts{1,3}`: its name only.
    let name = (name.trim().trim_start_matches(['{', '.']))
        .split([',', ' ', '{', '}', ':'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let ext = match name.as_str() {
        "" => return None,
        "rust" => "rs",
        "python" | "python3" | "py3" | "pycon" => "py",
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

/// The same, where a backslash is only a backslash.
fn find_raw(c: &[char], from: usize, close: &str) -> Option<usize> {
    let end = (from..c.len()).find(|&i| starts(c, i, close))?;
    Some(end + close.chars().count())
}

/// Where the brackets open at `from` close.
fn closing(c: &[char], from: usize) -> Option<usize> {
    let mut open = 0;
    for (i, x) in c.iter().enumerate().skip(from) {
        match x {
            '[' => open += 1,
            ']' if open == 1 => return Some(i + 1),
            ']' => open -= 1,
            _ => {}
        }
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

    /// The words of `languages.toml` that do not get their colour when they
    /// stand alone: read otherwise (`$true` is a variable, `none` a CSS
    /// selector), in pieces (`@interface`), or listed twice. This list may
    /// only grow shorter.
    const NOT_SHOWN: &[(Language, &[&str])] = &[
        (Language::Ruby, &["defined?"]),
        (
            Language::Css,
            &["!important", "inherit", "initial", "none", "auto"],
        ),
        (Language::Yaml, &["~"]),
        (
            Language::ObjectiveC,
            &[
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
            ],
        ),
        (Language::Lisp, &["let*", "#t", "#f"]),
        (Language::Nim, &["nil"]),
        (Language::Fortran, &[".true.", ".false."]),
        (Language::Pascal, &["nil"]),
        (Language::GdScript, &["self"]),
        (Language::PowerShell, &["$true", "$false", "$null"]),
        (Language::VisualBasic, &["nothing"]),
    ];

    /// The colours of `languages.toml` are the ones shown: in every language,
    /// its comments, and each of its words.
    #[test]
    fn every_language_shows_the_colours_of_its_table() {
        let mut wrong = Vec::new();
        for language in Language::ALL {
            let Some(rules) = syntax(language) else {
                continue;
            };
            for open in rules.line_comments {
                let line = format!("{open} nora");
                let (sp, state) = spans(&line, language, State::NORMAL);
                if state != State::NORMAL
                    || sp.is_empty()
                    || !sp
                        .iter()
                        .all(|s| matches!(s.kind, Kind::Comment | Kind::DocComment))
                {
                    wrong.push(format!("{language:?}: {line}: {sp:?} {state:?}"));
                }
            }
            if let Some((open, close)) = rules.block_comment {
                let (_, state) = spans(&format!("{open} nora"), language, State::NORMAL);
                let (_, after) = spans(&format!("petit {close}"), language, state);
                if state == State::NORMAL || after != State::NORMAL {
                    wrong.push(format!("{language:?}: {open} {close}: {state:?} {after:?}"));
                }
            }
            for (words, of) in [
                (
                    rules.keywords,
                    &[Kind::Keyword, Kind::Control, Kind::Builtin][..],
                ),
                (rules.constants, &[Kind::Constant, Kind::Builtin][..]),
                (rules.types, &[Kind::Type][..]),
            ] {
                for word in words {
                    let shown = kinds(word, language);
                    if !shown.iter().any(|(w, k)| w == word && of.contains(k)) {
                        wrong.push(format!("{language:?}: {word}"));
                    }
                }
            }
        }
        let known: Vec<String> = NOT_SHOWN
            .iter()
            .flat_map(|(l, words)| words.iter().map(move |w| format!("{l:?}: {w}")))
            .collect();
        assert_eq!(wrong, known);
    }

    /// Whether a word is shown as `kind` nowhere in this line.
    fn never(text: &str, language: Language, word: &str, kind: Kind) {
        let k = kinds(text, language);
        assert!(!k.contains(&(word.to_owned(), kind)), "{word} in {k:?}");
    }

    /// The words of C, C++, C#, Java, Kotlin, Swift and Dart were in one list:
    /// `val` was a keyword in C, and `synchronized` was not one in Java.
    #[test]
    fn a_language_has_its_own_words_only() {
        use Language as L;
        for (language, line, words) in [
            (
                L::C,
                "int val = in + is + object;",
                &["val", "in", "is", "object"][..],
            ),
            (L::C, "int class = new + let;", &["class", "new", "let"]),
            (L::Cpp, "int val = object + fun;", &["val", "object", "fun"]),
            (L::Java, "int val = in + fun;", &["val", "in", "fun"]),
            (L::CSharp, "int func = guard;", &["func", "guard"]),
            (L::Kotlin, "x = struct + union", &["struct", "union"]),
            (L::Dart, "x = guard + union;", &["guard", "union"]),
            (L::Swift, "x = union + goto", &["union", "goto"]),
        ] {
            for word in words {
                never(line, language, word, Kind::Keyword);
                never(line, language, word, Kind::Control);
            }
        }
        has("static_assert(x);", L::C, "static_assert", Kind::Keyword);
        has("constexpr int a = 1;", L::Cpp, "constexpr", Kind::Keyword);
        has("foreach (var x in xs)", L::CSharp, "foreach", Kind::Control);
        has(
            "synchronized (lock) {",
            L::Java,
            "synchronized",
            Kind::Keyword,
        );
        has("data class A", L::Kotlin, "data", Kind::Keyword);
        has("fallthrough", L::Swift, "fallthrough", Kind::Control);
        has("mixin A on B {", L::Dart, "mixin", Kind::Keyword);
        has("#include <stdio.h>", L::C, "<stdio.h>", Kind::String);
        has("int n = 1'000'000;", L::Cpp, "1'000'000", Kind::Number);
    }

    /// `map.get(…)` calls a method, whatever `get` is elsewhere; and some
    /// words are keywords only where one is expected.
    #[test]
    fn a_keyword_that_is_a_name_is_shown_as_a_name() {
        use Language as L;
        has("cache.get(key)", L::JavaScript, "get", Kind::Method);
        has("  .catch(e => 1)", L::JavaScript, "catch", Kind::Method);
        has("event.type", L::TypeScript, "type", Kind::Property);
        has("re.match(p, s)", L::Python, "match", Kind::Method);
        has("z.string()", L::TypeScript, "string", Kind::Method);
        has("p->next = 0;", L::C, "next", Kind::Property);
        has("$this->list($a)", L::Php, "list", Kind::Method);
        has("run().await?", L::Rust, "await", Kind::Control);
        never("const type = 1;", L::TypeScript, "type", Kind::Keyword);
        never("match = f(x)", L::Python, "match", Kind::Control);
        never("{ class: \"wide\" }", L::JavaScript, "class", Kind::Keyword);
        never("let data = 1", L::Kotlin, "data", Kind::Keyword);
        has("type Name = string;", L::TypeScript, "type", Kind::Keyword);
        has("import a from 'b';", L::JavaScript, "from", Kind::Keyword);
        has("for (const a of b) {", L::JavaScript, "of", Kind::Keyword);
        has("get size() { }", L::JavaScript, "get", Kind::Keyword);
        has("default: f();", L::JavaScript, "default", Kind::Control);
        has("match command:", L::Python, "match", Kind::Control);
        has("case (a, b):", L::Python, "case", Kind::Control);
        has("int Age { get; set; }", L::CSharp, "get", Kind::Keyword);
        has("section .text", L::Assembly, "section", Kind::Keyword);
        has(".global main", L::Assembly, "global", Kind::Keyword);
        // `-> u8` right after the parameters is a type.
        has("fn a()->u8 {", L::Rust, "u8", Kind::Type);
    }

    /// A quote in `/["']/` opened a string that hid the rest of the line.
    #[test]
    fn a_regular_expression_is_one_piece() {
        use Language as L;
        let line = r#"const a = s.replace(/["']/g, "x"); // done"#;
        has(line, L::JavaScript, r#"/["']/g"#, Kind::String);
        has(line, L::JavaScript, "// done", Kind::Comment);
        has(r"return /\d+[/]x/i;", L::TypeScript, r"\d", Kind::Escape);
        has(
            r"return /\d+[/]x/i;",
            L::TypeScript,
            "+[/]x/i",
            Kind::String,
        );
        has("f = (x) => /a/", L::JavaScript, "/a/", Kind::String);
        has("x =~ /a'b/ # c", L::Ruby, "# c", Kind::Comment);
        // It divides.
        for line in ["a / b / c", "f(x) / 2 / y", "a[0] / b / c", "2 / 3 / 4"] {
            has(line, L::JavaScript, "/", Kind::Operator);
        }
        has("<b>a</b>", L::JavaScript, "</", Kind::Operator);
    }

    /// `r"C:\"` ends there: read as an escape, its last quote made a string
    /// of the whole rest of the file.
    #[test]
    fn a_backslash_is_only_a_backslash_in_a_raw_string() {
        use Language as L;
        for (language, line) in [
            (L::Rust, r#"let a = r"C:\"; let b = 1;"#),
            (L::Rust, r###"let a = r##"a "# b"##; let b = 1;"###),
            (L::Go, r"a := `C:\`; b := 1"),
            (L::CSharp, r#"var a = @"C:\"; var b = 1;"#),
            (L::Cpp, r#"auto a = R"(a"b\)"; auto b = 1;"#),
            (L::Dart, r"var a = r'C:\'; var b = 1;"),
            (L::Sql, r"select 'C:\', 1"),
            (L::PowerShell, r#"$a = "C:\"; $b = 1"#),
            (L::Toml, r"a = ['C:\', 1]"),
            (L::Yaml, r"[ 'C:\', 1 ]"),
        ] {
            has(line, language, "1", Kind::Number);
            assert_eq!(spans(line, language, State::NORMAL).1.mode, Mode::Normal);
        }
        let (_, open) = spans("a := `C:\\", L::Go, State::NORMAL);
        assert_eq!(open.mode, Mode::Raw("`"));
        let (sp, after) = spans("b\\` + 1", L::Go, open);
        assert_eq!((sp[0].end, sp[0].kind), (3, Kind::String));
        assert_eq!(after.mode, Mode::Normal);
    }

    /// `it's` opened a string, `on` was a constant in the middle of a
    /// sentence, and `a#b` a comment.
    #[test]
    fn the_values_of_a_configuration_are_plain_words() {
        for language in [Language::Yaml, Language::Ini] {
            for line in ["a = it's on # c", "a: it's on # c"] {
                never(line, language, "on", Kind::Constant);
                assert!(
                    !kinds(line, language)
                        .iter()
                        .any(|(_, k)| *k == Kind::String)
                );
                has(line, language, "# c", Kind::Comment);
            }
            let line = "a: http://nora.example/b#c";
            assert!(
                !kinds(line, language)
                    .iter()
                    .any(|(_, k)| *k == Kind::Comment)
            );
        }
        let y = Language::Yaml;
        has("a: on", y, "on", Kind::Constant);
        has("- [yes, no]", y, "yes", Kind::Constant);
        has("a: 'it' # c", y, "'it'", Kind::String);
        has("- \"x\"", y, "\"x\"", Kind::String);
        has("{ a: 'b' }", y, "'b'", Kind::String);
    }

    #[test]
    fn attributes_and_members_of_other_languages() {
        let php = Language::Php;
        let line = "#[Route('/a', methods: ['GET'])] // c";
        has(
            line,
            php,
            "#[Route('/a', methods: ['GET'])]",
            Kind::Attribute,
        );
        has("# a note", php, "# a note", Kind::Comment);
        has("pair.0.len()", Language::Rust, "len", Kind::Method);
        never("pair.0.len()", Language::Rust, ".0", Kind::Number);
        let (_, open) = spans("=begin", Language::Ruby, State::NORMAL);
        assert_eq!(open.mode, Mode::Comment("=end", false));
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
    fn the_files_of_a_go_module_are_coloured() {
        let l = Language::GoMod;
        has("module example.com/shop", l, "module", Kind::Keyword);
        has("go 1.27", l, "1.27", Kind::Number);
        let line = "\texample.com/cart v1.2.0 // indirect";
        has(line, l, "// indirect", Kind::Comment);
        has("use ./cart", l, "use", Kind::Keyword);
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
        // Rythme 4.0: `while` and `return` are words of the language; `let`
        // and `nil` are not, and stay names.
        let ry = "while n < 3 do n += 1\nreturn n";
        has(ry, Language::Rythme, "while", Kind::Control);
        has(ry, Language::Rythme, "return", Kind::Control);
        for word in ["let", "nil", "expect"] {
            let kinds = kinds(&format!("x = {word}"), Language::Rythme);
            assert!(
                !kinds.iter().any(|(t, k)| t == word
                    && matches!(k, Kind::Keyword | Kind::Control | Kind::Constant)),
                "{word}: {kinds:?}"
            );
        }
        // Rythme 4.1 and 5.0: words where they say something, names elsewhere.
        for (line, word, kind) in [
            ("  requires n > 0", "requires", Kind::Keyword),
            ("  ensures -1 < result", "ensures", Kind::Keyword),
            ("  invariant all(xs even?)", "invariant", Kind::Keyword),
            (
                "type Age = Age(v: Int) where v >= 0",
                "where",
                Kind::Keyword,
            ),
            ("  if n > 9 then break", "break", Kind::Control),
            ("  if n > 9 then break else n += 1", "break", Kind::Control),
            ("  continue # the next", "continue", Kind::Control),
        ] {
            has(line, Language::Rythme, word, kind);
        }
        for (line, word) in [
            ("requires = 5", "requires"),
            ("requires(x)", "requires"),
            ("ensures", "ensures"),
            ("x = invariant + 1", "invariant"),
            ("where = f(2)", "where"),
            ("break = 5", "break"),
            ("x = break", "break"),
            ("p.continue", "continue"),
        ] {
            let kinds = kinds(line, Language::Rythme);
            assert!(
                !kinds
                    .iter()
                    .any(|(t, k)| t == word && matches!(k, Kind::Keyword | Kind::Control)),
                "{line}: {kinds:?}"
            );
        }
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
        cache.follow(TextVersion::for_tests(1), &rope);
        cache.start_of(999, Language::Rust, lines(&rope));
        assert_eq!(read.get(), 999);
        // Line 900 changes, as a completion or a formatting would do it.
        let at = rope.line_to_char(900);
        rope.insert(at, "/* ");
        read.set(0);
        cache.follow(TextVersion::for_tests(2), &rope);
        cache.start_of(999, Language::Rust, lines(&rope));
        assert_eq!(read.get(), 99);
        // The comment opened there colours the lines below it.
        assert_eq!(
            cache.start_of(999, Language::Rust, lines(&rope)).mode,
            Mode::Comment("*/", false)
        );
        // The same version again: nothing forgotten.
        read.set(0);
        cache.follow(TextVersion::for_tests(2), &rope);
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
