//! Which files of a project define a name: what finds a definition without
//! reading the whole project each time.
//!
//! Each file is known by its size and its date: one that changed is read
//! again before the next answer. The index never answers for the code: it
//! says which files to read, and what they hold decides. So one that is
//! wrong or damaged finds less, and never something false.
//!
//! The index of a large project is kept on the disk, with the paths of its
//! files and a number for each name: neither their text nor the names.

use crate::symbols;
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError, TryLockError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use vyron_filesystem::Exclude;
use vyron_filesystem::projects::Project;

/// The first line of an index on the disk, before its sum.
const HEAD: &str = "vyron-names 1";
/// A project of fewer files is read again faster than its index is worth.
const KEPT_FROM: usize = 2_000;
/// The index is written again once one file of this many changed.
const WRITTEN_AT: usize = 20;
/// A file written this shortly before it was read may have been written
/// again since, in the same instant: it is read once more.
const SETTLED: Duration = Duration::from_secs(2);
/// The most threads that read.
const MOST_AT_WORK: usize = 8;
/// How many files each takes at once.
const AT_ONCE: usize = 32;
/// How much of its time a quick question spends looking for changes, one
/// part of this many.
const SPARED: u32 = 20;

/// The file that keeps the index of a project, in `folder`.
pub fn file_for(folder: &Path, project: &Project) -> PathBuf {
    project.file(folder, ".names")
}

/// The number that stands for a name, and the sum of a text (FNV-1a).
fn number(text: &str) -> u32 {
    text.bytes().fold(0x811c_9dc5, |h, b| {
        (h ^ u32::from(b)).wrapping_mul(0x0100_0193)
    })
}

/// What is known of a file.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Seen {
    len: u64,
    /// Its date, in nanoseconds since 1970; 0: to be read again.
    date: u64,
    /// The number of each name it defines, as often as it does.
    names: Box<[u32]>,
}

impl Seen {
    fn read(full: &Path, rel: &str, (len, date): (u64, u64)) -> Seen {
        let now = nanos(SystemTime::now());
        let settled = u64::try_from(SETTLED.as_nanos()).unwrap_or(u64::MAX);
        let text = crate::semantic::text_of(full).unwrap_or_default();
        let mut names = Vec::new();
        symbols::names_in(rel, &text, |name| names.push(number(name)));
        Seen {
            len,
            date: if date.saturating_add(settled) < now {
                date
            } else {
                0
            },
            names: names.into(),
        }
    }
}

fn nanos(time: SystemTime) -> u64 {
    let since = time.duration_since(UNIX_EPOCH).unwrap_or_default();
    u64::try_from(since.as_nanos()).unwrap_or_default()
}

/// The size and the date of a file.
fn mark(full: &Path) -> Option<(u64, u64)> {
    let meta = std::fs::metadata(full).ok()?;
    Some((meta.len(), meta.modified().map_or(0, nanos)))
}

#[derive(Debug, Default)]
struct Files {
    /// By path from the root, with `/`.
    seen: BTreeMap<String, Seen>,
    /// Whether every file was looked at once.
    whole: bool,
    /// How many changed since the index was written.
    changed: usize,
    /// When the files were last looked at, and how long that took.
    looked: Option<(Instant, Duration)>,
}

/// The index of a project. One is shared by all who ask.
pub struct Index {
    root: PathBuf,
    file: Mutex<Where>,
    files: Mutex<Files>,
}

/// Where an index is kept.
#[derive(Default)]
enum Where {
    /// Only here.
    #[default]
    Memory,
    /// In the file this finds: it may wait for the project to be known.
    ToFind(Box<dyn FnOnce() -> Option<PathBuf> + Send>),
    File(PathBuf),
}

impl std::fmt::Debug for Index {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Index").field("root", &self.root).finish()
    }
}

/// What a lock holds, even when a thread stopped while it had it.
fn locked<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Index {
    /// The index of the project at `root`: nothing is read yet.
    pub fn new(root: &Path) -> Index {
        Index {
            root: root.to_owned(),
            file: Mutex::default(),
            files: Mutex::default(),
        }
    }

    /// Kept in the file that `file` finds, on the thread that first needs
    /// it.
    #[must_use]
    pub fn kept(self, file: impl FnOnce() -> Option<PathBuf> + Send + 'static) -> Index {
        *locked(&self.file) = Where::ToFind(Box::new(file));
        self
    }

    /// The folder of the project.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Whether it can answer at once: the project was read, and nobody is
    /// reading it again.
    pub fn is_ready(&self) -> bool {
        match self.files.try_lock() {
            Ok(files) => files.whole,
            Err(TryLockError::Poisoned(files)) => files.into_inner().whole,
            Err(TryLockError::WouldBlock) => false,
        }
    }

    /// Reads what changed in the project, or all of it the first time.
    pub fn refresh(&self, exclude: &Exclude, cancel: &AtomicBool) {
        self.look(&mut locked(&self.files), exclude, cancel);
    }

    /// The files that may define each of `names`, in the language of
    /// `like`: none for a name defined more than `most` times. A quick
    /// question does not always look for what changed on the disk.
    pub(crate) fn defining(
        &self,
        names: &[&str],
        like: &str,
        most: usize,
        (exclude, quick): (&Exclude, bool),
        cancel: &AtomicBool,
    ) -> Vec<String> {
        let mut files = locked(&self.files);
        let lately = |(at, took): (Instant, Duration)| at.elapsed() < took * SPARED;
        if !(quick && files.whole && files.looked.is_some_and(lately)) {
            self.look(&mut files, exclude, cancel);
        }
        if cancel.load(Ordering::Relaxed) {
            return Vec::new();
        }
        let mut places: HashMap<u32, Vec<&str>> =
            names.iter().map(|n| (number(n), Vec::new())).collect();
        for (rel, seen) in &files.seen {
            if seen.names.iter().any(|n| places.contains_key(n)) && symbols::alike(like, rel) {
                for n in &seen.names {
                    if let Some(at) = places.get_mut(n) {
                        at.push(rel);
                    }
                }
            }
        }
        let few = places.into_values().filter(|at| at.len() <= most);
        let mut out: Vec<String> = few.flatten().map(str::to_owned).collect();
        out.sort();
        out.dedup();
        out
    }

    /// The first time, takes what the disk kept.
    fn read_kept(&self, files: &mut Files) {
        let mut file = locked(&self.file);
        if let Where::ToFind(_) = *file
            && let Where::ToFind(find) = std::mem::take(&mut *file)
            && let Some(path) = find()
        {
            let text = std::fs::read_to_string(&path);
            files.seen = text.ok().and_then(|t| parsed(&t)).unwrap_or_default();
            *file = Where::File(path);
        }
    }

    /// Looks at every file, and reads those that changed.
    fn look(&self, files: &mut Files, exclude: &Exclude, cancel: &AtomicBool) {
        let start = Instant::now();
        self.read_kept(files);
        let listed = vyron_filesystem::project::list_files(&self.root, exclude, cancel).0;
        let known = |f: PathBuf| {
            let rel = f.to_string_lossy().replace('\\', "/");
            let read = symbols::knows(&rel) && crate::rule::may_read(crate::is_private(&rel));
            read.then_some((f, rel))
        };
        let listed: Vec<(PathBuf, String)> = listed.into_iter().filter_map(known).collect();
        let next = AtomicUsize::new(0);
        let old = &files.seen;
        let work = || {
            let mut new = Vec::new();
            loop {
                let from = next.fetch_add(AT_ONCE, Ordering::Relaxed);
                let Some(some) = listed.get(from..(from + AT_ONCE).min(listed.len())) else {
                    return new;
                };
                if some.is_empty() || cancel.load(Ordering::Relaxed) {
                    return new;
                }
                for (f, rel) in some {
                    let full = self.root.join(f);
                    let Some(mark) = mark(&full) else {
                        continue;
                    };
                    let same = |s: &&Seen| s.date != 0 && (s.len, s.date) == mark;
                    if old.get(rel).filter(same).is_none() {
                        new.push((rel.clone(), Seen::read(&full, rel, mark)));
                    }
                }
            }
        };
        let cores = std::thread::available_parallelism().map_or(1, usize::from);
        let hands = cores.min(MOST_AT_WORK).min(listed.len().div_ceil(AT_ONCE));
        let new: Vec<(String, Seen)> = std::thread::scope(|s| {
            let others: Vec<_> = (1..hands).map(|_| s.spawn(work)).collect();
            let mut new = work();
            for other in others {
                new.extend(other.join().unwrap_or_default());
            }
            new
        });
        for (rel, seen) in new {
            let was = files.seen.insert(rel, seen.clone());
            files.changed += usize::from(was.is_none_or(|was| was.names != seen.names));
        }
        // Stopped, it keeps what it has: the next look goes on from there.
        if cancel.load(Ordering::Relaxed) {
            return;
        }
        let before = files.seen.len();
        let mut listed: Vec<&str> = listed.iter().map(|(_, rel)| rel.as_str()).collect();
        listed.sort_unstable();
        let listed = |rel: &str| listed.binary_search(&rel).is_ok();
        files.seen.retain(|rel, _| listed(rel));
        files.changed += before - files.seen.len();
        files.whole = true;
        files.looked = Some((Instant::now(), start.elapsed()));
        self.write(files);
    }

    /// Writes a large index, once enough of it changed.
    fn write(&self, files: &mut Files) {
        let large = files.seen.len() >= KEPT_FROM;
        if !large || files.changed * WRITTEN_AT < files.seen.len() {
            return;
        }
        let file = locked(&self.file);
        let Where::File(file) = &*file else {
            return;
        };
        if let Some(folder) = file.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        // Not written: it is read again from the project the next time.
        let _ = vyron_filesystem::write_atomic(file, written(&files.seen).as_bytes());
        files.changed = 0;
    }
}

/// An index as it is on the disk: a line for each file, its size, its date,
/// its names and its path, after the sum of them all.
fn written(files: &BTreeMap<String, Seen>) -> String {
    let mut lines = String::new();
    for (rel, seen) in files {
        // Found again by reading it.
        if rel.contains(['\n', '\r']) {
            continue;
        }
        let _ = write!(lines, "{:x} {:x} ", seen.len, seen.date);
        for n in &seen.names {
            let _ = write!(lines, "{n:08x}");
        }
        let _ = writeln!(lines, " {rel}");
    }
    format!("{HEAD} {:08x}\n{lines}", number(&lines))
}

/// What an index on the disk holds: none when it is damaged, or of another
/// version.
fn parsed(text: &str) -> Option<BTreeMap<String, Seen>> {
    let (head, lines) = text.split_once('\n')?;
    if head != format!("{HEAD} {:08x}", number(lines)) {
        return None;
    }
    let line = |line: &str| {
        let mut parts = line.splitn(4, ' ');
        let mut hex = || u64::from_str_radix(parts.next()?, 16).ok();
        let (len, date) = (hex()?, hex()?);
        let (names, rel) = (parts.next()?, parts.next()?);
        let names = names.as_bytes().chunks(8).map(|n| {
            let n = std::str::from_utf8(n).ok()?;
            u32::from_str_radix(n, 16).ok()
        });
        let names = names.collect::<Option<Box<[u32]>>>()?;
        Some((rel.to_owned(), Seen { len, date, names }))
    };
    lines.lines().map(line).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(name: &str, files: usize) -> PathBuf {
        let id = std::process::id();
        let root = std::env::temp_dir().join(format!("vyron-index-{name}-{id}"));
        let _ = std::fs::remove_dir_all(&root);
        for n in 0..files {
            let file = root.join(format!("src/{}/f{n}.rs", n % 40));
            if n < 40 {
                std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            }
            let text = format!(
                "fn only_{n}() {{}}\nfn shared_{}() {{}}\nfn run() {{}}\n",
                n / 2
            );
            std::fs::write(&file, text).unwrap();
            settle(&file);
        }
        root
    }

    /// Written a while ago, as most files of a project are.
    fn settle(file: &Path) {
        let ago = SystemTime::now() - Duration::from_secs(3600);
        let file = std::fs::File::options().write(true).open(file).unwrap();
        file.set_modified(ago).unwrap();
    }

    fn ask(index: &Index, names: &[&str], quick: bool) -> Vec<String> {
        let exclude = Exclude::new(&["target"]);
        let go = AtomicBool::new(false);
        index.defining(names, "a.rs", 2, (&exclude, quick), &go)
    }

    /// How many files the index would read again.
    fn unsure(index: &Index) -> usize {
        let files = locked(&index.files);
        files.seen.values().filter(|s| s.date == 0).count()
    }

    #[test]
    fn a_changed_file_is_found_at_once() {
        let root = project("changed", 100);
        let index = Index::new(&root);
        assert!(!index.is_ready());
        assert_eq!(ask(&index, &["only_7"], false), ["src/7/f7.rs"]);
        assert!(index.is_ready());
        assert_eq!(unsure(&index), 0);
        let both = ["src/2/f2.rs", "src/3/f3.rs"];
        assert_eq!(ask(&index, &["shared_1", "nowhere"], false), both);
        // In too many places, it says nothing.
        assert_eq!(ask(&index, &["run"], false), [""; 0]);

        // Written twice in the same instant, with the same size: seen.
        for name in ["one", "two"] {
            std::fs::write(root.join("src/7/f7.rs"), format!("fn new_{name}() {{}}\n")).unwrap();
            let name = format!("new_{name}");
            assert_eq!(ask(&index, &[&name], false), ["src/7/f7.rs"]);
        }
        assert_eq!(ask(&index, &["only_7", "new_one"], false), [""; 0]);
        // One more, one gone, one that is not of the project.
        std::fs::write(root.join("src/new.rs"), "struct Fresh;\n").unwrap();
        std::fs::remove_file(root.join("src/8/f8.rs")).unwrap();
        std::fs::create_dir(root.join("target")).unwrap();
        std::fs::write(root.join("target/out.rs"), "fn only_8() {}\n").unwrap();
        assert_eq!(ask(&index, &["Fresh", "only_8"], false), ["src/new.rs"]);
        std::fs::remove_dir_all(root).unwrap();
    }

    /// Damaged, cut, of another version or false: it is made again, and
    /// answers the same.
    #[test]
    fn a_damaged_index_makes_itself_again() {
        let root = project("damaged", KEPT_FROM);
        let file = root.join("kept/a.names");
        let open = || {
            let file = file.clone();
            Index::new(&root).kept(move || Some(file))
        };
        let names = ["only_7", "only_1999"];
        let want = ["src/39/f1999.rs", "src/7/f7.rs"];
        assert_eq!(ask(&open(), &names, false), want);
        let good = std::fs::read_to_string(&file).unwrap();
        assert!(!good.contains("only_7"), "the names are not kept");
        let seen = parsed(&good).unwrap();
        assert_eq!(seen.len(), KEPT_FROM);
        assert_eq!(written(&seen), good);

        let at = good.find("f7.rs").unwrap();
        for bad in [
            String::new(),
            good[..good.len() / 2].to_owned(),
            good.replacen("f7.rs", "f8.rs", 1),
            good.replacen(&good[at - 30..at], "zz", 1),
            good.replacen(HEAD, "vyron-names 0", 1),
            "\u{0}\u{1}".repeat(400),
        ] {
            assert_eq!(parsed(&bad), None);
            std::fs::write(&file, bad).unwrap();
            assert_eq!(ask(&open(), &names, false), want);
            assert_eq!(std::fs::read_to_string(&file).unwrap(), good);
        }
        std::fs::write(&file, [0xff, 0xfe, 0x00]).unwrap();
        assert_eq!(ask(&open(), &names, false), want);

        // What the disk kept is taken as it is, but for what changed since.
        let index = open();
        index.read_kept(&mut locked(&index.files));
        assert_eq!(locked(&index.files).seen, seen);
        std::fs::write(root.join("src/7/f7.rs"), "fn other() {}\n").unwrap();
        assert_eq!(ask(&index, &["only_7", "other"], false), ["src/7/f7.rs"]);
        assert_eq!(ask(&index, &["only_7"], false), [""; 0]);
        std::fs::remove_dir_all(root).unwrap();
    }

    /// A question stopped in the middle keeps what it read, and answers
    /// nothing.
    #[test]
    fn a_stopped_look_answers_nothing() {
        let root = project("stopped", 100);
        let index = Index::new(&root);
        let stop = AtomicBool::new(true);
        let exclude = Exclude::new(&["target"]);
        let got = index.defining(&["only_7"], "a.rs", 2, (&exclude, false), &stop);
        assert_eq!(got, [""; 0]);
        assert!(!index.is_ready());
        assert_eq!(ask(&index, &["only_7"], true), ["src/7/f7.rs"]);
        std::fs::remove_dir_all(root).unwrap();
    }
}
