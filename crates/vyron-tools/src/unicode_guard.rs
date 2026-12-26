//! Unicode Guard: the characters of the code that are not what they look
//! like, found across the project and put right (`vyron-security`).

use crate::rewrite::Rewriting;
use egui::{Color32, Frame, Margin, RichText, ScrollArea, Sense, Ui};
use std::collections::BTreeMap;
use std::path::PathBuf;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_panel::host::Host;
use vyron_panel::look::Palette;
use vyron_panel::modal::{self, chip};
use vyron_panel::task::{self, Task};
use vyron_panel::tool::Tool;
use vyron_panel::unread::Unread;
use vyron_security::unicode::{Finding, Guard, Kind, Severity};

/// The Unicode Guard window.
#[derive(Default)]
pub struct UnicodeGuardState {
    /// Whether it is open.
    pub open: bool,
    /// The project read.
    pub root: Option<PathBuf>,
    /// What was found.
    pub data: Option<Guard>,
    /// Only the findings of this severity, or all.
    pub only: Option<Severity>,
    job: Option<Task<Guard>>,
    /// What it is writing.
    writing: Option<Rewriting>,
    /// What the last reading of the project left out.
    unread: Unread,
}

impl UnicodeGuardState {
    /// Whether the project is being read, or written.
    pub fn reading(&self) -> bool {
        self.job.is_some() || self.writing.is_some()
    }

    /// The findings shown, by their index.
    fn shown(&self) -> Vec<usize> {
        let Some(data) = &self.data else {
            return Vec::new();
        };
        (0..data.findings.len())
            .filter(|&i| {
                self.only
                    .is_none_or(|s| data.findings[i].kind.severity() == s)
            })
            .collect()
    }
}

/// What the window asks the workbench to do.
#[derive(Default)]
struct Asked {
    /// Put these findings right.
    fix: Vec<usize>,
    goto: Option<(PathBuf, usize, usize)>,
}

impl UnicodeGuardState {
    /// Opens Unicode Guard and reads the project.
    fn show_unicode_guard(&mut self, host: &mut dyn Host) {
        let root = host.root();
        if root != self.root {
            self.forget();
        }
        self.root = root;
        self.open = true;
        self.read_unicode(host);
    }

    fn read_unicode(&mut self, host: &mut dyn Host) {
        // The work before is told to stop.
        self.job = None;
        let Some(root) = self.root.clone() else {
            return;
        };
        let exclude = host.exclude();
        self.unread = host.unread();
        self.job = Some(Task::spawn("vyron-unicode", &host.repaint(), move |w| {
            vyron_security::unicode::scan(&root, &exclude, w.stop_flag())
        }));
    }

    /// Takes what the reading found, and what the writing did.
    fn unicode_guard_poll(&mut self, host: &mut dyn Host) {
        let t = host.strings();
        let said = |chars, files| fill(t.ug_fixed, &[&chars, &files]);
        let work = self.writing.as_mut();
        if work.is_some_and(|work| work.is_over(host, t.ug_title, said)) {
            self.writing = None;
            self.read_unicode(host);
        }
        if let Some(data) = task::take(&mut self.job, host, |t| t.ug_title) {
            self.data = Some(data);
        }
    }

    /// Puts findings right on disk, file by file, leaving alone the files
    /// open with unsaved changes; then the project is read again.
    fn fix_unicode(&mut self, host: &mut dyn Host, which: &[usize]) {
        let (Some(root), Some(data), None) = (&self.root, &self.data, &self.writing) else {
            return;
        };
        let mut by_file: BTreeMap<PathBuf, Vec<(usize, usize)>> = BTreeMap::new();
        for &i in which {
            if let Some(f) = data.findings.get(i) {
                by_file
                    .entry(f.file.clone())
                    .or_default()
                    .push((f.line, f.column));
            }
        }
        let fixed = |text: &str, places: &[(usize, usize)]| {
            (vyron_security::unicode::fixed(text, places), places.len())
        };
        self.writing = Some(Rewriting::start(host, root, by_file, fixed));
    }
}

impl UnicodeGuardState {
    /// Lets go of the project read: what is asked for it, what was found.
    /// What is being written goes on.
    fn forget(&mut self) {
        self.job = None;
        self.root = None;
        self.data = None;
        self.unread = Unread::default();
    }
}

impl Tool for UnicodeGuardState {
    fn is_open(&self) -> bool {
        self.open
    }

    fn unread(&self) -> Option<&Unread> {
        Some(&self.unread)
    }

    fn show(&mut self, host: &mut dyn Host) {
        self.show_unicode_guard(host);
    }

    fn leave(&mut self, _host: &mut dyn Host, _left: &std::path::Path) {
        self.forget();
    }

    fn close(&mut self) {
        *self = Self {
            writing: self.writing.take(),
            ..Self::default()
        };
    }

    fn poll(&mut self, host: &mut dyn Host) {
        self.unicode_guard_poll(host);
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

/// The colour of a severity.
fn colour(severity: Severity, colors: &Palette) -> Color32 {
    match severity {
        Severity::Critical => colors.error,
        Severity::High => colors.warning,
        Severity::Low => colors.info,
    }
}

/// What a finding is, in words.
pub fn explain(kind: Kind, t: &Strings) -> String {
    match kind {
        Kind::Bidi => t.ug_bidi.to_owned(),
        Kind::Invisible => t.ug_invisible.to_owned(),
        Kind::Lookalike(latin) => fill(t.ug_lookalike, &[&latin]),
        Kind::Space => t.ug_space.to_owned(),
        Kind::Control => t.ug_control.to_owned(),
    }
}

/// What putting a finding right does, in words.
pub fn remedy(kind: Kind, t: &Strings) -> String {
    match kind.fix() {
        None => t.ug_remove.to_owned(),
        Some(' ') => fill(t.ug_replace, &[&"␠"]),
        Some(c) => fill(t.ug_replace, &[&c]),
    }
}

/// The window of Unicode Guard; `true` when the person closed it.
fn window(
    me: &mut UnicodeGuardState,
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
        Some(d) => fill(
            t.ug_summary,
            &[&d.findings.len(), &d.files().len(), &d.files],
        ),
        None => String::new(),
    };
    let state = &mut *me;
    let header = modal::show(
        ctx,
        "vyron-unicode-guard",
        t,
        colors,
        (vyron_panel::icons::WHITESPACE, t.ug_title, &subtitle),
        (1100.0, 740.0),
        Some(t.pw_refresh),
        |ui| {
            if state.root.is_none() {
                ui.label(RichText::new(t.tm_no_folder).color(colors.text_muted));
                return;
            }
            ui.label(
                RichText::new(t.ug_intro)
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
            tiles(ui, data, t, colors);
            ui.add_space(8.0);
            if data.findings.is_empty() {
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), Sense::hover());
                    ui.painter().circle_filled(r.center(), 4.0, colors.success);
                    ui.label(RichText::new(t.ug_none).color(colors.text));
                });
                return;
            }
            let shown = state.shown();
            ui.horizontal(|ui| {
                let choices = [
                    (None, t.ug_all),
                    (Some(Severity::Critical), t.ug_critical),
                    (Some(Severity::High), t.ug_high),
                    (Some(Severity::Low), t.ug_low),
                ];
                for (value, label) in choices {
                    if ui.selectable_label(state.only == value, label).clicked() {
                        state.only = value;
                    }
                }
                if reading {
                    vyron_panel::spinner::spinner(ui);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let some = !shown.is_empty() && !reading;
                    if ui
                        .add_enabled(some, egui::Button::new(t.ug_fix_all))
                        .clicked()
                    {
                        asked.fix = shown.clone();
                    }
                });
            });
            if data.cut {
                ui.label(RichText::new(t.ug_cut).size(11.5).color(colors.warning));
            }
            ui.add_space(4.0);
            list(ui, data, (&shown, !reading), t, colors, &mut asked);
        },
    );
    if header.refresh {
        me.read_unicode(host);
    }
    if header.close && asked.goto.is_none() {
        me.open = false;
        // The work before is told to stop.
        me.job = None;
        closed = true;
    }
    if !asked.fix.is_empty() {
        me.fix_unicode(host, &asked.fix);
    }
    if let Some((rel, line, column)) = asked.goto
        && let Some(root) = me.root.clone()
    {
        me.open = false;
        host.open_file(root.join(rel), line, column);
    }
    closed
}

/// A figure and what it is.
fn tile(ui: &mut Ui, width: f32, label: &str, value: String, colour: Color32, colors: &Palette) {
    Frame::new()
        .fill(colors.background)
        .corner_radius(10)
        .inner_margin(Margin::symmetric(10, 7))
        .show(ui, |ui| {
            ui.set_width(width - 20.0);
            ui.vertical(|ui| {
                ui.add(
                    egui::Label::new(RichText::new(label).size(11.0).color(colors.text_muted))
                        .truncate(),
                );
                ui.label(RichText::new(value).size(18.0).strong().color(colour));
            });
        });
}

/// How many of each severity, and how many files were read.
fn tiles(ui: &mut Ui, data: &Guard, t: &Strings, colors: &Palette) {
    let width = ((ui.available_width() - 3.0 * 8.0) / 4.0).max(120.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        for (severity, label) in [
            (Severity::Critical, t.ug_critical),
            (Severity::High, t.ug_high),
            (Severity::Low, t.ug_low),
        ] {
            let n = data.count(severity);
            let shade = if n == 0 {
                colors.text_muted
            } else {
                colour(severity, colors)
            };
            tile(ui, width, label, n.to_string(), shade, colors);
        }
        tile(
            ui,
            width,
            t.ug_files,
            data.files.to_string(),
            colors.text,
            colors,
        );
    });
}

/// The findings shown, file by file, and whether they can be put right: not
/// while others are, nor before the project is read again.
fn list(
    ui: &mut Ui,
    data: &Guard,
    (shown, free): (&[usize], bool),
    t: &Strings,
    colors: &Palette,
    asked: &mut Asked,
) {
    let mut by_file: Vec<(&PathBuf, Vec<usize>)> = Vec::new();
    for &i in shown {
        let file = &data.findings[i].file;
        match by_file.iter_mut().find(|(f, _)| *f == file) {
            Some(e) => e.1.push(i),
            None => by_file.push((file, vec![i])),
        }
    }
    ScrollArea::vertical()
        .id_salt("vyron-unicode-list")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for (file, items) in by_file {
                Frame::new()
                    .fill(colors.background)
                    .corner_radius(8)
                    .inner_margin(Margin::same(8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(file.display().to_string())
                                    .monospace()
                                    .strong(),
                            );
                            chip(ui, &items.len().to_string(), colors.text_muted, colors);
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let fix = egui::Button::new(t.ug_fix_file).small();
                                    if ui.add_enabled(free, fix).clicked() {
                                        asked.fix = items.clone();
                                    }
                                },
                            );
                        });
                        let mut last = None;
                        for &i in &items {
                            let f = &data.findings[i];
                            row(ui, f, (i, free), last != Some(f.line), t, colors, asked);
                            last = Some(f.line);
                        }
                    });
                ui.add_space(6.0);
            }
        });
}

/// One finding: where, what, the line made visible (unless the finding
/// before was on the same line), and its fix.
fn row(
    ui: &mut Ui,
    f: &Finding,
    (i, free): (usize, bool),
    with_line: bool,
    t: &Strings,
    colors: &Palette,
    asked: &mut Asked,
) {
    let severity = f.kind.severity();
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), Sense::hover());
        ui.painter()
            .circle_filled(r.center(), 4.0, colour(severity, colors));
        let link = ui
            .add(
                egui::Label::new(
                    RichText::new(format!("{}:{}", f.line + 1, f.column + 1))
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
        ui.label(
            RichText::new(f.label())
                .monospace()
                .size(12.0)
                .color(colour(severity, colors)),
        );
        ui.add(
            egui::Label::new(
                RichText::new(explain(f.kind, t))
                    .size(12.0)
                    .color(colors.text),
            )
            .truncate(),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .add_enabled(free, egui::Button::new(t.ug_fix).small())
                .on_hover_text(remedy(f.kind, t))
                .clicked()
            {
                asked.fix = vec![i];
            }
        });
    });
    if !with_line {
        return;
    }
    ui.horizontal(|ui| {
        ui.add_space(14.0);
        ui.add(egui::Label::new(context(&f.context, colors)).truncate());
    });
}

/// The line, its odd characters in colour.
fn context(text: &str, colors: &Palette) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    let plain = egui::TextFormat {
        font_id: egui::FontId::monospace(12.0),
        color: colors.text_muted,
        ..Default::default()
    };
    let odd = egui::TextFormat {
        font_id: egui::FontId::monospace(12.0),
        color: colors.error,
        background: vyron_panel::look::mix(colors.surface, colors.error, 0.2),
        ..Default::default()
    };
    let mut rest = text.trim_start();
    while let Some(start) = rest.find('⟦') {
        job.append(&rest[..start], 0.0, plain.clone());
        let after = &rest[start..];
        let end = after.find('⟧').map_or(after.len(), |e| e + '⟧'.len_utf8());
        job.append(&after[..end], 0.0, odd.clone());
        rest = &after[end..];
    }
    job.append(rest, 0.0, plain);
    job
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::{Folder, Stage};
    use vyron_core::log::Level;
    use vyron_panel::fake::Fake;

    #[test]
    fn says_what_and_how() {
        let t = vyron_core::i18n::Locale::En.strings();
        assert_eq!(remedy(Kind::Bidi, t), "Remove");
        assert_eq!(remedy(Kind::Lookalike('a'), t), "Replace with “a”");
        assert_eq!(remedy(Kind::Space, t), "Replace with “␠”");
        assert!(explain(Kind::Lookalike('o'), t).contains("“o”"));
        let themes = vyron_settings::ThemeSet::built_in();
        let colors = Palette::of(themes.all().first().expect("a theme"));
        let job = context("  let x⟦U+200B⟧ = 1;", &colors);
        assert_eq!(job.text, "let x⟦U+200B⟧ = 1;");
        assert_eq!(job.sections.len(), 3);
    }

    #[test]
    fn a_character_that_deceives_is_shown_and_put_right() {
        let folder = Folder::with(&[("src/main.rs", "fn main() {\n    let p\u{430}y = 1;\n}\n")]);
        let mut stage = Stage::<UnicodeGuardState>::open(Fake::on(&folder.0));
        stage.wait(|p| p.view.data.is_some());
        // With the bars of the system.
        let shown = std::path::Path::new("src").join("main.rs");
        let shown = shown.to_str().unwrap();
        stage.assert_shows(&[shown, "2:10", "U+0430 CYRILLIC LETTER"]);
        stage.click("Fix");
        stage.wait(|p| p.view.data.as_ref().is_some_and(|d| d.findings.is_empty()));
        stage.assert_hides(&[shown, "U+0430"]);
        let text = std::fs::read_to_string(folder.0.join("src/main.rs")).unwrap();
        assert_eq!(text, "fn main() {\n    let pay = 1;\n}\n");
    }

    #[test]
    fn a_protected_file_is_named_and_the_others_are_put_right() {
        let wrong = "let p\u{430}y = 1;\n";
        let folder = Folder::with(&[("a.js", wrong), ("b.js", wrong)]);
        let a = folder.0.join("a.js");
        let mut allowed = std::fs::metadata(&a).unwrap().permissions();
        let before = allowed.clone();
        allowed.set_readonly(true);
        std::fs::set_permissions(&a, allowed).unwrap();
        let mut stage = Stage::<UnicodeGuardState>::open(Fake::on(&folder.0));
        stage.wait(|p| p.view.data.is_some());
        stage.click("Fix all");
        stage.wait(|p| p.view.data.as_ref().is_some_and(|d| d.findings.len() == 1));
        let texts = ["a.js", "b.js"].map(|f| std::fs::read_to_string(folder.0.join(f)).unwrap());
        assert_eq!(texts, [wrong, "let pay = 1;\n"]);
        // In one sentence: the window only shows the last.
        let (level, text) = stage.host().said.last().unwrap().clone();
        assert_eq!(level, Level::Warn);
        assert!(text.starts_with("Could not save a.js: "), "{text}");
        assert!(
            text.ends_with(". 1 characters put right in 1 files."),
            "{text}"
        );
        std::fs::set_permissions(&a, before).unwrap();
    }

    /// What another button asks while files are written would be dropped
    /// without a word: it cannot be clicked before.
    #[test]
    fn nothing_else_is_asked_while_files_are_written() {
        const BUTTONS: [&str; 3] = ["Fix all", "Fix this file", "Fix"];
        let folder = Folder::with(&[("a.js", "let p\u{430}y = 1;\n")]);
        let mut stage = Stage::<UnicodeGuardState>::open(Fake::on(&folder.0));
        stage.wait(|p| p.view.data.is_some());
        assert!(BUTTONS.iter().all(|button| stage.is_enabled(button)));
        let (go, wait) = std::sync::mpsc::channel::<()>();
        let files = BTreeMap::from([(PathBuf::from("a.js"), vec![()])]);
        let long = move |text: &str, _: &[()]| {
            let _ = wait.recv();
            (text.to_owned(), 0)
        };
        let work = Rewriting::start(stage.host(), &folder.0, files, long);
        stage.view().writing = Some(work);
        stage.draw();
        for button in BUTTONS {
            assert!(!stage.is_enabled(button), "{button}");
        }
        drop(go);
        stage.wait(|p| !p.view.reading());
        assert!(BUTTONS.iter().all(|button| stage.is_enabled(button)));
    }

    #[test]
    fn nothing_is_left_of_a_project_once_it_is_closed() {
        let first = Folder::with(&[("shop.js", "let a = \"\u{202e}\";\n")]);
        let mut stage = Stage::<UnicodeGuardState>::open(Fake::on(&first.0));
        stage.wait(|p| p.view.data.is_some());
        stage.assert_shows(&["shop.js"]);
        // Closed, the tool lets it go too: its buttons cannot write there.
        stage.view().open = false;
        stage.goes_to(None);
        assert_eq!(stage.view().root, None);
        stage.view().open = true;
        stage.draw();
        stage.assert_hides(&["shop.js"]);
        stage.assert_shows(&["Open a project folder first."]);
    }
}
