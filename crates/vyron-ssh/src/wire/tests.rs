use super::*;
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
            if to.write_all(&answer).is_err() {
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
