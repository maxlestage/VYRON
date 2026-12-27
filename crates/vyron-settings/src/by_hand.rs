//! A file written by hand and by VYRON: what is saved changes its own lines,
//! and leaves the others, their order and their comments as they were.

use crate::settings::ATOMIC;
use toml::{Table, Value};
use toml_edit::{ArrayOfTables, DocumentMut, Item, TableLike};

/// `text` changed to hold `wanted`, where it held `written`. A setting put
/// back to its default goes away with its line; beside a comment, it stays,
/// with the value it has in `all`. None if `text` cannot be changed so.
pub(crate) fn changed(text: &str, written: &Table, wanted: &Table, all: &Table) -> Option<String> {
    let mut document: DocumentMut = text.parse().ok()?;
    let new: DocumentMut = toml::to_string_pretty(wanted).ok()?.parse().ok()?;
    let every: DocumentMut = toml::to_string_pretty(all).ok()?.parse().ok()?;
    let mut lost = String::new();
    let known: Vec<String> = document.iter().map(|(key, _)| key.to_owned()).collect();
    change(
        document.as_table_mut(),
        written,
        (new.as_table(), wanted),
        (every.as_table(), all),
        &mut lost,
    );
    // What is new comes last, after the comments that end the file.
    let mut end = document.trailing().as_str().unwrap_or_default().to_owned();
    let added: Vec<String> = document
        .iter()
        .filter(|(key, item)| !known.iter().any(|k| k == key) && !item.is_value())
        .map(|(key, _)| key.to_owned())
        .collect();
    for key in added {
        let Some(item) = document.get_mut(&key) else {
            continue;
        };
        placed(item, Some(isize::MAX));
        if end.trim().is_empty() {
            continue;
        }
        let first = match item {
            Item::Table(table) if !table.is_implicit() => Some(table),
            Item::ArrayOfTables(tables) => tables.get_mut(0),
            _ => None,
        };
        if let Some(first) = first {
            let before = std::mem::take(&mut end);
            first
                .decor_mut()
                .set_prefix(format!("{}\n\n", before.trim_end()));
        }
    }
    end.push_str(&lost);
    document.set_trailing(end);
    Some(document.to_string())
}

/// Changes one table: `old` is what it holds, `new` what it is to hold, and
/// `all` every setting there is, each with the way it is written.
fn change(
    table: &mut dyn TableLike,
    old: &Table,
    new: (&dyn TableLike, &Table),
    all: (&dyn TableLike, &Table),
    lost: &mut String,
) {
    let nothing = (toml_edit::Table::new(), Table::new());
    let empty = Item::Table(toml_edit::Table::new());
    let none = Value::Table(Table::new());
    for (key, was) in old {
        let every = (all.0.get(key), all.1.get(key));
        let (is, value) = match (new.0.get(key), new.1.get(key), every) {
            (Some(is), Some(value), _) => (is, value),
            _ if !is_commented(table, key) => {
                table.remove(key);
                continue;
            }
            // Only what is commented in it stays, not all it could hold.
            (_, _, (Some(_), Some(Value::Table(_)))) if !ATOMIC.contains(&key.as_str()) => {
                (&empty, &none)
            }
            (_, _, (Some(is), Some(value))) => (is, value),
            _ => {
                keep_comments(table, key, lost);
                table.remove(key);
                continue;
            }
        };
        if was == value {
            continue;
        }
        let Some(there) = table.get_mut(key) else {
            continue;
        };
        if let (Value::Table(was), Value::Table(value)) = (was, value)
            && let (Some(there), Some(is)) = (there.as_table_like_mut(), is.as_table_like())
        {
            let every = every
                .0
                .and_then(Item::as_table_like)
                .zip(every.1.and_then(Value::as_table))
                .unwrap_or((&nothing.0, &nothing.1));
            change(there, was, (is, value), every, lost);
        } else if let (Value::Array(was), Value::Array(value)) = (was, value)
            && let (Item::ArrayOfTables(there), Item::ArrayOfTables(is)) = (&mut *there, is)
        {
            change_each(there, was, (is, value), lost);
        } else if let (Item::Value(there), Item::Value(is)) = (&mut *there, is) {
            let mut is = is.clone();
            *is.decor_mut() = there.decor().clone();
            *there = is;
        } else {
            keep_comments(table, key, lost);
            table.remove(key);
            table.insert(key, fresh(is));
        }
    }
    for (key, is) in new.0.iter() {
        if !old.contains_key(key) {
            table.insert(key, fresh(is));
        }
    }
}

/// The tables of a list, each followed by its place.
fn change_each(
    there: &mut ArrayOfTables,
    was: &[Value],
    new: (&ArrayOfTables, &[Value]),
    lost: &mut String,
) {
    let nothing = (toml_edit::Table::new(), Table::new());
    let (is, value) = new;
    for (i, is) in is.iter().enumerate() {
        let was = was.get(i).and_then(Value::as_table);
        match (
            there.get_mut(i),
            was,
            value.get(i).and_then(Value::as_table),
        ) {
            (Some(there), Some(was), Some(value)) => {
                let nothing = (&nothing.0 as &dyn TableLike, &nothing.1);
                change(there, was, (is, value), nothing, lost);
            }
            _ => {
                let mut item = Item::Table(is.clone());
                placed(&mut item, None);
                if let Item::Table(table) = item {
                    there.push(table);
                }
            }
        }
    }
    while there.len() > is.len() {
        there.remove(there.len() - 1);
    }
}

/// An item to put where nothing is.
fn fresh(item: &Item) -> Item {
    let mut item = item.clone();
    placed(&mut item, None);
    item
}

/// Gives a table, and those in it, their place in the file: after what is
/// around them when there is none.
fn placed(item: &mut Item, place: Option<isize>) {
    let one = |table: &mut toml_edit::Table| {
        table.set_position(place);
        table.decor_mut().clear();
        for (_, item) in table.iter_mut() {
            placed(item, place);
        }
    };
    match item {
        Item::Table(table) => one(table),
        Item::ArrayOfTables(tables) => tables.iter_mut().for_each(one),
        Item::None | Item::Value(_) => {}
    }
}

/// The comments above `key`.
fn above<'a>(table: &'a dyn TableLike, key: &str) -> &'a str {
    let decor = match table.get(key) {
        Some(Item::Table(table)) if !table.is_dotted() => Some(table.decor()),
        Some(Item::ArrayOfTables(tables)) => tables.get(0).map(toml_edit::Table::decor),
        _ => table.key(key).map(toml_edit::Key::leaf_decor),
    };
    let prefix = decor.and_then(toml_edit::Decor::prefix);
    prefix.and_then(|p| p.as_str()).unwrap_or_default()
}

/// Whether `key`, or what it holds, has a comment of the person.
fn is_commented(table: &dyn TableLike, key: &str) -> bool {
    let after = |decor: &toml_edit::Decor| {
        let suffix = decor.suffix().and_then(|s| s.as_str());
        suffix.is_some_and(|s| s.contains('#'))
    };
    above(table, key).contains('#')
        || match table.get(key) {
            Some(Item::Value(value)) => after(value.decor()),
            Some(Item::Table(inner)) => {
                after(inner.decor()) || inner.iter().any(|(key, _)| is_commented(inner, key))
            }
            _ => false,
        }
}

/// Keeps for the end of the file the comments of what goes away.
fn keep_comments(table: &dyn TableLike, key: &str, lost: &mut String) {
    let comments = above(table, key).lines().map(str::trim);
    for line in comments.filter(|line| line.starts_with('#')) {
        lost.push_str(line);
        lost.push('\n');
    }
    if let Some(inner) = table.get(key).and_then(Item::as_table) {
        for (key, _) in inner.iter() {
            keep_comments(inner, key, lost);
        }
    }
}
