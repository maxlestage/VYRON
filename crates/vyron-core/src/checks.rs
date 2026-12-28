//! What a step of a workflow asks of an extension. Who runs the steps and who
//! runs the extensions do not know each other: this is what they say.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

/// The commands of the extensions of the person that a step can run. Each is
/// named by its extension and its own id: `nora.names/check`.
pub trait Checks: Send + Sync {
    /// Those there are, each with its title in the language of the person.
    fn all(&self) -> Vec<(String, String)>;

    /// One text that changes with what this command is, its version and its
    /// rights; none when it cannot run here.
    fn print(&self, command: &str) -> Option<String>;

    /// Runs this command on each of these files of the project, given from its
    /// root, or once on none; it writes nothing in the project. `say` is told
    /// each line it writes. Set `stop` to end it after the file it is at.
    fn check(
        &self,
        command: &str,
        files: Option<&[PathBuf]>,
        stop: &AtomicBool,
        say: &mut dyn FnMut(String),
    ) -> Checked;
}

/// What came of a command run by a step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Checked {
    /// It went through all of it, and found these.
    Over(Vec<Problem>),
    /// It was stopped before its end.
    Stopped,
    /// It could not run, or not to its end: why, in the language of the person.
    Unable(String),
}

/// Something wrong in the project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// The file, from the root; empty for the project as a whole.
    pub file: PathBuf,
    /// The line, from 1.
    pub line: usize,
    /// What is wrong.
    pub what: String,
}

/// The extension and the command that a step names, when it can be a name of
/// one: `nora.names/check`.
pub fn named(text: &str) -> Option<(&str, &str)> {
    let (extension, command) = text.split_once('/')?;
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.');
    let good = |part: &str| !part.is_empty() && part.len() <= 100 && part.chars().all(plain);
    (good(extension) && good(command)).then_some((extension, command))
}

/// Where a problem is, as a person reads it: `src/till.py:4`.
pub fn place(file: &Path, line: usize) -> String {
    format!("{}:{line}", file.display())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_is_named_by_its_extension_and_its_id() {
        assert_eq!(named("nora.names/check"), Some(("nora.names", "check")));
        for bad in ["", "nora.names", "/check", "nora.names/", "a/b/c", "a b/c"] {
            assert_eq!(named(bad), None, "{bad}");
        }
    }
}
