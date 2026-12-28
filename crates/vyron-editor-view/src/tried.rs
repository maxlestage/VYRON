//! What the tests run of the lines of a document, for its margin.

use crate::document::Document;
use std::path::Path;
use std::sync::Arc;
use vyron_core::process::unmarked;
use vyron_editor::TextVersion;
use vyron_understand::covered::Covered;
pub use vyron_understand::covered::Mark;

/// What the tests run of the lines of a document.
#[derive(Debug, Clone, Default)]
pub struct DocLines {
    /// Of each line: none for one with nothing to run, or changed since the
    /// measure.
    pub marks: Vec<Option<Mark>>,
    /// The measure they come from, and the text they were found for.
    from: Option<(Arc<Covered>, TextVersion)>,
}

/// Finds again what the tests run of the lines of a document of the project
/// `root`, when its text or the measure changed.
pub fn update(doc: &mut Document, root: Option<&Path>, covered: Option<&Arc<Covered>>) {
    let Some(covered) = covered else {
        if doc.lines.from.is_some() {
            doc.lines = DocLines::default();
        }
        return;
    };
    let version = doc.buffer.version();
    let same =
        |(from, of): &(Arc<Covered>, TextVersion)| Arc::ptr_eq(from, covered) && *of == version;
    if doc.lines.from.as_ref().is_some_and(same) {
        return;
    }
    let file = root.zip(doc.path.as_deref()).and_then(|(root, path)| {
        let (root, path) = (unmarked(root), unmarked(path));
        path.strip_prefix(root).map(Path::to_path_buf).ok()
    });
    let lines = file.and_then(|file| covered.of(&file));
    let marks = lines.map(|lines| lines.now(&doc.buffer.text()));
    doc.lines = DocLines {
        marks: marks.unwrap_or_default(),
        from: Some((covered.clone(), version)),
    };
}
