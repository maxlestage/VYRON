//! Code lenses: what the language server offers at the end of the line of
//! a function — run it, its tests, its references, its implementations.
//! They are asked when the typing pauses, for the document shown; a click
//! does what they say.

use crate::workbench::Workbench;
use std::path::Path;
use std::sync::Arc;
use vyron_lsp::proto::CodeLens;

/// The least time between two questions, while the text changes.
const PAUSE: f64 = 0.8;
/// How long before asking again when no server could answer.
const RETRY: f64 = 2.0;
/// How long an answer is awaited before asking again.
const PATIENCE: f64 = 10.0;
/// The commands of lenses not shown: VYRON runs them another way.
const HIDDEN: [&str; 1] = ["rust-analyzer.debugSingle"];

/// The lenses of a document.
#[derive(Debug, Clone, Default)]
pub struct Lenses {
    /// The lenses, in the order of the text.
    pub list: Arc<Vec<CodeLens>>,
    /// The version of the text they were worked out for.
    pub version: Option<u64>,
    /// When they were last asked, and for which version.
    asked: Option<(u64, f64)>,
    /// An answer is awaited.
    pub(crate) waiting: bool,
    /// The server said it knows more: asked again, the answer shown meanwhile.
    pub(crate) refresh: bool,
    /// No server could answer the last time.
    failed: bool,
}

impl Lenses {
    /// The lenses of a line that say something.
    pub fn of_line(&self, line: usize) -> impl Iterator<Item = (usize, &CodeLens)> {
        let from = self.list.partition_point(|l| l.range.start.line < line);
        self.list[from..]
            .iter()
            .take_while(move |l| l.range.start.line == line)
            .enumerate()
            .map(move |(i, l)| (from + i, l))
            .filter(|(_, l)| l.command.as_ref().is_some_and(|c| !c.title.is_empty()))
    }

    /// The answer for a version of the text. A lens still to be resolved
    /// keeps the title it had at its line meanwhile, so that nothing
    /// blinks while one types. Returns the lenses to resolve.
    pub(crate) fn answered(&mut self, version: u64, mut list: Vec<CodeLens>) -> Vec<usize> {
        list.retain(|l| {
            l.command
                .as_ref()
                .is_none_or(|c| !HIDDEN.contains(&c.command.as_str()))
        });
        let mut unresolved = Vec::new();
        let mut kept = std::collections::HashMap::<usize, usize>::new();
        for (i, l) in list.iter_mut().enumerate() {
            if l.command.is_some() {
                continue;
            }
            unresolved.push(i);
            let line = l.range.start.line;
            let nth = kept.entry(line).or_default();
            let before = self
                .list
                .iter()
                .filter(|o| o.range.start.line == line && o.raw.get("data").is_some())
                .nth(*nth);
            *nth += 1;
            l.command = before.and_then(|o| o.command.clone());
        }
        self.list = Arc::new(list);
        self.version = Some(version);
        self.waiting = false;
        unresolved
    }

    /// A lens resolved, for a version of the text.
    pub(crate) fn resolved(&mut self, version: u64, at: usize, lens: CodeLens) {
        if self.version != Some(version) {
            return;
        }
        if let Some(l) = Arc::make_mut(&mut self.list).get_mut(at) {
            l.command = lens.command;
        }
    }
}

impl Workbench {
    /// Asks the lenses of the document shown when its text changed and the
    /// typing paused.
    pub(crate) fn lens_tick(&mut self, ctx: &egui::Context) {
        if !self.settings.editor.code_lens {
            return;
        }
        let Some(index) = self.active else {
            return;
        };
        let now = self.now;
        let doc = &self.docs[index];
        if doc.path.is_none() {
            return;
        }
        let version = doc.buffer.version();
        let lenses = &doc.view.lens;
        if lenses.version == Some(version) && !lenses.refresh {
            return;
        }
        if let Some((asked, at)) = lenses.asked {
            let since = now - at;
            if lenses.waiting && asked == version && since < PATIENCE {
                return;
            }
            let wait = if lenses.failed { RETRY } else { PAUSE };
            if since < wait {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(wait - since + 0.05));
                return;
            }
        }
        let asked = self.lsp_lens_request(index);
        let lenses = &mut self.docs[index].view.lens;
        lenses.asked = Some((version, now));
        lenses.refresh = false;
        lenses.waiting = asked;
        lenses.failed = !asked;
        if !asked {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(RETRY + 0.05));
        }
    }
}

/// A command line for the terminal: into a folder, then the words, each
/// quoted when it needs it, for the shell of the terminal.
pub(crate) fn shell_line(folder: Option<&Path>, words: &[String]) -> String {
    let quote = |w: &str| -> String {
        let plain = !w.is_empty()
            && w.chars()
                .all(|c| c.is_alphanumeric() || "-_./:=+,@%".contains(c));
        if plain {
            w.to_owned()
        } else if cfg!(windows) {
            format!("'{}'", w.replace('\'', "''"))
        } else {
            format!("'{}'", w.replace('\'', r"'\''"))
        }
    };
    let line: Vec<String> = words.iter().map(|w| quote(w)).collect();
    let line = line.join(" ");
    match folder {
        // `;` goes in every shell the terminal opens.
        Some(folder) => format!("cd {}; {line}", quote(&folder.to_string_lossy())),
        None => line,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use vyron_lsp::proto;

    fn lens(line: usize, title: Option<&str>, command: &str) -> CodeLens {
        let pos = proto::Position { line, character: 0 };
        CodeLens {
            range: proto::Range {
                start: pos,
                end: pos,
            },
            command: title.map(|t| proto::LensCommand {
                title: t.into(),
                command: command.into(),
                arguments: Vec::new(),
            }),
            raw: if title.is_none() {
                json!({ "data": 1 })
            } else {
                json!({})
            },
        }
    }

    #[test]
    fn lenses_keep_their_title_while_resolved_again() {
        let mut l = Lenses::default();
        let todo = l.answered(
            1,
            vec![
                lens(2, Some("▶︎ Run"), "rust-analyzer.runSingle"),
                lens(2, Some("Debug"), "rust-analyzer.debugSingle"),
                lens(5, None, ""),
            ],
        );
        assert_eq!(l.list.len(), 2, "the debugger lens is not shown");
        assert_eq!(todo, [1]);
        assert_eq!(l.of_line(5).count(), 0, "nothing to say yet");
        let mut done = lens(5, Some("3 implementations"), "rust-analyzer.showReferences");
        done.raw = json!({ "data": 1 });
        l.resolved(1, 1, done);
        assert_eq!(l.of_line(5).count(), 1);
        assert_eq!(l.of_line(2).next().unwrap().0, 0);
        // Typed: asked again, the title stays until resolved.
        let todo = l.answered(2, vec![lens(6, None, "")]);
        assert_eq!(todo, [0]);
        assert_eq!(l.of_line(6).count(), 0, "another line");
        let todo = l.answered(3, vec![lens(6, None, "")]);
        assert_eq!(todo, [0]);
        let mut l = Lenses::default();
        l.answered(1, vec![lens(5, None, "")]);
        let mut done = lens(5, Some("3 implementations"), "x");
        done.raw = json!({ "data": 1 });
        l.resolved(1, 0, done);
        l.answered(2, vec![lens(5, None, "")]);
        let shown: Vec<_> = l.of_line(5).collect();
        assert_eq!(
            shown[0].1.command.as_ref().unwrap().title,
            "3 implementations"
        );
        l.resolved(1, 0, lens(5, Some("old"), "x"));
        let shown: Vec<_> = l.of_line(5).collect();
        assert_eq!(
            shown[0].1.command.as_ref().unwrap().title,
            "3 implementations",
            "too late"
        );
    }

    #[test]
    fn a_command_line_for_the_terminal() {
        let words: Vec<String> = ["cargo", "test", "--", "tests::it works", "--exact"]
            .map(String::from)
            .into();
        let line = shell_line(Some(Path::new("/home/nora/my app")), &words);
        assert_eq!(
            line,
            "cd '/home/nora/my app'; cargo test -- 'tests::it works' --exact"
        );
        assert_eq!(shell_line(None, &words[..2]), "cargo test");
    }
}
