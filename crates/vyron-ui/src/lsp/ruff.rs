//! Formatting Python with ruff, when the server of Python cannot format:
//! Pyright, the first one looked for, does not. And Shell with shfmt: its
//! server only gives it the text, and says nothing when it is not there.

use super::*;
use vyron_core::{ruff, shfmt};
use vyron_editor::TextVersion;
use vyron_filesystem::DocumentId;

/// What ruff and shfmt are doing.
#[derive(Default)]
pub(crate) struct Ruff {
    running: Vec<Run>,
    /// Said once: the server cannot format, and ruff is not there.
    told: bool,
    /// Said once: ShellCheck or shfmt is not there.
    told_shell: bool,
}

/// A document given to ruff, or to shfmt.
struct Run {
    language: Language,
    doc: DocumentId,
    version: TextVersion,
    text: String,
    /// The save waits for it, instead of a person who asked.
    saving: bool,
    task: Task<Result<String, String>>,
}

impl Ruff {
    /// Whether a document is being formatted.
    pub(crate) fn is_running(&self) -> bool {
        !self.running.is_empty()
    }
}

impl Workbench {
    /// Whether the server of a document formats it, now.
    fn server_formats(&mut self, index: usize) -> bool {
        self.lsp_server_for(index).is_some_and(|s| {
            let server = &self.language.lsp.servers[s];
            matches!(server.state, ServerState::Ready) && server.caps.formatting
        })
    }

    /// Gives a document in Python to ruff, unless its server formats, or one
    /// in Shell to shfmt; false when nothing will come. Nothing of a folder
    /// not trusted runs.
    pub(crate) fn ruff_format(&mut self, index: usize, saving: bool) -> bool {
        let Some(doc) = self.docs.get(index) else {
            return false;
        };
        let Some(path) = doc
            .path
            .clone()
            .filter(|_| matches!(doc.language, Language::Python | Language::Shell))
        else {
            return false;
        };
        if doc.language == Language::Shell {
            return self.shfmt_format(index, path, saving);
        }
        if self.is_restricted() || self.is_held(&path) || self.server_formats(index) {
            return false;
        }
        let dir = path.parent().unwrap_or(&path);
        let top = &self.top_of(&path);
        // Asked by a person, it is what they want; at each save, what the
        // project says comes first.
        if saving && ruff::formats_otherwise(dir, top) {
            return false;
        }
        let Some(program) = ruff::ruff_for(dir, top) else {
            if saving && !self.language.ruff.told && self.lsp_server_for(index).is_some() {
                self.language.ruff.told = true;
                self.say_python_needs_ruff();
            }
            return false;
        };
        self.format_with(index, saving, move |text| {
            ruff::format(&program, &path, text)
        });
        true
    }

    /// The same with shfmt; asked by a person, says what is missing.
    fn shfmt_format(&mut self, index: usize, path: PathBuf, saving: bool) -> bool {
        if self.is_restricted() || self.is_held(&path) {
            return false;
        }
        // It does not know this one.
        if path.extension().is_some_and(|e| e == "fish") {
            return false;
        }
        let Some(program) = vyron_core::process::which("shfmt") else {
            if !saving && let Some((_, line)) = shfmt::missing(&["shfmt"]) {
                let t = self.strings();
                self.say(Level::Info, fill(t.shfmt_missing, &[&line]));
                return true;
            }
            return false;
        };
        let doc = &self.docs[index];
        let indent = doc.buffer.indent;
        // Told how to indent, shfmt does not read `.editorconfig` at all:
        // only when that file does not say it whole.
        let by_project =
            doc.indent_from_editorconfig && self.editorconfig_of(doc).sets_whole_indent();
        let spaces = (!by_project).then_some(match indent.insert_spaces {
            true => indent.tab_size,
            false => 0,
        });
        self.format_with(index, saving, move |text| {
            shfmt::format(&program, &path, text, spaces)
        });
        true
    }

    /// Gives the text of a document to what formats it.
    fn format_with(
        &mut self,
        index: usize,
        saving: bool,
        format: impl FnOnce(&str) -> Result<String, String> + Send + 'static,
    ) {
        let doc = &self.docs[index];
        let language = doc.language;
        let (id, version, text) = (doc.id, doc.buffer.version(), doc.buffer.text());
        if saving {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
            self.language.lsp.format_saves.insert(id, deadline);
        }
        let given = text.clone();
        let task = Task::spawn("vyron-format", &self.repaint, move |_| format(&given));
        self.language.ruff.running.push(Run {
            language,
            doc: id,
            version,
            text,
            saving,
            task,
        });
    }

    /// What the server of Shell does not say, once: it finds no mistake
    /// without ShellCheck, and formats nothing without shfmt.
    pub(super) fn say_what_shell_needs(&mut self) {
        if self.language.ruff.told_shell {
            return;
        }
        self.language.ruff.told_shell = true;
        if let Some((names, line)) = shfmt::missing(&["shellcheck", "shfmt"]) {
            let t = self.strings();
            self.say(Level::Info, fill(t.shell_tools_missing, &[&names, &line]));
        }
    }

    /// That Python is formatted once ruff is installed.
    pub(super) fn say_python_needs_ruff(&mut self) {
        let t = self.strings();
        self.say(Level::Info, t.ruff_missing.to_owned());
    }

    /// Takes what ruff or shfmt gave: the text, then the save that waited.
    pub(crate) fn ruff_poll(&mut self) {
        let mut ended = Vec::new();
        self.language.ruff.running.retain_mut(|run| {
            let Some(end) = run.task.poll() else {
                return true;
            };
            let text = std::mem::take(&mut run.text);
            ended.push((run.doc, run.language, run.version, run.saving, text, end));
            false
        });
        for (doc, language, version, saving, old, end) in ended {
            let shell = language == Language::Shell;
            match task::done_or(end, if shell { "shfmt" } else { "ruff" }) {
                Ok(new) => {
                    if let Some(d) = self.docs.iter_mut().find(|d| d.id == doc)
                        && d.buffer.version() == version
                    {
                        d.buffer.apply_edits(&line_edits(&old, &new));
                    }
                }
                Err(why) => {
                    tracing::debug!("not formatted: {why}");
                    if !saving {
                        let t = self.strings();
                        let text = if shell { t.shfmt_failed } else { t.ruff_failed };
                        self.say(Level::Warn, fill(text, &[&why]));
                    }
                }
            }
            if saving {
                self.lsp_save_formatted(doc);
            }
        }
    }
}

/// The lines that change from `old` to `new`, as edits of `old`: the caret
/// then stays with its line.
fn line_edits(old: &str, new: &str) -> Vec<(std::ops::Range<usize>, String)> {
    let a: Vec<&str> = old.split_inclusive('\n').collect();
    let b: Vec<&str> = new.split_inclusive('\n').collect();
    let mut starts = vec![0];
    for line in &a {
        starts.push(starts[starts.len() - 1] + line.chars().count());
    }
    vyron_git::diff_lines(&a, &b)
        .into_iter()
        .map(|h| (starts[h.old.start]..starts[h.old.end], b[h.new].concat()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_lines_that_change_are_edited() {
        let old = "a = 1\nb  = 'é'\nc = 3\n\n\n\nd = 4";
        let new = "a = 1\nb = \"é\"\nc = 3\n\n\nd = 4\n";
        let mut buffer = vyron_editor::Buffer::new(old);
        let edits = line_edits(old, new);
        buffer.apply_edits(&edits);
        assert_eq!(buffer.text(), new);
        assert_eq!(edits[0], (6..15, "b = \"é\"\n".to_owned()));
        assert!(line_edits(new, new).is_empty());
    }
}
