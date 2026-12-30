//! The page of Project Graph on the parts of the project: what they are
//! worth, what would make them simpler and what that would give, and what
//! changed since a version that Git keeps; and the rules the project gives
//! itself, with what breaks them.

use super::{flows, place};
use egui::{Checkbox, ComboBox, Grid, Label, RichText, ScrollArea, Ui, vec2};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_panel::host::Host;
use vyron_panel::look::Palette;
use vyron_panel::task::{self, Task};
use vyron_understand::architecture::{Architecture, Change, Difference, Measures, Version};
use vyron_understand::code::{Apart, Code, Flow, Group};
use vyron_understand::graph::Graph;
use vyron_understand::rules::{self, Fault, Judged, Rules, Wrong};

/// The most lines shown of a list.
const MOST: usize = 8;

/// What was read of the project as it is.
struct Now {
    one: Arc<Architecture>,
    measures: Measures,
    changes: Vec<Change>,
    /// The versions it can be compared with.
    versions: Vec<Version>,
    /// Why Git is not read, though the project has some.
    git_waits: Option<String>,
    /// The rules of the project, when it has some, or what is wrong in them.
    kept: Option<Result<Kept, Fault>>,
}

/// The rules of the project, and what they say of it.
struct Kept {
    rules: Rules,
    judged: Judged,
}

impl Kept {
    fn read(root: &Path, files: &Graph) -> Option<Result<Kept, Fault>> {
        let rules = match Rules::load(root) {
            Ok(rules) => rules?,
            Err(fault) => return Some(Err(fault)),
        };
        let judged = rules.check(root, files);
        Some(Ok(Kept { rules, judged }))
    }
}

/// A version compared, or what Git says of it.
type Compared = Result<(Measures, Difference), String>;

/// The page: what was read, what is ticked, what it is compared with.
#[derive(Default)]
pub struct Parts {
    /// Whether it is shown, in the place of the drawing.
    pub open: bool,
    now: Option<Now>,
    now_job: Option<Task<Now>>,
    /// The files that do several things, once the code is read.
    pub(super) apart: Vec<Apart>,
    /// The types that go from one part to another, and what is looked for
    /// among them.
    pub(super) flows: Vec<Flow>,
    wanted: String,
    /// Which changes are ticked.
    ticked: Vec<bool>,
    /// What those ticked would give, and which these were.
    after: Option<Measures>,
    after_job: Option<Task<Measures>>,
    /// Those of `after`, or of the work that reads it.
    asked: Vec<bool>,
    version: Option<Version>,
    compared: Option<Compared>,
    compared_job: Option<Task<Compared>>,
    /// The first rules of the project are to be written, then opened.
    write: bool,
    pub(super) written: bool,
}

impl Parts {
    /// Whether something is being read for it.
    pub fn reading(&self) -> bool {
        self.now_job.is_some() || self.after_job.is_some() || self.compared_job.is_some()
    }

    /// The project is read again: what was found is no longer sure.
    pub(super) fn read_again(&mut self) {
        *self = Parts {
            open: self.open,
            version: self.version.take(),
            wanted: std::mem::take(&mut self.wanted),
            ..Parts::default()
        };
    }

    /// Stops the works of the page: it is closed.
    pub(super) fn stop(&mut self) {
        (self.now_job, self.after_job, self.compared_job) = (None, None, None);
        self.asked.clear();
    }

    /// Reads what the page shows and does not have yet, when it is open.
    pub(super) fn poll(&mut self, files: Option<&Graph>, host: &mut dyn Host) {
        let title = |t: &'static Strings| t.ar_title;
        if let Some(now) = task::take(&mut self.now_job, host, title) {
            self.ticked = vec![false; now.changes.len()];
            self.asked = self.ticked.clone();
            // The version chosen may be gone.
            self.version.take_if(|one| !now.versions.contains(one));
            self.now = Some(now);
        }
        if let Some(after) = task::take(&mut self.after_job, host, title) {
            self.after = Some(after);
        }
        if let Some(compared) = task::take(&mut self.compared_job, host, title) {
            self.compared = Some(compared);
        }
        if std::mem::take(&mut self.write) {
            self.write_rules(host);
        }
        if !self.open {
            return;
        }
        let repaint = host.repaint();
        let git_waits = host.git_waits();
        // The folder was trusted since.
        self.now.take_if(|now| now.git_waits != git_waits);
        let Some(now) = &self.now else {
            if let (None, Some(files)) = (&self.now_job, files) {
                let (files, repo) = (files.clone(), host.git_repo());
                let root = host.root();
                let read = move |_: &task::Worker<()>| {
                    let one = Architecture::of(&files);
                    Now {
                        kept: root.and_then(|root| Kept::read(&root, &files)),
                        measures: one.measures(),
                        changes: one.changes(),
                        versions: repo.map(|repo| Version::all(&repo)).unwrap_or_default(),
                        one: Arc::new(one),
                        git_waits,
                    }
                };
                self.now_job = Some(Task::spawn("vyron-parts", &repaint, read));
            }
            return;
        };
        if self.asked != self.ticked {
            self.asked = self.ticked.clone();
            (self.after, self.after_job) = (None, None);
            if self.ticked.contains(&true) {
                let one = now.one.clone();
                let ticked = now.changes.iter().zip(&self.ticked);
                let ticked = ticked.filter(|(_, ticked)| **ticked);
                let changes: Vec<Change> = ticked.map(|(change, _)| change.clone()).collect();
                let read = move |_: &task::Worker<()>| one.with(&changes).measures();
                self.after_job = Some(Task::spawn("vyron-parts-after", &repaint, read));
            }
        }
        if let (Some(version), None, None) = (&self.version, &self.compared, &self.compared_job)
            && let (Some(root), Some(repo)) = (host.root(), host.git_repo())
        {
            let (one, version, exclude) = (now.one.clone(), version.clone(), host.exclude());
            let read = move |w: &task::Worker<()>| {
                let before = version.read(&repo, &root, &exclude, w.stop_flag())?;
                Ok((before.measures(), one.since(&before)))
            };
            self.compared_job = Some(Task::spawn("vyron-parts-before", &repaint, read));
        }
    }
}

impl Parts {
    /// Writes the first rules of the project: only what explains them.
    fn write_rules(&mut self, host: &mut dyn Host) {
        let t = host.strings();
        let Some(root) = host.root() else {
            return;
        };
        let path = root.join(rules::FILE);
        if host.keeps_from_writing(&path) {
            return;
        }
        let mut door = host.door(&root);
        let folder = path.parent().map_or(Ok(()), |folder| door.folder(folder));
        // Never in the place of one written meanwhile.
        let done = folder.and_then(|()| door.create(&path, t.ar_rules_first.as_bytes()));
        host.changed(door.close());
        match done {
            Ok(()) => self.written = true,
            Err(e) => {
                let why = t.plain(&e.to_string());
                host.say(Level::Error, fill(t.file_error, &[&rules::FILE, &why]));
            }
        }
    }
}

/// What is wrong in the file of the rules.
fn wrong(what: &Wrong, t: &Strings) -> String {
    match what {
        Wrong::Unread(why) => why.clone(),
        Wrong::Format => t.ar_fault_format.to_owned(),
        Wrong::NeverOrOnly => t.ar_fault_never_or_only.to_owned(),
        Wrong::Place(place) => fill(t.ar_fault_place, &[place]),
    }
}

/// The rules of the project. Gives the file to open; `write` is set when the
/// person wants the first ones.
fn kept(
    ui: &mut Ui,
    kept: Option<&Result<Kept, Fault>>,
    write: &mut bool,
    t: &'static Strings,
    colors: &Palette,
) -> Open {
    let small = |text: String, color| RichText::new(text).size(12.5).color(color);
    let count = match kept {
        Some(Ok(kept)) => kept.rules.all.len(),
        _ => 0,
    };
    let title = fill(t.ar_rules, &[&t.count(count)]);
    ui.add(Label::new(RichText::new(title).size(13.5).strong()).truncate());
    let mut open = None;
    let file = || Some((PathBuf::from(rules::FILE), None));
    let kept = match kept {
        None => {
            let none = small(fill(t.ar_rules_none, &[&rules::FILE]), colors.text_muted);
            ui.add(Label::new(none).wrap());
            *write |= ui.button(t.ar_rules_write).clicked();
            return None;
        }
        Some(Err(fault)) => {
            let why = wrong(&fault.what, t);
            let said = fill(t.ar_rules_fault, &[&rules::FILE, &fault.line, &why]);
            ui.add(Label::new(small(said, colors.error)).wrap());
            if ui.link(fill(t.ar_rules_open, &[&rules::FILE])).clicked() {
                open = Some((PathBuf::from(rules::FILE), Some(fault.line)));
            }
            return open;
        }
        Some(Ok(kept)) => kept,
    };
    if ui
        .link(RichText::new(fill(t.ar_rules_open, &[&rules::FILE])).size(12.5))
        .clicked()
    {
        open = file();
    }
    if kept.judged.is_fine() && count > 0 {
        ui.label(small(t.ar_rules_kept.to_owned(), colors.success));
    }
    for (n, rule) in kept.rules.all.iter().enumerate() {
        ui.add_space(6.0);
        let from = rule.from.join(", ");
        let said = match rule.never.is_empty() {
            false => fill(t.ar_rule_never, &[&from, &rule.never.join(", ")]),
            true => fill(t.ar_rule_only, &[&from, &rule.only.join(", ")]),
        };
        ui.add(Label::new(RichText::new(said).size(13.0)).wrap());
        ui.indent(("vyron-parts-rule", n), |ui| {
            if !rule.why.is_empty() {
                ui.add(Label::new(small(rule.why.clone(), colors.text_muted)).wrap());
            }
            for (_, place) in kept.judged.nowhere.iter().filter(|(of, _)| *of == n) {
                let said = fill(t.ar_rules_nowhere, &[place]);
                ui.add(Label::new(small(said, colors.warning)).wrap());
            }
            let broken = kept.judged.broken.iter();
            let broken: Vec<_> = broken.filter(|one| one.rule == n).collect();
            if broken.is_empty() {
                return;
            }
            let said = fill(t.ar_rules_broken, &[&broken.len()]);
            ui.label(small(said, colors.error));
            let mut list = |ui: &mut Ui, all: &[&rules::Broken]| {
                for one in all {
                    let said = fill(t.ar_uses, &[&written(&one.from), &written(&one.to)]);
                    if ui.link(RichText::new(said).size(12.0)).clicked() {
                        open = Some((one.from.clone(), one.line));
                    }
                }
            };
            list(ui, &broken[..broken.len().min(MOST)]);
            rest(ui, ("rule", n), broken.len(), t, |ui| {
                list(ui, &broken[MOST..])
            });
        });
    }
    open
}

/// How a version is named.
fn named(version: &Version, t: &Strings) -> String {
    match version {
        Version::LastCommit => t.ar_last_commit.to_owned(),
        Version::Tag(name) | Version::Branch(name) => name.clone(),
    }
}

/// A file to open, and the line to show.
type Open = Option<(PathBuf, Option<usize>)>;

/// The page. Gives the file to open.
pub(super) fn page(
    ui: &mut Ui,
    page: &mut Parts,
    code: Option<&Code>,
    t: &'static Strings,
    colors: &Palette,
) -> Open {
    let why = RichText::new(t.ar_why).size(12.5).color(colors.text_muted);
    ui.add(Label::new(why).wrap());
    ui.add_space(8.0);
    let Some(now) = &page.now else {
        vyron_panel::spinner::spinner(ui);
        return None;
    };
    let mut open = None;
    let mut version = page.version.clone();
    let mut ticked = page.ticked.clone();
    let mut wanted = page.wanted.clone();
    let mut write = false;
    let scroll = ScrollArea::vertical().id_salt("vyron-parts");
    scroll.auto_shrink([false, false]).show(ui, |ui| {
        let after = page.ticked.contains(&true).then_some(&page.after);
        measures(ui, page, now, after, &mut version, t, colors);
        if let Some(why) = &now.git_waits {
            let why = RichText::new(why).size(12.0).color(colors.text_muted);
            ui.add_space(6.0);
            ui.add(Label::new(why).wrap());
        }
        ui.add_space(14.0);
        if let (Some(version), Some(compared)) = (&page.version, &page.compared) {
            since(ui, version, compared, t, colors);
            ui.add_space(14.0);
        }
        open = kept(ui, now.kept.as_ref(), &mut write, t, colors);
        ui.add_space(14.0);
        let change = changes(ui, now, &mut ticked, t, colors).map(|file| (file, None));
        open = open.take().or(change);
        let Some(code) = code else {
            return;
        };
        if !page.apart.is_empty() {
            ui.add_space(14.0);
            open = open.take().or(apart(ui, code, &page.apart, t, colors));
        }
        if !page.flows.is_empty() {
            ui.add_space(14.0);
            let told = flows::flows(ui, code, &page.flows, &mut wanted, t, colors);
            open = open.take().or(told);
        }
    });
    (page.ticked, page.wanted) = (ticked, wanted);
    page.write |= write;
    if version != page.version {
        page.version = version;
        (page.compared, page.compared_job) = (None, None);
    }
    open
}

/// The numbers: today, with the ticked changes, and in another version.
fn measures(
    ui: &mut Ui,
    page: &Parts,
    now: &Now,
    after: Option<&Option<Measures>>,
    version: &mut Option<Version>,
    t: &'static Strings,
    colors: &Palette,
) {
    let small = |text: &str| RichText::new(text).size(12.0).color(colors.text_muted);
    let table = Grid::new("vyron-parts-measures").spacing(vec2(28.0, 7.0));
    table.show(ui, |ui| {
        ui.label("");
        ui.label(small(t.ar_today));
        ui.label(small(t.ar_ticked));
        if !now.versions.is_empty() {
            let chosen = version.as_ref().map(|one| named(one, t));
            let list = ComboBox::from_id_salt("vyron-parts-version")
                .selected_text(chosen.unwrap_or_else(|| t.ar_compare.to_owned()))
                .width(170.0);
            let list = list.show_ui(ui, |ui| {
                for one in &now.versions {
                    ui.selectable_value(version, Some(one.clone()), named(one, t));
                }
            });
            list.response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::ComboBox, true, t.ar_compare)
            });
        }
        ui.end_row();
        type Read = fn(&Measures) -> usize;
        let rows: [(&str, Read); 4] = [
            (t.ar_parts, |m| m.parts),
            (t.ar_links, |m| m.links),
            (t.ar_circles, |m| m.circles),
            (t.ar_reach, |m| m.reach),
        ];
        for (at, (name, read)) in rows.into_iter().enumerate() {
            let said = |value: usize| match at {
                3 => fill(t.ar_share, &[&t.tenths(value as f64 / 10.0)]),
                _ => t.count(value),
            };
            let today = read(&now.measures);
            // More parts is neither better nor worse.
            let color = |value: usize| match value.cmp(&today) {
                std::cmp::Ordering::Less if at > 0 => colors.success,
                std::cmp::Ordering::Greater if at > 0 => colors.warning,
                _ => colors.text,
            };
            ui.label(RichText::new(name).size(13.0));
            ui.label(RichText::new(said(today)).size(13.0).strong());
            match after {
                Some(Some(after)) => {
                    let value = read(after);
                    ui.label(RichText::new(said(value)).size(13.0).color(color(value)));
                }
                Some(None) => {
                    vyron_panel::spinner::spinner(ui);
                }
                None => {
                    ui.label(small("–"));
                }
            }
            match &page.compared {
                Some(Ok((then, _))) => {
                    ui.label(RichText::new(said(read(then))).size(13.0));
                }
                Some(Err(_)) => {
                    ui.label(small("–"));
                }
                None if page.compared_job.is_some() => {
                    vyron_panel::spinner::spinner(ui);
                }
                None => {}
            }
            ui.end_row();
        }
    });
}

/// What came and what went since a version.
fn since(
    ui: &mut Ui,
    version: &Version,
    compared: &Compared,
    t: &'static Strings,
    colors: &Palette,
) {
    let name = named(version, t);
    let title = RichText::new(fill(t.ar_since, &[&name]))
        .size(13.5)
        .strong();
    ui.add(Label::new(title).truncate());
    let small = |text: String, color| RichText::new(text).size(12.5).color(color);
    let differs = match compared {
        Ok((_, differs)) => differs,
        Err(why) => {
            let said = fill(t.ar_unread, &[&name, why]);
            ui.add(Label::new(small(said, colors.error)).wrap());
            return;
        }
    };
    if differs.is_empty() {
        ui.label(small(t.ar_same.to_owned(), colors.text_muted));
        return;
    }
    let part = |one: &PathBuf| place(one, t);
    let link = |(from, to): &(PathBuf, PathBuf)| fill(t.ar_uses, &[&part(from), &part(to)]);
    let lists: [(&str, Vec<String>, _); 4] = [
        (
            t.ar_links_new,
            differs.links_new.iter().map(link).collect(),
            colors.warning,
        ),
        (
            t.ar_links_gone,
            differs.links_gone.iter().map(link).collect(),
            colors.success,
        ),
        (
            t.ar_parts_new,
            differs.parts_new.iter().map(part).collect(),
            colors.text,
        ),
        (
            t.ar_parts_gone,
            differs.parts_gone.iter().map(part).collect(),
            colors.text,
        ),
    ];
    for (title, all, color) in lists {
        if all.is_empty() {
            continue;
        }
        ui.add_space(4.0);
        ui.label(small(fill(title, &[&t.count(all.len())]), color));
        let list = |ui: &mut Ui, all: &[String]| {
            for one in all {
                ui.add(Label::new(small(one.clone(), colors.text_muted)).wrap());
            }
        };
        ui.indent(title, |ui| {
            list(ui, &all[..all.len().min(MOST)]);
            rest(ui, title, all.len(), t, |ui| list(ui, &all[MOST..]));
        });
    }
}

/// What is left of a list of `count`, once asked for.
fn rest(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    count: usize,
    t: &Strings,
    show: impl FnOnce(&mut Ui),
) {
    if count > MOST {
        let title = fill(t.pg_more, &[&t.count(count - MOST)]);
        let more = egui::CollapsingHeader::new(RichText::new(title).size(12.0));
        more.id_salt(id).show(ui, show);
    }
}

/// The changes suggested. Gives the file to open.
fn changes(
    ui: &mut Ui,
    now: &Now,
    ticked: &mut [bool],
    t: &'static Strings,
    colors: &Palette,
) -> Option<PathBuf> {
    let mut open = None;
    let title = fill(t.ar_changes, &[&t.count(now.changes.len())]);
    ui.add(Label::new(RichText::new(title).size(13.5).strong()).truncate());
    if now.changes.is_empty() {
        let none = RichText::new(t.ar_none).size(12.5).color(colors.success);
        ui.add(Label::new(none).wrap());
        return None;
    }
    let one = &now.one;
    let part = |n: usize| place(&one.parts[n], t);
    for (n, (change, ticked)) in now.changes.iter().zip(ticked).enumerate() {
        ui.add_space(6.0);
        let (title, why, links) = match change {
            Change::Cut {
                from,
                to,
                circle,
                links,
            } => {
                let circle: Vec<String> = circle.iter().map(|&n| part(n)).collect();
                let title = fill(t.ar_cut, &[&part(*from), &part(*to)]);
                (title, fill(t.ar_cut_why, &[&circle.join(", ")]), links)
            }
            Change::Move {
                from,
                to,
                files,
                links,
            } => {
                let (from, to) = (part(*from), part(*to));
                let title = fill(t.ar_move, &[&files.len(), &from, &to]);
                (title, fill(t.ar_move_why, &[&to, &from]), links)
            }
        };
        ui.add(Checkbox::new(ticked, RichText::new(title).size(13.0)));
        ui.indent(("vyron-parts-change", n), |ui| {
            let why = RichText::new(why).size(12.0).color(colors.text_muted);
            ui.add(Label::new(why).wrap());
            let mut list = |ui: &mut Ui, links: &[(usize, usize)]| {
                for &(user, used) in links {
                    let (user, used) = (&one.files[user].path, &one.files[used].path);
                    let said = fill(t.ar_uses, &[&written(user), &written(used)]);
                    // Where the change would be made.
                    if ui.link(RichText::new(said).size(12.0)).clicked() {
                        open = Some(user.clone());
                    }
                }
            };
            list(ui, &links[..links.len().min(MOST)]);
            rest(ui, n, links.len(), t, |ui| list(ui, &links[MOST..]));
        });
    }
    open
}

/// The files that do several things. Gives the one to open.
fn apart(ui: &mut Ui, code: &Code, all: &[Apart], t: &Strings, colors: &Palette) -> Open {
    let mut open = None;
    let title = fill(t.ar_apart, &[&t.count(all.len())]);
    ui.add(Label::new(RichText::new(title).size(13.5).strong()).truncate());
    let why = RichText::new(t.ar_apart_why).size(12.0);
    ui.add(Label::new(why.color(colors.text_muted)).wrap());
    let mut list = |ui: &mut Ui, all: &[Apart]| {
        for one in all {
            let file = &code.files[one.file];
            ui.add_space(6.0);
            ui.label(RichText::new(written(file)).size(13.0));
            ui.indent(("vyron-parts-apart", one.file), |ui| {
                for group in &one.groups {
                    let (lines, users) = (t.count(group.lines), t.count(group.users));
                    let said = fill(t.ar_group, &[&names(code, group), &lines, &users]);
                    if ui.link(RichText::new(said).size(12.0)).clicked() {
                        let first = group.items.first().map(|&n| code.items[n].line);
                        open = Some((file.clone(), first));
                    }
                }
            });
        }
    };
    list(ui, &all[..all.len().min(MOST)]);
    rest(ui, "apart", all.len(), t, |ui| list(ui, &all[MOST..]));
    open
}

/// How a group is told: its names that others use most, then its first ones.
fn names(code: &Code, group: &Group) -> String {
    const SHOWN: usize = 3;
    let mut used: Vec<(usize, &str)> = Vec::new();
    for &n in &group.items {
        let one = &code.items[n];
        let name = match one.owner.as_str() {
            "" => &one.name,
            owner => owner,
        };
        let users = code.users(n);
        let users = users.filter(|link| code.items[link.from].file != one.file);
        let users = users.count();
        match used.iter_mut().find(|(_, known)| *known == name) {
            Some((count, _)) => *count += users,
            None => used.push((users, name)),
        }
    }
    used.sort_by_key(|(users, _)| std::cmp::Reverse(*users));
    let shown: Vec<&str> = used.iter().take(SHOWN).map(|(_, name)| *name).collect();
    let more = if used.len() > SHOWN { "…" } else { "" };
    format!("{}{more}", shown.join(", "))
}

fn written(file: &Path) -> String {
    file.display().to_string()
}

#[cfg(test)]
mod tests;
