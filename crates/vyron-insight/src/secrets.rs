//! Secrets forgotten in the code: keys of cloud services, tokens, private
//! keys, passwords written in clear. What is found is never shown whole:
//! only its first characters.

use regex::Regex;
use std::path::PathBuf;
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
            r"\b[a-z][a-z0-9+.-]*://[^\s:/@]+:[^\s:/@]{4,}@[^\s/]+",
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
        || value.chars().all(|c| c == '*' || c == 'x' || c == 'X')
}

/// The secrets on a line (`file` and `line` left empty).
pub fn find(line: &str) -> Vec<Secret> {
    let mut found: Vec<Secret> = Vec::new();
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
            });
        }
    }
    found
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
