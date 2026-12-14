//! Secret History: the keys, tokens and passwords that a commit of the Git
//! history ever added (`vyron-insight`), even those deleted from the code
//! since: still in every clone, they must be revoked. The model writes how
//! to revoke each one with its service; the plan to clean the history is
//! one copy away.

use crate::ai_job::AiJob;
use crate::ai_tools::{answer, primary, writing};
use crate::look::{Palette, mix};
use crate::modal::{self, chip};
use crate::workbench::Workbench;
use egui::{Frame, Margin, RichText, ScrollArea, Ui};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_insight::secret_history::{self, Leak, Report};

/// What a reading of the history gives.
type Reading = Result<Report, String>;

/// The Secret History window.
#[derive(Default)]
pub struct SecretHistoryState {
    /// Whether it is open.
    pub open: bool,
    /// The repository read.
    pub root: Option<PathBuf>,
    /// What the history holds, or why it could not be read.
    pub data: Option<Result<Report, String>>,
    /// Whether only the secrets deleted from the code are shown.
    pub only_history: bool,
    /// What the model answers.
    pub ai: Option<AiJob>,
    job: Option<(Receiver<Reading>, Arc<AtomicBool>)>,
}

impl SecretHistoryState {
    /// Whether the history is being read.
    pub fn reading(&self) -> bool {
        self.job.is_some()
    }
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// The question asked to the model: what each secret is, where and since
/// when, never its value.
pub fn question(report: &Report, t: &Strings) -> String {
    let mut q = String::new();
    for l in &report.leaks {
        q.push_str(&format!(
            "- {} — {}:{} — commit {} ({}) — {}\n",
            crate::radar::secret_name(&l.secret, t),
            l.secret.file.display(),
            l.secret.line + 1,
            l.short(),
            crate::git::ago(t, now() - l.time),
            if l.still_there {
                t.sh_still_there
            } else {
                t.sh_only_history
            },
        ));
    }
    q
}

impl Workbench {
    /// Opens Secret History and reads the history of the project.
    pub(crate) fn show_secret_history(&mut self) {
        let root = self
            .tree
            .as_ref()
            .map(|t| t.root().to_path_buf())
            .and_then(|r| vyron_git::Repo::discover(&r).map(|g| g.root().to_path_buf()));
        let t = self.strings();
        let Some(root) = root else {
            self.say(Level::Info, t.ax_no_repo.to_owned());
            return;
        };
        if Some(&root) != self.secret_history.root.as_ref() {
            self.secret_history.data = None;
            self.secret_history.ai = None;
        }
        self.secret_history.root = Some(root);
        self.secret_history.open = true;
        if self.secret_history.data.is_none() {
            self.read_secret_history();
        }
    }

    fn read_secret_history(&mut self) {
        if let Some((_, cancel)) = self.secret_history.job.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        let Some(root) = self.secret_history.root.clone() else {
            return;
        };
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        let repaint = self.repaint.clone();
        std::thread::Builder::new()
            .name("vyron-secret-history".into())
            .spawn(move || {
                let _ = tx.send(secret_history::scan(&root, &stop));
                if let Some(ctx) = repaint.get() {
                    ctx.request_repaint();
                }
            })
            .ok();
        self.secret_history.job = Some((rx, cancel));
        self.secret_history.ai = None;
    }

    /// Takes what the reading found, and what the model answers.
    pub(crate) fn secret_history_poll(&mut self) {
        if let Some((rx, _)) = &self.secret_history.job
            && let Ok(data) = rx.try_recv()
        {
            self.secret_history.job = None;
            self.secret_history.data = Some(data);
        }
        if let Some(job) = &mut self.secret_history.ai {
            job.poll();
        }
    }

    fn ask_secret_history_ai(&mut self) {
        let t = self.strings();
        let Some(Ok(report)) = &self.secret_history.data else {
            return;
        };
        let q = question(report, t);
        let job = self.ask_ai(t.sh_ai_system, q);
        self.secret_history.ai = Some(job);
    }
}

#[derive(Default)]
struct Asked {
    read: bool,
    ai: bool,
    copy: Option<String>,
    open: Option<(PathBuf, usize)>,
}

/// The Secret History window.
pub fn window(wb: &mut Workbench, ctx: &egui::Context, t: &'static Strings, colors: &Palette) {
    if !wb.secret_history.open {
        return;
    }
    let mut asked = Asked::default();
    let subtitle = match &wb.secret_history.data {
        Some(Ok(r)) => fill(t.sh_summary, &[&r.leaks.len(), &r.commits]),
        _ => String::new(),
    };
    let state = &mut wb.secret_history;
    let header = modal::show(
        ctx,
        "vyron-secret-history",
        t,
        colors,
        (crate::icons::KEY, t.sh_title, &subtitle),
        (1040.0, 780.0),
        Some(t.sh_read),
        |ui| {
            ui.label(
                RichText::new(t.sh_intro)
                    .size(12.0)
                    .color(colors.text_muted),
            );
            ui.add_space(6.0);
            if state.reading() {
                ui.horizontal(|ui| {
                    crate::spinner::spinner(ui);
                    ui.label(RichText::new(t.sh_reading).color(colors.text_muted));
                });
                return;
            }
            let report = match &state.data {
                None => return,
                Some(Err(e)) => {
                    ui.label(RichText::new(fill(t.sh_failed, &[e])).color(colors.error));
                    return;
                }
                Some(Ok(r)) => r,
            };
            if report.leaks.is_empty() {
                ui.label(
                    RichText::new(fill(t.sh_clean, &[&report.commits]))
                        .color(colors.success)
                        .strong(),
                );
                return;
            }
            tiles(ui, report, t, colors);
            if report.truncated {
                ui.label(
                    RichText::new(fill(t.sh_truncated, &[&secret_history::MOST_COMMITS]))
                        .size(11.0)
                        .color(colors.warning),
                );
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.checkbox(&mut state.only_history, t.sh_only_history_filter);
                ui.add_space(12.0);
                if ui
                    .button(format!("{}  {}", crate::icons::COPY, t.sh_copy_plan))
                    .on_hover_text(t.sh_copy_plan_help)
                    .clicked()
                {
                    asked.copy = Some(secret_history::cleanup(report));
                }
                if primary(
                    ui,
                    !writing(state.ai.as_ref()),
                    format!("{}  {}", crate::icons::SPARKLE, t.sh_ai),
                    colors,
                ) {
                    asked.ai = true;
                }
            });
            ui.add_space(6.0);
            ScrollArea::vertical()
                .id_salt("vyron-secret-history")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if let Some(job) = &state.ai {
                        answer(ui, job, t, colors);
                        ui.add_space(8.0);
                    }
                    for l in report
                        .leaks
                        .iter()
                        .filter(|l| !state.only_history || !l.still_there)
                    {
                        if let Some(place) = row(ui, l, t, colors) {
                            asked.open = Some(place);
                        }
                    }
                });
        },
    );
    if asked.read || header.refresh {
        wb.read_secret_history();
    }
    if asked.ai {
        wb.ask_secret_history_ai();
    }
    if let Some(c) = asked.copy {
        ctx.copy_text(c);
        wb.say(Level::Info, t.gm_copied.to_owned());
    }
    if let Some((path, line)) = asked.open
        && let Some(root) = wb.secret_history.root.clone()
    {
        wb.secret_history.open = false;
        wb.open_at(root.join(path), line, 0);
        return;
    }
    if header.close {
        wb.secret_history.open = false;
        wb.focus_editor = true;
    }
}

fn tiles(ui: &mut Ui, r: &Report, t: &Strings, colors: &Palette) {
    ui.horizontal(|ui| {
        for (value, label, colour) in [
            (r.leaks.len(), t.sh_tile_found, colors.text),
            (r.only_in_history(), t.sh_tile_history, colors.error),
            (r.sure(), t.sh_tile_sure, colors.warning),
            (r.commits, t.sh_tile_commits, colors.text_muted),
        ] {
            Frame::new()
                .fill(mix(colors.surface, colour, 0.08))
                .corner_radius(8)
                .inner_margin(Margin::symmetric(14, 8))
                .show(ui, |ui| {
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(value.to_string())
                                .size(22.0)
                                .strong()
                                .color(colour),
                        );
                        ui.label(RichText::new(label).size(11.0).color(colors.text_muted));
                    });
                });
        }
    });
}

/// A secret; the place to open when the row is clicked (only if the
/// secret is still in the file).
fn row(ui: &mut Ui, l: &Leak, t: &Strings, colors: &Palette) -> Option<(PathBuf, usize)> {
    let colour = if l.still_there {
        colors.warning
    } else {
        colors.error
    };
    let response = Frame::new()
        .fill(mix(colors.surface, colour, 0.05))
        .corner_radius(6)
        .inner_margin(Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                chip(
                    ui,
                    if l.still_there {
                        t.sh_still_there
                    } else {
                        t.sh_only_history
                    },
                    colour,
                    colors,
                );
                ui.label(
                    RichText::new(crate::radar::secret_name(&l.secret, t))
                        .strong()
                        .color(colors.text),
                );
                ui.label(
                    RichText::new(&l.secret.preview)
                        .monospace()
                        .color(colors.text_muted),
                );
                if !l.secret.sure {
                    chip(ui, t.sh_maybe, colors.text_muted, colors);
                }
            });
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("{}:{}", l.secret.file.display(), l.secret.line + 1))
                        .monospace()
                        .size(12.0)
                        .color(colors.accent),
                );
                ui.label(
                    RichText::new(fill(
                        t.sh_commit,
                        &[
                            &l.short(),
                            &l.author,
                            &crate::git::ago(t, now() - l.time),
                            &l.summary,
                        ],
                    ))
                    .size(12.0)
                    .color(colors.text_muted),
                );
                if l.again > 0 {
                    ui.label(
                        RichText::new(fill(t.sh_again, &[&l.again]))
                            .size(11.0)
                            .color(colors.text_muted),
                    );
                }
            });
        })
        .response;
    if !l.still_there {
        return None;
    }
    let response = response
        .interact(egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    response
        .clicked()
        .then(|| (l.secret.file.clone(), l.secret.line))
}
