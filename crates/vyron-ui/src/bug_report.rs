//! Report a bug (Help menu): what happened, in the words of the person,
//! with the version and the system, and, if they tick it, the last lines
//! of the log and the last crash report (`vyron_insight::bug_report`). The
//! window shows exactly what will be sent; VYRON sends nothing itself: the
//! issue opens on GitHub in the browser, or the report is copied.

use crate::look::{Palette, mix};
use crate::modal;
use crate::workbench::Workbench;
use egui::{Frame, Margin, RichText, ScrollArea, Stroke, TextEdit};
use vyron_core::Strings;
use vyron_core::command::CommandId;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_insight::bug_report::{self, Facts, Hide, Input};

/// The report being written.
#[derive(Debug, Default)]
pub struct BugReportState {
    /// Whether its window is open.
    pub open: bool,
    /// What happened, as the person wrote it.
    pub description: String,
    /// Whether the last lines of the log are joined.
    pub with_log: bool,
    /// Whether the last crash report is joined.
    pub with_crash: bool,
    /// The last lines of the log, when the window opened.
    pub log: Vec<String>,
    /// The last crash report, when there is one.
    pub crash: Option<String>,
    /// The address of the last issue opened.
    pub sent: Option<String>,
    focus: bool,
}

impl BugReportState {
    /// The report as it stands.
    pub fn report(&self) -> bug_report::Report {
        let input = Input {
            description: &self.description,
            log: if self.with_log { &self.log } else { &[] },
            crash: self.crash.as_deref().filter(|_| self.with_crash),
        };
        bug_report::compose(&input, &Facts::here(), &Hide::here())
    }
}

impl Workbench {
    /// Opens the report, with the log and the last crash report of now.
    /// Nothing is joined until the person ticks it.
    pub(crate) fn show_bug_report(&mut self) {
        let lines = self.log.lines();
        let state = &mut self.app.bug_report;
        state.log = lines
            .iter()
            .skip(lines.len().saturating_sub(bug_report::LOG_LINES))
            .map(|l| {
                let level = match l.level {
                    Level::Debug => "DEBUG",
                    Level::Info => "INFO",
                    Level::Warn => "WARN",
                    Level::Error => "ERROR",
                };
                format!("{level} {}: {}", l.target, l.message)
            })
            .collect();
        state.crash = self
            .paths
            .as_ref()
            .and_then(|p| vyron_core::crash::reports(&p.logs).pop())
            .and_then(|path| std::fs::read_to_string(path).ok());
        state.with_log = false;
        state.with_crash = false;
        state.open = true;
        state.focus = true;
    }
}

/// The window.
pub fn window(wb: &mut Workbench, ctx: &egui::Context, t: &'static Strings, colors: &Palette) {
    if !wb.app.bug_report.open {
        return;
    }
    let title = t.command(CommandId::ReportBug).trim_end_matches('…');
    let mut open = false;
    let mut copy = false;
    let state = &mut wb.app.bug_report;
    let mut shown = None;
    let header = modal::show(
        ctx,
        "vyron-bug-report",
        t,
        colors,
        (crate::icons::DEBUG, title, ""),
        (760.0, 720.0),
        None,
        |ui| {
            ui.label(
                RichText::new(t.br_intro)
                    .size(12.0)
                    .color(colors.text_muted),
            );
            ui.add_space(8.0);
            ui.label(RichText::new(t.br_what).strong());
            let edit = ui.add(
                TextEdit::multiline(&mut state.description)
                    .hint_text(t.br_hint)
                    .desired_rows(4)
                    .desired_width(f32::INFINITY),
            );
            if std::mem::take(&mut state.focus) {
                edit.request_focus();
            }
            ui.add_space(6.0);
            if state.log.is_empty() {
                ui.label(RichText::new(t.br_no_log).color(colors.text_muted));
            } else {
                ui.checkbox(&mut state.with_log, fill(t.br_log, &[&state.log.len()]));
            }
            if state.crash.is_some() {
                ui.checkbox(&mut state.with_crash, t.br_crash);
            } else {
                ui.label(RichText::new(t.br_no_crash).color(colors.text_muted));
            }
            ui.label(
                RichText::new(t.br_hidden)
                    .size(12.0)
                    .color(colors.text_muted),
            );
            // After the fields: what was typed in this frame is in it.
            let report = state.report();
            ui.add_space(8.0);
            ui.label(RichText::new(t.br_preview).strong());
            Frame::new()
                .fill(mix(colors.surface, colors.text, 0.04))
                .stroke(Stroke::new(1.0, colors.border))
                .corner_radius(6)
                .inner_margin(Margin::same(8))
                .show(ui, |ui| {
                    ScrollArea::vertical()
                        .id_salt("vyron-bug-report-preview")
                        .max_height(ui.available_height() - 60.0)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.label(RichText::new(&report.title).strong().monospace());
                            ui.separator();
                            ui.label(RichText::new(&report.body).monospace().size(12.0));
                        });
                });
            if report.shortened {
                ui.label(
                    RichText::new(t.br_shortened)
                        .size(12.0)
                        .color(colors.warning),
                );
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui
                    .button(format!("{}  {}", crate::icons::ARROW_RIGHT, t.br_open))
                    .clicked()
                {
                    open = true;
                }
                if ui.button(t.br_copy).clicked() {
                    copy = true;
                }
            });
            shown = Some(report);
        },
    );
    let Some(report) = shown else {
        return;
    };
    if open {
        wb.app.open_url = Some(report.url.clone());
        wb.app.bug_report.sent = Some(report.url);
        wb.app.bug_report.open = false;
        wb.say(Level::Info, t.br_opened.to_owned());
    } else if copy {
        ctx.copy_text(format!("{}\n\n{}", report.title, report.body));
        wb.say(Level::Info, t.br_copied.to_owned());
    } else if header.close {
        wb.app.bug_report.open = false;
        wb.focus_editor = true;
    }
}
