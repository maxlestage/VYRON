//! Unicode Guard: the characters of the code that are not what they look
//! like, found across the project and put right (`vyron-insight`).

use crate::look::Palette;
use crate::modal::{self, chip};
use crate::workbench::Workbench;
use egui::{Color32, Frame, Margin, RichText, ScrollArea, Sense, Ui};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_insight::unicode::{Finding, Guard, Kind, Severity};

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
    job: Option<(Receiver<Guard>, Arc<AtomicBool>)>,
}

impl UnicodeGuardState {
    /// Whether the project is being read.
    pub fn reading(&self) -> bool {
        self.job.is_some()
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

impl Workbench {
    /// Opens Unicode Guard and reads the project.
    pub(crate) fn show_unicode_guard(&mut self) {
        let root = self.tree.as_ref().map(|t| t.root().to_path_buf());
        if root != self.unicode_guard.root {
            self.unicode_guard.data = None;
        }
        self.unicode_guard.root = root;
        self.unicode_guard.open = true;
        self.read_unicode();
    }

    fn read_unicode(&mut self) {
        if let Some((_, cancel)) = self.unicode_guard.job.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        let Some(root) = self.unicode_guard.root.clone() else {
            return;
        };
        let exclude = self.exclude.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        let repaint = self.repaint.clone();
        std::thread::Builder::new()
            .name("vyron-unicode".into())
            .spawn(move || {
                let data = vyron_insight::unicode::scan(&root, &exclude, &stop);
                let _ = tx.send(data);
                if let Some(ctx) = repaint.get() {
                    ctx.request_repaint();
                }
            })
            .ok();
        self.unicode_guard.job = Some((rx, cancel));
    }

    /// Takes what the reading found.
    pub(crate) fn unicode_guard_poll(&mut self) {
        if let Some((rx, _)) = &self.unicode_guard.job
            && let Ok(data) = rx.try_recv()
        {
            self.unicode_guard.job = None;
            self.unicode_guard.data = Some(data);
        }
    }

    /// Puts findings right on disk, file by file, leaving alone the files
    /// open with unsaved changes; then reads the project again.
    fn fix_unicode(&mut self, which: &[usize]) {
        let (Some(root), Some(data)) = (&self.unicode_guard.root, &self.unicode_guard.data) else {
            return;
        };
        let root = root.clone();
        let mut by_file: BTreeMap<PathBuf, Vec<(usize, usize)>> = BTreeMap::new();
        for &i in which {
            if let Some(f) = data.findings.get(i) {
                by_file
                    .entry(f.file.clone())
                    .or_default()
                    .push((f.line, f.column));
            }
        }
        let t = self.strings();
        let (mut chars, mut files) = (0, 0);
        for (rel, places) in by_file {
            let path = root.join(&rel);
            let real = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
            let unsaved = self
                .docs
                .iter()
                .any(|d| d.path.as_deref() == Some(real.as_path()) && d.buffer.is_dirty());
            if unsaved {
                self.say(Level::Warn, fill(t.ug_unsaved, &[&rel.display()]));
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            let new = vyron_insight::unicode::fixed(&text, &places);
            match std::fs::write(&path, new) {
                Ok(()) => {
                    chars += places.len();
                    files += 1;
                    self.reload_from_disk(&real);
                }
                Err(e) => self.say(Level::Error, format!("{}: {e}", rel.display())),
            }
        }
        if files > 0 {
            self.say(Level::Info, fill(t.ug_fixed, &[&chars, &files]));
        }
        self.read_unicode();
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

/// The window of Unicode Guard.
pub fn window(wb: &mut Workbench, ctx: &egui::Context, t: &'static Strings, colors: &Palette) {
    if !wb.unicode_guard.open {
        return;
    }
    let mut asked = Asked::default();
    let subtitle = match &wb.unicode_guard.data {
        Some(d) => fill(
            t.ug_summary,
            &[&d.findings.len(), &d.files().len(), &d.files],
        ),
        None => String::new(),
    };
    let state = &mut wb.unicode_guard;
    let header = modal::show(
        ctx,
        "vyron-unicode-guard",
        t,
        colors,
        (crate::icons::WHITESPACE, t.ug_title, &subtitle),
        (1100.0, 740.0),
        Some(t.pw_refresh),
        |ui| {
            if state.root.is_none() {
                ui.label(RichText::new(t.dg_no_project).color(colors.text_muted));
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
                    crate::spinner::spinner(ui);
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
                    crate::spinner::spinner(ui);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add_enabled(!shown.is_empty(), egui::Button::new(t.ug_fix_all))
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
            list(ui, data, &shown, t, colors, &mut asked);
        },
    );
    if header.refresh {
        wb.read_unicode();
    }
    if header.close && asked.goto.is_none() {
        wb.unicode_guard.open = false;
        if let Some((_, cancel)) = wb.unicode_guard.job.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        wb.focus_editor = true;
    }
    if !asked.fix.is_empty() {
        wb.fix_unicode(&asked.fix);
    }
    if let Some((rel, line, column)) = asked.goto
        && let Some(root) = wb.unicode_guard.root.clone()
    {
        wb.unicode_guard.open = false;
        wb.open_at(root.join(rel), line, column);
    }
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

/// The findings shown, file by file.
fn list(
    ui: &mut Ui,
    data: &Guard,
    shown: &[usize],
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
                                    if ui.small_button(t.ug_fix_file).clicked() {
                                        asked.fix = items.clone();
                                    }
                                },
                            );
                        });
                        let mut last = None;
                        for &i in &items {
                            let f = &data.findings[i];
                            row(ui, f, i, last != Some(f.line), t, colors, asked);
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
    i: usize,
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
                .small_button(t.ug_fix)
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
        background: crate::look::mix(colors.surface, colors.error, 0.2),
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
}
