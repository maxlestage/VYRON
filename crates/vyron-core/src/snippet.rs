//! Snippets, in the syntax of VS Code and of the language servers:
//! `for ${1:i} in ${2:0..10} {\n\t$0\n}`.
//!
//! `$1`, `${1}`, `${1:default}` (defaults nest), `${1|one,two|}` are the
//! places to fill, in the order of their numbers, `$0` last (the end of
//! the text when there is none); the same number twice is the same value,
//! typed once. `$NAME`, `${NAME}`, `${NAME:default}` are variables
//! (`TM_FILENAME`, `CLIPBOARD`, `CURRENT_YEAR`…). `\$`, `\}` and `\\`
//! are the characters themselves.

// A place is a list of ranges of the text, often a single one.
#![allow(clippy::single_range_in_vec_init)]

use std::ops::Range;

/// A place to fill in a snippet written out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stop {
    /// Its number: 1, 2… and 0 for the last.
    pub number: u32,
    /// Where it is in the text, in characters: more than one when the
    /// number is used again.
    pub ranges: Vec<Range<usize>>,
    /// The values to choose from, for `${1|one,two|}`.
    pub choices: Vec<String>,
}

/// A snippet written out: its text, and its places in the order Tab goes
/// through them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Expanded {
    /// The text.
    pub text: String,
    /// The places: 1, 2… then 0, which is always there.
    pub stops: Vec<Stop>,
}

struct Parser<'a> {
    chars: Vec<char>,
    at: usize,
    out: String,
    len: usize,
    stops: Vec<Stop>,
    /// The text each number was given, for its next uses.
    values: Vec<(u32, String)>,
    vars: &'a dyn Fn(&str) -> Option<String>,
}

impl Parser<'_> {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.at).copied()
    }

    fn push(&mut self, c: char) {
        self.out.push(c);
        self.len += 1;
    }

    fn push_str(&mut self, s: &str) {
        self.out.push_str(s);
        self.len += s.chars().count();
    }

    fn number(&mut self) -> Option<u32> {
        let start = self.at;
        while self.peek().is_some_and(|c| c.is_ascii_digit()) {
            self.at += 1;
        }
        let digits: String = self.chars[start..self.at].iter().collect();
        digits.parse().ok()
    }

    fn name(&mut self) -> String {
        let start = self.at;
        while self
            .peek()
            .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
        {
            self.at += 1;
        }
        self.chars[start..self.at].iter().collect()
    }

    fn note(&mut self, number: u32, range: Range<usize>, choices: Vec<String>) {
        match self.stops.iter_mut().find(|s| s.number == number) {
            Some(stop) => {
                stop.ranges.push(range);
                if stop.choices.is_empty() {
                    stop.choices = choices;
                }
            }
            None => self.stops.push(Stop {
                number,
                ranges: vec![range],
                choices,
            }),
        }
    }

    /// Text up to the end, or up to the `}` that closes what is open.
    fn sequence(&mut self, inside: bool) {
        while let Some(c) = self.peek() {
            match c {
                '}' if inside => return,
                '\\' => {
                    self.at += 1;
                    match self.peek() {
                        Some(e @ ('$' | '}' | '\\' | ',' | '|')) => {
                            self.push(e);
                            self.at += 1;
                        }
                        _ => self.push('\\'),
                    }
                }
                '$' => self.dollar(),
                _ => {
                    self.push(c);
                    self.at += 1;
                }
            }
        }
    }

    /// What follows a `$`.
    fn dollar(&mut self) {
        self.at += 1;
        match self.peek() {
            Some(c) if c.is_ascii_digit() => {
                let n = self.number().unwrap_or(0);
                self.mirror(n);
            }
            Some(c) if c.is_ascii_alphabetic() || c == '_' => {
                let name = self.name();
                let value = (self.vars)(&name).unwrap_or_default();
                self.push_str(&value);
            }
            Some('{') => {
                self.at += 1;
                self.braced();
            }
            _ => self.push('$'),
        }
    }

    /// `$1` again: the value it was given, if it was.
    fn mirror(&mut self, n: u32) {
        let start = self.len;
        let value = self
            .values
            .iter()
            .find(|(m, _)| *m == n)
            .map(|(_, v)| v.clone())
            .unwrap_or_default();
        self.push_str(&value);
        self.note(n, start..self.len, Vec::new());
    }

    /// What is in `${…}`.
    fn braced(&mut self) {
        if self.peek().is_some_and(|c| c.is_ascii_digit()) {
            let n = self.number().unwrap_or(0);
            match self.peek() {
                Some('}') => {
                    self.at += 1;
                    self.mirror(n);
                }
                Some(':') => {
                    self.at += 1;
                    let start = self.len;
                    let from = self.out.len();
                    self.sequence(true);
                    self.at += 1;
                    let value = self.out[from..].to_owned();
                    if !self.values.iter().any(|(m, _)| *m == n) {
                        self.values.push((n, value));
                    }
                    self.note(n, start..self.len, Vec::new());
                }
                Some('|') => {
                    self.at += 1;
                    let mut choices = Vec::new();
                    let mut current = String::new();
                    while let Some(c) = self.peek() {
                        self.at += 1;
                        match c {
                            '\\' => {
                                if let Some(e) = self.peek() {
                                    current.push(e);
                                    self.at += 1;
                                }
                            }
                            ',' => choices.push(std::mem::take(&mut current)),
                            '|' => {
                                choices.push(std::mem::take(&mut current));
                                break;
                            }
                            _ => current.push(c),
                        }
                    }
                    if self.peek() == Some('}') {
                        self.at += 1;
                    }
                    let start = self.len;
                    let first = choices.first().cloned().unwrap_or_default();
                    self.push_str(&first);
                    if !self.values.iter().any(|(m, _)| *m == n) {
                        self.values.push((n, first));
                    }
                    self.note(n, start..self.len, choices);
                }
                _ => {
                    // A transform (`${1/a/b/}`): its value, as is.
                    self.skip_braced();
                    self.mirror(n);
                }
            }
            return;
        }
        let name = self.name();
        match self.peek() {
            Some('}') => {
                self.at += 1;
                let value = (self.vars)(&name).unwrap_or_default();
                self.push_str(&value);
            }
            Some(':') => {
                self.at += 1;
                match (self.vars)(&name) {
                    Some(value) => {
                        self.skip_braced();
                        self.push_str(&value);
                    }
                    None => {
                        self.sequence(true);
                        self.at += 1;
                    }
                }
            }
            _ => {
                self.skip_braced();
                let value = (self.vars)(&name).unwrap_or_default();
                self.push_str(&value);
            }
        }
    }

    /// Past the `}` that closes what is open, braces nesting.
    fn skip_braced(&mut self) {
        let mut depth = 0;
        while let Some(c) = self.peek() {
            self.at += 1;
            match c {
                '\\' => self.at += 1,
                '{' => depth += 1,
                '}' if depth == 0 => return,
                '}' => depth -= 1,
                _ => {}
            }
        }
    }
}

/// Writes a snippet out, its variables given by `vars`.
pub fn expand(snippet: &str, vars: &dyn Fn(&str) -> Option<String>) -> Expanded {
    let mut p = Parser {
        chars: snippet.chars().collect(),
        at: 0,
        out: String::new(),
        len: 0,
        stops: Vec::new(),
        values: Vec::new(),
        vars,
    };
    p.sequence(false);
    let len = p.len;
    let mut stops = p.stops;
    for s in &mut stops {
        s.ranges.sort_by_key(|r| (r.start, r.end));
    }
    stops.sort_by_key(|s| if s.number == 0 { u32::MAX } else { s.number });
    if stops.last().is_none_or(|s| s.number != 0) {
        stops.push(Stop {
            number: 0,
            ranges: vec![len..len],
            choices: Vec::new(),
        });
    }
    Expanded { text: p.out, stops }
}

/// The lines after the first of a snippet indented like the line it goes
/// in, and its tabs written with `unit`: the places move with the text.
pub fn indent(e: Expanded, indent: &str, unit: &str) -> Expanded {
    let mut text = String::new();
    // For each character of the old text, where it is in the new.
    let mut map = Vec::with_capacity(e.text.len() + 1);
    let mut at = 0usize;
    let mut line_start = true;
    for c in e.text.chars() {
        map.push(at);
        if c == '\t' && line_start {
            text.push_str(unit);
            at += unit.chars().count();
            continue;
        }
        line_start = false;
        text.push(c);
        at += 1;
        if c == '\n' {
            text.push_str(indent);
            at += indent.chars().count();
            line_start = true;
        }
    }
    map.push(at);
    let stops = e
        .stops
        .into_iter()
        .map(|s| Stop {
            ranges: s
                .ranges
                .iter()
                .map(|r| map[r.start.min(map.len() - 1)]..map[r.end.min(map.len() - 1)])
                .collect(),
            ..s
        })
        .collect();
    Expanded { text, stops }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn none(_: &str) -> Option<String> {
        None
    }

    fn at(e: &Expanded, i: usize) -> Vec<String> {
        e.stops[i]
            .ranges
            .iter()
            .map(|r| e.text.chars().skip(r.start).take(r.len()).collect())
            .collect()
    }

    #[test]
    fn places_in_order_the_last_at_the_end() {
        let e = expand("for ${1:i} in ${2:0..10} {\n\t$0\n}", &none);
        assert_eq!(e.text, "for i in 0..10 {\n\t\n}");
        assert_eq!(
            e.stops.iter().map(|s| s.number).collect::<Vec<_>>(),
            [1, 2, 0]
        );
        assert_eq!(at(&e, 0), ["i"]);
        assert_eq!(at(&e, 1), ["0..10"]);
        assert_eq!(e.stops[2].ranges, [18..18]);
        // No $0: the end.
        let e = expand("f($1, $2)", &none);
        assert_eq!(e.stops[2].ranges, [5..5]);
    }

    #[test]
    fn the_same_number_twice_is_one_value() {
        let e = expand("<${1:div}>$0</${1}>", &none);
        assert_eq!(e.text, "<div></div>");
        assert_eq!(e.stops[0].ranges, [1..4, 7..10]);
        let e = expand("${1:a${2:b}}c", &none);
        assert_eq!(e.text, "abc");
        assert_eq!(at(&e, 0), ["ab"]);
        assert_eq!(at(&e, 1), ["b"]);
    }

    #[test]
    fn choices_variables_and_escapes() {
        let vars = |name: &str| match name {
            "TM_FILENAME_BASE" => Some("main".to_owned()),
            _ => None,
        };
        let e = expand(
            "${1|one,two\\,three|} $TM_FILENAME_BASE ${UNKNOWN:x} \\$5 \\} ${CLIPBOARD}!",
            &vars,
        );
        assert_eq!(e.text, "one main x $5 } !");
        assert_eq!(e.stops[0].choices, ["one", "two,three"]);
        let e = expand("${TM_FILENAME_BASE:fallback} ${1/(.*)/$1/}", &vars);
        assert_eq!(e.text, "main ");
    }

    #[test]
    fn indented_like_its_line() {
        let e = expand("if ${1:x} {\n\t$0\n}", &none);
        let e = indent(e, "    ", "  ");
        assert_eq!(e.text, "if x {\n      \n    }");
        assert_eq!(at(&e, 0), ["x"]);
        assert_eq!(e.stops[1].ranges, [13..13]);
    }
}
