//! Case: rewrites identifiers in another case, line by line.

use vyron_extension::{Context, Reply};

/// The words of an identifier: `parseHTTPRequest2` is `parse`, `HTTP`,
/// `Request2`.
pub fn words(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut words = Vec::new();
    let mut word = String::new();
    for (i, &c) in chars.iter().enumerate() {
        if !c.is_alphanumeric() {
            if !word.is_empty() {
                words.push(std::mem::take(&mut word));
            }
            continue;
        }
        let previous = i.checked_sub(1).map(|p| chars[p]);
        let next = chars.get(i + 1).copied();
        let starts = c.is_uppercase()
            && previous.is_some_and(|p| {
                p.is_lowercase()
                    || p.is_numeric()
                    || (p.is_uppercase() && next.is_some_and(char::is_lowercase))
            });
        if starts && !word.is_empty() {
            words.push(std::mem::take(&mut word));
        }
        word.push(c);
    }
    if !word.is_empty() {
        words.push(word);
    }
    words
}

fn capitalized(word: &str) -> String {
    let mut chars = word.chars();
    match chars.next() {
        Some(first) => first
            .to_uppercase()
            .chain(chars.flat_map(char::to_lowercase))
            .collect(),
        None => String::new(),
    }
}

/// An identifier in a case: `snake`, `camel`, `pascal`, `kebab`,
/// `constant` or `title`.
pub fn convert(text: &str, case: &str) -> Option<String> {
    let words = words(text);
    let lower: Vec<String> = words.iter().map(|w| w.to_lowercase()).collect();
    Some(match case {
        "snake" => lower.join("_"),
        "kebab" => lower.join("-"),
        "constant" => words
            .iter()
            .map(|w| w.to_uppercase())
            .collect::<Vec<_>>()
            .join("_"),
        "pascal" => words.iter().map(|w| capitalized(w)).collect(),
        "title" => words
            .iter()
            .map(|w| capitalized(w))
            .collect::<Vec<_>>()
            .join(" "),
        "camel" => lower
            .iter()
            .enumerate()
            .map(|(i, w)| if i == 0 { w.clone() } else { capitalized(w) })
            .collect(),
        _ => return None,
    })
}

/// Each line in a case, its indentation and what ends it kept.
pub fn convert_lines(text: &str, case: &str) -> Option<String> {
    let mut out = String::new();
    for line in text.split_inclusive('\n') {
        let body = line.trim_end_matches(['\n', '\r']);
        let end = &line[body.len()..];
        let start = body.len() - body.trim_start().len();
        let stop = body.trim_end().len().max(start);
        out.push_str(&body[..start]);
        if stop > start {
            out.push_str(&convert(&body[start..stop], case)?);
        }
        out.push_str(&body[stop..]);
        out.push_str(end);
    }
    Some(out)
}

fn run(cx: Context) -> Reply {
    let text = cx.selection();
    if text.trim().is_empty() {
        return Reply::nothing();
    }
    match convert_lines(text, &cx.command) {
        Some(converted) if converted != text => Reply::replace(converted),
        _ => Reply::nothing(),
    }
}

vyron_extension::extension!(run);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_words() {
        assert_eq!(words("parseHTTPRequest2"), ["parse", "HTTP", "Request2"]);
        assert_eq!(words("  my_var-name  "), ["my", "var", "name"]);
        assert_eq!(words("ÉtéChaud"), ["Été", "Chaud"]);
    }

    #[test]
    fn rewrites_in_every_case() {
        let from = "getHTTPResponse code";
        assert_eq!(convert(from, "snake").unwrap(), "get_http_response_code");
        assert_eq!(convert(from, "camel").unwrap(), "getHttpResponseCode");
        assert_eq!(convert(from, "pascal").unwrap(), "GetHttpResponseCode");
        assert_eq!(convert(from, "kebab").unwrap(), "get-http-response-code");
        assert_eq!(convert(from, "constant").unwrap(), "GET_HTTP_RESPONSE_CODE");
        assert_eq!(convert(from, "title").unwrap(), "Get Http Response Code");
        assert_eq!(convert(from, "nope"), None);
    }

    #[test]
    fn keeps_the_shape_of_the_lines() {
        assert_eq!(
            convert_lines("  fooBar,\n\tbaz_qux\r\n\n", "kebab").unwrap(),
            "  foo-bar\n\tbaz-qux\r\n\n"
        );
    }
}
