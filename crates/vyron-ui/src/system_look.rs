//! The theme that follows the system: dark when it is dark, light when it is
//! light.

use crate::Workbench;
use std::sync::Arc;
use vyron_panel::task::{Ended, Task, Worker};
use vyron_settings::ThemeKind;

/// What asks the desktop whether it is dark, where the window is not told.
/// It can wait for the answer: it is called on a thread of its own.
pub type AskDesktop = Arc<dyn Fn() -> Option<ThemeKind> + Send + Sync>;

/// What the system says of its look.
#[derive(Default)]
pub(crate) struct SystemLook {
    /// What it said last; `None` when it does not say.
    pub(crate) kind: Option<ThemeKind>,
    /// Who to ask, where the window is not told.
    pub(crate) ask: Option<AskDesktop>,
    asking: Option<Task<Option<ThemeKind>, ()>>,
    /// The window had the focus at the last frame, and the desktop was asked.
    asked: bool,
}

impl SystemLook {
    /// The desktop was asked, and did not answer yet.
    pub(crate) fn is_busy(&self) -> bool {
        self.asking.is_some()
    }
}

impl Workbench {
    /// Reads what the system says, before the look is applied. The desktop
    /// is asked when VYRON starts to follow it, then each time the window
    /// comes back: its settings are changed in another one.
    pub(crate) fn system_look_poll(&mut self, ctx: &egui::Context) {
        let look = &mut self.config.system;
        if !self.config.settings.appearance.follow_system {
            look.asked = false;
            return;
        }
        let Some(ask) = &look.ask else {
            look.kind = ctx.system_theme().map(|theme| match theme {
                egui::Theme::Dark => ThemeKind::Dark,
                egui::Theme::Light => ThemeKind::Light,
            });
            return;
        };
        if let Some(ended) = look.asking.as_mut().and_then(Task::poll) {
            look.asking = None;
            look.kind = match ended {
                Ended::Done(said) => said,
                Ended::Lost => None,
            };
        }
        let focused = ctx.input(|i| i.viewport().focused).unwrap_or(true);
        if focused && !look.asked && look.asking.is_none() {
            let ask = ask.clone();
            look.asking = Some(Task::spawn(
                "vyron-system-look",
                &self.repaint,
                move |_: &Worker<()>| ask(),
            ));
        }
        look.asked = focused;
    }
}
