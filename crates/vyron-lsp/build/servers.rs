//! Reads `servers.toml` and writes the servers of each language as code,
//! shared by `build.rs` and its tests (`tests/servers.rs`).

use std::collections::BTreeMap;
use std::fmt::Write as _;
use toml::{Table, Value};

const FILE: &str = "servers.toml";
const KEYS: [&str; 7] = [
    "languages",
    "name",
    "program",
    "args",
    "markers",
    "install",
    "url",
];
const SYSTEMS: [&str; 3] = ["linux", "mac", "windows"];

fn texts(value: &Value) -> Option<Vec<&str>> {
    value.as_array()?.iter().map(Value::as_str).collect()
}

/// The tables written `[[key]]`; none when it is anything else.
fn tables<'a>(file: &'a Table, key: &str) -> Option<Vec<&'a Table>> {
    file.get(key)?
        .as_array()?
        .iter()
        .map(Value::as_table)
        .collect()
}

/// The fields of `Install`, from the commands and the page of a server.
fn install(server: &Table, url: &str, place: &str, errors: &mut Vec<String>) -> String {
    let mut any = None;
    let mut by_system = [None; 3];
    match server.get("install") {
        None => {}
        Some(Value::String(command)) if !command.is_empty() => any = Some(command.as_str()),
        Some(Value::Table(commands)) => {
            for (system, command) in commands {
                let at = SYSTEMS.iter().position(|s| s == system);
                match (at, command.as_str()) {
                    (Some(at), Some(command)) => by_system[at] = Some(command),
                    (None, _) => errors.push(format!("{place}: `{system}` is not a system")),
                    (_, None) => errors.push(format!("{place}: `{system}` must be a text")),
                }
            }
        }
        Some(_) => errors.push(format!(
            "{place}: `install` must be a command, or one by system"
        )),
    }
    let [linux, mac, windows] = by_system;
    format!(
        "Install {{ any: {any:?}, linux: {linux:?}, mac: {mac:?}, windows: {windows:?}, url: {url:?} }}"
    )
}

/// A server as code, with the languages it is for.
fn server<'a>(entry: &'a Table, i: usize, errors: &mut Vec<String>) -> (Vec<&'a str>, String) {
    let text = |key: &str| entry.get(key).and_then(Value::as_str);
    let place = match text("name") {
        Some(name) => format!("{FILE}, {name}"),
        None => format!("{FILE}, server {}", i + 1),
    };
    for key in entry.keys() {
        if !KEYS.contains(&key.as_str()) {
            errors.push(format!("{place}: `{key}` is unknown"));
        }
    }
    let mut code = String::from("Server { ");
    for key in ["name", "program"] {
        match text(key) {
            Some(t) => {
                let _ = write!(code, "{key}: {t:?}, ");
            }
            None => errors.push(format!("{place}: `{key}` must be a text")),
        }
    }
    for key in ["args", "markers"] {
        match entry.get(key).and_then(texts) {
            Some(t) => {
                let _ = write!(code, "{key}: &{t:?}, ");
            }
            None => errors.push(format!("{place}: `{key}` must be a list of texts")),
        }
    }
    let url = text("url").unwrap_or_else(|| {
        errors.push(format!("{place}: `url` must be a text"));
        ""
    });
    let _ = write!(code, "install: {} }}", install(entry, url, &place, errors));
    let languages = entry
        .get("languages")
        .and_then(texts)
        .filter(|l| !l.is_empty())
        .unwrap_or_else(|| {
            errors.push(format!("{place}: `languages` must be a list of languages"));
            Vec::new()
        });
    (languages, code)
}

/// The function that gives the servers of a language, or what is wrong with
/// the file. It names every language and has no arm for the others: a language
/// that is not in the file stops the build.
pub fn code(text: &str) -> Result<String, Vec<String>> {
    let file: Table = text.parse().map_err(|e| vec![format!("{FILE}: {e}")])?;
    let mut errors = Vec::new();
    for key in file.keys() {
        if !["none", "server"].contains(&key.as_str()) {
            errors.push(format!("{FILE}: `{key}` is unknown"));
        }
    }
    let Some(entries) = tables(&file, "server") else {
        errors.push(format!("{FILE}: `server` must be tables, `[[server]]`"));
        return Err(errors);
    };
    // The servers of each language, by their place in the file.
    let mut of: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    let mut servers = Vec::new();
    for (i, entry) in entries.iter().enumerate() {
        let (languages, code) = server(entry, i, &mut errors);
        for language in languages {
            let list = of.entry(language).or_default();
            let name = entry.get("name").and_then(Value::as_str);
            if let Some(name) = name
                && list
                    .iter()
                    .any(|&j| entries[j].get("name") == entry.get("name"))
            {
                errors.push(format!("{FILE}, {name}: {language} is there twice"));
            }
            list.push(i);
        }
        servers.push(code);
    }
    match file.get("none").and_then(texts) {
        Some(none) => {
            for language in none {
                if of.insert(language, Vec::new()).is_some() {
                    errors.push(format!(
                        "{FILE}: {language} is in `none`, and there twice or with a server"
                    ));
                }
            }
        }
        None => errors.push(format!("{FILE}: `none` must be a list of languages")),
    }
    // Languages with the same servers share them.
    let mut arms: BTreeMap<Vec<usize>, Vec<&str>> = BTreeMap::new();
    for (language, list) in of {
        arms.entry(list).or_default().push(language);
    }
    let mut out = String::from(
        "/// The servers of a language, the preferred one first.\n\
         pub fn for_language(language: Language) -> &'static [Server] {\n    match language {\n",
    );
    for (list, languages) in arms {
        let names: Vec<String> = languages.iter().map(|l| format!("Language::{l}")).collect();
        let _ = writeln!(out, "        {} => &[", names.join(" | "));
        for i in list {
            let _ = writeln!(out, "            {},", servers[i]);
        }
        out.push_str("        ],\n");
    }
    out.push_str("    }\n}\n");
    if errors.is_empty() {
        Ok(out)
    } else {
        Err(errors)
    }
}
