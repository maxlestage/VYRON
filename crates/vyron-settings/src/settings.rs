//! Every setting of VYRON, and the files they are read from.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use vyron_core::{CommandId, Locale, Shortcut};

/// Where VYRON keeps its files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paths {
    /// The settings of the user: `config.toml`.
    pub settings: PathBuf,
    /// The themes of the user: one `.toml` file per theme.
    pub themes: PathBuf,
    /// What VYRON remembers between two launches: `state.toml`.
    pub state: PathBuf,
    /// The log files.
    pub logs: PathBuf,
}

impl Paths {
    /// The usual folders of the system: `~/.config/vyron` on Linux,
    /// `~/Library/Application Support/dev.vyron.VYRON` on macOS,
    /// `%APPDATA%\vyron\VYRON` on Windows.
    pub fn system() -> Option<Paths> {
        let dirs = directories::ProjectDirs::from("dev", "vyron", "VYRON")?;
        Some(Paths::under(dirs.config_dir(), dirs.data_dir()))
    }

    /// The files of VYRON under two folders (also used by the tests).
    pub fn under(config: &Path, data: &Path) -> Paths {
        Paths {
            settings: config.join("config.toml"),
            themes: config.join("themes"),
            state: data.join("state.toml"),
            logs: data.join("logs"),
        }
    }
}

/// How VYRON looks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Appearance {
    /// The theme in use.
    pub theme: String,
    /// The theme to switch to for a dark interface.
    pub dark_theme: String,
    /// The theme to switch to for a light interface.
    pub light_theme: String,
    /// The language of the interface; that of the system when absent.
    pub locale: Option<Locale>,
    /// The size of the whole interface: 1.0 is normal.
    pub ui_scale: f32,
    /// The size of the text of the editor, in points.
    pub editor_font_size: f32,
}

impl Default for Appearance {
    fn default() -> Self {
        Appearance {
            theme: "VYRON Dark".into(),
            dark_theme: "VYRON Dark".into(),
            light_theme: "VYRON Light".into(),
            locale: None,
            ui_scale: 1.0,
            editor_font_size: 14.0,
        }
    }
}

/// How the editor behaves.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EditorSettings {
    /// The width of a tab stop.
    pub tab_size: usize,
    /// Spaces instead of tab characters.
    pub insert_spaces: bool,
    /// Line numbers in the gutter.
    pub line_numbers: bool,
    /// A background on the line of the caret.
    pub highlight_current_line: bool,
    /// Whether the caret blinks.
    pub cursor_blink: bool,
}

impl Default for EditorSettings {
    fn default() -> Self {
        EditorSettings {
            tab_size: 4,
            insert_spaces: true,
            line_numbers: true,
            highlight_current_line: true,
            cursor_blink: true,
        }
    }
}

/// How files are read, shown and written.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FileSettings {
    /// Names hidden from the explorer; `*` and `?` are wildcards.
    pub exclude: Vec<String>,
    /// The largest file opened as text, in megabytes.
    pub large_file_mb: u64,
    /// Ends the file with a line break on save.
    pub insert_final_newline: bool,
    /// Removes the spaces at the end of lines on save.
    pub trim_trailing_whitespace: bool,
}

impl Default for FileSettings {
    fn default() -> Self {
        FileSettings {
            exclude: [
                ".git",
                "target",
                "node_modules",
                ".DS_Store",
                "__pycache__",
                "*.vyron-tmp",
            ]
            .map(String::from)
            .to_vec(),
            large_file_mb: 64,
            insert_final_newline: false,
            trim_trailing_whitespace: false,
        }
    }
}

/// Which parts of the window are shown.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LayoutSettings {
    /// The left sidebar: explorer, search, Git, extensions, projects.
    pub left_sidebar: bool,
    /// The right sidebar: AI, documentation, inspector, tools.
    pub right_sidebar: bool,
    /// The bottom panel: terminal, problems, debug, output.
    pub bottom_panel: bool,
}

impl Default for LayoutSettings {
    fn default() -> Self {
        LayoutSettings {
            left_sidebar: true,
            right_sidebar: false,
            bottom_panel: true,
        }
    }
}

/// Every setting of VYRON.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// How VYRON looks.
    pub appearance: Appearance,
    /// How the editor behaves.
    pub editor: EditorSettings,
    /// How files are read and written.
    pub files: FileSettings,
    /// Which parts of the window are shown.
    pub layout: LayoutSettings,
    /// Shortcuts that replace the default ones: `"file.save" = "Mod+S"`;
    /// an empty text removes the shortcut of the command.
    pub keybindings: BTreeMap<String, String>,
}

/// Settings read from their files, with the problems met on the way.
#[derive(Debug, Clone)]
pub struct Loaded {
    /// The settings to use.
    pub settings: Settings,
    /// What went wrong, in words, for the user.
    pub problems: Vec<String>,
}

const HEADER: &str = "\
# The settings of VYRON.
#
# Every setting has a default: remove a line to get it back. A project can
# change some of them in its own .vyron/settings.toml.
# Shortcuts: `Mod` is Command on macOS, Control elsewhere. Example:
#   [keybindings]
#   \"file.save\" = \"Mod+S\"

";

/// Writes the values of `layer` over those of `base`, table by table.
fn merge(base: &mut toml::Table, layer: toml::Table) {
    for (key, value) in layer {
        match (base.get_mut(&key), value) {
            (Some(toml::Value::Table(b)), toml::Value::Table(l)) => merge(b, l),
            (_, value) => {
                base.insert(key, value);
            }
        }
    }
}

fn read_table(path: &Path) -> Result<Option<toml::Table>, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => text
            .parse::<toml::Table>()
            .map(Some)
            .map_err(|e| format!("{}: {}", path.display(), e.message())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

impl Settings {
    /// Reads the settings: the defaults, then the file of the user, then
    /// the `.vyron/settings.toml` of the project, if there is one.
    pub fn load(paths: &Paths, project: Option<&Path>) -> Loaded {
        let mut problems = Vec::new();
        let mut table = toml::Table::try_from(Settings::default()).unwrap_or_default();
        let project_file = project.map(|p| p.join(".vyron").join("settings.toml"));
        for path in std::iter::once(&paths.settings).chain(project_file.as_ref()) {
            match read_table(path) {
                Ok(Some(layer)) => {
                    let mut candidate = table.clone();
                    merge(&mut candidate, layer);
                    match candidate.clone().try_into::<Settings>() {
                        Ok(_) => table = candidate,
                        Err(e) => problems.push(format!("{}: {}", path.display(), e.message())),
                    }
                }
                Ok(None) => {}
                Err(problem) => problems.push(problem),
            }
        }
        let settings: Settings = table.try_into().unwrap_or_default();
        let (settings, more) = settings.validated();
        problems.extend(more);
        Loaded { settings, problems }
    }

    /// Writes the settings into the file of the user.
    pub fn save(&self, paths: &Paths) -> std::io::Result<()> {
        let text = toml::to_string_pretty(self).map_err(std::io::Error::other)?;
        if let Some(dir) = paths.settings.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(&paths.settings, format!("{HEADER}{text}"))
    }

    /// Writes the file of the user with the defaults, if it does not exist yet.
    pub fn create_if_missing(paths: &Paths) -> std::io::Result<bool> {
        if paths.settings.exists() {
            return Ok(false);
        }
        Settings::default().save(paths)?;
        Ok(true)
    }

    /// Brings every value back within its limits.
    pub fn validated(mut self) -> (Settings, Vec<String>) {
        let mut problems = Vec::new();
        let mut clamp = |name: &str, value: &mut f32, min: f32, max: f32| {
            if !(min..=max).contains(value) || value.is_nan() {
                problems.push(format!("{name} must be between {min} and {max}"));
                *value = value.clamp(min, max);
                if value.is_nan() {
                    *value = min;
                }
            }
        };
        clamp(
            "appearance.ui_scale",
            &mut self.appearance.ui_scale,
            0.5,
            3.0,
        );
        clamp(
            "appearance.editor_font_size",
            &mut self.appearance.editor_font_size,
            8.0,
            48.0,
        );
        if !(1..=16).contains(&self.editor.tab_size) {
            problems.push("editor.tab_size must be between 1 and 16".into());
            self.editor.tab_size = self.editor.tab_size.clamp(1, 16);
        }
        if !(1..=4096).contains(&self.files.large_file_mb) {
            problems.push("files.large_file_mb must be between 1 and 4096".into());
            self.files.large_file_mb = self.files.large_file_mb.clamp(1, 4096);
        }
        for (command, shortcut) in &self.keybindings {
            if let Err(e) = command.parse::<CommandId>() {
                problems.push(format!("keybindings: {e}"));
            }
            if !shortcut.is_empty()
                && let Err(e) = shortcut.parse::<Shortcut>()
            {
                problems.push(format!("keybindings.\"{command}\": {e}"));
            }
        }
        (self, problems)
    }

    /// The shortcut of each command: the default one, or the one of the settings.
    pub fn shortcuts(&self) -> Vec<(CommandId, Shortcut)> {
        CommandId::ALL
            .into_iter()
            .filter_map(|command| {
                let text = match self.keybindings.get(command.id()) {
                    Some(text) => text.as_str(),
                    None => command.default_shortcut()?,
                };
                text.parse().ok().map(|s| (command, s))
            })
            .collect()
    }

    /// The language of the interface: the one chosen, or that of the system.
    pub fn locale(&self) -> Locale {
        self.appearance.locale.unwrap_or_else(Locale::from_env)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("vyron-settings-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn defaults_when_there_is_no_file() {
        let dir = temp("none");
        let loaded = Settings::load(&Paths::under(&dir, &dir), None);
        assert_eq!(loaded.settings, Settings::default());
        assert!(loaded.problems.is_empty());
    }

    #[test]
    fn layers_only_change_what_they_write() {
        let dir = temp("layers");
        let paths = Paths::under(&dir, &dir);
        std::fs::write(
            &paths.settings,
            "[editor]\ntab_size = 2\n[appearance]\ntheme = \"VYRON Light\"\n",
        )
        .unwrap();
        let project = dir.join("project");
        std::fs::create_dir_all(project.join(".vyron")).unwrap();
        std::fs::write(
            project.join(".vyron/settings.toml"),
            "[editor]\ninsert_spaces = false\n",
        )
        .unwrap();
        let s = Settings::load(&paths, Some(&project)).settings;
        assert_eq!(s.editor.tab_size, 2);
        assert!(!s.editor.insert_spaces);
        assert!(
            s.editor.line_numbers,
            "untouched settings keep their default"
        );
        assert_eq!(s.appearance.theme, "VYRON Light");
    }

    #[test]
    fn a_broken_layer_is_skipped_and_reported() {
        let dir = temp("broken");
        let paths = Paths::under(&dir, &dir);
        std::fs::write(&paths.settings, "[editor]\ntab_size = \"wide\"\n").unwrap();
        let loaded = Settings::load(&paths, None);
        assert_eq!(loaded.settings.editor.tab_size, 4);
        assert_eq!(loaded.problems.len(), 1);
        std::fs::write(&paths.settings, "[editor\n").unwrap();
        assert_eq!(Settings::load(&paths, None).problems.len(), 1);
    }

    #[test]
    fn values_are_kept_within_limits() {
        let mut s = Settings::default();
        s.editor.tab_size = 99;
        s.appearance.ui_scale = 10.0;
        s.keybindings.insert("file.save".into(), "Mod+Nope".into());
        s.keybindings.insert("no.such".into(), "Mod+S".into());
        let (s, problems) = s.validated();
        assert_eq!(s.editor.tab_size, 16);
        assert_eq!(s.appearance.ui_scale, 3.0);
        assert_eq!(problems.len(), 4);
    }

    #[test]
    fn saved_settings_read_back_the_same() {
        let dir = temp("save");
        let paths = Paths::under(&dir, &dir);
        assert!(Settings::create_if_missing(&paths).unwrap());
        assert!(!Settings::create_if_missing(&paths).unwrap());
        let mut s = Settings::default();
        s.editor.tab_size = 8;
        s.appearance.locale = Some(Locale::Es);
        s.keybindings
            .insert("app.quit".into(), "Mod+Shift+Q".into());
        s.save(&paths).unwrap();
        let back = Settings::load(&paths, None);
        assert_eq!(back.settings, s);
        assert!(back.problems.is_empty());
    }

    #[test]
    fn keybindings_replace_and_remove_shortcuts() {
        let mut s = Settings::default();
        s.keybindings.insert("file.save".into(), "Mod+Alt+W".into());
        s.keybindings.insert("app.quit".into(), String::new());
        let shortcuts = s.shortcuts();
        let save = shortcuts
            .iter()
            .find(|(c, _)| *c == CommandId::Save)
            .unwrap();
        assert_eq!(save.1.to_string(), "Mod+Alt+W");
        assert!(!shortcuts.iter().any(|(c, _)| *c == CommandId::Quit));
    }
}
