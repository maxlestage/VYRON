//! Which open document, in a window.

/// Which open document, in this window. Never given twice, and never kept on
/// the disk: it means nothing in another window, nor the next time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DocumentId(u64);

/// Gives the documents of a window their numbers: there is no other way to
/// have one.
#[derive(Debug, Default)]
pub struct DocumentIds(u64);

impl DocumentIds {
    /// The number of a document more.
    pub fn give(&mut self) -> DocumentId {
        self.0 += 1;
        DocumentId(self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_is_given_once() {
        let mut ids = DocumentIds::default();
        let (a, b) = (ids.give(), ids.give());
        assert_ne!(a, b);
        assert_ne!(ids.give(), a);
        assert_eq!(a, DocumentIds::default().give());
    }
}
