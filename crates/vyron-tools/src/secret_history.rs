//! Secret History: the keys, tokens and passwords that a commit of the Git
//! history ever added (`vyron-insight`), even those deleted from the code
//! since: still in every clone, they must be revoked. The model writes how
//! to revoke each one with its service; the plan to clean the history is
//! one copy away.

use egui::{Frame, Margin, RichText, ScrollArea, Ui};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_insight::secret_history::{self, Leak, Report};
use vyron_panel::ai_job::AiJob;
use vyron_panel::ai_job::writing;
use vyron_panel::chrome::primary;
use vyron_panel::host::Host;
use vyron_panel::look::{Palette, mix};
use vyron_panel::modal::{self, chip};
use vyron_panel::tool::Tool;

/// What a reading of the history gives.
type Reading = Result<Report, String>;

/// The Secret History window; `true` when the person closed it.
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
            crate::secret_name(&l.secret, t),
            l.secret.file.display(),
            l.secret.line + 1,
            l.short(),
            vyron_panel::ago(t, now() - l.time),
            if l.still_there {
                t.sh_still_there
            } else {
                t.sh_only_history
            },
        ));
    }
    q
}

impl SecretHistoryState {
    /// Opens Secret History and reads the history of the project.
    fn show_secret_history(&mut self, host: &mut dyn Host) {
        let root = host
            .root()
            .and_then(|r| vyron_git::Repo::discover(&r).map(|g| g.root().to_path_buf()));
        let t = host.strings();
        let Some(root) = root else {
            host.say(Level::Info, t.ax_no_repo.to_owned());
            return;
        };
        if Some(&root) != self.root.as_ref() {
            self.data = None;
            self.ai = None;
        }
        self.root = Some(root);
        self.open = true;
        if self.data.is_none() {
            self.read_secret_history(host);
        }
    }

    fn read_secret_history(&mut self, host: &mut dyn Host) {
        if let Some((_, cancel)) = self.job.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        let Some(root) = self.root.clone() else {
            return;
        };
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        let repaint = host.repaint();
        std::thread::Builder::new()
            .name("vyron-secret-history".into())
            .spawn(move || {
                let _ = tx.send(secret_history::scan(&root, &stop));
                if let Some(ctx) = repaint.get() {
                    ctx.request_repaint();
                }
            })
            .ok();
        self.job = Some((rx, cancel));
        self.ai = None;
    }

    /// Takes what the reading found, and what the model answers.
    fn secret_history_poll(&mut self, _host: &mut dyn Host) {
        if let Some((rx, _)) = &self.job
            && let Ok(data) = rx.try_recv()
        {
            self.job = None;
            self.data = Some(data);
        }
        if let Some(job) = &mut self.ai {
            job.poll();
        }
    }

    fn ask_secret_history_ai(&mut self, host: &mut dyn Host) {
        let t = host.strings();
        let Some(Ok(report)) = &self.data else {
            return;
        };
        let q = question(report, t);
        let job = host.ask_ai(t.sh_ai_system, q);
        self.ai = Some(job);
    }
}

impl Tool for SecretHistoryState {
    fn is_open(&self) -> bool {
        self.open
    }

    fn show(&mut self, host: &mut dyn Host) {
        self.show_secret_history(host);
    }

    fn poll(&mut self, host: &mut dyn Host) {
        self.secret_history_poll(host);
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

#[derive(Default)]
struct Asked {
    read: bool,
    ai: bool,
    copy: Option<String>,
    open: Option<(PathBuf, usize)>,
}

/// The Secret History window; `true` when the person closed it.
fn window(
    me: &mut SecretHistoryState,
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
        Some(Ok(r)) => fill(t.sh_summary, &[&r.leaks.len(), &r.commits]),
        _ => String::new(),
    };
    let state = &mut *me;
    let header = modal::show(
        ctx,
        "vyron-secret-history",
        t,
        colors,
        (vyron_panel::icons::KEY, t.sh_title, &subtitle),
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
                    vyron_panel::spinner::spinner(ui);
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
                    .button(format!("{}  {}", vyron_panel::icons::COPY, t.sh_copy_plan))
                    .on_hover_text(t.sh_copy_plan_help)
                    .clicked()
                {
                    asked.copy = Some(secret_history::cleanup(report));
                }
                if primary(
                    ui,
                    !writing(state.ai.as_ref()),
                    format!("{}  {}", vyron_panel::icons::SPARKLE, t.sh_ai),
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
        me.read_secret_history(host);
    }
    if asked.ai {
        me.ask_secret_history_ai(host);
    }
    if let Some(c) = asked.copy {
        ctx.copy_text(c);
        host.say(Level::Info, t.gm_copied.to_owned());
    }
    if let Some((path, line)) = asked.open
        && let Some(root) = me.root.clone()
    {
        me.open = false;
        host.open_file(root.join(path), line, 0);
        return false;
    }
    if header.close {
        me.open = false;
        closed = true;
    }
    closed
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
                    RichText::new(crate::secret_name(&l.secret, t))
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
                            &vyron_panel::ago(t, now() - l.time),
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
