//! The application itself: the folder open, quitting, extensions and the
//! editor mode, the command palette, the windows that tell about VYRON
//! (about, guide, shortcuts, bug report, updates).

use crate::workbench::Workbench;
use vyron_core::CommandId;

impl Workbench {
    /// Runs a command of the application; false when it is not one.
    pub(crate) fn run_app(&mut self, command: CommandId) -> bool {
        match command {
            CommandId::CloseFolder => self.close_folder(),
            CommandId::TrustFolder => self.trust_folder(),
            CommandId::Quit => self.quit(),
            CommandId::ShowExtensions => self.show_extensions(),
            CommandId::ToggleNeovim => self.toggle_neovim(),
            CommandId::InstallExtension => {
                self.show_extensions();
                self.install_extension_from_folder();
            }
            CommandId::CommandPalette => self.open_palette(crate::palette::Mode::Commands),
            CommandId::About => self.about = true,
            CommandId::ShowGuide => {
                self.guide = match self.guide.take() {
                    // F1 again closes it.
                    Some(_) => None,
                    None => Some(Default::default()),
                }
            }
            CommandId::ReportBug => self.show_bug_report(),
            CommandId::CheckForUpdates => self.check_for_updates(),
            CommandId::ShowShortcuts => {
                self.guide = Some(crate::guide::GuideState {
                    topic: crate::guide::ALL,
                    focus: true,
                    ..Default::default()
                })
            }
            _ => return false,
        }
        true
    }
}
