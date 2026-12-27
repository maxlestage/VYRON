//! What uses a definition, and the tests that try it, for the agent: the
//! links between the functions of the project (`vyron_understand::code`).

use super::Workspace;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use vyron_understand::code;

impl Workspace {
    /// What uses the definitions of a name, the tests that try them and what
    /// they use, under `path` when it is given. Read as the files are on the
    /// disk, the first time it is asked after a change.
    pub fn uses(&mut self, name: &str, path: &str, cancel: &AtomicBool) -> Result<String, String> {
        if name.trim().is_empty() {
            return Err("the name is empty".into());
        }
        let path = if path.trim().is_empty() { "." } else { path };
        let (full, rel) = self.resolve(path)?;
        if let Some(why) = self.not_here(&full, &rel)
            && !self.has_folder(&full)
        {
            return Err(why);
        }
        let known = self
            .code
            .take()
            .unwrap_or_else(|| code::build(&self.root, &self.exclude, cancel));
        let under = |p: &str| rel.is_empty() || Path::new(p).starts_with(&rel);
        let told = code::told(&known, name, under).unwrap_or_else(|| {
            format!(
                "No definition of {name:?} there: find its name with symbols, or search for it."
            )
        });
        // Stopped, it did not read everything.
        if !cancel.load(Ordering::Relaxed) {
            self.code = Some(known);
        }
        Ok(self.with_left_out(self.hide(&told), path, "read"))
    }
}
