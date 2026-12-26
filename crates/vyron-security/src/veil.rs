//! What a model reads of a text that holds secrets, and what its answer
//! becomes once back.
//!
//! Two ways to hide a secret:
//!
//! - [`DOTS`], when the answer is read by a person: nothing says which
//!   secret was there, and nothing puts it back;
//! - a [mark](Marks), when the answer becomes code: a plain name the model
//!   copies (`VYRON_SECRET_1_KEEP`), one for each secret. [`Return`] puts the
//!   real value back where the mark comes back, on this computer alone, and
//!   says when an answer cannot be trusted with it.
//!
//! The secrets are looked for in the whole text, then the piece that goes is
//! cut: a key cut in two by the piece is hidden too.

use crate::secrets::{DOTS, Span, random, spans};
use base64::Engine;
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::LazyLock;

/// How the name of a mark starts, unless a text of the question already
/// holds it.
const STEM: &str = "VYRON_SECRET";
/// How it ends: so that a digit after a secret is not taken for its number.
const TAIL: &str = "_KEEP";

/// The name of any mark.
static MARK: LazyLock<Regex> =
    LazyLock::new(|| crate::pattern::fixed(r"VYRON_SECRET(?:_[A-Z]+)?_[0-9]+_KEEP"));

/// Whether a value holds a mark: it is hidden already.
pub(crate) fn holds_mark(value: &str) -> bool {
    value.contains(STEM) && MARK.is_match(value)
}

/// The least characters of a value looked for elsewhere in a question.
const LEAST_KNOWN: usize = 8;
/// The most of them.
const MOST_KNOWN: usize = 200;
/// The words everybody has for a password: they protect nothing, and a text
/// where they are all hidden cannot be read any more. The last ones say how a
/// program signs in, under a name like `NORA_AUTH`.
const NO_SECRET: [&str; 5] = ["password", "postgres", "changeme", "disabled", "required"];
/// The least characters of a run read as an encoded text: those of the
/// shortest value known, in base64.
const LEAST_ENCODED: usize = 11;
/// How many times a text may have been encoded.
const LAYERS: usize = 3;
/// The least characters of a line of an encoded text cut in lines.
const LEAST_LINE: usize = 16;
/// The least characters of a known secret that show it, where the end or
/// the start of a line cuts it.
const LEAST_EDGE: usize = 6;

/// The values of the secrets of a question that are looked for in all of it:
/// a password read in a file may come again in the message of an error,
/// where nothing says that it is one.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Known(Vec<Value>);

/// One of them.
#[derive(Clone, PartialEq, Eq)]
struct Value {
    text: String,
    /// Whether what holds it says that it is a secret, not its look: its
    /// words may be anywhere in the code.
    words: bool,
}

impl std::fmt::Debug for Known {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Never the values.
        write!(f, "Known({})", self.0.len())
    }
}

impl Known {
    /// Adds the secrets of a text, and those in what it holds encoded.
    pub fn add(&mut self, text: &str, hidden: &Hidden) {
        let alone = hidden.0.iter().filter(|span| span.key.is_none());
        for span in alone {
            self.take(&text[span.at.clone()]);
        }
        for value in &hidden.1 {
            self.take(value);
        }
    }

    /// Adds those known from elsewhere.
    pub fn merge(&mut self, other: &Known) {
        for value in &other.0 {
            self.push(&value.text, value.words);
        }
    }

    /// Adds a value that is surely a secret, by what holds it: a password
    /// made of plain words is known too.
    pub fn add_value(&mut self, value: &str) {
        let value = value.trim();
        if !NO_SECRET.contains(&value.to_ascii_lowercase().as_str()) {
            self.push(value, true);
        }
        // A program may print one of several lines with something before each.
        // Those made of plain words are left.
        if value.contains('\n') {
            for line in value.lines() {
                self.take(line.trim());
            }
        }
    }

    fn take(&mut self, value: &str) {
        // A plain word would hide every sentence that uses it.
        if random(value) {
            self.push(value, false);
        }
    }

    fn push(&mut self, value: &str, words: bool) {
        if let Some(known) = self.0.iter_mut().find(|v| v.text == value) {
            known.words &= words;
        } else if self.0.len() < MOST_KNOWN && value.len() >= LEAST_KNOWN {
            let text = value.to_owned();
            self.0.push(Value { text, words });
        }
    }

    /// A piece of a text with [`DOTS`] in place of its secrets, which are
    /// known from now on.
    pub fn hide(&mut self, text: &str, piece: Range<usize>) -> String {
        let mut hidden = Hidden::of(text);
        self.add(text, &hidden);
        hidden.look_for(text, self);
        hidden.dotted(text, piece)
    }

    /// Where a text holds them: whole, or their start at the end of a line,
    /// or their end at its start, when the text was cut before it came.
    fn places(&self, text: &str) -> Vec<Range<usize>> {
        let mut out = Vec::new();
        for Value { text: value, words } in &self.0 {
            out.extend(whole(text, value));
            // A word of the code is not what is left of a password, unless
            // the text says that it was cut there.
            let cut = |line: &str, rest: &str| {
                !words || line.contains('…') || rest.contains(|c: char| c.is_ascii_digit())
            };
            if value.len() < 2 * LEAST_EDGE {
                continue;
            }
            if let Some(head) = value.get(..LEAST_EDGE) {
                for (at, _) in text.match_indices(head) {
                    let line = text[at..].split(['\n', '\r']).next().unwrap_or_default();
                    let rest = line.trim_end_matches(['…', ' ']);
                    if rest.len() < value.len() && value.starts_with(rest) && cut(line, rest) {
                        out.push(at..at + rest.len());
                    }
                }
            }
            if let Some(tail) = value.get(value.len() - LEAST_EDGE..) {
                for (at, _) in text.match_indices(tail) {
                    let end = at + LEAST_EDGE;
                    let start = text[..end].rfind('\n').map_or(0, |i| i + 1);
                    let line = &text[start..end];
                    let rest = line.trim_start_matches(['…', ' ']);
                    if rest.len() < value.len() && value.ends_with(rest) && cut(line, rest) {
                        out.push(end - rest.len()..end);
                    }
                }
            }
        }
        out
    }

    /// Whether a text holds one of them.
    fn is_in(&self, text: &str) -> bool {
        (self.0.iter()).any(|v| whole(text, &v.text).next().is_some())
    }
}

/// Where a text holds a whole value: as it is, or as a language writes it in
/// a string.
fn whole<'a>(text: &'a str, value: &'a str) -> impl Iterator<Item = Range<usize>> + 'a {
    let as_it_is = text.match_indices(value).map(|(at, v)| at..at + v.len());
    let plain = value.bytes().all(|b| b.is_ascii_alphanumeric());
    // From each place that holds its first letter, or from everywhere when it
    // starts with what is escaped.
    let first = usize::from(value.starts_with(|c: char| c.is_ascii_alphanumeric()));
    let escaped = (!plain && text.contains('\\')).then(|| {
        let places = text.match_indices(&value[..first]);
        places.filter_map(|(at, _)| Some(at..at + escaped(&text[at..], value)?))
    });
    as_it_is.chain(escaped.into_iter().flatten())
}

/// The length of a value at the start of a text, written with escapes as in
/// JSON, in Python or in Rust, once or several times over: `a\"b`, `a\\\"b`,
/// `a\u0022b`.
fn escaped(text: &str, value: &str) -> Option<usize> {
    let mut rest = text;
    // The backslashes of the value itself, before its next character.
    let mut own = 0;
    for c in value.chars() {
        if c == '\\' {
            own += 1;
            continue;
        }
        let after = rest.trim_start_matches('\\');
        let slashes = rest.len() - after.len();
        // `\n` is not an `n`.
        let itself = slashes == own || own > 0 || !c.is_ascii_alphanumeric();
        rest = match after.strip_prefix(c) {
            Some(next) if slashes >= own && itself => next,
            _ if slashes > own => codes(c).iter().find_map(|code| {
                let there = after.get(..code.len())?;
                (there.eq_ignore_ascii_case(code)).then(|| &after[code.len()..])
            })?,
            _ => return None,
        };
        own = 0;
    }
    let after = rest.trim_start_matches('\\');
    if rest.len() - after.len() < own {
        return None;
    }
    let end = if own > 0 { after } else { rest };
    Some(text.len() - end.len())
}

/// What may follow the backslash that stands for a character.
fn codes(c: char) -> Vec<String> {
    if c.is_ascii_alphanumeric() {
        return Vec::new();
    }
    let letter = match c {
        '\n' => Some("n"),
        '\r' => Some("r"),
        '\t' => Some("t"),
        _ => None,
    };
    let units: Vec<String> = (c.encode_utf16(&mut [0; 2]).iter())
        .map(|unit| format!("u{unit:04x}"))
        .collect();
    let bytes: Vec<String> = (c.encode_utf8(&mut [0; 4]).bytes())
        .map(|byte| format!("x{byte:02x}"))
        .collect();
    let number = u32::from(c);
    let mut out: Vec<String> = letter.map(str::to_owned).into_iter().collect();
    out.extend([units.join("\\"), bytes.join("\\")]);
    out.extend([format!("x{number:02x}"), format!("u{{{number:x}}}")]);
    out
}

/// Where the secrets of a text are; and the values of those in what it holds
/// encoded.
#[derive(Clone, Default)]
pub struct Hidden(Vec<Span>, Vec<String>);

impl Hidden {
    /// Looks for the secrets of a text, those written in base64, in
    /// hexadecimal or as in an address included.
    pub fn of(text: &str) -> Hidden {
        let mut hidden = Hidden(spans(text), Vec::new());
        let more = encoded(text, &Known::default(), LAYERS, &mut hidden.1);
        hidden.add(more);
        hidden
    }

    /// Looks also for the secrets known from the other texts.
    pub fn look_for(&mut self, text: &str, known: &Known) {
        if known.0.is_empty() {
            return;
        }
        let there = known.places(text).into_iter();
        let mut more: Vec<Span> = there.map(|at| Span { at, key: None }).collect();
        more.extend(encoded(text, known, LAYERS, &mut self.1));
        self.add(more);
    }

    /// Whether there is none.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    fn add(&mut self, more: Vec<Span>) {
        if more.is_empty() {
            return;
        }
        self.0.extend(more);
        self.0.sort_by_key(|s| (s.at.start, s.at.end));
        let mut out: Vec<Span> = Vec::with_capacity(self.0.len());
        for span in self.0.drain(..) {
            match out.last_mut() {
                Some(last) if span.at.start < last.at.end => {
                    last.at.end = last.at.end.max(span.at.end);
                    last.key = last.key.or(span.key);
                }
                _ => out.push(span),
            }
        }
        self.0 = out;
    }

    /// A piece of the text, its secrets replaced with what `cover` gives
    /// for each; `whole`: a private key is one, not one a line.
    fn cut(
        &self,
        text: &str,
        piece: Range<usize>,
        whole: bool,
        mut cover: impl FnMut(&str) -> String,
    ) -> String {
        let mut out = String::with_capacity(piece.len());
        let mut at = piece.start;
        let first = self.0.partition_point(|s| s.at.end <= piece.start);
        let mut rest = self.0[first..].iter().peekable();
        while let Some(span) = rest.next() {
            if span.at.start >= piece.end {
                break;
            }
            let mut end = span.at.end;
            if whole && span.key.is_some() {
                while let Some(line) = rest.next_if(|s| s.key == span.key) {
                    end = line.at.end;
                }
            }
            // A secret cut by the piece is hidden for what is left of it.
            let (from, to) = (span.at.start.max(at), end.min(piece.end));
            if from >= to {
                continue;
            }
            out.push_str(&text[at..from]);
            out.push_str(&cover(&text[from..to]));
            at = to;
        }
        out.push_str(&text[at..piece.end]);
        out
    }

    /// A piece of the text with [`DOTS`] in place of its secrets, and as
    /// many lines as it had.
    pub fn dotted(&self, text: &str, piece: Range<usize>) -> String {
        self.cut(text, piece, false, |_| DOTS.to_owned())
    }

    /// A piece of the text with a mark in place of each of its secrets.
    pub fn marked(&self, text: &str, piece: Range<usize>, marks: &mut Marks) -> String {
        self.cut(text, piece, true, |value| marks.mark(value))
    }

    /// Whether a secret of the text is no longer in another.
    pub fn is_gone_from(&self, text: &str, other: &str) -> bool {
        self.0.iter().any(|s| !other.contains(&text[s.at.clone()]))
    }
}

/// A piece of a text with [`DOTS`] in place of its secrets, wherever it says
/// them, the private keys and the values it cuts in two included.
pub fn dotted(text: &str, piece: Range<usize>) -> String {
    Known::default().hide(text, piece)
}

/// The runs of a text that hold a secret once decoded; `inner` takes the
/// secrets themselves.
fn encoded(text: &str, known: &Known, layers: usize, inner: &mut Vec<String>) -> Vec<Span> {
    let mut out = Vec::new();
    if layers == 0 {
        return out;
    }
    let mut tells = |plain: &str| {
        let found = spans(plain);
        let alone = found.iter().filter(|s| s.key.is_none());
        inner.extend(alone.map(|s| plain[s.at.clone()].to_owned()));
        !found.is_empty()
            || known.is_in(plain)
            || !encoded(plain, known, layers - 1, inner).is_empty()
    };
    wrapped(text, &mut tells, &mut out);
    let whole = |at: Range<usize>| Span { at, key: None };
    let bytes = text.as_bytes();
    let run = |from: usize, of: fn(u8) -> bool| {
        let len = bytes[from..].iter().take_while(|b| of(**b)).count();
        from..from + len
    };
    let base64 = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'-' | b'_');
    let address = |b: u8| b.is_ascii_graphic() && !matches!(b, b'"' | b'\'' | b'`' | b'<' | b'>');
    let mut at = 0;
    while at < bytes.len() {
        if !base64(bytes[at]) {
            at += 1;
            continue;
        }
        let mut r = run(at, base64);
        at = r.end;
        if r.len() < LEAST_ENCODED {
            continue;
        }
        let piece = &text[r.clone()];
        if from_base64(piece).is_some_and(|p| tells(&p))
            || from_hex(piece).is_some_and(|p| tells(&p))
        {
            // What fills the end of base64 goes with it.
            r.end += bytes[r.end..].iter().take_while(|b| **b == b'=').count();
            at = r.end;
            out.push(whole(r));
        }
    }
    // As in an address: `%40` for `@`.
    let mut at = 0;
    while let Some(sign) = text[at..].find('%') {
        let sign = at + sign;
        let before = bytes[at..sign].iter().rev();
        let start = sign - before.take_while(|b| address(**b)).count();
        let r = start..run(sign, address).end;
        at = r.end;
        let piece = &text[r.clone()];
        if piece.len() < 8 {
            continue;
        }
        if let Some(plain) = from_address(piece)
            && tells(&plain)
        {
            out.push(whole(r));
        }
    }
    out
}

/// The encoded texts cut in lines, as `base64` writes them and YAML holds
/// them: alone, a line of their middle tells nothing. The lines of one are
/// one secret, as those of a private key.
fn wrapped(text: &str, tells: &mut impl FnMut(&str) -> bool, out: &mut Vec<Span>) {
    // The lines, a `\n` written in a string between them as well.
    let mut lines: Vec<Range<usize>> = Vec::new();
    let mut from = 0;
    for (at, _) in text.match_indices('\n') {
        lines.push(from..at);
        from = at + 1;
    }
    lines.push(from..text.len());
    if text.contains("\\n") {
        lines = lines
            .into_iter()
            .flat_map(|l| {
                let mut parts = Vec::new();
                let mut from = l.start;
                for (at, _) in text[l.clone()].match_indices("\\n") {
                    parts.push(from..l.start + at);
                    from = l.start + at + 2;
                }
                parts.push(from..l.end);
                parts
            })
            .collect();
    }
    // The longest run of base64 of a line; `added`: without the `+` a diff
    // puts before it.
    let run = |i: usize, added: bool| {
        let line = lines.get(i)?;
        let start = line.start + usize::from(added && text[line.clone()].starts_with('+'));
        let mut best = start..start;
        let mut from = start;
        for (at, b) in text.as_bytes()[start..line.end].iter().enumerate() {
            let at = start + at;
            if !(b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/')) {
                from = at + 1;
            } else if at + 1 - from > best.len() {
                best = from..at + 1;
            }
        }
        (!best.is_empty()).then_some(best)
    };
    let mut i = 0;
    while i < lines.len() {
        let mut next = i + 1;
        for added in [false, true] {
            if added && !text[lines[i].clone()].starts_with('+') {
                // The first line of a value added may have its name before.
                let below = lines.get(i + 1).map(|l| &text[l.clone()]);
                if !below.is_some_and(|l| l.starts_with('+')) {
                    continue;
                }
            }
            let Some(first) = run(i, added).filter(|r| r.len() >= LEAST_LINE) else {
                continue;
            };
            let Some(second) = run(i + 1, added) else {
                continue;
            };
            let start = &text[first.clone()];
            if from_base64(start).is_none() && from_hex(start).is_none() {
                continue;
            }
            // All of the same width, but the first, after a name, and the
            // last.
            let width = first.len().max(second.len());
            let mut runs = vec![first];
            let mut last = None;
            while let Some(r) = run(i + runs.len(), added) {
                if r.len() != width {
                    last = Some(r).filter(|r| r.len() < width);
                    break;
                }
                runs.push(r);
            }
            let joined: String = runs.iter().map(|r| &text[r.clone()]).collect();
            // The last one only if the whole is a text: it may be a word of
            // the line after.
            let ended = last.as_ref().map(|r| joined.clone() + &text[r.clone()]);
            let ended = ended.filter(|e| decoded(e).is_some());
            let told = |e: &str, tells: &mut dyn FnMut(&str) -> bool| {
                from_base64(e).is_some_and(|p| tells(&p)) || from_hex(e).is_some_and(|p| tells(&p))
            };
            if ended.is_some_and(|e| told(&e, tells)) {
                runs.extend(last);
            } else if runs.len() < 2 || !told(&joined, tells) {
                // A long text without secrets is not read again from each of
                // its lines.
                if decoded(&joined).is_some() {
                    next = next.max(i + runs.len());
                }
                continue;
            }
            next = i + runs.len();
            let key = Some(usize::MAX - i);
            for mut at in runs {
                let after = text.as_bytes()[at.end..].iter();
                at.end += after.take_while(|b| **b == b'=').count();
                out.push(Span { at, key });
            }
            break;
        }
        i = next;
    }
}

/// The text behind a whole run of base64 or hexadecimal, to its last letter.
fn decoded(run: &str) -> Option<String> {
    let engine = &base64::engine::general_purpose::STANDARD_NO_PAD;
    let text = engine.decode(run).ok();
    let text = text.and_then(|b| String::from_utf8(b).ok());
    text.filter(|t| is_text(t.as_bytes()))
        .or_else(|| from_hex(run))
}

/// Whether decoded bytes may be a text.
fn is_text(bytes: &[u8]) -> bool {
    bytes
        .iter()
        .all(|b| *b >= b' ' && *b != 0x7f || matches!(b, b'\n' | b'\r' | b'\t'))
}

/// The text behind base64, cut at its end or not; none when it is not one.
fn from_base64(run: &str) -> Option<String> {
    let decode = |s: &str| {
        let engine = if s.contains(['-', '_']) {
            &base64::engine::general_purpose::URL_SAFE_NO_PAD
        } else {
            &base64::engine::general_purpose::STANDARD_NO_PAD
        };
        engine.decode(s).ok()
    };
    // Most runs are names of the code: their first letters tell.
    if !decode(run.get(..8)?).is_some_and(|b| b.is_ascii() && is_text(&b)) {
        return None;
    }
    let whole = decode(run).or_else(|| decode(&run[..run.len() - run.len() % 4]))?;
    let text = String::from_utf8_lossy(&whole).into_owned();
    is_text(text.as_bytes()).then_some(text)
}

/// The text behind hexadecimal, if there is one.
fn from_hex(run: &str) -> Option<String> {
    if !run.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let bytes: Option<Vec<u8>> = run
        .as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| {
            let digit = |b: u8| (b as char).to_digit(16);
            u8::try_from(digit(pair[0])? * 16 + digit(pair[1])?).ok()
        })
        .collect();
    let text = String::from_utf8(bytes?).ok()?;
    is_text(text.as_bytes()).then_some(text)
}

/// The text behind what an address holds; none when nothing was encoded.
fn from_address(run: &str) -> Option<String> {
    let bytes = run.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    let mut decoded = false;
    while at < bytes.len() {
        let digit = |i: usize| bytes.get(i).and_then(|b| (*b as char).to_digit(16));
        if bytes[at] == b'%'
            && let (Some(a), Some(b)) = (digit(at + 1), digit(at + 2))
        {
            out.push((a * 16 + b) as u8);
            decoded = true;
            at += 3;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    decoded.then(|| String::from_utf8_lossy(&out).into_owned())
}

/// The letters and digits of a text, in lower case: a mark written in
/// another way (`vyron-secret-1`) is still one, damaged.
fn plain(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// The marks of a question, and the secrets behind them. They stay in
/// memory, on this computer, as long as the answer is awaited.
pub struct Marks {
    /// How each starts.
    stem: String,
    values: Vec<String>,
    places: HashMap<String, usize>,
}

impl std::fmt::Debug for Marks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Never the values.
        write!(f, "Marks({})", self.values.len())
    }
}

impl Marks {
    /// Marks that none of these texts holds.
    pub fn apart_from<'a>(texts: impl IntoIterator<Item = &'a str>) -> Marks {
        let there: Vec<String> = texts
            .into_iter()
            .filter(|t| t.to_ascii_lowercase().contains("vyron"))
            .map(plain)
            .collect();
        let mut n = 0;
        let stem = loop {
            let stem = format!("{STEM}{}", letters(n));
            let bare = plain(&stem);
            if !there.iter().any(|t| t.contains(&bare)) {
                break stem;
            }
            n += 1;
        };
        Marks {
            stem,
            values: Vec::new(),
            places: HashMap::new(),
        }
    }

    /// Whether no secret was found.
    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    /// The first mark, to show the model what they look like.
    pub fn first(&self) -> Option<String> {
        (!self.is_empty()).then(|| self.name(0))
    }

    fn name(&self, place: usize) -> String {
        format!("{}_{}{TAIL}", self.stem, place + 1)
    }

    /// The mark of a secret: always the same for the same value.
    fn mark(&mut self, value: &str) -> String {
        // A value around another one, marked before: as it really is.
        let value = self.real(value);
        let place = match self.places.get(&value) {
            Some(place) => *place,
            None => {
                self.values.push(value.clone());
                self.places.insert(value, self.values.len() - 1);
                self.values.len() - 1
            }
        };
        self.name(place)
    }

    /// A text with the real values in place of the marks.
    fn real(&self, text: &str) -> String {
        if !text.contains(&self.stem) {
            return text.to_owned();
        }
        let mut out = text.to_owned();
        for (i, value) in self.values.iter().enumerate() {
            out = out.replace(&self.name(i), value);
        }
        out
    }

    /// The marks of a line, each with its place, and what is between them.
    fn found_in<'a>(&self, line: &'a str) -> (Vec<Range<usize>>, Vec<usize>, Vec<&'a str>) {
        let (mut at, mut places, mut between) = (Vec::new(), Vec::new(), Vec::new());
        let mut from = 0;
        for (start, stem) in line.match_indices(self.stem.as_str()) {
            let rest = line[start + stem.len()..].strip_prefix('_');
            let Some((number, _)) = rest.and_then(|r| r.split_once(TAIL)) else {
                continue;
            };
            let place = number.parse::<usize>().ok().and_then(|n| n.checked_sub(1));
            let Some(place) = place.filter(|p| *p < self.values.len()) else {
                continue;
            };
            let end = start + self.name(place).len();
            between.push(&line[from..start]);
            at.push(start..end);
            places.push(place);
            from = end;
        }
        between.push(&line[from..]);
        (at, places, between)
    }

    /// A line of the question, if it has a mark.
    fn asked_line(&self, line: &str) -> Option<Asked> {
        let (at, places, _) = self.found_in(line);
        if at.is_empty() {
            return None;
        }
        let seats = at.iter().map(|at| Seat::of(line, at));
        let (_, _, between) = self.found_in(line.trim());
        Some(Asked {
            seats: places.into_iter().zip(seats).collect(),
            between: between.into_iter().map(str::to_owned).collect(),
        })
    }

    /// Waits for the answer to a question, `sent` as the model reads it.
    pub fn answer_to<'a>(self, sent: impl IntoIterator<Item = &'a str>) -> Return {
        let mut lines = Vec::new();
        let mut asked = String::new();
        let mut dots = false;
        if !self.is_empty() {
            for text in sent {
                dots |= text.contains('•');
                asked.push_str(text);
                asked.push('\n');
                lines.extend(text.lines().filter_map(|l| self.asked_line(l)));
            }
        }
        let expected = (0..self.values.len()).collect();
        Return {
            bare: plain(&self.stem),
            marks: self,
            lines,
            asked,
            dots,
            into: Target::Same,
            expected,
            returned: HashSet::new(),
            stand_in: false,
            held: String::new(),
            line: String::new(),
            damaged: false,
        }
    }
}

/// `""`, `_QA`, `_QB`… `_QZ`, `_QAA`… (a Q, so that no sentence goes on
/// this way after the name).
fn letters(n: usize) -> String {
    let mut out = String::new();
    let mut n = n;
    while n > 0 {
        n -= 1;
        out.insert(0, char::from(b'A' + (n % 26) as u8));
        n /= 26;
    }
    if out.is_empty() {
        out
    } else {
        format!("_Q{out}")
    }
}

/// Where an answer goes: a secret of several lines, a private key, does not
/// fit everywhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// In place of the text it was asked about, in the same language.
    Same,
    /// In another language, where a string may have to stay on one line.
    Another,
    /// At the caret, a few lines at most: a key would be cut.
    Caret,
}

/// How a mark sits on its line.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Seat {
    /// The spaces the line starts with.
    indent: String,
    /// Whether nothing else is before it.
    alone: bool,
    /// The quote right before it, of a string that ends with its line in
    /// most languages: not one of three, nor a backtick.
    quote: Option<char>,
}

impl Seat {
    fn of(line: &str, at: &Range<usize>) -> Seat {
        let before = &line[..at.start];
        let quote = before.chars().next_back();
        Seat {
            indent: line[..line.len() - line.trim_start().len()].to_owned(),
            alone: before.trim().is_empty(),
            quote: quote.filter(|q| {
                let three = q.to_string().repeat(3);
                matches!(q, '"' | '\'') && !before.ends_with(&three)
            }),
        }
    }
}

/// A line of the question that has marks.
struct Asked {
    /// Its marks, and how each sits.
    seats: Vec<(usize, Seat)>,
    /// What is before the first, between them, and after the last.
    between: Vec<String>,
}

/// What the start of a text is, at a place where a mark may start.
enum Found {
    /// A mark: its length, and the number of its secret.
    Mark(usize, usize),
    /// What may still become one.
    Unfinished,
    /// What was one, and is not whole any more.
    Damaged,
    /// Something else.
    Nothing,
}

/// The answer to a question, as it comes: the real values are put back where
/// their marks come back, even cut between two pieces.
pub struct Return {
    marks: Marks,
    /// The start of a mark, its letters only.
    bare: String,
    /// The lines of the question that have marks.
    lines: Vec<Asked>,
    /// The question, as it was sent.
    asked: String,
    /// Whether it held dots of its own.
    dots: bool,
    /// Where the answer goes.
    into: Target,
    /// The secrets of the lines it takes the place of.
    expected: HashSet<usize>,
    /// Those that came back.
    returned: HashSet<usize>,
    /// It has dots the question did not have.
    stand_in: bool,
    /// The end of what came, that may be the start of a mark.
    held: String,
    /// The line being written, as the model wrote it.
    line: String,
    damaged: bool,
}

impl Return {
    /// Says where the answer goes, and the texts it takes the place of, as
    /// the model reads them (none: all the question).
    pub fn going(mut self, into: Target, instead_of: &[String]) -> Return {
        self.into = into;
        if !instead_of.is_empty() {
            let lines = instead_of.iter().flat_map(|t| t.lines());
            self.expected = lines.flat_map(|l| self.marks.found_in(l).1).collect();
        }
        self
    }

    /// Whether the answer has a mark that is unknown or damaged, or dots in
    /// place of a secret: put in a file, it would lose the secret.
    pub fn is_damaged(&self) -> bool {
        self.damaged
    }

    /// The next piece of the answer, its marks replaced with the real
    /// values. What may be the start of a mark waits for the next piece.
    pub fn feed(&mut self, piece: &str) -> String {
        if self.marks.is_empty() || self.damaged {
            return piece.to_owned();
        }
        let text = std::mem::take(&mut self.held) + piece;
        self.read(&text, false)
    }

    /// The end of the answer: what was still waiting.
    pub fn finish(&mut self) -> String {
        let text = std::mem::take(&mut self.held);
        if self.marks.is_empty() || self.damaged {
            return text;
        }
        let out = self.read(&text, true);
        let line = std::mem::take(&mut self.line);
        self.check(&line);
        // Dots of its own are its right, when no secret is missing.
        self.damaged |= self.stand_in && !self.dots && !self.expected.is_subset(&self.returned);
        out
    }

    /// The real value of a mark, on the line being written. A key keeps its
    /// lines one under the other, at the indentation the model gave it.
    fn value(&self, place: usize) -> String {
        let value = &self.marks.values[place];
        let Some((first, rest)) = value.split_once('\n') else {
            return value.clone();
        };
        let now = Seat::of(&self.line, &(self.line.len()..self.line.len()));
        let seats = || {
            let all = self.lines.iter().flat_map(|l| &l.seats);
            all.filter(|(p, _)| *p == place).map(|(_, seat)| seat)
        };
        let same = |s: &Seat| s.indent == now.indent && s.alone == now.alone;
        let Some(asked) = seats().next().filter(|_| !seats().any(same)) else {
            return value.clone();
        };
        // The spaces all its lines start with.
        let spaces = |l: &str| l.len() - l.trim_start().len();
        let written = rest.split('\n').filter(|l| !l.trim().is_empty());
        let common = written
            .min_by_key(|l| spaces(l))
            .map_or("", |l| &l[..spaces(l)]);
        let further = common.strip_prefix(asked.indent.as_str());
        let new = match (asked.alone, now.alone) {
            (true, true) => now.indent.clone() + further.unwrap_or_default(),
            (false, true) => now.indent.clone(),
            (true, false) => String::new(),
            (false, false) => match further.filter(|_| !asked.indent.is_empty()) {
                Some(further) => now.indent.clone() + further,
                None => return value.clone(),
            },
        };
        let mut out = first.to_owned();
        for line in rest.split('\n') {
            out.push('\n');
            match line.strip_prefix(common) {
                Some(line) if !line.trim().is_empty() => {
                    out.push_str(&new);
                    out.push_str(line);
                }
                _ => out.push_str(line),
            }
        }
        out
    }

    fn read(&mut self, text: &str, end: bool) -> String {
        let mut out = String::with_capacity(text.len());
        let mut at = 0;
        while let Some(c) = text[at..].chars().next() {
            let next = at + c.len_utf8();
            if c.eq_ignore_ascii_case(&'v') {
                match self.look(&text[at..], end) {
                    Found::Mark(len, place) => {
                        out.push_str(&self.value(place));
                        self.returned.insert(place);
                        self.line.push_str(&text[at..at + len]);
                        at += len;
                        continue;
                    }
                    Found::Unfinished => {
                        self.held = text[at..].to_owned();
                        return out;
                    }
                    Found::Damaged => self.damaged = true,
                    Found::Nothing => {}
                }
            }
            if c == '\n' {
                let line = std::mem::take(&mut self.line);
                self.check(&line);
            } else {
                self.line.push(c);
            }
            out.push(c);
            at = next;
        }
        out
    }

    /// What starts here; `end`: nothing comes after.
    fn look(&self, text: &str, end: bool) -> Found {
        // The exact name.
        let stem = self.marks.stem.as_str();
        if let Some(rest) = text.strip_prefix(stem).and_then(|r| r.strip_prefix('_')) {
            let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
            let after = &rest[digits..];
            if digits > 0 && after.starts_with(TAIL) {
                let place = rest[..digits].parse::<usize>().ok();
                let place = place.and_then(|n| n.checked_sub(1));
                return match place.filter(|p| *p < self.marks.values.len()) {
                    Some(place) => Found::Mark(stem.len() + 1 + digits + TAIL.len(), place),
                    None => Found::Damaged,
                };
            }
            let started = after.is_empty() || digits > 0 && TAIL.starts_with(after);
            return if started && !end {
                Found::Unfinished
            } else {
                Found::Damaged
            };
        }
        // Its letters, whatever is between them.
        let mut letters = self.bare.bytes();
        let mut wanted = letters.next();
        let mut between = 0;
        for c in text.chars() {
            let Some(letter) = wanted else {
                break;
            };
            if c.is_ascii() && c.to_ascii_lowercase() as u8 == letter {
                wanted = letters.next();
                between = 0;
            } else if matches!(c, '_' | '-' | '\\') && between < 2 {
                between += 1;
            } else {
                return Found::Nothing;
            }
        }
        match wanted {
            // The exact name may still come after its first letters.
            None if !end && (text.len() <= stem.len() && stem.starts_with(text)) => {
                Found::Unfinished
            }
            None => Found::Damaged,
            Some(_) if end => Found::Nothing,
            Some(_) => Found::Unfinished,
        }
    }

    /// Reads a line the model wrote: whether something else is in place of a
    /// secret of the question (`password = "****"`), and whether a key fits
    /// where it is put.
    fn check(&mut self, line: &str) {
        if self.damaged || line.trim().is_empty() {
            return;
        }
        let (at, places, _) = self.marks.found_in(line);
        for (at, place) in at.iter().zip(places) {
            if self.marks.values[place].contains('\n') && !self.fits(&Seat::of(line, at), place) {
                self.damaged = true;
                return;
            }
        }
        let line = line.trim();
        // Copied from the question, it hides nothing new.
        if self.asked.lines().any(|l| l.trim() == line) {
            return;
        }
        self.stand_in |= line.contains("•••");
        self.damaged = self.lines.iter().any(|asked| asked.lost_in(line));
    }

    /// Whether a secret of several lines can be where the model put it.
    fn fits(&self, seat: &Seat, place: usize) -> bool {
        match self.into {
            Target::Caret => false,
            Target::Another => seat.quote.is_none(),
            Target::Same => {
                let mut seats = self.lines.iter().flat_map(|l| &l.seats);
                seat.quote.is_none()
                    || seats.any(|(p, asked)| *p == place && asked.quote == seat.quote)
            }
        }
    }
}

impl Asked {
    /// Whether a line is this one with something else in place of one of
    /// its secrets, or has the same words before a stand-in.
    fn lost_in(&self, line: &str) -> bool {
        let first = self.between.first().map_or("", String::as_str);
        if first.len() >= 3
            && self
                .values_in(line)
                .is_some_and(|v| v.into_iter().any(stands_in))
        {
            return true;
        }
        self.between.windows(2).any(|pair| {
            let (before, after) = (last_of(&pair[0], 40), pair[1].chars().next());
            if before.len() < 3 || !before.contains(char::is_alphabetic) {
                return false;
            }
            line.match_indices(before).any(|(at, _)| {
                let rest = &line[at + before.len()..];
                let end = match after {
                    Some(c) => rest.find(c),
                    None => rest.find(char::is_whitespace),
                };
                stands_in(&rest[..end.unwrap_or(rest.len())])
            })
        })
    }

    /// What a line has in place of each mark, when the rest of it is the
    /// same.
    fn values_in<'a>(&self, line: &'a str) -> Option<Vec<&'a str>> {
        let (last, before) = self.between.split_last()?;
        let mut rest = line.strip_suffix(last.as_str())?;
        let mut out = Vec::new();
        for (i, words) in before.iter().enumerate() {
            let at = if i == 0 {
                rest.starts_with(words.as_str()).then_some(0)?
            } else {
                rest.find(words.as_str())?
            };
            if i > 0 {
                out.push(&rest[..at]);
            }
            rest = &rest[at + words.len()..];
        }
        out.push(rest);
        Some(out)
    }
}

/// The end of a text, of `most` bytes about.
fn last_of(text: &str, most: usize) -> &str {
    let mut from = text.len().saturating_sub(most);
    while !text.is_char_boundary(from) {
        from += 1;
    }
    &text[from..]
}

/// Whether a value is what a model writes in place of one it does not give:
/// `****`, `...`, `[REDACTED]`; not a name that says so, `${HIDDEN_KEY}`.
fn stands_in(value: &str) -> bool {
    let shape = |c: char| matches!(c, '•' | '*' | '.' | '…' | '·' | 'x' | 'X' | '#');
    if value.is_empty() || value.contains('$') {
        return false;
    }
    if value.chars().all(shape) || value.contains("•••") || value.contains("***") {
        return true;
    }
    let open = |c: char| matches!(c, '<' | '[' | '(' | '{' | '*');
    let framed = value.starts_with(open);
    // In a frame, the words may be joined: `<redacted-password>`.
    let words = value.split(|c: char| {
        !(c.is_alphanumeric() || matches!(c, '-' | '_')) || framed && !c.is_alphanumeric()
    });
    let mut said = false;
    for word in words.filter(|w| !w.is_empty()).map(str::to_lowercase) {
        match word.as_str() {
            "redacted" | "hidden" | "masked" | "omitted" => said = true,
            "secret" | "value" | "password" | "key" | "token" | "the" | "for" | "security"
            | "your" | "here" | "real" => {}
            _ => return false,
        }
    }
    said
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secrets::mask_text;

    /// A password somebody has in a variable: hidden though nothing in it
    /// says so, everywhere, and still so once given to another question.
    #[test]
    fn a_value_surely_secret_is_hidden_whatever_its_words() {
        let word = ["correct", "horse"].concat();
        let mut known = Known::default();
        known.add_value(&format!("{word}\n"));
        let mut other = Known::default();
        other.merge(&known);
        let hide = |known: &mut Known, text: &str| known.hide(text, 0..text.len());
        for known in [&mut known, &mut other] {
            assert_eq!(hide(known, &format!("is {word}.")), "is ••••.");
            let encoded = base64::engine::general_purpose::STANDARD.encode(&word);
            assert_eq!(hide(known, &format!("is {encoded}")), "is ••••");
            assert_eq!(format!("{known:?}"), "Known(1)");
        }
        // Too short, or what everybody has: the text could not be read.
        let mut known = Known::default();
        for value in ["", "horse", "postgres", "Password", "changeme"] {
            known.add_value(value);
        }
        let text = "a horse, a password, a base of postgres";
        assert_eq!(hide(&mut known, text), text);
    }

    /// The words of a password are also words of the code: alone at the edge
    /// of a line, they are not taken for a password cut there.
    #[test]
    fn the_words_of_a_value_stay_in_the_lines_of_a_text() {
        let mut known = Known::default();
        for words in [
            ["shop", "password"],
            ["development", "secret"],
            ["postgres", "dev1"],
        ] {
            known.add_value(&words.join("-"));
        }
        let text = "password: String,\n  password: x\nmode: development\nimage: postgres\n";
        assert_eq!(known.hide(text, 0..text.len()), text);
        // Where the text says that it was cut, they are what is left of it.
        let cut = "refused: development-se…\n… hop-password is wrong";
        assert_eq!(
            known.hide(cut, 0..cut.len()),
            "refused: ••••…\n… •••• is wrong"
        );
        // What is random is no word.
        let value = ["Zq8vRt", "2pLx91"].concat();
        known.add_value(&value);
        let cut = format!("refused: {}", &value[..9]);
        assert_eq!(known.hide(&cut, 0..cut.len()), "refused: ••••");
    }

    /// Runners show the values that differ as their language writes them.
    #[test]
    fn a_value_written_with_escapes_is_hidden() {
        let value = ["horse\"bat", "tery\\staple é'"].concat();
        let mut known = Known::default();
        known.add_value(&value);
        for shown in [
            value.clone(),
            // JSON, once and twice, and what Rust and Go print.
            "horse\\\"battery\\\\staple é'".to_owned(),
            "horse\\\\\\\"battery\\\\\\\\staple é'".to_owned(),
            // The same in ASCII only, and safe in a page.
            "horse\\\"battery\\\\staple \\u00e9'".to_owned(),
            "horse\\u0022battery\\\\staple \\u00E9\\u0027".to_owned(),
            // Python, a text and bytes.
            "horse\"battery\\\\staple é\\'".to_owned(),
            "horse\"battery\\\\staple \\xc3\\xa9\\'".to_owned(),
        ] {
            let text = format!("left: \"{shown}\", right: 1");
            let said = known.hide(&text, 0..text.len());
            assert_eq!(said, "left: \"••••\", right: 1", "{shown}");
        }
        // Several lines, on one.
        let mut known = Known::default();
        known.add_value("horse battery\nstaple");
        let text = r#"got "horse battery\nstaple""#;
        assert_eq!(known.hide(text, 0..text.len()), "got \"••••\"");
        for other in [r"horse battery\tstaple", r"horse\battery", "horse"] {
            assert_eq!(known.hide(other, 0..other.len()), other);
        }
    }

    /// The least that is known has 8 characters: 11 in base64, and an `=`.
    #[test]
    fn the_shortest_value_is_hidden_in_base64_too() {
        let value = ["blue", "tree"].concat();
        let mut known = Known::default();
        known.add_value(&value);
        let encoded = base64::engine::general_purpose::STANDARD.encode(&value);
        let text = format!("is {encoded}");
        assert_eq!(known.hide(&text, 0..text.len()), "is ••••");
    }

    /// The runner of the tests writes a name before each line.
    #[test]
    fn the_lines_of_a_value_are_hidden_one_by_one() {
        let (one, two) = ("Zq8vRt2p", "Lx91Kd7w");
        let mut known = Known::default();
        known.add_value(&format!("{one}\nfor the shop\n{two}"));
        let text = format!("1: {one}\n2: for the shop\n3: {two}");
        let said = known.hide(&text, 0..text.len());
        assert_eq!(said, "1: ••••\n2: for the shop\n3: ••••");
    }

    /// A token as GitHub writes them, made up.
    fn token() -> String {
        format!("ghp_{}", "Q7w8E9r0T1".repeat(4))
    }

    fn key() -> String {
        let kind = "RSA PRIVATE KEY";
        let body = format!("{}\n", "MIIEq7Zx+/9A".repeat(5)).repeat(6);
        format!("-----BEGIN {kind}-----\n{body}Qh4=\n-----END {kind}-----")
    }

    /// A text as a model reads it, with the marks of its secrets.
    fn marked(text: &str) -> (String, Marks) {
        let mut marks = Marks::apart_from([text]);
        let sent = Hidden::of(text).marked(text, 0..text.len(), &mut marks);
        (sent, marks)
    }

    /// What an answer that comes in these pieces becomes.
    fn back(question: &str, pieces: &[&str]) -> (String, bool) {
        let (sent, marks) = marked(question);
        let mut answer = marks.answer_to([sent.as_str()]);
        let mut out = String::new();
        for p in pieces {
            out.push_str(&answer.feed(p));
        }
        out.push_str(&answer.finish());
        (out, answer.is_damaged())
    }

    #[test]
    fn each_secret_has_its_mark_and_comes_back() {
        let password = ["Zq8vRt", "2pLx91"].concat();
        let code = format!(
            "let a = \"{0}\";\nlet password = \"{password}\";\nlet b = \"{0}\";\nconst K: &str = \"{1}\";\n",
            token(),
            key()
        );
        let (sent, _) = marked(&code);
        assert_eq!(
            sent,
            "let a = \"VYRON_SECRET_1_KEEP\";\nlet password = \"VYRON_SECRET_2_KEEP\";\nlet b = \"VYRON_SECRET_1_KEEP\";\nconst K: &str = \"VYRON_SECRET_3_KEEP\";\n"
        );
        assert_eq!(back(&code, &[&sent]), (code.clone(), false));
        // Cut anywhere in the answer, and letter by letter.
        for at in 0..=sent.len() {
            let (a, b) = sent.split_at(at);
            assert_eq!(back(&code, &[a, b]), (code.clone(), false), "{at}");
        }
        let letters: Vec<&str> = sent.split_inclusive(|_: char| true).collect();
        assert_eq!(back(&code, &letters), (code, false));
    }

    #[test]
    fn a_mark_is_not_one_of_the_text() {
        let text = format!("// VYRON_SECRET_1_KEEP\nlet t = \"{}\";", token());
        let (sent, _) = marked(&text);
        assert_eq!(
            sent,
            "// VYRON_SECRET_1_KEEP\nlet t = \"VYRON_SECRET_QA_1_KEEP\";"
        );
        // The one of the text stays as it is.
        assert_eq!(back(&text, &[&sent]), (text, false));
        // Beside other letters and digits, the secret alone changes.
        let password = ["Zq8vRt", "2pLx91"].concat();
        let glued = format!("password = \"{password}\"\nurl = \"a{password}7\"");
        let mut known = Known::default();
        let mut hidden = Hidden::of(&glued);
        known.add(&glued, &hidden);
        hidden.look_for(&glued, &known);
        let mut marks = Marks::apart_from([glued.as_str()]);
        let sent = hidden.marked(&glued, 0..glued.len(), &mut marks);
        assert!(!sent.contains(&password), "{sent}");
        let mut answer = marks.answer_to([sent.as_str()]);
        assert_eq!(answer.feed(&sent) + &answer.finish(), glued);
        assert!(!answer.is_damaged());
    }

    #[test]
    fn a_mark_unknown_or_damaged_and_dots_are_seen() {
        let line = format!("    password = \"{}\"", ["Zq8vRt", "2pLx91"].concat());
        for bad in [
            "    password = \"VYRON_SECRET_2_KEEP\"",
            "    password = \"VYRON_SECRET_0_KEEP\"",
            "    password = \"VYRON_SECRET_1\"",
            "    password = \"VYRON_SECRET_1_KEE\"",
            "    password = \"VYRON_SECRET\"",
            "    password = \"vyron_secret_1_keep\"",
            "    password = \"VYRON-SECRET-1-KEEP\"",
            "    password = \"VYRON\\_SECRET\\_1\\_KEEP\"",
            "    password = \"vyronSecret1\"",
            "    password = \"••••\"",
            "    password = \"********\"",
            "    password = \"...\"",
            "    password = \"[REDACTED]\"",
            "    password = \"VYRON_SECRET_1",
        ] {
            assert!(back(&line, &[bad]).1, "{bad}");
            // Letter by letter as well.
            let letters: Vec<&str> = bad.split_inclusive(|_: char| true).collect();
            assert!(back(&line, &letters).1, "{bad}");
        }
        // What does not lose it: the line gone, the value read elsewhere,
        // words that start alike.
        for good in [
            "    password = os.environ[\"PASSWORD\"]",
            "    # nothing here",
            "    v = \"VYRON is an editor\"",
            "    vyr",
            "    # the VYRON secret is kept",
            "    x = \"...\"",
        ] {
            let (text, damaged) = back(&line, &[good]);
            assert_eq!((text.as_str(), damaged), (good, false));
        }
        // Dots the question had are its own.
        let dots = format!("{line}\nMASK = \"••••\"");
        assert!(!back(&dots, &["MASK = \"••••\""]).1);
        // Without a secret, an answer is as it is.
        let odd = "VYRON_SECRET_9_KEEP ••••";
        assert_eq!(back("fn main() {}", &[odd]), (odd.to_owned(), false));
    }

    #[test]
    fn masking_twice_changes_nothing() {
        let password = ["Zq8vRt", "2pLx91"].concat();
        let texts = [
            format!("password = \"{password}\""),
            format!("url = \"postgres://nora:{password}@db.internal/shop\""),
            format!("t = \"{}\" # {}", token(), token()),
            format!("export DB_PASSWORD={password}\nAPI_TOKEN: {password}\n"),
            format!("curl -H 'Authorization: Bearer {password}{password}' --password {password}"),
            format!("password = \"{}#{password}\"", token()),
            format!("KEY = \"{}\"\nnext = 1", key()),
            key().replace('\n', "\n+"),
        ];
        for text in &texts {
            let dots = mask_text(text);
            assert!(
                !dots.contains(&password) && !dots.contains(&token()),
                "{dots}"
            );
            assert_eq!(mask_text(&dots), dots);
            let (once, _) = marked(text);
            assert!(
                !once.contains(&password) && !once.contains(&token()),
                "{once}"
            );
            assert!(Hidden::of(&once).is_empty(), "{once}");
            assert_eq!(mask_text(&once), once);
        }
    }

    #[test]
    fn what_the_piece_cuts_is_hidden_too() {
        let text = format!("before\n{}\nafter\nlet t = \"{}\";\nend", key(), token());
        let hidden = Hidden::of(&text);
        for at in 0..=text.len() {
            if !text.is_char_boundary(at) {
                continue;
            }
            for piece in [0..at, at..text.len()] {
                let sent = hidden.dotted(&text, piece.clone());
                for part in ["MIIE", "Zx+/9A", "Qh4=", "PRIVATE", "ghp_", "Q7w8", "E9r0"] {
                    assert!(!sent.contains(part), "{piece:?}: {sent}");
                }
                let mut marks = Marks::apart_from([text.as_str()]);
                let sent = hidden.marked(&text, piece.clone(), &mut marks);
                assert!(!sent.contains("Zx+/9A") && !sent.contains("E9r0"), "{sent}");
                // And the piece comes back as it was.
                let mut answer = marks.answer_to([sent.as_str()]);
                assert_eq!(answer.feed(&sent) + &answer.finish(), text[piece]);
            }
        }
    }

    #[test]
    fn a_secret_is_hidden_in_what_encodes_it() {
        let password = ["Zq8v@t", "2pLx91"].concat();
        let engine = &base64::engine::general_purpose::STANDARD;
        let plain = format!("{{\"password\": \"{password}\"}}");
        let once = engine.encode(&plain);
        let hexed: String = plain.bytes().map(|b| format!("{b:02x}")).collect();
        for shown in [&once, &engine.encode(&once), &hexed] {
            let text = format!("Input:\n{shown}\nend");
            let sent = Hidden::of(&text).dotted(&text, 0..text.len());
            assert_eq!(sent, "Input:\n••••\nend");
            assert!(Hidden::of(&sent).is_empty());
        }
        // Known from elsewhere, it is found alone, and in an address.
        let from = format!("password = \"{password}\"");
        let mut known = Known::default();
        known.add(&from, &Hidden::of(&from));
        for shown in [
            password.clone(),
            engine.encode(format!("nora:{password}")),
            password.replace('@', "%40"),
        ] {
            let text = format!("error: {shown} refused");
            let mut hidden = Hidden::of(&text);
            hidden.look_for(&text, &known);
            assert_eq!(
                hidden.dotted(&text, 0..text.len()),
                "error: •••• refused",
                "{shown}"
            );
        }
    }

    /// What an answer becomes, in place of all the question.
    fn put(question: &str, into: Target, answer: impl Fn(&str) -> String) -> (String, bool) {
        let (sent, marks) = marked(question);
        let mut back = marks
            .answer_to([sent.as_str()])
            .going(into, std::slice::from_ref(&sent));
        let answer = answer(&sent);
        let mut out = String::new();
        for c in answer.split_inclusive(|_: char| true) {
            out.push_str(&back.feed(c));
        }
        out.push_str(&back.finish());
        (out, back.is_damaged())
    }

    #[test]
    fn a_secret_said_again_is_hidden_too() {
        let password = ["Zq8v/Rt", "2pLx91"].concat();
        let text = format!("password = \"{password}\"\nconnect(\"nora\", \"{password}\")\n");
        assert_eq!(
            dotted(&text, 0..text.len()),
            "password = \"••••\"\nconnect(\"nora\", \"••••\")\n"
        );
        // Known from what is encoded, and cut by the end or the start of a
        // line.
        let engine = &base64::engine::general_purpose::STANDARD;
        let from = engine.encode(format!("password = \"{password}\""));
        let mut known = Known::default();
        assert_eq!(known.hide(&from, 0..from.len()), "••••");
        let (head, tail) = (&password[..9], &password[4..]);
        let cut = format!("refused: {head}\n{tail} is wrong\nZq8v is not");
        assert_eq!(
            known.hide(&cut, 0..cut.len()),
            "refused: ••••\n•••• is wrong\nZq8v is not"
        );
        // Its number, never its values.
        assert_eq!(format!("{known:?}"), "Known(2)");
    }

    #[test]
    fn a_token_cut_by_its_text_is_hidden() {
        for cut in [&token()[..25], &["AKIA", "Q7W8E9R0T1"].concat()] {
            let text = format!("```\nt {cut}\n```");
            assert_eq!(dotted(&text, 0..text.len()), "```\nt ••••\n```");
        }
        let url = format!("postgres://nora:{}", ["Zq8vRt", "2p"].concat());
        assert_eq!(dotted(&url, 0..url.len()), "postgres://nora:••••");
        for plain in ["http://localhost:8080", "npm_config_cache", "hf_models"] {
            assert_eq!(dotted(plain, 0..plain.len()), plain);
        }
    }

    #[test]
    fn a_key_encoded_on_several_lines_is_hidden_whole() {
        let engine = &base64::engine::general_purpose::STANDARD;
        let plain = key() + "\n";
        let hexed: String = plain.bytes().map(|b| format!("{b:02x}")).collect();
        for (encoded, width) in [(engine.encode(&plain), 76), (hexed, 60)] {
            let lines: Vec<&str> = (0..encoded.len().div_ceil(width))
                .map(|i| &encoded[i * width..encoded.len().min((i + 1) * width)])
                .collect();
            assert!(lines.len() > 5);
            for (before, first, next) in [
                ("$ base64 server_rsa\n", "", ""),
                ("data:\n  tls.key: |\n", "    ", "    "),
                ("", "tls.key: ", "         "),
                ("@@ -1 +1,9 @@\n", "+    ", "+    "),
                ("@@ -1 +1,9 @@\n", "+", "+"),
                ("", "   12  ", "   12  "),
                ("{\"key\": ", "\"", ""),
            ] {
                // The last one: in a string, `\n` for the ends of lines.
                let end = if first == "\"" { "\\n" } else { "\n" };
                let mut text = format!("{before}{first}");
                text.push_str(&lines.join(&format!("{end}{next}")));
                text.push_str(if first == "\"" {
                    "\"}\n"
                } else {
                    "\nretries: 3\n"
                });
                let sent = dotted(&text, 0..text.len());
                for l in &lines {
                    assert!(!sent.contains(l), "{l} is in\n{sent}");
                }
                assert!(sent.starts_with(before), "{sent}");
                assert!(first == "\"" || sent.contains("\nretries: 3"), "{sent}");
                // Marked, it is one secret, and comes back.
                let (sent, _) = marked(&text);
                assert_eq!(sent.matches("_KEEP").count(), 1, "{sent}");
                assert_eq!(back(&text, &[&sent]), (text, false));
            }
        }
    }

    #[test]
    fn a_key_follows_the_indentation_of_its_mark() {
        let block = |deep: &str| {
            let key = key().replace('\n', &format!("\n{deep}  "));
            format!("{deep}tls.key: |\n{deep}  {key}\n{deep}retries: 3\n")
        };
        let deeper = |sent: &str| {
            let lines = sent.lines().map(|l| format!("  {l}\n"));
            lines.collect::<String>()
        };
        assert_eq!(
            put(&block("  "), Target::Same, deeper),
            (block("    "), false)
        );
        assert_eq!(put(&block(""), Target::Same, deeper), (block("  "), false));
        let shallower = |sent: &str| sent.replace("\n    ", "\n  ").replace("  tls", "tls");
        let once = |sent: &str| shallower(sent).replace("\n  retries", "\nretries");
        assert_eq!(put(&block("  "), Target::Same, once), (block(""), false));
        // From a string of several lines to a block.
        let code = format!("KEY = \"\"\"{}\"\"\"\n", key());
        let yaml = |_: &str| "key: |\n  VYRON_SECRET_1_KEEP\n".to_owned();
        let wanted = format!("key: |\n  {}\n", key().replace('\n', "\n  "));
        assert_eq!(put(&code, Target::Another, yaml), (wanted, false));
        // In the string it was in, it does not move.
        let nested = |sent: &str| format!("if on:\n    {sent}");
        let wanted = format!("if on:\n    {code}");
        assert_eq!(put(&code, Target::Same, nested), (wanted, false));
    }

    #[test]
    fn a_key_goes_neither_in_a_string_of_one_line_nor_in_a_suggestion() {
        let yaml = format!("key: |\n  {}\n", key().replace('\n', "\n  "));
        let string = |_: &str| "KEY = \"VYRON_SECRET_1_KEEP\"".to_owned();
        assert!(put(&yaml, Target::Same, string).1);
        // A string of Rust holds several lines, one of Python does not.
        let rust = format!("const KEY: &str = \"{}\";", key());
        assert!(!put(&rust, Target::Same, str::to_owned).1);
        assert!(put(&rust, Target::Another, string).1);
        assert!(put(&yaml, Target::Caret, |_| "VYRON_SECRET_1_KEEP".into()).1);
    }

    #[test]
    fn each_secret_of_a_line_is_looked_after() {
        let line = format!(
            "connect(\"{}\", token = \"{}\")",
            token(),
            ["Zq8vRt", "2pLx91"].concat()
        );
        let (sent, _) = marked(&line);
        let (one, two) = ("VYRON_SECRET_1_KEEP", "VYRON_SECRET_2_KEEP");
        assert!(sent.contains(one) && sent.contains(two), "{sent}");
        for lost in [one, two] {
            for with in ["********", "...", "[REDACTED]", "<hidden>", "••••"] {
                let answer = |s: &str| s.replace(lost, with);
                assert!(put(&line, Target::Same, answer).1, "{lost}: {with}");
            }
        }
        // The rest of the line changed too.
        let answer = |s: &str| s.replace(two, "****").replace(')', ", retries = 3)");
        assert!(put(&line, Target::Same, answer).1);
        let read = |s: &str| s.replace(two, "\" + os.environ[\"T\"] + \"");
        assert!(!put(&line, Target::Same, read).1);
    }

    #[test]
    fn dots_that_replace_no_secret_are_the_change_asked() {
        let password = ["Zq8vRt", "2pLx91"].concat();
        let page = format!("const apiKey = \"{password}\";\n<input placeholder=\"Password\">\n");
        let bullets = |s: &str| s.replace("Password", "••••••••");
        let (text, damaged) = put(&page, Target::Same, bullets);
        assert!(!damaged && text.contains(&password) && text.contains("••••••••"));
        // With the secret gone, they may be in its place.
        let renamed = |_: &str| "let key = \"••••\";".to_owned();
        assert!(put(&page, Target::Same, renamed).1);
        // A name that says it is hidden is a name.
        let yaml = format!("password: {password}");
        for good in ["${HIDDEN_PASSWORD}", "HIDDEN_PASSWORD", "$MASKED"] {
            let answer = |_: &str| format!("password: {good}");
            assert!(!put(&yaml, Target::Same, answer).1, "{good}");
        }
        for bad in [
            "REDACTED",
            "<redacted-password>",
            "***REDACTED***",
            "(hidden value)",
        ] {
            let answer = |_: &str| format!("password: {bad}");
            assert!(put(&yaml, Target::Same, answer).1, "{bad}");
        }
    }

    #[test]
    fn ordinary_code_is_left_as_it_is() {
        for line in [
            "fn password(user: &User) -> Option<String> {",
            "let password = read_password()?;",
            "password: Option<String>,",
            "const PASSWORD_LENGTH: usize = 12;",
            "if password == other.password {",
            "password = \"Mot de passe oublié ?\"",
            "\"password\": \"Contraseña\",",
            "api_key = os.environ[\"API_KEY\"]",
            "token = config.get(\"token\")",
            "let token = self.next_token();",
            "token_type = \"identifier\"",
            "SECRET_FILE=/run/secrets/db1",
            "http://localhost:8080/v1/chat",
            "class=\"sk-spinner sk-dot\"",
            "let first_word_of_answer = code_of_the_answer(answer);",
            "format!(\"{}% of {}\", done, total_number_of_files)",
            "TOKEN=${{ secrets.GITHUB_TOKEN }}",
            "PASSWORD=$(cat /run/password)",
        ] {
            assert_eq!(mask_text(line), line);
            assert!(Hidden::of(line).is_empty(), "{line}");
        }
        // What is taken for a secret by mistake still comes back.
        let wrong =
            "\"password\": \"Passwort\",\nclass=\"sk-loading-indicator-with-animated-dots\"";
        let (sent, _) = marked(wrong);
        assert_ne!(sent, wrong);
        assert_eq!(back(wrong, &[&sent]), (wrong.to_owned(), false));
    }

    /// The sources of VYRON, its tests and its texts: few of their lines are
    /// hidden, and all of them come back.
    #[test]
    fn the_sources_of_vyron_come_back() {
        let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut files = vec![crates.clone()];
        let (mut lines, mut hidden, mut read) = (0, 0, 0);
        while let Some(path) = files.pop() {
            if path.is_dir() {
                files.extend(std::fs::read_dir(path).unwrap().map(|e| e.unwrap().path()));
                continue;
            }
            let kind = path.extension().and_then(|e| e.to_str()).unwrap_or("");
            if !["rs", "toml", "js", "py", "css", "html"].contains(&kind) {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            read += 1;
            lines += text.lines().count();
            hidden += Hidden::of(&text).0.len();
            let (sent, damaged) = {
                let (sent, marks) = marked(&text);
                let mut answer = marks.answer_to([sent.as_str()]);
                let out = answer.feed(&sent) + &answer.finish();
                (out, answer.is_damaged())
            };
            assert!(sent == text && !damaged, "{}", path.display());
        }
        assert!(read > 100, "{read}");
        assert!(hidden * 500 < lines, "{hidden} hidden in {lines} lines");
    }

    /// A file of 10,000 lines is read once a question, on a thread of its
    /// own: what it takes is printed, and must stay in proportion.
    #[test]
    fn ten_thousand_lines_are_read_quickly() {
        let mut text = String::new();
        for n in 0..10_000 {
            match n % 50 {
                0 => text.push_str("    let token = self.next_token(&mut state)?;\n"),
                7 => text
                    .push_str("    // https://example.com/docs?page=a%20b is where it is told\n"),
                _ => text
                    .push_str("    let total_of_the_cart = items.iter().map(Item::price).sum();\n"),
            }
        }
        text.push_str(&format!("let t = \"{}\";\n", token()));
        let start = std::time::Instant::now();
        let hidden = Hidden::of(&text);
        let time = start.elapsed();
        println!("{} bytes in {time:?}", text.len());
        assert_eq!(hidden.0.len(), 1);
        assert!(time.as_secs() < 5, "{time:?}");
    }
}
