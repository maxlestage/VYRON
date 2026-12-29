//! The steps of a command the person made: what VYRON does one after the
//! other when it is chosen. Each is one line of text in the settings.

use crate::command::CommandId;
use crate::shortcut::Shortcut;
use std::fmt;

/// The most steps a command of the person has.
pub const MOST: usize = 500;

/// One step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// A command of VYRON, by its name: `file.save`.
    Command(CommandId),
    /// Keys pressed in the editor: `keys: Shift+End`.
    Keys(Shortcut),
    /// A text written at the carets: `text: Nora`.
    Text(String),
    /// A task of the project, by its title: `task: cargo: test`.
    Task(String),
    /// A command of an extension: `extension: nora.lists/sort`.
    Extension {
        /// The extension.
        id: String,
        /// Its command.
        command: String,
    },
    /// What this VYRON does not know, as it is written: a newer one may.
    Unknown(String),
}

impl Step {
    /// The step a line of the settings says.
    pub fn read(line: &str) -> Step {
        let unknown = || Step::Unknown(line.to_owned());
        let Some((kind, rest)) = line.split_once(':') else {
            return line
                .trim()
                .parse()
                .map_or_else(|_| unknown(), Step::Command);
        };
        // What is written is written, spaces too: only the one that follows
        // the kind is not part of it.
        let text = rest.strip_prefix(' ').unwrap_or(rest);
        let rest = rest.trim();
        match kind.trim() {
            "keys" => rest.parse().map_or_else(|_| unknown(), Step::Keys),
            "text" if !text.is_empty() => Step::Text(text.to_owned()),
            "task" if !rest.is_empty() => Step::Task(rest.to_owned()),
            "extension" => match rest.split_once('/') {
                Some((id, command)) if !id.is_empty() && !command.is_empty() => Step::Extension {
                    id: id.to_owned(),
                    command: command.to_owned(),
                },
                _ => unknown(),
            },
            _ => unknown(),
        }
    }
}

impl fmt::Display for Step {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Step::Command(command) => f.write_str(command.id()),
            Step::Keys(keys) => write!(f, "keys: {keys}"),
            Step::Text(text) => write!(f, "text: {text}"),
            Step::Task(title) => write!(f, "task: {title}"),
            Step::Extension { id, command } => write!(f, "extension: {id}/{command}"),
            Step::Unknown(line) => f.write_str(line),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_written_is_read_back() {
        for line in [
            "file.save",
            "keys: Shift+End",
            "text: Nora: « bonjour »",
            "text:   two spaces first, one last ",
            "text: a line\nand another\n",
            "task: cargo: test (services/api)",
            "extension: nora.lists/sort",
            "voice: louder",
            "keys: Mod+Banana",
            "",
        ] {
            assert_eq!(Step::read(line).to_string(), line);
        }
        for command in CommandId::ALL {
            assert_eq!(Step::read(command.id()), Step::Command(command));
        }
    }

    #[test]
    fn what_is_not_known_is_kept_and_said_so() {
        let unknown = |line: &str| matches!(Step::read(line), Step::Unknown(_));
        assert!(unknown("no.such"));
        assert!(unknown("text: "));
        assert!(unknown("task:"));
        assert!(unknown("extension: nora.lists"));
        assert!(unknown("keys: Mod"));
        assert_eq!(Step::read("text:x"), Step::Text("x".into()));
        assert_eq!(Step::read(" file.save "), Step::Command(CommandId::Save));
    }
}
