//! The audit of a database: the personal data it holds (emails, phone
//! numbers, bank cards checked by Luhn, IBANs checked by their key, IP
//! addresses), the passwords kept in clear or with a weak hash, the tokens
//! stored as is, and what its structure gets wrong (tables without a
//! primary key, foreign keys without an index, a connection with every
//! right). Only a sample of each table is read, and nothing found is shown
//! whole.

use crate::tls::{self, Security};
use crate::{Conn, Engine, Rows, Source, Table, Value, ident};

/// How grave an issue is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Severity {
    /// A leak would be serious: fix it first.
    High,
    /// Should be fixed.
    Medium,
    /// Worth knowing.
    Low,
}

/// What an issue is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    /// Passwords kept in clear.
    PlainPassword,
    /// Passwords hashed with MD5 or SHA-1, without salt.
    WeakPasswordHash,
    /// Bank card numbers (Luhn checked).
    Card,
    /// Bank accounts (IBAN, key checked).
    Iban,
    /// Tokens or keys stored as is (JWT, API keys).
    Token,
    /// The connection has every right on the server.
    Superuser,
    /// The connection to a distant server is not encrypted.
    Unencrypted,
    /// The connection is encrypted, the certificate of the server not
    /// checked.
    UnverifiedServer,
    /// Email addresses.
    Email,
    /// Phone numbers.
    Phone,
    /// IP addresses.
    Ip,
    /// A table without a primary key.
    NoPrimaryKey,
    /// A foreign key without an index: slow joins and deletes.
    UnindexedForeignKey,
}

impl Kind {
    /// How grave it is.
    pub fn severity(self) -> Severity {
        match self {
            Kind::PlainPassword
            | Kind::WeakPasswordHash
            | Kind::Card
            | Kind::Token
            | Kind::Superuser
            | Kind::Unencrypted => Severity::High,
            Kind::Iban
            | Kind::Email
            | Kind::Phone
            | Kind::NoPrimaryKey
            | Kind::UnverifiedServer => Severity::Medium,
            Kind::Ip | Kind::UnindexedForeignKey => Severity::Low,
        }
    }

    /// Whether it is personal data (GDPR).
    pub fn personal(self) -> bool {
        matches!(
            self,
            Kind::Card | Kind::Iban | Kind::Email | Kind::Phone | Kind::Ip
        )
    }

    /// Its name in English (for reports and the model).
    pub fn name(self) -> &'static str {
        match self {
            Kind::PlainPassword => "password in clear",
            Kind::WeakPasswordHash => "weak password hash",
            Kind::Card => "bank card number",
            Kind::Iban => "IBAN",
            Kind::Token => "token or key stored as is",
            Kind::Superuser => "connection with every right",
            Kind::Unencrypted => "connection not encrypted",
            Kind::UnverifiedServer => "server certificate not checked",
            Kind::Email => "email address",
            Kind::Phone => "phone number",
            Kind::Ip => "IP address",
            Kind::NoPrimaryKey => "no primary key",
            Kind::UnindexedForeignKey => "foreign key without an index",
        }
    }
}

/// Something the audit found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Issue {
    /// What it is.
    pub kind: Kind,
    /// The table, empty for the whole database.
    pub table: String,
    /// The column, if it is about one.
    pub column: Option<String>,
    /// How many values of the sample are concerned.
    pub count: usize,
    /// How many values were read in the column.
    pub sample: usize,
    /// One of them, masked.
    pub example: Option<String>,
}

/// What the audit found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Audit {
    /// The issues, the gravest first.
    pub issues: Vec<Issue>,
    /// How many tables were read.
    pub tables: usize,
    /// How many rows were read in all.
    pub rows: usize,
}

impl Audit {
    /// How many issues of a severity.
    pub fn count(&self, severity: Severity) -> usize {
        self.issues
            .iter()
            .filter(|i| i.kind.severity() == severity)
            .count()
    }

    /// Adds an issue, keeping the gravest first.
    pub fn add(&mut self, issue: Issue) {
        self.issues.push(issue);
        self.sort();
    }

    fn sort(&mut self) {
        self.issues.sort_by(|a, b| {
            (a.kind.severity(), a.kind, &a.table).cmp(&(b.kind.severity(), b.kind, &b.table))
        });
    }

    /// The columns holding personal data.
    pub fn personal_columns(&self) -> usize {
        self.issues.iter().filter(|i| i.kind.personal()).count()
    }

    /// The report, as Markdown.
    pub fn markdown(&self, database: &str) -> String {
        let tables = if self.tables == 1 { "table" } else { "tables" };
        let mut out = format!(
            "# Database audit — {database}\n\n{} {tables}, {} rows read (a sample of each table).\n\n| Severity | What | Where | In the sample | Example |\n|---|---|---|---|---|\n",
            self.tables, self.rows
        );
        for i in &self.issues {
            let place = match &i.column {
                Some(c) if !i.table.is_empty() => format!("`{}.{c}`", i.table),
                _ if !i.table.is_empty() => format!("`{}`", i.table),
                _ => "—".into(),
            };
            let seen = if i.sample > 0 {
                format!("{}/{}", i.count, i.sample)
            } else {
                "—".into()
            };
            out.push_str(&format!(
                "| {:?} | {} | {place} | {seen} | {} |\n",
                i.kind.severity(),
                i.kind.name(),
                i.example.as_deref().unwrap_or("")
            ));
        }
        out
    }
}

/// Whether a number passes the Luhn check.
pub fn luhn(digits: &str) -> bool {
    let mut sum = 0;
    for (i, c) in digits.chars().rev().enumerate() {
        let Some(mut d) = c.to_digit(10) else {
            return false;
        };
        if i % 2 == 1 {
            d *= 2;
            if d > 9 {
                d -= 9;
            }
        }
        sum += d;
    }
    sum % 10 == 0
}

/// Whether a text is a bank card number: 13 to 19 digits (spaces and
/// dashes allowed), a known first digit, and the Luhn check.
pub fn card(value: &str) -> bool {
    let v = value.trim();
    if v.len() > 23
        || !v
            .chars()
            .all(|c| c.is_ascii_digit() || c == ' ' || c == '-')
    {
        return false;
    }
    let digits: String = v.chars().filter(char::is_ascii_digit).collect();
    (13..=19).contains(&digits.len())
        && matches!(digits.as_bytes()[0], b'2'..=b'6')
        && !digits.chars().all(|c| c == digits.as_bytes()[0] as char)
        && luhn(&digits)
}

/// Whether a text is an IBAN whose key checks (mod 97).
pub fn iban(value: &str) -> bool {
    let v: String = value
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_ascii_uppercase();
    if !(15..=34).contains(&v.len())
        || !v[..2].chars().all(|c| c.is_ascii_uppercase())
        || !v[2..4].chars().all(|c| c.is_ascii_digit())
        || !v.chars().all(|c| c.is_ascii_alphanumeric())
    {
        return false;
    }
    let moved = format!("{}{}", &v[4..], &v[..4]);
    let mut rest: u32 = 0;
    for c in moved.chars() {
        let n = if c.is_ascii_digit() {
            c as u32 - '0' as u32
        } else {
            c as u32 - 'A' as u32 + 10
        };
        rest = if n >= 10 {
            (rest * 100 + n) % 97
        } else {
            (rest * 10 + n) % 97
        };
    }
    rest == 1
}

/// Whether a text is an email address.
pub fn email(value: &str) -> bool {
    let v = value.trim();
    let Some((user, domain)) = v.split_once('@') else {
        return false;
    };
    !user.is_empty()
        && v.len() <= 254
        && !v.contains(char::is_whitespace)
        && !domain.contains('@')
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && domain
            .rsplit('.')
            .next()
            .is_some_and(|tld| tld.len() >= 2 && tld.chars().all(|c| c.is_ascii_alphabetic()))
}

/// Whether a text is a phone number: `+` and 8 to 15 digits, or 9 to 15
/// digits in a column whose name says phone.
pub fn phone(value: &str, named: bool) -> bool {
    let v = value.trim();
    if v.len() > 24
        || !v
            .chars()
            .all(|c| c.is_ascii_digit() || " +-.()".contains(c))
    {
        return false;
    }
    let digits = v.chars().filter(char::is_ascii_digit).count();
    (v.starts_with('+') && (8..=15).contains(&digits))
        || (named && (9..=15).contains(&digits) && v.chars().filter(|c| *c == '+').count() <= 1)
}

/// Whether a text is an IPv4 or IPv6 address.
pub fn ip(value: &str) -> bool {
    let v = value.trim();
    (v.contains('.') || v.contains(':')) && v.parse::<std::net::IpAddr>().is_ok()
}

/// Whether a text is a JSON Web Token or the key of a known service.
pub fn token(value: &str) -> bool {
    let v = value.trim();
    let jwt = v.starts_with("eyJ")
        && v.split('.').count() == 3
        && v.len() > 30
        && v.chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
    let prefixed = [
        "sk_live_",
        "rk_live_",
        "ghp_",
        "gho_",
        "github_pat_",
        "xoxb-",
        "xoxp-",
        "AKIA",
        "AIza",
        "glpat-",
    ]
    .iter()
    .any(|p| v.starts_with(p) && v.len() >= 20 && !v.contains(' '));
    jwt || prefixed
}

/// What a stored password looks like.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stored {
    /// A slow, salted hash (bcrypt, Argon2, scrypt, PBKDF2, sha-crypt).
    Strong,
    /// MD5, SHA-1 or SHA-256 in hexadecimal: fast, often without salt.
    Weak,
    /// The password itself.
    Clear,
}

/// How a password is stored, from its value.
pub fn stored(value: &str) -> Stored {
    let v = value.trim();
    let strong = [
        "$2a$",
        "$2b$",
        "$2y$",
        "$argon2",
        "$scrypt$",
        "$pbkdf2",
        "$5$",
        "$6$",
        "$7$",
        "pbkdf2_sha",
        "argon2$",
        "bcrypt$",
        "scrypt:",
        "pbkdf2:",
    ];
    if strong.iter().any(|p| v.starts_with(p)) {
        return Stored::Strong;
    }
    let hex = v.chars().all(|c| c.is_ascii_hexdigit());
    if hex && matches!(v.len(), 32 | 40 | 64 | 128) {
        return Stored::Weak;
    }
    if v.starts_with("sha1$")
        || v.starts_with("md5$")
        || v.starts_with("{SHA}")
        || v.starts_with("{MD5}")
    {
        return Stored::Weak;
    }
    Stored::Clear
}

/// A value masked: enough to recognise it, not to use it.
pub fn mask(kind: Kind, value: &str) -> String {
    let v = value.trim();
    match kind {
        Kind::Email => match v.split_once('@') {
            Some((user, domain)) => {
                format!("{}•••@{domain}", user.chars().next().unwrap_or('•'))
            }
            None => "•••".into(),
        },
        Kind::Card => {
            let digits: String = v.chars().filter(char::is_ascii_digit).collect();
            format!("•••• {}", &digits[digits.len().saturating_sub(4)..])
        }
        Kind::Iban => {
            let compact: String = v.chars().filter(|c| !c.is_whitespace()).collect();
            format!(
                "{} •••• {}",
                &compact[..4.min(compact.len())],
                &compact[compact.len().saturating_sub(4)..]
            )
        }
        Kind::Phone => {
            let digits: String = v.chars().filter(char::is_ascii_digit).collect();
            format!("••• {}", &digits[digits.len().saturating_sub(2)..])
        }
        Kind::Ip => match v.rsplit_once(['.', ':']) {
            Some((head, _)) => format!("{head}.•••"),
            None => "•••".into(),
        },
        _ => {
            let shown: String = v.chars().take(4).collect();
            format!("{shown}•••")
        }
    }
}

/// Whether the name of a column says it holds passwords.
fn password_column(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    (n.contains("password")
        || n.contains("passwd")
        || n == "pwd"
        || n == "pass"
        || n.ends_with("_pwd")
        || n.ends_with("_pass"))
        && !n.contains("reset")
        && !n.contains("changed")
        && !n.contains("expire")
        && !n.contains("hint")
        && !n.contains("_at")
}

/// What the values of a column hold: the issues, at most one of a kind.
pub fn classify(table: &str, column: &str, values: &[String]) -> Vec<Issue> {
    let filled: Vec<&str> = values
        .iter()
        .map(|v| v.as_str())
        .filter(|v| !v.trim().is_empty())
        .collect();
    let sample = filled.len();
    if sample == 0 {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut add = |kind: Kind, hits: Vec<&str>, share: f32| {
        if hits.is_empty() || (hits.len() as f32) < share * sample as f32 {
            return;
        }
        out.push(Issue {
            kind,
            table: table.to_owned(),
            column: Some(column.to_owned()),
            count: hits.len(),
            sample,
            example: hits.first().map(|v| mask(kind, v)),
        });
    };
    if password_column(column) {
        let clear: Vec<&str> = filled
            .iter()
            .copied()
            .filter(|v| stored(v) == Stored::Clear)
            .collect();
        let weak: Vec<&str> = filled
            .iter()
            .copied()
            .filter(|v| stored(v) == Stored::Weak)
            .collect();
        add(Kind::PlainPassword, clear, 0.0);
        add(Kind::WeakPasswordHash, weak, 0.0);
        return out;
    }
    let named = {
        let n = column.to_ascii_lowercase();
        n.contains("phone") || n.contains("tel") || n.contains("mobile") || n.contains("gsm")
    };
    let pick = |f: &dyn Fn(&str) -> bool| -> Vec<&str> {
        filled.iter().copied().filter(|v| f(v)).collect()
    };
    // A checked number is rarely there by chance: one is enough.
    add(Kind::Card, pick(&card), 0.0);
    add(Kind::Iban, pick(&iban), 0.0);
    add(Kind::Token, pick(&token), 0.0);
    // The others must be a good part of the column.
    add(Kind::Email, pick(&email), 0.3);
    add(Kind::Phone, pick(&|v| phone(v, named)), 0.3);
    add(Kind::Ip, pick(&ip), 0.3);
    out
}

/// What the structure gets wrong: tables without a primary key, foreign
/// keys whose column begins no index.
pub fn structure(tables: &[Table]) -> Vec<Issue> {
    let mut out = Vec::new();
    for t in tables.iter().filter(|t| !t.view) {
        let issue = |kind, column: Option<String>| Issue {
            kind,
            table: t.name.clone(),
            column,
            count: 0,
            sample: 0,
            example: None,
        };
        if t.key().is_empty() {
            out.push(issue(Kind::NoPrimaryKey, None));
        }
        for c in t.columns.iter().filter(|c| c.refers.is_some()) {
            let indexed = c.primary
                || t.indexes
                    .iter()
                    .any(|i| i.columns.first().is_some_and(|f| f == &c.name));
            if !indexed {
                out.push(issue(Kind::UnindexedForeignKey, Some(c.name.clone())));
            }
        }
    }
    out
}

/// Whether the connection has every right: a PostgreSQL superuser, or a
/// MySQL account with every privilege on every database.
fn superuser(conn: &mut Conn) -> Option<String> {
    let sql = match conn.engine() {
        Engine::Sqlite => return None,
        Engine::Postgres => {
            "SELECT current_user, rolsuper::text FROM pg_roles WHERE rolname = current_user"
        }
        Engine::Mysql => "SHOW GRANTS",
    };
    let (rows, error) = conn.run(sql, 50);
    if error.is_some() {
        return None;
    }
    let rows = rows.into_iter().next()?;
    match conn.engine() {
        Engine::Postgres => {
            let r = rows.rows.first()?;
            (r.get(1).map(Value::shown).as_deref() == Some("true"))
                .then(|| r.first().map(Value::shown).unwrap_or_default())
        }
        _ => rows
            .rows
            .iter()
            .filter_map(|r| r.first().map(Value::shown))
            .find(|g| g.contains("ALL PRIVILEGES ON *.*") || g.contains("SUPER")),
    }
}

/// Audits a database: its structure, then a sample of `sample` rows of
/// each table. Blocks.
pub fn audit(conn: &mut Conn, tables: &[Table], sample: usize) -> Audit {
    let mut audit = Audit {
        issues: structure(tables),
        ..Audit::default()
    };
    if let Some(who) = superuser(conn) {
        audit.issues.push(Issue {
            kind: Kind::Superuser,
            table: String::new(),
            column: None,
            count: 0,
            sample: 0,
            example: Some(mask(Kind::Superuser, &who)),
        });
    }
    for t in tables.iter().filter(|t| !t.view) {
        let (rows, error) = conn.run(
            &format!("SELECT * FROM {} LIMIT {sample}", ident(&t.name)),
            sample,
        );
        if error.is_some() {
            continue;
        }
        let Some(rows) = rows.into_iter().next() else {
            continue;
        };
        audit.tables += 1;
        audit.rows += rows.rows.len();
        audit.issues.extend(classify_rows(&t.name, &rows));
    }
    audit.sort();
    audit
}

/// What is wrong with the connection itself: to a distant server, not
/// encrypted, or encrypted without the certificate of the server checked.
/// Nothing for a file or a server on this machine.
pub fn link(source: &Source, security: Option<Security>) -> Option<Issue> {
    let url = match source {
        Source::Sqlite(_) => return None,
        Source::Postgres(url) | Source::Mysql(url) => url,
    };
    if tls::local(url) {
        return None;
    }
    let kind = match security? {
        Security::Plain => Kind::Unencrypted,
        Security::Encrypted => Kind::UnverifiedServer,
        Security::Verified => return None,
    };
    Some(Issue {
        kind,
        table: String::new(),
        column: None,
        count: 0,
        sample: 0,
        example: Some(tls::host(url)),
    })
}

/// The issues of the rows of a table, column by column.
pub fn classify_rows(table: &str, rows: &Rows) -> Vec<Issue> {
    let mut out = Vec::new();
    for (i, column) in rows.columns.iter().enumerate() {
        let values: Vec<String> = rows
            .rows
            .iter()
            .filter_map(|r| match r.get(i) {
                Some(Value::Text(s)) => Some(s.clone()),
                Some(Value::Int(n)) => Some(n.to_string()),
                _ => None,
            })
            .collect();
        out.extend(classify(table, column, &values));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_what_is_wrong_with_the_connection() {
        use crate::Source;
        use crate::tls::Security;
        let far = Source::Postgres("postgres://nora:pw@db.example.com/shop".into());
        let issue = link(&far, Some(Security::Plain)).expect("in clear on a network");
        assert_eq!(issue.kind, Kind::Unencrypted);
        assert_eq!(issue.kind.severity(), Severity::High);
        // The host, never the password.
        assert_eq!(issue.example.as_deref(), Some("db.example.com"));
        let issue = link(&far, Some(Security::Encrypted)).expect("certificate not checked");
        assert_eq!(issue.kind, Kind::UnverifiedServer);
        assert_eq!(link(&far, Some(Security::Verified)), None);
        // Nothing travels on a network: nothing to say.
        let near = Source::Mysql("mysql://root:pw@localhost:3306/shop".into());
        assert_eq!(link(&near, Some(Security::Plain)), None);
        assert_eq!(link(&Source::Sqlite("shop.db".into()), None), None);
        let mut audit = Audit::default();
        audit.add(Issue {
            kind: Kind::Ip,
            table: "visits".into(),
            column: Some("ip".into()),
            count: 1,
            sample: 1,
            example: None,
        });
        audit.add(link(&far, Some(Security::Plain)).unwrap());
        assert_eq!(audit.issues[0].kind, Kind::Unencrypted);
    }

    #[test]
    fn checks_cards_and_bank_accounts() {
        // The test numbers the card networks publish.
        assert!(card("4242 4242 4242 4242"));
        assert!(card("5555-5555-5555-4444"));
        assert!(!card("4242 4242 4242 4241"));
        assert!(!card("1234567890123"));
        assert!(!card("0000 0000 0000 0000"));
        assert!(iban("FR76 3000 6000 0112 3456 7890 189"));
        assert!(iban("DE89370400440532013000"));
        assert!(!iban("FR76 3000 6000 0112 3456 7890 188"));
        assert!(!iban("hello world"));
    }

    #[test]
    fn recognises_personal_data() {
        assert!(email("nora@example.com"));
        assert!(!email("not an email"));
        assert!(!email("a@b"));
        assert!(phone("+33 6 12 34 56 78", false));
        assert!(!phone("2026", true));
        assert!(phone("06 12 34 56 78", true));
        assert!(!phone("06 12 34 56 78", false));
        assert!(ip("192.168.1.20"));
        assert!(ip("2001:db8::1"));
        assert!(!ip("1.2"));
        assert!(!ip("12"));
        let jwt = format!(
            "eyJhbGciOiJIUzI1NiJ9.{}.{}",
            "eyJzdWIiOiIxIn0",
            "a".repeat(20)
        );
        assert!(token(&jwt));
        assert!(token(&format!("sk_live_{}", "x".repeat(24))));
        assert!(!token("hello"));
    }

    #[test]
    fn tells_how_passwords_are_kept() {
        assert_eq!(
            stored(&format!("$2b$12${}", "a".repeat(53))),
            Stored::Strong
        );
        assert_eq!(
            stored("$argon2id$v=19$m=65536,t=3,p=4$c2FsdA$aGFzaA"),
            Stored::Strong
        );
        assert_eq!(stored("pbkdf2_sha256$600000$salt$hash"), Stored::Strong);
        assert_eq!(stored("5f4dcc3b5aa765d61d8327deb882cf99"), Stored::Weak);
        assert_eq!(stored("hunter2"), Stored::Clear);
    }

    #[test]
    fn classifies_columns_and_masks_what_it_shows() {
        let v = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let found = classify(
            "users",
            "password",
            &v(&["hunter2", "$2b$12$abc", "secret"]),
        );
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].kind, Kind::PlainPassword);
        assert_eq!(found[0].count, 2);
        assert_eq!(found[0].example.as_deref(), Some("hunt•••"));
        // A date of reset is not a password.
        assert!(classify("users", "password_reset_at", &v(&["2026-12-07"])).is_empty());
        let found = classify(
            "users",
            "contact",
            &v(&["nora@example.com", "lin@example.org", ""]),
        );
        assert_eq!(found[0].kind, Kind::Email);
        assert_eq!(found[0].example.as_deref(), Some("n•••@example.com"));
        assert_eq!((found[0].count, found[0].sample), (2, 2));
        let found = classify("orders", "note", &v(&["paid with 4242424242424242", "ok"]));
        assert!(
            found.is_empty(),
            "a number inside a sentence is not a card value"
        );
        let found = classify("orders", "card", &v(&["4242 4242 4242 4242"]));
        assert_eq!(found[0].example.as_deref(), Some("•••• 4242"));
        // One email among many words is not an email column.
        let found = classify(
            "posts",
            "body",
            &v(&["hello", "world", "nora@example.com", "x", "y"]),
        );
        assert!(found.is_empty());
    }

    #[test]
    fn audits_a_real_database() {
        use crate::Source;
        let dir = std::env::temp_dir().join(format!("vyron-audit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut c = Conn::open(&Source::Sqlite(dir.join("shop.db")), false).unwrap();
        let (_, e) = c.run(
            "CREATE TABLE users (id INTEGER PRIMARY KEY, email TEXT, password TEXT, iban TEXT); \
             INSERT INTO users VALUES (1, 'nora@example.com', 'hunter2', 'FR7630006000011234567890189'); \
             INSERT INTO users VALUES (2, 'lin@example.org', '5f4dcc3b5aa765d61d8327deb882cf99', NULL); \
             CREATE TABLE orders (user_id INTEGER REFERENCES users (id), total REAL); \
             INSERT INTO orders VALUES (1, 9.5);",
            10,
        );
        assert!(e.is_none(), "{e:?}");
        let tables = c.tables().unwrap();
        let a = audit(&mut c, &tables, 200);
        let kinds: Vec<(Kind, &str)> = a
            .issues
            .iter()
            .map(|i| (i.kind, i.column.as_deref().unwrap_or(i.table.as_str())))
            .collect();
        assert_eq!(
            kinds,
            [
                (Kind::PlainPassword, "password"),
                (Kind::WeakPasswordHash, "password"),
                (Kind::Iban, "iban"),
                (Kind::Email, "email"),
                (Kind::NoPrimaryKey, "orders"),
                (Kind::UnindexedForeignKey, "user_id"),
            ]
        );
        assert_eq!((a.tables, a.rows), (2, 3));
        assert_eq!(a.count(Severity::High), 2);
        let md = a.markdown("shop.db");
        assert!(md.contains("| High | password in clear | `users.password` | 1/2 | hunt••• |"));
        assert!(!md.contains("hunter2"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
