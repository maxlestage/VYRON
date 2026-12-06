//! What the agent does in the project: list, read, search, edit, write and
//! delete files, run a command. Every path stays in the project, and every
//! file is kept as it was before its first change, to be undone.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use vyron_core::search::Query;
use vyron_filesystem::text::{decode, encode};
use vyron_filesystem::{Encoding, Exclude, LineEnding, write_atomic};

/// The largest file read, in bytes.
const MAX_READ: u64 = 4 * 1024 * 1024;
/// The most lines a read gives, when no range is asked.
const READ_LINES: usize = 400;
/// The most characters a read gives.
const READ_CHARS: usize = 24_000;
/// The most lines a search gives.
const SEARCH_HITS: usize = 80;
/// The most entries a listing gives.
const LIST_ENTRIES: usize = 300;
/// The most characters of what a command printed.
const OUTPUT_CHARS: usize = 10_000;

/// A file the agent changed: as it was before.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    /// The file, relative to the root of the project, with `/`.
    pub path: String,
    /// Its bytes before the first change; none if the agent made it.
    pub before: Option<Vec<u8>>,
}

impl Change {
    /// Its text before the first change.
    pub fn before_text(&self) -> Option<String> {
        self.before
            .as_deref()
            .map(|b| decode(b).map_or_else(|_| String::new(), |d| d.text))
    }
}

/// Puts a file back as it was before the agent: its bytes, or no file if
/// the agent made it.
pub fn revert(root: &Path, change: &Change) -> std::io::Result<()> {
    let path = root.join(&change.path);
    match &change.before {
        Some(bytes) => {
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            write_atomic(&path, bytes)
        }
        None => match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        },
    }
}

/// The project, as the agent sees it.
pub struct Workspace {
    root: PathBuf,
    exclude: Exclude,
    /// The files changed, as they were: in the order of their first change.
    originals: BTreeMap<String, (usize, Option<Vec<u8>>)>,
}

impl Workspace {
    /// The project at `root`; `exclude` names what is never looked into.
    pub fn new(root: &Path, exclude: &[String]) -> Workspace {
        let mut names: Vec<String> = exclude.to_vec();
        for n in [".git", "target", "node_modules", ".hg", ".svn"] {
            if !names.iter().any(|e| e == n) {
                names.push(n.to_owned());
            }
        }
        Workspace {
            root: root.canonicalize().unwrap_or_else(|_| root.to_path_buf()),
            exclude: Exclude::new(&names),
            originals: BTreeMap::new(),
        }
    }

    /// The root of the project.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The files changed, as they were before, in the order they changed.
    pub fn changes(&self) -> Vec<Change> {
        let mut list: Vec<_> = self.originals.iter().collect();
        list.sort_by_key(|(_, (order, _))| *order);
        list.into_iter()
            .map(|(path, (_, before))| Change {
                path: path.clone(),
                before: before.clone(),
            })
            .collect()
    }

    /// A path of the project, from what the model wrote: the file, and its
    /// path relative to the root with `/`.
    pub fn resolve(&self, path: &str) -> Result<(PathBuf, String), String> {
        let path = path.trim().trim_matches(['"', '\'', '`']);
        let given = Path::new(path);
        let relative = if given.is_absolute() {
            given
                .strip_prefix(&self.root)
                .map_err(|_| {
                    format!("{path} is outside the project: give a path relative to its root")
                })?
                .to_path_buf()
        } else {
            given.to_path_buf()
        };
        let mut parts: Vec<String> = Vec::new();
        for c in relative.components() {
            match c {
                Component::Normal(p) => parts.push(p.to_string_lossy().into_owned()),
                Component::CurDir => {}
                Component::ParentDir => {
                    if parts.pop().is_none() {
                        return Err(format!("{path} is outside the project"));
                    }
                }
                _ => return Err(format!("{path} is outside the project")),
            }
        }
        if parts.iter().any(|p| p == ".git") {
            return Err("the .git folder is not for the agent".into());
        }
        let full = parts.iter().fold(self.root.clone(), |p, part| p.join(part));
        // A link must not lead out of the project.
        let mut existing = full.as_path();
        while !existing.exists() {
            match existing.parent() {
                Some(p) => existing = p,
                None => break,
            }
        }
        if let Ok(real) = existing.canonicalize()
            && !real.starts_with(&self.root)
        {
            return Err(format!("{path} leads outside the project"));
        }
        Ok((full, parts.join("/")))
    }

    /// The files and folders under a folder, to a depth.
    pub fn list(&self, path: &str, depth: usize) -> Result<String, String> {
        let (dir, rel) = self.resolve(if path.trim().is_empty() { "." } else { path })?;
        if !dir.is_dir() {
            return Err(format!("{} is not a folder", show(&rel)));
        }
        let mut out = Vec::new();
        let mut cut = false;
        self.walk(&dir, 0, depth.clamp(1, 6), &mut out, &mut cut);
        if out.is_empty() {
            return Ok(format!("{} is empty", show(&rel)));
        }
        let mut text = out.join("\n");
        if cut {
            text.push_str(&format!(
                "\n… (more than {LIST_ENTRIES} entries: list a folder inside)"
            ));
        }
        Ok(text)
    }

    fn walk(&self, dir: &Path, level: usize, depth: usize, out: &mut Vec<String>, cut: &mut bool) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        let mut entries: Vec<_> = entries.filter_map(Result::ok).collect();
        entries.sort_by_key(|e| (!e.path().is_dir(), e.file_name()));
        for e in entries {
            if out.len() >= LIST_ENTRIES {
                *cut = true;
                return;
            }
            let name = e.file_name().to_string_lossy().into_owned();
            if self.exclude.matches(&name) {
                continue;
            }
            let indent = "  ".repeat(level);
            let Ok(kind) = e.file_type() else { continue };
            if kind.is_dir() {
                out.push(format!("{indent}{name}/"));
                if level + 1 < depth {
                    self.walk(&e.path(), level + 1, depth, out, cut);
                }
            } else {
                let size = e.metadata().map(|m| m.len()).unwrap_or(0);
                out.push(format!("{indent}{name}  ({})", size_of(size)));
            }
        }
    }

    /// The text of a file, and how it is written.
    fn read_text(&self, full: &Path, rel: &str) -> Result<(String, Encoding, LineEnding), String> {
        let meta = std::fs::metadata(full).map_err(|_| format!("{} does not exist", show(rel)))?;
        if meta.is_dir() {
            return Err(format!("{} is a folder: list it", show(rel)));
        }
        if meta.len() > MAX_READ {
            return Err(format!(
                "{} is too large to read ({})",
                show(rel),
                size_of(meta.len())
            ));
        }
        let bytes = std::fs::read(full).map_err(|e| e.to_string())?;
        let decoded = decode(&bytes).map_err(|_| format!("{} is not text", show(rel)))?;
        Ok((decoded.text, decoded.encoding, decoded.line_ending))
    }

    /// The lines of a file, numbered from 1.
    pub fn read(
        &self,
        path: &str,
        start: Option<usize>,
        end: Option<usize>,
    ) -> Result<(String, (usize, usize)), String> {
        let (full, rel) = self.resolve(path)?;
        let (text, ..) = self.read_text(&full, &rel)?;
        let lines: Vec<&str> = text.lines().collect();
        let total = lines.len();
        if total == 0 {
            return Ok((format!("{} is empty", show(&rel)), (0, 0)));
        }
        let first = start.unwrap_or(1).clamp(1, total);
        let last = end.unwrap_or(first + READ_LINES - 1).clamp(first, total);
        let width = last.to_string().len();
        let mut out = String::new();
        let mut shown = first - 1;
        for (i, line) in lines[first - 1..last].iter().enumerate() {
            let row = format!("{:>width$}  {line}\n", first + i);
            if out.len() + row.len() > READ_CHARS {
                break;
            }
            out.push_str(&row);
            shown = first + i;
        }
        if shown < total || first > 1 {
            out.push_str(&format!(
                "({}: lines {first}–{shown} of {total}; give start and end for others)\n",
                show(&rel)
            ));
        }
        Ok((out, (first, shown)))
    }

    /// The lines of the project that hold a text.
    pub fn search(
        &self,
        query: &str,
        path: &str,
        regex: bool,
        cancel: &AtomicBool,
    ) -> Result<String, String> {
        if query.trim().is_empty() {
            return Err("the query is empty".into());
        }
        let (dir, _) = self.resolve(if path.trim().is_empty() { "." } else { path })?;
        let mut q = Query::new(query);
        q.regex = regex;
        if let Some(e) = q.error() {
            return Err(format!("the regular expression is wrong: {e}"));
        }
        let files = if dir.is_file() {
            vec![PathBuf::new()]
        } else {
            vyron_filesystem::project::list_files(&dir, &self.exclude, cancel).0
        };
        let mut out = Vec::new();
        let mut count = 0;
        for f in files {
            let full = if f.as_os_str().is_empty() {
                dir.clone()
            } else {
                dir.join(&f)
            };
            let Ok(meta) = std::fs::metadata(&full) else {
                continue;
            };
            if meta.len() > MAX_READ {
                continue;
            }
            let Ok(bytes) = std::fs::read(&full) else {
                continue;
            };
            let Ok(decoded) = decode(&bytes) else {
                continue;
            };
            let rel = full
                .strip_prefix(&self.root)
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .unwrap_or_default();
            for m in vyron_filesystem::project::search_text(&decoded.text, &q, SEARCH_HITS) {
                count += 1;
                if out.len() < SEARCH_HITS {
                    out.push(format!("{rel}:{}: {}", m.line + 1, m.text.trim()));
                }
            }
        }
        if out.is_empty() {
            return Ok(format!("No line holds {query:?}."));
        }
        let mut text = out.join("\n");
        if count > out.len() {
            text.push_str(&format!("\n… ({count} lines in all: search more narrowly)"));
        }
        Ok(text)
    }

    /// Keeps a file as it is, before its first change.
    fn keep(&mut self, full: &Path, rel: &str) {
        if !self.originals.contains_key(rel) {
            let before = std::fs::read(full).ok();
            let order = self.originals.len();
            self.originals.insert(rel.to_owned(), (order, before));
        }
    }

    /// Writes a whole file. Whether it is new.
    pub fn write(&mut self, path: &str, content: &str) -> Result<(String, bool), String> {
        let (full, rel) = self.resolve(path)?;
        if full.is_dir() {
            return Err(format!("{} is a folder", show(&rel)));
        }
        let (encoding, ending) = match self.read_text(&full, &rel) {
            Ok((_, encoding, ending)) => (encoding, ending),
            Err(_) => (Encoding::Utf8, LineEnding::Lf),
        };
        let new = !full.exists();
        self.keep(&full, &rel);
        if let Some(dir) = full.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let text = content.replace("\r\n", "\n");
        write_atomic(&full, &encode(&text, encoding, ending)).map_err(|e| e.to_string())?;
        let lines = text.lines().count();
        Ok((
            format!(
                "{} {} ({lines} lines).",
                if new { "Created" } else { "Wrote" },
                show(&rel)
            ),
            new,
        ))
    }

    /// Replaces a text that is once in a file (or every time, if asked).
    pub fn edit(&mut self, path: &str, old: &str, new: &str, all: bool) -> Result<String, String> {
        let (full, rel) = self.resolve(path)?;
        let (text, encoding, ending) = self.read_text(&full, &rel)?;
        let old = old.replace("\r\n", "\n");
        let new = new.replace("\r\n", "\n");
        if old.is_empty() {
            return Err("old is empty: give the exact text to replace, or use write_file".into());
        }
        let count = text.matches(&old).count();
        let changed = match count {
            0 => {
                // The same lines, but for the spaces at their ends.
                let Some(range) = loose_find(&text, &old) else {
                    return Err(format!(
                        "old was not found in {}: read the file again, and copy the text exactly, without the line numbers",
                        show(&rel)
                    ));
                };
                let mut t = text.clone();
                t.replace_range(range, &new);
                t
            }
            1 => text.replacen(&old, &new, 1),
            _ if all => text.replace(&old, &new),
            n => {
                return Err(format!(
                    "old is {n} times in {}: give more lines around it to make it unique, or \"all\": true",
                    show(&rel)
                ));
            }
        };
        if changed == text {
            return Ok(format!(
                "{} is unchanged: old and new are the same.",
                show(&rel)
            ));
        }
        self.keep(&full, &rel);
        write_atomic(&full, &encode(&changed, encoding, ending)).map_err(|e| e.to_string())?;
        let (added, removed) = counts(&text, &changed);
        Ok(format!("Edited {}: +{added} −{removed} lines.", show(&rel)))
    }

    /// Deletes a file.
    pub fn delete(&mut self, path: &str) -> Result<String, String> {
        let (full, rel) = self.resolve(path)?;
        if full.is_dir() {
            return Err(format!(
                "{} is a folder: only files are deleted",
                show(&rel)
            ));
        }
        if !full.exists() {
            return Err(format!("{} does not exist", show(&rel)));
        }
        self.keep(&full, &rel);
        std::fs::remove_file(&full).map_err(|e| e.to_string())?;
        Ok(format!("Deleted {}.", show(&rel)))
    }

    /// Runs a command at the root, for `limit` at most: what it printed,
    /// and how it ended.
    pub fn run(&self, command: &str, limit: Duration, cancel: &AtomicBool) -> String {
        let mut cmd = if cfg!(windows) {
            let mut c = Command::new("cmd");
            c.args(["/C", command]);
            c
        } else {
            let mut c = Command::new("sh");
            c.args(["-c", command]);
            c
        };
        cmd.current_dir(&self.root)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .env("CI", "1")
            .env("NO_COLOR", "1")
            .env("TERM", "dumb")
            .env("PAGER", "cat")
            .env("GIT_PAGER", "cat")
            .env("GIT_TERMINAL_PROMPT", "0");
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            cmd.process_group(0);
        }
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => return format!("The command could not start: {e}"),
        };
        let output = Arc::new(Mutex::new(Vec::new()));
        let mut readers = Vec::new();
        if let Some(out) = child.stdout.take() {
            readers.push(pipe(out, output.clone()));
        }
        if let Some(err) = child.stderr.take() {
            readers.push(pipe(err, output.clone()));
        }
        let start = Instant::now();
        let ended = loop {
            match child.try_wait() {
                Ok(Some(status)) => break Ok(status),
                Ok(None) => {}
                Err(e) => break Err(e.to_string()),
            }
            if cancel.load(Ordering::Relaxed) {
                stop(&mut child);
                break Err("Stopped.".into());
            }
            if start.elapsed() > limit {
                stop(&mut child);
                break Err(format!(
                    "Stopped after {} s, the limit: a command must end by itself.",
                    limit.as_secs()
                ));
            }
            std::thread::sleep(Duration::from_millis(30));
        };
        for r in readers {
            let _ = r.join();
        }
        let bytes = output.lock().map(|b| b.clone()).unwrap_or_default();
        let printed = shorten(&plain(&String::from_utf8_lossy(&bytes)), OUTPUT_CHARS);
        let head = match ended {
            Ok(status) => match status.code() {
                Some(0) => "Exit code 0 (success).".to_owned(),
                Some(code) => format!("Exit code {code} (failure)."),
                None => "Ended by a signal.".to_owned(),
            },
            Err(e) => e,
        };
        if printed.trim().is_empty() {
            format!("{head}\nIt printed nothing.")
        } else {
            format!("{head}\n{printed}")
        }
    }
}

/// Reads a pipe into the output, on a thread.
fn pipe(
    mut from: impl Read + Send + 'static,
    into: Arc<Mutex<Vec<u8>>>,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let mut buf = [0u8; 8192];
        while let Ok(n) = from.read(&mut buf) {
            if n == 0 {
                break;
            }
            if let Ok(mut all) = into.lock() {
                // A command that prints without end is not kept whole.
                if all.len() < 4 * 1024 * 1024 {
                    all.extend_from_slice(&buf[..n]);
                }
            }
        }
    })
}

/// Stops a command and what it started.
fn stop(child: &mut std::process::Child) {
    #[cfg(unix)]
    {
        let _ = Command::new("kill")
            .args(["-s", "KILL", "--", &format!("-{}", child.id())])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// A text without the escape sequences of terminals.
fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            if chars.peek() == Some(&'[') {
                chars.next();
                for c in chars.by_ref() {
                    if c.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
            continue;
        }
        if c == '\r' {
            continue;
        }
        out.push(c);
    }
    out
}

/// A text of at most `max` characters: its start and, mostly, its end.
pub fn shorten(text: &str, max: usize) -> String {
    let count = text.chars().count();
    if count <= max {
        return text.to_owned();
    }
    let head = max * 3 / 10;
    let tail = max - head;
    let start: String = text.chars().take(head).collect();
    let end: String = text.chars().skip(count - tail).collect();
    format!("{start}\n… ({} characters left out) …\n{end}", count - max)
}

/// Where the lines of `old` are in `text`, the spaces at the ends of lines
/// aside: the byte range, if they are there once.
fn loose_find(text: &str, old: &str) -> Option<std::ops::Range<usize>> {
    let wanted: Vec<&str> = old.trim_matches('\n').lines().map(str::trim_end).collect();
    if wanted.is_empty() {
        return None;
    }
    let mut starts = Vec::new();
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        starts.push((at, line));
        at += line.len();
    }
    let mut found = None;
    for i in 0..starts.len() {
        if i + wanted.len() > starts.len() {
            break;
        }
        let same = wanted
            .iter()
            .enumerate()
            .all(|(k, w)| starts[i + k].1.trim_end() == *w);
        if same {
            if found.is_some() {
                return None;
            }
            let (from, _) = starts[i];
            let (last, line) = starts[i + wanted.len() - 1];
            let end = if old.ends_with('\n') {
                last + line.len()
            } else {
                last + line.trim_end_matches(['\n', '\r']).len()
            };
            found = Some(from..end);
        }
    }
    found
}

/// How many lines were added and removed: the common start and end set
/// aside, by the longest common subsequence of the rest.
pub fn counts(before: &str, after: &str) -> (usize, usize) {
    let old: Vec<&str> = before.lines().collect();
    let new: Vec<&str> = after.lines().collect();
    let start = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let end = old[start..]
        .iter()
        .rev()
        .zip(new[start..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let a = &old[start..old.len() - end];
    let b = &new[start..new.len() - end];
    if a.len() * b.len() > 4_000_000 {
        return (b.len(), a.len());
    }
    let mut row = vec![0usize; b.len() + 1];
    for x in a {
        let mut prev = 0;
        for (j, y) in b.iter().enumerate() {
            let keep = row[j + 1];
            row[j + 1] = if x == y {
                prev + 1
            } else {
                row[j + 1].max(row[j])
            };
            prev = keep;
        }
    }
    let common = row[b.len()];
    (b.len() - common, a.len() - common)
}

/// A path for the model: `.` for the root.
fn show(rel: &str) -> &str {
    if rel.is_empty() { "." } else { rel }
}

/// A size, for a person.
fn size_of(bytes: u64) -> String {
    match bytes {
        b if b < 1024 => format!("{b} B"),
        b if b < 1024 * 1024 => format!("{:.1} KB", b as f64 / 1024.0),
        b => format!("{:.1} MB", b as f64 / 1024.0 / 1024.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project() -> (PathBuf, Workspace) {
        let dir = std::env::temp_dir().join(format!(
            "vyron-agent-tools-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::create_dir_all(dir.join("target/debug")).unwrap();
        std::fs::write(
            dir.join("src/main.rs"),
            "fn main() {\n    let x = 1;   \n    println!(\"{x}\");\n}\n",
        )
        .unwrap();
        std::fs::write(dir.join("target/debug/out"), "built").unwrap();
        std::fs::write(dir.join("README.md"), "# Demo\r\nA demo.\r\n").unwrap();
        let ws = Workspace::new(&dir, &[]);
        (dir, ws)
    }

    #[test]
    fn paths_stay_in_the_project() {
        let (dir, ws) = project();
        assert_eq!(ws.resolve("./src/../src/main.rs").unwrap().1, "src/main.rs");
        assert!(ws.resolve("../outside").is_err());
        assert!(ws.resolve("/etc/passwd").is_err());
        assert!(ws.resolve(".git/config").is_err());
        let inside = dir.canonicalize().unwrap().join("src/main.rs");
        assert_eq!(
            ws.resolve(&inside.to_string_lossy()).unwrap().1,
            "src/main.rs"
        );
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("/tmp", dir.join("link")).unwrap();
            assert!(ws.resolve("link/x").is_err());
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_project_is_listed_read_and_searched() {
        let (dir, ws) = project();
        let list = ws.list(".", 2).unwrap();
        assert!(list.contains("src/\n  main.rs"), "{list}");
        assert!(!list.contains("target"), "{list}");
        let (text, range) = ws.read("src/main.rs", Some(2), Some(3)).unwrap();
        assert!(text.starts_with("2      let x = 1;"), "{text}");
        assert!(text.contains("lines 2–3 of 4"), "{text}");
        assert_eq!(range, (2, 3));
        let found = ws
            .search("println", ".", false, &AtomicBool::new(false))
            .unwrap();
        assert_eq!(found, "src/main.rs:3: println!(\"{x}\");");
        assert!(
            ws.search("built", ".", false, &AtomicBool::new(false))
                .unwrap()
                .starts_with("No line")
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn changes_are_kept_and_undone() {
        let (dir, mut ws) = project();
        // The spaces at the end of a line do not stop an edit.
        let said = ws
            .edit("src/main.rs", "    let x = 1;\n", "    let x = 2;\n", false)
            .unwrap();
        assert_eq!(said, "Edited src/main.rs: +1 −1 lines.");
        assert!(ws.edit("src/main.rs", "nothing", "x", false).is_err());
        ws.edit("src/main.rs", "let x = 2;", "let x = 3;", false)
            .unwrap();
        // The line endings of a file are kept.
        ws.write("README.md", "# Demo\nMore.\n").unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.join("README.md")).unwrap(),
            "# Demo\r\nMore.\r\n"
        );
        let (_, new) = ws.write("src/lib.rs", "pub fn x() {}\n").unwrap();
        assert!(new);
        ws.delete("src/main.rs").unwrap();
        let changes = ws.changes();
        let paths: Vec<&str> = changes.iter().map(|c| c.path.as_str()).collect();
        assert_eq!(paths, ["src/main.rs", "README.md", "src/lib.rs"]);
        assert!(changes[0].before_text().unwrap().contains("let x = 1;"));
        for c in &changes {
            revert(&dir, c).unwrap();
        }
        assert!(
            std::fs::read_to_string(dir.join("src/main.rs"))
                .unwrap()
                .contains("let x = 1;   \n")
        );
        assert_eq!(
            std::fs::read_to_string(dir.join("README.md")).unwrap(),
            "# Demo\r\nA demo.\r\n"
        );
        assert!(!dir.join("src/lib.rs").exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_command_runs_and_is_stopped_at_its_limit() {
        let (dir, ws) = project();
        let cancel = AtomicBool::new(false);
        let out = ws.run(
            "echo hello && echo oops 1>&2 && exit 3",
            Duration::from_secs(10),
            &cancel,
        );
        assert!(out.starts_with("Exit code 3 (failure)."), "{out}");
        assert!(out.contains("hello") && out.contains("oops"), "{out}");
        if cfg!(unix) {
            let start = Instant::now();
            let out = ws.run("sleep 30", Duration::from_millis(300), &cancel);
            assert!(out.starts_with("Stopped after"), "{out}");
            assert!(start.elapsed() < Duration::from_secs(5));
        }
        assert_eq!(shorten("abcdefghij", 20), "abcdefghij");
        assert!(shorten(&"x".repeat(100), 10).contains("90 characters left out"));
        let _ = std::fs::remove_dir_all(dir);
    }
}
