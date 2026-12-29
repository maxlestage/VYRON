//! The check of the files of the texts against `Strings`, shared by
//! `build.rs` and its tests (`tests/locales.rs`).

use std::fmt::Write as _;

/// What a field of `Strings` holds.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shape {
    /// One text.
    Text,
    /// This many texts.
    List(usize),
}

impl std::fmt::Display for Shape {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Shape::Text => write!(f, "a text"),
            Shape::List(n) => write!(f, "a list of {n} texts"),
        }
    }
}

/// The fields of `Strings`, in order, as `src/i18n.rs` declares them.
pub fn fields(source: &str) -> Vec<(String, Shape)> {
    let start = source
        .find("pub struct Strings {")
        .expect("src/i18n.rs declares `pub struct Strings`");
    let body = &source[start..];
    let end = body.find("\n}").expect("`Strings` is closed");
    body[..end]
        .lines()
        .filter_map(|line| {
            let (name, ty) = line.trim().strip_prefix("pub ")?.split_once(": ")?;
            let ty = ty.trim_end_matches(',');
            let shape = if ty == "&'static str" {
                Shape::Text
            } else {
                let n = ty.strip_prefix("[&'static str; ")?.strip_suffix(']')?;
                Shape::List(n.parse().expect("the length of a list is a number"))
            };
            Some((name.to_owned(), shape))
        })
        .collect()
}

/// The static of one language, or what is wrong with its file.
pub fn locale(
    tag: &str,
    name: &str,
    doc: &str,
    text: &str,
    fields: &[(String, Shape)],
) -> Result<String, Vec<String>> {
    let file = format!("locales/{tag}.toml");
    let table: toml::Table = text.parse().map_err(|e| vec![format!("{file}: {e}")])?;
    let mut errors = Vec::new();
    let mut out = format!("#[doc = {doc:?}]\npub static {name}: Strings = Strings {{\n");
    for (key, shape) in fields {
        match (table.get(key), shape) {
            (None, _) => errors.push(format!("{file}: the key `{key}` is missing")),
            (Some(toml::Value::String(s)), Shape::Text) => {
                let s = match counted(tag, s) {
                    Ok(s) => s,
                    Err(e) => {
                        errors.push(format!("{file}: `{key}`: {e}"));
                        continue;
                    }
                };
                let _ = writeln!(out, "    {key}: {s:?},");
            }
            (Some(toml::Value::Array(items)), Shape::List(n)) => {
                let texts: Result<Vec<String>, String> = items
                    .iter()
                    .filter_map(toml::Value::as_str)
                    .map(|s| counted(tag, s))
                    .collect();
                let texts = match texts {
                    Ok(texts) => texts,
                    Err(e) => {
                        errors.push(format!("{file}: `{key}`: {e}"));
                        continue;
                    }
                };
                if texts.len() != items.len() || texts.len() != *n {
                    errors.push(format!("{file}: `{key}` must be {shape}"));
                    continue;
                }
                let _ = writeln!(out, "    {key}: {texts:?},");
            }
            (Some(_), _) => errors.push(format!("{file}: `{key}` must be {shape}")),
        }
    }
    for key in table.keys() {
        if !fields.iter().any(|(k, _)| k == key) {
            errors.push(format!("{file}: `{key}` is not a field of `Strings`"));
        }
    }
    out.push_str("};\n\n");
    if errors.is_empty() {
        Ok(out)
    } else {
        Err(errors)
    }
}

/// The text with the forms of its words (`file{|s}`) as `i18n::fill` reads
/// them, or what is wrong with them. In French the form of one is that of
/// nothing too: it is written once in the file, and twice here.
fn counted(tag: &str, text: &str) -> Result<String, String> {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    let mut a_count = false;
    while let Some(i) = rest.find('{') {
        out.push_str(&rest[..=i]);
        rest = &rest[i + 1..];
        let Some(inside) = rest.find('}').map(|end| &rest[..end]) else {
            break;
        };
        a_count |= inside.is_empty();
        let forms = inside.matches('|').count();
        if forms == 0
            || inside
                .chars()
                .any(|c| !(c.is_alphabetic() || matches!(c, '|' | ' ' | '\'')))
        {
            continue;
        }
        if !a_count {
            return Err(format!("`{{{inside}}}` comes before any count"));
        }
        match (forms, tag) {
            (1, "fr") => {
                let one = inside.split('|').next().unwrap_or_default();
                out.push_str(one);
                out.push('|');
            }
            (1 | 2, _) => {}
            _ => return Err(format!("`{{{inside}}}` has too many forms")),
        }
        out.push_str(inside);
        rest = &rest[inside.len()..];
    }
    out.push_str(rest);
    Ok(out)
}
