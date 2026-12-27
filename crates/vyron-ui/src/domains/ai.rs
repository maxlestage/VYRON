//! The AI: the assistant and its agent, the changes and suggestions it
//! makes in the editor, the AI tools (code actions, commit message, AI
//! Shell, AI Review, AI Translate, models compared), what they keep, their
//! commands and their windows.

use crate::ai_tools::CodeAction;
use crate::workbench::Workbench;
use std::collections::HashMap;
use std::sync::Arc;
use vyron_agent::index::Index;
use vyron_core::{CommandId, Strings};
use vyron_panel::look::Palette;

/// What the AI keeps.
#[derive(Default)]
pub struct Ai {
    /// The assistant.
    pub(crate) assistant: crate::ai::Assistant,
    /// A change asked of the assistant, in the editor.
    pub(crate) edit: Option<crate::ai_edit::AiEdit>,
    /// A suggestion of the assistant after the caret: waiting, asked or
    /// shown.
    pub(crate) inline: Option<crate::inline::Inline>,
    /// Which files of the project define each name.
    pub(crate) index: Option<Arc<Index>>,
    /// It is being made, for the suggestions to come.
    pub(crate) indexing: Option<vyron_panel::task::Task<()>>,
    /// What the person said of the private files a model would read.
    pub(crate) private: crate::ai_private::Private,
    /// The AI tools: commit message, AI Shell, AI Review, AI Translate.
    pub tools: crate::ai_tools::AiToolsState,
    /// The questions of the agent sent to a language server, by server
    /// and request: where the answer goes, and whether they are symbols
    /// (rather than uses).
    pub(crate) agent_asks: HashMap<(usize, i64), (vyron_agent::lookup::Reply, bool)>,
    /// The copies left by external agents that did not end well are being
    /// removed.
    pub(crate) sweeping: Option<vyron_panel::task::Task<usize>>,
    /// The files still being written of conversations the person left.
    pub(crate) left_writing: Vec<vyron_panels::writing::Writing>,
    /// The mission about to start is shown whole.
    pub(crate) mission_open: bool,
    /// The conversations kept from one launch to the next.
    pub(crate) talks: crate::talk::Talks,
    /// The files each agent has, by project.
    pub(crate) claims: HashMap<std::path::PathBuf, vyron_agent::claims::Claims>,
    /// Where the agents beside were when the person was last told.
    pub(crate) told: Vec<(u64, vyron_panels::team::State)>,
    /// The journal of what the AI did.
    pub(crate) journal: crate::ai_journal::AiJournal,
}

impl Workbench {
    /// Runs a command of the AI; false when it is not one.
    pub(crate) fn run_ai(&mut self, command: CommandId) -> bool {
        match command {
            CommandId::ExplainWithAi => self.ai_code_action(CodeAction::Explain),
            CommandId::DocumentWithAi => self.ai_code_action(CodeAction::Document),
            CommandId::TestsWithAi => self.ai_code_action(CodeAction::Tests),
            CommandId::OptimizeWithAi => self.ai_code_action(CodeAction::Optimize),
            CommandId::SimplifyWithAi => self.ai_code_action(CodeAction::Simplify),
            CommandId::ProofreadWithAi => self.ai_code_action(CodeAction::Proofread),
            CommandId::WriteCommitMessage => self.ai_commit_message(),
            CommandId::ShowAiShell => self.show_ai_shell(),
            CommandId::ShowAiReview => self.show_ai_review(),
            CommandId::ShowAiTranslate => self.show_ai_translate(),
            CommandId::CompareModels => self.show_compare_models(),
            CommandId::AskAssistant => self.ask_assistant(),
            CommandId::EditWithAssistant => self.edit_with_assistant(),
            CommandId::FixWithAssistant => self.fix_with_assistant(),
            CommandId::AskAgent => {
                self.ai.assistant.agent = true;
                self.ask_assistant();
            }
            CommandId::ToggleInlineSuggestions => self.toggle_inline(),
            CommandId::SuggestCode => self.suggest_now(),
            _ => return false,
        }
        true
    }

    /// Takes what the assistant, its changes in the editor and the AI tools
    /// received.
    pub(crate) fn ai_poll(&mut self) {
        self.assistant_poll();
        self.talk_poll();
        self.ai_edit_poll();
        self.ai_tools_poll();
    }
}

/// The windows of the AI tools that are open.
pub(crate) fn windows(
    wb: &mut Workbench,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) {
    crate::ai_tools::windows(wb, ctx, t, colors);
    crate::ai_private::window(wb, ctx, t);
}
