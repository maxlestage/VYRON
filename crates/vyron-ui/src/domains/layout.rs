//! The layout of the window: what the side bars and the bottom panel show,
//! the focus on the code alone, the "Open Editors" list, the breaks, and
//! the commands that change them.

use crate::workbench::{BottomView, Comfort, LeftView, RightView, Workbench};
use vyron_core::CommandId;

/// What the layout keeps.
pub struct Layout {
    /// What the left side bar shows.
    pub(crate) left: LeftView,
    /// What the right side bar shows.
    pub(crate) right: RightView,
    /// What the bottom panel shows.
    pub(crate) bottom: BottomView,
    /// Only the code is shown.
    pub focus: bool,
    /// To the next area of the window, or the previous one, once the page is
    /// drawn.
    pub(crate) step: Option<bool>,
    /// Whether the "Open Editors" part of the explorer is unfolded.
    pub(crate) open_editors: bool,
    /// Breaks and rest for the eyes.
    pub comfort: Comfort,
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            left: LeftView::Explorer,
            right: RightView::Outline,
            bottom: BottomView::Output,
            focus: false,
            step: None,
            open_editors: true,
            comfort: Comfort::default(),
        }
    }
}

impl Workbench {
    /// Runs a command of the layout; false when it is not one.
    pub(crate) fn run_layout(&mut self, command: CommandId) -> bool {
        match command {
            CommandId::ToggleLeftSidebar => self.change_settings(|s| s.layout.left_sidebar ^= true),
            CommandId::ToggleRightSidebar => {
                self.change_settings(|s| s.layout.right_sidebar ^= true)
            }
            CommandId::ToggleBottomPanel => self.change_settings(|s| s.layout.bottom_panel ^= true),
            CommandId::ShowOutline => {
                self.layout.right = RightView::Outline;
                if !self.config.settings.layout.right_sidebar {
                    self.change_settings(|s| s.layout.right_sidebar = true);
                }
            }
            CommandId::ToggleFocus => self.layout.focus = !self.layout.focus,
            CommandId::NextArea => self.layout.step = Some(true),
            CommandId::PreviousArea => self.layout.step = Some(false),
            CommandId::TakeBreak => self.start_break(),
            _ => return false,
        }
        true
    }
}
