//! Where a workflow puts the project: the question before it goes, what is in
//! place, and the deliveries that went from here.
//!
//! A workflow that says its target starts from this question only. It shows
//! what would go, against what is there; the answer is worth for that, and
//! for nothing that changed meanwhile.

use super::past::{Kept, when};
use super::view::{back, framed, main_button};
use super::{Page as File, Part, WorkflowsState};
use egui::{Align, Color32, Frame, Label, Layout, Margin, RichText, ScrollArea, Ui, vec2};
use std::path::{Path, PathBuf};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_git::Repo;
use vyron_panel::host::Host;
use vyron_panel::icons;
use vyron_panel::look::{Palette, mix};
use vyron_panel::task::{self, Repaint, Task};
use vyron_understand::observatory::duration;
use vyron_workflow::{
    Deliveries, Delivery, Ended, FILE, How, Open, Over, Source, Target, There, Workflow,
};

/// The most commits named in the question.
const NAMED: usize = 200;

/// The height of a delivery in the list.
const ROW: f32 = 46.0;

/// What the person agreed to: this goes there, by this workflow.
#[derive(Clone)]
pub(super) struct Sending {
    pub(super) workflow: Workflow,
    target: Target,
    source: Source,
    /// Whether it goes back to what had been there.
    back: bool,
}

/// Why nothing went.
#[derive(Debug)]
pub(super) enum Not {
    /// The project is not as it was shown.
    Moved,
    /// Another window delivers there.
    Taken(String),
    /// It could not be noted.
    Unwritten(String),
}

impl Not {
    /// It in words.
    pub(super) fn said(&self, t: &Strings) -> String {
        match self {
            Not::Moved => t.dp_moved.to_owned(),
            Not::Taken(target) => fill(t.dp_taken, &[target]),
            Not::Unwritten(why) => fill(t.dp_unwritten, &[&t.plain(why)]),
        }
    }
}

impl Sending {
    /// What the steps are told.
    pub(super) fn told(&self) -> Vec<(String, String)> {
        self.source.told(&self.target)
    }

    /// Notes that it goes, just before its first step; or why it does not.
    /// `folder`: where the runs of the project are, when they are kept.
    pub(super) fn goes(&self, root: &Path, folder: Option<PathBuf>) -> Result<Option<Open>, Not> {
        // What goes back is not what is in the folder now.
        if !self.back && Source::of(root) != self.source {
            return Err(Not::Moved);
        }
        let Some(folder) = folder else {
            return Ok(None);
        };
        let open = Deliveries::new(folder).start(&self.target, &self.source, self.back);
        open.map(Some).map_err(|e| match e.kind() {
            std::io::ErrorKind::WouldBlock => Not::Taken(self.target.name.clone()),
            _ => Not::Unwritten(e.to_string()),
        })
    }
}

/// What would go, against what is there.
struct Look {
    source: Source,
    /// The commits that are not there yet, the last ones first.
    more: Vec<String>,
    /// How many commits that are there would be gone.
    less: usize,
}

impl Look {
    /// `to`: what it goes back to; what is in the folder without it.
    fn at(root: &Path, to: Option<Source>, there: Option<&Source>) -> Look {
        let source = to.unwrap_or_else(|| Source::of(root));
        let commits = |from: &Source, to: &Source| {
            let (Some(from), Some(to)) = (known(from), known(to)) else {
                return Vec::new();
            };
            let range = format!("{from}..{to}");
            let args = ["log", "--no-merges", "--format=%h %s", &range];
            let said = Repo::discover(root).and_then(|repo| repo.output(&args).ok());
            let said = String::from_utf8_lossy(&said.unwrap_or_default()).into_owned();
            said.lines().map(str::to_owned).collect()
        };
        Look {
            more: there.map_or_else(Vec::new, |there| commits(there, &source)),
            less: there.map_or(0, |there| commits(&source, there).len()),
            source,
        }
    }
}

/// The commit of what is kept in a file, if it is one: Git takes what starts
/// with a dash as something else.
fn known(source: &Source) -> Option<&str> {
    let commit = source.commit.as_deref()?;
    let is_one = commit.len() >= 40 && commit.bytes().all(|b| b.is_ascii_hexdigit());
    is_one.then_some(commit)
}

/// The question before the project goes somewhere.
pub(super) struct Page {
    workflow: Workflow,
    target: Target,
    /// What it goes back to.
    to: Option<Source>,
    /// What is in place, and how sure it is.
    there: Option<Delivery>,
    doubt: Option<Delivery>,
    /// Why what went before could not be read.
    unread: Option<String>,
    looking: Option<Task<Look>>,
    look: Option<Look>,
    /// Why nothing went the last time.
    pub(super) note: Option<String>,
}

/// What a click asks for.
pub(super) enum Click {
    Back,
    /// The person agrees.
    Send,
}

impl Page {
    fn new(
        (workflow, target): (Workflow, Target),
        to: Option<Source>,
        all: &[Delivery],
        root: &Path,
        repaint: &Repaint,
    ) -> Page {
        let there = There::of(all, &target.name);
        let (at, back) = (there.done.map(|one| one.source.clone()), to.clone());
        let root = root.to_path_buf();
        let look = move |_: &task::Worker<()>| Look::at(&root, back, at.as_ref());
        Page {
            looking: Some(Task::spawn("vyron-delivery", repaint, look)),
            there: there.done.cloned(),
            doubt: there.doubt.cloned(),
            workflow,
            target,
            to,
            look: None,
            unread: None,
            note: None,
        }
    }

    pub(super) fn is_busy(&self) -> bool {
        self.looking.is_some()
    }

    pub(super) fn poll(&mut self, host: &mut dyn Host) {
        if let Some(look) = task::take(&mut self.looking, host, |t| t.dp_list) {
            self.look = Some(look);
        }
    }

    /// What the person agrees to; nothing before it is shown.
    fn sending(&self) -> Option<Sending> {
        Some(Sending {
            workflow: self.workflow.clone(),
            target: self.target.clone(),
            source: self.look.as_ref()?.source.clone(),
            back: self.to.is_some(),
        })
    }
}

impl WorkflowsState {
    /// Shows what would go where this workflow puts the project; `to`: the
    /// delivery to go back to.
    pub(super) fn asks_to_send(&mut self, host: &mut dyn Host, to: Option<usize>) {
        let (Some(root), File::Read(all)) = (&self.root, &self.page) else {
            return;
        };
        let delivered = &self.kept.delivered;
        let both = match to {
            None => {
                let workflow = self.workflow();
                workflow.and_then(|w| Some((w.clone(), w.target.clone()?)))
            }
            Some(at) => delivered.get(at).and_then(|one| way_back(all, one)),
        };
        let to = to.and_then(|at| Some(delivered.get(at)?.source.clone()));
        if let Some(both) = both {
            self.sending = None;
            let mut page = Page::new(both, to, delivered, root, &host.repaint());
            page.unread.clone_from(&self.kept.undelivered);
            self.deliver = Some(page);
        }
    }

    /// The person agrees to what the question shows.
    pub(super) fn sends(&mut self, host: &mut dyn Host) {
        let Some(sending) = self.deliver.as_ref().and_then(Page::sending) else {
            return;
        };
        self.deliver = None;
        self.kept.seen = super::Seen::Now;
        self.chosen = Some(sending.workflow.id.clone());
        self.sending = Some(sending);
        // Whole, each time: what passed was for what is there already.
        self.start(host, Part::All, None);
        if !self.running() && self.given.is_none() {
            // Something kept it from starting: agreed to now, not later.
            self.sending = None;
        }
    }
}

/// The workflow that puts back what this delivery had put there, and where.
fn way_back(all: &[Workflow], one: &Delivery) -> Option<(Workflow, Target)> {
    let its = |w: &&Workflow| w.target.as_ref().is_some_and(|t| t.name == one.target);
    let target = all.iter().find(its)?.target.clone()?;
    let back = target.back.as_ref()?;
    let back = all.iter().find(|w| w.id == *back)?.clone();
    Some((back, target))
}

/// What goes, or went, in a few words: its tag and its commit.
fn what(source: &Source, t: &Strings) -> String {
    let named = match (&source.version, source.short()) {
        (Some(version), Some(commit)) => format!("{version} ({commit})"),
        (None, Some(commit)) => commit.to_owned(),
        _ => return t.dp_unknown.to_owned(),
    };
    match source.apart {
        0 => named,
        files => fill(t.dp_with, &[&named, &t.count(files)]),
    }
}

/// How a delivery ended: its sign, its words, its colour.
fn how(one: &Delivery, t: &Strings, colors: &Palette) -> (&'static str, String, Color32) {
    let took = duration(t, one.took.unwrap_or_default());
    match one.ended {
        Ended::Done => (icons::CHECK, fill(t.dp_e_done, &[&took]), colors.success),
        Ended::Failed => (icons::ERROR, fill(t.dp_e_failed, &[&took]), colors.error),
        Ended::Stopped => (icons::STOP, t.dp_e_stopped.to_owned(), colors.warning),
        Ended::Goes => (icons::PLAY, t.dp_e_goes.to_owned(), colors.accent),
        Ended::Cut => (icons::WARNING, t.dp_e_cut.to_owned(), colors.warning),
    }
}

/// What is in place, in words; and what makes it unsure.
fn state(
    (there, doubt): (Option<&Delivery>, Option<&Delivery>),
    unread: Option<&String>,
    t: &Strings,
    colors: &Palette,
) -> (String, Option<String>) {
    if let Some(why) = unread {
        return (String::new(), Some(fill(t.dp_unread, &[why])));
    }
    let said = there.map_or(t.dp_nothing.to_owned(), |one| {
        fill(t.dp_there, &[&what(&one.source, t), &when(one.at, t)])
    });
    let doubt = doubt.map(|one| {
        let (_, ended, _) = how(one, t, colors);
        fill(t.dp_doubt, &[&what(&one.source, t), &ended])
    });
    (said, doubt)
}

/// What a click on the band of a target asks for.
pub(super) enum Band {
    List,
}

/// Over the steps of a workflow that has a target: what is there.
pub(super) fn band(
    ui: &mut Ui,
    target: &Target,
    kept: &Kept,
    t: &Strings,
    colors: &Palette,
) -> Option<Band> {
    let mut clicked = None;
    let there = There::of(&kept.delivered, &target.name);
    let there = (there.done, there.doubt);
    let (said, doubt) = state(there, kept.undelivered.as_ref(), t, colors);
    ui.add_space(6.0);
    Frame::new()
        .fill(mix(colors.surface, colors.accent, 0.10))
        .corner_radius(8)
        .inner_margin(Margin::symmetric(10, 7))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                let text = (ui.available_width() - 230.0).max(160.0);
                ui.vertical(|ui| {
                    ui.set_width(text);
                    let name = fill(t.dp_target, &[&target.name]);
                    ui.add(Label::new(RichText::new(name).size(12.5).strong()).wrap());
                    ui.add(Label::new(RichText::new(said).size(12.5)).wrap());
                    if let Some(doubt) = doubt {
                        let doubt = RichText::new(doubt).size(12.0).color(colors.warning);
                        ui.add(Label::new(doubt).wrap());
                    }
                });
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    if ui.button(t.dp_list).clicked() {
                        clicked = Some(Band::List);
                    }
                    if let Some(address) = &target.address
                        && ui.button(t.dp_see).on_hover_text(address).clicked()
                    {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(address));
                    }
                });
            });
        });
    clicked
}

/// The question: what goes, against what is there.
pub(super) fn page(ui: &mut Ui, page: &Page, t: &Strings, colors: &Palette) -> Option<Click> {
    let mut clicked = None;
    let goes_back = page.to.is_some();
    ui.horizontal(|ui| {
        if back(ui, t) {
            clicked = Some(Click::Back);
        }
        let name = fill(t.dp_target, &[&page.target.name]);
        ui.add(Label::new(RichText::new(name).size(13.0).strong()).truncate());
    });
    let warns = |ui: &mut Ui, text: &str| {
        ui.add_space(4.0);
        let text = RichText::new(text).size(12.5).color(colors.warning);
        ui.add(Label::new(text).wrap());
    };
    if let Some(note) = &page.note {
        warns(ui, note);
    }
    ui.add_space(8.0);
    let there = (page.there.as_ref(), page.doubt.as_ref());
    let (said, doubt) = state(there, page.unread.as_ref(), t, colors);
    ui.add(Label::new(RichText::new(said).size(12.5).color(colors.text_muted)).wrap());
    if let Some(doubt) = doubt {
        warns(ui, &doubt);
    }
    let Some(look) = &page.look else {
        ui.add_space(8.0);
        vyron_panel::spinner::spinner(ui);
        return clicked;
    };
    ui.add_space(8.0);
    let ask = if goes_back { t.dp_ask_back } else { t.dp_ask };
    let ask = fill(ask, &[&what(&look.source, t), &page.target.name]);
    ui.add(Label::new(RichText::new(ask).size(16.0).strong()).wrap());
    if !look.source.subject.is_empty() {
        ui.add(Label::new(RichText::new(&look.source.subject).size(12.5)).truncate());
    }
    let there = page.there.as_ref().map(|one| &one.source);
    if look.source.commit.is_none() {
        warns(ui, t.dp_no_commit);
    } else if look.source.apart > 0 && !goes_back {
        warns(ui, &fill(t.dp_apart, &[&t.count(look.source.apart)]));
    } else if page.doubt.is_none() && there == Some(&look.source) {
        warns(ui, t.dp_same);
    }
    if look.less > 0 {
        warns(ui, &fill(t.dp_less, &[&t.count(look.less)]));
    }
    ui.add_space(8.0);
    let steps = page.workflow.steps.iter().filter(|step| step.is_here());
    let steps: Vec<&str> = steps.map(|step| &*step.name).collect();
    let steps = RichText::new(fill(t.dp_steps, &[&steps.join(" → ")])).size(12.5);
    ui.add(Label::new(steps).wrap());
    ui.add_space(10.0);
    let (icon, yes) = match goes_back {
        true => (icons::HISTORY, t.dp_yes_back),
        false => (icons::SEND, t.dp_yes),
    };
    if main_button(ui, icon, yes, colors.accent, colors) {
        clicked = Some(Click::Send);
    }
    if !look.more.is_empty() {
        ui.add_space(12.0);
        ui.label(RichText::new(fill(t.dp_more, &[&t.count(look.more.len())])).size(12.5));
        ui.add_space(4.0);
        framed(ui, colors, |ui| {
            let list = ScrollArea::vertical().id_salt("wf-goes");
            list.auto_shrink([false, true]).show(ui, |ui| {
                for commit in look.more.iter().take(NAMED) {
                    ui.add(Label::new(RichText::new(commit).size(12.0)).truncate());
                }
                if look.more.len() > NAMED {
                    ui.label("…");
                }
            });
        });
    }
    clicked
}

/// What a click in the list of the deliveries asks for.
pub(super) enum Listed {
    Back,
    /// Goes back to this one.
    To(usize),
    /// The ones ready to be added to the file.
    More,
    /// Whether to forget them all: asks, or not any more.
    Ask(bool),
    Forget,
}

/// The deliveries of the project, the last first.
pub(super) fn list(
    ui: &mut Ui,
    me: &WorkflowsState,
    t: &Strings,
    colors: &Palette,
) -> Option<Listed> {
    let mut clicked = None;
    let all = &me.kept.delivered;
    ui.horizontal(|ui| {
        if back(ui, t) {
            clicked = Some(Listed::Back);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if me.kept.asks {
                if ui.button(t.cancel).clicked() {
                    clicked = Some(Listed::Ask(false));
                }
                if ui.button(t.aj_erase).clicked() {
                    clicked = Some(Listed::Forget);
                }
                ui.label(RichText::new(t.dp_forget_sure).color(colors.warning));
                return;
            }
            if !all.is_empty() && ui.button(t.wf_forget).clicked() {
                clicked = Some(Listed::Ask(true));
            }
            if ui.button(t.dp_add).clicked() {
                clicked = Some(Listed::More);
            }
        });
    });
    ui.add_space(8.0);
    let muted = |ui: &mut Ui, text: &str| {
        let text = RichText::new(text).size(12.0).color(colors.text_muted);
        ui.add(Label::new(text).wrap());
    };
    if let Some(why) = &me.kept.undelivered {
        let why = RichText::new(fill(t.dp_unread, &[why])).color(colors.error);
        ui.add(Label::new(why).wrap());
        return clicked;
    }
    if all.is_empty() {
        muted(ui, t.dp_nothing);
        return clicked;
    }
    muted(ui, t.dp_here);
    let workflows = match &me.page {
        File::Read(workflows) => &workflows[..],
        _ => &[],
    };
    let goes_back = |one: &Delivery| way_back(workflows, one).is_some();
    if !all.iter().any(goes_back) {
        muted(ui, &fill(t.dp_back_how, &[&FILE]));
    }
    ui.add_space(8.0);
    ScrollArea::vertical()
        .id_salt("wf-deliveries")
        .auto_shrink([false, false])
        .show_rows(ui, ROW, all.len(), |ui, seen| {
            for at in seen {
                let one = &all[at];
                let there = There::of(all, &one.target);
                let is_there = there.done == Some(one) && there.doubt.is_none();
                // Once it is not sure what is there, the last good one is
                // worth going back to.
                let may = one.ended == Ended::Done && one.source.commit.is_some();
                let same = there.done.is_some_and(|there| there.source == one.source);
                let same = same && there.doubt.is_none();
                let may = may && !same && !me.running() && goes_back(one);
                if row(ui, one, is_there, may, t, colors) {
                    clicked = Some(Listed::To(at));
                }
            }
        });
    clicked
}

/// A delivery in the list; whether to go back to it.
fn row(
    ui: &mut Ui,
    one: &Delivery,
    is_there: bool,
    may: bool,
    t: &Strings,
    colors: &Palette,
) -> bool {
    let mut goes = false;
    let (icon, ended, color) = how(one, t, colors);
    let size = vec2(ui.available_width(), ROW);
    ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Center), |ui| {
        ui.set_min_height(ROW);
        if may {
            goes = ui.button(t.dp_back_to).clicked();
        }
        if is_there {
            let text = format!("{}  {}", icons::GLOBE, t.dp_is_there);
            ui.label(RichText::new(text).size(12.0).color(colors.success));
        }
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            ui.label(RichText::new(icon).color(color));
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                // Two lines, in the middle of the row like its sign.
                ui.add_space(6.0);
                let source = what(&one.source, t);
                let title = format!("{source} → {} · {}", one.target, when(one.at, t));
                ui.add(Label::new(RichText::new(title).size(13.0)).truncate());
                let back = one.back.then_some(t.dp_went_back);
                let subject = Some(&*one.source.subject).filter(|s| !s.is_empty());
                let said: Vec<&str> = [Some(&*ended), back, subject]
                    .into_iter()
                    .flatten()
                    .collect();
                let said = RichText::new(said.join(" · ")).size(11.5).color(color);
                ui.add(Label::new(said).truncate());
            });
        });
    });
    goes
}

/// The targets this workflow puts the project in, or back in.
pub(super) fn targets<'a>(all: &'a [Workflow], workflow: &'a Workflow) -> Vec<&'a Target> {
    if let Some(target) = &workflow.target {
        return vec![target];
    }
    let targets = all.iter().filter_map(|w| w.target.as_ref());
    let its = |t: &&Target| t.back.as_ref() == Some(&workflow.id);
    targets.filter(its).collect()
}

/// A note over the steps of a workflow that goes back.
pub(super) fn only_back(ui: &mut Ui, t: &Strings, colors: &Palette) {
    ui.add_space(4.0);
    let text = RichText::new(t.dp_only_back).size(12.0);
    ui.add(Label::new(text.color(colors.text_muted)).wrap());
}

/// How a delivery ended, by what came of its steps.
pub(super) fn ended(over: &Over) -> Ended {
    let broken = over.broken.and_then(|at| over.steps.get(at));
    match broken.map(|left| &left.how) {
        None if over.passed() => Ended::Done,
        Some(How::Stopped | How::Refused) => Ended::Stopped,
        _ => Ended::Failed,
    }
}

/// Says that the end of a delivery could not be noted.
pub(super) fn unended(host: &mut dyn Host, why: &str) {
    let t = host.strings();
    host.say(Level::Warn, fill(t.dp_unended, &[&t.plain(why)]));
}
