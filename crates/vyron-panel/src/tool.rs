//! What every tool with a window of its own does, so that the window of
//! VYRON holds them all alike.

use crate::host::Host;
use crate::look::Palette;
use crate::unread::Unread;
use std::path::Path;
use vyron_core::Strings;

/// A tool with a window of its own: it opens, takes what its work done
/// elsewhere found, and draws itself, asking the rest of the window through
/// [`Host`].
pub trait Tool: Default {
    /// Whether its window is open.
    fn is_open(&self) -> bool;
    /// Opens it, and reads what it needs of the project.
    fn show(&mut self, host: &mut dyn Host);
    /// What it runs for the project, as the person knows it (a command, or its
    /// own name): [`Tool::leave`] stops it, unless it is still in
    /// [`Tool::away`] after, and the window says so.
    fn at_work(&self, _t: &'static Strings) -> Option<String> {
        None
    }
    /// What it still runs for a project the person left, as they know it.
    fn away(&self, _left: &Path) -> Option<String> {
        None
    }
    /// The person leaves the project `left`, for another one or for none:
    /// the tool stops what it does for it and forgets what it holds of it,
    /// its window open or not. What was already finished was just taken
    /// ([`Tool::poll`]); what must be finished goes on, and names `left`
    /// when it speaks. Nothing here waits nor reads a file. A tool that is
    /// tied to no project says so in an empty body.
    fn leave(&mut self, host: &mut dyn Host, left: &Path);
    /// Closes its window: the project open does not have what it reads. A
    /// tool that still finishes something keeps it.
    fn close(&mut self) {
        *self = Self::default();
    }
    /// Takes what its work done elsewhere found.
    fn poll(&mut self, _host: &mut dyn Host) {}
    /// What its last reading of the project left out, for a tool that reads
    /// it: its window says so. None for a tool that reads nothing of it.
    fn unread(&self) -> Option<&Unread> {
        None
    }
    /// Draws its window; `true` when the person closed it.
    fn window(
        &mut self,
        host: &mut dyn Host,
        ctx: &egui::Context,
        t: &'static Strings,
        colors: &Palette,
    ) -> bool;
}
