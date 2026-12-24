//! The security domain: the defensive tools of VYRON (Security Scanner,
//! Decoder, Web Security Check, Security Lab, Security Toolkit, Secret
//! History, Threat Model), what they keep, their commands and their windows.

use crate::tool_host::{Each, Polls, Reads, Windows};
use crate::workbench::Workbench;
use vyron_core::{CommandId, Strings};
use vyron_panel::look::Palette;

/// What the security tools keep.
#[derive(Default)]
pub struct Security {
    /// Security Scanner: the weaknesses of the project's code.
    pub scanner: crate::security_scanner::SecurityScannerState,
    /// The Decoder.
    pub decoder: crate::decoder::DecoderState,
    /// The Web Security Check.
    pub web: crate::web_security::WebSecurityState,
    /// The Security Lab window.
    pub lab: crate::security_lab::SecurityLabState,
    /// The Security Toolkit window.
    pub toolkit: crate::security_toolkit::ToolkitState,
    /// Secret History: the secrets of the Git history.
    pub secret_history: crate::secret_history::SecretHistoryState,
    /// Threat Model: the STRIDE threat model written by the model.
    pub threat_model: crate::threat_model::ThreatModelState,
}

impl Workbench {
    /// Runs a command of the security domain; false when it is not one.
    pub(crate) fn run_security(&mut self, command: CommandId) -> bool {
        match command {
            CommandId::ShowSecurityScanner => self.show_tool(|w| &mut w.security.scanner),
            CommandId::ShowDecoder => self.show_tool(|w| &mut w.security.decoder),
            CommandId::ShowWebSecurity => self.show_tool(|w| &mut w.security.web),
            CommandId::ShowSecretHistory if self.online_keeps_from(command) => {}
            CommandId::ShowSecretHistory => self.show_tool(|w| &mut w.security.secret_history),
            CommandId::ShowThreatModel => self.show_tool(|w| &mut w.security.threat_model),
            CommandId::ShowSecurityLab => {
                // The address checked in Web Security, when none was typed.
                let web = self.security.web.url.trim();
                if self.security.lab.url.is_empty() && !web.is_empty() {
                    self.security.lab.url = web.to_owned();
                }
                self.show_tool(|w| &mut w.security.lab)
            }
            CommandId::ShowSecurityToolkit => self.security.toolkit.show(&self.security.lab.url),
            CommandId::ExportSbom => self.with_tool(
                |w| &mut w.understand.guardian,
                |g, host| g.export_sbom(host),
            ),
            _ => return false,
        }
        true
    }

    /// Takes what the security tools found.
    pub(crate) fn security_poll(&mut self) {
        tools(self, &mut Polls);
        // The state of the Toolkit is taken out while it works: the window
        // is its host.
        let mut toolkit = std::mem::take(&mut self.security.toolkit);
        toolkit.poll(self);
        self.security.toolkit = toolkit;
    }
}

/// The tools of the domain but the Toolkit, which is not one like them: it
/// draws over them.
pub(crate) fn tools(wb: &mut Workbench, each: &mut impl Each) {
    use CommandId as Id;
    use Reads::{Files, Git, Nothing};
    each.tool(wb, Id::ShowSecurityScanner, Files, |w| {
        &mut w.security.scanner
    });
    each.tool(wb, Id::ShowDecoder, Nothing, |w| &mut w.security.decoder);
    each.tool(wb, Id::ShowWebSecurity, Nothing, |w| &mut w.security.web);
    each.tool(wb, Id::ShowSecurityLab, Nothing, |w| &mut w.security.lab);
    each.tool(wb, Id::ShowSecretHistory, Git, |w| {
        &mut w.security.secret_history
    });
    each.tool(wb, Id::ShowThreatModel, Files, |w| {
        &mut w.security.threat_model
    });
}

/// The windows of the security tools that are open.
pub(crate) fn windows(
    wb: &mut Workbench,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) {
    tools(wb, &mut Windows { ctx, t, colors });
    toolkit_window(wb, ctx, t, colors);
}

/// The window of the Security Toolkit.
fn toolkit_window(wb: &mut Workbench, ctx: &egui::Context, t: &'static Strings, colors: &Palette) {
    if !wb.security.toolkit.open {
        return;
    }
    let mut state = std::mem::take(&mut wb.security.toolkit);
    let closed = crate::security_toolkit::window(&mut state, wb, ctx, t, colors);
    wb.security.toolkit = state;
    if closed {
        wb.focus_editor = true;
    }
}
