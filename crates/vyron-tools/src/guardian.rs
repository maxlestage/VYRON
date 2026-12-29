//! Dependency Guardian: the dependencies of the project, manifest by
//! manifest, read on the spot; and, when asked, their latest versions and
//! the known vulnerabilities of the versions used (`vyron-deps`).

use egui::{Align2, Color32, Frame, Id, Margin, RichText, ScrollArea, Stroke, Ui, vec2};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_deps::licence::Asks;
use vyron_deps::{Behind, Dependency, Findings, Sources, Whole};
use vyron_filesystem::projects::{Known, Project};
use vyron_panel::chrome::icon_button;
use vyron_panel::host::Host;
use vyron_panel::icons;
use vyron_panel::look::{Palette, mix};
use vyron_panel::modal;
use vyron_panel::task::{self, Task};
use vyron_panel::tool::Tool;
use vyron_panel::unread::Unread;
use vyron_understand::last_check::LastCheck;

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
    /// Everything the project is made of, by licence.
    Licences,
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

type Checked = (Vec<Dependency>, Arc<Whole>, Findings, Option<Arc<Project>>);

/// The Dependency Guardian window.
#[derive(Default)]
pub struct GuardianState {
    /// Whether the window is open.
    pub open: bool,
    /// The project read.
    pub root: Option<PathBuf>,
    /// Its dependencies.
    pub deps: Vec<Dependency>,
    /// Everything the project is made of, once read.
    pub whole: Option<Arc<Whole>>,
    /// The reading of it: hundreds of small files.
    reading: Option<Task<Whole>>,
    /// What the last check found.
    pub findings: Option<Findings>,
    /// When it was checked, in seconds since 1970.
    checked_at: i64,
    /// The dependencies asked about, what is found, and of which project.
    checking: Option<Task<Checked>>,
    /// Which are listed.
    pub filter: Filter,
    /// Where the check asks (others in the tests).
    pub sources: Option<Sources>,
    /// The project whose manifests were read.
    project: Option<Known>,
    /// Whether what the last check found was read: not before the project is
    /// known.
    read: bool,
    /// The bill of materials waits for it: without the flaws known, it would
    /// say less than it can.
    bill: bool,
    /// What the last reading of the project left out.
    unread: Unread,
}

impl GuardianState {
    /// Whether a check is running.
    pub fn checking(&self) -> bool {
        self.checking.is_some()
    }

    /// Reads the last check again: the folder is another project, or it was
    /// joined to another one.
    pub fn read_again(&mut self) {
        self.project = None;
        self.read = false;
        self.findings = None;
    }
}

/// The folder of VYRON that keeps the last check of each project.
pub const LAST_CHECKS: &str = "dependencies";

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

impl GuardianState {
    /// Opens Dependency Guardian, reading the manifests of the project.
    fn show_dependencies(&mut self, host: &mut dyn Host) {
        let root = host.root();
        self.read_project(host, root);
        self.open = true;
    }

    /// Reads the manifests of the project, and what its last check found.
    fn read_project(&mut self, host: &mut dyn Host, root: Option<PathBuf>) {
        if root != self.root {
            // A check still going is about the other project.
            self.forget();
        }
        self.unread = host.unread();
        self.project = root.as_deref().map(|root| host.project_now(root));
        self.deps = root.as_deref().map(vyron_deps::scan).unwrap_or_default();
        self.root = root;
        self.read_whole(host);
        self.read = false;
        self.read_last(host);
    }

    /// Reads everything the project is made of, on a thread.
    fn read_whole(&mut self, host: &dyn Host) {
        self.whole = None;
        self.reading = self.root.clone().map(|root| {
            let deps = self.deps.clone();
            Task::spawn("vyron-guardian-whole", &host.repaint(), move |_| {
                vyron_deps::whole(&root, &deps, &vyron_deps::Kept::here())
            })
        });
    }

    /// Reads what the last check found, once the project is known.
    fn read_last(&mut self, host: &dyn Host) {
        if self.read {
            return;
        }
        if self.project.is_none()
            && let Some(root) = &self.root
        {
            self.project = Some(host.project(root));
            self.deps = vyron_deps::scan(root);
            self.read_whole(host);
        }
        let Some(last) = self.last_check(host) else {
            return;
        };
        self.read = true;
        // What the last check found is still true. It is read against the
        // versions used now, but a check without an answer stays shown. What
        // the dependencies bring counts as soon as it is read.
        let whole = self.whole.clone().unwrap_or_default();
        let unanswered = |f: &Findings| !f.vulnerabilities_checked && !f.ask_again;
        if !self.findings.as_ref().is_some_and(unanswered)
            && let Some((mut found, at)) = last.and_then(|l| l.read(&self.deps, &whole, now_secs()))
        {
            if let Some(shown) = self.findings.take() {
                found.errors = shown.errors;
            }
            self.findings = Some(found);
            self.checked_at = at;
        }
    }

    /// Where the last check of the project is kept: none in it when it is
    /// not, none at all while the project is not known yet.
    fn last_check(&self, host: &dyn Host) -> Option<Option<LastCheck>> {
        let (Some(project), Some(dir)) = (&self.project, host.kept_file(LAST_CHECKS)) else {
            return Some(None);
        };
        let project = project.now()?;
        Some(project.map(|project| LastCheck::of_project(&dir, &project)))
    }

    /// Checks the dependencies online, on a thread.
    pub fn check_dependencies(&mut self, host: &mut dyn Host) {
        let Some(root) = self.root.clone() else {
            return;
        };
        if self.checking() || self.deps.is_empty() {
            return;
        }
        let deps = self.deps.clone();
        let whole = self.whole.clone();
        let sources = self.sources.clone().unwrap_or_default();
        let project = self.project.clone();
        self.checking = Some(Task::spawn("vyron-guardian", &host.repaint(), move |w| {
            let whole = whole.unwrap_or_else(|| {
                Arc::new(vyron_deps::whole(&root, &deps, &vyron_deps::Kept::here()))
            });
            let findings = vyron_deps::check(&deps, &whole, &sources, w.stop_flag());
            // What is found is kept for the project.
            let project = project.and_then(|project| project.wait());
            (deps, whole, findings, project)
        }));
    }

    /// Writes the software bill of materials of the project
    /// (`sbom.cdx.json`, CycloneDX), with the vulnerabilities of the last
    /// check.
    pub fn export_sbom(&mut self, host: &mut dyn Host) {
        let t = host.strings();
        let root = host.root();
        let Some(root) = root else {
            host.say(vyron_core::log::Level::Warn, t.dg_no_project.to_owned());
            return;
        };
        if self.root.as_ref() != Some(&root) {
            self.read_project(host, Some(root.clone()));
        }
        self.read_last(host);
        let whole = self.whole.clone().filter(|_| self.read);
        let Some(whole) = whole else {
            self.bill = true;
            return;
        };
        let g = &*self;
        // Without an answer about them, no vulnerability found means nothing.
        let findings = g.findings.as_ref().filter(|f| f.vulnerabilities_checked);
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
            &whole,
            findings,
            &stamp,
            env!("CARGO_PKG_VERSION"),
        );
        // Who reads the bill later does not see this window.
        let left_out = g.unread.text(t);
        let text = match &left_out {
            Some(_) => in_part(text),
            None => text,
        };
        let components = serde_json::from_str::<serde_json::Value>(&text)
            .ok()
            .map(|b| {
                let count = |k: &str| b[k].as_array().map_or(0, Vec::len);
                (count("components"), count("vulnerabilities"))
            })
            .unwrap_or_default();
        let file = "sbom.cdx.json";
        if host.keeps_from_writing(&root.join(file)) {
            return;
        }
        match host.write(&root, &root.join(file), text.as_bytes()) {
            Ok(()) => {
                let (level, message) = if findings.is_some() {
                    (
                        vyron_core::log::Level::Info,
                        fill(t.dg_sbom_written, &[&file, &components.0, &components.1]),
                    )
                } else if g.findings.as_ref().is_some_and(|f| !f.ask_again) {
                    (
                        vyron_core::log::Level::Warn,
                        fill(t.dg_sbom_unanswered, &[&file, &components.0]),
                    )
                } else {
                    (
                        vyron_core::log::Level::Info,
                        fill(t.dg_sbom_unchecked, &[&file, &components.0]),
                    )
                };
                let (level, message) = match left_out {
                    Some(why) => (vyron_core::log::Level::Warn, format!("{message} {why}")),
                    None => (level, message),
                };
                host.say(level, message);
            }
            Err(e) => host.say(vyron_core::log::Level::Error, format!("{file}: {e}")),
        }
    }

    /// Takes the findings of the check.
    fn guardian_poll(&mut self, host: &mut dyn Host) {
        let stopped = self.checking.as_ref().is_some_and(Task::stopping);
        // Stopped, it found only a part: the last whole check stays.
        if let Some((deps, whole, findings, project)) =
            task::take(&mut self.checking, host, |t| t.dg_title)
            && !stopped
        {
            self.read_last(host);
            self.take_check(host, (&deps, &whole), findings, project);
        }
        self.read_last(host);
        if let Some(whole) = task::take(&mut self.reading, host, |t| t.dg_title) {
            self.whole = Some(Arc::new(whole));
            // The last check is looked at again with what the dependencies
            // bring: it may not have asked about all of it.
            self.read = false;
            self.read_last(host);
        }
        if self.read && self.whole.is_some() && std::mem::take(&mut self.bill) {
            self.export_sbom(host);
        }
    }

    /// Keeps what a check found for the project it was about, and shows it
    /// when it is still the one here.
    fn take_check(
        &mut self,
        host: &dyn Host,
        (deps, whole): (&[Dependency], &Whole),
        mut findings: Findings,
        project: Option<Arc<Project>>,
    ) {
        let now = now_secs();
        if let (Some(project), Some(dir)) = (&project, host.kept_file(LAST_CHECKS))
            && let Err(e) = LastCheck::of_project(&dir, project).keep(deps, whole, &findings, now)
        {
            tracing::warn!("could not keep the check of the dependencies: {e}");
        }
        let here = self.project.as_ref().and_then(Known::now).flatten();
        if let (Some(here), Some(project)) = (here, project)
            && here.id != project.id
        {
            return;
        }
        self.checked_at = now;
        // Without an answer, the flaws known before are still known.
        if !findings.vulnerabilities_checked
            && let Some(known) = self.findings.take()
        {
            findings.advisories = known.advisories;
            findings.unmaintained = known.unmaintained;
        }
        self.findings = Some(findings);
    }
}

impl GuardianState {
    /// Lets go of the project: a check still going stops, the last whole one
    /// is kept for it.
    fn forget(&mut self) {
        self.checking = None;
        self.reading = None;
        self.whole = None;
        self.root = None;
        self.project = None;
        self.deps.clear();
        self.findings = None;
        self.read = false;
        self.bill = false;
        self.unread = Unread::default();
    }
}

impl Tool for GuardianState {
    fn is_open(&self) -> bool {
        self.open
    }

    fn unread(&self) -> Option<&Unread> {
        Some(&self.unread)
    }

    fn show(&mut self, host: &mut dyn Host) {
        self.show_dependencies(host);
    }

    fn at_work(&self, t: &'static Strings) -> Option<String> {
        self.checking().then(|| t.dg_title.to_owned())
    }

    fn leave(&mut self, _host: &mut dyn Host, _left: &std::path::Path) {
        self.forget();
    }

    fn poll(&mut self, host: &mut dyn Host) {
        self.guardian_poll(host);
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

/// A bill of materials that says it does not name everything: some files of
/// the project were not there to be read.
fn in_part(text: String) -> String {
    let Ok(mut bill) = serde_json::from_str::<serde_json::Value>(&text) else {
        return text;
    };
    bill["compositions"] = serde_json::json!([{ "aggregate": "incomplete" }]);
    serde_json::to_string_pretty(&bill).unwrap_or(text)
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
fn window(
    me: &mut GuardianState,
    host: &mut dyn Host,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) -> bool {
    if !me.open {
        return false;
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
    let window = Id::unique("vyron-guardian");
    let escape = modal::escape(ctx, window);
    modal::veil(ctx, window);
    egui::Area::new(window)
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_TOP, vec2(0.0, 48.0))
        .show(ctx, |ui| {
            modal::is_window(ui);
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
                    let g = &mut *me;
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(icons::SHIELD).size(16.0).color(colors.accent));
                        modal::is_title(&ui.label(RichText::new(t.dg_title).size(15.0).strong()));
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
                    vyron_panel::modal::not_read_line(ui, colors);
                    ui.add_space(6.0);
                    if g.root.is_none() {
                        ui.label(RichText::new(t.dg_no_project).color(colors.text_muted));
                        return;
                    }
                    if g.deps.is_empty() {
                        ui.label(RichText::new(t.dg_none).color(colors.text_muted));
                        return;
                    }
                    // The packages they bring that are vulnerable, and in the
                    // whole list those nobody maintains any more.
                    let others: Vec<usize> = match (&g.findings, &g.whole) {
                        (Some(f), Some(whole)) => {
                            f.flawed_others(&g.deps, whole).map(|(i, _)| i).collect()
                        }
                        _ => Vec::new(),
                    };
                    let mut listed = others.clone();
                    if let (Some(f), Some(whole)) = (&g.findings, &g.whole)
                        && g.filter == Filter::All
                    {
                        let left = |i: &usize| {
                            !others.contains(i)
                                && !f.unmaintained_of(whole.parts[*i].used()).is_empty()
                        };
                        listed.extend(whole.others(&g.deps).filter(left));
                    }
                    // Checking, and what it found.
                    ui.horizontal(|ui| {
                        if g.checking() {
                            vyron_panel::spinner::spinner(ui);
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
                        if let Some(f) = &g.findings {
                            let count =
                                |s: State| g.deps.iter().filter(|d| state(d, f) == s).count();
                            let vulnerable = count(State::Vulnerable) + others.len();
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
                            let ago = vyron_panel::ago(t, (now_secs() - g.checked_at).max(0));
                            ui.label(
                                RichText::new(fill(t.dg_checked, &[&ago]))
                                    .size(11.5)
                                    .color(colors.text_muted),
                            );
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
                    });
                    if g.findings.is_none() && !g.checking() {
                        ui.label(
                            RichText::new(t.dg_privacy)
                                .size(11.5)
                                .color(colors.text_muted),
                        );
                    }
                    if let Some(f) = &g.findings
                        && f.ask_again
                    {
                        ui.label(RichText::new(t.dg_again).size(11.5).color(colors.warning));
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
                            (Filter::Licences, t.dg_licences),
                        ] {
                            if ui.selectable_label(g.filter == filter, label).clicked() {
                                g.filter = filter;
                            }
                        }
                    });
                    ui.separator();
                    let root = g.root.clone().unwrap_or_default();
                    if g.filter == Filter::Licences {
                        match &g.whole {
                            Some(whole) => licences(ui, whole, &root, t, colors),
                            None => {
                                vyron_panel::spinner::spinner(ui);
                            }
                        }
                        return;
                    }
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
                                    Filter::Licences => false,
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
                            // Then those no manifest names, with who brings
                            // them.
                            let Some(whole) = &g.whole else {
                                return;
                            };
                            if listed.is_empty() || filter == Filter::Outdated {
                                return;
                            }
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(t.dg_others)
                                    .size(11.5)
                                    .strong()
                                    .color(colors.text_muted),
                            );
                            for i in listed {
                                let part = &whole.parts[i];
                                part_row(ui, whole, i, t, colors);
                                let version = part.version.as_deref().unwrap_or_default();
                                flaws(ui, f.advisories_in(part), version, t, colors, &mut url);
                                unmaintained(ui, f, part.used(), t, colors, &mut url);
                            }
                        });
                });
        });
    if escape {
        close = true;
    }
    if reload {
        me.show_dependencies(host);
    }
    if check {
        me.check_dependencies(host);
    }
    if sbom {
        me.export_sbom(host);
    }
    if stop && let Some(job) = &me.checking {
        job.stop();
    }
    if let Some(u) = url {
        ctx.open_url(egui::OpenUrl::new_tab(u));
    }
    if let Some((path, line)) = goto {
        me.open = false;
        host.open_file(path, line, 0);
    } else if close {
        me.open = false;
        return true;
    }
    false
}

/// What the licences of a kind ask, in a sentence, and how much it is to be
/// looked at.
fn asked(asks: Option<Asks>, t: &'static Strings, colors: &Palette) -> (&'static str, Color32) {
    match asks {
        Some(Asks::OverNetwork) => (t.dg_asks_network, colors.warning),
        Some(Asks::TheWhole) => (t.dg_asks_whole, colors.warning),
        Some(Asks::ToRead) => (t.dg_asks_reading, colors.warning),
        None => (t.dg_no_licence, colors.warning),
        Some(Asks::ItsFiles) => (t.dg_asks_files, colors.info),
        Some(Asks::Notice) => (t.dg_asks_notice, colors.success),
    }
}

/// The most letters of a licence shown on its line.
const MOST_OF_A_NAME: usize = 70;

/// A choice of licences in the order of the alphabet: `MIT OR Apache-2.0`
/// and `Apache-2.0 OR MIT` are the same choice. Anything more is left as its
/// author wrote it.
fn in_one_order(text: &str) -> String {
    if text.contains(['(', ',']) || text.contains(" AND ") {
        return text.to_owned();
    }
    let mut choices: Vec<&str> = text.split(" OR ").collect();
    choices.sort_unstable();
    choices.join(" OR ")
}

/// Everything the project is made of, by licence: those that ask the most
/// first, each with its packages and who brings them.
fn licences(ui: &mut Ui, whole: &Whole, root: &Path, t: &'static Strings, colors: &Palette) {
    let small = |text: String| RichText::new(text).size(11.5).color(colors.text_muted);
    let named = whole.parts.iter().filter(|p| p.wanted.is_some()).count();
    ui.label(fill(t.dg_whole, &[&whole.parts.len(), &named]));
    ui.label(small(t.dg_licences_hint.to_owned()));
    if !whole.short.is_empty() {
        let files: Vec<String> = whole
            .short
            .iter()
            .map(|f| f.strip_prefix(root).unwrap_or(f).display().to_string())
            .collect();
        let text = fill(t.dg_short, &[&files.join(", ")]);
        ui.label(RichText::new(text).size(11.5).color(colors.warning));
    }
    // By what they ask, then by licence.
    type Group = std::collections::BTreeMap<String, Vec<usize>>;
    let mut groups: Vec<(Option<Asks>, Group)> = [
        Some(Asks::OverNetwork),
        Some(Asks::TheWhole),
        Some(Asks::ToRead),
        None,
        Some(Asks::ItsFiles),
        Some(Asks::Notice),
    ]
    .map(|asks| (asks, Group::new()))
    .into();
    for (i, part) in whole.parts.iter().enumerate() {
        let asks = part.licence.as_ref().map(|l| l.asks());
        let text = part.licence.as_ref().map_or("", |l| l.text.as_str());
        let text = in_one_order(text);
        if let Some((_, group)) = groups.iter_mut().find(|(a, _)| *a == asks) {
            group.entry(text).or_default().push(i);
        }
    }
    ScrollArea::vertical()
        .id_salt("vyron-guardian-licences")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for (asks, group) in &groups {
                if group.is_empty() {
                    continue;
                }
                let (sentence, color) = asked(*asks, t, colors);
                ui.add_space(8.0);
                ui.label(RichText::new(sentence).size(12.5).strong().color(color));
                let mut group: Vec<_> = group.iter().collect();
                group.sort_by_key(|(_, parts)| std::cmp::Reverse(parts.len()));
                for (text, parts) in group {
                    let text = if text.is_empty() { t.dg_unnamed } else { text };
                    // A name goes on one line: the long ones are whole below.
                    let short: String = text.chars().take(MOST_OF_A_NAME).collect();
                    let cut = short.len() < text.len();
                    let more = if cut { "…" } else { "" };
                    egui::CollapsingHeader::new(format!("{short}{more}  ·  {}", parts.len()))
                        .id_salt((text, asks))
                        .show(ui, |ui| {
                            if cut {
                                ui.label(small(text.to_owned()));
                            }
                            for i in parts {
                                part_row(ui, whole, *i, t, colors);
                            }
                        });
                }
            }
        });
}

/// A package the project is made of, and who brings it.
fn part_row(ui: &mut Ui, whole: &Whole, i: usize, t: &'static Strings, colors: &Palette) {
    let part = &whole.parts[i];
    let height = ui.text_style_height(&egui::TextStyle::Body) + 4.0;
    let (rect, _) =
        ui.allocate_exact_size(vec2(ui.available_width(), height), egui::Sense::hover());
    // Thousands of packages may have the same licence.
    if !ui.is_rect_visible(rect) {
        return;
    }
    let mut ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    let ui = &mut ui;
    ui.label(RichText::new(&part.name).monospace());
    let version = part.version.as_deref().unwrap_or("?");
    ui.label(RichText::new(version).monospace().size(12.0));
    if part.dev {
        chip(ui, "dev", colors.text_muted, colors);
    }
    let names = whole.brought_by(i);
    if !names.is_empty() {
        let text = fill(t.dg_brought, &[&names.join(" → ")]);
        let text = RichText::new(text).size(11.5).color(colors.text_muted);
        ui.add(egui::Label::new(text).truncate());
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
                State::Unknown if !d.ecosystem.is_checked() => {
                    let said = RichText::new(t.dg_not_checked).size(11.0);
                    ui.label(said.color(colors.text_muted))
                        .on_hover_text(t.dg_not_checked_hint);
                }
                State::Unknown => {}
            },
        );
    });
    flaws(ui, f.advisories_of(d), d.version(), t, colors, url);
    unmaintained(ui, f, d.used(), t, colors, url);
}

/// That nobody maintains a package any more, and where it is said.
fn unmaintained(
    ui: &mut Ui,
    f: &Findings,
    used: Option<vyron_deps::Used>,
    t: &'static Strings,
    colors: &Palette,
    url: &mut Option<String>,
) {
    for a in f.unmaintained_of(used) {
        ui.horizontal(|ui| {
            ui.add_space(26.0);
            chip(ui, t.dg_unmaintained, colors.warning, colors);
            if ui
                .link(RichText::new(&a.id).monospace().size(12.0))
                .clicked()
            {
                *url = Some(a.url());
            }
            ui.add(egui::Label::new(RichText::new(&a.summary).size(12.0)).truncate())
                .on_hover_text(&a.summary);
        });
    }
}

/// The known vulnerabilities of a version, a line each.
fn flaws(
    ui: &mut Ui,
    known: &[vyron_deps::Advisory],
    version: &str,
    t: &'static Strings,
    colors: &Palette,
    url: &mut Option<String>,
) {
    for a in known {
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
            if let Some(fix) = a.fix_for(version) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::{Folder, Stage};
    use serde_json::json;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::sync::{Arc, Mutex};
    use vyron_panel::fake::{Fake, project_in};

    /// A server that answers like the registries and OSV, for the packages
    /// of [`project`]; and what it was asked.
    fn registries() -> (Sources, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = format!("http://{}", listener.local_addr().unwrap());
        let asked = Arc::new(Mutex::new(Vec::new()));
        let log = asked.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let log = log.clone();
                std::thread::spawn(move || answer(stream, &log));
            }
        });
        let sources = Sources {
            crates: format!("{at}/crates"),
            npm: format!("{at}/npm"),
            pypi: format!("{at}/pypi"),
            go: format!("{at}/go"),
            osv: format!("{at}/osv"),
        };
        (sources, asked)
    }

    fn answer(mut stream: TcpStream, log: &Mutex<Vec<String>>) {
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        let path = line.split(' ').nth(1).unwrap_or_default().to_owned();
        let mut length = 0;
        while line != "\r\n" && !line.is_empty() {
            line.clear();
            reader.read_line(&mut line).unwrap();
            if let Some(n) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                length = n.trim().parse().unwrap();
            }
        }
        let mut body = vec![0; length];
        reader.read_exact(&mut body).unwrap();
        log.lock().unwrap().push(path.clone());
        let json = match path.as_str() {
            "/crates/serde" => json!({"crate": {"max_stable_version": "1.0.228"}}),
            "/crates/openssl" => json!({"crate": {"max_stable_version": "0.10.73"}}),
            "/npm/react/latest" => json!({"version": "19.1.0"}),
            "/npm/vite/latest" => json!({"version": "6.0.1"}),
            "/osv/querybatch" => {
                let asked: serde_json::Value = serde_json::from_slice(&body).unwrap();
                let of = |q: &serde_json::Value| match q["package"]["name"].as_str() {
                    Some("openssl") => json!({"vulns": [{"id": "RUSTSEC-0000-0042"}]}),
                    _ => json!({}),
                };
                let queries = asked["queries"].as_array().unwrap();
                json!({"results": queries.iter().map(of).collect::<Vec<_>>()})
            }
            "/osv/vulns/RUSTSEC-0000-0042" => json!({
                "id": "RUSTSEC-0000-0042",
                "summary": "A buffer read after it is freed",
                "database_specific": {"severity": "high"},
                "affected": [{
                    "package": {"name": "openssl", "ecosystem": "crates.io"},
                    "ranges": [{"events": [{"introduced": "0"}, {"fixed": "0.10.66"}]}],
                }],
            }),
            _ => json!({}),
        };
        let json = json.to_string();
        let _ = write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
             Connection: close\r\n\r\n{json}",
            json.len()
        );
    }

    /// A crate and its site: two dependencies each, locked.
    fn project() -> Folder {
        Folder::with(&[
            (
                "Cargo.toml",
                "[package]\nname = \"shop\"\n\n[dependencies]\nopenssl = \"0.10\"\nserde = \"1\"\n",
            ),
            (
                "Cargo.lock",
                "[[package]]\nname = \"openssl\"\nversion = \"0.10.55\"\n\n\
                 [[package]]\nname = \"serde\"\nversion = \"1.0.200\"\n",
            ),
            (
                "package.json",
                "{\n  \"dependencies\": {\n    \"react\": \"^18.0.0\"\n  },\n  \
                 \"devDependencies\": {\n    \"vite\": \"^6.0.0\"\n  }\n}\n",
            ),
            (
                "package-lock.json",
                "{\"packages\": {\"node_modules/react\": {\"version\": \"18.3.1\"}, \
                 \"node_modules/vite\": {\"version\": \"6.0.1\"}}}",
            ),
        ])
    }

    #[test]
    fn a_check_tells_the_vulnerable_and_the_outdated_and_leads_to_the_manifest() {
        let folder = project();
        let (sources, asked) = registries();
        let mut stage = Stage::<GuardianState>::open(Fake::on(&folder.0));
        stage.view().sources = Some(sources);
        stage.assert_shows(&[
            "4 dependencies in 2 manifests",
            "Cargo.toml",
            "openssl",
            "0.10.55",
            "1.0.200",
            "package.json",
            "18.3.1",
        ]);
        stage.assert_hides(&["Up to date", "RUSTSEC"]);
        // Nothing goes out before it is asked; the tests of the ports may
        // read the first page of every local server.
        let before = asked.lock().unwrap().clone();
        assert!(before.iter().all(|path| path == "/"), "{before:?}");

        stage.click("Check online");
        stage.wait(|p| p.view.findings.is_some());
        stage.assert_shows(&[
            "1 vulnerable · 2 to update · 1 up to date",
            "Checked just now",
            "RUSTSEC-0000-0042",
            "HIGH",
            "fixed in 0.10.66",
            "A buffer read after it is freed",
            "1.0.228",
            "New major version",
        ]);
        stage.assert_hides(&["did not succeed"]);
        // What it found fits in the window beside the button on the right.
        let placed = stage.placed();
        let of = |part: &str| {
            placed
                .iter()
                .find(|(text, _)| text.contains(part))
                .unwrap()
                .1
        };
        assert!(of("Checked just now").right() < of("Export the SBOM").left());
        assert!(of("Export the SBOM").right() <= 1280.0, "{placed:?}");

        // Each filter keeps its own.
        stage.click("Vulnerable");
        stage.assert_shows(&["openssl", "RUSTSEC-0000-0042"]);
        stage.assert_hides(&["serde", "react", "vite"]);
        stage.click("To update");
        stage.assert_shows(&["serde", "1.0.228", "react", "19.1.0"]);
        stage.assert_hides(&["openssl", "vite"]);

        stage.click("react");
        assert_eq!(stage.host().places, [(folder.0.join("package.json"), 2, 0)]);
        assert!(!stage.view().is_open());
    }

    /// A flaw may be in what a dependency brings: it is asked about, told
    /// with who brings it, and kept for the next session.
    #[test]
    fn a_flaw_of_what_a_dependency_brings_is_told_with_who_brings_it() {
        const FROM: &str = "source = \"registry+https://github.com/rust-lang/crates.io-index\"\n";
        let lock = |leaf: &str| {
            format!(
                "[[package]]\nname = \"openssl\"\nversion = \"{leaf}\"\n{FROM}\n\
                 [[package]]\nname = \"serde\"\nversion = \"1.0.228\"\n{FROM}\
                 dependencies = [\"openssl\"]\n\n\
                 [[package]]\nname = \"shop\"\nversion = \"0.1.0\"\ndependencies = [\"serde\"]\n"
            )
        };
        let folder = Folder::with(&[
            (
                "Cargo.toml",
                "[package]\nname = \"shop\"\n\n[dependencies]\nserde = \"1\"\n",
            ),
            ("Cargo.lock", &lock("0.10.55")),
        ]);
        let private = Folder::with(&[]);
        let (sources, asked) = registries();
        let on = || {
            let mut host = Fake::on(&folder.0);
            host.kept = Some(private.0.clone());
            host
        };
        let told = [
            "1 vulnerable · 0 to update · 1 up to date",
            "Brought by your dependencies",
            "openssl",
            "by serde",
            "RUSTSEC-0000-0042",
            "fixed in 0.10.66",
        ];
        let mut stage = Stage::<GuardianState>::open(on());
        stage.view().sources = Some(sources);
        stage.click("Check online");
        stage.wait(|p| p.view.findings.is_some() && p.view.whole.is_some());
        stage.assert_shows(&told);
        stage.click("Vulnerable");
        stage.assert_shows(&told[1..]);
        stage.assert_hides(&["1.0.228"]);
        stage.click("To update");
        stage.assert_hides(&["openssl"]);
        // Its registry is not asked: only what the project names is updated
        // by hand.
        assert!(!asked.lock().unwrap().iter().any(|p| p == "/crates/openssl"));
        drop(stage);

        let mut stage = Stage::<GuardianState>::open(on());
        stage.wait(|p| p.view.whole.is_some());
        stage.assert_shows(&told);
        stage.assert_hides(&["check online again"]);
        drop(stage);

        // Another version of what is brought: nobody asked about it.
        std::fs::write(folder.0.join("Cargo.lock"), lock("0.10.70")).unwrap();
        let mut stage = Stage::<GuardianState>::open(on());
        stage.wait(|p| p.view.whole.is_some());
        stage.assert_shows(&["0 vulnerable", "check online again"]);
        stage.assert_hides(&["RUSTSEC-0000-0042"]);
    }

    #[test]
    fn a_package_of_rythme_is_named_and_said_not_to_be_checked() {
        let folder = Folder::with(&[(
            "rythme.toml",
            "name = \"shop\"\nversion = \"0.1.0\"\n\n[dependencies]\ncharts = { version = \"^1.2.0\" }\n",
        )]);
        let (sources, asked) = registries();
        let mut stage = Stage::<GuardianState>::open(Fake::on(&folder.0));
        stage.view().sources = Some(sources);
        stage.assert_shows(&["rythme.toml", "charts", "Not checked"]);
        stage.click("Check online");
        stage.wait(|p| p.view.findings.is_some());
        stage.assert_shows(&["Not checked"]);
        stage.assert_hides(&["Up to date"]);
        let asked = asked.lock().unwrap().clone();
        assert!(asked.iter().all(|path| path == "/"), "{asked:?}");
    }

    #[test]
    fn the_bill_of_materials_holds_the_dependencies_and_what_the_check_found() {
        let folder = project();
        let (sources, _) = registries();
        let mut stage = Stage::<GuardianState>::open(Fake::on(&folder.0));
        stage.view().sources = Some(sources);
        stage.click("Export the SBOM");
        stage.click("Check online");
        stage.wait(|p| p.view.findings.is_some());
        stage.click("Export the SBOM");
        let said: Vec<&str> = stage.host().said.iter().map(|s| s.1.as_str()).collect();
        assert_eq!(
            said,
            [
                "sbom.cdx.json written: 4 components (check online to add the vulnerabilities).",
                "sbom.cdx.json written: 4 components, 1 known vulnerability.",
            ]
        );
        let text = std::fs::read_to_string(folder.0.join("sbom.cdx.json")).unwrap();
        for part in [
            "pkg:cargo/openssl@0.10.55",
            "pkg:npm/react@18.3.1",
            "RUSTSEC-0000-0042",
        ] {
            assert!(text.contains(part), "{part} is not in {text}");
        }
    }

    /// Everything the project is made of, those its dependencies bring
    /// included, by what their licences ask.
    #[test]
    fn the_licences_are_told_with_who_brings_each_package() {
        let folder = Folder::with(&[
            (
                "package.json",
                "{\"dependencies\": {\"web\": \"^1\"}, \"devDependencies\": {\"check\": \"^2\"}}",
            ),
            (
                "package-lock.json",
                "{\"packages\": {\"\": {\"dependencies\": {\"web\": \"^1\"}, \"devDependencies\": {\"check\": \"^2\"}}, \
                 \"node_modules/web\": {\"version\": \"1.2.0\", \"license\": \"MIT\", \"dependencies\": {\"leaf\": \"1\"}}, \
                 \"node_modules/leaf\": {\"version\": \"1.0.0\", \"license\": \"GPL-3.0-only\"}, \
                 \"node_modules/check\": {\"version\": \"2.0.0\"}}}",
            ),
        ]);
        let mut stage = Stage::<GuardianState>::open(Fake::on(&folder.0));
        stage.assert_hides(&["leaf"]);
        stage.wait(|p| p.view.whole.is_some());
        stage.click("Licences");
        stage.assert_shows(&[
            "3 components, 2 of them named by the project",
            "Ask for the source of the whole software for whoever receives it",
            "GPL-3.0-only  ·  1",
            "No licence found on this computer",
            "No known licence  ·  1",
            "Ask at most to keep their notice",
            "MIT  ·  1",
        ]);
        stage.assert_hides(&["web", "without a lock file"]);
        stage.click("GPL-3.0-only  ·  1");
        stage.assert_shows(&["leaf", "1.0.0", "by web"]);

        stage.click("Export the SBOM");
        let text = std::fs::read_to_string(folder.0.join("sbom.cdx.json")).unwrap();
        let bill: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(bill["components"].as_array().unwrap().len(), 3);
        let leaf = &bill["components"][1];
        assert_eq!(leaf["purl"], "pkg:npm/leaf@1.0.0");
        assert_eq!(leaf["licenses"][0]["license"]["id"], "GPL-3.0-only");
        assert_eq!(bill["components"][0]["scope"], "optional", "check");
    }

    /// The same choice is told once whatever its order, and a long licence
    /// does not widen the window.
    #[test]
    fn a_long_licence_is_cut_and_a_choice_has_one_order() {
        assert_eq!(in_one_order("MIT OR Apache-2.0"), "Apache-2.0 OR MIT");
        assert_eq!(
            in_one_order("(MIT OR Apache-2.0) AND ISC"),
            "(MIT OR Apache-2.0) AND ISC"
        );
        let long = ["MIT AND ISC AND Zlib AND BSD-3-Clause"; 8].join(" AND ");
        let folder = Folder::with(&[
            (
                "package.json",
                "{\"dependencies\": {\"a\": \"1\", \"b\": \"1\", \"c\": \"1\"}}",
            ),
            (
                "package-lock.json",
                &format!(
                    "{{\"packages\": {{\"\": {{}}, \
                     \"node_modules/a\": {{\"version\": \"1.0.0\", \"license\": \"MIT OR Apache-2.0\"}}, \
                     \"node_modules/b\": {{\"version\": \"1.0.0\", \"license\": \"Apache-2.0 OR MIT\"}}, \
                     \"node_modules/c\": {{\"version\": \"1.0.0\", \"license\": \"{long}\"}}}}}}"
                ),
            ),
        ]);
        let mut stage = Stage::<GuardianState>::open(Fake::on(&folder.0));
        stage.wait(|p| p.view.whole.is_some());
        let place = |stage: &Stage<GuardianState>| {
            let placed = stage.placed();
            let title = placed
                .iter()
                .find(|(text, _)| text == "Dependency Guardian");
            title.unwrap().1.left()
        };
        let before = place(&stage);
        stage.click("Licences");
        stage.assert_shows(&["Apache-2.0 OR MIT  ·  2", "…  ·  1"]);
        assert_eq!(place(&stage), before);
        stage.click(&format!("{}…  ·  1", &long[..MOST_OF_A_NAME]));
        stage.assert_shows(&[&long]);
        assert_eq!(place(&stage), before);
    }

    /// Without a lock file, the window says what it does not know.
    #[test]
    fn what_brings_others_without_saying_which_is_told() {
        let folder = Folder::with(&[("package.json", "{\"dependencies\": {\"web\": \"^1\"}}")]);
        let mut stage = Stage::<GuardianState>::open(Fake::on(&folder.0));
        stage.wait(|p| p.view.whole.is_some());
        stage.click("Licences");
        stage.assert_shows(&[
            "1 component, 1 of them named",
            "without a lock file or an installation: package.json",
        ]);
    }

    #[test]
    fn closing_gives_the_keyboard_back_to_the_editor() {
        let mut stage = Stage::<GuardianState>::open(Fake::default());
        stage.key(egui::Key::Escape, egui::Modifiers::NONE);
        assert!(!stage.view().is_open());
        assert!(stage.closed(), "the window is told");
    }

    #[test]
    fn a_check_that_was_stopped_leaves_what_the_last_whole_one_found() {
        let folder = project();
        let (sources, asked) = registries();
        let mut stage = Stage::<GuardianState>::open(Fake::on(&folder.0));
        stage.view().sources = Some(sources);
        let stopped = |stage: &mut Stage<GuardianState>| {
            // The server notes what it is asked before it answers: it waits.
            let held = asked.lock().unwrap();
            stage.click("Check online");
            stage.assert_shows(&["Checking…"]);
            stage.click("Stop");
            drop(held);
            stage.wait(|p| !p.view.checking());
        };
        stopped(&mut stage);
        stage.assert_shows(&["Check online"]);
        stage.assert_hides(&["0 vulnerable", "Checked"]);

        stage.click("Check online");
        stage.wait(|p| p.view.findings.is_some());
        let whole = stage.view().findings.clone();
        stopped(&mut stage);
        assert_eq!(stage.view().findings, whole);
        stage.assert_shows(&[
            "1 vulnerable · 2 to update · 1 up to date",
            "RUSTSEC-0000-0042",
        ]);
    }

    #[test]
    fn what_a_check_found_is_still_there_in_the_next_session() {
        let (folder, private) = (project(), Folder::with(&[]));
        let (sources, asked) = registries();
        let open = || {
            let mut host = Fake::on(&folder.0);
            host.kept = Some(private.0.clone());
            Stage::<GuardianState>::open(host)
        };
        let mut stage = open();
        stage.view().sources = Some(sources);
        stage.click("Check online");
        stage.wait(|p| p.view.findings.is_some());
        let found = stage.view().findings.clone();
        assert!(!found.as_ref().unwrap().advisories.is_empty());
        drop(stage);
        // Port Monitor asks "/" to every server of this computer.
        let count = || asked.lock().unwrap().iter().filter(|p| *p != "/").count();
        let questions = count();

        let mut stage = open();
        assert_eq!(stage.view().findings, found);
        stage.assert_shows(&["1 vulnerable · 2 to update · 1 up to date", "Checked"]);
        // The health of the project counts the flaw too, without asking
        // anything online.
        let shop = project_in(&private.0, &folder.0);
        let last = LastCheck::of_project(&private.0.join(LAST_CHECKS), &shop);
        let health = vyron_understand::health::scan(
            &folder.0,
            &Default::default(),
            None,
            Some(&last),
            Vec::new(),
            &Default::default(),
        );
        use vyron_understand::health::Kind;
        let has = |kind| health.steps.iter().any(|s| s.kind == kind);
        assert!(has(Kind::Vulnerable) && !has(Kind::Unchecked));
        assert_eq!(count(), questions);
    }

    #[test]
    fn a_bill_waits_for_the_flaws_known_of_the_project() {
        let (folder, private) = (project(), Folder::with(&[]));
        let (sources, _) = registries();
        let on = |known| {
            let mut host = Fake::on(&folder.0);
            host.kept = Some(private.0.clone());
            host.project = known;
            host
        };
        let (known, teller) = vyron_filesystem::projects::Known::later();
        let mut stage = Stage::<GuardianState>::open(on(Some(known)));
        // The check ends whatever happens, and is kept.
        stage.view().sources = Some(sources);
        stage.click("Check online");
        let shop = project_in(&private.0, &folder.0);
        teller.tell(Some(shop));
        stage.wait(|p| p.view.findings.is_some());
        drop(stage);

        // Another session, where the project is known late.
        let (known, teller) = vyron_filesystem::projects::Known::later();
        let mut stage = Stage::<GuardianState>::open(on(Some(known)));
        assert_eq!(stage.view().findings, None);
        let bill = folder.0.join("sbom.cdx.json");
        stage.wait(|p| {
            p.view.export_sbom(&mut p.host);
            true
        });
        assert!(!bill.exists());
        teller.tell(Some(project_in(&private.0, &folder.0)));
        stage.wait(|p| p.view.findings.is_some());
        let text = std::fs::read_to_string(&bill).unwrap();
        assert!(text.contains("RUSTSEC-0000-0042"), "{text}");
    }

    /// Another project takes the place of the one checked, in the same folder.
    #[test]
    fn a_check_is_kept_for_the_project_whose_manifests_were_read() {
        let (folder, private) = (project(), Folder::with(&[]));
        let (before, after) = (Folder::with(&[]), Folder::with(&[]));
        let (sources, asked) = registries();
        let its = |folder: &Folder| project_in(&private.0, &folder.0);
        let is_kept = |folder: &Folder| {
            let dir = private.0.join(LAST_CHECKS);
            let deps = vyron_deps::scan(&folder.0);
            let last = LastCheck::of_project(&dir, &its(folder));
            last.read(&deps, &Whole::default(), now_secs()).is_some()
        };
        let mut host = Fake::on(&folder.0);
        host.kept = Some(private.0.clone());
        host.project = Some(Known::at_once(Some(its(&before))));
        let mut stage = Stage::<GuardianState>::open(host);
        stage.view().sources = Some(sources);
        // The registries answer once the other project is there.
        let held = asked.lock().unwrap();
        stage.click("Check online");
        assert!(stage.view().checking());
        stage.host().project = Some(Known::at_once(Some(its(&after))));
        std::fs::write(folder.0.join("requirements.txt"), "flask==1.0.0\n").unwrap();
        stage.view().read_again();
        drop(held);
        stage.wait(|p| !p.view.checking());
        assert!(is_kept(&before) && !is_kept(&after));
        assert_eq!(stage.view().findings, None, "they are not of this one");
        let names = stage.view().deps.iter().map(|d| d.name.clone());
        assert!(names.collect::<Vec<_>>().contains(&"flask".to_owned()));
    }

    #[test]
    fn a_known_flaw_outlives_a_check_without_an_answer_and_new_versions_are_to_be_asked() {
        use vyron_understand::health::Kind;
        let (folder, private) = (project(), Folder::with(&[]));
        let (sources, _) = registries();
        let mut host = Fake::on(&folder.0);
        host.kept = Some(private.0.clone());
        let mut stage = Stage::<GuardianState>::open(host);
        stage.view().sources = Some(sources.clone());
        stage.click("Check online");
        stage.wait(|p| p.view.findings.is_some());
        let shop = project_in(&private.0, &folder.0);
        let last = LastCheck::of_project(&private.0.join(LAST_CHECKS), &shop);
        let steps = |findings: Option<Findings>| -> Vec<Kind> {
            let (none, runs) = (Default::default(), Vec::new());
            let exclude = Default::default();
            vyron_understand::health::scan(&folder.0, &exclude, findings, Some(&last), runs, &none)
                .steps
                .iter()
                .map(|s| s.kind)
                .collect()
        };

        // OSV does not answer: the flaw stays, here and in the health.
        let osv = format!("{}/nowhere", sources.osv);
        stage.view().sources = Some(Sources { osv, ..sources });
        stage.click("Check online");
        stage.wait(|p| !p.view.checking());
        stage.assert_shows(&["did not succeed", "1 vulnerable"]);
        stage.assert_hides(&["check online again"]);
        let found = stage.view().findings.clone();
        assert!(!found.as_ref().unwrap().vulnerabilities_checked);
        let kinds = steps(found);
        assert!(kinds.contains(&Kind::Vulnerable) && !kinds.contains(&Kind::Unchecked));
        drop(stage);

        // Another session, then a version nobody asked about.
        let mut host = Fake::on(&folder.0);
        host.kept = Some(private.0.clone());
        let mut stage = Stage::<GuardianState>::open(host);
        assert!(
            stage
                .view()
                .findings
                .as_ref()
                .unwrap()
                .vulnerabilities_checked
        );
        let manifest = folder.0.join("requirements.txt");
        let text = std::fs::read_to_string(&manifest).unwrap_or_default();
        std::fs::write(&manifest, format!("{text}\nflask==1.0.0\n")).unwrap();
        stage.wait(|p| {
            p.view.show(&mut p.host);
            true
        });
        stage.assert_shows(&["1 vulnerable", "check online again"]);
        let kinds = steps(stage.view().findings.clone());
        assert!(kinds.contains(&Kind::Vulnerable) && kinds.contains(&Kind::Unchecked));
        // Nothing failed: the bill of materials says to check online.
        stage.click("Export the SBOM");
        let said = stage.host().said.pop().unwrap().1;
        assert!(said.contains("check online to add"), "{said}");
    }

    #[test]
    fn a_check_ends_with_the_project_it_was_for() {
        let (first, second) = (project(), project());
        let (sources, asked) = registries();
        // Another project is opened, then shown or only exported.
        for export in [false, true] {
            let mut stage = Stage::<GuardianState>::open(Fake::on(&first.0));
            stage.view().sources = Some(sources.clone());
            // The server notes what it is asked before it answers: it waits.
            let held = asked.lock().unwrap();
            stage.click("Check online");
            stage.assert_shows(&["Checking…"]);
            stage.host().root = Some(second.0.clone());
            stage.wait(|p| {
                if export {
                    p.view.export_sbom(&mut p.host);
                } else {
                    p.view.show(&mut p.host);
                }
                true
            });
            drop(held);
            stage.wait(|p| !p.view.checking());
            assert_eq!(stage.view().findings, None);
            stage.assert_shows(&["Check online"]);
            stage.assert_hides(&["Checked"]);
        }
    }

    #[test]
    fn the_bill_of_materials_claims_nothing_when_no_vulnerability_could_be_asked() {
        let folder = project();
        let (sources, _) = registries();
        // Nobody listens there any more.
        let gone = {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            format!("http://{}", listener.local_addr().unwrap())
        };
        let nobody = Sources {
            crates: gone.clone(),
            npm: gone.clone(),
            pypi: gone.clone(),
            go: gone.clone(),
            osv: gone,
        };
        // The registries answer, and something that is not OSV in its place.
        let osv = format!("{}/nowhere", sources.osv);
        let other = Sources { osv, ..sources };
        let mut stage = Stage::<GuardianState>::open(Fake::on(&folder.0));
        for sources in [nobody, other] {
            stage.view().sources = Some(sources);
            stage.click("Check online");
            stage.wait(|p| !p.view.checking());
            stage.assert_shows(&["did not succeed"]);
            stage.click("Export the SBOM");
            assert_eq!(
                stage.host().said.pop().unwrap().1,
                "sbom.cdx.json written: 4 components. Their known vulnerabilities could not be \
                 checked, and are not in it."
            );
            let text = std::fs::read_to_string(folder.0.join("sbom.cdx.json")).unwrap();
            assert!(!text.contains("\"vulnerabilities\""), "{text}");
        }
    }

    #[test]
    fn a_check_stops_with_its_project_whether_the_window_is_open_or_not() {
        let (first, second, private) = (project(), Folder::with(&[]), Folder::with(&[]));
        let (sources, asked) = registries();
        let on_first = || Fake {
            kept: Some(private.0.clone()),
            ..Fake::on(&first.0)
        };
        let mut stage = Stage::<GuardianState>::open(on_first());
        stage.view().sources = Some(sources);
        stage.click("Check online");
        stage.wait(|p| !p.view.checking());
        let found = stage.view().findings.clone().expect("what it found");
        for open in [true, false] {
            // The server notes what it is asked before it answers: it waits.
            let held = asked.lock().unwrap();
            stage.click("Check online");
            stage.view().open = open;
            let named = stage.view().at_work(&vyron_core::i18n::EN);
            assert_eq!(named.as_deref(), Some("Dependency Guardian"));
            stage.goes_to(Some(&second.0));
            assert!(!stage.view().checking(), "open: {open}");
            drop(held);
            assert!(stage.view().findings.is_none() && stage.view().deps.is_empty());
            // The last whole one is still that of the first.
            stage.view().open = true;
            stage.goes_to(Some(&first.0));
            let again = stage.view().findings.clone().expect("the last check");
            assert_eq!(again.advisories, found.advisories);
        }
    }
}
