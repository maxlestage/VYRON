//! What an extension shows beside the code: it says what is in its panel, and
//! VYRON draws it, in the colours, the size and the language of the person.
//!
//! Needs the permission `panel`, `panel = "…"` in `extension.toml`, the command
//! that describes it, and `extension_for!("1.4", run)`.
//!
//! ```ignore
//! let what = vyron_extension::field("what").unwrap_or_default();
//! Panel::titled("Shopping")
//!     .field("what", "To buy", Some(""), Some("add"))
//!     .button("Add", "add", "")
//!     .row(Row::new("Milk").runs("done", "milk"))
//!     .show()
//! ```

// All of it is `inline`, as what keeps something is.

use super::{host, json::write_string};

/// Why nothing could be shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelError {
    /// The extension has no permission `panel`.
    Refused,
    /// The panel is larger than 512 KiB.
    TooBig,
}

/// How a text is said.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    /// In small, less seen.
    Quiet,
    /// Something went well.
    Good,
    /// Something to look at.
    Warning,
}

/// A panel being described, from top to bottom: 1,000 items at most.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Panel {
    json: String,
    empty: bool,
}

/// A row of a list: what it says, and what a click on it does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    json: String,
}

/// Adds a text of an item.
#[inline]
fn add(json: &mut String, key: &str, value: &str) {
    if !json.is_empty() {
        json.push(',');
    }
    write_string(json, key);
    json.push(':');
    write_string(json, value);
}

impl Row {
    /// A row that says this.
    #[inline]
    pub fn new(label: &str) -> Row {
        let mut json = String::new();
        add(&mut json, "row", label);
        Row { json }
    }

    /// Says this beside it, in small.
    #[inline]
    pub fn detail(mut self, detail: &str) -> Row {
        add(&mut self.json, "detail", detail);
        self
    }

    /// Runs a command of the extension on a click, which [`pressed`] tells
    /// `with`.
    #[inline]
    pub fn runs(mut self, command: &str, with: &str) -> Row {
        add(&mut self.json, "runs", command);
        add(&mut self.json, "with", with);
        self
    }

    /// Opens a file of the project on a click, at this line, from 1.
    #[inline]
    pub fn opens(mut self, path: &str, line: usize) -> Row {
        add(&mut self.json, "opens", path);
        self.json.push_str(",\"line\":");
        self.json.push_str(&line.to_string());
        self
    }
}

impl Panel {
    /// A panel with nothing in it yet.
    #[inline]
    pub fn titled(title: &str) -> Panel {
        let mut json = String::from("{\"title\":");
        write_string(&mut json, title);
        json.push_str(",\"items\":[");
        Panel { json, empty: true }
    }

    #[inline]
    fn item(mut self, item: &str) -> Panel {
        if !self.empty {
            self.json.push(',');
        }
        self.empty = false;
        self.json.push('{');
        self.json.push_str(item);
        self.json.push('}');
        self
    }

    #[inline]
    fn of(self, fields: &[(&str, &str)]) -> Panel {
        let mut json = String::new();
        for (key, value) in fields {
            add(&mut json, key, value);
        }
        self.item(&json)
    }

    /// A text.
    #[inline]
    pub fn text(self, text: &str) -> Panel {
        self.of(&[("text", text)])
    }

    /// A text said another way than the others.
    #[inline]
    pub fn said(self, tone: Tone, text: &str) -> Panel {
        let tone = match tone {
            Tone::Quiet => "quiet",
            Tone::Good => "good",
            Tone::Warning => "warning",
        };
        self.of(&[("text", text), ("tone", tone)])
    }

    /// The title of what follows.
    #[inline]
    pub fn heading(self, text: &str) -> Panel {
        self.of(&[("heading", text)])
    }

    /// A line that sets apart what is above and below.
    #[inline]
    pub fn line(self) -> Panel {
        self.item("\"line\":true")
    }

    /// A button that runs a command of the extension, which [`pressed`] tells
    /// `with`.
    #[inline]
    pub fn button(self, label: &str, command: &str, with: &str) -> Panel {
        self.of(&[("button", label), ("runs", command), ("with", with)])
    }

    /// A row of a list.
    #[inline]
    pub fn row(self, row: Row) -> Panel {
        self.item(&row.json)
    }

    /// A field to type in, that [`field()`] reads by its name. Without a value,
    /// what is typed in it stays; Enter in it runs `command`, if there is one.
    #[inline]
    pub fn field(
        self,
        name: &str,
        label: &str,
        value: Option<&str>,
        command: Option<&str>,
    ) -> Panel {
        let mut json = String::new();
        add(&mut json, "field", name);
        add(&mut json, "label", label);
        if let Some(value) = value {
            add(&mut json, "value", value);
        }
        if let Some(command) = command {
            add(&mut json, "runs", command);
        }
        self.item(&json)
    }

    /// A box to tick: [`field()`] reads `true` or `false`. Without `on`, it stays
    /// as the person left it.
    #[inline]
    pub fn check(self, name: &str, label: &str, on: Option<bool>) -> Panel {
        let mut json = String::new();
        add(&mut json, "check", name);
        add(&mut json, "label", label);
        json.push_str(match on {
            Some(true) => ",\"on\":true",
            Some(false) => ",\"on\":false",
            None => "",
        });
        self.item(&json)
    }

    /// A choice of one among several, that [`field()`] reads by its name. Without
    /// a value, it stays as the person made it.
    #[inline]
    pub fn choice(self, name: &str, label: &str, of: &[&str], value: Option<&str>) -> Panel {
        let mut json = String::new();
        add(&mut json, "choice", name);
        add(&mut json, "label", label);
        if let Some(value) = value {
            add(&mut json, "value", value);
        }
        json.push_str(",\"of\":[");
        for (i, text) in of.iter().enumerate() {
            if i > 0 {
                json.push(',');
            }
            write_string(&mut json, text);
        }
        json.push(']');
        self.item(&json)
    }

    /// The panel, in JSON, as VYRON reads it.
    #[inline]
    pub fn to_json(&self) -> String {
        format!("{}]}}", self.json)
    }

    /// Shows it, in place of what the panel showed, once the command has
    /// answered: one that fails changes nothing of it.
    #[inline]
    pub fn show(&self) -> Result<(), PanelError> {
        show_json(&self.to_json())
    }
}

/// Shows a panel written in JSON.
#[inline]
pub fn show_json(json: &str) -> Result<(), PanelError> {
    match host::panel_show(json) {
        0 => Ok(()),
        -3 => Err(PanelError::TooBig),
        _ => Err(PanelError::Refused),
    }
}

/// What the field of this name holds, when the command was run from the
/// panel.
#[inline]
pub fn field(name: &str) -> Option<String> {
    host::panel_field(name)
}

/// What was clicked in the panel, as it said it; none when the command was
/// not run from it.
#[inline]
pub fn pressed() -> Option<String> {
    host::panel_pressed()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panel_is_written_in_json() {
        let panel = Panel::titled("Shopping \"list\"")
            .text("Two")
            .said(Tone::Warning, "Late")
            .line()
            .button("Add", "add", "")
            .row(Row::new("Till").detail("3 uses").opens("src/till.py", 12))
            .row(Row::new("Milk").runs("done", "milk"))
            .field("what", "To buy", Some("tea"), Some("add"))
            .field("who", "For", None, None)
            .check("left", "What is left", Some(true))
            .choice("shop", "Shop", &["Here", "There"], Some("There"));
        assert_eq!(
            panel.to_json(),
            "{\"title\":\"Shopping \\\"list\\\"\",\"items\":[\
             {\"text\":\"Two\"},{\"text\":\"Late\",\"tone\":\"warning\"},{\"line\":true},\
             {\"button\":\"Add\",\"runs\":\"add\",\"with\":\"\"},\
             {\"row\":\"Till\",\"detail\":\"3 uses\",\"opens\":\"src/till.py\",\"line\":12},\
             {\"row\":\"Milk\",\"runs\":\"done\",\"with\":\"milk\"},\
             {\"field\":\"what\",\"label\":\"To buy\",\"value\":\"tea\",\"runs\":\"add\"},\
             {\"field\":\"who\",\"label\":\"For\"},\
             {\"check\":\"left\",\"label\":\"What is left\",\"on\":true},\
             {\"choice\":\"shop\",\"label\":\"Shop\",\"value\":\"There\",\"of\":[\"Here\",\"There\"]}]}"
        );
        assert_eq!(
            Panel::titled("a").to_json(),
            "{\"title\":\"a\",\"items\":[]}"
        );
    }
}
