//! The large files kept apart (Git LFS) of the online project open: the page
//! in place of the small text that stands for one, and its download.
//!
//! One is known by its content, never by its name. The files thread looks at
//! the beginning of a file before it opens it: that text is never in an editor,
//! where it could be saved over the file.

use super::{Doing, Download, Order, Page, Reply};
use crate::domains::online::words::Trouble;
use crate::domains::online::{Accepted, Copy, Fault, Host, Shared};
use crate::workbench::Workbench;
use std::path::{Path, PathBuf};
use std::sync::{RwLockWriteGuard, TryLockError};
use std::time::Duration;
use vyron_filesystem::worker::{Request, Unless};
use vyron_git::online::{Brought, Pointer};
use vyron_panel::task::{Task, Worker};
use vyron_settings::OpenFile;

/// Downloads the file, for a task. Nothing else can work on the copy until it
/// ends.
fn download(copy: &Shared, file: &Path, host: Host, turn: u64, w: &Worker<Doing>) -> Reply {
    let not = |trouble| Reply {
        done: Err(trouble),
        away: None,
        accepted: None,
    };
    let (address, access, used) = match host.access() {
        Ok(all) => all,
        Err(trouble) => return not(trouble),
    };
    let Some(mut copy) = held_unless_stopped(copy, w) else {
        return not(Trouble::Fault(Fault::Cancelled));
    };
    let on = &mut |now| {
        w.send(Doing::Large(now));
        !w.stopped()
    };
    match vyron_forge::lfs::download(&mut copy, file, &access, on) {
        Ok(()) => Reply {
            done: Ok(Brought {
                files: vec![file.to_path_buf()],
                ..Brought::default()
            }),
            away: None,
            accepted: Some(Accepted::new(&address, turn, used)),
        },
        // The sentence of the others is about publishing.
        Err(Fault::Forbidden) => not(Trouble::LargeRefused),
        // Nothing changed: it still stands for a file nobody knows.
        Err(Fault::ChangedMeanwhile(_))
            if copy.large_file(file).is_err()
                && Pointer::at(&copy.folder().join(file)).is_some() =>
        {
            not(Trouble::LargeUnknown)
        }
        Err(fault) => not(fault.into()),
    }
}

/// The copy, once the look that began before lets go of it: "stop" is answered
/// meanwhile.
fn held_unless_stopped<'a>(
    copy: &'a Shared,
    w: &Worker<Doing>,
) -> Option<RwLockWriteGuard<'a, Copy>> {
    while !w.stopped() {
        match copy.try_write() {
            Ok(copy) => return Some(copy),
            Err(TryLockError::Poisoned(copy)) => return Some(copy.into_inner()),
            Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(20)),
        }
    }
    None
}

impl Workbench {
    // ── The gate ────────────────────────────────────────────────────────

    /// Whether this file is in the folder of the online project open.
    pub(crate) fn online_holds_file(&self, path: &Path) -> bool {
        let project = self.online.project.as_ref();
        project.is_some_and(|p| path.starts_with(&p.folder))
    }

    /// What the files thread asks itself before it reads a file: the text that
    /// stands for a large one is not to be opened.
    pub(crate) fn online_not_pointer(&self, path: &Path) -> Option<Unless> {
        self.online_holds_file(path).then_some(Unless {
            most: Pointer::MOST,
            begins: |start| Pointer::read(start).is_some(),
        })
    }

    /// Whether a file about to be shown at once, in the viewer of pictures or
    /// in Neovim, is looked at first: it has the size of the small text of a
    /// large file. [`Workbench::online_peeked`] goes on. Those asked after it
    /// wait for their turn in the same way: the last one is shown.
    pub(crate) fn online_large_gate(&mut self, path: &Path) -> bool {
        let neovim = self.neovim_running();
        if !neovim && !crate::image_view::is_image(path) {
            return false;
        }
        let may_be = self.online_holds_file(path) && may_be_pointer(path);
        if !may_be && (self.files.peeking.is_empty() || !path.is_file()) {
            return false;
        }
        // Its tab is there, perhaps with changes of the person.
        if !neovim && self.docs.iter().any(|d| d.is_file(path)) {
            return false;
        }
        if self.files.opening.insert(path.to_path_buf()) {
            self.files.peeking.insert(path.to_path_buf());
            self.online_peek(path);
        }
        true
    }

    fn online_peek(&self, path: &Path) {
        self.worker.send(Request::Peek {
            path: path.to_path_buf(),
            most: Pointer::MOST,
        });
    }

    /// The beginning of a file came: its page is shown, or it is opened as any
    /// other.
    pub(crate) fn online_peeked(&mut self, path: PathBuf, start: Option<Vec<u8>>) {
        let pointer = start.as_deref().and_then(Pointer::read);
        // Asked twice, it is answered twice.
        let again = self.files.peeking_again.remove(&path);
        let peeked = self.files.peeking.remove(&path);
        // A document is only answered so when it is a pointer.
        if peeked || pointer.is_some() && self.files.opening.contains(&path) {
            self.files.opening.remove(&path);
            match pointer {
                Some(pointer) if self.online_holds_file(&path) => {
                    self.online_large_page(&path, pointer);
                }
                // The project was closed meanwhile.
                Some(_) if self.online.project.is_none() => self.not_opened(&path),
                // One of another folder is what it is.
                _ => self.online_open_peeked(path),
            }
        } else if again && start.is_some() && self.online_holds_file(&path) {
            self.online_looked_again(&path, pointer);
        }
    }

    /// Opens a file that was looked at, and is no pointer.
    fn online_open_peeked(&mut self, path: PathBuf) {
        self.open_here(path.clone());
        if self.files.opening.contains(&path) {
            return;
        }
        // Shown at once: a picture, Neovim, a document already there.
        self.files.preview_wanted.take_if(|wanted| *wanted == path);
        self.not_opened(&path);
        self.online_came(&path);
    }

    /// No document comes for this file: the session and the tabs opened again
    /// do not wait for it, and a text not saved of it comes back without it.
    fn not_opened(&mut self, path: &Path) {
        if !self.docs.iter().any(|d| d.is_file(path))
            && let Some(kept) = self.guard.unsaved.remove(path)
        {
            self.bring_alone(kept);
        }
        self.restored(None);
        self.place_reopened();
    }

    /// Shows the page of a large file that is not here.
    fn online_large_page(&mut self, path: &Path, pointer: Pointer) {
        let goto = self.navigation.goto.take_if(|(asked, ..)| asked == path);
        let preview = self.files.preview_wanted.take_if(|p| p == path).is_some();
        let mut file = self.kept_of_session(path);
        if let Some((_, line, column)) = goto {
            (file.line, file.column) = (line, column);
        }
        // The picture before, that arrows go on from, would hide the page.
        self.files.image.close();
        if !self.guard.unsaved.contains_key(path) {
            if preview {
                self.close_preview();
            }
            self.online_add_page(Page {
                file,
                preview,
                here: false,
                large: Some(pointer),
                asked: true,
            });
            self.online_show_page(path);
        }
        // What was typed in it, before it was kept apart, is not lost.
        self.not_opened(path);
    }

    // ── What changed on the disk ────────────────────────────────────────

    /// Looks again at a file that may have become a large one kept apart, or
    /// have come in full.
    pub(crate) fn online_peek_again(&mut self, path: &Path) {
        if self.files.peeking_again.insert(path.to_path_buf()) {
            self.online_peek(path);
        }
    }

    /// The same for a file that was not opened by VYRON, when it can be one.
    pub(crate) fn online_may_be_large(&mut self, path: &Path) {
        if self.online_holds_file(path) && may_be_pointer(path) {
            self.online_peek_again(path);
        }
    }

    /// What stands on the disk for a large file, in place of the text of its
    /// document. It is looked at again then, and its page comes.
    pub(crate) fn online_finds_pointer(&mut self, path: &Path) -> Option<Pointer> {
        let pointer = Pointer::at(path).filter(|_| self.online_holds_file(path))?;
        self.online_peek_again(path);
        Some(pointer)
    }

    fn online_looked_again(&mut self, path: &Path, pointer: Option<Pointer>) {
        let Some(p) = &mut self.online.project else {
            return;
        };
        // Its end is told by the download itself.
        if p.downloading(path).is_some() {
            return;
        }
        let Some(pointer) = pointer else {
            // Brought by a command, or by another window.
            if let Some(page) = p.parts.page_mut(path)
                && page.large.take().is_some()
            {
                page.here = true;
                self.online_page_here();
            }
            return;
        };
        if let Some(page) = p.parts.page_mut(path) {
            page.large = Some(pointer.clone());
            page.here = false;
        }
        if self.neovim_running() {
            // Opened by its own `:edit`: the page takes its place.
            self.nvim_leave_pointer(path);
        }
        // An update, or a command, took the content of a document away.
        let doc = self.docs.iter().position(|d| d.is_file(path));
        if let Some(i) = doc.filter(|&i| !self.docs[i].is_dirty() && self.docs[i].saving.is_none())
        {
            let shown = self.active == Some(i) && !self.neovim_running();
            self.online_document_to_page(i, path.to_path_buf(), Some(pointer));
            if shown {
                self.online_show_page(path);
            }
        }
    }

    // ── Downloading ─────────────────────────────────────────────────────

    /// Downloads the large file of a page.
    pub(crate) fn online_download_large(&mut self, path: &Path) {
        let order = Order {
            paths: vec![path.to_path_buf()],
            large: true,
            ..Order::default()
        };
        let Some((copy, paths)) = self.online_ready(&order) else {
            return;
        };
        let Some((p, file)) = self.online.project.as_ref().zip(paths.into_iter().next()) else {
            return;
        };
        let (dir, address) = (p.dir.clone(), p.address.clone());
        let host = self.online_host_of(&address);
        let turn = self.online_turn();
        // It ends a moment after the project is closed.
        let noted = self.online.ours.note(&dir);
        let work = move |w: &Worker<Doing>| {
            let _noted = noted;
            download(&copy, &file, host, turn, w)
        };
        let job = Task::spawn("vyron-online-large", &self.repaint, work);
        if let Some(p) = &mut self.online.project {
            p.parts.download = Some(Download {
                order,
                progress: None,
                turn,
                job,
            });
        }
    }

    /// The large file asked for came: it takes the place of its page.
    pub(super) fn online_large_came(&mut self, order: &Order) {
        let project = self.online.project.as_mut();
        let page = project.zip(order.paths.first());
        if let Some(page) = page.and_then(|(p, path)| p.parts.page_mut(path)) {
            page.large = None;
            page.here = true;
        }
        self.online_page_here();
    }
}

/// Whether a file has the size of a pointer: it is not read here.
fn may_be_pointer(path: &Path) -> bool {
    let meta = path.metadata();
    meta.is_ok_and(|meta| meta.is_file() && Pointer::fits(meta.len()))
}

/// A page that keeps nothing of a document.
pub(super) fn plain(path: &Path) -> OpenFile {
    OpenFile {
        path: path.to_path_buf(),
        ..OpenFile::default()
    }
}
