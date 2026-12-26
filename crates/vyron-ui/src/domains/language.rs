//! What the language servers bring: completion, definitions and uses,
//! calls and types, renaming, code actions, formatting, problems, hovers,
//! symbols.

use crate::workbench::Workbench;
use vyron_core::CommandId;

/// What the language servers and the completion keep.
#[derive(Default)]
pub struct Languages {
    /// The language servers.
    pub(crate) lsp: crate::lsp::LspState,
    /// The changes of the servers on their way to the disk, the first going on.
    pub(crate) writings: std::collections::VecDeque<crate::lsp::Writing>,
    /// ruff, which formats Python when its server cannot, and shfmt.
    pub(crate) ruff: crate::lsp::Ruff,
    /// The word being typed that no open file completes, as it was at
    /// the last key: letters added to it find nothing either.
    pub(crate) words_none: Option<crate::lsp::NoWords>,
    /// How many times the open files were read for words.
    pub(crate) words_read: usize,
    /// Below the caret, on the screen, at the last frame.
    pub(crate) caret_anchor: egui::Pos2,
    /// The top of the caret, on the screen, at the last frame.
    pub(crate) caret_top: egui::Pos2,
}

impl Workbench {
    /// Runs a command of the language servers; false when it is not one.
    pub(crate) fn run_language(&mut self, command: CommandId) -> bool {
        match command {
            CommandId::TriggerSuggest => {
                self.language.lsp.menu = None;
                self.lsp_complete(None, true);
            }
            CommandId::GoToDefinition => self.lsp_definition(None),
            CommandId::PeekDefinition => self.lsp_peek(),
            CommandId::GoToSymbolInProject => self.lsp_project_symbols(),
            CommandId::GoToTypeDefinition => self.lsp_goto(crate::lsp::Goto::TypeDefinition),
            CommandId::GoToImplementation => self.lsp_goto(crate::lsp::Goto::Implementation),
            CommandId::ShowIncomingCalls => self.lsp_calls(true),
            CommandId::ShowOutgoingCalls => self.lsp_calls(false),
            CommandId::ShowSupertypes => self.lsp_types(true),
            CommandId::ShowSubtypes => self.lsp_types(false),
            CommandId::FindReferences => self.lsp_references(),
            CommandId::RenameSymbol => self.lsp_start_rename(),
            CommandId::CodeAction => self.lsp_code_actions(),
            CommandId::FormatDocument => {
                if !self.json_format() {
                    self.lsp_format();
                }
            }
            CommandId::FormatSelection => self.lsp_format_selection(),
            CommandId::OrganizeImports => self.lsp_organize_imports(),
            CommandId::ShowHover => self.lsp_hover_at_caret(),
            CommandId::NextProblem => self.lsp_next_problem(true),
            CommandId::PreviousProblem => self.lsp_next_problem(false),
            CommandId::ShowProblems => crate::lsp::show_problems(self),
            CommandId::LanguageServerInfo => {
                if let Some(d) = self.active_document() {
                    self.language.lsp.help = Some(d.language);
                }
            }
            CommandId::RestartLanguageServer => self.lsp_restart(),
            CommandId::GoToSymbol => self.lsp_symbols(),
            _ => return false,
        }
        true
    }
}
