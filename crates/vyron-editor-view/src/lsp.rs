//! What the language server says of a document.

use egui::Color32;
use std::ops::Range;
use vyron_lsp::proto::Severity;
use vyron_panel::look::Palette;

/// A problem of the server, placed in the text of a document.
#[derive(Debug, Clone, PartialEq)]
pub struct Mark {
    /// The characters it is about.
    pub range: Range<usize>,
    /// How serious.
    pub severity: Severity,
    /// What.
    pub message: String,
}

/// The color of a severity.
pub fn severity_color(s: Severity, colors: &Palette) -> Color32 {
    match s {
        Severity::Error => colors.error,
        Severity::Warning => colors.warning,
        Severity::Info => colors.info,
        Severity::Hint => colors.text_muted,
    }
}
