//! Web Security Check: a site of one's own loaded once, as a browser
//! would, its HTTPS, security headers, cookies, CORS and the versions it
//! gives away checked, with a score and the configuration that fixes what
//! is missing (`vyron-security`). The model explains what each problem
//! exposes and in which order to fix them.

use crate::grade_colour;
use egui::{Color32, Frame, Margin, RichText, ScrollArea, Ui};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level as LogLevel;
use vyron_panel::ai_job::AiJob;
use vyron_panel::host::Host;
use vyron_panel::look::{Palette, mix};
use vyron_panel::modal::{self, chip};
use vyron_panel::task::{self, Task};
use vyron_panel::tool::Tool;
use vyron_security::websec::{self, Check, Level, Note, Report, Server};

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
    job: Option<Task<Result<Report, String>>>,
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
    let text = websec::snippet(r, server);
    if !text.is_empty() {
        q.push_str(&format!("\n```\n{text}```\n"));
    }
    q
}

#[derive(Default)]
struct Asked {
    check: bool,
    copy: Option<String>,
    ai: bool,
}

impl WebSecurityState {
    /// Opens the Web Security Check.
    fn show_web_security(&mut self, _host: &mut dyn Host) {
        self.open = true;
        self.focus = true;
    }

    /// Loads the page in the background.
    fn check_web_security(&mut self, host: &mut dyn Host) {
        let url = self.url.trim().to_owned();
        if url.is_empty() {
            return;
        }
        self.job = Some(Task::spawn(
            "vyron-web-security",
            &host.repaint(),
            move |_| websec::check(&url),
        ));
        self.ai = None;
    }

    /// Takes what the check found, and what the model answers.
    fn web_security_poll(&mut self, host: &mut dyn Host) {
        if let Some(data) = task::take(&mut self.job, host, |t| t.ws_title) {
            self.data = Some(data);
        }
        if let Some(job) = &mut self.ai {
            job.poll();
        }
    }

    fn ask_web_security_ai(&mut self, host: &mut dyn Host) {
        let t = host.strings();
        let server = self.server();
        let Some(Ok(report)) = &self.data else {
            return;
        };
        let q = question(report, server, t);
        let job = host.ask_ai(t.ws_ai_system, q);
        self.ai = Some(job);
    }
}

impl Tool for WebSecurityState {
    fn is_open(&self) -> bool {
        self.open
    }

    fn show(&mut self, host: &mut dyn Host) {
        self.show_web_security(host);
    }

    fn leave(&mut self, _host: &mut dyn Host, _left: &std::path::Path) {
        // An address is checked, not a project.
    }

    fn poll(&mut self, host: &mut dyn Host) {
        self.web_security_poll(host);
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

/// The window of the Web Security Check.
fn window(
    me: &mut WebSecurityState,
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
    let subtitle = match &me.data {
        Some(Ok(r)) => {
            let count = |l: Level| r.checks.iter().filter(|c| c.level == l).count();
            fill(
                t.ws_summary,
                &[&count(Level::Bad), &count(Level::Warn), &count(Level::Good)],
            )
        }
        _ => String::new(),
    };
    let server = me.server();
    let state = &mut *me;
    let header = modal::show(
        ctx,
        "vyron-web-security",
        t,
        colors,
        (vyron_panel::icons::GLOBE, t.ws_title, &subtitle),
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
                    egui::Button::new(format!("{}  {}", vyron_panel::icons::SHIELD, t.ws_check)),
                );
                if (button.clicked() || enter) && !checking {
                    asked.check = true;
                }
                if checking {
                    vyron_panel::spinner::spinner(ui);
                    ui.label(RichText::new(t.ws_checking).color(colors.text_muted));
                }
            });
            ui.add_space(8.0);
            let report = match &state.data {
                None => return,
                Some(Err(e)) => {
                    ui.label(RichText::new(fill(t.ws_failed, &[&t.plain(e)])).color(colors.error));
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
                                        vyron_panel::icons::SPARKLE,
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
        me.check_web_security(host);
    }
    if asked.ai {
        me.ask_web_security_ai(host);
    }
    if let Some(text) = asked.copy {
        ctx.copy_text(text);
        host.say(LogLevel::Info, t.ws_copied.to_owned());
    }
    if header.close {
        me.open = false;
        if let Some(job) = &mut me.ai {
            job.stop();
        }
        closed = true;
    }
    closed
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
                    Level::Good => vyron_panel::icons::CHECK,
                    Level::Warn => vyron_panel::icons::WARNING,
                    Level::Bad => vyron_panel::icons::ERROR,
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
    if text.is_empty() {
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
        .button(format!("{}  {}", vyron_panel::icons::COPY, t.ws_copy))
        .clicked()
    {
        asked.copy = Some(text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::Stage;
    use std::io::{Read, Write};
    use vyron_panel::fake::Fake;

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

    /// A site on this computer that sends `/` to `/home`, a page with these
    /// headers; its address.
    fn site(headers: &'static str) -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            // As many times as asked: the tests of the ports call it too.
            for mut stream in listener.incoming().flatten() {
                let mut buf = [0u8; 2048];
                let n = stream.read(&mut buf).unwrap_or(0);
                let start = if buf[..n].starts_with(b"GET / ") {
                    "301 Moved Permanently\r\nLocation: /home\r\n"
                } else {
                    headers
                };
                let answer =
                    format!("HTTP/1.1 {start}Content-Length: 0\r\nConnection: close\r\n\r\n");
                let _ = stream.write_all(answer.as_bytes());
            }
        });
        address
    }

    #[test]
    fn a_site_is_checked_scored_and_its_configuration_written() {
        let address = site(
            "200 OK\r\nServer: Apache/2.4.1\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nPermissions-Policy: camera=()\r\nSet-Cookie: session=1; Path=/\r\n",
        );
        let host = Fake {
            answer: "Start with the cookie.".into(),
            ..Fake::default()
        };
        let mut stage = Stage::<WebSecurityState>::open(host);
        stage.write("http://localhost:3000", &address);
        // Its icon tells the button from the title of the window.
        stage.click(&format!("{}  Check", vyron_panel::icons::SHIELD));
        stage.wait(|p| p.view.data.is_some());
        stage.assert_shows(&[
            "4 problems · 2 to improve · 4 good",
            // 20 for HTTPS and for the CSP, 12 for the frames and for the
            // cookie, 6 for the version, 3 for the isolation.
            "Score 27/100",
            &format!("{address}/home · 200"),
            &format!("{address} (301) → {address}/home (200)"),
            "Cookie “session”",
            "without HttpOnly, SameSite",
            "gives away Server: Apache/2.4.1",
        ]);

        // Written for the server the page comes from, then for another.
        stage.assert_shows(&["Header always set X-Frame-Options \"SAMEORIGIN\"\n"]);
        stage.click("nginx");
        stage.assert_shows(&["add_header X-Frame-Options \"SAMEORIGIN\" always;\n"]);
        // What the site already sends is not added.
        stage.assert_hides(&["Header always set", "add_header X-Content-Type-Options"]);
        // What goes to the clipboard, seen where the image ends.
        let copied = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
        let kept = copied.clone();
        let look = move |ui: &mut Ui| {
            ui.ctx().output(|o| {
                for command in &o.commands {
                    if let egui::OutputCommand::CopyText(text) = command {
                        kept.lock().unwrap().clone_from(text);
                    }
                }
            });
        };
        stage.ctx().on_end_pass("copied", std::sync::Arc::new(look));
        stage.click(&format!("{}  Copy", vyron_panel::icons::COPY));
        let copied = copied.lock().unwrap().clone();
        assert!(
            copied.contains("add_header X-Frame-Options \"SAMEORIGIN\" always;\n"),
            "{copied:?}"
        );
        let said = stage.host().said.pop().map(|(_, text)| text);
        assert_eq!(said.as_deref(), Some("Configuration copied."));

        stage.click("Explain and prioritise (AI)");
        stage.assert_shows(&["Start with the cookie."]);
        let asked = &stage.host().asked[0];
        assert!(
            asked.contains("27/100 (F)\nServer: nginx\n")
                && asked.contains("- [Bad] Cookie “session”: without HttpOnly, SameSite\n"),
            "{asked}"
        );
    }

    /// The window on a page with every header, and these ones too.
    fn complete(more: &[(&str, &str)]) -> Stage<WebSecurityState> {
        let headers = [
            ("strict-transport-security", "max-age=63072000"),
            (
                "content-security-policy",
                "default-src 'self'; frame-ancestors 'none'",
            ),
            ("x-content-type-options", "nosniff"),
            ("referrer-policy", "no-referrer"),
            ("permissions-policy", "camera=()"),
            ("cross-origin-opener-policy", "same-origin"),
        ];
        let page = websec::Page {
            url: "https://example.com/".into(),
            status: 200,
            headers: headers
                .iter()
                .chain(more)
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect(),
            chain: Vec::new(),
        };
        let state = WebSecurityState {
            open: true,
            data: Some(Ok(websec::analyse(page, websec::Redirect::ToHttps))),
            ..WebSecurityState::default()
        };
        Stage::of(Fake::default(), state)
    }

    #[test]
    fn a_configuration_is_shown_only_when_it_holds_something() {
        let copy = format!("{}  Copy", vyron_panel::icons::COPY);
        // The one useful line of nginx.
        let mut stage = complete(&[("server", "nginx/1.18.0")]);
        stage.assert_shows(&["server_tokens off;", &copy]);
        stage.assert_hides(&["No header to add."]);
        stage.click("_headers");
        stage.assert_shows(&["No header to add."]);
        stage.assert_hides(&[&copy]);

        // Nothing for a site that lacks nothing, whatever its server.
        let mut stage = complete(&[]);
        for server in Server::ALL {
            stage.click(server.name());
            stage.assert_shows(&["No header to add."]);
            stage.assert_hides(&[&copy]);
        }
    }

    #[test]
    fn the_model_is_not_given_an_empty_configuration() {
        let mut stage = complete(&[("set-cookie", "theme=dark; Secure; SameSite=Lax")]);
        stage.assert_shows(&["No header to add."]);
        stage.click("Explain and prioritise (AI)");
        let asked = &stage.host().asked[0];
        assert!(asked.contains("“theme”: without HttpOnly"), "{asked}");
        assert!(!asked.contains("```"), "{asked}");
    }
}
