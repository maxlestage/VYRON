//! Secrets forgotten in the code: keys of cloud services, tokens, private
//! keys, passwords written in clear. What is found is never shown whole:
//! only its first characters.

use regex::Regex;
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
/// `user_spec.rb`.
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
}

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
                in_git: false,
                sure: rule.sure,
                in_test: false,
            });
        }
    }
    found
}

/// A line with its secrets masked: each value found becomes `••••`, the
/// rest of the line as it was. What the assistant is sent of a file.
pub fn mask(line: &str) -> String {
    if line.contains(ALLOW) {
        return line.to_owned();
    }
    let mut spans: Vec<(usize, usize)> = Vec::new();
    for rule in RULES.iter() {
        for c in rule.pattern.captures_iter(line) {
            let value = c.get(1).unwrap_or_else(|| c.get_match());
            if placeholder(value.as_str()) {
                continue;
            }
            spans.push((value.start(), value.end()));
        }
    }
    if spans.is_empty() {
        return line.to_owned();
    }
    spans.sort_unstable();
    let mut out = String::with_capacity(line.len());
    let mut at = 0;
    for (start, end) in spans {
        if start < at {
            continue; // Inside a span already masked.
        }
        out.push_str(&line[at..start]);
        out.push_str("••••");
        at = end;
    }
    out.push_str(&line[at..]);
    out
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

    #[test]
    fn the_files_of_tests_are_known() {
        for p in [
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
            "src/lib.rs",
            "src/contest.rs",
            "latest/notes.md",
            "src/testing_tools.rs",
        ] {
            assert!(!is_test_path(Path::new(p)), "{p}");
        }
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
