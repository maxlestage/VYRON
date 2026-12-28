//! What the explorer does to files: new file, new folder, rename, trash,
//! copy the path, show in the file manager, open a terminal there. A small
//! window asks for the name, and says what is wrong with it.

pub use vyron_editor_view::files::Dragged;

use crate::markdown_links::plain_path;
use crate::workbench::Workbench;
use egui::{Id, Key, RichText, TextEdit};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_core::paths::{real, shown};
use vyron_core::process::plain;
use vyron_filesystem::inside::{Outside, is_git_folder};
use vyron_filesystem::ops::{self, NameProblem};
use vyron_filesystem::{By, Changes, Door};
use vyron_panel::host::Host;
use vyron_panel::task::{self, Ended, Task};

/// What the explorer does on a thread of its own, so that a big folder
/// never makes the interface wait.
pub(crate) enum FileWork {
    /// A copy of `from` to `to`; then its name is asked, for a duplicate.
    Copy {
        from: PathBuf,
        to: PathBuf,
        ask_name: bool,
    },
    /// A file or a folder going to the trash.
    Trash(PathBuf),
    /// One the trash did not take, deleted for good.
    Delete(PathBuf),
}

/// How a copy or a trashing went, and what it did, to be told.
type FileDone = (Result<(), NotDone>, Changes);

/// Why a copy or a trashing was not done.
pub(crate) struct NotDone {
    why: String,
    /// What was to go to the trash is as it was: it can still be deleted.
    whole: bool,
}

impl From<String> for NotDone {
    fn from(why: String) -> NotDone {
        NotDone { why, whole: false }
    }
}

/// What the trash refused, while the person is asked what to do.
#[derive(Clone)]
pub(crate) struct Refused {
    path: PathBuf,
    why: String,
}

/// The work of a copy or a trashing, as its thread runs it.
type FileThread = Box<dyn FnOnce(&task::Worker<()>) -> FileDone + Send>;

/// A copy or a trashing running.
pub(crate) struct FileJob {
    pub(crate) work: FileWork,
    thread: Task<FileDone>,
    /// The files copied so far.
    done: Arc<AtomicUsize>,
    /// Set to stop a copy.
    cancel: Arc<AtomicBool>,
}

impl FileJob {
    /// The files copied so far.
    pub(crate) fn done(&self) -> usize {
        self.done.load(Ordering::Relaxed)
    }

    /// Stops a copy; what was copied is removed.
    pub(crate) fn stop(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// What a name is asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Naming {
    /// A new file in a folder.
    File(PathBuf),
    /// A new folder in a folder.
    Folder(PathBuf),
    /// Another name for a file or a folder.
    Rename(PathBuf),
}

/// The window that asks for a name.
pub(crate) struct NameBox {
    pub what: Naming,
    pub text: String,
    /// Select the name without its extension at the first frame.
    select: bool,
}

/// An action of the explorer on a path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FileAction {
    /// Download a file of the online project that is not here.
    Download(PathBuf),
    /// Download a folder of the online project, with all it holds.
    DownloadFolder(PathBuf),
    NewFile(PathBuf),
    NewFolder(PathBuf),
    Rename(PathBuf),
    Trash(PathBuf),
    CopyPath(PathBuf),
    CopyRelativePath(PathBuf),
    Reveal(PathBuf),
    Terminal(PathBuf),
    Timeline(PathBuf),
    /// Keep the file, or compare it with the one kept before.
    Compare(PathBuf),
    /// Compare the document being edited with this file.
    CompareWithActive(PathBuf),
    /// Show the file byte by byte.
    Hex(PathBuf),
    /// Search the files of this folder only.
    SearchIn(PathBuf),
    /// Keep a file or a folder to paste a copy of it elsewhere.
    Copy(PathBuf),
    /// Keep a file or a folder to move it where it is pasted.
    Cut(PathBuf),
    /// Paste in this folder what was copied or cut.
    Paste(PathBuf),
    /// A copy next to it, then its name asked.
    Duplicate(PathBuf),
    /// Dragged onto a folder: moved there, or copied with `Ctrl` held.
    Drop {
        from: PathBuf,
        dir: PathBuf,
        copy: bool,
    },
}

/// A file or a folder copied or cut in the explorer, to be pasted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FileClip {
    pub path: PathBuf,
    pub cut: bool,
}

/// The row of the explorer a menu is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MenuOf {
    /// The project.
    Root,
    /// A file or a folder of this computer.
    Here,
    /// One of another computer.
    There,
}

/// The menu of a row that is only online: `path` is the file, or the folder.
/// Nothing else can be done with it before it is here, unless it `moves` as it
/// is: that of another computer.
pub(crate) fn away_menu(
    ui: &mut egui::Ui,
    t: &Strings,
    path: &Path,
    is_dir: bool,
    root: &Path,
    moves: bool,
) -> Option<FileAction> {
    let mut chosen = None;
    let mut item = |ui: &mut egui::Ui, label: &str, action: FileAction| {
        if ui.button(label).clicked() {
            chosen = Some(action);
            ui.close();
        }
    };
    let path = path.to_path_buf();
    if is_dir {
        item(ui, t.oa_download, FileAction::DownloadFolder(path.clone()));
    } else {
        item(ui, t.oa_download, FileAction::Download(path.clone()));
        // That of a file at the top is the whole project.
        if let Some(dir) = path.parent().filter(|dir| *dir != root) {
            let dir = dir.to_path_buf();
            item(ui, t.oa_download_folder, FileAction::DownloadFolder(dir));
        }
    }
    ui.separator();
    if moves {
        item(ui, t.ex_cut, FileAction::Cut(path.clone()));
        item(ui, t.ex_rename, FileAction::Rename(path.clone()));
        item(ui, t.ss_delete_menu, FileAction::Trash(path.clone()));
        ui.separator();
    }
    item(ui, t.ex_copy_path, FileAction::CopyPath(path.clone()));
    item(ui, t.ex_copy_relative, FileAction::CopyRelativePath(path));
    chosen
}

/// The menu of a row of the explorer: `path` is the file or the folder,
/// `dir` the folder where new things go.
pub(crate) fn menu(
    ui: &mut egui::Ui,
    t: &Strings,
    path: &Path,
    dir: &Path,
    row: MenuOf,
    picked: Option<&Path>,
    clip: Option<&FileClip>,
) -> Option<FileAction> {
    let is_root = row == MenuOf::Root;
    let mut chosen = None;
    let mut pasted = None;
    let mut item = |ui: &mut egui::Ui, label: &str, action: FileAction| {
        if ui.button(label).clicked() {
            chosen = Some(action);
            ui.close();
        }
    };
    item(ui, t.ex_new_file, FileAction::NewFile(dir.to_path_buf()));
    item(
        ui,
        t.ex_new_folder,
        FileAction::NewFolder(dir.to_path_buf()),
    );
    ui.separator();
    item(ui, t.ex_terminal, FileAction::Terminal(dir.to_path_buf()));
    item(ui, t.ex_reveal, FileAction::Reveal(path.to_path_buf()));
    item(ui, t.ex_search_in, FileAction::SearchIn(dir.to_path_buf()));
    if !path.is_dir() {
        item(
            ui,
            t.command(vyron_core::CommandId::ShowTimeline),
            FileAction::Timeline(path.to_path_buf()),
        );
        ui.separator();
        let label = match picked {
            Some(first) if first != path => {
                let name = first
                    .file_name()
                    .map(|n| n.to_string_lossy())
                    .unwrap_or_default();
                fill(t.cmp_with_picked, &[&name])
            }
            _ => t.cmp_pick.to_owned(),
        };
        item(ui, &label, FileAction::Compare(path.to_path_buf()));
        item(
            ui,
            t.cmp_with_active,
            FileAction::CompareWithActive(path.to_path_buf()),
        );
        item(
            ui,
            t.command(vyron_core::CommandId::OpenInHexViewer),
            FileAction::Hex(path.to_path_buf()),
        );
    }
    ui.separator();
    if !is_root {
        item(ui, t.ex_cut, FileAction::Cut(path.to_path_buf()));
        item(ui, t.ex_copy, FileAction::Copy(path.to_path_buf()));
    }
    if let Some(clip) = clip {
        let name = clip
            .path
            .file_name()
            .map(|n| n.to_string_lossy())
            .unwrap_or_default();
        let fits = ops::paste_path(&clip.path, dir, clip.cut).is_some();
        let label = fill(t.ex_paste_named, &[&name]);
        if ui.add_enabled(fits, egui::Button::new(label)).clicked() {
            pasted = Some(FileAction::Paste(dir.to_path_buf()));
            ui.close();
        }
    }
    if !is_root {
        item(
            ui,
            t.ex_duplicate,
            FileAction::Duplicate(path.to_path_buf()),
        );
    }
    ui.separator();
    item(ui, t.ex_copy_path, FileAction::CopyPath(path.to_path_buf()));
    item(
        ui,
        t.ex_copy_relative,
        FileAction::CopyRelativePath(path.to_path_buf()),
    );
    if !is_root {
        ui.separator();
        item(ui, t.ex_rename, FileAction::Rename(path.to_path_buf()));
        let delete = match row {
            MenuOf::There => t.ss_delete_menu,
            _ => t.ex_trash,
        };
        item(ui, delete, FileAction::Trash(path.to_path_buf()));
    }
    chosen.or(pasted)
}

/// What is wrong with a name, in words.
fn problem_text(t: &Strings, problem: &NameProblem, root: Option<&Path>) -> String {
    match problem {
        NameProblem::Empty => t.ex_name_empty.to_owned(),
        NameProblem::Separator => t.ex_name_separator.to_owned(),
        NameProblem::Outside => t.ex_name_outside.to_owned(),
        NameProblem::Character(c) => fill(t.ex_name_character, &[c]),
        NameProblem::Exists(p) => fill(t.ex_name_exists, &[&shown(p, root)]),
    }
}

impl Workbench {
    pub(crate) fn root(&self) -> Option<PathBuf> {
        self.explorer.tree.as_ref().map(|t| t.root().to_path_buf())
    }

    /// Does what the menu of the explorer asked.
    pub(crate) fn file_action(&mut self, action: FileAction, ctx: &egui::Context) {
        let root = self.root();
        // Said before anything is asked of the person.
        let why = match &action {
            FileAction::Copy(path) | FileAction::Duplicate(path) => self.online_in_parts(path),
            FileAction::Rename(path) | FileAction::Trash(path) | FileAction::Cut(path) => {
                self.online_not_moved(path)
            }
            _ => None,
        };
        if self.online_says_no(why) {
            return;
        }
        match action {
            FileAction::Download(path) => self.online_download(&path, false),
            FileAction::DownloadFolder(dir) => self.online_download(&dir, true),
            FileAction::NewFile(dir) => self.ask_name(Naming::File(dir)),
            FileAction::NewFolder(dir) => self.ask_name(Naming::Folder(dir)),
            FileAction::Rename(path) => self.ask_name(Naming::Rename(path)),
            FileAction::Trash(path) => self.explorer.trashing = Some(path),
            // As other programs take it.
            FileAction::CopyPath(path) => ctx.copy_text(plain(&path).display().to_string()),
            FileAction::CopyRelativePath(path) => {
                ctx.copy_text(shown(&path, root.as_deref()).replace('\\', "/"))
            }
            FileAction::Reveal(path) => {
                let dir = if path.is_dir() {
                    path
                } else {
                    path.parent().map(Path::to_path_buf).unwrap_or(path)
                };
                ctx.open_url(egui::OpenUrl::new_tab(vyron_lsp::proto::uri(&dir)));
            }
            FileAction::Terminal(dir) => self.terminal_new_in(dir),
            FileAction::Timeline(_) if self.online_needs_files() => {}
            FileAction::Timeline(path) => self.with_tool(
                |w| &mut w.understand.timeline,
                |t, host| t.show_timeline_of(host, path),
            ),
            FileAction::Compare(path) => self.compare_pick(path),
            FileAction::CompareWithActive(path) => self.compare_files(None, path),
            FileAction::Hex(path) => self.everyday.hex.open(path),
            FileAction::SearchIn(dir) => self.search_in_folder(&dir),
            FileAction::Copy(path) => self.explorer.file_clip = Some(FileClip { path, cut: false }),
            FileAction::Cut(path) => self.explorer.file_clip = Some(FileClip { path, cut: true }),
            FileAction::Paste(dir) => {
                if let Some(clip) = self.explorer.file_clip.clone()
                    && self.put_file(&clip.path, &dir, clip.cut)
                    && clip.cut
                {
                    // Moved once: the next paste would find nothing there.
                    self.explorer.file_clip = None;
                }
            }
            FileAction::Drop { from, dir, copy } => {
                self.put_file(&from, &dir, !copy);
            }
            FileAction::Duplicate(path) => self.duplicate_file(&path),
        }
    }

    /// Puts a file or a folder in `dir`: moved there, its documents with
    /// it, or a copy. False when nothing was done.
    pub(crate) fn put_file(&mut self, from: &Path, dir: &Path, moved: bool) -> bool {
        let t = self.strings();
        let root = self.root();
        let Some(to) = ops::paste_path(from, dir, moved) else {
            let name = shown(from, root.as_deref());
            self.say(Level::Warn, fill(t.ex_paste_cannot, &[&name]));
            return false;
        };
        if moved {
            return self.rename_path(from, &to);
        }
        // Nor in a folder that is not here.
        let nowhere = (!dir.is_dir()).then(|| self.online_in_parts(dir)).flatten();
        let why = nowhere
            .or_else(|| self.online_in_parts(from))
            .or_else(|| self.online_taken(&to));
        if self.online_says_no(why) {
            return false;
        }
        self.file_job(FileWork::Copy {
            from: from.to_path_buf(),
            to,
            ask_name: false,
        });
        true
    }

    /// Starts a copy or a trashing on its own thread.
    fn file_job(&mut self, work: FileWork) {
        let done = Arc::new(AtomicUsize::new(0));
        let cancel = Arc::new(AtomicBool::new(false));
        let (count, stop) = (done.clone(), cancel.clone());
        let mut door = self.explorer_door();
        let job: FileThread = match &work {
            FileWork::Copy { from, to, .. } => {
                let (from, to) = (from.clone(), to.clone());
                Box::new(move |_| {
                    let copied = door.copy(&from, &to, &count, &stop).map_err(|e| {
                        // Stopped: said apart, not as a failure.
                        if e.kind() == std::io::ErrorKind::Interrupted {
                            String::new()
                        } else {
                            e.to_string()
                        }
                    });
                    (copied.map_err(NotDone::from), door.close())
                })
            }
            FileWork::Trash(path) => {
                let path = path.clone();
                Box::new(move |_| {
                    let done = door.trash(&path).map_err(|e| NotDone {
                        whole: e.copy.is_none() && path.symlink_metadata().is_ok(),
                        why: e.to_string(),
                    });
                    (done, door.close())
                })
            }
            FileWork::Delete(path) => {
                let path = path.clone();
                Box::new(move |_| {
                    let done = door.delete_for_good(&path);
                    (done.map_err(|e| e.to_string().into()), door.close())
                })
            }
        };
        self.start_file_job(work, job, done, cancel);
    }

    /// The door of the explorer: where the person chose, out of the project
    /// too. It keeps no version: a file only moves, or goes to the trash.
    fn explorer_door(&self) -> Door {
        Door::of_person(None).with_away(self.away().cloned())
    }

    /// The door for a file that VYRON writes for the person.
    pub(crate) fn tool_door(&self, path: &Path) -> Result<Door, String> {
        Ok(self.door(&self.tool_root(path)?))
    }

    /// The folder that a file VYRON writes for the person is kept in: that of
    /// the project open, or for a file out of it, the closest there is, where
    /// it is kept from the same things.
    pub(crate) fn tool_root(&self, path: &Path) -> Result<PathBuf, String> {
        // A folder of `.git` is no project: from inside, it would not be seen.
        let folders = path.parent().into_iter().flat_map(Path::components);
        let mut names = folders.map(|folder| folder.as_os_str().to_string_lossy());
        if names.any(|name| is_git_folder(&name)) {
            return Err(Outside::Git.to_string());
        }
        // A link of a note can go up, and out of the project.
        let path = &plain_path(path);
        let open = self.open_root().filter(|root| {
            // Both are to be real: Windows writes them with `\\?\` before.
            path.starts_with(root) || path.starts_with(real(root))
        });
        let closest = || path.ancestors().skip(1).find(|folder| folder.is_dir());
        let root = open.or_else(|| closest().map(Path::to_path_buf));
        root.ok_or_else(|| "the path names no file".to_owned())
    }

    /// Why a file of a gesture that touches several was left as it was.
    pub(crate) fn not_written(&self, path: &Path, why: &str) -> String {
        let t = self.strings();
        let name = shown(path, self.open_root().map(|root| real(&root)).as_deref());
        fill(t.save_error, &[&name, &t.plain(why)])
    }

    fn start_file_job(
        &mut self,
        work: FileWork,
        job: FileThread,
        done: Arc<AtomicUsize>,
        cancel: Arc<AtomicBool>,
    ) {
        let thread = Task::spawn("vyron-files", &self.repaint, job);
        self.explorer.file_jobs.push(FileJob {
            work,
            thread,
            done,
            cancel,
        });
    }

    /// Takes the copies and trashings that are over, and says how they went.
    pub(crate) fn file_jobs_poll(&mut self, ctx: &egui::Context) {
        if self.explorer.file_jobs.is_empty() {
            return;
        }
        let mut i = 0;
        while i < self.explorer.file_jobs.len() {
            let Some(ended) = self.explorer.file_jobs[i].thread.poll() else {
                i += 1;
                continue;
            };
            let job = self.explorer.file_jobs.remove(i);
            match ended {
                Ended::Done((result, told)) => self.file_job_over(job.work, result, told),
                Ended::Lost => self.file_job_lost(&job.work),
            }
        }
        if !self.explorer.file_jobs.is_empty() {
            // The number of files copied moves.
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
    }

    /// The work stopped without a word: what is in the folder now, nobody
    /// knows.
    fn file_job_lost(&mut self, work: &FileWork) {
        let (FileWork::Copy { to: path, .. } | FileWork::Trash(path) | FileWork::Delete(path)) =
            work;
        let name = shown(path, self.root().as_deref());
        if let Some(folder) = path.parent() {
            self.files_changed(Changes::anything_in(By::Person, real(folder)));
        }
        let t = self.strings();
        self.say(Level::Error, fill(t.task_lost, &[&name]));
    }

    fn file_job_over(&mut self, work: FileWork, result: Result<(), NotDone>, told: Changes) {
        let t = self.strings();
        let root = self.root();
        match (work, result) {
            (FileWork::Copy { to, ask_name, .. }, Ok(())) => {
                self.copied(&to, told);
                if ask_name {
                    self.ask_name(Naming::Rename(to));
                }
            }
            (FileWork::Copy { to, .. }, Err(e)) if e.why.is_empty() => {
                self.copied(&to, told);
                let name = shown(&to, root.as_deref());
                self.say(Level::Info, fill(t.ex_copy_stopped, &[&name]));
            }
            (FileWork::Copy { to, .. }, Err(e)) => {
                self.copied(&to, told);
                let name = shown(&to, root.as_deref());
                self.say(Level::Error, fill(t.ex_failed, &[&name, &t.plain(&e.why)]));
            }
            (FileWork::Trash(path), Ok(())) => self.gone(&path, told, t.ex_trashed),
            (FileWork::Delete(path), Ok(())) => self.gone(&path, told, t.ex_deleted),
            (FileWork::Trash(path), Err(e)) if e.whole && self.explorer.refused.is_none() => {
                self.files_changed(told);
                self.explorer.refused = Some(Refused { path, why: e.why });
            }
            (FileWork::Trash(path) | FileWork::Delete(path), Err(e)) => {
                // Some of it may be gone all the same.
                self.files_changed(told);
                let name = shown(&path, root.as_deref());
                self.say(Level::Error, fill(t.ex_failed, &[&name, &t.plain(&e.why)]));
            }
        }
    }

    /// Makes a copy of a file or a folder next to it, then asks its name.
    pub(crate) fn duplicate_file(&mut self, path: &Path) {
        let (Some(dir), Some(name)) = (path.parent(), path.file_name()) else {
            return;
        };
        let to = ops::copy_path(dir, &name.to_string_lossy(), path.is_dir());
        let why = (self.online_in_parts(path)).or_else(|| self.online_taken(&to));
        if self.online_says_no(why) {
            return;
        }
        // Its name is asked once it is copied.
        self.file_job(FileWork::Copy {
            from: path.to_path_buf(),
            to,
            ask_name: true,
        });
    }

    /// Opens the window that asks for a name.
    pub(crate) fn ask_name(&mut self, what: Naming) {
        let text = match &what {
            Naming::Rename(path) => path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            _ => String::new(),
        };
        self.explorer.naming = Some(NameBox {
            what,
            text,
            select: true,
        });
    }

    /// What the name typed would give, or what is wrong with it.
    fn name_target(&self, b: &NameBox) -> Result<PathBuf, NameProblem> {
        match &b.what {
            Naming::File(dir) | Naming::Folder(dir) => ops::new_path(dir, &b.text),
            Naming::Rename(path) => {
                let to = ops::renamed_path(path, &b.text)?;
                if &to == path {
                    return Err(NameProblem::Empty);
                }
                Ok(to)
            }
        }
    }

    /// Does what the name was asked for.
    fn finish_naming(&mut self, b: NameBox, to: PathBuf) {
        let t = self.strings();
        let root = self.root();
        let why = match &b.what {
            Naming::Rename(from) => self.online_not_renamed(from, &to),
            Naming::File(_) | Naming::Folder(_) => None,
        };
        let why = why.or_else(|| self.online_taken(&to));
        if self.online_says_no(why) {
            return;
        }
        let mut door = self.explorer_door();
        let result = match &b.what {
            Naming::File(_) => door.create(&to, b""),
            Naming::Folder(_) => door.folder(&to),
            Naming::Rename(from) => {
                // The servers first change what refers to it, then it moves.
                if !self.lsp_will_rename(from, &to) {
                    self.rename_path(from, &to);
                }
                return;
            }
        };
        self.files_changed(door.close());
        if let Err(e) = result {
            let why = t.plain(&e.to_string());
            let text = fill(t.ex_failed, &[&shown(&to, root.as_deref()), &why]);
            self.say(Level::Error, text);
            return;
        }
        match &b.what {
            Naming::File(_) => {
                self.explorer_show(&to);
                self.open_path(to);
            }
            Naming::Folder(_) => {
                self.explorer_show(&to);
                if let Some(tree) = &mut self.explorer.tree
                    && !tree.is_open(&to)
                {
                    let read = tree.toggle(&to);
                    self.read_dirs(read.into_iter().collect());
                }
                self.ssh_new_folder(&to);
            }
            Naming::Rename(_) => {}
        }
    }

    /// Renames a file or a folder; its documents follow it. False when it
    /// could not.
    pub(crate) fn rename_path(&mut self, from: &Path, to: &Path) -> bool {
        let why = self.online_not_renamed(from, to);
        if self.online_says_no(why) || self.is_told_to_wait(from) {
            return false;
        }
        // Of another computer: there first.
        self.ssh_rename(from, to) || self.rename_and_tell(from, to, self.root(), Vec::new())
    }

    /// The name of a document at `path`, or under it, being saved: moved now,
    /// its file would be made again by the save, beside the one moved.
    pub(crate) fn being_saved(&self, path: &Path) -> Option<String> {
        let mut docs = self.docs.iter().filter(|d| d.saving.is_some());
        let doc = docs.find(|d| d.path.as_ref().is_some_and(|p| p.starts_with(path)));
        doc.map(|d| d.title())
    }

    /// Whether what is at `path` is on its way to the trash.
    pub(crate) fn is_being_trashed(&self, path: &Path) -> bool {
        let going = |job: &FileJob| matches!(&job.work, FileWork::Trash(gone) | FileWork::Delete(gone) if path.starts_with(gone));
        self.explorer.file_jobs.iter().any(going) || self.ssh_is_moving(path)
    }

    /// The person is told to wait, when a file at or under `path` is being
    /// saved.
    fn is_told_to_wait(&mut self, path: &Path) -> bool {
        let name = self.being_saved(path);
        if let Some(name) = &name {
            let t = self.strings();
            self.say(Level::Warn, fill(t.ex_being_saved, &[name]));
        }
        name.is_some()
    }

    /// As [`Self::rename_path`], once it is known that it may: `before` was
    /// done for it (what names the file, in the others), and is told with it.
    /// The project is the one of the file: it may not be open any more.
    pub(crate) fn rename_and_tell(
        &mut self,
        from: &Path,
        to: &Path,
        project: Option<PathBuf>,
        before: Vec<Changes>,
    ) -> bool {
        let mut door = self.explorer_door();
        let done = door.rename(from, to);
        let told = before.into_iter().chain([door.close()]);
        if let Err(e) = done {
            self.all_changed(told);
            let t = self.strings();
            let root = self.root();
            let why = t.plain(&e.to_string());
            let text = fill(t.ex_failed, &[&shown(to, root.as_deref()), &why]);
            self.say(Level::Error, text);
            return false;
        }
        self.renamed(from, to, project, told);
        true
    }

    /// What follows once a file or a folder has another name; `told` is what
    /// was done.
    pub(crate) fn renamed(
        &mut self,
        from: &Path,
        to: &Path,
        project: Option<PathBuf>,
        told: impl IntoIterator<Item = Changes>,
    ) {
        // The documents of the file, or of the files in the folder, follow
        // it.
        for d in &mut self.docs {
            if let Some(p) = d.path.as_ref().and_then(|p| ops::moved(p, from, to)) {
                d.set_path(p);
            }
        }
        self.online_pages_follow(from, to);
        self.all_changed(told);
        self.explorer_show(to);
        self.lsp_did_rename(from, to);
        self.markdown_links_follow(from, to, project);
    }

    /// A copy is over; stopped or failed, what is already there is told too.
    fn copied(&mut self, to: &Path, told: Changes) {
        let there = !told.is_empty();
        self.files_changed(told);
        if there {
            self.explorer_show(to);
        }
    }

    /// Opens the folders of a file in the explorer, for its row to be seen.
    fn explorer_show(&mut self, path: &Path) {
        if let Some(tree) = &mut self.explorer.tree {
            let read = tree.reveal(path);
            self.read_dirs(read);
        }
    }

    /// Puts a file or a folder in the trash; the documents of it without
    /// changes close, the others stay.
    pub(crate) fn trash(&mut self, path: PathBuf) {
        let why = self.online_not_moved(&path);
        if self.online_says_no(why) || self.is_told_to_wait(&path) || self.ssh_delete(&path) {
            return;
        }
        self.trash_here(path);
    }

    /// Puts it in the trash of this computer, and nothing more.
    pub(crate) fn trash_here(&mut self, path: PathBuf) {
        self.file_job(FileWork::Trash(path));
    }

    /// What follows once a file or a folder is in the trash, or deleted.
    fn gone(&mut self, path: &Path, told: Changes, text: &str) {
        self.close_gone(path);
        self.files_changed(told);
        let name = shown(path, self.root().as_deref());
        self.say(Level::Info, fill(text, &[&name]));
    }

    /// The documents and the pages of what is not there any more close; those
    /// with changes stay.
    pub(crate) fn close_gone(&mut self, path: &Path) {
        let mut i = 0;
        while i < self.docs.len() {
            let d = &self.docs[i];
            let inside = d.path.as_ref().is_some_and(|p| p.starts_with(path));
            if inside && !d.is_dirty() {
                self.close(i);
            } else {
                i += 1;
            }
        }
        self.online_pages_trashed(path);
    }
}

/// The window that asks for a name, and the question before the trash.
pub(crate) fn windows(wb: &mut Workbench, ctx: &egui::Context, t: &'static Strings) {
    wb.file_jobs_poll(ctx);
    name_window(wb, ctx, t);
    trash_window(wb, ctx, t);
    refused_window(wb, ctx, t);
    // Until the windows are closed, what is under them cannot take the
    // keyboard.
    if wb.explorer.keys.back
        && !crate::modal::is_open(ctx)
        && wb.explorer.naming.is_none()
        && wb.explorer.trashing.is_none()
        && wb.explorer.refused.is_none()
    {
        wb.explorer.keys.back = false;
        wb.focus_explorer(ctx, None);
        // Its row shows then.
        ctx.request_repaint();
    }
}

fn name_window(wb: &mut Workbench, ctx: &egui::Context, t: &'static Strings) {
    let Some(mut b) = wb.explorer.naming.take() else {
        return;
    };
    let root = wb.root();
    let (title, action) = match &b.what {
        Naming::File(dir) => (
            fill(t.ex_new_file_in, &[&shown_dir(dir, root.as_deref())]),
            t.ex_create,
        ),
        Naming::Folder(dir) => (
            fill(t.ex_new_folder_in, &[&shown_dir(dir, root.as_deref())]),
            t.ex_create,
        ),
        Naming::Rename(path) => (
            fill(t.ex_rename_title, &[&shown(path, root.as_deref())]),
            t.ex_rename_button,
        ),
    };
    let target = wb.name_target(&b);
    // Told while it is typed; asked again of the disk once it is given.
    let taken = (target.as_ref().ok()).and_then(|to| wb.online_taken_at(to));
    let typed = !b.text.trim().is_empty();
    let mut done = None;
    let mut keep = true;
    let modal = crate::modal::ask(ctx, Id::unique("vyron-name"), |ui| {
        ui.set_width(400.0);
        crate::modal::is_title(&ui.heading(&title));
        ui.add_space(8.0);
        let id = Id::unique("vyron-name-field");
        let mut field = TextEdit::singleline(&mut b.text)
            .id(id)
            .desired_width(f32::INFINITY)
            // Read out by screen readers too; for a rename, hidden by the name.
            .hint_text(match b.what {
                Naming::Rename(_) => title.as_str(),
                _ => t.ex_name_hint,
            })
            .show(ui);
        if b.select {
            b.select = false;
            field.response.request_focus();
            // The name without its extension, ready to be typed over.
            let end = match (&b.what, b.text.rfind('.')) {
                (Naming::Rename(_), Some(dot)) if dot > 0 => b.text[..dot].chars().count(),
                _ => b.text.chars().count(),
            };
            field
                .state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::two(
                    egui::text::CCursor::new(0),
                    egui::text::CCursor::new(end),
                )));
            field.state.store(ui.ctx(), id);
        }
        ui.add_space(4.0);
        let problem = match &target {
            Err(p) if typed => problem_text(t, p, root.as_deref()),
            _ => taken.clone().unwrap_or_default(),
        };
        ui.label(RichText::new(problem).color(ui.visuals().error_fg_color));
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let ok = ui.add_enabled(
                target.is_ok() && taken.is_none(),
                egui::Button::new(RichText::new(action).strong()),
            );
            if ok.clicked() {
                done = target.clone().ok();
            }
            if ui.button(t.cancel).clicked() {
                keep = false;
            }
        });
        if ui.input(|i| i.key_pressed(Key::Enter))
            && let Ok(to) = &target
            && taken.is_none()
        {
            done = Some(to.clone());
        }
    });
    // A click outside does not lose the name being written.
    if modal.should_close() && !modal.backdrop_response.clicked() {
        keep = false;
    }
    if let Some(to) = done {
        wb.finish_naming(b, to);
    } else if keep {
        wb.explorer.naming = Some(b);
    }
}

/// A folder as the user knows it; the project itself by its name.
fn shown_dir(dir: &Path, root: Option<&Path>) -> String {
    if root == Some(dir) {
        dir.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    } else {
        shown(dir, root)
    }
}

/// The trash did not take it: whether it is deleted for good.
fn refused_window(wb: &mut Workbench, ctx: &egui::Context, t: &'static Strings) {
    let Some(refused) = wb.explorer.refused.clone() else {
        return;
    };
    let name = shown(&refused.path, wb.root().as_deref());
    let mut answer = None;
    let modal = crate::modal::ask(ctx, Id::unique("vyron-refused"), |ui| {
        ui.set_max_width(420.0);
        crate::modal::is_title(&ui.heading(fill(t.ex_for_good_question, &[&name])));
        ui.add_space(6.0);
        ui.label(fill(t.ex_for_good_why, &[&t.plain(&refused.why)]));
        ui.add_space(6.0);
        ui.label(match refused.path.is_dir() && !refused.path.is_symlink() {
            true => t.ex_for_good_folder,
            false => t.ex_for_good_file,
        });
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if ui.button(RichText::new(t.ex_for_good).strong()).clicked() {
                answer = Some(true);
            }
            let no = ui.button(t.cancel);
            if ui.memory(|m| m.focused().is_none()) {
                no.request_focus();
            }
            if no.clicked() {
                answer = Some(false);
            }
        });
    });
    if modal.should_close() && answer.is_none() {
        answer = Some(false);
    }
    if let Some(yes) = answer {
        wb.explorer.refused = None;
        if yes {
            wb.file_job(FileWork::Delete(refused.path));
        }
    }
}

fn trash_window(wb: &mut Workbench, ctx: &egui::Context, t: &'static Strings) {
    let Some(path) = wb.explorer.trashing.clone() else {
        return;
    };
    let name = shown(&path, wb.root().as_deref());
    // There, nothing brings it back.
    let there = wb.ssh_deleting(&path, &name);
    let mut answer = None;
    let modal = crate::modal::ask(ctx, Id::unique("vyron-trash"), |ui| {
        ui.set_max_width(400.0);
        let (title, text, button) = match &there {
            Some(there) => (there.title.clone(), there.text.as_str(), t.ss_delete),
            None => (
                fill(t.ex_trash_question, &[&name]),
                match path.is_dir() {
                    true => t.ex_trash_folder,
                    false => t.ex_trash_file,
                },
                t.ex_trash,
            ),
        };
        crate::modal::is_title(&ui.heading(title));
        ui.add_space(6.0);
        ui.label(text);
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if ui.button(RichText::new(button).strong()).clicked() {
                answer = Some(true);
            }
            let no = ui.button(t.cancel);
            if there.is_some() && ui.memory(|m| m.focused().is_none()) {
                no.request_focus();
            }
            if no.clicked() {
                answer = Some(false);
            }
        });
        if there.is_none() && ui.input(|i| i.key_pressed(Key::Enter)) {
            answer = Some(true);
        }
    });
    if modal.should_close() && answer.is_none() {
        answer = Some(false);
    }
    if let Some(yes) = answer {
        wb.explorer.trashing = None;
        if yes {
            wb.trash(path);
        }
    }
}

/// A path with its lines, counted from 1, as people write them:
/// `src/main.rs:12`, or `src/main.rs:12-18` for several.
pub(crate) fn with_lines(path: &str, first: usize, last: usize) -> String {
    if last > first {
        format!("{path}:{first}-{last}")
    } else {
        format!("{path}:{first}")
    }
}

impl Workbench {
    /// Copies the path of the active file from the folder of the project;
    /// with `lines`, the line of the caret or those of the selection too.
    pub(crate) fn copy_path(&mut self, lines: bool) {
        let t = self.strings();
        let root = self.root();
        let Some(d) = self.active_document() else {
            return;
        };
        let Some(path) = d.path.clone() else {
            self.say(Level::Info, t.path_none.to_owned());
            return;
        };
        let mut text = shown(&path, root.as_deref()).replace('\\', "/");
        if lines {
            let r = d.buffer.selection().range();
            let (first, _) = d.buffer.position_of(r.start);
            let (mut last, column) = d.buffer.position_of(r.end);
            // Lines selected down to the start of the next one: not that one.
            if last > first && column == 0 {
                last -= 1;
            }
            text = with_lines(&text, first + 1, last + 1);
        }
        if let Some(ctx) = self.repaint.get() {
            ctx.copy_text(text.clone());
        }
        self.editing.clipboard.push(&text);
        self.say(Level::Info, fill(t.path_copied, &[&text]));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::kittest::Queryable;

    fn wait_over(wb: &mut Workbench, ctx: &egui::Context) {
        let start = std::time::Instant::now();
        while !wb.explorer.file_jobs.is_empty() && start.elapsed().as_secs() < 10 {
            wb.file_jobs_poll(ctx);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(wb.explorer.file_jobs.is_empty(), "the work is over");
    }

    /// Saved while it goes to the trash, a file would come back.
    #[test]
    fn what_goes_to_the_trash_is_not_saved_meanwhile() {
        let mut wb = Workbench::new(crate::Options::default());
        wb.change_settings(|s| s.appearance.locale = Some(vyron_core::Locale::En));
        let ctx = egui::Context::default();
        let dir = std::env::temp_dir().join(format!("vyron-going-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("notes")).unwrap();
        let dir = real(&dir);
        let (folder, file) = (dir.join("notes"), dir.join("notes/a.txt"));
        std::fs::write(&file, "one\n").unwrap();
        wb.open_path(file.clone());
        wb.wait_until_idle();
        wb.docs[0].buffer.insert("mine, ");
        // A trash that takes its time.
        let (end, over) = std::sync::mpsc::channel::<()>();
        let gone = folder.clone();
        let job: FileThread = Box::new(move |_| {
            let _ = over.recv();
            let done = std::fs::remove_dir_all(gone).map_err(|e| e.to_string().into());
            (done, Changes::new(By::Person))
        });
        wb.start_file_job(FileWork::Trash(folder), job, Arc::default(), Arc::default());
        assert!(!wb.save(0));
        let said = wb.message().map(|m| m.text.clone()).unwrap_or_default();
        assert!(said.starts_with("a.txt is going to the trash"), "{said}");
        end.send(()).unwrap();
        wait_over(&mut wb, &ctx);
        assert!(!file.exists() && wb.docs[0].is_dirty());
        // Gone, it is saved if the person asks for it.
        assert!(wb.save(0));
        wb.wait_until_idle();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "mine, one\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Where there is no trash, nothing goes without a question.
    #[test]
    fn what_the_trash_refuses_is_deleted_only_after_a_question() {
        let mut wb = Workbench::new(crate::Options::default());
        wb.change_settings(|s| s.appearance.locale = Some(vyron_core::Locale::En));
        let ctx = egui::Context::default();
        let dir = std::env::temp_dir().join(format!("vyron-refused-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("notes")).unwrap();
        let folder = real(&dir).join("notes");
        std::fs::write(folder.join("a.txt"), "one\n").unwrap();
        let refuse = |wb: &mut Workbench, whole: bool| {
            let job: FileThread = Box::new(move |_| {
                let why = "no trash on this disk".to_owned();
                (Err(NotDone { why, whole }), Changes::new(By::Person))
            });
            let work = FileWork::Trash(folder.clone());
            wb.start_file_job(work, job, Arc::default(), Arc::default());
            wait_over(wb, &ctx);
        };
        // The trash has some of it: it is told, and nothing is offered.
        refuse(&mut wb, false);
        assert!(wb.explorer.refused.is_none());
        let said = wb.message().map(|m| m.text.clone()).unwrap_or_default();
        assert!(said.contains("no trash on this disk"), "{said}");
        refuse(&mut wb, true);
        assert!(folder.join("a.txt").exists());

        let mut h = egui_kittest::Harness::builder().build_ui_state(
            |ui, wb: &mut Workbench| windows(wb, ui.ctx(), wb.strings()),
            wb,
        );
        h.run();
        h.get_by_label_contains("no trash on this disk");
        // Enter does not delete: Cancel has the keyboard.
        h.key_press(Key::Enter);
        h.run();
        assert!(h.state().explorer.refused.is_none());
        assert!(folder.join("a.txt").exists());
        refuse(h.state_mut(), true);
        h.run();
        h.get_by_label("Delete for Good").click();
        h.run();
        wait_over(h.state_mut(), &ctx);
        assert!(!folder.exists() && dir.exists());
        let said = h.state().message().map(|m| m.text.clone());
        assert!(said.is_some_and(|s| s.contains("is deleted")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Nobody knows what a copy that was lost left: its folder is read again.
    #[test]
    fn a_copy_that_is_lost_is_told() {
        let mut wb = Workbench::new(crate::Options::default());
        wb.change_settings(|s| s.appearance.locale = Some(vyron_core::Locale::En));
        let folder = std::env::temp_dir();
        let work = FileWork::Copy {
            from: folder.join("vyron-lost"),
            to: folder.join("vyron-lost copy"),
            ask_name: true,
        };
        let job: FileThread = Box::new(|_| panic!("a bug in the work"));
        wb.start_file_job(work, job, Arc::default(), Arc::default());
        wait_over(&mut wb, &egui::Context::default());
        let told = wb.files_told();
        let whole = Changes::anything_in(By::Person, real(&folder));
        assert_eq!(told.iter().map(|c| &**c).collect::<Vec<_>>(), [&whole]);
        let said = wb.message().map(|m| m.text.clone()).unwrap_or_default();
        assert!(
            said.contains("vyron-lost copy” stopped unexpectedly"),
            "{said}"
        );
        assert!(wb.explorer.naming.is_none());
    }

    #[test]
    fn a_copy_runs_beside_the_interface_and_can_be_stopped() {
        let mut wb = Workbench::new(crate::Options::default());
        wb.change_settings(|s| s.appearance.locale = Some(vyron_core::Locale::En));
        let ctx = egui::Context::default();
        let dir = std::env::temp_dir().join(format!("vyron-filejob-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("out")).unwrap();

        // A copy that lasts until it is stopped.
        let done = Arc::new(AtomicUsize::new(0));
        let cancel = Arc::new(AtomicBool::new(false));
        let (count, stop) = (done.clone(), cancel.clone());
        let work = FileWork::Copy {
            from: dir.join("out"),
            to: dir.join("out copy"),
            ask_name: false,
        };
        let job: FileThread = Box::new(move |_| {
            count.store(7, Ordering::Relaxed);
            while !stop.load(Ordering::Relaxed) {
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            (Err(String::new().into()), Changes::new(By::Person))
        });
        wb.start_file_job(work, job, done, cancel);
        // Its thread may take a while to start on a busy computer.
        let start = std::time::Instant::now();
        while wb.explorer.file_jobs[0].done() != 7 && start.elapsed().as_secs() < 10 {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        wb.file_jobs_poll(&ctx);
        // Still running: the interface goes on, the count shown moves.
        assert_eq!(wb.explorer.file_jobs.len(), 1);
        assert!(wb.is_busy());
        assert_eq!(wb.explorer.file_jobs[0].done(), 7);
        wb.explorer.file_jobs[0].stop();
        wait_over(&mut wb, &ctx);
        let said = wb.message().map(|m| m.text.clone()).unwrap_or_default();
        // No folder open: the whole path is said.
        let copy = dir.join("out copy").display().to_string();
        let expected = format!("Copy of “{copy}” cancelled: nothing was left half copied.");
        assert_eq!(said, expected);
        assert!(!dir.join("out copy").exists());

        // A real duplicate: copied, then its name asked.
        std::fs::write(dir.join("out/a.txt"), "a").unwrap();
        wb.duplicate_file(&dir.join("out"));
        assert_eq!(wb.explorer.file_jobs.len(), 1, "the copy is not waited for");
        wait_over(&mut wb, &ctx);
        assert_eq!(
            std::fs::read_to_string(dir.join("out copy/a.txt")).unwrap(),
            "a"
        );
        let asked = wb.explorer.naming.as_ref().map(|b| b.what.clone());
        assert_eq!(asked, Some(Naming::Rename(dir.join("out copy"))));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
