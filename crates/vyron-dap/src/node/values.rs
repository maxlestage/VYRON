//! What the inspector says of a value, in the words of the language.

use serde_json::Value;

/// The longest text shown of a value.
const LONGEST: usize = 10_000;

/// A text, cut when it is long.
fn cut(text: &str) -> String {
    match text.char_indices().nth(LONGEST) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text.to_owned(),
    }
}

/// A text, as it is written in a program.
fn quoted(text: &str) -> String {
    Value::from(cut(text)).to_string()
}

/// The first line of a function: `ƒ total(prices)`, `class Shop`.
fn function(description: &str) -> String {
    let line = description.lines().next().unwrap_or_default().trim();
    if line.starts_with("class") {
        return line.trim_end_matches(['{', ' ']).to_owned();
    }
    let head = line.strip_prefix("async ").unwrap_or(line);
    let head = head.strip_prefix("function").unwrap_or(head).trim_start();
    match head.find(')') {
        Some(end) => format!("ƒ {}", &head[..=end]),
        None => format!("ƒ {}", head.split("=>").next().unwrap_or(head).trim_end()),
    }
}

/// The type of a value: `string`, `Map(2)`, `Price`.
pub(super) fn kind(object: &Value) -> String {
    let kind = object["type"].as_str().unwrap_or_default();
    match (kind, object["subtype"].as_str()) {
        ("object", Some("null")) => "null".to_owned(),
        ("object", _) => object["className"].as_str().unwrap_or(kind).to_owned(),
        _ => kind.to_owned(),
    }
}

/// The message of an error, without the calls that led to it.
pub(super) fn error(description: &str) -> &str {
    let end = description.find("\n    at ").unwrap_or(description.len());
    description[..end].trim_end()
}

/// A value in short.
pub(super) fn text(object: &Value) -> String {
    let description = object["description"].as_str().unwrap_or_default();
    match object["type"].as_str().unwrap_or_default() {
        "string" => quoted(object["value"].as_str().unwrap_or_default()),
        "undefined" => "undefined".to_owned(),
        "boolean" => object["value"].to_string(),
        "function" => function(description),
        "object" => match object["subtype"].as_str() {
            Some("null") => "null".to_owned(),
            Some("error") => cut(error(description)),
            Some("regexp" | "date" | "node") => description.to_owned(),
            _ if object["preview"].is_object() => preview(&object["preview"]),
            _ => description.to_owned(),
        },
        // `-0`, `NaN` and `12n` have no value, only words.
        _ if description.is_empty() => object["value"].to_string(),
        _ => description.to_owned(),
    }
}

/// A value inside another.
fn part(property: &Value) -> String {
    if property["valuePreview"].is_object() {
        return preview(&property["valuePreview"]);
    }
    let value = property["value"].as_str().unwrap_or_default();
    match property["type"].as_str().unwrap_or_default() {
        "string" => quoted(value),
        "function" => "ƒ".to_owned(),
        "accessor" => "…".to_owned(),
        _ => value.to_owned(),
    }
}

/// What is in a value, in short: `[3, 7]`, `Price {name: "tea"}`,
/// `Map(1) {"a" → 1}`.
fn preview(object: &Value) -> String {
    let description = object["description"].as_str().unwrap_or_default();
    let subtype = object["subtype"].as_str().unwrap_or_default();
    let is_list = matches!(subtype, "array" | "typedarray");
    let more = object["overflow"] == true;
    let empty = Vec::new();
    let mut parts: Vec<String> = Vec::new();
    if let Some(entries) = object["entries"].as_array() {
        parts.extend(entries.iter().map(|entry| {
            let value = inside(&entry["value"]);
            match &entry["key"] {
                Value::Null => value,
                key => format!("{} → {value}", inside(key)),
            }
        }));
    } else {
        let properties = object["properties"].as_array().unwrap_or(&empty);
        parts.extend(properties.iter().map(|property| {
            let name = property["name"].as_str().unwrap_or_default();
            let is_index = is_list && name.bytes().all(|b| b.is_ascii_digit());
            match is_index {
                true => part(property),
                false => format!("{name}: {}", part(property)),
            }
        }));
    }
    if more {
        parts.push("…".into());
    }
    let all = parts.join(", ");
    if is_list {
        let name = if more || subtype == "typedarray" {
            format!("{description} ")
        } else {
            String::new()
        };
        return format!("{name}[{all}]");
    }
    match description {
        "Object" | "" => format!("{{{all}}}"),
        name if all.is_empty() => name.to_owned(),
        name => format!("{name} {{{all}}}"),
    }
}

/// A key or a value of a `Map`: a preview of its own.
fn inside(object: &Value) -> String {
    let description = object["description"].as_str().unwrap_or_default();
    match object["type"].as_str().unwrap_or_default() {
        "object" if object["subtype"] != "null" => preview(object),
        "string" => quoted(description),
        "undefined" => "undefined".to_owned(),
        _ => description.to_owned(),
    }
}

/// How many values a list has, from what is said of it: `Array(1200)`.
pub(super) fn length(object: &Value) -> Option<usize> {
    let subtype = object["subtype"].as_str()?;
    if !matches!(subtype, "array" | "typedarray") {
        return None;
    }
    let (_, rest) = object["description"].as_str()?.rsplit_once('(')?;
    rest.strip_suffix(')')?.parse().ok()
}

/// The text that a breakpoint writes, as a program says it: what is in
/// braces is a value.
pub(super) fn template(says: &str) -> String {
    let mut out = String::from("`");
    let mut depth = 0usize;
    for c in says.chars() {
        match c {
            '{' => {
                if depth == 0 {
                    out.push('$');
                }
                depth += 1;
            }
            '}' => depth = depth.saturating_sub(1),
            '`' | '\\' | '$' if depth == 0 => out.push('\\'),
            _ => {}
        }
        out.push(c);
    }
    out.push('`');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn values_read_as_in_a_program() {
        let of = |object: Value| text(&object);
        assert_eq!(
            of(json!({"type":"string","value":"a \"tea\"\n"})),
            r#""a \"tea\"\n""#
        );
        let number = json!({"type":"number","value":3,"description":"3"});
        assert_eq!(of(number), "3");
        let none = json!({"type":"number","unserializableValue":"NaN","description":"NaN"});
        assert_eq!(of(none), "NaN");
        assert_eq!(of(json!({"type":"undefined"})), "undefined");
        assert_eq!(
            of(json!({"type":"object","subtype":"null","value":null})),
            "null"
        );
        assert_eq!(of(json!({"type":"boolean","value":true})), "true");
        let error = json!({"type":"object","subtype":"error","className":"RangeError",
            "description":"RangeError: no price\n    at total (/shop/a.js:3:9)"});
        assert_eq!(of(error), "RangeError: no price");
        for (source, short) in [
            ("function total(prices) {\n}", "ƒ total(prices)"),
            ("(a, b) => a + b", "ƒ (a, b)"),
            ("a => a + 1", "ƒ a"),
            ("async function load() {}", "ƒ load()"),
            ("class Shop extends Place {\n}", "class Shop extends Place"),
        ] {
            assert_eq!(
                of(json!({"type":"function","description":source})),
                short,
                "{source}"
            );
        }
    }

    #[test]
    fn what_is_in_a_value_is_seen_at_once() {
        let tea = json!({"type":"object","className":"Object","description":"Object",
            "preview":{"type":"object","description":"Object","overflow":false,"properties":[
                {"name":"name","type":"string","value":"tea"},
                {"name":"size","type":"object","value":"Size","valuePreview":
                    {"type":"object","description":"Size","overflow":false,"properties":[
                        {"name":"cm","type":"number","value":"3"}]}}]}});
        assert_eq!(text(&tea), r#"{name: "tea", size: Size {cm: 3}}"#);
        assert_eq!(kind(&tea), "Object");
        let list = json!({"type":"object","subtype":"array","description":"Array(1200)",
            "preview":{"type":"object","subtype":"array","description":"Array(1200)","overflow":true,
                "properties":[{"name":"0","type":"number","value":"5"}]}});
        assert_eq!(text(&list), "Array(1200) [5, …]");
        assert_eq!(length(&list), Some(1200));
        assert_eq!(length(&tea), None);
        let map = json!({"type":"object","subtype":"map","description":"Map(1)",
            "preview":{"type":"object","subtype":"map","description":"Map(1)","overflow":false,"properties":[],
                "entries":[{"key":{"type":"string","description":"a","overflow":false,"properties":[]},
                    "value":{"type":"number","description":"1","overflow":false,"properties":[]}}]}});
        assert_eq!(text(&map), r#"Map(1) {"a" → 1}"#);
    }

    #[test]
    fn what_a_breakpoint_writes_is_a_text_of_the_language() {
        assert_eq!(template("a = {a}"), "`a = ${a}`");
        assert_eq!(
            template(r"`$5` \ {f({b: `x`})}"),
            r"`\`\$5\` \\ ${f({b: `x`})}`"
        );
    }
}
