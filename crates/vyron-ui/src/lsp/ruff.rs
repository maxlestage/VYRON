//! Formatting Python with ruff, when the server of Python cannot format:
//! Pyright, the first one looked for, does not.

use super::*;
use vyron_core::ruff;

/// What ruff is doing.
#[derive(Default)]
pub(crate) struct Ruff {
    running: Vec<Run>,
    /// Said once: the server cannot format, and ruff is not there.
    told: bool,
}

/// A document given to ruff.
struct Run {
    doc: u64,
    version: u64,
    text: String,
    /// The save waits for it, instead of a person who asked.
    saving: bool,
    task: Task<Result<String, String>>,
}

impl Workbench {
    /// Whether the server of a document formats it, now.
    fn server_formats(&mut self, index: usize) -> bool {
        self.lsp_server_for(index).is_some_and(|s| {
            let server = &self.language.lsp.servers[s];
            matches!(server.state, ServerState::Ready) && server.caps.formatting
        })
    }

    /// Gives a document in Python to ruff, unless its server formats; false
    /// when nothing will come. Nothing of a folder not trusted runs.
    pub(crate) fn ruff_format(&mut self, index: usize, saving: bool) -> bool {
        let Some(doc) = self.docs.get(index) else {
            return false;
        };
        let Some(path) = doc
            .path
            .clone()
            .filter(|_| doc.language == Language::Python)
        else {
            return false;
        };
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
        let doc = &self.docs[index];
        let (id, version, text) = (doc.id, doc.buffer.version(), doc.buffer.text());
        if saving {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
            self.language.lsp.format_saves.insert(id, deadline);
        }
        let given = text.clone();
        let task = Task::spawn("vyron-ruff", &self.repaint, move |_| {
            ruff::format(&program, &path, &given)
        });
        self.language.ruff.running.push(Run {
            doc: id,
            version,
            text,
            saving,
            task,
        });
        true
    }

    /// That Python is formatted once ruff is installed.
    pub(super) fn say_python_needs_ruff(&mut self) {
        let t = self.strings();
        self.say(Level::Info, t.ruff_missing.to_owned());
    }

    /// Takes what ruff gave: the text, then the save that waited.
    pub(crate) fn ruff_poll(&mut self) {
        let mut ended = Vec::new();
        self.language.ruff.running.retain_mut(|run| {
            let Some(end) = run.task.poll() else {
                return true;
            };
            let text = std::mem::take(&mut run.text);
            ended.push((run.doc, run.version, run.saving, text, end));
            false
        });
        for (doc, version, saving, old, end) in ended {
            match task::done_or(end, "ruff") {
                Ok(new) => {
                    if let Some(d) = self.docs.iter_mut().find(|d| d.id == doc)
                        && d.buffer.version() == version
                    {
                        d.buffer.apply_edits(&line_edits(&old, &new));
                    }
                }
                Err(why) => {
                    tracing::debug!("ruff: {why}");
                    if !saving {
                        let t = self.strings();
                        self.say(Level::Warn, fill(t.ruff_failed, &[&why]));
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
