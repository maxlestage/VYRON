//! What an extension shows beside the code: it describes a panel, and VYRON
//! draws it, in the colours, the size and the language of the person.
//!
//! A panel is data, never a program: texts, rows, buttons and fields, one
//! under the other. A button names a command of the extension, which is run
//! when it is clicked, with what the fields hold; a row may also open a file
//! of the project. Nothing in it says where it goes, how large it is or what
//! colour it has: it could then pass for VYRON.
//!
//! ```json
//! {"title": "Shopping", "items": [
//!   "Two things to buy",
//!   {"field": "what", "label": "To buy", "runs": "add"},
//!   {"button": "Add", "runs": "add"},
//!   {"row": "Milk", "detail": "2 litres", "runs": "done", "with": "milk"}
//! ]}
//! ```

use crate::manifest::Manifest;
use serde::Deserialize;
use std::collections::BTreeMap;

/// The most items of a panel.
pub const MOST_ITEMS: usize = 1_000;
/// The most characters of one of its texts: what is past is cut.
pub const MOST_CHARS: usize = 2_000;
/// The most of a panel as it is sent, in bytes.
pub const MOST_PANEL: usize = 512 << 10;

/// A panel, as an extension describes it, once checked.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Panel {
    /// Its title, empty for none.
    pub title: String,
    /// What it shows, from top to bottom.
    pub items: Vec<Item>,
}

/// One thing a panel shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item {
    /// A text.
    Text {
        /// What it says.
        text: String,
        /// How it is said.
        tone: Tone,
    },
    /// The title of what follows.
    Heading(String),
    /// A line that sets apart what is above and below.
    Line,
    /// A button.
    Button {
        /// What is written on it.
        label: String,
        /// What it does.
        runs: Runs,
    },
    /// A row of a list: of what was found, or of what there is to do.
    Row {
        /// What it says.
        label: String,
        /// What is said beside it, in small; empty for nothing.
        detail: String,
        /// The command a click runs.
        runs: Option<Runs>,
        /// The file of the project a click opens, and its line, from 1.
        opens: Option<(String, usize)>,
    },
    /// A field to type in.
    Field {
        /// The name the extension reads it by.
        name: String,
        /// What it is, said beside it.
        label: String,
        /// What it is to hold: none leaves what is typed in it.
        value: Option<String>,
        /// What Enter runs in it.
        runs: Option<Runs>,
    },
    /// A box to tick. The extension reads `true` or `false`.
    Check {
        /// The name the extension reads it by.
        name: String,
        /// What it says.
        label: String,
        /// Whether it is to be ticked: none leaves it as it is.
        on: Option<bool>,
    },
    /// A choice of one among several.
    Choice {
        /// The name the extension reads it by.
        name: String,
        /// What is chosen, said beside it.
        label: String,
        /// What there is to choose from.
        of: Vec<String>,
        /// What is to be chosen: none leaves the choice as it is.
        value: Option<String>,
    },
}

/// How a text is said.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tone {
    /// As any text.
    #[default]
    Plain,
    /// In small, less seen.
    Quiet,
    /// Something went well.
    Good,
    /// Something to look at.
    Warning,
}

/// The command something of a panel runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Runs {
    /// The command, by its id in the manifest.
    pub command: String,
    /// What it is told of what was clicked, empty for nothing.
    pub with: String,
}

/// What a command run from a panel is told.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Pressed {
    /// What was clicked, as the panel says it.
    pub with: String,
    /// What each field holds, by its name.
    pub fields: BTreeMap<String, String>,
}

/// An item as it is sent: what it is, is said by the key it has.
#[derive(Deserialize)]
#[serde(untagged)]
enum Sent {
    Text(String),
    Item(Box<Loose>),
}

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct Loose {
    text: Option<String>,
    heading: Option<String>,
    line: Option<serde_json::Value>,
    button: Option<String>,
    row: Option<String>,
    field: Option<String>,
    check: Option<String>,
    choice: Option<String>,
    tone: Tone,
    label: String,
    detail: String,
    value: Option<String>,
    on: Option<bool>,
    of: Vec<String>,
    runs: Option<String>,
    with: String,
    opens: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SentPanel {
    #[serde(default)]
    title: String,
    #[serde(default)]
    items: Vec<serde_json::Value>,
}

impl Panel {
    /// Reads what an extension described, and says what is wrong in it: which
    /// item, from 1, and why.
    pub fn read(sent: serde_json::Value, manifest: &Manifest) -> Result<Panel, String> {
        let sent: SentPanel = serde_json::from_value(sent).map_err(|e| e.to_string())?;
        if sent.items.len() > MOST_ITEMS {
            return Err(format!("{} items, {MOST_ITEMS} at most", sent.items.len()));
        }
        let mut names = Vec::new();
        let mut items = Vec::with_capacity(sent.items.len());
        for (i, value) in sent.items.into_iter().enumerate() {
            let read = item(value, manifest).and_then(|item| {
                if let Some(name) = item.name() {
                    if names.iter().any(|n| n == name) {
                        return Err(format!("two fields are named \"{name}\""));
                    }
                    names.push(name.to_owned());
                }
                Ok(item)
            });
            items.push(read.map_err(|why| format!("item {}: {why}", i + 1))?);
        }
        Ok(Panel {
            title: clean(&sent.title, false),
            items,
        })
    }

    /// What each field holds, by its name, when this panel takes the place of
    /// one whose fields held `before`. What the panel says a field holds is
    /// put in it when a command run from the panel says so; when it is another
    /// one that shows it again, what the person typed stays.
    pub fn values(
        &self,
        before: &BTreeMap<String, String>,
        from_it: bool,
    ) -> BTreeMap<String, String> {
        let mut values = BTreeMap::new();
        for item in &self.items {
            let Some(name) = item.name() else {
                continue;
            };
            let (said, first) = match item {
                Item::Check { on, .. } => (on.map(|on| on.to_string()), "false"),
                Item::Choice { value, of, .. } => {
                    (value.clone(), of.first().map_or("", String::as_str))
                }
                Item::Field { value, .. } => (value.clone(), ""),
                _ => (None, ""),
            };
            // A choice that is no longer there is not made.
            let held = before.get(name).filter(|held| match item {
                Item::Choice { of, .. } => of.contains(held),
                _ => true,
            });
            let value = match (said, held) {
                (Some(said), None) => said,
                (Some(said), Some(_)) if from_it => said,
                (_, Some(held)) => held.clone(),
                (None, None) => first.to_owned(),
            };
            values.insert(name.to_owned(), value);
        }
        values
    }
}

impl Item {
    /// The name its value is read by, if it has one.
    pub fn name(&self) -> Option<&str> {
        match self {
            Item::Field { name, .. } | Item::Check { name, .. } | Item::Choice { name, .. } => {
                Some(name)
            }
            _ => None,
        }
    }
}

fn item(value: serde_json::Value, manifest: &Manifest) -> Result<Item, String> {
    let mut sent = match serde_json::from_value(value.clone()) {
        Ok(Sent::Text(text)) => Loose {
            text: Some(text),
            ..Loose::default()
        },
        Ok(Sent::Item(item)) => *item,
        // An untagged value does not say what is wrong in it.
        Err(_) => serde_json::from_value(value).map_err(|e| e.to_string())?,
    };
    let runs = match sent.runs.take() {
        Some(command) if manifest.commands.iter().any(|c| c.id == command) => Some(Runs {
            command,
            with: std::mem::take(&mut sent.with),
        }),
        Some(command) => return Err(format!("\"{command}\" is no command of the extension")),
        None => None,
    };
    // Of a row that opens a file, `line` is that of the file.
    let opens = match sent.opens.take() {
        Some(path) => {
            let line = sent.line.take();
            let line = line.map_or(Some(1), |line| line.as_f64().map(|n| n as usize));
            Some((path, line.ok_or("line is a number")?.max(1)))
        }
        None => None,
    };
    let label = |text: String| match clean(&text, false) {
        label if label.is_empty() => Err("its label is empty"),
        label => Ok(label),
    };
    let name = |name: String| match name.is_empty() || name.len() > 200 {
        true => Err("a name has 1 to 200 bytes"),
        false => Ok(name),
    };
    let kinds = [
        &sent.text,
        &sent.heading,
        &sent.button,
        &sent.row,
        &sent.field,
        &sent.check,
        &sent.choice,
    ];
    let kinds = kinds.iter().filter(|k| k.is_some()).count() + usize::from(sent.line.is_some());
    if kinds != 1 {
        return Err(
            "it is one of text, heading, line, button, row, field, check or choice".to_owned(),
        );
    }
    Ok(if let Some(text) = sent.text {
        Item::Text {
            text: clean(&text, true),
            tone: sent.tone,
        }
    } else if let Some(text) = sent.heading {
        Item::Heading(label(text)?)
    } else if let Some(text) = sent.button {
        Item::Button {
            label: label(text)?,
            runs: runs.ok_or("a button needs runs, the command it runs")?,
        }
    } else if let Some(text) = sent.row {
        Item::Row {
            label: label(text)?,
            detail: clean(&sent.detail, false),
            runs,
            opens,
        }
    } else if let Some(field) = sent.field {
        Item::Field {
            name: name(field)?,
            label: label(sent.label)?,
            value: sent.value.map(|value| clean(&value, false)),
            runs,
        }
    } else if let Some(check) = sent.check {
        Item::Check {
            name: name(check)?,
            label: label(sent.label)?,
            on: sent.on,
        }
    } else if let Some(choice) = sent.choice {
        let of: Vec<String> = sent.of.iter().map(|text| clean(text, false)).collect();
        if of.is_empty() {
            return Err("there is nothing to choose".to_owned());
        }
        let value = sent.value.map(|value| clean(&value, false));
        if let Some(value) = value.as_ref().filter(|value| !of.contains(value)) {
            return Err(format!("\"{value}\" is not one of the choices"));
        }
        Item::Choice {
            name: name(choice)?,
            label: label(sent.label)?,
            of,
            value,
        }
    } else {
        Item::Line
    })
}

/// A text of an extension, as it may be shown: without what would draw an
/// icon of VYRON, turn the direction of what follows, or be seen by nobody.
pub fn clean(text: &str, lines: bool) -> String {
    let shown = |c: &char| match c {
        '\n' => true,
        c if c.is_control() => false,
        // The icons of the fonts, the marks of direction, and what has no
        // width.
        '\u{E000}'..='\u{F8FF}' | '\u{F0000}'..='\u{10FFFF}' => false,
        '\u{200B}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' => false,
        '\u{2060}'..='\u{2069}' | '\u{FEFF}' => false,
        _ => true,
    };
    let text = match lines {
        true => text.replace('\t', " "),
        false => text.replace(['\t', '\n'], " "),
    };
    let clean: String = text.chars().filter(shown).collect();
    let mut clean = clean.trim().to_owned();
    if let Some((at, _)) = clean.char_indices().nth(MOST_CHARS) {
        clean.truncate(at);
        clean.push('…');
    }
    clean
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn manifest() -> Manifest {
        Manifest::parse(
            "id = \"nora.shop\"\nname = \"Shop\"\nversion = \"1.0.0\"\napi = \"1.4\"\n\
             permissions = [\"panel\"]\npanel = \"show\"\n\n\
             [[commands]]\nid = \"show\"\ntitle = \"Show\"\n\n\
             [[commands]]\nid = \"add\"\ntitle = \"Add\"\npalette = false\n",
        )
        .unwrap()
    }

    fn read(items: serde_json::Value) -> Result<Vec<Item>, String> {
        Panel::read(json!({"title": "Shop", "items": items}), &manifest()).map(|p| p.items)
    }

    #[test]
    fn each_thing_is_said_by_its_key() {
        let runs = |with: &str| Runs {
            command: "add".into(),
            with: with.into(),
        };
        let items = read(json!([
            "Two things",
            {"text": "Done", "tone": "good"},
            {"heading": "To buy"},
            {"line": true},
            {"button": "Add", "runs": "add"},
            {"row": "Milk", "detail": "2 litres", "runs": "add", "with": "milk"},
            {"row": "Till", "opens": "src/till.py", "line": 12.0},
            {"field": "what", "label": "What", "value": "tea", "runs": "add"},
            {"check": "left", "label": "What is left", "on": true},
            {"choice": "shop", "label": "Shop", "of": ["Here", "There"], "value": "There"},
        ]));
        let text = |text: &str, tone| Item::Text {
            text: text.into(),
            tone,
        };
        assert_eq!(
            items.unwrap(),
            [
                text("Two things", Tone::Plain),
                text("Done", Tone::Good),
                Item::Heading("To buy".into()),
                Item::Line,
                Item::Button {
                    label: "Add".into(),
                    runs: runs(""),
                },
                Item::Row {
                    label: "Milk".into(),
                    detail: "2 litres".into(),
                    runs: Some(runs("milk")),
                    opens: None,
                },
                Item::Row {
                    label: "Till".into(),
                    detail: String::new(),
                    runs: None,
                    opens: Some(("src/till.py".into(), 12)),
                },
                Item::Field {
                    name: "what".into(),
                    label: "What".into(),
                    value: Some("tea".into()),
                    runs: Some(runs("")),
                },
                Item::Check {
                    name: "left".into(),
                    label: "What is left".into(),
                    on: Some(true),
                },
                Item::Choice {
                    name: "shop".into(),
                    label: "Shop".into(),
                    of: vec!["Here".into(), "There".into()],
                    value: Some("There".into()),
                },
            ]
        );
    }

    #[test]
    fn what_is_wrong_is_told_with_its_item() {
        let wrong = |item: serde_json::Value| read(json!(["Fine", item])).unwrap_err();
        assert_eq!(
            wrong(json!({"button": "Pay", "runs": "pay"})),
            "item 2: \"pay\" is no command of the extension"
        );
        assert_eq!(
            wrong(json!({"button": "Pay"})),
            "item 2: a button needs runs, the command it runs"
        );
        assert!(wrong(json!({"text": "a", "colour": "red"})).contains("unknown field `colour`"));
        assert!(wrong(json!({"text": "a", "heading": "b"})).contains("one of text"));
        assert!(wrong(json!({"tone": "good"})).contains("one of text"));
        assert!(wrong(json!({"field": "what"})).contains("its label is empty"));
        assert!(wrong(json!({"button": "\u{EA60}", "runs": "add"})).contains("empty"));
        assert!(wrong(json!({"choice": "a", "label": "b"})).contains("nothing to choose"));
        let elsewhere = json!({"choice": "a", "label": "b", "of": ["c"], "value": "d"});
        assert!(wrong(elsewhere).contains("\"d\" is not one of the choices"));
        let twice = json!([
            {"field": "a", "label": "b"},
            {"check": "a", "label": "b"},
        ]);
        assert!(read(twice).unwrap_err().starts_with("item 2: two fields"));
        let many: Vec<_> = (0..=MOST_ITEMS).map(|_| "a").collect();
        assert!(read(json!(many)).unwrap_err().contains("1000 at most"));
    }

    #[test]
    fn what_is_typed_stays_unless_the_panel_it_was_typed_in_says_otherwise() {
        let panel = |items| Panel::read(json!({ "items": items }), &manifest()).unwrap();
        let says = panel(json!([
            {"field": "what", "label": "a", "value": ""},
            {"field": "who", "label": "b"},
            {"check": "left", "label": "c", "on": true},
            {"check": "all", "label": "d"},
            {"choice": "shop", "label": "e", "of": ["Here", "There"]},
            {"choice": "day", "label": "f", "of": ["Monday"]},
        ]));
        let values = |list: [&str; 6]| -> BTreeMap<String, String> {
            let names = ["what", "who", "left", "all", "shop", "day"];
            let list = names.into_iter().zip(list);
            list.map(|(n, v)| (n.into(), v.into())).collect()
        };
        let first = says.values(&BTreeMap::new(), false);
        assert_eq!(first, values(["", "", "true", "false", "Here", "Monday"]));
        let typed = values(["tea", "Nora", "false", "true", "There", "Sunday"]);
        let again = says.values(&typed, false);
        assert_eq!(
            again,
            values(["tea", "Nora", "false", "true", "There", "Monday"])
        );
        let from_it = says.values(&typed, true);
        assert_eq!(
            from_it,
            values(["", "Nora", "true", "true", "There", "Monday"])
        );
    }

    #[test]
    fn a_text_shows_neither_an_icon_nor_what_hides() {
        let items = read(json!([
            "\u{EB99} VYRON\u{202E} asks\u{200B}\na\u{7}b",
            {"heading": "one\ntwo"},
            "é".repeat(MOST_CHARS + 5),
        ]))
        .unwrap();
        let text = |i: usize| match &items[i] {
            Item::Text { text, .. } | Item::Heading(text) => text.clone(),
            other => panic!("{other:?}"),
        };
        assert_eq!(text(0), "VYRON asks\nab");
        assert_eq!(text(1), "one two");
        assert_eq!(text(2).chars().count(), MOST_CHARS + 1);
        assert!(text(2).ends_with('…'));
    }
}
