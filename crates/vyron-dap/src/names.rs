//! A debugger that runs in the container of its project: the files it names
//! are under other names here.
//!
//! A value of the program is never touched: it is what the program sees.

use crate::Value;
use std::path::Path;
use vyron_core::process::{Here, Sides};

/// What the person wrote, or a name that is not one of a file: left alone.
const OWN: [&str; 7] = [
    "expression",
    "condition",
    "hitCondition",
    "logMessage",
    "value",
    "name",
    "initCommands",
];

/// What is written for a person, where a name can be anywhere.
const SAID: [&str; 5] = ["output", "message", "format", "description", "stackTrace"];

/// A message for the debugger.
pub(crate) fn to_there(sides: &Sides, mut message: Value) -> Value {
    files_there(sides, &mut message["arguments"]);
    message
}

fn files_there(sides: &Sides, value: &mut Value) {
    match value {
        Value::String(text) if Path::new(text).is_absolute() => {
            if let Some(there) = sides.there(Path::new(text)) {
                *text = there;
            }
        }
        Value::Array(list) => list.iter_mut().for_each(|one| files_there(sides, one)),
        Value::Object(object) => {
            let named = object.iter_mut().filter(|(key, _)| !OWN.contains(&&***key));
            named.for_each(|(_, one)| files_there(sides, one));
        }
        _ => {}
    }
}

/// A message of the debugger. The sources of the libraries in its call stack
/// are brought: this waits for them.
pub(crate) fn to_here(sides: &Sides, mut message: Value) -> Value {
    let mut away = Vec::new();
    files_here(sides, &mut message, &mut away);
    if message["type"] == "response" && message["command"] == "stackTrace" {
        sides.fetch(away);
    }
    message
}

fn files_here(sides: &Sides, value: &mut Value, away: &mut Vec<String>) {
    match value {
        Value::Array(list) => list.iter_mut().for_each(|one| files_here(sides, one, away)),
        Value::Object(object) => {
            for (key, one) in object {
                match one {
                    Value::String(text) if SAID.contains(&&**key) => {
                        let said = sides.room().text_here(text.as_bytes());
                        if let Ok(said) = String::from_utf8(said) {
                            *text = said;
                        }
                    }
                    Value::Object(source) if key == "source" => {
                        let Some(Value::String(path)) = source.get_mut("path") else {
                            continue;
                        };
                        let here = match sides.here(path) {
                            Some(Here::InProject(here)) => here,
                            Some(Here::OnShelf(here)) => {
                                away.push(path.clone());
                                here
                            }
                            None => continue,
                        };
                        *path = here.to_string_lossy().into_owned();
                    }
                    one => files_here(sides, one, away),
                }
            }
        }
        _ => {}
    }
}
