//! The tabs: the ones closed and how to open them again, their closing one
//! after the other, the order they were used in and `Ctrl+Tab`, and their
//! commands.

use crate::workbench::{ClosedTab, Workbench};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use vyron_core::CommandId;
use vyron_filesystem::DocumentId;

/// What the tabs keep.
#[derive(Default)]
pub struct Tabs {
    /// The tabs to close once they are saved.
    pub(crate) closing_after_save: HashSet<DocumentId>,
    /// Tabs to close one after the other, asking about their changes.
    pub(crate) close_queue: VecDeque<DocumentId>,
    /// The tabs closed, the last one last.
    pub(crate) closed: Vec<ClosedTab>,
    /// When each tab was last shown, by its document: the tab used the
    /// longest ago closes first past the limit of tabs.
    pub(crate) tab_use: HashMap<DocumentId, u64>,
    /// The clock of `tab_use`.
    pub(crate) use_clock: u64,
    /// The number of the last closing: the tabs closed together share it.
    pub(crate) close_group: u64,
    /// The closing of several tabs under way, while it asks about changes.
    pub(crate) many_group: Option<u64>,
    /// The tabs being opened again, to put back in their place in turn.
    pub(crate) reopen_queue: VecDeque<ClosedTab>,
    /// The tab to show once they are all back.
    pub(crate) reopen_show: Option<PathBuf>,
    /// `Ctrl+Tab`: the tabs in the order they were used.
    pub(crate) switcher: crate::tab_switcher::TabSwitcher,
}

impl Workbench {
    /// Runs a command of the tabs; false when it is not one.
    pub(crate) fn run_tabs(&mut self, command: CommandId) -> bool {
        if self.online_run_tabs(command) {
            return true;
        }
        let active = self.active;
        match command {
            CommandId::CloseTab => {
                if let Some(i) = active {
                    self.close(i);
                }
            }
            CommandId::CloseOtherTabs
            | CommandId::CloseSavedTabs
            | CommandId::CloseAllTabs
            | CommandId::CloseTabsToRight
            | CommandId::CloseTabsToLeft => {
                let ids = self.tabs_to_close(command, active);
                self.close_many(ids);
            }
            CommandId::TogglePinTab => {
                if let Some(i) = active {
                    self.toggle_pin(i);
                }
            }
            CommandId::MoveTabLeft | CommandId::MoveTabRight => {
                if let Some(i) = active {
                    let to = if command == CommandId::MoveTabLeft {
                        i.checked_sub(1)
                    } else {
                        Some(i + 1)
                    };
                    if let Some(to) = to {
                        self.move_tab(i, to);
                        self.remember_session();
                    }
                }
            }
            CommandId::GoToTab1
            | CommandId::GoToTab2
            | CommandId::GoToTab3
            | CommandId::GoToTab4
            | CommandId::GoToTab5
            | CommandId::GoToTab6
            | CommandId::GoToTab7
            | CommandId::GoToTab8
            | CommandId::GoToLastTab => {
                let tabs = self.docs.len();
                let place = match command {
                    CommandId::GoToTab1 => 0,
                    CommandId::GoToTab2 => 1,
                    CommandId::GoToTab3 => 2,
                    CommandId::GoToTab4 => 3,
                    CommandId::GoToTab5 => 4,
                    CommandId::GoToTab6 => 5,
                    CommandId::GoToTab7 => 6,
                    CommandId::GoToTab8 => 7,
                    _ => tabs.saturating_sub(1),
                };
                if place < tabs {
                    self.activate(place);
                }
            }
            CommandId::NextTab | CommandId::PreviousTab => {
                if let Some(i) = active {
                    let n = self.docs.len();
                    let next = if command == CommandId::NextTab {
                        (i + 1) % n
                    } else {
                        (i + n - 1) % n
                    };
                    self.activate(next);
                }
            }
            CommandId::ReopenClosedTab => self.reopen_closed(),
            CommandId::ReopenAllClosedTabs => self.reopen_all_closed(),
            CommandId::SortTabsByName | CommandId::SortTabsByFolder | CommandId::SortTabsByType => {
                self.sort_tabs(command)
            }
            CommandId::ForgetClosedTabs => self.forget_closed(),
            CommandId::ReopenClosedTabFrom => self.open_palette(crate::palette::Mode::Closed),
            _ => return false,
        }
        true
    }
}
