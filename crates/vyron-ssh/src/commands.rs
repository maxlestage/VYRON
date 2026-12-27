//! Commands on another computer: one `sh`, kept open there, that runs them
//! one after the other.
//!
//! Nothing here decides whether they may run: who opens it has the yes of the
//! person for this folder. What is asked is never a line of `sh` written by
//! hand: a program and its words, each between quotes, so that no name can
//! become a command.
//!
//! What a command writes comes between marks drawn at random each time `sh`
//! is opened: neither the welcome of the other computer nor what a file holds
//! can be taken for them.

use crate::address::Address;
use crate::link::{Link, Ssh, Why};
use crate::wire::Fault;
use std::fmt::Write as _;
use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel, sync_channel};
use std::time::{Duration, Instant};
use vyron_core::search::Piece;
use vyron_filesystem::Exclude;
use vyron_filesystem::project::MAX_FILE_SIZE;

/// How often a wait looks whether it was told to stop.
const TICK: Duration = Duration::from_millis(50);
/// How long a command that is stopped has to leave.
const GRACE: Duration = Duration::from_secs(2);
/// What is read at once, and how many of these wait to be taken: a command
/// that writes without end waits for us, and does not fill the memory.
const PIECE: usize = 64 * 1024;
const WAITING: usize = 64;
/// The most a command may say of what went wrong.
const MAX_SAID: usize = 1024 * 1024;
/// The names of the files that hold a text take no more than this.
const MAX_NAMES: usize = 32 * 1024 * 1024;
/// Where programs are put by hand: a session without a terminal often does
/// not look there.
const PLACES: &str = "/usr/local/bin:/opt/homebrew/bin:/opt/local/bin";

/// A program to run there.
#[derive(Debug, Clone, Default)]
pub struct Order {
    folder: Vec<u8>,
    words: Vec<Vec<u8>>,
    variables: Vec<(String, Vec<u8>)>,
    input: Option<Vec<u8>>,
}

impl Order {
    /// This program, in this folder.
    pub fn new(folder: impl Into<Vec<u8>>, program: &str) -> Order {
        Order {
            folder: folder.into(),
            words: vec![program.into()],
            ..Order::default()
        }
    }

    /// With this word more.
    pub fn word(mut self, word: impl Into<Vec<u8>>) -> Order {
        self.words.push(word.into());
        self
    }

    /// With these words more.
    pub fn words<W: Into<Vec<u8>>>(mut self, words: impl IntoIterator<Item = W>) -> Order {
        self.words.extend(words.into_iter().map(Into::into));
        self
    }

    /// With this variable. Its name is one of ours, never one that came from
    /// elsewhere.
    pub fn variable(mut self, name: &'static str, value: impl Into<Vec<u8>>) -> Order {
        self.variables.push((name.into(), value.into()));
        self
    }

    /// With this to read. Without it, there is nothing to read.
    pub fn input(mut self, input: impl Into<Vec<u8>>) -> Order {
        self.input = Some(input.into());
        self
    }

    /// The line that `sh` reads. None when a word holds a zero byte, that no
    /// program can be given.
    fn line(&self, mark: &str) -> Option<Vec<u8>> {
        let variables = self.variables.iter().map(|(_, value)| value);
        let mut all = self.words.iter().chain(variables).chain([&self.folder]);
        if all.any(|word| word.contains(&0)) {
            return None;
        }
        let mut line = b"{ said=$( { cd -- ".to_vec();
        quoted(&mut line, &self.folder);
        line.extend(b" && ");
        if let Some(input) = &self.input {
            line.extend(b"printf '");
            for byte in input {
                match byte {
                    b' '..=b'~' if !matches!(byte, b'\'' | b'\\' | b'%') => line.push(*byte),
                    _ => line.extend(format!("\\{byte:03o}").bytes()),
                }
            }
            line.extend(b"' | ");
        }
        line.extend(b"env");
        for (name, value) in &self.variables {
            line.push(b' ');
            line.extend(name.bytes());
            line.push(b'=');
            quoted(&mut line, value);
        }
        // It says its number, to be stopped by it, then becomes the program.
        line.extend(br#" sh -c 'printf "\n%s b%s\n" "$0" "$$"; exec "$@"' "#);
        line.extend(mark.bytes());
        for word in &self.words {
            line.push(b' ');
            quoted(&mut line, word);
        }
        let end = format!(
            "; }} 2>&1 >&3 3>&- ); printf '\\n%s e%s\\n%s\\n%s s0\\n' {mark} \"$?\" \"$said\" {mark}; }} 3>&1 </dev/null &\n"
        );
        line.extend(end.bytes());
        Some(line)
    }
}

/// A word for `sh`, that means itself and nothing else.
fn quoted(line: &mut Vec<u8>, word: &[u8]) {
    line.push(b'\'');
    for byte in word {
        match byte {
            b'\'' => line.extend(br"'\''"),
            byte => line.push(*byte),
        }
    }
    line.push(b'\'');
}

/// A pattern of VYRON as `find` writes it: `[` and `\\` mean something there.
fn named(pattern: &str) -> String {
    let mut out = String::new();
    for c in pattern.chars() {
        if matches!(c, '[' | ']' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// What a program did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Done {
    /// Zero when all went well.
    pub code: i32,
    /// What it wrote.
    pub out: Vec<u8>,
    /// What it said of what went wrong.
    pub said: String,
}

/// The `sh` of another computer. It leaves with its connection.
pub struct Shell {
    /// To the thread that writes: nothing that is long to send stops who asks.
    out: Sender<Vec<u8>>,
    come: Receiver<Vec<u8>>,
    mark: String,
    link: Option<Link>,
    over: Option<Fault>,
}

impl std::fmt::Debug for Shell {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Shell").field("over", &self.over).finish()
    }
}

/// What was read, up to the last mark of a command.
#[derive(Default)]
struct Reading {
    bytes: Vec<u8>,
    /// Up to where no mark begins.
    seen: usize,
    /// Its number there, once it runs.
    runs: Option<u32>,
    out: Vec<u8>,
    code: Option<i32>,
}

impl Reading {
    /// Looks at what came: the whole answer once it is there.
    fn take(&mut self, mark: &str) -> Result<Option<Done>, Fault> {
        while let Some((at, kind, number, end)) = self.next_mark(mark)? {
            let before = self.bytes[..at].to_vec();
            self.bytes.drain(..end);
            self.seen = 0;
            match (kind, self.runs, self.code) {
                // What came before is not from the command.
                (b'b', None, None) => self.runs = Some(number),
                (b'e', runs, None) => {
                    if runs.is_some() {
                        self.out = before;
                    }
                    self.code = i32::try_from(number).ok();
                }
                (b's', _, Some(code)) => {
                    return Ok(Some(Done {
                        code,
                        out: std::mem::take(&mut self.out),
                        said: String::from_utf8_lossy(&before).trim_end().to_owned(),
                    }));
                }
                _ => return Err(Fault::Lied("marks that do not follow")),
            }
        }
        Ok(None)
    }

    /// The first mark that is whole: where the line before it ends, what it
    /// says, and where it ends.
    fn next_mark(&mut self, mark: &str) -> Result<Option<(usize, u8, u32, usize)>, Fault> {
        let mark = mark.as_bytes();
        loop {
            let Some(at) = self.bytes[self.seen..].iter().position(|b| *b == b'\n') else {
                self.seen = self.bytes.len();
                return Ok(None);
            };
            let at = self.seen + at;
            let after = &self.bytes[at + 1..];
            let same = after.len().min(mark.len());
            if after[..same] != mark[..same] {
                self.seen = at + 1;
                continue;
            }
            // Perhaps one, and perhaps not all of it is there.
            self.seen = at;
            let Some(rest) = after.get(mark.len()..) else {
                return Ok(None);
            };
            let Some(end) = rest.iter().take(16).position(|b| *b == b'\n') else {
                return match rest.len() < 16 {
                    true => Ok(None),
                    false => Err(Fault::Lied("a mark without an end")),
                };
            };
            let words = std::str::from_utf8(&rest[..end]).unwrap_or_default();
            let kind = words.strip_prefix(' ').and_then(|w| w.bytes().next());
            let number = words.get(2..).and_then(|n| n.parse().ok());
            let (Some(kind), Some(number)) = (kind, number) else {
                return Err(Fault::Lied("a mark that says nothing"));
            };
            return Ok(Some((at, kind, number, at + 1 + mark.len() + end + 1)));
        }
    }
}

impl Ssh {
    /// Opens an `sh` on this computer, for the commands of a folder that the
    /// person said yes to. Until it answers, `ssh` may ask them.
    pub fn commands(&self, address: &Address, stop: &AtomicBool) -> Result<Shell, Why> {
        let (read, write, mut link) = self.start(address, &["exec sh"])?;
        let shell = Shell::open(read, write);
        let mut shell = match shell {
            Ok(shell) => shell,
            Err(_) => return Err(Why::NotStarted("no thread".into())),
        };
        // Nothing is lost when it does not look there.
        let places = format!("PATH=\"$PATH:{PLACES}\"; export PATH\n");
        let _ = shell.out.send(places.into_bytes());
        match shell.run(&Order::new("/", "true"), 0, stop) {
            Ok(_) => {
                shell.link = Some(link);
                Ok(shell)
            }
            Err(Fault::Stopped) => {
                link.stop();
                Err(Why::Stopped)
            }
            // An account for files alone says so where nobody listens.
            Err(_) => match link.why() {
                Why::Other(words) if words.is_empty() => Err(Why::NoCommands),
                other => Err(other),
            },
        }
    }
}

impl Shell {
    /// Speaks to an `sh` at the other end of these two.
    fn open(
        mut read: impl Read + Send + 'static,
        mut write: impl Write + Send + 'static,
    ) -> std::io::Result<Shell> {
        let mut drawn = [0; 16];
        getrandom::fill(&mut drawn).map_err(std::io::Error::other)?;
        let mut mark = String::from("vyron-");
        for byte in drawn {
            let _ = write!(mark, "{byte:02x}");
        }
        let (out, lines) = channel::<Vec<u8>>();
        let (to, come) = sync_channel(WAITING);
        let writes = std::thread::Builder::new().name("vyron-ssh-tell".into());
        writes.spawn(move || {
            for line in lines {
                if (write.write_all(&line).and_then(|()| write.flush())).is_err() {
                    return;
                }
            }
        })?;
        let reads = std::thread::Builder::new().name("vyron-ssh-hear".into());
        reads.spawn(move || {
            let mut piece = vec![0; PIECE];
            loop {
                match read.read(&mut piece) {
                    Ok(0) => return,
                    Ok(n) if to.send(piece[..n].to_vec()).is_err() => return,
                    Ok(_) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                    Err(_) => return,
                }
            }
        })?;
        Ok(Shell {
            out,
            come,
            mark,
            link: None,
            over: None,
        })
    }

    /// Whether nothing more can be run: the connection is over.
    pub fn is_over(&mut self) -> bool {
        self.over.is_some() || self.link.as_mut().is_some_and(Link::is_over)
    }

    /// Why it ended, once it did.
    pub fn why(&mut self) -> Why {
        self.link.as_mut().map_or(Why::Stopped, Link::why)
    }

    /// Runs this, and waits for its end. It is stopped when it is told to, or
    /// when it writes more than `most`: `sh` stays for the next one. Nothing
    /// that was cut is run again.
    pub fn run(&mut self, order: &Order, most: usize, stop: &AtomicBool) -> Result<Done, Fault> {
        if let Some(fault) = &self.over {
            return Err(fault.clone());
        }
        let line = order.line(&self.mark);
        let line = line.ok_or_else(|| Fault::Failed("a word with a zero byte".into()))?;
        if self.out.send(line).is_err() {
            return Err(self.end(Fault::Lost));
        }
        let mut reading = Reading::default();
        // Why it is being stopped, and until when it is waited for.
        let mut leaves: Option<(Fault, Instant)> = None;
        loop {
            match self.come.recv_timeout(TICK) {
                Ok(piece) => reading.bytes.extend(piece),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Err(self.end(Fault::Lost)),
            }
            match reading.take(&self.mark) {
                Ok(Some(done)) => return leaves.map_or(Ok(done), |(why, _)| Err(why)),
                Ok(None) => {}
                Err(fault) => return Err(self.end(fault)),
            }
            let limit = match reading.code {
                Some(_) => MAX_SAID,
                None => most.saturating_add(PIECE),
            };
            match &leaves {
                Some((why, until)) => {
                    // What it still writes is not kept.
                    reading.forget(&self.mark);
                    if Instant::now() >= *until {
                        let why = why.clone();
                        self.end(Fault::Lost);
                        return Err(why);
                    }
                }
                None => {
                    let why = if stop.load(Ordering::Relaxed) {
                        Fault::Stopped
                    } else if reading.bytes.len() > limit {
                        Fault::TooMuch
                    } else {
                        continue;
                    };
                    match reading.runs {
                        Some(number) => {
                            let line = format!("kill -TERM {number} 2>/dev/null\n");
                            let _ = self.out.send(line.into_bytes());
                            leaves = Some((why, Instant::now() + GRACE));
                        }
                        // It never began: `sh` does not answer.
                        None => {
                            self.end(Fault::Lost);
                            return Err(why);
                        }
                    }
                }
            }
        }
    }

    /// The files of `folder` that hold this piece, or all of them without
    /// one: by `find` and `grep`, that every system has. More than those that
    /// VYRON would find, never fewer: it looks in them once they are here.
    /// Those too large to be looked in are left out, and those it may not
    /// read. No order.
    pub fn holding(
        &mut self,
        folder: &str,
        piece: Option<&Piece>,
        exclude: &Exclude,
        stop: &AtomicBool,
    ) -> Result<Vec<String>, Fault> {
        let mut order = Order::new(folder, "find")
            .variable("LC_ALL", "C")
            .words([".", "("]);
        for pattern in exclude.patterns() {
            // There `?` is a byte, and not a letter: those stay.
            if !pattern.contains('?') {
                order = order.words(["-name", &named(&pattern), "-o"]);
            }
        }
        // Only what is in the folder, never the folder itself.
        order = order.words(["-name", ".git", ")", "!", "-name", "."]);
        order = order.words(["-prune", "-o", "-type", "f"]);
        let largest = format!("-{}c", MAX_FILE_SIZE + 1);
        order = order.words(["-size", &largest]);
        order = match piece {
            Some(piece) => {
                let how = if piece.any_case { "-liF" } else { "-lF" };
                let grep = ["-exec", "grep", how, "-e", &piece.text, "{}", "+"];
                order.words(grep)
            }
            None => order.word("-print"),
        };
        let done = self.run(&order, MAX_NAMES, stop)?;
        // One when nothing holds it, or when a file could not be read.
        if done.code > 1 && done.out.is_empty() {
            return Err(Fault::Failed(done.said.chars().take(200).collect()));
        }
        // A name on two lines, or that is not text, is not in the list of
        // the files either.
        let names = done.out.split(|b| *b == b'\n');
        let names = names.filter_map(|name| std::str::from_utf8(name).ok());
        let names = names.filter_map(|name| name.strip_prefix("./"));
        Ok(names.map(str::to_owned).collect())
    }

    /// Nothing more is run, and this is why.
    fn end(&mut self, fault: Fault) -> Fault {
        if let Some(link) = &mut self.link {
            match fault {
                // Its last words are still to be heard.
                Fault::Lost if link.is_over() => {}
                _ => link.stop(),
            }
        }
        self.over.get_or_insert(fault).clone()
    }
}

impl Reading {
    /// Keeps only what may be the start of a mark.
    fn forget(&mut self, mark: &str) {
        let kept = mark.len() + 32;
        if self.bytes.len() > kept {
            let cut = self.seen.min(self.bytes.len() - kept);
            self.bytes.drain(..cut);
            self.seen -= cut;
        }
    }
}

#[cfg(test)]
mod tests;
