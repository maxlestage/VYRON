//! The project as a whole: its files for Go to File, the search and the
//! replace in all its files, Code Tours and Parallel Workspaces, what they
//! keep, their commands and their windows.

use crate::look::Palette;
use crate::workbench::Workbench;
use vyron_core::{CommandId, Strings};

/// What the project-wide tools keep.
pub struct Project {
    /// The files of the project, for Go to File.
    pub(crate) files: crate::project::ProjectFiles,
    /// The search in the project.
    pub(crate) search: crate::project::ProjectSearch,
    /// Code Tours.
    pub tours: crate::tours::ToursState,
    /// Which project the folder open is.
    pub(crate) identity: crate::identity::Identity,
    /// The Parallel Workspaces window.
    pub workspaces: crate::workspaces::WorkspacesState,
}

impl Default for Project {
    fn default() -> Self {
        Self {
            files: Default::default(),
            search: Default::default(),
            tours: Default::default(),
            identity: Default::default(),
            workspaces: crate::workspaces::WorkspacesState {
                open_new: true,
                ..Default::default()
            },
        }
    }
}

impl Workbench {
    /// Runs a command of the project-wide tools; false when it is not one.
    pub(crate) fn run_project(&mut self, command: CommandId) -> bool {
        match command {
            CommandId::GoToFile => self.open_palette(crate::palette::Mode::Files),
            CommandId::FindInProject => self.open_project_search(),
            CommandId::ReplaceInProject => {
                self.open_project_search();
                self.project.search.replacing = true;
            }
            CommandId::ShowTours => self.show_tours(),
            CommandId::AddTourStep => self.tour_add_step(),
            CommandId::ShowWorkspaces if self.is_online() => {
                self.online_refuses(|t| t.ol_no_workspace);
            }
            CommandId::ShowWorkspaces => self.show_workspaces(),
            _ => return false,
        }
        true
    }

    /// Takes what the project-wide tools found.
    pub(crate) fn project_poll(&mut self) {
        self.poll_project();
        self.identity_poll();
        self.workspaces_poll();
    }
}

/// Draws the windows of the project-wide tools.
pub(crate) fn windows(
    wb: &mut Workbench,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) {
    crate::tours::window(wb, ctx, t, colors);
    crate::workspaces::window(wb, ctx, t, colors);
    crate::own::window(wb, ctx, t, colors);
}
