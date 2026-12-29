use super::*;
use std::collections::BTreeMap;
use std::io::{PipeReader, PipeWriter, pipe};

/// What a server that is not one answers to a request: whole packets.
type Say = Box<dyn FnMut(u32, u8, &[u8]) -> Vec<Vec<u8>> + Send>;

fn go() -> AtomicBool {
    AtomicBool::new(false)
}

/// A packet: its length, its kind, its bytes.
fn packed(kind: u8, bytes: &[u8]) -> Vec<u8> {
    let mut out = u32::try_from(bytes.len() + 1)
        .unwrap()
        .to_be_bytes()
        .to_vec();
    out.push(kind);
    out.extend(bytes);
    out
}

/// An answer to this request.
fn reply(id: u32, kind: u8, bytes: &[u8]) -> Vec<u8> {
    let mut all = id.to_be_bytes().to_vec();
    all.extend(bytes);
    packed(kind, &all)
}

fn status(id: u32, code: u32) -> Vec<u8> {
    let mut bytes = code.to_be_bytes().to_vec();
    text(&mut bytes, b"words");
    text(&mut bytes, b"");
    reply(id, kind::STATUS, &bytes)
}

/// What a file is, as it is sent.
fn attr(mode: u32, size: u64) -> Vec<u8> {
    let mut bytes = (1_u32 | 4 | 8).to_be_bytes().to_vec();
    bytes.extend(size.to_be_bytes());
    bytes.extend(mode.to_be_bytes());
    bytes.extend(1_u32.to_be_bytes());
    bytes.extend(1_700_000_000_u32.to_be_bytes());
    bytes
}

fn names(id: u32, names: &[(&str, u32)]) -> Vec<u8> {
    let mut bytes = u32::try_from(names.len()).unwrap().to_be_bytes().to_vec();
    for (name, mode) in names {
        text(&mut bytes, name.as_bytes());
        text(&mut bytes, b"-rw-r--r-- 1 nora");
        bytes.extend(attr(*mode, 3));
    }
    reply(id, kind::NAME, &bytes)
}

fn serve(mut from: PipeReader, mut to: PipeWriter, hello: Vec<u8>, mut say: Say) {
    if packet(&mut from).is_err() || to.write_all(&hello).is_err() {
        return;
    }
    while let Ok((kind, bytes)) = packet(&mut from) {
        let id = Answer(&bytes).number().unwrap();
        for answer in say(id, kind, &bytes[4..]) {
            // An answer of nothing: the connection ends here.
            if answer.is_empty() || to.write_all(&answer).is_err() {
                return;
            }
        }
    }
}

fn hello() -> Vec<u8> {
    let mut bytes = 3_u32.to_be_bytes().to_vec();
    for name in [FSYNC, REPLACE] {
        text(&mut bytes, name.as_bytes());
        text(&mut bytes, b"1");
    }
    packed(kind::VERSION, &bytes)
}

fn greeted(hello: Vec<u8>, say: Say) -> Result<Wire, Fault> {
    let (from, write) = pipe().unwrap();
    let (read, to) = pipe().unwrap();
    std::thread::spawn(move || serve(from, to, hello, say));
    Wire::open(read, write, &go())
}

fn wire(say: impl FnMut(u32, u8, &[u8]) -> Vec<Vec<u8>> + Send + 'static) -> Wire {
    greeted(hello(), Box::new(say)).unwrap()
}

/// A server of one file, that gives `piece` bytes at a time at most.
fn file(holds: Vec<u8>, says: u64, piece: usize) -> Wire {
    wire(move |id, kind, body| {
        let mut body = Answer(body);
        vec![match kind {
            kind::OPEN => reply(id, kind::HANDLE, &one(b"h")),
            kind::FSTAT => reply(id, kind::ATTRS, &attr(0o100_644, says)),
            kind::READ => {
                body.bytes().unwrap();
                let at = usize::try_from(body.long().unwrap()).unwrap();
                let length = body.number().unwrap() as usize;
                match holds.get(at..).filter(|rest| !rest.is_empty()) {
                    Some(rest) => {
                        let some = &rest[..rest.len().min(length).min(piece)];
                        reply(id, kind::DATA, &one(some))
                    }
                    None => status(id, END),
                }
            }
            _ => status(id, 0),
        }]
    })
}

fn many(length: usize) -> Vec<u8> {
    (0..length)
        .map(|n| u8::try_from(n % 251).unwrap())
        .collect()
}

#[test]
fn a_file_comes_whole_however_it_is_cut() {
    for length in [0, 1, PIECE - 1, PIECE, PIECE + 1, 3_000_000] {
        for piece in [PIECE, 9_999] {
            let holds = many(length);
            let read = file(holds.clone(), length as u64, piece)
                .read(b"/a", 4_000_000, &go())
                .unwrap();
            assert!(read.bytes == holds, "{length} by {piece}");
            assert!(read.steady);
            assert_eq!((read.attr.kind, read.attr.mode), (Kind::File, 0o644));
        }
    }
}

#[test]
fn a_file_that_grew_is_read_and_is_not_steady() {
    let holds = many(100_000);
    let read = file(holds.clone(), 40_000, PIECE)
        .read(b"/a", 4_000_000, &go())
        .unwrap();
    assert!(read.bytes == holds && !read.steady);
}

#[test]
fn a_file_too_large_is_left_whatever_size_it_says() {
    for says in [2_000_000, 10] {
        let mut wire = file(many(2_000_000), says, PIECE);
        assert_eq!(wire.read(b"/a", 1_000_000, &go()), Err(Fault::TooMuch));
        // It still answers, and what came too late is not taken for it.
        assert_eq!(wire.remove(b"/a", &go()), Ok(()));
    }
}

#[test]
fn folders_are_listed_together() {
    let mut turns = HashMap::new();
    let mut wire = wire(move |id, kind, body| {
        let of = Answer(body).bytes().unwrap().to_vec();
        vec![match (kind, of.as_slice()) {
            (kind::OPENDIR, b"/no") => status(id, 3),
            (kind::OPENDIR, _) => reply(id, kind::HANDLE, &one(&of)),
            (kind::READDIR, _) => {
                let turn = turns.entry(of.clone()).or_insert(0);
                *turn += 1;
                match (of.as_slice(), *turn) {
                    (_, 1) => names(id, &[(".", 0o040_755), ("..", 0o040_755), ("a", 0o100_644)]),
                    (b"/2", 2) => names(id, &[("b", 0o040_755), ("c", 0o120_777)]),
                    _ => status(id, END),
                }
            }
            _ => status(id, 0),
        }]
    });
    let folders = [b"/1".to_vec(), b"/no".to_vec(), b"/2".to_vec()];
    let found = wire.list(&folders, 10, &go()).unwrap();
    let seen = |at: usize| -> Vec<(String, Kind)> {
        let all = found[at].as_ref().unwrap().iter();
        all.map(|e| (String::from_utf8(e.name.clone()).unwrap(), e.attr.kind))
            .collect()
    };
    assert_eq!(seen(0), [("a".into(), Kind::File)]);
    assert_eq!(found[1], Err(Fault::Denied));
    assert_eq!(
        seen(2),
        [
            ("a".into(), Kind::File),
            ("b".into(), Kind::Folder),
            ("c".into(), Kind::Link)
        ]
    );
}

#[test]
fn a_server_that_lies_or_never_ends_is_left() {
    let lied = |fault: &Fault| matches!(fault, Fault::Lied(_));
    // Another protocol, a size it cannot have, nothing at all.
    let mut old = 2_u32.to_be_bytes().to_vec();
    text(&mut old, b"x");
    for (hello, why) in [
        (packed(kind::VERSION, &old), "version"),
        (b"Welcome to the workshop\r\n".to_vec(), "words"),
        (packed(kind::STATUS, &[0; 8]), "kind"),
        (u32::MAX.to_be_bytes().to_vec(), "size"),
        (0_u32.to_be_bytes().to_vec(), "empty"),
    ] {
        let fault = greeted(hello, Box::new(|_, _, _| vec![])).err().unwrap();
        assert!(lied(&fault), "{why}: {fault:?}");
    }

    let folder = |answer: fn(u32) -> Vec<u8>| {
        let mut wire = wire(move |id, kind, _| {
            vec![match kind {
                kind::OPENDIR => reply(id, kind::HANDLE, &one(b"h")),
                kind::READDIR => answer(id),
                _ => status(id, 0),
            }]
        });
        let fault = wire.list(&[b"/".to_vec()], 1_000, &go()).unwrap_err();
        (fault, wire)
    };
    for (answer, why) in [
        (
            (|id| names(id, &[("../up", 0o100_644)])) as fn(u32) -> Vec<u8>,
            "a path",
        ),
        (|id| names(id, &[("a\0b", 0o100_644)]), "a zero"),
        (|id| names(id, &[("", 0o100_644)]), "no name"),
        (|id| names(id, &[]), "an empty list"),
        (
            |id| reply(id, kind::NAME, &u32::MAX.to_be_bytes()),
            "a false count",
        ),
        (|id| status(id, 0), "a yes"),
        (|id| reply(id, kind::DATA, &one(b"x")), "another answer"),
        (|id| status(id + 1, END), "another number"),
        (|id| packed(kind::NAME, &id.to_be_bytes()[..2]), "no number"),
    ] {
        let (fault, mut wire) = folder(answer);
        assert!(lied(&fault), "{why}: {fault:?}");
        // Nothing more is asked of it.
        assert!(
            wire.look(b"/", true, &go()).is_err_and(|f| f.is_over()),
            "{why}"
        );
    }
    // A folder without an end: it stops at the most, and goes on.
    let (fault, wire) = folder(|id| names(id, &[("a", 0o100_644); 90]));
    assert_eq!(fault, Fault::TooMuch);
    assert_eq!(wire.over(), None);

    // Data it was not asked for, and more than asked.
    let mut fat = wire_of_reads(|id, _| reply(id, kind::DATA, &one(&[0; PIECE + 1])));
    assert!(lied(&fat.read(b"/a", 1 << 20, &go()).unwrap_err()));
    let mut thin = wire_of_reads(|id, _| reply(id, kind::DATA, &one(b"")));
    assert!(lied(&thin.read(b"/a", 1 << 20, &go()).unwrap_err()));
}

fn wire_of_reads(answer: fn(u32, &[u8]) -> Vec<u8>) -> Wire {
    wire(move |id, kind, body| {
        vec![match kind {
            kind::OPEN => reply(id, kind::HANDLE, &one(b"h")),
            kind::FSTAT => reply(id, kind::ATTRS, &attr(0o100_644, 0)),
            kind::READ => answer(id, body),
            _ => status(id, 0),
        }]
    })
}

#[test]
fn a_server_that_says_nothing_is_left_in_time() {
    let mut wire = wire(|_, _, _| vec![]).patient(Duration::from_millis(120));
    assert_eq!(
        wire.look(b"/", true, &go()),
        Err(Fault::Lied("no answer in time"))
    );
}

#[test]
fn a_wait_stops_when_told_and_the_next_answer_is_the_right_one() {
    let mut first = true;
    let mut late = None;
    let mut wire = wire(move |id, _, _| {
        if std::mem::take(&mut first) {
            late = Some(id);
            return vec![];
        }
        // The answer nobody waits for any more comes just before.
        let old = late
            .take()
            .map(|id| reply(id, kind::ATTRS, &attr(0o040_755, 1)));
        let new = reply(id, kind::ATTRS, &attr(0o100_600, 7));
        old.into_iter().chain([new]).collect()
    });
    assert_eq!(
        wire.look(b"/", true, &AtomicBool::new(true)),
        Err(Fault::Stopped)
    );
    let seen = wire.look(b"/", true, &go()).unwrap();
    assert_eq!((seen.kind, seen.size), (Kind::File, 7));
}

#[test]
fn a_connection_that_ends_says_so() {
    let (from, write) = pipe().unwrap();
    let (read, mut to) = pipe().unwrap();
    std::thread::spawn(move || {
        let mut from = from;
        packet(&mut from).unwrap();
        to.write_all(&hello()).unwrap();
        packet(&mut from).unwrap();
        // Half an answer, and nothing more.
        to.write_all(&names(1, &[("a", 0)])[..9]).unwrap();
    });
    let mut wire = Wire::open(read, write, &go()).unwrap();
    assert_eq!(wire.look(b"/", true, &go()), Err(Fault::Lost));
    assert_eq!(wire.over(), Some(&Fault::Lost));
}

#[test]
fn a_person_who_looks_for_their_phrase_is_waited_for() {
    let patience = Duration::from_millis(700);
    let greet = |held: bool| {
        let (from, write) = pipe().unwrap();
        let (read, mut to) = pipe().unwrap();
        let held = Arc::new(AtomicBool::new(held));
        let answered = Arc::clone(&held);
        std::thread::spawn(move || {
            let mut from = from;
            packet(&mut from).unwrap();
            // Three times too long, for who is not asked anything.
            std::thread::sleep(patience * 3);
            answered.store(false, Ordering::Relaxed);
            let _ = to.write_all(&hello());
            let _ = packet(&mut from);
        });
        Wire::greet(read, write, patience, Some(&held), &go()).map(drop)
    };
    assert_eq!(greet(true), Ok(()));
    assert!(matches!(greet(false), Err(Fault::Lied(_))));
}

#[test]
fn what_is_written_is_what_was_given_and_it_is_private_until_the_end() {
    let (told, seen) = channel();
    let mut wire = wire(move |id, kind, body| {
        told.send((kind, body.to_vec())).unwrap();
        vec![match kind {
            kind::OPEN => reply(id, kind::HANDLE, &one(b"h")),
            _ => status(id, 0),
        }]
    });
    let holds = many(PIECE * 70 + 5);
    wire.create(b"/a", &holds, 0o755, &go()).unwrap();
    wire.replace(b"/a", b"/b", &go()).unwrap();
    drop(wire);
    let mut kinds = Vec::new();
    let mut wrote = vec![0; holds.len()];
    for (kind, body) in seen {
        let mut body = Answer(&body);
        match kind {
            kind::OPEN => {
                assert_eq!(body.bytes().unwrap(), b"/a");
                // Made here, and never over a file that is there.
                assert_eq!(body.number().unwrap(), 0x02 | 0x08 | 0x20);
                assert_eq!((body.number(), body.number()), (Ok(4), Ok(0o600)));
            }
            kind::WRITE => {
                body.bytes().unwrap();
                let at = usize::try_from(body.long().unwrap()).unwrap();
                let piece = body.bytes().unwrap();
                wrote[at..at + piece.len()].copy_from_slice(piece);
            }
            kind::FSETSTAT => {
                body.bytes().unwrap();
                assert_eq!((body.number(), body.number()), (Ok(4), Ok(0o755)));
            }
            _ => {}
        }
        if kinds.last() != Some(&kind) {
            kinds.push(kind);
        }
    }
    assert!(wrote == holds);
    let order = [
        kind::OPEN,
        kind::WRITE,
        kind::FSETSTAT,
        kind::EXTENDED,
        kind::CLOSE,
        kind::EXTENDED,
    ];
    assert_eq!(kinds, order);
}

#[test]
fn a_write_that_fails_is_told_and_the_rest_is_not_mixed_up() {
    let mut writes = 0;
    let mut wire = wire(move |id, kind, _| {
        vec![match kind {
            kind::OPEN => reply(id, kind::HANDLE, &one(b"h")),
            kind::WRITE => {
                writes += 1;
                status(id, if writes == 3 { 4 } else { 0 })
            }
            kind::STAT => status(id, 2),
            _ => status(id, 0),
        }]
    });
    let failed = wire.create(b"/a", &many(PIECE * 90), 0o600, &go());
    assert_eq!(failed, Err(Fault::Failed("words".into())));
    assert_eq!(wire.look(b"/a", true, &go()), Err(Fault::Missing));
}

/// A whole folder there, that a test can change meanwhile.
#[derive(Default)]
pub(crate) struct Tree {
    /// Each path: its mode, its time and what it holds. A folder holds
    /// nothing, a link the path it leads to.
    pub(crate) paths: BTreeMap<String, (u32, u32, Vec<u8>)>,
    /// More names for a folder, given as they are.
    pub(crate) more: BTreeMap<String, Vec<(Vec<u8>, u32)>>,
    /// The folders that were asked for.
    pub(crate) listed: Vec<String>,
    /// The files and folders open now.
    pub(crate) open: usize,
    /// A file that is written again each time it is read.
    pub(crate) busy: Option<String>,
    /// A file somebody else writes while another one is being sent.
    pub(crate) meanwhile: Option<(String, String)>,
    /// A folder where the account may make nothing.
    pub(crate) closed: Option<String>,
    /// How many requests are answered before the connection ends, and whether
    /// the next one is still done.
    pub(crate) cut: Option<(usize, bool)>,
    /// The requests that change something, by their kind.
    pub(crate) done: Vec<u8>,
    clock: u32,
}

impl Tree {
    pub(crate) fn file(&mut self, path: &str, text: &str) {
        let time = self.paths.get(path).map_or(1000, |(_, time, _)| time + 1);
        self.folders(path);
        let bytes = text.as_bytes().to_vec();
        self.paths.insert(path.to_owned(), (0o100_644, time, bytes));
    }

    pub(crate) fn other(&mut self, path: &str, mode: u32, holds: &str) {
        self.folders(path);
        self.paths
            .insert(path.to_owned(), (mode, 1000, holds.as_bytes().to_vec()));
    }

    /// What a file holds.
    pub(crate) fn text(&self, path: &str) -> Option<String> {
        let (_, _, holds) = self.paths.get(path)?;
        Some(String::from_utf8_lossy(holds).into_owned())
    }

    /// The files on their way, wherever they are.
    pub(crate) fn pieces(&self) -> usize {
        let paths = self.paths.keys();
        paths.filter(|p| p.contains("/.vyron-send-")).count()
    }

    fn folders(&mut self, path: &str) {
        for (at, _) in path.match_indices('/').skip(1) {
            let folder = (0o040_755, 1000, Vec::new());
            self.paths.entry(path[..at].to_owned()).or_insert(folder);
        }
    }

    /// A path whose links are followed, the last one only when asked.
    fn resolve(&self, path: &str, last: bool) -> String {
        let mut real = String::new();
        let mut names = path.split('/').skip(1).peekable();
        while let Some(name) = names.next() {
            real = format!("{real}/{name}");
            if let Some((mode, _, to)) = self.paths.get(&real)
                && mode >> 12 == 0o12
                && (last || names.peek().is_some())
            {
                real = String::from_utf8_lossy(to).into_owned();
            }
        }
        real
    }

    fn attr(&self, path: &str) -> Option<Vec<u8>> {
        let (mode, time, holds) = self.paths.get(path)?;
        let mut bytes = 13_u32.to_be_bytes().to_vec();
        bytes.extend((holds.len() as u64).to_be_bytes());
        for number in [*mode, *time, *time] {
            bytes.extend(number.to_be_bytes());
        }
        Some(bytes)
    }

    fn children(&self, folder: &str) -> Vec<(Vec<u8>, Vec<u8>)> {
        let inside = format!("{folder}/");
        let mut found: Vec<_> = (self.paths.keys())
            .filter_map(|path| Some((path, path.strip_prefix(&inside)?)))
            .filter(|(_, name)| !name.contains('/'))
            .map(|(path, name)| (name.as_bytes().to_vec(), self.attr(path).unwrap()))
            .collect();
        for (name, mode) in self.more.get(folder).into_iter().flatten() {
            found.push((name.clone(), attr(*mode, 3)));
        }
        found
    }

    /// Whether something can be made at this path: the status.
    fn may_make(&self, path: &str) -> u32 {
        let folder = &path[..path.rfind('/').unwrap()];
        match self.paths.contains_key(folder) {
            false => 2,
            true if self.closed.as_deref() == Some(folder) => 3,
            true => 0,
        }
    }

    /// Opens a file: the status.
    fn open(&mut self, path: &str, flags: u32, mode: u32) -> u32 {
        const WRITES: u32 = 0x02;
        const MAKES: u32 = 0x08;
        const EMPTIES: u32 = 0x10;
        const NEW: u32 = 0x20;
        if !self.paths.contains_key(path) && flags & MAKES != 0 {
            let status = self.may_make(path);
            if status == 0 {
                let new = (0o100_000 | mode, 0, Vec::new());
                self.paths.insert(path.to_owned(), new);
            }
            return status;
        }
        match self.paths.get_mut(path) {
            None => 2,
            Some(_) if flags & NEW != 0 => 4,
            Some((mode, ..)) if flags & WRITES != 0 && *mode & 0o200 == 0 => 3,
            Some((_, _, holds)) => {
                if flags & EMPTIES != 0 {
                    holds.clear();
                }
                0
            }
        }
    }

    fn moved(&mut self, from: &str, to: &str) -> u32 {
        match self.paths.remove(from) {
            Some(file) => {
                self.paths.insert(to.to_owned(), file);
                0
            }
            None => 2,
        }
    }

    /// Does what changes something: the status.
    fn change(&mut self, kind: u8, path: String, body: &mut Answer) -> u32 {
        self.done.push(kind);
        let next = |body: &mut Answer| String::from_utf8_lossy(body.bytes().unwrap()).into_owned();
        match kind {
            kind::WRITE => {
                if let Some((path, text)) = self.meanwhile.take() {
                    self.file(&path, &text);
                }
                let at = body.long().unwrap();
                let some = body.bytes().unwrap();
                self.clock += 1;
                let (_, time, holds) = self.paths.get_mut(&path).unwrap();
                assert_eq!(holds.len() as u64, at);
                holds.extend(some);
                *time = 2000 + self.clock;
                0
            }
            kind::FSETSTAT => {
                assert_eq!(body.number(), Ok(4));
                let mode = 0o100_000 | body.number().unwrap();
                self.paths.get_mut(&path).unwrap().0 = mode;
                0
            }
            kind::EXTENDED if path == FSYNC => 0,
            kind::EXTENDED if path == REPLACE => {
                let (from, to) = (next(body), next(body));
                self.moved(&from, &to)
            }
            kind::RENAME => {
                let to = next(body);
                match self.paths.contains_key(&to) {
                    true => 4,
                    false => self.moved(&path, &to),
                }
            }
            kind::REMOVE => self.paths.remove(&path).map_or(2, |_| 0),
            kind::MKDIR => {
                let status = self.may_make(&path);
                if status == 0 {
                    self.paths.insert(path, (0o040_755, 1000, Vec::new()));
                }
                status
            }
            _ => 8,
        }
    }

    fn say(&mut self, id: u32, kind: u8, body: &[u8], read: &mut HashSet<String>) -> Vec<u8> {
        let mut body = Answer(body);
        let asked = String::from_utf8_lossy(body.bytes().unwrap()).into_owned();
        let itself = matches!(kind, kind::LSTAT | kind::RENAME | kind::REMOVE);
        let path = match asked.starts_with('/') {
            true => self.resolve(&asked, !itself),
            false => asked,
        };
        let about = |tree: &Tree| match tree.attr(&path) {
            Some(attr) => reply(id, kind::ATTRS, &attr),
            None => status(id, 2),
        };
        match kind {
            kind::LSTAT | kind::STAT => about(self),
            kind::FSTAT => {
                let answer = about(self);
                if self.busy.as_deref() == Some(&*path) {
                    self.file(&path, &format!("again {id}"));
                }
                answer
            }
            kind::REALPATH => {
                let mut bytes = 1_u32.to_be_bytes().to_vec();
                text(&mut bytes, path.as_bytes());
                text(&mut bytes, b"");
                bytes.extend(0_u32.to_be_bytes());
                reply(id, kind::NAME, &bytes)
            }
            kind::OPEN => {
                let flags = body.number().unwrap();
                let mode = match body.number().unwrap() & 4 {
                    0 => 0o644,
                    _ => body.number().unwrap(),
                };
                match self.open(&path, flags, mode) {
                    0 => {
                        self.open += 1;
                        reply(id, kind::HANDLE, &one(path.as_bytes()))
                    }
                    code => status(id, code),
                }
            }
            kind::OPENDIR if self.paths.contains_key(&path) => {
                self.open += 1;
                self.listed.push(path.clone());
                read.remove(&path);
                reply(id, kind::HANDLE, &one(path.as_bytes()))
            }
            kind::OPENDIR => status(id, 2),
            kind::READDIR if read.insert(path.clone()) => {
                let children = self.children(&path);
                if children.is_empty() {
                    return status(id, END);
                }
                let mut bytes = u32::try_from(children.len())
                    .unwrap()
                    .to_be_bytes()
                    .to_vec();
                for (name, attr) in children {
                    text(&mut bytes, &name);
                    text(&mut bytes, b"");
                    bytes.extend(attr);
                }
                reply(id, kind::NAME, &bytes)
            }
            kind::READDIR => status(id, END),
            kind::READ => {
                let at = usize::try_from(body.long().unwrap()).unwrap();
                let length = body.number().unwrap() as usize;
                let holds = self.paths.get(&path).map(|(_, _, holds)| holds.clone());
                match holds.unwrap_or_default().get(at..) {
                    Some(rest) if !rest.is_empty() => {
                        reply(id, kind::DATA, &one(&rest[..rest.len().min(length)]))
                    }
                    _ => status(id, END),
                }
            }
            kind::CLOSE => {
                self.open -= 1;
                status(id, 0)
            }
            kind => status(id, self.change(kind, path, &mut body)),
        }
    }
}

pub(crate) fn wire_of(tree: &Arc<Mutex<Tree>>) -> Wire {
    let (tree, mut read) = (Arc::clone(tree), HashSet::new());
    wire(move |id, kind, body| {
        let mut tree = tree.lock().unwrap();
        let ends = match &mut tree.cut {
            Some((0, done)) => Some(*done),
            Some((left, _)) => {
                *left -= 1;
                None
            }
            None => None,
        };
        if ends == Some(false) {
            return vec![Vec::new()];
        }
        let answer = tree.say(id, kind, body, &mut read);
        vec![if ends.is_some() { Vec::new() } else { answer }]
    })
}

#[test]
fn many_files_are_read_together_and_none_stays_open() {
    let tree = Arc::new(Mutex::new(Tree::default()));
    let large = "x".repeat(3 * PIECE + 5);
    let mut paths = Vec::new();
    for n in 0..200 {
        let path = format!("/srv/f{n}");
        let text = match n {
            7 => large.clone(),
            8 => String::new(),
            n => format!("file {n}"),
        };
        tree.lock().unwrap().file(&path, &text);
        paths.push(path.into_bytes());
    }
    paths.insert(100, b"/srv/gone".to_vec());
    paths.insert(150, b"/srv".to_vec());
    let mut wire = wire_of(&tree);
    let mut came = BTreeMap::new();
    wire.read_all(&paths, 1 << 20, &go(), |at, text| {
        assert!(came.insert(at, text).is_none(), "{at} twice");
    })
    .unwrap();
    assert_eq!(came.len(), 202);
    for (at, text) in came {
        match at {
            100 => assert_eq!(text, Err(Fault::Missing)),
            // Not opened: what is not a file could hold the server.
            150 => assert_eq!(text, Err(Fault::NotFile)),
            _ => {
                let text = text.unwrap();
                let there = &tree.lock().unwrap().paths[&*String::from_utf8_lossy(&paths[at])];
                assert_eq!((&text.bytes, text.steady), (&there.2, true), "{at}");
            }
        }
    }
    // The largest says so before it is opened.
    let mut said = None;
    wire.read_all(&[b"/srv/f7".to_vec()], 1000, &go(), |_, text| {
        said = Some(text)
    })
    .unwrap();
    assert_eq!(said, Some(Err(Fault::TooMuch)));
    // One more answer: the server has read all that was let go.
    wire.look(b"/srv", false, &go()).unwrap();
    assert_eq!(tree.lock().unwrap().open, 0);
}

#[test]
fn a_file_opened_for_nobody_is_let_go() {
    let tree = Arc::new(Mutex::new(Tree::default()));
    tree.lock().unwrap().file("/srv/a", "a");
    let mut wire = wire_of(&tree);
    // Asked for, and told to stop before the answer.
    let mut body = one(b"/srv/a");
    body.extend([0; 8]);
    let id = wire.ask(kind::OPEN, &body).unwrap();
    let stop = AtomicBool::new(true);
    assert_eq!(wire.handle(id, &stop), Err(Fault::Stopped));
    // The answer comes with the next one, and the file is let go.
    wire.look(b"/srv/a", false, &go()).unwrap();
    wire.look(b"/srv/a", false, &go()).unwrap();
    assert_eq!(tree.lock().unwrap().open, 0);
}
