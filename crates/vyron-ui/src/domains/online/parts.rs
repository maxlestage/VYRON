//! The files of the online project open that are not on this computer.
//!
//! They are in the project, and never in an editor: an empty text would be
//! saved over what others wrote. In place of one comes a page, that says it
//! and downloads the file. Nothing is made at their place either.
//!
//! What is on the disk always counts first: the list was made by a task, a
//! moment ago.

mod large;

use super::folders::Choosing;
use super::publish::Part;
use super::words::{Trouble, doing_text, list as names_of, shown};
use super::{Accepted, Access, Address, Copy, Fault, Host, Progress, Project, held, seen};
use crate::workbench::Workbench;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_core::paths::real;
use vyron_filesystem::{Away, DocumentId};
use vyron_forge::lfs::Now;
use vyron_git::online::{Brought, OnProgress, Pointer, Wanted};
use vyron_panel::task::{Ended, Task, Worker};
use vyron_panel::unread::Unread;
use vyron_settings::OpenFile;

/// What a project keeps of its files that are only online.
#[derive(Default)]
pub(crate) struct Parts {
    /// Which they are, once looked for.
    away: Option<Arc<Away>>,
    /// The list is that of now: nothing was written in the project since.
    sure: bool,
    /// Some are being downloaded.
    pub(super) download: Option<Download>,
    /// What the last download was for, and why it failed.
    pub(super) trouble: Option<(Order, Trouble)>,
    /// The window that chooses folders.
    pub(super) choosing: Choosing,
    /// The last update can still be undone: a download ends that.
    pub(super) undo: bool,
    /// The pages in place of their editors.
    pages: Vec<Page>,
    /// The one shown, unless a document is.
    shown: Option<PathBuf>,
    /// The document shown before a page was.
    before: Option<DocumentId>,
    /// How many large files are not here, once counted, and whether that can
    /// have changed since.
    pub(super) large: Option<usize>,
    pub(super) recount: bool,
    /// The page was just opened to stay: its button takes the keyboard.
    pub(super) focus: bool,
}

/// The page in place of the editor of a file.
#[derive(Clone)]
pub(crate) struct Page {
    /// The file, and where its caret and bookmarks go once it is here.
    pub file: OpenFile,
    /// It is a preview: the next one takes its place.
    pub preview: bool,
    /// The file came: it opens as soon as its page is shown.
    pub here: bool,
    /// What stands for its content, when it is a large file kept apart
    /// (Git LFS) that was not downloaded.
    pub large: Option<Pointer>,
    /// The person asked for it, and not the session of last time: if there is
    /// no such file, they are told.
    asked: bool,
}

impl Page {
    /// The name of the file.
    pub fn title(&self) -> String {
        let name = self.file.path.file_name();
        name.unwrap_or_default().to_string_lossy().into_owned()
    }
}

/// The pages of a project that was just left, for the session of its folder.
#[derive(Default)]
pub(crate) struct Left {
    folder: PathBuf,
    files: Vec<OpenFile>,
    shown: Option<PathBuf>,
}

/// What a download is for.
#[derive(Clone, Default)]
pub(crate) struct Order {
    /// The files or the folders asked for: that of the project for all of it.
    paths: Vec<PathBuf>,
    /// It is all of it.
    all: bool,
    /// Asked by the window that publishes, that shows the differences then.
    compares: bool,
    /// It is the content of a large file kept apart.
    large: bool,
}

/// Where a download is.
#[derive(Clone, Copy)]
pub(crate) enum Doing {
    /// That of files that are only online.
    Parts(Progress),
    /// That of a large file kept apart.
    Large(Now),
}

impl Order {
    /// Whether this file was asked for, alone or with its folder.
    pub fn has(&self, path: &Path) -> bool {
        self.paths.iter().any(|asked| path.starts_with(asked))
    }

    /// Whether it is the content of a large file kept apart.
    pub fn is_large(&self) -> bool {
        self.large
    }

    /// The file to be compared, when it is what for.
    pub fn compared(&self) -> Option<&Path> {
        self.paths
            .first()
            .filter(|_| self.compares)
            .map(PathBuf::as_path)
    }
}

/// Files being downloaded.
pub(super) struct Download {
    order: Order,
    progress: Option<Doing>,
    turn: u64,
    job: Task<Reply, Doing>,
}

/// How a download ended.
struct Reply {
    done: Result<Brought, Trouble>,
    /// What is still only online, when it could be known.
    away: Option<Arc<Away>>,
    accepted: Option<Accepted>,
}

/// Which files are only online, for a task. The list there `before` is given
/// back when nothing changed: the explorer does not read its folders again.
pub(super) fn list(
    copy: &Copy,
    folder: &Path,
    before: Option<&Arc<Away>>,
) -> Result<Arc<Away>, Fault> {
    let files = copy.away()?;
    let now = Away::new(folder, &files, copy.one_case()?, vyron_git::as_git_writes);
    Ok(match before {
        Some(before) if **before == now => before.clone(),
        _ => Arc::new(now),
    })
}

/// Downloads, for a task: the copy can be looked at while the network is
/// waited for. Everything, when nothing is named. The list there `before` is
/// given back when nothing came.
fn download(
    copy: &super::Shared,
    (folder, before): (&Path, Option<&Arc<Away>>),
    wanted: Option<&[Wanted]>,
    host: Host,
    turn: u64,
    w: &Worker<Doing>,
) -> Reply {
    let on = &mut |p| {
        w.send(Doing::Parts(p));
        !w.stopped()
    };
    let (address, access, used) = match host.access() {
        Ok(all) => all,
        Err(trouble) => {
            return Reply {
                done: Err(trouble),
                away: None,
                accepted: None,
            };
        }
    };
    let received = match wanted {
        Some(wanted) => seen(copy).download(wanted, &access, on),
        None => seen(copy).download_all(&access, on),
    };
    let accepted = (received.is_ok()).then(|| Accepted::new(&address, turn, used));
    let mut copy = held(copy);
    let done = received.and_then(|()| match wanted {
        Some(wanted) => {
            let brought = copy.bring(wanted, &access, on)?;
            finish(&mut copy, &access, on);
            Ok(brought)
        }
        None => copy.bring_all(&access, on),
    });
    // Stopped or cut, some came all the same.
    let away = (list(&copy, folder, before))
        .inspect_err(|fault| tracing::warn!("online project, files only online: {fault}"))
        .ok();
    Reply {
        done: done.map_err(Trouble::from),
        away,
        accepted,
    }
}

/// Makes the copy an ordinary one when all its files are here, one after the
/// other: nothing is left to be said of it then. It stays as it is when that
/// cannot be, and is asked again with the next download.
pub(super) fn finish(copy: &mut Copy, access: &Access, on: OnProgress) {
    let is_all_here = |copy: &Copy| -> Result<bool, Fault> {
        Ok(copy.is_light() && copy.away()?.is_empty() && copy.unseen()?.is_empty())
    };
    let done = match is_all_here(copy) {
        Ok(true) => copy.bring_all(access, on).map(|_| ()),
        Ok(false) => Ok(()),
        Err(fault) => Err(fault),
    };
    if let Err(fault) = done {
        tracing::warn!("online project, all its files are here: {fault}");
    }
}

impl Parts {
    /// Whether files are being downloaded.
    pub fn is_downloading(&self) -> bool {
        self.download.is_some()
    }

    /// A large file is being downloaded: nothing else has the copy until then.
    pub(super) fn holds_copy(&self) -> bool {
        self.download.as_ref().is_some_and(|d| d.order.large)
    }

    /// What kept a file from being compared is not said again.
    pub(super) fn forget_compared(&mut self) {
        self.trouble.take_if(|(order, _)| order.compares);
    }

    /// The host knows the person now: its refusal is not said again.
    pub(super) fn forget_sign_in(&mut self) {
        self.trouble.take_if(|(_, trouble)| trouble.is_sign_in());
    }

    /// Another download can be asked for: why the last one failed is not said
    /// again, but for a refusal that would come back.
    pub(super) fn forget_trouble(&mut self) {
        self.trouble.take_if(|(_, trouble)| !trouble.is_sign_in());
    }

    /// VYRON wrote in the project: the list can be that of before.
    pub(super) fn unsure(&mut self) {
        self.sure = false;
    }

    /// The list, for a look that compares the next one with it.
    pub(super) fn list(&self) -> Option<Arc<Away>> {
        self.away.clone()
    }

    fn page(&self, path: &Path) -> Option<&Page> {
        self.pages.iter().find(|page| page.file.path == path)
    }

    fn page_mut(&mut self, path: &Path) -> Option<&mut Page> {
        self.pages.iter_mut().find(|page| page.file.path == path)
    }

    /// Adds a page, or completes the one there. A preview takes the place of
    /// the one before.
    fn add(&mut self, page: Page) {
        if let Some(there) = self.page_mut(&page.file.path) {
            there.preview &= page.preview;
            there.here = page.here;
            there.large = page.large;
            there.asked |= page.asked;
            if (page.file.line, page.file.column) != (0, 0) {
                there.file.line = page.file.line;
                there.file.column = page.file.column;
            }
            return;
        }
        let before = self.pages.iter().position(|p| p.preview && page.preview);
        match before {
            Some(at) => self.pages[at] = page,
            None => self.pages.push(page),
        }
    }
}

impl Project {
    /// How many large files kept apart are not here, once counted.
    pub(crate) fn large_to_download(&self) -> usize {
        self.parts.large.unwrap_or_default()
    }

    /// Which of its files are only online, once known.
    pub(crate) fn away(&self) -> Option<&Arc<Away>> {
        self.parts.away.as_ref()
    }

    /// Why that list cannot be had.
    pub(crate) fn no_list(&self, t: &'static Strings) -> Option<String> {
        let trouble = self.trouble.as_ref();
        let trouble = trouble.filter(|_| self.parts.away.is_none())?;
        Some(self.told(trouble, t))
    }

    /// A trouble in words that are not about publishing.
    fn told(&self, trouble: &Trouble, t: &'static Strings) -> String {
        match trouble {
            Trouble::Fault(Fault::InUse) => Trouble::OtherWindow.text(t),
            trouble => trouble.text_at(self.address.kind(), t),
        }
    }

    /// The download that runs, in a line: what it does, whether it was asked to
    /// stop, and the name of the button that stops it. A large file is named:
    /// it is not what these windows are about.
    pub(crate) fn download_line(
        &self,
        t: &'static Strings,
    ) -> Option<(String, bool, &'static str)> {
        let (order, progress, stopping) = self.download()?;
        let text = doing_text(progress, &self.address, t);
        Some(if order.large {
            let text = format!("{} · {text}", self.order_name(order));
            (text, stopping, t.ob_stop)
        } else {
            (text, stopping, t.cancel)
        })
    }

    /// The download that runs: what for, where it is, and whether it was asked
    /// to stop.
    pub(crate) fn download(&self) -> Option<(&Order, Option<Doing>, bool)> {
        let download = self.parts.download.as_ref()?;
        let stopping = download.job.stopping();
        Some((&download.order, download.progress, stopping))
    }

    /// What a download is for, in a few words: the first one when they are
    /// many.
    pub(crate) fn order_name(&self, order: &Order) -> String {
        match &order.paths[..] {
            _ if order.all => self.address.full_name(),
            [one] => self.name_in(one),
            [first, ..] => format!("{} …", self.name_in(first)),
            [] => String::new(),
        }
    }

    /// The same for this file, asked for alone or with its folder.
    pub(crate) fn downloading(&self, path: &Path) -> Option<(Option<Doing>, bool)> {
        let (order, progress, stopping) = self.download()?;
        order.has(path).then_some((progress, stopping))
    }

    /// Why the last download asked for this file, or for its folder, failed.
    pub(crate) fn not_downloaded(&self, path: &Path) -> Option<&Trouble> {
        let (order, trouble) = self.parts.trouble.as_ref()?;
        order.has(path).then_some(trouble)
    }

    /// What the last download that failed was for, and why it did.
    pub(crate) fn last_trouble(&self) -> Option<(&Order, &Trouble)> {
        let (order, trouble) = self.parts.trouble.as_ref()?;
        Some((order, trouble))
    }

    /// A path relative to the opened folder.
    pub(crate) fn in_project(&self, path: &Path) -> PathBuf {
        path.strip_prefix(&self.folder)
            .unwrap_or(path)
            .to_path_buf()
    }

    /// Whether a download now ends what lets the last update be undone.
    pub(crate) fn ends_undo(&self) -> bool {
        self.parts.undo
    }

    /// The pages, in the order of their tabs.
    pub(crate) fn pages(&self) -> &[Page] {
        &self.parts.pages
    }

    /// A path of the project as a person reads it.
    pub(crate) fn name_in(&self, path: &Path) -> String {
        shown(path.strip_prefix(&self.folder).unwrap_or(path))
    }
}

/// What is known of a project some files of which are not here.
struct Elsewhere<'a> {
    folder: &'a Path,
    away: Option<&'a Arc<Away>>,
    /// Whether the list of those files is known.
    sure: bool,
    /// The project, when it is of another computer.
    ssh: Option<&'a crate::domains::ssh::Project>,
}

impl Elsewhere<'_> {
    /// That something of this name is there already.
    fn exists(&self, place: &Path, t: &'static Strings) -> String {
        let name = shown(place.strip_prefix(self.folder).unwrap_or(place));
        match self.ssh {
            Some(p) => fill(t.ss_exists, &[&name, &p.computer()]),
            None => fill(t.oa_exists, &[&name]),
        }
    }
}

impl Workbench {
    // ── What is only online ─────────────────────────────────────────────

    /// The online project open, when some of its files are only there.
    fn online_light(&self) -> Option<&Project> {
        self.online.project.as_ref().filter(|p| p.light)
    }

    /// The project open, when some of its files are not here: it is an online
    /// one, or one of another computer.
    fn elsewhere(&self) -> Option<Elsewhere<'_>> {
        if let Some(p) = self.ssh.project() {
            return Some(Elsewhere {
                folder: p.folder(),
                away: p.away(),
                sure: p.away().is_some(),
                ssh: Some(p),
            });
        }
        self.online_light().map(|p| Elsewhere {
            folder: &p.folder,
            away: p.away(),
            sure: p.parts.sure,
            ssh: None,
        })
    }

    /// Which files of the project open are only online, once known.
    pub(crate) fn away(&self) -> Option<&Arc<Away>> {
        self.elsewhere()?.away
    }

    /// What a reading of the project leaves out now. It reads nothing.
    pub(crate) fn unread(&self) -> Unread {
        let Some(p) = self.elsewhere() else {
            return Unread::Nothing;
        };
        let root = self.explorer.tree.as_ref().map(|t| t.root());
        match p.away {
            Some(away) => Unread::of(away, root.unwrap_or(p.folder)),
            None if p.sure => Unread::Nothing,
            None => Unread::Unsure,
        }
    }

    /// The next window says what its reading of the project left out.
    pub(crate) fn say_unread(&self, ctx: &egui::Context, read: &Unread) {
        let text = read.told(&self.unread(), self.strings());
        vyron_panel::modal::not_read(ctx, text);
    }

    /// Whether this file is in the project, and not on this computer.
    pub(crate) fn is_away(&self, path: &Path) -> bool {
        let Some(away) = self.away() else {
            return false;
        };
        path.symlink_metadata().is_err() && away.contains(&placed(path))
    }

    /// Whether something of this path is only online, a file or a folder. While
    /// the list is not known, it may be: nothing is said to be missing.
    pub(crate) fn online_has(&self, path: &Path) -> bool {
        let Some(place) = self.online_in_light(path) else {
            return false;
        };
        path.symlink_metadata().is_err()
            && match self.away() {
                Some(away) => away.is_part_of(&place),
                None => matches!(self.unread(), Unread::Unsure),
            }
    }

    /// The same by the list alone, that reads nothing on the disk.
    pub(crate) fn online_lists(&self, path: &Path) -> bool {
        self.away().is_some_and(|away| away.contains(path))
    }

    /// A path of the project open, as the system names it, when some of its
    /// files are only online.
    fn online_in_light(&self, path: &Path) -> Option<PathBuf> {
        let p = self.elsewhere()?;
        Some(placed(path)).filter(|place| place.starts_with(p.folder))
    }

    /// Why the list of what is only online cannot answer, if so.
    fn online_unsure(&self) -> Option<String> {
        let t = self.strings();
        if let Some(p) = self.ssh.project() {
            let unsure = p.away().is_none();
            return unsure.then(|| fill(t.ss_not_yet, &[&p.computer()]));
        }
        let p = self.online_light()?;
        match &p.trouble {
            _ if p.parts.sure => None,
            Some(trouble) => Some(fill(t.oa_not_known, &[&p.told(trouble, t)])),
            None => Some(t.oa_not_yet.to_owned()),
        }
    }

    /// Why no agent starts yet: it would take what is only online for missing.
    /// An older list is enough, the disk counting first.
    pub(crate) fn online_keeps_agents(&self) -> Option<String> {
        let unsure = matches!(self.unread(), Unread::Unsure);
        unsure.then(|| self.online_unsure()).flatten()
    }

    /// Why nothing can be made at this path: something of this name is only
    /// online, and the person never saw it.
    pub(crate) fn online_taken(&self, path: &Path) -> Option<String> {
        self.online_taken_at(&self.online_in_light(path)?)
    }

    /// The same for a path written as the explorer writes it: it reads
    /// nothing on the disk, to be asked at each image.
    pub(crate) fn online_taken_at(&self, place: &Path) -> Option<String> {
        let p = self.elsewhere()?;
        if !place.starts_with(p.folder) {
            return None;
        }
        if p.away.is_some_and(|away| away.in_the_way(place)) {
            return Some(p.exists(place, self.strings()));
        }
        self.online_unsure()
    }

    /// Why nothing can be made in this folder, whatever its name.
    pub(crate) fn online_no_folder(&self, dir: &Path) -> Option<String> {
        let place = self.online_in_light(dir)?;
        let p = self.elsewhere()?;
        if p.away.is_some_and(|away| away.is_no_folder(&place)) {
            return Some(p.exists(&place, self.strings()));
        }
        self.online_unsure()
    }

    /// Why this file or folder is not copied: it is not all on this computer.
    pub(crate) fn online_in_parts(&self, path: &Path) -> Option<String> {
        if self.is_ssh() {
            return self.ssh_not_whole(path);
        }
        let place = self.online_in_light(path)?;
        let p = self.online_light()?;
        if p.away().is_some_and(|away| away.is_part_of(&place)) {
            let name = p.name_in(&place);
            return Some(fill(self.strings().oa_not_whole, &[&name]));
        }
        self.online_unsure()
    }

    /// Why this file or folder is neither moved nor deleted.
    pub(crate) fn online_not_moved(&self, path: &Path) -> Option<String> {
        match self.is_ssh_folder(path) {
            true => self.ssh_not_moved(path),
            false => self.online_in_parts(path),
        }
    }

    /// Why this file or folder does not become that one.
    pub(crate) fn online_not_renamed(&self, from: &Path, to: &Path) -> Option<String> {
        (self.online_not_moved(from))
            .or_else(|| self.ssh_crosses(from, to))
            .or_else(|| self.online_taken(to))
    }

    /// Says why, when there is something to say.
    pub(crate) fn online_says_no(&mut self, why: Option<String>) -> bool {
        let Some(why) = why else {
            return false;
        };
        self.say(Level::Warn, why);
        true
    }

    /// Whether this document cannot be written: its file went away with an
    /// update, and the one online is not the one it was read from.
    pub(crate) fn online_keeps_from_writing(&mut self, path: &Path) -> bool {
        if self.elsewhere().is_none() || path.symlink_metadata().is_ok() {
            return false;
        }
        let why = self.online_taken(path);
        self.online_says_no(why)
    }

    /// The list of what is only online: `None` when everything is here.
    pub(super) fn online_listed(&mut self, away: Option<Arc<Away>>) {
        let Some(p) = &mut self.online.project else {
            return;
        };
        p.parts.sure = true;
        let same = match (&p.parts.away, &away) {
            (Some(before), Some(now)) => Arc::ptr_eq(before, now),
            (None, None) => true,
            _ => false,
        };
        if !same {
            p.parts.away = away.clone();
            if let Some(away) = &away {
                self.online_documents_away(&|path| away.named(path));
            }
            self.refresh_explorer();
            self.nvim_check_away();
            self.editing.md_links.checked.clear();
        }
        self.online_pages_again();
    }

    // ── The gate ────────────────────────────────────────────────────────

    /// Whether a file about to be opened is only online: its page is shown in
    /// place of an editor, or its folder in the explorer.
    pub(crate) fn online_gate(&mut self, path: &Path) -> bool {
        if self.online_light().is_none() || path.symlink_metadata().is_ok() {
            return false;
        }
        let (Some(place), Some(p)) = (self.online_in_light(path), self.online_light()) else {
            return false;
        };
        // Its document is still there, with changes of the person.
        let open = |d: &crate::document::Document| d.is_file(path) || d.is_file(&place);
        if !self.neovim_running() && self.docs.iter().any(open) {
            return false;
        }
        let at = match p.away() {
            Some(away) => match away.named(&place) {
                Some(name) => name,
                None if away.count_under(&place) > 0 => {
                    self.online_reveal(&place);
                    return true;
                }
                // Neither here nor there: the disk says it.
                None if p.parts.sure => return false,
                None => place,
            },
            None => place,
        };
        let goto = self.navigation.goto.take_if(|(asked, ..)| asked == path);
        let (line, column) = goto.map_or((0, 0), |(_, line, column)| (line, column));
        let preview = self.files.preview_wanted.as_deref() == Some(path);
        let file = OpenFile {
            line,
            column,
            ..large::plain(&at)
        };
        if preview {
            self.close_preview();
        }
        self.online_add_page(Page {
            file,
            preview,
            here: false,
            large: None,
            asked: true,
        });
        self.online_show_page(&at);
        true
    }

    /// One preview at a time, a document or a page: that of a document goes.
    fn close_preview(&mut self) {
        for i in (0..self.docs.len()).rev() {
            if self.docs[i].preview && !self.docs[i].is_dirty() {
                self.remove(i);
            }
        }
    }

    /// Shows a folder of the explorer, open.
    pub(crate) fn online_reveal(&mut self, dir: &Path) {
        if let Some(tree) = &mut self.explorer.tree {
            let mut read = tree.reveal(dir);
            if !tree.is_open(dir) {
                read.extend(tree.toggle(dir));
            }
            self.explorer.keys.cursor = Some(dir.to_path_buf());
            self.explorer.keys.scroll = true;
            self.layout.left = crate::workbench::LeftView::Explorer;
            self.read_dirs(read);
        }
    }

    // ── The pages ───────────────────────────────────────────────────────

    /// The page under the eyes: a document shown takes its place.
    pub(crate) fn online_page(&self) -> Option<&Page> {
        let parts = &self.online.project.as_ref()?.parts;
        let shown = parts.shown.as_deref()?;
        let page = parts.page(shown)?;
        (self.active.is_none() || self.neovim_running()).then_some(page)
    }

    fn online_add_page(&mut self, page: Page) {
        if let Some(p) = &mut self.online.project {
            p.parts.add(page);
        }
    }

    /// Shows a page; the file that came opens in its place.
    pub(crate) fn online_show_page(&mut self, path: &Path) {
        let before = self.active_document().map(|d| d.id);
        let neovim = self.neovim_running();
        let Some(p) = &mut self.online.project else {
            return;
        };
        let Some(page) = p.parts.page(path) else {
            return;
        };
        if page.here {
            self.online_open_page(path);
            return;
        }
        p.parts.focus = !page.preview;
        p.parts.shown = Some(path.to_path_buf());
        if !neovim {
            p.parts.before = before.or(p.parts.before);
            self.active = None;
        }
        self.focus_editor = false;
        if let Some(tree) = &mut self.explorer.tree {
            let read = tree.reveal(path);
            self.read_dirs(read);
        }
    }

    /// Something else is shown in the place of the page.
    pub(crate) fn online_hide_page(&mut self) {
        if let Some(p) = &mut self.online.project {
            p.parts.shown = None;
            p.parts.before = None;
        }
    }

    /// Whether the page was just opened to stay, once.
    pub(crate) fn online_page_focus(&mut self) -> bool {
        let project = self.online.project.as_mut();
        project.is_some_and(|p| std::mem::take(&mut p.parts.focus))
    }

    /// The preview is this document now: a page that was one goes.
    pub(crate) fn online_one_preview(&mut self, path: Option<PathBuf>) {
        if let Some(p) = &mut self.online.project {
            let is_it = |page: &Page| Some(&page.file.path) == path.as_ref();
            p.parts.pages.retain(|page| !page.preview || is_it(page));
        }
    }

    /// Makes the page of a preview one that stays.
    pub(crate) fn online_keep_page(&mut self, path: &Path) {
        let project = self.online.project.as_mut();
        if let Some(page) = project.and_then(|p| p.parts.page_mut(path)) {
            page.preview = false;
        }
    }

    /// Opens the file of a page: it is here. The page goes once it is read.
    fn online_open_page(&mut self, path: &Path) {
        let project = self.online.project.as_ref();
        let Some(page) = project.and_then(|p| p.parts.page(path)) else {
            return;
        };
        if page.preview {
            self.open_path_preview(path.to_path_buf());
        } else {
            self.open_path(path.to_path_buf());
        }
        if !self.files.opening.contains(path) {
            // Shown at once: a picture, Neovim, a document already there.
            self.online_close_page(path);
        }
    }

    /// A file was read, or could not be: its page goes, and its document gets
    /// what the page kept.
    pub(crate) fn online_came(&mut self, path: &Path) {
        let project = self.online.project.as_ref();
        let Some(page) = project.and_then(|p| p.parts.page(path)).cloned() else {
            return;
        };
        self.online_close_page(path);
        let Some(i) = self.docs.iter().position(|d| d.is_file(path)) else {
            return;
        };
        let doc = &mut self.docs[i];
        if !page.file.bookmarks.is_empty() {
            doc.bookmarks = crate::debug::Breakpoints::at(&page.file.bookmarks);
        }
        // Not where a search or a link just put it.
        if doc.buffer.caret_position() == (0, 0) {
            let at = doc.buffer.position_at(page.file.line, page.file.column);
            doc.buffer.set_caret(at, false);
            doc.view.scroll_to_caret = true;
        }
        if page.file.pinned && !doc.pinned {
            self.toggle_pin(i);
        }
    }

    /// Closes a page; what was shown before it is shown again.
    pub(crate) fn online_close_page(&mut self, path: &Path) {
        let neovim = self.neovim_running();
        let was_shown = self.online_page().is_some_and(|p| p.file.path == path);
        let Some(p) = &mut self.online.project else {
            return;
        };
        p.parts.pages.retain(|page| page.file.path != path);
        if p.parts.shown.as_deref() == Some(path) {
            p.parts.shown = None;
        }
        match (was_shown, neovim) {
            (true, true) => self.nvim_focus(),
            (true, false) => self.online_show_other(),
            (false, _) => {}
        }
    }

    /// No page nor document is shown any more: the last ones come back.
    fn online_show_other(&mut self) {
        let Some(p) = &mut self.online.project else {
            return;
        };
        let before = p.parts.before.take();
        let other = p.parts.pages.last().map(|page| page.file.path.clone());
        let last = self.docs.len().checked_sub(1);
        if let Some(i) = before.and_then(|id| self.index_of(id)).or(last) {
            self.activate(i);
        } else if let Some(other) = other {
            self.online_show_page(&other);
        }
    }

    /// The last document was closed: a page still there is shown.
    pub(crate) fn online_page_left(&mut self) {
        if self.docs.is_empty() && !self.neovim_running() && self.online_page().is_none() {
            self.online_show_other();
        }
    }

    /// A file or a folder has another name here: its pages follow it, and what
    /// is told of the download of a large one.
    pub(crate) fn online_pages_follow(&mut self, from: &Path, to: &Path) {
        let Some(p) = &mut self.online.project else {
            return;
        };
        let parts = &mut p.parts;
        let running = parts.download.as_mut().map(|d| &mut d.order);
        let failed = parts.trouble.as_mut().map(|(order, _)| order);
        let orders = running.into_iter().chain(failed).filter(|o| o.large);
        let pages = parts.pages.iter_mut().map(|page| &mut page.file.path);
        let paths = pages.chain(&mut parts.shown);
        for path in paths.chain(orders.flat_map(|order| &mut order.paths)) {
            if let Some(now) = vyron_filesystem::ops::moved(path, from, to) {
                *path = now;
            }
        }
    }

    /// A file or a folder was put in the trash: its pages go with it.
    pub(crate) fn online_pages_trashed(&mut self, gone: &Path) {
        let project = self.online.project.as_ref();
        let pages = project.into_iter().flat_map(|p| &p.parts.pages);
        let paths = pages.map(|page| page.file.path.clone());
        let paths: Vec<PathBuf> = paths.filter(|path| path.starts_with(gone)).collect();
        for path in paths {
            self.online_close_page(&path);
        }
    }

    /// The list changed: a page is that of a file still only online, or the
    /// file came, or there is no such file.
    fn online_pages_again(&mut self) {
        let Some(p) = &mut self.online.project else {
            return;
        };
        let away = p.parts.away.clone();
        let mut gone = Vec::new();
        let mut large = Vec::new();
        for page in &mut p.parts.pages {
            let path = page.file.path.clone();
            let there = path.symlink_metadata().is_ok();
            page.here = there && page.large.is_none();
            if there {
                // What is there may only stand for the file.
                large.extend(page.large.is_some().then_some(path));
                continue;
            }
            page.large = None;
            // As the project writes it: a link can have other capitals.
            match away.as_ref().and_then(|away| away.named(&path)) {
                Some(named) => {
                    if p.parts.shown.as_ref() == Some(&path) {
                        p.parts.shown = Some(named.clone());
                    }
                    page.file.path = named;
                    page.asked = false;
                }
                None => gone.push((path, page.asked)),
            }
        }
        for (path, asked) in gone {
            self.online_close_page(&path);
            if asked {
                // A folder that is only online is shown; of what is nowhere,
                // the disk says it.
                self.open_path(path);
            }
        }
        for path in large {
            self.online_peek_again(&path);
        }
        self.online_page_here();
    }

    /// The page shown gives its place to its file, if it came.
    fn online_page_here(&mut self) {
        if let Some(page) = self.online_page().filter(|page| page.here) {
            let path = page.file.path.clone();
            self.online_open_page(&path);
        }
    }

    /// The files of some documents are only online now; `place` tells where. A
    /// document without changes becomes the page of its file. One with changes
    /// stays, and is not written over a text its own did not begin from.
    fn online_documents_away(&mut self, place: &dyn Fn(&Path) -> Option<PathBuf>) {
        let mut show = None;
        for i in (0..self.docs.len()).rev() {
            let doc = &self.docs[i];
            let Some(path) = doc.path.clone().filter(|_| doc.saving.is_none()) else {
                continue;
            };
            if path.symlink_metadata().is_ok() {
                continue;
            }
            let Some(now) = place(&placed(&path)) else {
                continue;
            };
            if doc.is_dirty() {
                // Of one that moved, the disk says that it is gone.
                if now.file_name() == path.file_name() && now.parent() == path.parent() {
                    self.guard.disk.known_gone(doc.id);
                }
                continue;
            }
            if self.active == Some(i) && !self.neovim_running() {
                show = Some(now.clone());
            }
            self.online_document_to_page(i, now, None);
        }
        if let Some(path) = show {
            self.online_show_page(&path);
        }
    }

    /// The page of its file, now at `path`, takes the place of a document
    /// without changes.
    fn online_document_to_page(&mut self, i: usize, path: PathBuf, large: Option<Pointer>) {
        let doc = &self.docs[i];
        let (line, column) = doc.buffer.caret_position();
        let file = OpenFile {
            path,
            line,
            column,
            bookmarks: doc.bookmarks.lines(),
            pinned: doc.pinned,
            ..OpenFile::default()
        };
        let (preview, before) = (doc.preview, doc.path.clone());
        self.remove(i);
        // It is still there, as a page.
        self.tabs
            .closed
            .retain(|tab| Some(&tab.path) != before.as_ref());
        self.online_add_page(Page {
            file,
            preview,
            here: false,
            large,
            asked: false,
        });
    }

    /// Others moved files of this computer to these places, that were not
    /// downloaded.
    pub(super) fn online_moved_away(&mut self, files: &[PathBuf]) {
        let Some(folder) = self.online_trusts().filter(|_| !files.is_empty()) else {
            return;
        };
        self.online_documents_away(&|path| {
            // Its name tells which one it was, when only one has it.
            path.strip_prefix(&folder).ok()?;
            let mut same = files.iter().filter(|f| f.file_name() == path.file_name());
            let one = same.next().filter(|_| same.next().is_none())?;
            Some(
                one.components()
                    .fold(folder.clone(), |to, part| to.join(part)),
            )
        });
        let text = fill(self.strings().oa_now_away, &[&names_of(files)]);
        self.say(Level::Info, text);
    }

    /// Goes to the tab after the one shown, or to the one before: the documents
    /// first, then the pages. False without a page: the documents do it.
    fn online_step_tab(&mut self, back: bool) -> bool {
        let Some(p) = self.online.project.as_ref() else {
            return false;
        };
        let pages: Vec<PathBuf> = (p.parts.pages.iter())
            .map(|page| page.file.path.clone())
            .collect();
        if pages.is_empty() {
            return false;
        }
        let docs = self.docs.len();
        let shown = self.online_page().map(|page| &page.file.path);
        let place = shown.and_then(|shown| pages.iter().position(|p| p == shown));
        let all = docs + pages.len();
        let next = match place.map(|i| docs + i).or(self.active) {
            Some(at) if back => (at + all - 1) % all,
            Some(at) => (at + 1) % all,
            None => 0,
        };
        match next.checked_sub(docs) {
            None => self.activate(next),
            Some(i) => self.online_show_page(&pages[i]),
        }
        true
    }

    /// Runs a command of the tabs on the pages; false when the documents
    /// answer it.
    pub(crate) fn online_run_tabs(&mut self, command: vyron_core::CommandId) -> bool {
        use vyron_core::CommandId as C;
        let shown = self.online_page().map(|page| page.file.path.clone());
        match command {
            C::NextTab => self.online_step_tab(false),
            C::PreviousTab => self.online_step_tab(true),
            C::CloseTab => match shown {
                Some(path) => {
                    self.online_close_page(&path);
                    true
                }
                None => false,
            },
            C::CloseTabsToRight => {
                // They come after the documents.
                if let Some(p) = &mut self.online.project {
                    let pages = &mut p.parts.pages;
                    let at = pages
                        .iter()
                        .position(|p| Some(&p.file.path) == shown.as_ref());
                    pages.truncate(at.map_or(0, |at| at + 1));
                }
                false
            }
            C::CloseAllTabs | C::CloseSavedTabs | C::CloseOtherTabs => {
                let kept = shown.filter(|_| command == C::CloseOtherTabs);
                if let Some(p) = &mut self.online.project {
                    let kept = kept.as_ref();
                    p.parts.pages.retain(|p| Some(&p.file.path) == kept);
                    if kept.is_none() && p.parts.shown.take().is_some() && self.active.is_none() {
                        self.online_show_other();
                    }
                }
                // And the documents, that have the same order.
                false
            }
            _ => false,
        }
    }

    // ── The session ─────────────────────────────────────────────────────

    /// The files of the pages, for the session of this folder, and the one
    /// shown.
    pub(crate) fn online_session(&self, folder: &Path) -> (Vec<OpenFile>, Option<PathBuf>) {
        if let Some(p) = &self.online.project
            && folder.starts_with(&p.folder)
        {
            let files = p.parts.pages.iter().map(|page| page.file.clone());
            let shown = self.online_page().map(|page| page.file.path.clone());
            return (files.collect(), shown);
        }
        let left = &self.online.left;
        if left.folder.as_os_str().is_empty() || !folder.starts_with(&left.folder) {
            return (Vec::new(), None);
        }
        (left.files.clone(), left.shown.clone())
    }

    /// A file of the session of last time that is not on the disk: its page
    /// comes back at once, if it can be one. False when it cannot.
    pub(crate) fn online_page_back(&mut self, file: &OpenFile) -> bool {
        if file.path.symlink_metadata().is_ok() {
            return false;
        }
        let Some(place) = self.online_in_light(&file.path) else {
            return false;
        };
        self.online_add_page(Page {
            file: OpenFile {
                path: place,
                ..file.clone()
            },
            preview: false,
            here: false,
            large: None,
            asked: false,
        });
        true
    }

    /// The project is left, and its pages with it.
    pub(super) fn online_leave_pages(&mut self) {
        let Some(folder) = self.online_trusts() else {
            return;
        };
        let (files, shown) = self.online_session(&folder);
        if shown.is_some() && !self.neovim_running() {
            let before = self.online.project.as_ref().and_then(|p| p.parts.before);
            let last = self.docs.len().checked_sub(1);
            if let Some(i) = before.and_then(|id| self.index_of(id)).or(last) {
                self.activate(i);
            }
        }
        self.online.left = Left {
            folder,
            files,
            shown,
        };
    }

    // ── Downloading ─────────────────────────────────────────────────────

    /// Downloads a file that is only online, or all that a folder holds.
    pub(crate) fn online_download(&mut self, path: &Path, folder: bool) {
        let order = Order {
            paths: vec![path.to_path_buf()],
            ..Order::default()
        };
        self.online_order(order, folder);
    }

    /// What a small button that downloads says besides: that the last update
    /// cannot be undone any more.
    pub(crate) fn online_download_ends_undo(&self) -> Option<&'static str> {
        let ends = self.online.project.as_ref().is_some_and(Project::ends_undo);
        ends.then(|| self.strings().oa_ends_undo)
    }

    /// Downloads files that are only online: the project follows what they
    /// say then. They are relative to the opened folder.
    pub(crate) fn online_download_files(&mut self, files: &[String]) {
        let root = self.explorer.tree.as_ref().map(|t| t.root().to_path_buf());
        if let Some(root) = root {
            self.online_download_from(&root, files);
        }
    }

    /// The same, for files relative to a folder of the project, whatever leads
    /// to it.
    pub(crate) fn online_download_from(&mut self, folder: &Path, files: &[String]) {
        if self.online_trusts().is_none() && !self.is_ssh() {
            return;
        }
        let Some(folder) = self.away().and_then(|away| away.folder(folder)) else {
            return;
        };
        let place = |file: &String| {
            file.split('/')
                .fold(folder.clone(), |at, part| at.join(part))
        };
        let order = Order {
            paths: files.iter().map(place).collect(),
            ..Order::default()
        };
        self.online_order(order, false);
    }

    /// Downloads all that these folders hold.
    pub(super) fn online_download_folders(&mut self, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        let order = Order {
            paths,
            ..Order::default()
        };
        self.online_order(order, true);
    }

    /// Downloads all that is only online: the project is an ordinary one then.
    pub(crate) fn online_download_all(&mut self) {
        let Some(folder) = self.online_trusts() else {
            return;
        };
        let order = Order {
            paths: vec![folder],
            all: true,
            ..Order::default()
        };
        self.online_order(order, true);
    }

    /// Downloads the online version of a file that something wrote here: the
    /// window that publishes shows both then. `path` is relative to the opened
    /// folder.
    pub(crate) fn online_compare(&mut self, path: &Path) {
        let Some(folder) = self.online_trusts() else {
            return;
        };
        let order = Order {
            paths: vec![path.components().fold(folder, |at, part| at.join(part))],
            compares: true,
            ..Order::default()
        };
        self.online_order(order, false);
    }

    /// Shows the differences with the online version that came.
    fn online_compared(&mut self, order: &Order) {
        let Some(p) = &mut self.online.project else {
            return;
        };
        let file = order
            .compared()
            .and_then(|file| file.strip_prefix(&p.folder).ok());
        if let Some(file) = file.filter(|_| p.publishing.open) {
            p.publishing.selected = Some((file.to_path_buf(), Part::Now));
            self.online_publish(None);
        }
    }

    /// The copy, when a download can start, and what it is for, relative to the
    /// opened folder. Says what it waits for otherwise.
    fn online_ready(&mut self, order: &Order) -> Option<(super::Shared, Vec<PathBuf>)> {
        let t = self.strings();
        let p = self.online.project.as_mut()?;
        if p.is_at_work() {
            self.say(Level::Info, t.oh_busy.to_owned());
            return None;
        }
        let inside = |path: &PathBuf| path.strip_prefix(&p.folder).ok().map(Path::to_path_buf);
        let paths = order.paths.iter().map(inside).collect::<Option<_>>()?;
        let Some(copy) = p.copy() else {
            // Tried again if it was not possible: that can be over.
            self.say(Level::Info, t.oa_not_yet.to_owned());
            self.online_hold();
            return None;
        };
        p.parts.trouble = None;
        Some((copy, paths))
    }

    /// Starts a download, of folders or of files.
    fn online_order(&mut self, order: Order, folders: bool) {
        if self.is_ssh() {
            self.ssh_bring(&order.paths);
            return;
        }
        let Some((copy, paths)) = self.online_ready(&order) else {
            return;
        };
        let Some(p) = &self.online.project else {
            return;
        };
        let (dir, address, root) = (p.dir.clone(), p.address.clone(), p.folder.clone());
        let wanted: Option<Vec<Wanted>> = match folders {
            _ if order.all => None,
            true => Some(paths.into_iter().map(Wanted::Folder).collect()),
            false => Some(vec![Wanted::Files(paths)]),
        };
        let before = p.parts.list();
        let host = self.online_host_of(&address);
        let turn = self.online_turn();
        // It ends a moment after the project is closed.
        let noted = self.online.ours.note(&dir);
        let work = move |w: &Worker<Doing>| {
            let _noted = noted;
            let known = (&*root, before.as_ref());
            download(&copy, known, wanted.as_deref(), host, turn, w)
        };
        let job = Task::spawn("vyron-online-download", &self.repaint, work);
        if let Some(p) = &mut self.online.project {
            p.parts.download = Some(Download {
                order,
                progress: None,
                turn,
                job,
            });
        }
    }

    /// Asks the download to stop: what came whole stays.
    pub(crate) fn online_stop_download(&self) {
        let project = self.online.project.as_ref();
        if let Some(download) = project.and_then(|p| p.parts.download.as_ref()) {
            download.job.stop();
        }
    }

    /// Asks who the person is for the host of the project open.
    pub(crate) fn online_project_sign_in(&mut self) {
        if let Some(address) = self.online.project.as_ref().map(|p| p.address.clone()) {
            self.online_give_token(&address);
        }
    }

    /// Takes what the download gave.
    pub(super) fn online_download_poll(&mut self) {
        let Some(p) = &mut self.online.project else {
            return;
        };
        let Some(download) = &mut p.parts.download else {
            return;
        };
        if let Some(progress) = download.job.items().pop() {
            download.progress = Some(progress);
        }
        let Some(ended) = download.job.poll() else {
            return;
        };
        let turn = download.turn;
        let order = download.order.clone();
        let dir = p.dir.clone();
        p.parts.download = None;
        p.parts.recount = true;
        if !order.large {
            p.parts.unsure();
        }
        // A look that began before knows less.
        p.looking = None;
        p.stale = true;
        let key = p.address.account().to_owned();
        let kind = p.address.kind();
        let reply = match ended {
            Ended::Done(reply) => reply,
            Ended::Lost => Reply {
                done: Err(Trouble::Lost),
                away: None,
                accepted: None,
            },
        };
        if let Some(accepted) = reply.accepted {
            self.online_accept(accepted);
        }
        let t = self.strings();
        let on_page = self.online_page().map(|page| page.file.path.clone());
        let choosing = (self.online.project.as_ref()).is_some_and(|p| p.parts.choosing.open);
        let mut said = Vec::new();
        let mut level = Level::Info;
        match &reply.done {
            Ok(brought) => {
                // The page gives its place to the file.
                let alone = on_page
                    .as_ref()
                    .is_some_and(|page| order.paths == [page.clone()]);
                match brought.files.len() {
                    0 if order.all && brought.not_held.is_empty() => {
                        said.push(t.oa_whole.to_owned());
                    }
                    0 => {}
                    _ if alone => {}
                    1..=8 => said.push(fill(t.oa_here, &[&names_of(&brought.files)])),
                    n => said.push(fill(t.oa_came, &[&n])),
                }
                // Of the one to compare, the person knows it.
                if !brought.kept.is_empty() && !order.compares {
                    level = Level::Warn;
                    said.push(fill(t.oa_kept, &[&names_of(&brought.kept)]));
                }
                if !brought.not_held.is_empty() {
                    level = Level::Warn;
                    said.push(fill(t.oa_not_held, &[&names_of(&brought.not_held)]));
                }
            }
            // What was asked to stop needs no word.
            Err(Trouble::Fault(Fault::Cancelled)) => {}
            Err(trouble) => {
                level = Level::Warn;
                if *trouble == Trouble::Forgotten {
                    self.online_token_gone(&key, turn);
                }
                // The page says it, with what helps; so do the windows.
                let on_page = on_page.is_some_and(|page| order.has(&page));
                if !on_page && !choosing && !order.compares {
                    said.push(trouble.text_at(kind, t));
                }
                if let Some(p) = &mut self.online.project {
                    p.parts.trouble = Some((order.clone(), trouble.clone()));
                }
            }
        }
        if reply.done.is_ok()
            && !order.large
            && let Some(p) = &mut self.online.project
        {
            // What it was opened for is done.
            p.parts.choosing.close();
        }
        if !said.is_empty() {
            self.say(level, said.join(" "));
        }
        if reply.away.is_some() {
            self.online_listed(reply.away);
        }
        if order.large && reply.done.is_ok() {
            self.online_large_came(&order);
        }
        self.online_shelf_again(&dir);
        if order.compares && reply.done.is_ok() {
            self.online_compared(&order);
        }
        // One with changes, whose file had gone: it is there again, and may
        // not be the one its text began from.
        for i in 0..self.docs.len() {
            if self.docs[i].is_dirty() {
                self.look_at_file(i);
            }
        }
        self.git_texts_again();
        self.git_refresh();
    }

    // ── For the tests ───────────────────────────────────────────────────

    /// Opens a project with these folders only, the rest staying online.
    #[doc(hidden)]
    pub fn open_online_light(
        &mut self,
        address: &Address,
        branch: &str,
        folders: &[PathBuf],
        access: &Access,
    ) -> Result<(), Fault> {
        let Some(root) = self.paths.as_ref().map(|p| p.online.clone()) else {
            return Err(Fault::Gone);
        };
        let on = &mut |_| true;
        let copy = Copy::open_light(&root, address, branch, folders, access, on)?;
        self.online_opened(copy);
        Ok(())
    }
}

/// Where a path leads, its own name kept: a link is not what it leads to.
pub(crate) fn placed(path: &Path) -> PathBuf {
    // `..` in a folder that is not here is followed by its name.
    let path = path
        .components()
        .fold(PathBuf::new(), |at, part| match part {
            Component::ParentDir => {
                let mut at = real(&at);
                at.pop();
                at
            }
            part => at.join(part),
        });
    match (path.parent(), path.file_name()) {
        (Some(dir), Some(name)) => real(dir).join(name),
        _ => real(&path),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_through_folders_that_are_not_here_is_followed() {
        let here = real(&std::env::temp_dir());
        for (written, place) in [
            ("no-such/a.md", "no-such/a.md"),
            ("no-such/../other/a.md", "other/a.md"),
            ("no-such/deep/../../a.md", "a.md"),
            ("./no-such/./a.md", "no-such/a.md"),
        ] {
            let wanted = place.split('/').fold(here.clone(), |p, name| p.join(name));
            assert_eq!(placed(&here.join(written)), wanted, "{written}");
        }
    }
}
