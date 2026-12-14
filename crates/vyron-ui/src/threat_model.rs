//! Threat Model: VYRON reads the project (its languages, manifests,
//! containers, routes, the places that touch authentication or the system,
//! what the Security Scanner found), secret values masked, and the model
//! writes its STRIDE threat model. Each threat has its part of the system
//! and its defence; the model is saved as `THREAT_MODEL.md`, a checklist
//! for the team.

use crate::ai_job::AiJob;
use crate::ai_tools::{answer, primary, severity_colour, writing};
use crate::look::{Palette, mix};
use crate::modal::{self, chip};
use crate::workbench::Workbench;
use egui::{Frame, Margin, RichText, ScrollArea, Ui};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_insight::assist::Severity;
use vyron_insight::threat::{self, Brief, Stride, Threat};

/// The Threat Model window.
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
    job: Option<(Receiver<Brief>, Arc<AtomicBool>)>,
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

impl Workbench {
    /// Opens Threat Model.
    pub(crate) fn show_threat_model(&mut self) {
        let root = self.tree.as_ref().map(|t| t.root().to_path_buf());
        let t = self.strings();
        let Some(root) = root else {
            self.say(Level::Info, t.tm_no_folder.to_owned());
            return;
        };
        if Some(&root) != self.threat_model.root.as_ref() {
            self.threat_model = ThreatModelState::default();
        }
        self.threat_model.root = Some(root);
        self.threat_model.open = true;
    }

    /// Reads the project, then asks the model.
    fn build_threat_model(&mut self) {
        if let Some((_, cancel)) = self.threat_model.job.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        let Some(root) = self.threat_model.root.clone() else {
            return;
        };
        let exclude = self.exclude.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        let repaint = self.repaint.clone();
        std::thread::Builder::new()
            .name("vyron-threat-model".into())
            .spawn(move || {
                let _ = tx.send(threat::brief(&root, &exclude, &stop));
                if let Some(ctx) = repaint.get() {
                    ctx.request_repaint();
                }
            })
            .ok();
        self.threat_model.job = Some((rx, cancel));
        self.threat_model.ai = None;
        self.threat_model.threats.clear();
        self.threat_model.read = false;
    }

    /// Takes the brief (and sends it), and what the model answers.
    pub(crate) fn threat_model_poll(&mut self) {
        if let Some((rx, _)) = &self.threat_model.job
            && let Ok(brief) = rx.try_recv()
        {
            self.threat_model.job = None;
            let t = self.strings();
            let name = self
                .threat_model
                .root
                .as_ref()
                .and_then(|r| r.file_name())
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let question = fill(t.tm_question, &[&name, &brief.text]);
            self.threat_model.brief = Some(brief);
            let job = self.ask_ai(t.tm_ai_system, question);
            self.threat_model.ai = Some(job);
        }
        let m = &mut self.threat_model;
        if let Some(job) = &mut m.ai {
            job.poll();
            if job.done && !m.read {
                m.read = true;
                m.threats = threat::parse(&job.answer);
            }
        }
    }

    /// Writes `THREAT_MODEL.md` at the root of the project, and opens it.
    fn save_threat_model(&mut self) {
        let t = self.strings();
        let Some(root) = self.threat_model.root.clone() else {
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
        let mut text = threat::markdown(&name, &self.threat_model.threats, &date);
        if let Some(job) = &self.threat_model.ai {
            text.push_str("\n---\n\n");
            text.push_str(&job.answer);
            text.push('\n');
        }
        let path = root.join("THREAT_MODEL.md");
        match std::fs::write(&path, text) {
            Ok(()) => {
                self.say(Level::Info, fill(t.tm_saved, &[&path.display()]));
                self.threat_model.open = false;
                self.open_at(path, 0, 0);
            }
            Err(e) => self.say(Level::Error, fill(t.tm_save_failed, &[&e])),
        }
    }
}

#[derive(Default)]
struct Asked {
    build: bool,
    save: bool,
    open: Option<(PathBuf, usize)>,
}

/// The Threat Model window.
pub fn window(wb: &mut Workbench, ctx: &egui::Context, t: &'static Strings, colors: &Palette) {
    if !wb.threat_model.open {
        return;
    }
    let mut asked = Asked::default();
    let subtitle = match &wb.threat_model.brief {
        Some(b) => fill(t.tm_summary, &[&b.files, &b.routes.len(), &b.sensitive]),
        None => String::new(),
    };
    let m = &mut wb.threat_model;
    let header = modal::show(
        ctx,
        "vyron-threat-model",
        t,
        colors,
        (crate::icons::SHIELD, t.tm_title, &subtitle),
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
                    format!("{}  {}", crate::icons::SPARKLE, t.tm_build),
                    colors,
                ) {
                    asked.build = true;
                }
                if m.reading() {
                    crate::spinner::spinner(ui);
                    ui.label(RichText::new(t.tm_reading).color(colors.text_muted));
                }
                if !m.threats.is_empty()
                    && ui
                        .add_enabled(
                            !busy,
                            egui::Button::new(format!("{}  {}", crate::icons::SAVE, t.tm_save)),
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
        wb.build_threat_model();
    }
    if asked.save {
        wb.save_threat_model();
        return;
    }
    if let Some((path, line)) = asked.open
        && let Some(root) = wb.threat_model.root.clone()
    {
        wb.threat_model.open = false;
        wb.open_at(root.join(path), line.saturating_sub(1), 0);
        return;
    }
    if header.close {
        if let Some((_, cancel)) = wb.threat_model.job.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        wb.threat_model.open = false;
        wb.focus_editor = true;
    }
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
                    ui.label(RichText::new(crate::icons::SHIELD).color(colors.success));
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
