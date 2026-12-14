//! Dependency Guardian: the dependencies of the project, manifest by
//! manifest, read on the spot; and, when asked, their latest versions and
//! the known vulnerabilities of the versions used (`vyron-deps`).

use crate::chrome::icon_button;
use crate::icons;
use crate::look::{Palette, mix};
use crate::workbench::Workbench;
use egui::{Align2, Color32, Frame, Id, Margin, RichText, ScrollArea, Stroke, Ui, pos2, vec2};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_deps::{Behind, Dependency, Findings, Sources};

/// Which dependencies are listed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Filter {
    /// All of them.
    #[default]
    All,
    /// Those with a known vulnerability.
    Vulnerable,
    /// Those with a newer version.
    Outdated,
}

/// The state of a dependency, once checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum State {
    /// A known vulnerability in the version used.
    Vulnerable,
    /// A newer version that may break the code.
    Breaking,
    /// A newer version that keeps the API.
    Update,
    /// The latest.
    UpToDate,
    /// Not checked, or not found.
    Unknown,
}

/// The state of a dependency, from what the check found.
pub fn state(d: &Dependency, f: &Findings) -> State {
    if !f.advisories_of(d).is_empty() {
        return State::Vulnerable;
    }
    match f.latest_of(d) {
        Some(latest) => match vyron_deps::behind(d.version(), latest) {
            Behind::Breaking => State::Breaking,
            Behind::Compatible => State::Update,
            Behind::No => State::UpToDate,
        },
        None => State::Unknown,
    }
}

/// The Dependency Guardian window.
#[derive(Default)]
pub struct GuardianState {
    /// Whether the window is open.
    pub open: bool,
    /// The project read.
    pub root: Option<PathBuf>,
    /// Its dependencies.
    pub deps: Vec<Dependency>,
    /// What the last check found.
    pub findings: Option<Findings>,
    /// When it was checked, in seconds since 1970.
    checked_at: i64,
    checking: Option<(Receiver<Findings>, Arc<AtomicBool>)>,
    /// Which are listed.
    pub filter: Filter,
    /// Where the check asks (others in the tests).
    pub sources: Option<Sources>,
}

impl GuardianState {
    /// Whether a check is running.
    pub fn checking(&self) -> bool {
        self.checking.is_some()
    }
}

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

impl Workbench {
    /// Opens Dependency Guardian, reading the manifests of the project.
    pub(crate) fn show_dependencies(&mut self) {
        let root = self.tree.as_ref().map(|t| t.root().to_path_buf());
        if root != self.guardian.root {
            self.guardian.findings = None;
        }
        self.guardian.deps = root.as_deref().map(vyron_deps::scan).unwrap_or_default();
        self.guardian.root = root;
        self.guardian.open = true;
    }

    /// Checks the dependencies online, on a thread.
    pub fn check_dependencies(&mut self) {
        if self.guardian.checking() || self.guardian.deps.is_empty() {
            return;
        }
        let deps = self.guardian.deps.clone();
        let sources = self.guardian.sources.clone().unwrap_or_default();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        let repaint = self.repaint.clone();
        std::thread::Builder::new()
            .name("vyron-guardian".into())
            .spawn(move || {
                let findings = vyron_deps::check(&deps, &sources, &stop);
                let _ = tx.send(findings);
                if let Some(ctx) = repaint.get() {
                    ctx.request_repaint();
                }
            })
            .ok();
        self.guardian.checking = Some((rx, cancel));
    }

    /// Writes the software bill of materials of the project
    /// (`sbom.cdx.json`, CycloneDX), with the vulnerabilities of the last
    /// check.
    pub(crate) fn export_sbom(&mut self) {
        let t = self.strings();
        let root = self.tree.as_ref().map(|t| t.root().to_path_buf());
        let Some(root) = root else {
            self.say(vyron_core::log::Level::Warn, t.dg_no_project.to_owned());
            return;
        };
        if self.guardian.root.as_ref() != Some(&root) {
            self.guardian.findings = None;
            self.guardian.deps = vyron_deps::scan(&root);
            self.guardian.root = Some(root.clone());
        }
        let g = &self.guardian;
        let project = root.file_name().map_or_else(
            || "project".to_owned(),
            |n| n.to_string_lossy().into_owned(),
        );
        let stamp = jiff::Timestamp::now()
            .strftime("%Y-%m-%dT%H:%M:%SZ")
            .to_string();
        let text = vyron_deps::sbom::cyclonedx(
            &project,
            &root,
            &g.deps,
            g.findings.as_ref(),
            &stamp,
            env!("CARGO_PKG_VERSION"),
        );
        let components = serde_json::from_str::<serde_json::Value>(&text)
            .ok()
            .map(|b| {
                let count = |k: &str| b[k].as_array().map_or(0, Vec::len);
                (count("components"), count("vulnerabilities"))
            })
            .unwrap_or_default();
        let file = "sbom.cdx.json";
        match std::fs::write(root.join(file), text) {
            Ok(()) => {
                let message = if g.findings.is_some() {
                    fill(t.dg_sbom_written, &[&file, &components.0, &components.1])
                } else {
                    fill(t.dg_sbom_unchecked, &[&file, &components.0])
                };
                self.say(vyron_core::log::Level::Info, message);
                self.refresh_explorer();
            }
            Err(e) => self.say(vyron_core::log::Level::Error, format!("{file}: {e}")),
        }
    }

    /// Takes the findings of the check.
    pub(crate) fn guardian_poll(&mut self) {
        if let Some((rx, _)) = &self.guardian.checking
            && let Ok(findings) = rx.try_recv()
        {
            self.guardian.checking = None;
            self.guardian.findings = Some(findings);
            self.guardian.checked_at = now_secs();
        }
    }
}

/// A small coloured label.
fn chip(ui: &mut Ui, text: &str, color: Color32, colors: &Palette) {
    Frame::new()
        .fill(mix(colors.surface, color, 0.18))
        .corner_radius(6)
        .inner_margin(Margin::symmetric(6, 1))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(11.0).color(color));
        });
}

fn severity_color(severity: Option<&str>, colors: &Palette) -> Color32 {
    match severity {
        Some("CRITICAL" | "HIGH") => colors.error,
        Some("MODERATE" | "MEDIUM") => colors.warning,
        _ => colors.info,
    }
}

/// The window of Dependency Guardian.
pub fn window(wb: &mut Workbench, ctx: &egui::Context, t: &'static Strings, colors: &Palette) {
    if !wb.guardian.open {
        return;
    }
    let mut close = false;
    let mut check = false;
    let mut stop = false;
    let mut reload = false;
    let mut sbom = false;
    let mut goto: Option<(PathBuf, usize)> = None;
    let mut url: Option<String> = None;
    let screen = ctx.content_rect();
    let size = vec2(
        900.0_f32.min(screen.width() - 40.0),
        620.0_f32.min(screen.height() - 80.0),
    );
    egui::Area::new(Id::unique("vyron-guardian-veil"))
        .order(egui::Order::Middle)
        .fixed_pos(pos2(0.0, 0.0))
        .interactable(false)
        .show(ctx, |ui| {
            ui.painter()
                .rect_filled(screen, 0.0, Color32::from_black_alpha(70));
        });
    egui::Area::new(Id::unique("vyron-guardian"))
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_TOP, vec2(0.0, 48.0))
        .show(ctx, |ui| {
            Frame::new()
                .fill(colors.surface)
                .stroke(Stroke::new(1.0, mix(colors.border, colors.text_muted, 0.2)))
                .corner_radius(14)
                .shadow(ui.visuals().popup_shadow)
                .inner_margin(Margin::same(14))
                .show(ui, |ui| {
                    ui.set_width(size.x);
                    ui.set_max_width(size.x);
                    ui.set_height(size.y);
                    ui.set_max_height(size.y);
                    let g = &mut wb.guardian;
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(icons::SHIELD).size(16.0).color(colors.accent));
                        ui.label(RichText::new(t.dg_title).size(15.0).strong());
                        if !g.deps.is_empty() {
                            let manifests = {
                                let mut m: Vec<&Path> =
                                    g.deps.iter().map(|d| d.manifest.as_path()).collect();
                                m.dedup();
                                m.len()
                            };
                            ui.label(
                                RichText::new(fill(t.dg_summary, &[&g.deps.len(), &manifests]))
                                    .size(12.0)
                                    .color(colors.text_muted),
                            );
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if icon_button(ui, icons::CLOSE, t.close, 24.0, false, colors).clicked()
                            {
                                close = true;
                            }
                            if icon_button(ui, icons::REFRESH, t.dg_reload, 24.0, false, colors)
                                .clicked()
                            {
                                reload = true;
                            }
                        });
                    });
                    ui.add_space(6.0);
                    if g.root.is_none() {
                        ui.label(RichText::new(t.dg_no_project).color(colors.text_muted));
                        return;
                    }
                    if g.deps.is_empty() {
                        ui.label(RichText::new(t.dg_none).color(colors.text_muted));
                        return;
                    }
                    // Checking, and what it found.
                    ui.horizontal(|ui| {
                        if g.checking() {
                            crate::spinner::spinner(ui);
                            ui.label(t.dg_checking);
                            if ui.button(t.dg_stop).clicked() {
                                stop = true;
                            }
                        } else if ui
                            .button(RichText::new(t.dg_check).color(colors.accent))
                            .on_hover_text(t.dg_privacy)
                            .clicked()
                        {
                            check = true;
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .button(format!("{}  {}", icons::SAVE, t.dg_sbom))
                                .on_hover_text(t.dg_sbom_hint)
                                .clicked()
                            {
                                sbom = true;
                            }
                        });
                        if let Some(f) = &g.findings {
                            let count =
                                |s: State| g.deps.iter().filter(|d| state(d, f) == s).count();
                            let vulnerable = count(State::Vulnerable);
                            let outdated = count(State::Breaking) + count(State::Update);
                            let fine = count(State::UpToDate);
                            ui.label(
                                RichText::new(fill(t.dg_result, &[&vulnerable, &outdated, &fine]))
                                    .strong()
                                    .color(if vulnerable > 0 {
                                        colors.error
                                    } else {
                                        colors.text
                                    }),
                            );
                            let ago = crate::git::ago(t, (now_secs() - g.checked_at).max(0));
                            ui.label(
                                RichText::new(fill(t.dg_checked, &[&ago]))
                                    .size(11.5)
                                    .color(colors.text_muted),
                            );
                        }
                    });
                    if g.findings.is_none() && !g.checking() {
                        ui.label(
                            RichText::new(t.dg_privacy)
                                .size(11.5)
                                .color(colors.text_muted),
                        );
                    }
                    if let Some(f) = &g.findings
                        && let Some(first) = f.errors.first()
                    {
                        ui.label(
                            RichText::new(fill(t.dg_errors, &[&f.errors.len(), first]))
                                .size(11.5)
                                .color(colors.warning),
                        );
                    }
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        for (filter, label) in [
                            (Filter::All, t.dg_all),
                            (Filter::Vulnerable, t.dg_vulnerable),
                            (Filter::Outdated, t.dg_outdated),
                        ] {
                            if ui.selectable_label(g.filter == filter, label).clicked() {
                                g.filter = filter;
                            }
                        }
                    });
                    ui.separator();
                    let root = g.root.clone().unwrap_or_default();
                    let empty = Findings::default();
                    let f = g.findings.as_ref().unwrap_or(&empty);
                    let filter = g.filter;
                    ScrollArea::vertical()
                        .id_salt("vyron-guardian-list")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            let mut last: Option<&Path> = None;
                            for d in &g.deps {
                                let s = state(d, f);
                                let shown = match filter {
                                    Filter::All => true,
                                    Filter::Vulnerable => s == State::Vulnerable,
                                    Filter::Outdated => {
                                        matches!(s, State::Breaking | State::Update)
                                    }
                                };
                                if !shown {
                                    continue;
                                }
                                if last != Some(d.manifest.as_path()) {
                                    last = Some(d.manifest.as_path());
                                    let rel = d.manifest.strip_prefix(&root).unwrap_or(&d.manifest);
                                    ui.add_space(6.0);
                                    ui.label(
                                        RichText::new(rel.display().to_string())
                                            .size(11.5)
                                            .strong()
                                            .color(colors.text_muted),
                                    );
                                }
                                row(ui, d, s, f, t, colors, &mut goto, &mut url);
                            }
                        });
                });
        });
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        close = true;
    }
    if reload {
        wb.show_dependencies();
    }
    if check {
        wb.check_dependencies();
    }
    if sbom {
        wb.export_sbom();
    }
    if stop && let Some((_, cancel)) = &wb.guardian.checking {
        cancel.store(true, Ordering::Relaxed);
    }
    if let Some(u) = url {
        ctx.open_url(egui::OpenUrl::new_tab(u));
    }
    if let Some((path, line)) = goto {
        wb.guardian.open = false;
        wb.open_at(path, line, 0);
    } else if close {
        wb.guardian.open = false;
    }
}

/// A dependency: its name, its versions, its state, and its
/// vulnerabilities under it.
#[allow(clippy::too_many_arguments)]
fn row(
    ui: &mut Ui,
    d: &Dependency,
    s: State,
    f: &Findings,
    t: &'static Strings,
    colors: &Palette,
    goto: &mut Option<(PathBuf, usize)>,
    url: &mut Option<String>,
) {
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        let name = ui
            .link(RichText::new(&d.name).monospace().color(colors.text))
            .on_hover_text(t.dg_open);
        if name.clicked() {
            *goto = Some((d.manifest.clone(), d.line));
        }
        chip(ui, d.ecosystem.name(), colors.text_muted, colors);
        if d.dev {
            chip(ui, "dev", colors.text_muted, colors);
        }
        let used = ui.label(RichText::new(d.version()).monospace().size(12.5));
        if d.resolved.is_none() {
            used.on_hover_text(t.dg_unresolved);
            ui.label(RichText::new("?").color(colors.text_muted))
                .on_hover_text(t.dg_unresolved);
        }
        if let Some(latest) = f.latest_of(d)
            && matches!(s, State::Breaking | State::Update | State::Vulnerable)
            && vyron_deps::behind(d.version(), latest) != Behind::No
        {
            ui.label(RichText::new("→").color(colors.text_muted));
            let color = if vyron_deps::behind(d.version(), latest) == Behind::Breaking {
                colors.warning
            } else {
                colors.info
            };
            ui.label(RichText::new(latest).monospace().size(12.5).color(color));
        }
        ui.with_layout(
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| match s {
                State::Vulnerable => chip(ui, t.dg_flawed, colors.error, colors),
                State::Breaking => chip(ui, t.dg_breaking, colors.warning, colors),
                State::Update => chip(ui, t.dg_update, colors.info, colors),
                State::UpToDate => chip(ui, t.dg_up_to_date, colors.success, colors),
                State::Unknown => {}
            },
        );
    });
    for a in f.advisories_of(d) {
        ui.horizontal(|ui| {
            ui.add_space(26.0);
            chip(
                ui,
                a.severity.as_deref().unwrap_or("?"),
                severity_color(a.severity.as_deref(), colors),
                colors,
            );
            if ui
                .link(RichText::new(&a.id).monospace().size(12.0))
                .clicked()
            {
                *url = Some(a.url());
            }
            // The fix for the version used; all of them on hover.
            if let Some(fix) = a.fix_for(d.version()) {
                ui.label(
                    RichText::new(fill(t.dg_fixed_in, &[&fix]))
                        .size(12.0)
                        .color(colors.success),
                )
                .on_hover_text(a.fixed.join(", "));
            }
            // The summary takes what is left, whole on hover.
            ui.add(egui::Label::new(RichText::new(&a.summary).size(12.0)).truncate())
                .on_hover_text(&a.summary);
        });
    }
}
