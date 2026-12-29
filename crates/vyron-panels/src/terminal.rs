//! The terminal of the bottom panel: shells in tabs, drawn cell by cell
//! with the colors of the theme, the keyboard sent as programs expect it,
//! the mouse for selecting, scrolling and opening what the text names.

use crate::terminal_look::{Look, is_drawn, readable};
use egui::{Align2, Color32, FontId, Id, Key, Modifiers, Pos2, Rect, Stroke, pos2, vec2};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use vyron_container::Run as Inside;
use vyron_core::process::{Ended, plain, shell_starts_in};
use vyron_panel::look::{Palette, mix};
use vyron_terminal::engine::index::{Column, Line, Point, Side};
use vyron_terminal::engine::term::TermMode;
use vyron_terminal::engine::term::cell::{Cell, Flags};
use vyron_terminal::engine::term::color::Colors as Changed;
use vyron_terminal::engine::vte::ansi::{Color, CursorShape, Rgb};
use vyron_terminal::keys::{self, Mods};
use vyron_terminal::shells::{self, Asked, Shell};
use vyron_terminal::{Colors, Found, Search, Session, Size, Start};

/// Lines kept above the screen.
pub const HISTORY: usize = 10_000;

/// The id of the terminal: whichever tab is shown, the keyboard goes there.
pub fn focus_id() -> Id {
    Id::unique("vyron-terminal")
}

/// A text to write in a terminal without running it.
struct Typed {
    text: String,
    /// When the shell was first there to take it.
    since: Option<Instant>,
}

/// How long a text of several lines waits for the shell to say that it takes
/// a paste as a whole: it does with its first prompt, or never.
const TAKES_PASTES: Duration = Duration::from_secs(5);

/// What became of the text to write in a terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sent {
    /// Nothing is left to write.
    All,
    /// It waits for the shell.
    Waits,
    /// It was given up: the shell would run each of its lines.
    GivenUp,
}

/// The other computer of a terminal, when its shell runs there.
pub struct There {
    /// Its name, as the person gives it.
    pub computer: String,
    /// The folder of the project there, with its computer.
    pub address: String,
    /// Where the shell starts there, from the root.
    pub folder: String,
    /// The `ssh` to start, once it may be.
    pub ssh: Option<Start>,
    /// Whether the shell there began: before, `ssh` makes the connection.
    pub began: Arc<AtomicBool>,
}

impl There {
    /// A place there, nothing started yet.
    pub fn new(computer: String, address: String, folder: String) -> There {
        There {
            computer,
            address,
            folder,
            ssh: None,
            began: Arc::default(),
        }
    }

    /// Whether the shell there began.
    pub fn has_begun(&self) -> bool {
        self.began.load(Ordering::Relaxed)
    }
}

/// A terminal in its tab.
pub struct Tab {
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
    /// Lines to run once the shell is there.
    waiting: Vec<String>,
    /// Text to write once the shell can take it.
    typed: Option<Typed>,
    /// The task it runs, as shown: `cargo: build`.
    pub task: Option<String>,
    /// The command of its task.
    pub command: Option<String>,
    /// What it builds, and the project: read at its end by Build Center.
    pub builds: Option<(vyron_filesystem::tasks::Task, PathBuf)>,
    /// How its shell runs that command and ends with it, when it can.
    asked: Option<Asked>,
    /// When it started.
    since: Instant,
    /// Which run of its task it is, for the journal: none when its end will
    /// not be known.
    pub run: Option<String>,
    /// How the task ended, and how long it ran.
    over: Option<(Ended, Duration)>,
    /// The name it was given.
    pub label: Option<String>,
    /// The shell it runs; the system's when none.
    pub shell: Option<Shell>,
    /// The other computer its shell runs on; this one when none.
    pub there: Option<There>,
    /// The container its shell runs in; none when it runs on the computer.
    pub inside: Option<Inside>,
}

impl Tab {
    /// A tab, its shell not started yet.
    pub fn new(directory: Option<PathBuf>) -> Tab {
        Tab {
            session: None,
            title: None,
            error: None,
            directory,
            bell: f64::NEG_INFINITY,
            waiting: Vec::new(),
            builds: None,
            typed: None,
            task: None,
            command: None,
            asked: None,
            since: Instant::now(),
            run: None,
            over: None,
            label: None,
            shell: None,
            there: None,
            inside: None,
        }
    }

    /// Puts it in a container, with the shell of the person there. A task
    /// wants one whose end is known: `sh` when that one is not.
    pub fn goes_in(&mut self, run: Inside, for_a_task: bool) {
        let shell = |program: &str| Shell {
            name: shells::program_name(program),
            program: program.to_owned(),
            args: vec!["-l".to_owned()],
        };
        let mut own = shell(&run.of().inside.shell);
        if for_a_task && shells::to_run(Some(&own), "").is_none() {
            own = shell("/bin/sh");
        }
        self.shell = Some(own);
        self.inside = Some(run);
    }

    /// Whether `ssh` still makes the connection: nothing typed is for the
    /// shell yet, and nothing says why it takes time.
    pub fn is_connecting(&self) -> bool {
        let session = self.session.as_ref().filter(|s| s.exited().is_none());
        let begun = self.there.as_ref().is_none_or(There::has_begun);
        !begun && session.is_some_and(|session| !session.says_something())
    }

    /// Runs the command of a task in the shell chosen before. True when the
    /// shell starts with it and ends with it: it must start now. Else the
    /// command is typed in the shell once it is there, and nobody knows how it
    /// ends. The caller asked before whether the folder is trusted.
    pub fn run_task(&mut self, title: String, command: String) -> bool {
        self.task = Some(title);
        self.asked = shells::to_run(self.shell.as_ref(), &command);
        self.command = Some(command.clone());
        if self.asked.is_none() {
            self.run_when_ready(command);
        }
        self.asked.is_some()
    }

    /// Holds its shell, just started, or why it did not.
    pub fn started(&mut self, session: std::io::Result<Session>) {
        self.since = Instant::now();
        match session {
            Ok(session) => {
                self.session = Some(session);
                if let Some(run) = &self.inside {
                    run.began();
                }
            }
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    /// Its shell ended: how the task did, when it was started with it.
    pub fn ends(&mut self) -> Option<&(Ended, Duration)> {
        let session = self.session.as_ref().filter(|_| self.asked.is_some())?;
        let code = session.exited()?;
        let ended = if session.lost() {
            Ended::Lost
        } else if session.interrupted() {
            // Even with the code 0: a server stopped this way says so.
            Ended::Stopped
        } else {
            Ended::with(code)
        };
        self.over = Some((ended, self.since.elapsed()));
        self.over.as_ref()
    }

    /// How its task ended, once it has.
    pub fn over(&self) -> Option<&(Ended, Duration)> {
        self.over.as_ref()
    }

    /// Runs a line in the shell, once it is there. The caller asked before
    /// whether the folder is trusted.
    pub fn run_when_ready(&mut self, line: String) {
        self.waiting.push(line);
    }

    /// Whether its shell works in its folder. `cmd` does not in a share, nor
    /// where the path is too long: it goes to the folder of Windows, where a
    /// line of the project must not run.
    pub fn stays_in_its_folder(&self) -> bool {
        let program = self
            .shell
            .as_ref()
            .map(|s| shells::program_name(&s.program));
        !program.is_some_and(|name| name.eq_ignore_ascii_case("cmd"))
            || self.directory.as_deref().is_none_or(shell_starts_in)
    }

    /// The lines that wait for the shell, to be run.
    pub fn waiting(&self) -> &[String] {
        &self.waiting
    }

    /// Writes a text in the shell for the person to run it or not, once the
    /// shell can take it without running anything.
    pub fn write_when_safe(&mut self, text: &str) {
        // The end of a line would run it, and some keys too.
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        let text = text.trim_end();
        let keys = |c: &char| !c.is_control() || matches!(c, '\n' | '\t');
        self.typed = Some(Typed {
            text: text.chars().filter(keys).collect(),
            since: None,
        });
    }

    /// The text that waits to be written.
    pub fn typed(&self) -> Option<&str> {
        self.typed.as_ref().map(|t| t.text.as_str())
    }

    /// Gives the shell, if it is there, the lines to run and the text to
    /// write.
    pub fn send_waiting(&mut self) -> Sent {
        if self.is_connecting() {
            // Its shell wakes the window.
            return Sent::All;
        }
        let session = self.session.as_ref().filter(|s| s.exited().is_none());
        let Some(session) = session else {
            return Sent::All;
        };
        for line in std::mem::take(&mut self.waiting) {
            session.run_line(&line);
        }
        let Some(mut typed) = self.typed.take() else {
            return Sent::All;
        };
        // One line runs nothing before its end is typed.
        if !typed.text.contains('\n') || session.takes_whole_pastes() {
            session.paste(&typed.text);
            return Sent::All;
        }
        if typed.since.get_or_insert_with(Instant::now).elapsed() > TAKES_PASTES {
            return Sent::GivenUp;
        }
        self.typed = Some(typed);
        Sent::Waits
    }

    /// Forgets the shell that ended, for another one to start. What was sent
    /// to it is not run by the new one, nor the command of its task.
    pub fn restart(&mut self) {
        self.command = None;
        self.asked = None;
        self.run = None;
        self.over = None;
        self.session = None;
        self.title = None;
        self.waiting.clear();
        self.typed = None;
        if let Some(there) = &mut self.there {
            (there.ssh, there.began) = Default::default();
        }
        // What the first one left there ends with it.
        if let Some(again) = self.inside.as_ref().and_then(Inside::again) {
            self.inside = Some(again);
        }
    }

    /// The name of the tab: the one it was given, its task, the title of
    /// the program, or the shell's.
    pub fn name(&self) -> String {
        if let Some(label) = &self.label {
            return label.clone();
        }
        if let Some(task) = &self.task {
            return task.clone();
        }
        if let Some(t) = self.title.as_ref().filter(|t| !t.trim().is_empty()) {
            return t.clone();
        }
        if let (Some(run), Some(shell)) = (&self.inside, &self.shell) {
            return format!("{} · {}", shell.name, run.of().name);
        }
        match (&self.there, &self.shell) {
            (Some(there), _) => there.computer.clone(),
            (None, Some(shell)) => shell.name.clone(),
            (None, None) => shell_name(),
        }
    }

    /// How to start its shell.
    pub fn start(&self) -> Start {
        if let Some(ssh) = self.there.as_ref().and_then(|there| there.ssh.clone()) {
            return ssh;
        }
        let shell = match (&self.asked, &self.shell) {
            (Some(asked), _) => Some((asked.program.clone(), asked.args.clone())),
            (None, Some(shell)) => Some((shell.program.clone(), shell.args.clone())),
            (None, None) => None,
        };
        if let (Some(run), Some((program, args))) = (&self.inside, &shell) {
            let (docker, args, variables) = run.start(program, args);
            return Start {
                directory: self.directory.as_deref().map(plain),
                shell: Some((docker, args)),
                verbatim: false,
                history: HISTORY,
                variables,
            };
        }
        Start {
            directory: self.directory.as_deref().map(plain),
            shell,
            verbatim: self.asked.as_ref().is_some_and(|a| a.verbatim),
            history: HISTORY,
            variables: Vec::new(),
        }
    }

    /// How its shell ended, once it has (`None` inside: no code).
    pub fn exited(&self) -> Option<Option<i32>> {
        self.session.as_ref().and_then(Session::exited)
    }
}

/// The shells installed, looked for once.
pub fn installed_shells() -> &'static [Shell] {
    static FOUND: std::sync::OnceLock<Vec<Shell>> = std::sync::OnceLock::new();
    FOUND.get_or_init(shells::installed)
}

/// The name of the shell used.
pub fn shell_name() -> String {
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
pub struct TerminalState {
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
    pub wheel: f32,
    /// A mouse button held, as reported to the program.
    pub held: Option<u8>,
    /// The search in the text of the terminal, when its bar is open.
    pub find: Option<TermFind>,
    /// The tab being named, and the name typed so far.
    pub renaming: Option<(usize, String)>,
    /// Give the field of the name the keyboard at the next frame.
    pub rename_focus: bool,
    /// The tab shown beside the one with the keyboard, when split.
    pub split: Option<usize>,
    /// The tab that had the keyboard at the last frame.
    pub shown: usize,
    /// The size the last one was drawn at, for one that starts out of sight.
    pub size: Option<Size>,
    /// What a program asked to copy, waiting for an answer: the name of
    /// its terminal, and the text.
    pub clipboard_ask: Option<(String, String)>,
    /// The gallery of its themes is open.
    pub themes: bool,
}

impl TerminalState {
    /// Whether the program of the tab shown is over.
    pub fn shows_the_end(&self) -> bool {
        let shown = self.tabs.get(self.active);
        shown.is_some_and(|tab| tab.exited().is_some())
    }

    /// Keeps the two sides of a split apart: a click on the tab of the
    /// other side swaps them, a side closed ends the split.
    pub fn fix_split(&mut self) {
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
pub struct TabDrag(pub usize);

/// What a search was made from: the text, then the case and regex options.
pub type SearchKey = (String, bool, bool);

/// The search bar of the terminal.
#[derive(Default)]
pub struct TermFind {
    /// What is looked for.
    pub query: String,
    /// Upper and lower case count.
    pub case: bool,
    /// It is a regular expression.
    pub regex: bool,
    /// The search, for the text and options it was made with.
    pub made: Option<(SearchKey, Result<Search, String>)>,
    /// What it found, from the top of the history.
    pub found: Vec<Found>,
    /// The place shown.
    pub current: Option<usize>,
    /// Give the field the keyboard, its text selected.
    pub focus: bool,
}

/// The id of the field of the search bar of the terminal.
pub fn find_id() -> Id {
    Id::unique("vyron-terminal-find")
}

/// The most places looked for at once.
pub const FIND_LIMIT: usize = 5_000;

/// The colors of the terminal, from the theme: the usual ANSI colors,
/// moved towards those the theme gives errors, success, warnings and info.
pub fn ansi_colors(p: &Palette, dark: bool) -> Colors {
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

/// A colour of the terminal, for egui.
pub fn color32(c: Rgb) -> Color32 {
    Color32::from_rgb(c.r, c.g, c.b)
}

/// Where the cells are.
pub struct Geometry {
    /// The top left corner of the grid.
    pub origin: Pos2,
    /// The width of a cell.
    pub cell_w: f32,
    /// The height of a row.
    pub row_h: f32,
    /// The columns of the grid.
    pub columns: u16,
    /// The rows of the grid.
    pub lines: u16,
}

impl Geometry {
    /// The cell under a point of the screen (row of the screen, column), and
    /// on which half of it.
    pub fn cell(&self, pos: Pos2) -> (usize, usize, Side) {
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

/// A cell shown, as the terminal counts it with the scrollback.
pub fn point(row: usize, column: usize, offset: usize) -> Point {
    Point::new(Line(row as i32 - offset as i32), Column(column))
}

/// A key of egui, as the terminal knows it.
pub fn egui_key(key: Key) -> Option<keys::Key> {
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

/// The Ctrl modifier alone.
pub fn ctrl() -> Mods {
    Mods {
        shift: false,
        ctrl: true,
        alt: false,
    }
}

/// A key pressed; true when the terminal used it.
pub fn key_event(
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

/// Tells a program about the mouse, as xterm does.
pub fn report(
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

/// A piece of a line drawn in one go.
pub struct Run {
    row: usize,
    column: usize,
    text: String,
    color: Color32,
    italic: bool,
    bold: bool,
    underline: bool,
    strike: bool,
}

/// The color of a character and that behind it, as its program asks for them.
fn colors_of(cell: &Cell, look: &Look, changed: &Changed) -> (Rgb, Rgb) {
    let k = &look.colors;
    // Bold makes the eight first colors bright, as terminals do.
    let bright = look.bold_is_bright && cell.flags.contains(Flags::BOLD);
    let mut fg = match cell.fg {
        Color::Named(n) if bright && (n as usize) < 8 => {
            k.resolve(Color::Indexed(n as u8 + 8), changed)
        }
        c => k.resolve(c, changed),
    };
    let mut bg = k.resolve(cell.bg, changed);
    if cell.flags.contains(Flags::DIM) {
        let less = |part: u8| (u16::from(part) * 2 / 3) as u8;
        fg = Rgb {
            r: less(fg.r),
            g: less(fg.g),
            b: less(fg.b),
        };
    }
    if cell.flags.contains(Flags::INVERSE) {
        std::mem::swap(&mut fg, &mut bg);
    }
    // A text asked in the very color of its background is hidden on purpose.
    if cell.fg != cell.bg && !is_drawn(cell.c) {
        fg = readable(fg, bg);
    }
    (fg, bg)
}

/// Draws the screen; returns how far up in the history it is.
#[allow(clippy::too_many_arguments)]
pub fn draw(
    session: &Session,
    painter: &egui::Painter,
    g: &Geometry,
    look: &Look,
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
    let k = &look.colors;
    let default_bg = k.background;
    let selected_bg = look.selection;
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
        let (fg, bg) = colors_of(cell, look, changed);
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

/// The arrows of the search bar, and its option of case.
pub const ARROW_UP: &str = "\u{EAA1}";

/// The arrow of the next match.
pub const ARROW_DOWN: &str = "\u{EA9A}";

/// The icon of a search where case counts.
pub const CASE: &str = "\u{EAB1}";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::tests::{git, repository};
    use crate::stage::{Folder, Stage};
    use vyron_panel::fake::Fake;
    use vyron_panel::look::MONO_ITALIC_FAMILY;
    use vyron_terminal::Size;
    use vyron_terminal::engine::selection::{Selection, SelectionType};

    /// The lines of the terminal on stage.
    const LINES: u16 = 8;

    /// A terminal, and what the person does with it.
    struct Screen {
        tab: Tab,
        geometry: Option<Geometry>,
        offset: usize,
        copied: Option<String>,
    }

    /// Only `cmd` leaves a folder of the network for the one of Windows.
    #[test]
    fn a_shell_that_would_leave_its_folder_is_known() {
        for (program, folder, stays) in [
            (
                r"C:\Windows\System32\CMD.EXE",
                r"\\server\share\shop",
                false,
            ),
            ("cmd", r"\\?\UNC\server\share\shop", false),
            ("cmd", r"\\?\C:\shop", true),
            ("pwsh.exe", r"\\server\share\shop", true),
        ] {
            let mut tab = Tab::new(Some(folder.into()));
            tab.shell = Some(Shell {
                name: program.into(),
                program: program.into(),
                args: Vec::new(),
            });
            let expected = stays || !cfg!(windows);
            assert_eq!(tab.stays_in_its_folder(), expected, "{program} {folder}");
        }
        assert!(Tab::new(None).stays_in_its_folder());
    }

    #[test]
    fn the_screen_shows_what_a_program_printed_its_history_and_what_is_selected() {
        // Twenty lines, then one in red: git prints them as they are.
        let mut log: String = (1..=20).map(|i| format!("step {i}\n")).collect();
        log.push_str("\u{1b}[31merror\u{1b}[0m: no price\n");
        let folder = Folder::with(&[("build.txt", &log)]);
        repository(&folder.0);
        git(&folder.0, 0, &["add", "-A"]);

        let mut tab = Tab::new(Some(folder.0.clone()));
        let args = ["--no-pager", "show", ":build.txt"];
        tab.shell = Some(Shell {
            name: "git".into(),
            program: "git".into(),
            args: args.map(str::to_owned).into(),
        });
        let size = Size {
            columns: 60,
            lines: LINES,
            cell_width: 8,
            cell_height: 18,
        };
        tab.session = Some(Session::start(&tab.start(), size, || {}).expect("it starts"));
        let view = Screen {
            tab,
            geometry: None,
            offset: 0,
            copied: None,
        };
        let mut stage = Stage::with(Fake::default(), view, |ui, v, _, _, colors| {
            let font = FontId::monospace(14.0);
            let italic = FontId::new(14.0, egui::FontFamily::Name(MONO_ITALIC_FAMILY.into()));
            let (row_h, cell_w) =
                ui.fonts_mut(|f| (f.row_height(&font).ceil(), f.glyph_width(&font, '0')));
            let g = Geometry {
                origin: ui.max_rect().min + vec2(6.0, 30.0),
                cell_w,
                row_h,
                columns: 60,
                lines: LINES,
            };
            ui.label(v.tab.name());
            let look = Look {
                colors: ansi_colors(colors, true),
                selection: colors.selection,
                bold_is_bright: true,
            };
            let session = v.tab.session.as_mut().expect("a session");
            session.update(&look.colors);
            let events = ui.input(|i| i.events.clone());
            for e in events {
                if let egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } = e
                {
                    key_event(session, key, modifiers, false, LINES.into(), &mut v.copied);
                }
            }
            let painter = ui.painter();
            v.offset = draw(
                session,
                painter,
                &g,
                &look,
                colors,
                &font,
                &italic,
                true,
                &[],
                None,
            );
            v.geometry = Some(g);
            false
        });
        stage.wait(|p| {
            let session = p.view.tab.session.as_ref().expect("a session");
            session.exited().is_some() && session.all_text().contains("no price")
        });
        assert_eq!(stage.view().tab.exited(), Some(Some(0)));
        // The end of what was printed; the red word is drawn apart.
        stage.assert_shows(&["git", "step 20"]);
        stage.assert_hides(&["step 1 ", "step 9", "\u{1b}", "31m"]);
        assert!(stage.texts().contains(&"error".to_owned()));

        // The word under the mouse is selected, and copied.
        let (text, place) = {
            let placed = stage.placed();
            let found = placed.into_iter().find(|(t, _)| t.contains(": no price"));
            found.expect("the last line")
        };
        assert!(text.starts_with(": no price"), "{text:?}");
        let g = stage.view().geometry.take().expect("drawn");
        let (row, column, side) = g.cell(place.min + vec2(6.2 * g.cell_w, 0.5 * g.row_h));
        let session = stage.view().tab.session.as_ref().expect("a session");
        let word = Selection::new(SelectionType::Semantic, point(row, column, 0), side);
        session.lock().selection = Some(word);
        stage.key(Key::C, Modifiers::CTRL | Modifiers::SHIFT);
        assert_eq!(stage.view().copied.as_deref(), Some("price"));

        // Up in the history, a screen at a time, then back down.
        for _ in 0..4 {
            stage.key(Key::PageUp, Modifiers::SHIFT);
        }
        stage.assert_shows(&["step 2", "step 7"]);
        stage.assert_hides(&["step 20", "error"]);
        assert!(stage.view().offset > usize::from(LINES));
        for _ in 0..4 {
            stage.key(Key::PageDown, Modifiers::SHIFT);
        }
        stage.assert_shows(&["step 20", "error"]);
        assert_eq!(stage.view().offset, 0);
    }

    #[test]
    fn what_a_program_writes_is_read_in_every_palette() {
        use vyron_settings::TerminalTheme;
        use vyron_terminal::engine::vte::ansi::NamedColor::{Background, Black, Blue, Foreground};
        let changed = Changed::default();
        let cell = |fg, bg, flags, c| Cell {
            c,
            fg: Color::Named(fg),
            bg: Color::Named(bg),
            flags,
            ..Cell::default()
        };
        for theme in TerminalTheme::all() {
            let look = Look::of_palette(theme);
            let of = |cell| colors_of(&cell, &look, &changed);
            // The first part of many prompts: the usual text, on black. That
            // text is the black of several light palettes.
            let (fg, bg) = of(cell(Foreground, Black, Flags::empty(), 'n'));
            assert_ne!(fg, bg, "{}", theme.name);
            // The arrow that ends it is of the very color of the black.
            let (fg, _) = of(cell(Black, Background, Flags::empty(), '\u{e0b0}'));
            assert_eq!(fg, look.colors.ansi[0], "{}", theme.name);
            // Hidden on purpose.
            let (fg, bg) = of(cell(Black, Black, Flags::empty(), 'n'));
            assert_eq!(fg, bg, "{}", theme.name);
        }
        // A folder shown by `ls` is a bold blue; the bright blue of Solarized
        // is a grey.
        for (name, slot) in [("Dracula", 12), ("Solarized Light", 4)] {
            let look = Look::of_palette(TerminalTheme::get(name).unwrap());
            let folder = cell(Blue, Background, Flags::BOLD, 'd');
            let (fg, _) = colors_of(&folder, &look, &changed);
            assert_eq!(fg, look.colors.ansi[slot], "{name}");
        }
    }

    #[test]
    fn the_two_sides_of_a_split_stay_apart() {
        let mut state = TerminalState::default();
        for name in ["build", "server", "tests"] {
            let mut tab = Tab::new(None);
            tab.title = Some(format!("{name} (sh)"));
            tab.label = (name == "server").then(|| name.to_owned());
            state.tabs.push(tab);
        }
        let names: Vec<String> = state.tabs.iter().map(Tab::name).collect();
        assert_eq!(names, ["build (sh)", "server", "tests (sh)"]);
        state.split = Some(1);
        state.fix_split();
        assert_eq!((state.active, state.split), (0, Some(1)));
        // A click on the tab of the other side: they swap.
        state.active = 1;
        state.fix_split();
        assert_eq!((state.active, state.split), (1, Some(0)));
        // The other side is closed.
        state.tabs.truncate(1);
        state.active = 0;
        state.fix_split();
        assert_eq!((state.active, state.split), (0, None));
    }
}
