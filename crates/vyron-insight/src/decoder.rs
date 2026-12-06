//! Decoder: what a string of text holds, layer after layer (URL encoding,
//! Base64, hexadecimal, HTML entities, Unicode escapes), the claims of a
//! JSON Web Token and what is wrong with them, what kind of hash a string
//! is, a date behind a number, and the hashes of a text.

use base64::Engine;
use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};
use regex::Regex;
use std::sync::LazyLock;

/// A way of writing text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Step {
    /// `%41%42`.
    Url,
    /// `QUJD`.
    Base64,
    /// `QUJD`, with `-` and `_`.
    Base64Url,
    /// `414243`.
    Hex,
    /// `&lt;b&gt;`, `&#65;`.
    Html,
    /// `\u0041`, `\x41`.
    Unicode,
}

impl Step {
    /// Every way, in the order they are offered for encoding.
    pub const ALL: [Step; 6] = [
        Step::Base64,
        Step::Base64Url,
        Step::Url,
        Step::Hex,
        Step::Html,
        Step::Unicode,
    ];

    /// Its name.
    pub fn name(self) -> &'static str {
        match self {
            Step::Url => "URL",
            Step::Base64 => "Base64",
            Step::Base64Url => "Base64URL",
            Step::Hex => "Hex",
            Step::Html => "HTML",
            Step::Unicode => "Unicode",
        }
    }
}

/// One layer taken off.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layer {
    /// How it was written.
    pub step: Step,
    /// What it holds, as text.
    pub text: String,
    /// Whether it holds bytes that are not text (then `text` shows them
    /// in hexadecimal, and no layer follows).
    pub binary: bool,
}

const ENGINE_CONFIG: GeneralPurposeConfig = GeneralPurposeConfig::new()
    .with_decode_padding_mode(DecodePaddingMode::Indifferent)
    .with_decode_allow_trailing_bits(true);
const STANDARD: GeneralPurpose = GeneralPurpose::new(&base64::alphabet::STANDARD, ENGINE_CONFIG);
const URL_SAFE: GeneralPurpose = GeneralPurpose::new(&base64::alphabet::URL_SAFE, ENGINE_CONFIG);

/// Whether bytes read as text a person could read.
fn readable(bytes: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(bytes).ok()?;
    if text.is_empty() {
        return None;
    }
    let total = text.chars().count();
    let good = text
        .chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\r' | '\t'))
        .count();
    (good * 100 >= total * 95).then(|| text.to_owned())
}

/// Bytes in hexadecimal, by pairs.
pub fn hex_of(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn percent(text: &str) -> Option<String> {
    static PCT: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"%[0-9A-Fa-f]{2}").expect("compiles"));
    if !PCT.is_match(text) {
        return None;
    }
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && bytes[i + 1].is_ascii_hexdigit()
            && bytes[i + 2].is_ascii_hexdigit()
            && let Ok(b) = u8::from_str_radix(&text[i + 1..i + 3], 16)
        {
            out.push(b);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn base64_of(text: &str) -> Option<(Step, Vec<u8>)> {
    let t: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    if t.len() < 8 || t.len() % 4 == 1 {
        return None;
    }
    let standard = t
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '='));
    let url = t
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '='));
    // Plain words and numbers are not Base64, even if they could be.
    if t.chars().all(|c| c.is_ascii_alphabetic()) && t.len() < 16
        || t.chars().all(|c| c.is_ascii_digit())
    {
        return None;
    }
    if standard && let Ok(b) = STANDARD.decode(&t) {
        return Some((Step::Base64, b));
    }
    if url && let Ok(b) = URL_SAFE.decode(&t) {
        return Some((Step::Base64Url, b));
    }
    None
}

fn hex_bytes(text: &str) -> Option<Vec<u8>> {
    let t: String = text
        .trim()
        .trim_start_matches("0x")
        .chars()
        .filter(|c| !c.is_whitespace() && *c != ':')
        .collect();
    if t.len() < 8 || t.len() % 2 == 1 || !t.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    (0..t.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&t[i..i + 2], 16).ok())
        .collect()
}

fn html(text: &str) -> Option<String> {
    static ENTITY: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"&(#[0-9]{1,7}|#[xX][0-9A-Fa-f]{1,6}|amp|lt|gt|quot|apos|nbsp);")
            .expect("compiles")
    });
    if !ENTITY.is_match(text) {
        return None;
    }
    let out = ENTITY.replace_all(text, |c: &regex::Captures| {
        let e = &c[1];
        let ch = match e {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some('\u{a0}'),
            _ if e.starts_with("#x") || e.starts_with("#X") => u32::from_str_radix(&e[2..], 16)
                .ok()
                .and_then(char::from_u32),
            _ => e[1..].parse().ok().and_then(char::from_u32),
        };
        ch.map_or_else(|| c[0].to_owned(), |ch| ch.to_string())
    });
    Some(out.into_owned())
}

fn unicode(text: &str) -> Option<String> {
    static ESCAPE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\\u\{([0-9A-Fa-f]{1,6})\}|\\u([0-9A-Fa-f]{4})|\\x([0-9A-Fa-f]{2})")
            .expect("compiles")
    });
    if !ESCAPE.is_match(text) {
        return None;
    }
    // \uD83D\uDE00: pairs of surrogates make one character.
    let mut units: Vec<u16> = Vec::new();
    let mut out = String::new();
    let mut last = 0;
    let flush = |units: &mut Vec<u16>, out: &mut String| {
        if !units.is_empty() {
            out.push_str(&String::from_utf16_lossy(units));
            units.clear();
        }
    };
    for c in ESCAPE.captures_iter(text) {
        let m = c.get(0).expect("the match");
        if m.start() > last {
            flush(&mut units, &mut out);
            out.push_str(&text[last..m.start()]);
        }
        if let Some(v) = c.get(1) {
            flush(&mut units, &mut out);
            if let Some(ch) = u32::from_str_radix(v.as_str(), 16)
                .ok()
                .and_then(char::from_u32)
            {
                out.push(ch);
            }
        } else if let Some(v) = c.get(2) {
            if let Ok(u) = u16::from_str_radix(v.as_str(), 16) {
                units.push(u);
            }
        } else if let Some(v) = c.get(3) {
            flush(&mut units, &mut out);
            if let Ok(b) = u8::from_str_radix(v.as_str(), 16) {
                out.push(char::from(b));
            }
        }
        last = m.end();
    }
    flush(&mut units, &mut out);
    out.push_str(&text[last..]);
    Some(out)
}

/// Takes one layer off, if the text looks encoded.
pub fn decode_once(text: &str) -> Option<Layer> {
    let trimmed = text.trim();
    let layer = |step, text: String| Layer {
        step,
        text,
        binary: false,
    };
    if let Some(t) = percent(trimmed) {
        return Some(layer(Step::Url, t));
    }
    if let Some(t) = unicode(trimmed) {
        return Some(layer(Step::Unicode, t));
    }
    if let Some(t) = html(trimmed) {
        return Some(layer(Step::Html, t));
    }
    if let Some(bytes) = hex_bytes(trimmed) {
        return Some(layer(Step::Hex, readable(&bytes)?));
    }
    if let Some((step, bytes)) = base64_of(trimmed) {
        return Some(match readable(&bytes) {
            Some(t) => layer(step, t),
            // Bytes that are not text: shown, but only when the text is
            // surely Base64 (long, or padded).
            None if trimmed.len() >= 24 || trimmed.ends_with('=') => Layer {
                step,
                text: hex_of(&bytes),
                binary: true,
            },
            None => return None,
        });
    }
    None
}

/// Takes off every layer it can, up to eight.
pub fn magic(text: &str) -> Vec<Layer> {
    let mut out: Vec<Layer> = Vec::new();
    let mut current = text.to_owned();
    for _ in 0..8 {
        let Some(layer) = decode_once(&current) else {
            break;
        };
        if layer.text == current {
            break;
        }
        current = layer.text.clone();
        let stop = layer.binary;
        out.push(layer);
        if stop || jwt(&current).is_some() {
            break;
        }
    }
    out
}

/// Writes a text in a way.
pub fn encode(step: Step, text: &str) -> String {
    match step {
        Step::Base64 => base64::engine::general_purpose::STANDARD.encode(text),
        Step::Base64Url => base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(text),
        Step::Hex => hex_of(text.as_bytes()),
        Step::Url => text
            .bytes()
            .map(|b| {
                if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
                    (b as char).to_string()
                } else {
                    format!("%{b:02X}")
                }
            })
            .collect(),
        Step::Html => text
            .chars()
            .map(|c| match c {
                '&' => "&amp;".to_owned(),
                '<' => "&lt;".to_owned(),
                '>' => "&gt;".to_owned(),
                '"' => "&quot;".to_owned(),
                '\'' => "&#39;".to_owned(),
                c => c.to_string(),
            })
            .collect(),
        Step::Unicode => text
            .chars()
            .map(|c| {
                if c.is_ascii() && !c.is_ascii_control() {
                    c.to_string()
                } else if (c as u32) <= 0xFFFF {
                    format!("\\u{:04x}", c as u32)
                } else {
                    let mut units = [0u16; 2];
                    c.encode_utf16(&mut units)
                        .iter()
                        .map(|u| format!("\\u{u:04x}"))
                        .collect()
                }
            })
            .collect(),
    }
}

/// What is wrong with a token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JwtWarning {
    /// `alg: none`: no signature at all.
    NoSignature,
    /// Expired, this many seconds ago.
    Expired(i64),
    /// Valid only in this many seconds (`nbf`).
    NotYet(i64),
    /// No `exp`: valid for ever.
    NoExpiry,
    /// Signed with a shared secret (HS256…): whoever checks it can make one.
    SharedSecret,
}

/// A JSON Web Token, read (its signature is not checked).
#[derive(Debug, Clone)]
pub struct Jwt {
    /// The header.
    pub header: serde_json::Value,
    /// The claims.
    pub payload: serde_json::Value,
    /// The algorithm.
    pub alg: String,
    /// How long the signature is, in bytes.
    pub signature: usize,
    /// The dates of the claims: `exp`, `iat`, `nbf`, as seconds.
    pub times: Vec<(&'static str, i64)>,
    /// What is wrong with it.
    pub warnings: Vec<JwtWarning>,
}

/// Reads a JSON Web Token (`Bearer` in front is fine), as of `now` (in
/// seconds).
pub fn jwt_at(text: &str, now: i64) -> Option<Jwt> {
    let t = text.trim();
    let t = t
        .strip_prefix("Bearer ")
        .or_else(|| t.strip_prefix("bearer "))
        .unwrap_or(t)
        .trim();
    let parts: Vec<&str> = t.split('.').collect();
    if parts.len() != 3 || !parts[0].starts_with("eyJ") {
        return None;
    }
    let json = |part: &str| -> Option<serde_json::Value> {
        let bytes = URL_SAFE.decode(part).ok()?;
        serde_json::from_slice(&bytes).ok()
    };
    let header = json(parts[0])?;
    let payload = json(parts[1])?;
    if !header.is_object() || !payload.is_object() {
        return None;
    }
    let alg = header["alg"].as_str().unwrap_or("").to_owned();
    let signature = URL_SAFE.decode(parts[2]).map_or(0, |b| b.len());
    let mut times = Vec::new();
    for claim in ["iat", "nbf", "exp"] {
        if let Some(v) = payload[claim].as_i64() {
            times.push((claim, v));
        }
    }
    let mut warnings = Vec::new();
    if alg.eq_ignore_ascii_case("none") || signature == 0 {
        warnings.push(JwtWarning::NoSignature);
    }
    if alg.starts_with("HS") {
        warnings.push(JwtWarning::SharedSecret);
    }
    match payload["exp"].as_i64() {
        Some(exp) if exp < now => warnings.push(JwtWarning::Expired(now - exp)),
        Some(_) => {}
        None => warnings.push(JwtWarning::NoExpiry),
    }
    if let Some(nbf) = payload["nbf"].as_i64()
        && nbf > now
    {
        warnings.push(JwtWarning::NotYet(nbf - now));
    }
    Some(Jwt {
        header,
        payload,
        alg,
        signature,
        times,
        warnings,
    })
}

/// Reads a JSON Web Token, as of now.
pub fn jwt(text: &str) -> Option<Jwt> {
    jwt_at(text, jiff::Timestamp::now().as_second())
}

/// The first JSON Web Token found anywhere in a text (a cookie, a header,
/// a URL…), as of now.
pub fn find_jwt(text: &str) -> Option<Jwt> {
    static TOKEN: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"eyJ[A-Za-z0-9_-]+\.eyJ[A-Za-z0-9_-]+\.[A-Za-z0-9_-]*").expect("token")
    });
    jwt(text).or_else(|| TOKEN.find_iter(text).find_map(|m| jwt(m.as_str())))
}

/// What kind of hash a string looks like, and whether it is a strong way
/// of keeping passwords.
pub fn hash_kind(text: &str) -> Vec<(&'static str, bool)> {
    let t = text.trim();
    let hex = !t.is_empty() && t.chars().all(|c| c.is_ascii_hexdigit());
    let prefixed = |p: &str| t.starts_with(p);
    if prefixed("$argon2id$") || prefixed("$argon2i$") || prefixed("$argon2d$") {
        return vec![("Argon2", true)];
    }
    if prefixed("$2a$") || prefixed("$2b$") || prefixed("$2y$") {
        return vec![("bcrypt", true)];
    }
    if prefixed("$scrypt$") || prefixed("$7$") {
        return vec![("scrypt", true)];
    }
    if prefixed("$6$") {
        return vec![("SHA-512 crypt", true)];
    }
    if prefixed("$5$") {
        return vec![("SHA-256 crypt", true)];
    }
    if prefixed("$1$") {
        return vec![("MD5 crypt", false)];
    }
    if prefixed("pbkdf2_sha256$") || prefixed("$pbkdf2") {
        return vec![("PBKDF2", true)];
    }
    if !hex {
        return Vec::new();
    }
    match t.len() {
        32 => vec![("MD5", false), ("NTLM", false)],
        40 => vec![("SHA-1", false)],
        56 => vec![("SHA-224", false)],
        64 => vec![("SHA-256", false), ("BLAKE3", false)],
        96 => vec![("SHA-384", false)],
        128 => vec![("SHA-512", false)],
        _ => Vec::new(),
    }
}

/// The date behind a number: seconds (10 digits) or milliseconds (13) since
/// 1970, between 2000 and 2100.
pub fn timestamp(text: &str) -> Option<jiff::Timestamp> {
    let t = text.trim();
    if !t.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let n: i64 = t.parse().ok()?;
    let seconds = match t.len() {
        10 => n,
        13 => n / 1000,
        _ => return None,
    };
    (946_684_800..4_102_444_800)
        .contains(&seconds)
        .then(|| jiff::Timestamp::from_second(seconds).ok())
        .flatten()
}

/// The hashes of a text: MD5, SHA-1, SHA-256, SHA-512.
pub fn hashes(text: &str) -> [(&'static str, String); 4] {
    use md5::Digest;
    [
        ("MD5", hex_of(&md5::Md5::digest(text.as_bytes()))),
        ("SHA-1", hex_of(&sha1::Sha1::digest(text.as_bytes()))),
        ("SHA-256", hex_of(&sha2::Sha256::digest(text.as_bytes()))),
        ("SHA-512", hex_of(&sha2::Sha512::digest(text.as_bytes()))),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_off_layer_after_layer() {
        // "<b>hey</b>" written in HTML, then Base64 (padded with =), then
        // URL.
        let inner = encode(Step::Html, "<b>hey</b>");
        assert_eq!(inner, "&lt;b&gt;hey&lt;/b&gt;");
        let b64 = encode(Step::Base64, &inner);
        let url = encode(Step::Url, &b64);
        let layers = magic(&url);
        let steps: Vec<Step> = layers.iter().map(|l| l.step).collect();
        assert_eq!(steps, [Step::Url, Step::Base64, Step::Html]);
        assert!(url.ends_with("%3D%3D"));
        assert_eq!(layers.last().unwrap().text, "<b>hey</b>");
        assert_eq!(magic("68656c6c6f20776f726c64")[0].text, "hello world");
        assert_eq!(magic(r"caf\u00e9 \ud83d\ude00")[0].text, "café 😀");
        // Plain words are left alone.
        assert!(magic("Password").is_empty());
        assert!(magic("hello world").is_empty());
        assert!(magic("1234567890").is_empty());
    }

    #[test]
    fn finds_a_token_inside_a_text() {
        let token = "eyJhbGciOiJub25lIn0.eyJzdWIiOiJub3JhIn0.";
        assert!(find_jwt(&format!("Cookie: session={token}; Path=/")).is_some());
        assert!(find_jwt("no token here").is_none());
    }

    #[test]
    fn encodes_and_comes_back() {
        for step in Step::ALL {
            let text = "a<b> & c=d/é 😀";
            let encoded = encode(step, text);
            let back = decode_once(&encoded).map(|l| l.text);
            assert_eq!(back.as_deref(), Some(text), "{}", step.name());
        }
    }

    #[test]
    fn reads_a_token_and_says_what_is_wrong() {
        let header = encode(Step::Base64Url, r#"{"alg":"HS256","typ":"JWT"}"#);
        let claims = encode(
            Step::Base64Url,
            r#"{"sub":"42","role":"admin","iat":1700000000,"exp":1700003600}"#,
        );
        let token = format!("Bearer {header}.{claims}.c2lnbmF0dXJlLW9mLTMyLWJ5dGVzLWV4YWN0bHkh");
        let jwt = jwt_at(&token, 1_700_007_200).unwrap();
        assert_eq!(jwt.alg, "HS256");
        assert_eq!(jwt.payload["role"], "admin");
        assert_eq!(jwt.signature, 30);
        assert_eq!(jwt.times, [("iat", 1_700_000_000), ("exp", 1_700_003_600)]);
        assert_eq!(
            jwt.warnings,
            [JwtWarning::SharedSecret, JwtWarning::Expired(3600)]
        );
        let none = encode(Step::Base64Url, r#"{"alg":"none"}"#);
        let jwt = jwt_at(&format!("{none}.{claims}."), 0).unwrap();
        assert_eq!(jwt.warnings, [JwtWarning::NoSignature]);
        assert!(jwt_at("a.b.c", 0).is_none());
    }

    #[test]
    fn names_hashes_dates_and_computes_hashes() {
        assert_eq!(
            hash_kind("5f4dcc3b5aa765d61d8327deb882cf99"),
            [("MD5", false), ("NTLM", false)]
        );
        assert_eq!(
            hash_kind("$2b$12$KIXQJxH7aMqXwN6Gq6Vvhe9Fqz5Yz5Yz5Yz5Yz5Yz5Yz5Yz5Yz5Y"),
            [("bcrypt", true)]
        );
        assert!(hash_kind("not a hash").is_empty());
        assert_eq!(
            timestamp("1700000000").unwrap().to_string(),
            "2023-11-14T22:13:20Z"
        );
        assert_eq!(
            timestamp("1700000000123").unwrap().as_second(),
            1_700_000_000
        );
        assert!(timestamp("42").is_none());
        let h = hashes("password");
        assert_eq!(h[0].1, "5f4dcc3b5aa765d61d8327deb882cf99");
        assert_eq!(h[1].1, "5baa61e4c9b93f3f0682250b6cf8331b7ee68fd8");
        assert_eq!(
            h[2].1,
            "5e884898da28047151d0e56f8dc6292773603d0d6aabbdd62a11ef721d1542d8"
        );
        assert_eq!(h[3].1.len(), 128);
    }
}
