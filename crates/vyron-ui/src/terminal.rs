//! The terminal of the bottom panel: shells in tabs, drawn cell by cell
//! with the colors of the theme, the keyboard sent as programs expect it,
//! the mouse for selecting, scrolling and opening what the text names.

use crate::chrome::icon_button;
use crate::domains::ssh::Held;
use crate::icons;
use crate::look::{MONO_ITALIC_FAMILY, Palette, mix};
use crate::workbench::{BottomView, Workbench};
use egui::{
    CursorIcon, Event, EventFilter, FontFamily, FontId, Frame, Id, Key, Margin, Modifiers,
    PointerButton, Pos2, Rect, RichText, Sense, Stroke, Ui, pos2, vec2,
};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::Duration;
use vyron_container::Run as Inside;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_core::process::Ended;
pub use vyron_panels::terminal::*;
use vyron_panels::terminal_look::{self, Look};
use vyron_platform_core::TaskId;
use vyron_terminal::engine::selection::{Selection, SelectionType};
use vyron_terminal::engine::term::TermMode;
use vyron_terminal::keys::{self, Mods};
use vyron_terminal::links::Link;
use vyron_terminal::shells::{self, Shell};
use vyron_terminal::{Notice, Search, Session, Size};
use vyron_understand::journal::{End, How};
use vyron_understand::observatory::duration;

impl Workbench {
    pub(crate) fn terminal_folder(&self) -> Option<PathBuf> {
        self.explorer
            .tree
            .as_ref()
            .map(|t| t.root().to_path_buf())
            .or_else(|| directories::UserDirs::new().map(|u| u.home_dir().to_path_buf()))
    }

    /// Shows the terminal and gives it the keyboard; opens one if there is
    /// none.
    pub(crate) fn show_terminal(&mut self) {
        self.layout.bottom = BottomView::Terminal;
        if !self.config.settings.layout.bottom_panel {
            self.change_settings(|s| s.layout.bottom_panel = true);
        }
        if self.running.terminal.tabs.is_empty() {
            self.terminal_new();
        }
        self.running.terminal.focus = true;
    }

    /// The same, and it is on the computer of the project open: a line must
    /// not go to another one.
    pub(crate) fn show_terminal_of_the_project(&mut self) {
        self.show_terminal();
        let t = &self.running.terminal;
        let shown = t.tabs.get(t.active);
        if shown.is_some_and(|tab| !self.is_where_we_are(tab)) {
            self.terminal_new();
        }
    }

    /// Opens another terminal.
    pub(crate) fn terminal_new(&mut self) {
        let folder = self.terminal_folder();
        self.terminal_open(folder);
    }

    /// The shell of new terminals, from the preferences; the system's when
    /// none is set.
    pub(crate) fn default_shell(&self) -> Option<Shell> {
        let program = self.config.settings.terminal.shell.trim();
        if program.is_empty() {
            return None;
        }
        let known = installed_shells()
            .iter()
            .find(|s| s.program == program || shells::program_name(&s.program) == program);
        Some(Shell {
            name: known.map_or_else(|| shells::program_name(program), |s| s.name.clone()),
            program: program.to_owned(),
            args: self.config.settings.terminal.args.clone(),
        })
    }

    /// The terminals to find again at the next launch; not those of tasks,
    /// run again on demand.
    pub(crate) fn terminal_session(&self) -> Vec<vyron_settings::OpenTerminal> {
        let t = &self.running.terminal;
        let default = self.default_shell();
        // Those of another computer, or of a container, start again when the
        // person asks.
        t.tabs
            .iter()
            .enumerate()
            .filter(|(_, tab)| tab.task.is_none() && tab.there.is_none() && tab.inside.is_none())
            .map(|(i, tab)| {
                let shell = tab.shell.as_ref().filter(|s| Some(*s) != default.as_ref());
                vyron_settings::OpenTerminal {
                    directory: tab.directory.clone(),
                    name: tab.label.clone(),
                    shell: shell.map(|s| s.program.clone()),
                    args: shell.map(|s| s.args.clone()).unwrap_or_default(),
                    shown: i == t.active,
                    beside: t.split == Some(i),
                    ..Default::default()
                }
            })
            .collect()
    }

    /// Opens again the terminals of a session, when there are none: their
    /// shells start once they are shown.
    pub(crate) fn restore_terminals(&mut self, saved: &[vyron_settings::OpenTerminal]) {
        if saved.is_empty() || !self.running.terminal.tabs.is_empty() {
            return;
        }
        let default = self.default_shell();
        for open in saved {
            let mut tab = Tab::new(open.directory.clone().filter(|d| d.is_dir()));
            tab.label = open.name.clone();
            tab.shell = match &open.shell {
                Some(program) => Some(Shell {
                    name: installed_shells()
                        .iter()
                        .find(|s| s.program == *program)
                        .map_or_else(|| shells::program_name(program), |s| s.name.clone()),
                    program: program.clone(),
                    args: open.args.clone(),
                }),
                None => default.clone(),
            };
            self.running.terminal.tabs.push(tab);
        }
        let t = &mut self.running.terminal;
        t.active = saved.iter().position(|o| o.shown).unwrap_or(0);
        t.shown = t.active;
        t.split = saved
            .iter()
            .position(|o| o.beside)
            .filter(|&i| i != t.active);
        t.closed = false;
        // The panel shows them, if it is open.
        self.layout.bottom = BottomView::Terminal;
    }

    /// Opens the whole text of the terminal shown, history included, in a
    /// new tab, where it can be searched, edited and saved.
    pub(crate) fn terminal_output_to_editor(&mut self) {
        let t = &self.running.terminal;
        let Some(session) = t.tabs.get(t.active).and_then(|tab| tab.session.as_ref()) else {
            return;
        };
        let text = session.all_text();
        let lines: Vec<&str> = text.lines().map(str::trim_end).collect();
        let end = lines
            .iter()
            .rposition(|l| !l.is_empty())
            .map_or(0, |i| i + 1);
        let text = lines[..end].join("\n") + "\n";
        self.open_scratch(&text, vyron_core::Language::PlainText);
    }

    /// Opens a terminal with another shell than the usual.
    pub(crate) fn terminal_new_with(&mut self, shell: Shell) {
        // A shell of this computer does not work in the copy of a folder of
        // another one: what it would change there would go nowhere.
        let folder = match self.ssh.project() {
            Some(_) => directories::UserDirs::new().map(|u| u.home_dir().to_path_buf()),
            None => self.terminal_folder(),
        };
        self.terminal_open(folder);
        if let Some(tab) = self.running.terminal.tabs.last_mut() {
            // One the person picks is of this computer.
            tab.inside = None;
            tab.shell = Some(shell);
        }
    }

    /// What runs in the container of the project, when this folder is of one
    /// that was joined.
    fn in_container(&self, folder: Option<&Path>) -> Option<Inside> {
        Inside::new(self.running.rooms.of(folder?)?, folder?)
    }

    /// The container may have been made again since: the terminal shown goes
    /// in the one there is.
    fn terminal_joins_again(&mut self) {
        let t = &self.running.terminal;
        let Some(tab) = t.tabs.get(t.active).filter(|tab| tab.inside.is_some()) else {
            return;
        };
        let run = self.in_container(tab.directory.as_deref());
        let t = &mut self.running.terminal;
        if let (Some(run), Some(tab)) = (run, t.tabs.get_mut(t.active)) {
            tab.goes_in(run, false);
        }
    }

    /// Opens another terminal in a folder.
    pub(crate) fn terminal_new_in(&mut self, folder: PathBuf) {
        self.terminal_open(Some(folder));
    }

    fn terminal_open(&mut self, folder: Option<PathBuf>) {
        let there = folder.as_deref().and_then(|f| self.ssh_there(f));
        if there.is_none() && folder.as_ref().is_some_and(|f| self.is_ssh_folder(f)) {
            let t = self.strings();
            self.say(Level::Info, t.ss_term_closed.to_owned());
            let terminal = &mut self.running.terminal;
            terminal.closed = terminal.tabs.is_empty();
            return;
        }
        let inside = self.in_container(folder.as_deref().filter(|_| there.is_none()));
        let mut tab = Tab::new(folder);
        tab.shell = self.default_shell().filter(|_| there.is_none());
        tab.there = there;
        if let Some(run) = inside {
            tab.goes_in(run, false);
        }
        self.running.terminal.tabs.push(tab);
        self.running.terminal.active = self.running.terminal.tabs.len() - 1;
        self.running.terminal.closed = false;
        self.layout.bottom = BottomView::Terminal;
        if !self.config.settings.layout.bottom_panel {
            self.change_settings(|s| s.layout.bottom_panel = true);
        }
        self.running.terminal.focus = true;
    }

    /// Runs a task in a terminal of its own, in the folder of the project:
    /// the terminal of its last run, if still there, is replaced. False,
    /// and nothing runs, while the folder is not trusted: the tasks, the
    /// lenses and the studios all come through here.
    pub(crate) fn terminal_task(&mut self, title: String, command: String) -> bool {
        self.terminal_task_in(self.terminal_folder(), title, &[&command])
    }

    /// The same in a folder, for commands that go on while they succeed.
    pub(crate) fn terminal_task_in(
        &mut self,
        folder: Option<PathBuf>,
        title: String,
        commands: &[&str],
    ) -> bool {
        let inside = self.in_container(folder.as_deref());
        self.task_in_a_tab(folder, title, commands, inside)
    }

    /// The same, on this computer whatever container the project has: what
    /// installs its tools.
    pub(crate) fn terminal_task_here(
        &mut self,
        folder: Option<PathBuf>,
        title: String,
        commands: &[&str],
    ) -> bool {
        self.task_in_a_tab(folder, title, commands, None)
    }

    fn task_in_a_tab(
        &mut self,
        folder: Option<PathBuf>,
        title: String,
        commands: &[&str],
        inside: Option<Inside>,
    ) -> bool {
        if folder.as_ref().is_some_and(|f| !self.may_run_in(f)) {
            return false;
        }
        let mut tab = Tab::new(folder);
        tab.shell = self.default_shell();
        if let Some(run) = inside {
            tab.goes_in(run, true);
        }
        if let Some(why) = self.why_elsewhere(&tab) {
            self.say(Level::Warn, why);
            return false;
        }
        let command = shells::in_turn(tab.shell.as_ref(), commands.iter().copied());
        if tab.run_task(title, command) {
            // Now, in sight or not: the leave was given for now.
            let size = self.running.terminal.size.unwrap_or(FIRST);
            start_tab(&mut tab, size, self.waker());
            tab.run = TaskId::random().ok().map(|id| id.to_string());
        }
        let t = &mut self.running.terminal;
        // The `build` of another project is another task.
        let same = |x: &Tab| x.task == tab.task && x.directory == tab.directory;
        match t.tabs.iter().position(same) {
            Some(i) => {
                t.tabs[i] = tab;
                t.active = i;
            }
            None => {
                t.tabs.push(tab);
                t.active = t.tabs.len() - 1;
            }
        }
        t.closed = false;
        self.layout.bottom = BottomView::Terminal;
        if !self.config.settings.layout.bottom_panel {
            self.change_settings(|s| s.layout.bottom_panel = true);
        }
        self.running.terminal.focus = true;
        true
    }

    /// Why the shell of a terminal would not work in its folder; none when it
    /// does.
    fn why_elsewhere(&self, tab: &Tab) -> Option<String> {
        if tab.stays_in_its_folder() {
            return None;
        }
        self.strings().no_shell_in(tab.directory.as_deref()?)
    }

    /// Opens the search bar of the terminal, or gives it the keyboard.
    pub(crate) fn terminal_find(&mut self) {
        let find = self
            .running
            .terminal
            .find
            .get_or_insert_with(TermFind::default);
        find.focus = true;
    }

    /// Starts naming a terminal tab, in its place in the head of the panel.
    pub(crate) fn terminal_rename(&mut self, index: usize) {
        let t = &mut self.running.terminal;
        let Some(tab) = t.tabs.get(index) else {
            return;
        };
        t.renaming = Some((index, tab.name()));
        t.rename_focus = true;
        t.focus = false;
    }

    /// Gives a terminal tab its name; an empty one gives back the name of
    /// its program.
    pub(crate) fn terminal_set_name(&mut self, index: usize, name: &str) {
        if let Some(tab) = self.running.terminal.tabs.get_mut(index) {
            let name = name.trim();
            tab.label = (!name.is_empty()).then(|| name.to_owned());
        }
    }

    /// Moves a terminal tab to another place, the one shown staying shown.
    pub fn terminal_move(&mut self, from: usize, to: usize) {
        let t = &mut self.running.terminal;
        if from == to || from >= t.tabs.len() || to >= t.tabs.len() {
            return;
        }
        let tab = t.tabs.remove(from);
        t.tabs.insert(to, tab);
        let place = |i: usize| {
            if i == from {
                to
            } else if from < i && i <= to {
                i - 1
            } else if to <= i && i < from {
                i + 1
            } else {
                i
            }
        };
        t.active = place(t.active);
        t.shown = place(t.shown);
        t.split = t.split.map(place);
    }

    /// Splits the terminal: another shell beside the one shown, in the
    /// same folder; again, the two are joined back into tabs.
    pub(crate) fn terminal_split(&mut self) {
        if self.running.terminal.tabs.is_empty() {
            self.show_terminal();
            return;
        }
        if self.running.terminal.split.take().is_some() {
            self.running.terminal.focus = true;
            return;
        }
        let beside = self.running.terminal.active;
        let folder = self.running.terminal.tabs[beside]
            .directory
            .clone()
            .or_else(|| self.terminal_folder());
        let shell = self.running.terminal.tabs[beside].shell.clone();
        let in_container = self.running.terminal.tabs[beside].inside.is_some();
        let before = self.running.terminal.tabs.len();
        self.terminal_open(folder);
        if self.running.terminal.tabs.len() == before {
            return;
        }
        // In a container, it has the shell of the person there already.
        if !in_container && let Some(tab) = self.running.terminal.tabs.last_mut() {
            tab.inside = None;
            tab.shell = shell;
        }
        self.running.terminal.split = Some(beside);
        self.running.terminal.shown = self.running.terminal.active;
    }

    /// Closes every terminal but one.
    pub(crate) fn terminal_close_others(&mut self, keep: usize) {
        if keep >= self.running.terminal.tabs.len() {
            return;
        }
        let tab = self.running.terminal.tabs.swap_remove(keep);
        self.running.terminal.tabs = vec![tab];
        self.running.terminal.active = 0;
        self.running.terminal.shown = 0;
        self.running.terminal.split = None;
        self.running.terminal.renaming = None;
        self.running.terminal.focus = true;
    }

    /// `Ctrl+\``: to the terminal, or back to the code when it already
    /// has the keyboard.
    pub(crate) fn terminal_toggle(&mut self) {
        let shown =
            self.config.settings.layout.bottom_panel && self.layout.bottom == BottomView::Terminal;
        if shown && self.running.terminal.focused {
            self.change_settings(|s| s.layout.bottom_panel = false);
            self.focus_editor = self.active.is_some();
        } else {
            self.show_terminal();
        }
    }

    /// Closes a terminal, and stops its shell.
    pub(crate) fn terminal_close(&mut self, index: usize) {
        if index >= self.running.terminal.tabs.len() {
            return;
        }
        self.running.terminal.tabs.remove(index);
        let t = &mut self.running.terminal;
        t.renaming = None;
        t.split = match t.split {
            Some(j) if j == index => None,
            Some(j) if j > index => Some(j - 1),
            other => other,
        };
        if t.shown > index {
            t.shown -= 1;
        }
        if t.active >= t.tabs.len() {
            t.active = t.tabs.len().saturating_sub(1);
        } else if t.active > index {
            t.active -= 1;
        }
        if t.tabs.is_empty() {
            t.closed = true;
            self.focus_editor = self.active.is_some();
        } else {
            t.focus = true;
        }
    }

    /// Empties the screen and the history of the terminal shown.
    pub(crate) fn terminal_clear(&mut self) {
        let t = &mut self.running.terminal;
        if let Some(s) = t.tabs.get(t.active).and_then(|tab| tab.session.as_ref()) {
            s.clear();
        }
        t.focus = true;
    }

    /// Sends the selected text, or the line of the caret, and runs it.
    pub(crate) fn terminal_run_selection(&mut self) {
        let Some(doc) = self.active_document() else {
            let t = self.strings();
            self.say(Level::Warn, t.term_nothing_to_run.to_owned());
            return;
        };
        let mut text = doc.buffer.selected_text();
        if text.is_empty() {
            let (line, _) = doc.buffer.caret_position();
            let rope = doc.buffer.rope();
            if line < rope.len_lines() {
                text = rope.line(line).to_string();
            }
        }
        let text = text.trim_end_matches(['\n', '\r']).to_owned();
        if text.trim().is_empty() {
            return;
        }
        // A line of a file is code of its folder, even once it is closed.
        let path = self.active_document().and_then(|d| d.path.clone());
        if path.as_ref().is_some_and(|p| self.ssh_there(p).is_some()) {
            self.terminal_run_there(text);
            return;
        }
        if path.is_some_and(|p| !self.may_run_in(&p)) {
            return;
        }
        self.terminal_run(text);
    }

    /// Shows the terminal and runs a command in it; false, and nothing
    /// runs, while the folder open is not trusted. What the person types in
    /// the terminal is theirs, and not concerned.
    pub(crate) fn terminal_run(&mut self, text: String) -> bool {
        let folder = self.terminal_folder();
        if folder.is_some_and(|f| !self.may_run_in(&f)) {
            return false;
        }
        self.show_terminal_of_the_project();
        let t = &self.running.terminal;
        let Some(tab) = t.tabs.get(t.active) else {
            return false;
        };
        // Its shell ended: a new one runs it, now. Kept for this one, it
        // would run whenever the shell is started again, long after.
        if tab.exited().is_some() {
            let folder = tab.directory.clone();
            self.terminal_open(folder);
        }
        let t = &self.running.terminal;
        let why = t.tabs.get(t.active).and_then(|tab| self.why_elsewhere(tab));
        if let Some(why) = why {
            self.say(Level::Warn, why);
            return false;
        }
        let t = &mut self.running.terminal;
        let Some(tab) = t.tabs.get_mut(t.active) else {
            return false;
        };
        match &tab.session {
            Some(s) if s.exited().is_none() => s.run_line(&text),
            _ => tab.run_when_ready(text),
        }
        true
    }

    /// Puts a command in the terminal shown, without running it: the person
    /// does, or not.
    pub(crate) fn terminal_type(&mut self, text: &str) {
        self.show_terminal_of_the_project();
        let t = &self.running.terminal;
        let ended = |tab: &Tab| tab.exited().is_some();
        if t.tabs.get(t.active).is_some_and(ended) {
            self.terminal_new();
        }
        let t = &mut self.running.terminal;
        if let Some(tab) = t.tabs.get_mut(t.active) {
            tab.write_when_safe(text);
        }
    }

    /// What a program of the terminal asked to copy, as the settings say:
    /// copied, asked about, or left.
    fn terminal_copy_asked(&mut self, ctx: &egui::Context, terminal: String, text: String) {
        use vyron_settings::ClipboardWrite;
        match self.config.settings.terminal.clipboard_write {
            ClipboardWrite::Always => self.terminal_copy(ctx, text),
            ClipboardWrite::Ask => {
                self.running.terminal.clipboard_ask = Some((terminal, text));
                ctx.request_repaint();
            }
            ClipboardWrite::Never => {}
        }
    }

    /// Puts what a program of the terminal copied in the clipboard.
    fn terminal_copy(&mut self, ctx: &egui::Context, text: String) {
        self.editing.clipboard.push(&text);
        ctx.copy_text(text);
    }

    /// The answer to a program that asked to copy: once, always, or not.
    pub(crate) fn terminal_clipboard_answer(
        &mut self,
        ctx: &egui::Context,
        copy: bool,
        always: bool,
    ) {
        let Some((_, text)) = self.running.terminal.clipboard_ask.take() else {
            return;
        };
        if always {
            self.change_settings(|s| {
                s.terminal.clipboard_write = vyron_settings::ClipboardWrite::Always;
            });
        }
        if copy {
            self.terminal_copy(ctx, text);
        }
    }

    /// What the terminal is dressed in: the theme the person chose for it, or
    /// that of VYRON.
    pub fn terminal_look(&self) -> Look {
        let name = &self.config.settings.terminal.theme;
        Look::asked(name, &self.config.themes, self.theme())
    }

    /// Reads what the shells reported.
    pub(crate) fn terminal_poll(&mut self, ctx: &egui::Context) {
        let palette = self.terminal_look().colors;
        let now = ctx.input(|i| i.time);
        let t = self.strings();
        let mut said = Vec::new();
        let mut copies = Vec::new();
        let mut given_up = false;
        let mut over = Vec::new();
        let mut built = Vec::new();
        for tab in &mut self.running.terminal.tabs {
            let name = tab.name();
            let Some(session) = &mut tab.session else {
                continue;
            };
            for notice in session.update(&palette) {
                match notice {
                    Notice::Title(title) => {
                        // Its shell gives one first: the person is let in.
                        if let Some(there) = &tab.there {
                            there.began.store(true, Ordering::Relaxed);
                        }
                        tab.title = Some(title);
                    }
                    Notice::ResetTitle => tab.title = None,
                    Notice::Copy(text) => copies.push((name.clone(), text)),
                    Notice::Bell => {
                        tab.bell = now;
                        ctx.request_repaint_after(std::time::Duration::from_millis(400));
                    }
                    Notice::Exited(code) => said.push(code),
                }
            }
            if tab.over().is_none()
                && let Some((ended, took)) = tab.ends().cloned()
            {
                let ended = &ended;
                let said = task_said(&name, ended, took, t);
                let end = journal_end(ended, took);
                let line = tab.task.clone().zip(tab.run.clone().zip(end));
                let exit = match ended {
                    Ended::Succeeded => Some(Some(0)),
                    Ended::Failed(code) => Some(*code),
                    // It did not say all it had to.
                    _ => None,
                };
                if let Some(((task, root), exit)) = tab.builds.take().zip(exit)
                    && let Some(session) = &tab.session
                {
                    let mut text = session.all_text();
                    if let Some(run) = &tab.inside {
                        text = run.of().text_here(&text);
                    }
                    built.push((task, root, text, (exit, took)));
                }
                over.extend(tab.directory.clone().map(|folder| (folder, said, line)));
            }
            match tab.send_waiting() {
                Sent::All => {}
                Sent::Waits => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(100));
                }
                Sent::GivenUp => given_up = true,
            }
        }
        for (folder, said, line) in over {
            if let Some((title, (run, end))) = line {
                self.journal_ended(&folder, &title, run, end);
            }
            vyron_panel::host::Host::run_over(self, &folder, said);
        }
        for (task, root, text, end) in built {
            self.with_tool(
                |w| &mut w.understand.build_center,
                |center, host| center.built_in_terminal(host, &task, &root, text, end),
            );
        }
        if given_up {
            let t = self.strings();
            self.say(Level::Warn, t.term_runs_each_line.to_owned());
        }
        if !said.is_empty() {
            ctx.request_repaint();
        }
        for (terminal, text) in copies {
            self.terminal_copy_asked(ctx, terminal, text);
        }
    }
}

/// The size of a terminal none was drawn before.
const FIRST: Size = Size {
    columns: 80,
    lines: 24,
    cell_width: 8,
    cell_height: 16,
};

/// Starts the shell of a tab that was not yet, unless something holds it.
fn start_shown(wb: &mut Workbench, index: usize, size: Size) -> Result<(), Held> {
    let waits = |tab: &Tab| tab.session.is_none() && tab.error.is_none();
    if !wb.running.terminal.tabs.get(index).is_some_and(waits) {
        return Ok(());
    }
    wb.ssh_terminal(index)?;
    let waker = wb.waker();
    // It may not have found its `ssh`.
    if let Some(tab) = wb.running.terminal.tabs.get_mut(index)
        && tab.error.is_none()
    {
        start_tab(tab, size, waker);
    }
    Ok(())
}

/// Starts the shell of a tab.
fn start_tab(tab: &mut Tab, size: Size, waker: impl Fn() + Send + Sync + 'static) {
    let session = Session::start(&tab.start(), size, waker);
    tab.started(session);
}

/// How a task ended, for the status bar. None when the person stopped it: they
/// know.
fn task_said(task: &str, ended: &Ended, took: Duration, t: &Strings) -> Option<(Level, String)> {
    let took = duration(t, took);
    match ended {
        Ended::Succeeded => Some((Level::Info, fill(t.run_done, &[&task, &took]))),
        Ended::Stopped => None,
        Ended::Failed(code) => {
            let code = code.map_or_else(|| "?".to_owned(), |c| c.to_string());
            let said = fill(t.run_failed, &[&task, &code, &took]);
            Some((Level::Warn, said))
        }
        Ended::TimedOut | Ended::NotStarted(_) | Ended::Lost => {
            Some((Level::Warn, fill(t.tend_lost, &[&task])))
        }
    }
}

/// The same, for the journal; none when it is not known.
fn journal_end(ended: &Ended, took: Duration) -> Option<End> {
    let (how, code) = match ended {
        Ended::Succeeded => (How::Succeeded, None),
        Ended::Failed(code) => (How::Failed, *code),
        Ended::Stopped => (How::Stopped, None),
        Ended::TimedOut | Ended::NotStarted(_) | Ended::Lost => return None,
    };
    let took = u64::try_from(took.as_millis()).unwrap_or(u64::MAX);
    Some(End { how, code, took })
}

/// How a task ended, in its tab: an icon, one word, and the whole.
fn task_end(
    (ended, took): &(Ended, Duration),
    t: &Strings,
    colors: &Palette,
) -> (&'static str, egui::Color32, &'static str, String) {
    let took = duration(t, *took);
    match ended {
        Ended::Succeeded => {
            let said = fill(t.tend_ok_in, &[&took]);
            (icons::CHECK, colors.success, t.tend_ok, said)
        }
        Ended::Failed(code) => {
            let said = match code {
                Some(code) => fill(t.tend_failed_code, &[code, &took]),
                None => fill(t.tend_failed_after, &[&took]),
            };
            (icons::ERROR, colors.error, t.tend_failed, said)
        }
        Ended::Stopped => {
            let said = fill(t.tend_stopped_after, &[&took]);
            (icons::STOP, colors.warning, t.tend_stopped, said)
        }
        Ended::TimedOut | Ended::NotStarted(_) | Ended::Lost => {
            let said = t.tend_unknown_end.to_owned();
            (icons::WARNING, colors.warning, t.tend_over, said)
        }
    }
}

/// What a button of the head of the terminal does.
#[derive(Clone, Copy)]
enum Act {
    Help,
    Themes,
    Find,
    Split,
    Close,
    Clear,
}

/// The buttons of the head of the terminal, from the right to the left: their
/// icon, what they say, and whether they are pressed.
fn acts(wb: &Workbench, t: &Strings) -> Vec<(Act, &'static str, String, bool)> {
    use vyron_core::CommandId::{ChooseTerminalTheme, Find, SplitTerminal};
    let terminal = &wb.running.terminal;
    let with_keys = |text: &str, id| match wb.config.keymap.label(id) {
        Some(keys) => format!("{text} ({keys})"),
        None => text.to_owned(),
    };
    let themes = with_keys(t.command(ChooseTerminalTheme), ChooseTerminalTheme);
    let help = t.term_help_button.to_owned();
    let mut acts = vec![
        (Act::Help, icons::QUESTION, help, terminal.help),
        (Act::Themes, icons::PAINTCAN, themes, terminal.themes),
    ];
    if !terminal.tabs.is_empty() {
        let find = with_keys(t.term_find, Find);
        let split = with_keys(t.command(SplitTerminal), SplitTerminal);
        acts.extend([
            (Act::Find, icons::SEARCH, find, terminal.find.is_some()),
            (Act::Split, icons::SPLIT, split, terminal.split.is_some()),
            (Act::Close, icons::TRASH, t.term_kill.to_owned(), false),
            (Act::Clear, icons::CLEAR, t.term_clear.to_owned(), false),
        ]);
    }
    acts
}

fn act(wb: &mut Workbench, act: Act) {
    match act {
        Act::Help => {
            wb.running.terminal.help ^= true;
            wb.running.terminal.focus = true;
        }
        Act::Themes => wb.queue.push(vyron_core::CommandId::ChooseTerminalTheme),
        Act::Find if wb.running.terminal.find.is_some() => {
            wb.running.terminal.find = None;
            wb.running.terminal.focus = true;
        }
        Act::Find => wb.terminal_find(),
        Act::Split => wb.terminal_split(),
        Act::Close => wb.terminal_close(wb.running.terminal.active),
        Act::Clear => wb.terminal_clear(),
    }
}

/// The room of a tab without its name: its icon, its cross, how its task ended.
fn least(terminal: &TerminalState, index: usize) -> f32 {
    if terminal.renaming.as_ref().is_some_and(|(i, _)| *i == index) {
        return 162.0;
    }
    let over = terminal.tabs[index].over().is_some();
    if over { 112.0 } else { 48.0 }
}

/// From which tab to which there is room for: the one in front, then those
/// around it.
fn shown_tabs(terminal: &TerminalState, room: f32) -> (usize, usize) {
    let count = terminal.tabs.len();
    let front = terminal.renaming.as_ref().map_or(terminal.active, |r| r.0);
    let mut first = front.min(count.saturating_sub(1));
    let mut last = (first + 1).min(count);
    let mut left = room - (first..last).map(|i| least(terminal, i)).sum::<f32>();
    loop {
        let before = (first > 0).then(|| least(terminal, first - 1));
        let after = (last < count).then(|| least(terminal, last));
        if let Some(size) = after.filter(|size| *size <= left) {
            last += 1;
            left -= size;
        } else if let Some(size) = before.filter(|size| *size <= left) {
            first -= 1;
            left -= size;
        } else {
            return (first, last);
        }
    }
}

/// The start of a name that fits in `width`; nothing when it would say nothing.
fn cut(ui: &Ui, name: &str, width: f32) -> String {
    let fits = |text: &str| {
        let font = FontId::proportional(12.0);
        let galley = ui
            .painter()
            .layout_no_wrap(text.to_owned(), font, egui::Color32::WHITE);
        galley.size().x <= width
    };
    if fits(name) {
        return name.to_owned();
    }
    // No tab has the room for more.
    let letters: Vec<char> = name.chars().take(60).collect();
    (3..letters.len())
        .rev()
        .map(|n| letters[..n].iter().collect::<String>() + "…")
        .find(|text| fits(text))
        .unwrap_or_default()
}

/// The room the head asks for, with every button and whole names.
pub(crate) fn head_width(wb: &Workbench, ui: &Ui, t: &Strings) -> f32 {
    let terminal = &wb.running.terminal;
    let name = |i: usize| {
        let font = FontId::proportional(12.0);
        let name = terminal.tabs[i].name().chars().take(60).collect();
        let galley = ui
            .painter()
            .layout_no_wrap(name, font, egui::Color32::WHITE);
        least(terminal, i) + galley.size().x.min(WIDEST)
    };
    let names: f32 = if says_names(terminal) {
        18.0 + (0..terminal.tabs.len()).map(name).sum::<f32>()
    } else {
        0.0
    };
    // The cross of the panel, `+` and its arrow.
    acts(wb, t).len() as f32 * 26.0 + 80.0 + names
}

/// The room of the longest name.
const WIDEST: f32 = 126.0;

/// One tab alone says no name, unless it was given one.
fn says_names(terminal: &TerminalState) -> bool {
    let named = terminal.tabs.iter().any(|tab| tab.label.is_some());
    terminal.tabs.len() > 1 || named || terminal.renaming.is_some()
}

/// The least room of the head for the icons of the views, the cross of the
/// panel, `+` and its arrow.
const HEAD: f32 = 240.0;

/// The tabs of the terminals and their buttons, in the header of the
/// bottom panel (drawn from right to left).
pub(crate) fn header(wb: &mut Workbench, ui: &mut Ui, whole: f32, t: &Strings, colors: &Palette) {
    let terminal = &wb.running.terminal;
    let count = terminal.tabs.len();
    let says_names = says_names(terminal);
    // Each tab with a name of six letters or so.
    let names = if says_names {
        18.0 + (0..count).map(|i| least(terminal, i) + 40.0).sum::<f32>()
    } else {
        0.0
    };
    let acts = acts(wb, t);
    let tight = whole < HEAD + acts.len() as f32 * 26.0 + names;
    let buttons = if tight { 1.0 } else { acts.len() as f32 };
    // What the buttons, `+` and its arrow leave to the tabs.
    let room = (ui.available_width() - buttons * 26.0 - 62.0).max(0.0);
    let (first, last) = shown_tabs(terminal, room);
    let mut chosen = None;
    let mut wanted = None;
    if tight {
        // Behind one button, rather than over the other views.
        let more = icon_button(ui, icons::ELLIPSIS, t.term_more, 24.0, false, colors);
        egui::Popup::menu(&more).show(|ui| {
            for (act, icon, says, on) in &acts {
                let text = format!("{icon}  {says}");
                if ui.add(egui::Button::new(text).selected(*on)).clicked() {
                    chosen = Some(*act);
                    ui.close();
                }
            }
            // Those that have no room beside.
            if last - first < count {
                ui.separator();
                for (i, tab) in wb.running.terminal.tabs.iter().enumerate() {
                    let text = format!("{}  {}", icons::TERMINAL, tab.name());
                    let on = i == wb.running.terminal.active;
                    if ui.add(egui::Button::new(text).selected(on)).clicked() {
                        wanted = Some(i);
                        ui.close();
                    }
                }
            }
        });
    } else {
        for (act, icon, says, on) in &acts {
            if icon_button(ui, icon, says, 24.0, *on, colors).clicked() {
                chosen = Some(*act);
            }
        }
    }
    if let Some(chosen) = chosen {
        act(wb, chosen);
    }
    let r = icon_button(
        ui,
        icons::CHEVRON_DOWN,
        t.term_new_with,
        16.0,
        false,
        colors,
    );
    shell_menu(wb, &r, t);
    if icon_button(ui, icons::ADD, t.term_new, 24.0, false, colors).clicked() {
        wb.terminal_new();
    }
    if let Some(i) = wanted {
        wb.running.terminal.active = i;
        wb.running.terminal.focus = true;
    }
    if !says_names {
        return;
    }
    ui.add_space(6.0);
    let now = ui.input(|i| i.time);
    let mut close = None;
    let mut others = None;
    let mut rename = None;
    let mut moved = None;
    // Names cut to share the room left between the views and the buttons.
    let last = last.min(wb.running.terminal.tabs.len());
    let first = first.min(last);
    let taken: f32 = (first..last).map(|i| least(&wb.running.terminal, i)).sum();
    let widest = ((room - taken) / (last - first).max(1) as f32).min(WIDEST);
    for i in (first..last).rev() {
        if wb
            .running
            .terminal
            .renaming
            .as_ref()
            .is_some_and(|(r, _)| *r == i)
        {
            name_field(wb, ui, i, t, colors);
            continue;
        }
        let tab = &wb.running.terminal.tabs[i];
        let active = i == wb.running.terminal.active;
        let ringing = now - tab.bell < 0.4;
        let whole_name = tab.name();
        let name = cut(ui, &whole_name, widest);
        let full = if name == whole_name {
            String::new()
        } else {
            whole_name + "\n"
        };
        let end = tab.over().map(|over| task_end(over, t, colors));
        let ended = tab.exited().is_some() && end.is_none();
        let beside = wb.running.terminal.split == Some(i);
        let fill = if active {
            mix(colors.surface_alt, colors.accent, 0.14)
        } else if beside {
            mix(colors.surface_alt, colors.accent, 0.06)
        } else if ringing {
            mix(colors.surface_alt, colors.warning, 0.3)
        } else {
            colors.surface_alt
        };
        let text_color = if active {
            colors.text
        } else {
            colors.text_muted
        };
        let frame = Frame::new()
            .fill(fill)
            .corner_radius(6)
            .inner_margin(Margin::symmetric(6, 2))
            .show(ui, |ui| {
                // From right to left, as the head of the panel: the cross,
                // then the name.
                ui.spacing_mut().item_spacing.x = 4.0;
                let x = ui.add(
                    egui::Label::new(RichText::new(icons::CLOSE).size(11.0).color(text_color))
                        .sense(Sense::click()),
                );
                if x.on_hover_text(t.term_kill).clicked() {
                    close = Some(i);
                }
                if let Some((icon, color, word, _)) = &end {
                    let word = RichText::new(format!("{icon} {word}")).size(12.0);
                    ui.add(egui::Label::new(word.color(*color)).extend());
                }
                let label = format!("{}  {name}", icons::TERMINAL);
                let label = RichText::new(label.trim_end()).size(12.0).color(text_color);
                let label = if ended { label.strikethrough() } else { label };
                ui.add(
                    egui::Label::new(label)
                        .extend()
                        .sense(Sense::click_and_drag()),
                )
            });
        let r = frame.inner;
        r.dnd_set_drag_payload(TabDrag(i));
        if let Some(held) = frame.response.dnd_hover_payload::<TabDrag>()
            && held.0 != i
        {
            let rect = frame.response.rect;
            let x = if held.0 > i {
                rect.left()
            } else {
                rect.right()
            };
            ui.painter()
                .vline(x, rect.y_range(), Stroke::new(2.0, colors.accent));
        }
        if let Some(dropped) = frame.response.dnd_release_payload::<TabDrag>() {
            moved = Some((dropped.0, i));
        }
        let r = match &end {
            Some((.., said)) => r.on_hover_text(format!("{full}{said}\n{}", t.term_tab_hint)),
            None => {
                let run = wb.running.terminal.tabs[i].inside.as_ref();
                let of = run.map(|run| vyron_core::i18n::fill(t.cn_tab, &[&run.of().name]) + "\n");
                r.on_hover_text(full + &of.unwrap_or_default() + t.term_tab_hint)
            }
        };
        if r.clicked() {
            wb.running.terminal.active = i;
            wb.running.terminal.focus = true;
        }
        if r.double_clicked() {
            rename = Some(i);
        }
        if r.middle_clicked() {
            close = Some(i);
        }
        r.context_menu(|ui| {
            let rename_label = t.command(vyron_core::CommandId::RenameTerminal);
            if ui.button(format!("{rename_label}…")).clicked() {
                rename = Some(i);
            }
            ui.separator();
            if ui.button(t.term_kill).clicked() {
                close = Some(i);
            }
            let alone = wb.running.terminal.tabs.len() < 2;
            if ui
                .add_enabled(!alone, egui::Button::new(t.term_close_others))
                .clicked()
            {
                others = Some(i);
            }
        });
    }
    if let Some((from, to)) = moved {
        wb.terminal_move(from, to);
    } else if let Some(i) = rename {
        wb.terminal_rename(i);
    } else if let Some(i) = others {
        wb.terminal_close_others(i);
    } else if let Some(i) = close {
        wb.terminal_close(i);
    }
}

/// The gallery of the themes of the terminal, when it is open. It stays after a
/// choice: the next one is a click away.
pub(crate) fn themes_window(
    wb: &mut Workbench,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) {
    if !wb.running.terminal.themes {
        return;
    }
    let now = wb.theme();
    let (chosen, themes) = (&wb.config.settings.terminal.theme, &wb.config.themes);
    let mut picked = None;
    let header = crate::modal::show(
        ctx,
        "vyron-terminal-themes",
        t,
        colors,
        (icons::PAINTCAN, t.tt_title, ""),
        (900.0, 640.0),
        None,
        |ui| {
            let intro = RichText::new(t.tt_intro).size(12.0);
            ui.label(intro.color(colors.text_muted));
            ui.add_space(8.0);
            picked = terminal_look::gallery(ui, chosen, themes, now, t, colors);
        },
    );
    if let Some(name) = picked {
        wb.change_settings(|s| s.terminal.theme = name);
    }
    if header.close {
        wb.running.terminal.themes = false;
    }
}

/// The menu of the shells: a new terminal with one of them, and the one
/// new terminals start with.
fn shell_menu(wb: &mut Workbench, button: &egui::Response, t: &Strings) {
    egui::Popup::menu(button).show(|ui| {
        ui.set_min_width(200.0);
        let default = wb.config.settings.terminal.shell.trim().to_owned();
        let shells = installed_shells();
        if let Some(p) = wb.ssh.project() {
            if ui.button(fill(t.ss_term_on, &[&p.computer()])).clicked() {
                wb.terminal_new();
                ui.close();
            }
            ui.separator();
        }
        for shell in shells {
            if ui.button(&shell.name).clicked() {
                wb.terminal_new_with(shell.clone());
                ui.close();
            }
        }
        if shells.is_empty() {
            ui.label(RichText::new(t.term_no_shells).weak());
        }
        ui.separator();
        ui.menu_button(t.l_term_shell, |ui| {
            let system = format!("{} ({})", t.term_system_shell, shell_name());
            if ui.radio(default.is_empty(), system).clicked() {
                wb.change_settings(|s| {
                    s.terminal.shell.clear();
                    s.terminal.args.clear();
                });
                ui.close();
            }
            for shell in shells {
                let chosen = default == shell.program;
                if ui.radio(chosen, &shell.name).clicked() {
                    let shell = shell.clone();
                    wb.change_settings(|s| {
                        s.terminal.shell = shell.program;
                        s.terminal.args = shell.args;
                    });
                    ui.close();
                }
            }
        });
    });
}

/// The field naming a terminal tab, in its place: `Enter` or a click
/// elsewhere keeps the name, `Escape` leaves it as it was.
fn name_field(wb: &mut Workbench, ui: &mut Ui, index: usize, t: &Strings, colors: &Palette) {
    let Some((_, text)) = wb.running.terminal.renaming.as_mut() else {
        return;
    };
    let id = Id::unique("vyron-terminal-name");
    let (enter, escape) = if ui.memory(|m| m.has_focus(id)) {
        ui.input_mut(|i| {
            (
                i.consume_key(Modifiers::NONE, Key::Enter),
                i.consume_key(Modifiers::NONE, Key::Escape),
            )
        })
    } else {
        (false, false)
    };
    let r = ui.add(
        egui::TextEdit::singleline(text)
            .id(id)
            .desired_width(150.0)
            .font(FontId::proportional(12.0))
            .hint_text(t.term_rename_hint)
            .background_color(mix(colors.surface_alt, colors.accent, 0.08)),
    );
    if r.has_focus() {
        // Escape is the field's: egui would take the keyboard away.
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                id,
                EventFilter {
                    tab: false,
                    horizontal_arrows: true,
                    vertical_arrows: false,
                    escape: true,
                },
            )
        });
    }
    if std::mem::take(&mut wb.running.terminal.rename_focus) {
        r.request_focus();
        if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), id) {
            let all = egui::text::CCursorRange::two(
                egui::text::CCursor::new(0),
                egui::text::CCursor::new(text.chars().count()),
            );
            state.cursor.set_char_range(Some(all));
            state.store(ui.ctx(), id);
        }
        return;
    }
    if escape {
        wb.running.terminal.renaming = None;
    } else if enter || r.lost_focus() {
        let name = text.clone();
        wb.running.terminal.renaming = None;
        wb.terminal_set_name(index, &name);
    } else {
        return;
    }
    wb.running.terminal.focus = true;
}

/// The terminal shown, filling the panel.
pub(crate) fn show(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    if wb.running.terminal.tabs.is_empty() {
        if wb.running.terminal.closed {
            empty(wb, ui, t, colors);
            return;
        }
        wb.terminal_new();
        if wb.running.terminal.tabs.is_empty() {
            return;
        }
    }
    if wb.running.terminal.active >= wb.running.terminal.tabs.len() {
        wb.running.terminal.active = 0;
    }
    if wb.running.terminal.help {
        help_card(wb, ui, t, colors);
    }
    clipboard_ask(wb, ui, t, colors);
    let size = wb.config.settings.appearance.editor_font_size;
    let font = FontId::monospace(size);
    let italic = FontId::new(size, FontFamily::Name(MONO_ITALIC_FAMILY.into()));
    let (row_h, cell_w) = ui.fonts_mut(|f| (f.row_height(&font).ceil(), f.glyph_width(&font, '0')));
    let rect = ui.available_rect_before_wrap();
    let rect = Rect::from_min_size(rect.min, vec2(rect.width(), rect.height().max(row_h)));
    ui.allocate_rect(rect, Sense::hover());
    to_the_edges(wb, ui, rect, colors);
    // Split: the other side is drawn as it is, and a click gives it the
    // keyboard.
    wb.running.terminal.fix_split();
    let rect = match wb.running.terminal.split {
        Some(other) if rect.width() > 24.0 * cell_w => {
            let half = (rect.width() / 2.0).floor();
            let left = Rect::from_min_size(rect.min, vec2(half - 1.0, rect.height()));
            let right = Rect::from_min_max(pos2(rect.left() + half + 1.0, rect.top()), rect.max);
            let (mine, theirs) = if other < wb.running.terminal.active {
                (right, left)
            } else {
                (left, right)
            };
            ui.painter().vline(
                rect.left() + half,
                rect.y_range(),
                Stroke::new(1.0, colors.border),
            );
            let fonts = (&font, &italic, cell_w, row_h);
            other_side(wb, ui, other, theirs, fonts, colors);
            mine
        }
        _ => rect,
    };
    let id = focus_id();
    let response = ui.interact(rect, id, Sense::click_and_drag());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, t.terminal));
    let origin = rect.min + vec2(6.0, 2.0);
    let columns = ((rect.width() - 12.0) / cell_w).floor().max(2.0) as u16;
    let lines = ((rect.height() - 4.0) / row_h).floor().max(1.0) as u16;
    let grid = Size {
        columns,
        lines,
        cell_width: cell_w.round() as u16,
        cell_height: row_h as u16,
    };

    // Starts the shell of the tab once its size is known.
    wb.running.terminal.size = Some(grid);
    if let Err(held) = start_shown(wb, wb.running.terminal.active, grid) {
        let place = egui::UiBuilder::new().max_rect(rect.shrink(12.0));
        ui.scope_builder(place, |ui| {
            crate::view::terminal_held(wb, ui, held, t, colors);
        });
        return;
    }
    let tab = &mut wb.running.terminal.tabs[wb.running.terminal.active];
    if let Some(error) = tab.error.clone() {
        failed(wb, ui, rect, &error, t, colors);
        return;
    }
    let Some(session) = tab.session.as_mut() else {
        return;
    };
    session.resize(grid);
    let connects = tab.is_connecting();

    if std::mem::take(&mut wb.running.terminal.focus) {
        response.request_focus();
    }
    if response.clicked() || response.drag_started() {
        response.request_focus();
    }
    let focused = response.has_focus();
    wb.running.terminal.focused = focused;

    let mac = ui.ctx().os() == egui::os::OperatingSystem::Mac;
    let geometry = Geometry {
        origin,
        cell_w,
        row_h,
        columns,
        lines,
    };
    if connects {
        // What is typed now would be read by nobody, or shown.
        let computer = tab_computer(wb);
        ui.scope_builder(egui::UiBuilder::new().max_rect(rect.shrink(12.0)), |ui| {
            ui.horizontal(|ui| {
                crate::spinner::spinner(ui);
                let text = fill(t.ss_connecting, &[&computer]);
                ui.label(RichText::new(text).color(colors.text_muted));
            });
        });
        return;
    }
    let restart = keyboard(wb, ui, focused, mac);
    if restart {
        let t = &mut wb.running.terminal;
        if let Some(tab) = t.tabs.get_mut(t.active) {
            tab.restart();
        }
        wb.terminal_joins_again();
        ui.ctx().request_repaint();
        return;
    }
    let link = mouse(wb, ui, &response, &geometry, mac, t);
    if let Some(link) = link {
        open_link(wb, ui, link, t);
    }

    let look = wb.terminal_look();
    let tab = &wb.running.terminal.tabs[wb.running.terminal.active];
    let Some(session) = tab.session.as_ref() else {
        return;
    };
    // The places found, made again each frame: the text moves.
    if let Some(find) = wb.running.terminal.find.as_mut() {
        let key = (find.query.clone(), find.case, find.regex);
        let fresh = find.made.as_ref().is_none_or(|(k, _)| *k != key);
        if fresh {
            let made = if key.0.is_empty() {
                Err(String::new())
            } else {
                Search::new(&key.0, key.1, key.2)
            };
            find.made = Some((key, made));
        }
        find.found = match find.made.as_mut() {
            Some((_, Ok(search))) => session.find_all(search, FIND_LIMIT),
            _ => Vec::new(),
        };
        // The newest first: what was just written. Also when nothing was
        // found yet and the shell writes it after the search was typed.
        if fresh || find.current.is_none() {
            find.current = find.found.len().checked_sub(1);
            if let Some(m) = find.current.and_then(|i| find.found.get(i)) {
                session.reveal(m.start().line);
            }
        } else if find.current.is_some_and(|i| i >= find.found.len()) {
            find.current = find.found.len().checked_sub(1);
        }
    }
    let (found, current) = match &wb.running.terminal.find {
        Some(f) => (&f.found[..], f.current),
        None => (&[][..], None),
    };
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, look.background());
    let offset = draw(
        session, &painter, &geometry, &look, colors, &font, &italic, focused, found, current,
    );
    if wb.running.terminal.find.is_some() {
        find_bar(wb, ui, rect, t, colors);
    }
    let tab = &wb.running.terminal.tabs[wb.running.terminal.active];
    let Some(session) = tab.session.as_ref() else {
        return;
    };

    // Scrolled up: a way back down.
    if offset > 0 {
        let text = fill(t.term_bottom, &[&offset]);
        let galley = painter.layout_no_wrap(
            format!("{}  {text}", icons::CHEVRON_DOWN),
            FontId::proportional(12.0),
            colors.text,
        );
        let pill = Rect::from_min_size(
            pos2(
                rect.right() - galley.size().x - 34.0,
                rect.bottom() - galley.size().y - 20.0,
            ),
            galley.size() + vec2(20.0, 10.0),
        );
        let r = ui.interact(pill, id.with("bottom"), Sense::click());
        painter.rect(
            pill,
            8.0,
            if r.hovered() {
                mix(colors.surface_alt, colors.accent, 0.3)
            } else {
                colors.surface_alt
            },
            Stroke::new(1.0, colors.border),
            egui::StrokeKind::Inside,
        );
        painter.galley(pill.min + vec2(10.0, 5.0), galley, colors.text);
        if r.clicked() {
            session.scroll_to_bottom();
            wb.running.terminal.focus = true;
        }
    }

    // The shell ended: what now.
    if let Some(code) = tab.exited() {
        let end = tab.over().map(|over| task_end(over, t, colors));
        let (icon, color, text, hint) = match (end, code) {
            (Some((icon, color, _, said)), _) => (icon, color, said, t.tend_hint),
            (None, Some(vyron_ssh::terminal::NO_LINE)) if tab.there.is_some() => {
                let text = fill(t.ss_term_lost, &[&tab_computer(wb)]);
                (icons::WARNING, colors.warning, text, t.term_restart_hint)
            }
            (None, Some(c)) => {
                let text = fill(t.term_exited, &[&c]);
                (icons::INFO, colors.warning, text, t.term_restart_hint)
            }
            (None, None) => {
                let text = t.term_exited_plain.to_owned();
                (icons::INFO, colors.warning, text, t.term_restart_hint)
            }
        };
        let band = Rect::from_min_max(pos2(rect.left(), rect.bottom() - 30.0), rect.max);
        painter.rect_filled(band, 0.0, mix(colors.surface_alt, color, 0.12));
        let text = format!("{icon}  {text}  {hint}");
        // Read by a screen reader too.
        let place = pos2(band.left() + 10.0, band.center().y);
        let said = egui::Label::new(RichText::new(text).size(12.5).color(colors.text));
        let band = Rect::from_center_size(
            pos2(band.center().x, place.y),
            vec2(band.width() - 20.0, 18.0),
        );
        let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(band));
        inside.add(said.truncate());
    }
}

/// A terminal of another color than the panel fills it to its edges, rather than
/// being a box inside it. Not while VYRON writes there in its own colors.
fn to_the_edges(wb: &Workbench, ui: &Ui, rect: Rect, colors: &Palette) {
    let terminal = &wb.running.terminal;
    let tab = terminal.tabs.get(terminal.active);
    let behind = wb.terminal_look().background();
    if behind == colors.surface
        || !tab.is_some_and(|tab| tab.session.is_some() && !tab.is_connecting())
    {
        return;
    }
    // The margins of the panel, but for its line, and its corners.
    let whole = Rect::from_min_max(rect.min - vec2(9.0, 0.0), rect.max + vec2(7.0, 5.0));
    let round = egui::CornerRadius {
        sw: 11,
        se: 11,
        ..Default::default()
    };
    let painter = ui.painter().with_clip_rect(whole);
    painter.rect_filled(whole, round, behind);
}

/// The other computer of the terminal shown.
fn tab_computer(wb: &Workbench) -> String {
    let t = &wb.running.terminal;
    let there = t.tabs.get(t.active).and_then(|tab| tab.there.as_ref());
    there.map_or_else(String::new, |there| there.computer.clone())
}

/// The other side of a split terminal: its shell started and drawn at the
/// size of its half, without the keyboard; a click gives it the keyboard.
fn other_side(
    wb: &mut Workbench,
    ui: &mut Ui,
    index: usize,
    rect: Rect,
    (font, italic, cell_w, row_h): (&FontId, &FontId, f32, f32),
    colors: &Palette,
) {
    let columns = ((rect.width() - 12.0) / cell_w).floor().max(2.0) as u16;
    let lines = ((rect.height() - 4.0) / row_h).floor().max(1.0) as u16;
    let grid = Size {
        columns,
        lines,
        cell_width: cell_w.round() as u16,
        cell_height: row_h as u16,
    };
    // One that waits for the person says so once it is clicked.
    let _ = start_shown(wb, index, grid);
    let look = wb.terminal_look();
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, look.background());
    let Some(tab) = wb.running.terminal.tabs.get_mut(index) else {
        return;
    };
    if let Some(session) = tab.session.as_mut() {
        session.resize(grid);
        let geometry = Geometry {
            origin: rect.min + vec2(6.0, 2.0),
            cell_w,
            row_h,
            columns,
            lines,
        };
        draw(
            session,
            &painter,
            &geometry,
            &look,
            colors,
            font,
            italic,
            false,
            &[],
            None,
        );
    }
    // Dimmed a little: the keyboard is on the other side.
    painter.rect_filled(rect, 0.0, look.background().gamma_multiply(0.18));
    let r = ui.interact(rect, focus_id().with("other side"), Sense::click());
    if r.clicked() {
        wb.running.terminal.active = index;
        wb.running.terminal.focus = true;
        wb.running.terminal.find = None;
    }
}

fn empty(wb: &mut Workbench, ui: &mut Ui, t: &Strings, colors: &Palette) {
    ui.add_space(10.0);
    ui.vertical_centered(|ui| {
        ui.label(
            RichText::new(icons::TERMINAL)
                .size(26.0)
                .color(colors.text_muted),
        );
        ui.add_space(4.0);
        ui.label(RichText::new(t.term_none).strong().color(colors.text));
        ui.add_space(2.0);
        ui.label(
            RichText::new(t.term_none_help)
                .size(12.0)
                .color(colors.text_muted),
        );
        ui.add_space(8.0);
        if ui
            .button(format!("{}  {}", icons::ADD, t.term_open))
            .on_hover_text(t.term_new)
            .clicked()
        {
            wb.terminal_new();
        }
    });
}

fn failed(wb: &mut Workbench, ui: &mut Ui, rect: Rect, error: &str, t: &Strings, colors: &Palette) {
    let mut retry = false;
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect.shrink(12.0)), |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(icons::ERROR).color(colors.error));
            ui.label(RichText::new(fill(t.term_failed, &[&t.plain(error)])).color(colors.text));
        });
        ui.label(
            RichText::new(t.term_failed_help)
                .size(12.0)
                .color(colors.text_muted),
        );
        ui.add_space(6.0);
        retry = ui.button(t.term_retry).clicked();
    });
    if retry {
        let t = &mut wb.running.terminal;
        let tab = t.tabs.get_mut(t.active);
        let task = tab.as_ref().and_then(|tab| {
            let command = tab.command.clone()?;
            Some((tab.directory.clone(), tab.task.clone()?, command))
        });
        if let Some((folder, title, command)) = task {
            // Its folder is asked about anew.
            wb.terminal_task_in(folder, title, &[&command]);
        } else if let Some(tab) = tab {
            tab.error = None;
        }
    }
}

fn help_card(wb: &mut Workbench, ui: &mut Ui, t: &Strings, colors: &Palette) {
    Frame::new()
        .fill(mix(colors.surface_alt, colors.accent, 0.06))
        .stroke(Stroke::new(1.0, mix(colors.border, colors.accent, 0.25)))
        .corner_radius(8)
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(icons::LIGHTBULB).color(colors.accent));
                ui.label(RichText::new(t.term_help_title).strong().color(colors.text));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icon_button(ui, icons::CLOSE, t.close, 20.0, false, colors).clicked() {
                        wb.running.terminal.help = false;
                    }
                });
            });
            for line in t.term_help.lines() {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("•").color(colors.accent));
                    ui.label(RichText::new(line).size(12.5).color(colors.text_muted));
                });
            }
        });
    ui.add_space(4.0);
}

/// Sends the keyboard to the shell. Returns true when a new shell should
/// start (Enter after the old one ended).
fn keyboard(wb: &mut Workbench, ui: &mut Ui, focused: bool, mac: bool) -> bool {
    if !focused {
        return false;
    }
    // Its caret is full when it has the keyboard, hollow when not.
    vyron_panel::chrome::shows_keyboard(ui.ctx(), focus_id());
    ui.memory_mut(|m| {
        m.set_focus_lock_filter(
            focus_id(),
            EventFilter {
                tab: true,
                horizontal_arrows: true,
                vertical_arrows: true,
                escape: true,
            },
        )
    });
    let t = &mut wb.running.terminal;
    let Some(session) = t.tabs.get(t.active).and_then(|tab| tab.session.as_ref()) else {
        return false;
    };
    let ended = session.exited().is_some();
    let mut restart = false;
    let mut copied = None;
    let lines = session.size().lines as i32;
    ui.input_mut(|i| {
        let mut held = i.modifiers;
        i.events.retain(|event| {
            // Alt may be let go already, before this frame is drawn.
            if let Event::Key { modifiers, .. } = event {
                held = *modifiers;
            }
            if ended {
                // Enter starts a new shell; nothing else is sent.
                if let Event::Key {
                    key: Key::Enter,
                    pressed: true,
                    ..
                } = event
                {
                    restart = true;
                }
                return !matches!(event, Event::Key { .. } | Event::Text(_));
            }
            match event {
                Event::Text(text) => {
                    if held.alt && !mac {
                        let mut bytes = vec![0x1b];
                        bytes.extend_from_slice(text.as_bytes());
                        session.scroll_to_bottom();
                        session.write(bytes);
                    } else {
                        session.type_text(text);
                    }
                    false
                }
                Event::Ime(egui::ImeEvent::Commit(text)) => {
                    session.type_text(text);
                    false
                }
                Event::Paste(text) => {
                    session.paste(text);
                    false
                }
                Event::Copy => {
                    let selected = session.lock().selection_to_string();
                    match selected.filter(|s| !s.is_empty()) {
                        Some(s) => {
                            copied = Some(s);
                            session.lock().selection = None;
                        }
                        None if !mac => {
                            session.key(keys::Key::Char('c'), ctrl());
                        }
                        None => {}
                    }
                    false
                }
                Event::Cut => {
                    if !mac {
                        session.key(keys::Key::Char('x'), ctrl());
                    }
                    false
                }
                Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } => !key_event(session, *key, *modifiers, mac, lines, &mut copied),
                _ => true,
            }
        });
    });
    if let Some(text) = copied {
        ui.ctx().copy_text(text);
    }
    restart
}

/// Selection, scrolling, the mouse of full-screen programs, links. Returns
/// the link to open.
fn mouse(
    wb: &mut Workbench,
    ui: &mut Ui,
    response: &egui::Response,
    g: &Geometry,
    mac: bool,
    t: &Strings,
) -> Option<Link> {
    let state = &mut wb.running.terminal;
    let tab = state.tabs.get(state.active)?;
    let session = tab.session.as_ref()?;
    let (mode, offset) = {
        let term = session.lock();
        (*term.mode(), term.grid().display_offset())
    };
    let modifiers = ui.input(|i| i.modifiers);
    let reporting = mode.intersects(TermMode::MOUSE_MODE) && !modifiers.shift;
    let hover = response.hover_pos();

    // The wheel.
    if let Some(pos) = hover {
        let delta = ui.input(|i| i.smooth_scroll_delta.y);
        if delta != 0.0 {
            state.wheel += delta / g.row_h;
            let steps = state.wheel.trunc() as i32;
            state.wheel -= steps as f32;
            if steps != 0 {
                let (row, column, _) = g.cell(pos);
                if reporting {
                    let button = if steps > 0 { 64 } else { 65 };
                    for _ in 0..steps.unsigned_abs().min(10) {
                        report(session, mode, button, modifiers, column, row, true);
                    }
                } else if mode.contains(TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL) {
                    let key = if steps > 0 {
                        keys::Key::Up
                    } else {
                        keys::Key::Down
                    };
                    for _ in 0..steps.unsigned_abs().min(10) {
                        session.key(key, Mods::default());
                    }
                } else {
                    session.scroll(steps * 3);
                }
            }
        }
    }

    // Programs that ask for the mouse get it (Shift keeps it for selecting).
    if reporting {
        let events = ui.input(|i| i.events.clone());
        for event in events {
            match event {
                Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers,
                } => {
                    let b = match button {
                        PointerButton::Primary => 0,
                        PointerButton::Middle => 1,
                        PointerButton::Secondary => 2,
                        _ => continue,
                    };
                    // Not what is pressed on a menu or a window above it; and
                    // a button it was told of is released wherever that is.
                    let its = if pressed {
                        response.contains_pointer() && response.rect.contains(pos)
                    } else {
                        state.held == Some(b)
                    };
                    if !its {
                        continue;
                    }
                    let (row, column, _) = g.cell(pos);
                    report(session, mode, b, modifiers, column, row, pressed);
                    state.held = pressed.then_some(b);
                }
                Event::PointerMoved(pos)
                    if (state.held.is_some() || response.contains_pointer())
                        && mode.intersects(TermMode::MOUSE_DRAG | TermMode::MOUSE_MOTION) =>
                {
                    if let Some(b) = state.held {
                        let (row, column, _) = g.cell(pos);
                        report(session, mode, 32 + b, modifiers, column, row, true);
                    } else if mode.contains(TermMode::MOUSE_MOTION) {
                        let (row, column, _) = g.cell(pos);
                        report(session, mode, 35, modifiers, column, row, true);
                    }
                }
                _ => {}
            }
        }
        return None;
    }

    // Selecting.
    let selecting = |ty: SelectionType, pos: Pos2| {
        let (row, column, side) = g.cell(pos);
        let mut term = session.lock();
        term.selection = Some(Selection::new(ty, point(row, column, offset), side));
    };
    if response.triple_clicked() {
        if let Some(pos) = response.interact_pointer_pos() {
            selecting(SelectionType::Lines, pos);
        }
    } else if response.double_clicked() {
        if let Some(pos) = response.interact_pointer_pos() {
            selecting(SelectionType::Semantic, pos);
        }
    } else if response.drag_started_by(PointerButton::Primary) {
        if let Some(pos) = ui.input(|i| i.pointer.press_origin()) {
            selecting(SelectionType::Simple, pos);
        }
    } else if response.dragged_by(PointerButton::Primary)
        && let Some(pos) = response.interact_pointer_pos()
    {
        let (row, column, side) = g.cell(pos);
        let mut term = session.lock();
        if let Some(sel) = term.selection.as_mut() {
            sel.update(point(row, column, offset), side);
        }
        // Dragging past an edge scrolls.
        if pos.y < response.rect.top() {
            term.scroll_display(vyron_terminal::engine::grid::Scroll::Delta(1));
        } else if pos.y > response.rect.bottom() {
            term.scroll_display(vyron_terminal::engine::grid::Scroll::Delta(-1));
        }
    }

    // Links, with Control (Command on a Mac).
    let link_held = if mac {
        modifiers.mac_cmd
    } else {
        modifiers.ctrl
    };
    let mut open = None;
    if link_held && let Some(pos) = hover {
        let (row, column, _) = g.cell(pos);
        if let Some(link) = session.link_at(row, column) {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            // Where it leads: a program can give any address to its text.
            let hint = match &link {
                Link::Url(url) => format!("{}\n{url}", t.term_open_hint),
                Link::File { .. } => t.term_open_hint.to_owned(),
            };
            response.clone().on_hover_text_at_pointer(hint);
            if response.clicked() {
                open = Some(link);
            }
        }
    } else if response.clicked_by(PointerButton::Primary)
        && !response.double_clicked()
        && !response.triple_clicked()
    {
        session.lock().selection = None;
    }

    // The menu of the right button.
    let has_selection = session
        .lock()
        .selection
        .as_ref()
        .is_some_and(|s| !s.is_empty());
    let mut action = None;
    response.context_menu(|ui| {
        if ui
            .add_enabled(has_selection, egui::Button::new(t.term_copy))
            .clicked()
        {
            action = Some(0);
            ui.close();
        }
        if ui.button(t.term_paste).clicked() {
            action = Some(5);
            ui.close();
        }
        if ui.button(t.term_select_all).clicked() {
            action = Some(6);
            ui.close();
        }
        ui.separator();
        if ui.button(format!("{}…", t.term_find)).clicked() {
            action = Some(7);
            ui.close();
        }
        if ui
            .button(t.command(vyron_core::CommandId::TerminalOutputToEditor))
            .clicked()
        {
            action = Some(8);
            ui.close();
        }
        ui.separator();
        if ui.button(t.term_clear).clicked() {
            action = Some(1);
            ui.close();
        }
        if ui.button(t.term_new).clicked() {
            action = Some(2);
            ui.close();
        }
        if ui
            .button(t.command(vyron_core::CommandId::SplitTerminal))
            .clicked()
        {
            action = Some(9);
            ui.close();
        }
        if ui.button(t.term_kill).clicked() {
            action = Some(3);
            ui.close();
        }
        ui.separator();
        if ui.button(t.term_help_button).clicked() {
            action = Some(4);
            ui.close();
        }
    });
    match action {
        Some(0) => {
            if let Some(s) = session.lock().selection_to_string() {
                ui.ctx().copy_text(s);
            }
        }
        Some(1) => wb.terminal_clear(),
        Some(2) => wb.terminal_new(),
        Some(3) => {
            let i = wb.running.terminal.active;
            wb.terminal_close(i);
        }
        Some(4) => wb.running.terminal.help = true,
        Some(5) => {
            if let Some(text) = arboard::Clipboard::new()
                .ok()
                .and_then(|mut c| c.get_text().ok())
            {
                session.paste(&text);
            }
            wb.running.terminal.focus = true;
        }
        Some(6) => session.select_all(),
        Some(7) => wb.terminal_find(),
        Some(8) => wb.terminal_output_to_editor(),
        Some(9) => wb.terminal_split(),
        _ => {}
    }
    open
}

fn open_link(wb: &mut Workbench, ui: &Ui, link: Link, t: &Strings) {
    match link {
        Link::Url(url) => ui.ctx().open_url(egui::OpenUrl::new_tab(url)),
        Link::File { path, line, column } => {
            let shown = wb.running.terminal.tabs.get(wb.running.terminal.active);
            if let Some(there) = shown.and_then(|tab| tab.there.as_ref()) {
                // A file of that computer, never one of this one.
                match wb.ssh_named(there, &path) {
                    Some(found) => {
                        let line = line.unwrap_or(1).saturating_sub(1);
                        let column = column.unwrap_or(1).saturating_sub(1);
                        wb.open_at(found, line, column);
                    }
                    None => wb.say(Level::Warn, fill(t.term_not_found, &[&path])),
                }
                return;
            }
            let run = shown.and_then(|tab| tab.inside.as_ref());
            // Named as the container names it: never a file of this computer
            // that has the same name.
            let given = match run.filter(|_| path.starts_with('/')) {
                Some(run) => match run.of().here(&path) {
                    Some(here) => here,
                    None => {
                        wb.say(Level::Warn, fill(t.term_not_found, &[&path]));
                        return;
                    }
                },
                None => PathBuf::from(&path),
            };
            let tab_dir = wb
                .running
                .terminal
                .tabs
                .get(wb.running.terminal.active)
                .and_then(|t| t.directory.clone());
            let candidates = if given.is_absolute() {
                vec![given]
            } else {
                [tab_dir, wb.terminal_folder()]
                    .into_iter()
                    .flatten()
                    .map(|d| d.join(&given))
                    .collect()
            };
            let here = candidates.iter().find(|p| p.is_file());
            let found = here.or_else(|| candidates.iter().find(|p| wb.is_away(p)));
            match found.cloned() {
                Some(found) => {
                    let line = line.unwrap_or(1).saturating_sub(1);
                    let column = column.unwrap_or(1).saturating_sub(1);
                    wb.open_at(found, line, column);
                }
                None => wb.say(Level::Warn, fill(t.term_not_found, &[&path])),
            }
        }
    }
}

/// A program asked to copy: what, and the answers.
fn clipboard_ask(wb: &mut Workbench, ui: &mut Ui, t: &Strings, colors: &Palette) {
    let Some((terminal, text)) = &wb.running.terminal.clipboard_ask else {
        return;
    };
    // The start of it, on one line: enough to know what it is.
    let mut start: String = text.chars().take(60).collect();
    if text.chars().count() > 60 {
        start.push('…');
    }
    let start = format!("“{}”", start.replace(['\n', '\r', '\t'], " "));
    let said = fill(
        t.term_clipboard_ask,
        &[terminal, &text.chars().count(), &start],
    );
    let mut answer = None;
    Frame::new()
        .fill(mix(colors.surface, colors.warning, 0.14))
        .corner_radius(8)
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            // The text on its own lines, the answers under it.
            ui.add(egui::Label::new(RichText::new(said).color(colors.text)).wrap());
            ui.horizontal(|ui| {
                if ui.button(t.term_clipboard_allow).clicked() {
                    answer = Some((true, false));
                }
                if ui.button(t.term_clipboard_always).clicked() {
                    answer = Some((true, true));
                }
                if ui.button(t.term_clipboard_deny).clicked() {
                    answer = Some((false, false));
                }
            });
        });
    ui.add_space(4.0);
    if let Some((copy, always)) = answer {
        let ctx = ui.ctx().clone();
        wb.terminal_clipboard_answer(&ctx, copy, always);
    }
}

/// The search bar, at the top right of the terminal.
fn find_bar(wb: &mut Workbench, ui: &mut Ui, rect: Rect, t: &Strings, colors: &Palette) {
    let Some(mut find) = wb.running.terminal.find.take() else {
        return;
    };
    let width = 380.0_f32.min(rect.width() - 16.0);
    if width < 160.0 {
        wb.running.terminal.find = Some(find);
        return;
    }
    let mut step = None;
    let mut close = false;
    let area = Rect::from_min_size(
        rect.right_top() + vec2(-width - 10.0, 6.0),
        vec2(width, 40.0),
    );
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(area));
    Frame::new()
        .fill(colors.surface)
        .stroke(Stroke::new(
            1.0,
            mix(colors.border, colors.text_muted, 0.25),
        ))
        .corner_radius(10)
        .shadow(child.visuals().popup_shadow)
        .inner_margin(Margin::same(5))
        .show(&mut child, |ui| {
            ui.set_width(width - 12.0);
            ui.spacing_mut().item_spacing = vec2(3.0, 3.0);
            ui.horizontal(|ui| {
                let field = ui.available_width() - 5.0 * 27.0 - 60.0;
                // Enter and Escape are taken before the field sees them: it
                // keeps the keyboard. Enter goes up, to older lines; Shift+Enter
                // down.
                if ui.memory(|m| m.has_focus(find_id())) {
                    ui.input_mut(|i| {
                        if i.consume_key(Modifiers::NONE, Key::Enter) {
                            step = Some(false);
                        } else if i.consume_key(Modifiers::SHIFT, Key::Enter) {
                            step = Some(true);
                        } else if i.consume_key(Modifiers::NONE, Key::Escape) {
                            close = true;
                        }
                    });
                }
                let r = ui.add(
                    egui::TextEdit::singleline(&mut find.query)
                        .hint_text(t.term_find_hint)
                        .font(FontId::proportional(13.0))
                        .desired_width(field)
                        .margin(Margin::symmetric(6, 3))
                        .id(find_id()),
                );
                if r.has_focus() {
                    // Escape is the bar's: egui would take the keyboard away.
                    ui.memory_mut(|m| {
                        m.set_focus_lock_filter(
                            find_id(),
                            EventFilter {
                                tab: false,
                                horizontal_arrows: true,
                                vertical_arrows: false,
                                escape: true,
                            },
                        )
                    });
                }
                if std::mem::take(&mut find.focus) {
                    r.request_focus();
                    let mut state = egui::text_edit::TextEditState::load(ui.ctx(), find_id())
                        .unwrap_or_default();
                    let len = find.query.chars().count();
                    state
                        .cursor
                        .set_char_range(Some(egui::text::CCursorRange::two(
                            egui::text::CCursor::new(0),
                            egui::text::CCursor::new(len),
                        )));
                    state.store(ui.ctx(), find_id());
                }
                if icon_button(ui, CASE, t.match_case, 24.0, find.case, colors).clicked() {
                    find.case ^= true;
                }
                if icon_button(ui, icons::REGEX, t.use_regex, 24.0, find.regex, colors).clicked() {
                    find.regex ^= true;
                }
                let error = match &find.made {
                    Some((_, Err(e))) if !e.is_empty() => Some(e.clone()),
                    _ => None,
                };
                let count = if find.query.is_empty() {
                    String::new()
                } else if error.is_some() {
                    t.bad_regex.to_owned()
                } else if find.found.is_empty() {
                    t.no_matches.to_owned()
                } else {
                    let at = find.current.map_or("?".to_owned(), |i| (i + 1).to_string());
                    fill(t.match_count, &[&at, &find.found.len()])
                };
                let color = if !find.query.is_empty() && find.found.is_empty() {
                    colors.error
                } else {
                    colors.text_muted
                };
                ui.allocate_ui_with_layout(
                    vec2(56.0, 24.0),
                    egui::Layout::right_to_left(egui::Align::Center),
                    |ui| {
                        let r = ui.label(RichText::new(count).size(11.5).color(color));
                        if let Some(error) = &error {
                            r.on_hover_text(error);
                        }
                    },
                );
                if icon_button(ui, ARROW_UP, t.previous_match, 24.0, false, colors).clicked() {
                    step = Some(false);
                }
                if icon_button(ui, ARROW_DOWN, t.next_match, 24.0, false, colors).clicked() {
                    step = Some(true);
                }
                if icon_button(ui, icons::CLOSE, t.close, 24.0, false, colors).clicked() {
                    close = true;
                }
            });
        });
    if close {
        wb.running.terminal.focus = true;
        ui.ctx().request_repaint();
        return;
    }
    if let Some(down) = step {
        let n = find.found.len();
        if n > 0 {
            let at = match (find.current, down) {
                (Some(i), true) => (i + 1) % n,
                (Some(i), false) => (i + n - 1) % n,
                (None, _) => n - 1,
            };
            find.current = Some(at);
            if let Some(session) = wb
                .running
                .terminal
                .tabs
                .get(wb.running.terminal.active)
                .and_then(|tab| tab.session.as_ref())
            {
                session.reveal(find.found[at].start().line);
            }
            ui.ctx().request_repaint();
        }
    }
    wb.running.terminal.find = Some(find);
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use vyron_terminal::Start;

    /// A terminal running `script` with `sh`, shown.
    fn running(wb: &mut Workbench, script: &str) {
        let start = Start {
            directory: None,
            shell: Some(("/bin/sh".into(), vec!["-c".into(), script.into()])),
            history: 100,
            ..Start::default()
        };
        let size = Size {
            columns: 40,
            lines: 5,
            cell_width: 8,
            cell_height: 16,
        };
        let mut tab = Tab::new(None);
        tab.label = Some("serveur".into());
        tab.session = Some(Session::start(&start, size, || {}).unwrap());
        wb.running.terminal.tabs.push(tab);
        wb.running.terminal.active = wb.running.terminal.tabs.len() - 1;
    }

    /// Reads what the shells report until `done`, ten seconds at most.
    fn until(wb: &mut Workbench, ctx: &egui::Context, done: impl Fn(&Workbench) -> bool) {
        let start = std::time::Instant::now();
        while !done(wb) && start.elapsed().as_secs() < 10 {
            wb.terminal_poll(ctx);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(done(wb), "in time");
    }

    // "nora@example.com", written to the clipboard with OSC 52.
    const COPY: &str = "printf '\\033]52;c;bm9yYUBleGFtcGxlLmNvbQ==\\007'; sleep 1";

    #[test]
    fn a_program_asks_before_it_writes_to_the_clipboard() {
        let mut wb = Workbench::new(crate::Options::default());
        let ctx = egui::Context::default();
        let copied = |wb: &Workbench| wb.editing.clipboard.items().next().cloned();

        // Asked by default, with what it would copy; nothing copied yet.
        running(&mut wb, COPY);
        until(&mut wb, &ctx, |wb| {
            wb.running.terminal.clipboard_ask.is_some()
        });
        let asked = wb.running.terminal.clipboard_ask.clone();
        assert_eq!(asked, Some(("serveur".into(), "nora@example.com".into())));
        assert_eq!(copied(&wb), None);
        wb.terminal_clipboard_answer(&ctx, false, false);
        assert_eq!(copied(&wb), None, "denied");
        running(&mut wb, COPY);
        until(&mut wb, &ctx, |wb| {
            wb.running.terminal.clipboard_ask.is_some()
        });
        wb.terminal_clipboard_answer(&ctx, true, false);
        assert_eq!(copied(&wb).as_deref(), Some("nora@example.com"));
        assert!(wb.running.terminal.clipboard_ask.is_none());

        // Never: left, and not asked.
        wb.editing.clipboard = Default::default();
        wb.change_settings(|s| s.terminal.clipboard_write = vyron_settings::ClipboardWrite::Never);
        running(&mut wb, COPY);
        let start = std::time::Instant::now();
        while start.elapsed().as_millis() < 600 {
            wb.terminal_poll(&ctx);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(wb.running.terminal.clipboard_ask.is_none());
        assert_eq!(copied(&wb), None);

        // Always: copied without asking.
        wb.change_settings(|s| s.terminal.clipboard_write = vyron_settings::ClipboardWrite::Always);
        running(&mut wb, COPY);
        until(&mut wb, &ctx, |wb| copied(wb).is_some());
        assert!(wb.running.terminal.clipboard_ask.is_none());
    }

    #[test]
    fn a_command_put_in_a_new_terminal_is_not_run() {
        let mut wb = Workbench::new(crate::Options::default());
        wb.terminal_type("echo Nora\n");
        let tab = &wb.running.terminal.tabs[0];
        // Nothing to run: it is written, without the end of its line.
        assert!(tab.waiting().is_empty());
        assert_eq!(tab.typed(), Some("echo Nora"));
    }

    #[test]
    fn the_first_lines_of_a_command_put_in_a_terminal_do_not_run_either() {
        // A shell that never takes a paste as a whole: it would run the
        // first line as it comes.
        let mut wb = Workbench::new(crate::Options::default());
        let ctx = egui::Context::default();
        running(&mut wb, "cat");
        until(&mut wb, &ctx, |wb| {
            wb.running.terminal.tabs[0].session.is_some()
        });
        wb.terminal_type("echo Nora\r\necho Petit\n");
        wb.terminal_poll(&ctx);
        let tab = &wb.running.terminal.tabs[0];
        assert_eq!(tab.typed(), Some("echo Nora\necho Petit"), "it waits");
        until(&mut wb, &ctx, |wb| wb.message.is_some());
        let said = wb.message.take().map(|m| m.text);
        assert_eq!(said.as_deref(), Some(wb.strings().term_runs_each_line));
        let tab = &wb.running.terminal.tabs[0];
        assert_eq!(tab.typed(), None);
        let shown = tab.session.as_ref().unwrap().all_text();
        assert!(!shown.contains("Nora"), "{shown}");
        // One line has no end to run it: it is written at once.
        wb.terminal_type("echo Nora");
        until(&mut wb, &ctx, |wb| {
            let session = wb.running.terminal.tabs[0].session.as_ref();
            session.is_some_and(|s| s.all_text().contains("echo Nora"))
        });
    }

    #[test]
    fn a_command_of_several_lines_is_written_once_the_shell_takes_it_whole() {
        let mut wb = Workbench::new(crate::Options::default());
        let ctx = egui::Context::default();
        // The shell gets ready a little after it is there.
        running(&mut wb, "sleep 1; printf '\\033[?2004h'; cat -v");
        wb.terminal_type("echo Nora\necho Petit\n");
        wb.terminal_poll(&ctx);
        assert!(wb.running.terminal.tabs[0].typed().is_some());
        until(&mut wb, &ctx, |wb| {
            let session = wb.running.terminal.tabs[0].session.as_ref();
            session.is_some_and(|s| s.all_text().contains("echo Petit"))
        });
        assert!(wb.message.is_none());
        assert_eq!(wb.running.terminal.tabs[0].typed(), None);
        // Between the marks of a paste: a shell runs none of it.
        let session = wb.running.terminal.tabs[0].session.as_ref().unwrap();
        let shown = session.all_text();
        assert!(shown.contains("[200~echo Nora"), "{shown}");
    }

    #[test]
    fn a_command_sent_to_an_ended_terminal_runs_in_a_new_one() {
        let mut wb = Workbench::new(crate::Options::default());
        let ctx = egui::Context::default();
        running(&mut wb, "exit 3");
        until(&mut wb, &ctx, |wb| {
            wb.running.terminal.tabs[0].exited().is_some()
        });
        wb.terminal_run("echo Nora".into());
        // Not kept for the ended one, to be run when it starts again.
        assert!(wb.running.terminal.tabs[0].waiting().is_empty());
        assert_eq!(wb.running.terminal.tabs.len(), 2);
        assert_eq!(wb.running.terminal.active, 1);
        assert_eq!(wb.running.terminal.tabs[1].waiting(), ["echo Nora"]);
    }
}
