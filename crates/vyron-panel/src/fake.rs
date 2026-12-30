//! A window that does nothing but keep what it was asked: the host of a
//! tool in its tests, with the texts in English.

use crate::ai_job::{AboutFile, AiJob};
use crate::host::{AnswerView, AtWork, CodeView, Host, MarkdownView, Slow, Versions, Window};
use crate::look::Palette;
use crate::servers::Server;
use crate::unread::Unread;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use vyron_core::checks::Checks;
use vyron_core::log::Level;
use vyron_core::process::Runs;
use vyron_core::{Language, Locale, Strings};
use vyron_filesystem::projects::{Asked, Known, Project, Register};
use vyron_filesystem::{DocumentId, TextVersion};

/// The host of the window: a project at `root`, and what it was asked.
#[derive(Default)]
pub struct Fake {
    /// The folder of the project, if one is open.
    pub root: Option<PathBuf>,
    /// The file of the active tab.
    pub active: Option<PathBuf>,
    /// What the tool said, in order.
    pub said: Vec<(Level, String)>,
    /// The files it opened.
    pub opened: Vec<PathBuf>,
    /// What it ran in the terminal: title and command.
    pub terminal: Vec<(String, String)>,
    /// Where it opened files: the line and the column of each.
    pub places: Vec<(PathBuf, usize, usize)>,
    /// The document of the active tab: its title, its language, its text.
    pub document: Option<(String, Option<Language>, String)>,
    /// The new documents it opened: their text.
    pub scratch: Vec<String>,
    /// What it asked the model.
    pub asked: Vec<String>,
    /// What the model answers.
    pub answer: String,
    /// The file the person picks.
    pub picked: Option<PathBuf>,
    /// The folder of the files VYRON keeps for itself, if it keeps some.
    pub kept: Option<PathBuf>,
    /// What puts up a wall around a command, if this computer has one.
    pub wall: Option<PathBuf>,
    /// The commands of the extensions, if there are some.
    pub checks: Option<Arc<dyn Checks>>,
    /// The keychain of the system, if there is one.
    pub vault: Option<Arc<vyron_settings::MemoryVault>>,
    /// The server the project is on.
    pub server: Option<Server>,
    /// The notes of the project: how many times they changed, and them.
    pub notes: Option<(u64, String)>,
    /// The servers whose account it asked for.
    pub connected: Vec<String>,
    /// What is known of the project; when it is none, it is looked for at
    /// once in the files kept.
    pub project: Option<Known>,
    /// Whether the project is looked for in Git.
    pub git: bool,
    /// The folder of the copies of what the agent changes.
    pub copies: Option<PathBuf>,
    /// The development containers.
    pub rooms: Option<vyron_container::Rooms>,
    /// The folder of the journal of what the AI did.
    pub ai_journal: Option<PathBuf>,
    /// The folder of the local history, when files are kept in it.
    pub history: Option<PathBuf>,
    /// Where the person saves a file.
    pub save: Option<PathBuf>,
    /// The files open with changes not saved.
    pub unsaved: Vec<PathBuf>,
    /// The files it had read again.
    pub reloaded: Vec<PathBuf>,
    /// What it was told of the files.
    pub changes: Vec<vyron_filesystem::Changes>,
    /// The folders the person has not trusted: nothing runs in them.
    pub held: Vec<PathBuf>,
    /// The files of the project that are only online.
    pub away: Option<Arc<vyron_filesystem::Away>>,
    /// What the window runs.
    pub runs: Runs,
    /// What is measured goes on once its project is left.
    pub goes_on: bool,
    /// The agents at work in the project.
    pub agents: Vec<AtWork>,
    /// Those whose conversation it showed.
    pub agents_shown: Vec<u64>,
    /// The functions that were measured.
    pub slow: Vec<Slow>,
    /// The places it showed in the windows of other tools.
    pub windows: Vec<Window>,
    /// What it says of the versions, and what it was asked of them.
    pub versions: Versions,
    /// The commands whose versions were asked about.
    pub versions_of: Vec<Vec<(PathBuf, String)>>,
}

/// The project of a folder, for the VYRON that keeps its files in `kept`.
pub fn project_in(kept: &Path, root: &Path) -> Arc<Project> {
    let register = Register::beside(&kept.join("state.toml"));
    let answer = register.project_of(&Asked::of(root));
    answer
        .project
        .expect("a folder of VYRON that can be written")
}

impl Fake {
    /// The window of a project.
    pub fn on(root: &Path) -> Fake {
        Fake {
            root: Some(root.to_path_buf()),
            ..Fake::default()
        }
    }

    /// The window of a project, these files being only online.
    pub fn on_part(root: &Path, away: &[&str]) -> Fake {
        let files: Vec<PathBuf> = away.iter().map(PathBuf::from).collect();
        let away = vyron_filesystem::Away::new(root, &files, false, |name| {
            std::borrow::Cow::Borrowed(name)
        });
        Fake {
            away: Some(Arc::new(away)),
            ..Fake::on(root)
        }
    }

    /// The colours of the first theme.
    pub fn colors() -> Palette {
        let themes = vyron_settings::ThemeSet::built_in();
        Palette::of(themes.all().first().expect("a theme"))
    }
}

impl Host for Fake {
    fn strings(&self) -> &'static Strings {
        Locale::En.strings()
    }
    fn say(&mut self, level: Level, text: String) {
        self.said.push((level, text));
    }
    fn ask_ai(&mut self, _: &str, question: String) -> AiJob {
        self.asked.push(question);
        AiJob::answered(&self.answer)
    }
    fn ask_ai_about(&mut self, _: &str, q: AboutFile) -> AiJob {
        let pieces = q.pieces().into_iter();
        let lines: String = pieces.map(|(told, piece)| told + &q.text[piece]).collect();
        self.asked.push(format!("{}{lines}{}", q.before, q.after));
        AiJob::answered(&self.answer)
    }
    fn pick_file(&mut self) -> Option<PathBuf> {
        self.picked.clone()
    }
    fn open_scratch(&mut self, text: &str, _: Language) {
        self.scratch.push(text.to_owned());
    }
    fn agents(&self) -> Vec<AtWork> {
        self.agents.clone()
    }
    fn show_agent(&mut self, id: u64) {
        self.agents_shown.push(id);
    }
    fn slow(&self) -> Vec<Slow> {
        self.slow.clone()
    }
    fn show_window(&mut self, to: Window) {
        self.windows.push(to);
    }
    fn goes_on(&self, _: &Path) -> bool {
        self.goes_on
    }
    fn rooms(&self) -> Option<vyron_container::Rooms> {
        self.rooms.clone()
    }
    fn runs(&self) -> Runs {
        self.runs.clone()
    }
    fn repaint(&self) -> Arc<OnceLock<egui::Context>> {
        Arc::new(OnceLock::new())
    }
    fn answer_view(&self) -> AnswerView {
        |ui, job, _, _| {
            ui.label(&job.answer);
        }
    }
    fn markdown_view(&self) -> MarkdownView {
        |ui, text, _, _| {
            ui.label(text);
        }
    }
    fn code_view(&self) -> CodeView {
        |code, _, size, colors| {
            let font = egui::FontId::monospace(size);
            egui::text::LayoutJob::simple(code.to_owned(), font, colors.text, f32::INFINITY)
        }
    }
    fn root(&self) -> Option<PathBuf> {
        self.root.clone()
    }
    fn active_path(&self) -> Option<PathBuf> {
        self.active.clone()
    }
    fn wall(&self) -> Option<PathBuf> {
        self.wall.clone()
    }
    fn checks(&mut self, _: &Path) -> Option<Arc<dyn Checks>> {
        self.checks.clone()
    }
    fn kept_file(&self, name: &str) -> Option<PathBuf> {
        Some(self.kept.as_ref()?.join(name))
    }
    fn server_of(&self, _: &str) -> Option<Server> {
        self.server.clone()
    }
    fn connect_account(&mut self, server: &Server) {
        self.connected.push(server.address.web());
    }
    fn team_keys(&self) -> vyron_settings::Drawer {
        let none = Path::new("no/such/keys.toml");
        let keys = match &self.vault {
            Some(vault) => vyron_settings::Keys::open(none, vault.clone()),
            None => vyron_settings::Keys::default(),
        };
        keys.drawer("team")
    }
    fn notes_changed(&self) -> Option<u64> {
        self.notes.as_ref().map(|notes| notes.0)
    }
    fn notes(&self) -> Option<String> {
        self.notes.as_ref().map(|notes| notes.1.clone())
    }
    fn take_notes(&mut self, _read: &str, now: &str) -> bool {
        let turn = self.notes.as_ref().map_or(0, |notes| notes.0);
        self.notes = Some((turn + 1, now.to_owned()));
        true
    }
    fn workflow_keys(&self) -> vyron_settings::Drawer {
        let none = Path::new("no/such/keys.toml");
        let keys = match &self.vault {
            Some(vault) => vyron_settings::Keys::open(none, vault.clone()),
            None => vyron_settings::Keys::default(),
        };
        keys.drawer("workflow")
    }
    fn project(&self, root: &Path) -> Known {
        let at_once = || {
            let project = project_in(self.kept.as_ref()?, root);
            Some(Known::at_once(Some(project)))
        };
        let known = self.project.clone().or_else(at_once);
        known.unwrap_or_else(|| Known::at_once(None))
    }
    fn project_now(&mut self, root: &Path) -> Known {
        self.project(root)
    }
    fn journal_paused(&self) -> bool {
        false
    }
    fn set_journal_paused(&mut self, _: bool) {}
    fn excluded(&self) -> Vec<String> {
        Vec::new()
    }
    fn exclude(&self) -> Arc<vyron_filesystem::Exclude> {
        Arc::new(vyron_filesystem::Exclude::default())
    }
    fn is_whole(&self) -> bool {
        self.away.is_none()
    }

    fn unread(&self) -> Unread {
        match (&self.away, &self.root) {
            (Some(away), Some(root)) => Unread::of(away, root),
            _ => Unread::Nothing,
        }
    }
    fn keeps_from_writing(&mut self, path: &Path) -> bool {
        let away = self.away.as_ref();
        away.is_some_and(|away| away.in_the_way(path) && !path.exists())
    }
    fn open_project(&mut self, _: PathBuf) {}
    fn open_file(&mut self, path: PathBuf, line: usize, column: usize) {
        self.places.push((path.clone(), line, column));
        self.opened.push(path);
    }
    fn open_path(&mut self, path: PathBuf) {
        self.opened.push(path);
    }
    fn selected_text(&self) -> Option<String> {
        None
    }
    fn document_text(&self) -> Option<String> {
        self.document.as_ref().map(|(_, _, text)| text.clone())
    }
    fn active_language(&self) -> Option<Language> {
        self.document
            .as_ref()
            .and_then(|(_, language, _)| *language)
    }
    fn active_title(&self) -> Option<String> {
        self.document.as_ref().map(|(title, _, _)| title.clone())
    }
    fn find_in_file(&mut self, _: String, _: bool, _: bool) {}
    fn focus_editor(&mut self) {}
    fn document_version(&self, _: &Path) -> Option<(DocumentId, TextVersion)> {
        None
    }
    fn document_text_of(&self, _: &Path) -> Option<String> {
        None
    }
    fn replace_document_text(&mut self, _: &Path, _: &str) -> bool {
        false
    }
    fn git_repo(&self) -> Option<vyron_git::Repo> {
        let root = self.root.as_ref().filter(|_| self.git)?;
        vyron_git::Repo::discover(root)
    }
    fn git_waits(&self) -> Option<String> {
        let held = self.root.as_ref().is_some_and(|r| self.held.contains(r));
        held.then(|| self.strings().git_waits_help.to_owned())
    }
    fn ignored_folders(&self) -> fn(&Path) -> Vec<PathBuf> {
        |root| vec![root.join("ignored")]
    }
    fn history_dir(&self) -> Option<PathBuf> {
        self.history.clone()
    }
    fn copies_dir(&self) -> Option<PathBuf> {
        self.copies.clone()
    }
    fn ai_journal_dir(&self) -> Option<PathBuf> {
        self.ai_journal.clone()
    }
    fn save_place(&mut self, _: &str) -> Option<PathBuf> {
        self.save.clone()
    }
    fn is_unsaved(&self, path: &Path) -> bool {
        self.unsaved.iter().any(|p| p == path)
    }
    fn door(&self, root: &Path) -> vyron_filesystem::Door {
        vyron_filesystem::Door::of_project(root, vyron_filesystem::By::Tool, self.history.clone())
            .with_away(self.away.clone())
    }
    fn changed(&mut self, changes: vyron_filesystem::Changes) {
        self.reloaded.extend(changes.paths().map(Path::to_path_buf));
        self.changes.push(changes);
    }
    fn is_held(&self, place: &Path) -> bool {
        self.held.iter().any(|f| place.starts_with(f))
    }
    fn may_run(&mut self, place: &Path) -> bool {
        let held = self.is_held(place);
        if held {
            let text = self.strings().trust_first.to_owned();
            self.say(Level::Warn, text);
        }
        !held
    }
    fn versions(&mut self, _root: &Path, commands: &[(PathBuf, String)]) -> Versions {
        self.versions_of.push(commands.to_vec());
        self.versions
    }
    fn run_in_terminal(&mut self, title: String, command: String) {
        self.terminal.push((title, command));
    }
    fn run_here_in_terminal(&mut self, folder: &Path, title: String, commands: &[String]) -> bool {
        let may = self.may_run(folder);
        if may {
            self.terminal.push((title, commands.join("\n")));
        }
        may
    }
    fn send_http_at_caret(&mut self) {}
}
