//! Reads `languages.toml` and writes the rules of each language as code,
//! shared by `build.rs` and its tests (`tests/languages.rs`).

use std::collections::BTreeSet;
use std::fmt::Write as _;
use toml::{Table, Value};

/// What a setting of `Syntax` holds.
#[derive(Clone, Copy)]
enum Shape {
    Flag,
    Text,
    Texts,
    /// Pairs of texts: what opens, what closes.
    Pairs,
    /// One pair, or nothing.
    Pair,
    /// One character, or nothing.
    Character,
}

impl Shape {
    fn said(self) -> &'static str {
        match self {
            Shape::Flag => "true or false",
            Shape::Text => "a text",
            Shape::Texts => "a list of texts",
            Shape::Pairs => "a list of pairs of texts",
            Shape::Pair => "a pair of texts, or an empty list",
            Shape::Character => "one character, or an empty text",
        }
    }
}

/// The settings of `Syntax`, as `src/lib.rs` declares them.
const SETTINGS: [(&str, Shape); 28] = [
    ("line_comments", Shape::Texts),
    ("block_comment", Shape::Pair),
    ("long_strings", Shape::Pairs),
    ("raw_strings", Shape::Pairs),
    ("quotes", Shape::Text),
    ("raw_quotes", Shape::Text),
    ("strings_span_lines", Shape::Flag),
    ("keywords", Shape::Texts),
    ("soft", Shape::Texts),
    ("promises", Shape::Flag),
    ("types", Shape::Texts),
    ("constants", Shape::Texts),
    ("ignore_case", Shape::Flag),
    ("capital_types", Shape::Flag),
    ("rust_macros", Shape::Flag),
    ("attributes", Shape::Flag),
    ("lifetimes", Shape::Flag),
    ("decorators", Shape::Flag),
    ("regexes", Shape::Flag),
    ("arrows", Shape::Flag),
    ("sigils", Shape::Text),
    ("dashes", Shape::Flag),
    ("key", Shape::Character),
    ("prose", Shape::Flag),
    ("css", Shape::Flag),
    ("sections", Shape::Flag),
    ("operators", Shape::Flag),
    ("shell", Shape::Flag),
];

fn texts(value: &Value) -> Option<Vec<&str>> {
    value.as_array()?.iter().map(Value::as_str).collect()
}

fn pair(value: &Value) -> Option<(&str, &str)> {
    match texts(value)?[..] {
        [open, close] => Some((open, close)),
        _ => None,
    }
}

/// The value of a setting as code, when it has the right shape.
fn code_of(value: &Value, shape: Shape) -> Option<String> {
    Some(match shape {
        Shape::Flag => value.as_bool()?.to_string(),
        Shape::Text => format!("{:?}", value.as_str()?),
        Shape::Texts => format!("&{:?}", texts(value)?),
        Shape::Pairs => {
            let pairs: Option<Vec<_>> = value.as_array()?.iter().map(pair).collect();
            format!("&{:?}", pairs?)
        }
        Shape::Pair if value.as_array()?.is_empty() => "None".to_owned(),
        Shape::Pair => format!("Some({:?})", pair(value)?),
        Shape::Character => {
            let mut chars = value.as_str()?.chars();
            match (chars.next(), chars.next()) {
                (None, _) => "None".to_owned(),
                (Some(c), None) => format!("Some({c:?})"),
                _ => return None,
            }
        }
    })
}

/// The names of languages under `key`, each given once in the whole file.
fn names<'a>(
    table: &'a Table,
    key: &str,
    place: &str,
    seen: &mut BTreeSet<&'a str>,
    errors: &mut Vec<String>,
) -> String {
    let Some(names) = table
        .get(key)
        .and_then(texts)
        .filter(|names| !names.is_empty())
    else {
        errors.push(format!("{place}: `{key}` must be a list of languages"));
        return String::new();
    };
    for name in &names {
        if !seen.insert(name) {
            errors.push(format!("{place}: {name} is there twice"));
        }
    }
    let arms: Vec<String> = names.iter().map(|n| format!("Language::{n}")).collect();
    arms.join(" | ")
}

/// The tables written `[[key]]`; none when it is anything else.
fn tables<'a>(file: &'a Table, key: &str) -> Option<Vec<&'a Table>> {
    file.get(key)?
        .as_array()?
        .iter()
        .map(Value::as_table)
        .collect()
}

fn unknown(table: &Table, known: &[&str], place: &str, errors: &mut Vec<String>) {
    for key in table.keys() {
        if !known.contains(&key.as_str()) && !SETTINGS.iter().any(|(k, _)| k == key) {
            errors.push(format!("{place}: `{key}` is not a setting"));
        }
    }
}

/// The function that gives the rules of a language, or what is wrong with the
/// file. It names every language and has no arm for the others: a language
/// that is not in the file stops the build.
pub fn code(text: &str) -> Result<String, Vec<String>> {
    const FILE: &str = "languages.toml";
    let file: Table = text.parse().map_err(|e| vec![format!("{FILE}: {e}")])?;
    let mut errors = Vec::new();
    for key in file.keys() {
        if !["own", "default", "language"].contains(&key.as_str()) {
            errors.push(format!("{FILE}: `{key}` is unknown"));
        }
    }
    let Some(default) = file.get("default").and_then(Value::as_table) else {
        errors.push(format!("{FILE}: `default` must be one table, `[default]`"));
        return Err(errors);
    };
    let Some(languages) = tables(&file, "language") else {
        errors.push(format!("{FILE}: `language` must be tables, `[[language]]`"));
        return Err(errors);
    };
    let place = format!("{FILE}, [default]");
    unknown(default, &[], &place, &mut errors);
    for (key, shape) in SETTINGS {
        match default.get(key) {
            None => errors.push(format!("{place}: `{key}` is missing")),
            Some(value) if code_of(value, shape).is_none() => {
                errors.push(format!("{place}: `{key}` must be {}", shape.said()));
            }
            Some(_) => {}
        }
    }
    let mut seen = BTreeSet::new();
    let mut out = String::from(
        "/// The rules of a language; none when a reader of its own colours it, or\n\
         /// nothing does.\n\
         fn syntax(language: Language) -> Option<Syntax> {\n    Some(match language {\n",
    );
    let own = names(&file, "own", FILE, &mut seen, &mut errors);
    let _ = writeln!(out, "        {own} => return None,");
    for (i, entry) in languages.into_iter().enumerate() {
        let first = entry.get("names").and_then(texts);
        let first = first.as_ref().and_then(|n| n.first());
        let place = match first {
            Some(name) => format!("{FILE}, {name}"),
            None => format!("{FILE}, language {}", i + 1),
        };
        unknown(entry, &["names"], &place, &mut errors);
        let arm = names(entry, "names", &place, &mut seen, &mut errors);
        let _ = writeln!(out, "        {arm} => Syntax {{");
        for (key, shape) in SETTINGS {
            let Some(value) = entry.get(key).or_else(|| default.get(key)) else {
                continue;
            };
            match code_of(value, shape) {
                Some(code) => {
                    let _ = writeln!(out, "            {key}: {code},");
                }
                // A mistake in [default] is already told, once.
                None if entry.contains_key(key) => {
                    errors.push(format!("{place}: `{key}` must be {}", shape.said()));
                }
                None => {}
            }
        }
        out.push_str("        },\n");
    }
    out.push_str("    })\n}\n");
    if errors.is_empty() {
        Ok(out)
    } else {
        Err(errors)
    }
}
