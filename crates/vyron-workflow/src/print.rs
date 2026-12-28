//! What a step reads and makes, as one short text that changes with them: a
//! step that passed is not done again while its text is the same.
//!
//! In doubt there is no text, and the step is done again.

use crate::file::{Act, Step};
use crate::run::With;
use sha2::{Digest, Sha256};
use std::fs::{DirEntry, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// The most files looked at for a step, and the most bytes: past that, to do
/// it again costs less.
const MOST_FILES: usize = 100_000;
const MOST_BYTES: u64 = 4 * 1024 * 1024 * 1024;

/// Folders nobody means: what Git keeps, and what Python makes again from the
/// files beside it whenever it runs.
const NOBODYS: [&str; 2] = [".git", "__pycache__"];

/// The files a step names, from the root of the project.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Files {
    /// As they are written.
    written: Vec<String>,
}

impl Files {
    /// Whether this can name files of the project: nothing outside of it, and
    /// written the same on every system.
    pub fn is_one(text: &str) -> bool {
        let path = text.strip_prefix('!').unwrap_or(text);
        let path = path.strip_suffix('/').unwrap_or(path);
        let part = |part: &str| !part.is_empty() && part != "..";
        path.split('/').all(part) && !path.contains(['\\', ':', '\0'])
    }

    /// Those named by these texts, each checked by [`Files::is_one`].
    pub fn new(written: Vec<String>) -> Files {
        Files { written }
    }

    /// Whether it names none.
    pub fn is_empty(&self) -> bool {
        self.written.is_empty()
    }

    /// Whether this file of the project, given from its root, has one of these
    /// names.
    pub(crate) fn holds(&self, file: &str) -> bool {
        let parts: Vec<String> = file
            .trim_end_matches('/')
            .split('/')
            .map(str::to_owned)
            .collect();
        let names = self.names();
        let is = |list: &[Vec<&str>]| list.iter().any(|name| goes(name, &parts) == Goes::There);
        is(&names.these) && !is(&names.but)
    }

    /// As they are written.
    pub fn written(&self) -> &[String] {
        &self.written
    }

    fn names(&self) -> Names<'_> {
        let mut names = Names::default();
        for text in &self.written {
            let (list, text) = match text.strip_prefix('!') {
                Some(text) => (&mut names.but, text),
                None => (&mut names.these, text.as_str()),
            };
            let text = text.strip_suffix('/').unwrap_or(text);
            let parts: Vec<&str> = text.split('/').filter(|part| *part != ".").collect();
            // The whole project.
            list.push(if parts.is_empty() { vec!["**"] } else { parts });
        }
        names
    }
}

/// The names, cut at their `/`.
#[derive(Default)]
struct Names<'a> {
    these: Vec<Vec<&'a str>>,
    but: Vec<Vec<&'a str>>,
}

/// How far a path goes in a name.
#[derive(PartialEq, Eq, PartialOrd, Ord, Clone, Copy)]
enum Goes {
    /// Not the same.
    Apart,
    /// What it names may be further in this folder.
    Towards,
    /// It names this, or a folder this is in.
    There,
}

/// `*` and `?` stand for characters of one name, `**` for any folders.
fn goes(name: &[&str], path: &[String]) -> Goes {
    // The parts of the name that the next part of the path may be.
    let mut at = vec![false; name.len() + 1];
    at[0] = true;
    let over = |at: &mut Vec<bool>| {
        for i in 0..name.len() {
            at[i + 1] |= at[i] && name[i] == "**";
        }
    };
    over(&mut at);
    for part in path {
        let mut next = vec![false; name.len() + 1];
        for i in (0..name.len()).filter(|i| at[*i]) {
            match name[i] {
                "**" => next[i] = true,
                one => next[i + 1] |= like(one, part),
            }
        }
        over(&mut next);
        if next[name.len()] {
            return Goes::There;
        }
        at = next;
    }
    match at.contains(&true) {
        true => Goes::Towards,
        false => Goes::Apart,
    }
}

/// Whether a name of a file or a folder is like this one, with `*` and `?`.
fn like(one: &str, name: &str) -> bool {
    let (one, name): (Vec<char>, Vec<char>) = (one.chars().collect(), name.chars().collect());
    let (mut o, mut n) = (0, 0);
    // The last star, and how far the name was then.
    let mut star = None;
    while n < name.len() {
        match one.get(o) {
            Some('*') => {
                star = Some((o, n));
                o += 1;
            }
            Some(c) if *c == '?' || *c == name[n] => (o, n) = (o + 1, n + 1),
            _ => match star {
                Some((at, from)) => {
                    star = Some((at, from + 1));
                    (o, n) = (at + 1, from + 1);
                }
                None => return false,
            },
        }
    }
    one[o..].iter().all(|c| *c == '*')
}

/// Why nobody knows whether a step has to be done again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Doubt {
    /// Nothing has this name.
    Nothing(String),
    /// This cannot be read, or is no plain file: a link may lead anywhere.
    Unread(PathBuf),
    /// There are too many files, or they are too large.
    TooMuch,
    /// Its files changed while it ran.
    Moved,
}

/// What a step read and what it made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Print {
    pub(crate) read: String,
    pub(crate) made: String,
}

/// What a step will read: its files, its command, and where that one looks
/// for its programs. None for a step that names no files, or once `stop` is
/// set.
pub(crate) fn read(step: &Step, with: &With, stop: &AtomicBool) -> Option<Result<String, Doubt>> {
    if step.files.is_empty() {
        return None;
    }
    let (command, extension) = match &step.act {
        Act::Command(command) => (command, None),
        // As it is now: another version may find more.
        Act::Extension(command) => (command, Some(with.checks?.print(command)?)),
        Act::Check(_) => return None,
    };
    let mut sum = Sum::new("read");
    sum.adds(std::env::consts::OS.as_bytes());
    sum.adds(std::env::consts::ARCH.as_bytes());
    sum.adds(
        std::env::var_os("PATH")
            .unwrap_or_default()
            .as_encoded_bytes(),
    );
    // Another place has other programs.
    if let Some(room) = &with.room {
        sum.adds(b"room");
        sum.adds(room.name().as_bytes());
    }
    sum.adds(command.as_bytes());
    if let Some(extension) = extension {
        sum.adds(b"extension");
        sum.adds(extension.as_bytes());
    }
    for text in step.files.written.iter().chain(&step.makes.written) {
        sum.adds(text.as_bytes());
    }
    for text in &step.keep.written {
        sum.adds(b"keep");
        sum.adds(text.as_bytes());
    }
    // Behind a wall or not, it does not do the same work.
    if let Some(inside) = &step.inside {
        sum.adds(&[u8::from(inside.internet)]);
        for text in &inside.writes {
            sum.adds(text.as_bytes());
        }
    }
    // What it makes is not what it reads, even in the same folder.
    let mut names = step.files.names();
    names.but.extend(step.makes.names().these);
    names.but.extend(step.keep.names().these);
    look(sum, &names, &step.files, with.root, stop).transpose()
}

/// What a step made, as it is on the disk; nothing for one that names none.
/// None once `stop` is set.
pub(crate) fn made(step: &Step, root: &Path, stop: &AtomicBool) -> Option<Result<String, Doubt>> {
    let mut all = String::new();
    for files in [&step.makes, &step.keep] {
        if files.is_empty() {
            continue;
        }
        let sum = Sum::new("made");
        match look(sum, &files.names(), files, root, stop).transpose()? {
            Ok(made) => all.push_str(&made),
            Err(doubt) => return Some(Err(doubt)),
        }
    }
    Some(Ok(all))
}

/// The files a step gives to an extension, in their order. None once `stop` is
/// set.
pub(crate) fn given(
    step: &Step,
    root: &Path,
    stop: &AtomicBool,
) -> Option<Result<Vec<PathBuf>, Doubt>> {
    found(&step.files.names(), &step.files, root, stop).transpose()
}

/// The files a step keeps, in their order. None once `stop` is set.
pub(crate) fn kept(
    step: &Step,
    root: &Path,
    stop: &AtomicBool,
) -> Option<Result<Vec<PathBuf>, Doubt>> {
    found(&step.keep.names(), &step.keep, root, stop).transpose()
}

/// The files with these names, in their order: each name has one.
fn found(
    names: &Names,
    files: &Files,
    root: &Path,
    stop: &AtomicBool,
) -> Result<Option<Vec<PathBuf>>, Doubt> {
    let mut walk = Walk {
        root,
        names,
        stop,
        found: Vec::new(),
        named: vec![false; names.these.len()],
    };
    if !walk.goes_in(Path::new(""), &mut Vec::new())? {
        return Ok(None);
    }
    if let Some(at) = walk.named.iter().position(|named| !named) {
        let these = files.written.iter().filter(|text| !text.starts_with('!'));
        return Err(Doubt::Nothing(
            these.into_iter().nth(at).cloned().unwrap_or_default(),
        ));
    }
    let mut found = walk.found;
    found.sort();
    Ok(Some(found))
}

/// Adds the files with these names, in their order.
fn look(
    mut sum: Sum,
    names: &Names,
    files: &Files,
    root: &Path,
    stop: &AtomicBool,
) -> Result<Option<String>, Doubt> {
    let Some(found) = found(names, files, root, stop)? else {
        return Ok(None);
    };
    let mut left = MOST_BYTES;
    for path in found {
        let content = match content(&root.join(&path), &mut left, stop) {
            Ok(Some(content)) => content,
            Ok(None) if stop.load(Ordering::Relaxed) => return Ok(None),
            Ok(None) => return Err(Doubt::TooMuch),
            Err(_) => return Err(Doubt::Unread(path)),
        };
        sum.adds(path.as_os_str().as_encoded_bytes());
        sum.adds(&content);
    }
    Ok(Some(sum.over()))
}

/// The files of a project that have some names.
struct Walk<'a> {
    root: &'a Path,
    names: &'a Names<'a>,
    stop: &'a AtomicBool,
    found: Vec<PathBuf>,
    /// For each name, whether a file has it.
    named: Vec<bool>,
}

impl Walk<'_> {
    /// Goes through a folder; false once it has to stop.
    fn goes_in(&mut self, folder: &Path, parts: &mut Vec<String>) -> Result<bool, Doubt> {
        let unread = |_: io::Error| Doubt::Unread(folder.to_path_buf());
        for entry in std::fs::read_dir(self.root.join(folder)).map_err(unread)? {
            if self.stop.load(Ordering::Relaxed) {
                return Ok(false);
            }
            let entry = entry.map_err(unread)?;
            parts.push(entry.file_name().to_string_lossy().into_owned());
            let goes_on = self.sees(&entry, &folder.join(entry.file_name()), parts);
            parts.pop();
            if !goes_on? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn sees(
        &mut self,
        entry: &DirEntry,
        path: &Path,
        parts: &mut Vec<String>,
    ) -> Result<bool, Doubt> {
        let but = |name: &Vec<&str>| goes(name, parts) == Goes::There;
        let nobodys = parts.last().is_some_and(|name| NOBODYS.contains(&&**name));
        if nobodys || self.names.but.iter().any(but) {
            return Ok(true);
        }
        let how: Vec<Goes> = self.names.these.iter().map(|n| goes(n, parts)).collect();
        let most = how.iter().max().copied().unwrap_or(Goes::Apart);
        if most == Goes::Apart {
            return Ok(true);
        }
        let unread = || Doubt::Unread(path.to_path_buf());
        let kind = entry.file_type().map_err(|_| unread())?;
        if kind.is_dir() {
            return self.goes_in(path, parts);
        }
        if most == Goes::Towards && kind.is_file() {
            return Ok(true);
        }
        if !kind.is_file() {
            return Err(unread());
        }
        for (named, how) in self.named.iter_mut().zip(how) {
            *named |= how == Goes::There;
        }
        if self.found.len() == MOST_FILES {
            return Err(Doubt::TooMuch);
        }
        self.found.push(path.to_path_buf());
        Ok(true)
    }
}

/// What is in a file, and whether it can be run. None once `stop` is set, or
/// when it takes more than what is `left`.
fn content(file: &Path, left: &mut u64, stop: &AtomicBool) -> io::Result<Option<[u8; 32]>> {
    let mut file = File::open(file)?;
    let mut sum = Sha256::new();
    sum.update([u8::from(runs(&file.metadata()?))]);
    let mut some = vec![0; 128 * 1024];
    loop {
        if stop.load(Ordering::Relaxed) {
            return Ok(None);
        }
        let read = match file.read(&mut some) {
            Ok(0) => return Ok(Some(sum.finalize().into())),
            Ok(read) => read,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        let Some(rest) = left.checked_sub(read as u64) else {
            return Ok(None);
        };
        *left = rest;
        sum.update(&some[..read]);
    }
}

#[cfg(unix)]
fn runs(meta: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    meta.permissions().mode() & 0o111 != 0
}

#[cfg(not(unix))]
fn runs(_: &std::fs::Metadata) -> bool {
    false
}

/// Things one after the other, each with its length: none can pass for the
/// end of the one before.
struct Sum(Sha256);

impl Sum {
    fn new(what: &str) -> Sum {
        let mut sum = Sum(Sha256::new());
        // The way it is made: changed with it, nothing kept before counts.
        sum.adds(b"vyron step 1");
        sum.adds(what.as_bytes());
        sum
    }

    fn adds(&mut self, bytes: &[u8]) {
        self.0.update((bytes.len() as u64).to_le_bytes());
        self.0.update(bytes);
    }

    fn over(self) -> String {
        let all = self.0.finalize();
        all.iter().map(|b| format!("{b:02x}")).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn is(name: &str, path: &str) -> Goes {
        let files = Files::new(vec![name.to_owned()]);
        let parts: Vec<String> = path.split('/').map(str::to_owned).collect();
        goes(&files.names().these[0], &parts)
    }

    #[test]
    fn a_name_is_from_the_root_and_a_folder_is_all_it_holds() {
        let there = |name, path| assert!(is(name, path) == Goes::There, "{name} {path}");
        let not = |name, path| assert!(is(name, path) != Goes::There, "{name} {path}");
        for (name, path) in [
            ("src", "src/a/b.rs"),
            ("src/", "src/b.rs"),
            ("./src", "src/b.rs"),
            (".", "src/b.rs"),
            ("**", "b.rs"),
            ("*.toml", "Cargo.toml"),
            ("**/*.toml", "Cargo.toml"),
            ("**/*.toml", "crates/a/Cargo.toml"),
            ("crates/*/src", "crates/a/src/lib.rs"),
            ("crates/**/tests/**/*.rs", "crates/a/b/tests/c/d.rs"),
            ("a?c", "abc"),
            ("*a*b*", "xxaxxbxx"),
        ] {
            there(name, path);
        }
        for (name, path) in [
            ("src", "lib/src/a.rs"),
            ("src", "srcs"),
            ("*.toml", "crates/Cargo.toml"),
            ("crates/*/src", "crates/a/b/src/lib.rs"),
            ("a?c", "ac"),
            ("SRC", "src"),
        ] {
            not(name, path);
        }
        // Not gone through for nothing.
        assert!(is("crates/*/src", "crates/a") == Goes::Towards);
        assert!(is("crates/*/src", "target") == Goes::Apart);
        assert!(is("**/a", "target") == Goes::Towards);
    }

    #[test]
    fn a_name_cannot_lead_out_of_the_project() {
        for good in ["src", "!target", "**/*.rs", ".", "./src/", "a b/é.txt"] {
            assert!(Files::is_one(good), "{good}");
        }
        for bad in [
            "",
            "!",
            "/etc",
            "../key",
            "src/../../key",
            "C:/x",
            "src\\a",
            "a//b",
            "/",
        ] {
            assert!(!Files::is_one(bad), "{bad}");
        }
    }

    /// Many stars do not make it last.
    #[test]
    fn a_name_made_to_be_slow_is_not() {
        let start = std::time::Instant::now();
        let name = ["**"; 60].join("/a/") + "/b";
        let path = ["a"; 400].join("/");
        assert!(is(&name, &path) != Goes::There);
        assert!(!like(&"*a".repeat(200), &("a".repeat(4_000) + "b")));
        assert!(start.elapsed().as_secs() < 5);
    }
}
