//! The terminal of the bottom panel: shells in tabs, drawn cell by cell
//! with the colors of the theme, the keyboard sent as programs expect it,
//! the mouse for selecting, scrolling and opening what the text names.

use crate::chrome::icon_button;
use crate::icons;
use crate::look::{MONO_ITALIC_FAMILY, Palette, mix};
use crate::workbench::{BottomView, Workbench};
use egui::{
    Align2, Color32, CursorIcon, Event, EventFilter, FontFamily, FontId, Frame, Id, Key, Margin,
    Modifiers, PointerButton, Pos2, Rect, RichText, Sense, Stroke, Ui, pos2, vec2,
};
use std::path::PathBuf;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_settings::ThemeKind;
use vyron_terminal::engine::index::{Column, Line, Point, Side};
use vyron_terminal::engine::selection::{Selection, SelectionType};
use vyron_terminal::engine::term::TermMode;
use vyron_terminal::engine::term::cell::Flags;
use vyron_terminal::engine::vte::ansi::{Color, CursorShape, Rgb};
use vyron_terminal::keys::{self, Mods};
use vyron_terminal::links::{self, Link};
use vyron_terminal::shells::{self, Shell};
use vyron_terminal::{Colors, Found, Notice, Search, Session, Size, Start};

/// Lines kept above the screen.
const HISTORY: usize = 10_000;

/// The id of the terminal: whichever tab is shown, the keyboard goes there.
pub(crate) fn focus_id() -> Id {
    Id::unique("vyron-terminal")
}

/// A terminal in its tab.
pub(crate) struct Tab {
    /// The shell, once started.
    pub session: Option<Session>,
    /// The title the program gave.
    pub title: Option<String>,
    /// Why the shell did not start.
    pub error: Option<String>,
    /// The folder it started in.
    pub directory: Option<PathBuf>,
    /// When the bell rang, on egui's clock.
    pub bell: f64,
    /// Text to run once the shell is there.
    pub pending: Vec<String>,
    /// The task it runs, as shown: `cargo: build`.
    pub task: Option<String>,
    /// The name it was given.
    pub label: Option<String>,
    /// The shell it runs; the system's when none.
    pub shell: Option<Shell>,
}

impl Tab {
    fn new(directory: Option<PathBuf>) -> Tab {
        Tab {
            session: None,
            title: None,
            error: None,
            directory,
            bell: f64::NEG_INFINITY,
            pending: Vec::new(),
            task: None,
            label: None,
            shell: None,
        }
    }

    /// The name of the tab: the one it was given, its task, the title of
    /// the program, or the shell's.
    pub(crate) fn name(&self) -> String {
        if let Some(label) = &self.label {
            return label.clone();
        }
        if let Some(task) = &self.task {
            return task.clone();
        }
        if let Some(t) = self.title.as_ref().filter(|t| !t.trim().is_empty()) {
            return t.clone();
        }
        match &self.shell {
            Some(shell) => shell.name.clone(),
            None => shell_name(),
        }
    }

    /// How to start its shell.
    fn start(&self) -> Start {
        Start {
            directory: self.directory.clone(),
            shell: self
                .shell
                .as_ref()
                .map(|s| (s.program.clone(), s.args.clone())),
            history: HISTORY,
        }
    }

    fn exited(&self) -> Option<Option<i32>> {
        self.session.as_ref().and_then(Session::exited)
    }
}

/// The shells installed, looked for once.
pub(crate) fn installed_shells() -> &'static [Shell] {
    static FOUND: std::sync::OnceLock<Vec<Shell>> = std::sync::OnceLock::new();
    FOUND.get_or_init(shells::installed)
}

fn shell_name() -> String {
    let shell = if cfg!(windows) {
        "powershell".to_owned()
    } else {
        std::env::var("SHELL").unwrap_or_else(|_| "sh".to_owned())
    };
    shell
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("sh")
        .trim_end_matches(".exe")
        .to_owned()
}

/// The terminals.
#[derive(Default)]
pub(crate) struct TerminalState {
    /// The tabs.
    pub tabs: Vec<Tab>,
    /// The tab shown.
    pub active: usize,
    /// Give it the keyboard at the next frame.
    pub focus: bool,
    /// The terminal has the keyboard.
    pub focused: bool,
    /// The help card is open.
    pub help: bool,
    /// The last one was closed on purpose: do not open one by itself.
    pub closed: bool,
    /// Wheel movement not yet a whole line.
    wheel: f32,
    /// A mouse button held, as reported to the program.
    held: Option<u8>,
    /// The search in the text of the terminal, when its bar is open.
    pub find: Option<TermFind>,
    /// The tab being named, and the name typed so far.
    pub renaming: Option<(usize, String)>,
    /// Give the field of the name the keyboard at the next frame.
    rename_focus: bool,
    /// The tab shown beside the one with the keyboard, when split.
    pub split: Option<usize>,
    /// The tab that had the keyboard at the last frame.
    shown: usize,
    /// What a program asked to copy, waiting for an answer: the name of
    /// its terminal, and the text.
    pub clipboard_ask: Option<(String, String)>,
}

impl TerminalState {
    /// Keeps the two sides of a split apart: a click on the tab of the
    /// other side swaps them, a side closed ends the split.
    fn fix_split(&mut self) {
        let len = self.tabs.len();
        if let Some(j) = self.split {
            if j >= len {
                self.split = None;
            } else if j == self.active {
                self.split = (self.shown < len && self.shown != j).then_some(self.shown);
            }
        }
        self.shown = self.active;
    }
}

/// A terminal tab being dragged to another place.
struct TabDrag(usize);

/// What a search was made from: the text, then the case and regex options.
type SearchKey = (String, bool, bool);

/// The search bar of the terminal.
#[derive(Default)]
pub(crate) struct TermFind {
    pub query: String,
    pub case: bool,
    pub regex: bool,
    /// The search, for the text and options it was made with.
    made: Option<(SearchKey, Result<Search, String>)>,
    /// What it found, from the top of the history.
    pub found: Vec<Found>,
    /// The place shown.
    pub current: Option<usize>,
    /// Give the field the keyboard, its text selected.
    pub focus: bool,
}

/// The id of the field of the search bar of the terminal.
pub(crate) fn find_id() -> Id {
    Id::unique("vyron-terminal-find")
}

/// The most places looked for at once.
const FIND_LIMIT: usize = 5_000;

/// The colors of the terminal, from the theme: the usual ANSI colors,
/// moved towards those the theme gives errors, success, warnings and info.
fn ansi_colors(p: &Palette, dark: bool) -> Colors {
    let rgb = |c: Color32| Rgb {
        r: c.r(),
        g: c.g(),
        b: c.b(),
    };
    let hex = |v: u32| Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8);
    let base: [u32; 16] = if dark {
        [
            0x1d1f26, 0xe06c75, 0x98c379, 0xe5c07b, 0x61afef, 0xc678dd, 0x56b6c2, 0xc8ccd4,
            0x5c6370, 0xf07a84, 0xa9d68a, 0xf0cc8a, 0x7cc0f7, 0xd68fe8, 0x6fcbd6, 0xffffff,
        ]
    } else {
        [
            0x1f2328, 0xc4314b, 0x1a7f37, 0x9a6700, 0x0b5cc2, 0x8250df, 0x1b7c83, 0x6e7781,
            0x57606a, 0xd94f63, 0x2a9a4a, 0xb88200, 0x2f74d0, 0x9a6ee8, 0x2a929a, 0x8c959f,
        ]
    };
    let mut ansi: [Rgb; 16] = std::array::from_fn(|i| rgb(hex(base[i])));
    for (i, theme) in [(1, p.error), (2, p.success), (3, p.warning), (4, p.info)] {
        ansi[i] = rgb(mix(hex(base[i]), theme, 0.5));
        ansi[i + 8] = rgb(mix(hex(base[i + 8]), theme, 0.35));
    }
    ansi[5] = rgb(mix(hex(base[5]), p.accent, 0.35));
    Colors {
        foreground: rgb(p.text),
        background: rgb(p.surface),
        cursor: rgb(p.caret),
        ansi,
    }
}

fn color32(c: Rgb) -> Color32 {
    Color32::from_rgb(c.r, c.g, c.b)
}

impl Workbench {
    fn terminal_folder(&self) -> Option<PathBuf> {
        self.tree
            .as_ref()
            .map(|t| t.root().to_path_buf())
            .or_else(|| directories::UserDirs::new().map(|u| u.home_dir().to_path_buf()))
    }

    /// Shows the terminal and gives it the keyboard; opens one if there is
    /// none.
    pub(crate) fn show_terminal(&mut self) {
        self.bottom = BottomView::Terminal;
        if !self.settings.layout.bottom_panel {
            self.change_settings(|s| s.layout.bottom_panel = true);
        }
        if self.terminal.tabs.is_empty() {
            self.terminal_new();
        }
        self.terminal.focus = true;
    }

    /// Opens another terminal.
    pub(crate) fn terminal_new(&mut self) {
        let folder = self.terminal_folder();
        self.terminal_open(folder);
    }

    /// The shell of new terminals, from the preferences; the system's when
    /// none is set.
    pub(crate) fn default_shell(&self) -> Option<Shell> {
        let program = self.settings.terminal.shell.trim();
        if program.is_empty() {
            return None;
        }
        let known = installed_shells()
            .iter()
            .find(|s| s.program == program || shells::program_name(&s.program) == program);
        Some(Shell {
            name: known.map_or_else(|| shells::program_name(program), |s| s.name.clone()),
            program: program.to_owned(),
            args: self.settings.terminal.args.clone(),
        })
    }

    /// The terminals to find again at the next launch; not those of tasks,
    /// run again on demand.
    pub(crate) fn terminal_session(&self) -> Vec<vyron_settings::OpenTerminal> {
        let t = &self.terminal;
        let default = self.default_shell();
        t.tabs
            .iter()
            .enumerate()
            .filter(|(_, tab)| tab.task.is_none())
            .map(|(i, tab)| {
                let shell = tab.shell.as_ref().filter(|s| Some(*s) != default.as_ref());
                vyron_settings::OpenTerminal {
                    directory: tab.directory.clone(),
                    name: tab.label.clone(),
                    shell: shell.map(|s| s.program.clone()),
                    args: shell.map(|s| s.args.clone()).unwrap_or_default(),
                    shown: i == t.active,
                    beside: t.split == Some(i),
                }
            })
            .collect()
    }

    /// Opens again the terminals of a session, when there are none: their
    /// shells start once they are shown.
    pub(crate) fn restore_terminals(&mut self, saved: &[vyron_settings::OpenTerminal]) {
        if saved.is_empty() || !self.terminal.tabs.is_empty() {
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
            self.terminal.tabs.push(tab);
        }
        let t = &mut self.terminal;
        t.active = saved.iter().position(|o| o.shown).unwrap_or(0);
        t.shown = t.active;
        t.split = saved
            .iter()
            .position(|o| o.beside)
            .filter(|&i| i != t.active);
        t.closed = false;
        // The panel shows them, if it is open.
        self.bottom = BottomView::Terminal;
    }

    /// Opens the whole text of the terminal shown, history included, in a
    /// new tab, where it can be searched, edited and saved.
    pub(crate) fn terminal_output_to_editor(&mut self) {
        let t = &self.terminal;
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
        let folder = self.terminal_folder();
        self.terminal_open(folder);
        if let Some(tab) = self.terminal.tabs.last_mut() {
            tab.shell = Some(shell);
        }
    }

    /// Opens another terminal in a folder.
    pub(crate) fn terminal_new_in(&mut self, folder: PathBuf) {
        self.terminal_open(Some(folder));
    }

    fn terminal_open(&mut self, folder: Option<PathBuf>) {
        let mut tab = Tab::new(folder);
        tab.shell = self.default_shell();
        self.terminal.tabs.push(tab);
        self.terminal.active = self.terminal.tabs.len() - 1;
        self.terminal.closed = false;
        self.bottom = BottomView::Terminal;
        if !self.settings.layout.bottom_panel {
            self.change_settings(|s| s.layout.bottom_panel = true);
        }
        self.terminal.focus = true;
    }

    /// Runs a task in a terminal of its own, in the folder of the project:
    /// the terminal of its last run, if still there, is replaced.
    pub(crate) fn terminal_task(&mut self, title: String, command: String) {
        let mut tab = Tab::new(self.terminal_folder());
        tab.shell = self.default_shell();
        tab.task = Some(title);
        tab.pending.push(command);
        let t = &mut self.terminal;
        match t.tabs.iter().position(|x| x.task == tab.task) {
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
        self.bottom = BottomView::Terminal;
        if !self.settings.layout.bottom_panel {
            self.change_settings(|s| s.layout.bottom_panel = true);
        }
        self.terminal.focus = true;
    }

    /// Opens the search bar of the terminal, or gives it the keyboard.
    pub(crate) fn terminal_find(&mut self) {
        let find = self.terminal.find.get_or_insert_with(TermFind::default);
        find.focus = true;
    }

    /// Starts naming a terminal tab, in its place in the head of the panel.
    pub(crate) fn terminal_rename(&mut self, index: usize) {
        let t = &mut self.terminal;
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
        if let Some(tab) = self.terminal.tabs.get_mut(index) {
            let name = name.trim();
            tab.label = (!name.is_empty()).then(|| name.to_owned());
        }
    }

    /// Moves a terminal tab to another place, the one shown staying shown.
    pub fn terminal_move(&mut self, from: usize, to: usize) {
        let t = &mut self.terminal;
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
        if self.terminal.tabs.is_empty() {
            self.show_terminal();
            return;
        }
        if self.terminal.split.take().is_some() {
            self.terminal.focus = true;
            return;
        }
        let beside = self.terminal.active;
        let folder = self.terminal.tabs[beside]
            .directory
            .clone()
            .or_else(|| self.terminal_folder());
        let shell = self.terminal.tabs[beside].shell.clone();
        self.terminal_open(folder);
        if let Some(tab) = self.terminal.tabs.last_mut() {
            tab.shell = shell;
        }
        self.terminal.split = Some(beside);
        self.terminal.shown = self.terminal.active;
    }

    /// Closes every terminal but one.
    pub(crate) fn terminal_close_others(&mut self, keep: usize) {
        if keep >= self.terminal.tabs.len() {
            return;
        }
        let tab = self.terminal.tabs.swap_remove(keep);
        self.terminal.tabs = vec![tab];
        self.terminal.active = 0;
        self.terminal.shown = 0;
        self.terminal.split = None;
        self.terminal.renaming = None;
        self.terminal.focus = true;
    }

    /// `Ctrl+\``: to the terminal, or back to the code when it already
    /// has the keyboard.
    pub(crate) fn terminal_toggle(&mut self) {
        let shown = self.settings.layout.bottom_panel && self.bottom == BottomView::Terminal;
        if shown && self.terminal.focused {
            self.change_settings(|s| s.layout.bottom_panel = false);
            self.focus_editor = self.active.is_some();
        } else {
            self.show_terminal();
        }
    }

    /// Closes a terminal, and stops its shell.
    pub(crate) fn terminal_close(&mut self, index: usize) {
        if index >= self.terminal.tabs.len() {
            return;
        }
        self.terminal.tabs.remove(index);
        let t = &mut self.terminal;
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
        let t = &mut self.terminal;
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
        self.terminal_run(text);
    }

    /// Shows the terminal and runs a command in it.
    pub(crate) fn terminal_run(&mut self, text: String) {
        self.show_terminal();
        let t = &mut self.terminal;
        let Some(tab) = t.tabs.get_mut(t.active) else {
            return;
        };
        match &tab.session {
            Some(s) if s.exited().is_none() => {
                s.paste(&text);
                s.write(b"\r".to_vec());
            }
            // Its shell ended: a new one runs it, now. Kept for this one, it
            // would run whenever the shell is started again, long after.
            Some(_) => {
                let folder = tab.directory.clone();
                self.terminal_open(folder);
                let t = &mut self.terminal;
                t.tabs[t.active].pending.push(text);
            }
            None => tab.pending.push(text),
        }
    }

    /// What a program of the terminal asked to copy, as the settings say:
    /// copied, asked about, or left.
    fn terminal_copy_asked(&mut self, ctx: &egui::Context, terminal: String, text: String) {
        use vyron_settings::ClipboardWrite;
        match self.settings.terminal.clipboard_write {
            ClipboardWrite::Always => self.terminal_copy(ctx, text),
            ClipboardWrite::Ask => {
                self.terminal.clipboard_ask = Some((terminal, text));
                ctx.request_repaint();
            }
            ClipboardWrite::Never => {}
        }
    }

    /// Puts what a program of the terminal copied in the clipboard.
    fn terminal_copy(&mut self, ctx: &egui::Context, text: String) {
        self.clipboard.push(&text);
        ctx.copy_text(text);
    }

    /// The answer to a program that asked to copy: once, always, or not.
    pub(crate) fn terminal_clipboard_answer(
        &mut self,
        ctx: &egui::Context,
        copy: bool,
        always: bool,
    ) {
        let Some((_, text)) = self.terminal.clipboard_ask.take() else {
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

    /// Reads what the shells reported.
    pub(crate) fn terminal_poll(&mut self, ctx: &egui::Context) {
        let dark = self.theme().kind == ThemeKind::Dark;
        let palette = ansi_colors(&Palette::of(self.theme()), dark);
        let now = ctx.input(|i| i.time);
        let mut said = Vec::new();
        let mut copies = Vec::new();
        for tab in &mut self.terminal.tabs {
            let name = tab.name();
            let Some(session) = &mut tab.session else {
                continue;
            };
            for notice in session.update(&palette) {
                match notice {
                    Notice::Title(title) => tab.title = Some(title),
                    Notice::ResetTitle => tab.title = None,
                    Notice::Copy(text) => copies.push((name.clone(), text)),
                    Notice::Bell => {
                        tab.bell = now;
                        ctx.request_repaint_after(std::time::Duration::from_millis(400));
                    }
                    Notice::Exited(code) => said.push(code),
                }
            }
            if !tab.pending.is_empty() && session.exited().is_none() {
                for text in std::mem::take(&mut tab.pending) {
                    session.paste(&text);
                    session.write(b"\r".to_vec());
                }
            }
        }
        if !said.is_empty() {
            ctx.request_repaint();
        }
        for (terminal, text) in copies {
            self.terminal_copy_asked(ctx, terminal, text);
        }
    }
}

// ── Header ─────────────────────────────────────────────────────────────

/// The tabs of the terminals and their buttons, in the header of the
/// bottom panel (drawn from right to left).
pub(crate) fn header(wb: &mut Workbench, ui: &mut Ui, t: &Strings, colors: &Palette) {
    if icon_button(
        ui,
        icons::QUESTION,
        t.term_help_button,
        24.0,
        wb.terminal.help,
        colors,
    )
    .clicked()
    {
        wb.terminal.help ^= true;
        wb.terminal.focus = true;
    }
    if !wb.terminal.tabs.is_empty() {
        let open = wb.terminal.find.is_some();
        let tip = match wb.keymap.label(vyron_core::CommandId::Find) {
            Some(keys) => format!("{} ({keys})", t.term_find),
            None => t.term_find.to_owned(),
        };
        if icon_button(ui, icons::SEARCH, &tip, 24.0, open, colors).clicked() {
            if open {
                wb.terminal.find = None;
                wb.terminal.focus = true;
            } else {
                wb.terminal_find();
            }
        }
        let split = wb.terminal.split.is_some();
        let tip = t.command(vyron_core::CommandId::SplitTerminal);
        let tip = match wb.keymap.label(vyron_core::CommandId::SplitTerminal) {
            Some(keys) => format!("{tip} ({keys})"),
            None => tip.to_owned(),
        };
        if icon_button(ui, icons::SPLIT, &tip, 24.0, split, colors).clicked() {
            wb.terminal_split();
        }
        if icon_button(ui, icons::TRASH, t.term_kill, 24.0, false, colors).clicked() {
            let i = wb.terminal.active;
            wb.terminal_close(i);
        }
        if icon_button(ui, icons::CLEAR, t.term_clear, 24.0, false, colors).clicked() {
            wb.terminal_clear();
        }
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
    let named = wb.terminal.tabs.iter().any(|tab| tab.label.is_some());
    if wb.terminal.tabs.len() < 2 && !named && wb.terminal.renaming.is_none() {
        return;
    }
    ui.add_space(6.0);
    let now = ui.input(|i| i.time);
    let mut close = None;
    let mut others = None;
    let mut rename = None;
    let mut moved = None;
    // Names cut to share the room left between the views and the buttons.
    let count = wb.terminal.tabs.len().max(1) as f32;
    let room = (ui.available_width() - 12.0).max(0.0);
    let longest = ((room / count - 44.0) / 7.0).clamp(6.0, 18.0) as usize;
    for i in (0..wb.terminal.tabs.len()).rev() {
        if wb.terminal.renaming.as_ref().is_some_and(|(r, _)| *r == i) {
            name_field(wb, ui, i, t, colors);
            continue;
        }
        let tab = &wb.terminal.tabs[i];
        let active = i == wb.terminal.active;
        let ringing = now - tab.bell < 0.4;
        let mut name = tab.name();
        if name.chars().count() > longest {
            name = name.chars().take(longest - 1).collect::<String>() + "…";
        }
        let ended = tab.exited().is_some();
        let beside = wb.terminal.split == Some(i);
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
                let label = RichText::new(format!("{}  {name}", icons::TERMINAL))
                    .size(12.0)
                    .color(text_color);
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
        let r = r.on_hover_text(t.term_tab_hint);
        if r.clicked() {
            wb.terminal.active = i;
            wb.terminal.focus = true;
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
            let alone = wb.terminal.tabs.len() < 2;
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

/// The menu of the shells: a new terminal with one of them, and the one
/// new terminals start with.
fn shell_menu(wb: &mut Workbench, button: &egui::Response, t: &Strings) {
    egui::Popup::menu(button).show(|ui| {
        ui.set_min_width(200.0);
        let default = wb.settings.terminal.shell.trim().to_owned();
        let shells = installed_shells();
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
    let Some((_, text)) = wb.terminal.renaming.as_mut() else {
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
    if std::mem::take(&mut wb.terminal.rename_focus) {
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
        wb.terminal.renaming = None;
    } else if enter || r.lost_focus() {
        let name = text.clone();
        wb.terminal.renaming = None;
        wb.terminal_set_name(index, &name);
    } else {
        return;
    }
    wb.terminal.focus = true;
}

// ── Body ───────────────────────────────────────────────────────────────

/// The terminal shown, filling the panel.
pub(crate) fn show(wb: &mut Workbench, ui: &mut Ui, t: &Strings, colors: &Palette) {
    if wb.terminal.tabs.is_empty() {
        if wb.terminal.closed {
            empty(wb, ui, t, colors);
            return;
        }
        wb.terminal_new();
    }
    if wb.terminal.active >= wb.terminal.tabs.len() {
        wb.terminal.active = 0;
    }
    if wb.terminal.help {
        help_card(wb, ui, t, colors);
    }
    clipboard_ask(wb, ui, t, colors);
    let size = wb.settings.appearance.editor_font_size;
    let font = FontId::monospace(size);
    let italic = FontId::new(size, FontFamily::Name(MONO_ITALIC_FAMILY.into()));
    let (row_h, cell_w) = ui.fonts_mut(|f| (f.row_height(&font).ceil(), f.glyph_width(&font, '0')));
    let rect = ui.available_rect_before_wrap();
    let rect = Rect::from_min_size(rect.min, vec2(rect.width(), rect.height().max(row_h)));
    ui.allocate_rect(rect, Sense::hover());
    // Split: the other side is drawn as it is, and a click gives it the
    // keyboard.
    wb.terminal.fix_split();
    let rect = match wb.terminal.split {
        Some(other) if rect.width() > 24.0 * cell_w => {
            let half = (rect.width() / 2.0).floor();
            let left = Rect::from_min_size(rect.min, vec2(half - 1.0, rect.height()));
            let right = Rect::from_min_max(pos2(rect.left() + half + 1.0, rect.top()), rect.max);
            let (mine, theirs) = if other < wb.terminal.active {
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
    let waker = wb.waker();
    let tab = &mut wb.terminal.tabs[wb.terminal.active];
    if tab.session.is_none() && tab.error.is_none() {
        let start = tab.start();
        match Session::start(&start, grid, waker) {
            Ok(s) => tab.session = Some(s),
            Err(e) => tab.error = Some(e.to_string()),
        }
    }
    if let Some(error) = tab.error.clone() {
        failed(wb, ui, rect, &error, t, colors);
        return;
    }
    let Some(session) = tab.session.as_mut() else {
        return;
    };
    session.resize(grid);

    if std::mem::take(&mut wb.terminal.focus) {
        response.request_focus();
    }
    if response.clicked() || response.drag_started() {
        response.request_focus();
    }
    let focused = response.has_focus();
    wb.terminal.focused = focused;

    let mac = ui.ctx().os() == egui::os::OperatingSystem::Mac;
    let geometry = Geometry {
        origin,
        cell_w,
        row_h,
        columns,
        lines,
    };
    let restart = keyboard(wb, ui, focused, mac);
    if restart {
        let t = &mut wb.terminal;
        if let Some(tab) = t.tabs.get_mut(t.active) {
            tab.session = None;
            tab.title = None;
            // What was sent to the shell that ended is not run by the new one.
            tab.pending.clear();
        }
        ui.ctx().request_repaint();
        return;
    }
    let link = mouse(wb, ui, &response, &geometry, mac, t);
    if let Some(link) = link {
        open_link(wb, ui, link, t);
    }

    let dark = wb.theme().kind == ThemeKind::Dark;
    let palette = ansi_colors(colors, dark);
    let tab = &wb.terminal.tabs[wb.terminal.active];
    let Some(session) = tab.session.as_ref() else {
        return;
    };
    // The places found, made again each frame: the text moves.
    if let Some(find) = wb.terminal.find.as_mut() {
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
    let (found, current) = match &wb.terminal.find {
        Some(f) => (&f.found[..], f.current),
        None => (&[][..], None),
    };
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, color32(palette.background));
    let offset = draw(
        session, &painter, &geometry, &palette, colors, &font, &italic, focused, found, current,
    );
    if wb.terminal.find.is_some() {
        find_bar(wb, ui, rect, t, colors);
    }
    let tab = &wb.terminal.tabs[wb.terminal.active];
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
            wb.terminal.focus = true;
        }
    }

    // The shell ended: what now.
    if let Some(code) = tab.exited() {
        let text = match code {
            Some(c) => fill(t.term_exited, &[&c]),
            None => t.term_exited_plain.to_owned(),
        };
        let band = Rect::from_min_max(pos2(rect.left(), rect.bottom() - 30.0), rect.max);
        painter.rect_filled(band, 0.0, mix(colors.surface_alt, colors.warning, 0.12));
        painter.text(
            pos2(band.left() + 10.0, band.center().y),
            Align2::LEFT_CENTER,
            format!("{}  {text}  {}", icons::INFO, t.term_restart_hint),
            FontId::proportional(12.5),
            colors.text,
        );
    }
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
    let waker = wb.waker();
    let dark = wb.theme().kind == ThemeKind::Dark;
    let palette = ansi_colors(colors, dark);
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, color32(palette.background));
    let Some(tab) = wb.terminal.tabs.get_mut(index) else {
        return;
    };
    if tab.session.is_none() && tab.error.is_none() {
        let start = tab.start();
        match Session::start(&start, grid, waker) {
            Ok(s) => tab.session = Some(s),
            Err(e) => tab.error = Some(e.to_string()),
        }
    }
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
            &palette,
            colors,
            font,
            italic,
            false,
            &[],
            None,
        );
    }
    // Dimmed a little: the keyboard is on the other side.
    painter.rect_filled(rect, 0.0, colors.background.gamma_multiply(0.18));
    let r = ui.interact(rect, focus_id().with("other side"), Sense::click());
    if r.clicked() {
        wb.terminal.active = index;
        wb.terminal.focus = true;
        wb.terminal.find = None;
    }
}

/// Where the cells are.
struct Geometry {
    origin: Pos2,
    cell_w: f32,
    row_h: f32,
    columns: u16,
    lines: u16,
}

impl Geometry {
    /// The cell under a point of the screen (row of the screen, column), and
    /// on which half of it.
    fn cell(&self, pos: Pos2) -> (usize, usize, Side) {
        let x = (pos.x - self.origin.x) / self.cell_w;
        let y = (pos.y - self.origin.y) / self.row_h;
        let column = (x.max(0.0) as usize).min(self.columns as usize - 1);
        let row = (y.max(0.0) as usize).min(self.lines as usize - 1);
        let side = if x - x.floor() < 0.5 {
            Side::Left
        } else {
            Side::Right
        };
        (row, column, side)
    }
}

fn point(row: usize, column: usize, offset: usize) -> Point {
    Point::new(Line(row as i32 - offset as i32), Column(column))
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
            ui.label(RichText::new(fill(t.term_failed, &[&error])).color(colors.text));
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
        let t = &mut wb.terminal;
        if let Some(tab) = t.tabs.get_mut(t.active) {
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
                        wb.terminal.help = false;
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

// ── Keyboard ───────────────────────────────────────────────────────────

fn egui_key(key: Key) -> Option<keys::Key> {
    use keys::Key as K;
    Some(match key {
        Key::Enter => K::Enter,
        Key::Backspace => K::Backspace,
        Key::Tab => K::Tab,
        Key::Escape => K::Escape,
        Key::ArrowUp => K::Up,
        Key::ArrowDown => K::Down,
        Key::ArrowLeft => K::Left,
        Key::ArrowRight => K::Right,
        Key::Home => K::Home,
        Key::End => K::End,
        Key::PageUp => K::PageUp,
        Key::PageDown => K::PageDown,
        Key::Insert => K::Insert,
        Key::Delete => K::Delete,
        Key::F1 => K::F(1),
        Key::F2 => K::F(2),
        Key::F3 => K::F(3),
        Key::F4 => K::F(4),
        Key::F5 => K::F(5),
        Key::F6 => K::F(6),
        Key::F7 => K::F(7),
        Key::F8 => K::F(8),
        Key::F9 => K::F(9),
        Key::F10 => K::F(10),
        Key::F11 => K::F(11),
        Key::F12 => K::F(12),
        Key::Space => K::Char(' '),
        Key::OpenBracket => K::Char('['),
        Key::CloseBracket => K::Char(']'),
        Key::Backslash => K::Char('\\'),
        Key::Minus => K::Char('-'),
        Key::Slash => K::Char('/'),
        Key::Questionmark => K::Char('?'),
        Key::Backtick => K::Char('`'),
        k => {
            let name = k.name();
            let mut chars = name.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) if c.is_ascii_alphanumeric() => K::Char(c.to_ascii_lowercase()),
                _ => return None,
            }
        }
    })
}

/// Sends the keyboard to the shell. Returns true when a new shell should
/// start (Enter after the old one ended).
fn keyboard(wb: &mut Workbench, ui: &mut Ui, focused: bool, mac: bool) -> bool {
    if !focused {
        return false;
    }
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
    let t = &mut wb.terminal;
    let Some(session) = t.tabs.get(t.active).and_then(|tab| tab.session.as_ref()) else {
        return false;
    };
    let ended = session.exited().is_some();
    let mut restart = false;
    let mut copied = None;
    let lines = session.size().lines as i32;
    ui.input_mut(|i| {
        let held = i.modifiers;
        i.events.retain(|event| {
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

fn ctrl() -> Mods {
    Mods {
        shift: false,
        ctrl: true,
        alt: false,
    }
}

/// A key pressed; true when the terminal used it.
fn key_event(
    session: &Session,
    key: Key,
    m: Modifiers,
    mac: bool,
    lines: i32,
    copied: &mut Option<String>,
) -> bool {
    // The keys of the window (Command on a Mac) are not the shell's.
    if m.mac_cmd {
        if key == Key::K {
            session.clear();
            return true;
        }
        return false;
    }
    // Shift with the page keys moves in the history.
    if m.shift && !m.ctrl && !m.alt {
        match key {
            Key::PageUp => {
                session.scroll(lines - 1);
                return true;
            }
            Key::PageDown => {
                session.scroll(-(lines - 1));
                return true;
            }
            _ => {}
        }
    }
    // Control+Shift+C copies, as in the terminals of Linux.
    if m.ctrl && m.shift && key == Key::C && !mac {
        if let Some(s) = session.lock().selection_to_string() {
            *copied = Some(s);
        }
        return true;
    }
    let Some(k) = egui_key(key) else {
        return false;
    };
    // Text is sent by the text events; only Control makes a letter a key.
    if matches!(k, keys::Key::Char(_)) && !m.ctrl {
        return false;
    }
    let mods = Mods {
        shift: m.shift,
        ctrl: m.ctrl,
        alt: m.alt,
    };
    session.key(k, mods)
}

// ── Mouse ──────────────────────────────────────────────────────────────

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
    let state = &mut wb.terminal;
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
                } if response.rect.contains(pos) => {
                    let b = match button {
                        PointerButton::Primary => 0,
                        PointerButton::Middle => 1,
                        PointerButton::Secondary => 2,
                        _ => continue,
                    };
                    let (row, column, _) = g.cell(pos);
                    report(session, mode, b, modifiers, column, row, pressed);
                    state.held = pressed.then_some(b);
                }
                Event::PointerMoved(pos)
                    if response.rect.contains(pos)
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
        if let Some(link) = links::at(&session.line_text(row), column) {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            response.clone().on_hover_text_at_pointer(t.term_open_hint);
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
            let i = wb.terminal.active;
            wb.terminal_close(i);
        }
        Some(4) => wb.terminal.help = true,
        Some(5) => {
            if let Some(text) = arboard::Clipboard::new()
                .ok()
                .and_then(|mut c| c.get_text().ok())
            {
                session.paste(&text);
            }
            wb.terminal.focus = true;
        }
        Some(6) => session.select_all(),
        Some(7) => wb.terminal_find(),
        Some(8) => wb.terminal_output_to_editor(),
        Some(9) => wb.terminal_split(),
        _ => {}
    }
    open
}

/// Tells a program about the mouse, as xterm does.
fn report(
    session: &Session,
    mode: TermMode,
    button: u8,
    m: Modifiers,
    column: usize,
    row: usize,
    pressed: bool,
) {
    let mut code = button;
    if m.shift {
        code += 4;
    }
    if m.alt {
        code += 8;
    }
    if m.ctrl {
        code += 16;
    }
    if mode.contains(TermMode::SGR_MOUSE) {
        let end = if pressed { 'M' } else { 'm' };
        session.write(format!("\x1b[<{code};{};{}{end}", column + 1, row + 1).into_bytes());
    } else {
        // The old encoding: one byte each, released buttons are 3.
        let code = if pressed || button >= 64 { code } else { 3 };
        let at = |v: usize| (32 + 1 + v).min(255) as u8;
        session.write(vec![0x1b, b'[', b'M', 32 + code, at(column), at(row)]);
    }
}

fn open_link(wb: &mut Workbench, ui: &Ui, link: Link, t: &Strings) {
    match link {
        Link::Url(url) => ui.ctx().open_url(egui::OpenUrl::new_tab(url)),
        Link::File { path, line, column } => {
            let given = PathBuf::from(&path);
            let tab_dir = wb
                .terminal
                .tabs
                .get(wb.terminal.active)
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
            match candidates.into_iter().find(|p| p.is_file()) {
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

// ── Drawing ────────────────────────────────────────────────────────────

/// A piece of a line drawn in one go.
struct Run {
    row: usize,
    column: usize,
    text: String,
    color: Color32,
    italic: bool,
    bold: bool,
    underline: bool,
    strike: bool,
}

/// Draws the screen; returns how far up in the history it is.
#[allow(clippy::too_many_arguments)]
fn draw(
    session: &Session,
    painter: &egui::Painter,
    g: &Geometry,
    k: &Colors,
    colors: &Palette,
    font: &FontId,
    italic: &FontId,
    focused: bool,
    found: &[Found],
    current: Option<usize>,
) -> usize {
    let term = session.lock();
    let content = term.renderable_content();
    let offset = content.display_offset;
    let changed = content.colors;
    let selection = content.selection;
    let cursor = content.cursor;
    let default_bg = k.background;
    let selected_bg = colors.selection;
    let cell_rect = |row: usize, column: usize, width: usize| {
        Rect::from_min_size(
            pos2(
                g.origin.x + column as f32 * g.cell_w,
                g.origin.y + row as f32 * g.row_h,
            ),
            vec2(g.cell_w * width as f32, g.row_h),
        )
    };
    let paint_run = |run: &Run| {
        if run.text.trim().is_empty() && !run.underline && !run.strike {
            return;
        }
        let rect = cell_rect(run.row, run.column, run.text.chars().count());
        let f = if run.italic { italic } else { font };
        painter.text(rect.min, Align2::LEFT_TOP, &run.text, f.clone(), run.color);
        if run.bold {
            painter.text(
                rect.min + vec2(0.6, 0.0),
                Align2::LEFT_TOP,
                &run.text,
                f.clone(),
                run.color,
            );
        }
        if run.underline {
            let y = rect.bottom() - 2.0;
            painter.hline(rect.x_range(), y, Stroke::new(1.0, run.color));
        }
        if run.strike {
            painter.hline(rect.x_range(), rect.center().y, Stroke::new(1.0, run.color));
        }
    };

    let mut run: Option<Run> = None;
    let mut bg_run: Option<(usize, usize, usize, Color32)> = None;
    let flush_bg = |bg: &mut Option<(usize, usize, usize, Color32)>| {
        if let Some((row, column, width, color)) = bg.take() {
            painter.rect_filled(cell_rect(row, column, width), 0.0, color);
        }
    };
    // Backgrounds first, then text, so that wide letters are not cut.
    let mut texts: Vec<Run> = Vec::new();
    let mut singles: Vec<(usize, usize, usize, String, Color32, bool)> = Vec::new();
    for indexed in content.display_iter {
        let cell = indexed.cell;
        let p = indexed.point;
        let row = (p.line.0 + offset as i32) as usize;
        let column = p.column.0;
        if cell
            .flags
            .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
        {
            continue;
        }
        let width = if cell.flags.contains(Flags::WIDE_CHAR) {
            2
        } else {
            1
        };
        // Bold makes the eight first colors bright, as terminals do.
        let fg_color = match cell.fg {
            Color::Named(n) if cell.flags.contains(Flags::BOLD) && (n as usize) < 8 => {
                Color::Indexed(n as u8 + 8)
            }
            c => c,
        };
        let mut fg = k.resolve(fg_color, changed);
        let mut bg = k.resolve(cell.bg, changed);
        if cell.flags.contains(Flags::DIM) {
            fg = Rgb {
                r: (fg.r as u16 * 2 / 3) as u8,
                g: (fg.g as u16 * 2 / 3) as u8,
                b: (fg.b as u16 * 2 / 3) as u8,
            };
        }
        if cell.flags.contains(Flags::INVERSE) {
            std::mem::swap(&mut fg, &mut bg);
        }
        let mut bg32 = color32(bg);
        let selected = selection.is_some_and(|s| s.contains(p));
        if selected {
            bg32 = selected_bg;
        }
        // Found by the search: lit, the place shown more.
        let hit = found.partition_point(|m| *m.start() <= p);
        let lit = hit.checked_sub(1).filter(|&i| p <= *found[i].end());
        if let Some(i) = lit {
            bg32 = if Some(i) == current {
                mix(bg32, colors.accent, 0.75)
            } else {
                mix(bg32, colors.warning, 0.45)
            };
        }
        // Background, merged along the line.
        if bg != default_bg || selected || lit.is_some() {
            match &mut bg_run {
                Some((r, c, w, color)) if *r == row && *c + *w == column && *color == bg32 => {
                    *w += width;
                }
                _ => {
                    flush_bg(&mut bg_run);
                    bg_run = Some((row, column, width, bg32));
                }
            }
        } else {
            flush_bg(&mut bg_run);
        }
        // Text.
        let fg32 = color32(fg);
        let hidden = cell.flags.contains(Flags::HIDDEN);
        let c = if hidden { ' ' } else { cell.c };
        let zero = cell.zerowidth().filter(|z| !z.is_empty());
        let italic_cell = cell.flags.contains(Flags::ITALIC);
        let bold = cell.flags.contains(Flags::BOLD);
        let underline = cell.flags.intersects(Flags::ALL_UNDERLINES);
        let strike = cell.flags.contains(Flags::STRIKEOUT);
        if !c.is_ascii() || zero.is_some() || width == 2 {
            if let Some(r) = run.take() {
                texts.push(r);
            }
            let mut s = c.to_string();
            if let Some(z) = zero {
                s.extend(z.iter());
            }
            singles.push((row, column, width, s, fg32, italic_cell));
            continue;
        }
        let same = run.as_ref().is_some_and(|r| {
            r.row == row
                && r.column + r.text.len() == column
                && r.color == fg32
                && r.italic == italic_cell
                && r.bold == bold
                && r.underline == underline
                && r.strike == strike
        });
        if same {
            if let Some(r) = run.as_mut() {
                r.text.push(c);
            }
        } else {
            if let Some(r) = run.take() {
                texts.push(r);
            }
            run = Some(Run {
                row,
                column,
                text: c.to_string(),
                color: fg32,
                italic: italic_cell,
                bold,
                underline,
                strike,
            });
        }
    }
    flush_bg(&mut bg_run);
    if let Some(r) = run.take() {
        texts.push(r);
    }
    for r in &texts {
        paint_run(r);
    }
    for (row, column, width, s, color, it) in &singles {
        let rect = cell_rect(*row, *column, *width);
        let f = if *it { italic } else { font };
        painter.text(rect.center(), Align2::CENTER_CENTER, s, f.clone(), *color);
    }

    // The caret.
    let row = cursor.point.line.0 + offset as i32;
    if row >= 0 && (row as usize) < g.lines as usize && cursor.shape != CursorShape::Hidden {
        let row = row as usize;
        let column = cursor.point.column.0.min(g.columns as usize - 1);
        let wide = term.grid()[cursor.point].flags.contains(Flags::WIDE_CHAR);
        let rect = cell_rect(row, column, if wide { 2 } else { 1 });
        let caret = color32(k.cursor);
        match (focused, cursor.shape) {
            (false, _) | (_, CursorShape::HollowBlock) => {
                painter.rect_stroke(rect, 1.0, Stroke::new(1.0, caret), egui::StrokeKind::Inside);
            }
            (true, CursorShape::Beam) => {
                painter.rect_filled(
                    Rect::from_min_size(rect.min, vec2(2.0, rect.height())),
                    0.0,
                    caret,
                );
            }
            (true, CursorShape::Underline) => {
                painter.rect_filled(
                    Rect::from_min_max(pos2(rect.left(), rect.bottom() - 2.0), rect.max),
                    0.0,
                    caret,
                );
            }
            (true, _) => {
                painter.rect_filled(rect, 1.0, caret);
                let cell = &term.grid()[cursor.point];
                if cell.c != ' ' {
                    painter.text(
                        rect.center(),
                        Align2::CENTER_CENTER,
                        cell.c,
                        font.clone(),
                        color32(k.background),
                    );
                }
            }
        }
    }
    offset
}

/// The search bar, at the top right of the terminal.
/// A program asked to copy: what, and the answers.
fn clipboard_ask(wb: &mut Workbench, ui: &mut Ui, t: &Strings, colors: &Palette) {
    let Some((terminal, text)) = &wb.terminal.clipboard_ask else {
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

fn find_bar(wb: &mut Workbench, ui: &mut Ui, rect: Rect, t: &Strings, colors: &Palette) {
    let Some(mut find) = wb.terminal.find.take() else {
        return;
    };
    let width = 380.0_f32.min(rect.width() - 16.0);
    if width < 160.0 {
        wb.terminal.find = Some(find);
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
        wb.terminal.focus = true;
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
                .terminal
                .tabs
                .get(wb.terminal.active)
                .and_then(|tab| tab.session.as_ref())
            {
                session.reveal(find.found[at].start().line);
            }
            ui.ctx().request_repaint();
        }
    }
    wb.terminal.find = Some(find);
}

/// The arrows of the search bar, and its option of case.
const ARROW_UP: &str = "\u{EAA1}";
const ARROW_DOWN: &str = "\u{EA9A}";
const CASE: &str = "\u{EAB1}";

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    /// A terminal running `script` with `sh`, shown.
    fn running(wb: &mut Workbench, script: &str) {
        let start = Start {
            directory: None,
            shell: Some(("/bin/sh".into(), vec!["-c".into(), script.into()])),
            history: 100,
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
        wb.terminal.tabs.push(tab);
        wb.terminal.active = wb.terminal.tabs.len() - 1;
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
        let copied = |wb: &Workbench| wb.clipboard.items().next().cloned();

        // Asked by default, with what it would copy; nothing copied yet.
        running(&mut wb, COPY);
        until(&mut wb, &ctx, |wb| wb.terminal.clipboard_ask.is_some());
        let asked = wb.terminal.clipboard_ask.clone();
        assert_eq!(asked, Some(("serveur".into(), "nora@example.com".into())));
        assert_eq!(copied(&wb), None);
        wb.terminal_clipboard_answer(&ctx, false, false);
        assert_eq!(copied(&wb), None, "denied");
        running(&mut wb, COPY);
        until(&mut wb, &ctx, |wb| wb.terminal.clipboard_ask.is_some());
        wb.terminal_clipboard_answer(&ctx, true, false);
        assert_eq!(copied(&wb).as_deref(), Some("nora@example.com"));
        assert!(wb.terminal.clipboard_ask.is_none());

        // Never: left, and not asked.
        wb.clipboard = Default::default();
        wb.change_settings(|s| s.terminal.clipboard_write = vyron_settings::ClipboardWrite::Never);
        running(&mut wb, COPY);
        let start = std::time::Instant::now();
        while start.elapsed().as_millis() < 600 {
            wb.terminal_poll(&ctx);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(wb.terminal.clipboard_ask.is_none());
        assert_eq!(copied(&wb), None);

        // Always: copied without asking.
        wb.change_settings(|s| s.terminal.clipboard_write = vyron_settings::ClipboardWrite::Always);
        running(&mut wb, COPY);
        until(&mut wb, &ctx, |wb| copied(wb).is_some());
        assert!(wb.terminal.clipboard_ask.is_none());
    }

    #[test]
    fn a_command_sent_to_an_ended_terminal_runs_in_a_new_one() {
        let mut wb = Workbench::new(crate::Options::default());
        let ctx = egui::Context::default();
        running(&mut wb, "exit 3");
        until(&mut wb, &ctx, |wb| wb.terminal.tabs[0].exited().is_some());
        wb.terminal_run("echo Nora".into());
        // Not kept for the ended one, to be run when it starts again.
        assert!(wb.terminal.tabs[0].pending.is_empty());
        assert_eq!(wb.terminal.tabs.len(), 2);
        assert_eq!(wb.terminal.active, 1);
        assert_eq!(wb.terminal.tabs[1].pending, ["echo Nora"]);
    }
}
