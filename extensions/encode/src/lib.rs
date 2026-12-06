//! Encode and decode: Base64, URL and HTML entities.

use vyron_extension::{Context, Reply};

const BASE64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Bytes in Base64, padded.
pub fn base64_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(BASE64[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Base64 back to bytes, standard or for URLs, padded or not, blanks
/// ignored.
pub fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let (mut n, mut bits) = (0u32, 0);
    for c in text.bytes().filter(|c| !c.is_ascii_whitespace()) {
        let value = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            _ => return None,
        };
        n = (n << 6) | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((n >> bits) as u8);
            n &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// A text for a URL: every byte but letters, digits and `-_.~` as `%XX`.
pub fn url_encode(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// `%XX` and `+` back to text.
pub fn url_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' => {
                let hex = text.get(i + 1..i + 3)?;
                out.push(u8::from_str_radix(hex, 16).ok()?);
                i += 3;
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

/// `<`, `>`, `&`, `"` and `'` as entities.
pub fn html_escape(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        match c {
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// Entities back to characters: the usual names, `&#NN;` and `&#xNN;`;
/// what is not one stays.
pub fn html_unescape(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let entity = rest
            .find(';')
            .filter(|&end| end <= 12)
            .and_then(|end| Some((decode_entity(&rest[1..end])?, end)));
        match entity {
            Some((c, end)) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn decode_entity(name: &str) -> Option<char> {
    if let Some(hex) = name.strip_prefix("#x").or_else(|| name.strip_prefix("#X")) {
        return char::from_u32(u32::from_str_radix(hex, 16).ok()?);
    }
    if let Some(dec) = name.strip_prefix('#') {
        return char::from_u32(dec.parse().ok()?);
    }
    Some(match name {
        "lt" => '<',
        "gt" => '>',
        "amp" => '&',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => '\u{a0}',
        "copy" => '©',
        "eacute" => 'é',
        "egrave" => 'è',
        "agrave" => 'à',
        "ccedil" => 'ç',
        "euro" => '€',
        _ => return None,
    })
}

fn invalid(locale: &str, what: &str) -> Reply {
    Reply::notify(match locale {
        "fr" => format!("La sélection n'est pas du {what} valide."),
        "es" => format!("La selección no es {what} válido."),
        _ => format!("The selection is not valid {what}."),
    })
}

fn run(cx: Context) -> Reply {
    let text = cx.selection();
    if text.is_empty() {
        return Reply::nothing();
    }
    let done = match cx.command.as_str() {
        "base64-encode" => Some(base64_encode(text.as_bytes())),
        "base64-decode" => match base64_decode(text).map(String::from_utf8) {
            Some(Ok(t)) => Some(t),
            _ => return invalid(&cx.locale, "Base64"),
        },
        "url-encode" => Some(url_encode(text)),
        "url-decode" => match url_decode(text) {
            Some(t) => Some(t),
            None => return invalid(&cx.locale, "URL"),
        },
        "html-escape" => Some(html_escape(text)),
        "html-unescape" => Some(html_unescape(text)),
        _ => None,
    };
    match done {
        Some(t) if t != text => Reply::replace(t),
        _ => Reply::nothing(),
    }
}

vyron_extension::extension!(run);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_both_ways() {
        for (plain, coded) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("été!", "w6l0w6kh"),
        ] {
            assert_eq!(base64_encode(plain.as_bytes()), coded);
            assert_eq!(base64_decode(coded).unwrap(), plain.as_bytes());
        }
        assert_eq!(base64_decode("Zm9v\nYmFy").unwrap(), b"foobar");
        assert_eq!(base64_decode("Zm*v"), None);
    }

    #[test]
    fn url_both_ways() {
        assert_eq!(url_encode("a b/é?x=1&y"), "a%20b%2F%C3%A9%3Fx%3D1%26y");
        assert_eq!(url_decode("a%20b+c%C3%A9").unwrap(), "a b cé");
        assert_eq!(url_decode("%zz"), None);
    }

    #[test]
    fn html_both_ways() {
        let text = r#"<a href="x">Tom & 'Jerry'</a>"#;
        assert_eq!(
            html_escape(text),
            "&lt;a href=&quot;x&quot;&gt;Tom &amp; &#39;Jerry&#39;&lt;/a&gt;"
        );
        assert_eq!(html_unescape(&html_escape(text)), text);
        assert_eq!(
            html_unescape("&eacute;t&#233; &#x1F600; & &unknown; &"),
            "été 😀 & &unknown; &"
        );
    }
}
