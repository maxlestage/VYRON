//! A document at one moment: which one, and which text it had.

/// A document as its text was at one moment. What was worked out on that text
/// is good for it as long as the document is still at it: undone and done
/// again, it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DocumentAt {
    /// The document.
    pub id: u64,
    /// The version of its text.
    pub version: u64,
}
