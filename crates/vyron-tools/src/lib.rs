//! The tools of VYRON that read a project and show what they found in a
//! window of their own. Each is a [`vyron_panel::tool::Tool`]: what it
//! needs of the rest of the window goes through [`vyron_panel::host::Host`].
//! Five of them keep here what they work out: [`logs`] (Log Lens), [`data`]
//! (Data Viewer), [`mod@env`] (Env Inspector), [`playground`] (Code Playground)
//! and [`ports`] (Port Monitor).

use egui::Color32;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::severity::Severity;
use vyron_panel::look::Palette;
use vyron_security::secrets::Secret;

pub mod build_flow;
pub mod changelog_writer;
pub mod code_playground;
pub mod code_radar;
pub mod color_studio;
pub mod data;
pub mod data_viewer;
pub mod decoder;
pub mod env;
pub mod env_inspector;
pub mod guardian;
pub mod hex_view;
pub mod hotspots;
pub mod knowledge;
pub mod log_lens;
pub mod logs;
pub mod observatory;
pub mod pipeline;
pub mod playground;
pub mod port_monitor;
pub mod ports;
pub mod project_graph;
pub mod regex_lab;
pub mod repo_weight;
pub mod secret_history;
pub mod security_lab;
pub mod security_scanner;
pub mod test_radar;
pub mod threat_model;
pub mod timeline;
pub mod unicode_guard;
pub mod web_security;
pub mod work_journal;

#[cfg(test)]
#[path = "../../vyron-panel/tests/stage/mod.rs"]
mod stage;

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
    use vyron_security::secrets::What;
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

/// The colour of a grade.
pub fn grade_colour(grade: char, colors: &Palette) -> Color32 {
    match grade {
        'A' => colors.success,
        'B' => vyron_panel::look::mix(colors.success, colors.warning, 0.5),
        'C' => colors.warning,
        'D' => vyron_panel::look::mix(colors.warning, colors.error, 0.5),
        _ => colors.error,
    }
}
