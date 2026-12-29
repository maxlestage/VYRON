//! What the commands of extensions find wrong, shown where it is: underlined
//! in the text and listed among the problems, beside what the language servers
//! say.
//!
//! What a command says of a document takes the place of what it said of it the
//! time before. It goes when the document is closed, when another project is
//! opened, and with the extension.

use crate::workbench::Workbench;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_extensions::sandbox::inside;
use vyron_extensions::{Kind, Problem};
use vyron_lsp::Value;
use vyron_lsp::proto::{Diagnostic, Finder, Position, Range, Severity};
use vyron_panels::extensions::Running;

impl Workbench {
    /// Says what a command run outside a workflow found wrong: the first of
    /// it, and how many there are.
    pub(super) fn say_found(&mut self, name: &str, problems: &[Problem]) {
        let Some(first) = problems.first() else {
            return;
        };
        let first = match first.path.as_str() {
            "" => format!("{} (l. {})", first.what, first.line),
            path => format!("{path}:{} {}", first.line, first.what),
        };
        let text = match problems.len() {
            1 => format!("{name} · {first}"),
            all => fill(self.strings().ext_found, &[&name, &all, &first]),
        };
        self.say(Level::Warn, text);
    }

    /// Shows what a command found in the files it is about, unless the
    /// document it was given changed since: its lines are no longer those.
    pub(super) fn show_found(&mut self, running: &Running, problems: &[Problem]) {
        if running.root != self.root_open() {
            return;
        }
        let mut given = None;
        if let Some((id, version, _)) = &running.target {
            let Some(doc) = self.docs.iter().find(|d| d.id == *id) else {
                return;
            };
            if doc.buffer.version() != *version {
                return;
            }
            given.clone_from(&doc.path);
        }
        let mut found: HashMap<PathBuf, Vec<Diagnostic>> = HashMap::new();
        for problem in problems {
            let named = match problem.path.as_str() {
                "" => given.clone(),
                path => (running.root.as_deref()).and_then(|root| inside(root, path)),
            };
            if let Some(file) = named {
                let at = self.place_of(&file, problem);
                found.entry(file).or_default().push(Diagnostic {
                    range: at,
                    severity: match problem.kind {
                        Kind::Error => Severity::Error,
                        Kind::Warning => Severity::Warning,
                        Kind::Info => Severity::Info,
                    },
                    message: problem.what.clone(),
                    source: Some(running.name.clone()),
                    code: None,
                    raw: Value::Null,
                    by: None,
                });
            }
        }
        let finder = Finder {
            extension: running.id.clone(),
            command: running.command.clone(),
            given,
        };
        self.language.lsp.found_by(finder, found);
    }

    /// Where a problem of a file is: the characters it is about, or the text of
    /// its line, without the blanks around it when the file is open.
    fn place_of(&self, file: &Path, problem: &Problem) -> Range {
        let line = problem.line.saturating_sub(1);
        // The characters before the place, and before its end.
        let before = problem.from.saturating_sub(1);
        let until = problem.to.checked_sub(1).filter(|_| problem.from > 0);
        let whole = |line| Range {
            start: Position {
                line,
                character: before,
            },
            end: Position {
                line,
                character: until.unwrap_or(u32::MAX as usize),
            },
        };
        let Some(doc) = self.docs.iter().find(|d| d.is_file(file)) else {
            return whole(line);
        };
        let rope = doc.buffer.rope();
        let line = line.min(rope.len_lines().saturating_sub(1));
        let text = rope.line(line);
        let units = |text: &str| text.encode_utf16().count();
        let count = text.trim_end_matches(['\r', '\n']).chars().count();
        // A place after the end of the line is not one: all of it is shown.
        if problem.from > 0 && before < count {
            let at = |chars: usize| text.chars().take(chars).map(char::len_utf16).sum();
            return Range {
                start: Position {
                    line,
                    character: at(before),
                },
                end: Position {
                    line,
                    character: at(until.unwrap_or(count).min(count)),
                },
            };
        }
        let (start, end) = (text.trim_start(), text.trim_end());
        if start.is_empty() {
            return whole(line);
        }
        Range {
            start: Position {
                line,
                character: units(&text) - units(start),
            },
            end: Position {
                line,
                character: units(end),
            },
        }
    }

    /// Takes back what was found in documents that are closed. At each frame.
    pub(super) fn found_poll(&mut self) {
        if self.language.lsp.finders.is_empty() {
            return;
        }
        let open: HashSet<&Path> = self.docs.iter().filter_map(|d| d.path.as_deref()).collect();
        (self.language.lsp).forget_found(|finder| {
            (finder.given.as_deref()).is_some_and(|given| !open.contains(given))
        });
    }

    /// Takes back all that an extension found, or that all of them did.
    pub(super) fn forget_found_by(&mut self, extension: Option<&str>) {
        (self.language.lsp)
            .forget_found(|finder| extension.is_none_or(|id| finder.extension == id));
    }
}
