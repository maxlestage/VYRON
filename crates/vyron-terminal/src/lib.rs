//! The terminal of VYRON.
//!
//! A [`Session`] runs the user's shell in a pseudo-terminal (a PTY on Linux
//! and macOS, ConPTY on Windows). What the shell writes is read on a thread
//! of its own by the emulator of Alacritty, which keeps the screen, the
//! history, the colors and the modes. The interface reads that screen to
//! draw it, and sends back what is typed: [`keys`] turns keys into the bytes
//! programs expect, [`links`] finds what can be opened in the text.

pub mod keys;
pub mod links;
pub mod shells;

use std::borrow::Cow;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};

pub use alacritty_terminal as engine;

use engine::event::{Event, EventListener, WindowSize};
use engine::event_loop::{EventLoop, EventLoopSender, Msg};
use engine::grid::{Dimensions, Scroll};
use engine::index::{Column, Direction, Line, Point, Side};
use engine::selection::{Selection, SelectionType};
use engine::sync::FairMutex;
use engine::term::cell::Flags;
use engine::term::search::{RegexIter, RegexSearch};
use engine::term::{Config, Term, TermMode};
use engine::tty;
use engine::vte::ansi::{Color, Rgb};

/// Where the events of the emulator go: to the session, and a wake-up for
/// the window, which then draws what changed.
pub struct Listener {
    events: Sender<Event>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl EventListener for Listener {
    fn send_event(&self, event: Event) {
        if self.events.send(event).is_ok() {
            (self.wake)();
        }
    }
}

/// The emulator of a session.
pub type Emulator = Term<Listener>;

/// A place found in the text: its first and last cells.
pub type Found = std::ops::RangeInclusive<Point>;

/// What to look for in the text of a terminal.
pub struct Search {
    regex: RegexSearch,
}

impl Search {
    /// `case`: a and A differ; `regex`: the text is a regular expression,
    /// otherwise it is looked for as it is written.
    pub fn new(text: &str, case: bool, regex: bool) -> Result<Search, String> {
        let body = if regex {
            text.to_owned()
        } else {
            let mut escaped = String::with_capacity(text.len());
            for c in text.chars() {
                if "\\.+*?()|[]{}^$".contains(c) {
                    escaped.push('\\');
                }
                escaped.push(c);
            }
            escaped
        };
        let flags = if case { "(?-i)" } else { "(?i)" };
        RegexSearch::new(&format!("{flags}{body}"))
            .map(|regex| Search { regex })
            .map_err(|e| e.to_string())
    }
}

/// The size of a terminal: cells, and the size of one cell in pixels (some
/// programs ask for it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Size {
    /// Columns.
    pub columns: u16,
    /// Lines on the screen.
    pub lines: u16,
    /// Width of a cell.
    pub cell_width: u16,
    /// Height of a cell.
    pub cell_height: u16,
}

impl Size {
    fn window(self) -> WindowSize {
        WindowSize {
            num_lines: self.lines,
            num_cols: self.columns,
            cell_width: self.cell_width,
            cell_height: self.cell_height,
        }
    }
}

impl Dimensions for Size {
    fn total_lines(&self) -> usize {
        self.lines as usize
    }

    fn screen_lines(&self) -> usize {
        self.lines as usize
    }

    fn columns(&self) -> usize {
        self.columns as usize
    }
}

/// How to start a session.
#[derive(Debug, Clone, Default)]
pub struct Start {
    /// The folder the shell starts in.
    pub directory: Option<PathBuf>,
    /// The program and its arguments; the user's shell when empty.
    pub shell: Option<(String, Vec<String>)>,
    /// Whether the arguments are written as they are on the command line of
    /// Windows, see [`shells::Asked`].
    pub verbatim: bool,
    /// Lines kept above the screen.
    pub history: usize,
    /// What it finds in its environment besides what every terminal does.
    pub variables: Vec<(String, String)>,
}

/// What happened in a session, for the interface.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Notice {
    /// The program gave the terminal a title.
    Title(String),
    /// The program went back to no title.
    ResetTitle,
    /// The program asked to copy text to the clipboard.
    Copy(String),
    /// The bell.
    Bell,
    /// The shell ended, with its code when it has one.
    Exited(Option<i32>),
}

/// The colors a terminal draws with when programs do not choose: the
/// sixteen of ANSI and those of the text, all from the theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Colors {
    /// Text.
    pub foreground: Rgb,
    /// Behind the text.
    pub background: Rgb,
    /// The caret.
    pub cursor: Rgb,
    /// Black, red, green, yellow, blue, magenta, cyan, white, then their
    /// bright forms.
    pub ansi: [Rgb; 16],
}

fn dim(c: Rgb) -> Rgb {
    Rgb {
        r: (c.r as u16 * 2 / 3) as u8,
        g: (c.g as u16 * 2 / 3) as u8,
        b: (c.b as u16 * 2 / 3) as u8,
    }
}

impl Colors {
    /// Color number `index` (as numbered by the emulator: the 256 of xterm,
    /// then the named colors), unless a program changed it.
    pub fn get(&self, index: usize, changed: &engine::term::color::Colors) -> Rgb {
        if let Some(c) = changed[index] {
            return c;
        }
        match index {
            0..16 => self.ansi[index],
            16..232 => {
                let i = index - 16;
                let level = |v: usize| if v == 0 { 0 } else { (55 + 40 * v) as u8 };
                Rgb {
                    r: level(i / 36),
                    g: level((i / 6) % 6),
                    b: level(i % 6),
                }
            }
            232..256 => {
                let v = (8 + 10 * (index - 232)) as u8;
                Rgb { r: v, g: v, b: v }
            }
            256 | 267 => self.foreground,
            257 => self.background,
            258 => self.cursor,
            259..267 => dim(self.ansi[index - 259]),
            _ => dim(self.foreground),
        }
    }

    /// The color of a cell.
    pub fn resolve(&self, color: Color, changed: &engine::term::color::Colors) -> Rgb {
        match color {
            Color::Spec(rgb) => rgb,
            Color::Indexed(i) => self.get(i as usize, changed),
            Color::Named(n) => self.get(n as usize, changed),
        }
    }
}

/// The side of the programs of a terminal, held open.
#[cfg(unix)]
struct Held {
    side: Option<std::os::fd::OwnedFd>,
}
#[cfg(not(unix))]
type Held = ();

#[cfg(unix)]
type Shell = rustix::process::Pid;
#[cfg(not(unix))]
type Shell = ();

/// macOS closes the last hold on this side, and ends the programs that had
/// it, only once what they printed is read. Nobody reads a terminal that is
/// being closed: what is left is thrown away, and none of it on the thread of
/// the window.
#[cfg(unix)]
impl Drop for Held {
    fn drop(&mut self) {
        use rustix_openpty::rustix::termios::{QueueSelector, tcflush};
        let Some(side) = self.side.take() else { return };
        if !cfg!(target_os = "macos") {
            return;
        }
        let _ = std::thread::Builder::new()
            .name("terminal closing".into())
            .spawn(move || {
                // A program may print again before it hears that it must end.
                for _ in 0..20 {
                    let _ = tcflush(&side, QueueSelector::OFlush);
                    std::thread::sleep(std::time::Duration::from_millis(50));
                }
            });
    }
}

/// Opens a terminal and starts its program.
///
/// Under Linux, once nobody holds the side of the programs, reading the
/// other one fails; the emulator then forgets what it had read and not yet
/// shown, because the window was reading the screen: a short command seemed
/// to print nothing. Held open here, there is simply nothing more to read.
///
/// Under macOS, the last one to close that side waits until what was printed
/// is read. The emulator closes it before it starts to read: a command that
/// ended in between stopped the window for ever. Held open here, that close
/// is never the last.
#[cfg(unix)]
fn open(options: &tty::Options, size: Size) -> std::io::Result<(tty::Pty, Held)> {
    use rustix_openpty::rustix::termios::Winsize;
    let window = Winsize {
        ws_row: size.lines,
        ws_col: size.columns,
        ws_xpixel: size.columns.saturating_mul(size.cell_width),
        ws_ypixel: size.lines.saturating_mul(size.cell_height),
    };
    let pair = rustix_openpty::openpty(None, Some(&window))?;
    let side = Some(pair.user.try_clone()?);
    let held = Held { side };
    let pty = tty::from_fd(options, 0, pair.controller, pair.user)?;
    Ok((pty, held))
}

/// Opens a terminal and starts its program.
#[cfg(not(unix))]
fn open(options: &tty::Options, size: Size) -> std::io::Result<(tty::Pty, Held)> {
    Ok((tty::new(options, size.window(), 0)?, ()))
}

/// The number of the shell of a terminal, to tell it again that it must end.
#[cfg(unix)]
fn shell_of(pty: &tty::Pty) -> Option<Shell> {
    Some(rustix::process::Pid::from_child(pty.child()))
}
#[cfg(not(unix))]
fn shell_of(_: &tty::Pty) -> Option<Shell> {
    None
}

/// Lets a terminal go, on a thread of its own. The emulator tells the shell
/// that its terminal is gone, then waits until it has ended: a shell takes
/// the time it wants. Bash can also miss what it is told, just before it
/// waits for a key, and would stay for ever: it is told again, a few times.
/// One that chose to stay is left alone.
fn let_go<T>(terminal: T, #[cfg_attr(not(unix), allow(unused))] shell: Option<Shell>) {
    #[cfg(unix)]
    let (ended, ends) = channel::<()>();
    #[cfg(unix)]
    let _ = std::thread::Builder::new()
        .name("terminal told again".into())
        .spawn(move || {
            use rustix::process::{Signal, kill_process};
            use std::sync::mpsc::RecvTimeoutError::Timeout;
            for wait in [250, 1000, 3000] {
                let wait = std::time::Duration::from_millis(wait);
                // It keeps its number for as long as it is waited for.
                match (ends.recv_timeout(wait), shell) {
                    (Err(Timeout), Some(shell)) => {
                        let _ = kill_process(shell, Signal::HUP);
                    }
                    _ => return,
                }
            }
        });
    drop(terminal);
    #[cfg(unix)]
    drop(ended);
}

/// A shell running in a terminal.
pub struct Session {
    term: Arc<FairMutex<Emulator>>,
    sender: EventLoopSender,
    events: Receiver<Event>,
    size: Size,
    exited: Option<Option<i32>>,
    /// Its code, before what it wrote last was read.
    ended: Option<Option<i32>>,
    /// The person sent Ctrl+C.
    interrupted: AtomicBool,
    /// Whether the thread that listens to the shell is over.
    unheard: Arc<AtomicBool>,
    lost: bool,
    directory: Option<PathBuf>,
    /// The side of the programs, see [`open`].
    _held: Held,
}

impl Session {
    /// Starts the shell. `wake` is called, from another thread, when there
    /// is something new to draw.
    pub fn start(
        start: &Start,
        size: Size,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> std::io::Result<Session> {
        let mut env = std::collections::HashMap::new();
        env.insert("TERM".to_owned(), "xterm-256color".to_owned());
        env.insert("COLORTERM".to_owned(), "truecolor".to_owned());
        env.insert("TERM_PROGRAM".to_owned(), "VYRON".to_owned());
        env.extend(start.variables.iter().cloned());
        let options = tty::Options {
            shell: start
                .shell
                .as_ref()
                .map(|(program, args)| tty::Shell::new(program.clone(), args.clone())),
            working_directory: start.directory.clone(),
            drain_on_exit: true,
            env,
            #[cfg(windows)]
            escape_args: !start.verbatim,
        };
        let (pty, held) = open(&options, size)?;
        let shell = shell_of(&pty);
        let (events_tx, events) = channel();
        // The emulator reports while it holds the screen locked; the window
        // may be waiting for that lock while it holds its own. Woken from a
        // thread of its own, the window never makes the emulator wait.
        let (wake_tx, wake_rx) = channel::<()>();
        std::thread::Builder::new()
            .name("terminal wake".into())
            .spawn(move || {
                while wake_rx.recv().is_ok() {
                    while wake_rx.try_recv().is_ok() {}
                    wake();
                }
            })?;
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            let _ = wake_tx.send(());
        });
        // The emulator and its thread each report through a listener.
        let listener = Listener {
            events: events_tx.clone(),
            wake: wake.clone(),
        };
        let config = Config {
            scrolling_history: start.history,
            ..Config::default()
        };
        let term = Arc::new(FairMutex::new(Term::new(config, &size, listener)));
        let loop_listener = Listener {
            events: events_tx,
            wake,
        };
        let event_loop = EventLoop::new(term.clone(), loop_listener, pty, true, false)?;
        let sender = event_loop.channel();
        let thread = event_loop.spawn();
        let unheard = Arc::new(AtomicBool::new(false));
        let over = unheard.clone();
        // What it leaves is never let go on the thread of the window.
        std::thread::Builder::new()
            .name("terminal end".into())
            .spawn(move || {
                let left = thread.join();
                over.store(true, Ordering::Release);
                let_go(left, shell);
            })?;
        Ok(Session {
            term,
            sender,
            events,
            size,
            exited: None,
            ended: None,
            interrupted: AtomicBool::new(false),
            unheard,
            lost: false,
            directory: start.directory.clone(),
            _held: held,
        })
    }

    /// The emulator, locked: the screen, the history, the modes.
    pub fn lock(&self) -> impl std::ops::DerefMut<Target = Emulator> + '_ {
        self.term.lock()
    }

    /// The folder the shell started in.
    pub fn directory(&self) -> Option<&PathBuf> {
        self.directory.as_ref()
    }

    /// The size of the terminal.
    pub fn size(&self) -> Size {
        self.size
    }

    /// The code of the shell when it has ended.
    pub fn exited(&self) -> Option<Option<i32>> {
        self.exited
    }

    /// Whether Ctrl+C was sent to it: it did not end by itself.
    pub fn interrupted(&self) -> bool {
        self.interrupted.load(Ordering::Relaxed)
    }

    /// Whether it is over without its end having been seen.
    pub fn lost(&self) -> bool {
        self.lost
    }

    /// Sends bytes to the shell, as if typed.
    pub fn write(&self, bytes: impl Into<Cow<'static, [u8]>>) {
        if self.exited.is_none() {
            let bytes = bytes.into();
            if *bytes == [3] {
                self.interrupted.store(true, Ordering::Relaxed);
            }
            let _ = self.sender.send(Msg::Input(bytes));
        }
    }

    /// Sends text: the screen goes back to the bottom, as when typing.
    pub fn type_text(&self, text: &str) {
        self.scroll_to_bottom();
        self.write(text.as_bytes().to_vec());
    }

    /// Pastes text, in bracketed paste when the program asked for it.
    pub fn paste(&self, text: &str) {
        let bracketed = self.takes_whole_pastes();
        self.scroll_to_bottom();
        self.write(keys::paste(text, bracketed));
    }

    /// Whether what is pasted now is taken as a whole. Else the shell runs
    /// each line as it comes: it is not ready yet, or never can.
    pub fn takes_whole_pastes(&self) -> bool {
        self.lock().mode().contains(TermMode::BRACKETED_PASTE)
    }

    /// Pastes a command and runs it. The caller asked before whether the
    /// folder is trusted, when the command comes from there.
    pub fn run_line(&self, line: &str) {
        self.paste(line);
        self.write(vec![b'\r']);
    }

    /// Sends a key.
    pub fn key(&self, key: keys::Key, mods: keys::Mods) -> bool {
        let app_cursor = self.lock().mode().contains(TermMode::APP_CURSOR);
        match keys::encode(key, mods, app_cursor) {
            Some(bytes) => {
                self.scroll_to_bottom();
                self.write(bytes);
                true
            }
            None => false,
        }
    }

    /// Goes back to the last lines.
    pub fn scroll_to_bottom(&self) {
        let mut term = self.lock();
        if term.grid().display_offset() != 0 {
            term.scroll_display(Scroll::Bottom);
        }
    }

    /// Scrolls the history: up when `lines` is positive.
    pub fn scroll(&self, lines: i32) {
        self.lock().scroll_display(Scroll::Delta(lines));
    }

    /// Changes the size of the terminal.
    pub fn resize(&mut self, size: Size) {
        if size == self.size || size.columns < 2 || size.lines < 1 {
            return;
        }
        self.size = size;
        self.lock().resize(size);
        let _ = self.sender.send(Msg::Resize(size.window()));
    }

    /// Empties the screen and the history, as `clear` does, and lets the
    /// shell draw its prompt again.
    pub fn clear(&self) {
        {
            let mut term = self.lock();
            term.grid_mut().clear_history();
            term.scroll_display(Scroll::Bottom);
        }
        // Control+L: the shell clears the screen and draws its prompt.
        self.write(vec![0x0c]);
    }

    /// Handles what the emulator reported; `colors` answers programs that
    /// ask which colors are used.
    pub fn update(&mut self, colors: &Colors) -> Vec<Notice> {
        let mut notices = Vec::new();
        // Asked before the last events are read: one may be its end.
        let gone = self.unheard.load(Ordering::Acquire);
        while let Ok(event) = self.events.try_recv() {
            match event {
                Event::PtyWrite(text) => self.write(text.into_bytes()),
                Event::Title(title) => notices.push(Notice::Title(title)),
                Event::ResetTitle => notices.push(Notice::ResetTitle),
                Event::ClipboardStore(_, text) => notices.push(Notice::Copy(text)),
                Event::ColorRequest(index, format) => {
                    let rgb = colors.get(index, self.lock().colors());
                    self.write(format(rgb).into_bytes());
                }
                Event::TextAreaSizeRequest(format) => {
                    self.write(format(self.size.window()).into_bytes());
                }
                Event::Bell => notices.push(Notice::Bell),
                Event::ChildExit(status) => {
                    // What it wrote last is read just after this word: it is
                    // over once that is on the screen, with `Exit`.
                    self.ended.get_or_insert(status.code());
                }
                Event::Exit => self.is_over(&mut notices),
                Event::ClipboardLoad(..)
                | Event::Wakeup
                | Event::MouseCursorDirty
                | Event::CursorBlinkingChange => {}
            }
        }
        if gone {
            self.is_over(&mut notices);
        }
        notices
    }

    /// It is over, and all it wrote was read: lost when no word about its end
    /// came before.
    fn is_over(&mut self, notices: &mut Vec<Notice>) {
        if self.exited.is_none() {
            let code = self.ended.flatten();
            self.lost = self.ended.is_none();
            self.exited = Some(code);
            notices.push(Notice::Exited(code));
        }
    }

    /// The text of a line of the screen (0 is the top of what is shown).
    pub fn line_text(&self, line: usize) -> String {
        let term = self.lock();
        let offset = term.grid().display_offset() as i32;
        let row = Line(line as i32 - offset);
        let columns = term.columns();
        if columns == 0 {
            return String::new();
        }
        term.bounds_to_string(
            Point::new(row, Column(0)),
            Point::new(row, Column(columns - 1)),
        )
    }

    /// What can be opened at a cell of what is shown: the address a program
    /// gave to its text, or the link the text itself is. A long address goes
    /// on over several lines, and a sign may take two columns.
    pub fn link_at(&self, line: usize, column: usize) -> Option<links::Link> {
        /// The lines read on each side: longer, it is not a link.
        const AROUND: i32 = 40;
        let term = self.lock();
        let grid = term.grid();
        let here = line as i32 - grid.display_offset() as i32;
        let (top, bottom) = (term.topmost_line().0, term.bottommost_line().0);
        let last = term.last_column();
        if here < top || here > bottom || column > last.0 {
            return None;
        }
        if let Some(given) = grid[Line(here)][Column(column)].hyperlink() {
            return links::of_address(given.uri());
        }
        let goes_on = |line: i32| grid[Line(line)][last].flags.contains(Flags::WRAPLINE);
        let (mut from, mut to) = (here, here);
        while from > top.max(here - AROUND) && goes_on(from - 1) {
            from -= 1;
        }
        while to < bottom.min(here + AROUND) && goes_on(to) {
            to += 1;
        }
        let mut text = String::new();
        let mut at = 0;
        let mut signs = 0;
        for line in from..=to {
            for (i, cell) in grid[Line(line)].into_iter().enumerate() {
                let filler = Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER;
                if !cell.flags.intersects(filler) {
                    text.push(cell.c);
                    signs += 1;
                }
                if (line, i) == (here, column) {
                    at = signs - 1;
                }
            }
        }
        links::at(&text, at)
    }

    /// Whether anything is written on the screen.
    pub fn says_something(&self) -> bool {
        let lines = 0..usize::from(self.size.lines);
        lines
            .into_iter()
            .any(|i| !self.line_text(i).trim().is_empty())
    }

    /// Every place `search` finds, history included, from the top; at
    /// most `limit`.
    pub fn find_all(&self, search: &mut Search, limit: usize) -> Vec<Found> {
        let term = self.lock();
        let start = Point::new(term.topmost_line(), Column(0));
        let end = Point::new(term.bottommost_line(), term.last_column());
        RegexIter::new(start, end, Direction::Right, &*term, &mut search.regex)
            .take(limit)
            .collect()
    }

    /// Scrolls the history so that a line is in sight: in the middle, when
    /// it was not.
    pub fn reveal(&self, line: Line) {
        let mut term = self.lock();
        let offset = term.grid().display_offset() as i32;
        let lines = term.screen_lines() as i32;
        let top = -offset;
        if line.0 < top || line.0 > top + lines - 1 {
            let target = (lines / 2 - line.0).clamp(0, term.history_size() as i32);
            term.scroll_display(Scroll::Delta(target - offset));
        }
    }

    /// Selects the whole text, the history included.
    pub fn select_all(&self) {
        let mut term = self.lock();
        let top = term.topmost_line();
        let bottom = term.bottommost_line();
        let last = Column(term.columns().saturating_sub(1));
        let mut all = Selection::new(
            SelectionType::Simple,
            Point::new(top, Column(0)),
            Side::Left,
        );
        all.update(Point::new(bottom, last), Side::Right);
        term.selection = Some(all);
    }

    /// All the text, history included: to look for something, or to save.
    pub fn all_text(&self) -> String {
        let term = self.lock();
        let top = term.topmost_line();
        let bottom = term.bottommost_line();
        let last = Column(term.columns().saturating_sub(1));
        term.bounds_to_string(Point::new(top, Column(0)), Point::new(bottom, last))
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // The thread of the session ends, which ends the shell.
        let _ = self.sender.send(Msg::Shutdown);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn colors() -> Colors {
        let c = |v: u8| Rgb { r: v, g: v, b: v };
        Colors {
            foreground: c(200),
            background: c(20),
            cursor: c(180),
            ansi: std::array::from_fn(|i| c(i as u8 * 10)),
        }
    }

    #[cfg(unix)]
    #[test]
    fn what_a_short_command_printed_is_kept_while_the_window_reads_the_screen() {
        let done = std::env::temp_dir().join(format!("vyron-short-{}", std::process::id()));
        let _ = std::fs::remove_file(&done);
        let script = format!("echo bonjour; : > '{}'", done.display());
        let start = Start {
            directory: None,
            shell: Some(("/bin/sh".into(), vec!["-c".into(), script])),
            history: 100,
            ..Start::default()
        };
        let size = Size {
            columns: 20,
            lines: 3,
            cell_width: 8,
            cell_height: 16,
        };
        let session = Session::start(&start, size, || {}).unwrap();
        let patience = std::time::Duration::from_secs(20);
        {
            // The window holds the screen from the start to past the end,
            // which cannot be heard of: the emulator waits for the screen.
            let _screen = session.lock();
            let from = std::time::Instant::now();
            while !done.exists() {
                assert!(from.elapsed() < patience, "the command has not run");
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        let _ = std::fs::remove_file(&done);
        let from = std::time::Instant::now();
        while !session.line_text(0).starts_with("bonjour") {
            assert!(from.elapsed() < patience, "{:?}", session.line_text(0));
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    /// Runs `work` on a thread of its own: whether it ended in this time.
    #[cfg(unix)]
    fn ends_within(seconds: u64, work: impl FnOnce() + Send + 'static) -> bool {
        let (done, ended) = channel();
        std::thread::spawn(move || {
            work();
            let _ = done.send(());
        });
        let patience = std::time::Duration::from_secs(seconds);
        ended.recv_timeout(patience).is_ok()
    }

    #[cfg(unix)]
    fn small() -> Size {
        Size {
            columns: 20,
            lines: 3,
            cell_width: 8,
            cell_height: 16,
        }
    }

    /// The emulator closes the side of the programs before it reads: on
    /// macOS, if the command has already ended, that waited for ever.
    #[cfg(unix)]
    #[test]
    fn a_command_that_ended_before_it_is_read_stops_nothing() {
        use std::process::{Command, Stdio};
        // A command that has printed and ended, and its terminal unread.
        let printed = || {
            let pair = rustix_openpty::openpty(None, None).unwrap();
            let out: Stdio = pair.user.try_clone().unwrap().into();
            let mut echo = Command::new("/bin/echo");
            let mut child = echo.arg("bonjour").stdout(out).spawn().unwrap();
            assert!(child.wait().unwrap().success());
            (pair.controller, pair.user, echo)
        };
        // As it is without what holds that side: said in the log, for it is
        // the system that decides.
        let (reads, user, echo) = printed();
        let alone = ends_within(3, move || drop((user, echo)));
        let mut log = std::io::stderr();
        let _ = std::io::Write::write_all(
            &mut log,
            format!("closing the last side of an unread terminal ends: {alone}\n").as_bytes(),
        );
        drop(reads);
        // As `open` does it.
        let (reads, user, echo) = printed();
        let side = Some(user.try_clone().unwrap());
        let held = Held { side };
        assert!(ends_within(20, move || drop((user, echo))));
        assert!(ends_within(20, move || drop(held)));
        drop(reads);
    }

    /// The same, in the order of things, many at a time.
    #[cfg(unix)]
    #[test]
    fn many_very_short_commands_start_and_are_read() {
        assert!(ends_within(100, || {
            std::thread::scope(|all| {
                for _ in 0..4 {
                    all.spawn(|| {
                        for _ in 0..15 {
                            let start = Start {
                                shell: Some(("/bin/echo".into(), vec!["bonjour".into()])),
                                history: 100,
                                ..Start::default()
                            };
                            let mut session = Session::start(&start, small(), || {}).unwrap();
                            while session.exited().is_none() {
                                session.update(&colors());
                                std::thread::sleep(std::time::Duration::from_millis(2));
                            }
                            let text = session.all_text();
                            assert!(text.contains("bonjour"), "{text:?}");
                        }
                    });
                }
            });
        }));
    }

    /// Once a program is said to be over, its last words are on the screen.
    #[cfg(unix)]
    #[test]
    fn nothing_is_missing_once_it_is_over() {
        assert!(ends_within(100, || {
            for _ in 0..150 {
                let script = "i=0; while [ $i -lt 40 ]; do echo $i; i=$((i+1)); done; echo last";
                let start = Start {
                    shell: Some(("/bin/sh".into(), vec!["-c".into(), script.into()])),
                    history: 100,
                    ..Start::default()
                };
                let mut session = Session::start(&start, small(), || {}).unwrap();
                while session.exited().is_none() {
                    session.update(&colors());
                }
                let text = session.all_text();
                assert!(text.contains("last"), "{text:?}");
                assert_eq!(session.exited(), Some(Some(0)));
            }
        }));
    }

    /// A terminal closed while its program prints without end: the window
    /// goes on, and the program ends.
    #[cfg(unix)]
    #[test]
    fn a_terminal_closed_while_it_prints_stops_nothing() {
        let told = std::env::temp_dir().join(format!("vyron-prints-{}", std::process::id()));
        let _ = std::fs::remove_file(&told);
        let script = format!("echo $$ > '{}'; exec yes", told.display());
        let start = Start {
            shell: Some(("/bin/sh".into(), vec!["-c".into(), script])),
            history: 100,
            ..Start::default()
        };
        let session = Session::start(&start, small(), || {}).unwrap();
        let from = std::time::Instant::now();
        let patience = std::time::Duration::from_secs(20);
        while session.line_text(0) != "y" {
            assert!(from.elapsed() < patience, "{:?}", session.line_text(0));
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let program = std::fs::read_to_string(&told).unwrap();
        let _ = std::fs::remove_file(&told);
        assert!(ends_within(20, move || drop(session)));
        let from = std::time::Instant::now();
        while runs(program.trim()) {
            assert!(from.elapsed() < patience, "{program} still runs");
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }

    /// A shell that notes its number, hears of its end as `trap` says, and
    /// goes on for `seconds`.
    #[cfg(unix)]
    fn hearing(name: &str, trap: &str, seconds: u32) -> (Session, String) {
        let told = std::env::temp_dir().join(format!("vyron-{name}-{}", std::process::id()));
        let _ = std::fs::remove_file(&told);
        let script = format!(
            "{trap}; echo $$ > '{0}.new'; mv '{0}.new' '{0}'; \
             n=0; while [ $n -lt {1} ]; do sleep 0.1; n=$((n+1)); done",
            told.display(),
            seconds * 10
        );
        let start = Start {
            shell: Some(("/bin/sh".into(), vec!["-c".into(), script])),
            history: 100,
            ..Start::default()
        };
        let session = Session::start(&start, small(), || {}).unwrap();
        let from = std::time::Instant::now();
        while !told.exists() {
            assert!(from.elapsed().as_secs() < 20, "the shell has not started");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let program = std::fs::read_to_string(&told).unwrap();
        let _ = std::fs::remove_file(&told);
        (session, program.trim().to_owned())
    }

    #[cfg(unix)]
    fn runs(program: &str) -> bool {
        let mut asks = std::process::Command::new("ps");
        let asks = asks.args(["-o", "pid=", "-p", program]);
        asks.output().unwrap().status.success()
    }

    /// The thread that reads the terminal may be over before the window lets
    /// the terminal go: the window does not wait for the shell then either.
    #[cfg(unix)]
    #[test]
    fn the_window_never_waits_for_a_shell_that_takes_its_time() {
        let (session, _) = hearing("slow", "trap '' HUP", 8);
        let _ = session.sender.send(Msg::Shutdown);
        let from = std::time::Instant::now();
        while !session.unheard.load(Ordering::Acquire) {
            assert!(from.elapsed().as_secs() < 5, "it is still read");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let from = std::time::Instant::now();
        drop(session);
        let took = from.elapsed();
        assert!(took.as_secs() < 2, "the window waited {took:?}");
    }

    /// Bash loses the word that its terminal is gone when it hears it just
    /// before it waits for a key: it is told again.
    #[cfg(unix)]
    #[test]
    fn a_shell_that_missed_the_end_of_its_terminal_is_told_again() {
        let (session, program) = hearing("deaf", "trap 'trap \"exit 0\" HUP' HUP", 60);
        drop(session);
        let from = std::time::Instant::now();
        while runs(&program) {
            assert!(from.elapsed().as_secs() < 20, "{program} still runs");
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }

    /// The shell every system has, that prints these lines, waits a little
    /// and ends well.
    fn printing(lines: &[&str]) -> Start {
        let (program, args) = if cfg!(windows) {
            let echo: String = lines.iter().map(|l| format!("echo {l}&")).collect();
            // It has no other way to wait than to call this computer.
            let script = format!("{echo}ping -n 2 127.0.0.1 >nul&exit 0");
            ("cmd.exe", vec!["/D".into(), "/C".into(), script])
        } else {
            let text = lines.join("' '");
            let script = format!("printf '%s\\n' '{text}'; sleep 0.2");
            ("/bin/sh", vec!["-c".into(), script])
        };
        Start {
            directory: None,
            shell: Some((program.into(), args)),
            history: 100,
            ..Start::default()
        }
    }

    /// Runs `command` in this shell as a task is, types `keys` once it says
    /// `ready`, and gives how it ended, what it showed and how long it took.
    fn asked(
        shell: &shells::Shell,
        command: &str,
        keys: Option<(&str, &'static [u8])>,
    ) -> Option<(Session, String)> {
        let asked = shells::to_run(Some(shell), command)?;
        let start = Start {
            directory: Some(std::env::temp_dir()),
            shell: Some((asked.program, asked.args)),
            verbatim: asked.verbatim,
            history: 100,
            variables: Vec::new(),
        };
        let size = Size {
            columns: 60,
            lines: 10,
            cell_width: 8,
            cell_height: 16,
        };
        let mut session = Session::start(&start, size, || {}).unwrap();
        let (mut keys, mut again) = (keys, None);
        let from = std::time::Instant::now();
        let mut last = from.elapsed();
        while session.exited().is_none() {
            session.update(&colors());
            let text = session.all_text();
            if let Some((_, typed)) = keys.take_if(|(ready, _)| text.contains(*ready)) {
                session.write(typed);
                last = from.elapsed();
                // Between two commands, PowerShell does not hear it, nor does
                // any shell of Windows: as the person does, it is typed again.
                let powers = ["pwsh", "PowerShell"];
                let deaf = cfg!(windows) || powers.iter().any(|name| shell.name.contains(name));
                again = deaf.then_some(typed);
            }
            if let Some(typed) = again
                && (from.elapsed() - last).as_secs() >= 5
            {
                session.write(typed);
                last = from.elapsed();
            }
            let late = from.elapsed() > std::time::Duration::from_secs(40);
            assert!(!late, "{} on {command}: {text}", shell.name);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let text = session.all_text();
        Some((session, text))
    }

    /// The shells of this computer that can say how a command ended.
    fn telling() -> Vec<shells::Shell> {
        let (tell, not): (Vec<_>, Vec<_>) = shells::installed()
            .into_iter()
            .partition(|s| shells::to_run(Some(s), "true").is_some());
        let names = |all: &[shells::Shell]| {
            let names: Vec<_> = all.iter().map(|s| s.name.clone()).collect();
            names.join(", ")
        };
        eprintln!("tried: {}; cannot say: {}", names(&tell), names(&not));
        assert!(!tell.is_empty());
        tell
    }

    #[test]
    fn a_shell_ends_with_its_command_and_gives_its_code() {
        std::thread::scope(|all| {
            for shell in telling() {
                all.spawn(move || {
                    let name = shell.name.clone();
                    let code = |command: &str| {
                        let (session, text) = asked(&shell, command, None).unwrap();
                        assert!(!session.lost() && !session.interrupted());
                        (session.exited().flatten(), text)
                    };
                    let (ok, text) = code("echo hel\"lo\"");
                    assert_eq!(ok, Some(0), "{name}: {text}");
                    assert!(text.contains("hello") || cfg!(windows), "{name}: {text}");
                    assert_eq!(code("exit 4").0, Some(4), "{name}");
                    // A program that fails, not the shell itself.
                    let program = match (cfg!(windows), name.as_str()) {
                        (true, "Git Bash") => "cmd //c exit 3",
                        (true, _) => "cmd /c exit 3",
                        _ => "sh -c 'exit 3'",
                    };
                    assert_eq!(code(program).0, Some(3), "{name}");
                    let (missing, text) = code("vyron-no-such-program");
                    assert_ne!(missing, Some(0), "{name}: {text}");
                });
            }
        });
    }

    /// Windows lets a program start others that hear no Ctrl+C, nor what
    /// they start: the machines of the CI do. The test is run again from a
    /// program that hears it, as a window opened by the person does. Says
    /// whether this is that second run.
    #[cfg(windows)]
    fn hears_ctrl_c(test: &str) -> bool {
        const AGAIN: &str = "VYRON_TEST_HEARS_CTRL_C";
        if std::env::var_os(AGAIN).is_some() {
            return true;
        }
        let script = "Add-Type -Namespace Vyron -Name Keys -MemberDefinition \
             '[DllImport(\"kernel32.dll\")] public static extern bool \
             SetConsoleCtrlHandler(IntPtr handler, bool add);'; \
             $null = [Vyron.Keys]::SetConsoleCtrlHandler([IntPtr]::Zero, $false); \
             & $env:VYRON_TEST_SELF --exact $env:VYRON_TEST_NAME --nocapture; \
             exit $LASTEXITCODE";
        let out = std::process::Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", script])
            .env("VYRON_TEST_SELF", std::env::current_exe().unwrap())
            .env("VYRON_TEST_NAME", test)
            .env(AGAIN, "1")
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&out.stdout);
        let wrong = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{said}\n{wrong}");
        assert!(said.contains("1 passed"), "{said}\n{wrong}");
        false
    }

    #[test]
    fn ctrl_c_stops_the_command_and_the_shell_with_it() {
        #[cfg(windows)]
        if !hears_ctrl_c("tests::ctrl_c_stops_the_command_and_the_shell_with_it") {
            return;
        }
        std::thread::scope(|all| {
            for shell in telling() {
                all.spawn(move || {
                    let wait = match (cfg!(windows), shell.name.as_str()) {
                        (true, "Git Bash") => "echo go; sleep 100",
                        (true, "Command Prompt") => "echo go& ping -n 100 127.0.0.1",
                        (true, _) => "echo go; ping -n 100 127.0.0.1",
                        // Said by the program itself: a shell that is just
                        // starting one does not hear it, in any terminal.
                        _ => "sh -c 'echo go; exec sleep 100'",
                    };
                    let (session, text) = asked(&shell, wait, Some(("go", b"\x03"))).unwrap();
                    assert!(session.interrupted(), "{}: {text}", shell.name);
                });
            }
        });
    }

    /// Ctrl+Z would leave the tab asleep for ever; what a command leaves behind
    /// it is waited for, and ends with its shell.
    #[cfg(unix)]
    #[test]
    fn what_a_command_leaves_behind_it_ends_with_its_shell() {
        std::thread::scope(|all| {
            for (i, shell) in telling().into_iter().enumerate() {
                all.spawn(move || {
                    let name = shell.name.clone();
                    let typed = Some(("go", &b"\x1a"[..]));
                    let (session, text) = asked(&shell, "echo go; sleep 1", typed).unwrap();
                    let code = session.exited().flatten();
                    assert_eq!(code, Some(0), "{name}: {text}");
                    // What it left behind is not cut: it ends by itself.
                    let (session, text) =
                        asked(&shell, "sh -c 'sleep 1; echo late' & echo go", None).unwrap();
                    assert!(text.contains("late"), "{name}: {text}");
                    assert_eq!(session.exited().flatten(), Some(0), "{name}: {text}");
                    // A number of its own, to be found again.
                    let long = format!("sleep {}.{i}", 1_000 + std::process::id());
                    let command = format!("{long} & echo go");
                    let typed = Some(("go", &b"\x03"[..]));
                    let (session, text) = asked(&shell, &command, typed).unwrap();
                    assert_ne!(session.exited().flatten(), Some(0), "{name}: {text}");
                    let from = std::time::Instant::now();
                    let runs = || {
                        let list = std::process::Command::new("ps")
                            .args(["-A", "-o", "args"])
                            .output();
                        let list = list.expect("the list of what runs").stdout;
                        let list = String::from_utf8_lossy(&list).into_owned();
                        list.lines().any(|line| line.trim() == long)
                    };
                    while runs() {
                        let late = from.elapsed() > std::time::Duration::from_secs(5);
                        assert!(!late, "{name} left it behind");
                        std::thread::sleep(std::time::Duration::from_millis(50));
                    }
                });
            }
        });
    }

    /// Reads what the shell prints until it ends.
    fn until_it_ends(session: &mut Session) {
        let from = std::time::Instant::now();
        let ended = |n: &Notice| matches!(n, Notice::Exited(_));
        while !session.update(&colors()).iter().any(ended) {
            let waited = from.elapsed();
            assert!(waited.as_secs() < 20, "the shell has not ended");
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
    }

    #[test]
    fn runs_a_shell() {
        let start = printing(&["\u{1b}[31mbonjour\u{1b}[0m"]);
        let size = Size {
            columns: 20,
            lines: 3,
            cell_width: 8,
            cell_height: 16,
        };
        let mut session = Session::start(&start, size, || {}).unwrap();
        until_it_ends(&mut session);
        assert_eq!(session.exited(), Some(Some(0)));
        assert!(session.line_text(0).starts_with("bonjour"));
        let term = session.lock();
        let cell = &term.grid()[Point::new(Line(0), Column(0))];
        assert_eq!(cell.fg, Color::Named(engine::vte::ansi::NamedColor::Red));
    }

    /// Only its first line was opened, and after a sign of two columns the
    /// link was looked for beside the pointer.
    #[cfg(unix)]
    #[test]
    fn a_link_goes_on_over_the_lines_and_after_wide_signs() {
        let address = "https://example.com/a-long-one?for=this";
        let given = "\x1b]8;;https://example.com/given\x1b\\here\x1b]8;;\x1b\\";
        let wide = "🚀🚀 a.rs:3 🚀";
        let text = format!("{address}\n{wide}\n{given}\nno");
        let start = Start {
            shell: Some((
                "/usr/bin/env".into(),
                vec!["printf".into(), "%s".into(), text],
            )),
            history: 100,
            ..Start::default()
        };
        let size = Size {
            lines: 8,
            ..small()
        };
        let mut session = Session::start(&start, size, || {}).unwrap();
        until_it_ends(&mut session);
        let url = |s: &str| Some(links::Link::Url(s.to_owned()));
        for (line, column) in [(0, 0), (0, 19), (1, 4), (1, 18)] {
            assert_eq!(
                session.link_at(line, column),
                url(address),
                "{line}, {column}"
            );
        }
        let file = Some(links::Link::File {
            path: "a.rs".into(),
            line: Some(3),
            column: None,
        });
        for column in [5, 8, 10] {
            assert_eq!(session.link_at(2, column), file, "{column}");
        }
        assert_eq!(session.link_at(2, 1), None);
        assert_eq!(session.link_at(2, 4), None);
        assert_eq!(session.link_at(3, 2), url("https://example.com/given"));
        assert_eq!(session.link_at(4, 0), None);
        assert_eq!(session.link_at(7, 19), None);
        assert_eq!(session.link_at(99, 99), None);
    }

    #[test]
    fn finds_text_in_the_history() {
        let start = printing(&["alpha", "Beta beta", "alpha.b", "1", "2", "3", "4"]);
        let size = Size {
            columns: 20,
            lines: 3,
            cell_width: 8,
            cell_height: 16,
        };
        let mut session = Session::start(&start, size, || {}).unwrap();
        until_it_ends(&mut session);
        let count = |text: &str, case: bool, regex: bool| {
            let mut search = Search::new(text, case, regex).unwrap();
            session.find_all(&mut search, 100)
        };
        // In the history, above the screen; a and A alike unless asked.
        let found = count("beta", false, false);
        assert_eq!(found.len(), 2);
        assert!(found[0].start().line.0 < 0, "found in the history");
        assert_eq!(found[0].start().column.0, 0);
        assert_eq!(count("beta", true, false).len(), 1);
        // As written, or as a regular expression.
        assert_eq!(count("a.b", false, false).len(), 1);
        assert_eq!(count("a.b", false, true).len(), 2);
        assert!(Search::new("(", false, true).is_err());
        assert!(Search::new("(", false, false).is_ok());
        // Revealing a line of the history scrolls to it.
        let line = found[0].start().line;
        session.reveal(line);
        let offset = session.lock().grid().display_offset() as i32;
        assert!(-offset <= line.0 && line.0 < -offset + 3);
    }

    #[test]
    fn colors_of_cells() {
        let term = Term::new(
            Config::default(),
            &Size {
                columns: 10,
                lines: 2,
                cell_width: 8,
                cell_height: 16,
            },
            engine::event::VoidListener,
        );
        let changed = term.colors();
        let k = colors();
        assert_eq!(
            k.get(3, changed),
            Rgb {
                r: 30,
                g: 30,
                b: 30
            }
        );
        assert_eq!(k.get(16, changed), Rgb { r: 0, g: 0, b: 0 });
        assert_eq!(
            k.get(231, changed),
            Rgb {
                r: 255,
                g: 255,
                b: 255
            }
        );
        assert_eq!(k.get(196, changed), Rgb { r: 255, g: 0, b: 0 });
        assert_eq!(k.get(232, changed), Rgb { r: 8, g: 8, b: 8 });
        assert_eq!(k.get(256, changed), k.foreground);
        assert_eq!(k.get(257, changed), k.background);
        assert_eq!(
            k.resolve(Color::Spec(Rgb { r: 1, g: 2, b: 3 }), changed),
            Rgb { r: 1, g: 2, b: 3 }
        );
    }
}
