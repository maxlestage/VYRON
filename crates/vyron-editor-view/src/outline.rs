//! The outline of a document: its functions, types, fields… as its
//! language server lists them, in the order of the text. The panel shows
//! them as a tree, lights the one of the caret, and goes to one on a click;
//! the breadcrumbs end with the symbols the caret is in.

use std::sync::Arc;
use vyron_editor::TextVersion;
use vyron_filesystem::DocumentId;
use vyron_lsp::proto::{Position, Symbol};
use vyron_panel::look::{Palette, mix};

/// How long the typing must pause before the outline is asked again.
pub const PAUSE: f64 = 0.6;

/// How long to wait before asking again a server that is not ready.
pub const RETRY: f64 = 2.0;

/// How many times a server that refuses is asked about the same text: one
/// that always does is then left alone until the text changes.
pub const TRIES: u32 = 5;

/// How long an answer is awaited before asking again.
pub const PATIENCE: f64 = 10.0;

/// The outline of the active document.
pub struct Outline {
    /// The document.
    pub doc: DocumentId,
    /// The version of its text the symbols were asked for.
    pub version: TextVersion,
    /// How its server counts columns.
    pub enc: vyron_lsp::proto::Encoding,
    /// The symbols, once known (the old ones while new ones are asked).
    pub list: Option<Arc<Vec<Symbol>>>,
    /// An answer is awaited.
    pub pending: bool,
    /// No server can give them, for now.
    pub unavailable: bool,
    /// Answered while the server was still reading the project: maybe not
    /// all of them, to be asked again once it has.
    pub early: bool,
    /// How many times the server refused to answer about this text.
    pub refused: u32,
    /// When they were last asked.
    pub asked: f64,
    /// The symbol of the caret the panel last brought into view.
    pub shown: Option<usize>,
}

impl Outline {
    /// The outline of a document, not asked yet.
    pub fn new(doc: DocumentId, version: TextVersion, now: f64) -> Outline {
        Outline {
            doc,
            version,
            enc: Default::default(),
            list: None,
            pending: false,
            unavailable: false,
            early: false,
            refused: 0,
            asked: now,
            shown: None,
        }
    }
}

/// The symbols a position is in, from the outside in: indices in `list`.
pub fn around(list: &[Symbol], at: Position) -> Vec<usize> {
    let mut chain: Vec<usize> = Vec::new();
    for (i, s) in list.iter().enumerate() {
        if s.span.start <= at && at <= s.span.end && s.span.start != s.span.end {
            // A symbol is in the last of the chain only if it is deeper.
            while chain.last().is_some_and(|&c| list[c].depth >= s.depth) {
                chain.pop();
            }
            chain.push(i);
        }
    }
    chain
}

/// The icon of a kind of symbol, and its color.
pub fn kind_icon(kind: u64, colors: &Palette) -> (&'static str, egui::Color32) {
    let purple = mix(colors.accent, colors.text, 0.15);
    let (icon, color) = match kind {
        1 => ("\u{EB60}", colors.text_muted),       // file
        2..=4 => ("\u{EA8B}", colors.text_muted),   // module, namespace, package
        5 => ("\u{EB5B}", colors.warning),          // class
        6 | 9 | 12 => ("\u{EA8C}", purple),         // method, constructor, function
        7 => ("\u{EB65}", colors.info),             // property
        8 => ("\u{EB5F}", colors.info),             // field
        10 => ("\u{EA95}", colors.warning),         // enum
        11 => ("\u{EB61}", colors.info),            // interface
        13 => ("\u{EA88}", colors.info),            // variable
        14 => ("\u{EB5D}", colors.success),         // constant
        15 => ("\u{EB8D}", colors.success),         // string
        16 => ("\u{EA90}", colors.success),         // number
        17 => ("\u{EA8F}", colors.success),         // boolean
        18 => ("\u{EA8A}", colors.success),         // array
        19 | 20 => ("\u{EA93}", colors.text_muted), // object, key
        21 => ("\u{EB63}", colors.text_muted),      // null
        22 => ("\u{EB5E}", colors.info),            // enum member
        23 => ("\u{EA91}", colors.warning),         // struct
        24 => ("\u{EA86}", colors.warning),         // event
        25 => ("\u{EB64}", colors.text_muted),      // operator
        26 => ("\u{EA92}", colors.text_muted),      // type parameter
        _ => ("\u{EB63}", colors.text_muted),
    };
    (icon, color)
}
