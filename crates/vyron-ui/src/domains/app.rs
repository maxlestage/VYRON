//! The application itself: the folder open, quitting, extensions and the
//! editor mode, the command palette, the windows that tell about VYRON
//! (about, guide, shortcuts, bug report, updates).

use crate::workbench::Workbench;
use vyron_core::CommandId;

/// What VYRON itself keeps.
pub struct App {
    /// The extensions: those installed, the catalog, a command running.
    pub(crate) extensions: crate::extensions::Extensions,
    /// Neovim as the editor, when the user asks for it.
    pub(crate) nvim: crate::nvim::NvimState,
    /// A bug report for VYRON being written.
    pub bug_report: crate::bug_report::BugReportState,
    /// The updates of VYRON.
    pub updates: crate::updates::UpdatesState,
    /// The command palette, while it is open.
    pub(crate) palette: Option<crate::palette::PaletteState>,
    /// The guide (F1), while it is open.
    pub(crate) guide: Option<crate::guide::GuideState>,
    /// The first tip shown on the welcome screen.
    pub(crate) tip: usize,
    /// The window about VYRON is open.
    pub(crate) about: bool,
    /// What waits for an answer before going on.
    pub(crate) confirm: Option<crate::workbench::Confirm>,
    /// A web address to open in the browser at the next frame.
    pub(crate) open_url: Option<String>,
    /// The time of the frames, with `layout.frame_times`.
    pub(crate) frames: crate::frames::FrameTimes,
    /// The processor time of the frame before, as the window told it.
    pub(crate) frame_cpu: Option<f32>,
    /// What calls the person back when they are in another window.
    pub(crate) called: crate::called::Called,
    /// What goes on, for the console of the person.
    pub(crate) afar: crate::afar::Afar,
    /// When the window was last drawn.
    pub(crate) drawn: crate::unseen::Drawn,
    /// The title of the window, as last set.
    pub(crate) title: String,
    /// VYRON quits once everything is saved.
    pub(crate) quit_after_save: bool,
    /// VYRON closes: no more questions.
    pub(crate) closing: bool,
    /// The window was asked to close, and waits for the files being written.
    pub(crate) closes_after_writes: bool,
    /// The window was asked to close.
    pub(crate) close_sent: bool,
    /// Whether a folder must be trusted before git and its language
    /// servers run.
    pub(crate) trust_folders: bool,
    /// What puts up a wall around the commands of the agent in a copy.
    pub(crate) wall: Option<std::path::PathBuf>,
    /// The folder open is not trusted: nothing it holds runs.
    pub(crate) restricted: bool,
    /// The folders opened and not trusted, those of the launches before
    /// too: what they hold does not run, once they are closed either.
    pub(crate) refused: Vec<std::path::PathBuf>,
    /// How far the trust in the folder open goes.
    pub(crate) opened: crate::trust::Opened,
    /// The work of an external agent the person accepted to lose, to quit.
    pub(crate) agent_left: Option<crate::external::Loss>,
    /// The person asked to leave while files were being written for an agent.
    pub(crate) agent_leave: Option<crate::external::Leave>,
}

impl App {
    /// VYRON as it starts.
    pub(crate) fn new(
        extensions: crate::extensions::Extensions,
        updates: crate::updates::UpdatesState,
        trust_folders: bool,
        wall: Option<std::path::PathBuf>,
    ) -> App {
        App {
            extensions,
            nvim: Default::default(),
            bug_report: Default::default(),
            updates,
            palette: None,
            guide: None,
            tip: 0,
            about: false,
            confirm: None,
            open_url: None,
            frames: Default::default(),
            frame_cpu: None,
            called: Default::default(),
            afar: Default::default(),
            drawn: Default::default(),
            title: String::new(),
            quit_after_save: false,
            closing: false,
            closes_after_writes: false,
            close_sent: false,
            trust_folders,
            wall,
            restricted: false,
            refused: Vec::new(),
            opened: crate::trust::Opened::new(),
            agent_left: None,
            agent_leave: None,
        }
    }
}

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
            CommandId::About => self.app.about = true,
            CommandId::ShowGuide => {
                self.app.guide = match self.app.guide.take() {
                    // F1 again closes it.
                    Some(_) => None,
                    None => Some(Default::default()),
                }
            }
            CommandId::ReportBug => self.show_bug_report(),
            CommandId::CheckForUpdates => self.check_for_updates(),
            CommandId::ShowShortcuts => {
                self.app.guide = Some(crate::guide::GuideState {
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
