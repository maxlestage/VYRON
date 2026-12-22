//! What the language servers bring: completion, definitions and uses,
//! calls and types, renaming, code actions, formatting, problems, hovers,
//! symbols.

use crate::workbench::Workbench;
use vyron_core::CommandId;

impl Workbench {
    /// Runs a command of the language servers; false when it is not one.
    pub(crate) fn run_language(&mut self, command: CommandId) -> bool {
        match command {
            CommandId::TriggerSuggest => {
                self.lsp.menu = None;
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
                    self.lsp.help = Some(d.language);
                }
            }
            CommandId::RestartLanguageServer => self.lsp_restart(),
            CommandId::GoToSymbol => self.lsp_symbols(),
            _ => return false,
        }
        true
    }
}
