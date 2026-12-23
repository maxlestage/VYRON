//! What may run while a folder is not trusted: nothing it holds. Every
//! action that starts a program for the project asks here first, and all
//! refuse with the same sentence.

use crate::workbench::Workbench;
use std::path::{Path, PathBuf};
use vyron_core::i18n::fill;
use vyron_core::log::Level;

/// Where the folders refused are kept, next to what VYRON remembers.
fn file_of(state: &Path) -> PathBuf {
    state.with_file_name("refused.json")
}

/// The folders kept in `file`; none when it is missing or broken.
fn read(file: &Path) -> Vec<PathBuf> {
    std::fs::read_to_string(file)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

/// Writes the folders all at once: a file half written is never read.
fn write(file: &Path, folders: &[PathBuf]) -> std::io::Result<()> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    // One whose name cannot be written does not lose the others.
    let names: Vec<&str> = folders.iter().filter_map(|f| f.to_str()).collect();
    let part = file.with_extension("json.part");
    std::fs::write(&part, serde_json::to_string(&names)?)?;
    std::fs::rename(&part, file)
}

fn canonical(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

impl Workbench {
    /// Whether nothing of `place` (a folder, or a file) may run: the
    /// folder open is not trusted, or `place` is in one that was refused
    /// before. Its files can stay open once it is closed, and come back at
    /// the next launch; a tool stays on its project when another is opened.
    pub(crate) fn is_held(&self, place: &Path) -> bool {
        if self.app.restricted {
            return true;
        }
        // An online project is trusted by its own name only: neither the
        // folder that keeps them all nor the list of those refused counts.
        match self.online_place(&canonical(place)) {
            Some(project) => !self.state.trusts_exactly(project),
            None => self.refused_folder(place).is_some(),
        }
    }

    /// The folder to trust before what `place` holds runs: the widest one
    /// refused that holds it.
    fn refused_folder(&self, place: &Path) -> Option<&Path> {
        if self.app.refused.is_empty() || self.state.trusts(place) {
            return None;
        }
        let place = canonical(place);
        self.app
            .refused
            .iter()
            .filter(|f| place.starts_with(f) && !self.state.trusts(&place))
            .min_by_key(|f| f.components().count())
            .map(PathBuf::as_path)
    }

    /// Whether what `place` holds may run; when it may not, says so, and
    /// how to trust its folder. Asked by everything that runs a program
    /// for the project.
    pub(crate) fn may_run_in(&mut self, place: &Path) -> bool {
        if !self.is_held(place) {
            return true;
        }
        let t = self.strings();
        // The banner is that of the folder open: it says nothing of a file
        // left open by another.
        let in_banner = self.app.restricted
            && self
                .explorer
                .tree
                .as_ref()
                .is_some_and(|tree| canonical(place).starts_with(tree.root()));
        // An online project is told by its name: the folder is VYRON's own.
        let named = match self.online_label(&canonical(place)) {
            Some(label) => Some(label),
            None => self.refused_folder(place).map(readable),
        };
        let text = match named {
            Some(name) if !in_banner => fill(t.trust_reopen, &[&name]),
            _ => t.trust_first.to_owned(),
        };
        self.say(Level::Warn, text);
        false
    }

    /// Nothing `folder` holds runs, at the next launches either, until it
    /// is trusted.
    pub(crate) fn refuse_folder(&mut self, folder: &Path) {
        vyron_git::trust::distrust(folder);
        self.change_refused(|list| {
            if !list.iter().any(|f| f == folder) {
                list.push(folder.to_path_buf());
            }
        });
    }

    /// `folder` was trusted, and all it holds with it.
    pub(crate) fn no_longer_refuse(&mut self, folder: &Path) {
        for held in self.app.refused.iter().filter(|f| f.starts_with(folder)) {
            vyron_git::trust::trust(held);
        }
        self.change_refused(|list| list.retain(|f| !f.starts_with(folder)));
    }

    /// Changes the folders refused, here and in the file, which another
    /// window of VYRON may have changed since.
    fn change_refused(&mut self, change: impl Fn(&mut Vec<PathBuf>)) {
        change(&mut self.app.refused);
        let Some(file) = self.paths.as_ref().map(|p| file_of(&p.state)) else {
            return;
        };
        let kept = read(&file);
        let mut wanted = kept.clone();
        change(&mut wanted);
        if wanted != kept
            && let Err(e) = write(&file, &wanted)
        {
            tracing::warn!("could not save {}: {e}", file.display());
        }
    }

    /// At launch, before any file opens: the folders refused before still
    /// are. Those opened lately and never trusted are too, for the versions
    /// of VYRON that kept no list.
    pub(crate) fn refuse_again(&mut self) {
        if !self.app.trust_folders {
            return;
        }
        let mut known = self
            .paths
            .as_ref()
            .map(|p| read(&file_of(&p.state)))
            .unwrap_or_default();
        known.extend(self.state.recent_folders.iter().cloned());
        known.extend(self.state.sessions.iter().filter_map(|s| s.folder.clone()));
        for folder in known {
            if self.state.trusts(&folder) || self.app.refused.contains(&folder) {
                continue;
            }
            // Git knows no folder trusted inside one refused: it would stop
            // there too, at every launch.
            let trusted = self.state.trusted_folders.iter().flatten();
            if !trusted.into_iter().any(|t| t.starts_with(&folder)) {
                vyron_git::trust::distrust(&folder);
            }
            self.app.refused.push(folder);
        }
    }
}

/// A folder as the person knows it: Windows adds `\\?\` to the canonical
/// ones.
fn readable(folder: &Path) -> String {
    let path = folder.display().to_string();
    match path.strip_prefix(r"\\?\") {
        Some(plain) if !plain.starts_with("UNC") => plain.to_owned(),
        _ => path,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Options;
    use std::path::PathBuf;
    use vyron_core::{CommandId, Language, Locale};
    use vyron_filesystem::tasks::{Group, Source, Task};
    use vyron_panel::host::Host;

    /// A folder never opened before, open: its files, and the first one
    /// shown.
    fn stranger(name: &str, files: &[(&str, &str)]) -> (Workbench, PathBuf) {
        let dir = std::env::temp_dir().join(format!("vyron-held-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for (file, text) in files {
            std::fs::write(dir.join(file), text).unwrap();
        }
        let mut wb = Workbench::new(Options {
            trust_folders: true,
            ..Options::default()
        });
        wb.change_settings(|s| s.appearance.locale = Some(Locale::En));
        wb.open_folder(dir.clone());
        if let Some((first, _)) = files.first() {
            wb.open_path(dir.join(first));
        }
        wb.wait_until_idle();
        assert!(wb.is_restricted());
        wb.message = None;
        (wb, dir)
    }

    /// Fails unless the refusal was just said and no terminal opened.
    #[track_caller]
    fn refused(wb: &mut Workbench) {
        let said = wb.message.take().map(|m| m.text);
        assert_eq!(said.as_deref(), Some(wb.strings().trust_first));
        assert!(wb.running.terminal.tabs.is_empty(), "a terminal opened");
    }

    /// The same, for what is in `folder`, which is not open any more: there
    /// is no banner to send the person to.
    #[track_caller]
    fn refused_of(wb: &mut Workbench, folder: &Path) {
        let folder = readable(&canonical(folder));
        let said = wb.message.take().map(|m| m.text);
        assert_eq!(said, Some(fill(wb.strings().trust_reopen, &[&folder])));
        assert!(wb.running.terminal.tabs.is_empty(), "a terminal opened");
    }

    fn greet() -> Task {
        Task {
            name: "greet".into(),
            command: "echo hello".into(),
            source: Source::User,
            group: Group::Other,
        }
    }

    #[test]
    fn a_task_waits_for_the_folder_to_be_trusted() {
        let (mut wb, dir) = stranger("task", &[]);
        wb.run(CommandId::RunTask);
        refused(&mut wb);
        wb.run_task(greet());
        refused(&mut wb);
        assert!(wb.running.tasks.last.is_none(), "it did not run");
        wb.trust_folder();
        wb.run_task(greet());
        assert_eq!(wb.running.terminal.tabs.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_studio_runs_nothing_in_a_folder_not_trusted() {
        // How Model Studio and Game Studio run a model, a game, an editor.
        let (mut wb, dir) = stranger("studio", &[]);
        Host::run_in_terminal(&mut wb, "The game".into(), "echo hello".into());
        refused(&mut wb);
        assert!(!Host::may_run(&mut wb, &dir));
        refused(&mut wb);
        wb.trust_folder();
        assert!(Host::may_run(&mut wb, &dir));
        Host::run_in_terminal(&mut wb, "The game".into(), "echo hello".into());
        assert_eq!(wb.running.terminal.tabs.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_line_of_a_file_is_not_sent_to_the_terminal() {
        let (mut wb, dir) = stranger("line", &[("setup.sh", "echo hello\n")]);
        wb.run(CommandId::RunSelectionInTerminal);
        refused(&mut wb);
        wb.trust_folder();
        wb.run(CommandId::RunSelectionInTerminal);
        assert_eq!(wb.running.terminal.tabs.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn no_language_server_is_installed_from_a_folder_not_trusted() {
        // An installer reads the `.npmrc` of the folder where it runs.
        let (mut wb, dir) = stranger("install", &[("a.py", "x = 1\n")]);
        wb.lsp_install(Language::Python, "Pyright", "echo installing".into());
        refused(&mut wb);
        assert!(wb.language.lsp.installing.is_none());
        wb.trust_folder();
        wb.lsp_install(Language::Python, "Pyright", "echo installing".into());
        assert_eq!(wb.running.terminal.tabs.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_live_preview_waits_for_the_folder_to_be_trusted() {
        let page = "<script>alert('hello')</script>";
        let (mut wb, dir) = stranger("live", &[("index.html", page)]);
        wb.run(CommandId::LivePreview);
        refused(&mut wb);
        assert!(wb.files.live.is_none() && wb.app.open_url.is_none());
        wb.trust_folder();
        wb.run(CommandId::LivePreview);
        assert!(wb.files.live.is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_debugger_waits_for_the_folder_to_be_trusted() {
        let (mut wb, dir) = stranger("debug", &[("a.py", "x = 1\n")]);
        wb.run(CommandId::StartDebugging);
        refused(&mut wb);
        assert!(wb.running.debug.run.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn neovim_starts_once_the_folder_is_trusted() {
        // Its plugins start Git and the language servers by themselves.
        let (mut wb, dir) = stranger("nvim", &[("a.py", "x = 1\n")]);
        // A program that is not there: the refusal is before the search.
        wb.change_settings(|s| s.neovim.path = "vyron-no-such-nvim".into());
        let _ = wb.repaint.set(egui::Context::default());
        wb.toggle_neovim();
        wb.nvim_poll();
        refused(&mut wb);
        wb.nvim_poll();
        assert!(wb.message.is_none(), "said once");
        wb.trust_folder();
        wb.message = None;
        wb.nvim_poll();
        let started = wb.app.nvim.view.is_some();
        assert!(started || wb.message.is_some(), "it is looked for now");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn what_a_closed_folder_left_open_still_does_not_run() {
        let (mut wb, dir) = stranger("closed", &[("a.py", "x = 1\n")]);
        let file = dir.join("a.py");
        wb.close_folder();
        assert!(!wb.is_restricted());
        assert!(wb.is_held(&file), "its folder is still not trusted");
        wb.message = None;
        wb.run(CommandId::RunSelectionInTerminal);
        refused_of(&mut wb, &dir);
        wb.run(CommandId::StartDebugging);
        refused_of(&mut wb, &dir);
        // Another folder, trusted, does not change that, and is not held.
        let other = std::env::temp_dir().join(format!("vyron-held-other-{}", std::process::id()));
        std::fs::create_dir_all(&other).unwrap();
        wb.state.trust(&other);
        wb.open_folder(other.clone());
        assert!(!wb.is_restricted() && !wb.is_held(&other));
        assert!(wb.is_held(&file));
        assert!(!wb.may_run_in(&file));
        refused_of(&mut wb, &dir);
        // Trusted at last, with the folder that holds it.
        wb.state.trust(&dir);
        assert!(!wb.is_held(&file));
        for folder in [dir, other] {
            let _ = std::fs::remove_dir_all(folder);
        }
    }

    #[test]
    fn a_folder_refused_stays_so_at_the_next_launch() {
        let (first, dir) = stranger("again", &[("a.py", "x = 1\n")]);
        drop(first);
        let dir = canonical(&dir);
        let data = std::env::temp_dir().join(format!("vyron-held-data-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        // Another process: nothing is left in the memory of the one before.
        let launch = || {
            vyron_git::trust::trust(&dir);
            let mut wb = Workbench::new(Options {
                paths: Some(vyron_settings::Paths::under(&data, &data)),
                trust_folders: true,
                ..Options::default()
            });
            wb.wait_until_idle();
            wb
        };
        let file = dir.join("a.py");
        let mut wb = launch();
        wb.open_folder(dir.clone());
        wb.open_path(file.clone());
        wb.wait_until_idle();
        wb.close_folder();
        // Not only known by the list of the folders opened lately.
        wb.forget_recent();
        wb.remember_session();
        drop(wb);

        let mut wb = launch();
        assert!(!wb.is_restricted());
        assert!(wb.active_document().is_some_and(|d| d.is_file(&file)));
        assert!(wb.is_held(&file), "its folder is still not trusted");
        assert!(!vyron_git::trust::allowed(&file), "nor does git run there");
        wb.message = None;
        wb.run(CommandId::RunSelectionInTerminal);
        refused_of(&mut wb, &dir);
        // Trusted, it is for good.
        wb.open_folder(dir.clone());
        wb.trust_folder();
        wb.close_folder();
        assert!(!wb.is_held(&file));
        drop(wb);
        assert!(read(&file_of(&data.join("state.toml"))).is_empty());
        assert!(!launch().is_held(&file));
        for folder in [dir, data] {
            let _ = std::fs::remove_dir_all(folder);
        }
    }

    #[test]
    fn a_project_trusted_in_a_folder_refused_keeps_its_git() {
        let (first, dir) = stranger("inside", &[]);
        drop(first);
        let dir = canonical(&dir);
        let project = dir.join("project");
        std::fs::create_dir_all(&project).unwrap();
        vyron_git::trust::trust(&dir);
        let mut wb = Workbench::new(Options {
            trust_folders: true,
            ..Options::default()
        });
        wb.state.trust(&project);
        wb.state.remember_folder(&dir);
        wb.refuse_again();
        assert!(vyron_git::trust::allowed(&project));
        assert!(!wb.is_held(&project));
        assert!(wb.is_held(&dir.join("other")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn neovim_does_not_cover_what_was_typed_while_it_waited() {
        let (mut wb, dir) = stranger("typed", &[("a.py", "x = 1\n")]);
        wb.change_settings(|s| s.neovim.path = "vyron-no-such-nvim".into());
        let _ = wb.repaint.set(egui::Context::default());
        wb.toggle_neovim();
        wb.nvim_poll();
        refused(&mut wb);
        let doc = wb.active_document_mut().unwrap();
        doc.buffer.insert("y = 2\n");
        wb.trust_folder();
        wb.nvim_poll();
        let said = wb.message.take().map(|m| m.text);
        assert_eq!(said.as_deref(), Some(wb.strings().nvim_unsaved));
        assert!(!wb.neovim_running());
        wb.nvim_poll();
        assert!(wb.message.is_none(), "said once");
        // Written: Neovim will read it from the disk.
        let index = wb.active.unwrap();
        assert!(wb.save(index));
        wb.wait_until_idle();
        assert_eq!(wb.dirty_count(), 0);
        wb.message = None;
        wb.nvim_poll();
        let started = wb.app.nvim.view.is_some();
        assert!(started || wb.message.is_some(), "it is looked for now");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
