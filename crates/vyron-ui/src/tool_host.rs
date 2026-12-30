//! The window as the tools in their own crates see it ([`Host`]), and the
//! tools it holds.

use crate::look::Palette;
use crate::workbench::Workbench;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use vyron_container::Rooms;
use vyron_core::log::Level;
use vyron_core::process::Runs;
use vyron_core::{CommandId, Language, Strings};
use vyron_editor::TextVersion;
use vyron_filesystem::toolchain::Kit;
use vyron_filesystem::{By, Changes, DocumentId, Door, Exclude};
use vyron_panel::ai_job::{AboutFile, AiJob};
use vyron_panel::host::{AnswerView, AtWork, CodeView, Host, MarkdownView, Slow, Versions, Window};
use vyron_panel::tool::Tool;
use vyron_panel::unread::Unread;

impl Host for Workbench {
    fn strings(&self) -> &'static Strings {
        Workbench::strings(self)
    }

    fn say(&mut self, level: Level, text: String) {
        Workbench::say(self, level, text);
    }

    fn work_ended(&mut self, root: &Path, failed: bool) {
        Workbench::work_ended(self, root, failed);
    }

    fn ask_ai(&mut self, system: &str, question: String) -> AiJob {
        Workbench::ask_ai(self, system, question)
    }

    fn ask_ai_about(&mut self, system: &str, question: AboutFile) -> AiJob {
        Workbench::ask_ai_about(self, system, question)
    }

    fn pick_file(&mut self) -> Option<PathBuf> {
        let folder = self.explorer.tree.as_ref().map(|t| t.root().to_path_buf());
        self.dialogs.open_file(folder.as_deref())
    }

    fn open_scratch(&mut self, text: &str, language: Language) {
        Workbench::open_scratch(self, text, language);
    }

    fn repaint(&self) -> Arc<OnceLock<egui::Context>> {
        self.repaint.clone()
    }

    fn agents(&self) -> Vec<AtWork> {
        self.team_at_work()
    }

    fn show_agent(&mut self, id: u64) {
        self.team_show(id);
    }

    fn slow(&self) -> Vec<Slow> {
        let root = Host::root(self);
        let measured = &self.understand.observatory;
        root.map_or_else(Vec::new, |root| measured.slow(&root))
    }

    fn show_window(&mut self, to: Window) {
        match to {
            Window::Step { workflow, step } => self.with_tool(
                |w| &mut w.understand.workflows,
                |tool, host| tool.show_step(host, &workflow, &step),
            ),
            Window::Kept(id) => self.with_tool(
                |w| &mut w.understand.workflows,
                |tool, host| tool.show_kept(host, &id),
            ),
            Window::Job { file, job } => self.with_tool(
                |w| &mut w.understand.pipeline,
                |tool, host| tool.show_job(host, &file, &job),
            ),
            Window::Terminal => self.show_terminal_of_the_project(),
        }
    }

    fn rooms(&self) -> Option<Rooms> {
        // Only a part of the project would be seen.
        self.is_whole().then(|| self.running.rooms.clone())
    }

    fn runs(&self) -> Runs {
        self.runs.clone()
    }

    fn answer_view(&self) -> AnswerView {
        crate::ai_tools::answer
    }

    fn markdown_view(&self) -> MarkdownView {
        markdown
    }

    fn code_view(&self) -> CodeView {
        crate::markdown::code_job
    }

    fn root(&self) -> Option<PathBuf> {
        self.explorer.tree.as_ref().map(|t| t.root().to_path_buf())
    }

    fn is_whole(&self) -> bool {
        !self.is_ssh() && !self.is_online()
    }

    fn unread(&self) -> Unread {
        Workbench::unread(self)
    }

    fn keeps_from_writing(&mut self, path: &Path) -> bool {
        self.online_keeps_from_writing(path)
    }

    fn active_path(&self) -> Option<PathBuf> {
        let path = self.active_document()?.path.clone()?;
        // The tabs stay open from a project to the next: a tool read again by
        // itself does not take one for a file of the project open.
        let its = |root: PathBuf| path.starts_with(root);
        (!self.heard.by_itself() || self.open_root().is_some_and(its)).then_some(path)
    }

    fn selected_text(&self) -> Option<String> {
        let text = self.active_document()?.buffer.selected_text();
        (!text.is_empty()).then_some(text)
    }

    fn document_text(&self) -> Option<String> {
        Some(self.active_document()?.buffer.text())
    }

    fn active_language(&self) -> Option<Language> {
        Some(self.active_document()?.language)
    }

    fn active_title(&self) -> Option<String> {
        Some(self.active_document()?.title())
    }

    fn find_in_file(&mut self, query: String, regex: bool, case_sensitive: bool) {
        self.open_find(false);
        if let Some(find) = self.navigation.find.as_mut() {
            find.query = query;
            find.regex = regex;
            find.whole_word = false;
            find.case_sensitive = case_sensitive;
        }
    }

    fn focus_editor(&mut self) {
        self.focus_editor = true;
    }

    fn document_version(&self, path: &Path) -> Option<(DocumentId, TextVersion)> {
        let d = self.docs.iter().find(|d| d.path.as_deref() == Some(path))?;
        Some((d.id, d.buffer.version()))
    }

    fn document_text_of(&self, path: &Path) -> Option<String> {
        let d = self.docs.iter().find(|d| d.path.as_deref() == Some(path))?;
        Some(d.buffer.text())
    }

    fn replace_document_text(&mut self, path: &Path, text: &str) -> bool {
        let Some(i) = self
            .docs
            .iter()
            .position(|d| d.path.as_deref() == Some(path))
        else {
            return false;
        };
        self.docs[i].buffer.set_text(text);
        self.activate(i);
        true
    }

    fn git_repo(&self) -> Option<vyron_git::Repo> {
        // The tools ask it at once: not one of another computer.
        self.git.state.repo.clone().filter(|_| !self.is_ssh())
    }

    fn git_waits(&self) -> Option<String> {
        self.git_held_why()
    }

    fn ignored_folders(&self) -> fn(&Path) -> Vec<PathBuf> {
        vyron_git::ignored_folders
    }

    fn history_dir(&self) -> Option<PathBuf> {
        self.history_place()
    }

    fn copies_dir(&self) -> Option<PathBuf> {
        Some(self.paths.as_ref()?.copies.clone())
    }

    fn ai_journal_dir(&self) -> Option<PathBuf> {
        self.ai_journal_folder()
    }

    fn save_place(&mut self, name: &str) -> Option<PathBuf> {
        let folder = self.explorer.tree.as_ref().map(|t| t.root().to_path_buf());
        let place = self.dialogs.save_file(folder.as_deref(), name)?;
        // The dialog of the system cannot show what is only online.
        (!self.online_keeps_from_writing(&place)).then_some(place)
    }

    fn kept_file(&self, name: &str) -> Option<PathBuf> {
        Some(self.paths.as_ref()?.state.with_file_name(name))
    }

    fn as_built(&self, task: &vyron_filesystem::tasks::Task) -> vyron_filesystem::tasks::Task {
        self.in_profile(task)
    }

    fn wall(&self) -> Option<PathBuf> {
        self.app.wall.clone()
    }

    fn checks(&mut self, root: &Path) -> Option<std::sync::Arc<dyn vyron_core::checks::Checks>> {
        crate::extensions::step::checks(self, root)
    }

    fn project(&self, root: &Path) -> vyron_filesystem::projects::Known {
        self.identity_of(root)
    }

    fn project_now(&mut self, root: &Path) -> vyron_filesystem::projects::Known {
        self.identity_now(root)
    }

    fn server_of(&self, remote: &str) -> Option<vyron_panel::servers::Server> {
        self.online_server(remote)
    }

    fn connect_account(&mut self, server: &vyron_panel::servers::Server) {
        self.online_connect_server(server);
    }

    fn team_keys(&self) -> vyron_settings::Drawer {
        self.config.keys.drawer("team")
    }

    fn notes_changed(&self) -> Option<u64> {
        self.memory_turn()
    }

    fn notes(&self) -> Option<String> {
        self.memory_text()
    }

    fn take_notes(&mut self, read: &str, now: &str) -> bool {
        self.memory_take(read, now)
    }

    fn workflow_keys(&self) -> vyron_settings::Drawer {
        self.config.keys.drawer("workflow")
    }

    fn journal_paused(&self) -> bool {
        self.state.journal_paused
    }

    fn set_journal_paused(&mut self, paused: bool) {
        self.state.journal_paused = paused;
        self.save_state();
    }

    fn excluded(&self) -> Vec<String> {
        self.config.settings.files.exclude.clone()
    }

    fn exclude(&self) -> Arc<Exclude> {
        self.explorer.exclude.clone()
    }

    fn open_project(&mut self, folder: PathBuf) {
        Workbench::open_folder(self, folder);
    }

    fn open_file(&mut self, path: PathBuf, line: usize, column: usize) {
        self.open_at(path, line, column);
    }

    fn open_path(&mut self, path: PathBuf) {
        Workbench::open_path(self, path);
    }

    fn is_unsaved(&self, path: &Path) -> bool {
        self.docs
            .iter()
            .any(|d| d.path.as_deref() == Some(path) && d.is_dirty())
    }

    fn door(&self, root: &Path) -> Door {
        Door::of_project(root, By::Tool, self.history_place())
            .with_away(self.away().cloned())
            .with_read_only(self.read_only_files())
    }

    fn changed(&mut self, changes: Changes) {
        self.bring(changes);
    }

    fn is_held(&self, place: &Path) -> bool {
        Workbench::is_held(self, place)
    }

    fn may_run(&mut self, place: &Path) -> bool {
        self.may_run_in(place)
    }

    fn versions(&mut self, root: &Path, commands: &[(PathBuf, String)]) -> Versions {
        let mut wanted = Vec::new();
        for (folder, command) in commands {
            if let Some(kit) = Kit::of_command(command) {
                let one = (folder.clone(), kit);
                if !wanted.contains(&one) {
                    wanted.push(one);
                }
            }
        }
        match wanted.is_empty() {
            true => Versions::Good,
            false => self.kits_say(root, wanted),
        }
    }

    fn goes_on(&self, left: &Path) -> bool {
        self.heard.goes_to_another() && !self.is_held(left) && self.online_place(left).is_none()
    }

    fn run_in_terminal(&mut self, title: String, command: String) {
        // The commands of the tools run what the project holds.
        if self.app.restricted {
            let t = self.strings();
            self.say(Level::Warn, t.trust_first.to_owned());
            return;
        }
        self.terminal_task(title, command);
    }

    fn run_here_in_terminal(&mut self, folder: &Path, title: String, commands: &[String]) -> bool {
        if !self.may_run(folder) {
            return false;
        }
        let commands: Vec<&str> = commands.iter().map(String::as_str).collect();
        self.terminal_task_here(Some(folder.to_path_buf()), title, &commands)
    }

    fn send_http_at_caret(&mut self) {
        Workbench::send_http_at_caret(self);
    }
}

/// Markdown, as the window draws it.
fn markdown(ui: &mut egui::Ui, text: &str, t: &'static Strings, colors: &Palette) {
    let blocks = crate::markdown::parse(text);
    crate::markdown::inline(ui, &blocks, colors, t, &mut |_, _, _| {});
}

impl Workbench {
    /// Opens a new document with a text.
    pub(crate) fn open_scratch(&mut self, text: &str, language: Language) {
        self.new_document();
        if let Some(d) = self.active_document_mut() {
            d.buffer.set_text(text);
            d.language = language;
        }
        self.focus_editor = true;
    }
}

/// What a tool reads, which says when it is read again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reads {
    /// What the person gives it.
    Nothing,
    /// The files of the project.
    Files,
    /// Its history too, which waits for the trust in the folder.
    Git,
}

/// One who goes from tool to tool. Each domain has one list of its tools,
/// for all that is done with each of them: a tool added there is told of
/// everything.
pub(crate) trait Each {
    /// Does it with the tool that `command` opens.
    fn tool<T: Tool>(
        &mut self,
        wb: &mut Workbench,
        command: CommandId,
        reads: Reads,
        pick: fn(&mut Workbench) -> &mut T,
    );
}

/// Takes what the work of each tool found.
pub(crate) struct Polls;

impl Each for Polls {
    fn tool<T: Tool>(
        &mut self,
        wb: &mut Workbench,
        _command: CommandId,
        _reads: Reads,
        pick: fn(&mut Workbench) -> &mut T,
    ) {
        wb.with_tool(pick, |tool, host| tool.poll(host));
    }
}

/// Draws the window of each tool that is open.
pub(crate) struct Windows<'a> {
    pub ctx: &'a egui::Context,
    pub t: &'static Strings,
    pub colors: &'a Palette,
}

impl Each for Windows<'_> {
    fn tool<T: Tool>(
        &mut self,
        wb: &mut Workbench,
        _command: CommandId,
        _reads: Reads,
        pick: fn(&mut Workbench) -> &mut T,
    ) {
        tool_window(wb, pick, self.ctx, self.t, self.colors);
    }
}

impl Workbench {
    /// Goes to each tool of the window.
    pub(crate) fn each_tool(&mut self, each: &mut impl Each) {
        crate::domains::understand::tools(self, each);
        crate::domains::everyday::tools(self, each);
        crate::domains::security::tools(self, each);
    }

    /// Opens a tool of its own window.
    pub(crate) fn show_tool<T: Tool>(&mut self, pick: fn(&mut Workbench) -> &mut T) {
        // Its state is taken out while it works: the window is its host.
        let mut state = std::mem::take(pick(self));
        state.show(self);
        *pick(self) = state;
    }

    /// Asks a tool to do something, the window as its host.
    pub(crate) fn with_tool<T: Default>(
        &mut self,
        pick: fn(&mut Workbench) -> &mut T,
        act: impl FnOnce(&mut T, &mut dyn Host),
    ) {
        let mut state = std::mem::take(pick(self));
        act(&mut state, self);
        *pick(self) = state;
    }
}

/// The window of a tool, when it is open.
fn tool_window<T: Tool>(
    wb: &mut Workbench,
    pick: fn(&mut Workbench) -> &mut T,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) {
    if !pick(wb).is_open() {
        return;
    }
    let mut state = std::mem::take(pick(wb));
    if let Some(read) = state.unread() {
        wb.say_unread(ctx, read);
    }
    let closed = state.window(wb, ctx, t, colors);
    // Not for another window, if this one drew nothing.
    vyron_panel::modal::not_read(ctx, None);
    *pick(wb) = state;
    if closed {
        wb.focus_editor = true;
    }
}
