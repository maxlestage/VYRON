//! The change, understood, in the Git view: what the next commit or the
//! branch touches (hot spots, code nobody knows any more, files without a
//! test, secrets) and what the score of the project would become
//! (`vyron_understand::change`).

use crate::health::words;
use crate::icons;
use crate::look::{Palette, mix};
use crate::modal::chip;
use crate::workbench::Workbench;
use egui::text::{LayoutJob, TextWrapping};
use egui::{Color32, FontId, Frame, Label, Margin, RichText, Sense, TextFormat, Ui, vec2};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use vyron_core::Strings;
use vyron_core::command::CommandId;
use vyron_core::i18n::fill;
use vyron_filesystem::exclude::Exclude;
use vyron_git::{GitError, Status};
use vyron_panel::task::{self, Task};
use vyron_tools::guardian::LAST_CHECKS;
use vyron_understand::change::{
    self, Around, History, Known, MOST_FILES, Reading, Scope, Tests, Touched, Understood,
};
use vyron_understand::covered;
use vyron_understand::habits;
use vyron_understand::health::{Kind, Step, grade};
use vyron_understand::last_check::LastCheck;

/// The files shown before the person asks for all of them.
const FIRST: usize = 6;

/// What a reading was asked about.
#[derive(Debug, Clone, PartialEq)]
struct Asked {
    root: PathBuf,
    scope: Scope,
    /// The state of the repository ([`vyron_git::Status::stamp`]).
    stamp: u64,
    /// The names left out of the project.
    exclude: Arc<Exclude>,
    /// What the tools shown knew: how many runs of the tests and when the
    /// last one was, when their lines were measured, how many dependencies
    /// and advisories.
    around: (usize, i64, i64, usize, usize),
}

/// What a reading ends with: nothing when it was told to stop.
type Answer = Result<Option<Reading>, GitError>;

/// The change understood, and its reading.
#[derive(Default)]
pub struct ChangeState {
    /// Whether the section is unfolded.
    pub open: bool,
    /// The person asked for the branch, not for the next commit.
    pub branch: bool,
    /// All the files are shown.
    all: bool,
    job: Option<(Asked, Task<Answer>)>,
    /// The last reading, and what it answers.
    read: Option<(Asked, Result<Reading, String>)>,
    /// The commits read, for the next reading.
    history: Option<Arc<History>>,
}

impl ChangeState {
    /// Whether a change is being read.
    pub fn reading(&self) -> bool {
        self.job.is_some()
    }

    /// Unfolds or folds the section; a reading that failed is tried again.
    fn unfold(&mut self, open: bool) {
        self.open = open;
        self.retry();
    }

    /// Forgets a reading that failed, for the next one.
    pub fn retry(&mut self) {
        if matches!(self.read, Some((_, Err(_)))) {
            self.read = None;
        }
    }

    /// The change shown, once read.
    pub fn change(&self) -> Option<&Understood> {
        let (_, read) = self.read.as_ref()?;
        read.as_ref().ok()?.change.as_ref()
    }
}

impl Workbench {
    /// Opens the Git view with the change understood.
    pub(crate) fn show_change(&mut self) {
        self.run(CommandId::ShowGit);
        self.git.change.unfold(true);
    }

    /// Reads the change aside when it is not the one read: called while
    /// the section is seen, so that nothing is read for nobody.
    fn change_tick(&mut self, status: &Status) {
        let Some(root) = self.explorer.tree.as_ref().map(|t| t.root().to_path_buf()) else {
            return;
        };
        let other = |asked: &Asked| asked.root != root;
        let state = &mut self.git.change;
        if state.read.as_ref().is_some_and(|(asked, _)| other(asked)) {
            // Another project: neither its branch nor its commits.
            let open = state.open;
            *state = ChangeState {
                open,
                ..ChangeState::default()
            };
        }
        // Nothing to commit: the branch is what is left to understand.
        let scope = if state.branch || status.files.is_empty() {
            Scope::Branch
        } else {
            Scope::Commit {
                staged: status.staged().count() > 0,
                amend: self.git.state.amend,
            }
        };
        let tests = &self.understand.test_radar.runs;
        let covered = self.understand.test_radar.covered().cloned();
        let guardian = &self.understand.guardian;
        let found = guardian
            .findings
            .as_ref()
            .filter(|_| guardian.root.as_ref() == Some(&root));
        let asked = Asked {
            root,
            scope,
            stamp: status.stamp,
            exclude: self.explorer.exclude.clone(),
            around: (
                tests.len(),
                tests.last().map_or(0, |r| r.at),
                covered.as_ref().map_or(0, |covered| covered.at),
                found.map_or(0, |f| f.latest.len()),
                found.map_or(0, |f| f.advisories.len()),
            ),
        };
        if state.read.as_ref().is_some_and(|(read, _)| *read == asked) {
            // Back to what is read: the reading of the rest stops.
            state.job = None;
            return;
        }
        if let Some((going, _)) = &state.job
            && going.root == asked.root
            && going.scope == asked.scope
        {
            // Files saved one after the other: it ends, then starts again.
            return;
        }
        // A commit, a stash, a switch of branch: the files are moving.
        if self.git.state.action_running() {
            return;
        }
        let exclude = asked.exclude.clone();
        let findings = found.cloned();
        let state = self.paths.as_ref().map(|p| p.state.clone());
        let project = self.identity_now(&asked.root);
        let history = self.git.change.history.clone();
        let root = asked.root.clone();
        let job = Task::spawn("vyron-change", &self.repaint, move |w| {
            let kept = state.zip(project.wait());
            let runs = kept.as_ref().and_then(|(state, project)| {
                let dir = state.with_file_name("test-radar");
                vyron_understand::test_radar::History::of_project(&dir, project)
                    .read()
                    .ok()
            });
            let last = kept.map(|(state, project)| {
                LastCheck::of_project(&state.with_file_name(LAST_CHECKS), &project)
            });
            let around = Around {
                findings,
                last,
                runs: runs.unwrap_or_default(),
                covered,
            };
            change::read(&root, &exclude, scope, around, history, w.stop_flag())
        });
        self.git.change.job = Some((asked, job));
    }

    /// Takes what the reading found.
    pub(crate) fn change_poll(&mut self) {
        let Some((asked, job)) = self.git.change.job.take() else {
            return;
        };
        let mut job = Some(job);
        let answer = task::take(&mut job, self, |t| t.gc_title);
        if let Some(job) = job {
            self.git.change.job = Some((asked, job));
            return;
        }
        let read = match answer {
            Some(Ok(Some(reading))) => {
                self.git.change.history = Some(reading.history.clone());
                Ok(reading)
            }
            Some(Err(e)) => Err(e.to_string()),
            // Lost (and said), or told to stop.
            Some(Ok(None)) | None => Err(String::new()),
        };
        // The branch has no commit of its own any more (pushed, merged,
        // another one): back to the next commit.
        if asked.scope == Scope::Branch && read.as_ref().is_ok_and(|r| r.fork.is_none()) {
            self.git.change.branch = false;
        }
        self.git.change.read = Some((asked, read));
    }
}

/// What the section asks the workbench to do.
#[derive(Default)]
struct Wanted {
    open: Option<(PathBuf, Option<usize>)>,
    command: Option<CommandId>,
}

/// The section of the Git view.
pub fn section(
    wb: &mut Workbench,
    ui: &mut Ui,
    status: &Status,
    t: &'static Strings,
    colors: &Palette,
) {
    header(wb, ui, t, colors);
    if !wb.git.change.open {
        ui.add_space(6.0);
        return;
    }
    wb.change_tick(status);
    let root = wb.explorer.tree.as_ref().map(|t| t.root().to_path_buf());
    let mut wanted = Wanted::default();
    let mut again = false;
    let left_out = wb.unread().text(t);
    let state = &mut wb.git.change;
    Frame::new()
        .fill(mix(colors.surface, colors.accent, 0.05))
        .corner_radius(8)
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            vyron_panel::unread::line(ui, left_out.as_deref(), colors);
            let read = state
                .read
                .as_ref()
                .filter(|(asked, _)| Some(&asked.root) == root.as_ref());
            let fork = read.and_then(|(_, r)| r.as_ref().ok()?.fork.clone());
            if let Some(fork) = &fork
                && !status.files.is_empty()
            {
                ui.horizontal_wrapped(|ui| {
                    ui.selectable_value(&mut state.branch, false, t.gc_commit);
                    ui.selectable_value(&mut state.branch, true, fill(t.gc_branch, &[&fork.from]))
                        .on_hover_text(fill(t.gc_branch_help, &[&fork.commits, &fork.from]));
                });
                ui.add_space(4.0);
            }
            // Of another scope, it is not what is asked.
            let on_branch = state.branch || status.files.is_empty();
            let read = read.filter(|(a, _)| (a.scope == Scope::Branch) == on_branch);
            match read {
                Some((_, Ok(reading))) => match &reading.change {
                    Some(c) => {
                        if on_branch
                            && status.files.is_empty()
                            && let Some(fork) = &fork
                        {
                            muted(ui, &fill(t.gc_branch, &[&fork.from]), colors);
                        }
                        show(ui, c, on_branch, &mut state.all, t, colors, &mut wanted);
                    }
                    // The files listed below are not of this folder.
                    None if reading.outside > 0 => {}
                    None => muted(ui, t.gc_nothing, colors),
                },
                Some((_, Err(e))) => {
                    if left_out.is_some() && !e.is_empty() {
                        // Git misses the versions of files that are online only.
                        muted(ui, t.oa_needs_all, colors);
                    } else if !e.is_empty() {
                        ui.add(Label::new(RichText::new(e).size(12.0).color(colors.error)).wrap());
                    }
                    ui.horizontal_wrapped(|ui| {
                        again = ui.small_button(t.ph_refresh).clicked();
                        // Without the branch, no tab leads back.
                        if state.branch
                            && !status.files.is_empty()
                            && ui.small_button(t.gc_commit).clicked()
                        {
                            state.branch = false;
                        }
                    });
                }
                _ => {}
            }
            if let Some((_, Ok(reading))) = read
                && reading.outside > 0
            {
                muted(ui, &fill(t.gc_outside, &[&reading.outside]), colors);
            }
            if again {
                state.retry();
            }
            if state.job.is_some() {
                ui.horizontal(|ui| {
                    crate::spinner::spinner(ui);
                    let text = if state.history.is_none() {
                        t.gc_reading_first
                    } else {
                        t.gc_reading
                    };
                    muted(ui, text, colors);
                });
            }
        });
    ui.add_space(8.0);
    if let (Some((file, line)), Some(root)) = (wanted.open, root) {
        match line {
            Some(line) => wb.open_at(root.join(file), line, 0),
            None => wb.open_path(root.join(file)),
        }
    } else if let Some(command) = wanted.command {
        wb.queue.push(command);
    }
}

/// The line that folds the section, with the score once read.
fn header(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    let open = wb.git.change.open;
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::click());
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, open, t.gc_title));
    let painter = ui.painter().with_clip_rect(rect);
    let fill_with = if r.hovered() || r.has_focus() {
        0.1
    } else {
        0.05
    };
    painter.rect_filled(rect, 6.0, mix(colors.surface, colors.text, fill_with));
    let icon = if open {
        icons::CHEVRON_DOWN
    } else {
        icons::CHEVRON_RIGHT
    };
    let middle = |x: f32| egui::pos2(rect.left() + x, rect.center().y);
    let left = egui::Align2::LEFT_CENTER;
    painter.text(
        middle(8.0),
        left,
        icon,
        FontId::proportional(12.0),
        colors.text_muted,
    );
    // Too long for the panel, it ends with `…`.
    let mut title = LayoutJob::simple_singleline(
        t.gc_title.to_owned(),
        FontId::proportional(13.0),
        colors.text,
    );
    title.wrap = TextWrapping::truncate_at_width(rect.width() - 34.0);
    let title = painter.layout_job(title);
    let at = middle(26.0) - vec2(0.0, title.size().y / 2.0);
    painter.galley(at, title, colors.text);
    if r.on_hover_text(t.gc_help).clicked() {
        wb.git.change.unfold(!open);
    }
}

fn muted(ui: &mut Ui, text: &str, colors: &Palette) {
    ui.add(Label::new(RichText::new(text).size(12.0).color(colors.text_muted)).wrap());
}

/// A [`chip`] that goes to the next line rather than out of the panel,
/// which would widen it.
fn wrapped_chip(ui: &mut Ui, text: &str, colour: Color32, colors: &Palette) {
    let font = FontId::proportional(11.0);
    let words = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font, colour)
        .size()
        .x;
    // The margins of a chip.
    if words + 12.0 > ui.available_size_before_wrap().x {
        ui.end_row();
    }
    chip(ui, text, colour, colors);
}

/// An icon in its colour, then a text, on as many lines as it takes.
fn fact(ui: &mut Ui, icon: &str, colour: Color32, text: &str, colors: &Palette) -> egui::Response {
    let mut job = LayoutJob::default();
    let font = FontId::proportional(12.0);
    job.append(icon, 0.0, TextFormat::simple(font.clone(), colour));
    job.append(text, 6.0, TextFormat::simple(font, colors.text_muted));
    let r = ui.add(Label::new(job).wrap());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text));
    r
}

/// The change: the score, what it adds, then its files.
fn show(
    ui: &mut Ui,
    c: &Understood,
    on_branch: bool,
    all: &mut bool,
    t: &'static Strings,
    colors: &Palette,
    wanted: &mut Wanted,
) {
    muted(
        ui,
        &fill(t.gc_count, &[&c.count(), &c.added, &c.removed]),
        colors,
    );
    if c.cut {
        muted(ui, &fill(t.gc_cut, &[&MOST_FILES]), colors);
    }
    ui.add_space(4.0);
    score(ui, c, t, colors, wanted);
    secrets(ui, c, on_branch, t, colors, wanted);
    usual(ui, c, t, colors, wanted);

    // The files: those to look at, then the others when asked.
    let notable = c.files.iter().filter(|f| f.stands_out()).count();
    let shown = if *all {
        c.files.len()
    } else {
        notable.min(FIRST)
    };
    for f in &c.files[..shown] {
        ui.add_space(6.0);
        touched(ui, f, t, colors, wanted);
    }
    ui.add_space(6.0);
    let quiet = c.files.len() - notable;
    if quiet > 0 && !*all {
        muted(ui, &fill(t.gc_quiet, &[&quiet]), colors);
    }
    if c.others > 0 {
        muted(ui, &fill(t.gc_others, &[&c.others]), colors);
    }
    if c.files.len() > notable.min(FIRST) {
        let label = if *all {
            t.gc_less.to_owned()
        } else {
            fill(t.gc_all, &[&c.files.len()])
        };
        if ui.small_button(label).clicked() {
            *all = !*all;
        }
    }
}

/// The score before and after, and what moves it.
fn score(ui: &mut Ui, c: &Understood, t: &'static Strings, colors: &Palette, wanted: &mut Wanted) {
    let (before, after) = (c.before.score, c.after.score);
    let words_of = |score: u8| {
        let letter = grade(score);
        (
            format!("{letter} {score}"),
            vyron_tools::grade_colour(letter, colors),
        )
    };
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.label(RichText::new(t.gc_score).strong().size(13.0));
        let (text, colour) = words_of(before);
        wrapped_chip(ui, &text, colour, colors);
        if before != after {
            ui.label(RichText::new("→").color(colors.text_muted));
            let (text, colour) = words_of(after);
            wrapped_chip(ui, &text, colour, colors);
        }
    })
    .response
    .on_hover_text(t.gc_score_help);
    if before == after && c.new_steps().next().is_none() && c.settled().next().is_none() {
        muted(ui, t.gc_score_same, colors);
    }
    let mut line = |ui: &mut Ui, step: &Step, sign: &str, colour: Color32| {
        let (title, advice) = words(step.kind, step.count, t);
        let text = format!("{sign}{}  {title}", step.kind.points());
        let label = Label::new(RichText::new(text).size(12.0).color(colour))
            .wrap()
            .sense(Sense::click());
        if ui.add(label).on_hover_text(advice).clicked() {
            wanted.command = Some(CommandId::ShowProjectHealth);
        }
    };
    for step in c.new_steps() {
        line(ui, step, "−", colors.error);
    }
    for step in c.settled() {
        line(ui, step, "+", colors.success);
    }
}

/// The secrets the change adds.
fn secrets(
    ui: &mut Ui,
    c: &Understood,
    on_branch: bool,
    t: &'static Strings,
    colors: &Palette,
    wanted: &mut Wanted,
) {
    if c.secrets.is_empty() {
        return;
    }
    ui.add_space(6.0);
    let title = fill(t.gc_secrets, &[&c.secrets.len()]);
    ui.label(RichText::new(title).strong().size(12.0).color(colors.error));
    // Committed, taking it out is not enough.
    let advice = if on_branch {
        words(Kind::Secrets, c.secrets.len(), t).1
    } else {
        t.gc_secrets_do
    };
    muted(ui, advice, colors);
    for s in c.secrets.iter().take(FIRST) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let place = format!("{}:{}", slash(&s.file), s.line + 1);
            if ui
                .link(RichText::new(place).monospace().size(12.0))
                .clicked()
            {
                wanted.open = Some((s.file.clone(), Some(s.line)));
            }
            muted(ui, &s.preview, colors);
            if !s.sure {
                wrapped_chip(ui, t.gc_maybe, colors.warning, colors);
            }
        });
    }
    if c.secrets.len() > FIRST {
        muted(ui, &fill(t.ph_more, &[&(c.secrets.len() - FIRST)]), colors);
    }
}

/// The files the change may have forgotten.
fn usual(ui: &mut Ui, c: &Understood, t: &'static Strings, colors: &Palette, wanted: &mut Wanted) {
    if c.usual.is_empty() {
        return;
    }
    ui.add_space(6.0);
    let title = fill(t.gc_usual, &[&c.usual.len()]);
    ui.label(
        RichText::new(title)
            .strong()
            .size(12.0)
            .color(colors.warning),
    )
    .on_hover_text(fill(t.gc_usual_help, &[&habits::LAST]));
    for u in c.usual.iter().take(FIRST) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let place = RichText::new(slash(&u.file)).size(12.0);
            if ui.link(place).clicked() {
                wanted.open = Some((u.file.clone(), None));
            }
            if u.waiting {
                wrapped_chip(ui, t.gc_usual_waiting, colors.warning, colors);
            }
        });
        // Its reason holds to it, not to the next one.
        ui.spacing_mut().item_spacing.y = 1.0;
        let often = fill(t.gc_usual_with, &[&u.times, &u.of, &name(&u.with)]);
        muted(ui, &often, colors);
        ui.add_space(4.0);
    }
    if c.usual.len() > FIRST {
        muted(ui, &fill(t.ph_more, &[&(c.usual.len() - FIRST)]), colors);
    }
}

/// The path with `/`.
fn slash(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

/// The name of a file, without its folders.
fn name(p: &Path) -> String {
    p.file_name()
        .map_or_else(|| slash(p), |n| n.to_string_lossy().into_owned())
}

/// A file of the change, and what is to be known of it.
fn touched(ui: &mut Ui, f: &Touched, t: &'static Strings, colors: &Palette, wanted: &mut Wanted) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let text = RichText::new(name(&f.file)).size(13.0);
        if f.gone {
            ui.label(text.strikethrough().color(colors.text_muted))
                .on_hover_text(slash(&f.file));
            muted(ui, t.gc_gone, colors);
        } else if ui.link(text).on_hover_text(slash(&f.file)).clicked() {
            wanted.open = Some((f.file.clone(), None));
        }
        muted(ui, &format!("+{} −{}", f.added, f.removed), colors);
    });
    if f.hot {
        let text = fill(t.gc_hot, &[&f.commits, &f.lines]);
        fact(ui, icons::FLAME, colors.warning, &text, colors);
    }
    match &f.known {
        Known::Fine => {}
        Known::Alone(who) => {
            let text = fill(t.gc_alone, &[who]);
            fact(ui, icons::PEOPLE, colors.accent, &text, colors);
        }
        Known::Lost(who) => {
            let text = fill(t.gc_lost, &[&who.join(", ")]);
            fact(ui, icons::PEOPLE, colors.error, &text, colors);
        }
    }
    let found = match &f.tests {
        Tests::NotAsked => None,
        Tests::Nothing => Some((colors.warning, t.gc_no_test.to_owned())),
        Tests::Found { own, files } => {
            let mut names: Vec<String> = Vec::new();
            if *own {
                names.push(t.gc_own_tests.to_owned());
            }
            names.extend(files.iter().take(2).map(|p| name(p)));
            if files.len() > 2 {
                names.push(format!("+{}", files.len() - 2));
            }
            Some((colors.success, fill(t.gc_tests, &[&names.join(", ")])))
        }
    };
    if let Some((colour, text)) = found {
        let r = fact(ui, icons::BEAKER, colour, &text, colors);
        let mut help = t.gc_tests_help.to_owned();
        if let Tests::Found { files, .. } = &f.tests {
            for file in files.iter().take(12) {
                help.push_str(&format!("\n{}", slash(file)));
            }
        }
        r.on_hover_text(help);
    }
    if let Some(ran) = &f.ran {
        let (colour, text) = if ran.never.is_empty() {
            (colors.success, t.gc_tried.to_owned())
        } else {
            let lines = covered::ranges(&ran.never, 6);
            let text = fill(t.gc_never, &[&ran.never.len(), &lines]);
            (colors.warning, text)
        };
        fact(ui, icons::BEAKER, colour, &text, colors).on_hover_text(t.gc_lines_help);
    }
}
