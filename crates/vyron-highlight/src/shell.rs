//! What the shell writes unlike the other languages: `#` starts a comment
//! only at the start of a word, a string goes on to the next lines and holds
//! commands with strings of their own (`"$(echo "$x")"`), and a heredoc ends
//! at a word that the script chooses.

use super::{Kind, Lexer, Mode, is_ident, starts};

/// What a script leaves open for the next line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Shell {
    /// What is open, one in the other, [`BITS`] for each: the last one is in
    /// the lowest bits. Past ten, the first ones are forgotten.
    open: u32,
    heredoc: Option<Heredoc>,
}

/// A text given to a command, `<<EOF`, up to a line that is its word alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Heredoc {
    /// Its word, as [`hash`] gives it: a state has no room for the word.
    word: u32,
    /// `<<-`: tabs may come before the word.
    tabs: bool,
    /// `$x` is a value in it: its word has no quotes.
    values: bool,
}

const BITS: u32 = 3;

/// `"…`
const DOUBLE: u32 = 1;
/// `'…`
const SINGLE: u32 = 2;
/// `(…` in a string or in a sum: elsewhere, nothing needs its end.
const PAREN: u32 = 3;
/// `((…`: `#` and `<<` are of its numbers.
const SUM: u32 = 4;
/// `case …` in a string: the `)` of its choices close nothing.
const CASE: u32 = 5;

/// How far the end of `${…}` is looked for, and how deep.
const REACH: usize = 1000;
const DEEP: usize = 8;

impl Shell {
    fn top(self) -> u32 {
        self.open & ((1 << BITS) - 1)
    }

    fn push(&mut self, what: u32) {
        self.open = self.open << BITS | what;
    }

    fn pop(&mut self) {
        self.open >>= BITS;
    }

    fn in_sum(self) -> bool {
        let mut open = self;
        while open.top() == PAREN {
            open.pop();
        }
        open.top() == SUM
    }

    /// What it is for the next line.
    pub(super) fn mode(self) -> Mode {
        match self == Shell::default() {
            true => Mode::Normal,
            false => Mode::Shell(self),
        }
    }
}

/// FNV-1a.
fn hash(word: impl Iterator<Item = char>) -> u32 {
    word.fold(0x811c_9dc5, |h, c| (h ^ c as u32).wrapping_mul(0x0100_0193))
}

/// Where a `quote` or a bracket opened just before `from` closes: past
/// `closer`. `quotes` says whether `'` opens a string there.
fn closes(c: &[char], from: usize, closer: char, quotes: bool, deep: usize) -> Option<usize> {
    let last = c.len().min(from + REACH);
    let mut i = from;
    while i < last {
        let next = c.get(i + 1).copied();
        i = match c[i] {
            x if x == closer => return Some(i + 1),
            '\\' => i + 2,
            '\'' if quotes => i + 2 + c[i + 1..].iter().position(|x| *x == '\'')?,
            '"' if deep > 0 => closes(c, i + 1, '"', false, deep - 1)?,
            '$' if next == Some('{') && deep > 0 => value(c, i, closer != '"', deep - 1)?,
            '$' if next == Some('(') && deep > 0 => closes(c, i + 2, ')', true, deep - 1)?,
            '(' if closer == ')' && deep > 0 => closes(c, i + 1, ')', true, deep - 1)?,
            _ => i + 1,
        };
    }
    None
}

/// Where the value `${…}` at `at` ends, if it does on this line.
fn value(c: &[char], at: usize, quotes: bool, deep: usize) -> Option<usize> {
    let name = c[at + 2..].iter().take_while(|x| is_ident(**x)).count();
    // In a string, `'` is a letter, but in what is taken off a value.
    let taken = matches!(c.get(at + 2 + name), Some('#' | '%' | '/'));
    closes(c, at + 2, '}', quotes || taken, deep)
}

/// Where the value that starts at `at` in a string ends: `$name`, `$1`,
/// `$@`, `${name:-other}`.
pub(super) fn value_in_string(c: &[char], at: usize) -> Option<usize> {
    match c.get(at + 1)? {
        '{' => value(c, at, false, DEEP).or(Some(at + 2)),
        x if is_special(*x) => Some(at + 2),
        _ => None,
    }
}

/// The values that have a sign for a name: `$#`, `$?`, `$1`.
fn is_special(c: char) -> bool {
    c.is_ascii_digit() || "#?@*!-$".contains(c)
}

/// Whether `at` is in the brackets of `a[1<<n]` or of `$[1<<n]`: a sum too.
fn in_index(c: &[char], at: usize) -> bool {
    if !c[at..].iter().take(REACH).any(|x| *x == ']') {
        return false;
    }
    let mut deep = 0;
    for i in (at.saturating_sub(REACH)..at).rev() {
        match c[i] {
            ']' => deep += 1,
            '[' if deep > 0 => deep -= 1,
            '[' => return i > 0 && (c[i - 1] == '$' || is_ident(c[i - 1])),
            _ => {}
        }
    }
    false
}

impl Lexer {
    /// Reads what the shell alone writes so, from `i`; gives where it ends.
    pub(super) fn shell(&mut self, i: usize) -> Option<usize> {
        match self.shell.top() {
            DOUBLE => return Some(self.double(i, i)),
            SINGLE => return Some(self.single(i, i)),
            _ => {}
        }
        let next = self.c.get(i + 1).copied();
        let before = i.checked_sub(1).map(|at| self.c[at]);
        match self.c[i] {
            '"' => {
                self.shell.push(DOUBLE);
                Some(self.double(i, i + 1))
            }
            '\'' => {
                self.shell.push(SINGLE);
                Some(self.single(i, i + 1))
            }
            // Not the end of a line, nor `\ls`.
            '\\' if next.is_some_and(|x| !x.is_alphanumeric()) => {
                self.push(i, i + 2, Kind::Escape);
                self.command = false;
                Some(i + 2)
            }
            '#' => {
                let starts = before.is_none_or(|x| x.is_whitespace() || ";|&()".contains(x));
                (!starts || self.shell.in_sum()).then(|| self.sign(i))
            }
            '$' => {
                let end = match next {
                    Some('{') => value(&self.c, i, true, DEEP).unwrap_or(i + 2),
                    Some(x) if is_special(x) => i + 2,
                    Some(x) if is_ident(x) => return None,
                    _ => return Some(self.sign(i)),
                };
                self.push(i, end, Kind::Variable);
                self.prev = Some('a');
                self.command = false;
                Some(end)
            }
            '(' => Some(self.open_paren(i)),
            ')' => {
                // That of a choice: its command comes next.
                let choice = self.shell.top() == CASE;
                if matches!(self.shell.top(), PAREN | SUM) {
                    self.shell.pop();
                }
                let end = self.symbol(i);
                self.command |= choice;
                Some(end)
            }
            '<' if starts(&self.c, i, "<<<") => {
                self.push(i, i + 3, Kind::Operator);
                Some(i + 3)
            }
            '<' if next == Some('<') && !self.shell.in_sum() => self.heredoc(i),
            'c' | 'e' if self.shell.open != 0 && self.command => {
                let word = |word: &str| {
                    let end = i + word.len();
                    // Not `case=1`, a value, nor `case.sh`.
                    let more = |x: &char| is_ident(*x) || "=-.+/:".contains(*x);
                    starts(&self.c, i, word) && !self.c.get(end).is_some_and(more)
                };
                if word("case") {
                    self.shell.push(CASE);
                } else if word("esac") && self.shell.top() == CASE {
                    self.shell.pop();
                }
                None
            }
            _ => None,
        }
    }

    fn sign(&mut self, i: usize) -> usize {
        self.push(i, i + 1, Kind::Punct);
        self.prev = Some(self.c[i]);
        i + 1
    }

    fn open_paren(&mut self, i: usize) -> usize {
        if self.shell.top() != SUM && self.c.get(i + 1) == Some(&'(') {
            self.shell.push(SUM);
        } else if self.shell.open != 0 {
            self.shell.push(PAREN);
        }
        self.symbol(i)
    }

    /// A string between `"`, from `start`, looked at from `i`: up to its end,
    /// that of the line, or a command it holds.
    fn double(&mut self, start: usize, mut i: usize) -> usize {
        while i < self.c.len() {
            i = match self.c[i] {
                '\\' => i + 2,
                '"' => {
                    self.shell.pop();
                    self.string(start, i + 1, "\"", false, "");
                    self.prev = Some('"');
                    self.command = false;
                    return i + 1;
                }
                '$' if self.c.get(i + 1) == Some(&'(') => {
                    self.string(start, i, "\"", false, "");
                    self.sign(i);
                    return self.open_paren(i + 1);
                }
                '$' => value_in_string(&self.c, i).unwrap_or(i + 1),
                _ => i + 1,
            };
        }
        let end = self.c.len();
        self.string(start, end, "\"", false, "");
        end
    }

    /// A string between `'`, from `start`, looked at from `i`.
    fn single(&mut self, start: usize, mut i: usize) -> usize {
        let escapes = start > 0 && self.c[start - 1] == '$';
        let end = loop {
            match self.c.get(i) {
                None => break self.c.len(),
                // `$'it\'s'`, and `'it\'s'` in fish. In the other shells, a
                // `\` is a letter there: no letter follows its string.
                Some('\\')
                    if self.c.get(i + 1) == Some(&'\'')
                        && (escapes || self.c.get(i + 2).is_some_and(|x| x.is_alphanumeric())) =>
                {
                    i += 2;
                }
                Some('\\') if escapes => i += 2,
                Some('\'') => {
                    self.shell.pop();
                    self.prev = Some('"');
                    self.command = false;
                    break i + 1;
                }
                Some(_) => i += 1,
            }
        };
        // Its `'` apart: a `\` before it does not take it.
        self.string(start, end - 1, "'", false, "");
        self.push(end - 1, end, Kind::String);
        end
    }

    /// `<<EOF`, `<<-EOF`, `<< 'EOF'`: the text starts on the next line. Of
    /// two on a line, the last one ends both.
    fn heredoc(&mut self, i: usize) -> Option<usize> {
        let c = &self.c;
        // Not `let a=1<<n`: the shell itself takes it for a heredoc.
        if in_index(c, i) {
            return None;
        }
        let tabs = c.get(i + 2) == Some(&'-');
        let from = i + 2 + usize::from(tabs);
        let blank = c[from..].iter().take_while(|x| matches!(x, ' ' | '\t'));
        let from = from + blank.count();
        let mut word = Vec::new();
        let mut quote = None;
        let mut values = true;
        let mut end = from;
        while let Some(&x) = c.get(end) {
            match quote {
                Some(q) if q == x => quote = None,
                None if matches!(x, '"' | '\'') => {
                    quote = Some(x);
                    values = false;
                }
                None if x == '\\' => values = false,
                None if x.is_whitespace() || ";&|<>()`".contains(x) => break,
                _ => word.push(x),
            }
            end += 1;
        }
        // `1 << 2`, `<<$x`: no word that ends a text. `<<=cut` has one: `<<=`
        // is a sign in sums only.
        if word.first().is_none_or(|x| x.is_ascii_digit() || *x == '$') {
            return None;
        }
        self.shell.heredoc = Some(Heredoc {
            word: hash(word.into_iter()),
            tabs,
            values,
        });
        self.push(i, from, Kind::Operator);
        self.push(from, end, Kind::Constant);
        Some(end)
    }

    /// A line of the heredoc that is open; false when there is none.
    pub(super) fn in_heredoc(&mut self) -> bool {
        let Some(open) = self.shell.heredoc else {
            return false;
        };
        let n = self.c.len();
        let line = self.c.iter().copied();
        let is_word = match open.tabs {
            true => hash(line.skip_while(|x| *x == '\t')) == open.word,
            false => hash(line) == open.word,
        };
        if is_word {
            self.shell.heredoc = None;
            self.push(0, n, Kind::Constant);
        } else if open.values {
            self.string(0, n, "\"", false, "");
        } else {
            self.push(0, n, Kind::String);
        }
        true
    }
}
