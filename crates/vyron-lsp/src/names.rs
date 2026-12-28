//! A language server that runs in the container of its project: the files it
//! names are under other names here.
//!
//! What goes to it and what comes back is said again with the names of the
//! other side. A text of a document is never touched: its columns count.

use crate::Value;
use crate::proto;
use std::path::Path;
use std::sync::{Mutex, PoisonError};
use vyron_core::process::{Here, Sides};

/// What a text is, by its name in a message.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Text {
    /// Of a document, or what the server alone understands: left alone.
    Whole,
    /// For a person, where a name can be anywhere.
    Said,
    /// Anything else: a name, when it is one from its first letter.
    Name,
}

impl Text {
    fn of(key: &str) -> Text {
        match key {
            "text" | "newText" | "insertText" | "data" => Text::Whole,
            "message" | "value" | "contents" | "documentation" | "detail" | "title" => Text::Said,
            _ => Text::Name,
        }
    }
}

/// A message for the server.
pub(crate) fn to_there(sides: &Sides, mut message: Value) -> Value {
    if message["method"] == "initialize" {
        // It would stop at once, with no such program there.
        message["params"]["processId"] = Value::Null;
    }
    each(&mut message, Text::Name, &|text, kind| match kind {
        Text::Whole => None,
        _ if text.starts_with("file://") => Some(uri_there(&sides.there(&proto::path(text)?)?)),
        _ if Path::new(text).is_absolute() => sides.there(Path::new(text)),
        _ => None,
    });
    message
}

/// A message of the server. The files of there it leads to are brought: this
/// waits for them.
pub(crate) fn to_here(sides: &Sides, mut message: Value) -> Value {
    let away = Mutex::new(Vec::new());
    each(&mut message, Text::Name, &|text, kind| {
        if kind == Text::Whole {
            return None;
        }
        if kind == Text::Said {
            let said = sides.room().text_here(text.as_bytes());
            return String::from_utf8(said).ok().filter(|said| said != text);
        }
        if !text.starts_with("file://") {
            let here = sides.room().here(text)?;
            return Some(here.to_string_lossy().into_owned());
        }
        // Not a path of here: Windows would read it in its own way.
        let there = name_of(text)?;
        let here = match sides.here(&there)? {
            Here::InProject(here) => here,
            Here::OnShelf(here) => {
                let mut away = away.lock().unwrap_or_else(PoisonError::into_inner);
                away.push(there);
                here
            }
        };
        Some(proto::uri(&here))
    });
    // What is wrong in a file nobody opened, or a search in all there is, is
    // not a reason to bring it.
    if message.get("method").is_none() {
        sides.fetch(away.into_inner().unwrap_or_else(PoisonError::into_inner));
    }
    message
}

/// Gives each text of a message its new words, those that have some; the
/// names of an object that are addresses too.
fn each(value: &mut Value, kind: Text, change: &dyn Fn(&str, Text) -> Option<String>) {
    match value {
        Value::String(text) => {
            if let Some(new) = change(text, kind) {
                *text = new;
            }
        }
        Value::Array(list) => list.iter_mut().for_each(|one| each(one, kind, change)),
        Value::Object(object) => {
            for (key, one) in object.iter_mut() {
                match Text::of(key) {
                    Text::Whole => {}
                    // Inside what is said, all is.
                    Text::Name if kind == Text::Said => each(one, kind, change),
                    kind => each(one, kind, change),
                }
            }
            let named = object.keys().filter(|key| key.starts_with("file://"));
            for key in named.cloned().collect::<Vec<_>>() {
                if let Some(new) = change(&key, Text::Name)
                    && let Some(one) = object.remove(&key)
                {
                    object.insert(new, one);
                }
            }
        }
        _ => {}
    }
}

/// The name of a file of there, from its address.
fn name_of(uri: &str) -> Option<String> {
    let path = proto::decoded(uri)?;
    path.starts_with('/').then_some(path)
}

/// The address of a file of there.
fn uri_there(name: &str) -> String {
    format!("file://{}", proto::encoded(name))
}
