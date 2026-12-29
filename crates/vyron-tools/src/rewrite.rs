//! The text files of the project that a tool changes: one that it adds
//! something to, never losing what it held, whatever its encoding and its line
//! endings; or many at once, on a thread.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_core::paths::{name_of, real};
use vyron_filesystem::io::{ReadError, read_bytes};
use vyron_filesystem::text::{Decoded, characters, decode, encode, unwritable};
use vyron_filesystem::{By, Changes, Encoding, LineEnding};
use vyron_panel::host::Host;
use vyron_panel::task::{Ended, Task, Writes};

/// The text that `rewrite_file` would change; none when it cannot be read
/// whole.
pub(crate) fn text_in(path: &Path) -> Option<String> {
    held(path).ok().map(|(read, _)| read.text)
}

/// Writes the file `rel` of the project again, as `change` makes it from what
/// it holds; one that is not there is made. When it cannot be, it is left as
/// it is and the window says why: gives whether it was written.
pub(crate) fn rewrite_file(
    host: &mut dyn Host,
    root: &Path,
    rel: &Path,
    change: impl FnOnce(&str) -> String,
) -> bool {
    let t = host.strings();
    let name = rel.display();
    let path = root.join(rel);
    let real = path.canonicalize().unwrap_or_else(|_| path.clone());
    if host.is_unsaved(&real) {
        host.say(Level::Warn, fill(t.ug_unsaved, &[&name]));
        return false;
    }
    if host.keeps_from_writing(&path) {
        return false;
    }
    let (old, raw) = match held(&path) {
        Ok(held) => held,
        Err(ReadError::Io(why)) => {
            let text = fill(t.file_error, &[&name, &t.plain(&why)]);
            host.say(Level::Error, text);
            return false;
        }
        Err(_) => {
            host.say(Level::Error, fill(t.file_binary, &[&name]));
            return false;
        }
    };
    let new = change(&old.text);
    if let Some(c) = unwritable(&new, old.encoding) {
        let text = fill(t.enc_unwritable, &[&name, &old.encoding, &c]);
        host.say(Level::Error, text);
        return false;
    }
    // Each line has its ending already.
    let new = as_it_ended(&raw, &new, old.line_ending);
    let bytes = encode(&new, old.encoding, LineEnding::Lf);
    match host.write(root, &path, &bytes) {
        Ok(()) => true,
        Err(e) => {
            let text = fill(t.save_error, &[&name, &t.plain(&e.to_string())]);
            host.say(Level::Error, text);
            false
        }
    }
}

/// Many files of the project that a tool changes, on a thread: the window stays
/// free. A project that is left meanwhile has them all: half would be worse.
pub(crate) struct Rewriting {
    root: PathBuf,
    /// The files left alone before it started, and why.
    left: Vec<String>,
    /// How many files were written, once it is over.
    written: usize,
    job: Task<(Rewritten, Changes)>,
}

/// What a thread changed.
#[derive(Default)]
struct Rewritten {
    /// The places changed, and the files they are in.
    places: usize,
    files: usize,
    /// The files that could not be written, and why.
    failed: Vec<(PathBuf, String)>,
}

impl Rewriting {
    /// Changes the places given of each file, by its path in the project, as
    /// `change` does: it gives the new text, and how many it changed. The
    /// files open with changes not saved are left alone.
    pub(crate) fn start<P: Send + 'static>(
        host: &mut dyn Host,
        root: &Path,
        mut files: BTreeMap<PathBuf, Vec<P>>,
        change: impl Fn(&str, &[P]) -> (String, usize) + Send + 'static,
    ) -> Rewriting {
        let t = host.strings();
        let mut left = Vec::new();
        files.retain(|rel, _| {
            let unsaved = host.is_unsaved(&real(&root.join(rel)));
            if unsaved {
                left.push(fill(t.ug_unsaved, &[&rel.display()]));
            }
            !unsaved
        });
        let mut door = host.door(root).in_batch();
        let base = root.to_path_buf();
        let writes = Writes::begin_in(root);
        let job = Task::spawn("vyron-rewrite", &host.repaint(), move |_| {
            let _writes = writes;
            let mut done = Rewritten::default();
            for (rel, places) in files {
                let path = base.join(&rel);
                let Ok(text) = std::fs::read_to_string(&path) else {
                    continue;
                };
                let (new, count) = change(&text, &places);
                if count == 0 {
                    continue;
                }
                match door.write(&path, new.as_bytes(), None) {
                    Ok(()) => {
                        done.places += count;
                        done.files += 1;
                    }
                    Err(e) => done.failed.push((rel, e.to_string())),
                }
            }
            (done, door.close())
        });
        Rewriting {
            root: root.to_path_buf(),
            left,
            written: 0,
            job,
        }
    }

    /// How many files were written, once it is over.
    pub(crate) fn written(&self) -> usize {
        self.written
    }

    /// Once it is over, tells what was written and says it, in the words of
    /// `said` for the places and the files; `title` is the name of the tool.
    /// Gives whether it is over.
    pub(crate) fn is_over(
        &mut self,
        host: &mut dyn Host,
        title: &str,
        said: impl Fn(usize, usize) -> String,
    ) -> bool {
        let t = host.strings();
        let (done, told) = match self.job.poll() {
            None => return false,
            Some(Ended::Done(done)) => done,
            // Nobody knows which it wrote before it stopped.
            Some(Ended::Lost) => {
                host.changed(Changes::anything_in(By::Tool, real(&self.root)));
                host.say(Level::Error, fill(t.task_lost, &[&title]));
                return true;
            }
        };
        host.changed(told);
        self.written = done.files;
        let failed = done.failed.iter().map(|(rel, why)| {
            let why = t.plain(why);
            fill(t.save_error, &[&rel.display(), &why])
        });
        self.left.extend(failed);
        let written = (done.files > 0).then(|| said(done.places, done.files));
        if let Some((level, mut text)) = written_and_left(t, written, &self.left) {
            // The person went elsewhere: of which project it is.
            if host.root().as_ref() != Some(&self.root) {
                text = fill(t.in_project, &[&name_of(&self.root), &text]);
            }
            host.say(level, text);
        }
        true
    }
}

/// Says what became of several files in one sentence, since the window only
/// shows the last, and cuts it when it is long: the first file left as it was,
/// with the reason, how many others, then what was written.
pub fn say_written(host: &mut dyn Host, written: Option<String>, left: &[String]) {
    if let Some((level, text)) = written_and_left(host.strings(), written, left) {
        host.say(level, text);
    }
}

/// The sentence of [`say_written`], and how it is said; none for nothing.
pub fn written_and_left(
    t: &Strings,
    written: Option<String>,
    left: &[String],
) -> Option<(Level, String)> {
    let level = match left {
        [] => Level::Info,
        _ => Level::Warn,
    };
    let others = left.len().saturating_sub(1);
    let others = (others > 0).then(|| fill(t.rw_others, &[&others]));
    // A reason of the system has no full stop of its own.
    let text: Vec<String> = [left.first(), others.as_ref(), written.as_ref()]
        .into_iter()
        .flatten()
        .map(|part| format!("{}.", part.trim_end_matches('.')))
        .collect();
    (!text.is_empty()).then(|| (level, text.join(" ")))
}

/// The text `new`, that has `\n` line endings, with those of the text `raw` it
/// was made from: the lines before and after what changed end as they did, and
/// Git shows only the others, that end as `usual`.
fn as_it_ended(raw: &str, new: &str, usual: LineEnding) -> String {
    let old: Vec<&str> = raw.split_inclusive('\n').collect();
    let new: Vec<&str> = new.split_inclusive('\n').collect();
    let text = |line: &str| line.strip_suffix("\r\n").map(|text| format!("{text}\n"));
    let same = |(old, new): &(&&str, &&str)| old == new || text(old).as_deref() == Some(**new);
    let before = old.iter().zip(&new).take_while(same).count();
    let left = old.len().min(new.len()) - before;
    let last = old.iter().rev().zip(new.iter().rev());
    let after = last.take(left).take_while(same).count();
    let mut out = old[..before].concat();
    for line in &new[before..new.len() - after] {
        match line.strip_suffix('\n') {
            Some(text) if usual == LineEnding::Crlf => out.extend([text, "\r\n"]),
            _ => out.push_str(line),
        }
    }
    out + &old[old.len() - after..].concat()
}

/// What a file holds, and the same with its own line endings: nothing only
/// when it is not there. One that cannot be read whole is not taken for an
/// empty one.
fn held(path: &Path) -> Result<(Decoded, String), ReadError> {
    if path
        .symlink_metadata()
        .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
    {
        let nothing = Decoded {
            text: String::new(),
            encoding: Encoding::Utf8,
            line_ending: LineEnding::Lf,
            lossy: false,
        };
        return Ok((nothing, String::new()));
    }
    let bytes = read_bytes(path, u64::MAX)?;
    match decode(&bytes) {
        Ok(read) if !read.lossy => {
            let raw = characters(&bytes, read.encoding).0;
            Ok((read, raw))
        }
        _ => Err(ReadError::Binary),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::Folder;
    use vyron_panel::fake::Fake;

    /// Adds a line to a file of the folder; what the window said, if it was
    /// left alone.
    fn add(folder: &Folder, name: &str, line: &str, host: &mut Fake) -> Option<String> {
        let more = |old: &str| format!("{old}{line}\n");
        let written = rewrite_file(host, &folder.0, Path::new(name), more);
        assert_eq!(host.changes.len(), usize::from(written));
        match written {
            true => None,
            false => Some(host.said.last().unwrap().1.clone()),
        }
    }

    #[test]
    fn what_is_written_and_what_is_left_are_said_together() {
        let said = |written: Option<&str>, left: &[&str]| {
            let mut host = Fake::default();
            let left: Vec<String> = left.iter().map(|text| text.to_string()).collect();
            say_written(&mut host, written.map(str::to_owned), &left);
            assert!(host.said.len() <= 1);
            host.said.pop()
        };
        let info = |text: &str| Some((Level::Info, text.to_owned()));
        let warn = |text: &str| Some((Level::Warn, text.to_owned()));
        assert_eq!(said(None, &[]), None);
        assert_eq!(said(Some("Done."), &[]), info("Done."));
        assert_eq!(said(Some("Done."), &["a: no"]), warn("a: no. Done."));
        assert_eq!(
            said(Some("Done."), &["a: no.", "b: no", "c: no"]),
            warn("a: no. Other files left as they were: 2. Done.")
        );
    }

    /// Waits for the end of a work on many files.
    fn ends(work: &mut Rewriting, host: &mut Fake) {
        let start = std::time::Instant::now();
        let said = |places, files| format!("{places} places in {files} files");
        while !work.is_over(host, "Color Studio", said) {
            assert!(start.elapsed().as_secs() < 30, "for ever");
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    /// One announcement and one sentence, the files left alone named, wherever
    /// the person went meanwhile.
    #[test]
    fn many_files_are_told_and_said_once() {
        let names: Vec<String> = (0..40).map(|i| format!("{i:02}.txt")).collect();
        let texts: Vec<(&str, &str)> = names.iter().map(|n| (&**n, "old\n")).collect();
        let folder = Folder::with(&texts);
        let root = folder.0.canonicalize().unwrap();
        let open = root.join("07.txt");
        let held = root.join("09.txt");
        let protect = |readonly| {
            let mut now = held.metadata().unwrap().permissions();
            now.set_readonly(readonly);
            std::fs::set_permissions(&held, now).unwrap();
        };
        protect(true);
        let host = &mut Fake {
            unsaved: vec![open.clone()],
            ..Fake::on(&root)
        };
        let files = names.iter().map(|n| (PathBuf::from(n), vec!["new"]));
        let change = |text: &str, new: &[&str]| (text.replace("old", new[0]), 1);
        let mut work = Rewriting::start(host, &root, files.collect(), change);
        // Another project is open when it ends.
        host.root = None;
        ends(&mut work, host);
        protect(false);
        let read = |path: &Path| std::fs::read_to_string(path).unwrap();
        assert_eq!(read(&root.join("39.txt")), "new\n");
        assert_eq!((read(&open), read(&held)), ("old\n".into(), "old\n".into()));
        assert_eq!(host.changes.len(), 1);
        assert_eq!(host.changes[0].files.len(), 38);
        let [(Level::Warn, said)] = &host.said[..] else {
            panic!("{:?}", host.said);
        };
        assert!(said.starts_with(&name_of(&root)), "{said}");
        assert!(said.contains("07.txt has unsaved changes"), "{said}");
        assert!(said.ends_with("38 places in 38 files."), "{said}");
    }

    /// Nobody knows what a work that is lost left: its project is read again.
    #[test]
    fn a_work_that_is_lost_is_told() {
        let folder = Folder::with(&[("a.txt", "old\n")]);
        let host = &mut Fake::on(&folder.0);
        let files = BTreeMap::from([(PathBuf::from("a.txt"), vec![()])]);
        let bug = |_: &str, _: &[()]| -> (String, usize) { panic!("a bug in the work") };
        let mut work = Rewriting::start(host, &folder.0, files, bug);
        ends(&mut work, host);
        let whole = Changes::anything_in(By::Tool, real(&folder.0));
        assert_eq!(host.changes, [whole]);
        assert!(host.said[0].1.contains("Color Studio"), "{:?}", host.said);
    }

    #[test]
    fn a_file_keeps_its_encoding_and_its_line_endings() {
        let folder = Folder::with(&[("windows.txt", "one\r\ntwo\r\n")]);
        let at = |name: &str| folder.0.join(name);
        // UTF-16, as some programs of Windows write it; Latin-1 before.
        let utf16 = |text: &str| -> Vec<u8> {
            let units = text.encode_utf16().flat_map(u16::to_le_bytes);
            [0xFF, 0xFE].into_iter().chain(units).collect()
        };
        std::fs::write(at("wide.txt"), utf16("one\r\n")).unwrap();
        std::fs::write(at("old.txt"), b"d\xe9j\xe0 vu \xe0 No\xebl\n").unwrap();
        for name in ["windows.txt", "wide.txt", "old.txt", "new.txt"] {
            assert_eq!(add(&folder, name, "more", &mut Fake::default()), None);
        }
        let read = |name: &str| std::fs::read(at(name)).unwrap();
        assert_eq!(read("windows.txt"), b"one\r\ntwo\r\nmore\r\n");
        assert_eq!(read("wide.txt"), utf16("one\r\nmore\r\n"));
        assert_eq!(read("old.txt"), b"d\xe9j\xe0 vu \xe0 No\xebl\nmore\n");
        assert_eq!(read("new.txt"), b"more\n");
        // A character that its encoding has not: the file is left alone.
        let before = read("old.txt");
        let said = add(&folder, "old.txt", "\u{1F98A}", &mut Fake::default());
        assert!(said.unwrap().starts_with("old.txt was not saved"));
        assert_eq!(read("old.txt"), before);
    }

    /// Git would show changes that the person did not make.
    #[test]
    fn the_other_lines_end_as_they_did() {
        for (before, after) in [
            ("a\r\nb\nc\n", "a\r\nb\nc\n/.env\n"),
            ("a\r\nb\r\nc\n", "a\r\nb\r\nc\n/.env\r\n"),
        ] {
            let folder = Folder::with(&[(".gitignore", before)]);
            assert_eq!(
                add(&folder, ".gitignore", "/.env", &mut Fake::default()),
                None
            );
            let there = std::fs::read_to_string(folder.0.join(".gitignore")).unwrap();
            assert_eq!(there, after);
        }
        // In the middle, and with the same lines before and after.
        let raw = "x\r\nx\nold\r\nx\nx\r\n";
        let put = |new| as_it_ended(raw, new, LineEnding::Crlf);
        assert_eq!(put("x\nx\nnew\nx\nx\n"), "x\r\nx\nnew\r\nx\nx\r\n");
        assert_eq!(put("x\nx\nold\nx\nx\nx\n"), format!("{raw}x\r\n"));
        assert_eq!(put("x\n"), "x\r\n");
        assert_eq!(put(""), "");
        assert_eq!(put("x\nx\nold\nx\nx\n"), raw);
    }

    #[test]
    fn a_file_that_cannot_be_read_is_not_taken_for_an_empty_one() {
        let folder = Folder::with(&[]);
        let file = folder.0.join(".gitignore");
        for bytes in [&b"\x00\x01\x02 not text"[..], b"/target\n\xff\xfe\x81\n"] {
            std::fs::write(&file, bytes).unwrap();
            let host = &mut Fake::default();
            let said = add(&folder, ".gitignore", "/.env", host);
            let there = std::fs::read(&file).unwrap();
            match said {
                Some(_) => assert_eq!(there, bytes),
                // Read as an older encoding: its bytes are there all the same.
                None => assert_eq!(there, [bytes, b"/.env\n"].concat()),
            }
        }
        std::fs::remove_file(&file).unwrap();
        std::fs::create_dir(&file).unwrap();
        let said = add(&folder, ".gitignore", "/.env", &mut Fake::default());
        assert!(said.unwrap().starts_with("Could not read .gitignore"));
    }

    #[test]
    fn a_file_with_changes_not_saved_is_left_alone() {
        let folder = Folder::with(&[(".env", "CITY=Lyon\n")]);
        let real = folder.0.join(".env").canonicalize().unwrap();
        let host = &mut Fake {
            unsaved: vec![real.clone()],
            ..Fake::default()
        };
        let said = add(&folder, ".env", "CITY=Paris", host);
        assert_eq!(
            said.as_deref(),
            Some(".env has unsaved changes: save it first.")
        );
        assert_eq!(std::fs::read_to_string(real).unwrap(), "CITY=Lyon\n");
    }
}
