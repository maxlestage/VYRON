//! Web Security Check: a site of one's own loaded once, as a browser
//! would, its HTTPS, security headers, cookies, CORS and the versions it
//! gives away checked, with a score and the configuration that fixes what
//! is missing (`vyron-insight`). The model explains what each problem
//! exposes and in which order to fix them.

use crate::ai_job::AiJob;
use crate::look::{Palette, mix};
use crate::modal::{self, chip};
use crate::security_scanner::grade_colour;
use crate::workbench::Workbench;
use egui::{Color32, Frame, Margin, RichText, ScrollArea, Ui};
use std::sync::mpsc::Receiver;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level as LogLevel;
use vyron_insight::websec::{self, Check, Level, Note, Report, Server};

/// The Web Security Check window.
#[derive(Default)]
pub struct WebSecurityState {
    /// Whether it is open.
    pub open: bool,
    /// The address to check.
    pub url: String,
    /// What was found, or why the page could not be loaded.
    pub data: Option<Result<Report, String>>,
    /// The server the configuration is written for.
    pub server: Option<Server>,
    /// What the model answers.
    pub ai: Option<AiJob>,
    focus: bool,
    job: Option<Receiver<Result<Report, String>>>,
}

impl WebSecurityState {
    /// Whether the page is being loaded.
    pub fn checking(&self) -> bool {
        self.job.is_some()
    }

    /// The server the configuration is written for: the one picked, or the
    /// one the page seems to come from.
    pub fn server(&self) -> Server {
        self.server.unwrap_or_else(|| match &self.data {
            Some(Ok(r)) => Server::of(&r.page),
            _ => Server::Nginx,
        })
    }
}

/// The title and the advice of a check.
pub fn texts(t: &Strings, id: &str) -> (&'static str, &'static str) {
    match id {
        "https" => (t.ws_c_https, t.ws_a_https),
        "redirect" => (t.ws_c_redirect, t.ws_a_redirect),
        "hsts" => (t.ws_c_hsts, t.ws_a_hsts),
        "csp" => (t.ws_c_csp, t.ws_a_csp),
        "frame" => (t.ws_c_frame, t.ws_a_frame),
        "nosniff" => (t.ws_c_nosniff, t.ws_a_nosniff),
        "referrer" => (t.ws_c_referrer, t.ws_a_referrer),
        "permissions" => (t.ws_c_permissions, t.ws_a_permissions),
        "isolation" => (t.ws_c_isolation, t.ws_a_isolation),
        "cors" => (t.ws_c_cors, t.ws_a_cors),
        "cookie" => (t.ws_c_cookie, t.ws_a_cookie),
        "disclosure" => (t.ws_c_disclosure, t.ws_a_disclosure),
        _ => ("", ""),
    }
}

/// The title of a check (a cookie with its name).
pub fn title(t: &Strings, c: &Check) -> String {
    if c.id == "cookie" {
        fill(t.ws_cookie, &[&c.value.as_deref().unwrap_or("")])
    } else {
        texts(t, c.id).0.to_owned()
    }
}

/// What a check found, in words.
pub fn note_text(t: &Strings, note: &Note) -> String {
    match note {
        Note::None => String::new(),
        Note::Missing => t.ws_missing.to_owned(),
        Note::Weak(w) => fill(t.ws_weak, &[w]),
        Note::ReportOnly => t.ws_report_only.to_owned(),
        Note::Flags(f) => fill(t.ws_flags, &[&f.join(", ")]),
        Note::Disclosed(d) => fill(t.ws_disclosed, &[d]),
    }
}

fn colour(level: Level, colors: &Palette) -> Color32 {
    match level {
        Level::Bad => colors.error,
        Level::Warn => colors.warning,
        Level::Good => colors.success,
    }
}

/// The question asked to the model.
pub fn question(r: &Report, server: Server, t: &Strings) -> String {
    let score = r.score();
    let mut q = format!(
        "{} — {} {score}/100 ({})\nServer: {}\n\n",
        r.page.url,
        t.ws_score,
        Report::grade(score),
        server.name()
    );
    for c in r.failed() {
        q.push_str(&format!(
            "- [{:?}] {}: {}\n",
            c.level,
            title(t, c),
            note_text(t, &c.note)
        ));
    }
    q.push_str(&format!("\n```\n{}```\n", websec::snippet(r, server)));
    q
}

#[derive(Default)]
struct Asked {
    check: bool,
    copy: Option<String>,
    ai: bool,
}

impl Workbench {
    /// Opens the Web Security Check.
    pub(crate) fn show_web_security(&mut self) {
        self.web_security.open = true;
        self.web_security.focus = true;
    }

    /// Loads the page in the background.
    fn check_web_security(&mut self) {
        let url = self.web_security.url.trim().to_owned();
        if url.is_empty() {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let repaint = self.repaint.clone();
        std::thread::Builder::new()
            .name("vyron-web-security".into())
            .spawn(move || {
                let _ = tx.send(websec::check(&url));
                if let Some(ctx) = repaint.get() {
                    ctx.request_repaint();
                }
            })
            .ok();
        self.web_security.job = Some(rx);
        self.web_security.ai = None;
    }

    /// Takes what the check found, and what the model answers.
    pub(crate) fn web_security_poll(&mut self) {
        if let Some(rx) = &self.web_security.job
            && let Ok(data) = rx.try_recv()
        {
            self.web_security.job = None;
            self.web_security.data = Some(data);
        }
        if let Some(job) = &mut self.web_security.ai {
            job.poll();
        }
    }

    fn ask_web_security_ai(&mut self) {
        let t = self.strings();
        let server = self.web_security.server();
        let Some(Ok(report)) = &self.web_security.data else {
            return;
        };
        let q = question(report, server, t);
        let job = self.ask_ai(t.ws_ai_system, q);
        self.web_security.ai = Some(job);
    }
}

/// The window of the Web Security Check.
pub fn window(wb: &mut Workbench, ctx: &egui::Context, t: &'static Strings, colors: &Palette) {
    if !wb.web_security.open {
        return;
    }
    let mut asked = Asked::default();
    let subtitle = match &wb.web_security.data {
        Some(Ok(r)) => {
            let count = |l: Level| r.checks.iter().filter(|c| c.level == l).count();
            fill(
                t.ws_summary,
                &[&count(Level::Bad), &count(Level::Warn), &count(Level::Good)],
            )
        }
        _ => String::new(),
    };
    let server = wb.web_security.server();
    let state = &mut wb.web_security;
    let header = modal::show(
        ctx,
        "vyron-web-security",
        t,
        colors,
        (crate::icons::GLOBE, t.ws_title, &subtitle),
        (1180.0, 820.0),
        None,
        |ui| {
            ui.label(
                RichText::new(t.ws_intro)
                    .size(12.0)
                    .color(colors.text_muted),
            );
            ui.add_space(6.0);
            let checking = state.checking();
            ui.horizontal(|ui| {
                let r = ui.add(
                    egui::TextEdit::singleline(&mut state.url)
                        .hint_text(t.ws_url_hint)
                        .font(egui::TextStyle::Monospace)
                        .desired_width(520.0),
                );
                if std::mem::take(&mut state.focus) {
                    r.request_focus();
                }
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                let button = ui.add_enabled(
                    !checking && !state.url.trim().is_empty(),
                    egui::Button::new(format!("{}  {}", crate::icons::SHIELD, t.ws_check)),
                );
                if (button.clicked() || enter) && !checking {
                    asked.check = true;
                }
                if checking {
                    crate::spinner::spinner(ui);
                    ui.label(RichText::new(t.ws_checking).color(colors.text_muted));
                }
            });
            ui.add_space(8.0);
            let report = match &state.data {
                None => return,
                Some(Err(e)) => {
                    ui.label(RichText::new(fill(t.ws_failed, &[e])).color(colors.error));
                    return;
                }
                Some(Ok(r)) => r,
            };
            let height = ui.available_height();
            ui.horizontal_top(|ui| {
                let width = (ui.available_width() * 0.55).max(420.0);
                ui.vertical(|ui| {
                    ui.set_width(width);
                    ui.set_height(height);
                    summary(ui, report, t, colors);
                    ui.add_space(6.0);
                    ScrollArea::vertical()
                        .id_salt("vyron-web-security-checks")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            let mut checks: Vec<&Check> = report.checks.iter().collect();
                            checks.sort_by_key(|c| c.level);
                            for c in checks {
                                row(ui, c, t, colors);
                            }
                        });
                });
                ui.separator();
                ui.vertical(|ui| {
                    ui.set_height(height);
                    ScrollArea::vertical()
                        .id_salt("vyron-web-security-fix")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            fix(ui, report, server, &mut state.server, t, colors, &mut asked);
                            ui.add_space(10.0);
                            let busy = state.ai.as_ref().is_some_and(|j| !j.done);
                            if ui
                                .add_enabled(
                                    !busy && report.failed().next().is_some(),
                                    egui::Button::new(format!(
                                        "{}  {}",
                                        crate::icons::SPARKLE,
                                        t.ws_ai
                                    )),
                                )
                                .clicked()
                            {
                                asked.ai = true;
                            }
                            if let Some(job) = &state.ai {
                                ui.add_space(6.0);
                                answer(ui, job, t, colors);
                            }
                        });
                });
            });
        },
    );
    if asked.check {
        wb.check_web_security();
    }
    if asked.ai {
        wb.ask_web_security_ai();
    }
    if let Some(text) = asked.copy {
        ctx.copy_text(text);
        wb.say(LogLevel::Info, t.ws_copied.to_owned());
    }
    if header.close {
        wb.web_security.open = false;
        if let Some(job) = &mut wb.web_security.ai {
            job.stop();
        }
        wb.focus_editor = true;
    }
}

/// The grade, the address reached and the way there.
fn summary(ui: &mut Ui, r: &Report, t: &Strings, colors: &Palette) {
    let score = r.score();
    let grade = Report::grade(score);
    Frame::new()
        .fill(mix(colors.background, grade_colour(grade, colors), 0.12))
        .corner_radius(10)
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(grade.to_string())
                        .size(34.0)
                        .strong()
                        .color(grade_colour(grade, colors)),
                );
                ui.add_space(6.0);
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(format!("{} {score}/100", t.ws_score))
                            .strong()
                            .color(colors.text),
                    );
                    ui.label(
                        RichText::new(format!("{} · {}", r.page.url, r.page.status))
                            .monospace()
                            .size(11.5)
                            .color(colors.text_muted),
                    );
                    if r.page.chain.len() > 1 {
                        let way: Vec<String> = r
                            .page
                            .chain
                            .iter()
                            .map(|h| format!("{} ({})", h.url, h.status))
                            .collect();
                        ui.label(
                            RichText::new(format!("{} : {}", t.ws_chain, way.join(" → ")))
                                .size(11.0)
                                .color(colors.text_muted),
                        );
                    }
                });
            });
        });
}

/// One check: how it went, what was found, and how to fix it.
fn row(ui: &mut Ui, c: &Check, t: &Strings, colors: &Palette) {
    let color = colour(c.level, colors);
    Frame::new()
        .fill(if c.level == Level::Good {
            colors.surface
        } else {
            mix(colors.background, color, 0.05)
        })
        .corner_radius(8)
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let mark = match c.level {
                    Level::Good => crate::icons::CHECK,
                    Level::Warn => crate::icons::WARNING,
                    Level::Bad => crate::icons::ERROR,
                };
                ui.label(RichText::new(mark).color(color));
                ui.label(RichText::new(title(t, c)).strong().color(colors.text));
                let note = note_text(t, &c.note);
                if !note.is_empty() {
                    chip(ui, &note, color, colors);
                }
            });
            if c.level != Level::Good {
                if let Some(v) = &c.value
                    && c.id != "cookie"
                {
                    ui.add(
                        egui::Label::new(
                            RichText::new(v)
                                .monospace()
                                .size(11.0)
                                .color(colors.text_muted),
                        )
                        .wrap(),
                    );
                }
                ui.add(
                    egui::Label::new(
                        RichText::new(texts(t, c.id).1)
                            .size(12.0)
                            .color(colors.text),
                    )
                    .wrap(),
                );
            }
        });
    ui.add_space(4.0);
}

/// The configuration for the server picked.
fn fix(
    ui: &mut Ui,
    r: &Report,
    server: Server,
    picked: &mut Option<Server>,
    t: &Strings,
    colors: &Palette,
    asked: &mut Asked,
) {
    ui.label(RichText::new(t.ws_fix_title).strong().color(colors.text));
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        for s in Server::ALL {
            if ui.selectable_label(s == server, s.name()).clicked() {
                *picked = Some(s);
            }
        }
    });
    ui.add_space(4.0);
    let text = websec::snippet(r, server);
    let empty = websec::wanted(r).is_empty() && text.lines().count() <= 2;
    if empty {
        ui.label(RichText::new(t.ws_fix_none).color(colors.success));
        return;
    }
    Frame::new()
        .fill(colors.background)
        .corner_radius(6)
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(
                egui::Label::new(
                    RichText::new(&text)
                        .monospace()
                        .size(11.5)
                        .color(colors.text),
                )
                .wrap(),
            );
        });
    ui.add_space(4.0);
    if ui
        .button(format!("{}  {}", crate::icons::COPY, t.ws_copy))
        .clicked()
    {
        asked.copy = Some(text);
    }
}

fn answer(ui: &mut Ui, job: &AiJob, t: &'static Strings, colors: &Palette) {
    if let Some(e) = &job.error {
        ui.label(RichText::new(e).color(colors.error));
        return;
    }
    if job.answer.is_empty() {
        ui.horizontal(|ui| {
            crate::spinner::spinner(ui);
            ui.label(RichText::new(t.sc_thinking).color(colors.text_muted));
        });
        return;
    }
    Frame::new()
        .fill(mix(colors.background, colors.accent, 0.06))
        .corner_radius(6)
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let blocks = crate::markdown::parse(&job.answer);
            crate::markdown::inline(ui, &blocks, colors, t, &mut |_, _, _| {});
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_check_has_its_words() {
        for locale in vyron_core::i18n::Locale::ALL {
            let t = locale.strings();
            for id in websec::IDS {
                let (title, advice) = texts(t, id);
                assert!(!title.is_empty() && !advice.is_empty(), "{id}");
            }
        }
    }
}
