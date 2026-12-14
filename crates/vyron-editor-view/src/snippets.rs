//! A snippet being filled in a document, Tab going from place to place.

use std::ops::Range;

/// The places of a snippet written in a document, Tab going through them.
#[derive(Debug, Clone, Default)]
pub struct Session {
    /// The snippet being filled, if one is.
    pub active: Option<Active>,
}

/// A snippet being filled: its places, and the one Tab is at.
#[derive(Debug, Clone)]
pub struct Active {
    /// The version of the text and its length when last seen.
    pub version: u64,
    /// The length of the text then.
    pub total: usize,
    /// The places, each with its ranges, in the order of Tab; the last is
    /// where the caret ends.
    pub stops: Vec<Vec<Range<usize>>>,
    /// The place Tab is at.
    pub current: usize,
}

impl Session {
    /// Whether a snippet is being filled.
    pub fn is_active(&self) -> bool {
        self.active.is_some()
    }
}
