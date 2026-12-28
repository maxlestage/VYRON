//! Secrets forgotten in the code: keys of cloud services, tokens, private
//! keys, passwords written in clear. What is found is never shown whole:
//! only its first characters.

use regex::Regex;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// What a secret is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum What {
    /// The key of a service.
    Key,
    /// A token of a service.
    Token,
    /// The address of a webhook, which is its secret.
    Webhook,
    /// A private key (`-----BEGIN … PRIVATE KEY-----`).
    PrivateKey,
    /// A password in an address (`postgres://user:password@host`).
    PasswordInUrl,
    /// A password, a secret or a key written in clear.
    PasswordInClear,
    /// A JSON Web Token.
    Jwt,
}

/// A secret found in a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Secret {
    /// What it is.
    pub what: What,
    /// The service it is for (`AWS`, `GitHub`…), or empty.
    pub service: &'static str,
    /// The file, relative to the root.
    pub file: PathBuf,
    /// The line, from 0.
    pub line: usize,
    /// The column, in bytes.
    pub column: usize,
    /// Its first characters, then `…`.
    pub preview: String,
    /// The number of its whole value: another secret has another one, even
    /// when both start alike. Never shown, never kept.
    pub mark: u64,
    /// Whether the file is in Git: then the secret is in its history, and
    /// must be revoked, not only removed.
    pub in_git: bool,
    /// Whether it is surely a secret (a known format) or maybe one (a
    /// password in clear).
    pub sure: bool,
    /// Whether it is in a test (a file of tests, or the tests of a Rust
    /// file): shown, but not counted in the health of the project.
    pub in_test: bool,
}

/// What a line says to tell that its value is an example, not a secret.
pub const ALLOW: &str = "vyron:allow-secret";

/// Whether a file is one of tests, by its path: a `tests`, `test`,
/// `__tests__`, `spec` or `fixtures` folder, or a name such as
/// `user_test.go`, `test_user.py`, `user.test.ts`, `user.spec.js`,
/// `user_spec.rb`, `tests.rs`.
pub fn is_test_path(path: &Path) -> bool {
    let parts: Vec<String> = path
        .components()
        .map(|c| c.as_os_str().to_string_lossy().to_lowercase())
        .collect();
    let Some((name, folders)) = parts.split_last() else {
        return false;
    };
    if folders.iter().any(|f| {
        matches!(
            f.as_str(),
            "tests" | "test" | "__tests__" | "spec" | "specs" | "fixtures" | "testdata"
        )
    }) {
        return true;
    }
    let stem = name.split('.').next().unwrap_or_default();
    stem.ends_with("_test")
        || stem.ends_with("_spec")
        || stem.starts_with("test_")
        || name.contains(".test.")
        || name.contains(".spec.")
        || TESTS_BESIDE.contains(&name.as_str())
}

/// The files that hold the tests of the code beside them, by the custom of
/// their language: `mod tests;` in Rust, those of an application of Django.
pub(crate) const TESTS_BESIDE: [&str; 2] = ["tests.rs", "tests.py"];

struct Rule {
    what: What,
    service: &'static str,
    pattern: Regex,
    sure: bool,
}

static RULES: LazyLock<Vec<Rule>> = LazyLock::new(|| {
    let rule = |(what, service), pattern: &str, sure| Rule {
        what,
        service,
        pattern: crate::pattern::fixed(pattern),
        sure,
    };
    vec![
        rule(
            (What::PrivateKey, ""),
            r"-----BEGIN (?:RSA |EC |DSA |OPENSSH |PGP |ENCRYPTED )?PRIVATE KEY(?: BLOCK)?-----",
            true,
        ),
        rule((What::Key, "AWS"), r"\b(?:AKIA|ASIA)[0-9A-Z]{16}\b", true),
        rule(
            (What::Token, "GitHub"),
            r"\b(?:gh[pousr]_[A-Za-z0-9]{36,}|github_pat_[A-Za-z0-9_]{60,})\b",
            true,
        ),
        rule(
            (What::Token, "GitLab"),
            r"\bglpat-[A-Za-z0-9_-]{20,}\b",
            true,
        ),
        // Bitbucket and Jira: the token of a person, or of a repository.
        rule(
            (What::Token, "Atlassian"),
            r"\bAT(?:ATT|CTT)[A-Za-z0-9_=-]{20,}",
            true,
        ),
        // 84 letters and digits, these four near the end.
        rule(
            (What::Token, "Azure DevOps"),
            r"\b[A-Za-z0-9]{70,78}AZDO[A-Za-z0-9]{4,8}\b",
            true,
        ),
        rule(
            (What::Token, "Slack"),
            r"\bxox[abprs]-[A-Za-z0-9-]{10,}",
            true,
        ),
        rule(
            (What::Webhook, "Slack"),
            r"https://hooks\.slack\.com/services/[A-Za-z0-9/]{20,}",
            true,
        ),
        rule(
            (What::Key, "Stripe"),
            r"\b(?:sk|rk)_live_[A-Za-z0-9]{20,}\b",
            true,
        ),
        rule((What::Key, "Google"), r"\bAIza[0-9A-Za-z_-]{35}\b", true),
        rule(
            (What::Key, "Anthropic"),
            r"\bsk-ant-[A-Za-z0-9_-]{20,}",
            true,
        ),
        rule(
            (What::Key, "OpenAI"),
            r"\bsk-(?:proj-|svcacct-)?[A-Za-z0-9_-]{32,}",
            true,
        ),
        rule(
            (What::Token, "Hugging Face"),
            r"\bhf_[A-Za-z0-9]{30,}\b",
            true,
        ),
        rule((What::Token, "npm"), r"\bnpm_[A-Za-z0-9]{36}\b", true),
        rule(
            (What::Key, "SendGrid"),
            r"\bSG\.[A-Za-z0-9_-]{22}\.[A-Za-z0-9_-]{43}\b",
            true,
        ),
        rule((What::Key, "Twilio"), r"\bSK[0-9a-f]{32}\b", true),
        rule(
            (What::Jwt, ""),
            r"\beyJ[A-Za-z0-9_-]{10,}\.eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}",
            true,
        ),
        rule(
            (What::PasswordInUrl, ""),
            r"\b[a-z][a-z0-9+.-]*://[^\s:/@]+:([^\s:/@]{4,})@[^\s/]+",
            true,
        ),
        rule(
            (What::PasswordInClear, ""),
            r#"(?i)\b(?:password|passwd|pwd|secret|api[_-]?key|access[_-]?token|auth[_-]?token|client[_-]?secret)\b["']?\s*[:=]\s*["']([^"'\s]{8,})["']"#,
            false,
        ),
    ]
});

/// Values that only look like secrets: examples, placeholders, variables.
fn placeholder(value: &str) -> bool {
    let v = value.to_ascii_lowercase();
    [
        "example",
        "xxxx",
        "your",
        "changeme",
        "placeholder",
        "dummy",
        "fake",
        "test",
        "sample",
        "redacted",
        "password",
        "mot-de-passe",
        "contraseña",
        "motdepasse",
        "<",
        "${",
        "{{",
        "process.env",
        "os.environ",
    ]
    .iter()
    .any(|w| v.contains(w))
        // The words of an example: `user:pass@host`.
        || ["pass", "pwd", "pw", "passwd", "secret", "user"].contains(&v.as_str())
        // A mask, VYRON's own included: `••••`, `****`, `xxxx`.
        || value.chars().all(|c| matches!(c, '*' | 'x' | 'X' | '•' | '.'))
        // The name a secret has in a question: it is masked already.
        || crate::veil::holds_mark(value)
}

/// The secrets on a line (`file` and `line` left empty).
pub fn find(line: &str) -> Vec<Secret> {
    let mut found: Vec<Secret> = Vec::new();
    if line.contains(ALLOW) {
        return found;
    }
    for rule in RULES.iter() {
        for c in rule.pattern.captures_iter(line) {
            let whole = c.get_match();
            let value = c.get(1).unwrap_or(whole);
            if placeholder(value.as_str()) {
                continue;
            }
            // One finding for one place: a token inside a URL counts once.
            if found
                .iter()
                .any(|f| f.column <= whole.end() && whole.start() <= f.column + 4)
            {
                continue;
            }
            found.push(Secret {
                what: rule.what,
                service: rule.service,
                file: PathBuf::new(),
                line: 0,
                column: whole.start(),
                preview: preview(whole.as_str()),
                mark: mark(&[value.as_str()]),
                in_git: false,
                sure: rule.sure,
                in_test: false,
            });
        }
    }
    found
}

/// What a secret becomes once masked.
pub const DOTS: &str = "••••";

/// What the first and last lines of a private key hold.
const PRIVATE: &str = "PRIVATE KEY";
/// The least characters in a row of a line of base64 in a private key.
const BASE64_RUN: usize = 16;

static KEY_BEGINS: LazyLock<Regex> =
    LazyLock::new(|| crate::pattern::fixed(r"-----BEGIN (?:[A-Z]+ )?PRIVATE KEY(?: BLOCK)?-----"));
static KEY_ENDS: LazyLock<Regex> =
    LazyLock::new(|| crate::pattern::fixed(r"-----END (?:[A-Z]+ )?PRIVATE KEY(?: BLOCK)?-----"));

/// Whether a text holds enough base64 in a row for a line of a key.
fn long_base64(text: &str) -> bool {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '=')))
        .any(|run| run.len() >= BASE64_RUN)
}

/// Whether `head` is what a diff, a quote or a search puts before a line:
/// `-`, `> `, `12:`, `my docs/key.md:12-`. A search without numbers puts
/// the name of the file alone, `key.md:` or `key.md-`: the same before the
/// line with the mark of the key, `marked`; else it is the name of a field.
fn is_prefix(head: &str, marked: &str) -> bool {
    let signs = |c: char| matches!(c, ':' | '-' | '+' | '>') || c.is_whitespace();
    let bare = head.trim_end_matches(signs);
    if bare.is_empty() {
        return !head.contains(':');
    }
    let name = bare.trim_end_matches(|c: char| c.is_ascii_digit());
    if name.len() < bare.len()
        && (name.trim_matches(signs).is_empty() || name.ends_with([':', '-']))
    {
        return true;
    }
    head.strip_suffix([':', '-'])
        .and_then(|file| marked.strip_prefix(file))
        .is_some_and(|rest| rest.starts_with([':', '-']))
}

/// A line near a private key in two: what is put before it, and the line
/// itself. Base64 holds none of `:`, `-` and `>`.
fn prefixed<'a>(line: &'a str, marked: &str) -> (&'a str, &'a str) {
    let Some(last) = line.rfind([':', '-', '>']) else {
        // An added line of a diff.
        let body = line.trim_start_matches(['+', ' ', '\t']);
        return line.split_at(line.len() - body.len());
    };
    let (head, body) = line.split_at(last + 1);
    if is_prefix(head, marked) {
        line.split_at(line.len() - body.trim_start().len())
    } else {
        ("", line)
    }
}

/// What is kept of what stands before the last mark of a key: a quote
/// that opens, not the end of its base64.
fn before_end(text: &str) -> &str {
    let (prefix, body) = prefixed(text, text);
    if body.contains(|c: char| c.is_ascii_alphanumeric()) {
        prefix
    } else {
        text
    }
}

/// Whether a line may be the last one of a key, shorter than the others:
/// base64, with what quotes or comments it in the code around.
fn only_base64(line: &str) -> bool {
    line.chars().all(|c| {
        c.is_ascii_alphanumeric()
            || c.is_whitespace()
            || matches!(
                c,
                '+' | '/' | '=' | '"' | '\'' | '`' | ',' | ';' | '\\' | '|' | '*' | '#' | '.'
            )
    })
}

/// A header between the first line of a key and its base64.
fn key_header(line: &str, marked: &str) -> bool {
    ["Proc-Type:", "DEK-Info:", "Version:", "Comment:", "Hash:"]
        .iter()
        .filter_map(|h| line.split_once(h))
        .any(|(before, _)| !before.contains(char::is_alphabetic) || is_prefix(before, marked))
}

/// A secret of a text: its place, in bytes. A private key has one a line,
/// all with the same number.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Span {
    /// Where it is.
    pub at: Range<usize>,
    /// The private key it is a line of.
    pub key: Option<usize>,
}

impl Span {
    /// The place `start..end` of a line that starts at `line`.
    fn on(line: usize, at: Range<usize>, key: Option<usize>) -> Span {
        Span {
            at: line + at.start..line + at.end,
            key,
        }
    }
}

/// Adds the secrets of a piece of a line, which starts at `from` in the text.
fn add_piece(piece: &str, from: usize, out: &mut Vec<Span>) {
    if piece.contains(PRIVATE) {
        // Another key on the same line.
        out.extend(
            spans(piece)
                .into_iter()
                .map(|s| Span::on(from, s.at, s.key)),
        );
    } else {
        out.extend(values(piece).into_iter().map(|at| Span::on(from, at, None)));
    }
}

/// Where the secrets of a text are, in order, none over another. A private
/// key is found whole, down to its last line, even when the text starts in
/// the middle of it.
pub(crate) fn spans(text: &str) -> Vec<Span> {
    // The lines, each with where it starts and its secrets.
    let mut lines: Vec<(&str, usize, Vec<Span>)> = Vec::new();
    // Only the lines with a word of a rule are read by the rules.
    let mut words = WORDS.find_iter(text).map(|m| m.start()).peekable();
    // In a private key: whether its base64 has started.
    let mut key: Option<bool> = None;
    let mut keys = 0;
    // The line where it begins.
    let mut marked = "";
    let mut next = 0;
    for line in text.split('\n') {
        let at = next;
        next = at + line.len() + 1;
        let mut worth = false;
        while words.next_if(|w| *w < next).is_some() {
            worth = true;
        }
        let mut found: Vec<Span> = Vec::new();
        if line.contains(ALLOW) {
            lines.push((line, at, found));
            continue;
        }
        let named = line.contains(PRIVATE);
        if let Some(started) = key {
            if let Some(end) = KEY_ENDS.find(line).filter(|_| named) {
                key = None;
                let before = before_end(&line[..end.start()]);
                add_piece(before, at, &mut found);
                found.push(Span::on(at, before.len()..end.end(), Some(keys)));
                add_piece(&line[end.end()..], at + end.end(), &mut found);
                lines.push((line, at, found));
                continue;
            }
            let (prefix, body) = prefixed(line, marked);
            if body.trim().is_empty() {
                lines.push((line, at, found));
                continue;
            }
            let base64 = only_base64(body) && (started || long_base64(body));
            if base64 || (!started && key_header(line, marked)) {
                key = Some(base64);
                found.push(Span::on(at, prefix.len()..line.len(), Some(keys)));
                lines.push((line, at, found));
                continue;
            }
            // Not a key after all, or one never finished.
            key = None;
        }
        if !named {
            if worth {
                add_piece(line, at, &mut found);
            }
            lines.push((line, at, found));
            continue;
        }
        if let Some(begin) = KEY_BEGINS.find(line) {
            keys += 1;
            add_piece(&line[..begin.start()], at, &mut found);
            let after = &line[begin.end()..];
            if let Some(end) = KEY_ENDS.find(after) {
                let end = begin.end() + end.end();
                found.push(Span::on(at, begin.start()..end, Some(keys)));
                add_piece(&line[end..], at + end, &mut found);
            } else {
                key = Some(false);
                marked = line;
                let end = if long_base64(after) {
                    line.len()
                } else {
                    begin.end()
                };
                found.push(Span::on(at, begin.start()..end, Some(keys)));
            }
        } else if let Some(end) = KEY_ENDS.find(line) {
            // The end of a key that started before the text.
            keys += 1;
            let mut last = true;
            for (above, start, there) in lines.iter_mut().rev() {
                let (prefix, body) = prefixed(above, line);
                let of_a_key = there.iter().any(|s| s.key.is_some());
                if of_a_key
                    || body.trim().is_empty()
                    || !only_base64(body)
                    || !(last || long_base64(body))
                {
                    break;
                }
                last = false;
                *there = vec![Span::on(*start, prefix.len()..above.len(), Some(keys))];
            }
            let before = before_end(&line[..end.start()]);
            add_piece(before, at, &mut found);
            found.push(Span::on(at, before.len()..end.end(), Some(keys)));
            add_piece(&line[end.end()..], at + end.end(), &mut found);
        } else {
            // The name of a key, without the key.
            found.extend(values(line).into_iter().map(|v| Span::on(at, v, None)));
        }
        lines.push((line, at, found));
    }
    lines.into_iter().flat_map(|(.., found)| found).collect()
}

/// A text, each of its secrets replaced with [`DOTS`].
fn dotted(text: &str, spans: &[Span]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for span in spans {
        out.push_str(&text[at..span.at.start]);
        out.push_str(DOTS);
        at = span.at.end;
    }
    out.push_str(&text[at..]);
    out
}

/// A text with its secrets masked, with as many lines as it had. A private
/// key is masked whole, down to its last line, even when the text starts
/// in the middle of it.
pub fn mask_text(text: &str) -> String {
    dotted(text, &spans(text))
}

/// `count` lines of a text from the line `from` (from 0), their secrets
/// masked: a private key too, even when only its middle is among them.
pub fn mask_lines(text: &str, from: usize, count: usize) -> Vec<String> {
    let owned;
    let whole = if text.contains(PRIVATE) {
        owned = mask_text(text);
        &owned
    } else {
        text
    };
    whole.lines().skip(from).take(count).map(mask).collect()
}

/// A line with its secrets masked: each value found becomes `••••`, the
/// rest of the line as it was. For more than a line, see [`mask_text`].
pub fn mask(line: &str) -> String {
    mask_text(line)
}

/// What a line holds when a rule may find a secret in it: a quick look,
/// before the rules read it one by one.
static WORDS: LazyLock<Regex> = LazyLock::new(|| {
    crate::pattern::fixed(concat!(
        r"(?i:passw|passphrase|pwd|secret|token|credential|api[_-]?key|access[_-]?key",
        r"|private[_-]?key|auth[_-]?key|authorization)|://|AKIA|ASIA|gh[pousr]_|github_pat_",
        r"|glpat-|ATATT|ATCTT|BBDC-|AZDO|xox[abprs]-|[sr]k_live_|AIza|sk-|hf_|npm_|SG\.|SK[0-9a-f]{8}|eyJ"
    ))
});

/// What only the masks look for, besides the rules: what may be a secret is
/// better hidden from a model, but is not a finding to show the person.
struct Guess {
    pattern: Regex,
    /// Whether the value must look drawn at random: with a letter and a digit.
    random: bool,
}

/// The words that name a secret, in the name of a variable or a field.
macro_rules! named {
    () => {
        r"(?i:[A-Za-z0-9_.-]*(?:password|passwd|passphrase|pwd|secret|token|credentials?|api[_-]?key|access[_-]?key|private[_-]?key|auth[_-]?key)[A-Za-z0-9_-]*)"
    };
}

static GUESSES: LazyLock<Vec<Guess>> = LazyLock::new(|| {
    let guess = |pattern: &str, random| Guess {
        pattern: crate::pattern::fixed(pattern),
        random,
    };
    vec![
        // `DB_PASSWORD = "…"`, `const TOKEN: &str = "…"`, `"apiToken": "…`,
        // its quote closed or still to type.
        guess(
            concat!(
                named!(),
                r#"["']?\]?\s*(?::\s*&?(?:'static\s+)?[A-Za-z]+\s*=|[=!]==?|:=|=>|[:=])\s*[A-Za-z]?["'`]([^"'`\s]{8,})(?:["'`]|$)"#
            ),
            true,
        ),
        // `password = "…`, its quote still to close: it is being typed.
        guess(
            concat!(
                named!(),
                r#"["']?\s*(?::\s*&?(?:'static\s+)?[A-Za-z]+\s*=|:=|=>|[:=])\s*["'`]([^"'`\s]{3,})$"#
            ),
            false,
        ),
        // `API_TOKEN=…`, alone or before a command.
        guess(
            concat!(named!(), r#"=([^\s"'`$(){}<>\[\],;]{8,})(?:\s|$)"#),
            true,
        ),
        // The same in capitals, as in a `.env`: a plain word may be one too.
        guess(
            r#"\b[A-Z0-9_]*(?:PASSWORD|PASSWD|PASSPHRASE|SECRET|TOKEN|API_KEY|ACCESS_KEY|PRIVATE_KEY)=([^\s"'`$(){}<>\[\],;.]{8,})\s*$"#,
            false,
        ),
        // `password: …`, as in YAML.
        guess(
            concat!(
                named!(),
                r#"["']?\s*[:=]\s*([^\s"'`$(){}<>\[\],;]{8,})\s*$"#
            ),
            true,
        ),
        // `--password …`.
        guess(
            concat!(r"--", named!(), r#"[ =]["']?([^\s"'`$(){}<>]{8,})"#),
            true,
        ),
        // `Authorization: Bearer …`.
        guess(
            r#"(?i)\bauthorization["']?\s*[:=,]\s*["'`]?(?:bearer|basic|token)\s+([A-Za-z0-9._~+/=-]{12,})"#,
            true,
        ),
        // The start of a token, the rest cut with the text: too short for
        // its rule.
        guess(
            r"\b((?:gh[pousr]_|github_pat_|glpat-|ATATT|ATCTT|xox[abprs]-|[sr]k_live_|AIza|AKIA|ASIA|hf_|npm_|sk-ant-|sk-proj-)[A-Za-z0-9-]{8,})\s*$",
            true,
        ),
        // A token of Bitbucket on another server: its format is written
        // nowhere, so it is no finding.
        guess(r"\b(BBDC-[A-Za-z0-9+/=_-]{20,})", true),
        // The same for a password in an address.
        guess(
            r#"\b[a-z][a-z0-9+.-]*://[^\s:/@]+:([^\s:/@?#"'`<>(){}\[\],;]{4,})$"#,
            true,
        ),
    ]
});

/// Whether a value looks drawn at random: a letter and a digit, and neither
/// a path nor an address.
pub(crate) fn random(value: &str) -> bool {
    value.contains(|c: char| c.is_alphabetic())
        && value.contains(|c: char| c.is_ascii_digit())
        && !value.starts_with(['/', '~', '.'])
        && !value.contains("://")
}

/// Where the values of the secrets of a line are, in order, none over
/// another.
fn values(line: &str) -> Vec<Range<usize>> {
    if line.contains(ALLOW) {
        return Vec::new();
    }
    let mut found: Vec<Range<usize>> = Vec::new();
    for rule in RULES.iter() {
        for c in rule.pattern.captures_iter(line) {
            let value = c.get(1).unwrap_or_else(|| c.get_match());
            if !placeholder(value.as_str()) {
                found.push(value.range());
            }
        }
    }
    for guess in GUESSES.iter() {
        for value in guess.pattern.captures_iter(line).filter_map(|c| c.get(1)) {
            let text = value.as_str();
            if !placeholder(text) && (!guess.random || random(text)) {
                found.push(value.range());
            }
        }
    }
    found.sort_unstable_by_key(|r| (r.start, r.end));
    let mut out: Vec<Range<usize>> = Vec::with_capacity(found.len());
    for r in found {
        match out.last_mut() {
            // One over another: hidden to the end of the longest.
            Some(last) if r.start < last.end => last.end = last.end.max(r.end),
            _ => out.push(r),
        }
    }
    out
}

/// The number of a value, in several parts.
fn mark(parts: &[&str]) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut h = DefaultHasher::new();
    parts.hash(&mut h);
    h.finish()
}

/// The lines after the first one of a private key that tell it from
/// another: the very first are the same for all those of a kind.
const KEY_LINES: usize = 6;

/// Gives a private key found on a line the number of what follows, since
/// its first line is the same for all: `rest` are the lines after it.
pub fn mark_key<'a>(key: &mut Secret, line: &'a str, rest: impl Iterator<Item = &'a str>) {
    if key.what == What::PrivateKey {
        let start = line.get(key.column..).unwrap_or(line);
        let mut parts: Vec<&str> = Vec::new();
        for line in std::iter::once(start).chain(rest.take(KEY_LINES)) {
            // What follows the key is not the key: a certificate, the rest
            // of a file that holds it on one line.
            let end = line.find("-----END");
            parts.push(line[..end.unwrap_or(line.len())].trim());
            if end.is_some() {
                break;
            }
        }
        key.mark = mark(&parts);
    }
}

/// The first characters of a secret: enough to find it, not to use it.
fn preview(secret: &str) -> String {
    let shown: String = secret.chars().take(8).collect();
    format!("{shown}…")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_secret_pattern_compiles() {
        assert!(RULES.len() >= 10);
    }

    fn kinds(line: &str) -> Vec<(What, &'static str)> {
        find(line).iter().map(|s| (s.what, s.service)).collect()
    }

    #[test]
    fn finds_the_known_formats() {
        // Built here, so that this file holds no real-looking token.
        let github = format!("token = \"ghp_{}\"", "A1b2C3d4E5".repeat(4));
        assert_eq!(kinds(&github), [(What::Token, "GitHub")]);
        let aws = format!("aws_key: {}{}", "AKIA", "Q3EGRTZKXMPN7W2B");
        assert_eq!(kinds(&aws), [(What::Key, "AWS")]);
        let key = format!("-----BEGIN OPENSSH {}-----", "PRIVATE KEY");
        assert_eq!(kinds(&key), [(What::PrivateKey, "")]);
        let url = format!(
            "DATABASE_URL=postgres://admin:{}@db.internal/app",
            "s3cr3tPa55"
        );
        assert_eq!(kinds(&url), [(What::PasswordInUrl, "")]);
        let s = find(&github);
        assert_eq!(s[0].preview, "ghp_A1b2…");
        assert!(s[0].sure);
    }

    #[test]
    fn the_tokens_of_atlassian_and_azure_are_hidden() {
        let drawn = "A1b2C3d4E5".repeat(9);
        let azure = format!("{}{}{}", &drawn[..76], "AZDO", &drawn[..4]);
        let atlassian = format!("{}3xQqGZ0{}-_x={}", "ATATT", &drawn[..60], "0A1B2C3D");
        let of_a_repository = format!("{}3xQqGN0{}=0A1B2C3D", "ATCTT", &drawn[..40]);
        for (token, service) in [
            (&atlassian, "Atlassian"),
            (&of_a_repository, "Atlassian"),
            (&azure, "Azure DevOps"),
        ] {
            // Alone, with no word that names it, and in the middle of a text.
            assert_eq!(kinds(token), [(What::Token, service)]);
            assert_eq!(mask_text(token), "••••");
            assert_eq!(
                mask_text(&format!("Nora:\n  use {token}, please\nbye")),
                "Nora:\n  use ••••, please\nbye"
            );
        }
        // One of a server hides too, but is no finding: nobody wrote its
        // format.
        let server = format!("{}{}", "BBDC-", &drawn[..44]);
        assert_eq!(mask_text(&format!("use {server} here")), "use •••• here");
        assert!(kinds(&server).is_empty());
        // The start of one, the rest cut with the text.
        assert_eq!(mask_text(&format!("use {}", &atlassian[..18])), "use ••••");
        // What only looks like one.
        for plain in ["an AZDO project", "ATATT", "BBDC-1234", "ATATT-and-so-on"] {
            assert_eq!(mask_text(plain), plain);
        }
    }

    #[test]
    fn examples_and_masks_are_not_secrets() {
        // Documentation, and what VYRON shows masked.
        assert!(find("/// `postgres://user:pass@host:5432/name`").is_empty());
        assert!(find("`mysql://user:pwd@host/db`").is_empty());
        assert!(find("\"postgres://ana:••••@db:5432/shop\"").is_empty());
        assert!(find("password = \"********\"").is_empty());
        // Marked by hand.
        let marked = format!(
            "let url = \"mysql://app:{}@host\"; // vyron:allow-secret",
            "Kx9fQ2wLm"
        );
        assert!(find(&marked).is_empty());
        // A real one is still found.
        let real = format!("postgres://nora:{}@db.internal/shop", "Zq8vRt2pLx");
        assert_eq!(find(&real).len(), 1);
    }

    #[test]
    fn a_masked_line_keeps_all_but_the_secret() {
        let token = format!("ghp_{}", "A1b2C3d4E5".repeat(4));
        let line = format!("let t = \"{token}\"; // the token");
        let masked = mask(&line);
        assert_eq!(masked, "let t = \"••••\"; // the token");
        let url = format!("postgres://nora:{}@db.internal/shop", "Zq8vRt2pLx");
        assert_eq!(mask(&url), "postgres://nora:••••@db.internal/shop");
        assert_eq!(mask("nothing secret here"), "nothing secret here");
    }

    /// A private key as a file holds it, made up: its first line, `lines`
    /// lines of base64 and a short one, its last line.
    fn a_key(lines: usize) -> String {
        let kind = "RSA PRIVATE KEY";
        let body = format!("{}\n", "MIIEq7Zx+/9A".repeat(5)).repeat(lines);
        format!("-----BEGIN {kind}-----\n{body}Qh4=\n-----END {kind}-----")
    }

    #[test]
    fn a_private_key_is_masked_whole() {
        let hidden = |text: &str| {
            let masked = mask_text(text);
            assert_eq!(masked.split('\n').count(), text.split('\n').count());
            assert!(!masked.contains("Zx+/9A"), "{masked}");
            assert!(!masked.contains("Qh4="), "{masked}");
            masked
        };
        let key = a_key(4);
        let file = hidden(&format!("before = 1\n{key}\nafter = 2\n"));
        assert!(file.starts_with("before = 1\n") && file.ends_with("\nafter = 2\n"));
        // In a string of the code, in YAML, encrypted, with \r\n.
        let code = hidden(&format!("const KEY: &str = \"{key}\";\nfn main() {{}}"));
        assert!(code.starts_with("const KEY: &str = \"••••"));
        assert!(code.ends_with("\";\nfn main() {}"));
        let yaml = hidden(&format!(
            "tls: |\n  {}\nname: shop",
            key.replace('\n', "\n  ")
        ));
        assert!(yaml.ends_with("name: shop"));
        hidden(&key.replacen(
            '\n',
            "\nProc-Type: 4,ENCRYPTED\nDEK-Info: AES-128-CBC,0A1B\n\n",
            1,
        ));
        hidden(&key.replace('\n', "\r\n"));
        hidden(&key.replace('\n', "\\n\" +\n    \""));
        // In a diff, a quote, what a search printed; whole, or its end only.
        for before in [
            "-",
            "+",
            " ",
            "> ",
            "12:",
            "12-",
            "a/key.py:12:",
            "a/key.py-12-",
            "key.py:",
        ] {
            let shown: Vec<String> = key.lines().map(|l| format!("{before}{l}")).collect();
            let masked = hidden(&shown.join("\n"));
            assert!(masked.lines().all(|l| l.starts_with(before)), "{masked}");
            hidden(&shown[2..].join("\n"));
        }
        // Whatever the name of the file is.
        for file in [
            "docs/2024-01-05-deploy.md",
            "my-2-app/key.pem",
            "my dir/key.pem",
            "C:\\p\\key.pem",
        ] {
            for before in [
                format!("{file}:7:"),
                format!("{file}-7-"),
                format!("{file}:"),
            ] {
                let shown: Vec<String> = key.lines().map(|l| format!("{before}{l}")).collect();
                let masked = hidden(&shown.join("\n"));
                assert!(masked.lines().all(|l| l.starts_with(&before)), "{masked}");
                hidden(&shown[2..].join("\n"));
            }
        }
        // With the lines around, a search separates the file otherwise.
        let lines: Vec<&str> = key.lines().collect();
        for (mark, line) in [("a/key.pem-", "a/key.pem:"), ("a/key.pem:", "a/key.pem-")] {
            let mut shown: Vec<String> = key.lines().map(|l| format!("{line}{l}")).collect();
            shown[0] = format!("{mark}{}", lines[0]);
            *shown.last_mut().unwrap() = format!("{mark}{}", lines[lines.len() - 1]);
            hidden(&shown.join("\n"));
            hidden(&shown[..4].join("\n"));
            hidden(&shown[2..].join("\n"));
        }
        // Code that writes a key holds none.
        let begin = format!("w(\"-----BEGIN PGP {} BLOCK-----\");", "PRIVATE KEY");
        let code = "w(\"Version: {VERSION}\");\nw(\"Comment: x\");";
        assert_eq!(
            mask_text(&format!("{begin}\n{code}")),
            format!("w(\"••••\");\n{code}")
        );
        // The fields beside a mark are not a key.
        let mark = |m: &str| format!("-----{m} {}-----", "PRIVATE KEY");
        let fields =
            "  parser: parsePkcs8PrivateKey,\n  kind: rsa,\n  size: 2048,\n  label: pkcs8,";
        assert_eq!(
            mask_text(&format!(
                "  begin: \"{}\",\n{fields}\n  end: \"{}\",",
                mark("BEGIN"),
                mark("END")
            )),
            format!("  begin: \"••••\",\n{fields}\n  end: \"••••\",")
        );
        let changed = key.replace('\n', "\n-");
        let diff = hidden(&format!(
            "@@ -1,8 +1 @@\n-KEY = \"{changed}\"\n+KEY = read()"
        ));
        assert!(diff.ends_with("\n+KEY = read()"));
        // On one line, as in JSON.
        let json = format!("{{\"key\": \"{}\"}}", key.replace('\n', "\\n"));
        assert_eq!(mask(&json), "{\"key\": \"••••\"}");
        // Cut before its end, or after its start.
        let lines: Vec<&str> = key.lines().collect();
        hidden(&lines[..3].join("\n"));
        hidden(&lines[2..].join("\n"));
        for from in 0..7 {
            let shown = mask_lines(&key, from, 2).join("\n");
            assert!(!shown.contains("Zx+/9A"), "{shown}");
        }
        // The name of a key alone hides nothing after it.
        let rule = format!("const MARK: &str = \"-----BEGIN {}-----\";", "PRIVATE KEY");
        assert_eq!(
            mask_text(&format!("{rule}\n\nfn next() {{}}\nreturn")),
            "const MARK: &str = \"••••\";\n\nfn next() {}\nreturn"
        );
    }

    #[test]
    fn the_files_of_tests_are_known() {
        for p in [
            "crates/toolkit/src/tests.rs",
            "shop/tests.py",
            "tests/login.rs",
            "crates/db/tests/real.rs",
            "src/__tests__/a.js",
            "spec/user_spec.rb",
            "app/user.test.ts",
            "app/user.spec.js",
            "pkg/user_test.go",
            "test_user.py",
            "tests/fixtures/env",
        ] {
            assert!(is_test_path(Path::new(p)), "{p}");
        }
        for p in [
            "src/contests.rs",
            "src/test_radar_view/tests_seen.rs",
            "src/lib.rs",
            "src/contest.rs",
            "latest/notes.md",
            "src/testing_tools.rs",
        ] {
            assert!(!is_test_path(Path::new(p)), "{p}");
        }
        // The scanner knows them too: what they hold is made up.
        for p in ["crates/toolkit/src/tests.rs", "shop/tests.py"] {
            assert!(crate::security::in_tests(Path::new(p)), "{p}");
        }
        assert!(!crate::security::in_tests(Path::new("src/contests.rs")));
    }

    #[test]
    fn passwords_in_clear_but_not_placeholders() {
        let pw = format!("password = \"{}\"", "hunter2hunter2");
        let s = find(&pw);
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].what, What::PasswordInClear);
        assert!(!s[0].sure);
        assert!(find("password = \"your-password-here\"").is_empty());
        assert!(find("api_key = \"${API_KEY}\"").is_empty());
        assert!(find("password = os.environ[\"PASSWORD\"]").is_empty());
        assert!(find("let password_hint = \"short\";").is_empty());
        assert!(find("const AWS_EXAMPLE = \"AKIAIOSFODNN7EXAMPLE\";").is_empty());
    }
}
