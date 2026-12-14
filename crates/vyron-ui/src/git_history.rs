//! Git History: the commits of every branch, drawn as a graph — a lane
//! for each line of work, joined where branches part and merge. A commit
//! chosen shows its message, its files and their changes; a branch can be
//! made there, the commit undone or brought onto the current branch.

use crate::look::{Palette, mix};
use crate::modal;
use crate::workbench::Workbench;
use egui::{
    Align2, Color32, FontId, RichText, ScrollArea, Sense, Stroke, TextEdit, Ui, pos2, vec2,
};
use std::path::PathBuf;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_filesystem::project::Job;
use vyron_git::history::{GraphCommit, Ref, Row};
use vyron_git::{DiffLine, Repo};

/// The most commits read.
pub const LIMIT: usize = 2000;
/// The height of a row of the list.
const ROW: f32 = 28.0;
/// The width of a lane of the graph.
const LANE: f32 = 13.0;
/// The most lanes drawn; the others are cut.
const LANES_SHOWN: usize = 14;

/// What a reading brings back.
type Read = Result<Vec<GraphCommit>, String>;

/// The changes of a file of the commit chosen.
struct FileDiff {
    path: PathBuf,
    old: Vec<String>,
    new: Vec<String>,
    lines: Vec<DiffLine>,
}

/// What is shown of the commit chosen.
struct Detail {
    hash: String,
    message: String,
    files: Vec<(char, PathBuf)>,
    diff: Option<FileDiff>,
}

/// An action that asks a second click.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Risky {
    Revert,
    CherryPick,
}

/// The Git History window.
#[derive(Default)]
pub struct GitHistoryState {
    /// Whether it is open.
    pub open: bool,
    /// The repository read.
    repo: Option<Repo>,
    /// The commits, newest first.
    pub commits: Vec<GraphCommit>,
    /// How to draw them.
    rows: Vec<Row>,
    /// Every branch, or only the one checked out.
    pub only_head: bool,
    /// Only the commits holding this.
    pub find: String,
    /// The commit chosen, by its hash.
    pub selected: Option<String>,
    detail: Option<Detail>,
    /// The name of a branch to make at the commit chosen.
    pub branch_name: String,
    /// The action awaiting its second click.
    confirm: Option<Risky>,
    /// The folder is in no repository.
    pub no_repo: bool,
    /// What went wrong reading.
    pub error: Option<String>,
    job: Option<Job<Read>>,
    /// Read again once the action of Git running is done.
    reload: bool,
    /// The interactive rebase being prepared, shown instead of the commit.
    pub plan: Option<Plan>,
}

/// What to do with a commit in the rebase being prepared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Keep it.
    Pick,
    /// Keep it, with a new message.
    Reword,
    /// Melt it into the one above, both messages kept.
    Squash,
    /// Melt it into the one above, its message dropped.
    Fixup,
    /// Leave it out.
    Drop,
}

impl Kind {
    const ALL: [Kind; 5] = [
        Kind::Pick,
        Kind::Reword,
        Kind::Squash,
        Kind::Fixup,
        Kind::Drop,
    ];

    fn label(self, t: &Strings) -> &'static str {
        match self {
            Kind::Pick => t.rb_pick,
            Kind::Reword => t.rb_reword,
            Kind::Squash => t.rb_squash,
            Kind::Fixup => t.rb_fixup,
            Kind::Drop => t.rb_drop,
        }
    }

    fn help(self, t: &Strings) -> &'static str {
        match self {
            Kind::Pick => t.rb_pick_help,
            Kind::Reword => t.rb_reword_help,
            Kind::Squash => t.rb_squash_help,
            Kind::Fixup => t.rb_fixup_help,
            Kind::Drop => t.rb_drop_help,
        }
    }
}

/// A commit of the rebase being prepared.
pub struct PlanStep {
    /// Its full hash.
    pub hash: String,
    short: String,
    subject: String,
    /// What to do with it.
    pub kind: Kind,
    /// Its new message, when reworded.
    pub message: String,
}

/// An interactive rebase being prepared: the commits from the one chosen
/// to the last of the branch, the oldest first.
pub struct Plan {
    /// The commit they sit on; `None` from the first commit.
    base: Option<String>,
    /// The commits, in the order they will be.
    pub steps: Vec<PlanStep>,
}

impl Plan {
    /// What git is to do, or why it cannot.
    fn steps(&self) -> Result<Vec<vyron_git::sequence::Step>, vyron_git::sequence::PlanError> {
        use vyron_git::sequence::{Action, Step};
        let steps: Vec<Step> = self
            .steps
            .iter()
            .map(|s| Step {
                hash: s.hash.clone(),
                action: match s.kind {
                    Kind::Pick => Action::Pick,
                    Kind::Reword => Action::Reword(s.message.clone()),
                    Kind::Squash => Action::Squash,
                    Kind::Fixup => Action::Fixup,
                    Kind::Drop => Action::Drop,
                },
            })
            .collect();
        vyron_git::sequence::todo(&steps, |_| PathBuf::new()).map(|_| steps)
    }
}

impl GitHistoryState {
    /// Whether the history is being read, or will be once git is done.
    pub fn reading(&self) -> bool {
        self.job.is_some() || (self.open && self.reload)
    }

    /// The commits shown: all of them, or those that match the search.
    fn shown(&self) -> Vec<usize> {
        let find = self.find.trim().to_lowercase();
        if find.is_empty() {
            return (0..self.commits.len()).collect();
        }
        self.commits
            .iter()
            .enumerate()
            .filter(|(_, c)| matches(c, &find))
            .map(|(i, _)| i)
            .collect()
    }
}

/// Whether a commit holds `find` (in lower case): in its message, its
/// author, its hash or the names at it.
pub fn matches(c: &GraphCommit, find: &str) -> bool {
    c.subject.to_lowercase().contains(find)
        || c.author.to_lowercase().contains(find)
        || c.email.to_lowercase().contains(find)
        || c.hash.starts_with(find)
        || c.refs
            .iter()
            .any(|r| ref_name(r).to_lowercase().contains(find))
}

fn ref_name(r: &Ref) -> &str {
    match r {
        Ref::Head => "HEAD",
        Ref::Branch(n, _) | Ref::Remote(n) | Ref::Tag(n) => n,
    }
}

/// The colour of a lane.
fn lane_color(lane: usize, colors: &Palette) -> Color32 {
    let list = [
        colors.accent,
        colors.success,
        colors.warning,
        Color32::from_rgb(0x4f, 0xa8, 0xf0),
        colors.error,
        Color32::from_rgb(0xc0, 0x7c, 0xf0),
        Color32::from_rgb(0x3c, 0xc8, 0xc0),
        Color32::from_rgb(0xf0, 0x8c, 0x4c),
    ];
    list[lane % list.len()]
}

impl Workbench {
    /// Opens Git History and reads the commits.
    pub(crate) fn show_git_history(&mut self) {
        let Some(root) = self.tree.as_ref().map(|t| t.root().to_path_buf()) else {
            let t = self.strings();
            self.say(Level::Info, t.git_no_folder.to_owned());
            return;
        };
        let h = &mut self.git_history;
        if h.repo.as_ref().is_some_and(|r| !root.starts_with(r.root())) {
            *h = GitHistoryState::default();
        }
        h.open = true;
        self.git_history_read(root);
    }

    fn git_history_read(&mut self, root: PathBuf) {
        let only_head = self.git_history.only_head;
        let wake = self.waker();
        self.git_history.job = Some(Job::start(
            move |_| {
                let Some(repo) = Repo::discover(&root) else {
                    return Err(String::new());
                };
                repo.history(LIMIT, !only_head).map_err(|e| e.to_string())
            },
            wake,
        ));
        if self.git_history.repo.is_none() {
            self.git_history.repo = self.git.repo.clone();
        }
    }

    /// Takes what the reading found; reads again after an action of Git.
    pub(crate) fn git_history_poll(&mut self) {
        let h = &mut self.git_history;
        if h.reload && self.git.action_running() {
            return;
        }
        if h.reload {
            h.reload = false;
            // Stopped on a conflict: the Git view has the ways out.
            if h.open && h.repo.as_ref().is_some_and(|r| r.operation().is_some()) {
                h.open = false;
                self.queue.push(vyron_core::CommandId::ShowGit);
                return;
            }
            if let Some(root) = self.tree.as_ref().map(|t| t.root().to_path_buf()) {
                self.git_history_read(root);
            }
            return;
        }
        let Some(read) = h.job.as_ref().and_then(Job::answer) else {
            return;
        };
        h.job = None;
        match read {
            Err(e) if e.is_empty() => h.no_repo = true,
            Err(e) => h.error = Some(e),
            Ok(commits) => {
                h.no_repo = false;
                h.error = None;
                h.rows = vyron_git::history::lay_out(&commits);
                h.commits = commits;
                if h.repo.is_none() {
                    h.repo = self.git.repo.clone();
                }
                // The commit chosen may be gone (another branch shown).
                if let Some(hash) = &h.selected
                    && !h.commits.iter().any(|c| &c.hash == hash)
                {
                    h.selected = None;
                    h.detail = None;
                }
            }
        }
    }

    /// Chooses a commit: its message and its files are read.
    fn git_history_select(&mut self, hash: String) {
        let h = &mut self.git_history;
        h.confirm = None;
        let (Some(repo), Some(c)) = (&h.repo, h.commits.iter().find(|c| c.hash == hash)) else {
            return;
        };
        h.detail = Some(Detail {
            message: repo
                .commit_message(&hash)
                .unwrap_or_else(|| c.subject.clone()),
            files: repo.commit_files(c),
            hash: hash.clone(),
            diff: None,
        });
        h.selected = Some(hash);
    }

    /// Prepares an interactive rebase from the commit chosen to the last of
    /// the branch.
    fn git_history_plan(&mut self) {
        let t = self.strings();
        let h = &mut self.git_history;
        let (Some(repo), Some(from)) = (&h.repo, &h.selected) else {
            return;
        };
        let Some((hashes, base)) = repo.rebase_range(from) else {
            self.say(Level::Warn, t.rb_not_here.to_owned());
            return;
        };
        let steps = hashes
            .into_iter()
            .map(|hash| {
                let known = h.commits.iter().find(|c| c.hash == hash);
                let subject = match known {
                    Some(c) => c.subject.clone(),
                    None => repo
                        .commit_message(&hash)
                        .and_then(|m| m.lines().next().map(str::to_owned))
                        .unwrap_or_default(),
                };
                PlanStep {
                    short: hash.chars().take(7).collect(),
                    hash,
                    subject,
                    kind: Kind::Pick,
                    message: String::new(),
                }
            })
            .collect();
        h.plan = Some(Plan { base, steps });
    }

    /// Runs the interactive rebase prepared.
    fn git_history_rebase(&mut self) {
        let t = self.strings();
        let Some(plan) = &self.git_history.plan else {
            return;
        };
        let Ok(steps) = plan.steps() else {
            return;
        };
        if let Some(status) = &self.git.status {
            if status.operation.is_some() {
                self.say(Level::Warn, t.rb_busy.to_owned());
                return;
            }
            if !status.files.is_empty() {
                self.say(Level::Warn, t.gh_dirty.to_owned());
                return;
            }
        }
        let base = plan.base.clone();
        let count = steps.len();
        self.git_run(
            move |r| match r.rebase_interactive(base.as_deref(), &steps) {
                Ok(()) => Ok(fill(t.rb_done, &[&count])),
                // Stopped on a conflict: the Git view takes it from there.
                Err(_) if r.operation().is_some() => Ok(t.op_stopped.to_owned()),
                Err(e) => Err(e),
            },
        );
        let h = &mut self.git_history;
        h.plan = None;
        h.selected = None;
        h.detail = None;
        h.reload = true;
    }

    /// Shows the changes of a file of the commit chosen.
    fn git_history_diff(&mut self, path: PathBuf) {
        let h = &mut self.git_history;
        let (Some(repo), Some(detail)) = (&h.repo, &mut h.detail) else {
            return;
        };
        let Some(c) = h.commits.iter().find(|c| c.hash == detail.hash) else {
            return;
        };
        let rel = path.to_string_lossy().replace('\\', "/");
        let text = |hash: Option<&String>| -> Vec<String> {
            hash.and_then(|h| repo.text_at(h, &rel))
                .map(|t| crate::git::split_lines(&t))
                .unwrap_or_default()
        };
        let old = text(c.parents.first());
        let new = text(Some(&c.hash));
        let hunks = vyron_git::diff_lines(&old, &new);
        let lines = vyron_git::unified(&hunks, old.len(), new.len(), 3);
        detail.diff = Some(FileDiff {
            path,
            old,
            new,
            lines,
        });
    }

    /// Runs an action on the commit chosen; the history is read again
    /// after it.
    fn git_history_act(&mut self, action: Risky) {
        let Some(hash) = self.git_history.selected.clone() else {
            return;
        };
        let t = self.strings();
        if self
            .git
            .status
            .as_ref()
            .is_some_and(|s| !s.files.is_empty())
        {
            self.say(Level::Warn, t.gh_dirty.to_owned());
            return;
        }
        if self.git_history.confirm != Some(action) {
            self.git_history.confirm = Some(action);
            return;
        }
        self.git_history.confirm = None;
        let short: String = hash.chars().take(7).collect();
        self.git_run(move |r| match action {
            Risky::Revert => r.revert(&hash).map(|_| fill(t.gh_reverted, &[&short])),
            Risky::CherryPick => r.cherry_pick(&hash).map(|_| fill(t.gh_picked, &[&short])),
        });
        self.git_history.reload = true;
    }

    /// Makes a branch at the commit chosen, and checks it out.
    fn git_history_branch(&mut self) {
        let t = self.strings();
        let name = self.git_history.branch_name.trim().to_owned();
        let Some(hash) = self.git_history.selected.clone() else {
            return;
        };
        if !vyron_git::valid_branch_name(&name) {
            self.say(Level::Warn, t.branch_bad_name.to_owned());
            return;
        }
        let short: String = hash.chars().take(7).collect();
        self.git_run(move |r| {
            r.branch_at(&name, &hash)
                .map(|_| fill(t.gh_branch_created, &[&name, &short]))
        });
        self.git_history.branch_name.clear();
        self.git_history.reload = true;
    }
}

/// What the window asks the workbench to do.
#[derive(Default)]
struct Asked {
    select: Option<String>,
    diff: Option<PathBuf>,
    open: Option<PathBuf>,
    copy: Option<String>,
    act: Option<Risky>,
    branch: bool,
    reread: bool,
    plan: bool,
    rebase: bool,
}

/// The window of Git History.
pub fn window(wb: &mut Workbench, ctx: &egui::Context, t: &'static Strings, colors: &Palette) {
    if !wb.git_history.open {
        return;
    }
    let mut asked = Asked::default();
    let h = &mut wb.git_history;
    let branches: usize = h
        .commits
        .iter()
        .flat_map(|c| &c.refs)
        .filter(|r| matches!(r, Ref::Branch(..)))
        .count();
    let subtitle = if h.commits.is_empty() {
        String::new()
    } else {
        let summary = if branches == 1 {
            t.gh_summary_one
        } else {
            t.gh_summary
        };
        fill(summary, &[&h.commits.len(), &branches])
    };
    let header = modal::show(
        ctx,
        "vyron-git-history",
        t,
        colors,
        (crate::icons::HISTORY, t.gh_title, &subtitle),
        (1240.0, 800.0),
        Some(t.pw_refresh),
        |ui| {
            if h.no_repo {
                ui.label(RichText::new(t.git_not_repo).color(colors.text_muted));
                return;
            }
            if let Some(e) = &h.error {
                ui.label(RichText::new(e).color(colors.error));
            }
            ui.horizontal(|ui| {
                ui.add(
                    TextEdit::singleline(&mut h.find)
                        .hint_text(t.gh_find_hint)
                        .desired_width(360.0),
                );
                let mut all = !h.only_head;
                if ui
                    .checkbox(&mut all, t.gh_all)
                    .on_hover_text(t.gh_all_help)
                    .changed()
                {
                    h.only_head = !all;
                    asked.reread = true;
                }
                if h.reading() {
                    crate::spinner::spinner(ui);
                    ui.label(
                        RichText::new(t.gh_reading)
                            .size(12.0)
                            .color(colors.text_muted),
                    );
                } else if h.commits.len() >= LIMIT {
                    ui.label(
                        RichText::new(fill(t.gh_limit, &[&LIMIT]))
                            .size(12.0)
                            .color(colors.text_muted),
                    );
                }
            });
            ui.add_space(6.0);
            if h.commits.is_empty() {
                if !h.reading() {
                    ui.label(RichText::new(t.gh_empty).color(colors.text_muted));
                }
                return;
            }
            let height = ui.available_height();
            let list_width = (ui.available_width() * 0.56).max(420.0);
            ui.horizontal_top(|ui| {
                let down = egui::Layout::top_down(egui::Align::Min);
                ui.allocate_ui_with_layout(vec2(list_width, height), down, |ui| {
                    ui.set_width(list_width);
                    list(ui, h, list_width, t, colors, &mut asked);
                });
                ui.separator();
                let rest = ui.available_width();
                ui.allocate_ui_with_layout(vec2(rest, height), down, |ui| {
                    ui.set_width(rest);
                    if h.plan.is_some() {
                        plan(ui, h, t, colors, &mut asked);
                    } else {
                        detail(ui, h, t, colors, &mut asked);
                    }
                });
            });
        },
    );
    if let Some(hash) = asked.select {
        wb.git_history_select(hash);
    }
    if let Some(path) = asked.diff {
        wb.git_history_diff(path);
    }
    if let Some(text) = asked.copy {
        ctx.copy_text(text.clone());
        wb.say(Level::Info, fill(t.gh_copied, &[&text]));
    }
    if let Some(action) = asked.act {
        wb.git_history_act(action);
    }
    if asked.branch {
        wb.git_history_branch();
    }
    if asked.plan {
        wb.git_history_plan();
    }
    if asked.rebase {
        wb.git_history_rebase();
    }
    if (header.refresh || asked.reread)
        && let Some(root) = wb.tree.as_ref().map(|t| t.root().to_path_buf())
    {
        wb.git_history_read(root);
    }
    if let Some(path) = asked.open
        && let Some(root) = wb.git_history.repo.as_ref().map(|r| r.root().to_path_buf())
    {
        wb.git_history.open = false;
        wb.open_path(root.join(path));
        return;
    }
    if header.close {
        wb.git_history.open = false;
        wb.focus_editor = true;
    }
}

/// The commits, with the graph on their left.
fn list(
    ui: &mut Ui,
    h: &GitHistoryState,
    width: f32,
    t: &Strings,
    colors: &Palette,
    asked: &mut Asked,
) {
    let shown = h.shown();
    if shown.is_empty() {
        ui.label(RichText::new(t.gh_none_found).color(colors.text_muted));
        return;
    }
    // Searching, the lines between commits would mean nothing.
    let graph = h.find.trim().is_empty();
    let lanes = if graph {
        h.rows
            .iter()
            .map(|r| {
                r.out
                    .iter()
                    .chain(&r.by)
                    .chain(&r.into)
                    .fold(r.lane, |m, &l| m.max(l))
                    + 1
            })
            .max()
            .unwrap_or(1)
            .min(LANES_SHOWN)
    } else {
        1
    };
    let graph_width = lanes as f32 * LANE + 10.0;
    let now = jiff::Timestamp::now().as_second();
    ScrollArea::vertical()
        .id_salt("vyron-git-history-list")
        .auto_shrink([false, false])
        .show_rows(ui, ROW, shown.len(), |ui, range| {
            for &i in &shown[range] {
                let c = &h.commits[i];
                let (rect, r) = ui.allocate_exact_size(vec2(width - 14.0, ROW), Sense::click());
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &c.subject));
                let painter = ui.painter_at(rect);
                let picked = h.selected.as_ref() == Some(&c.hash);
                if picked {
                    painter.rect_filled(rect, 6.0, mix(colors.surface, colors.accent, 0.22));
                } else if r.hovered() {
                    painter.rect_filled(rect, 6.0, mix(colors.surface, colors.text, 0.06));
                }
                let x = |lane: usize| rect.left() + 8.0 + lane as f32 * LANE;
                let (top, mid, bottom) = (rect.top(), rect.center().y, rect.bottom());
                let row = &h.rows[i];
                if graph {
                    let line = |a: egui::Pos2, b: egui::Pos2, lane: usize| {
                        if lane < LANES_SHOWN {
                            painter
                                .line_segment([a, b], Stroke::new(1.6, lane_color(lane, colors)));
                        }
                    };
                    for &l in &row.by {
                        line(pos2(x(l), top), pos2(x(l), bottom), l);
                    }
                    for &l in &row.into {
                        line(pos2(x(l), top), pos2(x(row.lane), mid), l);
                    }
                    for &l in &row.out {
                        line(pos2(x(row.lane), mid), pos2(x(l), bottom), l.max(row.lane));
                    }
                }
                let node = pos2(
                    if graph {
                        x(row.lane.min(LANES_SHOWN - 1))
                    } else {
                        x(0)
                    },
                    mid,
                );
                let color = lane_color(if graph { row.lane } else { 0 }, colors);
                if c.parents.len() > 1 {
                    painter.circle(node, 4.0, colors.background, Stroke::new(2.0, color));
                } else {
                    painter.circle_filled(node, 4.5, color);
                }
                // The names at the commit, then its message.
                let mut left = rect.left() + graph_width;
                for re in &c.refs {
                    let (text, chip) = match re {
                        Ref::Head => ("HEAD".to_owned(), colors.warning),
                        Ref::Branch(n, true) => (n.clone(), colors.success),
                        Ref::Branch(n, false) => (n.clone(), colors.accent),
                        Ref::Remote(n) => (n.clone(), colors.text_muted),
                        Ref::Tag(n) => (n.clone(), colors.warning),
                    };
                    let galley = painter.layout_no_wrap(text, FontId::proportional(11.0), chip);
                    let chip_rect = egui::Rect::from_min_size(
                        pos2(left, mid - 9.0),
                        vec2(galley.size().x + 10.0, 18.0),
                    );
                    if chip_rect.right() > rect.right() - 200.0 {
                        break;
                    }
                    painter.rect_filled(chip_rect, 5.0, mix(colors.surface, chip, 0.18));
                    painter.galley(pos2(left + 5.0, mid - galley.size().y / 2.0), galley, chip);
                    left = chip_rect.right() + 5.0;
                }
                let right = format!(
                    "{} · {}  {}",
                    c.author,
                    crate::git::ago(t, now - c.time),
                    c.short
                );
                let right_g =
                    painter.layout_no_wrap(right, FontId::proportional(11.5), colors.text_muted);
                let right_x = rect.right() - 6.0 - right_g.size().x;
                painter.galley(
                    pos2(right_x, mid - right_g.size().y / 2.0),
                    right_g,
                    colors.text_muted,
                );
                let clip = egui::Rect::from_min_max(
                    pos2(left, rect.top()),
                    pos2((right_x - 10.0).max(left), rect.bottom()),
                );
                painter.with_clip_rect(clip).text(
                    pos2(left, mid),
                    Align2::LEFT_CENTER,
                    &c.subject,
                    FontId::proportional(13.0),
                    colors.text,
                );
                if r.clicked() {
                    asked.select = Some(c.hash.clone());
                }
            }
        });
}

/// The commit chosen: its message, who, when, what can be done, its files
/// and their changes.
fn detail(
    ui: &mut Ui,
    h: &mut GitHistoryState,
    t: &'static Strings,
    colors: &Palette,
    asked: &mut Asked,
) {
    let Some(d) = &h.detail else {
        ui.add_space(20.0);
        ui.label(RichText::new(t.gh_pick).color(colors.text_muted));
        return;
    };
    let Some(c) = h.commits.iter().find(|c| c.hash == d.hash) else {
        return;
    };
    let tz = jiff::tz::TimeZone::system();
    let when = format!(
        "{} {}",
        vyron_insight::journal::date_of(c.time, &tz),
        vyron_insight::journal::clock(c.time, &tz)
    );
    let (subject, body) = d
        .message
        .split_once('\n')
        .unwrap_or((d.message.as_str(), ""));
    ui.label(RichText::new(subject).strong().size(15.0));
    if !body.trim().is_empty() {
        // A long message leaves room for the files and their changes.
        let most = if d.diff.is_some() { 64.0 } else { 220.0 };
        ScrollArea::vertical()
            .id_salt("vyron-git-history-message")
            .max_height(most)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.label(RichText::new(body.trim()).size(12.5).color(colors.text));
            });
    }
    ui.add_space(4.0);
    ui.label(
        RichText::new(format!("{} <{}> · {when}", c.author, c.email))
            .size(12.0)
            .color(colors.text_muted),
    );
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(&c.hash)
                .monospace()
                .size(11.5)
                .color(colors.text_muted),
        );
        if ui.small_button(t.gh_copy_hash).clicked() {
            asked.copy = Some(c.hash.clone());
        }
        if !c.parents.is_empty() {
            ui.label(
                RichText::new(t.gh_parents)
                    .size(11.5)
                    .color(colors.text_muted),
            );
            for p in &c.parents {
                let short: String = p.chars().take(7).collect();
                if ui
                    .link(RichText::new(short).monospace().size(11.5))
                    .clicked()
                {
                    asked.select = Some(p.clone());
                }
            }
        }
    });
    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        ui.add(
            TextEdit::singleline(&mut h.branch_name)
                .hint_text(t.gh_branch_hint)
                .desired_width(150.0),
        );
        if ui
            .add_enabled(
                !h.branch_name.trim().is_empty(),
                egui::Button::new(t.gh_branch_create),
            )
            .clicked()
        {
            asked.branch = true;
        }
        for (action, label, help) in [
            (Risky::Revert, t.gh_revert, t.gh_revert_help),
            (Risky::CherryPick, t.gh_cherry, t.gh_cherry_help),
        ] {
            let text = if h.confirm == Some(action) {
                RichText::new(t.gh_confirm).color(colors.warning)
            } else {
                RichText::new(label)
            };
            if ui.button(text).on_hover_text(help).clicked() {
                asked.act = Some(action);
            }
        }
        if ui
            .button(t.rb_start)
            .on_hover_text(t.rb_start_help)
            .clicked()
        {
            asked.plan = true;
        }
    });
    ui.add_space(8.0);
    ui.label(
        RichText::new(fill(t.gh_files, &[&d.files.len()]))
            .strong()
            .size(12.5),
    );
    let files_height = if d.diff.is_some() {
        112.0
    } else {
        ui.available_height()
    };
    ScrollArea::vertical()
        .id_salt("vyron-git-history-files")
        .max_height(files_height)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for (letter, path) in &d.files {
                let picked = d.diff.as_ref().is_some_and(|f| &f.path == path);
                let color = match letter {
                    'A' => colors.success,
                    'D' => colors.error,
                    'R' | 'C' => colors.accent,
                    _ => colors.warning,
                };
                let r = ui
                    .horizontal(|ui| {
                        ui.label(RichText::new(letter.to_string()).monospace().color(color));
                        ui.selectable_label(picked, path.to_string_lossy())
                    })
                    .inner
                    .on_hover_text(t.gh_open_file);
                if r.clicked() {
                    asked.diff = Some(path.clone());
                }
                if r.double_clicked() && *letter != 'D' {
                    asked.open = Some(path.clone());
                }
            }
        });
    if let Some(f) = &d.diff {
        ui.separator();
        ui.label(
            RichText::new(f.path.to_string_lossy())
                .monospace()
                .size(12.0),
        );
        crate::git::diff_rows(
            ui,
            "vyron-git-history-diff",
            &f.old,
            &f.new,
            &f.lines,
            t,
            colors,
        );
    }
}

/// The interactive rebase being prepared: each commit, the oldest first,
/// what to do with it, and its place.
fn plan(
    ui: &mut Ui,
    h: &mut GitHistoryState,
    t: &'static Strings,
    colors: &Palette,
    asked: &mut Asked,
) {
    let Some(plan) = &mut h.plan else {
        return;
    };
    ui.label(RichText::new(t.rb_title).strong().size(15.0));
    ui.label(RichText::new(t.rb_help).size(12.0).color(colors.text_muted));
    ui.add_space(6.0);
    let count = plan.steps.len();
    let mut swap = None;
    let mut load = None;
    ScrollArea::vertical()
        .id_salt("vyron-git-rebase")
        .max_height((ui.available_height() - 80.0).max(120.0))
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for (i, step) in plan.steps.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(i > 0, egui::Button::new(crate::icons::CHEVRON_UP).small())
                        .on_hover_text(t.rb_up)
                        .clicked()
                    {
                        swap = Some((i - 1, i));
                    }
                    if ui
                        .add_enabled(
                            i + 1 < count,
                            egui::Button::new(crate::icons::CHEVRON_DOWN).small(),
                        )
                        .on_hover_text(t.rb_down)
                        .clicked()
                    {
                        swap = Some((i, i + 1));
                    }
                    let before = step.kind;
                    let name = fill(t.rb_what, &[&step.short]);
                    egui::ComboBox::from_id_salt(("vyron-rebase-kind", i))
                        .width(104.0)
                        .selected_text(step.kind.label(t))
                        .show_ui(ui, |ui| {
                            for kind in Kind::ALL {
                                ui.selectable_value(&mut step.kind, kind, kind.label(t))
                                    .on_hover_text(kind.help(t));
                            }
                        })
                        .response
                        .widget_info(|| {
                            egui::WidgetInfo::labeled(egui::Role::ComboBox, true, &name)
                        });
                    if step.kind == Kind::Reword
                        && before != Kind::Reword
                        && step.message.is_empty()
                    {
                        load = Some(i);
                    }
                    ui.label(
                        RichText::new(&step.short)
                            .monospace()
                            .size(11.5)
                            .color(colors.text_muted),
                    );
                    let mut subject = RichText::new(&step.subject).size(13.0);
                    subject = match step.kind {
                        Kind::Drop => subject.strikethrough().color(colors.text_muted),
                        Kind::Squash | Kind::Fixup => subject.color(colors.text_muted),
                        _ => subject.color(colors.text),
                    };
                    ui.add(egui::Label::new(subject).truncate());
                });
                if step.kind == Kind::Reword {
                    ui.add(
                        TextEdit::multiline(&mut step.message)
                            .hint_text(t.rb_message_hint)
                            .desired_rows(2)
                            .desired_width(f32::INFINITY),
                    );
                }
                ui.add_space(2.0);
            }
        });
    if let Some((a, b)) = swap {
        plan.steps.swap(a, b);
    }
    if let Some(i) = load
        && let Some(repo) = &h.repo
    {
        let step = &mut plan.steps[i];
        step.message = repo
            .commit_message(&step.hash)
            .unwrap_or_else(|| step.subject.clone());
    }
    ui.add_space(6.0);
    use vyron_git::sequence::PlanError;
    let problem = match plan.steps() {
        Ok(_) => None,
        Err(PlanError::Empty) => Some(t.rb_empty),
        Err(PlanError::MeltsFirst) => Some(t.rb_melts_first),
        Err(PlanError::NoMessage) => Some(t.rb_no_message),
    };
    if let Some(p) = problem {
        ui.label(RichText::new(p).size(12.0).color(colors.warning));
    }
    ui.horizontal(|ui| {
        let go =
            egui::Button::new(RichText::new(fill(t.rb_run, &[&count])).color(colors.accent_text))
                .fill(colors.accent);
        if ui
            .add_enabled(problem.is_none(), go)
            .on_hover_text(t.rb_run_help)
            .clicked()
        {
            asked.rebase = true;
        }
        if ui.button(t.rb_cancel).clicked() {
            h.plan = None;
        }
    });
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commits_are_found_by_what_they_say() {
        let c = GraphCommit {
            hash: "a1b2c3d4".into(),
            short: "a1b2c3d".into(),
            parents: vec![],
            author: "Nora Petit".into(),
            email: "nora@example.com".into(),
            time: 0,
            subject: "Fix the login page".into(),
            refs: vec![Ref::Tag("v1.2".into())],
        };
        assert!(matches(&c, "login"));
        assert!(matches(&c, "nora"));
        assert!(matches(&c, "a1b2"));
        assert!(matches(&c, "v1.2"));
        assert!(!matches(&c, "b2c3"), "a hash from its start");
        assert!(!matches(&c, "signup"));
    }
}
