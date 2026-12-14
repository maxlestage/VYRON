//! The tools of VYRON that read a project and show what they found in a
//! window of their own. Each is a [`vyron_panel::tool::Tool`]: what it
//! needs of the rest of the window goes through [`vyron_panel::host::Host`].

use egui::Color32;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_insight::assist::Severity;
use vyron_insight::secrets::Secret;
use vyron_panel::look::Palette;

pub mod changelog_writer;
pub mod color_studio;
pub mod env_inspector;
pub mod hotspots;
pub mod knowledge;
pub mod port_monitor;
pub mod repo_weight;
pub mod secret_history;
pub mod threat_model;
pub mod unicode_guard;

/// The colour of a severity.
pub fn severity_colour(s: Severity, colors: &Palette) -> Color32 {
    match s {
        Severity::High => colors.error,
        Severity::Medium => colors.warning,
        Severity::Low => colors.info,
    }
}

/// What a secret is, in the language of the interface.
pub fn secret_name(s: &Secret, t: &Strings) -> String {
    use vyron_insight::secrets::What;
    match s.what {
        What::Key => fill(t.rd_key, &[&s.service]),
        What::Token => fill(t.rd_token, &[&s.service]),
        What::Webhook => fill(t.rd_webhook, &[&s.service]),
        What::PrivateKey => t.rd_private_key.to_owned(),
        What::PasswordInUrl => t.rd_password_url.to_owned(),
        What::PasswordInClear => t.rd_password_clear.to_owned(),
        What::Jwt => t.rd_jwt.to_owned(),
    }
}
