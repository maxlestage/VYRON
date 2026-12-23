//! A bug report for VYRON itself, written for a GitHub issue: what the
//! person says, the version and the system, and, if they choose, the last
//! lines of the log and the last crash report. No text of a file is in it;
//! the home folder, the user name, e-mail addresses and keys are hidden.
//! VYRON sends nothing: the issue opens in the browser, filled in, and the
//! person sends it there, or copies the report.

use regex::Regex;
use std::sync::LazyLock;
use vyron_security::secrets;

/// Where issues are opened.
pub const ISSUES: &str = "https://github.com/maxlestage/VYRON/issues/new";
/// The longest address opened: past about 8 000 characters, GitHub or the
/// browser refuse it.
pub const MOST_URL: usize = 7_000;
/// The lines of the log offered.
pub const LOG_LINES: usize = 40;
/// The lines of the backtrace of a crash kept.
const BACKTRACE_LINES: usize = 30;
/// The longest line kept, in characters.
const LINE_CHARS: usize = 300;

static EMAIL: LazyLock<Regex> = LazyLock::new(|| {
    vyron_core::pattern::fixed(r"[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,}")
});
static QUOTED: LazyLock<Regex> = LazyLock::new(|| vyron_core::pattern::fixed(r"`[^`]*`"));

/// What is hidden in what VYRON adds to a report.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Hide {
    /// The home folder, written `~`.
    pub home: Option<String>,
    /// The name of the user, written `<user>`.
    pub user: Option<String>,
}

impl Hide {
    /// The home folder and the user of this computer.
    pub fn here() -> Hide {
        let var = |names: &[&str]| {
            names
                .iter()
                .find_map(|n| std::env::var(n).ok())
                .filter(|v| !v.trim().is_empty())
        };
        Hide {
            home: var(&["HOME", "USERPROFILE"]),
            user: var(&["USER", "USERNAME", "LOGNAME"]),
        }
    }

    /// A text with the home folder, the user name, e-mail addresses and
    /// keys hidden, each line cut at 300 characters.
    pub fn apply(&self, text: &str) -> String {
        let mut out = text.to_owned();
        if let Some(home) = self
            .home
            .as_deref()
            .map(|h| h.trim_end_matches(['/', '\\']))
            && home.len() > 1
        {
            out = out.replace(home, "~");
            // The same folder written the other way (Windows).
            let other = if home.contains('\\') {
                home.replace('\\', "/")
            } else {
                home.replace('/', "\\")
            };
            out = out.replace(&other, "~");
        }
        out = EMAIL.replace_all(&out, "<email>").into_owned();
        if let Some(user) = self.user.as_deref().map(str::trim)
            && user.chars().count() > 1
            && let Ok(re) = Regex::new(&format!(r"(?i)\b{}\b", regex::escape(user)))
        {
            out = re.replace_all(&out, "<user>").into_owned();
        }
        out.lines()
            .map(|line| {
                // From the first secret to the end of the line.
                let line = match secrets::find(line).iter().map(|s| s.column).min() {
                    Some(at) if line.is_char_boundary(at) => format!("{}***", &line[..at]),
                    Some(_) => "***".to_owned(),
                    None => line.to_owned(),
                };
                cut(&line, LINE_CHARS)
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// At most `most` characters, `…` at the end when cut.
fn cut(text: &str, most: usize) -> String {
    match text.char_indices().nth(most) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text.to_owned(),
    }
}

/// What a crash report holds that helps: the version, the system, the
/// thread, the message and the place, then the first lines of the
/// backtrace. What the message quotes between backticks (a piece of a
/// text, when a string was cut at the wrong place) is left out.
pub fn crash_excerpt(report: &str) -> String {
    let mut out = Vec::new();
    let mut trace = None;
    for line in report.lines() {
        match trace {
            Some(n) if n >= BACKTRACE_LINES => {
                out.push("…".to_owned());
                break;
            }
            Some(n) => {
                trace = Some(n + 1);
                out.push(line.to_owned());
            }
            None => {
                if line.starts_with("Backtrace:") {
                    trace = Some(0);
                }
                let line = match line.strip_prefix("Message: ") {
                    Some(m) => format!("Message: {}", QUOTED.replace_all(m, "`…`")),
                    None => line.to_owned(),
                };
                out.push(line);
            }
        }
    }
    while out.last().is_some_and(|l| l.trim().is_empty()) {
        out.pop();
    }
    out.join("\n")
}

/// The version and the system.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Facts {
    /// The version of VYRON, with its commit.
    pub version: String,
    /// The system (`linux`, `macos`, `windows`).
    pub os: String,
    /// The processor (`x86_64`, `aarch64`).
    pub arch: String,
}

impl Facts {
    /// Those of this program.
    pub fn here() -> Facts {
        Facts {
            version: vyron_core::origin::version(),
            os: std::env::consts::OS.to_owned(),
            arch: std::env::consts::ARCH.to_owned(),
        }
    }
}

/// What goes in a report: what the person wrote, and what they chose to
/// join (an empty log and no crash when they did not).
#[derive(Debug, Clone, Copy, Default)]
pub struct Input<'a> {
    /// What happened, in their words, as they wrote it.
    pub description: &'a str,
    /// The last lines of the log, the oldest first.
    pub log: &'a [String],
    /// The text of the last crash report.
    pub crash: Option<&'a str>,
}

/// A report, ready to open or copy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    /// The title of the issue.
    pub title: String,
    /// The whole report: what Copy gives, and what the window shows.
    pub body: String,
    /// The address of the new issue, filled in.
    pub url: String,
    /// Whether the address holds less than the whole report (too long for
    /// an address: the oldest lines of the log go first).
    pub shortened: bool,
}

/// The report of `input`.
pub fn compose(input: &Input, facts: &Facts, hide: &Hide) -> Report {
    let first = input
        .description
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("Bug report");
    let title = cut(first, 80);
    let log: Vec<String> = input
        .log
        .iter()
        .skip(input.log.len().saturating_sub(LOG_LINES))
        .map(|l| hide.apply(l))
        .collect();
    let crash = input.crash.map(|c| hide.apply(&crash_excerpt(c)));
    let body = text(input.description, facts, &log, crash.as_deref());
    let mut url = address(&title, &body);
    let mut shortened = false;
    // Too long: the oldest lines of the log first, then the backtrace,
    // then the end of the description.
    let mut kept = log.len();
    while url.len() > MOST_URL && kept > 0 {
        kept = kept.saturating_sub(5);
        shortened = true;
        let sent = text(
            input.description,
            facts,
            &log[log.len() - kept..],
            crash.as_deref(),
        );
        url = address(&title, &sent);
    }
    if url.len() > MOST_URL {
        let head = crash.as_deref().map(|c| {
            c.split("\nBacktrace:")
                .next()
                .unwrap_or_default()
                .to_owned()
        });
        url = address(
            &title,
            &text(input.description, facts, &[], head.as_deref()),
        );
    }
    let mut most = input.description.chars().count();
    while url.len() > MOST_URL && most > 0 {
        shortened = true;
        most = most.saturating_sub(200);
        let sent = text(&cut(input.description, most), facts, &[], None);
        url = address(&title, &sent);
    }
    Report {
        title,
        body,
        url,
        shortened,
    }
}

/// The Markdown of a report.
fn text(description: &str, facts: &Facts, log: &[String], crash: Option<&str>) -> String {
    // A fence in a line would close the block early.
    let fence = |text: &str| text.replace("```", "` ` `");
    let description = description.trim();
    let mut out = if description.is_empty() {
        "_(no description)_\n".to_owned()
    } else {
        format!("{description}\n")
    };
    out.push_str(&format!(
        "\n---\n**VYRON** {} · {} {}\n",
        facts.version, facts.os, facts.arch
    ));
    if let Some(crash) = crash {
        out.push_str(&format!(
            "\n<details><summary>Last crash report</summary>\n\n```text\n{}\n```\n\n</details>\n",
            fence(crash)
        ));
    }
    if !log.is_empty() {
        out.push_str(&format!(
            "\n<details><summary>Log: the last {} lines</summary>\n\n```text\n{}\n```\n\n</details>\n",
            log.len(),
            fence(&log.join("\n"))
        ));
    }
    out
}

/// The address of a new issue with this title and text.
fn address(title: &str, body: &str) -> String {
    format!("{ISSUES}?title={}&body={}", encode(title), encode(body))
}

/// Letters, digits and `-._~` as they are, the rest in `%XX`.
fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts() -> Facts {
        Facts {
            version: "0.2.0".into(),
            os: "linux".into(),
            arch: "x86_64".into(),
        }
    }

    fn hide() -> Hide {
        Hide {
            home: Some("/home/nora".into()),
            user: Some("nora".into()),
        }
    }

    /// The text of an address, decoded.
    fn decode(text: &str) -> String {
        let bytes = text.as_bytes();
        let mut out = Vec::new();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'%' {
                out.push(u8::from_str_radix(&text[i + 1..i + 3], 16).unwrap());
                i += 3;
            } else {
                out.push(bytes[i]);
                i += 1;
            }
        }
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn hides_the_home_the_user_the_addresses_and_the_keys() {
        // Built here, so that this file holds no real-looking token.
        let token = format!("ghp_{}", "Zq8Xw2Lm4N".repeat(4));
        let text = format!(
            "INFO vyron::files: opened /home/nora/shop/src/main.rs\n\
             WARN vyron::git: push refused for Nora Petit <nora@example.com>\n\
             INFO vyron::ai: header token = {token}\n\
             INFO vyron::lsp: rust-analyzer ready in C:\\Users\\nora\\shop\n\
             INFO vyron::ui: noradrenaline is not a user"
        );
        let hidden = hide().apply(&text);
        assert!(hidden.contains("opened ~/shop/src/main.rs"), "{hidden}");
        // The name of the user, wherever it is a word.
        assert!(hidden.contains("for <user> Petit <<email>>"), "{hidden}");
        // The key, and what follows it; the line says where it was.
        assert!(
            hidden.contains("INFO vyron::ai: header token = ***"),
            "{hidden}"
        );
        assert!(!hidden.contains(&token[4..]), "{hidden}");
        assert!(!hidden.contains("example.com"), "{hidden}");
        assert!(hidden.contains("C:\\Users\\<user>\\shop"), "{hidden}");
        // The name alone, not inside a word.
        assert!(hidden.contains("noradrenaline"), "{hidden}");
        // Lines too long are cut.
        let long = hide().apply(&"x".repeat(1000));
        assert_eq!(long.chars().count(), LINE_CHARS + 1);
        // Nothing to hide: as it was.
        let plain = Hide::default().apply("INFO vyron: 182 → 64 tokens");
        assert_eq!(plain, "INFO vyron: 182 → 64 tokens");
    }

    #[test]
    fn keeps_what_helps_of_a_crash() {
        let frames: Vec<String> = (0..100).map(|n| format!("  {n}: frame")).collect();
        let report = vyron_core::crash::report(
            "byte index 3 is not a char boundary; it is inside 'é' (bytes 2..4) of `Le café de Nora`",
            "crates/vyron-editor/src/buffer.rs:120:9",
            "main",
            &frames.join("\n"),
        );
        let excerpt = crash_excerpt(&report);
        assert!(excerpt.contains("Place: crates/vyron-editor/src/buffer.rs:120:9"));
        assert!(excerpt.contains("Thread: main"));
        // What the message quoted of the text is left out.
        assert!(!excerpt.contains("café"), "{excerpt}");
        assert!(excerpt.contains("of `…`"), "{excerpt}");
        assert!(excerpt.contains("  0: frame"));
        assert!(excerpt.contains("  29: frame"));
        assert!(!excerpt.contains("  30: frame"));
        assert!(excerpt.ends_with('…'));
    }

    #[test]
    fn writes_the_issue() {
        let log: Vec<String> = vec![
            "INFO vyron::files: opened /home/nora/shop".into(),
            "ERROR vyron::lsp: rust-analyzer stopped".into(),
        ];
        let input = Input {
            description: "\n  Le terminal se fige\nAprès un `cargo run` très long.",
            log: &log,
            crash: None,
        };
        let r = compose(&input, &facts(), &hide());
        assert_eq!(r.title, "Le terminal se fige");
        assert!(!r.shortened);
        assert!(
            r.body
                .starts_with("Le terminal se fige\nAprès un `cargo run` très long.\n")
        );
        assert!(r.body.contains("**VYRON** 0.2.0 · linux x86_64"));
        assert!(r.body.contains("Log: the last 2 lines"));
        assert!(r.body.contains("opened ~/shop"));
        assert!(!r.body.contains("Last crash report"));
        // The address: the title and the whole text, encoded.
        assert!(r.url.starts_with(
            "https://github.com/maxlestage/VYRON/issues/new?title=Le%20terminal%20se%20fige&body=Le%20terminal"
        ));
        assert!(r.url.contains("Apr%C3%A8s%20un%20%60cargo"));
        let body = decode(r.url.split_once("&body=").unwrap().1);
        assert_eq!(body, r.body);
        // Nothing chosen: the version and the system alone.
        let r = compose(&Input::default(), &facts(), &hide());
        assert_eq!(r.title, "Bug report");
        assert_eq!(
            r.body,
            "_(no description)_\n\n---\n**VYRON** 0.2.0 · linux x86_64\n"
        );
        // A crash, when chosen.
        let crash = vyron_core::crash::report("boom", "src/x.rs:1:1", "main", "0: main");
        let r = compose(
            &Input {
                crash: Some(&crash),
                ..Input::default()
            },
            &facts(),
            &hide(),
        );
        assert!(r.body.contains("Last crash report"));
        assert!(r.body.contains("Message: boom"));
    }

    #[test]
    fn an_address_too_long_keeps_the_newest_lines() {
        let log: Vec<String> = (0..LOG_LINES + 10)
            .map(|n| format!("INFO vyron::x: line {n} {}", "é".repeat(60)))
            .collect();
        let input = Input {
            description: "Slow",
            log: &log,
            crash: None,
        };
        let r = compose(&input, &facts(), &hide());
        assert!(r.shortened);
        assert!(r.url.len() <= MOST_URL, "{}", r.url.len());
        // The whole report keeps the last 40 lines…
        assert!(r.body.contains(&format!("line {} ", LOG_LINES + 9)));
        assert!(r.body.contains("line 10 "));
        assert!(!r.body.contains("line 9 "));
        // … the address, the newest of them.
        let sent = decode(r.url.split_once("&body=").unwrap().1);
        assert!(sent.contains(&format!("line {} ", LOG_LINES + 9)));
        assert!(!sent.contains("line 10 "));
        // A description too long for any address is cut.
        let long = "word ".repeat(3000);
        let r = compose(
            &Input {
                description: &long,
                ..Input::default()
            },
            &facts(),
            &hide(),
        );
        assert!(r.shortened);
        assert!(r.url.len() <= MOST_URL);
        assert!(decode(&r.url).contains("**VYRON** 0.2.0"));
    }
}
