//! Neovim as the editor, when the user asks for it (Preferences → Neovim,
//! or Mod+Alt+N): VYRON runs their own `nvim` with their configuration and
//! all their plugins, the same as Neovide's, and draws it as Neovide does
//! ([`crate::nvim_view`]). Off by default: VYRON has its own editor.

use crate::nvim_view::NvimView;
use crate::workbench::Workbench;
use std::path::{Path, PathBuf};
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_core::process::{plain, unmarked};
use vyron_nvim::NeovideConfig;

/// Neovim in the window.
#[derive(Default)]
pub(crate) struct NvimState {
    /// The running Neovim and its view.
    pub(crate) view: Option<NvimView>,
    /// Starts once the window is up, and nothing makes it wait.
    pending: bool,
    /// Running, but the editor is VYRON's: a folder not trusted was opened.
    /// It comes back once nothing makes it wait.
    aside: bool,
    /// What it was last said to wait for.
    said: Option<Wait>,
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
    /// The `'background'` last given to Neovim, for `neovide_theme`.
    theme: Option<&'static str>,
}

/// What Neovim waits for before it takes the place of VYRON's editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Wait {
    /// The folder open is not trusted.
    Trust,
    /// Documents have changes not saved: Neovim reads the files from the
    /// disk, so what was typed would be out of sight.
    Unsaved,
    /// Such documents are still being read, at launch.
    Restoring,
}

/// A file as the explorer names it, whose top is `root`. Neovim is given
/// paths without the mark `\\?\` of Windows, and says them so.
fn as_shown(file: &Path, root: Option<&Path>) -> PathBuf {
    let own = root.and_then(|root| {
        let file = unmarked(file);
        let inside = file.strip_prefix(unmarked(root)).ok()?;
        Some(root.join(inside))
    });
    own.unwrap_or_else(|| file.to_path_buf())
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
            self.app.nvim.neovide = vyron_nvim::neovide_config_file()
                .map(|p| NeovideConfig::read(&p))
                .unwrap_or_default();
            self.nvim_find();
        }
        self.app.nvim.font_size = self.config.settings.appearance.editor_font_size;
        self.app.nvim.pending = self.config.settings.neovim.enabled;
    }

    /// Looks for `nvim` again, with the settings in effect.
    pub(crate) fn nvim_find(&mut self) {
        if self.paths.is_some() {
            self.app.nvim.found =
                vyron_nvim::find_program(&self.config.settings.neovim.path, &self.app.nvim.neovide);
        }
    }

    /// Whether the editor is a real Neovim. In a folder not trusted it is
    /// VYRON's own: the plugins of Neovim start Git and the language
    /// servers in the folder of what they open. A Neovim already running
    /// is set aside, and comes back with the next folder trusted; only the
    /// question it asks before it exits is shown meanwhile.
    pub fn neovim_running(&self) -> bool {
        let nvim = &self.app.nvim;
        nvim.view
            .as_ref()
            .is_some_and(|view| !nvim.aside || view.nvim.leaving())
    }

    /// Sets Neovim aside: a folder not trusted opens.
    pub(crate) fn nvim_set_aside(&mut self) {
        self.app.nvim.aside = self.app.nvim.view.is_some();
    }

    /// What Neovim must wait for, if anything.
    fn nvim_wait(&self) -> Option<Wait> {
        let opening = &self.files.opening;
        if self.app.restricted {
            Some(Wait::Trust)
        } else if self.dirty_count() > 0 {
            Some(Wait::Unsaved)
        } else if self.guard.unsaved.keys().any(|p| opening.contains(p)) {
            Some(Wait::Restoring)
        } else {
            None
        }
    }

    /// Says what Neovim waits for, once.
    fn nvim_say_wait(&mut self, wait: Wait) {
        if self.app.nvim.said.replace(wait) == Some(wait) {
            return;
        }
        let t = self.strings();
        match wait {
            Wait::Trust => self.say(Level::Warn, t.trust_first.to_owned()),
            Wait::Unsaved => self.say(Level::Warn, t.nvim_unsaved.to_owned()),
            Wait::Restoring => {}
        }
    }

    /// Starts the Neovim asked for, or brings back the one set aside, once
    /// nothing makes it wait.
    pub(crate) fn nvim_settle(&mut self) {
        // Turned off in the preferences while it waited.
        self.app.nvim.pending &= self.config.settings.neovim.enabled;
        let start = self.app.nvim.pending && self.repaint.get().is_some();
        let back = self.app.nvim.aside && self.app.nvim.view.is_some();
        if !start && !back {
            return;
        }
        if let Some(wait) = self.nvim_wait() {
            // Set aside for a folder not trusted: its banner says so.
            if start || wait != Wait::Trust {
                self.nvim_say_wait(wait);
            }
            return;
        }
        self.app.nvim.said = None;
        self.app.nvim.aside = false;
        if start {
            self.start_nvim();
            return;
        }
        if let Some(view) = &mut self.app.nvim.view {
            view.focused_once = false;
        }
        // Files it holds were perhaps written here meanwhile.
        self.nvim_look_again();
        if let Some(root) = self.explorer.tree.as_ref().map(|t| t.root().to_path_buf()) {
            self.nvim_cd(&root);
        }
        // On what is shown, unless its folder was refused.
        if let Some(path) = self.active_document().and_then(|d| d.path.clone())
            && !self.is_held(&path)
        {
            self.nvim_open(&path);
        }
    }

    /// Files were written: Neovim reads again those it holds, and asks itself
    /// for those the person changed there. Set aside, its question would be
    /// out of sight: it looks once it is back.
    pub(crate) fn nvim_look_again(&self) {
        let nvim = &self.app.nvim;
        if let Some(view) = nvim.view.as_ref().filter(|_| !nvim.aside) {
            view.nvim.command("checktime");
        }
    }

    /// Where Neovim is, if it was found.
    pub(crate) fn nvim_program(&self) -> Option<&Path> {
        self.app.nvim.found.as_deref()
    }

    /// Edits with Neovim, or goes back to the editor of VYRON (Neovim asks
    /// about its buffers not saved, then exits).
    pub(crate) fn toggle_neovim(&mut self) {
        if self.app.nvim.view.is_some() && !self.neovim_running() {
            // It comes back first; why it cannot is said again. Set aside,
            // what it asks before it exits would not be seen.
            self.nvim_settle();
            if let Some(wait) = self.nvim_wait() {
                self.app.nvim.said = None;
                self.nvim_say_wait(wait);
                return;
            }
        }
        if let Some(view) = &mut self.app.nvim.view {
            view.nvim.quit();
            self.change_settings(|s| s.neovim.enabled = false);
        } else {
            self.change_settings(|s| s.neovim.enabled = true);
            self.app.nvim.pending = true;
            self.app.nvim.said = None;
        }
    }

    /// Starts Neovim with the configuration of the user.
    fn start_nvim(&mut self) {
        self.app.nvim.pending = false;
        let t = self.strings();
        let neovim = self.config.settings.neovim.clone();
        let server = Some(neovim.server.trim().to_owned()).filter(|s| !s.is_empty());
        let wsl = cfg!(windows) && (neovim.wsl || self.app.nvim.neovide.wsl);
        let program = if server.is_some() {
            PathBuf::from("nvim")
        } else if wsl {
            // Inside WSL: its own nvim, found by its login shell.
            Some(neovim.path.trim())
                .filter(|p| !p.is_empty())
                .map_or_else(|| PathBuf::from("nvim"), PathBuf::from)
        } else {
            match vyron_nvim::find_program(&neovim.path, &self.app.nvim.neovide) {
                Some(p) => p,
                None => {
                    self.say(Level::Error, t.nvim_not_found.to_owned());
                    return;
                }
            }
        };
        let files = self
            .active_document()
            .and_then(|d| d.path.clone())
            .filter(|p| !self.is_held(p))
            .map(|p| plain(&p))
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
            cwd: self.explorer.tree.as_ref().map(|t| plain(t.root())),
            files,
            neovide: neovim.neovide_compatible,
            size: (120, 40),
            appname: Some(neovim.appname.clone()).filter(|a| !a.trim().is_empty()),
            clipboard: Some(Box::new(clipboard)),
            server: server.clone(),
            wsl,
            neovide_config: vyron_nvim::neovide_config_file(),
            env: Vec::new(),
        };
        match vyron_nvim::Neovim::start(config, move || {
            if let Some(ctx) = repaint.get() {
                ctx.request_repaint();
            }
        }) {
            Ok(nvim) => {
                tracing::info!("neovim: {}", nvim.program().display());
                let mut view = NvimView::new(nvim);
                view.no_idle = self.app.nvim.neovide.no_idle;
                self.app.nvim.view = Some(view);
                self.app.nvim.announced = false;
                self.app.nvim.theme = None;
                if let Some(address) = &server {
                    self.say(Level::Info, fill(t.nvim_remote, &[address]));
                }
            }
            Err(e) => self.say(Level::Error, fill(t.nvim_error, &[&e])),
        }
    }

    /// Takes what Neovim sent; notices when it exits.
    pub(crate) fn nvim_poll(&mut self) {
        self.nvim_settle();
        let Some(view) = &mut self.app.nvim.view else {
            return;
        };
        view.nvim.poll();
        let requests = view.nvim.take_requests();
        let left = view.nvim.take_left();
        let version = view.nvim.version().map(String::from);
        let error = view.nvim.error().map(String::from);
        let root = self.explorer.tree.as_ref().map(|t| t.root());
        let current = view.nvim.current_file().map(|f| as_shown(f, root));
        if view.nvim.exited() {
            self.app.nvim.view = None;
            self.app.nvim.aside = false;
            self.app.nvim.fonts = None;
            self.say(Level::Info, self.strings().nvim_exited.to_owned());
            self.online_page_left();
            if std::mem::take(&mut self.app.nvim.quit_after) {
                self.external_quit_after_neovim();
            }
            return;
        }
        if !view.nvim.leaving() {
            // Its question was cancelled: VYRON stays too.
            self.app.nvim.quit_after = false;
        }
        for request in requests {
            match request {
                vyron_nvim::WindowRequest::Quit => self.quit(),
                vyron_nvim::WindowRequest::Focus => {
                    if let Some(ctx) = self.repaint.get() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                    }
                }
            }
        }
        self.nvim_theme();
        if !self.app.nvim.announced
            && let Some(version) = version
        {
            self.app.nvim.announced = true;
            let t = self.strings();
            match error {
                Some(e) => self.say(Level::Error, fill(t.nvim_error, &[&e])),
                None => self.say(Level::Info, fill(t.nvim_started, &[&version])),
            }
        }
        if current != self.app.nvim.followed {
            if let (Some(tree), Some(file)) = (&mut self.explorer.tree, &current)
                && file.starts_with(tree.root())
            {
                let read = tree.reveal(file);
                self.read_dirs(read);
            }
            self.app.nvim.followed = current;
            self.nvim_check_away();
        }
        for (file, stays) in left {
            let file = as_shown(&file, self.root().as_deref());
            if stays {
                // Typed in it: it is the person's, and must not be written.
                let why = self.online_taken(&file);
                self.online_says_no(why);
            } else {
                // Its page, or the file if it came meanwhile.
                self.open_path(file);
            }
        }
    }

    /// The keyboard goes to Neovim, that is seen again.
    pub(crate) fn nvim_focus(&mut self) {
        if let Some(view) = &mut self.app.nvim.view {
            view.focused_once = false;
        }
    }

    /// Neovim shows a file that was not downloaded, by its own `:edit`: the
    /// empty buffer is left, and the page takes its place.
    pub(crate) fn nvim_check_away(&mut self) {
        if !self.neovim_running() {
            return;
        }
        let Some(file) = self.app.nvim.followed.clone() else {
            return;
        };
        if !self.is_away(&file) {
            // It may show the small text of a large file.
            self.online_may_be_large(&file);
        } else if let Some(view) = &self.app.nvim.view {
            view.nvim.leave_empty(&plain(&file));
        }
    }

    /// Neovim shows the small text that stands for a large file: it is left if
    /// nothing was typed in it, and the page takes its place.
    pub(crate) fn nvim_leave_pointer(&self, file: &Path) {
        if self.app.nvim.followed.as_deref() == Some(file)
            && let Some(view) = &self.app.nvim.view
        {
            view.nvim.leave_unchanged(&plain(file));
        }
    }

    /// `g:neovide_theme` (or `theme` of Neovide's `config.toml`): `auto`
    /// follows the look of VYRON, `light` and `dark` set `'background'`.
    fn nvim_theme(&mut self) {
        let dark = self.theme().kind == vyron_settings::ThemeKind::Dark;
        let Some(view) = &mut self.app.nvim.view else {
            return;
        };
        if view.nvim.version().is_none() {
            return;
        }
        let asked = view
            .nvim
            .var("neovide_theme")
            .and_then(|v| v.as_str())
            .map(str::to_ascii_lowercase)
            .or_else(|| self.app.nvim.neovide.theme.clone());
        let background = match asked.as_deref() {
            Some("light") => "light",
            Some("dark") => "dark",
            Some("auto") => {
                if dark {
                    "dark"
                } else {
                    "light"
                }
            }
            _ => return,
        };
        if self.app.nvim.theme != Some(background) {
            self.app.nvim.theme = Some(background);
            view.nvim.command(&format!("set background={background}"));
        }
    }

    /// Opens a file in Neovim, when it is the editor. One of a folder that
    /// was refused is not opened, and why is said. Set aside, it opens
    /// nothing, even while its question is shown: VYRON's editor does.
    pub(crate) fn nvim_open(&mut self, path: &Path) -> bool {
        if self.app.nvim.aside || self.app.nvim.view.is_none() {
            return false;
        }
        if !self.may_run_in(path) {
            return true;
        }
        match &mut self.app.nvim.view {
            Some(view) => {
                view.nvim.open(&plain(path));
                view.focused_once = false;
                self.online_hide_page();
                true
            }
            None => false,
        }
    }

    /// Follows the folder of the project in Neovim (`:cd`), once trusted.
    pub(crate) fn nvim_cd(&self, dir: &Path) {
        if !self.app.nvim.aside
            && let Some(view) = &self.app.nvim.view
        {
            view.nvim.cd(&plain(dir));
        }
    }

    /// Neovim leaves this folder for `to`, if it is in it: Windows does not
    /// let a folder go while a program works in it.
    pub(crate) fn nvim_leave(&self, folder: &Path, to: &Path) {
        if let Some(view) = &self.app.nvim.view {
            view.nvim.leave(&plain(folder), &plain(to));
        }
    }

    /// The files under `folder` that Neovim has not saved, once a task waits
    /// for them; with `write`, those it could not. None without Neovim.
    pub(crate) fn nvim_unsaved(&self, folder: &Path, write: bool) -> Option<vyron_nvim::Unsaved> {
        let view = self.app.nvim.view.as_ref()?;
        Some(view.nvim.unsaved(&plain(folder), write))
    }

    /// Asks Neovim to quit before VYRON closes, as Neovide does: it asks
    /// about its buffers not saved. Whether it was asked.
    pub(crate) fn nvim_quit_first(&mut self) -> bool {
        match &mut self.app.nvim.view {
            Some(view) => {
                view.nvim.quit();
                // The keys answer its question, even if it was set aside.
                view.focused_once = false;
                self.app.nvim.quit_after = true;
                true
            }
            None => false,
        }
    }

    /// The fonts of the screen, when `guifont` or the scale changes.
    pub(crate) fn nvim_fonts(&mut self, ctx: &egui::Context, force: bool) {
        let wanted = self.app.nvim.view.as_ref().map(|view| {
            let (families, size) = view.font(
                &self.app.nvim.neovide,
                self.config.settings.appearance.editor_font_size,
            );
            self.app.nvim.font_size = size.clamp(4.0, 96.0);
            families
        });
        let editor = self
            .config
            .settings
            .appearance
            .editor_font
            .trim()
            .to_owned();
        let editor_changed = self.config.editor_font.as_deref() != Some(editor.as_str());
        if force || editor_changed || (wanted.is_some() && wanted != self.app.nvim.fonts) {
            let loaded = wanted
                .as_deref()
                .map(crate::nvim_view::load_fonts)
                .unwrap_or_default();
            let faces = crate::nvim_view::Faces {
                bold: loaded.first().is_some_and(|f| f.bold.is_some()),
                italic: loaded.first().is_none_or(|f| f.italic.is_some()),
            };
            if let Some(view) = &mut self.app.nvim.view {
                view.faces = faces;
            }
            let editor_font = if editor.is_empty() {
                None
            } else {
                crate::nvim_view::load_fonts(std::slice::from_ref(&editor))
                    .into_iter()
                    .next()
            };
            if editor_changed && !editor.is_empty() && editor_font.is_none() {
                let t = self.strings();
                let text = vyron_core::i18n::fill(t.font_missing, &[&editor]);
                self.say(vyron_core::log::Level::Warn, text);
            }
            ctx.set_fonts(crate::look::fonts_with(loaded, editor_font));
            self.app.nvim.fonts = wanted;
            self.config.editor_font = Some(editor);
        }
    }

    /// The screen of Neovim, as text (for tests and scripts).
    pub fn neovim_screen(&self) -> Option<String> {
        Some(self.app.nvim.view.as_ref()?.nvim.screen().text())
    }

    /// The file of the current buffer of Neovim.
    pub(crate) fn nvim_file(&self) -> Option<&Path> {
        if !self.neovim_running() {
            return None;
        }
        // Taken by `nvim_poll`, before each image.
        self.app.nvim.followed.as_deref()
    }

    /// The files Neovim has in memory, even while it is set aside: a hidden
    /// one can have text that is not saved.
    pub(crate) fn nvim_files(&self) -> impl Iterator<Item = &Path> {
        let view = self.app.nvim.view.iter();
        view.flat_map(|view| view.nvim.files())
            .map(std::path::PathBuf::as_path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_of_neovim_is_the_one_of_the_explorer() {
        for (said, root, shown) in [
            ("/shop/src/a.rs", "/shop", "/shop/src/a.rs"),
            ("/other/a.rs", "/shop", "/other/a.rs"),
        ] {
            let named = as_shown(Path::new(said), Some(Path::new(root)));
            assert_eq!(named, Path::new(shown));
        }
        let alone = Path::new("/shop/a.rs");
        assert_eq!(as_shown(alone, None), alone);
        #[cfg(windows)]
        assert_eq!(
            as_shown(
                Path::new("C:/shop/src/a.rs"),
                Some(Path::new(r"\\?\C:\shop"))
            ),
            Path::new(r"\\?\C:\shop\src\a.rs")
        );
    }
}
