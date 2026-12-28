//! What the editor of VYRON works out without the workbench: the folds and
//! the rows of word wrap, the bracket that matches the one at the caret,
//! the words to complete, where the carets were, the keyboard macros, the
//! shortcuts and the copies kept to paste again; the spelling of prose
//! ([`spelling`], with its dictionaries), the colours written in the code
//! ([`colors`]) and the requests of a `.http` file ([`http`]).

pub mod caret_history;
pub mod clipboard;
pub mod colors;
pub mod conflict;
pub mod debug;
pub mod document;
pub mod editor;
pub mod emmet;
pub mod files;
pub mod fold;
pub mod git;
pub mod http;
pub mod inlay;
pub mod keys;
pub mod lens;
pub mod lsp;
pub mod macros;
pub mod markdown_links;
pub mod markdown_tools;
pub mod matching;
pub mod memory;
pub mod outline;
pub mod runnable;
pub mod semantic;
pub mod snippets;
pub mod spell;
pub mod spelling;
pub mod swatch;
pub mod symbol_marks;
pub mod tried;
pub mod words;
pub mod wrap;
