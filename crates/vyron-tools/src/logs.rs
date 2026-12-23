//! Log Lens: a log file made readable. Each entry gets its level, its
//! time and its message, from plain text, JSON lines or `key=value` pairs;
//! stack traces stay with the entry they belong to; similar messages are
//! grouped by their pattern (numbers, ids and quoted values set aside).

use regex::Regex;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

/// How serious an entry is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Level {
    /// The finest detail.
    Trace,
    /// For whoever debugs.
    Debug,
    /// What happens.
    Info,
    /// Something to look at.
    Warn,
    /// Something failed.
    Error,
    /// Everything stopped.
    Fatal,
}

impl Level {
    /// Every level, the mildest first.
    pub const ALL: [Level; 6] = [
        Level::Trace,
        Level::Debug,
        Level::Info,
        Level::Warn,
        Level::Error,
        Level::Fatal,
    ];

    /// The level a word names: `ERROR`, `warn`, `[INFO]`, `E`…
    pub fn parse(word: &str) -> Option<Level> {
        let w = word.trim_matches(|c: char| !c.is_ascii_alphanumeric());
        Some(match w.to_ascii_uppercase().as_str() {
            "TRACE" | "TRC" | "FINEST" | "FINER" => Level::Trace,
            "DEBUG" | "DBG" | "FINE" | "VERBOSE" => Level::Debug,
            "INFO" | "INF" | "NOTICE" => Level::Info,
            "WARN" | "WARNING" | "WRN" => Level::Warn,
            "ERROR" | "ERR" | "SEVERE" | "EXCEPTION" => Level::Error,
            "FATAL" | "CRITICAL" | "CRIT" | "PANIC" | "EMERG" | "ALERT" => Level::Fatal,
            _ => return None,
        })
    }

    /// The level a number names, as pino and bunyan write them.
    fn from_number(n: f64) -> Option<Level> {
        Some(match n as i64 {
            10 => Level::Trace,
            20 => Level::Debug,
            30 => Level::Info,
            40 => Level::Warn,
            50 => Level::Error,
            60 => Level::Fatal,
            _ => return None,
        })
    }

    /// Its index in [`Level::ALL`].
    pub fn index(self) -> usize {
        self as usize
    }

    /// Its name, in capitals.
    pub fn name(self) -> &'static str {
        match self {
            Level::Trace => "TRACE",
            Level::Debug => "DEBUG",
            Level::Info => "INFO",
            Level::Warn => "WARN",
            Level::Error => "ERROR",
            Level::Fatal => "FATAL",
        }
    }
}

/// One entry of the log: a line, and the lines that go with it (a stack
/// trace, a long message).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Entry {
    /// Its first line in the file, from 0.
    pub line: usize,
    /// How many lines it takes.
    pub lines: usize,
    /// Its level, when it says one.
    pub level: Option<Level>,
    /// When it was written, in milliseconds since 1970 (as written: the
    /// time zone, when given, is applied).
    pub time: Option<i64>,
    /// The time as written.
    pub stamp: String,
    /// What it says, without its time and level.
    pub message: String,
    /// The other fields of a JSON or `key=value` entry.
    pub fields: Vec<(String, String)>,
    /// All its text, its lines joined.
    pub text: String,
}

impl Entry {
    /// The pattern of its message: its first line, what varies set aside.
    pub fn template(&self) -> String {
        template(self.message.lines().next().unwrap_or(""))
    }
}

/// A kind of message, and how many times it came.
#[derive(Debug, Clone, PartialEq)]
pub struct Pattern {
    /// The message with its numbers, ids and quoted values set aside.
    pub template: String,
    /// How many entries have it.
    pub count: usize,
    /// The worst level among them.
    pub level: Option<Level>,
    /// The first entry (index in [`Log::entries`]).
    pub first: usize,
    /// The last entry.
    pub last: usize,
}

/// A log, read.
#[derive(Debug, Clone, Default)]
pub struct Log {
    /// Its entries, in the order of the file.
    pub entries: Vec<Entry>,
    /// Whether its lines say their time or level: then a line that says
    /// neither goes with the entry before.
    pub structured: bool,
    /// What there was before a last line not yet written in full: how many
    /// entries, and the last of them, which the line may have joined.
    before: Option<(usize, Option<Entry>)>,
}

/// How the bars of the histogram cut a log: slices of time when its entries
/// say it, else of their positions in the file.
#[derive(Debug, Clone, Copy)]
pub struct Slices {
    /// Whether they are slices of time.
    pub timed: bool,
    first: i64,
    last: i64,
    count: i64,
}

impl Slices {
    /// How long they are together.
    fn length(&self) -> i128 {
        // A time stands alone at the end of the last slice; a position is
        // one long.
        (i128::from(self.last) - i128::from(self.first) + i128::from(!self.timed)).max(1)
    }

    /// The slice this time (or position) falls in.
    fn of(&self, at: i64) -> usize {
        let slot = (i128::from(at) - i128::from(self.first)) * i128::from(self.count);
        (slot / self.length()).clamp(0, i128::from(self.count) - 1) as usize
    }

    /// The first and the last time (or position) of a slice, both in it:
    /// what is on the edge of two belongs to one. The last is before the
    /// first in a slice too short to hold any.
    pub fn period(&self, slice: usize) -> (i64, i64) {
        let count = i128::from(self.count);
        // The first one the division above puts in this slice.
        let start = |k: i128| {
            let at = (k * self.length() + count - 1) / count;
            (i128::from(self.first) + at) as i64
        };
        let k = slice as i128;
        let end = if k + 1 >= count {
            self.last
        } else {
            start(k + 1) - 1
        };
        (start(k), end)
    }
}

/// Days since 1970-01-01 of a date of the proleptic Gregorian calendar.
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The time at the start of `text`: `2024-05-01T12:00:00.123Z`,
/// `2024-05-01 12:00:00,123 +02:00`, `2024/05/01 12:00:00`. Gives the
/// time in milliseconds and how many bytes it took.
pub fn parse_time(text: &str) -> Option<(i64, usize)> {
    static TIME: OnceLock<Regex> = OnceLock::new();
    let re = TIME.get_or_init(|| {
        vyron_core::pattern::fixed(
            r"^(\d{4})[-/](\d{2})[-/](\d{2})[T ](\d{2}):(\d{2}):(\d{2})(?:[.,](\d{1,9}))?(?:\s?(Z|[+-]\d{2}:?\d{2}))?",
        )
    });
    let c = re.captures(text)?;
    let n = |i: usize| {
        c.get(i)
            .map_or(0, |m| m.as_str().parse::<i64>().unwrap_or(0))
    };
    let (y, mo, d, h, mi, s) = (n(1), n(2), n(3), n(4), n(5), n(6));
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) || h > 23 || mi > 59 || s > 60 {
        return None;
    }
    let millis = c.get(7).map_or(0, |m| {
        let digits: String = m.as_str().chars().chain("000".chars()).take(3).collect();
        digits.parse::<i64>().unwrap_or(0)
    });
    let mut t = ((days_from_civil(y, mo, d) * 24 + h) * 60 + mi) * 60 + s;
    if let Some(zone) = c.get(8).map(|m| m.as_str()).filter(|z| *z != "Z") {
        let digits: String = zone.chars().filter(char::is_ascii_digit).collect();
        let hours: i64 = digits[..2].parse().unwrap_or(0);
        let minutes: i64 = digits[2..].parse().unwrap_or(0);
        let offset = (hours * 60 + minutes) * 60;
        t -= if zone.starts_with('-') {
            -offset
        } else {
            offset
        };
    }
    Some((t * 1000 + millis, c.get(0)?.end()))
}

/// A time written as a number: seconds, or milliseconds when large.
fn number_time(n: f64) -> i64 {
    if n > 1e12 {
        n as i64
    } else {
        (n * 1000.0) as i64
    }
}

/// The keys that hold the level, the message and the time.
const LEVEL_KEYS: &[&str] = &[
    "level",
    "lvl",
    "severity",
    "levelname",
    "log.level",
    "loglevel",
];
const MESSAGE_KEYS: &[&str] = &["msg", "message", "event", "text", "log"];
const TIME_KEYS: &[&str] = &[
    "time",
    "timestamp",
    "ts",
    "@timestamp",
    "t",
    "datetime",
    "date",
];

/// Fills `entry` from fields: its level, message and time, and the rest.
fn from_fields(entry: &mut Entry, fields: Vec<(String, String, Option<f64>)>) {
    for (key, value, number) in fields {
        let k = key.to_ascii_lowercase();
        if entry.level.is_none() && LEVEL_KEYS.contains(&k.as_str()) {
            entry.level = Level::parse(&value).or_else(|| number.and_then(Level::from_number));
            if entry.level.is_some() {
                continue;
            }
        }
        if entry.message.is_empty() && MESSAGE_KEYS.contains(&k.as_str()) {
            entry.message = value;
            continue;
        }
        if entry.time.is_none() && TIME_KEYS.contains(&k.as_str()) {
            let time = parse_time(&value)
                .map(|t| t.0)
                .or_else(|| number.map(number_time));
            if let Some(t) = time {
                entry.time = Some(t);
                entry.stamp = value;
                continue;
            }
        }
        entry.fields.push((key, value));
    }
    if entry.message.is_empty() {
        entry.message = entry
            .fields
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join(" ");
    }
}

/// Reads a JSON line.
fn json(line: &str) -> Option<Entry> {
    let value: serde_json::Value = serde_json::from_str(line.trim()).ok()?;
    let map = value.as_object()?;
    let fields = map
        .iter()
        .map(|(k, v)| {
            let text = match v {
                serde_json::Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            (k.clone(), text, v.as_f64())
        })
        .collect();
    let mut entry = Entry::default();
    from_fields(&mut entry, fields);
    Some(entry)
}

/// Reads `key=value` pairs (logfmt): only when there is a level or a
/// message among them.
fn logfmt(line: &str) -> Option<Entry> {
    static PAIR: OnceLock<Regex> = OnceLock::new();
    let re = PAIR.get_or_init(|| {
        vyron_core::pattern::fixed(r#"([A-Za-z_][\w.@-]*)=("(?:[^"\\]|\\.)*"|\S*)"#)
    });
    let mut fields = Vec::new();
    for c in re.captures_iter(line) {
        let key = c[1].to_owned();
        let raw = &c[2];
        let value = if raw.len() >= 2 && raw.starts_with('"') && raw.ends_with('"') {
            raw[1..raw.len() - 1].replace("\\\"", "\"")
        } else {
            raw.to_owned()
        };
        let number = value.parse::<f64>().ok();
        fields.push((key, value, number));
    }
    let named = |keys: &[&str]| {
        fields
            .iter()
            .any(|f| keys.contains(&f.0.to_ascii_lowercase().as_str()))
    };
    if fields.len() < 2 || !(named(LEVEL_KEYS) || named(MESSAGE_KEYS)) {
        return None;
    }
    let mut entry = Entry::default();
    from_fields(&mut entry, fields);
    Some(entry)
}

/// Reads a line of plain text: a time at its start (maybe in brackets), a
/// level among its first words, the rest is the message.
fn plain(line: &str) -> Entry {
    let mut entry = Entry::default();
    let mut rest = line;
    let start = rest.len() - rest.trim_start_matches(['[', ' ']).len();
    if let Some((t, len)) = parse_time(&rest[start..]) {
        entry.time = Some(t);
        entry.stamp = rest[start..start + len].to_owned();
        rest = rest[start + len..].trim_start_matches([']', ' ', '\t', '|', '-']);
    }
    // The level: one of the first words, alone or before a colon.
    let mut offset = 0;
    for (i, word) in rest.split_inclusive(char::is_whitespace).enumerate() {
        if i >= 5 {
            break;
        }
        let token = word.trim();
        let first = token.split([':', '|']).next().unwrap_or("");
        let level = Level::parse(first).filter(|_| {
            // A short code (`E`, `W`) only in brackets; a word must be the
            // whole token, or what comes before a colon.
            first
                .trim_matches(|c: char| !c.is_ascii_alphanumeric())
                .len()
                > 1
        });
        if let Some(level) = level {
            entry.level = Some(level);
            let after = offset + word.find(first).unwrap_or(0) + first.len();
            entry.message = rest[after..]
                .trim_start_matches([']', ')', ':', '|', '-', ' ', '\t'])
                .to_owned();
            // Python: `ERROR:root:the message`.
            if let Some(m) = entry.message.strip_prefix("root:") {
                entry.message = m.to_owned();
            }
            break;
        }
        offset += word.len();
    }
    if entry.level.is_none() {
        entry.message = rest.trim().to_owned();
    }
    entry
}

/// Reads one line.
pub fn parse_line(line: &str) -> Entry {
    let trimmed = line.trim_start();
    let mut entry = if trimmed.starts_with('{') {
        json(trimmed).unwrap_or_else(|| plain(line))
    } else if line.contains('=') {
        logfmt(line).unwrap_or_else(|| plain(line))
    } else {
        plain(line)
    };
    entry.text = line.to_owned();
    entry.lines = 1;
    entry
}

/// Whether a line goes on with the entry before: it says neither a time
/// nor a level, and looks like a trace or a continuation.
fn goes_on(line: &str, entry: &Entry, structured: bool) -> bool {
    if entry.time.is_some() || entry.level.is_some() {
        return false;
    }
    let first = line.chars().next();
    first.is_some_and(char::is_whitespace)
        || line.starts_with("at ")
        || line.starts_with("Caused by")
        || line.starts_with("...")
        || line.starts_with("Traceback")
        || structured
}

impl Log {
    /// Reads a log; `first_line` is the number of the first line of `text`
    /// in its file.
    pub fn parse(text: &str, first_line: usize) -> Log {
        let mut log = Log::default();
        // Structured when most of its first lines say a time or a level.
        let sample: Vec<Entry> = text.lines().take(200).map(parse_line).collect();
        let said = sample
            .iter()
            .filter(|e| e.time.is_some() || e.level.is_some())
            .count();
        log.structured = !sample.is_empty() && said * 10 >= sample.len() * 3;
        log.append(text, first_line);
        log
    }

    /// Reads the last line, whose end is not written yet: it is taken back
    /// when more is read, to be read again in full.
    pub fn append_unfinished(&mut self, text: &str, line: usize) {
        self.take_back();
        if text.is_empty() {
            return;
        }
        let before = (self.entries.len(), self.entries.last().cloned());
        self.append(text, line);
        self.before = Some(before);
    }

    /// Takes back what [`Log::append_unfinished`] read.
    fn take_back(&mut self) {
        let Some((count, last)) = self.before.take() else {
            return;
        };
        self.entries.truncate(count);
        if let (Some(entry), Some(last)) = (self.entries.last_mut(), last) {
            *entry = last;
        }
    }

    /// Reads more lines, the first of them `first_line` in the file.
    pub fn append(&mut self, text: &str, first_line: usize) {
        self.take_back();
        for (i, line) in text.lines().enumerate() {
            let line = line.strip_suffix('\r').unwrap_or(line);
            if line.trim().is_empty() {
                continue;
            }
            let entry = parse_line(line);
            if let Some(last) = self.entries.last_mut()
                && goes_on(line, &entry, self.structured)
            {
                last.text.push('\n');
                last.text.push_str(line);
                last.lines += 1;
                if last.message.is_empty() {
                    last.message = line.trim().to_owned();
                }
                continue;
            }
            self.entries.push(Entry {
                line: first_line + i,
                ..entry
            });
        }
    }

    /// How many entries of each level, in the order of [`Level::ALL`], and
    /// then those without a level.
    pub fn counts(&self) -> [usize; 7] {
        let mut out = [0; 7];
        for e in &self.entries {
            out[e.level.map_or(6, Level::index)] += 1;
        }
        out
    }

    /// The first and the last time.
    pub fn span(&self) -> Option<(i64, i64)> {
        let mut times = self.entries.iter().filter_map(|e| e.time);
        let first = times.next()?;
        let (lo, hi) = times.fold((first, first), |(lo, hi), t| (lo.min(t), hi.max(t)));
        Some((lo, hi))
    }

    /// The entries in `buckets` slices, of time when the entries say it,
    /// else of the file: how many of each level in each (as
    /// [`Log::counts`]). Only the entries `keep` keeps.
    pub fn histogram(&self, buckets: usize, keep: impl Fn(&Entry) -> bool) -> Vec<[usize; 7]> {
        let slices = self.slices(buckets);
        let mut out = vec![[0; 7]; buckets.max(1)];
        for (i, e) in self.entries.iter().enumerate() {
            if !keep(e) {
                continue;
            }
            let at = match e.time {
                _ if !slices.timed => i as i64,
                Some(t) => t,
                None => continue,
            };
            out[slices.of(at)][e.level.map_or(6, Level::index)] += 1;
        }
        out
    }

    /// The slices of a histogram of `buckets` bars.
    pub fn slices(&self, buckets: usize) -> Slices {
        let span = self.span().filter(|(lo, hi)| hi > lo);
        let (first, last) = span.unwrap_or((0, self.entries.len() as i64 - 1));
        Slices {
            timed: span.is_some(),
            first,
            last,
            count: buckets.max(1) as i64,
        }
    }

    /// The patterns of the entries at `indices`, the most frequent first.
    pub fn patterns(&self, indices: &[usize]) -> Vec<Pattern> {
        let mut out: Vec<Pattern> = Vec::new();
        let mut index: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
        for &i in indices {
            let Some(e) = self.entries.get(i) else {
                continue;
            };
            let template = e.template();
            match index.get(&template) {
                Some(&k) => {
                    let p = &mut out[k];
                    p.count += 1;
                    p.level = p.level.max(e.level);
                    p.last = i;
                }
                None => {
                    index.insert(template.clone(), out.len());
                    out.push(Pattern {
                        template,
                        count: 1,
                        level: e.level,
                        first: i,
                        last: i,
                    });
                }
            }
        }
        out.sort_by(|a, b| b.count.cmp(&a.count).then(a.first.cmp(&b.first)));
        out
    }
}

/// A message with what changes from one to the next set aside: ids, hex,
/// numbers, quoted values, addresses.
pub fn template(message: &str) -> String {
    static VARYING: OnceLock<Regex> = OnceLock::new();
    let re = VARYING.get_or_init(|| {
        vyron_core::pattern::fixed(concat!(
            r#"(?P<uuid>\b[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}\b)"#,
            r#"|(?P<quoted>"[^"]*"|'[^']*')"#,
            r#"|(?P<email>\b[\w.+-]+@[\w-]+\.[\w.]+\b)"#,
            r#"|(?P<ip>\b\d{1,3}(?:\.\d{1,3}){3}(?::\d+)?\b)"#,
            r#"|(?P<hex>\b(?:0x)?[0-9a-fA-F]*\d[0-9a-fA-F]*[a-fA-F][0-9a-fA-F]*\b|\b(?:0x)?[0-9a-fA-F]*[a-fA-F][0-9a-fA-F]*\d[0-9a-fA-F]*\b)"#,
            r#"|(?P<number>-?\b\d+(?:[.,]\d+)?)"#,
        ))
    });
    re.replace_all(message, |c: &regex::Captures| {
        if c.name("uuid").is_some() {
            "<id>".to_owned()
        } else if c.name("quoted").is_some() {
            "\"…\"".to_owned()
        } else if c.name("email").is_some() {
            "<email>".to_owned()
        } else if c.name("ip").is_some() {
            "<ip>".to_owned()
        } else if let Some(h) = c.name("hex") {
            // A word of letters only stays: `deadline`, `face`.
            if h.as_str().len() >= 6 {
                "<hex>".to_owned()
            } else {
                h.as_str().to_owned()
            }
        } else {
            "<n>".to_owned()
        }
    })
    .into_owned()
}

/// The most of a file read: its end.
pub const MOST_BYTES: u64 = 16 * 1024 * 1024;

/// A log file being read, and then followed as it grows.
#[derive(Debug, Clone, Default)]
pub struct Tail {
    /// The file.
    pub path: PathBuf,
    /// How far it was read.
    pub offset: u64,
    /// The number of the first line read.
    pub first: usize,
    /// The number of the next line.
    pub line: usize,
    /// Whether its start was left out, being too long.
    pub cut: bool,
    /// The end of a line not yet written in full.
    pending: String,
}

/// How many lines end in the next `length` bytes of a file, read piece by
/// piece; an error once told to stop.
fn line_ends(file: &mut std::fs::File, length: u64, stop: &AtomicBool) -> std::io::Result<usize> {
    let mut left = file.take(length);
    let mut piece = vec![0; 256 * 1024];
    let mut count = 0;
    loop {
        if stop.load(Ordering::Relaxed) {
            return Err(std::io::ErrorKind::Interrupted.into());
        }
        match left.read(&mut piece) {
            Ok(0) => return Ok(count),
            Ok(n) => count += piece[..n].iter().filter(|&&b| b == b'\n').count(),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
}

impl Tail {
    /// Reads the file, its last [`MOST_BYTES`] at most: the whole lines. The
    /// start of a longer one is gone through too, only to count its lines:
    /// it may take long, and ends with an error once told to stop.
    pub fn open(path: &Path, stop: &AtomicBool) -> std::io::Result<(Tail, String)> {
        let mut file = std::fs::File::open(path)?;
        let len = file.metadata()?.len();
        let from = len.saturating_sub(MOST_BYTES);
        let mut tail = Tail {
            path: path.to_path_buf(),
            offset: len,
            cut: from > 0,
            ..Tail::default()
        };
        tail.first = line_ends(&mut file, from, stop)?;
        let mut bytes = Vec::new();
        // What is added meanwhile is for `read_new`: not taken twice.
        file.take(len - from).read_to_end(&mut bytes)?;
        let mut start = 0;
        if tail.cut
            && let Some(end) = bytes.iter().position(|&b| b == b'\n')
        {
            // From the first whole line.
            start = end + 1;
            tail.first += 1;
        }
        let whole = tail.keep_whole(String::from_utf8_lossy(&bytes[start..]).into_owned());
        tail.line = tail.first + whole.lines().count();
        Ok((tail, whole))
    }

    /// The last line, when its end is not written yet; else nothing.
    pub fn unfinished(&self) -> &str {
        &self.pending
    }

    /// How many lines the file has, the last one ended or not.
    pub fn lines(&self) -> usize {
        self.line + usize::from(!self.pending.is_empty())
    }

    /// Keeps the end of a line not yet ended for later; gives the rest.
    fn keep_whole(&mut self, mut text: String) -> String {
        if !self.pending.is_empty() {
            text = std::mem::take(&mut self.pending) + &text;
        }
        match text.rfind('\n') {
            Some(end) if end + 1 < text.len() => {
                self.pending = text[end + 1..].to_owned();
                text.truncate(end + 1);
                text
            }
            Some(_) => text,
            None => {
                self.pending = text;
                String::new()
            }
        }
    }

    /// What was written since: whole lines, and the number of the first.
    /// `None` when the file is shorter than it was (rotated, emptied):
    /// open it again.
    pub fn read_new(&mut self) -> std::io::Result<Option<(String, usize)>> {
        let mut file = std::fs::File::open(&self.path)?;
        let len = file.metadata()?.len();
        if len < self.offset {
            return Ok(None);
        }
        if len == self.offset {
            return Ok(Some((String::new(), self.line)));
        }
        file.seek(SeekFrom::Start(self.offset))?;
        let mut bytes = Vec::new();
        file.by_ref()
            .take(len - self.offset)
            .read_to_end(&mut bytes)?;
        self.offset = len;
        let text = self.keep_whole(String::from_utf8_lossy(&bytes).into_owned());
        let first = self.line;
        self.line += text.lines().count();
        Ok(Some((text, first)))
    }
}

/// Whether a file looks like a log, by its name.
pub fn is_log(path: &Path) -> bool {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let in_logs = path.parent().is_some_and(|p| {
        p.file_name()
            .is_some_and(|n| matches!(n.to_string_lossy().as_ref(), "log" | "logs"))
    });
    name.ends_with(".log")
        || name.contains(".log.")
        || name.ends_with(".out")
        || (in_logs && (name.ends_with(".txt") || name.ends_with(".jsonl") || !name.contains('.')))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_times() {
        assert_eq!(parse_time("1970-01-01T00:00:01Z rest"), Some((1000, 20)));
        assert_eq!(
            parse_time("2024-05-01 12:00:00,250 INFO").map(|t| t.0),
            Some(1_714_564_800_250)
        );
        // With a zone: written two hours ahead of UTC.
        assert_eq!(
            parse_time("2024-05-01T14:00:00.250+02:00").map(|t| t.0),
            Some(1_714_564_800_250)
        );
        assert_eq!(
            parse_time("2024/05/01 12:00:00").map(|t| t.0),
            Some(1_714_564_800_000)
        );
        assert_eq!(parse_time("2024-13-01 12:00:00"), None);
        assert_eq!(parse_time("no time here"), None);
    }

    #[test]
    fn reads_plain_json_and_logfmt_lines() {
        let e = parse_line("2024-05-01 12:00:00,250 [main] ERROR db.pool - Connection refused");
        assert_eq!(e.level, Some(Level::Error));
        assert_eq!(e.stamp, "2024-05-01 12:00:00,250");
        assert_eq!(e.message, "db.pool - Connection refused");
        let e = parse_line("[2024-05-01T12:00:00Z] WARN: disk almost full");
        assert_eq!(
            (e.level, e.message.as_str()),
            (Some(Level::Warn), "disk almost full")
        );
        let e = parse_line("ERROR:root:Division by zero");
        assert_eq!(
            (e.level, e.message.as_str()),
            (Some(Level::Error), "Division by zero")
        );
        // A word that only looks like a level stays in the message.
        let e = parse_line("Information about the errors");
        assert_eq!(e.level, None);
        let e = parse_line(
            r#"{"level":50,"time":1714564800250,"msg":"payment failed","order":42,"user":"ada"}"#,
        );
        assert_eq!(e.level, Some(Level::Error));
        assert_eq!(e.time, Some(1_714_564_800_250));
        assert_eq!(e.message, "payment failed");
        assert_eq!(
            e.fields,
            [("order".into(), "42".into()), ("user".into(), "ada".into())]
        );
        let e = parse_line(r#"time=2024-05-01T12:00:00Z level=warn msg="slow query" ms=812"#);
        assert_eq!(e.level, Some(Level::Warn));
        assert_eq!(e.message, "slow query");
        assert_eq!(e.fields, [("ms".into(), "812".into())]);
        assert_eq!(e.time, Some(1_714_564_800_000));
        // An `=` in plain text is not logfmt.
        let e = parse_line("INFO x = 3");
        assert_eq!((e.level, e.message.as_str()), (Some(Level::Info), "x = 3"));
    }

    #[test]
    fn keeps_stack_traces_with_their_entry() {
        let text = "2024-05-01 12:00:00 INFO start\n\
                    2024-05-01 12:00:01 ERROR boom\n\
                    java.lang.IllegalStateException: bad\n\
                    \tat com.app.Main.run(Main.java:10)\n\
                    \tat com.app.Main.main(Main.java:5)\n\
                    \n\
                    2024-05-01 12:00:05 WARN after\n";
        let log = Log::parse(text, 0);
        assert!(log.structured);
        assert_eq!(log.entries.len(), 3);
        let boom = &log.entries[1];
        assert_eq!((boom.line, boom.lines), (1, 4));
        assert!(boom.text.ends_with("(Main.java:5)"));
        assert_eq!(log.entries[2].line, 6);
        assert_eq!(log.counts(), [0, 0, 1, 1, 1, 0, 0]);
        assert_eq!(log.span(), Some((1_714_564_800_000, 1_714_564_805_000)));
        let h = log.histogram(5, |_| true);
        assert_eq!(h[0][Level::Info.index()], 1);
        assert_eq!(h[1][Level::Error.index()], 1);
        assert_eq!(h[4][Level::Warn.index()], 1);
        // Plain lines, no structure: each is its own entry.
        let log = Log::parse("one\ntwo\n  three\n", 0);
        assert!(!log.structured);
        assert_eq!(log.entries.len(), 2);
        assert_eq!(log.entries[1].lines, 2);
    }

    #[test]
    fn groups_similar_messages() {
        assert_eq!(
            template("User 42 logged in from 10.0.0.7 in 12.5ms"),
            "User <n> logged in from <ip> in <n>ms"
        );
        assert_eq!(
            template(r#"Order 3f2a9c81-1b2c-4d5e-8f90-0a1b2c3d4e5f for "Ada" failed: deadbeef42"#),
            r#"Order <id> for "…" failed: <hex>"#
        );
        assert_eq!(template("deadline reached"), "deadline reached");
        let log = Log::parse(
            "ERROR Timeout after 30s on job 1\nINFO ok\nWARN Timeout after 31s on job 2\nERROR Timeout after 9s on job 3\n",
            0,
        );
        let all: Vec<usize> = (0..log.entries.len()).collect();
        let p = log.patterns(&all);
        assert_eq!(p[0].template, "Timeout after <n>s on job <n>");
        assert_eq!(
            (p[0].count, p[0].level, p[0].first, p[0].last),
            (3, Some(Level::Error), 0, 3)
        );
        assert_eq!(p[1].template, "ok");
    }

    #[test]
    fn follows_a_growing_file() {
        let dir = std::env::temp_dir().join(format!("vyron-logs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("app.log");
        std::fs::write(&path, "INFO one\nINFO tw").unwrap();
        let (mut tail, text) = Tail::open(&path, &AtomicBool::new(false)).unwrap();
        assert_eq!(text, "INFO one\n");
        assert_eq!(tail.read_new().unwrap(), Some((String::new(), 1)));
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap();
        f.write_all(b"o\nERROR three\n").unwrap();
        assert_eq!(
            tail.read_new().unwrap(),
            Some(("INFO two\nERROR three\n".to_owned(), 1))
        );
        assert_eq!(tail.line, 3);
        // Emptied: to be opened again.
        std::fs::write(&path, "").unwrap();
        assert_eq!(tail.read_new().unwrap(), None);
        std::fs::remove_dir_all(&dir).ok();
        assert!(is_log(Path::new("var/app.log")));
        assert!(is_log(Path::new("app.log.1")));
        assert!(is_log(Path::new("logs/server.txt")));
        assert!(!is_log(Path::new("src/logging.rs")));
    }

    #[test]
    fn counting_the_lines_of_a_long_log_stops_when_asked() {
        let dir = std::env::temp_dir().join(format!("vyron-long-log-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("app.log");
        let line = "INFO tick\n";
        let count = MOST_BYTES as usize / line.len() + 1000;
        std::fs::write(&path, line.repeat(count)).unwrap();
        let (tail, _) = Tail::open(&path, &AtomicBool::new(false)).unwrap();
        assert!(tail.cut);
        assert_eq!(tail.lines(), count);
        let stopped = Tail::open(&path, &AtomicBool::new(true)).unwrap_err();
        assert_eq!(stopped.kind(), std::io::ErrorKind::Interrupted);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn each_slice_holds_the_entries_it_counts() {
        let every_second: String = (0..50)
            .map(|s| format!("2024-05-01 12:00:{s:02} INFO tick\n"))
            .collect();
        for (text, timed) in [
            (every_second, true),
            // Positions: no time, or the same for all.
            ("one\ntwo\nthree\nfour\nfive\n".to_owned(), false),
            ("2024-05-01 12:00:00 INFO same\n".repeat(7), false),
        ] {
            let log = Log::parse(&text, 0);
            for buckets in [1, 3, 10, 49, 50, 160] {
                let slices = log.slices(buckets);
                assert_eq!(slices.timed, timed);
                let bars = log.histogram(buckets, |_| true);
                for (k, bar) in bars.iter().enumerate() {
                    let (first, last) = slices.period(k);
                    let held = log.entries.iter().enumerate().filter(|(i, e)| {
                        let at = if timed { e.time.unwrap() } else { *i as i64 };
                        (first..=last).contains(&at)
                    });
                    assert_eq!(
                        held.count(),
                        bar.iter().sum::<usize>(),
                        "{k} of {buckets}: {text}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_line_not_ended_is_read_again_with_its_end() {
        let mut log = Log::parse("2024-05-01 12:00:00 ERROR boom\n", 0);
        // It may go on with the entry before.
        log.append_unfinished("    at ma", 1);
        assert_eq!((log.entries.len(), log.entries[0].lines), (1, 2));
        log.append_unfinished("    at main", 1);
        assert_eq!((log.entries.len(), log.entries[0].lines), (1, 2));
        log.append("    at main.rs\nINFO on\n", 1);
        assert_eq!(log.entries.len(), 2);
        assert!(log.entries[0].text.ends_with("boom\n    at main.rs"));
        assert_eq!(log.entries[1].line, 2);
        log.append_unfinished("INFO la", 3);
        log.append_unfinished("", 3);
        assert_eq!(log.entries.len(), 2);
    }
}
