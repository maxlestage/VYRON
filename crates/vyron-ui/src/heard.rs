//! The project of the window changes, or its files: who is told of it, and
//! what they do.
//!
//! [`LISTENERS`] is the whole list. What protects the person (the trust, the
//! online copies held, the agents) is not in it: `open_folder` and
//! `close_folder` call it by its name, whoever listens.

use crate::palette::Mode;
use crate::told::Told;
use crate::tool_host::{Each, Reads};
use crate::workbench::Workbench;
use std::collections::VecDeque;
use std::path::Path;
use vyron_core::CommandId;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_core::paths::real;
use vyron_event_bus::{Announced, Deed, Listener, Place, PlatformEvent, publish};
use vyron_extensions::Moment;
use vyron_panel::tool::Tool;
use vyron_tools::workflows::Start;

/// Who is told. None counts on another one having heard before it: in any
/// order, the window ends the same.
pub(crate) const LISTENERS: &[Listener<Workbench>] = &[
    Listener {
        name: "tools",
        hear: tools,
    },
    Listener {
        name: "studios",
        hear: studios,
    },
    Listener {
        name: "health",
        hear: health,
    },
    Listener {
        name: "meaning",
        hear: meaning,
    },
    Listener {
        name: "git",
        hear: git,
    },
    Listener {
        name: "documents",
        hear: documents,
    },
    Listener {
        name: "remotes",
        hear: remotes,
    },
    Listener {
        name: "explorer",
        hear: explorer,
    },
    Listener {
        name: "settings",
        hear: settings,
    },
    Listener {
        name: "preview",
        hear: preview,
    },
    Listener {
        name: "timeline",
        hear: timeline,
    },
    Listener {
        name: "languages",
        hear: languages,
    },
    Listener {
        name: "links",
        hear: links,
    },
    Listener {
        name: "neovim",
        hear: neovim,
    },
    Listener {
        name: "workspaces",
        hear: workspaces,
    },
    Listener {
        name: "project",
        hear: project,
    },
    Listener {
        name: "running",
        hear: running,
    },
    Listener {
        name: "assistant",
        hear: assistant,
    },
    Listener {
        name: "workflows",
        hear: workflows,
    },
    Listener {
        name: "extensions",
        hear: extensions,
    },
];

/// What the window said of its project.
pub(crate) struct Heard {
    announced: Announced,
    pub(crate) listeners: &'static [Listener<Workbench>],
    /// Said while another event was being told: told after it, so that all
    /// hear them in the same order.
    waiting: VecDeque<PlatformEvent>,
    telling: bool,
    /// What was left open, by its command, to be read again in the project
    /// open: one at each image, for the window not to wait for them all.
    again: VecDeque<CommandId>,
    /// A tool is read again, and the person asked for nothing.
    by_itself: bool,
    /// What was stopped with the project left, or goes on for it, to be said.
    stopped: Option<String>,
    /// The project is left for another one, and not only closed.
    another: bool,
    /// The files changed, and what follows.
    pub(crate) told: Told,
}

impl Heard {
    /// Whether something open is still to be read, or files to be told.
    pub(crate) fn is_busy(&self) -> bool {
        !self.again.is_empty() || self.told.is_busy()
    }

    /// Whether an event is being told.
    pub(crate) fn is_telling(&self) -> bool {
        self.telling
    }

    /// Whether the project being left is left for another one.
    pub(crate) fn goes_to_another(&self) -> bool {
        self.another
    }

    /// Whether a tool is read again by itself, and not for the person.
    pub(crate) fn by_itself(&self) -> bool {
        self.by_itself
    }

    /// Has what `command` opens read at one of the next images.
    fn read_again(&mut self, command: CommandId) {
        if !self.again.contains(&command) {
            self.again.push_back(command);
        }
    }
}

impl Default for Heard {
    fn default() -> Self {
        Self {
            announced: Announced::default(),
            listeners: LISTENERS,
            waiting: VecDeque::new(),
            telling: false,
            again: VecDeque::new(),
            by_itself: false,
            stopped: None,
            another: false,
            told: Told::default(),
        }
    }
}

impl Workbench {
    /// The window is about to go to `next`, or to no folder: the project
    /// open, still there, is said to be left. Nothing when it is `next`.
    pub(crate) fn say_left(&mut self, next: Option<&Path>) {
        if let Some(event) = self.heard.announced.leaving(next) {
            // Not read yet, they are read in the next one.
            self.heard.again.clear();
            self.heard.another = next.is_some();
            self.announce(event);
        }
    }

    /// `folder` is open, its trust known and its settings read.
    pub(crate) fn say_opened(&mut self, folder: &Path) {
        let place = self.place(folder);
        if let Some(event) = self.heard.announced.entered(place) {
            self.announce(event);
        }
    }

    /// The person trusted the folder open: that is already kept.
    pub(crate) fn say_trusted(&mut self, folder: &Path) {
        let place = self.place(folder);
        self.announce(PlatformEvent::FolderTrusted(place));
    }

    fn place(&self, folder: &Path) -> Place {
        let known = self.identity_of(folder).now().flatten();
        Place {
            folder: folder.to_path_buf(),
            id: known.map(|project| project.id),
        }
    }

    pub(crate) fn announce(&mut self, event: PlatformEvent) {
        self.heard.waiting.push_back(event);
        if self.heard.telling {
            return;
        }
        self.heard.telling = true;
        while let Some(event) = self.heard.waiting.pop_front() {
            for trouble in publish(self, self.heard.listeners, &event) {
                let event = in_short(&event);
                tracing::warn!("{} heard {event}: {:?}", trouble.listener, trouble.why);
            }
        }
        self.heard.telling = false;
    }

    /// The person did it themselves, and it is over.
    pub(crate) fn say_done(&mut self, deed: Deed) {
        self.announce(PlatformEvent::PersonDid(deed));
    }

    /// Whether the project stays as it is: it is changing, and those told of it
    /// would end in two projects. Only the person chooses it.
    pub(crate) fn keeps_project(&self) -> bool {
        if self.heard.telling {
            tracing::warn!("the project cannot change while its change is told");
        }
        self.heard.telling
    }

    /// No project is open any more: each tool whose window is still open
    /// says so, its own way.
    pub(crate) fn tools_without_project(&mut self) {
        self.heard.by_itself = true;
        self.each_tool(&mut ReadsAgain(None));
        if self.understand.health.open {
            self.show_health();
        }
        self.heard.by_itself = false;
    }

    /// Says what was stopped with the project left, then reads one of what
    /// was left open, if any waits.
    pub(crate) fn heard_poll(&mut self) {
        // Not before: the opening of the next project says things too.
        if let Some(text) = self.heard.stopped.take() {
            self.say(Level::Info, text);
        }
        if self.heard.again.is_empty() {
            return;
        }
        // An online project does not know at once what it has.
        let ready = |c: &CommandId| !self.online_still_looks(*c);
        let Some(at) = self.heard.again.iter().position(ready) else {
            return;
        };
        if let Some(command) = self.heard.again.remove(at) {
            self.heard.by_itself = true;
            self.read_open(command);
            self.heard.by_itself = false;
        }
        if !self.heard.again.is_empty() {
            self.waker()();
        }
    }

    /// Why what `command` opens was closed: its window goes, and the person
    /// asked for nothing.
    fn say_closed(&mut self, command: CommandId, why: &str) {
        let name = self.strings().command(command);
        self.say(Level::Warn, format!("{name} · {why}"));
    }

    /// Reads what `command` opens in the project open, if it is still open.
    fn read_open(&mut self, command: CommandId) {
        match command {
            CommandId::ShowProjectHealth if self.understand.health.open => self.show_health(),
            CommandId::ShowGitHistory if self.git.history.open => {
                match self.online_lacks(command) {
                    Some(why) => {
                        self.git.history.open = false;
                        self.say_closed(command, &why);
                    }
                    None => self.show_git_history(),
                }
            }
            CommandId::ShowWorkspaces if self.project.workspaces.open => {
                self.project.workspaces.error = None;
                self.workspaces_refresh();
            }
            CommandId::ShowTours => self.tours_enter(),
            CommandId::ShowDatabaseStudio if self.studios.database.open => {
                self.run_studios(command);
            }
            CommandId::ShowModelStudio if self.studios.model.open => {
                self.run_studios(command);
            }
            CommandId::ShowGameStudio if self.studios.game.open => {
                self.run_studios(command);
            }
            _ => self.each_tool(&mut ReadsAgain(Some(command))),
        }
    }
}

/// An event for the log: never the names of ten thousand files.
fn in_short(event: &PlatformEvent) -> String {
    match event {
        PlatformEvent::FilesChanged(changes) => {
            let (files, under) = (changes.files.len(), changes.under.len());
            format!(
                "FilesChanged({:?}, {files} files, {under} folders)",
                changes.by
            )
        }
        event => format!("{event:?}"),
    }
}

// ── The tools in their own windows ──────────────────────────────────────

/// Each tool leaves a project, its window open or not. Kept with it: what is
/// stopped, and what goes on, for the person to know.
struct Leaves<'a> {
    left: &'a Path,
    stopped: Vec<String>,
    goes_on: Vec<String>,
}

impl Leaves<'_> {
    fn of(left: &Path) -> Leaves<'_> {
        Leaves {
            left,
            stopped: Vec::new(),
            goes_on: Vec::new(),
        }
    }
}

impl Each for Leaves<'_> {
    fn tool<T: Tool>(
        &mut self,
        wb: &mut Workbench,
        _command: CommandId,
        _reads: Reads,
        pick: fn(&mut Workbench) -> &mut T,
    ) {
        let t = wb.strings();
        wb.with_tool(pick, |tool, host| {
            // What is finished is still that of the project left.
            tool.poll(host);
            let at_work = tool.at_work(t);
            tool.leave(host, self.left);
            match tool.away(self.left) {
                Some(goes_on) => self.goes_on.push(goes_on),
                None => self.stopped.extend(at_work),
            }
        });
    }
}

/// Each tool whose window is open, and that reads the project, is to read the
/// one open; `history`, only those that read its past.
struct WantsAgain {
    history: bool,
}

impl Each for WantsAgain {
    fn tool<T: Tool>(
        &mut self,
        wb: &mut Workbench,
        command: CommandId,
        reads: Reads,
        pick: fn(&mut Workbench) -> &mut T,
    ) {
        let its = match reads {
            Reads::Nothing => false,
            Reads::Files => !self.history,
            Reads::Git => true,
        };
        if its && pick(wb).is_open() {
            wb.heard.read_again(command);
        }
    }
}

/// The tool of a command, or each of them, reads the project open if its
/// window still is.
struct ReadsAgain(Option<CommandId>);

impl Each for ReadsAgain {
    fn tool<T: Tool>(
        &mut self,
        wb: &mut Workbench,
        command: CommandId,
        reads: Reads,
        pick: fn(&mut Workbench) -> &mut T,
    ) {
        let its = self.0.is_none_or(|asked| asked == command);
        if !its || reads == Reads::Nothing || !pick(wb).is_open() {
            return;
        }
        // An online project may not have what it reads. Nothing is proposed:
        // the person asked for nothing.
        match wb.online_lacks(command) {
            Some(why) => {
                pick(wb).close();
                wb.say_closed(command, &why);
            }
            None => wb.show_tool(pick),
        }
    }
}

/// Each tool that reads the history lets go of what it read without Git. The
/// others were not kept from anything: a log followed goes on.
struct LeavesHistory<'a>(&'a Path);

impl Each for LeavesHistory<'_> {
    fn tool<T: Tool>(
        &mut self,
        wb: &mut Workbench,
        command: CommandId,
        reads: Reads,
        pick: fn(&mut Workbench) -> &mut T,
    ) {
        if reads == Reads::Git {
            Leaves::of(self.0).tool(wb, command, reads, pick);
        }
    }
}

fn tools(wb: &mut Workbench, event: &PlatformEvent) {
    match event {
        PlatformEvent::ProjectClosed(place) => {
            let mut leaves = Leaves::of(&place.folder);
            wb.each_tool(&mut leaves);
            let t = wb.strings();
            let told = [
                (t.stopped_with_project, leaves.stopped),
                (t.goes_on, leaves.goes_on),
            ];
            let told = told.iter().filter(|(_, what)| !what.is_empty());
            let told: Vec<_> = told
                .map(|(text, what)| fill(text, &[&what.join(", ")]))
                .collect();
            if !told.is_empty() {
                let name = vyron_core::paths::name_of(&place.folder);
                wb.heard.stopped = Some(fill(t.in_project, &[&name, &told.join(" · ")]));
            }
        }
        PlatformEvent::ProjectOpened(_) => wb.each_tool(&mut WantsAgain { history: false }),
        PlatformEvent::FolderTrusted(place) => {
            wb.each_tool(&mut LeavesHistory(&place.folder));
            wb.each_tool(&mut WantsAgain { history: true });
        }
        // Only those that show one file. For those that read the whole
        // project it is too dear; each reads again after its own writing.
        PlatformEvent::FilesChanged(changes) => {
            let shown = &wb.everyday;
            if shown.hex.path.is_some() || shown.data_viewer.path.is_some() {
                wb.heard.told.viewers.push(changes.clone());
            }
        }
        PlatformEvent::PersonDid(_) => {}
    }
}

// ── The other parts ─────────────────────────────────────────────────────

fn studios(wb: &mut Workbench, event: &PlatformEvent) {
    match event {
        PlatformEvent::ProjectClosed(place) => {
            wb.studios_poll();
            wb.studios.database.leave();
            wb.studios.model.leave(&place.folder);
            wb.studios.game.leave();
        }
        PlatformEvent::ProjectOpened(_) => {
            for (open, command) in [
                (wb.studios.database.open, CommandId::ShowDatabaseStudio),
                (wb.studios.model.open, CommandId::ShowModelStudio),
                (wb.studios.game.open, CommandId::ShowGameStudio),
            ] {
                if open {
                    wb.heard.read_again(command);
                }
            }
        }
        PlatformEvent::FolderTrusted(_)
        | PlatformEvent::FilesChanged(_)
        | PlatformEvent::PersonDid(_) => {}
    }
}

/// Its reading is stopped by `leave_health`: what is told of the days of a
/// project must never come from another one.
fn health(wb: &mut Workbench, event: &PlatformEvent) {
    match event {
        PlatformEvent::ProjectClosed(_) => {}
        PlatformEvent::ProjectOpened(_) if wb.understand.health.open => {
            wb.heard.read_again(CommandId::ShowProjectHealth);
        }
        PlatformEvent::ProjectOpened(_) => {}
        // It was read without Git: a better grade than the real one.
        PlatformEvent::FolderTrusted(place) => {
            if wb.understand.health.root.as_ref() == Some(&place.folder) {
                wb.read_health();
            }
        }
        // It is read when it is asked for: it looks at the whole project.
        PlatformEvent::FilesChanged(_) | PlatformEvent::PersonDid(_) => {}
    }
}

fn meaning(wb: &mut Workbench, event: &PlatformEvent) {
    let open = wb.understand.meaning.open;
    match event {
        PlatformEvent::ProjectClosed(_) => {
            wb.understand.meaning = Default::default();
            wb.understand.meaning.open = open;
        }
        PlatformEvent::ProjectOpened(_) if open => wb.show_meaning(),
        PlatformEvent::ProjectOpened(_)
        | PlatformEvent::FolderTrusted(_)
        | PlatformEvent::FilesChanged(_)
        | PlatformEvent::PersonDid(_) => {}
    }
}

fn git(wb: &mut Workbench, event: &PlatformEvent) {
    match event {
        PlatformEvent::ProjectClosed(place) => {
            wb.git_leave(&place.folder);
            wb.git_history_leave();
        }
        PlatformEvent::ProjectOpened(place) => {
            wb.git_enter(&place.folder);
            git_history(wb);
        }
        PlatformEvent::FolderTrusted(_) => git_history(wb),
        PlatformEvent::FilesChanged(_) => wb.git_refresh(),
        PlatformEvent::PersonDid(_) => {}
    }
}

/// Its commits are read, if its window is open.
fn git_history(wb: &mut Workbench) {
    if wb.git.history.open {
        wb.heard.read_again(CommandId::ShowGitHistory);
    }
}

fn workspaces(wb: &mut Workbench, event: &PlatformEvent) {
    match event {
        PlatformEvent::ProjectClosed(place) => wb.workspaces_leave(&place.folder),
        PlatformEvent::ProjectOpened(_) | PlatformEvent::FolderTrusted(_) => {
            if !wb.project.workspaces.open {
                return;
            }
            if wb.is_online() {
                // An online project has none: the command says why.
                wb.project.workspaces.open = false;
                return;
            }
            wb.heard.read_again(CommandId::ShowWorkspaces);
        }
        PlatformEvent::FilesChanged(_) | PlatformEvent::PersonDid(_) => {}
    }
}

/// Its files, its search, its tours, and the lists of the palette.
fn project(wb: &mut Workbench, event: &PlatformEvent) {
    match event {
        PlatformEvent::ProjectClosed(place) => {
            wb.project.files.leave();
            wb.project.search.leave();
            wb.tours_leave(&place.folder);
            let its = |mode: Mode| {
                matches!(
                    mode,
                    Mode::Files
                        | Mode::Tasks
                        | Mode::ProjectSymbols
                        | Mode::Branches
                        | Mode::NewBranch
                        | Mode::MergeBranch
                        | Mode::DeleteBranch
                        | Mode::Stash
                        | Mode::Stashes
                        | Mode::CompareWith
                )
            };
            wb.app.palette.take_if(|palette| its(palette.mode));
        }
        PlatformEvent::ProjectOpened(place) if wb.tours_wait(&place.folder) => {
            wb.heard.read_again(CommandId::ShowTours);
        }
        PlatformEvent::FilesChanged(changes) => wb.project_follow(changes),
        PlatformEvent::ProjectOpened(_)
        | PlatformEvent::FolderTrusted(_)
        | PlatformEvent::PersonDid(_) => {}
    }
}

/// The tasks and the requests; the terminals stay, each in its folder.
fn running(wb: &mut Workbench, event: &PlatformEvent) {
    match event {
        PlatformEvent::ProjectClosed(_) => {
            wb.running.tasks = Default::default();
            wb.running.kits.forget();
            wb.running.http.leave();
        }
        PlatformEvent::ProjectOpened(_)
        | PlatformEvent::FolderTrusted(_)
        | PlatformEvent::FilesChanged(_)
        | PlatformEvent::PersonDid(_) => {}
    }
}

/// What a model writes for the project; the conversation is the person's.
fn assistant(wb: &mut Workbench, event: &PlatformEvent) {
    match event {
        PlatformEvent::ProjectClosed(_) => {
            wb.ai.tools.commit = None;
            wb.ai.tools.commit_reading = None;
            wb.ai.tools.commit_sent.clear();
            wb.ai.tools.review = crate::ai_tools::ReviewState {
                open: wb.ai.tools.review.open,
                ..Default::default()
            };
            wb.gathering_leave();
        }
        PlatformEvent::ProjectOpened(_) if wb.ai.tools.review.open => wb.show_ai_review(),
        PlatformEvent::ProjectOpened(_)
        | PlatformEvent::FolderTrusted(_)
        | PlatformEvent::FilesChanged(_)
        | PlatformEvent::PersonDid(_) => {}
    }
}

/// Those that start by themselves: only noted here. Whether the folder is
/// trusted, and what starts, is looked at after.
fn workflows(wb: &mut Workbench, event: &PlatformEvent) {
    match event {
        PlatformEvent::PersonDid(deed) => {
            let why = match deed {
                Deed::Saved(file) => {
                    let root = wb.explorer.tree.as_ref().map(|tree| real(tree.root()));
                    if !root.is_some_and(|root| file.starts_with(root)) {
                        return;
                    }
                    Start::Save
                }
                Deed::Committed(_) => Start::Commit,
                Deed::Opened(_) => return,
            };
            wb.understand.workflows.person_did(why);
        }
        PlatformEvent::ProjectOpened(_)
        | PlatformEvent::ProjectClosed(_)
        | PlatformEvent::FolderTrusted(_)
        | PlatformEvent::FilesChanged(_) => {}
    }
}

/// The commands of extensions that run by themselves: only noted here.
fn extensions(wb: &mut Workbench, event: &PlatformEvent) {
    match event {
        PlatformEvent::PersonDid(Deed::Opened(file)) => wb.extensions_told(Moment::Open, file),
        PlatformEvent::PersonDid(Deed::Saved(file)) => wb.extensions_told(Moment::Save, file),
        PlatformEvent::PersonDid(Deed::Committed(_))
        | PlatformEvent::ProjectOpened(_)
        | PlatformEvent::ProjectClosed(_)
        | PlatformEvent::FolderTrusted(_)
        | PlatformEvent::FilesChanged(_) => {}
    }
}

// ── What shows the files ────────────────────────────────────────────────
//
// The project itself changes nothing to them: `open_folder` reads its
// explorer and its settings, and the documents stay.

/// The files open in a tab; those of folders where anything may have changed
/// are looked at with the others, at this image.
fn documents(wb: &mut Workbench, event: &PlatformEvent) {
    match event {
        PlatformEvent::FilesChanged(changes) => {
            if !changes.under.is_empty() {
                wb.check_disk_soon();
            }
            wb.heard.told.documents.push(changes.clone());
        }
        PlatformEvent::ProjectOpened(_)
        | PlatformEvent::ProjectClosed(_)
        | PlatformEvent::FolderTrusted(_)
        | PlatformEvent::PersonDid(_) => {}
    }
}

fn explorer(wb: &mut Workbench, event: &PlatformEvent) {
    match event {
        PlatformEvent::FilesChanged(changes) => wb.explorer_follow(changes),
        PlatformEvent::ProjectOpened(_)
        | PlatformEvent::ProjectClosed(_)
        | PlatformEvent::FolderTrusted(_)
        | PlatformEvent::PersonDid(_) => {}
    }
}

fn settings(wb: &mut Workbench, event: &PlatformEvent) {
    match event {
        PlatformEvent::FilesChanged(changes) => wb.heard.told.settings.push(changes.clone()),
        PlatformEvent::ProjectOpened(_)
        | PlatformEvent::ProjectClosed(_)
        | PlatformEvent::FolderTrusted(_)
        | PlatformEvent::PersonDid(_) => {}
    }
}

/// The pages of the Live Preview; it looks itself at a folder where anything
/// may have changed.
fn preview(wb: &mut Workbench, event: &PlatformEvent) {
    match event {
        PlatformEvent::FilesChanged(changes) if wb.files.live.is_some() => {
            wb.heard.told.preview.push(changes.clone());
        }
        PlatformEvent::FilesChanged(_)
        | PlatformEvent::ProjectOpened(_)
        | PlatformEvent::ProjectClosed(_)
        | PlatformEvent::FolderTrusted(_)
        | PlatformEvent::PersonDid(_) => {}
    }
}

/// The versions of the file shown, whatever its project.
fn timeline(wb: &mut Workbench, event: &PlatformEvent) {
    match event {
        PlatformEvent::FilesChanged(changes) => {
            let shown = &mut wb.understand.timeline;
            let its = |path: &Path| changes.names(path) || changes.may_reach(path);
            if shown.path.as_deref().is_some_and(its) {
                shown.follow();
            }
        }
        PlatformEvent::ProjectOpened(_)
        | PlatformEvent::ProjectClosed(_)
        | PlatformEvent::FolderTrusted(_)
        | PlatformEvent::PersonDid(_) => {}
    }
}

/// The language servers, which know the files of their folder.
fn languages(wb: &mut Workbench, event: &PlatformEvent) {
    match event {
        PlatformEvent::FilesChanged(changes) => wb.lsp_files_changed(changes),
        PlatformEvent::ProjectOpened(_)
        | PlatformEvent::ProjectClosed(_)
        | PlatformEvent::FolderTrusted(_)
        | PlatformEvent::PersonDid(_) => {}
    }
}

/// The links of the notes: their files may have come, or gone.
fn links(wb: &mut Workbench, event: &PlatformEvent) {
    match event {
        PlatformEvent::FilesChanged(_) => wb.editing.md_links.checked.clear(),
        PlatformEvent::ProjectOpened(_)
        | PlatformEvent::ProjectClosed(_)
        | PlatformEvent::FolderTrusted(_)
        | PlatformEvent::PersonDid(_) => {}
    }
}

/// The other computers: what is written here goes there.
fn remotes(wb: &mut Workbench, event: &PlatformEvent) {
    match event {
        PlatformEvent::FilesChanged(changes) => wb.ssh_follow(changes),
        PlatformEvent::ProjectOpened(_)
        | PlatformEvent::ProjectClosed(_)
        | PlatformEvent::FolderTrusted(_)
        | PlatformEvent::PersonDid(_) => {}
    }
}

/// The files that Neovim holds.
fn neovim(wb: &mut Workbench, event: &PlatformEvent) {
    match event {
        PlatformEvent::FilesChanged(_) => wb.nvim_look_again(),
        PlatformEvent::ProjectOpened(_)
        | PlatformEvent::ProjectClosed(_)
        | PlatformEvent::FolderTrusted(_)
        | PlatformEvent::PersonDid(_) => {}
    }
}

#[cfg(test)]
mod tests;
