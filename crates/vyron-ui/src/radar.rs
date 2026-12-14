//! Code Radar: the notes left in the comments of the project, with their
//! age, and the secrets forgotten in its code (`vyron-insight`).

use crate::look::Palette;
use crate::modal::{self, chip};
use crate::workbench::Workbench;
use egui::{Color32, RichText, ScrollArea, Ui};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_insight::radar::{Kind, Marker, Radar};
use vyron_insight::secrets::{Secret, What};

/// Which list is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    /// The notes.
    #[default]
    Notes,
    /// The secrets.
    Secrets,
}

/// The Code Radar window.
#[derive(Default)]
pub struct RadarState {
    /// Whether it is open.
    pub open: bool,
    /// The project read.
    pub root: Option<PathBuf>,
    /// What was found.
    pub radar: Option<Radar>,
    job: Option<(Receiver<Radar>, Arc<AtomicBool>)>,
    /// Which list.
    pub tab: Tab,
    /// The kinds of notes hidden.
    pub hidden: HashSet<Kind>,
    /// The oldest notes first, instead of file by file.
    pub oldest: bool,
}

impl RadarState {
    /// Whether the project is being read.
    pub fn scanning(&self) -> bool {
        self.job.is_some()
    }
}

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

fn kind_color(kind: Kind, colors: &Palette) -> Color32 {
    match kind {
        Kind::Bug | Kind::Fixme => colors.error,
        Kind::Hack | Kind::Xxx => colors.warning,
        Kind::Todo => colors.info,
    }
}

impl Workbench {
    /// Opens Code Radar and reads the project again.
    pub(crate) fn show_radar(&mut self) {
        let root = self.tree.as_ref().map(|t| t.root().to_path_buf());
        if root != self.radar.root {
            self.radar.radar = None;
        }
        self.radar.root = root.clone();
        self.radar.open = true;
        if let Some((_, cancel)) = self.radar.job.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        let Some(root) = root else {
            return;
        };
        let exclude = self.exclude.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        let repaint = self.repaint.clone();
        std::thread::Builder::new()
            .name("vyron-radar".into())
            .spawn(move || {
                let radar = vyron_insight::radar::scan(&root, &exclude, &stop);
                let _ = tx.send(radar);
                if let Some(ctx) = repaint.get() {
                    ctx.request_repaint();
                }
            })
            .ok();
        self.radar.job = Some((rx, cancel));
    }

    /// Takes what the reading found.
    pub(crate) fn radar_poll(&mut self) {
        if let Some((rx, _)) = &self.radar.job
            && let Ok(radar) = rx.try_recv()
        {
            self.radar.job = None;
            self.radar.radar = Some(radar);
        }
    }
}

/// The window of Code Radar.
pub fn window(wb: &mut Workbench, ctx: &egui::Context, t: &'static Strings, colors: &Palette) {
    if !wb.radar.open {
        return;
    }
    let mut goto: Option<(PathBuf, usize)> = None;
    let subtitle = match &wb.radar.radar {
        Some(r) if r.cut => format!("{} · {}", fill(t.rd_summary, &[&r.files]), t.rd_cut),
        Some(r) => fill(t.rd_summary, &[&r.files]),
        None => String::new(),
    };
    let state = &mut wb.radar;
    let header = modal::show(
        ctx,
        "vyron-radar",
        t,
        colors,
        (crate::icons::RADAR, t.rd_title, &subtitle),
        (920.0, 640.0),
        Some(t.dg_reload),
        |ui| {
            if state.root.is_none() {
                ui.label(RichText::new(t.dg_no_project).color(colors.text_muted));
                return;
            }
            if state.scanning() {
                ui.horizontal(|ui| {
                    crate::spinner::spinner(ui);
                    ui.label(t.rd_scanning);
                });
            }
            let Some(radar) = &state.radar else {
                return;
            };
            ui.horizontal(|ui| {
                for (tab, label) in [
                    (Tab::Notes, fill(t.rd_notes, &[&radar.markers.len()])),
                    (Tab::Secrets, fill(t.rd_secrets, &[&radar.secrets.len()])),
                ] {
                    let mut text = RichText::new(label);
                    if tab == Tab::Secrets && !radar.secrets.is_empty() {
                        text = text.color(colors.error);
                    }
                    if ui.selectable_label(state.tab == tab, text).clicked() {
                        state.tab = tab;
                    }
                }
            });
            ui.separator();
            match state.tab {
                Tab::Notes => notes(
                    ui,
                    NoteFilters {
                        hidden: &mut state.hidden,
                        oldest: &mut state.oldest,
                    },
                    radar,
                    t,
                    colors,
                    &mut goto,
                ),
                Tab::Secrets => secrets(ui, radar, t, colors, &mut goto),
            }
        },
    );
    if header.refresh {
        wb.show_radar();
    }
    if let Some((rel, line)) = goto {
        let root = wb.radar.root.clone().unwrap_or_default();
        wb.radar.open = false;
        wb.open_at(root.join(rel), line, 0);
    } else if header.close {
        wb.radar.open = false;
        if let Some((_, cancel)) = wb.radar.job.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        wb.focus_editor = true;
    }
}

/// The filters of the notes.
struct NoteFilters<'a> {
    hidden: &'a mut HashSet<Kind>,
    oldest: &'a mut bool,
}

fn notes(
    ui: &mut Ui,
    f: NoteFilters<'_>,
    radar: &Radar,
    t: &'static Strings,
    colors: &Palette,
    goto: &mut Option<(PathBuf, usize)>,
) {
    if radar.markers.is_empty() {
        ui.label(RichText::new(t.rd_no_notes).color(colors.text_muted));
        return;
    }
    ui.horizontal(|ui| {
        for kind in Kind::ALL {
            let count = radar.markers.iter().filter(|m| m.kind == kind).count();
            if count == 0 {
                continue;
            }
            let on = !f.hidden.contains(&kind);
            let text = RichText::new(format!("{} {count}", kind.word()))
                .monospace()
                .color(if on {
                    kind_color(kind, colors)
                } else {
                    colors.text_muted
                });
            if ui.selectable_label(on, text).clicked() {
                if on {
                    f.hidden.insert(kind);
                } else {
                    f.hidden.remove(&kind);
                }
            }
        }
        ui.separator();
        if ui.selectable_label(!*f.oldest, t.rd_by_file).clicked() {
            *f.oldest = false;
        }
        if ui.selectable_label(*f.oldest, t.rd_oldest).clicked() {
            *f.oldest = true;
        }
    });
    ui.add_space(4.0);
    let mut shown: Vec<&Marker> = radar
        .markers
        .iter()
        .filter(|m| !f.hidden.contains(&m.kind))
        .collect();
    if *f.oldest {
        // The oldest first; the ones not committed at the end.
        shown.sort_by_key(|m| m.time.unwrap_or(i64::MAX));
    }
    let now = now_secs();
    ScrollArea::vertical()
        .id_salt("vyron-radar-notes")
        .auto_shrink([false, false])
        .show_rows(ui, 24.0, shown.len(), |ui, range| {
            let mut last: Option<&Path> =
                range.start.checked_sub(1).map(|i| shown[i].file.as_path());
            for m in &shown[range] {
                if !*f.oldest && last != Some(m.file.as_path()) {
                    last = Some(m.file.as_path());
                    ui.label(
                        RichText::new(m.file.display().to_string())
                            .size(11.5)
                            .strong()
                            .color(colors.text_muted),
                    );
                }
                ui.horizontal(|ui| {
                    ui.set_height(20.0);
                    ui.add_space(8.0);
                    chip(ui, m.kind.word(), kind_color(m.kind, colors), colors);
                    let place = if *f.oldest {
                        format!("{}:{}", m.file.display(), m.line + 1)
                    } else {
                        format!("{}", m.line + 1)
                    };
                    ui.label(
                        RichText::new(place)
                            .monospace()
                            .size(11.5)
                            .color(colors.text_muted),
                    );
                    let text = if m.text.is_empty() {
                        "…"
                    } else {
                        m.text.as_str()
                    };
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let age = match (m.time, &m.author) {
                            (Some(time), Some(author)) => {
                                format!("{author} · {}", crate::git::ago(t, (now - time).max(0)))
                            }
                            _ => t.rd_not_committed.to_owned(),
                        };
                        ui.label(RichText::new(age).size(11.5).color(colors.text_muted));
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            let link = ui
                                .add(
                                    egui::Label::new(RichText::new(text).color(colors.text))
                                        .truncate()
                                        .sense(egui::Sense::click()),
                                )
                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                            if link.clicked() {
                                *goto = Some((m.file.clone(), m.line));
                            }
                        });
                    });
                });
            }
        });
}

/// What a secret is, in the language of the interface.
pub fn secret_name(s: &Secret, t: &Strings) -> String {
    match s.what {
        What::Key => fill(t.rd_key, &[&s.service]),
        What::Token => fill(t.rd_token, &[&s.service]),
        What::Webhook => fill(t.rd_webhook, &[&s.service]),
        What::PrivateKey => t.rd_private_key.to_owned(),
        What::PasswordInUrl => t.rd_password_url.to_owned(),
        What::PasswordInClear => t.rd_password_clear.to_owned(),
        What::Jwt => t.rd_jwt.to_owned(),
    }
}

fn secrets(
    ui: &mut Ui,
    radar: &Radar,
    t: &'static Strings,
    colors: &Palette,
    goto: &mut Option<(PathBuf, usize)>,
) {
    if radar.secrets.is_empty() {
        ui.label(RichText::new(t.rd_no_secrets).color(colors.success));
        return;
    }
    ui.label(
        RichText::new(t.rd_secrets_help)
            .size(12.0)
            .color(colors.text_muted),
    );
    ui.add_space(4.0);
    ScrollArea::vertical()
        .id_salt("vyron-radar-secrets")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for s in &radar.secrets {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(crate::icons::KEY).color(if s.sure {
                        colors.error
                    } else {
                        colors.warning
                    }));
                    ui.label(RichText::new(secret_name(s, t)).strong());
                    if !s.sure {
                        chip(ui, t.rd_maybe, colors.warning, colors);
                    }
                    ui.label(
                        RichText::new(&s.preview)
                            .monospace()
                            .color(colors.text_muted),
                    );
                    let place = format!("{}:{}", s.file.display(), s.line + 1);
                    if ui
                        .link(RichText::new(place).monospace().size(12.0))
                        .clicked()
                    {
                        *goto = Some((s.file.clone(), s.line));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if s.in_git {
                            chip(ui, t.rd_in_git, colors.error, colors)
                                .on_hover_text(t.rd_in_git_help);
                        } else {
                            chip(ui, t.rd_local, colors.text_muted, colors);
                        }
                    });
                });
            }
        });
}
