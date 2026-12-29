//! Game Studio: the video game of the project — the engine it runs on,
//! its scenes as trees, its sprites and sounds, an animator for its
//! sprite sheets — new games made from templates, and the model as game
//! designer: mechanics written in the language of the engine, ideas, game
//! feel and level design. What a game is made of is read in [`game`].

pub mod game;

#[cfg(test)]
#[path = "../../vyron-panel/tests/stage/mod.rs"]
mod stage;

use egui::{Color32, Frame, Margin, RichText, ScrollArea, TextureHandle, Ui};
use game::{Asset, AssetKind, Engine, Game, TEMPLATES};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_core::paths::readable;
use vyron_core::process::plain;
use vyron_filesystem::Door;
use vyron_filesystem::exclude::Exclude;
use vyron_panel::ai_job::{AiJob, first_code, hides_secret};
use vyron_panel::host::{Host, MarkdownView};
use vyron_panel::look::{Palette, mix};
use vyron_panel::modal::{self, chip};
use vyron_panel::task::{self, Task};
use vyron_panel::unread::{self, Unread};
use vyron_panel::{icons, spinner};

/// The tabs of the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    /// The engine, how to run the game, its scripts and actions.
    #[default]
    Game,
    /// The scenes, as trees of nodes.
    Scenes,
    /// The sprites, sounds, models, fonts and maps.
    Assets,
    /// A new game from a template.
    New,
    /// The model as game designer.
    Designer,
}

/// What the model is asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    /// A mechanic, written as a file of the game.
    Mechanic,
    /// Ideas to make the game better.
    Ideas,
    /// How the game feels to play.
    Feel,
    /// Its levels.
    Levels,
}

/// The pictures shown at most at once, decoded.
const KEPT: usize = 160;

/// The Game Studio window.
pub struct GameStudioState {
    /// Whether it is open.
    pub open: bool,
    /// The folder read.
    pub root: Option<PathBuf>,
    /// What was read.
    pub data: Option<Game>,
    /// What the last reading of the project left out.
    unread: Unread,
    /// The tab shown.
    pub tab: Tab,
    /// The scene shown.
    pub scene: usize,
    /// The asset whose details are shown.
    pub asset: Option<PathBuf>,
    /// Only the assets nothing uses.
    pub unused_only: bool,
    /// Only the assets whose path holds this.
    pub find: String,
    /// The columns and rows of the sprite sheet shown.
    pub grid: (u32, u32),
    /// Frames shown each second.
    pub fps: f32,
    /// Whether the animation plays.
    pub playing: bool,
    /// The engine of the new game.
    pub engine: Engine,
    /// The name of the new game.
    pub name: String,
    /// The folder it goes in.
    pub folder: String,
    /// What the mechanic does.
    pub mechanic: String,
    /// Those being written for the projects left.
    mechanics: HashMap<PathBuf, String>,
    /// The question asked to the model, and its answer.
    pub ai: Option<(Ask, AiJob)>,
    textures: HashMap<PathBuf, Option<TextureHandle>>,
    job: Option<Task<Game>>,
}

impl Default for GameStudioState {
    fn default() -> Self {
        Self {
            open: false,
            root: None,
            data: None,
            unread: Unread::default(),
            tab: Tab::default(),
            scene: 0,
            asset: None,
            unused_only: false,
            find: String::new(),
            grid: (1, 1),
            fps: 8.0,
            playing: true,
            engine: Engine::Godot,
            name: String::new(),
            folder: String::new(),
            mechanic: String::new(),
            mechanics: HashMap::new(),
            ai: None,
            textures: HashMap::new(),
            job: None,
        }
    }
}

impl GameStudioState {
    /// Whether the project is being read.
    pub fn reading(&self) -> bool {
        self.job.is_some()
    }

    /// The assets listed.
    fn shown(&self) -> Vec<&Asset> {
        let Some(data) = &self.data else {
            return Vec::new();
        };
        let find = vyron_core::folded(&self.find);
        data.assets
            .iter()
            .filter(|a| !self.unused_only || !a.used)
            .filter(|a| {
                find.is_empty() || vyron_core::folded(&a.path.to_string_lossy()).contains(&find)
            })
            .collect()
    }

    /// The picture of an asset, decoded once.
    fn texture(&mut self, ctx: &egui::Context, root: &Path, path: &Path) -> Option<TextureHandle> {
        if let Some(t) = self.textures.get(path) {
            return t.clone();
        }
        if self.textures.len() >= KEPT {
            self.textures.clear();
        }
        let handle = std::fs::read(root.join(path))
            .ok()
            .and_then(|bytes| vyron_panel::image::decode_png(&bytes, 2048))
            .map(|(w, h, rgba)| {
                let image =
                    egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
                ctx.load_texture(
                    format!("vyron-game-{}", path.display()),
                    image,
                    egui::TextureOptions::NEAREST,
                )
            });
        self.textures.insert(path.to_path_buf(), handle.clone());
        handle
    }
}

/// What the window asks the workbench to do.
#[derive(Default)]
struct Asked {
    run: Option<String>,
    edit: Option<String>,
    open: Option<PathBuf>,
    create: bool,
    ask: Option<Ask>,
    save: bool,
    copy: Option<String>,
}

impl GameStudioState {
    /// Opens Game Studio and reads the project.
    pub fn show(&mut self, app: &mut dyn Host) {
        let root = app.root();
        // A new game is opened while the studio works: the window could not
        // tell it that the project before was left.
        if self.root.is_some() && root != self.root {
            self.leave();
        }
        if self.folder.is_empty() {
            let parent = root
                .as_ref()
                .and_then(|r| r.parent().map(Path::to_path_buf))
                .or_else(|| directories::UserDirs::new().map(|u| u.home_dir().to_path_buf()));
            if let Some(p) = parent {
                // Written again, it must open the same folder.
                self.folder = plain(&p).display().to_string();
            }
        }
        if self.name.is_empty() {
            self.name = "Star Hunt".into();
        }
        if self.mechanic.is_empty()
            && let Some(waits) = root.as_ref().and_then(|root| self.mechanics.remove(root))
        {
            self.mechanic = waits;
        }
        self.root = root;
        self.open = true;
        self.read(app);
    }

    /// The person leaves the game open, for another project or for none: it
    /// is not read any more, and what the model wrote for it cannot be
    /// saved in the next one. The mechanic being written waits for it.
    pub fn leave(&mut self) {
        self.job = None;
        self.ai = None;
        let mechanic = std::mem::take(&mut self.mechanic);
        if let Some(root) = self.root.take()
            && !mechanic.trim().is_empty()
        {
            self.mechanics.insert(root, mechanic);
        }
        self.data = None;
        self.unread = Unread::default();
        self.scene = 0;
        self.asset = None;
        self.find.clear();
        // Beside the next project, one more game is not beside this one.
        self.folder.clear();
        self.textures.clear();
    }

    /// Reads the project again.
    fn read(&mut self, app: &dyn Host) {
        // A reading still running stops: its answer is not wanted any more.
        self.job = None;
        let Some(root) = self.root.clone() else {
            return;
        };
        let exclude = Exclude::new(&app.excluded());
        self.unread = app.unread();
        self.job = Some(Task::spawn("vyron-game-studio", &app.repaint(), move |w| {
            game::scan(&root, &exclude, w.stop_flag())
        }));
    }

    /// Takes what the reading found, and what the model answers; a reading
    /// that stopped unexpectedly is said through `app`.
    pub fn poll(&mut self, app: &mut dyn Host) {
        if let Some(game) = task::take(&mut self.job, app, |t| t.gm_title) {
            if let Some(engine) = game.engine
                && game::template(engine).is_some()
            {
                self.engine = engine;
            }
            self.textures.clear();
            self.data = Some(game);
        }
        if let Some((_, job)) = &mut self.ai {
            job.poll();
        }
    }

    /// The name of the new game (one is given when it is left empty), and
    /// the folder it is written in.
    fn new_game(&self) -> (String, PathBuf) {
        let name = match self.name.trim() {
            "" => "Star Hunt",
            name => name,
        };
        let dir = PathBuf::from(self.folder.trim()).join(game::slug(name));
        (name.to_owned(), dir)
    }

    /// Stops reading, and closes.
    fn close(&mut self) {
        self.open = false;
        // Dropped, the reading stops.
        self.job = None;
    }

    /// Writes a new game from its template and opens it.
    fn create_game(&mut self, app: &mut dyn Host) {
        let t = app.strings();
        let s = &*self;
        let engine = s.engine;
        let Some(template) = game::template(engine) else {
            return;
        };
        let (name, dir) = s.new_game();
        if app.keeps_from_writing(&dir) {
            return;
        }
        // Where the person chose, in a project or not. Nothing was there: no
        // version to keep.
        let mut door = Door::of_person(None);
        let created = game::create(&mut door, template, &dir, &name);
        app.changed(door.close());
        match created {
            Ok(files) => {
                app.say(
                    Level::Info,
                    fill(t.gm_created, &[&name, &engine.name(), &readable(&dir)]),
                );
                app.open_project(dir.clone());
                if let Some(first) = files
                    .iter()
                    .find(|f| f.extension().is_some_and(|e| e == engine.extension()))
                {
                    app.open_file(first.clone(), 0, 0);
                }
                self.show(app);
                self.tab = Tab::Game;
            }
            Err(e) => app.say(
                Level::Error,
                fill(t.gm_create_failed, &[&readable(&dir), &e]),
            ),
        }
    }

    /// Asks the model, as game designer.
    fn ask_game_designer(&mut self, ask: Ask, app: &mut dyn Host) {
        let t = app.strings();
        let Some(data) = &self.data else {
            return;
        };
        let summary = summary(data, self.root.as_deref());
        let (system, question) = match ask {
            Ask::Mechanic => {
                let engine = data.engine.unwrap_or(self.engine);
                (
                    t.gm_ai_mechanic_system,
                    fill(
                        t.gm_ai_mechanic_question,
                        &[
                            &engine.name(),
                            &engine.language(),
                            &self.mechanic.trim(),
                            &summary,
                        ],
                    ),
                )
            }
            Ask::Ideas => (t.gm_ai_designer_system, fill(t.gm_ai_ideas, &[&summary])),
            Ask::Feel => (t.gm_ai_designer_system, fill(t.gm_ai_feel, &[&summary])),
            Ask::Levels => (t.gm_ai_designer_system, fill(t.gm_ai_levels, &[&summary])),
        };
        let job = app.ask_ai(system, question);
        self.ai = Some((ask, job));
    }

    /// Writes the mechanic the model wrote as a file of the game.
    fn save_mechanic(&mut self, app: &mut dyn Host) {
        let t = app.strings();
        let (Some(root), Some(data), Some((_, job))) = (self.root.clone(), &self.data, &self.ai)
        else {
            return;
        };
        let engine = data.engine.unwrap_or(self.engine);
        let name = game::mechanic_file(&job.answer, engine);
        let code = first_code(&job.answer);
        let hidden = hides_secret(&code, &self.mechanic);
        let mut path = root.join(&name);
        let mut n = 2;
        while path.exists() {
            let stem = Path::new(&name)
                .file_stem()
                .map_or_else(|| "mechanic".into(), |s| s.to_string_lossy().into_owned());
            // Beside the one that is there.
            path.set_file_name(format!("{stem}-{n}.{}", engine.extension()));
            n += 1;
        }
        if app.keeps_from_writing(&path) {
            return;
        }
        match app.write(&root, &path, (code + "\n").as_bytes()) {
            Ok(()) => {
                app.say(Level::Info, fill(t.gm_saved, &[&readable(&path)]));
                if hidden {
                    app.say(Level::Warn, t.ai_answer_hidden.to_owned());
                }
                self.open = false;
                app.open_file(path, 0, 0);
            }
            Err(e) => app.say(Level::Error, fill(t.file_error, &[&readable(&path), &e])),
        }
    }
}

/// What the model is told about the game. Its paths have `/`, as the engines
/// write them on every system.
fn summary(data: &Game, root: Option<&Path>) -> String {
    let written = |path: &Path| vyron_core::paths::relative(Path::new(""), path);
    let mut out = String::new();
    match data.engine {
        Some(e) => out.push_str(&format!("Engine: {} ({})\n", e.name(), e.language())),
        None => out.push_str("Engine: none found yet\n"),
    }
    if !data.name.is_empty() {
        out.push_str(&format!("Name: {}\n", data.name));
    }
    if !data.actions.is_empty() {
        out.push_str(&format!("Input actions: {}\n", data.actions.join(", ")));
    }
    for scene in data.scenes.iter().take(6) {
        out.push_str(&format!("Scene {}:\n", written(&scene.path)));
        for n in scene.nodes.iter().take(40) {
            let what = n
                .instance
                .as_deref()
                .map_or_else(|| n.kind.clone(), |i| format!("instance of {i}"));
            let script = n
                .script
                .as_deref()
                .map(|s| format!(" script={s}"))
                .unwrap_or_default();
            out.push_str(&format!(
                "{}- {} ({what}){script}\n",
                "  ".repeat(n.depth),
                n.name
            ));
        }
    }
    let scripts: Vec<String> = data.scripts.iter().take(30).map(|p| written(p)).collect();
    if !scripts.is_empty() {
        out.push_str(&format!("Scripts: {}\n", scripts.join(", ")));
    }
    // The main script, so the model sees how the game is written.
    if let Some(root) = root
        && let Some(first) = data.scripts.first()
        && let Ok(text) = std::fs::read_to_string(root.join(first))
    {
        let head: String = text.lines().take(120).collect::<Vec<_>>().join("\n");
        out.push_str(&format!("\n{}:\n```\n{head}\n```\n", written(first)));
    }
    let kinds = [
        (AssetKind::Image, "images"),
        (AssetKind::Audio, "sounds"),
        (AssetKind::Model, "3D models"),
        (AssetKind::Font, "fonts"),
        (AssetKind::Map, "maps"),
    ];
    let counts: Vec<String> = kinds
        .iter()
        .map(|(k, n)| (data.assets.iter().filter(|a| a.kind == *k).count(), n))
        .filter(|(c, _)| *c > 0)
        .map(|(c, n)| format!("{c} {n}"))
        .collect();
    if !counts.is_empty() {
        out.push_str(&format!("Assets: {}\n", counts.join(", ")));
    }
    out
}

/// The window of Game Studio.
///
/// Says whether it was closed, so the editor takes the keys back.
pub fn window(
    state: &mut GameStudioState,
    app: &mut dyn Host,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) -> bool {
    if !state.open {
        return false;
    }
    let markdown = app.markdown_view();
    let mut asked = Asked::default();
    let subtitle = match state.data.as_ref().and_then(|d| d.engine) {
        Some(e) => {
            let d = state.data.as_ref().map(|d| d.name.as_str()).unwrap_or("");
            if d.is_empty() {
                e.name().to_owned()
            } else {
                format!("{d} · {}", e.name())
            }
        }
        None => String::new(),
    };
    unread::say(ctx, app, &state.unread);
    let header = modal::show(
        ctx,
        "vyron-game-studio",
        t,
        colors,
        (icons::GAME, t.gm_title, &subtitle),
        (1120.0, 780.0),
        Some(t.pw_refresh),
        |ui| {
            ui.label(
                RichText::new(t.gm_intro)
                    .size(12.0)
                    .color(colors.text_muted),
            );
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let unused = state.data.as_ref().map_or(0, |d| d.unused().count());
                let assets = state.data.as_ref().map_or(0, |d| d.assets.len());
                let assets_label = fill(t.gm_assets, &[&assets]);
                let scenes_label = fill(
                    t.gm_scenes,
                    &[&state.data.as_ref().map_or(0, |d| d.scenes.len())],
                );
                for (tab, label) in [
                    (Tab::Game, t.gm_game),
                    (Tab::Scenes, scenes_label.as_str()),
                    (Tab::Assets, assets_label.as_str()),
                    (Tab::New, t.gm_new),
                    (Tab::Designer, t.gm_designer),
                ] {
                    if ui.selectable_label(state.tab == tab, label).clicked() {
                        state.tab = tab;
                    }
                }
                if unused > 0 {
                    chip(
                        ui,
                        &fill(t.gm_unused_count, &[&unused]),
                        colors.warning,
                        colors,
                    );
                }
                if state.reading() {
                    spinner::spinner(ui);
                }
            });
            ui.separator();
            match state.tab {
                Tab::Game => game_tab(ui, state, t, colors, &mut asked),
                Tab::Scenes => scenes_tab(ui, state, t, colors, &mut asked),
                Tab::Assets => assets_tab(ui, state, t, colors, &mut asked),
                Tab::New => new_tab(ui, state, t, colors, &mut asked),
                Tab::Designer => designer_tab(ui, state, t, colors, markdown, &mut asked),
            }
        },
    );
    if header.refresh {
        state.read(app);
    }
    if let Some(text) = asked.copy {
        ctx.copy_text(text);
        app.say(Level::Info, t.gm_copied.to_owned());
    }
    if let Some(command) = asked.run {
        app.run_in_terminal(fill(t.gm_run_task, &[&subtitle]), command);
    }
    if let Some(command) = asked.edit {
        app.run_in_terminal(fill(t.gm_edit_task, &[&subtitle]), command);
    }
    if let Some(ask) = asked.ask {
        state.ask_game_designer(ask, app);
    }
    if asked.save {
        state.save_mechanic(app);
        return false;
    }
    if asked.create {
        state.create_game(app);
        return false;
    }
    if let Some(path) = asked.open
        && let Some(root) = state.root.clone()
    {
        state.open = false;
        app.open_file(root.join(path), 0, 0);
        return false;
    }
    if header.close {
        state.close();
        return true;
    }
    false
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
                ui.add(
                    egui::Label::new(RichText::new(value).size(18.0).strong().color(colour))
                        .truncate(),
                );
            });
        });
}

/// A spinner while the project is read; false when there is nothing yet.
fn waiting(ui: &mut Ui, state: &GameStudioState, t: &Strings, colors: &Palette) -> bool {
    if state.root.is_none() {
        ui.label(RichText::new(t.tm_no_folder).color(colors.text_muted));
        return false;
    }
    if state.data.is_none() {
        ui.horizontal(|ui| {
            spinner::spinner(ui);
            ui.label(RichText::new(t.gm_reading).color(colors.text_muted));
        });
        return false;
    }
    true
}

/// The engine, how to run the game, its scripts and actions.
fn game_tab(
    ui: &mut Ui,
    state: &mut GameStudioState,
    t: &Strings,
    colors: &Palette,
    asked: &mut Asked,
) {
    if !waiting(ui, state, t, colors) {
        return;
    }
    let Some(data) = &state.data else {
        return;
    };
    let Some(engine) = data.engine else {
        ui.label(RichText::new(t.gm_no_game).color(colors.text_muted));
        ui.add_space(6.0);
        if ui.button(format!("{}  {}", icons::ADD, t.gm_new)).clicked() {
            state.tab = Tab::New;
        }
        return;
    };
    let width = ((ui.available_width() - 5.0 * 8.0) / 6.0).max(110.0);
    let unused: u64 = data.unused().map(|a| a.bytes).sum();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        tile(
            ui,
            width,
            t.gm_engine,
            engine.name().into(),
            colors.accent,
            colors,
        );
        tile(
            ui,
            width,
            t.gm_language,
            engine.language().into(),
            colors.text,
            colors,
        );
        tile(
            ui,
            width,
            t.gm_scripts,
            data.scripts.len().to_string(),
            colors.text,
            colors,
        );
        tile(
            ui,
            width,
            t.gm_images,
            t.size(data.weight(AssetKind::Image)),
            colors.text,
            colors,
        );
        tile(
            ui,
            width,
            t.gm_sounds,
            t.size(data.weight(AssetKind::Audio)),
            colors.text,
            colors,
        );
        let colour = if unused > 0 {
            colors.warning
        } else {
            colors.success
        };
        tile(ui, width, t.gm_unused, t.size(unused), colour, colors);
    });
    if data.cut {
        ui.label(RichText::new(t.gm_cut).size(11.5).color(colors.warning));
    }
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        if let Some(run) = &data.run {
            let b = egui::Button::new(
                RichText::new(format!("{}  {}", icons::PLAY, t.gm_run)).color(colors.accent_text),
            )
            .fill(colors.accent);
            if ui.add(b).on_hover_text(run.as_str()).clicked() {
                asked.run = Some(run.clone());
            }
        }
        if let Some(edit) = &data.edit
            && ui
                .button(format!("{}  {}", icons::EDIT, t.gm_edit))
                .on_hover_text(edit.as_str())
                .clicked()
        {
            asked.edit = Some(edit.clone());
        }
        ui.hyperlink_to(fill(t.gm_site, &[&engine.name()]), engine.url());
    });
    if let Some(main) = &data.main_scene {
        ui.add_space(4.0);
        ui.label(RichText::new(fill(t.gm_main_scene, &[main])).color(colors.text_muted));
    }
    ui.add_space(8.0);
    ui.columns(2, |cols| {
        cols[0].label(RichText::new(t.gm_scripts).strong().color(colors.text));
        ScrollArea::vertical()
            .id_salt("vyron-game-scripts")
            .max_height(360.0)
            .show(&mut cols[0], |ui| {
                for s in &data.scripts {
                    let label = format!("{}  {}", icons::CODE, s.display());
                    if ui
                        .add(
                            egui::Label::new(RichText::new(label).color(colors.text))
                                .sense(egui::Sense::click()),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        asked.open = Some(s.clone());
                    }
                }
            });
        cols[1].label(RichText::new(t.gm_actions).strong().color(colors.text));
        if data.actions.is_empty() {
            cols[1].label(
                RichText::new(t.gm_no_actions)
                    .size(11.5)
                    .color(colors.text_muted),
            );
        }
        cols[1].horizontal_wrapped(|ui| {
            for a in &data.actions {
                chip(ui, a, colors.info, colors);
            }
        });
    });
}

/// The scenes, as trees of nodes.
fn scenes_tab(
    ui: &mut Ui,
    state: &mut GameStudioState,
    t: &Strings,
    colors: &Palette,
    asked: &mut Asked,
) {
    if !waiting(ui, state, t, colors) {
        return;
    }
    let Some(data) = &state.data else {
        return;
    };
    if data.scenes.is_empty() {
        ui.label(RichText::new(t.gm_no_scenes).color(colors.text_muted));
        return;
    }
    let mut pick = None;
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(260.0);
            ScrollArea::vertical()
                .id_salt("vyron-game-scenes")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for (i, s) in data.scenes.iter().enumerate() {
                        let main = data
                            .main_scene
                            .as_deref()
                            .is_some_and(|m| Path::new(m) == s.path);
                        let text = if main {
                            format!("{}  {}", icons::STAR, s.path.display())
                        } else {
                            s.path.display().to_string()
                        };
                        if ui.selectable_label(state.scene == i, text).clicked() {
                            pick = Some(i);
                        }
                    }
                });
        });
        ui.separator();
        let Some(scene) = data.scenes.get(state.scene) else {
            return;
        };
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(scene.path.display().to_string())
                        .strong()
                        .color(colors.text),
                );
                if ui.small_button(t.gm_open_file).clicked() {
                    asked.open = Some(scene.path.clone());
                }
            });
            ScrollArea::vertical()
                .id_salt("vyron-game-nodes")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for n in &scene.nodes {
                        ui.horizontal(|ui| {
                            ui.add_space(n.depth as f32 * 18.0);
                            let icon = if n.depth == 0 {
                                icons::LIST_TREE
                            } else {
                                icons::DOT
                            };
                            ui.label(
                                RichText::new(format!("{icon}  {}", n.name)).color(colors.text),
                            );
                            if !n.kind.is_empty() {
                                chip(ui, &n.kind, colors.accent, colors);
                            }
                            if let Some(i) = &n.instance {
                                let r = chip(ui, &fill(t.gm_instance, &[i]), colors.info, colors)
                                    .interact(egui::Sense::click())
                                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                                if r.clicked()
                                    && let Some(at) =
                                        data.scenes.iter().position(|s| s.path == Path::new(i))
                                {
                                    pick = Some(at);
                                }
                            }
                            if let Some(s) = &n.script {
                                let r = chip(
                                    ui,
                                    &format!("{}  {s}", icons::CODE),
                                    colors.success,
                                    colors,
                                )
                                .interact(egui::Sense::click())
                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                                if r.clicked() {
                                    asked.open = Some(PathBuf::from(s));
                                }
                            }
                        });
                    }
                });
        });
    });
    if let Some(i) = pick {
        state.scene = i;
    }
}

/// The name of a kind of asset.
fn kind_name(kind: AssetKind, t: &Strings) -> &'static str {
    match kind {
        AssetKind::Image => t.gm_kind_image,
        AssetKind::Audio => t.gm_kind_audio,
        AssetKind::Model => t.gm_kind_model,
        AssetKind::Font => t.gm_kind_font,
        AssetKind::Map => t.gm_kind_map,
    }
}

/// The assets, a preview of the one picked, and its animation.
fn assets_tab(
    ui: &mut Ui,
    state: &mut GameStudioState,
    t: &'static Strings,
    colors: &Palette,
    asked: &mut Asked,
) {
    if !waiting(ui, state, t, colors) {
        return;
    }
    ui.horizontal(|ui| {
        ui.checkbox(&mut state.unused_only, t.gm_only_unused);
        ui.add_space(8.0);
        ui.add(
            egui::TextEdit::singleline(&mut state.find)
                .hint_text(t.gm_find)
                .desired_width(220.0),
        );
    });
    ui.label(
        RichText::new(t.gm_unused_hint)
            .size(11.0)
            .color(colors.text_muted),
    );
    ui.add_space(4.0);
    let shown: Vec<Asset> = state.shown().into_iter().cloned().collect();
    if shown.is_empty() {
        ui.label(RichText::new(t.gm_no_assets).color(colors.text_muted));
        return;
    }
    let Some(root) = state.root.clone() else {
        return;
    };
    let ctx = ui.ctx().clone();
    let mut pick = None;
    let detail_width = if state.asset.is_some() { 380.0 } else { 0.0 };
    ui.horizontal_top(|ui| {
        let list_width = ui.available_width() - detail_width;
        ui.vertical(|ui| {
            ui.set_width(list_width);
            ScrollArea::vertical()
                .id_salt("vyron-game-assets")
                .auto_shrink([false, false])
                .show_rows(ui, 36.0, shown.len(), |ui, range| {
                    for a in &shown[range] {
                        let picked = state.asset.as_deref() == Some(a.path.as_path());
                        let fill_colour = if picked {
                            mix(colors.surface, colors.accent, 0.18)
                        } else {
                            Color32::TRANSPARENT
                        };
                        let texture = if a.kind == AssetKind::Image {
                            state.texture(&ctx, &root, &a.path)
                        } else {
                            None
                        };
                        let r = Frame::new()
                            .fill(fill_colour)
                            .corner_radius(6)
                            .inner_margin(Margin::symmetric(6, 2))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    let (rect, _) = ui.allocate_exact_size(
                                        egui::vec2(32.0, 32.0),
                                        egui::Sense::hover(),
                                    );
                                    ui.painter().rect_filled(rect, 4.0, colors.background);
                                    match &texture {
                                        Some(tex) => {
                                            let size = fit(tex.resolution_vec2(), 30.0);
                                            let at =
                                                egui::Rect::from_center_size(rect.center(), size);
                                            egui::Image::new((tex.id(), size)).paint_at(ui, at);
                                        }
                                        None => {
                                            ui.painter().text(
                                                rect.center(),
                                                egui::Align2::CENTER_CENTER,
                                                kind_icon(a.kind),
                                                egui::FontId::proportional(16.0),
                                                colors.text_muted,
                                            );
                                        }
                                    }
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(a.path.display().to_string())
                                                .color(colors.text),
                                        )
                                        .truncate(),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            ui.label(
                                                RichText::new(t.size(a.bytes))
                                                    .monospace()
                                                    .size(11.5)
                                                    .color(colors.text_muted),
                                            );
                                            if let Some((w, h)) = a.pixels {
                                                ui.label(
                                                    RichText::new(format!("{w}×{h}"))
                                                        .monospace()
                                                        .size(11.5)
                                                        .color(colors.text_muted),
                                                );
                                            }
                                            if !a.used {
                                                chip(ui, t.gm_unused_chip, colors.warning, colors);
                                            }
                                            chip(ui, kind_name(a.kind, t), colors.accent, colors);
                                        },
                                    );
                                });
                            })
                            .response
                            .interact(egui::Sense::click());
                        if r.clicked() {
                            pick = Some(a.path.clone());
                        }
                    }
                });
        });
        if let Some(path) = state.asset.clone()
            && let Some(a) = shown.iter().find(|a| a.path == path)
        {
            ui.vertical(|ui| {
                ui.set_width(detail_width - 8.0);
                detail(ui, state, &ctx, &root, a, t, colors, asked);
            });
        }
    });
    if let Some(p) = pick {
        state.asset = if state.asset.as_ref() == Some(&p) {
            None
        } else {
            state.grid = (1, 1);
            Some(p)
        };
    }
}

/// The icon of a kind of asset.
fn kind_icon(kind: AssetKind) -> &'static str {
    match kind {
        AssetKind::Image => icons::PAINTCAN,
        AssetKind::Audio => icons::RECORD,
        AssetKind::Model => icons::LAYERS,
        AssetKind::Font => icons::KEYWORD,
        AssetKind::Map => icons::MAP,
    }
}

/// `size` made to fit in a square of `side`, its shape kept.
fn fit(size: egui::Vec2, side: f32) -> egui::Vec2 {
    let scale = (side / size.x.max(size.y).max(1.0)).min(8.0);
    size * scale
}

/// The frame of a sprite sheet shown at `time`: its part of the picture.
pub fn frame_uv(grid: (u32, u32), fps: f32, time: f64) -> egui::Rect {
    let (cols, rows) = (grid.0.max(1), grid.1.max(1));
    let count = cols * rows;
    let index = ((time * f64::from(fps.max(0.0))) as u64 % u64::from(count)) as u32;
    let (x, y) = (index % cols, index / cols);
    let (w, h) = (1.0 / cols as f32, 1.0 / rows as f32);
    egui::Rect::from_min_size(egui::pos2(x as f32 * w, y as f32 * h), egui::vec2(w, h))
}

/// The details of an asset: its picture, and its sprite sheet animated.
#[allow(clippy::too_many_arguments)]
fn detail(
    ui: &mut Ui,
    state: &mut GameStudioState,
    ctx: &egui::Context,
    root: &Path,
    a: &Asset,
    t: &Strings,
    colors: &Palette,
    asked: &mut Asked,
) {
    ui.label(
        RichText::new(a.path.display().to_string())
            .strong()
            .color(colors.text),
    );
    ui.label(
        RichText::new(if a.used {
            t.gm_used_by_code
        } else {
            t.gm_unused_hint
        })
        .size(11.5)
        .color(if a.used {
            colors.text_muted
        } else {
            colors.warning
        }),
    );
    ui.horizontal(|ui| {
        if ui.small_button(t.gm_copy_path).clicked() {
            asked.copy = Some(a.path.display().to_string());
        }
    });
    ui.add_space(6.0);
    let Some(tex) = (a.kind == AssetKind::Image)
        .then(|| state.texture(ctx, root, &a.path))
        .flatten()
    else {
        if a.kind == AssetKind::Image {
            ui.label(
                RichText::new(t.gm_no_preview)
                    .size(11.5)
                    .color(colors.text_muted),
            );
        }
        return;
    };
    let side = ui.available_width().min(360.0);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(side, side * 0.6), egui::Sense::hover());
    checker(ui, rect, colors);
    let size = fit(tex.resolution_vec2(), rect.height() - 8.0);
    egui::Image::new((tex.id(), size))
        .paint_at(ui, egui::Rect::from_center_size(rect.center(), size));
    ui.add_space(8.0);
    ui.label(RichText::new(t.gm_animator).strong().color(colors.text));
    ui.label(
        RichText::new(t.gm_animator_hint)
            .size(11.0)
            .color(colors.text_muted),
    );
    ui.horizontal(|ui| {
        ui.label(t.gm_columns);
        ui.add(egui::DragValue::new(&mut state.grid.0).range(1..=64));
        ui.label(t.gm_rows);
        ui.add(egui::DragValue::new(&mut state.grid.1).range(1..=64));
        ui.label(t.gm_fps);
        ui.add(
            egui::DragValue::new(&mut state.fps)
                .range(1.0..=60.0)
                .speed(0.2),
        );
        let label = if state.playing {
            icons::DEBUG_PAUSE
        } else {
            icons::PLAY
        };
        if ui.button(label).clicked() {
            state.playing = !state.playing;
        }
    });
    let time = if state.playing {
        ui.input(|i| i.time)
    } else {
        0.0
    };
    let uv = frame_uv(state.grid, state.fps, time);
    let frame = tex.resolution_vec2() * uv.size();
    let (cell, _) = ui.allocate_exact_size(egui::vec2(side, 150.0), egui::Sense::hover());
    checker(ui, cell, colors);
    let shown = fit(frame, 140.0);
    egui::Image::new((tex.id(), shown))
        .uv(uv)
        .paint_at(ui, egui::Rect::from_center_size(cell.center(), shown));
    let (w, h) = (
        tex.resolution()[0] as u32 / state.grid.0.max(1),
        tex.resolution()[1] as u32 / state.grid.1.max(1),
    );
    ui.label(
        RichText::new(fill(
            t.gm_frame_size,
            &[&w, &h, &(state.grid.0 * state.grid.1)],
        ))
        .size(11.0)
        .color(colors.text_muted),
    );
    if state.playing && state.grid.0 * state.grid.1 > 1 {
        ctx.request_repaint_after(std::time::Duration::from_secs_f32(1.0 / state.fps.max(1.0)));
    }
}

/// A checkerboard behind a picture, to see what is transparent.
fn checker(ui: &mut Ui, rect: egui::Rect, colors: &Palette) {
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 6.0, colors.background);
    let step = 12.0;
    let dark = mix(colors.background, colors.text, 0.06);
    let mut y = rect.top();
    let mut row = 0;
    while y < rect.bottom() {
        let mut x = rect.left() + if row % 2 == 0 { 0.0 } else { step };
        while x < rect.right() {
            painter.rect_filled(
                egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(step, step)).intersect(rect),
                0.0,
                dark,
            );
            x += step * 2.0;
        }
        y += step;
        row += 1;
    }
}

/// A new game from a template.
fn new_tab(
    ui: &mut Ui,
    state: &mut GameStudioState,
    t: &Strings,
    colors: &Palette,
    asked: &mut Asked,
) {
    ui.label(RichText::new(t.gm_new_intro).color(colors.text_muted));
    ui.add_space(8.0);
    ui.horizontal_wrapped(|ui| {
        for template in &TEMPLATES {
            let e = template.engine;
            let picked = state.engine == e;
            let fill_colour = if picked {
                mix(colors.surface, colors.accent, 0.22)
            } else {
                colors.background
            };
            let r = Frame::new()
                .fill(fill_colour)
                .corner_radius(10)
                .inner_margin(Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.set_width(170.0);
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(e.name())
                                .strong()
                                .size(15.0)
                                .color(colors.text),
                        );
                        ui.label(
                            RichText::new(e.language())
                                .size(11.5)
                                .color(colors.text_muted),
                        );
                    });
                })
                .response
                .interact(egui::Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if r.clicked() {
                state.engine = e;
            }
        }
    });
    ui.add_space(10.0);
    egui::Grid::new("vyron-game-new")
        .num_columns(2)
        .spacing([12.0, 8.0])
        .show(ui, |ui| {
            ui.label(t.gm_name);
            ui.add(egui::TextEdit::singleline(&mut state.name).desired_width(320.0));
            ui.end_row();
            ui.label(t.gm_folder);
            ui.add(egui::TextEdit::singleline(&mut state.folder).desired_width(480.0));
            ui.end_row();
        });
    let (_, dir) = state.new_game();
    ui.label(
        RichText::new(fill(t.gm_will_create, &[&readable(&dir)]))
            .size(11.5)
            .color(colors.text_muted),
    );
    if let Some(template) = game::template(state.engine) {
        ui.label(
            RichText::new(
                template
                    .files
                    .iter()
                    .map(|(p, _)| *p)
                    .collect::<Vec<_>>()
                    .join("  ·  "),
            )
            .monospace()
            .size(11.5)
            .color(colors.text_muted),
        );
    }
    ui.add_space(8.0);
    let ok = !state.folder.trim().is_empty();
    let b = egui::Button::new(
        RichText::new(format!("{}  {}", icons::ROCKET, t.gm_create)).color(colors.accent_text),
    )
    .fill(colors.accent);
    if ui.add_enabled(ok, b).clicked() {
        asked.create = true;
    }
    ui.label(
        RichText::new(t.gm_new_hint)
            .size(11.0)
            .color(colors.text_muted),
    );
}

/// The model as game designer.
fn designer_tab(
    ui: &mut Ui,
    state: &mut GameStudioState,
    t: &'static Strings,
    colors: &Palette,
    markdown: MarkdownView,
    asked: &mut Asked,
) {
    if !waiting(ui, state, t, colors) {
        return;
    }
    ui.label(RichText::new(t.gm_designer_intro).color(colors.text_muted));
    ui.add_space(6.0);
    ui.label(RichText::new(t.gm_mechanic).strong().color(colors.text));
    ui.add(
        egui::TextEdit::multiline(&mut state.mechanic)
            .hint_text(t.gm_mechanic_hint)
            .desired_rows(2)
            .desired_width(f32::INFINITY),
    );
    let busy = state
        .ai
        .as_ref()
        .is_some_and(|(_, j)| j.answer.is_empty() && j.error.is_none());
    ui.horizontal(|ui| {
        let ok = !state.mechanic.trim().is_empty() && !busy;
        if ui
            .add_enabled(
                ok,
                egui::Button::new(format!("{}  {}", icons::SPARKLE, t.gm_write_mechanic)),
            )
            .clicked()
        {
            asked.ask = Some(Ask::Mechanic);
        }
        ui.separator();
        for (ask, label) in [
            (Ask::Ideas, t.gm_ask_ideas),
            (Ask::Feel, t.gm_ask_feel),
            (Ask::Levels, t.gm_ask_levels),
        ] {
            if ui
                .add_enabled(
                    !busy,
                    egui::Button::new(format!("{}  {label}", icons::LIGHTBULB)),
                )
                .clicked()
            {
                asked.ask = Some(ask);
            }
        }
    });
    ui.add_space(6.0);
    let Some((ask, job)) = &state.ai else {
        return;
    };
    vyron_panel::ai_job::sent(ui, job, t, colors);
    if let Some(e) = &job.error {
        ui.label(RichText::new(e).color(colors.error));
        return;
    }
    if job.answer.is_empty() {
        ui.horizontal(|ui| {
            spinner::spinner(ui);
            ui.label(RichText::new(t.sc_thinking).color(colors.text_muted));
        });
        return;
    }
    if *ask == Ask::Mechanic {
        let engine = state
            .data
            .as_ref()
            .and_then(|d| d.engine)
            .unwrap_or(state.engine);
        let name = game::mechanic_file(&job.answer, engine);
        ui.horizontal(|ui| {
            if ui
                .button(format!("{}  {}", icons::SAVE, fill(t.gm_save_as, &[&name])))
                .clicked()
            {
                asked.save = true;
            }
            if ui
                .button(format!("{}  {}", icons::COPY, t.gm_copy_code))
                .clicked()
            {
                asked.copy = Some(first_code(&job.answer));
            }
        });
    }
    ScrollArea::vertical()
        .id_salt("vyron-game-answer")
        .auto_shrink([false, true])
        .show(ui, |ui| {
            Frame::new()
                .fill(mix(colors.background, colors.accent, 0.06))
                .corner_radius(6)
                .inner_margin(Margin::same(8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    markdown(ui, &job.answer, t, colors);
                });
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::{self, Folder, Stage};
    use egui::{Key, Modifiers};
    use vyron_core::i18n::EN;
    use vyron_panel::fake::Fake;

    /// The studio on stage, and what it copied last.
    #[derive(Default)]
    struct Bench {
        studio: GameStudioState,
        copied: String,
    }

    /// Opens the studio on a project, and waits until it is read.
    fn opened(root: &Path) -> Stage<Bench> {
        let mut host = Fake::on(root);
        let mut bench = Bench::default();
        bench.studio.show(&mut host);
        let mut stage = Stage::with(host, bench, |ui, bench, host, t, colors| {
            let ctx = ui.ctx().clone();
            bench.studio.poll(host);
            let closed = window(&mut bench.studio, host, &ctx, t, colors);
            ctx.output(|o| {
                for command in &o.commands {
                    if let egui::OutputCommand::CopyText(text) = command {
                        bench.copied.clone_from(text);
                    }
                }
            });
            closed
        });
        stage.wait(|p| !p.view.studio.reading());
        stage
    }

    #[test]
    fn no_game_is_made_in_a_folder_that_is_only_online() {
        let folder = Folder::with(&[("README.md", "# Games\n")]);
        let mut app = Fake::on_part(&folder.0, &["star-hunt/project.godot"]);
        let mut studio = GameStudioState {
            folder: folder.0.display().to_string(),
            name: "Star Hunt".into(),
            ..Default::default()
        };
        let dir = studio.new_game().1;
        assert_eq!(dir, folder.0.join("star-hunt"));
        studio.create_game(&mut app);
        assert!(!dir.exists() && app.opened.is_empty());
        // Another name is free.
        studio.name = "Moon Hunt".into();
        studio.create_game(&mut app);
        assert!(folder.0.join("moon-hunt").is_dir());
    }

    /// A Godot game: two scenes, one an instance in the other, a sprite
    /// sheet of 8 × 4 pixels, a picture and a sound nothing uses.
    fn star_hunt() -> Folder {
        let folder = Folder::with(&[
            (
                "project.godot",
                "[application]\nconfig/name=\"Star Hunt\"\nrun/main_scene=\"res://main.tscn\"\n\n\
                 [input]\nleap={\n\"events\": []\n}\nshoot={\n\"events\": []\n}\n",
            ),
            (
                "main.tscn",
                "[ext_resource type=\"Script\" path=\"res://player.gd\" id=\"1\"]\n\
                 [ext_resource type=\"PackedScene\" path=\"res://enemy.tscn\" id=\"2\"]\n\n\
                 [node name=\"Level\" type=\"Node2D\"]\n\n\
                 [node name=\"Player\" type=\"CharacterBody2D\" parent=\".\"]\n\
                 script = ExtResource(\"1\")\n\n\
                 [node name=\"Bat\" parent=\".\" instance=ExtResource(\"2\")]\n\n\
                 [node name=\"Eyes\" type=\"Camera2D\" parent=\"Player\"]\n",
            ),
            (
                "enemy.tscn",
                "[node name=\"Enemy\" type=\"Area2D\"]\n\n\
                 [node name=\"Wings\" type=\"Sprite2D\" parent=\".\"]\n",
            ),
            (
                "player.gd",
                "extends CharacterBody2D\nvar sheet = preload(\"res://hero.png\")\n",
            ),
            ("boom.wav", &"R".repeat(1536)),
        ]);
        for (name, (w, h)) in [("hero.png", (8, 4)), ("moon.png", (2, 2))] {
            let mut bytes = Vec::new();
            let mut encoder = png::Encoder::new(&mut bytes, w, h);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().unwrap();
            let pixels = [200, 80, 40, 255].repeat((w * h) as usize);
            writer.write_image_data(&pixels).unwrap();
            writer.finish().unwrap();
            std::fs::write(folder.0.join(name), bytes).unwrap();
        }
        folder
    }

    /// The text drawn just after `label`, the first time it is.
    fn after(stage: &Stage<Bench>, label: &str) -> String {
        let texts = stage.texts();
        let at = texts.iter().position(|s| s == label).expect(label);
        texts[at + 1].clone()
    }

    #[test]
    fn without_a_project_the_studio_does_not_speak_of_dependencies() {
        let mut host = Fake::default();
        let mut bench = Bench::default();
        bench.studio.show(&mut host);
        let stage = Stage::with(host, bench, |ui, bench, host, t, colors| {
            window(&mut bench.studio, host, &ui.ctx().clone(), t, colors)
        });
        stage.assert_shows(&["Open a project folder first."]);
        stage.assert_hides(&["dependencies"]);
    }

    #[test]
    fn the_game_is_summed_up_and_played_in_a_click() {
        let folder = star_hunt();
        let mut stage = opened(&folder.0);
        stage.assert_shows(&[
            "Star Hunt · Godot",
            "Scenes (2)",
            "Assets (3)",
            "2 unused",
            "Main scene: main.tscn",
            "leap",
            "shoot",
        ]);
        let weight = |name: &str| std::fs::metadata(folder.0.join(name)).unwrap().len();
        for (label, value) in [
            ("Engine", "Godot".to_owned()),
            ("Language", "GDScript".to_owned()),
            ("Scripts", "1".to_owned()),
            ("Images", EN.size(weight("hero.png") + weight("moon.png"))),
            ("Sounds", "1.5 KB".to_owned()),
            ("Unused", EN.size(weight("moon.png") + 1536)),
        ] {
            assert_eq!(after(&stage, label), value, "{label}");
        }
        stage.click("Play");
        stage.click("Open in the engine's editor");
        let ran = |title: &str, command: &str| (title.to_owned(), command.to_owned());
        assert_eq!(
            stage.host().terminal,
            [
                ran("Play Star Hunt · Godot", "godot --path ."),
                ran("Editor Star Hunt · Godot", "godot --editor --path ."),
            ]
        );
        // A script opens in the editor, the studio out of the way.
        stage.click("player.gd");
        assert_eq!(stage.host().places, [(folder.0.join("player.gd"), 0, 0)]);
        assert!(!stage.view().studio.open);
    }

    #[test]
    fn the_scenes_are_trees_that_lead_to_their_instances_and_scripts() {
        let folder = star_hunt();
        let mut stage = opened(&folder.0);
        stage.click("Scenes (2)");
        // The first scene has a star: it is where the game starts.
        let main = format!("{}  main.tscn", icons::STAR);
        stage.click(&main);
        stage.assert_shows(&["Level", "Node2D", "CharacterBody2D", "Camera2D"]);
        stage.assert_hides(&["Wings"]);
        // Each node under its parent, a step to its right.
        let node = |name: &str| {
            let placed = stage.placed();
            let found = placed.iter().find(|(text, _)| text.ends_with(name));
            found.expect(name).1.min
        };
        let (level, player, eyes, bat) = (node("Level"), node("Player"), node("Eyes"), node("Bat"));
        assert!(level.y < player.y && player.y < eyes.y && eyes.y < bat.y);
        assert!(level.x < player.x && player.x < eyes.x && bat.x == player.x);
        // An instance leads to its scene.
        stage.click("instance of enemy.tscn");
        stage.assert_shows(&["Enemy", "Area2D", "Wings", "Sprite2D"]);
        stage.assert_hides(&["Level", "CharacterBody2D"]);
        // A script opens in the editor.
        stage.click(&main);
        stage.click("player.gd");
        assert_eq!(stage.host().places, [(folder.0.join("player.gd"), 0, 0)]);
    }

    #[test]
    fn the_assets_nothing_uses_are_pointed_out_and_a_sheet_is_cut_in_frames() {
        let folder = star_hunt();
        let mut stage = opened(&folder.0);
        stage.click("Assets (3)");
        stage.assert_shows(&[
            "hero.png", "8×4", "moon.png", "2×2", "boom.wav", "1.5 KB", "sound",
        ]);
        let unused = stage.texts().iter().filter(|s| *s == "unused").count();
        assert_eq!(unused, 2);
        stage.click("Only unused");
        stage.assert_shows(&["moon.png", "boom.wav"]);
        stage.assert_hides(&["hero.png"]);
        stage.click("Only unused");
        stage.write("Filter assets…", "HERO");
        stage.assert_shows(&["hero.png"]);
        stage.assert_hides(&["moon.png", "boom.wav"]);
        // The sheet picked: its frames, once its columns and rows are said.
        stage.click("hero.png");
        stage.assert_shows(&[
            "Used by the code or a scene.",
            "Frame of 8 × 4 px · 1 frames",
        ]);
        stage.write("1", "4");
        stage.key(Key::Enter, Modifiers::NONE);
        stage.write("1", "2");
        stage.key(Key::Enter, Modifiers::NONE);
        stage.assert_shows(&["Frame of 2 × 2 px · 8 frames"]);
        stage.click("Copy path");
        assert_eq!(stage.view().copied, "hero.png");
    }

    #[test]
    fn a_new_game_is_written_where_it_was_said_and_never_over_another() {
        let folder = Folder::with(&[("notes/readme.md", "# Notes\n")]);
        let mut stage = opened(&folder.0.join("notes"));
        // No game here: the studio offers to make one.
        stage.assert_shows(&["No game engine found in this folder"]);
        stage.click(&format!("{}  New game", icons::ADD));
        stage.click("LÖVE");
        stage.assert_shows(&["conf.lua  ·  main.lua"]);
        stage.write("Star Hunt", "Moon Run");
        // Told and opened as a person writes it, not as the disk does.
        let dir = plain(&folder.0).join("moon-run");
        stage.assert_shows(&[&format!("Will be created in {}", dir.display())]);
        stage.click("Create and open the game");
        let conf = std::fs::read_to_string(dir.join("conf.lua")).unwrap();
        assert!(conf.contains("Moon Run"), "{conf}");
        assert!(dir.join("main.lua").is_file());
        assert_eq!(stage.host().places, [(dir.join("conf.lua"), 0, 0)]);
        assert_eq!(
            stage.host().said.pop().unwrap().1,
            format!("Moon Run (LÖVE) was created in {}", dir.display())
        );
        // A second time, the first game is left as it is.
        std::fs::write(dir.join("conf.lua"), "-- mine").unwrap();
        stage.click("New game");
        stage.click("Create and open the game");
        let (level, said) = stage.host().said.pop().unwrap();
        assert_eq!(level, Level::Error);
        assert!(said.contains("is not empty"), "{said}");
        let conf = std::fs::read_to_string(dir.join("conf.lua")).unwrap();
        assert_eq!(conf, "-- mine");
    }

    #[test]
    fn the_designer_knows_the_game_and_its_mechanic_becomes_a_file() {
        let folder = star_hunt();
        let mut stage = opened(&folder.0);
        stage.click("AI game designer");
        stage.host().answer = "Let the bats sleep until noon.".into();
        stage.click("Ideas for the game");
        let asked = stage.host().asked.pop().unwrap();
        for part in [
            "Suggest five ideas",
            "Engine: Godot (GDScript)",
            "Input actions: leap, shoot",
            "  - Bat (instance of enemy.tscn)",
            "Assets: 2 images, 1 sounds",
        ] {
            assert!(asked.contains(part), "{part:?} is not in {asked}");
        }
        stage.assert_shows(&["Let the bats sleep until noon."]);
        stage.assert_hides(&["Save as"]);
        // A mechanic is asked in words, read, then saved under its name.
        stage.host().answer =
            "File: dash.gd\n\n```gdscript\nextends Node\nvar speed = 900\n```".into();
        stage.write("E.g. a double jump", "a dash with a short pause");
        stage.click("Write the mechanic");
        let asked = stage.host().asked.pop().unwrap();
        assert!(asked.contains("Mechanic wanted: a dash with a short pause"));
        stage.assert_shows(&["var speed = 900"]);
        let code = "extends Node\nvar speed = 900";
        stage.click("Copy the code");
        assert_eq!(stage.view().copied, code);
        stage.click("Save as dash.gd");
        let path = folder.0.join("dash.gd");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), format!("{code}\n"));
        assert_eq!(stage.host().places, [(path, 0, 0)]);
        assert!(!stage.view().studio.open);
    }

    #[test]
    fn a_mechanic_with_dots_in_place_of_a_secret_says_so() {
        let folder = star_hunt();
        let mut stage = opened(&folder.0);
        stage.click("AI game designer");
        stage.host().answer = "File: score.gd\n\n```gdscript\nvar key = \"••••\"\n```".into();
        stage.write("E.g. a double jump", "send the score");
        stage.click("Write the mechanic");
        stage.click("Save as score.gd");
        let t = vyron_core::Locale::En.strings();
        let (level, said) = stage.host().said.pop().unwrap();
        assert_eq!((level, said.as_str()), (Level::Warn, t.ai_answer_hidden));
        assert!(folder.0.join("score.gd").exists());
    }

    #[test]
    fn a_mechanic_whose_file_is_there_is_numbered_beside_it() {
        let folder = star_hunt();
        let scripts = folder.0.join("scripts");
        std::fs::create_dir_all(&scripts).unwrap();
        std::fs::write(scripts.join("dash.gd"), "mine").unwrap();
        let mut stage = opened(&folder.0);
        stage.click("AI game designer");
        stage.host().answer = "File: scripts/dash.gd\n\n```gdscript\nextends Node\n```".into();
        stage.write("E.g. a double jump", "a dash");
        stage.click("Write the mechanic");
        stage.click("Save as scripts/dash.gd");
        let path = scripts.join("dash-2.gd");
        assert_eq!(stage.host().places, [(path.clone(), 0, 0)]);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "extends Node\n");
        let mine = std::fs::read_to_string(scripts.join("dash.gd")).unwrap();
        assert_eq!(mine, "mine");
        assert!(!folder.0.join("dash-2.gd").exists());
    }

    #[test]
    fn a_game_without_a_name_is_written_where_it_was_said() {
        let folder = Folder::with(&[("notes/readme.md", "# Notes\n")]);
        let mut stage = opened(&folder.0.join("notes"));
        stage.click(&format!("{}  New game", icons::ADD));
        stage.write("Star Hunt", " ");
        let announced = "Will be created in ";
        let shown = stage.texts();
        let shown = shown.iter().find_map(|s| s.strip_prefix(announced));
        let dir = PathBuf::from(shown.unwrap());
        assert_eq!(dir.parent(), Some(plain(&folder.0).as_path()));
        assert!(!dir.exists());
        stage.click("Create and open the game");
        assert!(dir.is_dir(), "{:?}", stage.host().said);
        let (_, said) = stage.host().said.pop().unwrap();
        assert!(said.ends_with(&dir.display().to_string()), "{said}");
    }

    #[test]
    fn frames_go_through_the_sheet_row_by_row() {
        let first = frame_uv((4, 2), 8.0, 0.0);
        assert_eq!(first.min, egui::pos2(0.0, 0.0));
        assert_eq!(first.size(), egui::vec2(0.25, 0.5));
        // At 8 frames a second, after half a second: the fifth frame, first
        // of the second row.
        let fifth = frame_uv((4, 2), 8.0, 0.5);
        assert_eq!(fifth.min, egui::pos2(0.0, 0.5));
        // After a whole loop, back to the start.
        assert_eq!(frame_uv((4, 2), 8.0, 1.0).min, egui::pos2(0.0, 0.0));
        assert_eq!(frame_uv((1, 1), 8.0, 3.7).size(), egui::vec2(1.0, 1.0));
    }

    #[test]
    fn the_model_is_told_the_engine_scenes_and_assets() {
        let game = Game {
            engine: Some(Engine::Godot),
            name: "Star Hunt".into(),
            actions: vec!["jump".into()],
            scripts: vec!["player.gd".into()],
            scenes: vec![game::Scene {
                path: "main.tscn".into(),
                nodes: game::godot_scene(
                    "[node name=\"Main\" type=\"Node2D\"]\n[node name=\"Player\" type=\"CharacterBody2D\" parent=\".\"]\n",
                ),
            }],
            ..Default::default()
        };
        let s = summary(&game, None);
        assert!(s.contains("Engine: Godot (GDScript)"));
        assert!(s.contains("Input actions: jump"));
        assert!(s.contains("  - Player (CharacterBody2D)"));
        assert!(s.contains("Scripts: player.gd"));
        // Written as the model must write them back, on every system.
        let game = Game {
            scripts: vec![Path::new("src").join("player.gd")],
            scenes: vec![game::Scene {
                path: Path::new("levels").join("one.tscn"),
                nodes: Vec::new(),
            }],
            ..Default::default()
        };
        let s = summary(&game, None);
        assert!(s.contains("Scripts: src/player.gd"), "{s}");
        assert!(s.contains("Scene levels/one.tscn:"), "{s}");
    }

    /// What the model wrote for one game is not written in another one.
    #[test]
    fn a_mechanic_asked_for_a_game_ends_with_it() {
        let (first, second) = (star_hunt(), Folder::with(&[("README.md", "# Shop\n")]));
        for made in [false, true] {
            let mut stage = opened(&first.0);
            stage.host().answer = "```gdscript\nfunc dash():\n\tpass\n```\n".into();
            stage.view().studio.mechanic = "The player dashes".into();
            stage.wait(|p| {
                p.view.studio.ask_game_designer(Ask::Mechanic, &mut p.host);
                true
            });
            stage.wait(|p| p.view.studio.ai.as_ref().is_some_and(|(_, job)| job.done));
            // Another project is opened, or a new game is made in it: the
            // window opens it while the studio works.
            let place = second.0.join(if made { "moon" } else { "." });
            stage.wait(|p| {
                p.host.root = Some(place.clone());
                if made {
                    p.view.studio.folder = second.0.display().to_string();
                    p.view.studio.name = "Moon".into();
                    p.view.studio.create_game(&mut p.host);
                } else {
                    p.view.studio.leave();
                    p.view.studio.show(&mut p.host);
                }
                true
            });
            assert!(stage.view().studio.ai.is_none(), "made: {made}");
            assert_eq!(stage.view().studio.mechanic, "");
            stage.wait(|p| !p.view.studio.reading());
            let files = || std::fs::read_dir(&place).unwrap().count();
            let before = files();
            stage.wait(|p| {
                p.view.studio.save_mechanic(&mut p.host);
                true
            });
            assert_eq!(files(), before);
        }
    }

    #[test]
    fn a_game_closed_is_not_read_nor_shown_any_more() {
        let first = star_hunt();
        let mut stage = opened(&first.0);
        stage.assert_shows(&["Star Hunt · Godot"]);
        let game = stage.view().studio.data.clone().expect("the game read");
        let (job, held) = stage::held(game);
        stage.view().studio.job = Some(job);
        stage.view().studio.leave();
        stage.host().root = None;
        held.go();
        stage.draw();
        assert!(!stage.view().studio.reading());
        assert!(stage.view().studio.data.is_none() && stage.view().studio.root.is_none());
        stage.assert_hides(&["Star Hunt · Godot"]);
    }
}
