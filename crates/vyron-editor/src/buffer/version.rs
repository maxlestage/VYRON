//! Which text a document has.

/// One state of the text of one document. Undo gives an earlier one back: two
/// versions are the same or not, and neither comes "before" the other. That
/// of a new text is the default one, in every document.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct TextVersion(u64);

impl TextVersion {
    /// The version after the last one given.
    pub(super) fn following(self) -> TextVersion {
        TextVersion(self.0 + 1)
    }

    /// How many versions were given after `older` until this one, none when
    /// this one was given first.
    pub fn given_since(self, older: TextVersion) -> Option<u64> {
        self.0.checked_sub(older.0)
    }

    /// A version for a test that has no document.
    #[doc(hidden)]
    pub fn for_tests(n: u64) -> TextVersion {
        TextVersion(n)
    }
}
