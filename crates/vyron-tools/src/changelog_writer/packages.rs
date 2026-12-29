//! The packages of a release given to others, on crates.io, npm or PyPI: what
//! would leave is made ready and shown, then, once the person said yes, the
//! tool of the language sends it in a terminal, where it asks for their
//! account.

use super::release::main;
use egui::{Button, CollapsingHeader, RichText, ScrollArea, Ui};
use std::path::Path;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_core::paths::real;
use vyron_git::Repo;
use vyron_panel::host::Host;
use vyron_panel::icons;
use vyron_panel::look::Palette;
use vyron_panel::task::{self, Task, Worker};
use vyron_platform_core::permission::{Actor, Answer, Wish, decide};
use vyron_understand::aside::Aside;
use vyron_understand::publishing::{
    self, Archive, NotReady, Package, Ready, Registry, commands, make_ready,
};
use vyron_understand::versions::of_tag;

/// What the folders of the archives are for: the start of their name.
const FOR: &str = "publish";

/// The archives whose files are shown at once: a longer one is opened.
const SHORT: usize = 40;

/// Whether the files of the project are those of the tag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Here {
    Yes,
    /// Another commit is here.
    Elsewhere,
    /// Git does not have some of them.
    Changed,
}

fn here(repo: &Repo, root: &Path, tag: &str) -> Here {
    let head = repo.head();
    if head.is_none() || head != repo.commit_of_tag(tag) {
        return Here::Elsewhere;
    }
    let (top, root) = (real(repo.root()), real(root));
    let inside = |path: &Path| top.join(path).starts_with(&root);
    match repo.status() {
        Ok(status) if !status.files.iter().any(|file| inside(&file.path)) => Here::Yes,
        _ => Here::Changed,
    }
}

/// A package, and whether the person wants it to leave.
struct Offered {
    package: Package,
    wanted: bool,
}

/// What the making ready gave.
struct Shown {
    aside: Aside,
    all: Vec<(Package, Result<Ready, NotReady>)>,
}

impl Shown {
    /// Those that are ready, when nothing stands in the way.
    fn ready(&self) -> Option<Vec<Ready>> {
        let one = |(_, said): &(Package, Result<Ready, NotReady>)| {
            let ready = said.as_ref().ok()?;
            let sent = Wish::Send {
                private: !ready.private.is_empty(),
                stays_here: false,
            };
            // Everyone will have it: there is no question, as there is for
            // what goes to one service.
            let may = decide(Actor::Tool, &sent, &[]) == Answer::Allowed;
            may.then(|| ready.clone())
        };
        self.all.iter().map(one).collect()
    }

    fn is_stopped(&self) -> bool {
        let mut all = self.all.iter();
        all.any(|(_, said)| *said == Err(NotReady::Stopped))
    }
}

/// How the making ready ended.
enum Said {
    /// The files are no longer those of the tag.
    Moved(Here),
    Shown(Shown),
    /// The system made no folder for them.
    Failed(String),
}

/// Where things are.
enum Step {
    /// The packages, for the person to choose.
    Choosing,
    /// Made ready: the package it is at.
    Making(Task<Said, String>, String),
    /// All that would leave, and the question.
    Asking(Shown),
    /// The terminal sends them.
    Sent,
}

pub(super) struct Packages {
    tag: String,
    version: String,
    looking: Option<Task<(Vec<Package>, Here)>>,
    offered: Vec<Offered>,
    here: Here,
    step: Step,
    /// Why there is nothing to show.
    failed: Option<String>,
    /// Whether the terminal has just taken them.
    left: bool,
}

/// What the person asked for.
pub(super) enum Asked {
    /// Read the project again.
    Look,
    /// Show what would leave.
    Show,
    Stop,
    Publish,
}

/// Where a package goes, before it is made ready.
fn place(package: &Package) -> String {
    let usual = match package.registry {
        Registry::Crates => "crates.io",
        Registry::Npm => "npm",
        Registry::PyPi => "PyPI",
    };
    let named = package.place.as_ref().map(|place| match package.registry {
        // A name of the settings of Cargo.
        Registry::Crates => place.clone(),
        // An address may hold a password: it is not shown.
        _ => publishing::place_of(place).unwrap_or_else(|| "?".to_owned()),
    });
    named.unwrap_or_else(|| usual.to_owned())
}

impl Packages {
    /// Reads the packages of this release; none when its tag has no number.
    pub(super) fn look(host: &dyn Host, root: &Path, tag: &str) -> Option<Packages> {
        let version = of_tag(tag)?;
        let repo = host.git_repo().filter(|_| host.is_whole())?;
        let (at, name, number) = (root.to_path_buf(), tag.to_owned(), version.clone());
        let work = move |_: &_| {
            let all = publishing::of_version(&at, &number);
            (all, here(&repo, &at, &name))
        };
        Some(Packages {
            tag: tag.to_owned(),
            version,
            looking: Some(Task::spawn("vyron-packages", &host.repaint(), work)),
            offered: Vec::new(),
            here: Here::Elsewhere,
            step: Step::Choosing,
            failed: None,
            left: false,
        })
    }

    /// Whether the release has some.
    pub(super) fn are_there(&self) -> bool {
        !self.offered.is_empty()
    }

    /// Whether the terminal has just taken them: said once.
    pub(super) fn was_sent(&mut self) -> bool {
        std::mem::take(&mut self.left)
    }

    pub(super) fn is_waited(&self) -> bool {
        self.looking.is_some() || matches!(self.step, Step::Making(..))
    }

    /// Takes what is over.
    pub(super) fn poll(&mut self, host: &mut dyn Host, root: &Path) {
        if let Some((all, here)) = task::take(&mut self.looking, host, |t| t.cw_title) {
            let left = |package: &Package| {
                let same = |one: &&Offered| one.package == *package;
                self.offered
                    .iter()
                    .find(same)
                    .is_some_and(|one| !one.wanted)
            };
            let offered = all.into_iter().map(|package| Offered {
                wanted: !left(&package),
                package,
            });
            self.offered = offered.collect();
            self.here = here;
        }
        let (mut work, mut at) = match std::mem::replace(&mut self.step, Step::Choosing) {
            Step::Making(work, at) => (work, at),
            other => {
                self.step = other;
                return;
            }
        };
        at = work.items().pop().unwrap_or(at);
        let mut work = Some(work);
        let said = task::take(&mut work, host, |t| t.cw_title);
        if let Some(work) = work {
            self.step = Step::Making(work, at);
            return;
        }
        let t = host.strings();
        let told = match said {
            None => None,
            Some(Said::Moved(here)) => {
                self.here = here;
                None
            }
            Some(Said::Failed(why)) => {
                let text = t.plain(&why);
                self.failed = Some(text.clone());
                Some((Level::Error, text))
            }
            // They asked for it: back to the choice.
            Some(Said::Shown(shown)) if shown.is_stopped() => None,
            Some(Said::Shown(shown)) => {
                let bad = shown.all.iter().find_map(|(package, said)| {
                    let why = said.as_ref().err()?;
                    Some(wrong(package, why, t))
                });
                self.step = Step::Asking(shown);
                Some(match bad {
                    Some(text) => (Level::Error, text),
                    None => (Level::Info, fill(t.pk_ready, &[&self.tag])),
                })
            }
        };
        host.run_over(root, told);
    }
    /// Makes ready those the person wants.
    fn show(&mut self, host: &mut dyn Host, root: &Path) {
        // Their tools run what the project holds.
        if self.is_waited() || !host.may_run(root) {
            return;
        }
        let Some(repo) = host.git_repo() else {
            return;
        };
        let wanted = self.offered.iter().filter(|one| one.wanted);
        let wanted: Vec<Package> = wanted.map(|one| one.package.clone()).collect();
        let Some(first) = wanted.first().map(|package| package.name.clone()) else {
            return;
        };
        self.failed = None;
        let (root, tag, version) = (root.to_path_buf(), self.tag.clone(), self.version.clone());
        let work = move |worker: &Worker<String>| {
            let now = here(&repo, &root, &tag);
            if now != Here::Yes {
                return Said::Moved(now);
            }
            Aside::sweep(FOR);
            let aside = match Aside::new(FOR) {
                Ok(aside) => aside,
                Err(why) => return Said::Failed(why.to_string()),
            };
            let (may, stop) = (|| !worker.stopped(), worker.stop_flag());
            let one = |package: Package| {
                worker.send(package.name.clone());
                let ready = match worker.stopped() {
                    true => Err(NotReady::Stopped),
                    false => make_ready(&package, &version, &root, &aside, &may, stop),
                };
                (package, ready)
            };
            let all = wanted.into_iter().map(one).collect();
            Said::Shown(Shown { aside, all })
        };
        let work = Task::spawn("vyron-packages", &host.repaint(), work);
        self.step = Step::Making(work, first);
    }

    /// Sends them: the person said yes.
    fn publish(&mut self, host: &mut dyn Host, root: &Path) {
        let Step::Asking(shown) = &self.step else {
            return;
        };
        let Some(ready) = shown.ready().filter(|ready| !ready.is_empty()) else {
            return;
        };
        if !host.may_run(root) {
            return;
        }
        let title = fill(host.strings().pk_run, &[&self.tag]);
        if host.run_here_in_terminal(root, title, &commands(&ready)) {
            // The terminal reads them.
            shown.aside.leave();
            self.step = Step::Sent;
            self.left = true;
        }
    }

    pub(super) fn act(&mut self, host: &mut dyn Host, root: &Path, asked: Asked) {
        match asked {
            Asked::Look => {
                if let Some(new) = Packages::look(host, root, &self.tag) {
                    let offered = std::mem::take(&mut self.offered);
                    *self = Packages { offered, ..new };
                }
            }
            Asked::Show => self.show(host, root),
            Asked::Stop => {
                if let Step::Making(work, _) = &self.step {
                    work.stop();
                }
            }
            Asked::Publish => self.publish(host, root),
        }
    }

    /// Draws where things are; gives what the person asked for.
    pub(super) fn draw(
        &mut self,
        ui: &mut Ui,
        t: &'static Strings,
        colors: &Palette,
    ) -> Option<Asked> {
        ui.add_space(8.0);
        match &self.step {
            Step::Choosing => self.draw_choice(ui, t, colors),
            Step::Making(work, at) => {
                ui.label(RichText::new(fill(t.pk_making, &[at])).color(colors.text));
                ui.add_space(4.0);
                let stop = ui.add_enabled(!work.stopping(), Button::new(t.bf_stop));
                stop.clicked().then_some(Asked::Stop)
            }
            Step::Asking(shown) => {
                let (asked, back) = shown.draw(ui, t, colors);
                if back {
                    self.step = Step::Choosing;
                }
                asked
            }
            Step::Sent => {
                let text = fill(t.pk_sent, &[&fill(t.pk_run, &[&self.tag])]);
                ui.label(RichText::new(text).color(colors.text));
                ui.add_space(4.0);
                ui.button(t.pk_again).clicked().then_some(Asked::Look)
            }
        }
    }

    fn draw_choice(&mut self, ui: &mut Ui, t: &'static Strings, colors: &Palette) -> Option<Asked> {
        ui.label(RichText::new(t.pk_intro).color(colors.text));
        ui.add_space(4.0);
        let below = 90.0;
        ScrollArea::vertical()
            .id_salt("vyron-packages")
            .max_height((ui.available_height() - below).max(80.0))
            .show(ui, |ui| {
                for one in &mut self.offered {
                    let name = &one.package.name;
                    let version = one.package.version.as_ref().unwrap_or(&self.version);
                    let text = format!("{name} {version}  ·  {}", place(&one.package));
                    ui.checkbox(&mut one.wanted, text);
                }
            });
        ui.add_space(8.0);
        let stands = match self.here {
            Here::Yes => None,
            Here::Elsewhere => Some(fill(t.pk_elsewhere, &[&self.tag])),
            Here::Changed => Some(t.pk_changed.to_owned()),
        };
        for why in stands.iter().chain(&self.failed) {
            ui.label(RichText::new(why).color(colors.warning));
        }
        let mut asked = None;
        ui.horizontal(|ui| {
            if stands.is_some() {
                let again = Button::new(t.pk_again);
                if ui.add_enabled(self.looking.is_none(), again).clicked() {
                    asked = Some(Asked::Look);
                }
                return;
            }
            let some = self.offered.iter().any(|one| one.wanted) && self.looking.is_none();
            let see = ui.add_enabled(some, main(icons::SEARCH, t.pk_see, colors));
            if see.on_hover_text(t.pk_see_hint).clicked() {
                asked = Some(Asked::Show);
            }
        });
        asked
    }
}

/// Why a package is not ready, in words.
fn wrong(package: &Package, why: &NotReady, t: &Strings) -> String {
    let why = match why {
        NotReady::Missing(program) => fill(t.nv_page_no_program, &[program]),
        NotReady::Failed(why) => t.plain(why),
        NotReady::Other(said) => fill(t.pk_other, &[said]),
        NotReady::Nowhere(said) => fill(t.pk_nowhere, &[said]),
        NotReady::Stopped => t.pk_stopped.to_owned(),
    };
    fill(t.pk_not_ready, &[&package.name, &why])
}

fn draw_archive(ui: &mut Ui, archive: &Archive, t: &Strings, colors: &Palette) {
    let bytes = archive.files.iter().filter_map(|file| file.size).sum();
    let count = fill(t.pk_files, &[&archive.files.len(), &t.size(bytes)]);
    let title = format!("{}  ·  {count}", archive.name);
    let height = ui.text_style_height(&egui::TextStyle::Body);
    CollapsingHeader::new(RichText::new(title).size(12.0))
        .id_salt(&archive.name)
        .default_open(archive.files.len() <= SHORT)
        .show(ui, |ui| {
            ScrollArea::vertical()
                .id_salt(("vyron-archive", &archive.name))
                .max_height(240.0)
                .auto_shrink([false, true])
                .show_rows(ui, height, archive.files.len(), |ui, rows| {
                    for file in &archive.files[rows] {
                        let size = file.size.map(|size| format!("  {}", t.size(size)));
                        let text = format!("{}{}", file.name, size.unwrap_or_default());
                        let text = RichText::new(text).monospace().size(12.0);
                        ui.add(egui::Label::new(text.color(colors.text_muted)).truncate());
                    }
                });
        });
}

impl Shown {
    /// Draws all that would leave, and the question; gives what the person
    /// asked for, and whether they go back.
    fn draw(&self, ui: &mut Ui, t: &'static Strings, colors: &Palette) -> (Option<Asked>, bool) {
        let ready = self.ready();
        let below = 80.0;
        ScrollArea::vertical()
            .id_salt("vyron-packages-shown")
            .auto_shrink([false, true])
            .max_height((ui.available_height() - below).max(120.0))
            .show(ui, |ui| {
                for (package, said) in &self.all {
                    let ready = match said {
                        Ok(ready) => ready,
                        Err(why) => {
                            let text = RichText::new(wrong(package, why, t));
                            ui.label(text.color(colors.error));
                            continue;
                        }
                    };
                    let title = format!("{} {}  ·  {}", package.name, ready.version, ready.place);
                    ui.label(RichText::new(title).color(colors.text).strong());
                    for name in &ready.private {
                        let text = fill(t.pk_private, &[name]);
                        ui.label(RichText::new(text).color(colors.error));
                    }
                    for (name, line) in &ready.secrets {
                        let text = fill(t.pk_secret, &[name, line]);
                        ui.label(RichText::new(text).color(colors.warning));
                    }
                    for archive in &ready.archives {
                        draw_archive(ui, archive, t, colors);
                    }
                    ui.add_space(6.0);
                }
            });
        ui.add_space(8.0);
        let mut asked = None;
        if let Some(ready) = &ready {
            let name = |one: &Ready| {
                let named = format!("{} {}", one.package.name, one.version);
                fill(t.pk_one, &[&named, &one.place])
            };
            let all: Vec<String> = ready.iter().map(name).collect();
            let question = fill(t.pk_ask, &[&all.join(", ")]);
            ui.label(RichText::new(question).color(colors.warning));
            ui.add_space(4.0);
        }
        let mut back = false;
        ui.horizontal(|ui| {
            let yes = main(icons::SEND, t.pk_yes, colors);
            if ui.add_enabled(ready.is_some(), yes).clicked() {
                asked = Some(Asked::Publish);
            }
            back = ui.button(t.cancel).clicked();
        });
        (asked, back)
    }
}

#[cfg(test)]
mod tests;
