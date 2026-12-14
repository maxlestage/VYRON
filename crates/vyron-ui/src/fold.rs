//! Folding commands of the workbench; the folds themselves are in
//! `vyron_editor_view::fold`.

pub use vyron_editor_view::fold::*;

impl crate::workbench::Workbench {
    /// Folds or opens blocks of the active document.
    pub(crate) fn fold_command(&mut self, command: vyron_core::CommandId) {
        use vyron_core::CommandId as C;
        let Some(doc) = self.active_document_mut() else {
            return;
        };
        let tab = doc.buffer.indent.tab_size.max(1);
        let version = doc.buffer.version();
        let rope = doc.buffer.rope().clone();
        let line = doc.buffer.caret_position().0;
        let folds = &mut doc.view.folds;
        match command {
            C::Fold => {
                folds.fold_around(&rope, version, tab, line);
            }
            C::Unfold => {
                folds.unfold(&rope, version, tab, line);
            }
            C::FoldAll => folds.fold_all(&rope, version, tab, None),
            C::UnfoldAll => folds.unfold_all(),
            _ => {
                let level = C::FOLD_LEVELS
                    .iter()
                    .position(|c| *c == command)
                    .unwrap_or(0);
                folds.fold_level(&rope, version, tab, level, line);
            }
        }
        crate::editor::carets_out_of_folds(doc);
        self.focus_editor = true;
    }
}
