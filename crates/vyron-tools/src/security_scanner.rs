//! Security Scanner: the weaknesses of the project's own code, each with
//! its CWE, its category of the OWASP Top 10 and how to fix it; the model
//! explains one in its context or proposes a fix, read before it is
//! applied (`vyron-security`).

use egui::{Color32, Frame, Margin, RichText, ScrollArea, Sense, Ui};
use std::path::PathBuf;
use vyron_core::Strings;
use vyron_core::folded;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_core::paths::readable;
use vyron_panel::ai_job::{AboutFile, AiJob};
use vyron_panel::host::Host;
use vyron_panel::host::MarkdownView;
use vyron_panel::look::{Palette, mix};
use vyron_panel::modal::{self, chip};
use vyron_panel::task::{self, Task};
use vyron_panel::tool::Tool;
use vyron_panel::unread::Unread;
use vyron_security::security::{Finding, OWASP, Report, Severity};
use vyron_security::veil::Hidden;

/// How many lines around a finding are sent to the model.
const AROUND: usize = 6;

/// The part of a file a fix replaces.
#[derive(Debug, Clone)]
pub struct Excerpt {
    /// The file, relative to the root.
    pub file: PathBuf,
    /// The first line, from 0.
    pub start: usize,
    /// The lines as they were when the model was asked.
    pub lines: Vec<String>,
}

/// A question asked to the model about a finding.
pub struct AiTask {
    /// The finding, by its index.
    pub finding: usize,
    /// A fix (true) or an explanation.
    pub fix: bool,
    /// The lines around the finding.
    pub excerpt: Excerpt,
    /// The answer.
    pub job: AiJob,
}

/// The Security Scanner window.
#[derive(Default)]
pub struct SecurityScannerState {
    /// Whether it is open.
    pub open: bool,
    /// The project read.
    pub root: Option<PathBuf>,
    /// What was found.
    pub data: Option<Report>,
    /// Only the findings of this severity, or all.
    pub only: Option<Severity>,
    /// Only the findings of this OWASP category, or all.
    pub owasp: Option<&'static str>,
    /// Only the findings whose file, rule or CWE holds this.
    pub find: String,
    /// Whether the findings in tests and examples are left out.
    pub hide_tests: bool,
    /// The finding picked, by its index.
    pub selected: Option<usize>,
    /// What the model is answering.
    pub ai: Option<AiTask>,
    job: Option<Task<Report>>,
    /// What the last reading of the project left out.
    unread: Unread,
}

impl SecurityScannerState {
    /// Whether the project is being read.
    pub fn reading(&self) -> bool {
        self.job.is_some()
    }

    /// The findings shown, by their index.
    pub fn shown(&self, t: &Strings) -> Vec<usize> {
        let Some(data) = &self.data else {
            return Vec::new();
        };
        let find = folded(self.find.trim());
        (0..data.findings.len())
            .filter(|&i| {
                let f = &data.findings[i];
                self.only.is_none_or(|s| f.rule.severity == s)
                    && self.owasp.is_none_or(|o| f.rule.owasp == o)
                    && !(self.hide_tests && f.in_tests)
                    && (find.is_empty()
                        || folded(&f.file.to_string_lossy()).contains(&find)
                        || f.rule.id.contains(&find)
                        || format!("cwe-{}", f.rule.cwe).contains(&find)
                        || folded(title(t, f.rule.id)).contains(&find))
            })
            .collect()
    }
}

/// The title and the advice of a rule.
pub fn texts(t: &Strings, id: &str) -> (&'static str, &'static str) {
    match id {
        "sql_injection" => (t.sc_r_sql_injection, t.sc_a_sql_injection),
        "command_injection" => (t.sc_r_command_injection, t.sc_a_command_injection),
        "code_eval" => (t.sc_r_code_eval, t.sc_a_code_eval),
        "xss" => (t.sc_r_xss, t.sc_a_xss),
        "deserialization" => (t.sc_r_deserialization, t.sc_a_deserialization),
        "weak_hash" => (t.sc_r_weak_hash, t.sc_a_weak_hash),
        "weak_cipher" => (t.sc_r_weak_cipher, t.sc_a_weak_cipher),
        "insecure_random" => (t.sc_r_insecure_random, t.sc_a_insecure_random),
        "tls_unchecked" => (t.sc_r_tls_unchecked, t.sc_a_tls_unchecked),
        "debug_on" => (t.sc_r_debug_on, t.sc_a_debug_on),
        "cors_any" => (t.sc_r_cors_any, t.sc_a_cors_any),
        "jwt_unchecked" => (t.sc_r_jwt_unchecked, t.sc_a_jwt_unchecked),
        "path_traversal" => (t.sc_r_path_traversal, t.sc_a_path_traversal),
        "ssrf" => (t.sc_r_ssrf, t.sc_a_ssrf),
        "open_redirect" => (t.sc_r_open_redirect, t.sc_a_open_redirect),
        "xxe" => (t.sc_r_xxe, t.sc_a_xxe),
        "cookie_flags" => (t.sc_r_cookie_flags, t.sc_a_cookie_flags),
        "csrf_off" => (t.sc_r_csrf_off, t.sc_a_csrf_off),
        "secret_logged" => (t.sc_r_secret_logged, t.sc_a_secret_logged),
        "pipe_to_shell" => (t.sc_r_pipe_to_shell, t.sc_a_pipe_to_shell),
        "docker_unpinned" => (t.sc_r_docker_unpinned, t.sc_a_docker_unpinned),
        "docker_root" => (t.sc_r_docker_root, t.sc_a_docker_root),
        "world_writable" => (t.sc_r_world_writable, t.sc_a_world_writable),
        "actions_injection" => (t.sc_r_actions_injection, t.sc_a_actions_injection),
        "untrusted_trigger" => (t.sc_r_untrusted_trigger, t.sc_a_untrusted_trigger),
        "container_privileged" => (t.sc_r_container_privileged, t.sc_a_container_privileged),
        "docker_socket" => (t.sc_r_docker_socket, t.sc_a_docker_socket),
        "host_namespace" => (t.sc_r_host_namespace, t.sc_a_host_namespace),
        "privilege_escalation" => (t.sc_r_privilege_escalation, t.sc_a_privilege_escalation),
        "database_port_public" => (t.sc_r_database_port_public, t.sc_a_database_port_public),
        "image_unpinned" => (t.sc_r_image_unpinned, t.sc_a_image_unpinned),
        "open_ingress" => (t.sc_r_open_ingress, t.sc_a_open_ingress),
        "public_storage" => (t.sc_r_public_storage, t.sc_a_public_storage),
        "storage_unencrypted" => (t.sc_r_storage_unencrypted, t.sc_a_storage_unencrypted),
        "plain_password" => (t.sc_r_plain_password, t.sc_a_plain_password),
        "actions_write_all" => (t.sc_r_actions_write_all, t.sc_a_actions_write_all),
        "actions_unpinned" => (t.sc_r_actions_unpinned, t.sc_a_actions_unpinned),
        "actions_secret_echo" => (t.sc_r_actions_secret_echo, t.sc_a_actions_secret_echo),
        "untrusted_checkout" => (t.sc_r_untrusted_checkout, t.sc_a_untrusted_checkout),
        "hardcoded_secret" => (t.sc_r_hardcoded_secret, t.sc_a_hardcoded_secret),
        _ => ("", ""),
    }
}

/// The title of a rule.
pub fn title(t: &Strings, id: &str) -> &'static str {
    texts(t, id).0
}

/// The lines a fix writes: the code proposed, with the blank lines the
/// excerpt had before and after it kept.
pub fn fitted(excerpt: &[String], code: &str) -> Vec<String> {
    let blank = |l: &String| l.trim().is_empty();
    let lead = excerpt.iter().take_while(|l| blank(l)).count();
    let trail = if lead == excerpt.len() {
        0
    } else {
        excerpt.iter().rev().take_while(|l| blank(l)).count()
    };
    let mut lines: Vec<String> = code.lines().map(str::to_owned).collect();
    while lines.first().is_some_and(blank) {
        lines.remove(0);
    }
    while lines.last().is_some_and(blank) {
        lines.pop();
    }
    let mut out = excerpt[..lead].to_vec();
    out.extend(lines);
    out.extend_from_slice(&excerpt[excerpt.len() - trail..]);
    out
}

/// A text with the code proposed in the place of its `lines` from the line
/// `start`, and all the others left as they are, their endings too; none when
/// they are not there any more.
fn replaced(text: &str, start: usize, lines: &[String], code: &str) -> Option<String> {
    let all: Vec<&str> = text.split_inclusive('\n').collect();
    let end = start + lines.len();
    let old = all.get(start..end)?;
    if !old.iter().copied().flat_map(str::lines).eq(lines) {
        return None;
    }
    let ending = match old.first().or(all.first()) {
        Some(line) if line.ends_with("\r\n") => "\r\n",
        _ => "\n",
    };
    let mut new = fitted(lines, code).join(ending);
    if !new.is_empty() && old.last().is_some_and(|line| line.ends_with('\n')) {
        new.push_str(ending);
    }
    Some(all[..start].concat() + &new + &all[end..].concat())
}

/// The colour of a severity.
pub(crate) fn colour(severity: Severity, colors: &Palette) -> Color32 {
    match severity {
        Severity::High => colors.error,
        Severity::Medium => colors.warning,
        Severity::Low => colors.info,
    }
}

/// A severity in words.
pub(crate) fn severity_name(severity: Severity, t: &Strings) -> &'static str {
    match severity {
        Severity::High => t.sc_high,
        Severity::Medium => t.sc_medium,
        Severity::Low => t.sc_low,
    }
}

pub use crate::grade_colour;

/// A SARIF report that says what its run did not read.
fn with_notice(sarif: String, text: &str) -> String {
    let Ok(mut report) = serde_json::from_str::<serde_json::Value>(&sarif) else {
        return sarif;
    };
    report["runs"][0]["invocations"] = serde_json::json!([{
        "executionSuccessful": true,
        "toolExecutionNotifications": [{ "level": "warning", "message": { "text": text } }],
    }]);
    serde_json::to_string_pretty(&report).unwrap_or(sarif)
}

/// The report in Markdown.
pub fn markdown(data: &Report, unread: &Unread, t: &Strings) -> String {
    let score = data.score();
    let mut out = format!(
        "# {}\n\n**{}: {score}/100 ({})** · {}\n\n",
        t.sc_title,
        t.sc_score,
        Report::grade(score),
        fill(
            t.sc_summary,
            &[&data.findings.len(), &files_with(data), &data.files]
        ),
    );
    if let Some(left_out) = unread.text(t) {
        out.push_str(&format!("> {left_out}\n\n"));
    }
    out.push_str("| | CWE | OWASP | |\n|---|---|---|---|\n");
    for f in &data.findings {
        out.push_str(&format!(
            "| {} — {} | CWE-{} | {} | `{}:{}` |\n",
            severity_name(f.rule.severity, t),
            title(t, f.rule.id),
            f.rule.cwe,
            f.rule.owasp,
            f.file.display(),
            f.line + 1
        ));
    }
    out
}

/// How many files have findings.
fn files_with(data: &Report) -> usize {
    let mut files: Vec<&PathBuf> = data.findings.iter().map(|f| &f.file).collect();
    files.sort();
    files.dedup();
    files.len()
}

/// Where the finding `i` of `old` is in `new`, a later reading; `None` when
/// it is no longer there. Lines written above it move it; among findings
/// alike in a file, its rank tells which one it is, if none came or went.
fn found_again(old: &[Finding], i: usize, new: &[Finding]) -> Option<usize> {
    let f = old.get(i)?;
    let alike = |all: &[Finding]| -> Vec<usize> {
        let same =
            |g: &Finding| g.file == f.file && g.rule.id == f.rule.id && g.context == f.context;
        (0..all.len()).filter(|&k| same(&all[k])).collect()
    };
    let (before, after) = (alike(old), alike(new));
    if before.len() != after.len() {
        return None;
    }
    let rank = before.iter().position(|&k| k == i)?;
    after.get(rank).copied()
}

/// What the window asks the workbench to do.
#[derive(Default)]
struct Asked {
    goto: Option<(PathBuf, usize, usize)>,
    ai: Option<(usize, bool)>,
    apply: bool,
    sarif: bool,
    copy: Option<String>,
    url: Option<String>,
}

impl SecurityScannerState {
    /// Opens the Security Scanner and reads the project.
    fn show_security_scanner(&mut self, host: &mut dyn Host) {
        let root = host.root();
        if root != self.root {
            self.forget();
        }
        self.root = root;
        self.open = true;
        self.read_security(host);
    }

    fn read_security(&mut self, host: &mut dyn Host) {
        // The work before is told to stop.
        self.job = None;
        let Some(root) = self.root.clone() else {
            return;
        };
        let exclude = host.exclude();
        self.unread = host.unread();
        self.job = Some(Task::spawn("vyron-security", &host.repaint(), move |w| {
            vyron_security::security::scan(&root, &exclude, w.stop_flag())
        }));
    }

    /// Takes what the reading found, and what the model answers.
    fn security_poll(&mut self, host: &mut dyn Host) {
        if let Some(data) = task::take(&mut self.job, host, |t| t.sc_title) {
            // Keep the finding picked if it is still there.
            let picked = self
                .selected
                .and_then(|i| self.data.as_ref()?.findings.get(i).cloned());
            self.selected = picked.and_then(|p| {
                data.findings
                    .iter()
                    .position(|f| f.file == p.file && f.rule.id == p.rule.id && f.line == p.line)
            });
            // The model answered about a finding, not about its place in the
            // list: the answer follows it, and goes with it.
            let old = self.data.as_ref().map_or(&[][..], |d| &d.findings);
            self.ai = self.ai.take().and_then(|task| {
                let finding = found_again(old, task.finding, &data.findings)?;
                Some(AiTask { finding, ..task })
            });
            self.data = Some(data);
        }
        if let Some(task) = &mut self.ai {
            task.job.poll();
        }
    }

    /// Asks the model to explain a finding, or to fix it.
    fn ask_security_ai(&mut self, host: &mut dyn Host, i: usize, fix: bool) {
        let t = host.strings();
        let (Some(root), Some(data)) = (&self.root, &self.data) else {
            return;
        };
        let Some(f) = data.findings.get(i).cloned() else {
            return;
        };
        let text = std::fs::read_to_string(root.join(&f.file)).unwrap_or_default();
        let all: Vec<&str> = text.lines().collect();
        let start = f.line.saturating_sub(AROUND);
        let end = (f.line + AROUND + 1).min(all.len());
        let lines: Vec<String> = all
            .get(start..end)
            .unwrap_or_default()
            .iter()
            .map(|l| (*l).to_owned())
            .collect();
        let (name, advice) = texts(t, f.rule.id);
        let advice = if fix {
            format!("\n{advice}")
        } else {
            String::new()
        };
        let before = format!(
            "{name} (CWE-{}, OWASP {}).{advice}\n\nFile: {} — line {}\n\n```\n",
            f.rule.cwe,
            f.rule.owasp,
            f.file.display(),
            f.line + 1,
        );
        // The whole file: a secret these lines say again, or cut in two, is
        // known.
        let from: usize = all.iter().take(start).map(|l| l.len() + 1).sum();
        let text = all.join("\n");
        let piece = from.min(text.len())..(from + lines.join("\n").len()).min(text.len());
        let question = AboutFile {
            file: root.join(&f.file),
            before,
            text,
            piece,
            after: "\n```".to_owned(),
            rewrites: fix,
            // With the number of each, to be told of.
            numbered: (!fix).then_some(start + 1),
        };
        let system = if fix {
            t.sc_ai_fix_system
        } else {
            t.sc_ai_explain_system
        };
        let job = host.ask_ai_about(system, question);
        self.ai = Some(AiTask {
            finding: i,
            fix,
            excerpt: Excerpt {
                file: f.file,
                start,
                lines,
            },
            job,
        });
    }

    /// Writes the fix the model proposed in place of its lines, if the
    /// file has not moved since; then reads the project again.
    fn apply_security_fix(&mut self, host: &mut dyn Host) {
        let t = host.strings();
        let Some(root) = self.root.clone() else {
            return;
        };
        let Some(task) = &self.ai else {
            return;
        };
        if !task.fix || !task.job.done || task.job.error.is_some() {
            return;
        }
        let excerpt = task.excerpt.clone();
        let code = task.job.code();
        let path = root.join(&excerpt.file);
        let real = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
        if host.is_unsaved(&real) {
            host.say(Level::Warn, fill(t.sc_unsaved, &[&excerpt.file.display()]));
            return;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            return;
        };
        let Some(new) = replaced(&text, excerpt.start, &excerpt.lines, &code) else {
            host.say(Level::Warn, t.sc_changed.to_owned());
            return;
        };
        match host.write(&root, &path, new.as_bytes()) {
            Ok(()) => {
                host.say(
                    Level::Info,
                    fill(
                        t.sc_applied,
                        &[&excerpt.file.display(), &(excerpt.start + 1)],
                    ),
                );
                self.ai = None;
                self.read_security(host);
            }
            Err(e) => host.say(
                Level::Error,
                fill(
                    t.save_error,
                    &[&excerpt.file.display(), &t.plain(&e.to_string())],
                ),
            ),
        }
    }

    /// Writes the report as SARIF at the root of the project.
    fn save_sarif(&mut self, host: &mut dyn Host) {
        let t = host.strings();
        let (Some(root), Some(data)) = (self.root.clone(), &self.data) else {
            return;
        };
        let path = root.join("security.sarif");
        if host.keeps_from_writing(&path) {
            return;
        }
        let mut sarif = data.sarif(|id| title(t, id).to_owned());
        if let Some(left_out) = self.unread.text(t) {
            sarif = with_notice(sarif, &left_out);
        }
        match host.write(&root, &path, sarif.as_bytes()) {
            Ok(()) => host.say(Level::Info, fill(t.sc_saved, &[&readable(&path)])),
            Err(e) => host.say(
                Level::Error,
                fill(t.save_error, &[&readable(&path), &t.plain(&e.to_string())]),
            ),
        }
    }
}

impl SecurityScannerState {
    /// Lets go of the project read: what is asked for it, what was found.
    fn forget(&mut self) {
        self.job = None;
        self.root = None;
        self.data = None;
        self.selected = None;
        self.ai = None;
        self.find.clear();
        self.unread = Unread::default();
    }
}

impl Tool for SecurityScannerState {
    fn is_open(&self) -> bool {
        self.open
    }

    fn unread(&self) -> Option<&Unread> {
        Some(&self.unread)
    }

    fn show(&mut self, host: &mut dyn Host) {
        self.show_security_scanner(host);
    }

    fn leave(&mut self, _host: &mut dyn Host, _left: &std::path::Path) {
        self.forget();
    }

    fn poll(&mut self, host: &mut dyn Host) {
        self.security_poll(host);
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

/// The window of the Security Scanner.
fn window(
    me: &mut SecurityScannerState,
    host: &mut dyn Host,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) -> bool {
    if !me.open {
        return false;
    }
    let mut closed = false;
    let mut asked = Asked::default();
    let subtitle = match &me.data {
        Some(d) => fill(t.sc_summary, &[&d.findings.len(), &files_with(d), &d.files]),
        None => String::new(),
    };
    let view = host.markdown_view();
    let state = &mut *me;
    let header = modal::show(
        ctx,
        "vyron-security-scanner",
        t,
        colors,
        (vyron_panel::icons::LOCK, t.sc_title, &subtitle),
        (1240.0, 820.0),
        Some(t.pw_refresh),
        |ui| {
            if state.root.is_none() {
                ui.label(RichText::new(t.tm_no_folder).color(colors.text_muted));
                return;
            }
            ui.label(
                RichText::new(t.sc_intro)
                    .size(12.0)
                    .color(colors.text_muted),
            );
            ui.add_space(6.0);
            let reading = state.reading();
            let Some(data) = &state.data else {
                ui.horizontal(|ui| {
                    vyron_panel::spinner::spinner(ui);
                    ui.label(RichText::new(t.pw_reading).color(colors.text_muted));
                });
                return;
            };
            tiles(ui, data, &mut state.only, t, colors);
            ui.add_space(6.0);
            categories(ui, data, &mut state.owasp, t, colors);
            ui.add_space(6.0);
            if data.findings.is_empty() {
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), Sense::hover());
                    ui.painter().circle_filled(r.center(), 4.0, colors.success);
                    ui.label(RichText::new(t.sc_none).color(colors.text));
                });
                return;
            }
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut state.find)
                        .hint_text(t.sc_find)
                        .desired_width(300.0),
                );
                ui.checkbox(&mut state.hide_tests, t.sc_hide_tests);
                if data.ignored > 0 {
                    ui.label(
                        RichText::new(fill(t.sc_ignored, &[&data.ignored]))
                            .size(11.5)
                            .color(colors.text_muted),
                    );
                }
                if reading {
                    vyron_panel::spinner::spinner(ui);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(t.sc_copy_md).clicked() {
                        asked.copy = Some(markdown(data, &state.unread, t));
                    }
                    if ui
                        .button(t.sc_sarif)
                        .on_hover_text(t.sc_sarif_hint)
                        .clicked()
                    {
                        asked.sarif = true;
                    }
                });
            });
            if data.cut {
                ui.label(RichText::new(t.sc_cut).size(11.5).color(colors.warning));
            }
            ui.add_space(4.0);
            let shown = state.shown(t);
            let height = ui.available_height();
            ui.horizontal_top(|ui| {
                let width = (ui.available_width() * 0.5).max(360.0);
                ui.vertical(|ui| {
                    ui.set_width(width);
                    ui.set_height(height);
                    list(ui, data, &shown, &mut state.selected, t, colors);
                });
                ui.separator();
                ui.vertical(|ui| {
                    ui.set_height(height);
                    match state
                        .selected
                        .and_then(|i| data.findings.get(i).map(|f| (i, f)))
                    {
                        Some((i, f)) => {
                            detail(ui, i, f, (state.ai.as_ref(), view), t, colors, &mut asked);
                        }
                        None => {
                            ui.add_space(20.0);
                            ui.label(RichText::new(t.sc_pick).color(colors.text_muted));
                        }
                    }
                });
            });
        },
    );
    if header.refresh {
        me.read_security(host);
    }
    if let Some((i, fix)) = asked.ai {
        me.ask_security_ai(host, i, fix);
    }
    if asked.apply {
        me.apply_security_fix(host);
    }
    if asked.sarif {
        me.save_sarif(host);
    }
    if let Some(text) = asked.copy {
        ctx.copy_text(text);
        host.say(Level::Info, t.sc_copied.to_owned());
    }
    if let Some(url) = asked.url {
        ctx.open_url(egui::OpenUrl::new_tab(url));
    }
    if header.close && asked.goto.is_none() {
        let state = &mut *me;
        state.open = false;
        // The work before is told to stop.
        state.job = None;
        if let Some(task) = &mut state.ai {
            task.job.stop();
        }
        closed = true;
    }
    if let Some((rel, line, column)) = asked.goto
        && let Some(root) = me.root.clone()
    {
        me.open = false;
        host.open_file(root.join(rel), line, column);
    }
    closed
}

/// The score, then how many of each severity (a click keeps only them),
/// then how many files were read.
fn tiles(ui: &mut Ui, data: &Report, only: &mut Option<Severity>, t: &Strings, colors: &Palette) {
    let width = ((ui.available_width() - 4.0 * 8.0) / 5.0).max(120.0);
    let score = data.score();
    let grade = Report::grade(score);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        Frame::new()
            .fill(mix(colors.background, grade_colour(grade, colors), 0.12))
            .corner_radius(10)
            .inner_margin(Margin::symmetric(10, 7))
            .show(ui, |ui| {
                ui.set_width(width - 20.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(grade.to_string())
                            .size(30.0)
                            .strong()
                            .color(grade_colour(grade, colors)),
                    );
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(t.sc_score)
                                .size(11.0)
                                .color(colors.text_muted),
                        );
                        ui.label(
                            RichText::new(format!("{score}/100"))
                                .size(16.0)
                                .strong()
                                .color(colors.text),
                        );
                    });
                });
            });
        for severity in [Severity::High, Severity::Medium, Severity::Low] {
            let n = data.count(severity);
            let shade = if n == 0 {
                colors.text_muted
            } else {
                colour(severity, colors)
            };
            let picked = *only == Some(severity);
            let response = Frame::new()
                .fill(if picked {
                    mix(colors.background, shade, 0.2)
                } else {
                    colors.background
                })
                .corner_radius(10)
                .inner_margin(Margin::symmetric(10, 7))
                .show(ui, |ui| {
                    ui.set_width(width - 20.0);
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(severity_name(severity, t))
                                .size(11.0)
                                .color(colors.text_muted),
                        );
                        ui.label(
                            RichText::new(n.to_string())
                                .size(18.0)
                                .strong()
                                .color(shade),
                        );
                    });
                })
                .response
                .interact(Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if response.clicked() {
                *only = if picked { None } else { Some(severity) };
            }
        }
        Frame::new()
            .fill(colors.background)
            .corner_radius(10)
            .inner_margin(Margin::symmetric(10, 7))
            .show(ui, |ui| {
                ui.set_width(width - 20.0);
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(t.ug_files)
                            .size(11.0)
                            .color(colors.text_muted),
                    );
                    ui.label(
                        RichText::new(data.files.to_string())
                            .size(18.0)
                            .strong()
                            .color(colors.text),
                    );
                });
            });
    });
}

/// The categories of the OWASP Top 10 with findings; a click keeps only
/// them.
fn categories(
    ui: &mut Ui,
    data: &Report,
    owasp: &mut Option<&'static str>,
    t: &Strings,
    colors: &Palette,
) {
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(t.sc_owasp)
                .size(11.5)
                .color(colors.text_muted),
        );
        if ui
            .selectable_label(owasp.is_none(), RichText::new(t.sc_all).size(12.0))
            .clicked()
        {
            *owasp = None;
        }
        for (code, name) in OWASP {
            let n = data.in_category(code);
            if n == 0 {
                continue;
            }
            let picked = *owasp == Some(code);
            let label = RichText::new(format!("{code} {name} · {n}")).size(12.0);
            if ui.selectable_label(picked, label).clicked() {
                *owasp = if picked { None } else { Some(code) };
            }
        }
    });
}

/// The findings shown; a click picks one.
fn list(
    ui: &mut Ui,
    data: &Report,
    shown: &[usize],
    selected: &mut Option<usize>,
    t: &Strings,
    colors: &Palette,
) {
    ScrollArea::vertical()
        .id_salt("vyron-security-list")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for &i in shown {
                let f = &data.findings[i];
                let picked = *selected == Some(i);
                let response = Frame::new()
                    .fill(if picked {
                        mix(colors.background, colors.accent, 0.16)
                    } else {
                        colors.background
                    })
                    .corner_radius(8)
                    .inner_margin(Margin::symmetric(8, 5))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            let (r, _) =
                                ui.allocate_exact_size(egui::vec2(8.0, 8.0), Sense::hover());
                            ui.painter().circle_filled(
                                r.center(),
                                4.0,
                                colour(f.rule.severity, colors),
                            );
                            ui.add(
                                egui::Label::new(
                                    RichText::new(title(t, f.rule.id))
                                        .size(12.5)
                                        .strong()
                                        .color(colors.text),
                                )
                                .truncate()
                                .selectable(false),
                            );
                            if f.in_tests {
                                chip(ui, t.sc_in_tests, colors.text_muted, colors);
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.add_space(14.0);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(format!("{}:{}", f.file.display(), f.line + 1))
                                        .monospace()
                                        .size(11.5)
                                        .color(colors.text_muted),
                                )
                                .truncate()
                                .selectable(false),
                            );
                        });
                    })
                    .response
                    .interact(Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if response.clicked() {
                    *selected = Some(i);
                }
                ui.add_space(3.0);
            }
        });
}

/// A finding: what, where, the line, why and how to fix it, and the model.
fn detail(
    ui: &mut Ui,
    i: usize,
    f: &Finding,
    // The model's answer, and how the window shows Markdown.
    (ai, view): (Option<&AiTask>, MarkdownView),
    t: &'static Strings,
    colors: &Palette,
    asked: &mut Asked,
) {
    let (name, advice) = texts(t, f.rule.id);
    ScrollArea::vertical()
        .id_salt("vyron-security-detail")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.label(RichText::new(name).size(16.0).strong().color(colors.text));
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                chip(
                    ui,
                    severity_name(f.rule.severity, t),
                    colour(f.rule.severity, colors),
                    colors,
                );
                let cwe = chip(ui, &format!("CWE-{}", f.rule.cwe), colors.accent, colors)
                    .interact(Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(t.sc_cwe_hint);
                if cwe.clicked() {
                    asked.url = Some(format!(
                        "https://cwe.mitre.org/data/definitions/{}.html",
                        f.rule.cwe
                    ));
                }
                let category = OWASP
                    .iter()
                    .find(|(c, _)| *c == f.rule.owasp)
                    .map_or("", |(_, n)| n);
                chip(
                    ui,
                    &format!("OWASP {} {category}", f.rule.owasp),
                    colors.info,
                    colors,
                );
                if f.in_tests {
                    chip(ui, t.sc_in_tests, colors.text_muted, colors);
                }
            });
            ui.add_space(6.0);
            let link = ui
                .add(
                    egui::Label::new(
                        RichText::new(format!(
                            "{}:{}:{}",
                            f.file.display(),
                            f.line + 1,
                            f.column + 1
                        ))
                        .monospace()
                        .size(12.0)
                        .color(colors.accent),
                    )
                    .sense(Sense::click()),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if link.clicked() {
                asked.goto = Some((f.file.clone(), f.line, f.column));
            }
            Frame::new()
                .fill(colors.background)
                .corner_radius(6)
                .inner_margin(Margin::symmetric(8, 6))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.add(
                        egui::Label::new(
                            RichText::new(&f.context)
                                .monospace()
                                .size(12.0)
                                .color(colors.text),
                        )
                        .wrap(),
                    );
                });
            ui.add_space(8.0);
            ui.label(RichText::new(t.sc_how).strong().color(colors.text));
            ui.label(RichText::new(advice).size(12.5).color(colors.text));
            ui.add_space(8.0);
            let busy = ai.is_some_and(|a| !a.job.done);
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !busy,
                        egui::Button::new(format!(
                            "{}  {}",
                            vyron_panel::icons::SPARKLE,
                            t.sc_explain_ai
                        )),
                    )
                    .clicked()
                {
                    asked.ai = Some((i, false));
                }
                if ui
                    .add_enabled(
                        !busy,
                        egui::Button::new(format!(
                            "{}  {}",
                            vyron_panel::icons::SPARKLE,
                            t.sc_fix_ai
                        )),
                    )
                    .clicked()
                {
                    asked.ai = Some((i, true));
                }
            });
            let Some(task) = ai.filter(|a| a.finding == i) else {
                return;
            };
            ui.add_space(6.0);
            vyron_panel::ai_job::sent(ui, &task.job, t, colors);
            if let Some(e) = &task.job.error {
                ui.label(RichText::new(e).color(colors.error));
                return;
            }
            if task.job.answer.is_empty() {
                ui.horizontal(|ui| {
                    vyron_panel::spinner::spinner(ui);
                    ui.label(RichText::new(t.sc_thinking).color(colors.text_muted));
                });
                return;
            }
            if !task.fix {
                Frame::new()
                    .fill(mix(colors.background, colors.accent, 0.06))
                    .corner_radius(6)
                    .inner_margin(Margin::same(8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        view(ui, &task.job.answer, t, colors);
                    });
                return;
            }
            let start = task.excerpt.start + 1;
            let end = task.excerpt.start + task.excerpt.lines.len();
            ui.label(
                RichText::new(fill(t.sc_proposal, &[&start, &end]))
                    .strong()
                    .color(colors.text),
            );
            let proposed = fitted(&task.excerpt.lines, &task.job.code());
            let old: Vec<&str> = task.excerpt.lines.iter().map(String::as_str).collect();
            let new: Vec<&str> = proposed.iter().map(String::as_str).collect();
            let rows = vyron_panel::diff_view::diff_rows(&old, &new);
            Frame::new()
                .fill(colors.background)
                .corner_radius(6)
                .inner_margin(Margin::same(6))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ScrollArea::horizontal()
                        .id_salt("vyron-security-fix")
                        .show(ui, |ui| {
                            vyron_panel::diff_view::paint_rows(ui, &rows, true, colors);
                        });
                });
            ui.add_space(4.0);
            let before = task.excerpt.lines.join("\n");
            if task.job.done && Hidden::of(&before).is_gone_from(&before, &proposed.join("\n")) {
                ui.label(
                    RichText::new(format!(
                        "{}  {}",
                        vyron_panel::icons::WARNING,
                        t.ai_secret_gone
                    ))
                    .color(colors.warning),
                );
            }
            if task.job.done
                && ui
                    .button(format!("{}  {}", vyron_panel::icons::CHECK, t.sc_apply))
                    .clicked()
            {
                asked.apply = true;
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::{Folder, Stage};
    use std::path::Path;
    use vyron_panel::fake::Fake;

    #[test]
    fn a_fix_keeps_the_blank_lines_around() {
        let excerpt: Vec<String> = ["", "def f(x):", "    return eval(x)", "", ""]
            .map(str::to_owned)
            .to_vec();
        let fixed = fitted(&excerpt, "def f(x):\n    return int(x)");
        assert_eq!(fixed, ["", "def f(x):", "    return int(x)", "", ""]);
    }

    #[test]
    fn every_rule_has_its_words() {
        for locale in vyron_core::i18n::Locale::ALL {
            let t = locale.strings();
            for rule in vyron_security::security::RULES.iter() {
                let (name, advice) = texts(t, rule.id);
                assert!(!name.is_empty() && !advice.is_empty(), "{}", rule.id);
            }
        }
    }

    const SERVER: &str = "import hashlib\n\ndef load(text):\n    return eval(text)\n\ndef sign(word):\n    return hashlib.md5(word.encode()).hexdigest()\n";

    /// A project with a weakness of each kind: grave, less so, in a test.
    fn weak_project() -> Folder {
        Folder::with(&[
            ("app/server.py", SERVER),
            (
                "tests/test_server.py",
                "import os\nos.system(\"ls \" + name)\n",
            ),
        ])
    }

    #[test]
    fn the_weaknesses_are_counted_filtered_and_lead_to_their_line() {
        let folder = weak_project();
        let mut stage = Stage::<SecurityScannerState>::open(Fake::on(&folder.0));
        stage.wait(|p| p.view.data.is_some());
        let server = Path::new("app").join("server.py");
        let hash = format!("{}:7", server.display());
        let eval = format!("{}:4", server.display());
        let test = Path::new("tests").join("test_server.py");
        let test = format!("{}:2", test.display());
        stage.assert_shows(&["3 findings in 2 files · 2 files read"]);
        // 12 for the grave one, 5 for the other, a quarter of 12 in a test.
        let texts = stage.texts().join("\n");
        assert!(
            texts.contains("B\nScore\n80/100\nHigh\n2\nMedium\n1\nLow\n0\nFiles read\n2\n"),
            "{texts}"
        );
        stage.assert_shows(&[&eval, &hash, &test]);

        // A severity alone, then all again, then a category alone.
        stage.click("Medium");
        stage.assert_shows(&["Weak hash (MD5, SHA-1)", &hash]);
        stage.assert_hides(&[&eval, &test]);
        stage.click("Medium");
        stage.assert_shows(&[&eval, &hash, &test]);
        stage.click("A03 Injection · 2");
        stage.assert_shows(&[&eval, &test]);
        stage.assert_hides(&[&hash]);
        stage.click("Hide tests and examples");
        stage.assert_shows(&[&eval]);
        stage.assert_hides(&[&hash, &test]);

        stage.click(&eval);
        stage.assert_shows(&["CWE-95", "OWASP A03 Injection", "return eval(text)"]);
        stage.click(&format!("{eval}:12"));
        assert_eq!(stage.host().places, [(folder.0.join(&server), 3, 11)]);
        assert!(!stage.view().open, "the file is in front");
    }

    #[test]
    fn a_fix_leaves_the_other_lines_as_they_end() {
        let lines = |all: &[&str]| all.iter().map(|l| (*l).to_owned()).collect::<Vec<_>>();
        let fix = |text, at, old: &[&str], code| replaced(text, at, &lines(old), code);
        let windows = "a\r\nb\r\nc\r\n";
        assert_eq!(
            fix(windows, 1, &["b"], "x\ny\n").as_deref(),
            Some("a\r\nx\r\ny\r\nc\r\n")
        );
        // Both kinds in one file, and no ending after the last line.
        assert_eq!(
            fix("a\r\nb\nc", 1, &["b", "c"], "x").as_deref(),
            Some("a\r\nx")
        );
        assert_eq!(fix("a\nb", 1, &["b"], "x").as_deref(), Some("a\nx"));
        // The code is not there any more.
        assert_eq!(fix("a\nother\n", 1, &["b"], "x"), None);
        assert_eq!(fix("a\n", 1, &["b"], "x"), None);
    }

    #[test]
    fn a_fix_is_read_before_it_is_written_and_the_project_read_again() {
        let folder = weak_project();
        let mut host = Fake::on(&folder.0);
        let fixed = SERVER.replace("eval(text)", "json.loads(text)");
        host.answer = format!("```python\n{fixed}```");
        let mut stage = Stage::<SecurityScannerState>::open(host);
        stage.wait(|p| p.view.data.is_some());
        stage.click("Code run from a string");
        stage.click("Fix with AI");
        assert!(stage.host().asked[0].contains("(CWE-95, OWASP A03)"));
        assert!(stage.host().asked[0].contains("    return eval(text)\n"));
        stage.assert_shows(&[
            "Proposed fix (lines 1–7)",
            "−     return eval(text)",
            "+     return json.loads(text)",
        ]);
        let file = folder.0.join("app").join("server.py");
        let text = || std::fs::read_to_string(&file).unwrap();
        assert_eq!(text(), SERVER, "nothing is written before it is asked");

        stage.click("Apply the fix");
        assert_eq!(text(), fixed);
        stage.wait(|p| !p.view.reading());
        stage.assert_shows(&["2 findings in 2 files · 2 files read", "92/100"]);
        stage.assert_hides(&["Code run from a string", "Proposed fix"]);

        // The report of what is left, for the other tools.
        stage.click("Save as SARIF");
        let sarif = std::fs::read_to_string(folder.0.join("security.sarif")).unwrap();
        assert!(sarif.contains("app/server.py") && sarif.contains("Weak hash (MD5, SHA-1)"));
        assert!(!sarif.contains("Code run from a string"));
    }

    #[test]
    fn a_fix_without_a_secret_of_its_lines_says_so() {
        let folder = weak_project();
        let line = format!("password = \"{}\"\n", ["Zq8vRt", "2pLx91"].concat());
        let server = format!("{line}{SERVER}");
        std::fs::write(folder.0.join("app").join("server.py"), &server).unwrap();
        let fixed = server.replace("eval(text)", "json.loads(text)");
        let t = vyron_core::Locale::En.strings();
        for (answer, gone) in [(fixed.clone(), false), (fixed.replace(&line, ""), true)] {
            let mut host = Fake::on(&folder.0);
            host.answer = format!("```python\n{answer}```");
            let mut stage = Stage::<SecurityScannerState>::open(host);
            stage.wait(|p| p.view.data.is_some());
            stage.click("Code run from a string");
            stage.click("Fix with AI");
            stage.assert_shows(&["Apply the fix"]);
            let says = stage.texts().iter().any(|s| s.contains(t.ai_secret_gone));
            assert_eq!(says, gone);
        }
    }

    #[test]
    fn the_answer_of_the_model_stays_with_its_finding_when_the_project_is_read_again() {
        let folder = weak_project();
        let mut host = Fake::on(&folder.0);
        host.answer = "ABOUT EVAL".to_owned();
        let mut stage = Stage::<SecurityScannerState>::open(host);
        stage.wait(|p| p.view.data.is_some());
        stage.click("Code run from a string");
        stage.click("Explain (AI)");
        stage.assert_shows(&["ABOUT EVAL"]);

        let read_again = |stage: &mut Stage<SecurityScannerState>, server: &str| {
            std::fs::write(folder.0.join("app").join("server.py"), server).unwrap();
            stage.wait(|p| {
                p.view.show(&mut p.host);
                true
            });
            stage.wait(|p| !p.view.reading());
        };
        // Its line moved, and another one comes before it.
        let moved = format!("import os\nos.system(\"ls \" + name)\n{SERVER}");
        read_again(&mut stage, &moved);
        stage.click("Command run through a shell");
        stage.assert_shows(&["CWE-78"]);
        stage.assert_hides(&["ABOUT EVAL"]);
        stage.click("Code run from a string");
        stage.assert_shows(&["CWE-95", "ABOUT EVAL"]);

        // It is gone: its place in the list is another's.
        read_again(&mut stage, &SERVER.replace("eval(text)", "text"));
        for (name, cwe) in [
            ("Command run through a shell", "CWE-78"),
            ("Weak hash (MD5, SHA-1)", "CWE-328"),
        ] {
            stage.click(name);
            stage.assert_shows(&[cwe]);
            stage.assert_hides(&["ABOUT EVAL"]);
        }
    }

    #[test]
    fn nothing_is_left_of_a_project_once_it_is_closed() {
        let first = Folder::with(&[("shop.py", "import os\nos.system(\"rm \" + name)\n")]);
        let mut stage = Stage::<SecurityScannerState>::open(Fake::on(&first.0));
        stage.wait(|p| p.view.data.is_some());
        stage.assert_shows(&["shop.py"]);
        // Closed, the tool lets it go too: its buttons cannot write there.
        stage.view().open = false;
        stage.goes_to(None);
        assert_eq!(stage.view().root, None);
        stage.view().open = true;
        stage.draw();
        stage.assert_hides(&["shop.py"]);
        stage.assert_shows(&["Open a project folder first."]);
    }
}
