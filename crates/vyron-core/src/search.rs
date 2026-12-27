//! Finding text: in a document, or in every file of a project.
//!
//! Positions are counted in characters, as everywhere in the editor.

use regex::{Regex, RegexBuilder};
use regex_syntax::hir::{Capture, Hir, HirKind, Look, Repetition};
use std::ops::Range;

/// What to look for, and how.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Query {
    /// The text to find.
    pub text: String,
    /// Whether `a` and `A` differ.
    pub case_sensitive: bool,
    /// Only whole words: `id` is not found in `width`.
    pub whole_word: bool,
    /// The text is a regular expression: `\d+`, `fn (\w+)`; the
    /// replacement can then give back what the groups caught, `$1`, `${name}`.
    pub regex: bool,
    /// A replacement keeps the case of what it replaces: `foo` becoming
    /// `bar` makes `Foo` into `Bar` and `FOO` into `BAR`.
    pub preserve_case: bool,
}

/// The most matches looked for, so that a search for `e` in a huge file
/// stays quick.
pub const MAX_MATCHES: usize = 100_000;

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn same(a: char, b: char, case_sensitive: bool) -> bool {
    a == b || !case_sensitive && a.to_lowercase().eq(b.to_lowercase())
}

impl Query {
    /// A query for `text`, ignoring case, anywhere in words.
    pub fn new(text: impl Into<String>) -> Query {
        Query {
            text: text.into(),
            ..Query::default()
        }
    }

    /// Whether there is anything to look for.
    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// The regular expression of the query, as it is written.
    fn pattern(&self) -> String {
        if self.whole_word {
            format!(r"\b(?:{})\b", self.text)
        } else {
            self.text.clone()
        }
    }

    /// The regular expression of the query, to find in a whole text at least
    /// what it finds in each of its lines.
    fn skimming(&self) -> Option<Regex> {
        let hir = regex_syntax::ParserBuilder::new()
            .case_insensitive(!self.case_sensitive)
            .multi_line(true)
            .build()
            .parse(&self.pattern());
        let made = RegexBuilder::new(&in_a_text(&hir.ok()?).to_string())
            .size_limit(1 << 22)
            .build();
        made.ok()
    }

    /// The regular expression of the query, or why it cannot be one.
    fn compiled(&self) -> Result<Regex, String> {
        RegexBuilder::new(&self.pattern())
            .case_insensitive(!self.case_sensitive)
            .multi_line(true)
            .size_limit(1 << 22)
            .build()
            .map_err(|e| match e {
                regex::Error::Syntax(s) => {
                    let last = s.lines().last().unwrap_or_default().trim();
                    last.strip_prefix("error: ").unwrap_or(last).to_owned()
                }
                other => other.to_string(),
            })
    }

    /// Why the regular expression is wrong, if it is one and it is.
    pub fn error(&self) -> Option<String> {
        (self.regex && !self.text.is_empty())
            .then(|| self.compiled().err())
            .flatten()
    }

    /// Where the query is found in `chars`, in order, without overlaps.
    pub fn find_in(&self, chars: &[char]) -> Vec<Range<usize>> {
        if self.regex {
            let text: String = chars.iter().collect();
            return self
                .regex_matches(&text)
                .into_iter()
                .map(|(r, _)| r)
                .collect();
        }
        let needle: Vec<char> = self.text.chars().collect();
        let n = needle.len();
        let mut found = Vec::new();
        if n == 0 || n > chars.len() {
            return found;
        }
        let mut i = 0;
        while i + n <= chars.len() {
            let hit = chars[i..i + n]
                .iter()
                .zip(&needle)
                .all(|(a, b)| same(*a, *b, self.case_sensitive));
            let bounded = !self.whole_word
                || (i == 0 || !is_word(chars[i - 1]))
                    && (i + n == chars.len() || !is_word(chars[i + n]));
            if hit && bounded {
                found.push(i..i + n);
                if found.len() >= MAX_MATCHES {
                    break;
                }
                i += n;
            } else {
                i += 1;
            }
        }
        found
    }

    /// Where the query is found in `text`, in characters: the same as
    /// `find_in`, without a copy of the text in characters (four bytes
    /// each, 200 MB for a file of 50 MB).
    pub fn find(&self, text: &str) -> Vec<Range<usize>> {
        if self.regex {
            return self
                .regex_matches(text)
                .into_iter()
                .map(|(r, _)| r)
                .collect();
        }
        let needle: Vec<char> = self.text.chars().collect();
        let n = needle.len();
        let mut found = Vec::new();
        if n == 0 {
            return found;
        }
        // The byte and the character a match is tried at, and the
        // character before it.
        let (mut byte, mut char) = (0, 0);
        let mut before: Option<char> = None;
        while let Some(first) = text[byte..].chars().next() {
            let mut end = byte;
            let mut same_chars = 0;
            for (c, wanted) in text[byte..].chars().zip(&needle) {
                if !same(c, *wanted, self.case_sensitive) {
                    break;
                }
                end += c.len_utf8();
                same_chars += 1;
            }
            let bounded = !self.whole_word
                || before.is_none_or(|c| !is_word(c))
                    && text[end..].chars().next().is_none_or(|c| !is_word(c));
            if same_chars == n && bounded {
                found.push(char..char + n);
                if found.len() >= MAX_MATCHES {
                    break;
                }
                before = text[byte..end].chars().next_back();
                byte = end;
                char += n;
            } else {
                before = Some(first);
                byte += first.len_utf8();
                char += 1;
            }
        }
        found
    }

    fn regex_matches(&self, text: &str) -> Vec<(Range<usize>, usize)> {
        self.compiled()
            .map_or_else(|_| Vec::new(), |re| matches_of(&re, text))
    }

    /// What each match of `text` becomes: the replacement as it is, or, for
    /// a regular expression, with `$1`, `${name}`, `\n` and `\t` filled in.
    pub fn replacements(&self, text: &str, with: &str) -> Vec<(Range<usize>, String)> {
        self.ready().replacements(text, with)
    }

    fn plain_replacements(&self, text: &str, with: &str) -> Vec<(Range<usize>, String)> {
        let found = self.find(text);
        if !self.preserve_case {
            return found.into_iter().map(|r| (r, with.to_owned())).collect();
        }
        let chars: Vec<char> = text.chars().collect();
        let kept = found.into_iter().map(|r| {
            let was: String = chars[r.clone()].iter().collect();
            let new = keep_case(&was, with);
            (r, new)
        });
        kept.collect()
    }

    /// The matches of the regular expression, each with what it caught in
    /// its replacement.
    fn filled(&self, re: &Regex, text: &str, with: &str) -> Vec<(Range<usize>, String)> {
        let with = unescape(with);
        let made = matches_of(re, text).into_iter().filter_map(|(r, byte)| {
            let caps = re.captures_at(text, byte)?;
            let mut out = String::new();
            caps.expand(&with, &mut out);
            if self.preserve_case {
                out = keep_case(caps.get(0).map_or("", |m| m.as_str()), &out);
            }
            Some((r, out))
        });
        made.collect()
    }
}

/// Where a pattern may match in a line alone and not in its text: the end of
/// a line ended by `\r\n`, the ends of the text.
const ENDS: [&str; 5] = ["$", r"\A", r"\z", r"\Z", "(?"];

/// A pattern whose lines are lines of a whole text: one ends before its
/// `\r\n` or its `\n`, and starts after the one before.
fn in_a_text(hir: &Hir) -> Hir {
    let all = |some: &[Hir]| some.iter().map(in_a_text).collect();
    match hir.kind() {
        HirKind::Look(Look::Start) => Hir::look(Look::StartLF),
        HirKind::Look(Look::End | Look::EndLF) => Hir::look(Look::EndCRLF),
        HirKind::Repetition(r) => Hir::repetition(Repetition {
            sub: Box::new(in_a_text(&r.sub)),
            ..r.clone()
        }),
        HirKind::Capture(c) => Hir::capture(Capture {
            sub: Box::new(in_a_text(&c.sub)),
            ..c.clone()
        }),
        HirKind::Concat(some) => Hir::concat(all(some)),
        HirKind::Alternation(some) => Hir::alternation(all(some)),
        HirKind::Empty | HirKind::Literal(_) | HirKind::Class(_) | HirKind::Look(_) => hir.clone(),
    }
}

/// A piece of text that every line a query finds holds: to know quickly, or
/// elsewhere, where there is no use to look.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Piece {
    /// The text, on one line.
    pub text: String,
    /// Whether it may be written with other cases, then in ASCII only.
    pub any_case: bool,
}

/// The longest text that all a pattern finds holds, read from its parts.
fn sure_text(hir: &Hir) -> Vec<u8> {
    match hir.kind() {
        HirKind::Literal(literal) => literal.0.to_vec(),
        HirKind::Capture(c) => sure_text(&c.sub),
        HirKind::Repetition(r) if r.min > 0 => sure_text(&r.sub),
        HirKind::Concat(some) => {
            let held = some.iter().map(sure_text);
            // The first one of the longest.
            held.fold(Vec::new(), |best, one| match one.len() > best.len() {
                true => one,
                false => best,
            })
        }
        _ => Vec::new(),
    }
}

/// A query made ready once, to look through many texts.
#[derive(Debug, Clone)]
pub struct Ready {
    query: Query,
    /// What a regular expression finds in a line; none: nothing, it is wrong.
    regex: Option<Regex>,
    /// Finds in a whole text at least all that the query finds in its lines.
    /// None when nothing quick does.
    skim: Option<Regex>,
}

impl Query {
    /// The text to find as a regular expression. The cases of a letter are
    /// written out: those of the newest scripts are known to Rust first.
    fn letters(&self) -> String {
        let mut out = String::new();
        for c in self.text.chars() {
            let c_alone = [c].iter().collect::<String>();
            let cases = [c.to_lowercase().to_string(), c.to_uppercase().to_string()];
            let other = |s: &&String| **s != c_alone && s.chars().count() == 1;
            if self.case_sensitive || c.is_ascii() || !cases.iter().any(|s| other(&s)) {
                out.push_str(&regex::escape(&c_alone));
                continue;
            }
            out.push('[');
            out.push(c);
            out.extend(cases.iter().filter(other).map(String::as_str));
            out.push(']');
        }
        out
    }

    /// A piece of all that this query finds; none when nothing is sure, as
    /// for `\\d+`.
    pub fn piece(&self) -> Option<Piece> {
        let text = match self.regex {
            true => {
                let hir = regex_syntax::Parser::new().parse(&self.text).ok()?;
                String::from_utf8(sure_text(&hir)).ok()?
            }
            false => self.text.clone(),
        };
        let longest = |some: &mut dyn Iterator<Item = &str>| {
            // The first one of the longest.
            let best = some.fold("", |best, one| match one.len() > best.len() {
                true => one,
                false => best,
            });
            (!best.is_empty()).then(|| best.to_owned())
        };
        let text = match self.case_sensitive {
            true => longest(&mut text.split(['\n', '\r'])),
            // Other letters are a `k` and an `s` when the case is left out.
            false => longest(
                &mut text
                    .split(|c: char| !c.is_ascii() || c.is_ascii_control() || "kKsS".contains(c)),
            ),
        };
        Some(Piece {
            text: text?,
            any_case: !self.case_sensitive,
        })
    }

    /// This query, made ready to look through many texts.
    pub fn ready(&self) -> Ready {
        let regex = self.regex.then(|| self.compiled().ok()).flatten();
        let skim = if self.regex {
            let ends = ENDS.iter().any(|e| self.text.contains(e));
            match ends {
                true => regex.as_ref().and_then(|_| self.skimming()),
                false => regex.clone(),
            }
        } else {
            RegexBuilder::new(&self.letters())
                .case_insensitive(!self.case_sensitive)
                .size_limit(1 << 22)
                .build()
                .ok()
        };
        Ready {
            query: self.clone(),
            regex,
            skim,
        }
    }
}

impl Ready {
    /// Whether nothing can be found.
    pub fn is_empty(&self) -> bool {
        self.query.is_empty() || self.query.regex && self.regex.is_none()
    }

    /// What each match of `text` becomes: see [`Query::replacements`].
    pub fn replacements(&self, text: &str, with: &str) -> Vec<(Range<usize>, String)> {
        match &self.regex {
            Some(re) => self.query.filled(re, text, with),
            None if self.query.regex => Vec::new(),
            None => self.query.plain_replacements(text, with),
        }
    }

    /// Each line of `text` where something is found, from 0, in characters,
    /// with where in it, until `each` says to stop.
    pub fn lines(
        &self,
        text: &str,
        mut each: impl FnMut(usize, &[char], Vec<Range<usize>>) -> bool,
    ) {
        if self.is_empty() {
            return;
        }
        let mut chars = Vec::new();
        let mut look = |number: usize, line: &str| {
            let found = match &self.regex {
                Some(re) => matches_of(re, line).into_iter().map(|(r, _)| r).collect(),
                None => {
                    chars.clear();
                    chars.extend(line.chars());
                    self.query.find_in(&chars)
                }
            };
            if found.is_empty() {
                return true;
            }
            if self.regex.is_some() {
                chars.clear();
                chars.extend(line.chars());
            }
            each(number, &chars, found)
        };
        let Some(skim) = &self.skim else {
            for (number, line) in text.lines().enumerate() {
                if !look(number, line) {
                    return;
                }
            }
            return;
        };
        // From one line that may match to the next.
        let (mut number, mut from) = (0, 0);
        while from < text.len()
            && let Some(m) = skim.find_at(text, from)
        {
            let start = text[from..m.start()]
                .rfind('\n')
                .map_or(from, |at| from + at + 1);
            let breaks = |piece: &str| piece.bytes().filter(|b| *b == b'\n').count();
            number += breaks(&text[from..start]);
            let end = text[start..].find('\n').map_or(text.len(), |at| start + at);
            let line = &text[start..end];
            // As `str::lines` gives them.
            let line = match line.strip_suffix('\r') {
                Some(short) if end < text.len() => short,
                _ => line,
            };
            if !look(number, line) {
                return;
            }
            number += 1;
            from = end + 1;
        }
    }
}

/// The matches of a regular expression, in characters, with where they
/// start in bytes; empty matches are left out.
fn matches_of(re: &Regex, text: &str) -> Vec<(Range<usize>, usize)> {
    let mut found = Vec::new();
    // Bytes to characters, counted as the matches go forward.
    let (mut byte, mut char) = (0, 0);
    let mut to_char = |b: usize| {
        char += text[byte..b].chars().count();
        byte = b;
        char
    };
    for m in re.find_iter(text) {
        if m.is_empty() {
            continue;
        }
        let start = to_char(m.start());
        let end = to_char(m.end());
        found.push((start..end, m.start()));
        if found.len() >= MAX_MATCHES {
            break;
        }
    }
    found
}

impl Query {
    /// What each match of `text` becomes, found line by line as the search
    /// of a project finds them: a match never runs over a line break. The
    /// ranges are in characters from the start of `text`.
    pub fn replacements_by_line(&self, text: &str, with: &str) -> Vec<(Range<usize>, String)> {
        let mut out = Vec::new();
        // Made once: it takes longer than to look through a line.
        let ready = self.ready();
        let mut at = 0;
        for line in text.split('\n') {
            let content = line.strip_suffix('\r').unwrap_or(line);
            for (r, new) in ready.replacements(content, with) {
                out.push((r.start + at..r.end + at, new));
            }
            at += line.chars().count() + 1;
        }
        out
    }
}

/// `with`, in the case of `was`: all capitals, all small letters, or a
/// capital first. Words joined by `-` or `_` keep theirs one by one, when
/// both have as many.
pub fn keep_case(was: &str, with: &str) -> String {
    for sep in ['-', '_'] {
        let (a, b): (Vec<&str>, Vec<&str>) = (was.split(sep).collect(), with.split(sep).collect());
        if a.len() > 1 && a.len() == b.len() {
            let parts: Vec<String> = a.iter().zip(&b).map(|(x, y)| keep_case(x, y)).collect();
            return parts.join(&sep.to_string());
        }
    }
    let letters = || was.chars().filter(|c| c.is_alphabetic());
    let has = letters().next().is_some();
    if has && letters().all(char::is_uppercase) && letters().count() > 1 {
        return with.to_uppercase();
    }
    if has && letters().all(char::is_lowercase) {
        return with.to_lowercase();
    }
    match was.chars().next() {
        Some(first) if first.is_uppercase() => {
            let mut chars = with.chars();
            match chars.next() {
                Some(c) => c.to_uppercase().chain(chars).collect(),
                None => String::new(),
            }
        }
        _ => with.to_owned(),
    }
}

/// `text` with its pieces replaced: ranges in characters, in order, apart.
pub fn apply(text: &str, edits: &[(Range<usize>, String)]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut edits = edits.iter().peekable();
    let mut skip_to = 0;
    for (i, c) in text.chars().enumerate() {
        while let Some((r, new)) = edits.peek() {
            if r.start != i {
                break;
            }
            out.push_str(new);
            skip_to = skip_to.max(r.end);
            edits.next();
        }
        if i >= skip_to {
            out.push(c);
        }
    }
    let n = text.chars().count();
    for (r, new) in edits {
        if r.start >= n {
            out.push_str(new);
        }
    }
    out
}

/// `\n` and `\t` in a replacement are a line break and a tab; `\\` is `\`.
fn unescape(with: &str) -> String {
    let mut out = String::with_capacity(with.len());
    let mut chars = with.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('\\') => out.push('\\'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

/// The match to go to from `at`: the first that starts at or after it (or
/// before it, backwards), going round at the ends.
pub fn next_match(matches: &[Range<usize>], at: usize, forward: bool) -> Option<usize> {
    if matches.is_empty() {
        return None;
    }
    Some(if forward {
        matches.iter().position(|m| m.start >= at).unwrap_or(0)
    } else {
        matches
            .iter()
            .rposition(|m| m.start < at)
            .unwrap_or(matches.len() - 1)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_found_holds_the_piece() {
        let piece = |text: &str, regex: bool, case_sensitive: bool| {
            let query = Query {
                text: text.into(),
                regex,
                case_sensitive,
                ..Query::default()
            };
            query.piece().map(|p| (p.text, p.any_case))
        };
        let is = |text: &str, any_case| Some((text.to_owned(), any_case));
        assert_eq!(piece("fn main()", false, true), is("fn main()", false));
        assert_eq!(piece("a.*b", false, true), is("a.*b", false));
        // An `s` is also `ſ`, and a `k` the sign of the kelvins.
        assert_eq!(piece("search", false, false), is("earch", true));
        assert_eq!(piece("Prix été", false, false), is("Prix ", true));
        assert_eq!(piece("Kiosks", false, false), is("io", true));
        assert_eq!(piece("sk", false, false), None);
        assert_eq!(piece("one\ntwelve", false, true), is("twelve", false));
        assert_eq!(piece(r"fn (\w+)\(", true, true), is("fn ", false));
        assert_eq!(piece(r"(price)+: \d", true, false), is("price", true));
        assert_eq!(piece(r"a|b", true, true), None);
        assert_eq!(piece(r"(total)?\d", true, true), None);
        assert_eq!(piece(r"(?i)total", true, true), None);
        assert_eq!(piece(r"\d+", true, true), None);
        assert_eq!(piece("(", true, true), None);
        // All that a query finds, whatever it is, holds its piece.
        for (text, regex) in [("Kelvin", false), (r"to?tal\s=", true), ("ſ.a", true)] {
            let query = Query {
                text: text.into(),
                regex,
                ..Query::default()
            };
            for line in ["\u{212a}ELVIN", "TOTAL =", "toal\t= 3", "SxA", "ſ.a"] {
                let found = !query.find(line).is_empty();
                let held = query.piece().is_none_or(|p| {
                    let line = line.to_ascii_lowercase();
                    line.contains(&p.text.to_ascii_lowercase())
                });
                assert!(!found || held, "{text}: {line}");
            }
        }
    }

    #[test]
    fn replacements_stay_on_their_lines() {
        let q = Query {
            text: r"(\w+)\s*$".into(),
            regex: true,
            ..Query::default()
        };
        let text = "let a = one\r\nb two\n";
        let edits = q.replacements_by_line(text, "<$1>");
        assert_eq!(edits, [(8..11, "<one>".into()), (15..18, "<two>".into())]);
        assert_eq!(apply(text, &edits), "let a = <one>\r\nb <two>\n");
        let plain = Query::new("é");
        let text = "été\nné";
        let edits = plain.replacements_by_line(text, "e");
        assert_eq!(apply(text, &edits), "ete\nne");
        assert_eq!(apply("ab", &[(2..2, "c".into())]), "abc");
    }

    #[test]
    fn replacements_can_keep_the_case() {
        assert_eq!(keep_case("FOO", "bar"), "BAR");
        assert_eq!(keep_case("foo", "Bar"), "bar");
        assert_eq!(keep_case("Foo", "bar"), "Bar");
        assert_eq!(keep_case("fooBar", "bazQux"), "bazQux", "mixed: as typed");
        assert_eq!(keep_case("A", "bar"), "Bar", "one capital: the first");
        assert_eq!(keep_case("foo-Bar", "baz-qux"), "baz-Qux");
        assert_eq!(keep_case("FOO_BAR", "new_name"), "NEW_NAME");
        assert_eq!(keep_case("été", "Hiver"), "hiver");
        assert_eq!(keep_case("42", "x"), "x");
        let q = Query {
            preserve_case: true,
            ..Query::new("color")
        };
        let text = "color Color COLOR";
        assert_eq!(
            apply(text, &q.replacements(text, "shade")),
            "shade Shade SHADE"
        );
        let q = Query {
            preserve_case: true,
            ..re(r"(\w+)_id")
        };
        let text = "user_id USER_ID";
        assert_eq!(
            apply(text, &q.replacements(text, "${1}_key")),
            "user_key USER_KEY"
        );
    }

    #[test]
    fn finding_in_a_text_finds_what_finding_in_its_characters_finds() {
        let texts = [
            "Nora Petit écrit à nora@example.com : NORA, nora_x, Nora.",
            "ééé ÉÉ éé É",
            "aaaa",
            "😀a😀A😀 a",
            "",
            "the id is not in width; id, (id) and ID",
        ];
        let words = ["nora", "Nora", "éé", "aa", "😀a", "a", "id", "", "ΣΣ"];
        for text in texts {
            let chars: Vec<char> = text.chars().collect();
            for word in words {
                for case_sensitive in [false, true] {
                    for whole_word in [false, true] {
                        let q = Query {
                            text: word.into(),
                            case_sensitive,
                            whole_word,
                            ..Query::default()
                        };
                        assert_eq!(
                            q.find(text),
                            q.find_in(&chars),
                            "{word:?} in {text:?}, case {case_sensitive}, word {whole_word}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn finds_with_or_without_case() {
        let q = Query::new("ab");
        assert_eq!(q.find("ab Ab aB"), [0..2, 3..5, 6..8]);
        let q = Query {
            case_sensitive: true,
            ..Query::new("ab")
        };
        assert_eq!(q.find("ab Ab aB"), vec![0..2]);
        assert_eq!(Query::new("é").find("Été"), [0..1, 2..3]);
    }

    #[test]
    fn whole_words_only() {
        let q = Query {
            whole_word: true,
            ..Query::new("id")
        };
        assert_eq!(q.find("id width id_ (id)"), [0..2, 14..16]);
    }

    #[test]
    fn no_overlaps_and_empty_queries() {
        assert_eq!(Query::new("aa").find("aaaa"), [0..2, 2..4]);
        assert!(Query::new("").find("abc").is_empty());
        assert!(Query::new("abcd").find("abc").is_empty());
    }

    fn re(text: &str) -> Query {
        Query {
            regex: true,
            ..Query::new(text)
        }
    }

    #[test]
    fn regular_expressions() {
        assert_eq!(re(r"\d+").find("a1 é22 333"), [1..2, 4..6, 7..10]);
        assert_eq!(
            re("^b").find("ab\nbc"),
            vec![3..4],
            "^ is the start of a line"
        );
        assert_eq!(
            re("x*").find("abc"),
            Vec::<Range<usize>>::new(),
            "no empty match"
        );
        assert_eq!(re("AB").find("ab"), vec![0..2], "case aside by default");
        let q = Query {
            whole_word: true,
            ..re("i[a-z]")
        };
        assert_eq!(q.find("id width if"), [0..2, 9..11]);
        assert_eq!(re("(").error().as_deref(), Some("unclosed group"));
        assert!(re("(").find("(").is_empty());
        assert_eq!(Query::new("(").error(), None, "not a regular expression");
    }

    #[test]
    fn replacements_fill_in_the_groups() {
        let q = re(r"(\w+)=(?P<v>\d+)");
        assert_eq!(
            q.replacements("é=1, b=22", "${v}=$1"),
            [(0..3, "1=é".to_owned()), (5..9, "22=b".to_owned())]
        );
        assert_eq!(
            re(", ").replacements("a, b", r"\n\t\\"),
            [(1..3, "\n\t\\".to_owned())]
        );
        assert_eq!(
            Query::new("$").replacements("a$", "$1"),
            [(1..2, "$1".to_owned())],
            "as it is"
        );
    }

    #[test]
    fn the_next_match_goes_round() {
        let m = [2..3, 5..6, 9..10];
        assert_eq!(next_match(&m, 0, true), Some(0));
        assert_eq!(next_match(&m, 3, true), Some(1));
        assert_eq!(next_match(&m, 10, true), Some(0));
        assert_eq!(next_match(&m, 5, false), Some(0));
        assert_eq!(next_match(&m, 2, false), Some(2));
        assert_eq!(next_match(&[], 2, false), None);
    }

    /// A skim must miss nothing the search finds: each letter with those it
    /// is said to be the same as.
    #[test]
    fn the_skim_finds_each_letter_in_any_case() {
        let mut alike: std::collections::HashMap<String, Vec<char>> = Default::default();
        for c in '\0'..=char::MAX {
            alike.entry(c.to_lowercase().collect()).or_default().push(c);
        }
        for same in alike.values().filter(|v| v.len() > 1) {
            for a in same {
                let skim = Query::new(*a).ready().skim.unwrap();
                for b in same {
                    assert!(skim.is_match(b.encode_utf8(&mut [0; 4])), "{a:?} {b:?}");
                }
            }
        }
    }

    #[test]
    fn a_ready_query_finds_the_same_lines() {
        let text = "Fold a file\r\nno\n\nfile file\rx\n  ÉTÉ été\nend file\r\nwidth id\nfile";
        let ends = "file\r\r\nfile\n\rx \r\n\u{e9}\r\nfile\r";
        let texts = [
            text,
            ends,
            "",
            "\n",
            "file",
            "file\n",
            "\r\nfile\r",
            "a\nb\n",
        ];
        let words = [
            ("file", false),
            ("FILE", false),
            ("été", false),
            ("id", false),
            ("e", false),
            ("\n", false),
            ("a\nb", false),
            (" ", false),
            (r"file$", true),
            (r"^file", true),
            (r"\w+", true),
            (r"\s", true),
            (r"\Afile\z", true),
            (r"[^a]\B", true),
            (r"(?-m)file$", true),
            (r"x*", true),
            (r"$", true),
            (r"\r$", true),
            (r"(?:(\w+) )?file$|x\z", true),
            (r"(?R)^\w+$", true),
            (r"(?-m)^(file|x)+", true),
            (r"(?s)fi.*$", true),
            (r"[^e]$", true),
            (r"\s$", true),
            (r"(", true),
            (r"e\nf", true),
        ];
        for (words, regex) in words {
            for flags in 0..4 {
                let query = Query {
                    regex,
                    case_sensitive: flags & 1 > 0,
                    whole_word: flags & 2 > 0,
                    ..Query::new(words)
                };
                let ready = query.ready();
                for text in texts {
                    let mut plain = Vec::new();
                    for (n, line) in text.lines().enumerate() {
                        let chars: Vec<char> = line.chars().collect();
                        let found = query.find_in(&chars);
                        if !found.is_empty() {
                            plain.push((n, chars, found));
                        }
                    }
                    let mut quick = Vec::new();
                    ready.lines(text, |n, chars, found| {
                        quick.push((n, chars.to_vec(), found));
                        true
                    });
                    assert_eq!(quick, plain, "{query:?} in {text:?}");
                }
            }
        }
    }

    /// A regular expression is made once, not for each line: 100 000 lines
    /// took more than a minute.
    #[test]
    fn a_regular_expression_goes_quickly_through_many_lines() {
        let text = "let price_of = twice(price);\n".repeat(100_000);
        let mut query = Query::new(r"\w+_nowhere$");
        query.regex = true;
        let start = std::time::Instant::now();
        query
            .ready()
            .lines(&text, |_, _, _| panic!("nothing is there"));
        assert_eq!(query.replacements_by_line(&text, "x"), Vec::new());
        let took = start.elapsed();
        assert!(took < std::time::Duration::from_secs(20), "{took:?}");
    }
}
