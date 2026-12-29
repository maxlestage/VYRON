//! Security Lab: one's own web site audited in one click, simpler than
//! the suites of penetration testers and without their attacks
//! (`vyron-security`'s `seclab`). Its pages visited inside its origin, every
//! answer read for what it gives away or forgets, the files that should
//! never be public asked for, a grade; the site as a map, every request
//! and its answer, sent again in the HTTP client, two answers compared, the
//! session tokens measured; a report, and the model to explain how to fix
//! each issue in the code.
//!
//! A site that is not on this computer or its network is visited only
//! once the user says it is theirs, or that they may test it.

use crate::security_scanner::grade_colour;
use egui::{Color32, Frame, Margin, RichText, ScrollArea, Ui};
use vyron_core::i18n::fill;
use vyron_core::{Language, Strings};
use vyron_panel::ai_job::AiJob;
use vyron_panel::host::{Host, MarkdownView};
use vyron_panel::look::{Palette, mix};
use vyron_panel::modal::{self, chip};
use vyron_panel::task::{self, Ended, Task};
use vyron_panel::tool::Tool;
use vyron_security::seclab::{self, Exchange, Issue, Severity, Strength, Tokens};
use vyron_security::websec::Report as WebReport;

/// The tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    /// What was found.
    #[default]
    Issues,
    /// The pages, as a tree.
    Map,
    /// Every request and its answer.
    History,
    /// Two answers side by side.
    Compare,
    /// The session tokens measured.
    Tokens,
}

/// The Security Lab window.
pub struct SecurityLabState {
    /// Whether it is open.
    pub open: bool,
    /// The tab shown.
    pub tab: Tab,
    /// The address to start from.
    pub url: String,
    /// The user says the site is theirs, or that they may test it.
    pub allowed: bool,
    /// The site they said it of.
    allowed_for: Option<String>,
    /// The most pages visited.
    pub pages: usize,
    /// Whether the files that should not be public are asked for.
    pub probes: bool,
    /// Every request and its answer.
    pub exchanges: Vec<Exchange>,
    /// What was found.
    pub issues: Vec<Issue>,
    /// The issue open.
    pub issue: Option<&'static str>,
    /// The request shown.
    pub selected: Option<usize>,
    /// Text the history is filtered by.
    pub filter: String,
    /// The two answers compared.
    pub compare: (Option<usize>, Option<usize>),
    /// The cookie whose values are measured.
    pub cookie: String,
    /// How many to collect.
    pub samples: usize,
    /// Tokens, pasted or collected.
    pub tokens_text: String,
    /// What they hold.
    pub tokens: Option<Tokens>,
    /// What the model answers.
    pub ai: Option<AiJob>,
    focus: bool,
    job: Option<Task<(), Exchange>>,
    token_job: Option<Task<Vec<String>>>,
    fresh: usize,
}

impl Default for SecurityLabState {
    fn default() -> Self {
        SecurityLabState {
            open: false,
            tab: Tab::Issues,
            url: String::new(),
            allowed: false,
            allowed_for: None,
            pages: 100,
            probes: true,
            exchanges: Vec::new(),
            issues: Vec::new(),
            issue: None,
            selected: None,
            filter: String::new(),
            compare: (None, None),
            cookie: String::new(),
            samples: 40,
            tokens_text: String::new(),
            tokens: None,
            ai: None,
            focus: false,
            job: None,
            token_job: None,
            fresh: 0,
        }
    }
}

impl SecurityLabState {
    /// Whether the site is being visited.
    pub fn running(&self) -> bool {
        self.job.is_some()
    }

    /// Whether tokens are being collected.
    pub fn collecting(&self) -> bool {
        self.token_job.is_some()
    }

    /// The address, with its scheme.
    pub fn target(&self) -> String {
        let u = self.url.trim();
        if u.contains("://") {
            u.to_owned()
        } else if u.starts_with("localhost") || u.starts_with("127.") {
            format!("http://{u}")
        } else {
            format!("https://{u}")
        }
    }

    /// Whether the visit may start: an address, and a site of this computer
    /// or one the user said they may test.
    pub fn may_start(&self) -> bool {
        let target = self.target();
        !self.url.trim().is_empty()
            && seclab::origin(&target).is_some()
            && (seclab::is_local(&target) || (self.allowed && self.leave_holds()))
    }

    /// Keeps the leave given with the site it was given for: another one in
    /// the field, and it is asked again.
    fn keep_leave(&mut self) {
        self.allowed &= self.leave_holds();
        self.allowed_for = match self.allowed {
            true => seclab::origin(&self.target()),
            false => None,
        };
    }

    /// Whether the leave given, if any, was for the site of the field.
    fn leave_holds(&self) -> bool {
        self.allowed_for.is_none() || self.allowed_for == seclab::origin(&self.target())
    }
}

/// The title and the advice of an issue.
pub fn texts(t: &Strings, id: &str) -> (&'static str, &'static str) {
    match id {
        "exposed_git" => (t.sl_i_exposed_git, t.sl_a_exposed_git),
        "exposed_env" => (t.sl_i_exposed_env, t.sl_a_exposed_env),
        "exposed_dump" => (t.sl_i_exposed_dump, t.sl_a_exposed_dump),
        "exposed_config" => (t.sl_i_exposed_config, t.sl_a_exposed_config),
        "secret" => (t.sl_i_secret, t.sl_a_secret),
        "password_http" => (t.sl_i_password_http, t.sl_a_password_http),
        "exposed_status" => (t.sl_i_exposed_status, t.sl_a_exposed_status),
        "exposed_listing" => (t.sl_i_exposed_listing, t.sl_a_exposed_listing),
        "directory_listing" => (t.sl_i_directory_listing, t.sl_a_directory_listing),
        "debug_error" => (t.sl_i_debug_error, t.sl_a_debug_error),
        "cors" => (t.sl_i_cors, t.sl_a_cors),
        "mixed_content" => (t.sl_i_mixed_content, t.sl_a_mixed_content),
        "insecure_form" => (t.sl_i_insecure_form, t.sl_a_insecure_form),
        "password_get" => (t.sl_i_password_get, t.sl_a_password_get),
        "cookie" => (t.sl_i_cookie, t.sl_a_cookie),
        "missing_csp" => (t.sl_i_missing_csp, t.sl_a_missing_csp),
        "clickjacking" => (t.sl_i_clickjacking, t.sl_a_clickjacking),
        "missing_hsts" => (t.sl_i_missing_hsts, t.sl_a_missing_hsts),
        "csrf" => (t.sl_i_csrf, t.sl_a_csrf),
        "no_sri" => (t.sl_i_no_sri, t.sl_a_no_sri),
        "nosniff" => (t.sl_i_nosniff, t.sl_a_nosniff),
        "version" => (t.sl_i_version, t.sl_a_version),
        "source_map" => (t.sl_i_source_map, t.sl_a_source_map),
        "internal_ip" => (t.sl_i_internal_ip, t.sl_a_internal_ip),
        "server_error" => (t.sl_i_server_error, t.sl_a_server_error),
        "email" => (t.sl_i_email, t.sl_a_email),
        "comment" => (t.sl_i_comment, t.sl_a_comment),
        "security_txt" => (t.sl_i_security_txt, t.sl_a_security_txt),
        _ => ("", ""),
    }
}

/// The name of a severity.
pub fn severity_text(t: &Strings, s: Severity) -> &'static str {
    match s {
        Severity::High => t.sl_high,
        Severity::Medium => t.sl_medium,
        Severity::Low => t.sl_low,
        Severity::Info => t.sl_info,
    }
}

fn severity_colour(s: Severity, colors: &Palette) -> Color32 {
    match s {
        Severity::High => colors.error,
        Severity::Medium => colors.warning,
        Severity::Low => mix(colors.warning, colors.text_muted, 0.5),
        Severity::Info => colors.info,
    }
}

fn status_colour(status: u16, colors: &Palette) -> Color32 {
    match status {
        0 => colors.error,
        200..=299 => colors.success,
        300..=399 => colors.info,
        400..=499 => colors.warning,
        _ => colors.error,
    }
}

/// The report, in Markdown.
pub fn report(state: &SecurityLabState, t: &Strings) -> String {
    let score = seclab::score(&state.issues);
    let mut out = format!(
        "# {} — {}\n\n**{} {score}/100 ({})** · {}\n\n",
        t.sl_report_title,
        state.target(),
        t.ws_score,
        WebReport::grade(score),
        fill(t.sl_requests, &[&state.exchanges.len()])
    );
    for issue in &state.issues {
        let (title, advice) = texts(t, issue.id);
        out.push_str(&format!(
            "## {} — {title}\n\n*CWE-{} · OWASP {}:2025 · {}*\n\n{advice}\n\n",
            severity_text(t, issue.severity),
            issue.cwe,
            issue.owasp,
            fill(t.sl_seen, &[&issue.places.len()])
        ));
        for (url, seen) in issue.places.iter().take(20) {
            if seen.is_empty() {
                out.push_str(&format!("- {url}\n"));
            } else {
                out.push_str(&format!("- {url} — `{}`\n", seen.replace('`', "'")));
            }
        }
        out.push('\n');
    }
    out
}

#[derive(Default)]
struct Asked {
    start: bool,
    stop: bool,
    report: bool,
    ai: bool,
    to_editor: bool,
    resend: Option<usize>,
    collect: bool,
    measure: bool,
    copy: Option<String>,
}

impl Tool for SecurityLabState {
    fn is_open(&self) -> bool {
        self.open
    }

    /// Opens the Security Lab.
    fn show(&mut self, _host: &mut dyn Host) {
        self.open = true;
        self.focus = true;
    }

    fn leave(&mut self, _host: &mut dyn Host, _left: &std::path::Path) {
        // An address is visited, not a project.
    }

    /// Takes what the visit found, and what the model answers.
    fn poll(&mut self, host: &mut dyn Host) {
        self.take_found(host);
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

impl SecurityLabState {
    /// Starts the visit, in the background.
    fn start(&mut self, host: &dyn Host) {
        let s = self;
        if !s.may_start() || s.running() {
            return;
        }
        let target = s.target();
        s.exchanges.clear();
        s.issues.clear();
        s.selected = None;
        s.issue = None;
        s.compare = (None, None);
        s.ai = None;
        s.fresh = 0;
        let options = seclab::Options {
            pages: s.pages,
            probes: s.probes,
            ..seclab::Options::default()
        };
        s.job = Some(Task::spawn(
            "vyron-security-lab",
            &host.repaint(),
            move |w| {
                seclab::visit(&target, options, w.stop_flag(), |ex| w.send(ex));
            },
        ));
        s.tab = Tab::Issues;
    }

    /// Collects the values of a cookie, in the background.
    fn collect_tokens(&mut self, host: &dyn Host) {
        let s = self;
        if s.cookie.trim().is_empty() || !s.may_start() || s.collecting() {
            return;
        }
        let (url, name, n) = (s.target(), s.cookie.trim().to_owned(), s.samples);
        s.token_job = Some(Task::spawn(
            "vyron-security-lab-tokens",
            &host.repaint(),
            move |w| seclab::collect(&url, &name, n, w.stop_flag()),
        ));
    }

    /// Takes what the visit found, and what the model answers.
    fn take_found(&mut self, host: &mut dyn Host) {
        let s = self;
        let mut ended = false;
        if let Some(job) = &mut s.job {
            for ex in job.items() {
                s.exchanges.push(ex);
                s.fresh += 1;
            }
            if let Some(end) = job.poll() {
                ended = true;
                s.job = None;
                if end == Ended::Lost {
                    let t = host.strings();
                    host.say(
                        vyron_core::log::Level::Error,
                        fill(t.task_lost, &[&t.sl_title]),
                    );
                }
            }
        }
        if s.fresh > 0 && (ended || s.fresh >= 10) {
            s.fresh = 0;
            s.issues = seclab::analyse(&s.exchanges);
        }
        if let Some(list) = task::take(&mut s.token_job, host, |t| t.sl_title) {
            s.tokens_text = list.join("\n");
            s.tokens = Some(seclab::measure(&list));
        }
        if let Some(job) = &mut s.ai {
            job.poll();
        }
    }

    fn ask_ai(&mut self, host: &mut dyn Host) {
        let t = host.strings();
        let mut q = report(self, t);
        // What the site is made with: the versions it gives away.
        if let Some(home) = self.exchanges.first() {
            for h in ["server", "x-powered-by"] {
                if let Some(v) = home.header(h) {
                    q.push_str(&format!("\n{h}: {v}"));
                }
            }
        }
        self.ai = Some(host.ask_ai(t.sl_ai_system, q));
    }
}

/// The window; `true` when the person closed it.
fn window(
    me: &mut SecurityLabState,
    host: &mut dyn Host,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) -> bool {
    if !me.open {
        return false;
    }
    let mut asked = Asked::default();
    let subtitle = if me.exchanges.is_empty() {
        t.sl_subtitle.to_owned()
    } else {
        let count = |s: Severity| me.issues.iter().filter(|i| i.severity == s).count();
        fill(
            t.sl_summary,
            &[
                &count(Severity::High),
                &count(Severity::Medium),
                &count(Severity::Low),
                &me.exchanges.len(),
            ],
        )
    };
    let markdown = host.markdown_view();
    let state = &mut *me;
    let header = modal::show(
        ctx,
        "vyron-security-lab",
        t,
        colors,
        (vyron_panel::icons::SHIELD, t.sl_title, &subtitle),
        (1240.0, 860.0),
        None,
        |ui| {
            top(ui, state, t, colors, &mut asked);
            if state.exchanges.is_empty() && !state.running() {
                ui.add_space(10.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(t.sl_intro)
                            .size(12.5)
                            .color(colors.text_muted),
                    )
                    .wrap(),
                );
                return;
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                for (tab, label) in [
                    (
                        Tab::Issues,
                        format!("{} ({})", t.sl_tab_issues, state.issues.len()),
                    ),
                    (Tab::Map, t.sl_tab_map.to_owned()),
                    (
                        Tab::History,
                        format!("{} ({})", t.sl_tab_history, state.exchanges.len()),
                    ),
                    (Tab::Compare, t.sl_tab_compare.to_owned()),
                    (Tab::Tokens, t.sl_tab_tokens.to_owned()),
                ] {
                    if ui.selectable_label(state.tab == tab, label).clicked() {
                        state.tab = tab;
                    }
                }
            });
            ui.separator();
            match state.tab {
                Tab::Issues => issues_tab(ui, state, t, colors, markdown, &mut asked),
                Tab::Map => map_tab(ui, state, t, colors),
                Tab::History => history_tab(ui, state, t, colors, &mut asked),
                Tab::Compare => compare_tab(ui, state, t, colors),
                Tab::Tokens => tokens_tab(ui, state, t, colors, &mut asked),
            }
        },
    );
    if asked.start {
        me.start(host);
    }
    if asked.stop
        && let Some(job) = &me.job
    {
        job.stop();
    }
    if asked.collect {
        me.collect_tokens(host);
    }
    if asked.measure {
        let s = &mut *me;
        let list: Vec<String> = s.tokens_text.lines().map(str::to_owned).collect();
        s.tokens = Some(seclab::measure(&list));
    }
    if asked.ai {
        me.ask_ai(host);
    }
    if let Some(text) = asked.copy {
        ctx.copy_text(text);
        host.say(vyron_core::log::Level::Info, t.gm_copied.to_owned());
    }
    if asked.report {
        let text = report(me, t);
        me.open = false;
        host.open_scratch(&text, Language::Markdown);
    }
    if asked.to_editor
        && let Some(job) = &me.ai
    {
        let text = job.answer.clone();
        me.open = false;
        host.open_scratch(&text, Language::Markdown);
    }
    if let Some(i) = asked.resend
        && let Some(ex) = me.exchanges.get(i)
    {
        let text = ex.as_http();
        me.open = false;
        host.open_scratch(&text, Language::Http);
        host.send_http_at_caret();
    }
    if header.close {
        let s = &mut *me;
        s.open = false;
        if let Some(job) = &mut s.ai {
            job.stop();
        }
        return true;
    }
    false
}

/// The address, the limits, the button.
fn top(ui: &mut Ui, s: &mut SecurityLabState, t: &Strings, colors: &Palette, asked: &mut Asked) {
    ui.horizontal(|ui| {
        let r = ui.add(
            egui::TextEdit::singleline(&mut s.url)
                .hint_text(t.sl_url_hint)
                .font(egui::TextStyle::Monospace)
                .desired_width(460.0),
        );
        if std::mem::take(&mut s.focus) {
            r.request_focus();
        }
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let l = ui.label(t.sl_pages);
        ui.add(egui::DragValue::new(&mut s.pages).range(1..=2000))
            .labelled_by(l.id);
        ui.checkbox(&mut s.probes, t.sl_probes)
            .on_hover_text(t.sl_probes_hint);
        if s.running() {
            vyron_panel::spinner::spinner(ui);
            ui.label(
                RichText::new(fill(t.sl_running, &[&s.exchanges.len()])).color(colors.text_muted),
            );
            if ui
                .button(format!("{}  {}", vyron_panel::icons::STOP, t.sl_stop))
                .clicked()
            {
                asked.stop = true;
            }
        } else if (ui
            .add_enabled(
                s.may_start(),
                egui::Button::new(format!("{}  {}", vyron_panel::icons::SHIELD, t.sl_start)),
            )
            .clicked()
            || enter)
            && s.may_start()
        {
            asked.start = true;
        }
    });
    s.keep_leave();
    let target = s.target();
    if !s.url.trim().is_empty() && seclab::origin(&target).is_some() && !seclab::is_local(&target) {
        ui.horizontal_wrapped(|ui| {
            let color = if s.allowed {
                colors.text
            } else {
                colors.warning
            };
            ui.checkbox(&mut s.allowed, RichText::new(t.sl_allowed).color(color));
        });
        s.keep_leave();
    }
    if !s.exchanges.is_empty() {
        let score = seclab::score(&s.issues);
        let grade = WebReport::grade(score);
        ui.add_space(4.0);
        Frame::new()
            .fill(mix(colors.background, grade_colour(grade, colors), 0.12))
            .corner_radius(10)
            .inner_margin(Margin::symmetric(12, 6))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(grade.to_string())
                            .size(30.0)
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
                            RichText::new(target.clone())
                                .monospace()
                                .size(11.5)
                                .color(colors.text_muted),
                        );
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .button(format!("{}  {}", vyron_panel::icons::SAVE, t.sl_report))
                            .clicked()
                        {
                            asked.report = true;
                        }
                    });
                });
            });
    }
}

fn issues_tab(
    ui: &mut Ui,
    s: &mut SecurityLabState,
    t: &'static Strings,
    colors: &Palette,
    markdown: MarkdownView,
    asked: &mut Asked,
) {
    ScrollArea::vertical()
        .id_salt("vyron-security-lab-issues")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if s.issues.is_empty() {
                ui.label(
                    RichText::new(if s.running() { t.sl_looking } else { t.sl_none })
                        .color(colors.success),
                );
            }
            for issue in &s.issues {
                let (title, advice) = texts(t, issue.id);
                let color = severity_colour(issue.severity, colors);
                let open = s.issue == Some(issue.id);
                // The card takes the clicks before its contents are drawn over
                // it, so that its links keep theirs.
                let card = egui::UiBuilder::new().sense(egui::Sense::click());
                let r = ui
                    .scope_builder(card, |ui| {
                        Frame::new()
                            .fill(mix(
                                colors.background,
                                color,
                                if open { 0.10 } else { 0.05 },
                            ))
                            .corner_radius(8)
                            .inner_margin(Margin::symmetric(10, 6))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    chip(ui, severity_text(t, issue.severity), color, colors);
                                    ui.label(RichText::new(title).strong().color(colors.text));
                                    chip(
                                        ui,
                                        &format!("CWE-{}", issue.cwe),
                                        colors.text_muted,
                                        colors,
                                    );
                                    chip(
                                        ui,
                                        &format!("OWASP {}", issue.owasp),
                                        colors.text_muted,
                                        colors,
                                    );
                                    ui.label(
                                        RichText::new(fill(t.sl_seen, &[&issue.places.len()]))
                                            .size(11.5)
                                            .color(colors.text_muted),
                                    );
                                });
                                if open {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(advice).size(12.0).color(colors.text),
                                        )
                                        .wrap(),
                                    );
                                    ui.add_space(4.0);
                                    for (url, seen) in issue.places.iter().take(40) {
                                        ui.horizontal_wrapped(|ui| {
                                            let found =
                                                s.exchanges.iter().position(|e| e.url == *url);
                                            if ui
                                                .link(RichText::new(url).monospace().size(11.0))
                                                .clicked()
                                                && let Some(i) = found
                                            {
                                                s.selected = Some(i);
                                                s.tab = Tab::History;
                                            }
                                            if !seen.is_empty() {
                                                ui.label(
                                                    RichText::new(seen)
                                                        .monospace()
                                                        .size(11.0)
                                                        .color(colors.text_muted),
                                                );
                                            }
                                        });
                                    }
                                }
                            });
                    })
                    .response;
                if r.clicked() {
                    s.issue = if open { None } else { Some(issue.id) };
                }
                ui.add_space(4.0);
            }
            ui.add_space(8.0);
            let busy = s.ai.as_ref().is_some_and(|j| !j.done);
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !busy && !s.issues.is_empty() && !s.running(),
                        egui::Button::new(format!("{}  {}", vyron_panel::icons::SPARKLE, t.sl_ai)),
                    )
                    .clicked()
                {
                    asked.ai = true;
                }
                if s.ai
                    .as_ref()
                    .is_some_and(|j| j.done && !j.answer.is_empty())
                    && ui.button(t.ms_to_editor).clicked()
                {
                    asked.to_editor = true;
                }
            });
            if let Some(job) = &s.ai {
                vyron_panel::ai_job::sent(ui, job, t, colors);
                if let Some(e) = &job.error {
                    ui.label(RichText::new(e).color(colors.error));
                } else if job.answer.is_empty() {
                    ui.horizontal(|ui| {
                        vyron_panel::spinner::spinner(ui);
                        ui.label(RichText::new(t.sc_thinking).color(colors.text_muted));
                    });
                } else {
                    Frame::new()
                        .fill(mix(colors.background, colors.accent, 0.06))
                        .corner_radius(6)
                        .inner_margin(Margin::same(8))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            markdown(ui, &job.answer, t, colors);
                        });
                }
            }
        });
}

/// The pages as a tree of paths.
fn map_tab(ui: &mut Ui, s: &mut SecurityLabState, t: &Strings, colors: &Palette) {
    let mut rows: Vec<(String, usize)> = s
        .exchanges
        .iter()
        .enumerate()
        .filter(|(_, e)| e.source == seclab::Source::Visit)
        .map(|(i, e)| (seclab::path_of(&e.url).to_owned(), i))
        .collect();
    rows.sort();
    rows.dedup_by(|a, b| a.0 == b.0);
    ScrollArea::vertical()
        .id_salt("vyron-security-lab-map")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if rows.is_empty() {
                ui.label(RichText::new(t.sl_looking).color(colors.text_muted));
            }
            let mut last: Vec<String> = Vec::new();
            for (path, i) in rows {
                let parts: Vec<String> = path
                    .split('/')
                    .filter(|p| !p.is_empty())
                    .map(str::to_owned)
                    .collect();
                // The folders not shown yet.
                let common = last.iter().zip(&parts).take_while(|(a, b)| a == b).count();
                for (depth, folder) in parts
                    .iter()
                    .enumerate()
                    .take(parts.len().saturating_sub(1))
                    .skip(common)
                {
                    ui.horizontal(|ui| {
                        ui.add_space(depth as f32 * 16.0);
                        ui.label(
                            RichText::new(format!("{}  {folder}/", vyron_panel::icons::FOLDER))
                                .color(colors.text_muted),
                        );
                    });
                }
                last = parts.clone();
                let ex = &s.exchanges[i];
                let issues = vyron_security::seclab::passive(ex).len();
                ui.horizontal(|ui| {
                    ui.add_space(parts.len().saturating_sub(1) as f32 * 16.0);
                    ui.label(
                        RichText::new(ex.status.to_string())
                            .monospace()
                            .size(11.0)
                            .color(status_colour(ex.status, colors)),
                    );
                    let name = parts.last().cloned().unwrap_or_else(|| "/".to_owned());
                    if ui
                        .link(RichText::new(name).monospace().size(11.5))
                        .clicked()
                    {
                        s.selected = Some(i);
                        s.tab = Tab::History;
                    }
                    if issues > 0 {
                        chip(ui, &issues.to_string(), colors.warning, colors);
                    }
                });
            }
        });
}

fn history_tab(
    ui: &mut Ui,
    s: &mut SecurityLabState,
    t: &Strings,
    colors: &Palette,
    asked: &mut Asked,
) {
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut s.filter)
                .hint_text(t.sl_filter)
                .desired_width(300.0),
        );
    });
    let height = ui.available_height();
    let filter = vyron_core::folded(&s.filter);
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(520.0);
            ui.set_height(height);
            ScrollArea::vertical()
                .id_salt("vyron-security-lab-history")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for (i, ex) in s.exchanges.iter().enumerate() {
                        if !filter.is_empty()
                            && !vyron_core::folded(&ex.url).contains(&filter)
                            && !ex.status.to_string().contains(&filter)
                        {
                            continue;
                        }
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("{:>4}", ex.id))
                                    .monospace()
                                    .size(11.0)
                                    .color(colors.text_muted),
                            );
                            ui.label(
                                RichText::new(format!("{:>3}", ex.status))
                                    .monospace()
                                    .size(11.0)
                                    .color(status_colour(ex.status, colors)),
                            );
                            let path = seclab::path_of(&ex.url);
                            let q = ex
                                .url
                                .split_once('?')
                                .map(|(_, q)| format!("?{q}"))
                                .unwrap_or_default();
                            let label = RichText::new(format!("{path}{q}")).monospace().size(11.5);
                            if ui.selectable_label(s.selected == Some(i), label).clicked() {
                                s.selected = Some(i);
                            }
                            ui.label(
                                RichText::new(format!("{} ms", ex.millis))
                                    .size(10.5)
                                    .color(colors.text_muted),
                            );
                        });
                    }
                });
        });
        ui.separator();
        ui.vertical(|ui| {
            ui.set_height(height);
            let Some(ex) = s.selected.and_then(|i| s.exchanges.get(i)) else {
                ui.label(RichText::new(t.sl_pick).color(colors.text_muted));
                return;
            };
            let i = s.selected.unwrap_or(0);
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(format!("{} {}", ex.method, ex.url))
                        .monospace()
                        .strong(),
                );
            });
            ui.horizontal(|ui| {
                if ui
                    .button(format!("{}  {}", vyron_panel::icons::PLAY, t.sl_resend))
                    .on_hover_text(t.sl_resend_hint)
                    .clicked()
                {
                    asked.resend = Some(i);
                }
                if ui.button(t.sl_compare_a).clicked() {
                    s.compare.0 = Some(i);
                }
                if ui.button(t.sl_compare_b).clicked() {
                    s.compare.1 = Some(i);
                    if s.compare.0.is_some() {
                        s.tab = Tab::Compare;
                    }
                }
                if ui
                    .button(format!(
                        "{}  {}",
                        vyron_panel::icons::COPY,
                        t.sl_copy_answer
                    ))
                    .clicked()
                {
                    asked.copy = Some(ex.answer_text());
                }
            });
            if let Some(e) = &ex.error {
                ui.label(RichText::new(e).color(colors.error));
            }
            let found = seclab::passive(ex);
            if !found.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    for (id, _) in &found {
                        let (sev, ..) = seclab::kind(id);
                        chip(ui, texts(t, id).0, severity_colour(sev, colors), colors);
                    }
                });
            }
            ScrollArea::vertical()
                .id_salt("vyron-security-lab-answer")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let mut text = ex.answer_text();
                    if text.len() > 60_000 {
                        let mut cut = 60_000;
                        while !text.is_char_boundary(cut) {
                            cut -= 1;
                        }
                        text.truncate(cut);
                        text.push_str("\n…");
                    }
                    ui.add(
                        egui::Label::new(
                            RichText::new(text)
                                .monospace()
                                .size(11.0)
                                .color(colors.text),
                        )
                        .wrap(),
                    );
                });
        });
    });
}

fn compare_tab(ui: &mut Ui, s: &mut SecurityLabState, t: &Strings, colors: &Palette) {
    let label = |i: Option<usize>, s: &SecurityLabState| {
        i.and_then(|i| s.exchanges.get(i)).map_or_else(
            || t.sl_pick_one.to_owned(),
            |e| format!("#{} {} {}", e.id, e.status, seclab::path_of(&e.url)),
        )
    };
    ui.horizontal(|ui| {
        for side in 0..2 {
            let current = if side == 0 { s.compare.0 } else { s.compare.1 };
            egui::ComboBox::from_id_salt(("vyron-lab-compare", side))
                .width(360.0)
                .selected_text(label(current, s))
                .show_ui(ui, |ui| {
                    for (i, e) in s.exchanges.iter().enumerate() {
                        let text = format!("#{} {} {}", e.id, e.status, seclab::path_of(&e.url));
                        if ui.selectable_label(current == Some(i), text).clicked() {
                            if side == 0 {
                                s.compare.0 = Some(i);
                            } else {
                                s.compare.1 = Some(i);
                            }
                        }
                    }
                });
        }
    });
    let (Some(a), Some(b)) = (
        s.compare.0.and_then(|i| s.exchanges.get(i)),
        s.compare.1.and_then(|i| s.exchanges.get(i)),
    ) else {
        ui.label(RichText::new(t.sl_compare_hint).color(colors.text_muted));
        return;
    };
    let (ta, tb) = (a.answer_text(), b.answer_text());
    let la: Vec<&str> = ta.lines().take(5000).collect();
    let lb: Vec<&str> = tb.lines().take(5000).collect();
    let hunks = vyron_git::diff_lines(&la, &lb);
    if hunks.is_empty() {
        ui.label(RichText::new(t.sl_same).color(colors.success));
        return;
    }
    ui.label(RichText::new(fill(t.sl_differences, &[&hunks.len()])).color(colors.text_muted));
    ScrollArea::vertical()
        .id_salt("vyron-security-lab-diff")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for h in hunks.iter().take(300) {
                ui.label(
                    RichText::new(format!("@@ {} / {}", h.old.start + 1, h.new.start + 1))
                        .monospace()
                        .size(10.5)
                        .color(colors.info),
                );
                for l in &la[h.old.clone()] {
                    ui.label(
                        RichText::new(format!("- {l}"))
                            .monospace()
                            .size(11.0)
                            .color(colors.error),
                    );
                }
                for l in &lb[h.new.clone()] {
                    ui.label(
                        RichText::new(format!("+ {l}"))
                            .monospace()
                            .size(11.0)
                            .color(colors.success),
                    );
                }
            }
        });
}

fn tokens_tab(
    ui: &mut Ui,
    s: &mut SecurityLabState,
    t: &Strings,
    colors: &Palette,
    asked: &mut Asked,
) {
    ScrollArea::vertical()
        .id_salt("vyron-security-lab-tokens")
        .auto_shrink([false, false])
        .show(ui, |ui| tokens(ui, s, t, colors, asked));
}

/// The cookie to collect, the tokens and what they are worth.
fn tokens(ui: &mut Ui, s: &mut SecurityLabState, t: &Strings, colors: &Palette, asked: &mut Asked) {
    ui.add(
        egui::Label::new(
            RichText::new(t.sl_tokens_intro)
                .size(12.0)
                .color(colors.text_muted),
        )
        .wrap(),
    );
    let mut names: Vec<String> = s.exchanges.iter().flat_map(seclab::cookie_names).collect();
    names.sort();
    names.dedup();
    if s.cookie.is_empty()
        && let Some(n) = names.first()
    {
        s.cookie = n.clone();
    }
    ui.horizontal(|ui| {
        ui.label(t.sl_cookie);
        egui::ComboBox::from_id_salt("vyron-lab-cookie")
            .selected_text(if s.cookie.is_empty() {
                t.sl_no_cookie
            } else {
                s.cookie.as_str()
            })
            .show_ui(ui, |ui| {
                for n in &names {
                    if ui.selectable_label(s.cookie == *n, n).clicked() {
                        s.cookie = n.clone();
                    }
                }
            });
        ui.add(egui::TextEdit::singleline(&mut s.cookie).desired_width(140.0));
        let l = ui.label(t.sl_samples);
        ui.add(egui::DragValue::new(&mut s.samples).range(10..=500))
            .labelled_by(l.id);
        if s.collecting() {
            vyron_panel::spinner::spinner(ui);
        } else if ui
            .add_enabled(
                !s.cookie.trim().is_empty() && s.may_start(),
                egui::Button::new(t.sl_collect),
            )
            .clicked()
        {
            asked.collect = true;
        }
    });
    ui.label(
        RichText::new(t.sl_paste)
            .size(11.5)
            .color(colors.text_muted),
    );
    // The field scrolls on its own: hundreds of tokens would push their
    // verdict far below.
    ScrollArea::vertical()
        .id_salt("vyron-security-lab-pasted")
        .max_height(170.0)
        .show(ui, |ui| {
            ui.add(
                egui::TextEdit::multiline(&mut s.tokens_text)
                    .font(egui::TextStyle::Monospace)
                    .desired_rows(6)
                    .desired_width(f32::INFINITY),
            );
        });
    if ui
        .add_enabled(
            !s.tokens_text.trim().is_empty(),
            egui::Button::new(t.sl_measure),
        )
        .clicked()
    {
        asked.measure = true;
    }
    let Some(m) = &s.tokens else { return };
    let (verdict, color) = match m.strength {
        Strength::Strong => (t.sl_strong, colors.success),
        Strength::Weak => (t.sl_weak, colors.warning),
        Strength::Guessable => (t.sl_guessable, colors.error),
        Strength::TooFew => (t.sl_too_few, colors.text_muted),
    };
    ui.add_space(6.0);
    Frame::new()
        .fill(mix(colors.background, color, 0.12))
        .corner_radius(8)
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(verdict).strong().color(color));
            ui.label(fill(
                t.sl_token_stats,
                &[
                    &m.count,
                    &m.unique,
                    &format!("{}–{}", m.lengths.0, m.lengths.1),
                    &m.alphabet,
                    &format!("{:.0}", m.measured),
                    &format!("{:.0}", m.possible),
                    &m.fixed,
                ],
            ));
            if m.sequential {
                ui.label(RichText::new(t.sl_sequential).color(colors.error));
            }
            if m.unique < m.count {
                ui.label(
                    RichText::new(fill(t.sl_repeated, &[&(m.count - m.unique)]))
                        .color(colors.error),
                );
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::Stage;
    use std::io::{BufRead, BufReader, Write};
    use vyron_panel::fake::Fake;

    /// A small shop on this computer, with its faults: a cookie anyone can
    /// guess, a form without a token, its repository left in public.
    fn shop() -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            let mut visitors = 1000;
            for mut stream in listener.incoming().flatten() {
                let mut lines = BufReader::new(&stream).lines().map_while(Result::ok);
                let first = lines.next().unwrap_or_default();
                // The rest of the request, up to its empty line.
                lines.take_while(|line| !line.is_empty()).for_each(drop);
                let html = "Content-Type: text/html\r\n";
                let (status, headers, body) = match first.split(' ').nth(1).unwrap_or_default() {
                    "/" => {
                        visitors += 1;
                        let cookie = format!("{html}Set-Cookie: sid={visitors}\r\n");
                        (200, cookie, "<a href=\"/shop/cart\">Cart</a>")
                    }
                    "/shop/cart" => {
                        let form = "<form method=\"post\" action=\"/pay\"></form>";
                        (200, html.to_owned(), form)
                    }
                    "/.git/HEAD" => (200, String::new(), "ref: refs/heads/main\n"),
                    _ => (404, String::new(), "not found"),
                };
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status} X\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        format!("http://{address}")
    }

    /// The shop, visited.
    fn visited() -> (String, Stage<SecurityLabState>) {
        let site = shop();
        let mut stage = Stage::<SecurityLabState>::open(Fake {
            answer: "Block the hidden files first.".into(),
            ..Fake::default()
        });
        stage.write("https://your-site.com or localhost:3000", &site);
        stage.click("Start");
        stage.wait(|p| !p.view.running() && !p.view.exchanges.is_empty());
        (site, stage)
    }

    #[test]
    fn a_visit_shows_the_faults_of_the_site_and_writes_them_in_a_report() {
        let (site, mut stage) = visited();
        // The home, robots.txt, the sitemap, the cart, where its form goes,
        // then the files that should not be public.
        let requests = 5 + seclab::PROBES.len();
        stage.assert_shows(&[
            &format!("1 high · 3 medium · 2 low · {requests} requests"),
            "Issues (7)",
            "Score 45/100",
            "Git or SVN repository public",
            "CWE-527",
            "Badly protected cookie",
            "Form without a CSRF token",
            "No security.txt",
        ]);
        stage.assert_hides(&["Public .env file"]);
        stage.click("Badly protected cookie");
        stage.assert_shows(&["sid: HttpOnly, SameSite"]);
        stage.click("Explain the fixes with AI");
        stage.assert_shows(&["Block the hidden files first."]);
        let asked = stage.host().asked.pop().expect("a question");
        assert!(asked.contains("Git or SVN repository public"), "{asked}");
        stage.click("Report");
        let report = stage.host().scratch.pop().expect("a report");
        assert!(report.contains("45/100"), "{report}");
        let place = format!("- {site}/.git/HEAD — `ref: refs/heads/main`");
        assert!(report.contains(&place), "{report}");
        assert!(!stage.view().open);
    }

    #[test]
    fn a_page_of_the_map_shows_its_answer_compared_and_sent_again() {
        let (site, mut stage) = visited();
        stage.click("Site map");
        stage.assert_shows(&["shop/", "robots.txt"]);
        stage.click("cart");
        stage.assert_shows(&[&format!("GET {site}/shop/cart"), "action=\"/pay\""]);
        stage.click("Compare (A)");
        stage.write("Filter (address or status)", ".git");
        stage.assert_hides(&["/robots.txt"]);
        stage.click("/.git/HEAD");
        stage.click("With (B)");
        stage.assert_shows(&["200 /shop/cart", "200 /.git/HEAD"]);
        stage.assert_shows(&["- content-type: text/html", "+ ref: refs/heads/main"]);
        stage.click("History");
        stage.click("Send again");
        let request = stage.host().scratch.pop().expect("a request");
        assert!(
            request.contains(&format!("GET {site}/.git/HEAD\n")),
            "{request}"
        );
        assert!(!stage.view().open);
    }

    #[test]
    fn cookies_that_follow_each_other_are_told_guessable() {
        let (_, mut stage) = visited();
        stage.click("Tokens");
        stage.assert_shows(&["sid"]);
        stage.write("40", "10");
        stage.key(egui::Key::Enter, egui::Modifiers::NONE);
        stage.click("Collect");
        stage.wait(|p| p.view.tokens.is_some());
        stage.assert_shows(&[
            "Guessable: they follow each other or repeat.",
            "10 tokens, 10 different · length 4–4",
            "The tokens follow each other",
        ]);
    }

    #[test]
    fn an_address_of_an_open_issue_leads_to_its_answer() {
        let (site, mut stage) = visited();
        let address = format!("{site}/.git/HEAD");
        stage.click("Git or SVN repository public");
        stage.click(&address);
        assert!(stage.view().tab == Tab::History);
        stage.assert_shows(&[&format!("GET {address}"), "ref: refs/heads/main"]);
        // What was copied is an answer, not a configuration.
        stage.click("Copy the answer");
        let said = stage.host().said.pop().map(|(_, text)| text);
        assert_eq!(said.as_deref(), Some("Copied to the clipboard."));

        // The rest of the card still folds it.
        stage.click("Issues (7)");
        stage.assert_shows(&[&address]);
        stage.click("Block hidden files in the server");
        stage.assert_hides(&[&address]);
        stage.click("Git or SVN repository public");
        stage.assert_shows(&[&address]);
        stage.click("CWE-527");
        stage.assert_hides(&[&address]);
    }

    #[test]
    fn many_tokens_leave_their_verdict_in_sight() {
        let (_, mut stage) = visited();
        stage.click("Tokens");
        stage.click("Collect");
        stage.wait(|p| p.view.tokens.is_some());
        stage.assert_shows(&[
            "Guessable: they follow each other or repeat.",
            "40 tokens, 40 different",
        ]);
    }

    #[test]
    fn the_tokens_scroll_in_a_small_window() {
        let state = SecurityLabState {
            tokens_text: "a1b2c3d4\n".repeat(500),
            tokens: Some(seclab::measure(&["a1b2c3d4".to_owned()])),
            ..SecurityLabState::default()
        };
        // The stage is told closed when the tab takes more than it has.
        let mut stage = Stage::with(Fake::default(), state, |ui, view, _, t, colors| {
            if !view.open {
                return false;
            }
            let ctx = ui.ctx().clone();
            let area = egui::Area::new(egui::Id::unique("small"));
            let used = area.show(&ctx, |ui| {
                ui.set_max_size(egui::vec2(900.0, 150.0));
                tokens_tab(ui, view, t, colors, &mut Asked::default());
            });
            used.response.rect.height() > 151.0
        });
        stage.view().open = true;
        stage.draw();
        stage.assert_shows(&["Samples"]);
        assert!(!stage.closed(), "the tab goes past its window");
    }

    #[test]
    fn a_site_of_someone_else_is_not_visited_without_leave() {
        let mut stage = Stage::<SecurityLabState>::open(Fake::default());
        stage.write(
            "https://your-site.com or localhost:3000",
            "https://shop.example",
        );
        stage.assert_shows(&["I have its owner's written permission"]);
        stage.click("Start");
        assert!(!stage.view().running());
        stage.click("I have its owner's written permission");
        assert!(stage.view().may_start());
        // Said of this site, not of the next one: it is asked again.
        stage.view().url = "https://shop.example/cart".into();
        stage.draw();
        assert!(stage.view().may_start());
        stage.view().url = "https://other.example".into();
        assert!(!stage.view().may_start());
        stage.draw();
        assert!(!stage.view().allowed);
        stage.view().url = "https://shop.example".into();
        stage.draw();
        assert!(!stage.view().may_start());
    }
}
