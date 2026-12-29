//! The step after the notes: the number of the version put in the files that
//! say it, their commit and its tag, then, once the person said yes, both sent.
//! Its page on the server comes after: see [`super::page`].

use super::packages::{self, Packages};
use super::page::{self, Page};
use crate::rewrite::{Rewriting, rewrite_file};
use egui::{Button, RichText, ScrollArea, Ui, vec2};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_core::paths::real;
use vyron_filesystem::{By, Changes};
use vyron_git::tagged::Going;
use vyron_git::{Repo, Status};
use vyron_panel::host::Host;
use vyron_panel::icons;
use vyron_panel::look::Palette;
use vyron_panel::servers::Server;
use vyron_panel::task::{self, Task, Writes};
use vyron_understand::next_version::{Change, Manifests};
use vyron_understand::versions::of_tag;

/// The file of the notes.
pub(super) const NOTES: &str = "CHANGELOG.md";

/// What the project is before the release.
struct Read {
    /// Where the project is in its repository: empty when it is the whole.
    within: PathBuf,
    manifests: Manifests,
    status: Status,
    /// Whether there is a tag of this name.
    taken: bool,
    /// Whether Git takes this name for a tag.
    tag: bool,
    /// Whether the notes have this release already.
    noted: bool,
    /// Where the branch goes when it is sent.
    to: Option<Going>,
    /// The address of this remote.
    remote: Option<String>,
}

impl Read {
    /// The manifests and the locks of the project with changes that Git does
    /// not have.
    fn already(&self) -> Vec<PathBuf> {
        let changed = self.status.files.iter();
        let ours = changed.filter_map(|file| file.path.strip_prefix(&self.within).ok());
        let ours = ours.filter(|rel| self.manifests.has(rel));
        ours.map(Path::to_path_buf).collect()
    }
}

/// How the commit and its tag went.
enum Made {
    Both(String, Option<Going>),
    NoCommit(String),
    NoTag(String, String),
}

/// What is being done.
enum Step {
    /// The files are written; whether they are committed next.
    Writing(Rewriting, bool),
    Committing(Task<Made>),
    Sending(Going, Task<Option<String>>),
}

/// The release made here.
struct Ready {
    commit: String,
    to: Option<Going>,
    sent: bool,
}

/// A release being prepared.
pub(super) struct Release {
    /// The project.
    pub(super) root: PathBuf,
    /// The version as it was written: the name of the tag.
    tag: String,
    /// The notes, from their heading.
    notes: String,
    reading: Option<Task<Option<Read>>>,
    read: Option<Read>,
    /// The last tag.
    since: Option<String>,
    /// The number of now and the next one, when the files say one.
    numbers: Option<(String, String)>,
    /// The manifests that change.
    follow: BTreeSet<PathBuf>,
    changes: Vec<Change>,
    /// The files that say the next number already, with changes that Git does
    /// not have: written here before, or by the person.
    already: Vec<PathBuf>,
    message: String,
    step: Option<Step>,
    ready: Option<Ready>,
    /// Whether the question before sending is shown.
    asks: bool,
    /// The server where a release has a page.
    server: Option<Server>,
    page: Option<Page>,
    /// Whether the person came for the page of a tag that is there.
    for_page: bool,
    /// Whether it was looked at.
    looked: bool,
    /// Its packages, for those who use them.
    packages: Option<Packages>,
    /// Whether they are shown, rather than its page.
    on_packages: bool,
}

/// What the person asked for.
pub(super) enum Asked {
    Back,
    Follow(PathBuf, bool),
    /// Write the files; whether to commit them too.
    Go(bool),
    Send,
    Page(page::Asked),
    Packages(packages::Asked),
}

/// Where a project is in its repository.
fn within(repo: &Repo, root: &Path) -> Option<PathBuf> {
    let root = real(root);
    let inside = root.strip_prefix(real(repo.root())).ok()?;
    Some(inside.to_path_buf())
}

/// What the project at `root` says before the release `tag`. Blocks.
fn read(repo: &Repo, root: &Path, tag: &str) -> Option<Read> {
    let status = repo.status().ok()?;
    let within = within(repo, root)?;
    let tracked = repo.tracked().into_iter();
    let ours = tracked.filter_map(|rel| Some(rel.strip_prefix(&within).ok()?.to_path_buf()));
    let noted = std::fs::read_to_string(root.join(NOTES));
    let to = repo.going();
    let remote = to.as_ref().map_or("origin", |to| &to.remote);
    Some(Read {
        manifests: Manifests::read(root, ours),
        remote: repo.remote_url(remote),
        to,
        within,
        status,
        taken: repo.has_tag(tag),
        tag: repo.may_be_a_tag(tag),
        noted: noted.is_ok_and(|text| vyron_understand::changelog::has_release(&text, tag)),
    })
}

impl Release {
    /// Reads what the release `tag` would change; `since` is the last tag.
    pub(super) fn of(
        host: &mut dyn Host,
        root: PathBuf,
        since: Option<String>,
        tag: String,
        notes: String,
    ) -> Release {
        let t = host.strings();
        let repo = host.git_repo().filter(|_| host.is_whole());
        let reading = repo.map(|repo| {
            let (root, tag) = (root.clone(), tag.trim().to_owned());
            let work = move |_: &_| read(&repo, &root, &tag);
            Task::spawn("vyron-release", &host.repaint(), work)
        });
        let number = of_tag(&tag).unwrap_or_else(|| tag.clone());
        Release {
            root,
            message: fill(t.nv_commit, &[&number]),
            tag: tag.trim().to_owned(),
            notes,
            reading,
            read: None,
            since,
            numbers: None,
            follow: BTreeSet::new(),
            changes: Vec::new(),
            already: Vec::new(),
            step: None,
            ready: None,
            asks: false,
            server: None,
            page: None,
            for_page: false,
            looked: false,
            packages: None,
            on_packages: false,
        }
    }

    /// The page of a release made before.
    pub(super) fn page_of(host: &mut dyn Host, root: PathBuf, tag: String) -> Release {
        let since = Some(tag.clone());
        Release {
            for_page: true,
            ..Release::of(host, root, since, tag, String::new())
        }
    }

    /// Whether something is being done, that goes on wherever the person is.
    pub(super) fn is_busy(&self) -> bool {
        self.step.is_some() || self.page.as_ref().is_some_and(Page::is_busy)
    }

    /// The same, or whether the project is being read.
    pub(super) fn is_waited(&self) -> bool {
        let looks = self.page.as_ref().is_some_and(Page::is_waited);
        let packs = self.packages.as_ref().is_some_and(Packages::is_waited);
        self.is_busy() || self.reading.is_some() || looks || packs
    }

    /// Whether the tag was sent from here, or was there before.
    fn may_have_a_page(&self) -> bool {
        match &self.ready {
            Some(ready) => ready.sent,
            None => self.read.as_ref().is_some_and(|read| read.taken),
        }
    }

    /// Follows the page of the release, on the server and with the account
    /// there are now.
    fn poll_page(&mut self, host: &mut dyn Host) {
        if let Some(page) = &mut self.page {
            page.poll(host, &self.root);
        }
        if host.root().as_ref() != Some(&self.root) || !self.may_have_a_page() {
            return;
        }
        let remote = self.read.as_ref().and_then(|read| read.remote.as_deref());
        let server = remote.and_then(|remote| host.server_of(remote));
        self.server = server.filter(|server| server.kind.is_none() || server.has_releases());
        let same = |page: &mut Page| match &self.server {
            Some(server) => !page.is_on(server) && !page.is_busy(),
            None => !page.is_busy(),
        };
        self.page.take_if(same);
        // Asked for already: once, and again only when the person says so.
        let known = self.server.as_ref().is_some_and(Server::has_releases);
        if self.for_page && known && !std::mem::replace(&mut self.looked, true) {
            self.act_on_page(host, page::Asked::Look);
        }
    }

    #[cfg(test)]
    pub(super) fn packages(&self) -> Option<&Packages> {
        self.packages.as_ref()
    }

    /// Reads the packages of the release, once its tag is there.
    fn poll_packages(&mut self, host: &mut dyn Host) {
        if let Some(packages) = &mut self.packages {
            packages.poll(host, &self.root);
        } else if self.may_be_given() && host.root().as_ref() == Some(&self.root) {
            self.packages = Packages::look(host, &self.root, &self.tag);
        }
    }

    /// Whether the terminal has just taken its packages.
    pub(super) fn is_in_terminal(&mut self) -> bool {
        self.packages.as_mut().is_some_and(Packages::was_sent)
    }

    /// Whether its packages can be given: its tag is there, and sent when it
    /// goes somewhere.
    fn may_be_given(&self) -> bool {
        match &self.ready {
            Some(ready) => ready.sent || ready.to.is_none(),
            None => self.for_page && self.read.as_ref().is_some_and(|read| read.taken),
        }
    }

    fn act_on_page(&mut self, host: &mut dyn Host, asked: page::Asked) {
        let Some(server) = self.server.clone() else {
            return;
        };
        match asked {
            page::Asked::Look => {
                let number = of_tag(&self.tag);
                let early = number.as_ref().is_some_and(|number| number.contains('-'));
                let title = fill(
                    host.strings().nv_commit,
                    &[number.as_ref().unwrap_or(&self.tag)],
                );
                let page = Page::look(host, server, &self.root, &self.tag, title, early);
                self.page = Some(page.with_files_of(self.page.take()));
            }
            page::Asked::Join => {
                if let Some(path) = host.pick_file()
                    && let Some(page) = &mut self.page
                {
                    page.join(&path, host.strings());
                }
            }
            page::Asked::Make => {
                if let Some(page) = &mut self.page {
                    page.make(host, &self.root);
                }
            }
            page::Asked::Connect => host.connect_account(&server),
        }
    }

    fn change_again(&mut self) {
        self.changes = match (&self.read, &self.numbers) {
            (Some(read), Some((from, to))) => read.manifests.changes(&self.follow, from, to),
            _ => Vec::new(),
        };
    }

    /// Takes what is over; `true` when Git has something new.
    pub(super) fn poll(&mut self, host: &mut dyn Host) -> bool {
        self.poll_page(host);
        self.poll_packages(host);
        if let Some(read) = task::take(&mut self.reading, host, |t| t.cw_title).flatten() {
            let from = read.manifests.current(self.since.as_deref());
            self.numbers = from.zip(of_tag(&self.tag));
            match &self.numbers {
                Some((from, to)) if from == to => self.already = read.already(),
                Some((from, _)) => self.follow = read.manifests.follow(from),
                None => {}
            }
            self.read = Some(read);
            self.change_again();
        }
        match self.step.take() {
            Some(Step::Writing(mut work, commit)) => {
                let t = host.strings();
                let to = self.number().to_owned();
                let said = |_, files| fill(t.nv_written_many, &[&files, &to]);
                if !work.is_over(host, t.cw_title, said) {
                    self.step = Some(Step::Writing(work, commit));
                } else if work.written() < self.changes.len() {
                    host.say(Level::Error, t.nv_moved.to_owned());
                    self.read_again(host);
                } else if commit {
                    self.commit(host);
                } else {
                    self.read_again(host);
                }
                false
            }
            Some(Step::Committing(work)) => {
                let mut work = Some(work);
                let made = task::take(&mut work, host, |t| t.cw_title);
                self.step = work.map(Step::Committing);
                made.is_some_and(|made| self.made(host, made))
            }
            Some(Step::Sending(to, work)) => {
                let mut work = Some(work);
                let over = task::take(&mut work, host, |t| t.cw_title);
                let t = host.strings();
                match over {
                    Some(None) => {
                        let text = fill(t.nv_sent, &[&self.tag, &to.branch, &to.remote]);
                        host.run_over(&self.root, Some((Level::Info, text)));
                        if let Some(ready) = &mut self.ready {
                            ready.sent = true;
                        }
                        // The server has the tag now.
                        self.page = None;
                    }
                    Some(Some(why)) => {
                        let text = fill(t.git_failed, &[&t.plain(&why)]);
                        host.run_over(&self.root, Some((Level::Error, text)));
                    }
                    None => self.step = work.map(|work| Step::Sending(to, work)),
                }
                false
            }
            None => false,
        }
    }

    fn number(&self) -> &str {
        self.numbers.as_ref().map_or(&self.tag, |(_, to)| to)
    }

    fn made(&mut self, host: &mut dyn Host, made: Made) -> bool {
        let t = host.strings();
        let (level, text) = match &made {
            Made::Both(commit, _) => (Level::Info, fill(t.nv_ready, &[&self.tag, commit])),
            Made::NoCommit(why) => (Level::Error, fill(t.nv_no_commit, &[&t.plain(why)])),
            Made::NoTag(commit, why) => {
                let text = fill(t.nv_no_tag, &[commit, &t.plain(why)]);
                (Level::Error, text)
            }
        };
        host.changed(Changes::anything_in(By::Git, real(&self.root)));
        host.run_over(&self.root, Some((level, text)));
        match made {
            Made::Both(commit, to) => {
                let sent = false;
                self.ready = Some(Ready { commit, to, sent });
                true
            }
            Made::NoCommit(_) => {
                self.read_again(host);
                false
            }
            Made::NoTag(..) => {
                self.read_again(host);
                true
            }
        }
    }

    /// The files are no longer as they were read.
    fn read_again(&mut self, host: &mut dyn Host) {
        if host.root().as_ref() != Some(&self.root) {
            return;
        }
        let since = self.since.take();
        let (tag, notes) = (self.tag.clone(), std::mem::take(&mut self.notes));
        let message = std::mem::take(&mut self.message);
        *self = Release::of(host, self.root.clone(), since, tag, notes);
        self.message = message;
    }

    /// The files of the release.
    fn files(&self) -> Vec<PathBuf> {
        let theirs = self.changes.iter().map(|c| c.rel.clone());
        std::iter::once(PathBuf::from(NOTES))
            .chain(theirs)
            .chain(self.already.iter().cloned())
            .collect()
    }

    /// Why the release cannot be made now.
    fn stops(&self, host: &dyn Host) -> Option<String> {
        let t = host.strings();
        let read = self.read.as_ref()?;
        if !read.tag {
            return Some(fill(t.nv_bad_tag, &[&self.tag]));
        }
        if read.taken {
            return Some(fill(t.nv_taken, &[&self.tag]));
        }
        if read.status.operation.is_some() {
            return Some(t.nv_operation.to_owned());
        }
        let unsaved = self.files().into_iter();
        let mut unsaved = unsaved.filter(|rel| host.is_unsaved(&real(&self.root.join(rel))));
        if let Some(rel) = unsaved.next() {
            return Some(fill(t.ug_unsaved, &[&rel.display()]));
        }
        // The notes may be written and corrected before: they are of the release.
        let changed = self.changes.iter().map(|c| &c.rel);
        let mut changed = changed.filter(|rel| {
            read.status
                .files
                .iter()
                .any(|f| f.path == read.within.join(rel))
        });
        let rel = changed.next()?;
        Some(fill(t.nv_changed, &[&rel.display()]))
    }

    pub(super) fn act(&mut self, host: &mut dyn Host, asked: Asked) {
        match asked {
            Asked::Back => {}
            Asked::Follow(rel, yes) => {
                if yes {
                    self.follow.insert(rel);
                } else {
                    self.follow.remove(&rel);
                }
                self.change_again();
            }
            Asked::Go(commit) => self.go(host, commit),
            Asked::Send => self.send(host),
            Asked::Page(asked) => self.act_on_page(host, asked),
            Asked::Packages(asked) => {
                if let Some(packages) = &mut self.packages {
                    packages.act(host, &self.root, asked);
                }
            }
        }
    }

    /// Writes the files, then commits them if asked.
    fn go(&mut self, host: &mut dyn Host, commit: bool) {
        // Git runs the hooks of the project.
        if !host.may_run(&self.root) || self.stops(host).is_some() {
            return;
        }
        let noted = self.read.as_ref().is_some_and(|read| read.noted);
        let insert = |old: &str| vyron_understand::changelog::insert(old, &self.notes);
        if !noted && !rewrite_file(host, &self.root, Path::new(NOTES), insert) {
            return;
        }
        if let Some(read) = &mut self.read {
            read.noted = true;
        }
        if self.changes.is_empty() {
            if commit {
                self.commit(host);
            } else if !noted {
                let text = fill(host.strings().cw_written, &[&self.tag]);
                host.say(Level::Info, text);
            }
            return;
        }
        let files: BTreeMap<PathBuf, Vec<Change>> = self
            .changes
            .iter()
            .map(|change| (change.rel.clone(), vec![change.clone()]))
            .collect();
        let change = |text: &str, change: &[Change]| match change {
            [change] if change.old == text => (change.new.clone(), change.lines()),
            _ => (text.to_owned(), 0),
        };
        let work = Rewriting::start(host, &self.root, files, change);
        self.step = Some(Step::Writing(work, commit));
    }

    fn commit(&mut self, host: &mut dyn Host) {
        let Some(repo) = Repo::discover(&self.root).filter(|_| !host.is_held(&self.root)) else {
            return;
        };
        let Some(within) = within(&repo, &self.root) else {
            return;
        };
        let files = self.files().into_iter().map(|rel| within.join(rel));
        let (files, tag) = (files.collect::<Vec<_>>(), self.tag.clone());
        let message = self.message.trim().to_owned();
        // The heading of the notes has the name of the tag already.
        let notes = self.notes.split_once('\n').map_or("", |(_, rest)| rest);
        let text = format!("{tag}\n\n{}", notes.trim());
        let writes = Writes::begin_in(&self.root);
        let work = move |_: &_| {
            let _writes = writes;
            let commit = match repo.commit_only(&files, &message) {
                Ok(commit) => commit,
                Err(why) => return Made::NoCommit(why.to_string()),
            };
            match repo.add_tag(&tag, &text) {
                Ok(()) => Made::Both(commit, repo.going()),
                Err(why) => Made::NoTag(commit, why.to_string()),
            }
        };
        let work = Task::spawn("vyron-release", &host.repaint(), work);
        self.step = Some(Step::Committing(work));
    }

    /// Where the branch and the tag go.
    fn to(&self) -> Option<&Going> {
        match &self.ready {
            Some(ready) => ready.to.as_ref(),
            None => self.read.as_ref()?.to.as_ref(),
        }
    }

    /// Sends the branch and the tag: the person said yes.
    fn send(&mut self, host: &mut dyn Host) {
        self.asks = false;
        let Some((to, repo)) = self.to().cloned().zip(host.git_repo()) else {
            return;
        };
        if !host.may_run(&self.root) {
            return;
        }
        let (there, tag) = (to.clone(), self.tag.clone());
        let work = move |_: &_| {
            let sent = repo.send_tagged(&there, &tag);
            sent.err().map(|why| why.to_string())
        };
        let work = Task::spawn("vyron-release", &host.repaint(), work);
        self.step = Some(Step::Sending(to, work));
    }

    /// Draws the step; gives what the person asked for.
    pub(super) fn draw(
        &mut self,
        ui: &mut Ui,
        host: &dyn Host,
        t: &'static Strings,
        colors: &Palette,
    ) -> Option<Asked> {
        let mut asked = None;
        let muted = |text: String| RichText::new(text).size(12.0).color(colors.text_muted);
        ui.horizontal(|ui| {
            let label = format!("{}  {}", icons::CHEVRON_LEFT, t.nv_back);
            if ui
                .add_enabled(!self.is_busy(), Button::new(label))
                .clicked()
            {
                asked = Some(Asked::Back);
            }
            ui.label(RichText::new(&self.tag).size(16.0).strong());
            let said = match &self.numbers {
                Some((from, to)) if self.read.is_some() && from != to => {
                    fill(t.nv_from_to, &[from, to])
                }
                _ => String::new(),
            };
            ui.label(muted(said));
            if self.is_waited() {
                vyron_panel::spinner::spinner(ui);
            }
        });
        ui.add_space(4.0);
        if self.ready.is_some() {
            return asked.or(self.draw_ready(ui, t, colors));
        }
        let Some(read) = &self.read else {
            if self.reading.is_none() {
                ui.label(muted(t.nv_not_here.to_owned()));
            }
            return asked;
        };
        if read.taken {
            return asked.or(self.draw_taken(ui, t, colors));
        }
        ui.label(muted(t.nv_intro.to_owned()));
        ui.add_space(8.0);
        let below = 150.0;
        ScrollArea::vertical()
            .id_salt("vyron-release-files")
            .auto_shrink([false, false])
            .max_height((ui.available_height() - below).max(80.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(NOTES).monospace());
                    let said = if read.noted {
                        t.nv_notes_there
                    } else {
                        t.nv_notes
                    };
                    ui.label(muted(said.to_owned()));
                });
                let Some((from, to)) = &self.numbers else {
                    let said = match of_tag(&self.tag) {
                        Some(_) => t.nv_no_file.to_owned(),
                        None => fill(t.nv_no_number, &[&self.tag]),
                    };
                    ui.label(muted(said));
                    return;
                };
                if from == to {
                    ui.label(muted(fill(t.nv_same, &[to])));
                    if !self.already.is_empty() {
                        ui.add_space(8.0);
                        ui.label(muted(t.nv_already.to_owned()));
                    }
                    for rel in &self.already {
                        let name = vyron_core::paths::shown(rel, None);
                        ui.label(RichText::new(name).monospace());
                    }
                    return;
                }
                ui.add_space(8.0);
                ui.label(muted(t.nv_files.to_owned()));
                for said in &read.manifests.said {
                    let mut yes = self.follow.contains(&said.rel);
                    let name = vyron_core::paths::shown(&said.rel, None);
                    let number = match yes {
                        true => format!("{} → {to}", said.version),
                        false => said.version.clone(),
                    };
                    // One of another version has its own releases.
                    let can = said.version == *from && !self.is_busy();
                    ui.add_enabled_ui(can, |ui| {
                        let text = RichText::new(format!("{name}  ·  {number}")).monospace();
                        if ui.checkbox(&mut yes, text).changed() {
                            asked = Some(Asked::Follow(said.rel.clone(), yes));
                        }
                    });
                }
                let also = self.changes.iter();
                let mut also = also.filter(|c| !self.follow.contains(&c.rel)).peekable();
                if also.peek().is_some() {
                    ui.add_space(8.0);
                    ui.label(muted(t.nv_also.to_owned()));
                }
                for change in also {
                    ui.horizontal(|ui| {
                        let name = vyron_core::paths::shown(&change.rel, None);
                        ui.label(RichText::new(name).monospace());
                        ui.label(muted(fill(t.nv_lines, &[&change.lines()])));
                    });
                }
            });
        ui.add_space(8.0);
        let of_release = self.files();
        let others = read.status.files.iter();
        let is_other = |path: &Path| {
            let inside = path.strip_prefix(&read.within);
            inside.map_or(true, |rel| !of_release.iter().any(|ours| ours == rel))
        };
        let others = others.filter(|f| is_other(&f.path)).count();
        if others > 0 {
            ui.label(muted(fill(t.nv_others, &[&others])));
        }
        if read.status.behind > 0 {
            let text = fill(t.nv_behind, &[&read.status.behind]);
            ui.label(RichText::new(text).size(12.0).color(colors.warning));
        }
        let stops = self.stops(host);
        if let Some(why) = &stops {
            ui.label(RichText::new(why).size(12.0).color(colors.error));
        }
        ui.horizontal(|ui| {
            let label = ui.label(muted(t.nv_message.to_owned()));
            let field = egui::TextEdit::singleline(&mut self.message).desired_width(360.0);
            ui.add(field).labelled_by(label.id);
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let can = stops.is_none() && !self.is_busy();
            let named = can && !self.message.trim().is_empty();
            if ui
                .add_enabled(named, main(icons::TAG, t.nv_go, colors))
                .clicked()
            {
                asked = Some(Asked::Go(true));
            }
            if ui.add_enabled(can, Button::new(t.nv_only_files)).clicked() {
                asked = Some(Asked::Go(false));
            }
        });
        asked
    }

    /// The tag was there before: it can still be sent, and have its page.
    fn draw_taken(&mut self, ui: &mut Ui, t: &'static Strings, colors: &Palette) -> Option<Asked> {
        if !self.for_page {
            let text = RichText::new(fill(t.nv_taken, &[&self.tag]));
            ui.label(text.color(colors.error));
        } else {
            if self.server.is_none() {
                ui.label(RichText::new(t.nv_page_nowhere).color(colors.text_muted));
            }
            if self.draw_tabs(ui, t) {
                return self.draw_packages(ui, t, colors);
            }
        }
        let mut asked = None;
        if self.page.as_ref().is_some_and(Page::lacks_the_tag) {
            asked = self.draw_send(ui, t, colors);
        }
        asked.or(self.draw_page(ui, t, colors))
    }

    /// The page of the release and its packages, one at a time: gives whether
    /// the packages are shown.
    fn draw_tabs(&mut self, ui: &mut Ui, t: &Strings) -> bool {
        let there = self.packages.as_ref().is_some_and(Packages::are_there);
        // Without a server for the page, its packages are all there is.
        if self.server.is_none() {
            return there;
        }
        self.on_packages &= there;
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.on_packages, false, t.pk_page);
            // They are read after the page is shown: their name comes beside
            // the other, and moves nothing.
            if there {
                ui.selectable_value(&mut self.on_packages, true, t.pk_tab);
            }
        });
        ui.add_space(4.0);
        self.on_packages
    }

    fn draw_packages(
        &mut self,
        ui: &mut Ui,
        t: &'static Strings,
        colors: &Palette,
    ) -> Option<Asked> {
        let packages = self.packages.as_mut()?;
        packages.draw(ui, t, colors).map(Asked::Packages)
    }

    fn draw_page(&mut self, ui: &mut Ui, t: &'static Strings, colors: &Palette) -> Option<Asked> {
        let server = self.server.as_ref()?;
        page::draw(&mut self.page, server, ui, t, colors).map(Asked::Page)
    }

    /// The release is made: what is there, and the way to send it.
    fn draw_ready(&mut self, ui: &mut Ui, t: &'static Strings, colors: &Palette) -> Option<Asked> {
        let ready = self.ready.as_ref()?;
        let text = |text: String| RichText::new(text).color(colors.text);
        let Some(to) = &ready.to else {
            ui.label(text(fill(t.nv_ready, &[&self.tag, &ready.commit])));
            ui.label(RichText::new(t.nv_no_remote).color(colors.text_muted));
            let there = self.packages.as_ref().is_some_and(Packages::are_there);
            return there.then(|| self.draw_packages(ui, t, colors)).flatten();
        };
        if ready.sent {
            let said = fill(t.nv_sent, &[&self.tag, &to.branch, &to.remote]);
            ui.label(text(said));
            return match self.draw_tabs(ui, t) {
                true => self.draw_packages(ui, t, colors),
                false => self.draw_page(ui, t, colors),
            };
        }
        ui.label(text(fill(t.nv_ready, &[&self.tag, &ready.commit])));
        self.draw_send(ui, t, colors)
    }

    /// The way to send the branch and the tag, and its question.
    fn draw_send(&mut self, ui: &mut Ui, t: &'static Strings, colors: &Palette) -> Option<Asked> {
        let to = self.to()?.clone();
        ui.add_space(8.0);
        let free = self.step.is_none();
        if !self.asks {
            let label = format!("{}  {}", icons::SEND, t.nv_send);
            if ui.add_enabled(free, Button::new(label)).clicked() {
                self.asks = true;
            }
            return None;
        }
        let question = fill(t.nv_send_ask, &[&to.branch, &self.tag, &to.remote]);
        ui.label(RichText::new(question).color(colors.warning));
        ui.add_space(4.0);
        let mut asked = None;
        ui.horizontal(|ui| {
            if ui
                .add_enabled(free, main(icons::SEND, t.nv_send_yes, colors))
                .clicked()
            {
                asked = Some(Asked::Send);
            }
            if ui.button(t.cancel).clicked() {
                self.asks = false;
            }
        });
        asked
    }
}

/// The button of the step.
pub(super) fn main(icon: &str, label: &str, colors: &Palette) -> Button<'static> {
    let text = RichText::new(format!("{icon}  {label}")).color(colors.accent_text);
    Button::new(text)
        .fill(colors.accent)
        .corner_radius(8)
        .min_size(vec2(120.0, 28.0))
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::ChangelogState;
    use super::super::tests::{git, shop};
    use crate::stage::{Folder, Stage};
    use std::path::Path;
    use vyron_core::log::Level;
    use vyron_panel::fake::Fake;
    use vyron_panel::icons;

    pub(in crate::changelog_writer) const DAY: &str = "2026-01-12";
    const CARGO: &str = "[package]\nname = \"shop\"\nversion = \"1.2.0\"\n";
    const LOCK: &str = "[[package]]\nname = \"shop\"\nversion = \"1.2.0\"\n";

    pub(in crate::changelog_writer) fn said(root: &Path, args: &[&str]) -> String {
        let mut command = std::process::Command::new("git");
        vyron_core::process::no_window(&mut command);
        let out = command.current_dir(root).args(args).output().unwrap();
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    }

    fn read(root: &Path, rel: &str) -> String {
        std::fs::read_to_string(root.join(rel)).unwrap()
    }

    /// The shop, with its manifest, its lock, a remote of this computer, and
    /// the step after the notes.
    pub(in crate::changelog_writer) fn prepared(
        change: impl FnOnce(&Path),
    ) -> (Folder, Folder, Stage<ChangelogState>) {
        let (folder, there) = (shop(), Folder::with(&[]));
        let root = &folder.0;
        git(&there.0, DAY, &["init", "-q", "--bare"]);
        for (key, value) in [
            ("user.name", "Nora Petit"),
            ("user.email", "nora@example.com"),
            ("commit.gpgsign", "false"),
            ("tag.gpgsign", "false"),
            ("user.signingkey", ""),
            ("core.autocrlf", "false"),
        ] {
            git(root, DAY, &["config", key, value]);
        }
        // As a person writes it: Git takes the mark of Windows for a server.
        let address = vyron_core::paths::readable(&there.0);
        git(root, DAY, &["remote", "set-url", "origin", &address]);
        git(root, DAY, &["checkout", "-q", "-B", "main"]);
        std::fs::create_dir_all(root.join("tests/kept")).unwrap();
        for (rel, text) in [
            ("Cargo.toml", CARGO),
            ("Cargo.lock", LOCK),
            ("tests/kept/Cargo.toml", CARGO),
            ("work.txt", "one\n"),
        ] {
            std::fs::write(root.join(rel), text).unwrap();
        }
        git(root, DAY, &["add", "-A"]);
        git(root, DAY, &["commit", "-q", "-m", "chore: manifests"]);
        change(root);
        let mut host = Fake::on(root);
        host.git = true;
        let mut stage = Stage::<ChangelogState>::open(host);
        stage.wait(|p| p.view.data.is_some());
        stage.click("Prepare the release…");
        stage.wait(|p| p.view.release.as_ref().is_some_and(|r| r.read.is_some()));
        (folder, there, stage)
    }

    pub(in crate::changelog_writer) fn button(icon: &str, label: &str) -> String {
        format!("{icon}  {label}")
    }

    pub(in crate::changelog_writer) fn ends(stage: &mut Stage<ChangelogState>) {
        stage.wait(|p| !p.view.is_busy());
    }

    #[test]
    fn a_release_is_written_committed_tagged_then_sent_after_a_yes() {
        let (folder, there, mut stage) = prepared(|root| {
            std::fs::write(root.join("work.txt"), "two\n").unwrap();
        });
        let root = &folder.0;
        let kept = vyron_core::paths::shown(Path::new("tests/kept/Cargo.toml"), None);
        stage.assert_shows(&[
            "From 1.2.0 to 1.3.0",
            "Cargo.toml  ·  1.2.0 → 1.3.0",
            &format!("{kept}  ·  1.2.0"),
            "Cargo.lock",
            "1 other changed file stays apart.",
        ]);
        stage.click("Commit and tag");
        ends(&mut stage);
        stage.assert_shows(&["v1.3.0 is ready on this computer", "Nothing was sent"]);
        assert_eq!(read(root, "Cargo.toml"), CARGO.replace("1.2.0", "1.3.0"));
        assert_eq!(read(root, "Cargo.lock"), LOCK.replace("1.2.0", "1.3.0"));
        assert_eq!(read(root, "tests/kept/Cargo.toml"), CARGO);
        assert!(read(root, "CHANGELOG.md").contains("## [v1.3.0] - 20"));
        assert_eq!(said(root, &["log", "-1", "--format=%s"]), "Version 1.3.0");
        let files = said(root, &["show", "--format=", "--name-only", "HEAD"]);
        assert_eq!(files, "CHANGELOG.md\nCargo.lock\nCargo.toml");
        assert_eq!(said(root, &["status", "--porcelain"]), "M work.txt");
        let tag = said(root, &["tag", "-l", "--format=%(contents)", "v1.3.0"]);
        assert!(tag.starts_with("v1.3.0\n\n### Added"), "{tag}");

        // Nothing leaves before the person said yes to where it goes.
        let refs = ["for-each-ref", "--format=%(refname)"];
        stage.click("Send the branch and the tag…");
        stage.assert_shows(&["Send main and the tag v1.3.0 to origin?"]);
        stage.click("Cancel");
        assert_eq!(said(&there.0, &refs), "");
        stage.click("Send the branch and the tag…");
        stage.click(&button(icons::SEND, "Send"));
        ends(&mut stage);
        stage.assert_shows(&["v1.3.0 is sent: the branch main and the tag are on origin."]);
        assert_eq!(said(&there.0, &refs), "refs/heads/main\nrefs/tags/v1.3.0");
        stage.click("Back to the notes");
        stage.assert_shows(&["No commit since v1.3.0."]);
    }

    #[test]
    fn only_the_files_ticked_change_and_nothing_is_committed_unless_asked() {
        let (folder, _there, mut stage) = prepared(|_| {});
        let root = &folder.0;
        stage.click("Cargo.toml  ·  1.2.0 → 1.3.0");
        stage.assert_hides(&["Cargo.lock"]);
        stage.click("Cargo.toml  ·  1.2.0");
        stage.assert_shows(&["Cargo.lock", "1 line"]);
        let before = said(root, &["rev-parse", "HEAD"]);
        stage.click("Only change the files");
        ends(&mut stage);
        assert_eq!(said(root, &["rev-parse", "HEAD"]), before);
        assert!(read(root, "Cargo.toml").contains("1.3.0"));
        // Read again: the files and the notes are there, the rest can follow.
        stage.assert_shows(&[
            "The files say 1.3.0 already.",
            "the release is there already",
        ]);
        assert_eq!(read(root, "CHANGELOG.md").matches("[v1.3.0]").count(), 1);
        stage.assert_shows(&["Of the release, not committed yet", "Cargo.lock"]);
        stage.click("Commit and tag");
        ends(&mut stage);
        let files = said(root, &["show", "--format=", "--name-only", "HEAD"]);
        assert_eq!(files, "CHANGELOG.md\nCargo.lock\nCargo.toml");
    }

    #[test]
    fn what_would_make_a_wrong_release_is_said_and_stops_it() {
        let (folder, _there, mut stage) = prepared(|root| {
            std::fs::write(root.join("Cargo.toml"), format!("{CARGO}# more\n")).unwrap();
        });
        let head = said(&folder.0, &["rev-parse", "HEAD"]);
        stage.assert_shows(&["Cargo.toml has changes not committed yet"]);
        let commit = button(icons::TAG, "Commit and tag");
        assert!(!stage.is_enabled(&commit));
        // Unticked, it is not of the release any more.
        stage.click("Cargo.toml  ·  1.2.0 → 1.3.0");
        assert!(stage.is_enabled(&commit));

        stage.click("Back to the notes");
        git(&folder.0, DAY, &["tag", "v1.3.0", "HEAD~1"]);
        stage.click("Prepare the release…");
        ends(&mut stage);
        stage.assert_shows(&["The tag v1.3.0 exists already"]);
        stage.assert_hides(&["Commit and tag", "Only change the files"]);
        assert_eq!(said(&folder.0, &["rev-parse", "HEAD"]), head);
    }

    #[test]
    fn a_project_that_nobody_trusts_runs_no_hook_of_git() {
        let (folder, _there, mut stage) = prepared(|_| {});
        let root = folder.0.clone();
        stage.host().held.push(root.clone());
        stage.click("Commit and tag");
        assert_eq!(read(&root, "Cargo.toml"), CARGO);
        assert_eq!(stage.host().said.last().unwrap().0, Level::Warn);
    }

    #[test]
    fn a_light_copy_of_an_online_project_has_no_release_to_make() {
        let (folder, _there, mut stage) = prepared(|_| {});
        stage.click("Back to the notes");
        stage.host().away = Fake::on_part(&folder.0, &["far.txt"]).away;
        stage.click("Prepare the release…");
        stage.assert_shows(&["This step needs a whole project on this computer"]);
        stage.assert_hides(&["Commit and tag"]);
    }

    #[test]
    fn a_commit_that_a_hook_refuses_leaves_no_tag() {
        let (folder, _there, mut stage) = prepared(|root| {
            let hook = root.join(".git/hooks/pre-commit");
            std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
            std::fs::write(&hook, "#!/bin/sh\necho 'not today' >&2\nexit 1\n").unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let may = std::fs::Permissions::from_mode(0o755);
                std::fs::set_permissions(&hook, may).unwrap();
            }
        });
        stage.click("Commit and tag");
        ends(&mut stage);
        let (level, text) = stage.host().said.last().unwrap().clone();
        assert_eq!(level, Level::Error);
        assert!(text.contains("refused to commit them: not today"), "{text}");
        assert_eq!(said(&folder.0, &["tag"]), "v1.2.0");
        // The hook put right, the same button ends the work.
        std::fs::remove_file(folder.0.join(".git/hooks/pre-commit")).unwrap();
        stage.click("Commit and tag");
        ends(&mut stage);
        let files = said(&folder.0, &["show", "--format=", "--name-only", "HEAD"]);
        assert_eq!(files, "CHANGELOG.md\nCargo.lock\nCargo.toml");
        assert_eq!(said(&folder.0, &["tag"]), "v1.2.0\nv1.3.0");
    }
}
