//! Repo Weight: what makes the Git repository heavy, its whole history
//! counted, and what to do about it (`vyron-understand`).

use egui::{Color32, Frame, Margin, RichText, ScrollArea, Sense, Ui};
use std::path::PathBuf;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_panel::host::Host;
use vyron_panel::look::Palette;
use vyron_panel::modal::{self, chip};
use vyron_panel::task::{Ended, Task};
use vyron_panel::tool::Tool;
use vyron_understand::repo_weight::{Advice, File, Share, Weight};

/// The tabs of the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    /// The heaviest files.
    #[default]
    Files,
    /// What each kind of file weighs.
    Kinds,
    /// What each folder weighs.
    Folders,
    /// What could make the repository lighter.
    Advice,
}

/// Which files are listed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Only {
    /// All of them.
    #[default]
    All,
    /// Those deleted from the code.
    Gone,
    /// Those that are not text.
    Binary,
    /// Those built or downloaded.
    Generated,
}

/// What a reading brings back.
enum Read {
    /// The repository read.
    Weight(Box<Weight>),
    /// The folder is in no repository.
    NoRepo,
    /// `git gc` ran: its error, if any.
    Packed(Result<(), String>),
}

/// The Repo Weight window.
#[derive(Default)]
pub struct RepoWeightState {
    /// Whether it is open.
    pub open: bool,
    /// The folder read.
    pub root: Option<PathBuf>,
    /// What was read.
    pub data: Option<Weight>,
    /// Whether the folder is in no repository.
    pub no_repo: bool,
    /// The tab shown.
    pub tab: Tab,
    /// Which files are listed.
    pub only: Only,
    /// Only the paths holding this.
    pub find: String,
    /// The file whose details are shown.
    pub selected: Option<String>,
    /// What `.git` took before `git gc`.
    packing: Option<u64>,
    job: Option<Task<(), Read>>,
    /// The repositories of the projects left while Git packed them: it
    /// finishes, and tells it.
    elsewhere: Vec<Packing>,
}

/// A repository being packed whose project was left.
struct Packing {
    /// The name of the project.
    name: String,
    /// What it took before.
    before: u64,
    job: Task<(), Read>,
}

impl RepoWeightState {
    /// Whether the repository is being read.
    pub fn reading(&self) -> bool {
        self.job.is_some()
    }

    /// The files listed.
    fn shown(&self) -> Vec<&File> {
        let Some(data) = &self.data else {
            return Vec::new();
        };
        let find = vyron_core::folded(&self.find);
        data.files
            .iter()
            .filter(|f| match self.only {
                Only::All => true,
                Only::Gone => f.now.is_none(),
                Only::Binary => f.binary,
                Only::Generated => f.generated,
            })
            .filter(|f| find.is_empty() || vyron_core::folded(&f.path).contains(&find))
            .collect()
    }
}

/// What the window asks the workbench to do.
#[derive(Default)]
struct Asked {
    copy: Option<String>,
    gc: bool,
    open: Option<String>,
}

impl RepoWeightState {
    /// Opens Repo Weight and reads the repository.
    fn show_repo_weight(&mut self, host: &mut dyn Host) {
        let root = host.root();
        if root != self.root {
            self.forget();
        }
        self.root = root;
        self.open = true;
        self.read_weight(host, false);
    }

    /// Reads the repository again; packs it first when `gc`.
    fn read_weight(&mut self, host: &mut dyn Host, gc: bool) {
        // The work before is told to stop.
        self.job = None;
        let Some(root) = self.root.clone() else {
            return;
        };
        self.job = Some(Task::spawn(
            "vyron-repo-weight",
            &host.repaint(),
            move |w| {
                if gc {
                    let done = match vyron_git::Repo::discover(&root) {
                        Some(repo) => repo.gc().map(|_| ()).map_err(|e| e.to_string()),
                        None => Err(String::new()),
                    };
                    w.send(Read::Packed(done));
                }
                let read = match vyron_understand::repo_weight::scan(&root, w.stop_flag()) {
                    Some(weight) => Read::Weight(Box::new(weight)),
                    None if w.stopped() => return,
                    None => Read::NoRepo,
                };
                w.send(read);
            },
        ));
    }

    /// Tells how the packing of a project left ended, with its name.
    fn packed_elsewhere(&mut self, host: &mut dyn Host) {
        let t = host.strings();
        self.elsewhere.retain_mut(|p| {
            let mut said = None;
            for read in p.job.items() {
                match read {
                    Read::Packed(Ok(())) => {}
                    Read::Packed(Err(e)) => said = Some((Level::Error, format!("git gc: {e}"))),
                    Read::NoRepo => return false,
                    Read::Weight(w) => {
                        let sizes = [t.size(p.before), t.size(w.git_dir)];
                        let done = fill(t.rw_gc_done, &[&sizes[0], &sizes[1]]);
                        said = Some((Level::Info, done));
                    }
                }
            }
            if said.is_none() && p.job.poll() == Some(Ended::Lost) {
                said = Some((Level::Error, fill(t.task_lost, &[&t.rw_title])));
            }
            let Some((level, what)) = said else {
                return true;
            };
            host.say(level, fill(t.in_project, &[&p.name, &what]));
            false
        });
    }

    /// Takes what the reading found.
    fn repo_weight_poll(&mut self, host: &mut dyn Host) {
        let t = host.strings();
        self.packed_elsewhere(host);
        let mut done = Vec::new();
        if let Some(job) = &mut self.job {
            done = job.items();
            if job.poll() == Some(Ended::Lost) {
                self.job = None;
                self.packing = None;
                host.say(Level::Error, fill(t.task_lost, &[&t.rw_title]));
            }
        }
        for r in done {
            match r {
                Read::Packed(Err(e)) => {
                    self.packing = None;
                    host.say(Level::Error, format!("git gc: {e}"));
                }
                Read::Packed(Ok(())) => {}
                Read::NoRepo => {
                    self.job = None;
                    self.no_repo = true;
                    self.data = None;
                }
                Read::Weight(w) => {
                    self.job = None;
                    self.no_repo = false;
                    if let Some(before) = self.packing.take() {
                        host.say(
                            Level::Info,
                            fill(t.rw_gc_done, &[&t.size(before), &t.size(w.git_dir)]),
                        );
                    }
                    self.data = Some(*w);
                }
            }
        }
    }
}

impl RepoWeightState {
    /// Lets go of the project read: what is asked for it, what was found. What Git packs
    /// is finished.
    fn forget(&mut self) {
        let packing = self.packing.take().zip(self.job.take());
        if let (Some((before, job)), Some(root)) = (packing, &self.root) {
            let name = vyron_core::paths::name_of(root);
            self.elsewhere.push(Packing { name, before, job });
        }
        self.root = None;
        self.data = None;
        self.no_repo = false;
        self.selected = None;
    }
}

impl Tool for RepoWeightState {
    fn is_open(&self) -> bool {
        self.open
    }

    fn show(&mut self, host: &mut dyn Host) {
        self.show_repo_weight(host);
    }

    fn leave(&mut self, _host: &mut dyn Host, _left: &std::path::Path) {
        self.forget();
    }

    fn close(&mut self) {
        // Not a new state: a repository may still be packed.
        self.open = false;
    }

    fn poll(&mut self, host: &mut dyn Host) {
        self.repo_weight_poll(host);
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

/// The window of Repo Weight; `true` when the person closed it.
fn window(
    me: &mut RepoWeightState,
    host: &mut dyn Host,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) -> bool {
    if !me.open {
        return false;
    }
    let mut closed = false;
    let mut asked = Asked::default();
    let subtitle = match &me.data {
        Some(d) => fill(t.rw_summary, &[&t.size(d.git_dir), &d.commits]),
        None => String::new(),
    };
    let state = &mut *me;
    let reading = state.reading();
    let header = modal::show(
        ctx,
        "vyron-repo-weight",
        t,
        colors,
        (vyron_panel::icons::DATABASE, t.rw_title, &subtitle),
        (1100.0, 760.0),
        Some(t.pw_refresh),
        |ui| {
            if state.root.is_none() {
                ui.label(RichText::new(t.tm_no_folder).color(colors.text_muted));
                return;
            }
            ui.label(
                RichText::new(t.rw_intro)
                    .size(12.0)
                    .color(colors.text_muted),
            );
            ui.add_space(6.0);
            if state.no_repo {
                let why = host.git_waits().unwrap_or_else(|| t.rw_no_repo.to_owned());
                ui.label(RichText::new(why).color(colors.text_muted));
                return;
            }
            let Some(data) = &state.data else {
                ui.horizontal(|ui| {
                    vyron_panel::spinner::spinner(ui);
                    ui.label(RichText::new(t.rw_reading).color(colors.text_muted));
                });
                return;
            };
            tiles(ui, data, t, colors);
            if data.shallow {
                ui.label(RichText::new(t.rw_shallow).size(11.5).color(colors.warning));
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let advice = fill(t.rw_advice, &[&data.advice.len()]);
                for (tab, label) in [
                    (Tab::Files, t.rw_files),
                    (Tab::Kinds, t.rw_kinds),
                    (Tab::Folders, t.rw_folders),
                    (Tab::Advice, advice.as_str()),
                ] {
                    if ui.selectable_label(state.tab == tab, label).clicked() {
                        state.tab = tab;
                    }
                }
                if reading {
                    vyron_panel::spinner::spinner(ui);
                }
            });
            ui.separator();
            match state.tab {
                Tab::Files => {
                    files_tab(ui, state, t, colors, &mut asked);
                }
                Tab::Kinds => shares(ui, "kinds", &data.kinds, t.rw_no_ext, t, colors),
                Tab::Folders => shares(ui, "folders", &data.folders, t.rw_root, t, colors),
                Tab::Advice => advice_tab(ui, data, reading, t, colors, &mut asked),
            }
        },
    );
    if header.refresh {
        me.read_weight(host, false);
    }
    if let Some(text) = asked.copy {
        ctx.copy_text(text);
        host.say(Level::Info, t.rw_copied.to_owned());
    }
    if asked.gc {
        me.packing = me.data.as_ref().map(|d| d.git_dir);
        me.read_weight(host, true);
    }
    if let Some(path) = asked.open
        && let Some(root) = me.data.as_ref().map(|d| d.root.clone())
    {
        me.open = false;
        host.open_file(root.join(path), 0, 0);
        return false;
    }
    if header.close {
        me.open = false;
        // The work before is told to stop.
        me.job = None;
        closed = true;
    }
    closed
}

/// A figure and what it is.
fn tile(ui: &mut Ui, width: f32, label: &str, value: String, colour: Color32, colors: &Palette) {
    Frame::new()
        .fill(colors.background)
        .corner_radius(10)
        .inner_margin(Margin::symmetric(10, 7))
        .show(ui, |ui| {
            ui.set_width(width - 20.0);
            ui.vertical(|ui| {
                ui.add(
                    egui::Label::new(RichText::new(label).size(11.0).color(colors.text_muted))
                        .truncate(),
                );
                ui.label(RichText::new(value).size(18.0).strong().color(colour));
            });
        });
}

/// The weights at a glance.
fn tiles(ui: &mut Ui, data: &Weight, t: &Strings, colors: &Palette) {
    let width = ((ui.available_width() - 5.0 * 8.0) / 6.0).max(110.0);
    let gone = if data.history > 0 && data.gone * 5 >= data.history {
        colors.warning
    } else {
        colors.text
    };
    let loose = if data.loose >= 300 {
        colors.warning
    } else {
        colors.text
    };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        tile(
            ui,
            width,
            t.rw_git_dir,
            t.size(data.git_dir),
            colors.accent,
            colors,
        );
        tile(
            ui,
            width,
            t.rw_history,
            t.size(data.history),
            colors.text,
            colors,
        );
        tile(ui, width, t.rw_head, t.size(data.head), colors.text, colors);
        tile(ui, width, t.rw_gone, t.size(data.gone), gone, colors);
        tile(
            ui,
            width,
            t.rw_commits,
            data.commits.to_string(),
            colors.text,
            colors,
        );
        tile(ui, width, t.rw_loose, data.loose.to_string(), loose, colors);
    });
}

/// A bar as long as `part` is of `whole`.
fn bar(ui: &mut Ui, width: f32, part: u64, whole: u64, colour: Color32, colors: &Palette) {
    let (r, _) = ui.allocate_exact_size(egui::vec2(width, 6.0), Sense::hover());
    ui.painter().rect_filled(r, 3.0, colors.background);
    if whole > 0 {
        let share = (part as f32 / whole as f32).clamp(0.0, 1.0);
        let mut fill = r;
        fill.set_width((r.width() * share).max(2.0));
        ui.painter().rect_filled(fill, 3.0, colour);
    }
}

/// How many files are listed at most.
const LISTED: usize = 300;

/// The heaviest files, and the details of the one picked.
fn files_tab(
    ui: &mut Ui,
    state: &mut RepoWeightState,
    t: &Strings,
    colors: &Palette,
    asked: &mut Asked,
) {
    ui.horizontal(|ui| {
        for (value, label) in [
            (Only::All, t.rw_all),
            (Only::Gone, t.rw_only_gone),
            (Only::Binary, t.rw_only_binary),
            (Only::Generated, t.rw_only_generated),
        ] {
            if ui.selectable_label(state.only == value, label).clicked() {
                state.only = value;
            }
        }
        ui.add_space(8.0);
        ui.add(
            egui::TextEdit::singleline(&mut state.find)
                .hint_text(t.rw_find)
                .desired_width(220.0),
        );
    });
    ui.add_space(4.0);
    let shown = state.shown();
    let top = shown.first().map_or(0, |f| f.disk);
    let mut pick = None;
    let detail_width = if state.selected.is_some() { 330.0 } else { 0.0 };
    ui.horizontal_top(|ui| {
        let list_width = ui.available_width() - detail_width;
        ui.vertical(|ui| {
            ui.set_width(list_width);
            ScrollArea::vertical()
                .id_salt("vyron-weight-files")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for f in shown.iter().take(LISTED) {
                        let picked = state.selected.as_deref() == Some(f.path.as_str());
                        if file_row(ui, f, top, picked, t, colors) {
                            pick = Some(f.path.clone());
                        }
                    }
                    if shown.len() > LISTED {
                        ui.label(
                            RichText::new(fill(t.rw_more, &[&(shown.len() - LISTED)]))
                                .size(11.5)
                                .color(colors.text_muted),
                        );
                    }
                });
        });
        if let Some(path) = &state.selected
            && let Some(f) = state
                .data
                .as_ref()
                .and_then(|d| d.files.iter().find(|f| &f.path == path))
        {
            ui.vertical(|ui| {
                ui.set_width(detail_width - 8.0);
                detail(ui, f, t, colors, asked);
            });
        }
    });
    if let Some(p) = pick {
        state.selected = if state.selected.as_deref() == Some(p.as_str()) {
            None
        } else {
            Some(p)
        };
    }
}

/// One file: its path, its marks, its weight. True when clicked.
fn file_row(ui: &mut Ui, f: &File, top: u64, picked: bool, t: &Strings, colors: &Palette) -> bool {
    let fill = if picked {
        vyron_panel::look::mix(colors.surface, colors.accent, 0.18)
    } else {
        Color32::TRANSPARENT
    };
    let inner = Frame::new()
        .fill(fill)
        .corner_radius(6)
        .inner_margin(Margin::symmetric(6, 3))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let colour = if f.now.is_none() {
                    colors.warning
                } else {
                    colors.accent
                };
                bar(ui, 90.0, f.disk, top, colour, colors);
                ui.add_sized(
                    [72.0, 16.0],
                    egui::Label::new(
                        RichText::new(t.size(f.disk))
                            .monospace()
                            .size(12.0)
                            .color(colors.text),
                    ),
                );
                let path = RichText::new(&f.path).monospace().size(12.0);
                let path = if f.now.is_none() {
                    path.color(colors.text_muted).strikethrough()
                } else {
                    path.color(colors.text)
                };
                ui.add(egui::Label::new(path).truncate().selectable(false));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    marks(ui, f, t, colors);
                });
            });
        });
    let r = ui
        .interact(
            inner.response.rect,
            ui.make_persistent_id(("weight-file", &f.path)),
            Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, picked, f.path.clone()));
    r.clicked()
}

/// The marks of a file: deleted, binary, built, ignored, LFS, versions.
fn marks(ui: &mut Ui, f: &File, t: &Strings, colors: &Palette) {
    if f.versions > 1 {
        chip(
            ui,
            &fill(t.rw_versions, &[&f.versions]),
            colors.text_muted,
            colors,
        );
    }
    if f.lfs {
        chip(ui, t.rw_lfs, colors.success, colors);
    }
    if f.ignored {
        chip(ui, t.rw_ignored, colors.warning, colors);
    }
    if f.generated {
        chip(ui, t.rw_generated, colors.warning, colors);
    }
    if f.binary {
        chip(ui, t.rw_binary, colors.info, colors);
    }
    if f.now.is_none() {
        chip(ui, t.rw_deleted, colors.warning, colors);
    }
}

/// When a commit was made, and by whom.
fn told(template: &str, e: &vyron_understand::repo_weight::Event, t: &Strings) -> String {
    let now = jiff::Timestamp::now().as_second();
    fill(
        template,
        &[&e.short, &e.author, &vyron_panel::ago(t, now - e.at)],
    )
}

/// Everything about one file.
fn detail(ui: &mut Ui, f: &File, t: &Strings, colors: &Palette, asked: &mut Asked) {
    Frame::new()
        .fill(colors.background)
        .corner_radius(8)
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(egui::Label::new(RichText::new(&f.path).monospace().strong()).wrap());
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| marks(ui, f, t, colors));
            ui.add_space(6.0);
            ui.label(RichText::new(t.size(f.disk)).size(18.0).strong());
            ui.label(
                RichText::new(fill(t.rw_unpacked, &[&t.size(f.size)]))
                    .size(12.0)
                    .color(colors.text_muted),
            );
            ui.label(
                RichText::new(if f.versions == 1 {
                    t.rw_one_version.to_owned()
                } else {
                    fill(t.rw_versions, &[&f.versions])
                })
                .size(12.0)
                .color(colors.text_muted),
            );
            if let Some(now) = f.now {
                ui.label(
                    RichText::new(fill(t.rw_now, &[&t.size(now)]))
                        .size(12.0)
                        .color(colors.text_muted),
                );
            }
            ui.add_space(6.0);
            for (template, event) in [(t.rw_added, &f.added), (t.rw_removed, &f.removed)] {
                if let Some(e) = event {
                    ui.label(RichText::new(told(template, e, t)).size(12.0));
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!("“{}”", e.subject))
                                .italics()
                                .size(12.0)
                                .color(colors.text_muted),
                        )
                        .truncate(),
                    );
                }
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if f.now.is_some() && !f.binary && ui.button(t.rw_open).clicked() {
                    asked.open = Some(f.path.clone());
                }
                if f.now.is_none() {
                    let gone = Advice::Gone {
                        paths: vec![f.path.clone()],
                        disk: f.disk,
                    };
                    if ui
                        .button(t.rw_copy)
                        .on_hover_text(gone.commands())
                        .clicked()
                    {
                        asked.copy = Some(gone.commands());
                    }
                }
            });
        });
}

/// What each kind of file or folder weighs.
fn shares(ui: &mut Ui, salt: &str, list: &[Share], unnamed: &str, t: &Strings, colors: &Palette) {
    let top = list.first().map_or(0, |s| s.disk);
    ScrollArea::vertical()
        .id_salt(("vyron-weight", salt))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for s in list.iter().take(LISTED) {
                ui.horizontal(|ui| {
                    bar(ui, 160.0, s.disk, top, colors.accent, colors);
                    ui.add_sized(
                        [72.0, 16.0],
                        egui::Label::new(RichText::new(t.size(s.disk)).monospace().size(12.0)),
                    );
                    let name = if s.name.is_empty() { unnamed } else { &s.name };
                    ui.add_sized(
                        [220.0, 16.0],
                        egui::Label::new(RichText::new(name).monospace().size(12.0)).truncate(),
                    );
                    ui.label(
                        RichText::new(fill(t.rw_share_files, &[&s.files]))
                            .size(12.0)
                            .color(colors.text_muted),
                    );
                    if s.now > 0 {
                        ui.label(
                            RichText::new(fill(t.rw_now, &[&t.size(s.now)]))
                                .size(12.0)
                                .color(colors.text_muted),
                        );
                    }
                });
            }
        });
}

/// The title and the reason of a piece of advice.
fn said(a: &Advice, t: &Strings) -> (String, String) {
    match a {
        Advice::Gone { paths, .. } => (
            fill(t.rw_a_gone, &[&paths.len()]),
            t.rw_a_gone_why.to_owned(),
        ),
        Advice::Generated { folder, now, .. } => (
            fill(t.rw_a_generated, &[&format!("{folder}/")]),
            if *now {
                format!("{} {}", t.rw_a_generated_why, t.rw_a_generated_now)
            } else {
                t.rw_a_generated_why.to_owned()
            },
        ),
        Advice::Lfs { ext, files, .. } => {
            (fill(t.rw_a_lfs, &[ext, files]), t.rw_a_lfs_why.to_owned())
        }
        Advice::Churn { path, versions, .. } => (
            fill(t.rw_a_churn, &[path, versions]),
            t.rw_a_churn_why.to_owned(),
        ),
        Advice::Ignored { paths } => (
            fill(t.rw_a_ignored, &[&paths.len()]),
            t.rw_a_ignored_why.to_owned(),
        ),
        Advice::Pack { loose, .. } => (fill(t.rw_a_pack, &[loose]), t.rw_a_pack_why.to_owned()),
    }
}

/// What could make the repository lighter, and the commands for it.
fn advice_tab(
    ui: &mut Ui,
    data: &Weight,
    reading: bool,
    t: &Strings,
    colors: &Palette,
    asked: &mut Asked,
) {
    if data.advice.is_empty() {
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), Sense::hover());
            ui.painter().circle_filled(r.center(), 4.0, colors.success);
            ui.label(RichText::new(t.rw_none).color(colors.text));
        });
        return;
    }
    ScrollArea::vertical()
        .id_salt("vyron-weight-advice")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for (i, a) in data.advice.iter().enumerate() {
                let (title, why) = said(a, t);
                Frame::new()
                    .fill(colors.background)
                    .corner_radius(8)
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&title).strong().color(colors.text));
                            if a.saves() > 0 {
                                chip(
                                    ui,
                                    &fill(t.rw_saves, &[&t.size(a.saves())]),
                                    colors.success,
                                    colors,
                                );
                            }
                        });
                        ui.label(RichText::new(why).size(12.0).color(colors.text_muted));
                        if let Advice::Gone { paths, .. } | Advice::Ignored { paths } = a {
                            let few: Vec<&str> = paths.iter().take(6).map(String::as_str).collect();
                            let mut list = few.join(" · ");
                            if paths.len() > few.len() {
                                list.push_str(" …");
                            }
                            ui.add(
                                egui::Label::new(
                                    RichText::new(list)
                                        .monospace()
                                        .size(11.5)
                                        .color(colors.text_muted),
                                )
                                .truncate(),
                            );
                        }
                        ui.add_space(4.0);
                        let commands = a.commands();
                        Frame::new()
                            .fill(colors.surface)
                            .corner_radius(6)
                            .inner_margin(Margin::symmetric(8, 5))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                for line in commands.lines() {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(line)
                                                .monospace()
                                                .size(12.0)
                                                .color(colors.accent),
                                        )
                                        .truncate(),
                                    );
                                }
                            });
                        if a.rewrites() {
                            ui.label(
                                RichText::new(t.rw_rewrites)
                                    .size(11.5)
                                    .color(colors.warning),
                            );
                        }
                        ui.horizontal(|ui| {
                            ui.push_id(i, |ui| {
                                if ui.button(t.rw_copy).clicked() {
                                    asked.copy = Some(commands.clone());
                                }
                                if matches!(a, Advice::Pack { .. })
                                    && ui
                                        .add_enabled(!reading, egui::Button::new(t.rw_gc))
                                        .clicked()
                                {
                                    asked.gc = true;
                                }
                            });
                        });
                    });
                ui.add_space(6.0);
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::{Folder, Stage};
    use vyron_panel::fake::Fake;

    #[test]
    fn says_each_advice() {
        let t = vyron_core::i18n::Locale::En.strings();
        let (title, why) = said(
            &Advice::Generated {
                folder: "web/node_modules".into(),
                disk: 1,
                now: true,
            },
            t,
        );
        assert_eq!(title, "web/node_modules/ was committed");
        assert!(why.contains(".gitignore"));
        let (title, _) = said(
            &Advice::Lfs {
                ext: "psd".into(),
                files: 3,
                disk: 1,
            },
            t,
        );
        assert_eq!(title, "Git LFS for the .psd files (3)");
    }

    /// The folder as Git takes it: on Windows, its real path starts with a
    /// mark that Git does not read.
    fn root(folder: &Folder) -> PathBuf {
        vyron_core::process::plain(&folder.0)
    }

    /// Runs Git in the folder, in the name of Nora Petit.
    fn git(dir: &std::path::Path, args: &[&str]) {
        let done = std::process::Command::new("git")
            .current_dir(dir)
            .args(["-c", "user.name=Nora Petit"])
            .args(["-c", "user.email=nora@example.com"])
            .args(["-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"])
            .args(args)
            .output()
            .expect("git");
        assert!(done.status.success(), "git {args:?}: {done:?}");
    }

    /// A repository that carries an archive deleted since.
    fn heavy() -> Folder {
        let folder = Folder::with(&[
            ("src/main.rs", "fn main() {}\n"),
            ("node_modules/lib/x.js", "let x = 1;\n"),
        ]);
        // Not compressible: each byte from a little generator.
        let mut seed = 7u32;
        let noise: Vec<u8> = std::iter::repeat_with(|| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (seed >> 16) as u8
        })
        .take(300_000)
        .collect();
        std::fs::write(folder.0.join("big.zip"), noise).unwrap();
        git(&root(&folder), &["init", "-q"]);
        // What this person ignores everywhere does not count here.
        let nowhere = folder.0.join(".git").join("none").display().to_string();
        git(&root(&folder), &["config", "core.excludesFile", &nowhere]);
        git(&root(&folder), &["add", "-A"]);
        git(&root(&folder), &["commit", "-q", "-m", "First version"]);
        git(&root(&folder), &["rm", "-q", "big.zip"]);
        git(&root(&folder), &["commit", "-q", "-m", "Drop the archive"]);
        folder
    }

    #[test]
    fn a_file_deleted_but_still_heavy_is_shown_with_who_brought_it() {
        let folder = heavy();
        let mut stage = Stage::<RepoWeightState>::open(Fake::on(&root(&folder)));
        stage.wait(|p| p.view.data.is_some());
        stage.assert_shows(&["· 2 commits", "big.zip", "293 KB", "src/main.rs"]);
        stage.click("Deleted");
        stage.assert_shows(&["big.zip", "deleted", "binary"]);
        stage.assert_hides(&["src/main.rs", "node_modules"]);
        stage.click("big.zip");
        stage.assert_shows(&["293 KB unpacked", "1 version"]);
        stage.assert_shows(&["“First version”", "“Drop the archive”", "by Nora Petit"]);
        stage.click("Copy the commands");
        let said = stage.host().said.pop().map(|(_, text)| text);
        assert_eq!(said.as_deref(), Some("Commands copied."));
        // A file still there opens.
        stage.click("All");
        stage.write("Filter by path", "main");
        stage.assert_hides(&["node_modules"]);
        stage.click("src/main.rs");
        stage.assert_shows(&["today 13 B"]);
        stage.click("Open");
        let places = std::mem::take(&mut stage.host().places);
        assert_eq!(places.len(), 1);
        // Git may write the root in another way (Windows).
        let same = |p: &std::path::Path| p.canonicalize().unwrap();
        assert_eq!(same(&places[0].0), same(&folder.0.join("src/main.rs")));
    }

    #[test]
    fn the_advice_gives_the_commands_for_this_repository() {
        let folder = heavy();
        let mut stage = Stage::<RepoWeightState>::open(Fake::on(&root(&folder)));
        stage.wait(|p| p.view.data.is_some());
        stage.click("Kinds of file");
        stage.assert_shows(&[".zip", ".rs", ".js", "today 13 B"]);
        stage.click("Folders");
        stage.assert_shows(&["(root)", "src/", "node_modules/"]);
        stage.click("Advice (2)");
        stage.assert_shows(&[
            "Files deleted but still in the history (1)",
            "up to 293 KB lighter",
            "git filter-repo --invert-paths --path big.zip",
            "node_modules/ was committed",
            "git rm -r --cached -- node_modules",
        ]);
        // What goes to the clipboard, seen where the image ends.
        let copied = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
        let kept = copied.clone();
        let look = move |ui: &mut Ui| {
            ui.ctx().output(|o| {
                for command in &o.commands {
                    if let egui::OutputCommand::CopyText(text) = command {
                        kept.lock().unwrap().clone_from(text);
                    }
                }
            });
        };
        stage.ctx().on_end_pass("copied", std::sync::Arc::new(look));
        stage.click("Copy the commands");
        let copied = copied.lock().unwrap().clone();
        assert!(
            copied.contains("git filter-repo --invert-paths --path big.zip"),
            "{copied:?}"
        );
    }

    #[test]
    fn a_repository_packed_is_told_with_its_name_and_the_next_one_has_its_own_weight() {
        let (first, second) = (heavy(), heavy());
        let mut stage = Stage::<RepoWeightState>::open(Fake::on(&root(&first)));
        stage.wait(|p| p.view.data.is_some());
        // Another clone is opened while Git packs the first.
        stage.wait(|p| {
            p.view.packing = Some(9 << 20);
            p.view.read_weight(&mut p.host, true);
            true
        });
        stage.goes_to(Some(&root(&second)));
        stage.wait(|p| p.view.data.is_some());
        stage.wait(|p| !p.host.said.is_empty());
        let said: Vec<String> = stage.host().said.iter().map(|s| s.1.clone()).collect();
        let name = first.0.file_name().unwrap().to_string_lossy().into_owned();
        assert_eq!(said.len(), 1, "{said:?}");
        assert!(said[0].starts_with(&format!("{name}: ")), "{said:?}");
        assert!(said[0].contains("9.0 MB"), "{said:?}");
        // No folder.
        stage.goes_to(None);
        stage.assert_hides(&["big.zip", "commits"]);
    }
}
