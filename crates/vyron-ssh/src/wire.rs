//! The files of the other computer, asked for with SFTP (version 3, the one
//! every OpenSSH speaks), through the two ends of a program.
//!
//! What answers is not trusted: the size of a packet, the number of a
//! request, the length of a list and the time an answer takes all have a
//! limit, and one that lies is not listened to any more.
//!
//! Requests leave together, up to [`AT_ONCE`]: over a network, one after the
//! other would wait for each.

use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{BufReader, Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// The largest packet taken: what OpenSSH sends at most, and its head.
const MAX_PACKET: usize = 256 * 1024 + 1024;
/// What is read or written by one request: every server takes that much.
const PIECE: usize = 32 * 1024;
/// The requests that wait for an answer at the same time.
const AT_ONCE: usize = 64;
/// How long an answer takes at most. The connection itself is watched by
/// `ssh`, which ends in fifteen seconds when nothing comes any more.
pub(crate) const PATIENCE: Duration = Duration::from_secs(60);
/// How often a wait looks whether it was told to stop.
const LOOK: Duration = Duration::from_millis(50);

/// The numbers of the protocol.
mod kind {
    pub const INIT: u8 = 1;
    pub const VERSION: u8 = 2;
    pub const OPEN: u8 = 3;
    pub const CLOSE: u8 = 4;
    pub const READ: u8 = 5;
    pub const WRITE: u8 = 6;
    pub const LSTAT: u8 = 7;
    pub const FSTAT: u8 = 8;
    pub const FSETSTAT: u8 = 10;
    pub const OPENDIR: u8 = 11;
    pub const READDIR: u8 = 12;
    pub const REMOVE: u8 = 13;
    pub const MKDIR: u8 = 14;
    pub const RMDIR: u8 = 15;
    pub const REALPATH: u8 = 16;
    pub const STAT: u8 = 17;
    pub const RENAME: u8 = 18;
    pub const STATUS: u8 = 101;
    pub const HANDLE: u8 = 102;
    pub const DATA: u8 = 103;
    pub const NAME: u8 = 104;
    pub const ATTRS: u8 = 105;
    pub const EXTENDED: u8 = 200;
}

const FSYNC: &str = "fsync@openssh.com";
const REPLACE: &str = "posix-rename@openssh.com";

/// Why something was not done there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fault {
    /// Nothing has this name.
    Missing,
    /// The account may not.
    Denied,
    /// The other computer said no: its words.
    Failed(String),
    /// It does not know how to do that.
    Unknown,
    /// It is not a file.
    NotFile,
    /// More than what was asked for at most.
    TooMuch,
    /// It was told to stop.
    Stopped,
    /// The connection is over.
    Lost,
    /// What it answered is not SFTP, or not what was asked: the connection
    /// is over.
    Lied(&'static str),
}

impl Fault {
    /// Whether nothing more can be asked.
    pub fn is_over(&self) -> bool {
        matches!(self, Fault::Lost | Fault::Lied(_))
    }

    /// Whether it ends the whole work, and not only what it is about.
    pub(crate) fn stops(&self) -> bool {
        self.is_over() || *self == Fault::Stopped
    }
}

/// What a name is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A file.
    File,
    /// A folder.
    Folder,
    /// A link.
    Link,
    /// Something else: a device, a socket.
    Other,
}

/// What is known of a file there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Attr {
    /// What it is.
    pub kind: Kind,
    /// Its size, in bytes.
    pub size: u64,
    /// Its rights, as Unix writes them.
    pub mode: u32,
    /// When it was last written, in seconds since 1970: no finer.
    pub time: u32,
}

/// A name in a folder. Its bytes are those of the other computer: they can
/// be no text, or a name this one cannot give a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// The name alone, never a path.
    pub name: Vec<u8>,
    /// What it is.
    pub attr: Attr,
}

/// A file that was read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Text {
    /// What it was when it was opened.
    pub attr: Attr,
    /// What it holds.
    pub bytes: Vec<u8>,
    /// Whether it was the same once read: someone else can write it
    /// meanwhile.
    pub steady: bool,
}

/// What a thread that reads the answers sends.
enum Came {
    Answer(u32, u8, Vec<u8>),
    Over(Fault),
}

/// The numbers of the requests an answer can come for.
type Asked = Arc<Mutex<HashSet<u32>>>;

/// The other computer, listening.
pub struct Wire {
    /// To the thread that writes: a server that reads nothing stops it, not
    /// who asks.
    out: Sender<Vec<u8>>,
    come: Receiver<Came>,
    asked: Asked,
    /// The answers somebody waits for, that came before their turn.
    early: HashMap<u32, (u8, Vec<u8>)>,
    wanted: HashSet<u32>,
    last: u32,
    syncs: bool,
    replaces: bool,
    patience: Duration,
    over: Option<Fault>,
}

/// Bytes with their length first.
fn text(out: &mut Vec<u8>, bytes: &[u8]) {
    let length = u32::try_from(bytes.len()).unwrap_or(u32::MAX);
    out.extend(length.to_be_bytes());
    out.extend(bytes);
}

/// The same, alone.
fn one(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len() + 4);
    text(&mut out, bytes);
    out
}

/// An answer, read from its start. A piece that is not there is a lie.
struct Answer<'a>(&'a [u8]);

impl<'a> Answer<'a> {
    fn take(&mut self, count: usize) -> Result<&'a [u8], Fault> {
        let (piece, rest) = self
            .0
            .split_at_checked(count)
            .ok_or(Fault::Lied("an answer cut short"))?;
        self.0 = rest;
        Ok(piece)
    }

    fn number(&mut self) -> Result<u32, Fault> {
        let bytes = self.take(4)?;
        Ok(bytes.iter().fold(0, |n, b| (n << 8) | u32::from(*b)))
    }

    fn long(&mut self) -> Result<u64, Fault> {
        let high = u64::from(self.number()?);
        Ok((high << 32) | u64::from(self.number()?))
    }

    fn bytes(&mut self) -> Result<&'a [u8], Fault> {
        let length = self.number()? as usize;
        self.take(length)
    }

    fn attr(&mut self) -> Result<Attr, Fault> {
        let flags = self.number()?;
        let size = if flags & 1 != 0 { self.long()? } else { 0 };
        if flags & 2 != 0 {
            self.take(8)?;
        }
        let mode = if flags & 4 != 0 { self.number()? } else { 0 };
        let time = if flags & 8 != 0 {
            self.number()?;
            self.number()?
        } else {
            0
        };
        if flags & 0x8000_0000 != 0 {
            // Each one takes eight bytes at least: this ends with the packet.
            for _ in 0..self.number()? {
                self.bytes()?;
                self.bytes()?;
            }
        }
        let kind = match mode & 0o170_000 {
            0o100_000 => Kind::File,
            0o040_000 => Kind::Folder,
            0o120_000 => Kind::Link,
            _ => Kind::Other,
        };
        Ok(Attr {
            kind,
            size,
            mode: mode & 0o7777,
            time,
        })
    }

    /// What a status says: nothing when all went well.
    fn status(&mut self) -> Result<Option<Fault>, Fault> {
        let code = self.number()?;
        // Older servers give no words.
        let words = self.bytes().unwrap_or_default();
        Ok(match code {
            0 => None,
            2 => Some(Fault::Missing),
            3 => Some(Fault::Denied),
            6 | 7 => return Err(Fault::Lost),
            8 => Some(Fault::Unknown),
            _ => {
                let words = String::from_utf8_lossy(words);
                let shown = words.chars().filter(|c| !c.is_control());
                Some(Fault::Failed(shown.take(200).collect()))
            }
        })
    }
}

/// The end of a list, or of a file.
const END: u32 = 1;

/// Reads one packet: its kind, then its bytes.
fn packet(from: &mut impl Read) -> Result<(u8, Vec<u8>), Fault> {
    let mut head = [0; 4];
    from.read_exact(&mut head).map_err(|_| Fault::Lost)?;
    let length = u32::from_be_bytes(head) as usize;
    if length == 0 || length > MAX_PACKET {
        return Err(Fault::Lied("a packet of a size it cannot have"));
    }
    let mut bytes = vec![0; length];
    from.read_exact(&mut bytes).map_err(|_| Fault::Lost)?;
    let kind = bytes.remove(0);
    Ok((kind, bytes))
}

/// Reads the answers until the end, and hands over those that were asked
/// for: who is not listened to cannot fill the memory.
fn listen(from: impl Read, asked: &Asked, to: &Sender<Came>) {
    let mut from = BufReader::with_capacity(128 * 1024, from);
    let mut next = || -> Result<Came, Fault> {
        let (kind, bytes) = packet(&mut from)?;
        let mut answer = Answer(&bytes);
        let id = answer.number()?;
        let known = asked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&id);
        if !known {
            return Err(Fault::Lied("an answer to nothing"));
        }
        Ok(Came::Answer(id, kind, answer.0.to_vec()))
    };
    loop {
        let came = next().unwrap_or_else(Came::Over);
        let over = matches!(came, Came::Over(_));
        if to.send(came).is_err() || over {
            return;
        }
    }
}

impl Wire {
    /// Speaks to a server at the other end of these two.
    pub fn open(
        read: impl Read + Send + 'static,
        write: impl Write + Send + 'static,
        stop: &AtomicBool,
    ) -> Result<Wire, Fault> {
        Wire::greet(read, write, PATIENCE, None, stop)
    }

    /// The same, for as long as a question is `held` in front of the person:
    /// they may look for their phrase. The other computer has this time to
    /// answer once they did.
    pub(crate) fn greet(
        mut read: impl Read + Send + 'static,
        mut write: impl Write + Send + 'static,
        patience: Duration,
        held: Option<&AtomicBool>,
        stop: &AtomicBool,
    ) -> Result<Wire, Fault> {
        let (out, lines) = channel::<Vec<u8>>();
        let (to, come) = channel();
        let asked = Asked::default();
        let spawn = |name: &str, work: Box<dyn FnOnce() + Send>| {
            let thread = std::thread::Builder::new().name(name.into());
            thread.spawn(work).map(drop).map_err(|_| Fault::Lost)
        };
        spawn(
            "vyron-ssh-write",
            Box::new(move || {
                for bytes in lines {
                    if write
                        .write_all(&bytes)
                        .and_then(|()| write.flush())
                        .is_err()
                    {
                        return;
                    }
                }
            }),
        )?;
        let numbers = Arc::clone(&asked);
        // The answer to the greeting has no number: it is the first one.
        numbers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(0);
        spawn(
            "vyron-ssh-read",
            Box::new(move || {
                let first = packet(&mut read);
                numbers
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .remove(&0);
                let came = match first {
                    Ok((kind, bytes)) => Came::Answer(0, kind, bytes),
                    Err(fault) => Came::Over(fault),
                };
                let over = matches!(came, Came::Over(_));
                if to.send(came).is_ok() && !over {
                    listen(read, &numbers, &to);
                }
            }),
        )?;
        let mut wire = Wire {
            out,
            come,
            asked,
            early: HashMap::new(),
            wanted: HashSet::from([0]),
            last: 0,
            syncs: false,
            replaces: false,
            patience,
            over: None,
        };
        let mut hello = 5_u32.to_be_bytes().to_vec();
        hello.push(kind::INIT);
        hello.extend(3_u32.to_be_bytes());
        wire.out.send(hello).map_err(|_| Fault::Lost)?;
        let (kind, bytes) = wire.wait_held(0, held, stop)?;
        let mut answer = Answer(&bytes);
        if kind != kind::VERSION || answer.number()? != 3 {
            return Err(Fault::Lied("another protocol"));
        }
        while !answer.0.is_empty() {
            let name = answer.bytes()?;
            answer.bytes()?;
            wire.syncs |= name == FSYNC.as_bytes();
            wire.replaces |= name == REPLACE.as_bytes();
        }
        Ok(wire)
    }

    /// Gives an answer this long to come, at most.
    pub fn patient(mut self, patience: Duration) -> Wire {
        self.patience = patience;
        self
    }

    /// Whether a file can take the place of another in one go.
    pub fn replaces(&self) -> bool {
        self.replaces
    }

    /// Why nothing more can be asked, once it is so.
    pub fn over(&self) -> Option<&Fault> {
        self.over.as_ref()
    }

    /// Sends a request; its number.
    fn ask(&mut self, kind: u8, body: &[u8]) -> Result<u32, Fault> {
        if let Some(fault) = &self.over {
            return Err(fault.clone());
        }
        // Zero is for the greeting. A number in use is not given again.
        let mut asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            self.last = self.last.checked_add(1).unwrap_or(1);
            if asked.insert(self.last) {
                break;
            }
        }
        drop(asked);
        let id = self.last;
        let length = u32::try_from(body.len() + 5).map_err(|_| Fault::TooMuch)?;
        let mut bytes = Vec::with_capacity(body.len() + 9);
        bytes.extend(length.to_be_bytes());
        bytes.push(kind);
        bytes.extend(id.to_be_bytes());
        bytes.extend(body);
        if self.out.send(bytes).is_err() {
            return Err(self.end(Fault::Lost));
        }
        self.wanted.insert(id);
        Ok(id)
    }

    /// Nothing more is asked, and this is why.
    fn end(&mut self, fault: Fault) -> Fault {
        self.early.clear();
        self.over.get_or_insert(fault).clone()
    }

    /// Nobody waits any more for what was asked. What was opened for that is
    /// let go.
    fn forget(&mut self) {
        self.wanted.clear();
        for (kind, bytes) in std::mem::take(&mut self.early).into_values() {
            self.unwanted(kind, &bytes);
        }
    }

    /// An answer nobody waits for: a file that was opened is let go, or the
    /// other computer would keep it open until the end.
    fn unwanted(&mut self, kind: u8, bytes: &[u8]) {
        if kind == kind::HANDLE
            && let Ok(handle) = Answer(bytes).bytes()
        {
            self.let_go(handle);
        }
    }

    /// Waits for the answer of this number.
    fn wait(&mut self, id: u32, stop: &AtomicBool) -> Result<(u8, Vec<u8>), Fault> {
        self.wait_held(id, None, stop)
    }

    fn wait_held(
        &mut self,
        id: u32,
        held: Option<&AtomicBool>,
        stop: &AtomicBool,
    ) -> Result<(u8, Vec<u8>), Fault> {
        let mut until = Instant::now() + self.patience;
        loop {
            if held.is_some_and(|held| held.load(Ordering::Relaxed)) {
                until = Instant::now() + self.patience;
            }
            if let Some(answer) = self.early.remove(&id) {
                return Ok(answer);
            }
            if let Some(fault) = &self.over {
                return Err(fault.clone());
            }
            if stop.load(Ordering::Relaxed) {
                self.forget();
                return Err(Fault::Stopped);
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(self.end(Fault::Lied("no answer in time")));
            }
            match self.come.recv_timeout(left.min(LOOK)) {
                Ok(Came::Answer(id, kind, bytes)) => {
                    if self.wanted.remove(&id) {
                        self.early.insert(id, (kind, bytes));
                    } else {
                        self.unwanted(kind, &bytes);
                    }
                }
                Ok(Came::Over(fault)) => return Err(self.end(fault)),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Err(self.end(Fault::Lost)),
            }
        }
    }

    /// Waits for an answer of this kind, or for why there is none: a lie
    /// ends the connection.
    fn answer(&mut self, id: u32, kind: u8, stop: &AtomicBool) -> Result<Vec<u8>, Fault> {
        let (came, bytes) = self.wait(id, stop)?;
        if came == kind {
            return Ok(bytes);
        }
        if came != kind::STATUS {
            return Err(self.end(Fault::Lied("another answer")));
        }
        match Answer(&bytes).status() {
            Ok(Some(fault)) => Err(fault),
            Ok(None) => Err(self.end(Fault::Lied("a yes and nothing else"))),
            Err(fault) => Err(self.end(fault)),
        }
    }

    /// Reads an answer, whose lies end the connection.
    fn parse<'a, T>(
        &mut self,
        bytes: &'a [u8],
        read: impl FnOnce(&mut Answer<'a>) -> Result<T, Fault>,
    ) -> Result<T, Fault> {
        read(&mut Answer(bytes)).map_err(|fault| self.end(fault))
    }

    /// Waits for a yes.
    fn done(&mut self, id: u32, stop: &AtomicBool) -> Result<(), Fault> {
        let (kind, bytes) = self.wait(id, stop)?;
        if kind != kind::STATUS {
            return Err(self.end(Fault::Lied("another answer")));
        }
        match self.parse(&bytes, Answer::status)? {
            Some(fault) => Err(fault),
            None => Ok(()),
        }
    }

    /// Lets go of a file, or of a folder: nobody waits for the answer.
    fn let_go(&mut self, handle: &[u8]) {
        if let Ok(id) = self.ask(kind::CLOSE, &one(handle)) {
            self.wanted.remove(&id);
        }
    }

    fn handle(&mut self, id: u32, stop: &AtomicBool) -> Result<Vec<u8>, Fault> {
        let bytes = self.answer(id, kind::HANDLE, stop)?;
        self.parse(&bytes, |a| a.bytes().map(<[u8]>::to_vec))
    }

    fn attr(&mut self, id: u32, stop: &AtomicBool) -> Result<Attr, Fault> {
        let bytes = self.answer(id, kind::ATTRS, stop)?;
        self.parse(&bytes, Answer::attr)
    }

    /// The whole path of a name there, its links followed.
    pub fn real(&mut self, path: &[u8], stop: &AtomicBool) -> Result<Vec<u8>, Fault> {
        let id = self.ask(kind::REALPATH, &one(path))?;
        let bytes = self.answer(id, kind::NAME, stop)?;
        self.parse(&bytes, |a| match a.number()? {
            1 => a.bytes().map(<[u8]>::to_vec),
            _ => Err(Fault::Lied("not one path")),
        })
    }

    /// What this path is; what a link leads to when `through`.
    pub fn look(&mut self, path: &[u8], through: bool, stop: &AtomicBool) -> Result<Attr, Fault> {
        let kind = if through { kind::STAT } else { kind::LSTAT };
        let id = self.ask(kind, &one(path))?;
        self.attr(id, stop)
    }

    /// What each of these folders holds, asked for together: `most` names at
    /// most in all. The first error is that of the connection, each other
    /// one that of its folder.
    pub fn list(
        &mut self,
        folders: &[Vec<u8>],
        most: usize,
        stop: &AtomicBool,
    ) -> Result<Vec<Result<Vec<Entry>, Fault>>, Fault> {
        let mut found = Vec::with_capacity(folders.len());
        let mut left = most;
        for some in folders.chunks(AT_ONCE) {
            let lists = self.list_some(some, &mut left, stop)?;
            found.extend(lists);
        }
        Ok(found)
    }

    fn list_some(
        &mut self,
        folders: &[Vec<u8>],
        left: &mut usize,
        stop: &AtomicBool,
    ) -> Result<Vec<Result<Vec<Entry>, Fault>>, Fault> {
        let mut open = Vec::with_capacity(folders.len());
        let lists = self.list_open(folders, left, &mut open, stop);
        // Those it did not read to their end.
        self.forget();
        for (_, handle) in open {
            self.let_go(&handle);
        }
        lists
    }

    fn list_open(
        &mut self,
        folders: &[Vec<u8>],
        left: &mut usize,
        open: &mut Vec<(usize, Vec<u8>)>,
        stop: &AtomicBool,
    ) -> Result<Vec<Result<Vec<Entry>, Fault>>, Fault> {
        let mut found: Vec<Result<Vec<Entry>, Fault>> = Vec::with_capacity(folders.len());
        let mut ids = Vec::with_capacity(folders.len());
        for folder in folders {
            ids.push(self.ask(kind::OPENDIR, &one(folder))?);
        }
        for (at, id) in ids.into_iter().enumerate() {
            match self.handle(id, stop) {
                Ok(handle) => {
                    open.push((at, handle));
                    found.push(Ok(Vec::new()));
                }
                Err(fault) if fault.stops() => return Err(fault),
                Err(fault) => found.push(Err(fault)),
            }
        }
        while !open.is_empty() {
            let mut ids = VecDeque::with_capacity(open.len());
            for (_, handle) in open.iter() {
                ids.push_back(self.ask(kind::READDIR, &one(handle))?);
            }
            // The folders that go on stay in the list.
            let mut index = 0;
            while let Some(id) = ids.pop_front() {
                let at = open[index].0;
                let ended = match self.names(id, stop) {
                    Ok(Some(names)) => {
                        *left = left.checked_sub(names.len()).ok_or(Fault::TooMuch)?;
                        if let Ok(all) = &mut found[at] {
                            all.extend(names);
                        }
                        false
                    }
                    Ok(None) => true,
                    Err(fault) if fault.stops() => return Err(fault),
                    Err(fault) => {
                        found[at] = Err(fault);
                        true
                    }
                };
                if ended {
                    let (_, handle) = open.remove(index);
                    self.let_go(&handle);
                } else {
                    index += 1;
                }
            }
        }
        Ok(found)
    }

    /// Some of the names of a folder; none at its end.
    fn names(&mut self, id: u32, stop: &AtomicBool) -> Result<Option<Vec<Entry>>, Fault> {
        let (kind, bytes) = self.wait(id, stop)?;
        if kind == kind::STATUS {
            let ended = Answer(&bytes).number() == Ok(END);
            return match (ended, self.parse(&bytes, Answer::status)?) {
                (true, _) => Ok(None),
                (false, Some(fault)) => Err(fault),
                (false, None) => Err(self.end(Fault::Lied("a yes and nothing else"))),
            };
        }
        if kind != kind::NAME {
            return Err(self.end(Fault::Lied("another answer")));
        }
        self.parse(&bytes, |a| {
            let count = a.number()?;
            // An empty list again and again would never end.
            if count == 0 {
                return Err(Fault::Lied("a list of nothing"));
            }
            let mut names = Vec::new();
            for _ in 0..count {
                let name = a.bytes()?;
                a.bytes()?;
                let attr = a.attr()?;
                if name == b"." || name == b".." {
                    continue;
                }
                if name.is_empty() || name.iter().any(|&b| b == b'/' || b == 0) {
                    return Err(Fault::Lied("a name that is a path"));
                }
                names.push(Entry {
                    name: name.to_vec(),
                    attr,
                });
            }
            Ok(Some(names))
        })
    }

    /// Reads a file of `most` bytes at most. Only one that is known to be a
    /// file, from its folder or from [`Wire::look`]: a server that opens a
    /// pipe waits for who writes in it, and answers nobody any more.
    pub fn read(&mut self, path: &[u8], most: usize, stop: &AtomicBool) -> Result<Text, Fault> {
        let mut body = one(path);
        body.extend(1_u32.to_be_bytes());
        body.extend(0_u32.to_be_bytes());
        let id = self.ask(kind::OPEN, &body)?;
        let handle = self.handle(id, stop)?;
        let read = self.read_open(&handle, most, stop);
        self.let_go(&handle);
        read
    }

    fn read_open(&mut self, handle: &[u8], most: usize, stop: &AtomicBool) -> Result<Text, Fault> {
        let piece = |at: u64, length: usize| {
            let mut body = one(handle);
            body.extend(at.to_be_bytes());
            body.extend(u32::try_from(length).unwrap_or(u32::MAX).to_be_bytes());
            body
        };
        let about = self.ask(kind::FSTAT, &one(handle))?;
        // The first piece with it: a small file is there in one go.
        let mut waits = VecDeque::from([(0, PIECE, self.ask(kind::READ, &piece(0, PIECE))?)]);
        let attr = self.attr(about, stop)?;
        if attr.kind != Kind::File {
            self.forget();
            return Err(Fault::NotFile);
        }
        if attr.size > most as u64 {
            self.forget();
            return Err(Fault::TooMuch);
        }
        let mut bytes = Vec::with_capacity(usize::try_from(attr.size).unwrap_or(0));
        let mut next = PIECE as u64;
        while let Some((at, length, id)) = waits.pop_front() {
            let (kind, came) = self.wait(id, stop)?;
            if kind == kind::STATUS && Answer(&came).number() == Ok(END) {
                // The end: what was asked past it holds nothing.
                break;
            }
            let data = match kind {
                kind::DATA => self.parse(&came, |a| a.bytes().map(<[u8]>::to_vec))?,
                kind::STATUS => {
                    let fault = self.parse(&came, Answer::status)?;
                    self.forget();
                    return Err(fault.unwrap_or(Fault::Failed(String::new())));
                }
                _ => return Err(self.end(Fault::Lied("another answer"))),
            };
            if data.is_empty() || data.len() > length {
                return Err(self.end(Fault::Lied("a piece of another size")));
            }
            bytes.extend(&data);
            if bytes.len() > most {
                self.forget();
                return Err(Fault::TooMuch);
            }
            if data.len() < length {
                // Less than asked: the rest of this piece comes first.
                let (at, length) = (at + data.len() as u64, length - data.len());
                let id = self.ask(kind::READ, &piece(at, length))?;
                waits.push_front((at, length, id));
            }
            // Past the size it said, one at a time: only to see the end.
            while waits.len() < AT_ONCE && (next < attr.size || waits.is_empty()) {
                let id = self.ask(kind::READ, &piece(next, PIECE))?;
                waits.push_back((next, PIECE, id));
                next += PIECE as u64;
            }
        }
        self.forget();
        let id = self.ask(kind::FSTAT, &one(handle))?;
        let after = self.attr(id, stop)?;
        let steady = after == attr && (attr.size == bytes.len() as u64 || attr.size == 0);
        Ok(Text {
            attr,
            bytes,
            steady,
        })
    }

    /// Reads these files, the small ones asked for together, and gives each
    /// to `each` with its place in the list, as they come. What is not a file
    /// is not opened. The error is that of the connection.
    pub fn read_all(
        &mut self,
        paths: &[Vec<u8>],
        most: usize,
        stop: &AtomicBool,
        mut each: impl FnMut(usize, Result<Text, Fault>),
    ) -> Result<(), Fault> {
        for (turn, some) in paths.chunks(AT_ONCE).enumerate() {
            let first = turn * AT_ONCE;
            let mut open = Vec::with_capacity(some.len());
            let read = self.read_small(some, most, &mut open, stop, &mut |at, text| {
                each(first + at, text);
            });
            for (_, handle) in open {
                self.let_go(&handle);
            }
            if read.is_err() {
                self.forget();
            }
            // One at a time: each of them fills what can wait by itself.
            for at in read? {
                match self.read(&some[at], most, stop) {
                    Err(fault) if fault.stops() => return Err(fault),
                    text => each(first + at, text),
                }
            }
        }
        Ok(())
    }

    /// Reads those that hold in one piece, and gives the places of the
    /// others.
    fn read_small(
        &mut self,
        paths: &[Vec<u8>],
        most: usize,
        open: &mut Vec<(usize, Vec<u8>)>,
        stop: &AtomicBool,
        each: &mut dyn FnMut(usize, Result<Text, Fault>),
    ) -> Result<Vec<usize>, Fault> {
        let mut large = Vec::new();
        let mut looks = Vec::with_capacity(paths.len());
        for path in paths {
            looks.push(self.ask(kind::LSTAT, &one(path))?);
        }
        let mut opens = Vec::new();
        for (at, id) in looks.into_iter().enumerate() {
            match self.attr(id, stop) {
                Ok(attr) if attr.kind != Kind::File => each(at, Err(Fault::NotFile)),
                Ok(attr) if attr.size > most as u64 => each(at, Err(Fault::TooMuch)),
                Ok(attr) if attr.size > PIECE as u64 => large.push(at),
                Ok(_) => {
                    let mut body = one(&paths[at]);
                    body.extend(1_u32.to_be_bytes());
                    body.extend(0_u32.to_be_bytes());
                    opens.push((at, self.ask(kind::OPEN, &body)?));
                }
                Err(fault) if fault.stops() => return Err(fault),
                Err(fault) => each(at, Err(fault)),
            }
        }
        for (at, id) in opens {
            match self.handle(id, stop) {
                Ok(handle) => open.push((at, handle)),
                Err(fault) if fault.stops() => return Err(fault),
                Err(fault) => each(at, Err(fault)),
            }
        }
        let mut asked = Vec::with_capacity(open.len());
        for (at, handle) in open.iter() {
            let about = one(handle);
            let mut piece = about.clone();
            piece.extend(0_u64.to_be_bytes());
            piece.extend(u32::try_from(PIECE).unwrap_or(u32::MAX).to_be_bytes());
            // Looked at before and after: a server takes what is asked of one
            // file in its order.
            let before = self.ask(kind::FSTAT, &about)?;
            let read = self.ask(kind::READ, &piece)?;
            asked.push((*at, before, read, self.ask(kind::FSTAT, &about)?));
        }
        for (at, before, read, after) in asked {
            match self.small(before, read, after, stop) {
                Ok(Some(text)) if text.bytes.len() <= most => each(at, Ok(text)),
                Ok(_) => large.push(at),
                Err(fault) if fault.stops() => return Err(fault),
                Err(fault) => each(at, Err(fault)),
            }
        }
        Ok(large)
    }

    /// A file that came in one piece; none when there is more, or when it
    /// moved meanwhile.
    fn small(
        &mut self,
        before: u32,
        read: u32,
        after: u32,
        stop: &AtomicBool,
    ) -> Result<Option<Text>, Fault> {
        // Each answer is taken, whatever the others say.
        let before = self.attr(before, stop);
        let (kind, came) = self.wait(read, stop)?;
        let after = self.attr(after, stop);
        let bytes = match kind {
            kind::DATA => self.parse(&came, |a| a.bytes().map(<[u8]>::to_vec))?,
            kind::STATUS if Answer(&came).number() == Ok(END) => Vec::new(),
            kind::STATUS => {
                let fault = self.parse(&came, Answer::status)?;
                return Err(fault.unwrap_or(Fault::Failed(String::new())));
            }
            _ => return Err(self.end(Fault::Lied("another answer"))),
        };
        let (attr, after) = (before?, after?);
        if attr.kind != Kind::File {
            return Err(Fault::NotFile);
        }
        let whole = after == attr && attr.size == bytes.len() as u64;
        // Some files say they are empty and are not: the slow way sees it.
        Ok(whole.then_some(Text {
            attr,
            bytes,
            steady: true,
        }))
    }

    /// Writes a new file, on the disk before the yes when the server knows
    /// how: nothing must have this name. What was written stays there when
    /// it could not be ended.
    pub fn create(
        &mut self,
        path: &[u8],
        bytes: &[u8],
        mode: u32,
        stop: &AtomicBool,
    ) -> Result<(), Fault> {
        let mut body = one(path);
        // To write, made here, and only if nothing is there.
        body.extend((0x02_u32 | 0x08 | 0x20).to_be_bytes());
        body.extend(4_u32.to_be_bytes());
        // For this account alone until all of it is there.
        body.extend(0o600_u32.to_be_bytes());
        let id = self.ask(kind::OPEN, &body)?;
        let handle = self.handle(id, stop)?;
        let written = self.write_open(&handle, bytes, mode, stop);
        if written.is_err() {
            self.let_go(&handle);
            return written;
        }
        let id = self.ask(kind::CLOSE, &one(&handle))?;
        self.done(id, stop)
    }

    fn write_open(
        &mut self,
        handle: &[u8],
        bytes: &[u8],
        mode: u32,
        stop: &AtomicBool,
    ) -> Result<(), Fault> {
        let mut waits = VecDeque::new();
        let mut at = 0_u64;
        let fail = |wire: &mut Wire, fault| {
            wire.forget();
            Err(fault)
        };
        for piece in bytes.chunks(PIECE) {
            if waits.len() == AT_ONCE
                && let Some(id) = waits.pop_front()
                && let Err(fault) = self.done(id, stop)
            {
                return fail(self, fault);
            }
            let mut body = one(handle);
            body.extend(at.to_be_bytes());
            text(&mut body, piece);
            waits.push_back(self.ask(kind::WRITE, &body)?);
            at += piece.len() as u64;
        }
        for id in waits {
            if let Err(fault) = self.done(id, stop) {
                return fail(self, fault);
            }
        }
        if mode & 0o7777 != 0o600 {
            let mut body = one(handle);
            body.extend(4_u32.to_be_bytes());
            body.extend((mode & 0o7777).to_be_bytes());
            let id = self.ask(kind::FSETSTAT, &body)?;
            self.done(id, stop)?;
        }
        if self.syncs {
            let mut body = one(FSYNC.as_bytes());
            text(&mut body, handle);
            let id = self.ask(kind::EXTENDED, &body)?;
            self.done(id, stop)?;
        }
        Ok(())
    }

    /// Whether the account may write in a file that is there. It is not
    /// changed.
    pub fn may_write(&mut self, path: &[u8], stop: &AtomicBool) -> Result<(), Fault> {
        let handle = self.open_to_write(path, 0, stop)?;
        self.let_go(&handle);
        Ok(())
    }

    /// Writes in a file that is there, from its start: a cut leaves a part of
    /// it.
    pub fn write_over(
        &mut self,
        path: &[u8],
        bytes: &[u8],
        stop: &AtomicBool,
    ) -> Result<(), Fault> {
        // Emptied as it is opened.
        let handle = self.open_to_write(path, 0x10, stop)?;
        // 0o600 stands for: leave its permissions.
        let written = self.write_open(&handle, bytes, 0o600, stop);
        if written.is_err() {
            self.let_go(&handle);
            return written;
        }
        let id = self.ask(kind::CLOSE, &one(&handle))?;
        self.done(id, stop)
    }

    fn open_to_write(
        &mut self,
        path: &[u8],
        more: u32,
        stop: &AtomicBool,
    ) -> Result<Vec<u8>, Fault> {
        let mut body = one(path);
        body.extend((0x02_u32 | more).to_be_bytes());
        body.extend(0_u32.to_be_bytes());
        let id = self.ask(kind::OPEN, &body)?;
        self.handle(id, stop)
    }

    /// Puts a file at the place of another, in one go; [`Fault::Unknown`]
    /// when the server does not know how.
    pub fn replace(&mut self, from: &[u8], to: &[u8], stop: &AtomicBool) -> Result<(), Fault> {
        if !self.replaces {
            return Err(Fault::Unknown);
        }
        let mut body = one(REPLACE.as_bytes());
        text(&mut body, from);
        text(&mut body, to);
        let id = self.ask(kind::EXTENDED, &body)?;
        self.done(id, stop)
    }

    /// Moves a file, or a folder, where nothing is.
    pub fn rename(&mut self, from: &[u8], to: &[u8], stop: &AtomicBool) -> Result<(), Fault> {
        let mut body = one(from);
        text(&mut body, to);
        let id = self.ask(kind::RENAME, &body)?;
        self.done(id, stop)
    }

    /// Removes a file, or a link and not what it leads to.
    pub fn remove(&mut self, path: &[u8], stop: &AtomicBool) -> Result<(), Fault> {
        let id = self.ask(kind::REMOVE, &one(path))?;
        self.done(id, stop)
    }

    /// Removes a folder that is empty.
    pub fn remove_folder(&mut self, path: &[u8], stop: &AtomicBool) -> Result<(), Fault> {
        let id = self.ask(kind::RMDIR, &one(path))?;
        self.done(id, stop)
    }

    /// Makes a folder.
    pub fn make_folder(&mut self, path: &[u8], stop: &AtomicBool) -> Result<(), Fault> {
        let mut body = one(path);
        body.extend(0_u32.to_be_bytes());
        let id = self.ask(kind::MKDIR, &body)?;
        self.done(id, stop)
    }
}

#[cfg(test)]
pub(crate) mod tests;
