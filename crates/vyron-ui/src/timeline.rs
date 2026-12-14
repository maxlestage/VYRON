//! Code Timeline: every version of a file on one line — the commits of Git
//! that changed it (through its renames) and the saves kept on this
//! computer — with the size of each version above it. A version is compared
//! with the text now or with the one before it, and can be put back into
//! the editor as one step that undo takes back.

use crate::chrome::icon_button;
use crate::git::Stamp;
use crate::icons;
use crate::look::{Palette, mix};
use crate::workbench::Workbench;
use egui::{Align2, Color32, FontId, Frame, Id, Margin, RichText, Sense, Stroke, Ui, pos2, vec2};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_git::{DiffLine, Hunk, Repo};

/// Commits read, at most, for one file.
const COMMITS: usize = 150;

/// Where a version comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// A commit of Git.
    Commit {
        /// Its hash.
        hash: String,
        /// Its author.
        author: String,
        /// The first line of its message.
        summary: String,
        /// When, where the author was: `2026-12-05 19:15 +0100`.
        local_time: String,
    },
    /// A save kept in the local history.
    Saved,
}

/// A version of the file.
#[derive(Debug, Clone)]
pub struct Version {
    /// Where it comes from.
    pub source: Source,
    /// When, in seconds since 1970.
    pub time: i64,
    /// Its text.
    pub text: Arc<String>,
}

/// The versions of a file, the oldest first: the commits that changed it
/// and the saves kept, with their texts. A save that is the same as the
/// version just before it is left out.
pub fn read_versions(path: &Path, repo: Option<&Repo>, history: Option<&Path>) -> Vec<Version> {
    let mut list = Vec::new();
    if let Some(repo) = repo {
        // Git gives the newest first.
        for c in repo.file_log(path, COMMITS).into_iter().rev() {
            let Some(text) = repo.text_at(&c.commit.hash, &c.path) else {
                continue;
            };
            list.push(Version {
                source: Source::Commit {
                    hash: c.commit.hash.clone(),
                    author: c.commit.author.clone(),
                    summary: c.commit.summary.clone(),
                    local_time: c.commit.local_time(),
                },
                time: c.commit.time,
                text: Arc::new(text),
            });
        }
    }
    if let Some(root) = history {
        for v in vyron_filesystem::history::versions(root, path) {
            if let Some(text) = v.text() {
                list.push(Version {
                    source: Source::Saved,
                    time: v.time / 1000,
                    text: Arc::new(text),
                });
            }
        }
    }
    // Commits before saves made at the same second.
    list.sort_by_key(|v| (v.time, matches!(v.source, Source::Saved)));
    let mut kept: Vec<Version> = Vec::with_capacity(list.len());
    for v in list {
        let same = kept.last().is_some_and(|last| last.text == v.text);
        if !(same && v.source == Source::Saved) {
            kept.push(v);
        }
    }
    kept
}

/// The differences shown, worked out once for each choice.
struct Shown {
    key: (usize, bool, Stamp),
    old: Vec<String>,
    new: Vec<String>,
    hunks: Vec<Hunk>,
    lines: Vec<DiffLine>,
}

/// The Code Timeline window.
#[derive(Default)]
pub struct TimelineState {
    /// The file shown; none when the window is closed.
    pub path: Option<PathBuf>,
    loading: Option<Receiver<Vec<Version>>>,
    /// Its versions, the oldest first; the text now comes after them.
    pub versions: Vec<Version>,
    /// The version chosen: an index of `versions`, or its length for now.
    pub selected: usize,
    /// Compares with the version before instead of the text now.
    pub previous: bool,
    shown: Option<Shown>,
    /// The number of lines of each version, counted once.
    version_lines: Vec<usize>,
    /// The number of lines of the text now, and what it was counted on.
    now_lines: Option<(Stamp, usize)>,
    /// A version to put back once its file is open.
    restore: Option<(PathBuf, Arc<String>, String)>,
}

impl TimelineState {
    /// Whether the versions are still being read.
    pub fn loading(&self) -> bool {
        self.loading.is_some()
    }
}

impl Workbench {
    /// Opens the Code Timeline of the file being edited.
    pub(crate) fn show_timeline(&mut self) {
        let Some(path) = self.active_document().and_then(|d| d.path.clone()) else {
            self.say(Level::Info, self.strings().tl_no_file.to_owned());
            return;
        };
        self.show_timeline_of(path);
    }

    /// Opens the Code Timeline of a file: reads its versions on a thread.
    pub fn show_timeline_of(&mut self, path: PathBuf) {
        let repo = self.git.repo.clone();
        let history = self
            .paths
            .as_ref()
            .filter(|_| self.settings.files.local_history)
            .map(|p| p.history.clone());
        let (tx, rx) = std::sync::mpsc::channel();
        let repaint = self.repaint.clone();
        let file = path.clone();
        std::thread::Builder::new()
            .name("vyron-timeline".into())
            .spawn(move || {
                let versions = read_versions(&file, repo.as_ref(), history.as_deref());
                let _ = tx.send(versions);
                if let Some(ctx) = repaint.get() {
                    ctx.request_repaint();
                }
            })
            .ok();
        self.timeline = TimelineState {
            path: Some(path),
            loading: Some(rx),
            ..Default::default()
        };
    }

    /// Takes the versions read; puts back a version once its file is open.
    pub(crate) fn timeline_poll(&mut self) {
        if let Some(rx) = &self.timeline.loading
            && let Ok(versions) = rx.try_recv()
        {
            // The last version that differs from the text now.
            let now = self
                .timeline
                .path
                .as_deref()
                .map(|p| self.text_now(p).0)
                .unwrap_or_default();
            self.timeline.selected = versions
                .iter()
                .rposition(|v| *v.text != now)
                .unwrap_or(versions.len().saturating_sub(1));
            self.timeline.version_lines = versions.iter().map(|v| line_count(&v.text)).collect();
            self.timeline.versions = versions;
            self.timeline.loading = None;
            self.timeline.shown = None;
        }
        if let Some((path, _, _)) = &self.timeline.restore
            && self.docs.iter().any(|d| d.path.as_ref() == Some(path))
            && let Some((path, text, when)) = self.timeline.restore.take()
        {
            self.put_back(&path, &text, &when);
        }
    }

    /// The text now: the open document, else the file.
    fn text_now(&self, path: &Path) -> (String, u64) {
        match self.docs.iter().find(|d| d.path.as_deref() == Some(path)) {
            Some(d) => (d.buffer.text(), d.buffer.version()),
            None => (std::fs::read_to_string(path).unwrap_or_default(), 0),
        }
    }

    /// Puts a version into the document of its file, as one step of undo.
    fn put_back(&mut self, path: &Path, text: &str, when: &str) {
        let Some(i) = self
            .docs
            .iter()
            .position(|d| d.path.as_deref() == Some(path))
        else {
            return;
        };
        self.docs[i].buffer.set_text(text);
        self.activate(i);
        let t = self.strings();
        self.say(Level::Info, fill(t.tl_restored, &[&when]));
    }

    /// Puts the version chosen back, opening its file first if needed.
    fn restore_selected(&mut self) {
        let Some(path) = self.timeline.path.clone() else {
            return;
        };
        let Some(v) = self.timeline.versions.get(self.timeline.selected) else {
            return;
        };
        let when = describe_time(v, self.strings());
        let text = v.text.clone();
        self.timeline.path = None;
        if self.docs.iter().any(|d| d.path.as_ref() == Some(&path)) {
            self.put_back(&path, &text, &when);
        } else {
            self.open_path(path.clone());
            self.timeline.restore = Some((path, text, when));
        }
    }
}

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// When a version was made, in words.
fn describe_time(v: &Version, t: &'static Strings) -> String {
    let ago = crate::git::ago(t, (now_secs() - v.time).max(0));
    match &v.source {
        Source::Commit { local_time, .. } => format!("{local_time} · {ago}"),
        Source::Saved => ago,
    }
}

fn line_count(text: &str) -> usize {
    if text.is_empty() {
        0
    } else {
        text.lines().count().max(1)
    }
}

/// The window of the Code Timeline.
pub fn window(wb: &mut Workbench, ctx: &egui::Context, t: &'static Strings, colors: &Palette) {
    let Some(path) = wb.timeline.path.clone() else {
        return;
    };
    // The text now is read (a copy of the document) only when it changed.
    let stamp = Stamp::of(wb, &path);
    let count = wb.timeline.versions.len();
    // Moving with the arrows.
    if count > 0 {
        let (left, right) = ctx.input(|i| {
            (
                i.key_pressed(egui::Key::ArrowLeft),
                i.key_pressed(egui::Key::ArrowRight),
            )
        });
        if left && wb.timeline.selected > 0 {
            wb.timeline.selected -= 1;
        }
        if right && wb.timeline.selected < count {
            wb.timeline.selected += 1;
        }
    }
    let selected = wb.timeline.selected.min(count);
    let previous = wb.timeline.previous && selected > 0;
    // The two texts compared: (before, after).
    let key = (selected, previous, stamp.clone());
    let compare = wb.timeline.shown.as_ref().is_none_or(|s| s.key != key) && count > 0;
    let recount = wb
        .timeline
        .now_lines
        .as_ref()
        .is_none_or(|(s, _)| *s != stamp);
    let now_text = if compare || recount {
        wb.text_now(&path).0
    } else {
        String::new()
    };
    if recount {
        wb.timeline.now_lines = Some((stamp, line_count(&now_text)));
    }
    let now_lines = wb.timeline.now_lines.as_ref().map_or(0, |(_, n)| *n);
    if compare {
        let text_of = |i: usize| -> String {
            if i >= count {
                now_text.clone()
            } else {
                wb.timeline.versions[i].text.as_str().to_owned()
            }
        };
        let (before, after) = if previous {
            (text_of(selected - 1), text_of(selected))
        } else {
            (text_of(selected), now_text.clone())
        };
        let split = |s: &str| {
            if s.is_empty() {
                Vec::new()
            } else {
                crate::git::split_lines(s)
            }
        };
        let (old, new) = (split(&before), split(&after));
        let hunks = vyron_git::diff_lines(&old, &new);
        let lines = vyron_git::unified(&hunks, old.len(), new.len(), 3);
        wb.timeline.shown = Some(Shown {
            key,
            old,
            new,
            hunks,
            lines,
        });
    }
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut open = true;
    let mut restore = false;
    let mut edit = false;
    let mut pick: Option<usize> = None;
    let mut toggle_previous = false;
    let screen = ctx.content_rect();
    let size = vec2(
        900.0_f32.min(screen.width() - 40.0),
        620.0_f32.min(screen.height() - 80.0),
    );
    egui::Area::new(Id::unique("vyron-timeline-veil"))
        .order(egui::Order::Middle)
        .fixed_pos(pos2(0.0, 0.0))
        .interactable(false)
        .show(ctx, |ui| {
            ui.painter()
                .rect_filled(screen, 0.0, Color32::from_black_alpha(70));
        });
    egui::Area::new(Id::unique("vyron-timeline"))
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
                    ui.set_height(size.y);
                    // The keyboard stays here: the arrows choose a version,
                    // and the editor behind does not move.
                    let keys = ui.scope_id().with("vyron-timeline-keys");
                    let r = ui.interact(ui.max_rect(), keys, Sense::focusable_noninteractive());
                    r.request_focus();
                    ui.memory_mut(|m| {
                        m.set_focus_lock_filter(
                            keys,
                            egui::EventFilter {
                                tab: false,
                                horizontal_arrows: true,
                                vertical_arrows: true,
                                escape: true,
                            },
                        )
                    });
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(icons::HISTORY)
                                .size(16.0)
                                .color(colors.accent),
                        );
                        ui.label(
                            RichText::new(fill(t.tl_title, &[&name]))
                                .size(15.0)
                                .strong(),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if icon_button(ui, icons::CLOSE, t.close, 24.0, false, colors).clicked()
                            {
                                open = false;
                            }
                            ui.label(RichText::new(t.tl_help).size(11.5).color(colors.text_muted));
                        });
                    });
                    ui.add_space(6.0);
                    if wb.timeline.loading() {
                        ui.horizontal(|ui| {
                            crate::spinner::spinner(ui);
                            ui.label(RichText::new(t.tl_loading).color(colors.text_muted));
                        });
                        return;
                    }
                    if count == 0 {
                        ui.add_space(24.0);
                        ui.vertical_centered(|ui| {
                            ui.label(RichText::new(t.tl_empty).color(colors.text_muted));
                        });
                        return;
                    }
                    pick = strip(
                        ui,
                        &wb.timeline.versions,
                        &wb.timeline.version_lines,
                        now_lines,
                        selected,
                        t,
                        colors,
                    );
                    ui.add_space(8.0);
                    // What the version chosen is.
                    let (kind, title, detail) = match wb.timeline.versions.get(selected) {
                        Some(v) => match &v.source {
                            Source::Commit {
                                hash,
                                author,
                                summary,
                                ..
                            } => (
                                t.tl_commit,
                                summary.clone(),
                                format!(
                                    "{} · {author} · {}",
                                    &hash[..hash.len().min(8)],
                                    describe_time(v, t)
                                ),
                            ),
                            Source::Saved => (t.tl_saved, String::new(), describe_time(v, t)),
                        },
                        None => (t.tl_now, String::new(), String::new()),
                    };
                    ui.horizontal(|ui| {
                        Frame::new()
                            .fill(mix(colors.surface, colors.accent, 0.18))
                            .corner_radius(6)
                            .inner_margin(Margin::symmetric(7, 2))
                            .show(ui, |ui| {
                                ui.label(RichText::new(kind).size(11.5).color(colors.accent));
                            });
                        if !title.is_empty() {
                            ui.label(RichText::new(title).strong());
                        }
                        ui.label(RichText::new(detail).size(12.0).color(colors.text_muted));
                    });
                    ui.add_space(4.0);
                    let shown = wb.timeline.shown.as_ref();
                    let added: usize =
                        shown.map_or(0, |s| s.hunks.iter().map(|h| h.new.len()).sum());
                    let removed: usize =
                        shown.map_or(0, |s| s.hunks.iter().map(|h| h.old.len()).sum());
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("+{added}"))
                                .color(colors.success)
                                .strong(),
                        );
                        ui.label(
                            RichText::new(format!("−{removed}"))
                                .color(colors.error)
                                .strong(),
                        );
                        if selected > 0 && selected <= count {
                            let mut prev = previous;
                            if ui.selectable_label(!prev, t.tl_compare_now).clicked() && prev {
                                toggle_previous = true;
                                prev = false;
                            }
                            if ui.selectable_label(prev, t.tl_compare_previous).clicked() && !prev {
                                toggle_previous = true;
                            }
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button(t.diff_open_file).clicked() {
                                edit = true;
                            }
                            if selected < count
                                && ui
                                    .button(RichText::new(t.tl_restore).color(colors.accent))
                                    .clicked()
                            {
                                restore = true;
                            }
                        });
                    });
                    ui.separator();
                    match shown {
                        Some(s) if !s.hunks.is_empty() => crate::git::diff_rows(
                            ui,
                            "vyron-timeline-lines",
                            &s.old,
                            &s.new,
                            &s.lines,
                            t,
                            colors,
                        ),
                        _ => {
                            ui.add_space(20.0);
                            ui.vertical_centered(|ui| {
                                ui.label(RichText::new(t.tl_same).color(colors.text_muted));
                            });
                        }
                    }
                });
        });
    if let Some(i) = pick {
        wb.timeline.selected = i;
    }
    if toggle_previous {
        wb.timeline.previous = !wb.timeline.previous;
    }
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        open = false;
    }
    if restore {
        wb.restore_selected();
    } else if edit {
        wb.timeline.path = None;
        wb.open_path(path);
    } else if !open {
        wb.timeline.path = None;
    }
    if wb.timeline.path.is_none() {
        wb.focus_editor = true;
    }
}

/// The line of versions: a bar for the size of each, a point for each (a
/// full one for a commit, a ring for a save), and now at the end. Returns
/// the version clicked.
fn strip(
    ui: &mut Ui,
    versions: &[Version],
    version_lines: &[usize],
    now_lines: usize,
    selected: usize,
    t: &'static Strings,
    colors: &Palette,
) -> Option<usize> {
    let n = versions.len() + 1;
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, 96.0), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 10.0, mix(colors.surface, colors.background, 0.5));
    let pad = 26.0;
    let x_of = |i: usize| {
        if n == 1 {
            rect.center().x
        } else {
            rect.left() + pad + (rect.width() - 2.0 * pad) * i as f32 / (n - 1) as f32
        }
    };
    let base = rect.bottom() - 30.0;
    let lines: Vec<usize> = version_lines
        .iter()
        .copied()
        .chain(std::iter::once(now_lines))
        .collect();
    let most = lines.iter().copied().max().unwrap_or(1).max(1) as f32;
    let bar_w = ((rect.width() - 2.0 * pad) / n as f32 * 0.5).clamp(2.0, 14.0);
    painter.line_segment(
        [
            pos2(rect.left() + pad, base),
            pos2(rect.right() - pad, base),
        ],
        Stroke::new(1.5, mix(colors.border, colors.text_muted, 0.3)),
    );
    let mut clicked = None;
    for (i, count) in lines.iter().enumerate() {
        let x = x_of(i);
        let h = 44.0 * (*count as f32 / most);
        let chosen = i == selected;
        let bar_color = if chosen {
            mix(colors.surface, colors.accent, 0.7)
        } else {
            mix(colors.surface, colors.accent, 0.25)
        };
        painter.rect_filled(
            egui::Rect::from_min_max(
                pos2(x - bar_w / 2.0, base - 8.0 - h),
                pos2(x + bar_w / 2.0, base - 8.0),
            ),
            2.0,
            bar_color,
        );
        let hit = egui::Rect::from_center_size(pos2(x, base - 26.0), vec2(bar_w.max(14.0), 64.0));
        let response = ui
            .interact(
                hit,
                ui.scope_id().with(("vyron-timeline-point", i)),
                Sense::click(),
            )
            .on_hover_ui(|ui| {
                let label = match versions.get(i) {
                    Some(v) => match &v.source {
                        Source::Commit { summary, .. } => {
                            format!("{} · {}\n{}", t.tl_commit, describe_time(v, t), summary)
                        }
                        Source::Saved => format!("{} · {}", t.tl_saved, describe_time(v, t)),
                    },
                    None => t.tl_now.to_owned(),
                };
                ui.label(label);
                ui.label(
                    RichText::new(fill(t.tl_lines, &[count]))
                        .size(11.5)
                        .color(colors.text_muted),
                );
            });
        if response.clicked() {
            clicked = Some(i);
        }
        let center = pos2(x, base);
        let radius = if chosen { 7.0 } else { 5.0 };
        if chosen {
            painter.circle_filled(
                center,
                radius + 5.0,
                mix(colors.surface, colors.accent, 0.25),
            );
        }
        match versions.get(i).map(|v| &v.source) {
            Some(Source::Commit { .. }) => {
                painter.circle_filled(center, radius, colors.accent);
            }
            Some(Source::Saved) => {
                painter.circle_filled(center, radius - 1.0, colors.surface);
                painter.circle_stroke(center, radius - 1.0, Stroke::new(2.0, colors.text_muted));
            }
            None => {
                painter.circle_filled(center, radius, colors.success);
            }
        }
    }
    // The dates at the two ends, and the version chosen.
    let font = FontId::proportional(11.0);
    let label_of = |i: usize| match versions.get(i) {
        Some(v) => crate::git::ago(t, (now_secs() - v.time).max(0)),
        None => t.tl_now.to_owned(),
    };
    let y = base + 16.0;
    // The ends stay inside the line: the first from its left, the last
    // up to its right.
    painter.text(
        pos2(rect.left() + 10.0, y),
        Align2::LEFT_CENTER,
        label_of(0),
        font.clone(),
        colors.text_muted,
    );
    if n > 1 {
        painter.text(
            pos2(rect.right() - 10.0, y),
            Align2::RIGHT_CENTER,
            label_of(n - 1),
            font.clone(),
            colors.text_muted,
        );
    }
    if selected != 0 && selected != n - 1 {
        painter.text(
            pos2(x_of(selected), y),
            Align2::CENTER_CENTER,
            label_of(selected),
            font,
            colors.accent,
        );
    }
    clicked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_come_between_commits_and_repeats_are_left_out() {
        let root = std::env::temp_dir().join(format!("vyron-timeline-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let file = Path::new("/somewhere/notes.txt");
        let h = vyron_filesystem::history::record_at;
        h(&root, file, "a", 1_000_000).unwrap();
        h(&root, file, "b", 2_000_000).unwrap();
        h(&root, file, "a", 3_000_000).unwrap();
        let list = read_versions(file, None, Some(&root));
        let texts: Vec<&str> = list.iter().map(|v| v.text.as_str()).collect();
        assert_eq!(texts, ["a", "b", "a"]);
        assert_eq!(list[1].time, 2000);
        assert!(list.iter().all(|v| v.source == Source::Saved));
        assert!(read_versions(Path::new("/elsewhere"), None, Some(&root)).is_empty());
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(line_count(""), 0);
        assert_eq!(line_count("x"), 1);
        assert_eq!(line_count("x\ny\n"), 2);
    }
}
