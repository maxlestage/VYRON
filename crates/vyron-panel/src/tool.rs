//! What every tool with a window of its own does, so that the window of
//! VYRON holds them all alike.

use crate::host::Host;
use crate::look::Palette;
use vyron_core::Strings;

/// A tool with a window of its own: it opens, takes what its work done
/// elsewhere found, and draws itself, asking the rest of the window through
/// [`Host`].
pub trait Tool: Default {
    /// Whether its window is open.
    fn is_open(&self) -> bool;
    /// Opens it, and reads what it needs of the project.
    fn show(&mut self, host: &mut dyn Host);
    /// Takes what its work done elsewhere found.
    fn poll(&mut self, _host: &mut dyn Host) {}
    /// Draws its window; `true` when the person closed it.
    fn window(
        &mut self,
        host: &mut dyn Host,
        ctx: &egui::Context,
        t: &'static Strings,
        colors: &Palette,
    ) -> bool;
}
