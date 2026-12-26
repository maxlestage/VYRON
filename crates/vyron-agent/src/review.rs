//! The changes the agent proposes, before the disk changes: cut into pieces
//! the person accepts or refuses one by one, then written, only the pieces
//! accepted.

use std::ops::Range;
use std::path::Path;
use vyron_filesystem::Door;
use vyron_filesystem::copies::{Copied, Doing, Keeper, NotKept, Stamp};
use vyron_filesystem::text::{decode, encode};

use crate::tools::{Change, Proposed, clear, is_there, kept_as_private, mode_of};

/// A piece of a change: lines of the file as it is, replaced by lines
/// proposed. A file made or deleted is one piece.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Piece {
    /// The lines of the file as it is, from 0.
    pub old: Range<usize>,
    /// The lines proposed, from 0.
    pub new: Range<usize>,
}

/// The lines of a text, each with its end.
pub fn lines(text: &str) -> Vec<&str> {
    text.split_inclusive('\n').collect()
}

/// The text of bytes, empty if they are none or not text.
fn text_of(bytes: Option<&[u8]>) -> String {
    bytes
        .map(|b| decode(b).map_or_else(|_| String::new(), |d| d.text))
        .unwrap_or_default()
}

/// The text of the file as it is, and as proposed: empty when there is none.
pub fn texts(change: &Change) -> (String, String) {
    let before = text_of(change.before.as_deref());
    let after = match &change.proposed {
        Some(Proposed::Bytes(b)) => text_of(Some(b)),
        Some(Proposed::Deleted) => String::new(),
        None => String::new(),
    };
    (before, after)
}

/// Whether the change is cut into pieces: a file kept, as text, not made
/// nor deleted, in the encoding it had.
fn by_pieces(change: &Change) -> bool {
    let (Some(before), Some(Proposed::Bytes(after))) = (&change.before, &change.proposed) else {
        return false;
    };
    matches!(
        (decode(before), decode(after)),
        (Ok(b), Ok(a)) if !b.lossy && !a.lossy && b.encoding == a.encoding
    )
}

/// Whether a change proposes the bytes the file has.
fn same_bytes(change: &Change) -> bool {
    matches!(
        (&change.before, &change.proposed),
        (Some(before), Some(Proposed::Bytes(after))) if before == after
    )
}

/// The pieces of a proposed change, in the order of the file.
pub fn pieces(change: &Change) -> Vec<Piece> {
    let (before, after) = texts(change);
    let (old, new) = (lines(&before), lines(&after));
    if !by_pieces(change) {
        return vec![Piece {
            old: 0..old.len(),
            new: 0..new.len(),
        }];
    }
    let pieces: Vec<Piece> = vyron_git::diff_lines(&old, &new)
        .into_iter()
        .map(|h| Piece {
            old: h.old,
            new: h.new,
        })
        .collect();
    if pieces.is_empty() && !same_bytes(change) {
        // Only the ends of the lines, or the encoding: the whole file.
        return vec![Piece {
            old: 0..old.len(),
            new: 0..new.len(),
        }];
    }
    pieces
}

/// The text with the pieces accepted taken in, and only them.
pub fn merge(before: &str, after: &str, pieces: &[Piece], accepted: &[bool]) -> String {
    let (old, new) = (lines(before), lines(after));
    let mut out = String::with_capacity(after.len().max(before.len()));
    let mut at = 0;
    for (i, p) in pieces.iter().enumerate() {
        if !accepted.get(i).copied().unwrap_or(false) {
            continue;
        }
        out.extend(old[at..p.old.start].iter().copied());
        out.extend(new[p.new.clone()].iter().copied());
        at = p.old.end;
    }
    out.extend(old[at..].iter().copied());
    out
}

/// What writing a proposed change did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Written {
    /// The pieces accepted are on the disk: the change, to keep or undo.
    Done(Change),
    /// No piece was accepted: the file is as it was.
    Nothing,
}

/// Why a proposed change was not written: the file is as it was.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unwritten {
    /// It is on the disk already.
    Already,
    /// The file is no longer as the agent read it.
    Moved,
    /// Half of the change was accepted, and the file is not text.
    NotText,
    /// The disk said no: its words.
    Disk(String),
    /// What it replaces could not be copied: the person may still want it.
    NotKept(NotKept),
}

impl std::fmt::Display for Unwritten {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(match self {
            Unwritten::Already => "it is already written",
            Unwritten::Moved => "it changed on the disk since the agent read it",
            Unwritten::NotText => "it is not text",
            Unwritten::Disk(why) => why,
            Unwritten::NotKept(why) => {
                return write!(f, "what it replaces has no copy: {why}");
            }
        })
    }
}

impl std::error::Error for Unwritten {}

impl From<std::io::Error> for Unwritten {
    fn from(e: std::io::Error) -> Unwritten {
        Unwritten::Disk(e.to_string())
    }
}

/// Why the file at `path` cannot be read, if it is there and cannot be: a
/// link that leads nowhere, among others.
fn unreadable(path: &Path) -> Option<std::io::Error> {
    match std::fs::metadata(path) {
        Ok(there) if there.is_file() => std::fs::File::open(path).err(),
        Ok(_) => None,
        Err(e) => std::fs::symlink_metadata(path).is_ok().then_some(e),
    }
}

/// Writes the pieces of a proposed change that were accepted, by the `door` of
/// the project. The file
/// must still be as the agent read it: if it changed since, nothing is
/// written.
///
/// What it replaces is copied first with `keeper`, on the disk. When it
/// cannot be, nothing is written, unless the person is `sure`.
pub fn write(
    door: &mut Door,
    root: &Path,
    change: &Change,
    accepted: &[bool],
    keeper: &Keeper,
    sure: bool,
) -> Result<Written, Unwritten> {
    let Some(proposed) = &change.proposed else {
        return Err(Unwritten::Already);
    };
    if !accepted.iter().any(|a| *a) {
        return Ok(Written::Nothing);
    }
    let path = root.join(&change.path);
    let folder = |p: &Path| std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir());
    // A folder is no file: a file can take its place, see `clear`.
    let as_read =
        |p: &Path| Ok::<_, std::io::Error>(is_there(p, change)? || folder(p) && change.made());
    if !as_read(&path)? {
        // One that is there and cannot be read is not one that changed.
        return Err(unreadable(&path).map_or(Unwritten::Moved, Unwritten::from));
    }
    let bytes = match proposed {
        Proposed::Deleted => None,
        Proposed::Bytes(_) if by_pieces(change) && !accepted.iter().all(|a| *a) => {
            let (before, text) = texts(change);
            // What was refused stays as it was, the ends of its lines too.
            let Some(kept) = change.before.as_deref().and_then(|b| decode(b).ok()) else {
                return Err(Unwritten::NotText);
            };
            let merged = merge(&before, &text, &pieces(change), accepted);
            Some(encode(&merged, kept.encoding, kept.line_ending))
        }
        Proposed::Bytes(after) => Some(after.clone()),
    };
    if bytes.is_some() {
        clear(&path)?;
        if folder(&path) {
            return Err(Unwritten::Disk("it is a folder".into()));
        }
    }
    // To be undone, a link deleted is a link. One the agent deleted before it
    // made a file there goes too: what it leads to is not written.
    let link = match bytes {
        None => std::fs::read_link(&path).ok(),
        Some(_) => change.link.clone(),
    };
    let doing = if bytes.is_none() || link.is_some() {
        Doing::Delete
    } else {
        Doing::Change
    };
    let private = kept_as_private(root, &change.path);
    let copied = match keeper.before(&path, &change.path, doing, private) {
        Ok(copied) => Some(copied),
        Err(_) if crate::rule::may_replace(sure) => None,
        Err(why) => return Err(Unwritten::NotKept(why)),
    };
    let mode = change.mode.or_else(|| mode_of(&path));
    // Copying a large file takes a while: it is still as it was read.
    let same = |copied: &Copied| Stamp::of(&path).ok().as_ref() == Some(&copied.stamp);
    let still = copied.as_ref().is_none_or(same) && as_read(&path).unwrap_or(false);
    let done = if still {
        match &bytes {
            Some(b) => match &link {
                Some(to) => door.replace_link(&path, to, b, None),
                None => door.write(&path, b, None),
            },
            None => door.remove(&path),
        }
        .map_err(Unwritten::from)
    } else {
        Err(Unwritten::Moved)
    };
    if let Err(why) = done {
        // Should the disk have refused to put things back as they were, the
        // copy is all that is left: it stays, to be found again.
        let intact = !still || as_read(&path).unwrap_or(false);
        if let Some(copied) = copied.filter(|_| intact) {
            keeper.give_up(copied);
        }
        return Err(why);
    }
    keeper.did(copied, &change.path, bytes.as_deref());
    Ok(Written::Done(Change {
        path: change.path.clone(),
        before: change.before.clone().filter(|_| link.is_none()),
        mode,
        link,
        lost: change.lost,
        proposed: None,
    }))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::NotReverted;
    use vyron_filesystem::By;

    /// Writes a proposal as the window does, by the door of its project.
    pub(crate) fn write(
        root: &Path,
        change: &Change,
        accepted: &[bool],
        keeper: &Keeper,
        sure: bool,
    ) -> Result<Written, Unwritten> {
        let mut door = Door::of_project(root, By::Agent, None);
        let done = super::write(&mut door, root, change, accepted, keeper, sure);
        let told = door.close();
        assert_eq!(told.is_empty(), !matches!(done, Ok(Written::Done(_))));
        done
    }

    /// Undoes a change as the window does, by the door of its project.
    pub(crate) fn revert(
        root: &Path,
        change: &Change,
        keeper: &Keeper,
        sure: bool,
    ) -> Result<(), NotReverted> {
        let mut door = Door::of_project(root, By::Person, None);
        let done = crate::revert(&mut door, root, change, keeper, sure);
        let told = door.close();
        assert!(told.files.len() <= usize::from(done.is_ok()), "{told:?}");
        done
    }

    /// A folder of its own for a test, empty.
    fn folder(name: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("vyron-agent-review-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Copies beside the folder of a test.
    fn keeper(dir: &Path) -> Keeper {
        let store = dir.with_extension("data").join("vyron-agent-copies");
        let _ = std::fs::remove_dir_all(&store);
        Keeper::new(store, dir, "")
    }

    fn proposal(before: Option<&str>, after: Option<&str>) -> Change {
        Change {
            path: "a.txt".into(),
            before: before.map(|b| b.as_bytes().to_vec()),
            proposed: Some(match after {
                Some(a) => Proposed::Bytes(a.as_bytes().to_vec()),
                None => Proposed::Deleted,
            }),
            ..Change::default()
        }
    }

    #[test]
    fn what_is_refused_keeps_its_writing() {
        let dir = folder("what_is_refused_keeps_its_writing");
        let before = "one\r\ntwo\r\nthree\r\nfour\r\nfive\r\nsix\r\n";
        std::fs::write(dir.join("a.txt"), before).unwrap();
        // The ends of all the lines changed with two of them.
        let change = proposal(Some(before), Some("ONE\ntwo\nthree\nfour\nfive\nSIX\n"));
        write(&dir, &change, &[true, false], &keeper(&dir), false).unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.join("a.txt")).unwrap(),
            "ONE\r\ntwo\r\nthree\r\nfour\r\nfive\r\nsix\r\n"
        );
        // The ends of the lines alone are a change to see, and to accept.
        std::fs::write(dir.join("a.txt"), "one\r\n").unwrap();
        let change = proposal(Some("one\r\n"), Some("one\n"));
        assert_eq!(
            pieces(&change),
            [Piece {
                old: 0..1,
                new: 0..1
            }]
        );
        write(&dir, &change, &[true], &keeper(&dir), false).unwrap();
        assert_eq!(std::fs::read(dir.join("a.txt")).unwrap(), b"one\n");
        // Another encoding is taken whole, or not: half of it would not be
        // text any more.
        let mut change = proposal(Some(""), None);
        change.before = Some(b"<p>caf\xe9</p>\none\ntwo\n<p>\xe9t\xe9</p>\n".to_vec());
        change.proposed = Some(Proposed::Bytes(
            "<b>café</b>\none\ntwo\n<b>été</b>\n".as_bytes().to_vec(),
        ));
        assert_eq!(pieces(&change).len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_the_pieces_accepted_are_written() {
        let dir = folder("only_the_pieces_accepted_are_written");
        let before = "one\ntwo\nthree\nfour\nfive\nsix\nseven\n";
        let after = "ONE\ntwo\nthree\nfour\nfive\nsix\nSEVEN\neight\n";
        std::fs::write(dir.as_path().join("a.txt"), before).unwrap();
        let change = proposal(Some(before), Some(after));
        let p = pieces(&change);
        assert_eq!(p.len(), 2, "{p:?}");
        assert_eq!((p[0].old.clone(), p[0].new.clone()), (0..1, 0..1));
        assert_eq!((p[1].old.clone(), p[1].new.clone()), (6..7, 6..8));
        // The first refused, the second accepted.
        let done = write(dir.as_path(), &change, &[false, true], &keeper(&dir), false).unwrap();
        let on_disk = std::fs::read_to_string(dir.as_path().join("a.txt")).unwrap();
        assert_eq!(on_disk, "one\ntwo\nthree\nfour\nfive\nsix\nSEVEN\neight\n");
        // Written, it is a change like the others: it can be undone.
        let Written::Done(written) = done else {
            panic!("nothing written");
        };
        assert_eq!(written.proposed, None);
        revert(dir.as_path(), &written, &keeper(&dir), false).unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.as_path().join("a.txt")).unwrap(),
            before
        );
    }

    #[test]
    fn the_line_ends_of_the_file_are_kept() {
        let dir = folder("the_line_ends_of_the_file_are_kept");
        let before = "a\r\nb\r\nc\r\nd\r\ne\r\nf\r\n";
        let after = "A\r\nb\r\nc\r\nd\r\ne\r\nF\r\n";
        std::fs::write(dir.as_path().join("a.txt"), before).unwrap();
        let change = proposal(Some(before), Some(after));
        assert_eq!(pieces(&change).len(), 2);
        write(dir.as_path(), &change, &[true, false], &keeper(&dir), false).unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.as_path().join("a.txt")).unwrap(),
            "A\r\nb\r\nc\r\nd\r\ne\r\nf\r\n"
        );
    }

    #[test]
    fn nothing_accepted_writes_nothing() {
        let dir = folder("nothing_accepted_writes_nothing");
        let change = proposal(None, Some("new\n"));
        assert_eq!(pieces(&change).len(), 1);
        assert_eq!(
            write(dir.as_path(), &change, &[false], &keeper(&dir), false),
            Ok(Written::Nothing)
        );
        assert!(!dir.as_path().join("a.txt").exists());
        // Accepted, the file is made.
        write(dir.as_path(), &change, &[true], &keeper(&dir), false).unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.as_path().join("a.txt")).unwrap(),
            "new\n"
        );
    }

    #[test]
    fn a_deletion_is_one_piece() {
        let dir = folder("a_deletion_is_one_piece");
        std::fs::write(dir.as_path().join("a.txt"), "old\nfile\n").unwrap();
        let change = proposal(Some("old\nfile\n"), None);
        assert_eq!(pieces(&change).len(), 1);
        write(dir.as_path(), &change, &[true], &keeper(&dir), false).unwrap();
        assert!(!dir.as_path().join("a.txt").exists());
    }

    #[test]
    fn a_file_changed_since_is_not_written() {
        let dir = folder("a_file_changed_since_is_not_written");
        std::fs::write(dir.as_path().join("a.txt"), "edited by the person\n").unwrap();
        let change = proposal(Some("one\n"), Some("two\n"));
        let e = write(dir.as_path(), &change, &[true], &keeper(&dir), false).unwrap_err();
        let e = e.to_string();
        assert!(e.contains("changed on the disk"), "{e}");
        assert_eq!(
            std::fs::read_to_string(dir.as_path().join("a.txt")).unwrap(),
            "edited by the person\n"
        );
    }

    #[test]
    fn a_file_that_moved_is_told_apart() {
        let dir = folder("a_file_that_moved_is_told_apart");
        let there = dir.join("a.txt");
        // Changed, gone, or made meanwhile: never written over.
        std::fs::write(&there, "of the person\n").unwrap();
        for change in [
            proposal(Some("one\n"), Some("two\n")),
            proposal(Some("one\n"), None),
            proposal(None, Some("two\n")),
        ] {
            assert_eq!(
                write(&dir, &change, &[true], &keeper(&dir), false),
                Err(Unwritten::Moved)
            );
            assert_eq!(std::fs::read(&there).unwrap(), b"of the person\n");
        }
        std::fs::remove_file(&there).unwrap();
        let change = proposal(Some("one\n"), Some("two\n"));
        assert_eq!(
            write(&dir, &change, &[true], &keeper(&dir), false),
            Err(Unwritten::Moved)
        );
        assert!(!there.exists());
        // One that is there and cannot be read is not one that is not there.
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("nowhere", &there).unwrap();
            let change = proposal(None, Some("two\n"));
            let why = write(&dir, &change, &[true], &keeper(&dir), false).unwrap_err();
            assert!(matches!(why, Unwritten::Disk(_)), "{why:?}");
            assert!(there.symlink_metadata().unwrap().is_symlink());
        }
        // Written once, it is not a second time.
        let mut done = proposal(None, Some("two\n"));
        done.proposed = None;
        assert_eq!(
            write(&dir, &done, &[true], &keeper(&dir), false),
            Err(Unwritten::Already)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
