//! Neovim in the window, the way Neovide draws it.
//!
//! Each window of Neovim is its own grid (`ext_multigrid`): it slides when
//! it scrolls, glides when the layout changes, and the floating windows of
//! the plugins come above with a shadow. The cursor is four corners pulled
//! by springs, the leading ones faster: it stretches into a trail, and can
//! leave particles or rings behind (`g:neovide_cursor_vfx_mode`). Every
//! `g:neovide_*` variable listed in [`Feel`] is followed, so a configuration
//! written for Neovide looks the same here.

use egui::{Color32, FontFamily, FontId, Pos2, Rect, Sense, Stroke, Ui, Vec2, pos2, vec2};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use vyron_nvim::{
    CursorShape, Grid, LayerKind, MouseButton, Neovim, Rgb, Screen, Style, Underline,
};

/// The font family of Neovim's screen.
pub const FAMILY: &str = "vyron-nvim";
/// Its bold face.
pub const FAMILY_BOLD: &str = "vyron-nvim-bold";
/// Its italic face.
pub const FAMILY_ITALIC: &str = "vyron-nvim-italic";

/// The faces found for the font of the screen: those missing are drawn by
/// thickening the regular one, or slanting it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Faces {
    /// A bold face was found.
    pub bold: bool,
    /// An italic face was found.
    pub italic: bool,
}

// ── Springs ─────────────────────────────────────────────────────────────

/// A critically damped spring, as Neovide animates: `position` is the
/// distance to the destination, brought to 0 in about `length` seconds.
#[derive(Debug, Clone, Copy, Default)]
struct Spring {
    velocity: f32,
}

impl Spring {
    /// Moves `position` for `dt` seconds; whether it still moves.
    fn update(&mut self, position: &mut f32, dt: f32, length: f32) -> bool {
        if length <= dt || *position == 0.0 {
            *position = 0.0;
            self.velocity = 0.0;
            return false;
        }
        let omega = 4.0 / length;
        let a = *position;
        let b = a * omega + self.velocity;
        let c = (-omega * dt).exp();
        *position = (a + b * dt) * c;
        self.velocity = c * (-a * omega - b * dt * omega + b);
        if position.abs() < 0.01 {
            *position = 0.0;
            self.velocity = 0.0;
            false
        } else {
            true
        }
    }
}

/// A point that follows its destination on two springs.
#[derive(Debug, Clone, Copy, Default)]
struct Glide {
    /// Where it is drawn, minus where it goes.
    offset: Vec2,
    x: Spring,
    y: Spring,
}

impl Glide {
    fn update(&mut self, dt: f32, length: f32) -> bool {
        let a = self.x.update(&mut self.offset.x, dt, length);
        let b = self.y.update(&mut self.offset.y, dt, length);
        a || b
    }
}

// ── What the configuration asks ─────────────────────────────────────────

/// The particles and rings the cursor leaves (`g:neovide_cursor_vfx_mode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Vfx {
    /// Nothing.
    #[default]
    None,
    /// Particles that spiral along the way.
    Railgun,
    /// Particles thrown backwards.
    Torpedo,
    /// Dust that drifts away.
    Pixiedust,
    /// A ring that opens where the cursor lands, thick.
    Sonicboom,
    /// A thin ring that opens where the cursor lands.
    Ripple,
    /// The cursor as an outline.
    Wireframe,
}

impl Vfx {
    fn parse(name: &str) -> Vfx {
        match name {
            "railgun" => Vfx::Railgun,
            "torpedo" => Vfx::Torpedo,
            "pixiedust" => Vfx::Pixiedust,
            "sonicboom" => Vfx::Sonicboom,
            "ripple" => Vfx::Ripple,
            "wireframe" => Vfx::Wireframe,
            _ => Vfx::None,
        }
    }

    fn particles(self) -> bool {
        matches!(self, Vfx::Railgun | Vfx::Torpedo | Vfx::Pixiedust)
    }
}

/// The `g:neovide_*` variables VYRON follows, with Neovide's defaults.
#[derive(Debug, Clone, PartialEq)]
pub struct Feel {
    scroll: f32,
    position: f32,
    cursor: f32,
    short: f32,
    trail: f32,
    animate_insert: bool,
    animate_cmdline: bool,
    smooth_blink: bool,
    unfocused_outline: f32,
    vfx: Vec<Vfx>,
    vfx_opacity: f32,
    lifetime: f32,
    density: f32,
    speed: f32,
    phase: f32,
    curl: f32,
    shadow: bool,
    z_height: f32,
    light_angle: f32,
    light_radius: f32,
    corner_radius: f32,
    hide_mouse: bool,
    underline_scale: f32,
    option_is_meta: bool,
    /// Rows a jump farther than the window slides (0: none).
    far_lines: f32,
    /// Frames a second while something moves.
    refresh: f32,
    /// Draws without stopping.
    no_idle: bool,
    /// The frame-time graph.
    profiler: bool,
}

impl Feel {
    /// What moves goes to its place at once, whatever Neovim's own settings:
    /// VYRON was asked for it.
    fn stop_moving(&mut self) {
        (self.scroll, self.position, self.far_lines) = (0.0, 0.0, 0.0);
        (self.cursor, self.short, self.trail) = (0.0, 0.0, 0.0);
        self.smooth_blink = false;
        self.vfx.clear();
    }

    fn read(nvim: &Neovim) -> Feel {
        let f = |name: &str, default: f32, max: f32| {
            nvim.var_f32(name)
                .filter(|v| v.is_finite())
                .map_or(default, |v| v.clamp(0.0, max))
        };
        let b = |name: &str, default: bool| nvim.var_bool(name).unwrap_or(default);
        let vfx = match nvim.var("neovide_cursor_vfx_mode") {
            Some(v) if v.is_str() => vec![Vfx::parse(v.as_str().unwrap_or_default())],
            Some(rmpv::Value::Array(list)) => list
                .iter()
                .filter_map(|v| v.as_str())
                .map(Vfx::parse)
                .collect(),
            _ => Vec::new(),
        };
        Feel {
            scroll: f("neovide_scroll_animation_length", 0.3, 3.0),
            position: f("neovide_position_animation_length", 0.15, 3.0),
            cursor: f("neovide_cursor_animation_length", 0.15, 3.0),
            short: f("neovide_cursor_short_animation_length", 0.04, 3.0),
            trail: f("neovide_cursor_trail_size", 1.0, 1.0),
            animate_insert: b("neovide_cursor_animate_in_insert_mode", true),
            animate_cmdline: b("neovide_cursor_animate_command_line", true),
            smooth_blink: b("neovide_cursor_smooth_blink", false),
            unfocused_outline: f("neovide_cursor_unfocused_outline_width", 0.125, 1.0),
            vfx: vfx.into_iter().filter(|v| *v != Vfx::None).collect(),
            vfx_opacity: f("neovide_cursor_vfx_opacity", 200.0, 255.0),
            lifetime: f("neovide_cursor_vfx_particle_lifetime", 0.5, 5.0),
            density: f("neovide_cursor_vfx_particle_density", 0.7, 20.0),
            speed: f("neovide_cursor_vfx_particle_speed", 10.0, 100.0),
            phase: f("neovide_cursor_vfx_particle_phase", 1.5, 20.0),
            curl: f("neovide_cursor_vfx_particle_curl", 1.0, 20.0),
            shadow: b("neovide_floating_shadow", true),
            z_height: f("neovide_floating_z_height", 10.0, 100.0),
            light_angle: f("neovide_light_angle_degrees", 45.0, 360.0),
            light_radius: f("neovide_light_radius", 5.0, 100.0),
            corner_radius: f("neovide_floating_corner_radius", 0.0, 1.0),
            hide_mouse: b("neovide_hide_mouse_when_typing", false),
            underline_scale: f("neovide_underline_stroke_scale", 1.0, 10.0),
            far_lines: f("neovide_scroll_animation_far_lines", 1.0, 1000.0),
            refresh: f("neovide_refresh_rate", 60.0, 1000.0).max(1.0),
            no_idle: b("neovide_no_idle", false),
            profiler: b("neovide_profiler", false),
            option_is_meta: matches!(
                nvim.var("neovide_input_macos_option_key_is_meta")
                    .and_then(|v| v.as_str()),
                Some("both" | "only_left" | "only_right")
            ) || nvim.var_bool("neovide_input_macos_alt_is_meta") == Some(true),
        }
    }
}

// ── The view ────────────────────────────────────────────────────────────

/// A window that slides after a scroll.
#[derive(Debug, Clone)]
struct Slide {
    /// Rows still to slide: the text is drawn this much lower (higher when
    /// negative) than where it is.
    offset: f32,
    spring: Spring,
    /// The grid before the last scroll, and the rows it moved.
    before: Grid,
    rows: i64,
    top: usize,
    bottom: usize,
}

/// A particle left by the cursor.
#[derive(Debug, Clone, Copy)]
struct Particle {
    pos: Vec2,
    velocity: Vec2,
    life: f32,
    lifetime: f32,
    mode: Vfx,
}

/// A ring left where the cursor lands.
#[derive(Debug, Clone, Copy)]
struct Ring {
    center: Vec2,
    life: f32,
    lifetime: f32,
    mode: Vfx,
}

/// The cursor: four corners, each on its springs.
#[derive(Debug, Clone, Default)]
struct Cursor {
    /// Where each corner goes, and where it is drawn (minus where it goes).
    corners: [(Vec2, Glide, f32); 4],
    /// The cell it goes to, in pixels from the screen's corner.
    to: Option<Rect>,
    /// Its centre at the last frame, for the particles.
    last_center: Option<Vec2>,
}

/// A running Neovim and what its view remembers between frames.
pub struct NvimView {
    /// The Neovim it draws and sends the keys to.
    pub nvim: Neovim,
    cursor: Cursor,
    slides: HashMap<u64, Slide>,
    /// Where each window goes, in cells, and how far it is drawn from there.
    places: HashMap<u64, (Vec2, Glide)>,
    particles: Vec<Particle>,
    rings: Vec<Ring>,
    seed: u64,
    /// When the cursor last moved, for blinking.
    moved_at: f64,
    /// The button held, and the grid it went down on.
    held: Option<(MouseButton, u64, (usize, usize))>,
    /// Wheel movement not yet sent, in rows.
    wheel: Vec2,
    /// When a key was last typed, to hide the mouse.
    typed_at: f64,
    /// The time of the last frame.
    last_frame: Option<f64>,
    /// Whether the view had the focus once.
    pub focused_once: bool,
    /// The full screen asked by `g:neovide_fullscreen`, as last applied.
    fullscreen: Option<bool>,
    /// The faces found for the font.
    pub faces: Faces,
    /// Draws without stopping (`idle = false` in Neovide's `config.toml`).
    pub no_idle: bool,
    /// The cell under the pointer, for `'mousemoveevent'`.
    hover: Option<(u64, usize, usize)>,
    /// The last frame times, in seconds, for `g:neovide_profiler`.
    frames: std::collections::VecDeque<f32>,
}

impl NvimView {
    /// The view of a Neovim just started.
    pub fn new(nvim: Neovim) -> NvimView {
        NvimView {
            nvim,
            cursor: Cursor::default(),
            slides: HashMap::new(),
            places: HashMap::new(),
            particles: Vec::new(),
            rings: Vec::new(),
            seed: 0x9e37_79b9_7f4a_7c15,
            moved_at: 0.0,
            held: None,
            wheel: Vec2::ZERO,
            typed_at: f64::NEG_INFINITY,
            last_frame: None,
            focused_once: false,
            fullscreen: None,
            faces: Faces::default(),
            no_idle: false,
            hover: None,
            frames: std::collections::VecDeque::new(),
        }
    }

    /// The font families and size asked by `guifont`, or else by Neovide's
    /// `config.toml`, or else `fallback`; times `g:neovide_scale_factor`.
    pub fn font(&self, neovide: &vyron_nvim::NeovideConfig, fallback: f32) -> (Vec<String>, f32) {
        let (mut families, size) = match self.nvim.screen().guifont() {
            Some((families, size)) => (families, size),
            None => (neovide.font.clone(), neovide.font_size),
        };
        // `guifontwide`: the double-width characters (Chinese, Japanese…).
        if let Some((wide, _)) = self
            .nvim
            .screen()
            .options
            .get("guifontwide")
            .and_then(|v| v.as_str())
            .and_then(vyron_nvim::parse_guifont)
        {
            families.extend(wide);
        }
        let scale = self
            .nvim
            .var_f32("neovide_scale_factor")
            .filter(|s| (0.2..=5.0).contains(s))
            .unwrap_or(1.0);
        (families, size.unwrap_or(fallback) * scale)
    }

    /// A number between 0 and 1.
    fn random(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        (self.seed >> 40) as f32 / (1u64 << 24) as f32
    }

    fn random_direction(&mut self) -> Vec2 {
        let a = self.random() * std::f32::consts::TAU;
        vec2(a.cos(), a.sin())
    }
}

/// The color of an `0xRRGGBB`.
fn rgb(c: Rgb) -> Color32 {
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

fn rotate(v: Vec2, angle: f32) -> Vec2 {
    let (s, c) = angle.sin_cos();
    vec2(v.x * c - v.y * s, v.x * s + v.y * c)
}

// ── Keys ────────────────────────────────────────────────────────────────

/// Neovim's name for a key, with its modifiers: `<C-w>`, `<S-Tab>`, `<Esc>`.
/// `None` for keys that come as text (letters without Control…). On macOS,
/// Option makes characters (é, ©…) unless `option_is_meta`.
pub fn key_notation(
    key: egui::Key,
    m: egui::Modifiers,
    mac: bool,
    option_is_meta: bool,
) -> Option<String> {
    use egui::Key;
    let named = match key {
        Key::Escape => Some("Esc"),
        Key::Enter => Some("CR"),
        Key::Tab => Some("Tab"),
        Key::Backspace => Some("BS"),
        Key::Delete => Some("Del"),
        Key::Insert => Some("Insert"),
        Key::Home => Some("Home"),
        Key::End => Some("End"),
        Key::PageUp => Some("PageUp"),
        Key::PageDown => Some("PageDown"),
        Key::ArrowUp => Some("Up"),
        Key::ArrowDown => Some("Down"),
        Key::ArrowLeft => Some("Left"),
        Key::ArrowRight => Some("Right"),
        _ => None,
    };
    let function = {
        let name = key.name();
        name.strip_prefix('F')
            .filter(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
            .map(|_| name.to_owned())
    };
    let alt = m.alt && (!mac || option_is_meta);
    let ctrl = m.ctrl;
    let cmd = mac && m.mac_cmd;
    let mut prefix = String::new();
    if ctrl {
        prefix.push_str("C-");
    }
    if alt {
        prefix.push_str("M-");
    }
    if cmd {
        prefix.push_str("D-");
    }
    if let Some(name) = named.map(String::from).or(function) {
        if m.shift {
            prefix.push_str("S-");
        }
        return Some(format!("<{prefix}{name}>"));
    }
    if prefix.is_empty() {
        return None;
    }
    let text = match key {
        Key::Space => "Space".to_owned(),
        Key::Minus => "-".into(),
        Key::Plus => "+".into(),
        Key::Equals => "=".into(),
        Key::Comma => ",".into(),
        Key::Period => ".".into(),
        Key::Slash => "/".into(),
        Key::Backslash => "Bslash".into(),
        Key::Semicolon => ";".into(),
        Key::Colon => ":".into(),
        Key::Quote => "'".into(),
        Key::Backtick => "`".into(),
        Key::OpenBracket => "[".into(),
        Key::CloseBracket => "]".into(),
        Key::OpenCurlyBracket => "{".into(),
        Key::CloseCurlyBracket => "}".into(),
        Key::Pipe => "Bar".into(),
        Key::Questionmark => "?".into(),
        Key::Exclamationmark => "!".into(),
        other => {
            let name = other.name();
            if name.len() == 1 {
                name.to_ascii_lowercase()
            } else {
                name.strip_prefix("Num")
                    .filter(|d| d.len() == 1)?
                    .to_owned()
            }
        }
    };
    let shift = if m.shift { "S-" } else { "" };
    Some(format!("<{prefix}{shift}{text}>"))
}

/// Text as keys: `<` is written `<lt>`.
pub fn escape(text: &str) -> String {
    text.replace('<', "<lt>")
}

/// What a text typed sends, after `key` if one came just before it: with Alt,
/// a letter comes twice, as a key then as a text. Nothing when the key said
/// it all; `<M-é>` when no key has this name.
fn text_notation(text: &str, alt: bool, key: bool) -> Option<String> {
    if !alt {
        return Some(escape(text));
    }
    let text = if text == " " { "Space" } else { text };
    (!key).then(|| format!("<M-{}>", escape(text).replace("<lt>", "lt")))
}

fn mouse_modifiers(m: egui::Modifiers) -> String {
    let mut s = String::new();
    if m.ctrl {
        s.push('C');
    }
    if m.shift {
        s.push('S');
    }
    if m.alt {
        s.push('A');
    }
    if m.mac_cmd {
        s.push('D');
    }
    s
}

// ── Fonts ───────────────────────────────────────────────────────────────

/// The font files installed on the computer, by the simplified name of the
/// file: `JetBrainsMonoNerdFont-Regular.ttf` → `jetbrainsmononerdfontregular`.
fn installed_fonts() -> &'static Vec<(String, PathBuf)> {
    static FONTS: OnceLock<Vec<(String, PathBuf)>> = OnceLock::new();
    FONTS.get_or_init(|| {
        let mut dirs: Vec<PathBuf> = Vec::new();
        let home = directories::BaseDirs::new().map(|b| b.home_dir().to_path_buf());
        if cfg!(windows) {
            if let Ok(w) = std::env::var("WINDIR") {
                dirs.push(PathBuf::from(w).join("Fonts"));
            }
            if let Ok(l) = std::env::var("LOCALAPPDATA") {
                dirs.push(
                    PathBuf::from(l)
                        .join("Microsoft")
                        .join("Windows")
                        .join("Fonts"),
                );
            }
        } else if cfg!(target_os = "macos") {
            if let Some(h) = &home {
                dirs.push(h.join("Library/Fonts"));
            }
            dirs.push("/Library/Fonts".into());
            dirs.push("/System/Library/Fonts".into());
        } else {
            if let Some(h) = &home {
                dirs.push(h.join(".local/share/fonts"));
                dirs.push(h.join(".fonts"));
            }
            dirs.push("/usr/share/fonts".into());
            dirs.push("/usr/local/share/fonts".into());
        }
        let mut found = Vec::new();
        let mut stack: Vec<(PathBuf, usize)> = dirs.into_iter().map(|d| (d, 0)).collect();
        while let Some((dir, depth)) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for e in entries.flatten() {
                let path = e.path();
                if path.is_dir() {
                    if depth < 5 {
                        stack.push((path, depth + 1));
                    }
                } else if let Some(ext) = path.extension().and_then(|x| x.to_str())
                    && matches!(ext.to_ascii_lowercase().as_str(), "ttf" | "otf")
                    && let Some(stem) = path.file_stem().and_then(|s| s.to_str())
                {
                    found.push((simplify(stem), path));
                }
            }
        }
        found
    })
}

fn simplify(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// A face of a font family.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Face {
    /// The upright face.
    Regular,
    /// The bold face.
    Bold,
    /// The italic face.
    Italic,
}

/// The file of a face of a font family, among `fonts`.
fn pick_font<'a>(family: &str, face: Face, fonts: &'a [(String, PathBuf)]) -> Option<&'a Path> {
    let family = simplify(family);
    if family.is_empty() {
        return None;
    }
    const OTHER: [&str; 10] = [
        "light",
        "thin",
        "medium",
        "semibold",
        "extrabold",
        "black",
        "heavy",
        "condensed",
        "extralight",
        "retina",
    ];
    fonts
        .iter()
        .filter_map(|(name, path)| {
            let rest = name.strip_prefix(&family)?;
            let rest = rest.strip_suffix("regular").unwrap_or(rest);
            let bold = rest.contains("bold");
            // DejaVu and others name their italic "Oblique".
            let italic = rest.contains("italic") || rest.contains("oblique");
            let wanted = match face {
                Face::Regular => !bold && !italic,
                Face::Bold => bold && !italic,
                Face::Italic => italic && !bold,
            };
            if !wanted
                || OTHER
                    .iter()
                    .any(|s| rest.contains(s) && !(*s == "retina" && face == Face::Regular))
            {
                return None;
            }
            // The plain family first, then its variants (Mono, Propo…).
            Some((rest.len(), path.as_path()))
        })
        .min_by_key(|(len, _)| *len)
        .map(|(_, p)| p)
}

/// A font of the user for the screen: the name of its family, and the
/// bytes of its faces.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserFont {
    /// The name of its family.
    pub name: String,
    /// The bytes of its upright face.
    pub regular: Vec<u8>,
    /// The bytes of its bold face, when it has one.
    pub bold: Option<Vec<u8>>,
    /// The bytes of its italic face, when it has one.
    pub italic: Option<Vec<u8>>,
}

/// The faces of each family found on the computer, in the order asked:
/// the first draws the text, the others the characters it lacks (as the
/// fallbacks of `guifont` and `guifontwide` do in Neovide).
pub fn load_fonts(families: &[String]) -> Vec<UserFont> {
    type Cache = Mutex<HashMap<(String, Face), Option<Vec<u8>>>>;
    static CACHE: OnceLock<Cache> = OnceLock::new();
    let cache = CACHE.get_or_init(Mutex::default);
    let read = |family: &str, face: Face| {
        let mut cache = cache.lock().unwrap_or_else(|e| e.into_inner());
        cache
            .entry((family.to_owned(), face))
            .or_insert_with(|| {
                let path = pick_font(family, face, installed_fonts())?;
                tracing::debug!("font {family} {face:?}: {}", path.display());
                std::fs::read(path).ok()
            })
            .clone()
    };
    let mut seen = Vec::new();
    families
        .iter()
        .filter(|f| {
            let key = simplify(f);
            !seen.contains(&key) && {
                seen.push(key);
                true
            }
        })
        .filter_map(|family| {
            Some(UserFont {
                name: family.clone(),
                regular: read(family, Face::Regular)?,
                bold: read(family, Face::Bold),
                italic: read(family, Face::Italic),
            })
        })
        .take(6)
        .collect()
}

// ── Drawing ─────────────────────────────────────────────────────────────

/// The id of Neovim's screen, which takes the keyboard.
pub fn screen_id() -> egui::Id {
    egui::Id::unique("vyron-nvim-screen")
}

/// Sizes of a cell, and the fonts.
struct Metrics {
    cell: Vec2,
    font_h: f32,
    regular: FontId,
    bold: FontId,
    italic: FontId,
    faces: Faces,
    underline: f32,
}

/// A style, with its colors worked out.
#[derive(Clone)]
struct Look {
    fg: Color32,
    bg: Color32,
    sp: Color32,
    style: Style,
}

/// Draws the rows of grids.
struct Rows<'a> {
    screen: &'a Screen,
    m: &'a Metrics,
    looks: HashMap<u64, Look>,
    default_bg: Color32,
}

impl Rows<'_> {
    fn look(&mut self, id: u64) -> Look {
        let screen = self.screen;
        self.looks
            .entry(id)
            .or_insert_with(|| {
                let style = screen.style(id);
                let (fg, bg, sp) = screen.colors(&style);
                Look {
                    fg: rgb(fg),
                    bg: rgb(bg),
                    sp: rgb(sp),
                    style,
                }
            })
            .clone()
    }

    /// Draws a row of a grid with its top left corner at `at`. `float`: the
    /// default background is drawn too, and `blend` shows what is below.
    fn row(&mut self, painter: &egui::Painter, grid: &Grid, row: usize, at: Pos2, float: bool) {
        let (cw, rh) = (self.m.cell.x, self.m.cell.y);
        let style_at = |col: usize| grid.cell(row, col).map_or(0, |c| c.style);
        // Backgrounds, in runs.
        let mut col = 0;
        while col < grid.width {
            let id = style_at(col);
            let look = self.look(id);
            let start = col;
            while col < grid.width && style_at(col) == id {
                col += 1;
            }
            if float || look.bg != self.default_bg {
                let alpha = if float {
                    (255.0 * (100.0 - f32::from(look.style.blend)) / 100.0) as u8
                } else {
                    255
                };
                let r = Rect::from_min_max(
                    at + vec2(start as f32 * cw, 0.0),
                    at + vec2(col as f32 * cw, rh),
                );
                let bg =
                    Color32::from_rgba_unmultiplied(look.bg.r(), look.bg.g(), look.bg.b(), alpha);
                painter.rect_filled(r.expand2(vec2(0.0, 0.5)), 0.0, bg);
            }
        }
        // Text, in runs of plain characters; others one by one, centred in their cells.
        let text_dy = (rh - self.m.font_h) / 2.0;
        let mut col = 0;
        while col < grid.width {
            let Some(cell) = grid.cell(row, col) else {
                break;
            };
            let id = cell.style;
            let look = self.look(id);
            let start = col;
            let mut text = String::new();
            while col < grid.width {
                let Some(c) = grid.cell(row, col) else {
                    break;
                };
                if c.style != id {
                    break;
                }
                let plain = c.text.len() == 1 && c.text.is_ascii();
                if !plain && !text.is_empty() {
                    break;
                }
                text.push_str(&c.text);
                col += 1;
                if !plain {
                    if grid.cell(row, col).is_some_and(|n| n.text.is_empty()) {
                        col += 1;
                    }
                    break;
                }
            }
            if col == start {
                col += 1;
                continue;
            }
            let span = (col - start) as f32 * cw;
            let x0 = at.x + start as f32 * cw;
            let style = &look.style;
            if !text.trim().is_empty() {
                let font = if style.italic {
                    self.m.italic.clone()
                } else if style.bold {
                    self.m.bold.clone()
                } else {
                    self.m.regular.clone()
                };
                let mut job = egui::text::LayoutJob::single_section(
                    text.clone(),
                    egui::TextFormat {
                        font_id: font,
                        color: look.fg,
                        italics: style.italic && !self.m.faces.italic,
                        ..Default::default()
                    },
                );
                job.wrap.max_rows = 1;
                let galley = painter.layout_job(job);
                let x = if text.is_ascii() {
                    x0
                } else {
                    x0 + ((span - galley.size().x) / 2.0).max(0.0)
                };
                let y = at.y + text_dy;
                let fake_bold = style.bold && (style.italic || !self.m.faces.bold);
                if fake_bold {
                    painter.galley(pos2(x + 0.6, y), galley.clone(), look.fg);
                }
                painter.galley(pos2(x, y), galley, look.fg);
            }
            let base = at.y + rh - 1.5;
            let x1 = x0 + span;
            let line = Stroke::new(self.m.underline, look.sp);
            match style.underline {
                Underline::None => {}
                Underline::Line => {
                    painter.line_segment([pos2(x0, base), pos2(x1, base)], line);
                }
                Underline::Double => {
                    painter.line_segment([pos2(x0, base), pos2(x1, base)], line);
                    painter.line_segment([pos2(x0, base - 2.0), pos2(x1, base - 2.0)], line);
                }
                Underline::Dotted | Underline::Dashed => {
                    let step = if style.underline == Underline::Dotted {
                        2.0
                    } else {
                        5.0
                    };
                    let mut x = x0;
                    while x < x1 {
                        painter.line_segment(
                            [pos2(x, base), pos2((x + step / 2.0).min(x1), base)],
                            line,
                        );
                        x += step;
                    }
                }
                Underline::Curl => {
                    let mut points = Vec::new();
                    let mut x = x0;
                    let mut up = true;
                    while x <= x1 {
                        points.push(pos2(x, if up { base - 1.5 } else { base + 0.5 }));
                        up = !up;
                        x += 2.0;
                    }
                    painter.add(egui::Shape::line(points, line));
                }
            }
            if style.strikethrough {
                let mid = at.y + rh / 2.0;
                painter.line_segment([pos2(x0, mid), pos2(x1, mid)], Stroke::new(1.0, look.fg));
            }
        }
    }

    /// Draws a grid, sliding if it scrolled.
    fn grid(
        &mut self,
        painter: &egui::Painter,
        grid: &Grid,
        origin: Pos2,
        slide: Option<&Slide>,
        float: bool,
    ) {
        let rh = self.m.cell.y;
        let row_at = |r: f32| origin + vec2(0.0, r * rh);
        let Some(slide) = slide.filter(|s| s.offset != 0.0 && s.bottom <= grid.height) else {
            for r in 0..grid.height {
                self.row(painter, grid, r, row_at(r as f32), float);
            }
            return;
        };
        let (top, bottom) = (slide.top, slide.bottom);
        for r in (0..top).chain(bottom..grid.height) {
            self.row(painter, grid, r, row_at(r as f32), float);
        }
        let region = Rect::from_min_max(
            row_at(top as f32),
            row_at(bottom as f32) + vec2(grid.width as f32 * self.m.cell.x, 0.0),
        );
        let clipped = painter.with_clip_rect(region.intersect(painter.clip_rect()));
        let o = slide.offset;
        let first = (top as f32 - o).floor() as i64 - 1;
        let last = (bottom as f32 - o).ceil() as i64 + 1;
        for k in first..last {
            let y = k as f32 + o;
            if y + 1.0 <= top as f32 || y >= bottom as f32 {
                continue;
            }
            let inside = |i: i64| i >= top as i64 && i < bottom as i64;
            if inside(k) {
                self.row(&clipped, grid, k as usize, row_at(y), float);
            } else {
                let j = k + slide.rows;
                if inside(j) && (j as usize) < slide.before.height {
                    self.row(&clipped, &slide.before, j as usize, row_at(y), float);
                }
            }
        }
    }
}

/// Draws Neovim, sends it the keyboard and the mouse.
pub fn show(ui: &mut Ui, view: &mut NvimView, size: f32) {
    let rect = ui.available_rect_before_wrap();
    let id = screen_id();
    let response = ui.interact(rect, id, Sense::click_and_drag());
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::MultilineTextInput, true, "Neovim"));
    if response.clicked() || response.drag_started() || !view.focused_once {
        response.request_focus();
        view.focused_once = true;
    }
    let focused = response.has_focus();
    if focused {
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                id,
                egui::EventFilter {
                    tab: true,
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    escape: true,
                },
            )
        });
    }
    let window_focused = ui.input(|i| i.viewport().focused).unwrap_or(true);
    view.nvim.set_focus(focused && window_focused);
    let mut feel = Feel::read(&view.nvim);
    if ui.style().animation_time == 0.0 {
        feel.stop_moving();
    }
    let regular = FontId::new(size, FontFamily::Name(FAMILY.into()));
    let (cell_w, font_h) = ui.fonts_mut(|f| (f.glyph_width(&regular, 'M'), f.row_height(&regular)));
    let row_h = (font_h + view.nvim.screen().linespace()).max(1.0);
    let m = Metrics {
        cell: vec2(cell_w.max(1.0), row_h),
        font_h,
        bold: FontId::new(size, FontFamily::Name(FAMILY_BOLD.into())),
        italic: FontId::new(size, FontFamily::Name(FAMILY_ITALIC.into())),
        regular,
        faces: view.faces,
        underline: feel.underline_scale.max(0.5),
    };
    let pad = |name: &str| view.nvim.var_f32(name).unwrap_or(0.0).clamp(0.0, 200.0);
    let (pt, pb, pl, pr) = (
        pad("neovide_padding_top"),
        pad("neovide_padding_bottom"),
        pad("neovide_padding_left"),
        pad("neovide_padding_right"),
    );
    let inner = Rect::from_min_max(rect.min + vec2(pl + 2.0, pt + 2.0), rect.max - vec2(pr, pb));
    let cols = ((inner.width() / m.cell.x).floor() as usize).max(10);
    let rows = ((inner.height() / m.cell.y).floor() as usize).max(3);
    let now = ui.input(|i| i.time);
    let dt = view
        .last_frame
        .map_or(0.0, |last| (now - last).clamp(0.0, 0.1) as f32);
    view.last_frame = Some(now);
    if focused {
        handle_input(ui, view, inner, m.cell, now, &feel);
    } else if let Some((button, grid, at)) = view.held.take() {
        // Released elsewhere: else the text would go on being selected.
        let target = on_grid(view.nvim.screen(), grid, at);
        view.nvim.mouse(button, "release", "", target);
    }
    view.nvim.resize(cols, rows);
    if let Some(full) = view.nvim.var_bool("neovide_fullscreen")
        && view.fullscreen != Some(full)
    {
        view.fullscreen = Some(full);
        ui.ctx()
            .send_viewport_cmd(egui::ViewportCommand::Fullscreen(full));
    }
    let moving = animate(view, &feel, dt, &m);
    let cursor_moving = paint(ui, view, rect, inner, &m, &feel, focused, now, dt);
    if moving || cursor_moving || feel.no_idle || view.no_idle {
        // At `g:neovide_refresh_rate` frames a second.
        let frame = 1.0 / feel.refresh;
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f32(frame * 0.98));
    }
    if dt > 0.0 {
        view.frames.push_back(dt);
        while view.frames.len() > 120 {
            view.frames.pop_front();
        }
    }
    if feel.profiler {
        profiler(ui, view, inner);
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(250));
    }
    if feel.hide_mouse && now - view.typed_at < 1.5 && response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::None);
    } else if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
    }
}

/// `g:neovide_profiler`: frames a second and the time of the last frames.
fn profiler(ui: &Ui, view: &NvimView, inner: Rect) {
    let painter = ui.painter_at(inner);
    let box_rect = Rect::from_min_size(inner.min + vec2(6.0, 6.0), vec2(180.0, 64.0));
    painter.rect_filled(box_rect, 4.0, Color32::from_black_alpha(190));
    let average = if view.frames.is_empty() {
        0.0
    } else {
        view.frames.iter().sum::<f32>() / view.frames.len() as f32
    };
    let fps = if average > 0.0 { 1.0 / average } else { 0.0 };
    painter.text(
        box_rect.min + vec2(6.0, 4.0),
        egui::Align2::LEFT_TOP,
        format!("{fps:.0} FPS · {:.1} ms", average * 1000.0),
        FontId::monospace(11.0),
        Color32::WHITE,
    );
    let graph = Rect::from_min_max(
        box_rect.min + vec2(6.0, 22.0),
        box_rect.max - vec2(6.0, 6.0),
    );
    let worst = view.frames.iter().copied().fold(1.0 / 60.0, f32::max);
    let n = view.frames.len().max(1) as f32;
    let points: Vec<Pos2> = view
        .frames
        .iter()
        .enumerate()
        .map(|(i, dt)| {
            pos2(
                graph.left() + graph.width() * i as f32 / n,
                graph.bottom() - graph.height() * (dt / worst).min(1.0),
            )
        })
        .collect();
    painter.line(points, Stroke::new(1.0, Color32::from_rgb(120, 220, 140)));
}

/// Moves the windows and the slides; whether something still moves.
fn animate(view: &mut NvimView, feel: &Feel, dt: f32, m: &Metrics) -> bool {
    let mut moving = false;
    for scroll in view.nvim.take_scrolls() {
        if feel.scroll <= 0.0 {
            continue;
        }
        let span = scroll.bottom.saturating_sub(scroll.top) as f32;
        let slide = view.slides.entry(scroll.grid).or_insert_with(|| Slide {
            offset: 0.0,
            spring: Spring::default(),
            before: Grid::default(),
            rows: 0,
            top: 0,
            bottom: 0,
        });
        // Another part of the window, or another size: start again.
        if (slide.top, slide.bottom) != (scroll.top, scroll.bottom) {
            slide.offset = 0.0;
        }
        // A jump of a window or more slides only `far_lines` rows.
        let rows = scroll.rows as f32;
        let rows = if rows.abs() >= span {
            rows.signum() * feel.far_lines.min(span)
        } else {
            rows
        };
        if rows == 0.0 {
            continue;
        }
        slide.offset = (slide.offset + rows).clamp(-span, span);
        slide.before = scroll.before;
        slide.rows = scroll.rows;
        slide.top = scroll.top;
        slide.bottom = scroll.bottom;
    }
    let screen = view.nvim.screen();
    view.slides
        .retain(|grid, _| screen.grids.contains_key(grid));
    for slide in view.slides.values_mut() {
        moving |= slide.spring.update(&mut slide.offset, dt, feel.scroll);
    }
    // Windows glide to their new place when the layout changes.
    let layers = screen.layers();
    view.places
        .retain(|grid, _| layers.iter().any(|l| l.grid == *grid));
    for layer in &layers {
        if layer.kind != LayerKind::Window {
            continue;
        }
        let target = vec2(layer.col, layer.row);
        let (place, glide) = view
            .places
            .entry(layer.grid)
            .or_insert((target, Glide::default()));
        if *place != target {
            if feel.position > 0.0 {
                glide.offset += *place - target;
            }
            *place = target;
        }
        moving |= glide.update(dt, feel.position);
    }
    let _ = m;
    moving
}

/// Where a grid is drawn, in pixels, while it glides.
fn grid_origin(view: &NvimView, inner: Rect, m: &Metrics, grid: u64, row: f32, col: f32) -> Pos2 {
    let glide = view.places.get(&grid).map_or(Vec2::ZERO, |(_, g)| g.offset);
    inner.min + vec2((col + glide.x) * m.cell.x, (row + glide.y) * m.cell.y)
}

#[allow(clippy::too_many_arguments)]
fn paint(
    ui: &mut Ui,
    view: &mut NvimView,
    rect: Rect,
    inner: Rect,
    m: &Metrics,
    feel: &Feel,
    focused: bool,
    now: f64,
    dt: f32,
) -> bool {
    let painter = ui.painter_at(rect);
    let screen = view.nvim.screen();
    let default_bg = rgb(screen.background);
    painter.rect_filled(rect, 0.0, default_bg);
    let mut rows = Rows {
        screen,
        m,
        looks: HashMap::new(),
        default_bg,
    };
    for layer in screen.layers() {
        let Some(grid) = screen.grids.get(&layer.grid) else {
            continue;
        };
        let origin = grid_origin(view, inner, m, layer.grid, layer.row, layer.col);
        let size = vec2(grid.width as f32 * m.cell.x, grid.height as f32 * m.cell.y);
        let area = Rect::from_min_size(origin, size);
        let float = layer.kind == LayerKind::Float;
        if float && feel.shadow {
            let angle = feel.light_angle.to_radians();
            let lift = feel.z_height * 0.6;
            let shadow = egui::epaint::Shadow {
                offset: [
                    (angle.cos() * lift).round().clamp(-60.0, 60.0) as i8,
                    (angle.sin() * lift).round().clamp(-60.0, 60.0) as i8,
                ],
                blur: (feel.light_radius * 3.0 + feel.z_height).clamp(0.0, 120.0) as u8,
                spread: 0,
                color: Color32::from_black_alpha(110),
            };
            let radius = (feel.corner_radius * m.cell.y).clamp(0.0, 40.0) as u8;
            painter.add(shadow.as_shape(area, radius));
        } else if !float {
            painter.rect_filled(area, 0.0, default_bg);
        }
        let slide = view.slides.get(&layer.grid);
        let clip = painter.with_clip_rect(area.intersect(rect));
        rows.grid(&clip, grid, origin, slide, float);
    }
    drop(rows);
    paint_cursor(ui, view, &painter, inner, m, feel, focused, now, dt)
}

/// The rectangle of the cursor's shape, in pixels from the screen's corner.
fn cursor_rect(screen: &Screen, at: Vec2, m: &Metrics) -> Rect {
    let mode = screen.current_mode();
    let wide = screen
        .grids
        .get(&screen.cursor_grid)
        .and_then(|g| g.cell(screen.cursor.0, screen.cursor.1 + 1))
        .is_some_and(|c| c.text.is_empty());
    let width = if wide { m.cell.x * 2.0 } else { m.cell.x };
    let pct = (mode.percentage.max(1) as f32 / 100.0).min(1.0);
    let at = at.to_pos2();
    match mode.shape {
        CursorShape::Block => Rect::from_min_size(at, vec2(width, m.cell.y)),
        CursorShape::Vertical => Rect::from_min_size(at, vec2((m.cell.x * pct).max(1.5), m.cell.y)),
        CursorShape::Horizontal => {
            let h = (m.cell.y * pct).max(1.5);
            Rect::from_min_size(at + vec2(0.0, m.cell.y - h), vec2(width, h))
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_cursor(
    ui: &mut Ui,
    view: &mut NvimView,
    painter: &egui::Painter,
    inner: Rect,
    m: &Metrics,
    feel: &Feel,
    focused: bool,
    now: f64,
    dt: f32,
) -> bool {
    let screen = view.nvim.screen();
    if screen.height() == 0 {
        return false;
    }
    // Where the cursor goes, riding with its window when it glides or slides.
    let (row, col) = screen.cursor_on_screen();
    let mut at = vec2(col * m.cell.x, row * m.cell.y);
    if let Some((_, glide)) = view.places.get(&screen.cursor_grid) {
        at += glide.offset * m.cell;
    }
    if let Some(slide) = view.slides.get(&screen.cursor_grid)
        && (slide.top..slide.bottom).contains(&screen.cursor.0)
    {
        at.y += slide.offset * m.cell.y;
    }
    let shape = cursor_rect(screen, at, m);
    let mode = screen.current_mode();
    let busy = screen.busy;
    let length = if (!feel.animate_insert
        && (mode.name.starts_with("insert") || mode.name.starts_with("replace")))
        || (!feel.animate_cmdline && mode.name.starts_with("cmdline"))
    {
        0.0
    } else {
        feel.cursor
    };
    let corners_to = [
        shape.left_top(),
        shape.right_top(),
        shape.right_bottom(),
        shape.left_bottom(),
    ]
    .map(|p| p.to_vec2());
    let cursor = &mut view.cursor;
    if cursor.to != Some(shape) {
        let first = cursor.to.is_none();
        let jump = cursor.to.map_or(Vec2::ZERO, |old| shape.min - old.min);
        let short = jump.y.abs() < 0.5 && jump.x.abs() <= m.cell.x * 2.0 + 0.5;
        // The corners that lead get there first: the cursor stretches.
        let mut ranks: Vec<(usize, f32)> = (0..4)
            .map(|i| {
                let (to, glide, _) = &cursor.corners[i];
                let now_at = *to + glide.offset;
                let travel = (corners_to[i] - now_at).normalized();
                let corner = (corners_to[i] - shape.center().to_vec2()).normalized();
                (i, travel.dot(corner))
            })
            .collect();
        ranks.sort_by(|a, b| a.1.total_cmp(&b.1));
        let leading = length * (1.0 - feel.trail).clamp(0.0, 1.0);
        for (rank, (i, _)) in ranks.into_iter().enumerate() {
            let (to, glide, corner_length) = &mut cursor.corners[i];
            if first {
                glide.offset = Vec2::ZERO;
            } else {
                glide.offset += *to - corners_to[i];
            }
            *to = corners_to[i];
            *corner_length = if short {
                length.min(feel.short)
            } else {
                match rank {
                    0 => length,
                    1 => (length + leading) / 2.0,
                    _ => leading,
                }
            };
        }
        if !first && !short {
            for mode in &feel.vfx {
                if matches!(mode, Vfx::Sonicboom | Vfx::Ripple) {
                    view.rings.push(Ring {
                        center: shape.center().to_vec2(),
                        life: feel.lifetime.max(0.05),
                        lifetime: feel.lifetime.max(0.05),
                        mode: *mode,
                    });
                }
            }
        }
        let cursor = &mut view.cursor;
        cursor.to = Some(shape);
        view.moved_at = now;
    }
    let mut moving = false;
    for (_, glide, length) in &mut view.cursor.corners {
        moving |= glide.update(dt, *length);
    }
    let points: Vec<Pos2> = view
        .cursor
        .corners
        .iter()
        .map(|(to, glide, _)| inner.min + *to + glide.offset)
        .collect();
    let center = points.iter().fold(Vec2::ZERO, |a, p| a + p.to_vec2()) / 4.0 - inner.min.to_vec2();
    moving |= particles(view, feel, center, dt, m);
    let screen = view.nvim.screen();
    // Particles and rings, below the cursor.
    let cell = screen.cursor_cell().cloned().unwrap_or_default();
    let look = {
        let style = screen.style(cell.style);
        let (fg, bg, _) = screen.colors(&style);
        (rgb(fg), rgb(bg))
    };
    let (fill, text_color) = if mode.style == 0 {
        look
    } else {
        let style = screen.style(mode.style);
        let (fg, bg, _) = screen.colors(&style);
        (rgb(bg), rgb(fg))
    };
    let alpha = feel.vfx_opacity / 255.0;
    for p in &view.particles {
        let t = (p.life / p.lifetime).clamp(0.0, 1.0);
        let color = fill.gamma_multiply(alpha * t);
        let at = inner.min + p.pos;
        if p.mode == Vfx::Pixiedust {
            painter.rect_filled(Rect::from_center_size(at, Vec2::splat(1.8)), 0.0, color);
        } else {
            painter.circle_filled(at, (m.cell.y * 0.12 * t).max(0.6), color);
        }
    }
    for ring in &view.rings {
        let t = 1.0 - (ring.life / ring.lifetime).clamp(0.0, 1.0);
        let color = fill.gamma_multiply(alpha * (1.0 - t));
        let at = inner.min + ring.center;
        if ring.mode == Vfx::Ripple {
            painter.circle_stroke(at, t * m.cell.y * 2.5, Stroke::new(1.5, color));
        } else {
            let width = (m.cell.x * 0.5 * (1.0 - t)).max(0.5);
            painter.circle_stroke(at, t * m.cell.y * 3.0, Stroke::new(width, color));
        }
    }
    if busy {
        return moving;
    }
    // Blinking, as `guicursor` says.
    let mut opacity = 1.0;
    let (wait, on, off) = mode.blink;
    if focused && wait > 0 && on > 0 && off > 0 && !moving {
        let t = ((now - view.moved_at) * 1000.0) as u64;
        if t >= wait {
            let phase = (t - wait) % (on + off);
            if feel.smooth_blink {
                let x = phase as f32 / (on + off) as f32;
                opacity = 0.5 + 0.5 * (x * std::f32::consts::TAU).cos();
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(16));
            } else {
                let next = if phase < on {
                    on - phase
                } else {
                    on + off - phase
                };
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(next.max(16)));
                if phase >= on {
                    return moving;
                }
            }
        } else {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(wait - t));
        }
    }
    let fill = fill.gamma_multiply(opacity);
    if !focused {
        let width = (feel.unfocused_outline * m.cell.x).max(1.0);
        painter.add(egui::Shape::closed_line(points, Stroke::new(width, fill)));
        return moving;
    }
    if feel.vfx.contains(&Vfx::Wireframe) {
        painter.add(egui::Shape::closed_line(points, Stroke::new(1.2, fill)));
    } else {
        painter.add(egui::Shape::convex_polygon(points, fill, Stroke::NONE));
    }
    // The character under a block, once the cursor has landed.
    if !moving && mode.shape == CursorShape::Block && !cell.text.trim().is_empty() {
        let text_dy = (m.cell.y - m.font_h) / 2.0;
        let at = inner.min + shape.min.to_vec2() + vec2(0.0, text_dy);
        let galley = painter.layout_no_wrap(cell.text.clone(), m.regular.clone(), text_color);
        let x = if cell.text.is_ascii() {
            at.x
        } else {
            at.x + ((shape.width() - galley.size().x) / 2.0).max(0.0)
        };
        painter.galley(pos2(x, at.y), galley, text_color.gamma_multiply(opacity));
    }
    // Where the input method writes (`g:neovide_input_ime`).
    if focused && view.nvim.ime_allowed() {
        let caret = Rect::from_min_size(inner.min + shape.min.to_vec2(), vec2(2.0, m.cell.y));
        ui.output_mut(|o| {
            o.ime = Some(egui::output::IMEOutput {
                purpose: Default::default(),
                rect: inner,
                cursor_rect: caret,
                should_interrupt_composition: false,
            })
        });
    }
    moving
}

/// Leaves particles along the way of the cursor, and moves them.
fn particles(view: &mut NvimView, feel: &Feel, center: Vec2, dt: f32, m: &Metrics) -> bool {
    let from = view.cursor.last_center.replace(center);
    let modes: Vec<Vfx> = feel.vfx.iter().copied().filter(|v| v.particles()).collect();
    if let Some(from) = from
        && !modes.is_empty()
    {
        let travel = center - from;
        let distance = travel.length();
        if distance > 0.5 {
            let count = ((distance * feel.density * 0.5).round() as usize).min(120);
            let dir = travel / distance;
            for mode in modes {
                for i in 0..count {
                    let t = (i as f32 + view.random()) / count as f32;
                    let mut pos = from + travel * t;
                    let velocity = match mode {
                        Vfx::Pixiedust => {
                            pos += vec2(
                                (view.random() - 0.5) * m.cell.x,
                                (view.random() - 0.5) * m.cell.y,
                            );
                            view.random_direction() * feel.speed * 3.0 * view.random()
                                + vec2(0.0, -feel.speed)
                        }
                        Vfx::Torpedo => {
                            -dir * feel.speed * 6.0 * view.random()
                                + view.random_direction() * feel.speed * 2.0
                        }
                        _ => {
                            let angle = (distance * t / m.cell.x) * feel.phase;
                            rotate(vec2(-dir.y, dir.x), angle) * feel.speed * 4.0
                        }
                    };
                    let lifetime = feel.lifetime.max(0.05) * (0.6 + 0.4 * view.random());
                    view.particles.push(Particle {
                        pos,
                        velocity,
                        life: lifetime,
                        lifetime,
                        mode,
                    });
                }
            }
        }
    }
    if view.particles.len() > 2000 {
        let extra = view.particles.len() - 2000;
        view.particles.drain(..extra);
    }
    for p in &mut view.particles {
        p.life -= dt;
        if p.mode == Vfx::Railgun {
            p.velocity = rotate(p.velocity, dt * feel.curl * std::f32::consts::TAU / 4.0);
        }
        p.pos += p.velocity * dt;
    }
    view.particles.retain(|p| p.life > 0.0);
    for r in &mut view.rings {
        r.life -= dt;
    }
    view.rings.retain(|r| r.life > 0.0);
    !view.particles.is_empty() || !view.rings.is_empty()
}

// ── Input ───────────────────────────────────────────────────────────────

/// The cell of the screen under a point.
fn cell_at(inner: Rect, cell: Vec2, pos: Pos2, screen: &Screen) -> (usize, usize) {
    let col = ((pos.x - inner.left()) / cell.x).floor().max(0.0) as usize;
    let row = ((pos.y - inner.top()) / cell.y).floor().max(0.0) as usize;
    (
        row.min(screen.height().saturating_sub(1)),
        col.min(screen.width().saturating_sub(1)),
    )
}

/// A cell of the screen, on a grid: for drags that leave it.
fn on_grid(screen: &Screen, grid: u64, (row, col): (usize, usize)) -> (u64, usize, usize) {
    let (r, c) = screen.origin(grid).unwrap_or_default();
    let size = screen
        .grids
        .get(&grid)
        .map_or((1, 1), |g| (g.height, g.width));
    let rel = |v: usize, o: f32, max: usize| {
        ((v as f32 - o).round().max(0.0) as usize).min(max.saturating_sub(1))
    };
    (grid, rel(row, r, size.0), rel(col, c, size.1))
}

fn handle_input(ui: &mut Ui, view: &mut NvimView, inner: Rect, cell: Vec2, now: f64, feel: &Feel) {
    let mac = ui.ctx().os() == egui::os::OperatingSystem::Mac;
    let events = ui.input(|i| i.events.clone());
    let modifiers = ui.input(|i| i.modifiers);
    let meta = mac && feel.option_is_meta;
    let mut keys = String::new();
    // Alt makes keys of the letters; Option of a Mac makes characters, unless
    // it is asked to be Meta.
    let mut meta_key = false;
    // A window over the screen keeps the mouse for itself.
    let uncovered = |ui: &Ui, pos: Pos2| {
        let top = ui.ctx().layer_id_at(pos);
        top.is_none_or(|layer| layer == ui.layer_id())
    };
    for event in events {
        match event {
            egui::Event::Text(text) => {
                let said = std::mem::take(&mut meta_key);
                let alt = said || (modifiers.alt && !mac);
                let said = said || (modifiers.alt && meta);
                keys.push_str(&text_notation(&text, alt || said, said).unwrap_or_default());
            }
            egui::Event::Ime(egui::ImeEvent::Commit(text)) if view.nvim.ime_allowed() => {
                keys.push_str(&escape(&text))
            }
            egui::Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } => {
                let sent = key_notation(key, modifiers, mac, feel.option_is_meta);
                meta_key = sent.is_some() && modifiers.alt;
                keys.push_str(&sent.unwrap_or_default());
            }
            // egui turns these shortcuts into clipboard events: Neovim gets the keys,
            // as in Neovide (`<C-v>` is the visual block).
            egui::Event::Copy => keys.push_str(if mac { "<D-c>" } else { "<C-c>" }),
            egui::Event::Cut => keys.push_str(if mac { "<D-x>" } else { "<C-x>" }),
            egui::Event::Paste(text) => {
                if !mac && modifiers.ctrl {
                    keys.push_str("<C-v>");
                } else {
                    if !keys.is_empty() {
                        view.nvim.input(&std::mem::take(&mut keys));
                    }
                    view.nvim.paste(&text);
                }
            }
            egui::Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers,
                ..
            } => {
                let button = match button {
                    egui::PointerButton::Primary => MouseButton::Left,
                    egui::PointerButton::Secondary => MouseButton::Right,
                    egui::PointerButton::Middle => MouseButton::Middle,
                    _ => continue,
                };
                let screen = view.nvim.screen();
                let at = cell_at(inner, cell, pos, screen);
                if pressed && inner.expand(4.0).contains(pos) && uncovered(ui, pos) {
                    let target = screen.grid_at(at.0, at.1);
                    view.held = Some((button, target.0, at));
                    view.nvim
                        .mouse(button, "press", &mouse_modifiers(modifiers), target);
                } else if !pressed
                    && let Some((held, grid, _)) = view.held
                    && held == button
                {
                    view.held = None;
                    let target = on_grid(screen, grid, at);
                    view.nvim
                        .mouse(button, "release", &mouse_modifiers(modifiers), target);
                }
            }
            egui::Event::PointerMoved(pos) => {
                let wants_moves = view
                    .nvim
                    .screen()
                    .options
                    .get("mousemoveevent")
                    .and_then(|v| v.as_bool())
                    == Some(true);
                if view.held.is_none() && wants_moves && inner.contains(pos) && uncovered(ui, pos) {
                    // `'mousemoveevent'`: hover popups of plugins.
                    let screen = view.nvim.screen();
                    let at = cell_at(inner, cell, pos, screen);
                    let target = screen.grid_at(at.0, at.1);
                    if view.hover != Some(target) {
                        view.hover = Some(target);
                        view.nvim
                            .mouse(MouseButton::Move, "", &mouse_modifiers(modifiers), target);
                    }
                }
                if let Some((button, grid, last)) = view.held {
                    let screen = view.nvim.screen();
                    let at = cell_at(inner, cell, pos, screen);
                    if at != last {
                        view.held = Some((button, grid, at));
                        let target = on_grid(screen, grid, at);
                        view.nvim
                            .mouse(button, "drag", &mouse_modifiers(modifiers), target);
                    }
                }
            }
            egui::Event::MouseWheel {
                unit,
                delta,
                modifiers,
                ..
            } => {
                let Some(pos) = ui.input(|i| i.pointer.hover_pos()) else {
                    continue;
                };
                if !inner.contains(pos) || !uncovered(ui, pos) {
                    continue;
                }
                let rows = match unit {
                    egui::MouseWheelUnit::Point => delta / cell,
                    egui::MouseWheelUnit::Line => delta,
                    egui::MouseWheelUnit::Page => delta * 10.0,
                };
                view.wheel += rows;
                let screen = view.nvim.screen();
                let at = cell_at(inner, cell, pos, screen);
                let target = screen.grid_at(at.0, at.1);
                let m = mouse_modifiers(modifiers);
                let wheel = MouseButton::Wheel;
                while view.wheel.y >= 1.0 {
                    view.wheel.y -= 1.0;
                    view.nvim.mouse(wheel, "up", &m, target);
                }
                while view.wheel.y <= -1.0 {
                    view.wheel.y += 1.0;
                    view.nvim.mouse(wheel, "down", &m, target);
                }
                while view.wheel.x >= 1.0 {
                    view.wheel.x -= 1.0;
                    view.nvim.mouse(wheel, "left", &m, target);
                }
                while view.wheel.x <= -1.0 {
                    view.wheel.x += 1.0;
                    view.nvim.mouse(wheel, "right", &m, target);
                }
            }
            _ => {}
        }
    }
    if !keys.is_empty() {
        view.typed_at = now;
        view.nvim.input(&keys);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Key, Modifiers};

    #[test]
    fn keys_get_neovim_names() {
        let none = Modifiers::NONE;
        let ctrl = Modifiers::CTRL;
        let k = |key, m| key_notation(key, m, false, false);
        assert_eq!(k(Key::Escape, none).as_deref(), Some("<Esc>"));
        assert_eq!(k(Key::A, none), None, "comes as text");
        assert_eq!(k(Key::W, ctrl).as_deref(), Some("<C-w>"));
        assert_eq!(k(Key::Tab, Modifiers::SHIFT).as_deref(), Some("<S-Tab>"));
        assert_eq!(k(Key::F5, none).as_deref(), Some("<F5>"));
        assert_eq!(k(Key::Space, ctrl).as_deref(), Some("<C-Space>"));
        assert_eq!(k(Key::Backslash, ctrl).as_deref(), Some("<C-Bslash>"));
        assert_eq!(k(Key::Num6, ctrl).as_deref(), Some("<C-6>"));
        assert_eq!(k(Key::X, Modifiers::ALT).as_deref(), Some("<M-x>"));
        assert_eq!(
            key_notation(Key::X, Modifiers::ALT, true, false),
            None,
            "Option makes text on macOS"
        );
        assert_eq!(
            key_notation(Key::X, Modifiers::ALT, true, true).as_deref(),
            Some("<M-x>"),
            "unless it is Meta, as Neovide allows"
        );
        let cmd = Modifiers {
            mac_cmd: true,
            command: true,
            ..Default::default()
        };
        assert_eq!(
            key_notation(Key::S, cmd, true, false).as_deref(),
            Some("<D-s>")
        );
        assert_eq!(
            k(Key::ArrowLeft, Modifiers::CTRL | Modifiers::SHIFT).as_deref(),
            Some("<C-S-Left>")
        );
        assert_eq!(escape("a<b"), "a<lt>b");
    }

    #[test]
    fn a_letter_with_alt_is_sent_once() {
        assert_eq!(text_notation("a<b", false, true).as_deref(), Some("a<lt>b"));
        assert_eq!(text_notation("x", true, true), None);
        assert_eq!(text_notation("é", true, false).as_deref(), Some("<M-é>"));
        assert_eq!(text_notation("<", true, false).as_deref(), Some("<M-lt>"));
        assert_eq!(
            text_notation(" ", true, false).as_deref(),
            Some("<M-Space>")
        );
    }

    /// With a real Neovim, when one is installed: what the window of the
    /// system sends for a key, down to the text.
    #[test]
    fn alt_and_a_letter_run_the_shortcut_alone() {
        let Some(program) = vyron_nvim::find_program("", &Default::default()) else {
            eprintln!("no nvim: skipped");
            return;
        };
        let dir = std::env::temp_dir().join(format!("vyron-nvim-view-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let init = dir.join("init.lua");
        let maps = "vim.o.swapfile = false\n\
             for _, key in ipairs({ 'x', 'é', 'Space', 'lt' }) do\n\
             vim.keymap.set('n', '<M-' .. key .. '>', 'A' .. key .. ';<Esc>0')\n\
             end\n";
        std::fs::write(&init, maps).unwrap();
        let folders = ["XDG_DATA_HOME", "XDG_STATE_HOME", "XDG_CACHE_HOME"];
        let nvim = Neovim::start(
            vyron_nvim::Config {
                program,
                args: vec![
                    "-u".into(),
                    init.display().to_string(),
                    "-i".into(),
                    "NONE".into(),
                ],
                cwd: Some(dir.clone()),
                size: (40, 12),
                env: folders
                    .iter()
                    .map(|k| (k.to_string(), dir.join(k).display().to_string()))
                    .collect(),
                ..Default::default()
            },
            || {},
        )
        .expect("nvim starts");
        let mut view = NvimView::new(nvim);
        let ctx = egui::Context::default();
        ctx.set_os(egui::os::OperatingSystem::Nix);
        let mut fonts = egui::FontDefinitions::default();
        let plain = fonts.families[&FontFamily::Monospace].clone();
        for family in [FAMILY, FAMILY_BOLD, FAMILY_ITALIC] {
            let name = FontFamily::Name(family.into());
            fonts.families.insert(name, plain.clone());
        }
        ctx.set_fonts(fonts);
        let mut time = 0.0;
        let mut frame = |view: &mut NvimView, modifiers: Modifiers, events: Vec<egui::Event>| {
            time += 0.02;
            view.nvim.poll();
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 300.0))),
                time: Some(time),
                events: std::iter::once(egui::Event::ModifiersChanged(modifiers))
                    .chain(events)
                    .collect(),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| show(ui, view, 14.0));
            out.textures_delta.clear();
            std::thread::sleep(std::time::Duration::from_millis(10));
        };
        let until = |view: &mut NvimView,
                     frame: &mut dyn FnMut(&mut NvimView, Modifiers, Vec<egui::Event>),
                     text: &str| {
            let from = std::time::Instant::now();
            while view.nvim.screen().row_text(0) != text {
                let shown = view.nvim.screen().text();
                assert!(from.elapsed().as_secs() < 20, "not {text:?}:\n{shown}");
                frame(view, Modifiers::NONE, Vec::new());
            }
        };
        let key = |key, modifiers| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        let text = |text: &str| egui::Event::Text(text.to_owned());
        for _ in 0..3 {
            frame(&mut view, Modifiers::NONE, Vec::new());
        }
        let none = Modifiers::NONE;
        frame(&mut view, none, vec![text("iab<c")]);
        frame(&mut view, none, vec![key(Key::Escape, none), text("0")]);
        until(&mut view, &mut frame, "ab<c");
        let alt = Modifiers::ALT;
        // The key, then its text: the letter alone would delete the `a`.
        frame(&mut view, alt, vec![key(Key::X, alt), text("x")]);
        until(&mut view, &mut frame, "ab<cx;");
        // Letters without a key of their own.
        frame(&mut view, alt, vec![text("é")]);
        until(&mut view, &mut frame, "ab<cx;é;");
        frame(&mut view, alt, vec![key(Key::Space, alt), text(" ")]);
        until(&mut view, &mut frame, "ab<cx;é;Space;");
        // Without Alt again, a letter is itself.
        frame(&mut view, none, vec![key(Key::X, none), text("x")]);
        until(&mut view, &mut frame, "b<cx;é;Space;");
        drop(view);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn fonts_are_found_by_family_and_face() {
        let fonts: Vec<(String, PathBuf)> = [
            "JetBrainsMonoNerdFont-Bold",
            "JetBrainsMonoNerdFontMono-Regular",
            "JetBrainsMonoNerdFont-Regular",
            "JetBrainsMonoNerdFont-Italic",
            "JetBrainsMonoNerdFont-BoldItalic",
            "JetBrainsMonoNerdFont-LightItalic",
            "Hack-Regular",
            "FiraCode-Retina",
            "DejaVuSansMono",
            "DejaVuSansMono-Oblique",
            "DejaVuSansMono-BoldOblique",
        ]
        .iter()
        .map(|n| (simplify(n), PathBuf::from(format!("{n}.ttf"))))
        .collect();
        let pick = |f, face| pick_font(f, face, &fonts);
        let jb = "JetBrainsMono Nerd Font";
        assert_eq!(
            pick(jb, Face::Regular),
            Some(Path::new("JetBrainsMonoNerdFont-Regular.ttf"))
        );
        assert_eq!(
            pick(jb, Face::Bold),
            Some(Path::new("JetBrainsMonoNerdFont-Bold.ttf"))
        );
        assert_eq!(
            pick(jb, Face::Italic),
            Some(Path::new("JetBrainsMonoNerdFont-Italic.ttf"))
        );
        assert_eq!(
            pick("Hack", Face::Regular),
            Some(Path::new("Hack-Regular.ttf"))
        );
        assert_eq!(pick("Hack", Face::Bold), None);
        assert_eq!(
            pick("Fira Code", Face::Regular),
            Some(Path::new("FiraCode-Retina.ttf"))
        );
        assert_eq!(
            pick("DejaVu Sans Mono", Face::Italic),
            Some(Path::new("DejaVuSansMono-Oblique.ttf"))
        );
        assert_eq!(
            pick("DejaVu Sans Mono", Face::Regular),
            Some(Path::new("DejaVuSansMono.ttf"))
        );
        assert_eq!(pick("Iosevka", Face::Regular), None);
        assert_eq!(pick("", Face::Regular), None);
    }

    #[test]
    fn springs_land_in_about_their_length() {
        let mut s = Spring::default();
        let mut x = 10.0;
        let mut t = 0.0;
        while s.update(&mut x, 1.0 / 60.0, 0.3) {
            t += 1.0 / 60.0;
            assert!(t < 1.0, "still {x} after {t}s");
        }
        assert_eq!(x, 0.0);
        assert!(t > 0.2, "not at once: {t}");
        let mut x = 3.0;
        assert!(!s.update(&mut x, 0.016, 0.0), "no animation");
        assert_eq!(x, 0.0);
    }

    #[test]
    fn neovide_variables_are_read() {
        assert_eq!(Vfx::parse("railgun"), Vfx::Railgun);
        assert!(Vfx::parse("pixiedust").particles());
        assert!(!Vfx::parse("ripple").particles());
        assert_eq!(Vfx::parse("nothing"), Vfx::None);
    }
}
