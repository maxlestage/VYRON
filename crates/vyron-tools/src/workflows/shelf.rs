//! The files the steps made, version by version: looked at, compared,
//! checked, given back, made again, and cleaned.

use super::past::when;
use super::view::{back, ended, framed};
use egui::{
    Align, Button, CollapsingHeader, ComboBox, Frame, Label, Layout, Margin, RichText, ScrollArea,
    Sense, Ui,
};
use std::collections::HashMap;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use vyron_artifacts::{ArtifactId, Origin, Other, Shelf, Stands, Trouble, Version, What, compare};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_core::paths::readable;
use vyron_core::process::Who;
use vyron_filesystem::Exclude;
use vyron_filesystem::projects::Known;
use vyron_panel::host::Host;
use vyron_panel::look::{Palette, mix};
use vyron_panel::task::{self, Task};
use vyron_panel::{icons, spinner};
use vyron_workflow::{Again, Doing, FILE, Remade, Unmade, Workflow};

/// Where the versions of a project are, once it is known.
pub(crate) type Place = (PathBuf, Known);

/// Where those of this project are; none on a computer without a folder for
/// VYRON.
pub(crate) fn place(host: &mut dyn Host, root: &std::path::Path) -> Option<Place> {
    Some((host.kept_file("artifacts")?, host.project_now(root)))
}

/// Its shelf, for work on a thread.
pub(crate) fn shelf((dir, project): Place) -> Option<Shelf> {
    Some(Shelf::new(project.wait()?.file(&dir, "")))
}

/// What to say, and how much it matters.
type Word = (Level, String);

/// What a work gives: what to say, and what is there after it.
struct Read {
    done: Done,
    versions: Vec<Version>,
    damaged: usize,
}

/// What came out of a work.
#[derive(Default)]
struct Done {
    said: Option<Word>,
    /// The version made again without the steps before it, that may be asked
    /// for.
    more: Option<ArtifactId>,
}

impl From<Word> for Done {
    fn from(said: Word) -> Done {
        Done {
            said: Some(said),
            more: None,
        }
    }
}

/// What the person is asked about.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Sure {
    Delete(ArtifactId),
    Clean,
}

/// The page.
#[derive(Default)]
pub(super) struct Page {
    /// None until they were read; the last made first.
    versions: Option<Vec<Version>>,
    damaged: usize,
    /// The version shown: the last one made until then.
    chosen: Option<ArtifactId>,
    /// The one it is compared with: the one made before by its step until
    /// then.
    against: Option<ArtifactId>,
    sure: Option<Sure>,
    done: Done,
    /// What the version made again is at.
    doing: Option<String>,
    work: Option<Task<Option<Read>, String>>,
}

/// What was clicked.
pub(super) enum Click {
    Back,
    Stop,
    Choose(ArtifactId),
    Against(ArtifactId),
    Sure(bool),
    AskDelete(ArtifactId),
    AskClean,
    Hold(ArtifactId, bool),
    Check(ArtifactId),
    Copy(ArtifactId),
    /// Makes it again, with the steps before it or not.
    Again(ArtifactId, bool),
    Drop,
}

/// Why something was not done.
pub(crate) fn why(trouble: Trouble, t: &Strings) -> String {
    match trouble {
        // Nobody sees it.
        Trouble::Stopped => String::new(),
        Trouble::Unread(path) => fill(t.kf_unread, &[&readable(&path)]),
        Trouble::Moved(path) => fill(t.kf_moved, &[&readable(&path)]),
        Trouble::TooMuch(files, bytes) => fill(t.kf_too_much, &[&t.count(files), &t.size(bytes)]),
        Trouble::Altered(path) => fill(t.kf_altered, &[&path]),
        Trouble::Gone(path) => fill(t.kf_gone, &[&path]),
        Trouble::NotThere => t.kf_not_there.to_owned(),
        Trouble::Held => t.kf_held.to_owned(),
        Trouble::Disk(e) => fill(t.kf_failed, &[&t.plain(&e.to_string())]),
    }
}

impl Page {
    /// Opens it on this version, or on the last one made.
    pub(super) fn open(chosen: Option<ArtifactId>, place: Option<Place>, host: &dyn Host) -> Page {
        let mut page = Page {
            chosen,
            ..Page::default()
        };
        page.read(place, host);
        page
    }

    /// Shows this version.
    pub(super) fn look(&mut self, id: ArtifactId) {
        (self.chosen, self.against) = (Some(id), None);
        self.sure = None;
        self.done = Done::default();
    }

    /// Reads them again.
    pub(super) fn read(&mut self, place: Option<Place>, host: &dyn Host) {
        self.work(place, host, |_, _, _| Ok(Done::default()));
    }

    pub(super) fn is_busy(&self) -> bool {
        self.work.is_some()
    }

    /// Does this in the background, then reads what is there.
    fn work(
        &mut self,
        place: Option<Place>,
        host: &dyn Host,
        work: impl FnOnce(&Shelf, &task::Worker<String>, &Strings) -> Result<Done, Trouble>
        + Send
        + 'static,
    ) {
        let t = host.strings();
        let Some(place) = place else {
            self.versions = Some(Vec::new());
            self.done = (Level::Warn, t.kf_no_place.to_owned()).into();
            return;
        };
        let work = move |w: &task::Worker<String>| {
            let shelf = shelf(place)?;
            let done = work(&shelf, w, t).unwrap_or_else(|trouble| match trouble {
                Trouble::Stopped => Done::default(),
                trouble => (Level::Error, why(trouble, t)).into(),
            });
            let (versions, damaged) = shelf.all();
            Some(Read {
                done,
                versions,
                damaged,
            })
        };
        self.done = Done::default();
        self.doing = None;
        self.work = Some(Task::spawn("vyron-artifacts", &host.repaint(), work));
    }

    /// Takes what was read.
    pub(super) fn poll(&mut self, host: &mut dyn Host) {
        let was = self.work.is_some();
        if let Some(work) = &mut self.work {
            self.doing = work.items().pop().or(self.doing.take());
        }
        let read = task::take(&mut self.work, host, |t| t.kf_title).flatten();
        if let Some(read) = read {
            let gone = |id: &ArtifactId| !read.versions.iter().any(|v| v.id == *id);
            self.done = read.done;
            if self.chosen.as_ref().is_some_and(gone) {
                self.chosen = None;
                let said = host.strings().kf_not_there.to_owned();
                self.done.said.get_or_insert((Level::Warn, said));
            }
            self.against = self.against.filter(|id| !gone(id));
            (self.versions, self.damaged) = (Some(read.versions), read.damaged);
        } else if was && self.work.is_none() {
            // Lost: it was said.
            self.versions.get_or_insert_default();
        }
    }

    fn version(&self, id: ArtifactId) -> Option<&Version> {
        self.versions.iter().flatten().find(|v| v.id == id)
    }

    /// The version shown.
    fn shown(&self) -> Option<&Version> {
        let chosen = self.chosen.and_then(|id| self.version(id));
        chosen.or_else(|| self.versions.as_ref()?.first())
    }

    /// The one `version` is compared with.
    fn before(&self, version: &Version) -> Option<&Version> {
        let other = self.against.filter(|id| *id != version.id);
        if let Some(other) = other.and_then(|id| self.version(id)) {
            return Some(other);
        }
        let all = self.versions.as_ref()?;
        let at = all.iter().position(|v| v.id == version.id)?;
        let (its, made) = (version.last(), &all[at + 1..]);
        let same = |v: &&Version| {
            let mut made = v.made.iter();
            made.any(|made| made.workflow == its.workflow && made.step == its.step)
        };
        made.iter().find(same)
    }

    /// Does what was clicked.
    pub(super) fn clicked(&mut self, click: Click, root: &std::path::Path, host: &mut dyn Host) {
        let place = place(host, root);
        let cleaned = |cleaned: vyron_artifacts::Cleaned, t: &Strings| {
            let versions = t.count(cleaned.versions);
            let said = fill(t.kf_cleaned, &[&versions, &t.size(cleaned.bytes)]);
            Done::from((Level::Info, said))
        };
        match click {
            // Of the window.
            Click::Back => {}
            Click::Stop => {
                if let Some(work) = &self.work {
                    work.stop();
                }
            }
            Click::Choose(id) => self.look(id),
            Click::Against(id) => self.against = Some(id),
            Click::AskDelete(id) => self.sure = Some(Sure::Delete(id)),
            Click::AskClean => self.sure = Some(Sure::Clean),
            Click::Sure(yes) => match self.sure.take().filter(|_| yes) {
                Some(Sure::Delete(id)) => {
                    // Asked for: not said as a version that is missing.
                    self.chosen = None;
                    self.work(place, host, move |shelf, _, t| {
                        Ok(cleaned(shelf.forget(id)?, t))
                    });
                }
                Some(Sure::Clean) => {
                    self.chosen = None;
                    self.work(place, host, move |shelf, _, t| {
                        Ok(cleaned(shelf.clean(1)?, t))
                    });
                }
                None => {}
            },
            Click::Drop => self.work(place, host, move |shelf, _, t| {
                Ok(cleaned(shelf.drop_damaged()?, t))
            }),
            Click::Hold(id, yes) => {
                self.work(place, host, move |shelf, _, _| {
                    shelf.hold(id, yes)?;
                    Ok(Done::default())
                });
            }
            Click::Check(id) => {
                let Some(version) = self.version(id).cloned() else {
                    return;
                };
                let root = root.to_path_buf();
                self.work(place, host, move |shelf, w, t| {
                    let stop = w.stop_flag();
                    shelf.check(&version, stop)?;
                    let stands = Shelf::stands(&version, &root, stop)?;
                    let count = |how| t.count(stands.iter().filter(|s| **s == how).count());
                    let in_project = fill(
                        t.kf_project,
                        &[
                            &count(Stands::Same),
                            &count(Stands::Other),
                            &count(Stands::Gone),
                        ],
                    );
                    Ok((Level::Info, format!("{}\n{in_project}", t.kf_sound)).into())
                });
            }
            Click::Copy(id) => {
                if let Some(version) = self.version(id).cloned() {
                    self.copy(version, place, host);
                }
            }
            Click::Again(id, before) => {
                if let Some(version) = self.version(id).cloned() {
                    self.again(version, before, root, host);
                }
            }
        }
    }

    /// Saves a copy where the person says.
    fn copy(&mut self, version: Version, place: Option<Place>, host: &mut dyn Host) {
        let t = host.strings();
        // One file keeps its name; more are in a folder named after them all.
        let name = match &version.files[..] {
            [one] => one.path.rsplit('/').next().unwrap_or_default().to_owned(),
            _ => format!("{}-{}", version.last().step, version.id.short()),
        };
        let Some(to) = host.save_place(&name) else {
            return;
        };
        if host.is_unsaved(&to) {
            self.done = (Level::Warn, fill(t.fk_unsaved, &[&readable(&to)])).into();
            return;
        }
        self.work(place, host, move |shelf, w, t| {
            match shelf.give(&version, &to, w.stop_flag()) {
                Err(Trouble::Disk(e)) if e.kind() == ErrorKind::AlreadyExists => {
                    let said = fill(t.kf_exists, &[&readable(&to)]);
                    Ok((Level::Warn, said).into())
                }
                given => given.map(|()| (Level::Info, fill(t.kf_given, &[&readable(&to)])).into()),
            }
        });
    }

    /// Makes it again, in a folder aside, and says whether it is the same.
    fn again(
        &mut self,
        version: Version,
        before: bool,
        root: &std::path::Path,
        host: &mut dyn Host,
    ) {
        // Its commands are those of the project.
        if !host.may_run(root) {
            return;
        }
        let t = host.strings();
        if let Some(why) = t.no_shell_in(root) {
            self.done = (Level::Error, why).into();
            return;
        }
        let run = host.runs().enter(Who::Workflow, root);
        let exclude = Exclude::clone(&host.exclude());
        let (wall, root) = (host.wall(), root.to_path_buf());
        self.work(place(host, &root), host, move |shelf, w, t| {
            let what = Again {
                version: &version,
                shelf,
                root: &root,
                exclude: &exclude,
                may: &|| !run.told_to_stop(),
                wall: wall.as_deref(),
                before,
            };
            let made = vyron_workflow::again(&what, w.stop_flag(), &mut |doing| {
                if run.told_to_stop() {
                    w.stop_flag().store(true, Ordering::Relaxed);
                }
                match doing {
                    Doing::Copies => w.send(t.kf_copies.to_owned()),
                    Doing::Step(name) => w.send(name),
                    // Too many to be read.
                    Doing::Line(_) => {}
                }
            });
            match made {
                Ok(made) => Ok(remade(&version, &made, t)),
                Err(Unmade::Stopped) => Err(Trouble::Stopped),
                Err(why) => Ok((Level::Warn, unmade(&why, t)).into()),
            }
        });
    }
}

/// How many files, or names, are told in a message.
const TOLD: usize = 5;

/// The first of these names, and a sign when there are more.
fn some(names: &[String], all: usize) -> String {
    let told = names.iter().take(TOLD).map(String::as_str);
    let told = told.collect::<Vec<_>>().join(", ");
    match all > TOLD.min(names.len()) {
        true => format!("{told}…"),
        false => told,
    }
}

/// What to say of a version once it was made again.
fn remade(old: &Version, made: &Remade, t: &Strings) -> Done {
    if made.version.id == old.id {
        return (Level::Info, t.kf_remade_same.to_owned()).into();
    }
    let mut said = t.kf_remade_other.to_owned();
    let changes = compare(old, &made.version);
    for one in changes.iter().take(TOLD) {
        said += &format!("\n{} : {}", one.path, changed(&one.what, t));
    }
    if changes.len() > TOLD {
        said += "\n…";
    }
    if made.others.is_empty() {
        said += &format!("\n{}", t.kf_o_nothing);
    } else {
        said += &format!("\n{}", t.kf_others);
    }
    let unsaved = old.made.iter().rev().filter_map(|m| m.origin.as_ref());
    let unsaved = unsaved
        .map(|from| &*from.unsaved)
        .find(|names| !names.is_empty());
    let of = |command: &Option<String>| {
        let command = command.as_deref().map(|c| format!("`{c}`"));
        command.unwrap_or_else(|| t.kf_o_not_run.to_owned())
    };
    let version = |version: &Option<String>| match version {
        Some(version) => version.clone(),
        None => t.kf_unknown.to_owned(),
    };
    for other in &made.others {
        let other = match other {
            Other::Unsaved(all) => {
                let names = some(unsaved.unwrap_or_default(), *all);
                fill(t.kf_o_unsaved, &[&t.count(*all), &names])
            }
            Other::Command(step, then, now) => fill(t.kf_o_command, &[step, &of(then), &of(now)]),
            Other::Tool(name, then, now) => {
                fill(t.kf_o_tool, &[name, &version(then), &version(now)])
            }
            Other::System(then, now) => fill(t.kf_o_system, &[&system(then, t), &system(now, t)]),
        };
        said += &format!("\n• {other}");
    }
    Done {
        said: Some((Level::Warn, said)),
        more: made.more.then_some(old.id),
    }
}

/// Why it was not made again.
fn unmade(why: &Unmade, t: &Strings) -> String {
    match why {
        // Nobody sees it.
        Unmade::Stopped => String::new(),
        Unmade::NoCommit => t.kf_n_commit.to_owned(),
        Unmade::Gone(commit) => fill(t.kf_n_gone, &[&short(commit)]),
        Unmade::Busy => t.kf_n_busy.to_owned(),
        Unmade::NoCopy(why) => fill(t.kf_n_copy, &[&t.plain(why)]),
        Unmade::NoFile | Unmade::Faulty(_) => fill(t.kf_n_file, &[&FILE]),
        Unmade::NoStep(step) => fill(t.kf_n_step, &[&FILE, step]),
        Unmade::Elsewhere => t.kf_n_elsewhere.to_owned(),
        Unmade::Asks => t.kf_n_asks.to_owned(),
        Unmade::Key(name) => fill(t.kf_n_key, &[name]),
        Unmade::Broke(step, why) => fill(t.kf_n_broke, &[step, &ended(why, t)]),
    }
}

/// A commit as people name it.
fn short(commit: &str) -> &str {
    commit.get(..8).unwrap_or(commit)
}

/// The names of the steps, by their ids: those the file has now.
type Names<'a> = HashMap<(&'a str, &'a str), &'a str>;

fn step_of<'a>(version: &'a Version, names: &Names<'a>) -> &'a str {
    let last = version.last();
    let id = (&*last.workflow, &*last.step);
    names.get(&id).copied().unwrap_or(&last.step)
}

/// How a version is named to the person.
fn named(version: &Version, names: &Names, t: &Strings) -> String {
    let step = step_of(version, names);
    format!("{step} · {}", when(version.last().at, t))
}

/// What came out of the last work.
fn said(ui: &mut Ui, page: &Page, colors: &Palette) {
    let Some((level, said)) = &page.done.said else {
        return;
    };
    let color = match level {
        Level::Error => colors.error,
        Level::Warn => colors.warning,
        _ => colors.success,
    };
    ui.add(Label::new(RichText::new(said).size(12.5).color(color)).wrap());
    ui.add_space(4.0);
}

/// Shows the page.
pub(super) fn page(
    ui: &mut Ui,
    page: &Page,
    workflows: &[Workflow],
    t: &Strings,
    colors: &Palette,
) -> Option<Click> {
    let mut clicked = None;
    let muted = |text: &str| RichText::new(text).size(12.5).color(colors.text_muted);
    let names: Names = workflows
        .iter()
        .flat_map(|w| w.steps.iter().map(|s| ((&*w.id, &*s.id), &*s.name)))
        .collect();
    let all = page.versions.as_deref().unwrap_or_default();
    ui.horizontal(|ui| {
        if back(ui, t) {
            clicked = Some(Click::Back);
        }
        if !all.is_empty() {
            let size = t.size(Shelf::size(all));
            ui.label(muted(&fill(t.kf_all, &[&t.count(all.len()), &size])));
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if page.is_busy() {
                if ui.button(t.po_stop).clicked() {
                    clicked = Some(Click::Stop);
                }
                spinner::spinner(ui);
                if let Some(doing) = &page.doing {
                    ui.add(Label::new(muted(doing)).truncate());
                }
            } else if page.sure == Some(Sure::Clean) {
                clicked = sure(ui, t.kf_clean_sure, t.kf_clean, t, colors).or(clicked.take());
            } else if all.len() > 1 && ui.button(t.kf_clean).clicked() {
                clicked = Some(Click::AskClean);
            }
        });
    });
    if page.damaged > 0 {
        ui.horizontal(|ui| {
            let said = fill(t.kf_damaged, &[&t.count(page.damaged)]);
            ui.label(RichText::new(said).size(12.5).color(colors.error));
            let button = Button::new(t.kf_drop);
            if ui.add_enabled(!page.is_busy(), button).clicked() {
                clicked = Some(Click::Drop);
            }
        });
    }
    ui.add_space(8.0);
    let Some(version) = page.shown() else {
        said(ui, page, colors);
        // Until they are read, nothing says there is none.
        if page.versions.is_some() {
            ui.add(Label::new(muted(t.kf_none)).wrap());
        }
        return clicked;
    };
    let (width, height) = (ui.available_width(), ui.available_height());
    ui.horizontal_top(|ui| {
        let left = egui::vec2(width * 0.42, height);
        ui.allocate_ui_with_layout(left, Layout::top_down(Align::Min), |ui| {
            ui.set_width(left.x);
            ScrollArea::vertical()
                .id_salt("ws-versions")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for one in all {
                        let name = named(one, &names, t);
                        if row(ui, one, &name, one.id == version.id, t, colors) {
                            clicked = Some(Click::Choose(one.id));
                        }
                        ui.add_space(4.0);
                    }
                });
        });
        let right = egui::vec2(ui.available_width(), height);
        ui.allocate_ui_with_layout(right, Layout::top_down(Align::Min), |ui| {
            framed(ui, colors, |ui| {
                ui.set_min_size(ui.available_size());
                if let Some(click) = one(ui, page, version, &names, t, colors) {
                    clicked = Some(click);
                }
            });
        });
    });
    clicked
}

/// A question, and its two answers, from the right.
fn sure(ui: &mut Ui, asks: &str, yes: &str, t: &Strings, colors: &Palette) -> Option<Click> {
    let mut clicked = None;
    if ui.button(t.cancel).clicked() {
        clicked = Some(Click::Sure(false));
    }
    if ui.button(yes).clicked() {
        clicked = Some(Click::Sure(true));
    }
    let asks = RichText::new(asks).size(12.5).color(colors.warning);
    ui.add(Label::new(asks).wrap());
    clicked
}

/// A version in the list; whether it was clicked.
fn row(
    ui: &mut Ui,
    version: &Version,
    title: &str,
    looked: bool,
    t: &Strings,
    colors: &Palette,
) -> bool {
    let names: Vec<&str> = version.files.iter().take(4).map(|f| &*f.path).collect();
    let mut said = format!("{} · {}", t.size(version.size()), names.join(", "));
    if version.held {
        said = format!("{} · {said}", t.kf_held);
    }
    let ground = match looked {
        true => mix(colors.surface, colors.accent, 0.14),
        false => colors.background,
    };
    let drawn = Frame::new()
        .fill(ground)
        .corner_radius(8)
        .inner_margin(Margin::symmetric(10, 7))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (icon, color) = match version.held {
                    true => (icons::PINNED, colors.accent),
                    false => (icons::ARCHIVE, colors.text_muted),
                };
                ui.label(RichText::new(icon).color(color));
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.add(Label::new(RichText::new(title).size(13.0)).truncate());
                    let said = RichText::new(said).size(11.5).color(colors.text_muted);
                    ui.add(Label::new(said).truncate());
                });
            });
        });
    let id = ui.scope_id().with(("ws-version", version.id));
    let click = ui.interact(drawn.response.rect, id, Sense::click());
    click
        .widget_info(|| egui::WidgetInfo::selected(egui::Role::ListBoxOption, true, looked, title));
    click.clicked()
}

/// The version shown: what it is, what can be done with it, and what changed.
fn one(
    ui: &mut Ui,
    page: &Page,
    version: &Version,
    names: &Names,
    t: &Strings,
    colors: &Palette,
) -> Option<Click> {
    let mut clicked = None;
    let muted = |text: &str| RichText::new(text).size(12.0).color(colors.text_muted);
    let title = named(version, names, t);
    ui.add(Label::new(RichText::new(title).size(13.0).strong()).truncate());
    let files = fill(
        t.kf_files,
        &[&t.count(version.files.len()), &t.size(version.size())],
    );
    ui.label(muted(&files));
    let print = fill(t.kf_print, &[&version.id.short()]);
    ui.label(muted(&print))
        .on_hover_text(version.id.to_string());
    if version.made.len() > 1 {
        let first = when(version.made[0].at, t);
        ui.label(muted(&fill(t.kf_made, &[&version.made.len(), &first])));
    }
    ui.add_space(6.0);
    ui.add_enabled_ui(!page.is_busy(), |ui| {
        let mut held = version.held;
        let hold = ui.checkbox(&mut held, t.kf_hold);
        if hold.on_hover_text(t.kf_hold_why).changed() {
            clicked = Some(Click::Hold(version.id, held));
        }
        ui.add_space(4.0);
        if page.sure == Some(Sure::Delete(version.id)) {
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                let asks = RichText::new(t.kf_delete_sure).size(12.5);
                ui.add(Label::new(asks.color(colors.warning)).wrap());
                ui.horizontal(|ui| {
                    if ui.button(t.kf_delete).clicked() {
                        clicked = Some(Click::Sure(true));
                    }
                    if ui.button(t.cancel).clicked() {
                        clicked = Some(Click::Sure(false));
                    }
                });
            });
            return;
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button(t.kf_copy).clicked() {
                clicked = Some(Click::Copy(version.id));
            }
            if ui.button(t.kf_check).clicked() {
                clicked = Some(Click::Check(version.id));
            }
            let from = version.made.iter().filter_map(|made| made.origin.as_ref());
            let known = from.into_iter().any(|from| from.commit.is_some());
            let again = ui.add_enabled(known, Button::new(t.kf_again));
            let again = again.on_disabled_hover_text(t.kf_n_commit);
            if again.on_hover_text(t.kf_again_why).clicked() {
                clicked = Some(Click::Again(version.id, false));
            }
            // The person keeps it: they say otherwise first.
            let delete = Button::new(t.kf_delete);
            if ui.add_enabled(!version.held, delete).clicked() {
                clicked = Some(Click::AskDelete(version.id));
            }
        });
    });
    // Under the buttons: they stay under the pointer.
    ui.add_space(4.0);
    said(ui, page, colors);
    if page.done.more == Some(version.id) {
        let more = ui.button(t.kf_more).on_hover_text(t.kf_more_why);
        if more.clicked() {
            clicked = Some(Click::Again(version.id, true));
        }
    }
    ui.add_space(8.0);
    let before = page.before(version);
    if let Some(id) = against(ui, page, version, before, (names, t), colors) {
        clicked = Some(Click::Against(id));
    }
    ui.add_space(4.0);
    ScrollArea::vertical()
        .id_salt("ws-files")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            match before {
                Some(before) => changes(ui, before, version, t, colors),
                None => {
                    for file in &version.files {
                        line(ui, &file.path, &t.size(file.size), colors);
                    }
                }
            }
            CollapsingHeader::new(RichText::new(t.kf_from).size(12.5))
                .id_salt("ws-from")
                .default_open(true)
                .show(ui, |ui| from(ui, version, names, t, colors));
        });
    clicked
}

/// Where the version shown comes from: what was written down the last time it
/// was.
fn from(ui: &mut Ui, version: &Version, names: &Names, t: &Strings, colors: &Palette) {
    let mut says = |text: &str| {
        let text = RichText::new(text).size(12.0).color(colors.text_muted);
        ui.add(Label::new(text).wrap());
        ui.add_space(2.0);
    };
    let mut made = version.made.iter().rev();
    let known = made.find_map(|made| Some((made, made.origin.as_ref()?)));
    let Some((made, origin)) = known else {
        return says(t.kf_no_origin);
    };
    says(&commit(origin, t));
    if !origin.commands.is_empty() {
        says(t.kf_commands);
    }
    for ran in &origin.commands {
        let name = names.get(&(&*made.workflow, &*ran.step));
        says(&format!(
            "• {} : {}",
            name.unwrap_or(&&*ran.step),
            ran.command
        ));
    }
    if !origin.tools.is_empty() {
        says(t.kf_tools);
    }
    for tool in &origin.tools {
        let version = tool.version.as_deref().unwrap_or(t.kf_unknown);
        says(&format!("• {} : {version}", tool.name));
    }
    says(&fill(t.kf_system, &[&system(&origin.system, t)]));
}

/// Where it was made, as the person reads it.
fn system(name: &str, t: &Strings) -> String {
    match name.strip_prefix("container ") {
        Some(id) => format!("{} {id}", t.cn_chip),
        None => name.to_owned(),
    }
}

/// Its commit, and what was not in it.
fn commit(origin: &Origin, t: &Strings) -> String {
    let Some(commit) = origin.commit.as_deref().map(short) else {
        return t.kf_no_commit.to_owned();
    };
    match origin.unsaved_in_all {
        0 => fill(t.kf_commit, &[&commit]),
        all => {
            let names = some(&origin.unsaved, all);
            fill(t.kf_commit_and, &[&commit, &t.count(all), &names])
        }
    }
}

/// The version to compare with; the one just chosen.
fn against(
    ui: &mut Ui,
    page: &Page,
    version: &Version,
    before: Option<&Version>,
    (names, t): (&Names, &Strings),
    colors: &Palette,
) -> Option<ArtifactId> {
    let mut chosen = None;
    let name = |v: &Version| named(v, names, t);
    let others = page.versions.iter().flatten();
    let others: Vec<&Version> = others.filter(|v| v.id != version.id).collect();
    if others.is_empty() {
        ui.label(
            RichText::new(t.kf_first)
                .size(12.0)
                .color(colors.text_muted),
        );
        return None;
    }
    ui.horizontal(|ui| {
        let said = ui.label(RichText::new(t.kf_against).size(12.5));
        let shown = before.map(name).unwrap_or_default();
        ComboBox::from_id_salt("ws-against")
            .selected_text(RichText::new(&shown).size(12.5))
            .width((ui.available_width() - 8.0).min(340.0))
            .show_ui(ui, |ui| {
                for one in others {
                    let is = before.is_some_and(|b| b.id == one.id);
                    if ui.selectable_label(is, name(one)).clicked() {
                        chosen = Some(one.id);
                    }
                }
            })
            .response
            .labelled_by(said.id);
    });
    chosen
}

/// What changed between two versions.
fn changes(ui: &mut Ui, old: &Version, new: &Version, t: &Strings, colors: &Palette) {
    let all = compare(old, new);
    if all.is_empty() {
        ui.label(RichText::new(t.kf_same).size(12.5).color(colors.text_muted));
    }
    for one in &all {
        line(ui, &one.path, &changed(&one.what, t), colors);
    }
}

/// A change, in words.
fn changed(what: &What, t: &Strings) -> String {
    match *what {
        What::Added(size) => fill(t.kf_added, &[&t.size(size)]),
        What::Gone(size) => fill(t.kf_removed, &[&t.size(size)]),
        What::Changed(old, new) => {
            let (old, new) = (t.size(old), t.size(new));
            match old == new {
                true => fill(t.kf_changed_inside, &[&new]),
                false => fill(t.kf_changed, &[&old, &new]),
            }
        }
        What::Runs(true) => t.kf_runs.to_owned(),
        What::Runs(false) => t.kf_runs_not.to_owned(),
    }
}

/// A file, and what there is to say of it.
fn line(ui: &mut Ui, path: &str, said: &str, colors: &Palette) {
    ui.add(Label::new(RichText::new(path).monospace().size(12.0)).wrap());
    let said = RichText::new(said).size(11.5).color(colors.text_muted);
    ui.add(Label::new(said).wrap());
    ui.add_space(4.0);
}
