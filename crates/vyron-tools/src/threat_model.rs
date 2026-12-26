//! Threat Model: VYRON reads the project (its languages, manifests,
//! containers, routes, the places that touch authentication or the system,
//! what the Security Scanner found), secret values masked, and the model
//! writes its STRIDE threat model. Each threat has its part of the system
//! and its defence; the model is saved as `THREAT_MODEL.md`, a checklist
//! for the team.

use crate::severity_colour;
use egui::{Frame, Margin, RichText, ScrollArea, Ui};
use std::path::PathBuf;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_core::severity::Severity;
use vyron_panel::ai_job::AiJob;
use vyron_panel::ai_job::writing;
use vyron_panel::chrome::primary;
use vyron_panel::host::Host;
use vyron_panel::look::{Palette, mix};
use vyron_panel::modal::{self, chip};
use vyron_panel::task::{self, Task};
use vyron_panel::tool::Tool;
use vyron_panel::unread::Unread;
use vyron_security::threat::{self, Brief, Stride, Threat};

/// The Threat Model window; `true` when the person closed it.
#[derive(Default)]
pub struct ThreatModelState {
    /// Whether it is open.
    pub open: bool,
    /// The project read.
    pub root: Option<PathBuf>,
    /// What was told to the model.
    pub brief: Option<Brief>,
    /// What the model answers.
    pub ai: Option<AiJob>,
    /// The threats of the answer.
    pub threats: Vec<Threat>,
    /// The family shown alone, if one is picked.
    pub only: Option<Stride>,
    /// Whether the brief is shown.
    pub show_brief: bool,
    read: bool,
    job: Option<Task<Brief>>,
    /// What the last reading of the project left out.
    unread: Unread,
}

impl ThreatModelState {
    /// Whether the project is being read.
    pub fn reading(&self) -> bool {
        self.job.is_some()
    }
}

/// The name of a family, in the language of the interface.
pub fn family(s: Stride, t: &Strings) -> (&'static str, &'static str) {
    match s {
        Stride::Spoofing => (t.tm_s, t.tm_s_help),
        Stride::Tampering => (t.tm_t, t.tm_t_help),
        Stride::Repudiation => (t.tm_r, t.tm_r_help),
        Stride::InformationDisclosure => (t.tm_i, t.tm_i_help),
        Stride::DenialOfService => (t.tm_d, t.tm_d_help),
        Stride::ElevationOfPrivilege => (t.tm_e, t.tm_e_help),
    }
}

impl ThreatModelState {
    /// Opens Threat Model.
    fn show_threat_model(&mut self, host: &mut dyn Host) {
        let root = host.root();
        let t = host.strings();
        let Some(root) = root else {
            self.open = false;
            host.say(Level::Info, t.tm_no_folder.to_owned());
            return;
        };
        if Some(&root) != self.root.as_ref() {
            *self = ThreatModelState::default();
        }
        self.root = Some(root);
        self.open = true;
    }

    /// Reads the project, then asks the model.
    fn build_threat_model(&mut self, host: &mut dyn Host) {
        // The work before is told to stop.
        self.job = None;
        let Some(root) = self.root.clone() else {
            return;
        };
        let exclude = host.exclude();
        self.unread = host.unread();
        self.job = Some(Task::spawn(
            "vyron-threat-model",
            &host.repaint(),
            move |w| threat::brief(&root, &exclude, w.stop_flag()),
        ));
        self.ai = None;
        self.threats.clear();
        self.read = false;
    }

    /// Takes the brief (and sends it), and what the model answers.
    fn threat_model_poll(&mut self, host: &mut dyn Host) {
        if let Some(mut brief) = task::take(&mut self.job, host, |t| t.tm_title) {
            let t = host.strings();
            let name = self
                .root
                .as_ref()
                .and_then(|r| r.file_name())
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            // The model must not take what is missing for what is safe.
            if let Some(left_out) = self.unread.text(t) {
                brief.text.push_str(&format!("\n\n{left_out}\n"));
            }
            let question = fill(t.tm_question, &[&name, &brief.text]);
            self.brief = Some(brief);
            let job = host.ask_ai(t.tm_ai_system, question);
            self.ai = Some(job);
        }
        let m = &mut *self;
        if let Some(job) = &mut m.ai {
            job.poll();
            if job.done && !m.read {
                m.read = true;
                m.threats = threat::parse(&job.answer);
            }
        }
    }

    /// Writes `THREAT_MODEL.md` at the root of the project, and opens it.
    fn save_threat_model(&mut self, host: &mut dyn Host) {
        let t = host.strings();
        let Some(root) = self.root.clone() else {
            return;
        };
        let name = root
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let z = jiff::Timestamp::from_second(now)
            .unwrap_or(jiff::Timestamp::UNIX_EPOCH)
            .to_zoned_datetime(jiff::tz::TimeZone::system());
        let date = format!("{:04}-{:02}-{:02}", z.year(), z.month(), z.day());
        let mut text = threat::markdown(&name, &self.threats, &date);
        // In English, like the page: its readers do not see this window.
        if let Some(left_out) = self.unread.text(vyron_core::Locale::En.strings()) {
            text.push_str(&format!("\n> {left_out}\n"));
        }
        if let Some(job) = &self.ai {
            text.push_str("\n---\n\n");
            text.push_str(&job.answer);
            text.push('\n');
        }
        let path = root.join("THREAT_MODEL.md");
        if host.keeps_from_writing(&path) {
            return;
        }
        match host.write(&root, &path, text.as_bytes()) {
            Ok(()) => {
                host.say(
                    Level::Info,
                    fill(t.tm_saved, &[&vyron_core::paths::readable(&path)]),
                );
                self.open = false;
                host.open_file(path, 0, 0);
            }
            Err(e) => host.say(Level::Error, fill(t.tm_save_failed, &[&e])),
        }
    }
}

impl Tool for ThreatModelState {
    fn is_open(&self) -> bool {
        self.open
    }

    fn unread(&self) -> Option<&Unread> {
        Some(&self.unread)
    }

    fn show(&mut self, host: &mut dyn Host) {
        self.show_threat_model(host);
    }

    fn leave(&mut self, _host: &mut dyn Host, _left: &std::path::Path) {
        // What was read is not sent to the model any more.
        *self = ThreatModelState {
            open: self.open,
            ..ThreatModelState::default()
        };
    }

    fn poll(&mut self, host: &mut dyn Host) {
        self.threat_model_poll(host);
    }

    fn window(
        &mut self,
        host: &mut dyn Host,
        ctx: &egui::Context,
        t: &'static Strings,
        colors: &Palette,
    ) -> bool {
        window(self, host, ctx, t, colors)
    }
}

#[derive(Default)]
struct Asked {
    build: bool,
    save: bool,
    open: Option<(PathBuf, usize)>,
}

/// The Threat Model window; `true` when the person closed it.
fn window(
    me: &mut ThreatModelState,
    host: &mut dyn Host,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) -> bool {
    if !me.open {
        return false;
    }
    let mut closed = false;
    let answer = host.answer_view();
    let mut asked = Asked::default();
    let subtitle = match &me.brief {
        Some(b) => fill(t.tm_summary, &[&b.files, &b.routes.len(), &b.sensitive]),
        None => String::new(),
    };
    let m = &mut *me;
    let header = modal::show(
        ctx,
        "vyron-threat-model",
        t,
        colors,
        (vyron_panel::icons::SHIELD, t.tm_title, &subtitle),
        (1100.0, 820.0),
        None,
        |ui| {
            ui.label(
                RichText::new(t.tm_intro)
                    .size(12.0)
                    .color(colors.text_muted),
            );
            ui.add_space(6.0);
            let busy = m.reading() || writing(m.ai.as_ref());
            ui.horizontal(|ui| {
                if primary(
                    ui,
                    !busy,
                    format!("{}  {}", vyron_panel::icons::SPARKLE, t.tm_build),
                    colors,
                ) {
                    asked.build = true;
                }
                if m.reading() {
                    vyron_panel::spinner::spinner(ui);
                    ui.label(RichText::new(t.tm_reading).color(colors.text_muted));
                }
                if !m.threats.is_empty()
                    && ui
                        .add_enabled(
                            !busy,
                            egui::Button::new(format!(
                                "{}  {}",
                                vyron_panel::icons::SAVE,
                                t.tm_save
                            )),
                        )
                        .clicked()
                {
                    asked.save = true;
                }
                if m.brief.is_some() {
                    ui.checkbox(&mut m.show_brief, t.tm_show_brief);
                }
            });
            ui.add_space(8.0);
            if !m.threats.is_empty() {
                grid(ui, &m.threats, &mut m.only, t, colors);
                ui.add_space(8.0);
            }
            ScrollArea::vertical()
                .id_salt("vyron-threat-model")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if m.show_brief
                        && let Some(b) = &m.brief
                    {
                        Frame::new()
                            .fill(colors.background)
                            .corner_radius(6)
                            .inner_margin(Margin::same(8))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(
                                    RichText::new(&b.text)
                                        .monospace()
                                        .size(11.0)
                                        .color(colors.text_muted),
                                );
                            });
                        ui.add_space(8.0);
                    }
                    if m.threats.is_empty() {
                        if let Some(job) = &m.ai {
                            answer(ui, job, t, colors);
                        }
                        return;
                    }
                    for th in m
                        .threats
                        .iter()
                        .filter(|th| m.only.is_none_or(|o| o == th.kind))
                    {
                        if let Some(place) = row(ui, th, t, colors) {
                            asked.open = Some(place);
                        }
                    }
                });
        },
    );
    if asked.build {
        me.build_threat_model(host);
    }
    if asked.save {
        me.save_threat_model(host);
        return false;
    }
    if let Some((path, line)) = asked.open
        && let Some(root) = me.root.clone()
    {
        me.open = false;
        host.open_file(root.join(path), line.saturating_sub(1), 0);
        return false;
    }
    if header.close {
        // The work before is told to stop.
        me.job = None;
        me.open = false;
        closed = true;
    }
    closed
}

/// The six families: how many threats each, the gravest colour; a click
/// shows one alone.
fn grid(ui: &mut Ui, threats: &[Threat], only: &mut Option<Stride>, t: &Strings, colors: &Palette) {
    ui.columns(6, |cols| {
        for (ui, s) in cols.iter_mut().zip(Stride::ALL) {
            let mine: Vec<&Threat> = threats.iter().filter(|th| th.kind == s).collect();
            let worst = mine.iter().map(|th| th.severity).min();
            let colour = worst.map_or(colors.success, |w| severity_colour(w, colors));
            let picked = *only == Some(s);
            let (name, help) = family(s, t);
            let response = Frame::new()
                .fill(mix(
                    colors.surface,
                    colour,
                    if picked { 0.22 } else { 0.08 },
                ))
                .stroke(egui::Stroke::new(if picked { 1.5 } else { 0.0 }, colour))
                .corner_radius(8)
                .inner_margin(Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(s.letter().to_string())
                                .size(24.0)
                                .strong()
                                .color(colour),
                        );
                        ui.label(
                            RichText::new(mine.len().to_string())
                                .size(18.0)
                                .color(colors.text),
                        );
                    });
                    ui.label(RichText::new(name).size(11.0).color(colors.text_muted));
                })
                .response
                .interact(egui::Sense::click())
                .on_hover_text(help)
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if response.clicked() {
                *only = if picked { None } else { Some(s) };
            }
        }
    });
}

fn row(ui: &mut Ui, th: &Threat, t: &Strings, colors: &Palette) -> Option<(PathBuf, usize)> {
    let colour = severity_colour(th.severity, colors);
    let label = match th.severity {
        Severity::High => t.ax_high,
        Severity::Medium => t.ax_medium,
        Severity::Low => t.ax_low,
    };
    let response = Frame::new()
        .fill(mix(colors.surface, colour, 0.06))
        .corner_radius(6)
        .inner_margin(Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                chip(ui, &th.kind.letter().to_string(), colors.accent, colors)
                    .on_hover_text(family(th.kind, t).0);
                chip(ui, label, colour, colors);
                if !th.component.is_empty() {
                    ui.label(RichText::new(&th.component).strong().color(colors.text));
                }
                ui.add(egui::Label::new(RichText::new(&th.threat).color(colors.text)).wrap());
            });
            if !th.defence.is_empty() {
                ui.horizontal_top(|ui| {
                    ui.label(RichText::new(vyron_panel::icons::SHIELD).color(colors.success));
                    ui.add(
                        egui::Label::new(
                            RichText::new(&th.defence)
                                .size(12.0)
                                .color(colors.text_muted),
                        )
                        .wrap(),
                    );
                });
            }
            if let Some((p, l)) = &th.place {
                ui.label(
                    RichText::new(format!("{}:{l}", p.display()))
                        .monospace()
                        .size(11.0)
                        .color(colors.accent),
                );
            }
        })
        .response;
    let place = th.place.clone()?;
    let response = response
        .interact(egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    response.clicked().then_some(place)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::{self, Folder, Stage};
    use vyron_panel::fake::Fake;

    #[test]
    fn the_threats_are_sorted_by_family_lead_to_the_code_and_are_saved() {
        let secret = format!("ghp_{}", "A1b2C3d4E5".repeat(4));
        let folder = Folder::with(&[
            (
                "server.js",
                "const app = express();\napp.post(\"/login\", (req, res) => {\n  check(req.body.password);\n});\napp.get(\"/health\", ok);\n",
            ),
            ("lib/sum.js", "export const sum = (a, b) => a + b;\n"),
            (
                "docker-compose.yml",
                &format!("services:\n  API_TOKEN: {secret}\n"),
            ),
        ]);
        let mut host = Fake::on(&folder.0);
        host.answer = "Here is the model.\n\
            - [T] [low] cart — prices are changed in the browser — read them again on the server\n\
            - [S] [high] login — passwords are tried one after the other — limit the tries (server.js:2)\n\
            - [S] [medium] session — a cookie is stolen — mark it HttpOnly\n"
            .to_owned();
        let mut stage = Stage::<ThreatModelState>::open(host);
        stage.assert_hides(&["Spoofing", "Save THREAT_MODEL.md"]);
        stage.click("Build the threat model");
        stage.wait(|p| !p.view.threats.is_empty());
        stage.assert_shows(&["2 files · 2 routes · 1 sensitive files"]);
        let texts = stage.texts().join("\n");
        assert!(
            texts.contains("S\n2\nSpoofing\nT\n1\nTampering\nR\n0\nRepudiation\n"),
            "{texts}"
        );
        stage.assert_shows(&["passwords are tried", "limit the tries", "server.js:2"]);

        // What was sent is shown, without the secret.
        assert!(!stage.host().asked[0].contains(&secret));
        stage.click("See what was sent");
        stage.assert_shows(&["- POST /login  (server.js:2)", "  API_TOKEN: ***"]);
        assert!(!stage.shows(&secret));
        stage.click("See what was sent");

        // A family alone, then all of them again.
        stage.click("Tampering");
        stage.assert_shows(&["prices are changed"]);
        stage.assert_hides(&["passwords are tried", "a cookie is stolen"]);
        stage.click("Tampering");
        stage.assert_shows(&["prices are changed", "a cookie is stolen"]);

        stage.click("server.js:2");
        assert_eq!(
            stage.host().places,
            [(folder.0.join("server.js"), 1, 0)],
            "the line, from 0"
        );
        assert!(!stage.view().open);

        // Opened again, the threats are still there to be saved.
        stage.wait(|p| {
            p.view.show(&mut p.host);
            true
        });
        stage.click("Save THREAT_MODEL.md");
        let file = folder.0.join("THREAT_MODEL.md");
        let saved = std::fs::read_to_string(&file).unwrap();
        assert!(
            saved.contains("| S | Spoofing | 1 | 1 | 0 |\n| T | Tampering | 0 | 0 | 1 |\n"),
            "{saved}"
        );
        assert!(saved.contains(
            "- [ ] **high** **login** — passwords are tried one after the other (`server.js:2`)\n  - Defence: limit the tries\n"
        ));
        assert_eq!(stage.host().opened.last(), Some(&file));
    }

    #[test]
    fn a_project_left_is_not_sent_to_the_model() {
        let first = Folder::with(&[("server.js", "app.post(\"/login\", ok);\n")]);
        let second = Folder::with(&[]);
        for next in [Some(second.0.as_path()), None] {
            for open in [true, false] {
                let mut stage = Stage::<ThreatModelState>::open(Fake::on(&first.0));
                let brief = threat::brief(&first.0, &Default::default(), &Default::default());
                let (job, held) = stage::held(brief);
                stage.view().job = Some(job);
                stage.view().open = open;
                stage.goes_to(next);
                held.go();
                stage.draw();
                assert!(
                    stage.host().asked.is_empty(),
                    "it was sent: {next:?} {open}"
                );
                assert!(stage.view().brief.is_none());
                assert_eq!(stage.view().is_open(), open && next.is_some());
            }
        }
    }
}
