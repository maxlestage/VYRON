//! What the editor of VYRON works out without the workbench: the folds and
//! the rows of word wrap, the bracket that matches the one at the caret,
//! the words to complete, where the carets were, the keyboard macros, the
//! shortcuts and the copies kept to paste again.

pub mod caret_history;
pub mod clipboard;
pub mod conflict;
pub mod fold;
pub mod inlay;
pub mod keys;
pub mod lens;
pub mod macros;
pub mod matching;
pub mod semantic;
pub mod spell;
pub mod symbol_marks;
pub mod words;
pub mod wrap;
