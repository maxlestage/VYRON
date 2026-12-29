//! The files VYRON keeps for itself, written so that a cut never loses them:
//! the computer that stops, the disk that is full, the program that is
//! killed.
//!
//! A file is written beside its place, under another name, flushed to the
//! disk, then put there at once. What was there before can stay under a
//! third name, `state.toml.previous`: when the file cannot be read, that
//! copy serves, and the damaged file is set aside, never erased.

use std::fs::{File, OpenOptions, TryLockError};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The damaged files kept beside each file, the last ones.
const DAMAGED_KEPT: usize = 3;
/// The links followed from a file to another: more is a loop.
const MOST_LINKS: usize = 40;

/// How a file is kept.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct How {
    /// Only the person can read it.
    pub private: bool,
    /// The copy before it is kept beside it.
    pub previous: bool,
}

/// What was found where a file should be.
#[derive(Debug)]
pub enum Found<T> {
    /// Nothing, nor a copy before it.
    Missing,
    /// The file, as it was written.
    Good(T),
    /// The file was damaged or gone: this is the copy before it.
    Previous(T),
    /// Neither can be read. The path is where the damaged file is now; none
    /// when it could not be moved, and is then not to be written over.
    Damaged(Option<PathBuf>),
    /// Written by a newer VYRON: not to be written over.
    Newer,
    /// There, but the system does not let it be read: not to be written
    /// over.
    Unreadable(io::Error),
}

/// What the reader of a format says of the bytes of a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Parsed<T> {
    /// What they hold.
    Good(T),
    /// They are damaged, or only a part is there.
    Bad,
    /// A newer VYRON wrote them.
    Newer,
}

/// Whether a newer VYRON says it wrote this JSON: an object whose `version`
/// is above `known`, the last this one can read. A format that was a list
/// becomes such an object the day an older VYRON would misread it.
pub fn is_newer(value: &serde_json::Value, known: u32) -> bool {
    let version = value.get("version").and_then(serde_json::Value::as_f64);
    version.is_some_and(|v| v > f64::from(known))
}

/// Reads a file, or the copy before it when it is damaged or gone. A
/// damaged file is set aside: the next one written does not erase it. An
/// empty one is damaged: that is what a full disk leaves.
pub fn read<T>(path: &Path, how: How, parse: impl Fn(&[u8]) -> Parsed<T>) -> Found<T> {
    let file = real(path);
    let look = |path: &Path| -> io::Result<Parsed<T>> {
        let bytes = std::fs::read(path)?;
        Ok(if bytes.trim_ascii().is_empty() {
            Parsed::Bad
        } else {
            parse(&bytes)
        })
    };
    let there = match look(&file) {
        Ok(Parsed::Good(value)) => return Found::Good(value),
        Ok(Parsed::Newer) => return Found::Newer,
        Ok(Parsed::Bad) => true,
        Err(e) if e.kind() == io::ErrorKind::NotFound => false,
        Err(e) => return Found::Unreadable(e),
    };
    let before = how.previous.then(|| look(&beside(&file, PREVIOUS)));
    let aside = there.then(|| {
        if how.private {
            let _ = keep_private(&file);
        }
        set_aside(&file).ok()
    });
    match (before, aside) {
        (Some(Ok(Parsed::Good(value))), _) => Found::Previous(value),
        (Some(Ok(Parsed::Newer)), _) => Found::Newer,
        (_, Some(aside)) => Found::Damaged(aside),
        (_, None) => Found::Missing,
    }
}

/// Reads one file as it is, not the copy before it, and moves nothing. None
/// when it is not there; an error when the system does not let it be read: it
/// can be whole.
pub fn peek<T>(path: &Path, parse: impl Fn(&[u8]) -> Parsed<T>) -> io::Result<Option<Parsed<T>>> {
    match std::fs::read(real(path)) {
        Ok(bytes) if bytes.trim_ascii().is_empty() => Ok(Some(Parsed::Bad)),
        Ok(bytes) => Ok(Some(parse(&bytes))),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// Writes a file: a cut at any moment leaves the old one or the new one,
/// whole. The same bytes are not written again, or a second save would push
/// the copy before out. `good` says whether the file there may become that
/// copy.
///
/// The folder is made if it is not there. Several windows that change the
/// same file take its lock first ([`Held`]).
pub fn write(path: &Path, bytes: &[u8], how: How, good: impl Fn(&[u8]) -> bool) -> io::Result<()> {
    let file = real(path);
    make_folder(&file)?;
    let old = look_back(&file, bytes.len(), how.previous)?;
    if old.as_deref() == Some(bytes) {
        if how.private {
            let _ = keep_private(&file);
        }
        return Ok(());
    }
    let new = beside(&file, NEW);
    let previous = beside(&file, PREVIOUS);
    let next = beside(&file, PREVIOUS_NEW);
    prepare(&new, bytes, how, &file)?;
    let written = (|| {
        cut_here("written")?;
        let mut kept = false;
        if how.previous {
            // One left by a cut would be, with the file, a single file.
            let _ = std::fs::remove_file(&next);
            // Without that copy, the file itself is still written whole: no
            // reason to stop.
            kept = old.is_some_and(|old| good(&old)) && double(&file, &next, how).is_ok();
        }
        cut_here("doubled")?;
        rename(&new, &file)?;
        Ok(kept)
    })();
    let kept = written.inspect_err(|_: &io::Error| {
        let _ = std::fs::remove_file(&new);
        if how.previous {
            let _ = std::fs::remove_file(&next);
        }
    })?;
    // Only now: if the copy before had been replaced first and the file not,
    // the two would be one file, and the older copy gone.
    let _ = cut_here("replaced");
    if kept {
        let _ = rename(&next, &previous);
    }
    flush_folder(&file);
    Ok(())
}

/// Writes a file and the copy before it, both with these bytes: for what
/// must not come back, as a trust taken back. Neither changes if one of the
/// two cannot be written.
pub fn write_both(path: &Path, bytes: &[u8], how: How) -> io::Result<()> {
    let file = real(path);
    make_folder(&file)?;
    let previous = beside(&file, PREVIOUS);
    let changes = |old: Option<Vec<u8>>| old.as_deref() != Some(bytes);
    // The copy before first: no moment leaves the file new and it old.
    let mut pairs: Vec<(PathBuf, &Path)> = Vec::new();
    if look_back(&previous, bytes.len(), false).map_or(true, changes) {
        pairs.push((beside(&file, PREVIOUS_NEW), &previous));
    }
    if changes(look_back(&file, bytes.len(), false)?) {
        pairs.push((beside(&file, NEW), &file));
    }
    let mut made = 0;
    let written = (|| {
        for (new, _) in &pairs {
            prepare(new, bytes, how, &file)?;
            made += 1;
            cut_here("both written")?;
        }
        for (new, to) in &pairs {
            rename(new, to)?;
            cut_here("both replaced")?;
        }
        Ok(())
    })();
    if let Err(e) = written {
        for (new, _) in &pairs[..made] {
            let _ = std::fs::remove_file(new);
        }
        return Err(e);
    }
    if how.private {
        let _ = keep_private(&file);
        let _ = keep_private(&previous);
    }
    flush_folder(&file);
    Ok(())
}

/// The name of the copy before a file.
const PREVIOUS: &str = "previous";
/// That of a file being written.
const NEW: &str = "new";
/// That of the copy before while it is made.
const PREVIOUS_NEW: &str = "previous.new";

/// `state.toml.new` beside `state.toml`.
pub fn beside(path: &Path, ending: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".");
    name.push(ending);
    PathBuf::from(name)
}

/// The copy before a file: `state.toml.previous`, where the file really is.
pub fn previous_of(path: &Path) -> PathBuf {
    beside(&real(path), PREVIOUS)
}

/// The start of what ends the name of a file set aside.
const DAMAGED: &str = "damaged-";

/// Gives a damaged file another name, `state.toml.damaged-` and when, so that
/// it is not written over. The last three are kept. Says where it is.
pub fn set_aside(path: &Path) -> io::Result<PathBuf> {
    let file = real(path);
    let before = aside_of(&file);
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let now = now.map_or(0, |d| d.as_millis());
    // After the others, even when the clock went back.
    let at = before.last().map_or(now, |(last, _)| now.max(last + 1));
    let aside = beside(&file, &format!("{DAMAGED}{at}"));
    rename(&file, &aside)?;
    let extra = (before.len() + 1).saturating_sub(DAMAGED_KEPT);
    for (_, old) in before.iter().take(extra) {
        let _ = std::fs::remove_file(old);
    }
    Ok(aside)
}

/// The last file set aside in this place, if there was any: it is then not the
/// first time one is written there.
pub fn last_aside(path: &Path) -> Option<PathBuf> {
    aside_of(&real(path)).pop().map(|(_, aside)| aside)
}

/// The files set aside in the place of `file`, and when, the oldest first.
fn aside_of(file: &Path) -> Vec<(u128, PathBuf)> {
    let Some(name) = file.file_name() else {
        return Vec::new();
    };
    let start = format!("{}.{DAMAGED}", name.to_string_lossy());
    let mut found: Vec<(u128, PathBuf)> =
        std::fs::read_dir(folder_of(file).unwrap_or(Path::new(".")))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let at = e.file_name().to_str()?.strip_prefix(&start)?.parse().ok()?;
                Some((at, e.path()))
            })
            .collect();
    found.sort();
    found
}

/// Adds a line at the end of a file of lines, after an end of line when a
/// cut left the last one without: the new line would be lost with it.
pub fn append_line(path: &Path, line: &[u8]) -> io::Result<()> {
    make_folder(path)?;
    let mut file = OpenOptions::new()
        .read(true)
        .append(true)
        .create(true)
        .open(path)?;
    let mut text = Vec::with_capacity(line.len() + 2);
    if file.metadata()?.len() > 0 {
        let mut last = [0];
        file.seek(SeekFrom::End(-1))?;
        file.read_exact(&mut last)?;
        if last != *b"\n" {
            text.push(b'\n');
        }
    }
    text.extend_from_slice(line);
    text.push(b'\n');
    // At once: two windows can add to the same file.
    file.write_all(&text)
}

/// Renames, with a little patience on Windows, where another program can
/// hold a file for a moment.
pub fn rename(from: &Path, to: &Path) -> io::Result<()> {
    let mut left = if cfg!(windows) { 4 } else { 0 };
    loop {
        match std::fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(e) if left == 0 || e.kind() == io::ErrorKind::NotFound => return Err(e),
            Err(_) => left -= 1,
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The file a path leads to, its links followed: settings kept elsewhere by
/// a link stay a link when they are written. A link to nothing leads where
/// it points.
pub fn real(path: &Path) -> PathBuf {
    let mut file = path.to_path_buf();
    for _ in 0..MOST_LINKS {
        // A path with no link, on Windows too, is an error here.
        let Ok(to) = std::fs::read_link(&file) else {
            break;
        };
        file = match file.parent() {
            Some(dir) => dir.join(to),
            None => to,
        };
    }
    file
}

/// The lock of a file that several windows change, `state.lock` beside
/// `state.toml`, held until it is dropped.
#[derive(Debug)]
pub struct Held(File);

impl Held {
    /// Takes the lock of the file at `path`, waiting for another window at
    /// most `wait`: then the error is of the kind `WouldBlock`.
    pub fn lock(path: &Path, wait: Duration) -> io::Result<Held> {
        make_folder(path)?;
        let file = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(path.with_extension("lock"))?;
        let start = Instant::now();
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(Held(file)),
                Err(TryLockError::WouldBlock) if start.elapsed() < wait => {
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(e) => return Err(e.into()),
            }
        }
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        // Closing the file is not enough: a program being started at this
        // moment has it too, for an instant.
        let _ = self.0.unlock();
    }
}

/// The folder of a file; none when it is the one VYRON was started in.
fn folder_of(path: &Path) -> Option<&Path> {
    path.parent().filter(|d| !d.as_os_str().is_empty())
}

fn make_folder(path: &Path) -> io::Result<()> {
    folder_of(path).map_or(Ok(()), std::fs::create_dir_all)
}

/// The bytes of a file, if there is one: when they may be the `len` ones to
/// write, or when they are wanted in any case. One that cannot be read is an
/// error: it is not to be written over.
fn look_back(path: &Path, len: usize, wanted: bool) -> io::Result<Option<Vec<u8>>> {
    let meta = match std::fs::metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        meta => meta?,
    };
    if !meta.is_file() {
        return Err(io::Error::other(format!(
            "{} is not a file",
            path.display()
        )));
    }
    let mut file = File::open(path)?;
    if !wanted && meta.len() != len as u64 {
        return Ok(None);
    }
    let mut bytes = Vec::with_capacity(len);
    file.read_to_end(&mut bytes)?;
    Ok(Some(bytes))
}

/// Lets nobody else read a file made before, by an older VYRON or by hand.
#[cfg_attr(not(unix), allow(unused_variables, clippy::unnecessary_wraps))]
pub fn keep_private(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut permissions = std::fs::metadata(path)?.permissions();
        if permissions.mode() & 0o077 != 0 {
            permissions.set_mode(0o600);
            std::fs::set_permissions(path, permissions)?;
        }
    }
    Ok(())
}

/// Puts what a folder holds on the disk, a new name too. Some disks refuse:
/// the file itself is there already.
#[cfg_attr(not(unix), allow(unused_variables))]
pub fn flush_folder(file: &Path) {
    #[cfg(unix)]
    if let Ok(folder) = File::open(folder_of(file).unwrap_or(Path::new("."))) {
        let _ = folder.sync_all();
    }
}

/// Gives a file a second name: nothing is written, and the file is never
/// missing. On a disk without such names, it is copied.
fn double(file: &Path, name: &Path, how: How) -> io::Result<()> {
    if how.private {
        let _ = keep_private(file);
    }
    if cut_here("linked").is_ok() && std::fs::hard_link(file, name).is_ok() {
        return Ok(());
    }
    let bytes = std::fs::read(file)?;
    fill(name, &bytes, how, file)
}

/// How long the writing of another is waited for: a program being started
/// holds the files open then until it runs, and a busy Mac takes its time.
const SOON: Duration = Duration::from_millis(500);

/// Writes the bytes in `new`, whole and on the disk, for the place of `file`.
fn prepare(new: &Path, bytes: &[u8], how: How, file: &Path) -> io::Result<()> {
    // Another window may be writing it now: it holds its lock, and what it
    // writes is not to be taken away. Otherwise a cut left it, and a program
    // that was being started then may still hold it, for an instant.
    if let Ok(left) = File::options().write(true).open(new) {
        let start = Instant::now();
        while matches!(left.try_lock(), Err(TryLockError::WouldBlock)) {
            if start.elapsed() > SOON {
                return Err(io::ErrorKind::WouldBlock.into());
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    let _ = std::fs::remove_file(new);
    fill(new, bytes, how, file)
}

/// Makes the file `new`, with the permissions of a private file or those of
/// `file`, and puts its bytes on the disk. Failed, it leaves nothing.
fn fill(new: &Path, bytes: &[u8], how: How, file: &Path) -> io::Result<()> {
    let as_before = std::fs::metadata(file).ok().filter(|_| !how.private);
    let mut out = create(new, how.private || as_before.is_some())?;
    let _ = out.try_lock();
    let written = (|| {
        if let Some(meta) = as_before {
            out.set_permissions(meta.permissions())?;
        }
        let (first, second) = bytes.split_at(bytes.len() / 2);
        out.write_all(first)?;
        cut_here("half written")?;
        out.write_all(second)?;
        out.sync_all()
    })();
    let _ = out.unlock();
    drop(out);
    written.inspect_err(|_| {
        let _ = std::fs::remove_file(new);
    })
}

/// Makes a file that is not there; private, nobody else can read it from its
/// first moment.
#[cfg_attr(not(unix), allow(unused_variables))]
pub fn create(path: &Path, private: bool) -> io::Result<File> {
    let mut options = File::options();
    options.write(true).create_new(true);
    #[cfg(unix)]
    if private {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}

/// Where a test stops the program, or makes the disk refuse.
#[cfg(not(test))]
#[allow(clippy::unnecessary_wraps, reason = "the tests make it fail")]
fn cut_here(_name: &str) -> io::Result<()> {
    Ok(())
}

#[cfg(test)]
use tests::cut_here;

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::panic::{AssertUnwindSafe, catch_unwind};

    #[test]
    fn a_newer_json_says_its_version() {
        let newer = |text: &str| is_newer(&serde_json::from_str(text).unwrap(), 1);
        assert!(newer(r#"{"version": 2}"#) && newer(r#"{"version": 1.5}"#));
        for text in [
            r#"{"version": 1}"#,
            r#"{"version": "2"}"#,
            r#"{}"#,
            "[2]",
            "null",
        ] {
            assert!(!newer(text), "{text}");
        }
    }

    /// What happens at the places named by `cut_here`.
    enum Plan {
        /// VYRON stops at the place of this number.
        Stop(usize),
        /// The disk refuses at the places of this name.
        Refuse(&'static str),
    }

    thread_local! {
        static PLAN: RefCell<Option<Plan>> = const { RefCell::new(None) };
    }

    pub(super) fn cut_here(name: &str) -> io::Result<()> {
        PLAN.with_borrow_mut(|plan| match plan {
            Some(Plan::Stop(0)) => {
                *plan = None;
                Err(true)
            }
            Some(Plan::Stop(n)) => {
                *n -= 1;
                Ok(())
            }
            Some(Plan::Refuse(at)) if *at == name => Err(false),
            _ => Ok(()),
        })
        .map_err(|stop| {
            if stop {
                // Not a panic that says something: nothing is wrong.
                std::panic::resume_unwind(Box::new("stopped"));
            }
            io::Error::other("refused")
        })
    }

    /// Runs `work` with the program stopped at the place `n`. False when
    /// there are fewer places.
    fn stopped_at(n: usize, work: impl FnOnce()) -> bool {
        PLAN.set(Some(Plan::Stop(n)));
        let stopped = catch_unwind(AssertUnwindSafe(work)).is_err();
        PLAN.set(None);
        stopped
    }

    fn refused<T>(name: &'static str, work: impl FnOnce() -> T) -> T {
        PLAN.set(Some(Plan::Refuse(name)));
        let done = work();
        PLAN.set(None);
        done
    }

    /// A folder of a test, and a file in it.
    fn place(name: &str) -> (PathBuf, PathBuf) {
        let dir = std::env::temp_dir().join(format!("vyron-safe-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("state.toml");
        (dir, path)
    }

    const KEPT: How = How {
        private: false,
        previous: true,
    };
    #[cfg(unix)]
    const PRIVATE: How = How {
        private: true,
        previous: true,
    };

    /// A format whose end can be told: `[...]`, and `v2` for a newer one.
    fn parse(bytes: &[u8]) -> Parsed<String> {
        if bytes.starts_with(b"v2") {
            return Parsed::Newer;
        }
        match std::str::from_utf8(bytes) {
            Ok(text) if text.starts_with('[') && text.ends_with(']') => Parsed::Good(text.into()),
            _ => Parsed::Bad,
        }
    }

    fn good(bytes: &[u8]) -> bool {
        matches!(parse(bytes), Parsed::Good(_))
    }

    fn save(path: &Path, text: &str) -> io::Result<()> {
        write(path, text.as_bytes(), KEPT, good)
    }

    fn at(path: &Path) -> String {
        std::fs::read_to_string(path).unwrap()
    }

    /// The names in a folder.
    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn a_stop_at_any_moment_leaves_the_old_file_or_the_new_one() {
        let (dir, path) = place("stop");
        for both in [false, true] {
            let work = |path: &Path| {
                if both {
                    write_both(path, b"[new]", KEPT).unwrap();
                } else {
                    save(path, "[new]").unwrap();
                }
            };
            for before in ["", "[old]", "[older][old]"] {
                let mut places = 0;
                loop {
                    let _ = std::fs::remove_dir_all(&dir);
                    std::fs::create_dir_all(&dir).unwrap();
                    for text in before.split_inclusive(']') {
                        save(&path, text).unwrap();
                    }
                    if !stopped_at(places, || work(&path)) {
                        break;
                    }
                    let found = read(&path, KEPT, parse);
                    match &found {
                        Found::Missing => assert_eq!(before, ""),
                        Found::Good(text) => assert!(
                            text == "[new]" || (text == "[old]" && !before.is_empty()),
                            "{text}"
                        ),
                        // Both are written, the copy before first.
                        Found::Previous(text) => assert!(both && before.is_empty(), "{text}"),
                        _ => panic!("{found:?}"),
                    }
                    // What the stop left does not stop the next one, and
                    // goes with it.
                    save(&path, "[next]").unwrap();
                    assert_eq!(at(&path), "[next]");
                    let left = names(&dir);
                    assert!(
                        left == ["state.toml"] || left == ["state.toml", "state.toml.previous"],
                        "{left:?}"
                    );
                    places += 1;
                }
                assert!(places >= 4, "{places}");
            }
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_file_cut_at_any_byte_gives_the_copy_before_it() {
        let (dir, path) = place("cut");
        let text = "[the last one, \u{e9}t\u{e9}]";
        for cut in 0..text.len() {
            let _ = std::fs::remove_dir_all(&dir);
            save(&path, "[one]").unwrap();
            save(&path, text).unwrap();
            assert_eq!(at(&beside(&path, PREVIOUS)), "[one]");
            std::fs::write(&path, &text.as_bytes()[..cut]).unwrap();
            let found = read(&path, KEPT, parse);
            assert!(
                matches!(&found, Found::Previous(t) if t == "[one]"),
                "{found:?}"
            );
            // The damaged one is kept, and the next save leaves both.
            let aside: Vec<String> = names(&dir)
                .into_iter()
                .filter(|n| n.contains("damaged-"))
                .collect();
            assert_eq!(aside.len(), 1);
            let kept = std::fs::read(dir.join(&aside[0])).unwrap();
            assert_eq!(kept, &text.as_bytes()[..cut]);
            save(&path, "[two]").unwrap();
            assert_eq!(at(&beside(&path, PREVIOUS)), "[one]");
        }
        // Gone, the copy before serves; both damaged, it is said.
        std::fs::remove_file(&path).unwrap();
        assert!(matches!(read(&path, KEPT, parse), Found::Previous(t) if t == "[one]"));
        std::fs::write(&path, "x").unwrap();
        std::fs::write(beside(&path, PREVIOUS), "x").unwrap();
        let found = read(&path, KEPT, parse);
        let Found::Damaged(Some(aside)) = found else {
            panic!("{found:?}");
        };
        assert_eq!(at(&aside), "x");
        assert!(!path.exists());
        // A format without a copy before never looks at one.
        std::fs::write(beside(&path, PREVIOUS), "[one]").unwrap();
        assert!(matches!(read(&path, How::default(), parse), Found::Missing));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_newer_file_and_one_that_cannot_be_read_are_left_as_they_are() {
        let (dir, path) = place("newer");
        save(&path, "[one]").unwrap();
        save(&path, "[two]").unwrap();
        std::fs::write(&path, "v2 [three]").unwrap();
        assert!(matches!(read(&path, KEPT, parse), Found::Newer));
        assert_eq!(at(&path), "v2 [three]");
        // Something else is there: not read, and not written over.
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        assert!(matches!(read(&path, KEPT, parse), Found::Unreadable(_)));
        assert!(save(&path, "[four]").is_err());
        assert!(write_both(&path, b"[four]", KEPT).is_err());
        assert_eq!(at(&beside(&path, PREVIOUS)), "[one]");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_same_bytes_do_not_push_the_copy_before_out() {
        let (dir, path) = place("same");
        save(&path, "[one]").unwrap();
        save(&path, "[two]").unwrap();
        save(&path, "[two]").unwrap();
        assert_eq!(at(&beside(&path, PREVIOUS)), "[one]");
        // Nor does a file that is not good become the copy before.
        std::fs::write(&path, "[tw").unwrap();
        save(&path, "[three]").unwrap();
        assert_eq!(at(&beside(&path, PREVIOUS)), "[one]");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_two_names_are_never_one_file() {
        let (dir, path) = place("one-file");
        let previous = beside(&path, PREVIOUS);
        save(&path, "[one]").unwrap();
        save(&path, "[two]").unwrap();
        // The file could not be put in its place.
        refused("doubled", || save(&path, "[three]")).unwrap_err();
        assert_eq!(names(&dir), ["state.toml", "state.toml.previous"]);
        assert_eq!((at(&path), at(&previous)), ("[two]".into(), "[one]".into()));
        // An older VYRON empties the file in place before it writes.
        File::create(&path).unwrap();
        assert_eq!(at(&previous), "[one]");
        save(&path, "[four]").unwrap();
        save(&path, "[five]").unwrap();
        File::create(&path).unwrap();
        assert_eq!(at(&previous), "[four]");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_disk_without_second_names_gets_a_copy() {
        let (dir, path) = place("no-link");
        save(&path, "[one]").unwrap();
        refused("linked", || save(&path, "[two]")).unwrap();
        assert_eq!(at(&path), "[two]");
        assert_eq!(at(&beside(&path, PREVIOUS)), "[one]");
        assert_eq!(names(&dir), ["state.toml", "state.toml.previous"]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn both_change_or_neither() {
        let (dir, path) = place("both");
        let previous = beside(&path, PREVIOUS);
        write_both(&path, b"[one]", KEPT).unwrap();
        assert_eq!((at(&path), at(&previous)), ("[one]".into(), "[one]".into()));
        File::create(&path).unwrap();
        assert_eq!(at(&previous), "[one]", "they are two files");
        save(&path, "[two]").unwrap();
        for blocked in [NEW, PREVIOUS_NEW] {
            std::fs::create_dir(beside(&path, blocked)).unwrap();
            assert!(write_both(&path, b"[three]", KEPT).is_err());
            assert_eq!((at(&path), at(&previous)), ("[two]".into(), "[one]".into()));
            std::fs::remove_dir(beside(&path, blocked)).unwrap();
        }
        assert_eq!(names(&dir), ["state.toml", "state.toml.previous"]);
        // Only the one that differs is written.
        write_both(&path, b"[two]", KEPT).unwrap();
        assert_eq!((at(&path), at(&previous)), ("[two]".into(), "[two]".into()));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_file_another_window_is_writing_is_not_taken_from_it() {
        let (dir, path) = place("writing");
        let new = beside(&path, NEW);
        let theirs = File::create(&new).unwrap();
        theirs.lock().unwrap();
        let error = save(&path, "[mine]").unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::WouldBlock);
        assert!(new.exists());
        // One that ends soon is waited for.
        let ends = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(20));
            // Given back, and not only closed: a program that another test
            // starts at this instant would hold it still.
            theirs.unlock().unwrap();
        });
        save(&path, "[mine]").unwrap();
        ends.join().unwrap();
        std::fs::remove_file(&path).unwrap();
        // A disk that is full leaves nothing half written.
        refused("half written", || save(&path, "[mine]")).unwrap_err();
        assert_eq!(names(&dir), [""; 0]);
        std::fs::write(&new, "[theirs").unwrap();
        // Left by a cut: it does not stop anything.
        save(&path, "[mine]").unwrap();
        assert_eq!(names(&dir), ["state.toml"]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn three_damaged_files_are_kept_at_most() {
        let (dir, path) = place("aside");
        for i in 0..6 {
            std::fs::write(&path, format!("damaged {i}")).unwrap();
            set_aside(&path).unwrap();
        }
        std::fs::write(dir.join("state.toml.damaged-by-hand"), "").unwrap();
        std::fs::write(&path, "damaged 6").unwrap();
        let last = set_aside(&path).unwrap();
        assert_eq!(at(&last), "damaged 6");
        let mut kept: Vec<String> = names(&dir).iter().map(|n| at(&dir.join(n))).collect();
        kept.sort();
        assert_eq!(kept, ["", "damaged 4", "damaged 5", "damaged 6"]);
        assert!(set_aside(&path).is_err(), "nothing to move");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_line_added_after_a_cut_one_is_not_lost_with_it() {
        let (dir, path) = place("lines");
        let path = dir.join("deep").join(path.file_name().unwrap());
        append_line(&path, b"one").unwrap();
        append_line(&path, b"two").unwrap();
        assert_eq!(at(&path), "one\ntwo\n");
        std::fs::write(&path, "one\ntw").unwrap();
        append_line(&path, b"three").unwrap();
        assert_eq!(at(&path), "one\ntw\nthree\n");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_lock_is_for_one_and_given_back() {
        let (dir, path) = place("lock");
        let held = Held::lock(&path, Duration::ZERO).unwrap();
        let error = Held::lock(&path, Duration::from_millis(20)).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::WouldBlock);
        drop(held);
        Held::lock(&path, Duration::ZERO).unwrap();
        assert_eq!(names(&dir), ["state.lock"]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_stays_a_link() {
        use std::os::unix::fs::symlink;
        let (dir, path) = place("link");
        let real = dir.join("dotfiles/real.toml");
        // To nothing yet, then to a file.
        symlink("dotfiles/real.toml", &path).unwrap();
        save(&path, "[one]").unwrap();
        save(&path, "[two]").unwrap();
        write_both(&path, b"[three]", KEPT).unwrap();
        save(&path, "[four]").unwrap();
        assert!(std::fs::symlink_metadata(&path).unwrap().is_symlink());
        assert_eq!(at(&real), "[four]");
        assert_eq!(at(&beside(&real, PREVIOUS)), "[three]");
        assert_eq!(previous_of(&path), dir.join("dotfiles/real.toml.previous"));
        std::fs::write(&real, "x").unwrap();
        assert!(matches!(read(&path, KEPT, parse), Found::Previous(t) if t == "[three]"));
        assert!(std::fs::symlink_metadata(&path).unwrap().is_symlink());
        // One that leads to itself is an error, not a wait without end.
        let round = dir.join("round");
        symlink("round", &round).unwrap();
        assert!(save(&round, "[one]").is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_private_file_is_never_readable_by_others() {
        use std::os::unix::fs::PermissionsExt;
        let (dir, path) = place("private");
        let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        let private = |text: &str| write(&path, text.as_bytes(), PRIVATE, good);
        for name in [NEW, PREVIOUS_NEW] {
            // One left by someone else does not keep its permissions.
            std::fs::write(beside(&path, name), "").unwrap();
        }
        // Not even while it is being written.
        assert!(stopped_at(0, || private("[one]").unwrap()));
        assert_eq!(mode(&beside(&path, NEW)), 0o600);
        // Written by an older VYRON.
        std::fs::write(&path, "[one]").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        private("[one]").unwrap();
        assert_eq!(mode(&path), 0o600, "the same bytes too");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        private("[two]").unwrap();
        assert_eq!(mode(&path), 0o600);
        assert_eq!(mode(&beside(&path, PREVIOUS)), 0o600);
        // The others keep what they had.
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o640)).unwrap();
        save(&path, "[three]").unwrap();
        assert_eq!(mode(&path), 0o640);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_that_refuses_loses_nothing() {
        use std::os::unix::fs::PermissionsExt;
        let (dir, path) = place("read-only");
        save(&path, "[one]").unwrap();
        save(&path, "[two]").unwrap();
        let give = |mode| {
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(mode)).unwrap();
        };
        give(0o500);
        // The administrator is refused nothing.
        if File::create(dir.join("try")).is_err() {
            assert!(save(&path, "[three]").is_err());
            assert!(write_both(&path, b"[three]", KEPT).is_err());
            save(&path, "[two]").unwrap();
        }
        give(0o700);
        assert_eq!(at(&path), "[two]");
        assert_eq!(at(&beside(&path, PREVIOUS)), "[one]");
        let _ = std::fs::remove_dir_all(dir);
    }
}
