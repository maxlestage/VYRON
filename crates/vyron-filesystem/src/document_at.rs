//! A document at one moment: which one, and which text it had.

use crate::DocumentId;
use vyron_editor::TextVersion;
/// A document as its text was at one moment. What was worked out on that text
/// is good for it as long as the document is still at it: undone and done
/// again, it is.
///
/// The two are never taken for each other:
///
/// ```
/// use vyron_filesystem::{DocumentAt, DocumentIds, TextVersion};
/// let (id, version) = (DocumentIds::default().give(), TextVersion::default());
/// let at = DocumentAt { id, version };
/// assert!(at.version == version);
/// ```
///
/// ```compile_fail,E0308
/// use vyron_filesystem::{DocumentAt, DocumentIds, TextVersion};
/// let (id, version) = (DocumentIds::default().give(), TextVersion::default());
/// let at = DocumentAt { id: version, version: id };
/// ```
///
/// No version comes before another, since undo gives an earlier one back:
///
/// ```compile_fail,E0369
/// use vyron_filesystem::{DocumentAt, DocumentIds, TextVersion};
/// let (id, version) = (DocumentIds::default().give(), TextVersion::default());
/// let at = DocumentAt { id, version };
/// assert!(at.version < version);
/// ```
///
/// Neither is made from a number:
///
/// ```compile_fail,E0423
/// let version = vyron_filesystem::TextVersion(3);
/// ```
///
/// ```compile_fail,E0423
/// let id = vyron_filesystem::DocumentId(3);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DocumentAt {
    /// The document.
    pub id: DocumentId,
    /// The version of its text.
    pub version: TextVersion,
}
