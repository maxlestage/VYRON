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

pub mod agent_files;
pub mod ai_journal;
pub mod build_center;
pub mod build_flow;
pub mod changelog_writer;
pub mod code_playground;
pub mod code_radar;
pub mod color_studio;
pub mod data;
pub mod data_viewer;
pub mod decoder;
pub mod dev_container;
pub mod env;
pub mod env_inspector;
pub mod guardian;
pub mod hex_view;
pub mod hotspots;
pub mod knowledge;
pub mod log_lens;
pub mod logs;
mod measured;
pub mod observatory;
pub mod pipeline;
pub mod playground;
pub mod port_monitor;
pub mod ports;
pub mod processes;
pub mod project_graph;
pub mod regex_lab;
pub mod repo_weight;
pub mod reviews;
pub mod secret_history;
pub mod security_lab;
pub mod security_scanner;
pub mod team;
pub mod test_radar;
pub mod threat_model;
pub mod timeline;
pub mod unicode_guard;
pub mod web_security;
pub mod work_journal;
pub mod workflows;

#[cfg(test)]
mod in_part;
mod rewrite;
pub use rewrite::{say_written, written_and_left};
#[cfg(test)]
#[path = "../../vyron-forge/tests/fake/mod.rs"]
#[allow(dead_code)]
mod fake_forge;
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

#[cfg(test)]
mod tests {
    use crate::stage::Stage;
    use std::sync::{Arc, Mutex};
    use vyron_panel::fake::Fake;
    use vyron_panel::tool::Tool;

    /// A tool without a project, which says to open one and nothing of the
    /// dependencies.
    fn without_a_project<T: Tool + 'static>() -> Stage<T> {
        let stage = Stage::<T>::open(Fake::default());
        stage.assert_shows(&["Open a project folder first."]);
        stage.assert_hides(&["dependencies"]);
        stage
    }

    /// The same, and the name of its refresh button.
    fn refreshed<T: Tool + 'static>() -> String {
        let mut stage = without_a_project::<T>();
        // The name of what is clicked, as a screen reader says it.
        let name = Arc::new(Mutex::new(String::new()));
        let kept = name.clone();
        let look = move |ui: &mut egui::Ui| {
            ui.ctx().output(|o| {
                for event in &o.events {
                    if let egui::output::OutputEvent::Clicked(info) = event {
                        *kept.lock().unwrap() = info.label.clone().unwrap_or_default();
                    }
                }
            });
        };
        stage.ctx().on_end_pass("clicked", Arc::new(look));
        stage.click(vyron_panel::icons::REFRESH);
        name.lock().unwrap().clone()
    }

    #[test]
    fn a_tool_without_a_project_does_not_speak_of_dependencies() {
        // It has no refresh button.
        without_a_project::<crate::test_radar::TestRadarState>();
        for (tool, refresh) in [
            (
                "changelog_writer",
                refreshed::<crate::changelog_writer::ChangelogState>(),
            ),
            ("code_radar", refreshed::<crate::code_radar::RadarState>()),
            (
                "color_studio",
                refreshed::<crate::color_studio::ColorStudioState>(),
            ),
            (
                "env_inspector",
                refreshed::<crate::env_inspector::EnvInspectorState>(),
            ),
            ("hotspots", refreshed::<crate::hotspots::HotspotsState>()),
            ("knowledge", refreshed::<crate::knowledge::KnowledgeState>()),
            ("pipeline", refreshed::<crate::pipeline::PipelineState>()),
            (
                "project_graph",
                refreshed::<crate::project_graph::GraphState>(),
            ),
            (
                "repo_weight",
                refreshed::<crate::repo_weight::RepoWeightState>(),
            ),
            (
                "security_scanner",
                refreshed::<crate::security_scanner::SecurityScannerState>(),
            ),
            (
                "unicode_guard",
                refreshed::<crate::unicode_guard::UnicodeGuardState>(),
            ),
        ] {
            assert_eq!(refresh, "Read again", "{tool}");
        }
    }
}
