//! Game Studio: what a game project is made with and of. The engine
//! (Godot, Bevy, macroquad, LÖVE, Phaser, Pygame, Unity, Unreal) and how
//! to run the game, the scenes of a Godot project as trees of nodes, its
//! input actions, its assets with their size and whether anything uses
//! them, the pictures decoded to be shown, and new games made from
//! templates.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use vyron_filesystem::exclude::Exclude;

/// What a game is made with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Engine {
    /// `project.godot`.
    Godot,
    /// `bevy` in `Cargo.toml`.
    Bevy,
    /// `macroquad` in `Cargo.toml`.
    Macroquad,
    /// `main.lua` with `love.` in it, or `conf.lua`.
    Love,
    /// `phaser` in `package.json`.
    Phaser,
    /// `import pygame`.
    Pygame,
    /// `ProjectSettings/ProjectVersion.txt`.
    Unity,
    /// A `.uproject`.
    Unreal,
}

impl Engine {
    /// Every engine, in the order shown.
    pub const ALL: [Engine; 8] = [
        Engine::Godot,
        Engine::Bevy,
        Engine::Macroquad,
        Engine::Love,
        Engine::Phaser,
        Engine::Pygame,
        Engine::Unity,
        Engine::Unreal,
    ];

    /// Its name.
    pub fn name(self) -> &'static str {
        match self {
            Engine::Godot => "Godot",
            Engine::Bevy => "Bevy",
            Engine::Macroquad => "macroquad",
            Engine::Love => "LÖVE",
            Engine::Phaser => "Phaser",
            Engine::Pygame => "Pygame",
            Engine::Unity => "Unity",
            Engine::Unreal => "Unreal Engine",
        }
    }

    /// The language its game logic is written in.
    pub fn language(self) -> &'static str {
        match self {
            Engine::Godot => "GDScript",
            Engine::Bevy | Engine::Macroquad => "Rust",
            Engine::Love => "Lua",
            Engine::Phaser => "JavaScript",
            Engine::Pygame => "Python",
            Engine::Unity => "C#",
            Engine::Unreal => "C++",
        }
    }

    /// The extension of its scripts.
    pub fn extension(self) -> &'static str {
        match self {
            Engine::Godot => "gd",
            Engine::Bevy | Engine::Macroquad => "rs",
            Engine::Love => "lua",
            Engine::Phaser => "js",
            Engine::Pygame => "py",
            Engine::Unity => "cs",
            Engine::Unreal => "cpp",
        }
    }

    /// Its site.
    pub fn url(self) -> &'static str {
        match self {
            Engine::Godot => "https://godotengine.org",
            Engine::Bevy => "https://bevy.org",
            Engine::Macroquad => "https://macroquad.rs",
            Engine::Love => "https://love2d.org",
            Engine::Phaser => "https://phaser.io",
            Engine::Pygame => "https://pyga.me",
            Engine::Unity => "https://unity.com",
            Engine::Unreal => "https://www.unrealengine.com",
        }
    }
}

/// What an asset is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum AssetKind {
    /// PNG, JPEG, WebP, SVG, Aseprite…
    Image,
    /// WAV, OGG, MP3, FLAC.
    Audio,
    /// glTF, OBJ, FBX, Blender.
    Model,
    /// TTF, OTF.
    Font,
    /// Tiled maps, LDtk levels.
    Map,
}

impl AssetKind {
    /// The kind of a file, from its extension.
    pub fn of(path: &Path) -> Option<AssetKind> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        Some(match ext.as_str() {
            "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "svg" | "tga" | "aseprite"
            | "ase" | "psd" | "kra" => AssetKind::Image,
            "wav" | "ogg" | "mp3" | "flac" | "opus" => AssetKind::Audio,
            "gltf" | "glb" | "obj" | "fbx" | "blend" | "dae" | "vox" => AssetKind::Model,
            "ttf" | "otf" | "woff" | "woff2" | "fnt" => AssetKind::Font,
            "tmx" | "tmj" | "tsx" | "ldtk" => AssetKind::Map,
            _ => return None,
        })
    }
}

/// A file the game uses: a picture, a sound, a model…
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asset {
    /// Its path, from the root.
    pub path: PathBuf,
    /// What it is.
    pub kind: AssetKind,
    /// Its size, in bytes.
    pub bytes: u64,
    /// Its size in pixels, for a PNG.
    pub pixels: Option<(u32, u32)>,
    /// Whether its name is found in the code, the scenes or the settings.
    pub used: bool,
}

/// A node of a Godot scene.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SceneNode {
    /// Its name.
    pub name: String,
    /// Its type: `CharacterBody2D`; empty for an instance.
    pub kind: String,
    /// How deep it is: 0 for the root.
    pub depth: usize,
    /// Its script, from the root of the project.
    pub script: Option<String>,
    /// The scene it is an instance of.
    pub instance: Option<String>,
}

/// A scene and its nodes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scene {
    /// Its path, from the root.
    pub path: PathBuf,
    /// Its nodes, the root first, each followed by its children.
    pub nodes: Vec<SceneNode>,
}

/// What was read of a game project.
#[derive(Debug, Clone, Default)]
pub struct Game {
    /// What it is made with.
    pub engine: Option<Engine>,
    /// Its name.
    pub name: String,
    /// The command that runs it, from its root.
    pub run: Option<String>,
    /// The command that opens it in its engine's editor.
    pub edit: Option<String>,
    /// Its first scene (Godot).
    pub main_scene: Option<String>,
    /// Its input actions (Godot).
    pub actions: Vec<String>,
    /// Its scenes (Godot).
    pub scenes: Vec<Scene>,
    /// Its scripts, from the root.
    pub scripts: Vec<PathBuf>,
    /// Its assets.
    pub assets: Vec<Asset>,
    /// More files than are read were found.
    pub cut: bool,
}

impl Game {
    /// The assets nothing seems to use.
    pub fn unused(&self) -> impl Iterator<Item = &Asset> {
        self.assets.iter().filter(|a| !a.used)
    }

    /// The bytes of the assets of a kind.
    pub fn weight(&self, kind: AssetKind) -> u64 {
        self.assets
            .iter()
            .filter(|a| a.kind == kind)
            .map(|a| a.bytes)
            .sum()
    }
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

/// What a project is made with, from the files at its root.
pub fn detect(root: &Path) -> Option<Engine> {
    if root.join("project.godot").is_file() {
        return Some(Engine::Godot);
    }
    if root.join("ProjectSettings/ProjectVersion.txt").is_file() {
        return Some(Engine::Unity);
    }
    let entries: Vec<PathBuf> = std::fs::read_dir(root)
        .map(|d| d.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    if entries
        .iter()
        .any(|p| p.extension().is_some_and(|e| e == "uproject"))
    {
        return Some(Engine::Unreal);
    }
    let cargo = read(&root.join("Cargo.toml"));
    let has_dep = |text: &str, name: &str| {
        text.lines().any(|l| {
            let l = l.trim_start();
            l.starts_with(&format!("{name} ")) || l.starts_with(&format!("{name}="))
        })
    };
    if has_dep(&cargo, "bevy") {
        return Some(Engine::Bevy);
    }
    if has_dep(&cargo, "macroquad") {
        return Some(Engine::Macroquad);
    }
    if root.join("conf.lua").is_file() || read(&root.join("main.lua")).contains("love.") {
        return Some(Engine::Love);
    }
    let package = read(&root.join("package.json"));
    if package.contains("\"phaser\"") {
        return Some(Engine::Phaser);
    }
    for name in ["main.py", "game.py", "app.py"] {
        let text = read(&root.join(name));
        if text.contains("import pygame") || text.contains("from pygame") {
            return Some(Engine::Pygame);
        }
    }
    None
}

/// A `key="value"` or `key=value` of a Godot settings file.
fn godot_value(line: &str, key: &str) -> Option<String> {
    let rest = line
        .trim()
        .strip_prefix(key)?
        .trim_start()
        .strip_prefix('=')?;
    Some(rest.trim().trim_matches('"').to_owned())
}

/// The name, first scene and input actions of a `project.godot`.
pub fn godot_project(text: &str) -> (String, Option<String>, Vec<String>) {
    let mut name = String::new();
    let mut main = None;
    let mut actions = Vec::new();
    let mut section = String::new();
    for line in text.lines() {
        let l = line.trim();
        if l.starts_with('[') && l.ends_with(']') {
            section = l[1..l.len() - 1].to_owned();
            continue;
        }
        match section.as_str() {
            "application" => {
                if let Some(v) = godot_value(l, "config/name") {
                    name = v;
                } else if let Some(v) = godot_value(l, "run/main_scene") {
                    main = Some(v.trim_start_matches("res://").to_owned());
                }
            }
            "input" => {
                if let Some((key, _)) = l.split_once('=')
                    && !key.trim().is_empty()
                    && !key.starts_with(char::is_whitespace)
                    && !line.starts_with(char::is_whitespace)
                {
                    actions.push(key.trim().to_owned());
                }
            }
            _ => {}
        }
    }
    (name, main, actions)
}

/// An attribute of a `[node …]` header: `name="Player"`.
fn attribute(header: &str, key: &str) -> Option<String> {
    let start = header.find(&format!(" {key}=\""))? + key.len() + 3;
    let end = header[start..].find('"')? + start;
    Some(header[start..end].to_owned())
}

/// A node of a scene as written: name, type, parent path, script id,
/// instance id.
type RawNode = (
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
);

/// The nodes of a Godot scene (`.tscn`), each followed by its children.
pub fn godot_scene(text: &str) -> Vec<SceneNode> {
    // External resources: id → path.
    let mut resources: Vec<(String, String)> = Vec::new();
    // Nodes as written: name, type, parent path, script id, instance id.
    let mut raw: Vec<RawNode> = Vec::new();
    for line in text.lines() {
        let l = line.trim();
        if l.starts_with("[ext_resource") {
            if let (Some(id), Some(path)) = (attribute(l, "id"), attribute(l, "path")) {
                resources.push((id, path.trim_start_matches("res://").to_owned()));
            }
        } else if l.starts_with("[node") {
            let instance = l.find("instance=ExtResource(\"").and_then(|i| {
                let s = i + "instance=ExtResource(\"".len();
                l[s..].find('"').map(|e| l[s..s + e].to_owned())
            });
            raw.push((
                attribute(l, "name").unwrap_or_default(),
                attribute(l, "type").unwrap_or_default(),
                attribute(l, "parent"),
                None,
                instance,
            ));
        } else if l.starts_with('[') {
            // Another section: what follows is not about a node.
            if !l.starts_with("[node") {
                raw.push((String::new(), String::from("\0"), None, None, None));
            }
        } else if let Some(rest) = l.strip_prefix("script = ExtResource(\"")
            && let Some(last) = raw.last_mut()
            && last.1 != "\0"
        {
            last.3 = rest.split('"').next().map(str::to_owned);
        }
    }
    raw.retain(|n| n.1 != "\0");
    let resource = |id: &Option<String>| {
        id.as_ref().and_then(|id| {
            resources
                .iter()
                .find(|(r, _)| r == id)
                .map(|(_, p)| p.clone())
        })
    };
    // The path of each node, from the root, to find the parents.
    let mut paths: Vec<String> = Vec::new();
    let mut nodes: Vec<SceneNode> = Vec::new();
    for (name, kind, parent, script, instance) in &raw {
        let (path, depth) = match parent.as_deref() {
            None => (String::from("."), 0),
            Some(".") => (name.clone(), 1),
            Some(p) => (format!("{p}/{name}"), p.matches('/').count() + 2),
        };
        paths.push(path);
        nodes.push(SceneNode {
            name: name.clone(),
            kind: kind.clone(),
            depth,
            script: resource(script),
            instance: resource(instance),
        });
    }
    // Children right after their parent, in the order written.
    let mut order: Vec<usize> = Vec::new();
    fn visit(i: usize, paths: &[String], raw: &[RawNode], order: &mut Vec<usize>) {
        order.push(i);
        let me = &paths[i];
        for (j, r) in raw.iter().enumerate() {
            let parent = r.2.as_deref();
            let is_child = match parent {
                Some(".") => me == ".",
                Some(p) => p == me,
                None => false,
            };
            if is_child && j != i {
                visit(j, paths, raw, order);
            }
        }
    }
    if let Some(root) = raw.iter().position(|r| r.2.is_none()) {
        visit(root, &paths, &raw, &mut order);
    }
    order.into_iter().map(|i| nodes[i].clone()).collect()
}

/// The size of a PNG, from its header.
pub fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 24 || &bytes[..8] != b"\x89PNG\r\n\x1a\n" || &bytes[12..16] != b"IHDR" {
        return None;
    }
    let w = u32::from_be_bytes(bytes[16..20].try_into().ok()?);
    let h = u32::from_be_bytes(bytes[20..24].try_into().ok()?);
    Some((w, h))
}

/// A PNG decoded: its width, its height, and its pixels in RGBA, at most
/// `max` pixels wide and high.
pub fn decode_png(bytes: &[u8], max: u32) -> Option<(u32, u32, Vec<u8>)> {
    let (w, h) = png_size(bytes)?;
    if w == 0 || h == 0 || w > max || h > max {
        return None;
    }
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let data = &buf[..info.buffer_size()];
    let pixels = (info.width * info.height) as usize;
    let rgba: Vec<u8> = match info.color_type {
        png::ColorType::Rgba => data.to_vec(),
        png::ColorType::Rgb => data
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect(),
        png::ColorType::GrayscaleAlpha => data
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[0], p[0], p[1]])
            .collect(),
        png::ColorType::Grayscale => data.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        png::ColorType::Indexed => return None,
    };
    (rgba.len() == pixels * 4).then_some((info.width, info.height, rgba))
}

/// Files whose text may name an asset.
fn names_assets(path: &Path) -> bool {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    matches!(
        ext.as_str(),
        "gd" | "tscn"
            | "tres"
            | "godot"
            | "rs"
            | "ron"
            | "lua"
            | "js"
            | "mjs"
            | "ts"
            | "py"
            | "json"
            | "html"
            | "cs"
            | "cpp"
            | "h"
            | "ini"
            | "cfg"
            | "toml"
            | "yaml"
            | "yml"
            | "tmx"
            | "tmj"
            | "tsx"
            | "ldtk"
            | "unity"
            | "prefab"
            | "asset"
            | "mat"
            | "css"
    )
}

/// How many files are read at most.
const MOST: usize = 20_000;

/// Reads a game project.
pub fn scan(root: &Path, exclude: &Exclude, cancel: &AtomicBool) -> Game {
    let engine = detect(root);
    let mut game = Game {
        engine,
        name: root
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        ..Game::default()
    };
    let mut texts: Vec<String> = Vec::new();
    let (files, cut) = vyron_filesystem::project::list_files(root, exclude, cancel);
    game.cut = cut || files.len() > MOST;
    for rel in files.iter().take(MOST) {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        if rel.components().any(|c| {
            matches!(
                c.as_os_str().to_string_lossy().as_ref(),
                ".godot"
                    | ".import"
                    | "target"
                    | "node_modules"
                    | "Library"
                    | "Temp"
                    | "obj"
                    | "Intermediate"
                    | "Binaries"
                    | "DerivedDataCache"
                    | "dist"
                    | "build"
            )
        }) {
            continue;
        }
        let path = &root.join(rel);
        let Ok(meta) = std::fs::metadata(path) else {
            continue;
        };
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if let Some(kind) = AssetKind::of(path) {
            let bytes = meta.len();
            let pixels = if ext == "png" {
                use std::io::Read;
                let mut head = [0u8; 24];
                std::fs::File::open(path)
                    .and_then(|mut f| f.read_exact(&mut head))
                    .ok()
                    .and_then(|()| png_size(&head))
            } else {
                None
            };
            game.assets.push(Asset {
                path: rel.to_path_buf(),
                kind,
                bytes,
                pixels,
                used: false,
            });
        }
        let script = match engine {
            Some(Engine::Godot) => ext == "gd" || ext == "cs",
            Some(Engine::Bevy | Engine::Macroquad) => ext == "rs",
            Some(Engine::Love) => ext == "lua",
            Some(Engine::Phaser) => matches!(ext.as_str(), "js" | "ts" | "mjs"),
            Some(Engine::Pygame) => ext == "py",
            Some(Engine::Unity) => ext == "cs",
            Some(Engine::Unreal) => matches!(ext.as_str(), "cpp" | "h"),
            None => false,
        };
        if script {
            game.scripts.push(rel.to_path_buf());
        }
        if names_assets(path)
            && meta.len() < 4_000_000
            && let Ok(text) = std::fs::read_to_string(path)
        {
            if ext == "tscn" {
                game.scenes.push(Scene {
                    path: rel.to_path_buf(),
                    nodes: godot_scene(&text),
                });
            }
            texts.push(text);
        }
    }
    for asset in &mut game.assets {
        let name = asset
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let stem = asset
            .path
            .file_stem()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let rel = asset.path.to_string_lossy().replace('\\', "/");
        // A sheet named in a loop (`walk_` + i) is found by its stem.
        asset.used = texts.iter().any(|t| {
            t.contains(&name) || t.contains(&rel) || (stem.len() >= 4 && t.contains(&stem))
        });
    }
    game.assets
        .sort_by(|a, b| a.kind.cmp(&b.kind).then(a.path.cmp(&b.path)));
    game.scenes.sort_by(|a, b| a.path.cmp(&b.path));
    game.scripts.sort();
    match engine {
        Some(Engine::Godot) => {
            let (name, main, actions) = godot_project(&read(&root.join("project.godot")));
            if !name.is_empty() {
                game.name = name;
            }
            game.main_scene = main;
            game.actions = actions;
            game.run = Some("godot --path .".into());
            game.edit = Some("godot --editor --path .".into());
        }
        Some(Engine::Bevy | Engine::Macroquad) => game.run = Some("cargo run".into()),
        Some(Engine::Love) => game.run = Some("love .".into()),
        Some(Engine::Phaser) => {
            let package = read(&root.join("package.json"));
            game.run = Some(if package.contains("\"dev\"") {
                "npm run dev".into()
            } else {
                "npx vite".into()
            });
        }
        Some(Engine::Pygame) => {
            let main = ["main.py", "game.py", "app.py"]
                .into_iter()
                .find(|n| root.join(n).is_file())
                .unwrap_or("main.py");
            game.run = Some(format!("python3 {main}"));
        }
        Some(Engine::Unity) => game.edit = Some("unity-hub -- --projectPath .".into()),
        Some(Engine::Unreal) | None => {}
    }
    game
}

/// A new game, ready to run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Template {
    /// Its engine.
    pub engine: Engine,
    /// Its files: path, then text, where `{name}` is the name of the game.
    pub files: &'static [(&'static str, &'static str)],
}

/// The templates, one per engine that runs from a folder.
pub const TEMPLATES: [Template; 5] = [
    Template {
        engine: Engine::Godot,
        files: &[
            (
                "project.godot",
                include_str!("game_templates/godot/project.godot"),
            ),
            ("main.tscn", include_str!("game_templates/godot/main.tscn")),
            ("player.gd", include_str!("game_templates/godot/player.gd")),
            ("star.gd", include_str!("game_templates/godot/star.gd")),
            (".gitignore", ".godot/\n*.import\nexport/\n"),
        ],
    },
    Template {
        engine: Engine::Macroquad,
        files: &[
            (
                "Cargo.toml",
                include_str!("game_templates/macroquad/Cargo.toml.txt"),
            ),
            (
                "src/main.rs",
                include_str!("game_templates/macroquad/main.rs.txt"),
            ),
            (".gitignore", "/target\n"),
        ],
    },
    Template {
        engine: Engine::Love,
        files: &[
            ("conf.lua", include_str!("game_templates/love/conf.lua")),
            ("main.lua", include_str!("game_templates/love/main.lua")),
        ],
    },
    Template {
        engine: Engine::Phaser,
        files: &[
            (
                "package.json",
                include_str!("game_templates/phaser/package.json"),
            ),
            (
                "index.html",
                include_str!("game_templates/phaser/index.html"),
            ),
            ("src/main.js", include_str!("game_templates/phaser/main.js")),
            (".gitignore", "node_modules/\ndist/\n"),
        ],
    },
    Template {
        engine: Engine::Pygame,
        files: &[
            ("main.py", include_str!("game_templates/pygame/main.py")),
            ("requirements.txt", "pygame-ce>=2.5.8\n"),
        ],
    },
];

/// The template of an engine.
pub fn template(engine: Engine) -> Option<&'static Template> {
    TEMPLATES.iter().find(|t| t.engine == engine)
}

/// A name a game can have in a file: `Star Hunt` → `star-hunt`.
pub fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.trim().chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let out = out.trim_end_matches('-').to_owned();
    if out.is_empty() { "game".into() } else { out }
}

/// Writes a new game from a template in `dir` (which must not exist or
/// be empty); the files written.
pub fn create(template: &Template, dir: &Path, name: &str) -> std::io::Result<Vec<PathBuf>> {
    if dir.exists() && std::fs::read_dir(dir)?.next().is_some() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            format!("{} is not empty", dir.display()),
        ));
    }
    let mut written = Vec::new();
    for (path, text) in template.files {
        let full = dir.join(path);
        if let Some(parent) = full.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let text = text.replace("{name}", name).replace("{slug}", &slug(name));
        std::fs::write(&full, text)?;
        written.push(full);
    }
    Ok(written)
}

/// The file a mechanic written by the model goes to: the `File:` line it
/// gives, else `mechanic.<ext>`.
pub fn mechanic_file(answer: &str, engine: Engine) -> String {
    answer
        .lines()
        .find_map(|l| {
            let l = l.trim().trim_start_matches(['*', '`', '#', ' ']);
            let rest = l
                .strip_prefix("File:")
                .or_else(|| l.strip_prefix("Fichier :"))
                .or_else(|| l.strip_prefix("Fichier:"))
                .or_else(|| l.strip_prefix("Archivo:"))?;
            let name = rest.trim().trim_matches(['`', '*', ' ']).to_owned();
            let safe = !name.is_empty()
                && !name.contains("..")
                && !name.starts_with('/')
                && !name.contains(':')
                && !name.contains('\\');
            safe.then_some(name)
        })
        .unwrap_or_else(|| format!("mechanic.{}", engine.extension()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_godot_scene_as_a_tree() {
        let tscn = include_str!("game_templates/godot/main.tscn");
        let nodes = godot_scene(tscn);
        let names: Vec<(usize, &str, &str)> = nodes
            .iter()
            .map(|n| (n.depth, n.name.as_str(), n.kind.as_str()))
            .collect();
        assert_eq!(
            names[..4],
            [
                (0, "Main", "Node2D"),
                (1, "Player", "CharacterBody2D"),
                (2, "Body", "ColorRect"),
                (2, "Shape", "CollisionShape2D"),
            ]
        );
        assert_eq!(nodes[1].script.as_deref(), Some("player.gd"));
        assert!(nodes.iter().any(|n| n.name == "Floor" && n.depth == 1));
        // An instance of another scene.
        let text = "[gd_scene format=3]\n\n[ext_resource type=\"PackedScene\" path=\"res://enemy.tscn\" id=\"2_e\"]\n\n[node name=\"Level\" type=\"Node2D\"]\n\n[node name=\"Enemy\" parent=\".\" instance=ExtResource(\"2_e\")]\nposition = Vector2(1, 2)\n";
        let nodes = godot_scene(text);
        assert_eq!(nodes[1].instance.as_deref(), Some("enemy.tscn"));
        assert_eq!(nodes[1].kind, "");
    }

    #[test]
    fn reads_the_settings_of_a_godot_project() {
        let text = "config_version=5\n\n[application]\n\nconfig/name=\"Star Hunt\"\nrun/main_scene=\"res://main.tscn\"\n\n[input]\n\njump={\n\"deadzone\": 0.5,\n\"events\": []\n}\nshoot={\n\"events\": []\n}\n";
        let (name, main, actions) = godot_project(text);
        assert_eq!(name, "Star Hunt");
        assert_eq!(main.as_deref(), Some("main.tscn"));
        assert_eq!(actions, ["jump", "shoot"]);
    }

    #[test]
    fn templates_make_games_their_engine_recognises() {
        let base = std::env::temp_dir().join(format!("vyron-game-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        for t in &TEMPLATES {
            let dir = base.join(t.engine.name());
            let files = create(t, &dir, "Star Hunt").unwrap();
            assert!(!files.is_empty());
            assert_eq!(detect(&dir), Some(t.engine), "{}", t.engine.name());
            let game = scan(&dir, &Exclude::default(), &AtomicBool::new(false));
            assert!(game.run.is_some(), "{}", t.engine.name());
            assert!(!game.scripts.is_empty(), "{}", t.engine.name());
            // A folder that holds files already is left alone.
            assert!(create(t, &dir, "Again").is_err());
        }
        let godot = scan(
            &base.join("Godot"),
            &Exclude::default(),
            &AtomicBool::new(false),
        );
        assert_eq!(godot.name, "Star Hunt");
        assert_eq!(godot.main_scene.as_deref(), Some("main.tscn"));
        assert_eq!(godot.scenes.len(), 1);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn finds_assets_and_those_nothing_uses() {
        let dir = std::env::temp_dir().join(format!("vyron-assets-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("art")).unwrap();
        // A 2 × 1 PNG: one red pixel, one transparent.
        let mut png_bytes = Vec::new();
        {
            let mut e = png::Encoder::new(&mut png_bytes, 2, 1);
            e.set_color(png::ColorType::Rgba);
            e.set_depth(png::BitDepth::Eight);
            let mut w = e.write_header().unwrap();
            w.write_image_data(&[255, 0, 0, 255, 0, 0, 0, 0]).unwrap();
        }
        std::fs::write(dir.join("art/hero.png"), &png_bytes).unwrap();
        std::fs::write(dir.join("art/old.png"), &png_bytes).unwrap();
        std::fs::write(dir.join("jump.wav"), b"RIFF").unwrap();
        std::fs::write(
            dir.join("main.lua"),
            "function love.load() hero = love.graphics.newImage('art/hero.png') end\n",
        )
        .unwrap();
        let game = scan(&dir, &Exclude::default(), &AtomicBool::new(false));
        assert_eq!(game.engine, Some(Engine::Love));
        let names: Vec<(&str, bool)> = game
            .assets
            .iter()
            .map(|a| (a.path.to_str().unwrap(), a.used))
            .collect();
        assert_eq!(
            names,
            [
                ("art/hero.png", true),
                ("art/old.png", false),
                ("jump.wav", false)
            ]
        );
        assert_eq!(game.assets[0].pixels, Some((2, 1)));
        assert_eq!(game.unused().count(), 2);
        let (w, h, rgba) = decode_png(&png_bytes, 4096).unwrap();
        assert_eq!((w, h), (2, 1));
        assert_eq!(rgba, [255, 0, 0, 255, 0, 0, 0, 0]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_mechanic_goes_to_the_file_it_names() {
        let a = "Here it is.\n\n**File:** `dash.gd`\n```gdscript\nextends Node\n```";
        assert_eq!(mechanic_file(a, Engine::Godot), "dash.gd");
        assert_eq!(
            mechanic_file("```lua\nx()\n```", Engine::Love),
            "mechanic.lua"
        );
        assert_eq!(
            mechanic_file("File: ../../etc/passwd", Engine::Love),
            "mechanic.lua"
        );
        assert_eq!(slug("Star Hunt!"), "star-hunt");
    }
}
