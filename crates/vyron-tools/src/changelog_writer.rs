//! Changelog Writer: the notes of the next release written from the
//! commits since the last tag (`vyron-understand`).

mod packages;
mod page;
mod release;

use crate::rewrite::rewrite_file;
use egui::{Frame, Margin, RichText, ScrollArea, Ui};
use release::Release;
use std::path::{Path, PathBuf};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_panel::host::Host;
use vyron_panel::look::Palette;
use vyron_panel::modal::{self, chip};
use vyron_panel::task::{self, Task};
use vyron_panel::tool::Tool;
use vyron_understand::changelog::{Bump, Entry, Options, Section, Web};

/// What was read from Git.
#[derive(Debug, Clone, Default)]
pub struct Loaded {
    /// Whether the project is a Git repository.
    pub git: bool,
    /// Its tags, the newest first.
    pub tags: Vec<String>,
    /// The tag the commits start after; `None` for every commit.
    pub since: Option<String>,
    /// The commits, as lines of the changelog.
    pub entries: Vec<Entry>,
    /// Where it lives on the web.
    pub web: Option<Web>,
}

/// The Changelog Writer window.
#[derive(Default)]
pub struct ChangelogState {
    /// Whether it is open.
    pub open: bool,
    /// The project.
    pub root: Option<PathBuf>,
    /// What was read.
    pub data: Option<Loaded>,
    /// The version of the release.
    pub version: String,
    /// What the Markdown holds.
    pub options: Options,
    /// Whether the person wrote the version: it is then left as it is.
    by_hand: bool,
    job: Option<Task<Loaded>>,
    /// The release being prepared, after its notes.
    release: Option<Release>,
}

impl ChangelogState {
    /// Whether Git is being read.
    pub fn reading(&self) -> bool {
        self.job.is_some()
    }

    /// Whether a release is being read, written, committed or sent.
    pub fn is_busy(&self) -> bool {
        self.release.as_ref().is_some_and(Release::is_waited)
    }

    /// The Markdown of the release.
    pub fn markdown(&self, t: &Strings) -> String {
        let Some(data) = &self.data else {
            return String::new();
        };
        vyron_understand::changelog::markdown(
            &self.version,
            &today(),
            &data.entries,
            data.web.as_ref(),
            self.options,
            |s| heading(s, t).to_owned(),
            t.cw_authors,
        )
    }
}

/// What the window asks the workbench to do.
#[derive(Default)]
struct Asked {
    /// Read again from this tag (`Some(None)`: from the first commit).
    since: Option<Option<String>>,
    /// The commits ticked are not the same.
    ticked: bool,
    /// The version was written by hand.
    version: bool,
    copy: bool,
    write: bool,
    /// Go to the next step: the files, the commit and the tag.
    prepare: bool,
    /// Look at the page of the release the commits start after.
    page: bool,
    of_release: Option<release::Asked>,
}

/// Today, as `2026-12-06`.
fn today() -> String {
    let d = jiff::Timestamp::now()
        .to_zoned_datetime(jiff::tz::TimeZone::system())
        .date();
    format!("{:04}-{:02}-{:02}", d.year(), d.month(), d.day())
}

/// The name of a section.
pub fn heading(s: Section, t: &Strings) -> &'static str {
    match s {
        Section::Breaking => t.cw_breaking,
        Section::Added => t.cw_added,
        Section::Fixed => t.cw_fixed,
        Section::Performance => t.cw_performance,
        Section::Changed => t.cw_changed,
        Section::Removed => t.cw_removed,
        Section::Security => t.cw_security,
        Section::Deprecated => t.cw_deprecated,
        Section::Documentation => t.cw_documentation,
        Section::Dependencies => t.cw_dependencies,
        Section::Maintenance => t.cw_maintenance,
    }
}

/// Reads the tags and the commits after `since` (the last tag when
/// `None`). Blocks.
pub fn load(root: &std::path::Path, since: Option<Option<String>>) -> Loaded {
    let Some(repo) = vyron_git::Repo::discover(root) else {
        return Loaded::default();
    };
    let tags = repo.tags();
    let since = since.unwrap_or_else(|| tags.first().cloned());
    let entries = repo
        .log_since(since.as_deref(), 2000)
        .iter()
        .map(vyron_understand::changelog::entry)
        .collect();
    let web = repo.remote_url("origin").as_deref().and_then(Web::of);
    Loaded {
        git: true,
        tags,
        since,
        entries,
        web,
    }
}

impl ChangelogState {
    /// Opens Changelog Writer and reads Git.
    fn show_changelog_writer(&mut self, host: &mut dyn Host) {
        let root = host.root();
        if root != self.root {
            self.forget();
        }
        self.root = root;
        self.open = true;
        let since = self.data.as_ref().map(|d| d.since.clone());
        self.read_changelog(host, since);
    }

    fn read_changelog(&mut self, host: &mut dyn Host, since: Option<Option<String>>) {
        let Some(root) = self.root.clone() else {
            return;
        };
        self.job = Some(Task::spawn("vyron-changelog", &host.repaint(), move |_| {
            load(&root, since)
        }));
    }

    /// Takes what was read.
    fn changelog_poll(&mut self, host: &mut dyn Host) {
        if let Some(release) = &mut self.release {
            let new = release.poll(host);
            let elsewhere = self.root.as_ref() != Some(&release.root);
            if elsewhere && !release.is_busy() {
                self.release = None;
            } else if new && !elsewhere {
                self.read_changelog(host, None);
            }
        }
        if let Some(data) = task::take(&mut self.job, host, |t| t.cw_title) {
            self.data = Some(data);
            self.by_hand = false;
            self.propose_version();
        }
    }

    /// Works out the version from the commits ticked, unless the person
    /// wrote it.
    fn propose_version(&mut self) {
        if let Some(data) = &self.data
            && !self.by_hand
        {
            self.version =
                vyron_understand::changelog::next_version(data.since.as_deref(), &data.entries);
        }
    }

    /// Puts the release on top of CHANGELOG.md.
    fn write_changelog(&mut self, host: &mut dyn Host) {
        let Some(root) = self.root.clone() else {
            return;
        };
        let t = host.strings();
        let release = self.markdown(t);
        let insert = |old: &str| vyron_understand::changelog::insert(old, &release);
        if rewrite_file(host, &root, Path::new("CHANGELOG.md"), insert) {
            host.say(Level::Info, fill(t.cw_written, &[&self.version]));
        }
    }

    fn act_on_changelog(&mut self, host: &mut dyn Host, asked: Asked) {
        if asked.version {
            self.by_hand = true;
        }
        if asked.ticked {
            self.propose_version();
        }
        if let Some(since) = asked.since {
            self.read_changelog(host, Some(since));
        }
        if asked.copy {
            let text = self.markdown(host.strings());
            if let Some(ctx) = host.repaint().get() {
                ctx.copy_text(text);
            }
            let t = host.strings();
            host.say(Level::Info, t.cw_copied.to_owned());
        }
        if asked.write {
            self.write_changelog(host);
        }
        if asked.prepare
            && let Some(root) = self.root.clone()
        {
            let since = self.data.as_ref().and_then(|data| data.since.clone());
            let notes = self.markdown(host.strings());
            let release = Release::of(host, root, since, self.version.clone(), notes);
            self.release = Some(release);
        }
        let since = self.data.as_ref().and_then(|data| data.since.clone());
        if let Some(tag) = since.filter(|_| asked.page)
            && let Some(root) = self.root.clone()
        {
            self.release = Some(Release::page_of(host, root, tag));
        }
        match asked.of_release {
            Some(release::Asked::Back) => self.release = None,
            Some(asked) => {
                if let Some(release) = &mut self.release {
                    release.act(host, asked);
                    // The terminal asks for their account: it is under this
                    // window.
                    if release.is_in_terminal() {
                        self.open = false;
                    }
                }
            }
            None => {}
        }
    }
}

impl ChangelogState {
    /// Lets go of the project read: what is asked for it, what was found.
    fn forget(&mut self) {
        self.job = None;
        self.root = None;
        self.data = None;
        self.version.clear();
        self.by_hand = false;
        // What is being written, committed or sent goes on to its end.
        self.release.take_if(|release| !release.is_busy());
    }
}

impl Tool for ChangelogState {
    fn is_open(&self) -> bool {
        self.open
    }

    fn show(&mut self, host: &mut dyn Host) {
        self.show_changelog_writer(host);
    }

    fn leave(&mut self, _host: &mut dyn Host, _left: &std::path::Path) {
        self.forget();
    }

    fn poll(&mut self, host: &mut dyn Host) {
        self.changelog_poll(host);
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

/// The window of Changelog Writer; `true` when the person closed it.
fn window(
    me: &mut ChangelogState,
    host: &mut dyn Host,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) -> bool {
    if !me.open {
        return false;
    }
    let mut closed = false;
    let code_view = host.code_view();
    let mut asked = Asked::default();
    let subtitle = match &me.data {
        Some(d) if d.git => fill(
            t.cw_summary,
            &[
                &d.entries.len(),
                &d.since.as_deref().unwrap_or(t.cw_beginning),
                &me.version,
            ],
        ),
        _ => String::new(),
    };
    let preview = me.markdown(t);
    let state = &mut *me;
    let header = modal::show(
        ctx,
        "vyron-changelog-writer",
        t,
        colors,
        (vyron_panel::icons::TAG, t.cw_title, &subtitle),
        (1180.0, 760.0),
        Some(t.pw_refresh),
        |ui| {
            if state.root.is_none() {
                ui.label(RichText::new(t.tm_no_folder).color(colors.text_muted));
                return;
            }
            let of_here = state.release.as_mut();
            if let Some(release) = of_here.filter(|r| Some(&r.root) == state.root.as_ref()) {
                asked.of_release = release.draw(ui, host, t, colors);
                return;
            }
            ui.label(
                RichText::new(t.cw_intro)
                    .size(12.0)
                    .color(colors.text_muted),
            );
            ui.add_space(6.0);
            let reading = state.reading();
            let Some(data) = &mut state.data else {
                ui.horizontal(|ui| {
                    vyron_panel::spinner::spinner(ui);
                    ui.label(RichText::new(t.pw_reading).color(colors.text_muted));
                });
                return;
            };
            if !data.git {
                let why = host.git_waits().unwrap_or_else(|| t.cw_no_git.to_owned());
                ui.label(RichText::new(why).color(colors.text_muted));
                return;
            }
            settings(
                ui,
                data,
                &mut state.version,
                &mut state.options,
                (reading, state.release.is_none()),
                t,
                colors,
                &mut asked,
            );
            ui.add_space(6.0);
            if data.entries.is_empty() {
                ui.add_space(12.0);
                let since = data.since.as_deref().unwrap_or(t.cw_beginning);
                ui.label(RichText::new(fill(t.cw_none, &[&since])).color(colors.text_muted));
                return;
            }
            let avail = ui.available_size();
            let half = (avail.x - 12.0) / 2.0;
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(half);
                    ui.set_max_height(avail.y);
                    asked.ticked |= commits(ui, &mut data.entries, t, colors);
                });
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    ui.set_width(half);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(t.cw_preview)
                                .size(11.5)
                                .color(colors.text_muted),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            // Another project may still have its own on the way.
                            let free = state.release.is_none();
                            let label = format!("{}  {}", vyron_panel::icons::TAG, t.nv_open);
                            if ui.add_enabled(free, egui::Button::new(label)).clicked() {
                                asked.prepare = true;
                            }
                            if ui
                                .button(format!("{}  {}", vyron_panel::icons::SAVE, t.cw_write))
                                .clicked()
                            {
                                asked.write = true;
                            }
                            if ui
                                .button(format!("{}  {}", vyron_panel::icons::COPY, t.cw_copy))
                                .clicked()
                            {
                                asked.copy = true;
                            }
                        });
                    });
                    Frame::new()
                        .fill(colors.background)
                        .corner_radius(8)
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            ScrollArea::both()
                                .id_salt("vyron-changelog-preview")
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    let job = code_view(
                                        &preview,
                                        Some(vyron_core::Language::Markdown),
                                        12.5,
                                        colors,
                                    );
                                    ui.add(egui::Label::new(job).extend());
                                });
                        });
                });
            });
        },
    );
    if header.refresh {
        let since = me.data.as_ref().map(|d| d.since.clone());
        me.read_changelog(host, since);
    }
    if header.close {
        me.open = false;
        closed = true;
    }
    me.act_on_changelog(host, asked);
    closed
}

/// Since which tag, which version, what the Markdown holds.
#[allow(clippy::too_many_arguments)]
fn settings(
    ui: &mut Ui,
    data: &Loaded,
    version: &mut String,
    options: &mut Options,
    (reading, free): (bool, bool),
    t: &Strings,
    colors: &Palette,
    asked: &mut Asked,
) {
    ui.horizontal(|ui| {
        let since_label = ui.label(RichText::new(t.cw_since).color(colors.text_muted));
        let shown = data.since.as_deref().unwrap_or(t.cw_beginning).to_owned();
        egui::ComboBox::from_id_salt("vyron-changelog-since")
            .selected_text(shown)
            .width(160.0)
            .show_ui(ui, |ui| {
                for tag in data.tags.iter().take(60) {
                    if ui
                        .selectable_label(data.since.as_deref() == Some(tag.as_str()), tag)
                        .clicked()
                    {
                        asked.since = Some(Some(tag.clone()));
                    }
                }
                if ui
                    .selectable_label(data.since.is_none(), t.cw_beginning)
                    .clicked()
                {
                    asked.since = Some(None);
                }
            })
            .response
            .labelled_by(since_label.id);
        if let Some(tag) = &data.since {
            let text = fill(t.nv_page_of, &[tag]);
            let label = format!("{}  {text}", vyron_panel::icons::GLOBE);
            if ui.add_enabled(free, egui::Button::new(label)).clicked() {
                asked.page = true;
            }
        }
        ui.add_space(12.0);
        let version_label = ui.label(RichText::new(t.cw_version).color(colors.text_muted));
        let field = ui
            .add(
                egui::TextEdit::singleline(version)
                    .font(egui::TextStyle::Monospace)
                    .desired_width(110.0),
            )
            .labelled_by(version_label.id);
        asked.version |= field.changed();
        let (why, colour) = match vyron_understand::changelog::bump(&data.entries) {
            Bump::Major
                if data
                    .since
                    .as_deref()
                    .and_then(vyron_understand::changelog::Version::parse)
                    .is_some_and(|v| v.major == 0) =>
            {
                (t.cw_major_early, colors.error)
            }
            Bump::Major => (t.cw_major, colors.error),
            Bump::Minor => (t.cw_minor, colors.accent),
            Bump::Patch => (t.cw_patch, colors.text_muted),
        };
        chip(ui, why, colour, colors);
        if reading {
            vyron_panel::spinner::spinner(ui);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.checkbox(&mut options.authors, t.cw_authors);
            ui.checkbox(&mut options.hashes, t.cw_hashes);
        });
    });
}

/// The commits, by section, each ticked when it goes in; `true` when one
/// was just ticked or unticked.
fn commits(ui: &mut Ui, entries: &mut [Entry], t: &Strings, colors: &Palette) -> bool {
    let mut ticked = false;
    ui.label(
        RichText::new(t.cw_commits)
            .size(11.5)
            .color(colors.text_muted),
    );
    ScrollArea::vertical()
        .id_salt("vyron-changelog-commits")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for section in Section::ALL {
                if !entries.iter().any(|e| e.section == section) {
                    continue;
                }
                ui.add_space(4.0);
                let colour = match section {
                    Section::Breaking => colors.error,
                    Section::Added => colors.success,
                    Section::Fixed => colors.warning,
                    Section::Maintenance => colors.text_muted,
                    _ => colors.accent,
                };
                ui.label(RichText::new(heading(section, t)).strong().color(colour));
                for e in entries.iter_mut().filter(|e| e.section == section) {
                    ui.horizontal(|ui| {
                        let mut text = String::new();
                        if let Some(scope) = &e.scope {
                            text.push_str(&format!("{scope}: "));
                        }
                        text.push_str(&e.text);
                        let shown = RichText::new(text).size(12.5).color(if e.include {
                            colors.text
                        } else {
                            colors.text_muted
                        });
                        ticked |= ui.add(egui::Checkbox::new(&mut e.include, shown)).changed();
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                RichText::new(&e.short)
                                    .monospace()
                                    .size(11.0)
                                    .color(colors.text_muted),
                            );
                            ui.label(RichText::new(&e.author).size(11.0).color(colors.text_muted));
                        });
                    });
                }
            }
        });
    ticked
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::{self, Folder, Stage};
    use vyron_panel::fake::Fake;

    /// Runs Git in the folder, as Nora, on this day.
    pub(super) fn git(root: &std::path::Path, day: &str, args: &[&str]) {
        let date = format!("{day}T12:00:00+00:00");
        let out = std::process::Command::new("git")
            .current_dir(root)
            .args(["-c", "user.name=Nora Petit"])
            .args(["-c", "user.email=nora@example.com"])
            .args(["-c", "commit.gpgsign=false", "-c", "tag.gpgsign=false"])
            .args(args)
            .env("GIT_COMMITTER_DATE", date)
            .output()
            .expect("git");
        assert!(out.status.success(), "git {args:?}: {out:?}");
    }

    /// A shop released once, then three commits the day after.
    pub(super) fn shop() -> Folder {
        let old = "# Changelog\n\n## [v1.2.0] - 2026-01-10\n\n- The shop opens\n";
        let folder = Folder::with(&[("CHANGELOG.md", old)]);
        let root = &folder.0;
        let (first, then) = ("2026-01-10", "2026-01-11");
        let remote = "git@github.com:nora/shop.git";
        git(root, first, &["init", "-q"]);
        git(root, first, &["remote", "add", "origin", remote]);
        git(root, first, &["add", "-A"]);
        git(root, first, &["commit", "-q", "-m", "Open the shop"]);
        git(root, first, &["tag", "v1.2.0"]);
        for subject in [
            "feat(cart): add a coupon field (#12)",
            "fix: total of an empty cart.",
            "ci: cache the build",
        ] {
            git(
                root,
                then,
                &["commit", "-q", "--allow-empty", "-m", subject],
            );
        }
        folder
    }

    /// The Markdown shown on the right.
    fn preview(stage: &Stage<ChangelogState>) -> String {
        let texts = stage.texts();
        let shown = texts.into_iter().find(|t| t.starts_with("## ["));
        shown.expect("a preview")
    }

    #[test]
    fn the_commits_since_the_tag_become_the_release_added_to_the_changelog() {
        let folder = shop();
        let mut stage = Stage::<ChangelogState>::open(Fake::on(&folder.0));
        stage.wait(|p| p.view.data.is_some());
        stage.assert_shows(&[
            "3 commits since v1.2.0 · next version v1.3.0",
            "minor: new features",
            "cart: Add a coupon field",
            "Total of an empty cart",
            "Cache the build",
        ]);
        let shown = preview(&stage);
        assert!(shown.starts_with("## [v1.3.0] - 20"), "{shown}");
        for part in [
            "### Added\n\n- **cart:** Add a coupon field ([#12](https://github.com/nora/shop/issues/12))",
            "### Fixed\n\n- Total of an empty cart ([",
            "### Contributors\n\nNora Petit\n",
        ] {
            assert!(shown.contains(part), "{part:?} is not in {shown}");
        }
        // What only concerns the project stays out until it is ticked.
        assert!(!shown.contains("Cache the build"), "{shown}");
        stage.click("Cache the build");
        assert!(preview(&stage).contains("### Maintenance\n\n- Cache the build ("));
        stage.click("Total of an empty cart");
        stage.click("Commit hashes");
        let shown = preview(&stage);
        assert!(shown.contains("- Cache the build\n"), "{shown}");
        assert!(!shown.contains("Total of an empty cart"), "{shown}");

        stage.click("Add to CHANGELOG.md");
        let written = std::fs::read_to_string(folder.0.join("CHANGELOG.md")).unwrap();
        assert_eq!(
            written,
            format!(
                "# Changelog\n\n{}\n\n## [v1.2.0] - 2026-01-10\n\n- The shop opens\n",
                shown.trim_end()
            )
        );
        let said = (
            Level::Info,
            "CHANGELOG.md updated with version v1.3.0.".to_owned(),
        );
        assert_eq!(stage.host().said, [said]);
    }

    #[test]
    fn the_commits_start_where_the_person_says() {
        let folder = shop();
        let mut stage = Stage::<ChangelogState>::open(Fake::on(&folder.0));
        stage.wait(|p| p.view.data.is_some());
        stage.assert_hides(&["Open the shop"]);
        stage.click("v1.2.0");
        stage.click("the first commit");
        stage.wait(|p| !p.view.reading());
        stage.assert_shows(&[
            "4 commits since the first commit · next version 0.1.0",
            "Open the shop",
            "Cache the build",
        ]);
    }

    #[test]
    fn a_release_just_tagged_has_nothing_to_write_yet() {
        let folder = shop();
        git(&folder.0, "2026-01-11", &["tag", "v1.3.0"]);
        let mut stage = Stage::<ChangelogState>::open(Fake::on(&folder.0));
        stage.wait(|p| p.view.data.is_some());
        stage.assert_shows(&["0 commits since v1.3.0", "No commit since v1.3.0."]);
        stage.assert_hides(&["Add to CHANGELOG.md", "coupon"]);
    }

    #[test]
    fn the_version_follows_the_commits_ticked_until_it_is_written_by_hand() {
        let folder = shop();
        let mut stage = Stage::<ChangelogState>::open(Fake::on(&folder.0));
        stage.wait(|p| p.view.data.is_some());
        stage.click("cart: Add a coupon field");
        stage.assert_shows(&["patch: nothing new", "next version v1.2.1"]);
        assert!(preview(&stage).starts_with("## [v1.2.1] - 20"));
        stage.click("cart: Add a coupon field");
        stage.assert_shows(&["minor: new features", "next version v1.3.0"]);

        stage.write("v1.3.0", "v2.0.0-beta");
        stage.click("cart: Add a coupon field");
        stage.assert_shows(&["patch: nothing new", "next version v2.0.0-beta"]);
        assert!(preview(&stage).starts_with("## [v2.0.0-beta] - 20"));
    }

    #[test]
    fn the_commits_of_a_project_left_are_not_put_in_the_next_one() {
        let (first, second) = (shop(), Folder::with(&[]));
        let mut stage = Stage::<ChangelogState>::open(Fake::on(&first.0));
        stage.wait(|p| p.view.data.is_some());
        assert_eq!(stage.view().version, "v1.3.0");
        let (job, held) = stage::held(load(&first.0, None));
        stage.view().job = Some(job);
        stage.goes_to(None);
        held.go();
        stage.draw();
        assert!(stage.view().data.is_none() && stage.view().version.is_empty());
        stage.goes_to(Some(&second.0));
        stage.wait(|p| p.view.data.is_some());
        assert!(!stage.view().data.as_ref().unwrap().git);
    }
}
