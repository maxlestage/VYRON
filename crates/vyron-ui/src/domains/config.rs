//! The settings: the user's and the ones in effect, the themes, the keys of
//! the commands and of the providers, the preferences window, the fonts in
//! use, and the commands that change them.

use crate::keys::Keymap;
use crate::workbench::Workbench;
use std::path::PathBuf;
use vyron_core::CommandId;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_settings::{Settings, ThemeKind, ThemeSet};

/// What the settings keep.
pub struct Config {
    /// The user's own settings (defaults and their file), edited by the preferences.
    pub(crate) user: Settings,
    /// Whether the user's file could be read: if not, it is never overwritten.
    pub(crate) user_ok: bool,
    /// The settings in effect: the user's, then the project's.
    pub(crate) settings: Settings,
    /// What the disk said of their files before they were read.
    pub(crate) stamps: Vec<Option<vyron_filesystem::Stamp>>,
    /// What was wrong in the settings files, as said to the user.
    pub(crate) problems: Vec<String>,
    /// The themes known.
    pub(crate) themes: ThemeSet,
    /// The keys of the commands.
    pub(crate) keymap: Keymap,
    /// The platform the keymap was made for, once made.
    pub(crate) keymap_mac: Option<bool>,
    /// The keys of the providers of the assistant.
    pub(crate) keys: vyron_settings::Keys,
    /// The preferences window, while it is open.
    pub(crate) preferences: Option<crate::view::Preferences>,
    /// The look last given to the window: theme, scale, and whether what
    /// moves goes to its place at once.
    pub(crate) applied: Option<(String, f32, bool)>,
    /// What the system says of its look.
    pub(crate) system: crate::system_look::SystemLook,
    /// Whether the fonts were given to the window.
    pub(crate) fonts_set: bool,
    /// The font of the editor in use, as the settings name it.
    pub(crate) editor_font: Option<String>,
    /// The state could not be written, and the person was told.
    pub(crate) state_unsaved: bool,
    /// A change of the settings was not written, and the person was told.
    pub(crate) settings_unsaved: bool,
    /// The file of the settings is empty, and the person was told that the
    /// last ones are used.
    pub(crate) settings_emptied: bool,
    /// The files of a newer VYRON the person was told of.
    pub(crate) newer: Vec<PathBuf>,
}

impl Config {
    /// The settings before any file is read.
    pub(crate) fn new(themes: ThemeSet, keys: vyron_settings::Keys) -> Config {
        Config {
            user: Settings::default(),
            user_ok: true,
            settings: Settings::default(),
            problems: Vec::new(),
            themes,
            keymap: Keymap::default(),
            keymap_mac: None,
            keys,
            preferences: None,
            applied: None,
            system: crate::system_look::SystemLook::default(),
            fonts_set: false,
            editor_font: None,
            state_unsaved: false,
            settings_unsaved: false,
            settings_emptied: false,
            stamps: Vec::new(),
            newer: Vec::new(),
        }
    }
}

impl Workbench {
    /// Runs a command of the settings; false when it is not one.
    pub(crate) fn run_config(&mut self, command: CommandId) -> bool {
        match command {
            CommandId::ToggleTheme => {
                let dark = self.theme().kind == ThemeKind::Dark;
                self.change_settings(|s| {
                    // It was asked for by hand: it stays, whatever the system.
                    s.appearance.follow_system = false;
                    s.appearance.theme = if dark {
                        s.appearance.light_theme.clone()
                    } else {
                        s.appearance.dark_theme.clone()
                    };
                });
            }
            CommandId::ZoomIn => self.change_settings(|s| {
                s.appearance.ui_scale = ((s.appearance.ui_scale + 0.1) * 10.0).round() / 10.0
            }),
            CommandId::ZoomOut => self.change_settings(|s| {
                s.appearance.ui_scale =
                    ((s.appearance.ui_scale - 0.1).max(0.5) * 10.0).round() / 10.0
            }),
            CommandId::ZoomReset => self.change_settings(|s| s.appearance.ui_scale = 1.0),
            CommandId::EditorZoomIn => self.editor_zoom(1.0),
            CommandId::EditorZoomOut => self.editor_zoom(-1.0),
            CommandId::EditorZoomReset => self.editor_zoom(0.0),
            CommandId::OpenSettings => {
                if self.config.preferences.is_none() {
                    self.config.preferences =
                        Some(crate::view::Preferences::new(&self.config.user));
                }
            }
            CommandId::OpenSettingsFile => {
                if let Some(paths) = self.paths.clone() {
                    if let Err(e) = Settings::create_if_missing(&paths) {
                        let text =
                            fill(self.strings().file_error, &[&paths.settings.display(), &e]);
                        self.say(Level::Error, text);
                    } else {
                        self.open_path(paths.settings);
                    }
                }
            }
            CommandId::ReloadSettings => self.reload_settings(),
            _ => return false,
        }
        true
    }
}
