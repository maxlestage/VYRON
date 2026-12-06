//! Neovim as the editor, when the user asks for it (Preferences → Neovim,
//! or Mod+Alt+N): VYRON runs their own `nvim` with their configuration and
//! all their plugins, the same as Neovide's, and draws it as Neovide does
//! ([`crate::nvim_view`]). Off by default: VYRON has its own editor.

use crate::nvim_view::NvimView;
use crate::workbench::Workbench;
use std::path::{Path, PathBuf};
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_nvim::NeovideConfig;

/// Neovim in the window.
#[derive(Default)]
pub(crate) struct NvimState {
    /// The running Neovim and its view.
    pub(crate) view: Option<NvimView>,
    /// Starts once the window is up.
    pending: bool,
    /// Its version was told.
    announced: bool,
    /// The file of its current buffer, as the explorer shows it.
    followed: Option<PathBuf>,
    /// VYRON closes once Neovim has exited.
    quit_after: bool,
    /// What Neovide's `config.toml` says.
    pub(crate) neovide: NeovideConfig,
    /// Where `nvim` is, with the settings in effect.
    found: Option<PathBuf>,
    /// The font families asked, as they were last applied.
    fonts: Option<Vec<String>>,
    /// The size of its font.
    pub(crate) font_size: f32,
}

/// The clipboard of the computer, for the plugins; in memory when there is
/// none (a machine without a screen).
struct SystemClipboard {
    system: Option<arboard::Clipboard>,
    memory: String,
}

impl vyron_nvim::Clipboard for SystemClipboard {
    fn get(&mut self) -> Option<String> {
        match &mut self.system {
            Some(c) => c.get_text().ok().or_else(|| Some(self.memory.clone())),
            None => Some(self.memory.clone()),
        }
    }

    fn set(&mut self, text: &str) {
        self.memory = text.to_owned();
        if let Some(c) = &mut self.system
            && let Err(e) = c.set_text(text.to_owned())
        {
            tracing::debug!("clipboard: {e}");
        }
    }
}

impl Workbench {
    /// Reads Neovide's settings and looks for `nvim`; starts it if asked.
    pub(crate) fn nvim_init(&mut self) {
        if self.paths.is_some() {
            self.nvim.neovide = vyron_nvim::neovide_config_file()
                .map(|p| NeovideConfig::read(&p))
                .unwrap_or_default();
            self.nvim_find();
        }
        self.nvim.font_size = self.settings.appearance.editor_font_size;
        self.nvim.pending = self.settings.neovim.enabled;
    }

    /// Looks for `nvim` again, with the settings in effect.
    pub(crate) fn nvim_find(&mut self) {
        if self.paths.is_some() {
            self.nvim.found =
                vyron_nvim::find_program(&self.settings.neovim.path, &self.nvim.neovide);
        }
    }

    /// Whether the editor is a real Neovim.
    pub fn neovim_running(&self) -> bool {
        self.nvim.view.is_some()
    }

    /// Where Neovim is, if it was found.
    pub(crate) fn nvim_program(&self) -> Option<&Path> {
        self.nvim.found.as_deref()
    }

    /// Edits with Neovim, or goes back to the editor of VYRON (Neovim asks
    /// about its buffers not saved, then exits).
    pub(crate) fn toggle_neovim(&mut self) {
        if let Some(view) = &self.nvim.view {
            view.nvim.quit();
            self.change_settings(|s| s.neovim.enabled = false);
        } else {
            self.change_settings(|s| s.neovim.enabled = true);
            self.nvim.pending = true;
        }
    }

    /// Starts Neovim with the configuration of the user.
    fn start_nvim(&mut self) {
        self.nvim.pending = false;
        let t = self.strings();
        let neovim = self.settings.neovim.clone();
        let Some(program) = vyron_nvim::find_program(&neovim.path, &self.nvim.neovide) else {
            self.say(Level::Error, t.nvim_not_found.to_owned());
            return;
        };
        let files = self
            .active_document()
            .and_then(|d| d.path.clone())
            .into_iter()
            .collect();
        let repaint = self.repaint.clone();
        let clipboard = SystemClipboard {
            system: arboard::Clipboard::new().ok(),
            memory: String::new(),
        };
        let config = vyron_nvim::Config {
            program,
            args: neovim.args.clone(),
            cwd: self.tree.as_ref().map(|t| t.root().to_path_buf()),
            files,
            neovide: neovim.neovide_compatible,
            size: (120, 40),
            appname: Some(neovim.appname.clone()).filter(|a| !a.trim().is_empty()),
            clipboard: Some(Box::new(clipboard)),
        };
        match vyron_nvim::Neovim::start(config, move || {
            if let Some(ctx) = repaint.get() {
                ctx.request_repaint();
            }
        }) {
            Ok(nvim) => {
                tracing::info!("neovim: {}", nvim.program().display());
                self.nvim.view = Some(NvimView::new(nvim));
                self.nvim.announced = false;
            }
            Err(e) => self.say(Level::Error, fill(t.nvim_error, &[&e])),
        }
    }

    /// Takes what Neovim sent; notices when it exits.
    pub(crate) fn nvim_poll(&mut self) {
        if self.nvim.pending && self.repaint.get().is_some() {
            self.start_nvim();
        }
        let Some(view) = &mut self.nvim.view else {
            return;
        };
        view.nvim.poll();
        let version = view.nvim.version().map(String::from);
        let error = view.nvim.error().map(String::from);
        let current = view.nvim.current_file().map(Path::to_path_buf);
        if view.nvim.exited() {
            self.nvim.view = None;
            self.nvim.fonts = None;
            self.say(Level::Info, self.strings().nvim_exited.to_owned());
            if std::mem::take(&mut self.nvim.quit_after) {
                self.quit();
            }
            return;
        }
        if !self.nvim.announced
            && let Some(version) = version
        {
            self.nvim.announced = true;
            let t = self.strings();
            match error {
                Some(e) => self.say(Level::Error, fill(t.nvim_error, &[&e])),
                None => self.say(Level::Info, fill(t.nvim_started, &[&version])),
            }
        }
        if current != self.nvim.followed {
            if let (Some(tree), Some(file)) = (&mut self.tree, &current)
                && file.starts_with(tree.root())
            {
                let read = tree.reveal(file);
                self.read_dirs(read);
            }
            self.nvim.followed = current;
        }
    }

    /// Opens a file in Neovim, when it is the editor.
    pub(crate) fn nvim_open(&mut self, path: &Path) -> bool {
        match &mut self.nvim.view {
            Some(view) => {
                view.nvim.open(path);
                view.focused_once = false;
                true
            }
            None => false,
        }
    }

    /// Follows the folder of the project in Neovim (`:cd`).
    pub(crate) fn nvim_cd(&self, dir: &Path) {
        if let Some(view) = &self.nvim.view {
            view.nvim.cd(dir);
        }
    }

    /// Asks Neovim to quit before VYRON closes, as Neovide does: it asks
    /// about its buffers not saved. Whether it was asked.
    pub(crate) fn nvim_quit_first(&mut self) -> bool {
        match &self.nvim.view {
            Some(view) => {
                view.nvim.quit();
                self.nvim.quit_after = true;
                true
            }
            None => false,
        }
    }

    /// The fonts of the screen, when `guifont` or the scale changes.
    pub(crate) fn nvim_fonts(&mut self, ctx: &egui::Context, force: bool) {
        let wanted = self.nvim.view.as_ref().map(|view| {
            let (families, size) = view.font(
                &self.nvim.neovide,
                self.settings.appearance.editor_font_size,
            );
            self.nvim.font_size = size.clamp(4.0, 96.0);
            families
        });
        if force || (wanted.is_some() && wanted != self.nvim.fonts) {
            let loaded = wanted.as_deref().and_then(crate::nvim_view::load_font);
            let faces = crate::nvim_view::Faces {
                bold: loaded.as_ref().is_some_and(|f| f.bold.is_some()),
                italic: loaded.as_ref().is_some_and(|f| f.italic.is_some()) || loaded.is_none(),
            };
            if let Some(view) = &mut self.nvim.view {
                view.faces = faces;
            }
            ctx.set_fonts(crate::look::fonts_with(loaded));
            self.nvim.fonts = wanted;
        }
    }

    /// The screen of Neovim, as text (for tests and scripts).
    pub fn neovim_screen(&self) -> Option<String> {
        Some(self.nvim.view.as_ref()?.nvim.screen().text())
    }

    /// The file of the current buffer of Neovim.
    pub(crate) fn nvim_file(&self) -> Option<&Path> {
        self.nvim.view.as_ref()?.nvim.current_file()
    }
}
