//! How much something found in a project matters: the findings of a review,
//! the threats of a model of threats, what weighs on the health of a
//! project.

/// How much a finding matters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Severity {
    /// Breaks something, or opens a weakness.
    High,
    /// Should be fixed before the change goes in.
    Medium,
    /// Would make the code better.
    Low,
}
