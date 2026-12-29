//! A thread that reads and writes files away from the interface.
//!
//! The interface sends requests and goes on drawing; the answers come back
//! when they are ready, and the worker wakes the interface up.

use crate::DocumentId;
use crate::away::Away;
use crate::door::Door;
use crate::exclude::Exclude;
use crate::io::{ReadError, read_text};
use crate::nesting::Nesting;
use crate::stamp::Stamp;
use crate::text::{Decoded, Encoding, LineEnding};
use crate::tree::{Entry, read_dir_sorted, read_dir_with};
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use vyron_editor::TextVersion;
use vyron_platform_core::Changes;

/// The files that are not to be opened, by what they begin with. It is looked
/// at in the same trip, so that the files come in the order they were asked.
#[derive(Debug, Clone, Copy)]
pub struct Unless {
    /// How many bytes to look at, at most.
    pub most: u64,
    /// Whether a file that begins so is one of them.
    pub begins: fn(&[u8]) -> bool,
}

/// What the interface asks for.
#[derive(Debug, Clone)]
pub enum Request {
    /// The content of a folder.
    ReadDir {
        /// The folder.
        dir: PathBuf,
        /// The names to hide.
        exclude: Arc<Exclude>,
        /// The files to show under others.
        nesting: Arc<Nesting>,
        /// The files of the project that are only online, if some are.
        away: Option<Arc<Away>>,
    },
    /// The text of a file.
    Open {
        /// The file.
        path: PathBuf,
        /// The largest size to read, in bytes.
        limit: u64,
        /// When this says so, it is not opened: [`Response::Peeked`] answers.
        unless: Option<Unless>,
    },
    /// The beginning of a file, to know what it is before it is opened.
    Peek {
        /// The file.
        path: PathBuf,
        /// How many bytes to read, at most.
        most: u64,
    },
    /// Writes a document into its file.
    Save {
        /// Which document, for the answer.
        document: DocumentId,
        /// The file.
        path: PathBuf,
        /// The text, with `\n` line endings.
        text: String,
        /// The encoding to write.
        encoding: Encoding,
        /// The line endings to write.
        line_ending: LineEnding,
        /// The version of the document that is saved.
        version: TextVersion,
        /// The folder of the local history, to keep this version in it.
        history: Option<PathBuf>,
    },
}

/// What the worker answers.
#[derive(Debug, Clone)]
pub enum Response {
    /// The content of a folder.
    Dir {
        /// The folder.
        dir: PathBuf,
        /// What it holds, or why it could not be read.
        result: Result<Vec<Entry>, String>,
    },
    /// The text of a file.
    Opened {
        /// The file.
        path: PathBuf,
        /// What the disk said of it before it was read.
        stamp: Option<Stamp>,
        /// Its text, or why it could not be read.
        result: Result<Decoded, ReadError>,
    },
    /// The beginning of a file, that was not opened.
    Peeked {
        /// The file.
        path: PathBuf,
        /// Its first bytes; none if it could not be read.
        start: Option<Vec<u8>>,
    },
    /// A document was written, or not.
    Saved {
        /// Which document.
        document: DocumentId,
        /// The file.
        path: PathBuf,
        /// The version that was saved.
        version: TextVersion,
        /// What the disk said of the file once it was written.
        stamp: Option<Stamp>,
        /// What was done, to be told.
        changes: Changes,
        /// Whether it worked.
        result: Result<(), String>,
    },
}

/// The thread that reads and writes files.
pub struct Worker {
    requests: Sender<Request>,
    responses: Receiver<Response>,
}

impl Worker {
    /// Starts the thread. `wake` is called after each answer, to wake the
    /// interface up.
    pub fn start(wake: impl Fn() + Send + 'static) -> Worker {
        let (requests, inbox) = channel::<Request>();
        let (outbox, responses) = channel::<Response>();
        std::thread::Builder::new()
            .name("vyron-files".into())
            .spawn(move || {
                for request in inbox {
                    let response = handle(request);
                    if outbox.send(response).is_err() {
                        break;
                    }
                    wake();
                }
            })
            // As `std::thread::spawn`: a computer that cannot start one
            // more thread cannot run VYRON either.
            .expect("the files thread starts");
        Worker {
            requests,
            responses,
        }
    }

    /// Asks for something; the answer comes later.
    pub fn send(&self, request: Request) {
        if self.requests.send(request).is_err() {
            tracing::error!("the files thread has stopped");
        }
    }

    /// The answers that are ready.
    pub fn answers(&self) -> Vec<Response> {
        self.responses.try_iter().collect()
    }

    /// Waits for the next answer (for tests and scripts).
    pub fn wait(&self) -> Option<Response> {
        self.responses.recv().ok()
    }
}

fn handle(request: Request) -> Response {
    match request {
        Request::ReadDir {
            dir,
            exclude,
            nesting,
            away,
        } => {
            let dirname = dir
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let read = match &away {
                Some(away) => read_dir_with(&dir, &exclude, away),
                None => read_dir_sorted(&dir, &exclude),
            };
            let result = read
                .map(|entries| nesting.group(entries, &dirname))
                .map_err(|e| e.to_string());
            Response::Dir { dir, result }
        }
        Request::Open {
            path,
            limit,
            unless,
        } => {
            if let Some(Unless { most, begins }) = unless
                && let Some(start) = beginning(&path, most).filter(|start| begins(start))
            {
                let start = Some(start);
                return Response::Peeked { path, start };
            }
            let stamp = Stamp::of(&path);
            let result = read_text(&path, limit);
            if let Err(e) = &result {
                tracing::warn!("{}: {e}", path.display());
            }
            Response::Opened {
                path,
                stamp,
                result,
            }
        }
        Request::Peek { path, most } => {
            let start = beginning(&path, most);
            Response::Peeked { path, start }
        }
        Request::Save {
            document,
            path,
            text,
            encoding,
            line_ending,
            version,
            history,
        } => {
            let mut door = Door::of_person(history);
            // Its folder went away with it: the person asks for both back.
            let folder = path.parent().filter(|folder| !folder.exists());
            let saved = folder
                .map_or(Ok(()), |folder| door.folder(folder))
                .and_then(|()| door.save(&path, &text, encoding, line_ending));
            let result = saved.map_err(|e| e.to_string());
            let stamp = door.stamp();
            let mut changes = door.close();
            changes.document = Some(document);
            match &result {
                Ok(()) => tracing::debug!("saved {} ({} bytes)", path.display(), text.len()),
                Err(e) => tracing::error!("could not save {}: {e}", path.display()),
            }
            Response::Saved {
                document,
                path,
                version,
                stamp,
                changes,
                result,
            }
        }
    }
}

/// The first bytes of a file; none if it cannot be read.
fn beginning(path: &Path, most: u64) -> Option<Vec<u8>> {
    let mut start = Vec::new();
    let read = File::open(path).and_then(|f| f.take(most).read_to_end(&mut start));
    read.is_ok().then_some(start)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DocumentIds;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn answers_in_the_background_and_wakes_up() {
        let dir = std::env::temp_dir().join(format!("vyron-worker-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        // As the window opens it: Windows has a short name for a folder too.
        let dir = dir.canonicalize().unwrap();
        let woken = Arc::new(AtomicUsize::new(0));
        let counter = woken.clone();
        let worker = Worker::start(move || {
            counter.fetch_add(1, Ordering::SeqCst);
        });
        let file = dir.join("src/lib.rs");
        let (doc, sent) = (DocumentIds::default().give(), TextVersion::for_tests(3));
        worker.send(Request::Save {
            document: doc,
            path: file.clone(),
            text: "pub fn a() {}\n".into(),
            encoding: Encoding::Utf8,
            line_ending: LineEnding::Crlf,
            version: sent,
            history: Some(
                std::env::temp_dir().join(format!("vyron-worker-history-{}", std::process::id())),
            ),
        });
        let Some(Response::Saved {
            document,
            version,
            result: Ok(()),
            ..
        }) = worker.wait()
        else {
            panic!("saved");
        };
        assert_eq!((document, version), (doc, sent));
        // The version is kept in the local history, as it was typed.
        let history =
            std::env::temp_dir().join(format!("vyron-worker-history-{}", std::process::id()));
        let kept: Vec<String> = crate::history::versions(&history, &file)
            .iter()
            .filter_map(crate::history::Version::text)
            .collect();
        let _ = std::fs::remove_dir_all(&history);
        assert_eq!(kept, ["pub fn a() {}\n"]);
        worker.send(Request::Open {
            path: file.clone(),
            limit: 1 << 20,
            unless: None,
        });
        let Some(Response::Opened { result: Ok(d), .. }) = worker.wait() else {
            panic!("opened");
        };
        assert_eq!(d.text, "pub fn a() {}\n");
        assert_eq!(d.line_ending, LineEnding::Crlf);
        let online = ["docs/a.md", "main.rs", "main.txt"].map(PathBuf::from);
        worker.send(Request::ReadDir {
            dir: dir.clone(),
            exclude: Arc::new(Exclude::default()),
            nesting: Arc::new(Nesting::new([("*.rs", "${capture}.txt")])),
            away: Some(Arc::new(Away::new(&dir, &online, false, |s| s.into()))),
        });
        let Some(Response::Dir {
            result: Ok(entries),
            ..
        }) = worker.wait()
        else {
            panic!("read");
        };
        // What is only online is there too, nested as the rest.
        let shown: Vec<_> = entries.iter().map(|e| (&*e.name, e.away)).collect();
        assert_eq!(shown, [("docs", true), ("src", false), ("main.rs", true)]);
        assert_eq!(entries[2].children[0].name, "main.txt");
        // The wake-up comes just after the answer: give it a moment.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while woken.load(Ordering::SeqCst) < 3 && std::time::Instant::now() < deadline {
            std::thread::yield_now();
        }
        assert_eq!(woken.load(Ordering::SeqCst), 3);
        assert!(worker.answers().is_empty());
        // One that is not to be opened, for what it begins with.
        for (path, says_no) in [(&file, true), (&dir.join("main.txt"), false)] {
            worker.send(Request::Open {
                path: path.clone(),
                limit: 1 << 20,
                unless: Some(Unless {
                    most: 3,
                    begins: |start| start == b"pub",
                }),
            });
            match worker.wait() {
                Some(Response::Peeked { start, .. }) if says_no => {
                    assert_eq!(start.as_deref(), Some(&b"pub"[..]));
                }
                Some(Response::Opened { .. }) if !says_no => {}
                _ => panic!("{path:?}"),
            }
        }
        // The beginning of a file, and of one that is not there.
        for (path, first) in [(file, Some(b"pub".to_vec())), (dir.join("none"), None)] {
            worker.send(Request::Peek { path, most: 3 });
            let Some(Response::Peeked { start, .. }) = worker.wait() else {
                panic!("looked at");
            };
            assert_eq!(start, first);
        }
    }

    /// Between the file and its version in the history, another program writes:
    /// the stamp is not the one of its text, or it would be saved over.
    #[cfg(unix)]
    #[test]
    fn a_save_does_not_take_what_another_writes_for_its_own() {
        use crate::history::{record, versions};
        let dir = std::env::temp_dir().join(format!("vyron-worker-stamp-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // As the window opens it: on macOS the temporary folder is a link, and
        // the history is that of where it leads.
        let dir = dir.canonicalize().unwrap();
        let (file, history) = (dir.join("a.txt"), dir.join("history"));
        std::fs::write(&file, "old").unwrap();
        // The last version is a pipe: the history waits until it is written.
        record(&history, &file, "old", crate::history::Origin::Saved).unwrap();
        let last = versions(&history, &file).remove(0).file;
        std::fs::remove_file(&last).unwrap();
        let made = std::process::Command::new("mkfifo").arg(&last).status();
        if !made.is_ok_and(|status| status.success()) {
            return; // No pipe here.
        }
        let worker = Worker::start(|| {});
        worker.send(Request::Save {
            document: DocumentIds::default().give(),
            path: file.clone(),
            text: "mine".into(),
            encoding: Encoding::Utf8,
            line_ending: LineEnding::Lf,
            version: TextVersion::for_tests(1),
            history: Some(history),
        });
        let start = std::time::Instant::now();
        while std::fs::read(&file).unwrap() != b"mine" {
            assert!(start.elapsed().as_secs() < 30, "not saved");
            std::thread::yield_now();
        }
        let ours = Stamp::of(&file);
        std::fs::write(&file, "theirs, formatted").unwrap();
        // On a thread, and again if it was not read the first time: a pipe
        // waits for its reader, and must not hold the tests for ever.
        let answered = Arc::new(AtomicUsize::new(0));
        let over = answered.clone();
        std::thread::spawn(move || {
            while over.load(Ordering::SeqCst) == 0 && std::fs::write(&last, "old").is_ok() {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        });
        let answer = worker
            .responses
            .recv_timeout(std::time::Duration::from_secs(30));
        answered.store(1, Ordering::SeqCst);
        let Ok(Response::Saved { stamp, result, .. }) = answer else {
            panic!("saved");
        };
        assert_eq!(result, Ok(()));
        assert_ne!(stamp, Stamp::of(&file), "their text would be saved over");
        assert_eq!(stamp, ours);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
