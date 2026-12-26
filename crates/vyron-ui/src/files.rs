//! What the explorer does to files: new file, new folder, rename, trash,
//! copy the path, show in the file manager, open a terminal there. A small
//! window asks for the name, and says what is wrong with it.

pub use vyron_editor_view::files::Dragged;

use crate::workbench::Workbench;
use egui::{Id, Key, RichText, TextEdit};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_core::paths::{itself, shown};
use vyron_core::process::plain;
use vyron_filesystem::ops::{self, NameProblem};
use vyron_filesystem::project::Job;
use vyron_filesystem::{By, Changes, What};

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
}

/// The work of a copy or a trashing, as its thread runs it.
type FileThread = Box<dyn FnOnce(&AtomicBool) -> Result<(), String> + Send>;

/// A copy or a trashing running.
pub(crate) struct FileJob {
    pub(crate) work: FileWork,
    thread: Job<Result<(), String>>,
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

/// The menu of a row that is only online: `path` is the file, or the folder.
/// Nothing else can be done with it before it is here.
pub(crate) fn away_menu(
    ui: &mut egui::Ui,
    t: &Strings,
    path: &Path,
    is_dir: bool,
    root: &Path,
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
    is_root: bool,
    picked: Option<&Path>,
    clip: Option<&FileClip>,
) -> Option<FileAction> {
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
        item(ui, t.ex_trash, FileAction::Trash(path.to_path_buf()));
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
            FileAction::Rename(path)
            | FileAction::Trash(path)
            | FileAction::Copy(path)
            | FileAction::Cut(path)
            | FileAction::Duplicate(path) => self.online_in_parts(path),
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
        let job: FileThread = match &work {
            FileWork::Copy { from, to, .. } => {
                let (from, to) = (from.clone(), to.clone());
                Box::new(move |_| {
                    ops::copy_all_with(&from, &to, &count, &stop).map_err(|e| {
                        // Stopped: said apart, not as a failure.
                        if e.kind() == std::io::ErrorKind::Interrupted {
                            String::new()
                        } else {
                            e.to_string()
                        }
                    })
                })
            }
            FileWork::Trash(path) => {
                let path = path.clone();
                Box::new(move |_| ops::to_trash(&path))
            }
        };
        self.start_file_job(work, job, done, cancel);
    }

    fn start_file_job(
        &mut self,
        work: FileWork,
        job: FileThread,
        done: Arc<AtomicUsize>,
        cancel: Arc<AtomicBool>,
    ) {
        let thread = Job::start(job, self.waker());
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
            let Some(result) = self.explorer.file_jobs[i].thread.answer() else {
                i += 1;
                continue;
            };
            let job = self.explorer.file_jobs.remove(i);
            self.file_job_over(job.work, result);
        }
        if !self.explorer.file_jobs.is_empty() {
            // The number of files copied moves.
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
    }

    fn file_job_over(&mut self, work: FileWork, result: Result<(), String>) {
        let t = self.strings();
        let root = self.root();
        match (work, result) {
            (FileWork::Copy { to, ask_name, .. }, Ok(())) => {
                self.copied(&to);
                if ask_name {
                    self.ask_name(Naming::Rename(to));
                }
            }
            (FileWork::Copy { to, .. }, Err(e)) if e.is_empty() => {
                self.copied(&to);
                let name = shown(&to, root.as_deref());
                self.say(Level::Info, fill(t.ex_copy_stopped, &[&name]));
            }
            (FileWork::Copy { to, .. }, Err(e)) => {
                self.copied(&to);
                let text = fill(t.ex_failed, &[&shown(&to, root.as_deref()), &e]);
                self.say(Level::Error, text);
            }
            (FileWork::Trash(path), Ok(())) => self.trashed(&path),
            (FileWork::Trash(path), Err(e)) => {
                let name = shown(&path, root.as_deref());
                self.say(Level::Error, fill(t.ex_failed, &[&name, &e]));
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
            Naming::Rename(from) => self.online_in_parts(from),
            Naming::File(_) | Naming::Folder(_) => None,
        };
        let why = why.or_else(|| self.online_taken(&to));
        if self.online_says_no(why) {
            return;
        }
        let result = match &b.what {
            Naming::File(_) => ops::create_file(&to),
            Naming::Folder(_) => ops::create_folder(&to),
            Naming::Rename(from) => {
                // The servers first change what refers to it, then it moves.
                if !self.lsp_will_rename(from, &to) {
                    self.rename_path(from, &to);
                }
                return;
            }
        };
        if let Err(e) = result {
            let text = fill(t.ex_failed, &[&shown(&to, root.as_deref()), &e]);
            self.say(Level::Error, text);
            return;
        }
        match &b.what {
            Naming::File(_) => {
                self.files_changed(Changes::one(By::Person, itself(&to), What::Created));
                self.explorer_show(&to);
                self.open_path(to);
            }
            Naming::Folder(_) => {
                self.files_changed(Changes::one(By::Person, itself(&to), What::Created));
                self.explorer_show(&to);
                if let Some(tree) = &mut self.explorer.tree
                    && !tree.is_open(&to)
                {
                    let read = tree.toggle(&to);
                    self.read_dirs(read.into_iter().collect());
                }
            }
            Naming::Rename(_) => {}
        }
    }

    /// Renames a file or a folder; its documents follow it. False when it
    /// could not.
    pub(crate) fn rename_path(&mut self, from: &Path, to: &Path) -> bool {
        let why = self.online_not_renamed(from, to);
        if self.online_says_no(why) {
            return false;
        }
        // Before: where the case of a name does not count, the old one leads
        // to the new one afterwards.
        let left = itself(from);
        if let Err(e) = ops::rename(from, to) {
            let t = self.strings();
            let root = self.root();
            let text = fill(t.ex_failed, &[&shown(to, root.as_deref()), &e]);
            self.say(Level::Error, text);
            return false;
        }
        // The documents of the file, or of the files in the folder, follow
        // it.
        for d in &mut self.docs {
            if let Some(p) = d.path.as_ref().and_then(|p| ops::moved(p, from, to)) {
                d.set_path(p);
            }
        }
        self.online_pages_follow(from, to);
        let moved = What::Moved { from: left };
        self.files_changed(Changes::one(By::Person, itself(to), moved));
        self.explorer_show(to);
        self.lsp_did_rename(from, to);
        self.markdown_links_follow(from, to);
        true
    }

    /// A copy is over; stopped or failed, what is already there is told too.
    fn copied(&mut self, to: &Path) {
        // A link that leads to nothing is one too.
        if to.symlink_metadata().is_ok() {
            self.files_changed(Changes::one(By::Person, itself(to), What::Created));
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
        let why = self.online_in_parts(&path);
        if self.online_says_no(why) {
            return;
        }
        self.file_job(FileWork::Trash(path));
    }

    /// What follows once a file or a folder is in the trash.
    fn trashed(&mut self, path: &Path) {
        let t = self.strings();
        let name = shown(path, self.root().as_deref());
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
        self.files_changed(Changes::one(By::Person, itself(path), What::Deleted));
        self.say(Level::Info, fill(t.ex_trashed, &[&name]));
    }
}

/// The window that asks for a name, and the question before the trash.
pub(crate) fn windows(wb: &mut Workbench, ctx: &egui::Context, t: &'static Strings) {
    wb.file_jobs_poll(ctx);
    name_window(wb, ctx, t);
    trash_window(wb, ctx, t);
    // Until the windows are closed, what is under them cannot take the
    // keyboard.
    if wb.explorer.keys.back
        && !crate::modal::is_open(ctx)
        && wb.explorer.naming.is_none()
        && wb.explorer.trashing.is_none()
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
        ui.heading(&title);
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

fn trash_window(wb: &mut Workbench, ctx: &egui::Context, t: &'static Strings) {
    let Some(path) = wb.explorer.trashing.clone() else {
        return;
    };
    let name = shown(&path, wb.root().as_deref());
    let mut answer = None;
    let modal = crate::modal::ask(ctx, Id::unique("vyron-trash"), |ui| {
        ui.set_max_width(400.0);
        ui.heading(fill(t.ex_trash_question, &[&name]));
        ui.add_space(6.0);
        ui.label(if path.is_dir() {
            t.ex_trash_folder
        } else {
            t.ex_trash_file
        });
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if ui.button(RichText::new(t.ex_trash).strong()).clicked() {
                answer = Some(true);
            }
            if ui.button(t.cancel).clicked() {
                answer = Some(false);
            }
        });
        if ui.input(|i| i.key_pressed(Key::Enter)) {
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

    fn wait_over(wb: &mut Workbench, ctx: &egui::Context) {
        let start = std::time::Instant::now();
        while !wb.explorer.file_jobs.is_empty() && start.elapsed().as_secs() < 10 {
            wb.file_jobs_poll(ctx);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(wb.explorer.file_jobs.is_empty(), "the work is over");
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
            Err(String::new())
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
