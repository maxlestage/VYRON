//! Git History: the commits of every branch, drawn as a graph — a lane
//! for each line of work, joined where branches part and merge. A commit
//! chosen shows its message, its files and their changes; a branch can be
//! made there, the commit undone or brought onto the current branch.

use egui::{
    Align2, Color32, FontId, RichText, ScrollArea, Sense, Stroke, TextEdit, Ui, pos2, vec2,
};
use std::path::PathBuf;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_filesystem::project::Job;
use vyron_git::history::{GraphCommit, Ref, Row};
use vyron_git::{DiffLine, Repo};
use vyron_panel::look::{Palette, mix};

/// The most commits read.
pub const LIMIT: usize = 2000;

/// The height of a row of the list.
pub const ROW: f32 = 28.0;

/// The width of a lane of the graph.
pub const LANE: f32 = 13.0;

/// The most lanes drawn; the others are cut.
pub const LANES_SHOWN: usize = 14;

/// What a reading brings back.
pub type Read = Result<Vec<GraphCommit>, String>;

/// The changes of a file of the commit chosen.
pub struct FileDiff {
    /// The file.
    pub path: PathBuf,
    /// Its lines before the commit.
    pub old: Vec<String>,
    /// Its lines after the commit.
    pub new: Vec<String>,
    /// The lines of the difference.
    pub lines: Vec<DiffLine>,
}

/// What is shown of the commit chosen.
pub struct Detail {
    /// The commit.
    pub hash: String,
    /// Its whole message.
    pub message: String,
    /// The files it changed, with how (A, M, D, R).
    pub files: Vec<(char, PathBuf)>,
    /// The changes of the file chosen.
    pub diff: Option<FileDiff>,
}

/// An action that asks a second click.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Risky {
    /// A commit that undoes it.
    Revert,
    /// Its changes, applied on the branch.
    CherryPick,
}

/// The Git History window.
#[derive(Default)]
pub struct GitHistoryState {
    /// Whether it is open.
    pub open: bool,
    /// The repository read.
    pub repo: Option<Repo>,
    /// The commits, newest first.
    pub commits: Vec<GraphCommit>,
    /// How to draw them.
    pub rows: Vec<Row>,
    /// Every branch, or only the one checked out.
    pub only_head: bool,
    /// Only the commits holding this.
    pub find: String,
    /// The commit chosen, by its hash.
    pub selected: Option<String>,
    /// The commit chosen, once read.
    pub detail: Option<Detail>,
    /// The name of a branch to make at the commit chosen.
    pub branch_name: String,
    /// The action awaiting its second click.
    pub confirm: Option<Risky>,
    /// The folder is in no repository.
    pub no_repo: bool,
    /// What went wrong reading.
    pub error: Option<String>,
    /// The reading of the history, while it runs.
    pub job: Option<Job<Read>>,
    /// Read again once the action of Git running is done.
    pub reload: bool,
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
    /// The short hash of the commit.
    pub short: String,
    /// The first line of its message.
    pub subject: String,
    /// What to do with it.
    pub kind: Kind,
    /// Its new message, when reworded.
    pub message: String,
}

/// An interactive rebase being prepared: the commits from the one chosen
/// to the last of the branch, the oldest first.
pub struct Plan {
    /// The commit they sit on; `None` from the first commit.
    pub base: Option<String>,
    /// The commits, in the order they will be.
    pub steps: Vec<PlanStep>,
}

impl Plan {
    /// What git is to do, or why it cannot.
    pub fn steps(&self) -> Result<Vec<vyron_git::sequence::Step>, vyron_git::sequence::PlanError> {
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

/// The name of a branch or a tag, as shown.
pub fn ref_name(r: &Ref) -> &str {
    match r {
        Ref::Head => "HEAD",
        Ref::Branch(n, _) | Ref::Remote(n) | Ref::Tag(n) => n,
    }
}

/// The colour of a lane.
pub fn lane_color(lane: usize, colors: &Palette) -> Color32 {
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

/// What the window asks the workbench to do.
#[derive(Default)]
pub struct Asked {
    /// Choose this commit.
    pub select: Option<String>,
    /// Show the changes of this file.
    pub diff: Option<PathBuf>,
    /// Open this file.
    pub open: Option<PathBuf>,
    /// Copy this text.
    pub copy: Option<String>,
    /// Do this to the commit chosen, once confirmed.
    pub act: Option<Risky>,
    /// Make a branch at the commit chosen.
    pub branch: bool,
    /// Read the history again.
    pub reread: bool,
    /// Open the plan of an interactive rebase.
    pub plan: bool,
    /// Run the plan.
    pub rebase: bool,
}

/// The commits, with the graph on their left.
pub fn list(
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
                    vyron_panel::ago(t, now - c.time),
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
pub fn detail(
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
        vyron_understand::journal::date_of(c.time, &tz),
        vyron_understand::journal::clock(c.time, &tz)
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
        vyron_panel::diff_view::numbered(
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
pub fn plan(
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
                        .add_enabled(
                            i > 0,
                            egui::Button::new(vyron_panel::icons::CHEVRON_UP).small(),
                        )
                        .on_hover_text(t.rb_up)
                        .clicked()
                    {
                        swap = Some((i - 1, i));
                    }
                    if ui
                        .add_enabled(
                            i + 1 < count,
                            egui::Button::new(vyron_panel::icons::CHEVRON_DOWN).small(),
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
    use crate::git::tests::{commit, git, repository};
    use crate::stage::{Folder, Stage};
    use vyron_panel::fake::Fake;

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

    /// A repository with a tag, a branch and three commits.
    fn project(folder: &Folder) -> Repo {
        let repo = repository(&folder.0);
        commit(&folder.0, 9, "Start the project");
        git(&folder.0, 9, &["tag", "v0.1"]);
        git(&folder.0, 5, &["switch", "-q", "-c", "login"]);
        std::fs::write(folder.0.join("login.rs"), "fn login() {}\n").unwrap();
        std::fs::write(folder.0.join("app.rs"), "one\nTWO\nthree\n").unwrap();
        commit(
            &folder.0,
            5,
            "Add the login page\n\nIt asks for the password twice.",
        );
        git(&folder.0, 3, &["switch", "-q", "main"]);
        std::fs::write(folder.0.join("notes.md"), "Notes\n").unwrap();
        commit(&folder.0, 3, "Write the notes");
        repo
    }

    /// Reads the commits again, as the window does.
    fn read(h: &mut GitHistoryState) {
        let repo = h.repo.as_ref().expect("a repository");
        h.commits = repo.history(LIMIT, true).unwrap();
        h.rows = vyron_git::history::lay_out(&h.commits);
    }

    /// The list and the commit chosen side by side; what they ask is done.
    fn history(folder: &Folder, repo: Repo) -> Stage<GitHistoryState> {
        let mut view = GitHistoryState {
            open: true,
            repo: Some(repo),
            ..Default::default()
        };
        read(&mut view);
        Stage::with(Fake::on(&folder.0), view, |ui, h, host, t, colors| {
            let mut asked = Asked::default();
            ui.columns(2, |sides| {
                list(&mut sides[0], h, 620.0, t, colors, &mut asked);
                detail(&mut sides[1], h, t, colors, &mut asked);
            });
            let repo = h.repo.clone().expect("a repository");
            if let Some(hash) = asked.select {
                let c = h.commits.iter().find(|c| c.hash == hash).expect("known");
                h.detail = Some(Detail {
                    message: repo.commit_message(&hash).unwrap(),
                    files: repo.commit_files(c),
                    hash: hash.clone(),
                    diff: None,
                });
                h.confirm = None;
                h.selected = Some(hash);
            }
            if let (Some(path), Some(d)) = (asked.diff, &mut h.detail) {
                let c = h.commits.iter().find(|c| c.hash == d.hash).expect("known");
                let name = path.to_string_lossy().into_owned();
                let text = |hash: &String| {
                    let text = repo.bytes_at(hash, &name).unwrap_or_default();
                    let text = vyron_filesystem::text::text_of(&text);
                    vyron_panel::diff_view::split_lines(&text)
                };
                let (old, new) = (text(&c.parents[0]), text(&c.hash));
                let hunks = vyron_git::diff_lines(&old, &new);
                let lines = vyron_git::unified(&hunks, old.len(), new.len(), 3);
                d.diff = Some(FileDiff {
                    path,
                    old,
                    new,
                    lines,
                });
            }
            if let Some(action) = asked.act {
                if h.confirm == Some(action) {
                    host.asked.push(format!("{action:?}"));
                }
                h.confirm = Some(action);
            }
            if asked.branch {
                let hash = h.selected.as_ref().expect("a commit");
                repo.branch_at(&h.branch_name, hash).unwrap();
                h.branch_name.clear();
                read(h);
            }
            false
        })
    }

    #[test]
    fn a_commit_shows_its_message_its_files_and_their_changes() {
        let folder = Folder::with(&[("app.rs", "one\ntwo\nthree\n")]);
        let repo = project(&folder);
        let mut stage = history(&folder, repo);
        let commits = stage.view().commits.clone();
        let find = |subject: &str| {
            let c = commits.iter().find(|c| c.subject == subject);
            c.expect("the commit").clone()
        };
        let (start, login) = (find("Start the project"), find("Add the login page"));
        // Each commit: the names at it, its message, who, when, its hash.
        stage.assert_shows(&[
            "Write the notes",
            "main",
            "login",
            "v0.1",
            &format!("Nora Petit · 3 days ago  {}", find("Write the notes").short),
            &format!("Nora Petit · 5 days ago  {}", login.short),
            &format!("Nora Petit · 9 days ago  {}", start.short),
            "Pick a commit to see its files and changes.",
        ]);

        stage.click("Add the login page");
        stage.assert_shows(&[
            "It asks for the password twice.",
            "Nora Petit <nora@example.com>",
            &login.hash,
            &start.hash[..7],
            "Files: 2",
            "login.rs",
        ]);
        stage.click("app.rs");
        let texts = stage.texts();
        let at = |x: &str| texts.iter().position(|t| t.trim() == x);
        assert!(at("two").is_some() && at("two") < at("TWO"), "{texts:#?}");
        stage.assert_shows(&["−", "+", "three"]);

        // The link of its parent leads to it. It follows other texts on its
        // line: it is at the end of its place.
        let placed = stage.placed();
        let link = placed.iter().find(|(t, _)| *t == start.hash[..7]);
        let (_, place) = link.expect("the link of the parent");
        stage.click_at(place.right_center() - vec2(10.0, 0.0));
        assert_eq!(stage.view().selected.as_ref(), Some(&start.hash));
        stage.assert_shows(&["Files: 1", &start.hash]);
        stage.assert_hides(&["login.rs", "It asks for the password twice."]);

        // Only the commits that match.
        stage.view().find = "NOTES".into();
        stage.draw();
        stage.assert_shows(&["Write the notes"]);
        stage.assert_hides(&["Add the login page", &login.short]);
        stage.view().find = "signup".into();
        stage.draw();
        stage.assert_shows(&["No commit matches this search."]);
        stage.assert_hides(&["Write the notes"]);
    }

    #[test]
    fn a_branch_is_made_at_the_commit_chosen_and_undoing_it_asks_twice() {
        let folder = Folder::with(&[("app.rs", "one\ntwo\nthree\n")]);
        let repo = project(&folder);
        let mut stage = history(&folder, repo);
        stage.click("Start the project");
        stage.click("Create branch");
        assert_eq!(stage.view().commits[0].refs.len(), 1, "no name, no branch");
        stage.write("Name of a new branch here", "fix/start");
        stage.click("Create branch");
        stage.assert_shows(&["fix/start"]);
        let h = stage.view();
        let start = h.commits.iter().find(|c| c.subject == "Start the project");
        let made = Ref::Branch("fix/start".into(), true);
        assert!(start.expect("the commit").refs.contains(&made));
        assert!(!folder.0.join("notes.md").exists(), "it is checked out");

        stage.click("Revert this commit");
        stage.assert_shows(&["Click again to confirm"]);
        stage.assert_hides(&["Revert this commit"]);
        assert!(stage.host().asked.is_empty());
        stage.click("Click again to confirm");
        assert_eq!(stage.host().asked, ["Revert"]);
    }

    #[test]
    fn a_rebase_is_prepared_commit_by_commit_and_says_what_it_cannot_do() {
        use vyron_git::sequence::Action;
        let folder = Folder::with(&[("a.txt", "a\n")]);
        let repo = repository(&folder.0);
        commit(&folder.0, 9, "Start");
        for (name, message) in [
            ("b.txt", "Add the menu\n\nWith its icons."),
            ("c.txt", "Fix a typo"),
            ("d.txt", "Add the prices"),
        ] {
            std::fs::write(folder.0.join(name), message).unwrap();
            commit(&folder.0, 2, message);
        }
        let commits = repo.history(LIMIT, false).unwrap();
        let from = commits.iter().find(|c| c.subject == "Add the menu");
        let (hashes, base) = repo.rebase_range(&from.unwrap().hash).unwrap();
        let steps = hashes
            .into_iter()
            .map(|hash| {
                let c = commits.iter().find(|c| c.hash == hash).unwrap();
                PlanStep {
                    hash,
                    short: c.short.clone(),
                    subject: c.subject.clone(),
                    kind: Kind::Pick,
                    message: String::new(),
                }
            })
            .collect();
        let view = GitHistoryState {
            repo: Some(repo),
            plan: Some(Plan { base, steps }),
            ..Default::default()
        };
        let mut stage = Stage::with(Fake::on(&folder.0), view, |ui, h, host, t, colors| {
            let mut asked = Asked::default();
            plan(ui, h, t, colors, &mut asked);
            if asked.rebase {
                host.asked.push("rebase".into());
            }
            false
        });
        let order = |stage: &Stage<GitHistoryState>| -> Vec<String> {
            let named = ["Add the menu", "Fix a typo", "Add the prices"];
            let mut texts = stage.texts();
            texts.retain(|t| named.contains(&t.as_str()));
            texts
        };
        // What each commit becomes: the menu of a line is opened, a choice
        // made in it.
        let choose = |stage: &mut Stage<GitHistoryState>, line: usize, now: &str, kind: &str| {
            let short = stage.view().plan.as_ref().unwrap().steps[line]
                .short
                .clone();
            let placed = stage.placed();
            let y = placed
                .iter()
                .find(|(t, _)| *t == short)
                .unwrap()
                .1
                .center()
                .y;
            let near = |r: &egui::Rect| (r.center().y - y).abs() < 8.0;
            let menu = placed.iter().find(|(t, r)| t == now && near(r)).unwrap();
            stage.click_at(menu.1.center());
            stage.click(kind);
        };
        assert_eq!(
            order(&stage),
            ["Add the menu", "Fix a typo", "Add the prices"]
        );
        stage.assert_shows(&["Rewrite 3 commits"]);

        // The arrow of the first commit that goes down.
        stage.click(vyron_panel::icons::CHEVRON_DOWN);
        assert_eq!(
            order(&stage),
            ["Fix a typo", "Add the menu", "Add the prices"]
        );

        // Nothing above the first one to melt it into.
        choose(&mut stage, 0, "Pick", "Fixup");
        stage.assert_shows(&["The first commit kept has nothing to melt into"]);
        stage.click("Rewrite 3 commits");
        assert!(stage.host().asked.is_empty(), "it cannot run");

        choose(&mut stage, 0, "Fixup", "Drop");
        choose(&mut stage, 1, "Pick", "Reword");
        stage.assert_hides(&["The first commit kept has nothing to melt into"]);
        // Its whole message, ready to be written again.
        stage.write("With its icons.", "Add the main menu");
        choose(&mut stage, 2, "Pick", "Squash");
        stage.click("Rewrite 3 commits");
        assert_eq!(stage.host().asked, ["rebase"]);
        let steps = stage.view().plan.as_ref().unwrap().steps().unwrap();
        let actions: Vec<Action> = steps.into_iter().map(|s| s.action).collect();
        let reworded = Action::Reword("Add the main menu".into());
        assert_eq!(actions, [Action::Drop, reworded, Action::Squash]);

        stage.click("Cancel");
        assert!(stage.view().plan.is_none());
        stage.assert_hides(&["Add the prices"]);
    }
}
