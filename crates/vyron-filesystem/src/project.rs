//! The whole project at once: the list of its files, for Go to File, and
//! the search in all of them. Both run on a thread of their own, so that a
//! big project never makes the interface wait, and a newer search stops an
//! older one.

use crate::door::Door;
use crate::exclude::Exclude;
use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, channel};
use vyron_core::search::{Query, Ready};

/// The most files listed.
pub const MAX_FILES: usize = 200_000;
/// The largest file searched, in bytes.
pub const MAX_FILE_SIZE: u64 = 4 * 1024 * 1024;
/// The most matching lines a search gives.
pub const MAX_RESULTS: usize = 5_000;
/// The longest piece of a line shown in the results, in characters.
const MAX_LINE: usize = 220;
/// How much of a line is shown before a match far in it, in characters.
const SHOWN_BEFORE: usize = 16;

/// The files under `root`, as paths relative to it, without the excluded
/// names, nor what links point to. The bool says whether the list was cut.
///
/// The copies of what the agent changed are never listed: a private file has
/// no name there that says it is one.
pub fn list_files(root: &Path, exclude: &Exclude, cancel: &AtomicBool) -> (Vec<PathBuf>, bool) {
    let mut files = Vec::new();
    if crate::copies::holds(root) {
        return (files, false);
    }
    let mut dirs = vec![root.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut here: Vec<_> = entries.filter_map(Result::ok).collect();
        here.sort_by_key(|e| e.file_name());
        for e in here.into_iter().rev() {
            let name = e.file_name().to_string_lossy().into_owned();
            if exclude.matches(&name) || crate::copies::is_folder(&name) {
                continue;
            }
            let Ok(kind) = e.file_type() else {
                continue;
            };
            if kind.is_dir() {
                dirs.push(e.path());
            } else if kind.is_file() {
                if let Ok(rel) = e.path().strip_prefix(root) {
                    files.push(rel.to_path_buf());
                }
                if files.len() >= MAX_FILES {
                    return (files, true);
                }
            }
        }
    }
    files.sort();
    (files, false)
}

/// A line where the query was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineMatch {
    /// The line, from 0.
    pub line: usize,
    /// The column of the first match, in characters, from 0.
    pub column: usize,
    /// The line, or the piece of it around the matches.
    pub text: String,
    /// Where the query is in `text`, in characters.
    pub ranges: Vec<Range<usize>>,
}

/// The matches in one file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileMatches {
    /// The file, relative to the root.
    pub path: PathBuf,
    /// Its lines that match.
    pub lines: Vec<LineMatch>,
}

/// What a search found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Found {
    /// The files with a match, in the order of their paths.
    pub files: Vec<FileMatches>,
    /// How many matching lines.
    pub lines: usize,
    /// Whether the search stopped at its limit.
    pub truncated: bool,
}

/// The matching lines of a text.
pub fn search_text(text: &str, query: &Ready, budget: usize) -> Vec<LineMatch> {
    let mut out = Vec::new();
    if budget == 0 {
        return out;
    }
    query.lines(text, |line, chars, ranges| {
        out.push(shown(line, chars, ranges));
        out.len() < budget
    });
    out
}

/// A line as it is shown, or the piece of it around what was found.
fn shown(line: usize, chars: &[char], ranges: Vec<Range<usize>>) -> LineMatch {
    let first = ranges.first().map_or(0, |r| r.start);
    // Leading spaces are left out; a match far in the line is shown from a
    // little before it, after an ellipsis.
    let lead = chars.iter().take_while(|c| c.is_whitespace()).count();
    let start = if first > lead + SHOWN_BEFORE + 8 {
        first - SHOWN_BEFORE
    } else {
        lead.min(first)
    };
    let to = (start + MAX_LINE).min(chars.len());
    let cut = start > lead;
    let mut text: String = if cut { "…".into() } else { String::new() };
    text.extend(&chars[start..to]);
    let offset = usize::from(cut);
    let ranges = ranges
        .into_iter()
        .filter(|r| r.start >= start && r.end <= to)
        .map(|r| r.start - start + offset..r.end - start + offset)
        .collect();
    LineMatch {
        line,
        column: first,
        text,
        ranges,
    }
}

/// How many files are searched before what was found is counted.
const AT_ONCE: usize = 512;
/// The most files read at the same time.
const MOST_AT_WORK: usize = 8;

/// What `work` makes of each of `items`, several at once, in their order.
/// Those it says nothing of are left out, and those not begun once stopped.
pub fn several<'a, T: Sync, R: Send>(
    items: &'a [T],
    cancel: &AtomicBool,
    work: impl Fn(&'a T) -> Option<R> + Sync,
) -> Vec<R> {
    let next = AtomicUsize::new(0);
    let hand = || {
        let mut out = Vec::new();
        while !cancel.load(Ordering::Relaxed)
            && let n = next.fetch_add(1, Ordering::Relaxed)
            && let Some(item) = items.get(n)
        {
            out.extend(work(item).map(|made| (n, made)));
        }
        out
    };
    let cores = std::thread::available_parallelism().map_or(1, usize::from);
    let hands = cores.min(MOST_AT_WORK).min(items.len());
    let mut all = std::thread::scope(|scope| {
        // One that cannot start leaves its part to the others.
        let others: Vec<_> = (1..hands)
            .filter_map(|_| std::thread::Builder::new().spawn_scoped(scope, hand).ok())
            .collect();
        let mut all = hand();
        for other in others {
            all.extend(other.join().unwrap_or_default());
        }
        all
    });
    all.sort_unstable_by_key(|(n, _)| *n);
    all.into_iter().map(|(_, made)| made).collect()
}

/// Searches every file of `files` (relative to `root`).
///
/// `open` gives the text of the files that are open with changes not yet
/// saved, by their path relative to `root`: they are searched as they are
/// in the editor, not as they are on the disk.
pub fn search(
    root: &Path,
    files: &[PathBuf],
    query: &Query,
    open: &HashMap<PathBuf, String>,
    cancel: &AtomicBool,
) -> Found {
    let mut found = Found::default();
    let query = query.ready();
    if query.is_empty() {
        return found;
    }
    // Those at work share the files, in their order.
    for some in files.chunks(AT_ONCE) {
        let budget = MAX_RESULTS - found.lines;
        let all = several(some, cancel, |rel| {
            let lines = match open.get(rel) {
                Some(text) => search_text(text, &query, budget),
                None => search_file(&root.join(rel), &query, budget),
            };
            (!lines.is_empty()).then_some((rel, lines))
        });
        for (rel, mut lines) in all {
            lines.truncate(MAX_RESULTS - found.lines);
            if lines.is_empty() {
                break;
            }
            found.lines += lines.len();
            found.files.push(FileMatches {
                path: rel.clone(),
                lines,
            });
        }
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        if found.lines >= MAX_RESULTS {
            found.truncated = true;
            break;
        }
    }
    found
}

/// The matching lines of a file; none in one too large, or that is not text.
fn search_file(path: &Path, query: &Ready, budget: usize) -> Vec<LineMatch> {
    if !std::fs::metadata(path).is_ok_and(|m| m.len() <= MAX_FILE_SIZE) {
        return Vec::new();
    }
    let Ok(bytes) = std::fs::read(path) else {
        return Vec::new();
    };
    // A file with a zero byte near its start is not text.
    if bytes.iter().take(8192).any(|b| *b == 0) {
        return Vec::new();
    }
    search_text(&String::from_utf8_lossy(&bytes), query, budget)
}

/// What a replacement in the files did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Replaced {
    /// How many files were changed.
    pub files: usize,
    /// How many matches were replaced.
    pub matches: usize,
    /// The files left as they were, and why.
    pub failed: Vec<(PathBuf, String)>,
}

/// Replaces every match of `query` in the files, line by line as the search
/// finds them, and writes them back by the door in their own encoding and
/// line endings. A file that could not be read without loss is left alone.
pub fn replace(
    door: &mut Door,
    root: &Path,
    files: &[PathBuf],
    query: &Query,
    with: &str,
    cancel: &AtomicBool,
) -> Replaced {
    let mut done = Replaced::default();
    if query.is_empty() || query.error().is_some() {
        return done;
    }
    for rel in files {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let path = root.join(rel);
        let decoded = match crate::io::read_text(&path, MAX_FILE_SIZE) {
            Ok(d) if d.lossy => {
                let why = "stream did not contain valid UTF-8";
                done.failed.push((rel.clone(), why.into()));
                continue;
            }
            Ok(d) => d,
            Err(e) => {
                done.failed.push((rel.clone(), e.to_string()));
                continue;
            }
        };
        let edits = query.replacements_by_line(&decoded.text, with);
        if edits.is_empty() {
            continue;
        }
        let text = vyron_core::search::apply(&decoded.text, &edits);
        match door.save(&path, &text, decoded.encoding, decoded.line_ending) {
            Ok(()) => {
                done.files += 1;
                done.matches += edits.len();
            }
            Err(e) => done.failed.push((rel.clone(), e.to_string())),
        }
    }
    done
}

/// A job on its own thread: its answer comes once, unless it is stopped.
pub struct Job<T> {
    cancel: Arc<AtomicBool>,
    answer: Receiver<T>,
}

impl<T: Send + 'static> Job<T> {
    /// Starts `work`; `wake` is called when it is done.
    pub fn start(
        work: impl FnOnce(&AtomicBool) -> T + Send + 'static,
        wake: impl Fn() + Send + 'static,
    ) -> Job<T> {
        let cancel = Arc::new(AtomicBool::new(false));
        let (tx, answer) = channel();
        let flag = cancel.clone();
        let spawned = std::thread::Builder::new()
            .name("vyron-project".into())
            .spawn(move || {
                let result = work(&flag);
                if !flag.load(Ordering::Relaxed) && tx.send(result).is_ok() {
                    wake();
                }
            });
        if let Err(e) = spawned {
            tracing::error!("could not start a thread: {e}");
        }
        Job { cancel, answer }
    }

    /// The answer, if it is there.
    pub fn answer(&self) -> Option<T> {
        self.answer.try_recv().ok()
    }

    /// Waits for the answer (for tests).
    pub fn wait(&self) -> Option<T> {
        self.answer.recv().ok()
    }
}

impl<T> Drop for Job<T> {
    fn drop(&mut self) {
        // A job nobody waits for any more stops.
        self.cancel.store(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vyron_platform_core::{By, Changes, What};

    fn project() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vyron-project-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src/deep")).unwrap();
        std::fs::create_dir_all(dir.join("target")).unwrap();
        std::fs::write(dir.join("src/main.rs"), "fn main() {\n    hello();\n}\n").unwrap();
        std::fs::write(dir.join("src/deep/lib.rs"), "pub fn hello() {}\n// Hello\n").unwrap();
        std::fs::write(dir.join("target/out.rs"), "hello").unwrap();
        std::fs::write(dir.join("logo.png"), b"\x89PNG\0\0hello").unwrap();
        dir
    }

    /// Many files are read at the same time: what is found is in the order
    /// of the files, and stops at the same line, whatever each one took.
    #[test]
    fn many_files_searched_at_once_answer_in_their_order() {
        let dir = std::env::temp_dir().join(format!("vyron-many-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut files = Vec::new();
        for n in 0..1_200 {
            let name = PathBuf::from(format!("{n:04}.txt"));
            let text = format!("needle {n}\nhay\n").repeat(5) + &"hay\n".repeat(n % 7 * 100);
            std::fs::write(dir.join(&name), text).unwrap();
            files.push(name);
        }
        let open = HashMap::from([(files[3].clone(), "a needle not saved".to_owned())]);
        let query = Query::new("NEEDLE");
        let found = search(&dir, &files, &query, &open, &AtomicBool::new(false));
        assert!(found.truncated);
        assert_eq!(found.lines, MAX_RESULTS);
        let kept: usize = found.files.iter().map(|f| f.lines.len()).sum();
        assert_eq!(kept, MAX_RESULTS);
        let paths: Vec<_> = found.files.iter().map(|f| f.path.clone()).collect();
        assert_eq!(paths, files[..paths.len()]);
        assert_eq!(found.files[3].lines[0].text, "a needle not saved");
        assert_eq!(found.files[9].lines[4].text, "needle 9");
        // All of them, when there is room.
        let found = search(
            &dir,
            &files,
            &Query::new("needle 77"),
            &open,
            &AtomicBool::new(false),
        );
        assert_eq!(
            (found.files.len(), found.lines, found.truncated),
            (11, 55, false)
        );
        // Stopped, it reads nothing more.
        let found = search(&dir, &files, &query, &open, &AtomicBool::new(true));
        assert_eq!(found, Found::default());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn lists_and_searches_the_project() {
        let dir = project();
        let exclude = Exclude::new(&["target"]);
        let stop = AtomicBool::new(false);
        let (files, cut) = list_files(&dir, &exclude, &stop);
        assert!(!cut);
        assert_eq!(
            files,
            [
                PathBuf::from("logo.png"),
                PathBuf::from("src/deep/lib.rs"),
                PathBuf::from("src/main.rs")
            ]
        );
        let found = search(&dir, &files, &Query::new("hello"), &HashMap::new(), &stop);
        assert_eq!(found.lines, 3, "{found:?}");
        assert_eq!(found.files[0].path, PathBuf::from("src/deep/lib.rs"));
        assert_eq!(found.files[0].lines[1].text, "// Hello");
        assert_eq!(found.files[1].lines[0].line, 1);
        assert_eq!(
            found.files[1].lines[0].text, "hello();",
            "without its indentation"
        );
        assert_eq!(found.files[1].lines[0].ranges, vec![0..5]);
        assert_eq!(found.files[1].lines[0].column, 4);
        // An open file is searched as it is in the editor.
        let open = HashMap::from([(PathBuf::from("src/main.rs"), "fn main() {}\n".to_owned())]);
        let found = search(&dir, &files, &Query::new("hello"), &open, &stop);
        assert_eq!(found.lines, 2, "{found:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_long_line_is_shown_around_its_match() {
        let line = format!("{}needle{}", "a".repeat(500), "b".repeat(500));
        let found = search_text(&line, &Query::new("needle").ready(), 10);
        assert_eq!(found[0].column, 500);
        assert_eq!(found[0].ranges, vec![17..23]);
        assert!(found[0].text.starts_with("…aaa"));
        assert!(found[0].text.chars().count() <= MAX_LINE + 1);
    }

    #[test]
    fn matches_are_replaced_on_disk() {
        let dir = std::env::temp_dir().join(format!("vyron-replace-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.rs"), "fn old() {}\r\nold();\r\n").unwrap();
        std::fs::write(dir.join("b.txt"), "nothing\n").unwrap();
        let files = [
            PathBuf::from("a.rs"),
            PathBuf::from("b.txt"),
            PathBuf::from("gone"),
        ];
        let query = Query {
            text: r"\bold\b".into(),
            regex: true,
            ..Query::default()
        };
        let stop = AtomicBool::new(false);
        let mut door = Door::of_project(&dir, By::Tool, None);
        let done = replace(&mut door, &dir, &files, &query, "new", &stop);
        let told = door.close();
        let written = dir.canonicalize().unwrap().join("a.rs");
        assert_eq!(told, Changes::one(By::Tool, written, What::Written));
        assert_eq!((done.files, done.matches), (1, 2));
        assert_eq!(done.failed.len(), 1, "the missing file");
        assert_eq!(
            std::fs::read_to_string(dir.join("a.rs")).unwrap(),
            "fn new() {}\r\nnew();\r\n",
            "the line endings are kept"
        );
        assert_eq!(
            std::fs::read_to_string(dir.join("b.txt")).unwrap(),
            "nothing\n"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_job_answers_once() {
        let job = Job::start(|_| 6 * 7, || {});
        assert_eq!(job.wait(), Some(42));
    }
}
