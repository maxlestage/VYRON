//! Code Timeline: every version of a file on one line — the commits of Git
//! that changed it (through its renames) and the saves kept on this
//! computer — with the size of each version above it. A version is compared
//! with the text now or with the one before it, and can be put back into
//! the editor as one step that undo takes back.

use egui::{
    Align2, FontId, Frame, Id, Margin, RichText, Role, Sense, Stroke, Ui, WidgetInfo, pos2, vec2,
};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_filesystem::history::{Origin, versions, versions_since};
use vyron_filesystem::projects::Project;
use vyron_git::{DiffLine, Hunk, Repo};
use vyron_panel::chrome::icon_button;
use vyron_panel::diff_view::Stamp;
use vyron_panel::host::Host;
use vyron_panel::icons;
use vyron_panel::look::{Palette, mix};
use vyron_panel::modal;
use vyron_panel::task::{self, Task};
use vyron_panel::tool::Tool;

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
    /// The local history kept it: a save, or what another than the person
    /// wrote.
    Kept(Origin),
}

impl Source {
    /// What it is, for the person.
    fn said(&self, t: &Strings) -> &'static str {
        match self {
            Source::Commit { .. } => t.tl_commit,
            Source::Kept(Origin::Saved) => t.tl_saved,
            Source::Kept(Origin::Agent) => t.tl_agent,
            Source::Kept(Origin::Tool) => t.tl_tool,
            Source::Kept(Origin::Before) => t.tl_before,
        }
    }
}

/// A version of the file.
#[derive(Debug, Clone, PartialEq)]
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
/// version just before it is left out. `project` is the project, and its
/// folder: the saves made where it was before are its own too.
pub fn read_versions(
    path: &Path,
    repo: Option<&Repo>,
    history: Option<&Path>,
    project: Option<(&Path, &Project)>,
) -> Vec<Version> {
    let mut list = Vec::new();
    if let Some(repo) = repo {
        // Git gives the newest first.
        for c in repo.file_log(path, COMMITS).into_iter().rev() {
            let Some(bytes) = repo.bytes_at(&c.commit.hash, &c.path) else {
                continue;
            };
            let text = vyron_filesystem::text::text_of(&bytes);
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
        let saves = match project {
            Some((folder, project)) => versions_since(root, path, folder, project),
            None => versions(root, path),
        };
        for v in saves {
            if let Some(text) = v.text() {
                list.push(Version {
                    source: Source::Kept(v.origin),
                    time: v.time / 1000,
                    text: Arc::new(text),
                });
            }
        }
    }
    let is_kept = |v: &Version| matches!(v.source, Source::Kept(_));
    // Commits before saves made at the same second.
    list.sort_by_key(|v| (v.time, is_kept(v)));
    let mut kept: Vec<Version> = Vec::with_capacity(list.len());
    for v in list {
        let same = kept.last().is_some_and(|last| last.text == v.text);
        if !(same && is_kept(&v)) {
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
    loading: Option<Task<Vec<Version>>>,
    /// The file was written since they were read.
    stale: bool,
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
        self.loading.is_some() || self.stale
    }

    /// The file shown was written, or may have been: its versions are read
    /// again, and the one chosen stays.
    pub fn follow(&mut self) {
        self.stale = self.path.is_some();
    }
}

impl TimelineState {
    /// Opens the Code Timeline of the file being edited.
    fn show_timeline(&mut self, host: &mut dyn Host) {
        let Some(path) = host.active_path() else {
            host.say(Level::Info, host.strings().tl_no_file.to_owned());
            return;
        };
        self.show_timeline_of(host, path);
    }

    /// Opens the Code Timeline of a file: reads its versions on a thread.
    pub fn show_timeline_of(&mut self, host: &mut dyn Host, path: PathBuf) {
        *self = TimelineState {
            loading: Some(reading(host, &path)),
            path: Some(path),
            ..Default::default()
        };
    }

    /// Takes the versions read; puts back a version once its file is open.
    fn timeline_poll(&mut self, host: &mut dyn Host) {
        if let Some(versions) = task::take(&mut self.loading, host, |t| t.tl_title) {
            self.loading = None;
            self.selected = self.still_chosen(&versions).unwrap_or_else(|| {
                // The last version that differs from the text now.
                let now = self.path.as_deref().map(|p| text_now(host, p));
                let now = now.unwrap_or_default();
                let other = versions.iter().rposition(|v| *v.text != now);
                other.unwrap_or(versions.len().saturating_sub(1))
            });
            self.version_lines = versions.iter().map(|v| line_count(&v.text)).collect();
            self.versions = versions;
            self.shown = None;
        }
        // One reading at a time: the one under way may have begun before.
        if self.stale && self.loading.is_none() {
            self.stale = false;
            self.loading = self.path.as_deref().map(|path| reading(host, path));
        }
        if let Some((path, _, _)) = &self.restore
            && host.document_version(path).is_some()
            && let Some((path, text, when)) = self.restore.take()
        {
            self.put_back(host, &path, &text, &when);
        }
    }

    /// Where the version chosen is among those read again.
    fn still_chosen(&self, versions: &[Version]) -> Option<usize> {
        if self.versions.is_empty() {
            return None;
        }
        let Some(chosen) = self.versions.get(self.selected) else {
            return Some(versions.len());
        };
        versions.iter().rposition(|v| v == chosen)
    }

    /// Puts a version into the document of its file, as one step of undo.
    fn put_back(&mut self, host: &mut dyn Host, path: &Path, text: &str, when: &str) {
        if !host.replace_document_text(path, text) {
            return;
        }
        let t = host.strings();
        host.say(Level::Info, fill(t.tl_restored, &[&when]));
    }

    /// Puts the version chosen back, opening its file first if needed.
    fn restore_selected(&mut self, host: &mut dyn Host) {
        let Some(path) = self.path.clone() else {
            return;
        };
        let Some(v) = self.versions.get(self.selected) else {
            return;
        };
        let when = describe_time(v, host.strings());
        let text = v.text.clone();
        self.path = None;
        if host.document_version(&path).is_some() {
            self.put_back(host, &path, &text, &when);
        } else {
            host.open_path(path.clone());
            self.restore = Some((path, text, when));
        }
    }
}

/// Reads the versions of a file on a thread.
fn reading(host: &mut dyn Host, path: &Path) -> Task<Vec<Version>> {
    let repo = host.git_repo();
    let history = host.history_dir();
    let file = path.to_path_buf();
    let project = host.root().map(|root| (host.project_now(&root), root));
    Task::spawn("vyron-timeline", &host.repaint(), move |_| {
        let project = project.and_then(|(known, root)| Some((known.wait()?, root)));
        let project = project.as_ref();
        let place = project.map(|(project, root)| (root.as_path(), &**project));
        read_versions(&file, repo.as_ref(), history.as_deref(), place)
    })
}

impl Tool for TimelineState {
    fn is_open(&self) -> bool {
        self.path.is_some()
    }

    fn show(&mut self, host: &mut dyn Host) {
        self.show_timeline(host);
    }

    fn leave(&mut self, _host: &mut dyn Host, _left: &std::path::Path) {
        // A file is shown, wherever it is.
    }

    fn poll(&mut self, host: &mut dyn Host) {
        self.timeline_poll(host);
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

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// A version in one line: what it is, when, and what its commit says.
fn named(v: &Version, t: &'static Strings) -> String {
    let what = format!("{} · {}", v.source.said(t), describe_time(v, t));
    match &v.source {
        Source::Commit { summary, .. } => format!("{what}\n{summary}"),
        Source::Kept(_) => what,
    }
}

/// When a version was made, in words.
fn describe_time(v: &Version, t: &'static Strings) -> String {
    let ago = vyron_panel::ago(t, (now_secs() - v.time).max(0));
    match &v.source {
        Source::Commit { local_time, .. } => format!("{local_time} · {ago}"),
        Source::Kept(_) => ago,
    }
}

/// The text now: the open document, else the file.
fn text_now(host: &dyn Host, path: &Path) -> String {
    host.document_text_of(path)
        .unwrap_or_else(|| std::fs::read_to_string(path).unwrap_or_default())
}

fn line_count(text: &str) -> usize {
    if text.is_empty() {
        0
    } else {
        text.lines().count().max(1)
    }
}

/// The window of the Code Timeline.
fn window(
    me: &mut TimelineState,
    host: &mut dyn Host,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) -> bool {
    let mut closed = false;
    let Some(path) = me.path.clone() else {
        return false;
    };
    // The text now is read (a copy of the document) only when it changed.
    let stamp = Stamp::of(host, &path);
    let count = me.versions.len();
    let window = Id::unique("vyron-timeline");
    // Moving with the arrows, unless they are for a window in front.
    if count > 0 && modal::is_front(ctx, window) {
        let (left, right) = ctx.input(|i| {
            (
                i.key_pressed(egui::Key::ArrowLeft),
                i.key_pressed(egui::Key::ArrowRight),
            )
        });
        if left && me.selected > 0 {
            me.selected -= 1;
        }
        if right && me.selected < count {
            me.selected += 1;
        }
    }
    let selected = me.selected.min(count);
    let previous = me.previous && selected > 0;
    // The two texts compared: (before, after).
    let key = (selected, previous, stamp.clone());
    let compare = me.shown.as_ref().is_none_or(|s| s.key != key) && count > 0;
    let recount = me.now_lines.as_ref().is_none_or(|(s, _)| *s != stamp);
    let now_text = if compare || recount {
        text_now(host, &path)
    } else {
        String::new()
    };
    if recount {
        me.now_lines = Some((stamp, line_count(&now_text)));
    }
    let now_lines = me.now_lines.as_ref().map_or(0, |(_, n)| *n);
    if compare {
        let text_of = |i: usize| -> String {
            if i >= count {
                now_text.clone()
            } else {
                me.versions[i].text.as_str().to_owned()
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
                vyron_panel::diff_view::split_lines(s)
            }
        };
        let (old, new) = (split(&before), split(&after));
        let hunks = vyron_git::diff_lines(&old, &new);
        let lines = vyron_git::unified(&hunks, old.len(), new.len(), 3);
        me.shown = Some(Shown {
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
                    ui.set_height(size.y);
                    // The keyboard stays here: the arrows choose a version,
                    // and the editor behind does not move. A window opened
                    // over this one has the keyboard instead. Tab goes to
                    // the buttons, where the arrows still choose.
                    let keys = ui.scope_id().with("vyron-timeline-keys");
                    let r = ui.interact(ui.max_rect(), keys, Sense::focusable_noninteractive());
                    let chosen = me.versions.get(selected);
                    let chosen = chosen.map_or_else(|| t.tl_now.to_owned(), |v| named(v, t));
                    r.widget_info(|| WidgetInfo::labeled(Role::Slider, true, &chosen));
                    if modal::may_take_keyboard(ctx, window) && !modal::has_keyboard(ctx, window) {
                        r.request_focus();
                    }
                    if let Some(on) = ui.memory(|m| m.focused())
                        && modal::has_keyboard(ctx, window)
                    {
                        let filter = egui::EventFilter {
                            tab: false,
                            horizontal_arrows: true,
                            vertical_arrows: true,
                            escape: true,
                        };
                        ui.memory_mut(|m| m.set_focus_lock_filter(on, filter));
                    }
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(icons::HISTORY)
                                .size(16.0)
                                .color(colors.accent),
                        );
                        let title = RichText::new(fill(t.tl_title, &[&name]));
                        modal::is_title(&ui.label(title.size(15.0).strong()));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if icon_button(ui, icons::CLOSE, t.close, 24.0, false, colors).clicked()
                            {
                                open = false;
                            }
                            ui.label(RichText::new(t.tl_help).size(11.5).color(colors.text_muted));
                        });
                    });
                    ui.add_space(6.0);
                    // Read again, those it had stay in the meantime.
                    if me.loading() && count == 0 {
                        ui.horizontal(|ui| {
                            vyron_panel::spinner::spinner(ui);
                            ui.label(RichText::new(t.tl_loading).color(colors.text_muted));
                        });
                        return;
                    }
                    if count == 0 {
                        ui.add_space(24.0);
                        ui.vertical_centered(|ui| {
                            let why = host.git_waits().unwrap_or_else(|| t.tl_empty.to_owned());
                            ui.label(RichText::new(why).color(colors.text_muted));
                        });
                        return;
                    }
                    pick = strip(
                        ui,
                        &me.versions,
                        &me.version_lines,
                        now_lines,
                        selected,
                        t,
                        colors,
                    );
                    ui.add_space(8.0);
                    // What the version chosen is.
                    let (kind, title, detail) = match me.versions.get(selected) {
                        Some(v) => match &v.source {
                            Source::Commit {
                                hash,
                                author,
                                summary,
                                ..
                            } => (
                                v.source.said(t),
                                summary.clone(),
                                format!(
                                    "{} · {author} · {}",
                                    &hash[..hash.len().min(8)],
                                    describe_time(v, t)
                                ),
                            ),
                            Source::Kept(_) => {
                                (v.source.said(t), String::new(), describe_time(v, t))
                            }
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
                    let shown = me.shown.as_ref();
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
                        Some(s) if !s.hunks.is_empty() => vyron_panel::diff_view::numbered(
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
        me.selected = i;
    }
    if toggle_previous {
        me.previous = !me.previous;
    }
    if escape {
        open = false;
    }
    if restore {
        me.restore_selected(host);
    } else if edit {
        me.path = None;
        host.open_path(path);
    } else if !open {
        me.path = None;
    }
    if me.path.is_none() {
        closed = true;
    }
    closed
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
        let label = versions
            .get(i)
            .map_or_else(|| t.tl_now.to_owned(), |v| named(v, t));
        // Not one more stop for Tab: the arrows go from one to the next.
        let response = ui.interact(
            hit,
            ui.scope_id().with(("vyron-timeline-point", i)),
            Sense::CLICK,
        );
        response.widget_info(|| WidgetInfo::selected(Role::Button, true, chosen, &label));
        let response = response.on_hover_ui(|ui| {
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
            Some(Source::Kept(_)) => {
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
        Some(v) => vyron_panel::ago(t, (now_secs() - v.time).max(0)),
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
    use crate::stage::{Folder, Stage};
    use vyron_panel::fake::Fake;

    #[test]
    fn saves_come_between_commits_and_repeats_are_left_out() {
        let root = std::env::temp_dir().join(format!("vyron-timeline-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let file = Path::new("/somewhere/notes.txt");
        let h = vyron_filesystem::history::record_at;
        h(&root, file, "a", 1_000_000).unwrap();
        h(&root, file, "b", 2_000_000).unwrap();
        h(&root, file, "a", 3_000_000).unwrap();
        let list = read_versions(file, None, Some(&root), None);
        let texts: Vec<&str> = list.iter().map(|v| v.text.as_str()).collect();
        assert_eq!(texts, ["a", "b", "a"]);
        assert_eq!(list[1].time, 2000);
        assert!(list.iter().all(|v| v.source == Source::Kept(Origin::Saved)));
        assert!(read_versions(Path::new("/elsewhere"), None, Some(&root), None).is_empty());
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(line_count(""), 0);
        assert_eq!(line_count("x"), 1);
        assert_eq!(line_count("x\ny\n"), 2);
    }

    /// Runs git in a repository of the test, that day; its answer.
    fn git(folder: &Folder, day: &str, args: &[&str]) -> String {
        let out = std::process::Command::new("git")
            .current_dir(&folder.0)
            .args(["-c", "user.name=Nora Petit"])
            .args(["-c", "user.email=nora@example.com"])
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .env("GIT_AUTHOR_DATE", format!("{day}T19:15:00 +0100"))
            .env("GIT_COMMITTER_DATE", format!("{day}T19:15:00 +0100"))
            .output()
            .expect("git runs");
        assert!(out.status.success(), "{out:?}");
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    }

    #[test]
    fn the_versions_of_a_file_are_compared_and_one_is_put_back() {
        let folder = Folder::with(&[("fruit.txt", "apple 2\npear 3\n")]);
        let file = folder.0.join("cart.txt");
        git(&folder, "2026-10-05", &["init", "-q"]);
        git(&folder, "2026-10-05", &["add", "-A"]);
        git(&folder, "2026-10-05", &["commit", "-qm", "Start the cart"]);
        // Its history goes through its other name.
        git(&folder, "2026-10-07", &["mv", "fruit.txt", "cart.txt"]);
        std::fs::write(&file, "apple 2\npear 3\nplum 4\n").unwrap();
        git(&folder, "2026-10-07", &["add", "-A"]);
        git(&folder, "2026-10-07", &["commit", "-qm", "Add the plums"]);
        let hash = git(&folder, "2026-10-07", &["rev-parse", "HEAD"]);
        std::fs::write(&file, "apple 2\npear 5\nplum 4\n").unwrap();

        let mut host = Fake::on(&folder.0);
        host.git = true;
        host.active = Some(file.clone());
        let mut stage = Stage::<TimelineState>::open(host);
        stage.wait(|p| !p.view.loading());
        // The last version, and what changed since.
        stage.assert_shows(&[
            "Code Timeline · cart.txt",
            "Add the plums",
            &format!("{} · Nora Petit · 2026-10-07 19:15 +0100", &hash[..8]),
        ]);
        let changes = |stage: &Stage<TimelineState>| {
            let texts = stage.texts();
            let signs = |t: &&[String]| t[0] == "+" || t[0] == "−";
            let lines = texts.windows(2).filter(signs);
            lines.map(|t| t.concat()).collect::<Vec<_>>()
        };
        stage.assert_shows(&["+1", "−1"]);
        assert_eq!(changes(&stage), ["−pear 3", "+pear 5"]);

        stage.click("Compare with the previous one");
        stage.assert_shows(&["+1", "−0"]);
        assert_eq!(changes(&stage), ["+plum 4"]);

        // The version before, by the keyboard: there is none before it.
        stage.key(egui::Key::ArrowLeft, egui::Modifiers::NONE);
        stage.assert_shows(&["Start the cart", "2026-10-05 19:15 +0100", "+2", "−1"]);
        stage.assert_hides(&["Add the plums", "Compare with"]);

        stage.click("Put this version back");
        assert_eq!(stage.host().opened, [file], "its file is opened first");
        assert!(stage.closed());
        let waiting = stage.view().restore.as_ref();
        assert_eq!(
            waiting.map(|(_, text, _)| text.as_str()),
            Some("apple 2\npear 3\n")
        );
    }

    #[test]
    fn a_file_written_while_it_is_shown_has_its_new_versions() {
        let folder = Folder::with(&[("cart.txt", "plum\n")]);
        let file = folder.0.join("cart.txt");
        let history = folder.0.join("history");
        let keep = |text: &str, origin| {
            vyron_filesystem::history::record(&history, &file, text, origin).unwrap();
        };
        keep("apple\n", Origin::Saved);
        keep("pear\n", Origin::Saved);
        let mut host = Fake::on(&folder.0);
        host.active = Some(file.clone());
        host.history = Some(history.clone());
        let mut stage = Stage::<TimelineState>::open(host);
        stage.wait(|p| !p.view.loading());
        stage.key(egui::Key::ArrowLeft, egui::Modifiers::NONE);
        assert_eq!(stage.view().selected, 0);

        keep("plum\n", Origin::Before);
        keep("fig\n", Origin::Agent);
        keep("fig 2\n", Origin::Tool);
        std::fs::write(&file, "fig 2\n").unwrap();
        stage.view().follow();
        stage.wait(|p| !p.view.loading());
        assert_eq!(stage.view().versions.len(), 5);
        // The one chosen is still the one compared.
        assert_eq!(stage.view().selected, 0);
        stage.assert_shows(&["Saved", "apple"]);
        for said in ["Saved", "Before this change", "Agent", "Tool"] {
            stage.key(egui::Key::ArrowRight, egui::Modifiers::NONE);
            stage.assert_shows(&[said]);
        }
        // And the text now stays the text now.
        stage.key(egui::Key::ArrowRight, egui::Modifiers::NONE);
        assert_eq!(stage.view().selected, 5);
        keep("lime\n", Origin::Saved);
        stage.view().follow();
        stage.wait(|p| !p.view.loading());
        assert_eq!(stage.view().selected, 6);
    }
}
