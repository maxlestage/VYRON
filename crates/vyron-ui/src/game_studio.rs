//! Game Studio: the video game of the project — the engine it runs on,
//! its scenes as trees, its sprites and sounds, an animator for its
//! sprite sheets — new games made from templates, and the model as game
//! designer: mechanics written in the language of the engine, ideas, game
//! feel and level design (`vyron-insight::game`).

use crate::ai_job::{AiJob, first_code};
use crate::look::{Palette, mix};
use crate::modal::{self, chip};
use crate::workbench::Workbench;
use egui::{Color32, Frame, Margin, RichText, ScrollArea, TextureHandle, Ui};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_filesystem::exclude::Exclude;
use vyron_insight::game::{self, Asset, AssetKind, Engine, Game, TEMPLATES};
use vyron_insight::observatory::bytes;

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
    /// The question asked to the model, and its answer.
    pub ai: Option<(Ask, AiJob)>,
    textures: HashMap<PathBuf, Option<TextureHandle>>,
    job: Option<(Receiver<Game>, Arc<AtomicBool>)>,
}

impl Default for GameStudioState {
    fn default() -> Self {
        Self {
            open: false,
            root: None,
            data: None,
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
        let find = self.find.to_lowercase();
        data.assets
            .iter()
            .filter(|a| !self.unused_only || !a.used)
            .filter(|a| find.is_empty() || a.path.to_string_lossy().to_lowercase().contains(&find))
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
            .and_then(|bytes| game::decode_png(&bytes, 2048))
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

impl Workbench {
    /// Opens Game Studio and reads the project.
    pub(crate) fn show_game_studio(&mut self) {
        let root = self.tree.as_ref().map(|t| t.root().to_path_buf());
        if root != self.game_studio.root {
            self.game_studio.data = None;
            self.game_studio.asset = None;
            self.game_studio.scene = 0;
            self.game_studio.textures.clear();
        }
        if self.game_studio.folder.is_empty() {
            let parent = root
                .as_ref()
                .and_then(|r| r.parent().map(Path::to_path_buf))
                .or_else(|| directories::UserDirs::new().map(|u| u.home_dir().to_path_buf()));
            if let Some(p) = parent {
                self.game_studio.folder = p.display().to_string();
            }
        }
        if self.game_studio.name.is_empty() {
            self.game_studio.name = "Star Hunt".into();
        }
        self.game_studio.root = root;
        self.game_studio.open = true;
        self.read_game();
    }

    /// Reads the project again.
    fn read_game(&mut self) {
        if let Some((_, cancel)) = self.game_studio.job.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        let Some(root) = self.game_studio.root.clone() else {
            return;
        };
        let exclude = Exclude::new(&self.settings.files.exclude);
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        let repaint = self.repaint.clone();
        std::thread::Builder::new()
            .name("vyron-game-studio".into())
            .spawn(move || {
                let game = game::scan(&root, &exclude, &stop);
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                let _ = tx.send(game);
                if let Some(ctx) = repaint.get() {
                    ctx.request_repaint();
                }
            })
            .ok();
        self.game_studio.job = Some((rx, cancel));
    }

    /// Takes what the reading found, and what the model answers.
    pub(crate) fn game_studio_poll(&mut self) {
        let mut done = None;
        if let Some((rx, _)) = &self.game_studio.job
            && let Ok(game) = rx.try_recv()
        {
            done = Some(game);
        }
        if let Some(game) = done {
            self.game_studio.job = None;
            if let Some(engine) = game.engine
                && game::template(engine).is_some()
            {
                self.game_studio.engine = engine;
            }
            self.game_studio.textures.clear();
            self.game_studio.data = Some(game);
        }
        if let Some((_, job)) = &mut self.game_studio.ai {
            job.poll();
        }
    }

    /// Writes a new game from its template and opens it.
    fn create_game(&mut self) {
        let t = self.strings();
        let s = &self.game_studio;
        let engine = s.engine;
        let Some(template) = game::template(engine) else {
            return;
        };
        let name = if s.name.trim().is_empty() {
            "Star Hunt".to_owned()
        } else {
            s.name.trim().to_owned()
        };
        let dir = PathBuf::from(s.folder.trim()).join(game::slug(&name));
        match game::create(template, &dir, &name) {
            Ok(files) => {
                self.say(
                    Level::Info,
                    fill(t.gm_created, &[&name, &engine.name(), &dir.display()]),
                );
                self.open_folder(dir.clone());
                if let Some(first) = files
                    .iter()
                    .find(|f| f.extension().is_some_and(|e| e == engine.extension()))
                {
                    self.open_at(first.clone(), 0, 0);
                }
                self.show_game_studio();
                self.game_studio.tab = Tab::Game;
            }
            Err(e) => self.say(
                Level::Error,
                fill(t.gm_create_failed, &[&dir.display(), &e]),
            ),
        }
    }

    /// Asks the model, as game designer.
    fn ask_game_designer(&mut self, ask: Ask) {
        let t = self.strings();
        let Some(data) = &self.game_studio.data else {
            return;
        };
        let summary = summary(data, self.game_studio.root.as_deref());
        let (system, question) = match ask {
            Ask::Mechanic => {
                let engine = data.engine.unwrap_or(self.game_studio.engine);
                (
                    t.gm_ai_mechanic_system,
                    fill(
                        t.gm_ai_mechanic_question,
                        &[
                            &engine.name(),
                            &engine.language(),
                            &self.game_studio.mechanic.trim(),
                            &summary,
                        ],
                    ),
                )
            }
            Ask::Ideas => (t.gm_ai_designer_system, fill(t.gm_ai_ideas, &[&summary])),
            Ask::Feel => (t.gm_ai_designer_system, fill(t.gm_ai_feel, &[&summary])),
            Ask::Levels => (t.gm_ai_designer_system, fill(t.gm_ai_levels, &[&summary])),
        };
        let job = self.ask_ai(system, question);
        self.game_studio.ai = Some((ask, job));
    }

    /// Writes the mechanic the model wrote as a file of the game.
    fn save_mechanic(&mut self) {
        let t = self.strings();
        let (Some(root), Some(data), Some((_, job))) = (
            self.game_studio.root.clone(),
            &self.game_studio.data,
            &self.game_studio.ai,
        ) else {
            return;
        };
        let engine = data.engine.unwrap_or(self.game_studio.engine);
        let name = game::mechanic_file(&job.answer, engine);
        let code = first_code(&job.answer);
        let mut path = root.join(&name);
        let mut n = 2;
        while path.exists() {
            let stem = Path::new(&name)
                .file_stem()
                .map_or_else(|| "mechanic".into(), |s| s.to_string_lossy().into_owned());
            path = root.join(format!("{stem}-{n}.{}", engine.extension()));
            n += 1;
        }
        let written = path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(&path, code + "\n"));
        match written {
            Ok(()) => {
                self.say(Level::Info, fill(t.gm_saved, &[&path.display()]));
                self.refresh_explorer();
                self.game_studio.open = false;
                self.open_at(path, 0, 0);
            }
            Err(e) => self.say(Level::Error, fill(t.file_error, &[&path.display(), &e])),
        }
    }
}

/// What the model is told about the game.
fn summary(data: &Game, root: Option<&Path>) -> String {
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
        out.push_str(&format!("Scene {}:\n", scene.path.display()));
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
    let scripts: Vec<String> = data
        .scripts
        .iter()
        .take(30)
        .map(|p| p.display().to_string())
        .collect();
    if !scripts.is_empty() {
        out.push_str(&format!("Scripts: {}\n", scripts.join(", ")));
    }
    // The main script, so the model sees how the game is written.
    if let Some(root) = root
        && let Some(first) = data.scripts.first()
        && let Ok(text) = std::fs::read_to_string(root.join(first))
    {
        let head: String = text.lines().take(120).collect::<Vec<_>>().join("\n");
        out.push_str(&format!("\n{}:\n```\n{head}\n```\n", first.display()));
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
pub fn window(wb: &mut Workbench, ctx: &egui::Context, t: &'static Strings, colors: &Palette) {
    if !wb.game_studio.open {
        return;
    }
    let mut asked = Asked::default();
    let subtitle = match wb.game_studio.data.as_ref().and_then(|d| d.engine) {
        Some(e) => {
            let d = wb
                .game_studio
                .data
                .as_ref()
                .map(|d| d.name.as_str())
                .unwrap_or("");
            if d.is_empty() {
                e.name().to_owned()
            } else {
                format!("{d} · {}", e.name())
            }
        }
        None => String::new(),
    };
    let state = &mut wb.game_studio;
    let header = modal::show(
        ctx,
        "vyron-game-studio",
        t,
        colors,
        (crate::icons::GAME, t.gm_title, &subtitle),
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
                    crate::spinner::spinner(ui);
                }
            });
            ui.separator();
            match state.tab {
                Tab::Game => game_tab(ui, state, t, colors, &mut asked),
                Tab::Scenes => scenes_tab(ui, state, t, colors, &mut asked),
                Tab::Assets => assets_tab(ui, state, t, colors, &mut asked),
                Tab::New => new_tab(ui, state, t, colors, &mut asked),
                Tab::Designer => designer_tab(ui, state, t, colors, &mut asked),
            }
        },
    );
    if header.refresh {
        wb.read_game();
    }
    if let Some(text) = asked.copy {
        ctx.copy_text(text);
        wb.say(Level::Info, t.gm_copied.to_owned());
    }
    if let Some(command) = asked.run {
        wb.terminal_task(fill(t.gm_run_task, &[&subtitle]), command);
    }
    if let Some(command) = asked.edit {
        wb.terminal_task(fill(t.gm_edit_task, &[&subtitle]), command);
    }
    if let Some(ask) = asked.ask {
        wb.ask_game_designer(ask);
    }
    if asked.save {
        wb.save_mechanic();
        return;
    }
    if asked.create {
        wb.create_game();
        return;
    }
    if let Some(path) = asked.open
        && let Some(root) = wb.game_studio.root.clone()
    {
        wb.game_studio.open = false;
        wb.open_at(root.join(path), 0, 0);
        return;
    }
    if header.close {
        wb.game_studio.open = false;
        if let Some((_, cancel)) = wb.game_studio.job.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        wb.focus_editor = true;
    }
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
        ui.label(RichText::new(t.dg_no_project).color(colors.text_muted));
        return false;
    }
    if state.data.is_none() {
        ui.horizontal(|ui| {
            crate::spinner::spinner(ui);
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
        if ui
            .button(format!("{}  {}", crate::icons::ADD, t.gm_new))
            .clicked()
        {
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
            bytes(data.weight(AssetKind::Image)),
            colors.text,
            colors,
        );
        tile(
            ui,
            width,
            t.gm_sounds,
            bytes(data.weight(AssetKind::Audio)),
            colors.text,
            colors,
        );
        let colour = if unused > 0 {
            colors.warning
        } else {
            colors.success
        };
        tile(ui, width, t.gm_unused, bytes(unused), colour, colors);
    });
    if data.cut {
        ui.label(RichText::new(t.gm_cut).size(11.5).color(colors.warning));
    }
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        if let Some(run) = &data.run {
            let b = egui::Button::new(
                RichText::new(format!("{}  {}", crate::icons::PLAY, t.gm_run))
                    .color(colors.accent_text),
            )
            .fill(colors.accent);
            if ui.add(b).on_hover_text(run.as_str()).clicked() {
                asked.run = Some(run.clone());
            }
        }
        if let Some(edit) = &data.edit
            && ui
                .button(format!("{}  {}", crate::icons::EDIT, t.gm_edit))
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
                    let label = format!("{}  {}", crate::icons::CODE, s.display());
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
                            format!("{}  {}", crate::icons::STAR, s.path.display())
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
                                crate::icons::LIST_TREE
                            } else {
                                crate::icons::DOT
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
                                    &format!("{}  {s}", crate::icons::CODE),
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
                                                RichText::new(bytes(a.bytes))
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
        AssetKind::Image => crate::icons::PAINTCAN,
        AssetKind::Audio => crate::icons::RECORD,
        AssetKind::Model => crate::icons::LAYERS,
        AssetKind::Font => crate::icons::KEYWORD,
        AssetKind::Map => crate::icons::MAP,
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
            crate::icons::DEBUG_PAUSE
        } else {
            crate::icons::PLAY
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
    let dir = PathBuf::from(state.folder.trim()).join(game::slug(&state.name));
    ui.label(
        RichText::new(fill(t.gm_will_create, &[&dir.display()]))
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
        RichText::new(format!("{}  {}", crate::icons::ROCKET, t.gm_create))
            .color(colors.accent_text),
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
                egui::Button::new(format!(
                    "{}  {}",
                    crate::icons::SPARKLE,
                    t.gm_write_mechanic
                )),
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
                    egui::Button::new(format!("{}  {label}", crate::icons::LIGHTBULB)),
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
    if let Some(e) = &job.error {
        ui.label(RichText::new(e).color(colors.error));
        return;
    }
    if job.answer.is_empty() {
        ui.horizontal(|ui| {
            crate::spinner::spinner(ui);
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
                .button(format!(
                    "{}  {}",
                    crate::icons::SAVE,
                    fill(t.gm_save_as, &[&name])
                ))
                .clicked()
            {
                asked.save = true;
            }
            if ui
                .button(format!("{}  {}", crate::icons::COPY, t.gm_copy_code))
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
                    let blocks = crate::markdown::parse(&job.answer);
                    crate::markdown::inline(ui, &blocks, colors, t, &mut |_, _, _| {});
                });
        });
}

#[cfg(test)]
mod tests {
    use super::*;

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
    }
}
