//! The studios: Database Studio, Model Studio and Game Studio, what they
//! keep, their commands, what their work found and their windows.

use crate::workbench::Workbench;
use vyron_core::{CommandId, Strings};
use vyron_panel::look::Palette;

/// What the studios keep.
#[derive(Default)]
pub struct Studios {
    /// Database Studio: the databases of the project.
    pub database: crate::database_studio::DatabaseStudioState,
    /// The Model Studio window.
    pub model: crate::model_studio::ModelStudioState,
    /// Game Studio.
    pub game: crate::game_studio::GameStudioState,
}

impl Workbench {
    /// Runs a command of the studios; false when it is not one.
    pub(crate) fn run_studios(&mut self, command: CommandId) -> bool {
        // Each state is taken out while it works: the window is its host.
        match command {
            CommandId::ShowDatabaseStudio => {
                let mut state = std::mem::take(&mut self.studios.database);
                state.show(self);
                self.studios.database = state;
            }
            CommandId::ShowModelStudio => {
                let mut state = std::mem::take(&mut self.studios.model);
                state.show(self);
                self.studios.model = state;
            }
            CommandId::ShowGameStudio => {
                let mut state = std::mem::take(&mut self.studios.game);
                state.show(self);
                self.studios.game = state;
            }
            _ => return false,
        }
        true
    }

    /// Takes what the studios found.
    pub(crate) fn studios_poll(&mut self) {
        let mut database = std::mem::take(&mut self.studios.database);
        database.poll(self);
        self.studios.database = database;
        self.studios.model.poll(self.strings());
        let mut game = std::mem::take(&mut self.studios.game);
        game.poll(self);
        self.studios.game = game;
    }
}

/// The windows of the studios that are open.
pub(crate) fn windows(
    wb: &mut Workbench,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) {
    if wb.studios.database.open {
        let mut state = std::mem::take(&mut wb.studios.database);
        let closed = crate::database_studio::window(&mut state, wb, ctx, t, colors);
        wb.studios.database = state;
        if closed {
            wb.focus_editor = true;
        }
    }
    if wb.studios.model.open {
        let mut state = std::mem::take(&mut wb.studios.model);
        let closed = crate::model_studio::window(&mut state, wb, ctx, t, colors);
        wb.studios.model = state;
        if closed {
            wb.focus_editor = true;
        }
    }
    if wb.studios.game.open {
        let mut state = std::mem::take(&mut wb.studios.game);
        let closed = crate::game_studio::window(&mut state, wb, ctx, t, colors);
        wb.studios.game = state;
        if closed {
            wb.focus_editor = true;
        }
    }
}
