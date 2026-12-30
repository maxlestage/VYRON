//! The project as a whole, in the interface: Go to File, the search in every
//! file, and opening a file at a given line.

use crate::chrome::icon_button;
use crate::look::{Palette, mix, strong};
use crate::palette::{Mode, PaletteState};
use crate::workbench::{LeftView, Workbench};
use egui::text::LayoutJob;
use egui::{
    Align2, FontId, Id, Margin, Rect, RichText, ScrollArea, Sense, TextEdit, TextFormat, Ui, pos2,
    vec2,
};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_core::paths::real;
use vyron_core::search::Query;
use vyron_core::{CommandId, Strings};
use vyron_filesystem::project::{Found, Job, Replaced, list_files, replace, search};
use vyron_filesystem::{By, Changes, PathFilter, What};
use vyron_git::online::Pointer;
use vyron_panel::host::Host;
use vyron_panel::task::{Ended, Task, Writes};
use vyron_panel::unread::{self, Unread};

const CASE: &str = "\u{EAB1}";
const WORD: &str = "\u{EB7E}";

/// The files of the project, for Go to File and the search.
#[derive(Default)]
pub struct ProjectFiles {
    root: PathBuf,
    /// The files, relative to the root, with `/` between folders.
    names: Option<Arc<Vec<String>>>,
    /// Those that are only online, for Go to File: they come after.
    away: Arc<Vec<String>>,
    /// What was not there when they were listed.
    unread: Unread,
    /// Some came or went since: they are listed again once they are needed.
    stale: bool,
    /// Which listing this is: what was found in another is found again.
    turn: usize,
    job: Option<Job<(Vec<String>, Vec<String>)>>,
}

impl ProjectFiles {
    /// Whether they are being listed.
    #[cfg(test)]
    pub(crate) fn is_busy(&self) -> bool {
        self.job.is_some()
    }

    /// The project is left: its names are not those of the next one.
    pub(crate) fn leave(&mut self) {
        *self = ProjectFiles {
            // What was found in the listing before is found again.
            turn: self.turn + 1,
            ..ProjectFiles::default()
        };
    }
}

/// The search in the project.
#[derive(Default)]
pub struct ProjectSearch {
    /// What is looked for.
    pub query: String,
    /// Whether `a` and `A` differ.
    pub case_sensitive: bool,
    /// Whole words only.
    pub whole_word: bool,
    /// The query is a regular expression.
    pub regex: bool,
    /// The field takes the keyboard at the next frame.
    pub focus: bool,
    /// The fields of the files to include and to exclude are shown.
    pub filters: bool,
    /// The files searched, as patterns: `src, *.rs`.
    pub include: String,
    /// The files not searched, as patterns: `*.test.*, generated/`.
    pub exclude: String,
    /// The query of the results shown, or being searched.
    searched: Option<(PathBuf, Query, PathFilter)>,
    /// Files were written since it started: it is to be done again.
    stale: bool,
    /// The one going on is the same as the one before, done again: what that
    /// one found still stands meanwhile.
    again: bool,
    /// What was not there when it was searched.
    unread: Unread,
    results: Option<Arc<Found>>,
    /// The results, and how many files that would have been searched are only
    /// online.
    job: Option<Job<(Found, usize)>>,
    /// The files whose lines are hidden.
    folded: HashSet<PathBuf>,
    /// The field of the replacement is shown.
    pub replacing: bool,
    /// Where the field of the search is in the searches typed before.
    recall: crate::recall::Recall,
    /// Where the field of the replacement is in the replacements before.
    recall_replace: crate::recall::Recall,
    /// What the matches become.
    pub replace: String,
    /// A replacement keeps the case of what it replaces.
    pub preserve_case: bool,
    /// The question before replacing in every file is asked.
    confirm: bool,
    /// Asked with Enter: the search on the other computer too.
    there: bool,
    /// The files that are not open, being written: what was replaced, and
    /// what to tell.
    replace_job: Option<Task<(Replaced, Changes)>>,
    /// The project it writes in: it may be left meanwhile.
    replacing_in: PathBuf,
    /// What was replaced in the open files, while the others are written.
    replaced_open: Replaced,
}

impl ProjectSearch {
    /// What is searched now, and in which files; none when nothing is.
    pub(crate) fn asked(&self) -> Option<(&Query, &PathFilter)> {
        let (_, query, filter) = self.searched.as_ref()?;
        (query.text.chars().count() >= 2 && query.error().is_none()).then_some((query, filter))
    }

    /// Whether a search or a replacement runs.
    pub(crate) fn is_busy(&self) -> bool {
        self.job.is_some() || self.replace_job.is_some()
    }

    /// The project is left: what was found in it goes, what is looked for
    /// stays. A replacement going on ends: half done would be worse.
    pub(crate) fn leave(&mut self) {
        self.searched = None;
        self.stale = false;
        self.results = None;
        self.job = None;
        self.unread = Unread::default();
        self.folded.clear();
        self.confirm = false;
    }
}

/// The names of some files of the project.
type Names = Arc<Vec<String>>;

fn names_of(files: Vec<PathBuf>) -> Vec<String> {
    files
        .into_iter()
        .map(|p| {
            p.components()
                .map(|c| c.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/")
        })
        .collect()
}

impl Workbench {
    /// A function that wakes the interface up, for the threads.
    pub(crate) fn waker(&self) -> impl Fn() + Send + Sync + 'static {
        let slot = self.repaint.clone();
        move || {
            if let Some(ctx) = slot.get() {
                ctx.request_repaint();
            }
        }
    }

    /// Like [`Self::waker`], for something that may wait a little: a new
    /// frame comes within the time given, and many calls in that time
    /// make one frame.
    pub(crate) fn waker_after(&self) -> impl Fn(std::time::Duration) + Send + Sync + 'static {
        let slot = self.repaint.clone();
        move |after| {
            if let Some(ctx) = slot.get() {
                ctx.request_repaint_after(after);
            }
        }
    }

    /// What ended in the project of `root`, as it is said: with its name when
    /// it is not the one open any more.
    pub(crate) fn of_project(&self, root: &std::path::Path, text: String) -> String {
        if self.open_root().as_deref() == Some(root) {
            return text;
        }
        let name = vyron_core::paths::name_of(root);
        fill(self.strings().in_project, &[&name, &text])
    }

    /// Lists the files of the project again, on a thread.
    pub(crate) fn list_project_files(&mut self) {
        let Some(root) = self.explorer.tree.as_ref().map(|t| t.root().to_path_buf()) else {
            self.project.files = ProjectFiles::default();
            return;
        };
        if self.project.files.root != root {
            self.project.files = ProjectFiles {
                root: root.clone(),
                turn: self.project.files.turn,
                ..ProjectFiles::default()
            };
        }
        let exclude = self.explorer.exclude.clone();
        let wake = self.waker();
        self.project.files.unread = self.unread();
        self.project.files.stale = false;
        let away = self.away().cloned();
        self.project.files.job = Some(Job::start(
            move |stop| {
                let here = list_files(&root, &exclude, stop).0;
                let left = away.map(|away| away.left_out(&root, &exclude, &here));
                (names_of(here), names_of(left.unwrap_or_default()))
            },
            wake,
        ));
    }

    /// Lists the files again when some came, or went away.
    fn list_files_that_came(&mut self) {
        let files = &self.project.files;
        let moved = files.stale || !files.unread.is(&self.unread());
        if files.names.is_some() && files.job.is_none() && moved {
            self.list_project_files();
        }
    }

    /// Files changed: the list of them is to be read again if some came or
    /// went, and what is looked for is looked for again if it is shown. Not
    /// for what the person saves: the results they go through would move.
    pub(crate) fn project_follow(&mut self, changes: &Changes) {
        let moved = changes.files.iter().any(|c| c.what != What::Written);
        self.project.files.stale |= moved || !changes.under.is_empty();
        self.project.search.stale |= changes.document.is_none();
    }

    /// The files Go to File looks among: those here, then those that are only
    /// online, and which listing it is.
    pub(crate) fn go_to_files(&mut self) -> Option<(Names, Names, usize)> {
        self.list_files_that_came();
        let files = &self.project.files;
        Some((files.names.clone()?, files.away.clone(), files.turn))
    }

    /// The files of the project, if they were listed.
    pub(crate) fn project_file_names(&self) -> Option<Arc<Vec<String>>> {
        self.project.files.names.clone()
    }

    /// The files of the project, listed if they were not yet.
    pub(crate) fn want_project_files(&mut self) -> Option<Arc<Vec<String>>> {
        if self.project.files.names.is_none() && self.project.files.job.is_none() {
            self.list_project_files();
        }
        self.list_files_that_came();
        self.project.files.names.clone()
    }

    /// Opens the palette for commands, files or a line; again, it closes.
    pub(crate) fn open_palette(&mut self, mode: Mode) {
        if self.app.palette.as_ref().is_some_and(|p| p.mode == mode) {
            self.app.palette = None;
            return;
        }
        if matches!(mode, Mode::Files | Mode::CompareWith) {
            self.list_project_files();
        }
        self.app.palette = Some(PaletteState {
            mode,
            ..PaletteState::default()
        });
    }

    /// Shows the search of the project, in one folder only.
    pub(crate) fn search_in_folder(&mut self, dir: &std::path::Path) {
        let rel = self
            .explorer
            .tree
            .as_ref()
            .and_then(|t| dir.strip_prefix(t.root()).ok())
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_default();
        self.project.search.include = if rel.is_empty() {
            String::new()
        } else {
            format!("./{rel}")
        };
        self.project.search.filters |= !rel.is_empty();
        self.open_project_search();
    }

    /// Shows the search of the project, with the selected text.
    pub(crate) fn open_project_search(&mut self) {
        self.layout.left = LeftView::Search;
        if !self.config.settings.layout.left_sidebar {
            self.change_settings(|s| s.layout.left_sidebar = true);
        }
        let selected = self
            .active_document()
            .map(|d| d.buffer.selected_text())
            .filter(|s| !s.trim().is_empty() && !s.contains('\n'));
        if let Some(s) = selected {
            self.project.search.query = s;
        }
        self.project.search.focus = true;
    }

    /// Takes the answers of the threads.
    pub(crate) fn poll_project(&mut self) {
        if let Some((names, away)) = self.project.files.job.as_ref().and_then(Job::answer) {
            let files = &mut self.project.files;
            files.names = Some(Arc::new(names));
            files.away = Arc::new(away);
            files.turn += 1;
            files.job = None;
        }
        if let Some((found, left)) = self.project.search.job.as_ref().and_then(Job::answer) {
            if let Unread::Files(_, count) = &mut self.project.search.unread {
                *count = left;
            }
            // The question asked shows how many there are now.
            self.project.search.confirm &= found.lines > 0;
            self.project.search.results = Some(Arc::new(found));
            self.project.search.job = None;
        }
        let replaced = self.project.search.replace_job.as_mut();
        if let Some(ended) = replaced.and_then(Task::poll) {
            self.project.search.replace_job = None;
            self.replaced_on_disk(ended);
        }
    }

    /// Replaces the matches of the search: in every file of the results, or
    /// in one of them. Open files change in the editor, as one step to undo;
    /// the others are written on a thread.
    pub(crate) fn replace_in_project(&mut self, only: Option<PathBuf>) {
        let (Some(found), Some((root, mut query, _))) = (
            self.project.search.results.clone(),
            self.project.search.searched.clone(),
        ) else {
            return;
        };
        query.preserve_case = self.project.search.preserve_case;
        if query.error().is_some() || self.project.search.replace_job.is_some() {
            return;
        }
        self.project.search.confirm = false;
        let with = self.project.search.replace.clone();
        let mut closed = Vec::new();
        let mut open = Replaced::default();
        for f in &found.files {
            if only.as_ref().is_some_and(|o| *o != f.path) {
                continue;
            }
            let path = root.join(&f.path);
            match self.docs.iter().position(|d| d.is_file(&path)) {
                Some(i) => {
                    let d = &mut self.docs[i];
                    let edits = query.replacements_by_line(&d.buffer.text(), &with);
                    if edits.is_empty() {
                        continue;
                    }
                    // The person protects it, as those that are not open: on
                    // the disk, or here.
                    if d.buffer.is_read_only() {
                        let there = path.metadata();
                        let why = match there.is_ok_and(|m| m.permissions().readonly()) {
                            true => "the file is read-only",
                            false => "it is read-only in VYRON",
                        };
                        open.failed.push((f.path.clone(), why.to_owned()));
                        continue;
                    }
                    d.buffer.apply_edits(&edits);
                    open.files += 1;
                    open.matches += edits.len();
                }
                None => closed.push(f.path.clone()),
            }
        }
        self.project.search.replaced_open = open;
        self.project.search.replacing_in.clone_from(&root);
        if closed.is_empty() {
            self.finish_replace(Replaced::default());
            return;
        }
        let t = self.strings();
        let online = self.online_holds_file(&root);
        // A tool: a file that the person protects is left alone. It waits for
        // the disk after each: the window is free, and a power cut empties none.
        let mut door = self.door(&root);
        let writes = Writes::begin_in(&root);
        self.project.search.replace_job =
            Some(Task::spawn("vyron-replace", &self.repaint, move |worker| {
                let _writes = writes;
                // What stands for a large file is not its text: written over,
                // nothing would tell any more that it can be downloaded.
                let mut left = Vec::new();
                if online {
                    closed.retain(|file| match Pointer::at(&root.join(file)) {
                        Some(pointer) => {
                            let why = fill(t.ob_page, &[&t.size(pointer.size())]);
                            left.push((file.clone(), why));
                            false
                        }
                        None => true,
                    });
                }
                let stop = worker.stop_flag();
                let mut done = replace(&mut door, &root, &closed, &query, &with, stop);
                done.failed.extend(left);
                (done, door.close())
            }));
    }

    /// The files that are not open were written, or the work was lost on the
    /// way: then any of them may have been.
    fn replaced_on_disk(&mut self, ended: Ended<(Replaced, Changes)>) {
        match ended {
            Ended::Done((done, changes)) => {
                self.files_changed(changes);
                self.finish_replace(done);
            }
            Ended::Lost => {
                let root = std::mem::take(&mut self.project.search.replacing_in);
                self.project.search.replaced_open = Replaced::default();
                let t = self.strings();
                let title = t.command(CommandId::ReplaceInProject);
                let text = fill(t.task_lost, &[&title]);
                let text = self.of_project(&root, text);
                self.files_changed(Changes::anything_in(By::Tool, real(&root)));
                self.say(Level::Error, text);
                self.project.search.searched = None;
            }
        }
    }

    /// Says what the replacement did, and searches again.
    fn finish_replace(&mut self, done: Replaced) {
        let open = std::mem::take(&mut self.project.search.replaced_open);
        let t = self.strings();
        let (matches, files) = (open.matches + done.matches, open.files + done.files);
        let failed = open.failed.iter().chain(&done.failed);
        let left: Vec<String> = failed
            .map(|(path, why)| {
                let why = t.plain(why);
                let why = why.trim_end_matches('.');
                fill(t.replace_failed, &[&self.shown_path(path), &why])
            })
            .collect();
        let root = std::mem::take(&mut self.project.search.replacing_in);
        let nothing = files == 0 && !left.is_empty();
        let written = (!nothing).then(|| fill(t.replaced_in_files, &[&matches, &files]));
        if let Some((level, text)) = vyron_tools::written_and_left(t, written, &left) {
            let text = self.of_project(&root, text);
            self.say(level, text);
        }
        self.project.search.searched = None;
    }

    /// Starts the search again if what is looked for changed.
    pub(crate) fn search_if_changed(&mut self) {
        let Some(root) = self.explorer.tree.as_ref().map(|t| t.root().to_path_buf()) else {
            return;
        };
        let query = Query {
            text: self.project.search.query.clone(),
            case_sensitive: self.project.search.case_sensitive,
            whole_word: self.project.search.whole_word,
            regex: self.project.search.regex,
            preserve_case: false,
        };
        let filter = PathFilter::new(&self.project.search.include, &self.project.search.exclude);
        let wanted = Some((root.clone(), query.clone(), filter.clone()));
        // Files that came since are searched too, or written: once this search
        // is over, or it never would be when they are all the time.
        let unread = self.unread();
        let shown = &mut self.project.search;
        if shown.searched == wanted {
            let same = !shown.stale && shown.unread.is(&unread);
            if same || shown.job.is_some() {
                return;
            }
        } else {
            // It was about something else.
            shown.confirm = false;
        }
        shown.again = shown.searched == wanted;
        shown.unread = unread;
        shown.searched = wanted;
        shown.stale = false;
        if query.text.chars().count() < 2 || query.error().is_some() {
            self.project.search.job = None;
            self.project.search.results = None;
            return;
        }
        // The files open with changes are searched as they are in the editor.
        let open: HashMap<PathBuf, String> = self
            .docs
            .iter()
            .filter(|d| d.is_dirty())
            .filter_map(|d| {
                let rel = d.path.as_ref()?.strip_prefix(&root).ok()?.to_path_buf();
                Some((rel, d.buffer.text()))
            })
            .collect();
        let exclude = self.explorer.exclude.clone();
        let wake = self.waker();
        let away = self.away().cloned();
        self.project.search.job = Some(Job::start(
            move |stop| {
                let mut files = list_files(&root, &exclude, stop).0;
                let left = away.map_or(0, |away| {
                    let left = away.left_out(&root, &exclude, &files);
                    left.iter().filter(|f| filter.allows(f)).count()
                });
                files.retain(|f| filter.allows(f));
                (search(&root, &files, &query, &open, stop), left)
            },
            wake,
        ));
    }

    /// Opens a file and puts the caret at a line and a column, from 0.
    pub(crate) fn open_at(&mut self, path: PathBuf, line: usize, column: usize) {
        let path = std::fs::canonicalize(&path).unwrap_or(path);
        self.navigation.goto = Some((path.clone(), line, column));
        self.open_path(path);
        self.apply_goto();
    }

    /// Puts the caret where it was asked, once the file is open.
    pub(crate) fn apply_goto(&mut self) {
        let Some((path, line, column)) = self.navigation.goto.clone() else {
            return;
        };
        let Some(i) = self.docs.iter().position(|d| d.is_file(&path)) else {
            if !self.files.opening.contains(&path) {
                self.navigation.goto = None;
            }
            return;
        };
        self.navigation.goto = None;
        if !self.files.left_behind.contains(&path) {
            self.come_forward(i);
        }
        let d = &mut self.docs[i];
        let at = d.buffer.position_at(line, column);
        d.buffer.set_caret(at, false);
        d.view.scroll_to_caret = true;
    }
}

/// The search of the project, in the left sidebar.
pub fn search_view(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    if wb.explorer.tree.is_none() {
        ui.add_space(8.0);
        ui.label(RichText::new(t.files_no_folder).color(colors.text_muted));
        return;
    }
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let chevron = if wb.project.search.replacing {
            crate::icons::CHEVRON_DOWN
        } else {
            crate::icons::CHEVRON_RIGHT
        };
        let open = wb.project.search.replacing;
        if icon_button(ui, chevron, t.replace_toggle, 20.0, open, colors).clicked() {
            wb.project.search.replacing ^= true;
            wb.project.search.confirm = false;
        }
        let id = Id::unique("vyron-project-search");
        let searches = wb.state.searches.clone();
        crate::recall::keys(
            ui,
            id,
            &mut wb.project.search.query,
            &searches,
            &mut wb.project.search.recall,
        );
        let r = ui.add(
            TextEdit::singleline(&mut wb.project.search.query)
                .hint_text(t.project_search_hint)
                .font(FontId::proportional(13.5))
                .desired_width(ui.available_width() - 3.0 * 28.0)
                .margin(Margin::symmetric(6, 5))
                .id(id),
        );
        if std::mem::take(&mut wb.project.search.focus) {
            r.request_focus();
        }
        if r.changed() {
            wb.project.search.recall.typed();
        }
        // Enter: the files that are only on the other computer too.
        if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            wb.project.search.there = true;
        }
        // Left, or Enter: kept for the next times.
        if r.lost_focus() && wb.project.search.query.chars().count() >= 2 {
            let query = wb.project.search.query.clone();
            wb.remember_search(&query);
        }
        let case = wb.project.search.case_sensitive;
        if icon_button(ui, CASE, t.match_case, 24.0, case, colors).clicked() {
            wb.project.search.case_sensitive ^= true;
        }
        let word = wb.project.search.whole_word;
        if icon_button(ui, WORD, t.whole_word, 24.0, word, colors).clicked() {
            wb.project.search.whole_word ^= true;
        }
        let regex = wb.project.search.regex;
        if icon_button(ui, crate::find::REGEX, t.use_regex, 24.0, regex, colors).clicked() {
            wb.project.search.regex ^= true;
        }
    });
    if wb.project.search.replacing {
        replace_row(wb, ui, t, colors);
    }
    filter_rows(wb, ui, t, colors);
    wb.search_if_changed();
    if std::mem::take(&mut wb.project.search.there) {
        wb.ssh_search();
    }
    ui.add_space(8.0);
    let status = if wb.project.search.query.chars().count() < 2 {
        t.search_empty.to_owned()
    } else if wb.project.search.job.is_some() {
        t.search_running.to_owned()
    } else {
        match &wb.project.search.results {
            Some(found) if found.lines == 0 => t.no_matches.to_owned(),
            Some(found) => match (found.lines, found.files.len()) {
                (1, _) => t.search_results_one.to_owned(),
                (lines, 1) => fill(t.search_results_one_file, &[&lines]),
                (lines, files) => fill(t.search_results, &[&lines, &files]),
            },
            None => String::new(),
        }
    };
    let error = Query {
        text: wb.project.search.query.clone(),
        regex: wb.project.search.regex,
        ..Query::default()
    }
    .error();
    if let Some(error) = error {
        ui.label(
            RichText::new(format!("{} : {error}", t.bad_regex))
                .size(12.0)
                .color(colors.error),
        );
        return;
    }
    ui.label(RichText::new(status).size(12.0).color(colors.text_muted));
    // "Nothing found" is only true of the files that are here. What is offered
    // for the others does not go away while the same search is done again: the
    // person may be about to click it.
    let stands = wb.project.search.job.is_none() || wb.project.search.again;
    if stands && wb.project.search.results.is_some() {
        let there = crate::view::search_there(wb, ui, t, colors);
        let unread = wb.project.search.unread.text(t).filter(|_| !there);
        unread::line(ui, unread.as_deref(), colors);
    }
    if let Some(found) = wb.project.search.results.clone()
        && found.truncated
    {
        let max = vyron_filesystem::project::MAX_RESULTS;
        ui.label(
            RichText::new(fill(t.search_truncated, &[&max]))
                .size(11.5)
                .color(colors.warning),
        );
    }
    ui.add_space(4.0);
    let Some(found) = wb.project.search.results.clone() else {
        return;
    };
    if wb.project.search.confirm {
        confirm_card(wb, ui, &found, t, colors);
    }
    let preview = wb.project.search.replacing.then(|| {
        let query = wb
            .project
            .search
            .searched
            .as_ref()
            .map(|(_, q, _)| Query {
                preserve_case: wb.project.search.preserve_case,
                ..q.clone()
            })
            .unwrap_or_default();
        let ready = query.ready();
        (query, wb.project.search.replace.clone(), ready)
    });
    let mut replace_file = None;
    let root = wb.files_root();
    let mut open: Option<(PathBuf, usize, usize)> = None;
    ScrollArea::vertical()
        .id_salt("vyron-search-results")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for file in &found.files {
                let folded = wb.project.search.folded.contains(&file.path);
                let (rect, r) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::click());
                // Painted: a screen reader hears the path and the count.
                r.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::Role::Button,
                        true,
                        format!("{} ({})", file.path.display(), file.lines.len()),
                    )
                });
                let painter = ui.painter();
                if r.hovered() {
                    painter.rect_filled(rect, 6.0, mix(colors.surface, colors.text, 0.05));
                }
                let chevron = if folded {
                    crate::icons::CHEVRON_RIGHT
                } else {
                    crate::icons::CHEVRON_DOWN
                };
                painter.text(
                    rect.left_center() + vec2(10.0, 0.0),
                    Align2::CENTER_CENTER,
                    chevron,
                    FontId::proportional(12.0),
                    colors.text_muted,
                );
                let name = file
                    .path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let dir = file
                    .path
                    .parent()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default();
                let galley = painter.layout_no_wrap(name.clone(), strong(12.5), colors.text);
                let w = galley.size().x;
                painter.galley(
                    pos2(rect.left() + 22.0, rect.center().y - galley.size().y / 2.0),
                    galley,
                    colors.text,
                );
                let count = file.lines.len().to_string();
                let badge =
                    painter.layout_no_wrap(count, FontId::proportional(11.0), colors.text_muted);
                let bw = badge.size().x + 12.0;
                let pill = Rect::from_center_size(
                    pos2(rect.right() - bw / 2.0 - 4.0, rect.center().y),
                    vec2(bw, 17.0),
                );
                painter.rect_filled(pill, 8.5, mix(colors.surface, colors.text, 0.08));
                painter.galley(pill.center() - badge.size() / 2.0, badge, colors.text_muted);
                let mut pill = pill;
                if preview.is_some() && (r.hovered() || r.has_focus()) {
                    let spot = Rect::from_center_size(
                        pos2(pill.left() - 14.0, rect.center().y),
                        vec2(22.0, 22.0),
                    );
                    let mut b = ui.new_child(egui::UiBuilder::new().max_rect(spot));
                    if icon_button(
                        &mut b,
                        crate::find::REPLACE_ALL,
                        t.replace_in_file,
                        20.0,
                        false,
                        colors,
                    )
                    .on_hover_text(t.replace_in_file)
                    .clicked()
                    {
                        replace_file = Some(file.path.clone());
                    }
                    pill = pill.union(spot);
                }
                let painter = ui.painter();
                let clip = Rect::from_min_max(
                    pos2(rect.left(), rect.top()),
                    pos2(pill.left() - 6.0, rect.bottom()),
                );
                painter.with_clip_rect(clip).text(
                    pos2(rect.left() + 28.0 + w, rect.center().y),
                    Align2::LEFT_CENTER,
                    &dir,
                    FontId::proportional(11.0),
                    colors.text_muted,
                );
                let r = r.on_hover_text(wb.shown_path(&file.path));
                if r.clicked() {
                    if folded {
                        wb.project.search.folded.remove(&file.path);
                    } else {
                        wb.project.search.folded.insert(file.path.clone());
                    }
                }
                if folded {
                    continue;
                }
                for m in &file.lines {
                    let (rect, r) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::click());
                    let r = r.on_hover_cursor(egui::CursorIcon::PointingHand);
                    r.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::Role::Button,
                            true,
                            format!("{}: {}", m.line + 1, m.text.trim()),
                        )
                    });
                    if r.clicked() {
                        open = Some((root.join(&file.path), m.line, m.column));
                    }
                    if !ui.is_rect_visible(rect) {
                        continue;
                    }
                    let painter = ui.painter();
                    if r.hovered() {
                        painter.rect_filled(rect, 6.0, mix(colors.surface, colors.text, 0.05));
                    }
                    let mut job = LayoutJob::default();
                    let plain = TextFormat::simple(FontId::monospace(11.5), colors.text_muted);
                    let lit = TextFormat {
                        color: colors.text,
                        background: mix(colors.surface, colors.warning, 0.3),
                        ..TextFormat::simple(FontId::monospace(11.5), colors.text)
                    };
                    let old = TextFormat {
                        color: colors.text_muted,
                        background: mix(colors.surface, colors.error, 0.22),
                        strikethrough: egui::Stroke::new(1.0, colors.text_muted),
                        ..TextFormat::simple(FontId::monospace(11.5), colors.text)
                    };
                    let new = TextFormat {
                        color: colors.text,
                        background: mix(colors.surface, colors.success, 0.25),
                        ..TextFormat::simple(FontId::monospace(11.5), colors.text)
                    };
                    // What each match becomes, when the replacement is shown.
                    let becomes: Option<HashMap<usize, String>> =
                        preview.as_ref().map(|(query, with, ready)| {
                            if query.regex || query.preserve_case {
                                ready
                                    .replacements(&m.text, with)
                                    .into_iter()
                                    .map(|(r, s)| (r.start, s))
                                    .collect()
                            } else {
                                m.ranges.iter().map(|r| (r.start, with.clone())).collect()
                            }
                        });
                    let chars: Vec<char> = m.text.chars().collect();
                    let mut at = 0;
                    for range in &m.ranges {
                        let before: String = chars[at..range.start].iter().collect();
                        job.append(&before, 0.0, plain.clone());
                        let hit: String = chars[range.clone()].iter().collect();
                        match becomes.as_ref().and_then(|b| b.get(&range.start)) {
                            Some(with) => {
                                job.append(&hit, 0.0, old.clone());
                                job.append(with, 0.0, new.clone());
                            }
                            None => job.append(&hit, 0.0, lit.clone()),
                        }
                        at = range.end;
                    }
                    let rest: String = chars[at..].iter().collect();
                    job.append(&rest, 0.0, plain.clone());
                    let galley = ui.fonts_mut(|f| f.layout_job(job));
                    let number = painter.layout_no_wrap(
                        (m.line + 1).to_string(),
                        FontId::monospace(10.5),
                        mix(colors.text_muted, colors.surface, 0.3),
                    );
                    painter.galley(
                        pos2(rect.left() + 24.0, rect.center().y - number.size().y / 2.0),
                        number,
                        colors.text_muted,
                    );
                    let clip = Rect::from_min_max(
                        pos2(rect.left() + 56.0, rect.top()),
                        pos2(rect.right() - 4.0, rect.bottom()),
                    );
                    painter.with_clip_rect(clip).galley(
                        pos2(rect.left() + 56.0, rect.center().y - galley.size().y / 2.0),
                        galley,
                        colors.text,
                    );
                }
            }
        });
    if let Some((path, line, column)) = open {
        wb.open_at(path, line, column);
    }
    if let Some(file) = replace_file {
        wb.replace_in_project(Some(file));
    }
}

/// The field of the replacement, and the button that replaces everywhere.
/// The fields of the files to include and to exclude, behind a button.
fn filter_rows(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    let active = !wb.project.search.include.trim().is_empty()
        || !wb.project.search.exclude.trim().is_empty();
    ui.horizontal(|ui| {
        ui.add_space(ui.available_width() - 24.0);
        let on = wb.project.search.filters || active;
        if icon_button(
            ui,
            crate::icons::ELLIPSIS,
            t.search_filters,
            24.0,
            on,
            colors,
        )
        .clicked()
        {
            wb.project.search.filters ^= true;
        }
    });
    if !wb.project.search.filters {
        return;
    }
    let field = |ui: &mut Ui, label: &str, hint: &str, text: &mut String, id: &str| {
        ui.label(RichText::new(label).size(11.5).color(colors.text_muted));
        ui.add(
            TextEdit::singleline(text)
                .hint_text(hint)
                .font(FontId::monospace(12.5))
                .desired_width(f32::INFINITY)
                .margin(Margin::symmetric(6, 4))
                .id(Id::unique(id)),
        )
        .on_hover_text(t.search_filters_tip);
    };
    field(
        ui,
        t.files_to_include,
        "src, *.rs, ./docs",
        &mut wb.project.search.include,
        "vyron-search-include",
    );
    ui.add_space(2.0);
    field(
        ui,
        t.files_to_exclude,
        "*.test.*, generated/",
        &mut wb.project.search.exclude,
        "vyron-search-exclude",
    );
}

fn replace_row(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        // Under the field of the search, its right edge on the same line.
        ui.add_space(20.0);
        let id = Id::unique("vyron-project-replace");
        let replacements = wb.state.replacements.clone();
        crate::recall::keys(
            ui,
            id,
            &mut wb.project.search.replace,
            &replacements,
            &mut wb.project.search.recall_replace,
        );
        let r = ui.add(
            TextEdit::singleline(&mut wb.project.search.replace)
                .hint_text(t.replace_hint)
                .font(FontId::proportional(13.5))
                .desired_width(ui.available_width() - 3.0 * 28.0)
                .margin(Margin::symmetric(6, 5))
                .id(id),
        );
        if r.changed() {
            wb.project.search.confirm = false;
            wb.project.search.recall_replace.typed();
        }
        if r.lost_focus() {
            let replace = wb.project.search.replace.clone();
            wb.remember_replacement(&replace);
        }
        let keep = wb.project.search.preserve_case;
        if icon_button(
            ui,
            crate::find::PRESERVE_CASE,
            t.preserve_case,
            24.0,
            keep,
            colors,
        )
        .clicked()
        {
            wb.project.search.preserve_case ^= true;
            wb.project.search.confirm = false;
        }
        let found = wb.project.search.results.clone();
        let can = wb.project.search.replace_job.is_none()
            && wb.project.search.job.is_none()
            && found.as_ref().is_some_and(|f| f.lines > 0 && !f.truncated);
        let hint = if found.as_ref().is_some_and(|f| f.truncated) {
            t.replace_too_many
        } else {
            t.replace_all
        };
        let b = ui.add_enabled_ui(can, |ui| {
            icon_button(
                ui,
                crate::find::REPLACE_ALL,
                t.replace_all,
                24.0,
                false,
                colors,
            )
        });
        if b.inner
            .on_hover_text(hint)
            .on_disabled_hover_text(hint)
            .clicked()
        {
            wb.project.search.confirm = true;
        }
    });
    if wb.project.search.replace_job.is_some() {
        ui.label(
            RichText::new(t.replace_running)
                .size(12.0)
                .color(colors.text_muted),
        );
    }
}

/// The question before replacing in every file.
fn confirm_card(
    wb: &mut Workbench,
    ui: &mut Ui,
    found: &Found,
    t: &'static Strings,
    colors: &Palette,
) {
    let matches: usize = found
        .files
        .iter()
        .flat_map(|f| &f.lines)
        .map(|l| l.ranges.len())
        .sum();
    crate::chrome::card(colors).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(
            RichText::new(fill(
                t.replace_confirm,
                &[&matches, &found.files.len(), &wb.project.search.replace],
            ))
            .size(13.0)
            .color(colors.text),
        );
        ui.label(
            RichText::new(t.replace_confirm_note)
                .size(11.5)
                .color(colors.text_muted),
        );
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let go = egui::Button::new(RichText::new(t.replace_one).color(colors.accent_text))
                .fill(colors.accent);
            if ui.add(go).clicked() {
                wb.replace_in_project(None);
            }
            if ui.button(t.cancel).clicked() {
                wb.project.search.confirm = false;
            }
        });
    });
    ui.add_space(6.0);
}

impl Workbench {
    /// The folder of the project, or nothing.
    fn files_root(&self) -> PathBuf {
        self.explorer
            .tree
            .as_ref()
            .map(|t| t.root().to_path_buf())
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The files found for a word, with the filters typed.
    fn found(wb: &mut Workbench, include: &str, exclude: &str) -> Vec<String> {
        wb.project.search.query = "needle".into();
        wb.project.search.include = include.into();
        wb.project.search.exclude = exclude.into();
        wb.search_if_changed();
        let start = std::time::Instant::now();
        while wb.project.search.job.is_some() && start.elapsed().as_secs() < 10 {
            wb.poll_project();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let mut names: Vec<String> = wb
            .project
            .search
            .results
            .as_ref()
            .map(|f| {
                f.files
                    .iter()
                    .map(|m| m.path.display().to_string())
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names.iter().map(|n| n.replace('\\', "/")).collect()
    }

    #[test]
    fn the_search_keeps_to_the_files_asked() {
        let dir = std::env::temp_dir().join(format!("vyron-filters-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for (path, text) in [
            ("src/main.rs", "needle\n"),
            ("src/main.test.rs", "needle\n"),
            ("docs/guide.md", "a needle\n"),
            ("web/src/app.ts", "needle()\n"),
        ] {
            let path = dir.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        // As the explorer names what it lists.
        let dir = dir.canonicalize().unwrap();
        let mut wb = Workbench::new(crate::Options::default());
        wb.open_folder(dir.clone());
        wb.wait_until_idle();
        assert_eq!(found(&mut wb, "", "").len(), 4);
        assert_eq!(
            found(&mut wb, "src", "*.test.*"),
            ["src/main.rs", "web/src/app.ts"]
        );
        assert_eq!(
            found(&mut wb, "./src", ""),
            ["src/main.rs", "src/main.test.rs"]
        );
        assert_eq!(found(&mut wb, "*.{md,ts}", "web/"), ["docs/guide.md"]);
        // From the explorer: the folder only, the fields shown.
        wb.project.search.filters = false;
        wb.search_in_folder(&dir.join("docs"));
        assert_eq!(wb.project.search.include, "./docs");
        assert!(wb.project.search.filters);
        wb.project.search.exclude.clear();
        assert_eq!(found(&mut wb, "./docs", ""), ["docs/guide.md"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A project of two files, one with the word looked for, and its window.
    fn needles(name: &str) -> (PathBuf, Workbench) {
        let dir = std::env::temp_dir().join(format!("vyron-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        std::fs::write(dir.join("a.rs"), "needle\n").unwrap();
        std::fs::write(dir.join("b.rs"), "hay\n").unwrap();
        let mut wb = Workbench::new(crate::Options::default());
        wb.open_folder(dir.clone());
        wb.wait_until_idle();
        (dir, wb)
    }

    /// Files written all the time do not keep a search from ending: it is done
    /// again after.
    #[test]
    fn a_search_ends_before_it_is_done_again() {
        let (dir, mut wb) = needles("search-ends");
        assert_eq!(found(&mut wb, "", ""), ["a.rs"]);
        let (go, wait) = std::sync::mpsc::channel::<()>();
        let long = move |_: &std::sync::atomic::AtomicBool| {
            let _ = wait.recv();
            (Found::default(), 0)
        };
        wb.project.search.job = Some(Job::start(long, || {}));
        std::fs::write(dir.join("b.rs"), "a needle\n").unwrap();
        for _ in 0..3 {
            let change = Changes::one(By::Agent, dir.join("b.rs"), What::Written);
            wb.files_changed(change);
            wb.search_if_changed();
        }
        drop(go);
        let answer = wb.project.search.job.as_ref().unwrap().wait().unwrap();
        assert_eq!(answer.0, Found::default(), "the search was started again");
        wb.project.search.job = None;
        // What was written since is found.
        assert_eq!(found(&mut wb, "", ""), ["a.rs", "b.rs"]);
        // Nothing more was written: it is not done again.
        wb.search_if_changed();
        assert!(!wb.project.search.is_busy());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The question the person reads stays when a file is written: it goes
    /// when they look for something else, or when nothing is left to replace.
    #[test]
    fn the_question_stays_when_a_file_is_written() {
        let (dir, mut wb) = needles("question-stays");
        found(&mut wb, "", "");
        wb.project.search.confirm = true;
        let write = |wb: &mut Workbench, name: &str, text: &str| {
            std::fs::write(dir.join(name), text).unwrap();
            wb.files_changed(Changes::one(By::Agent, dir.join(name), What::Written));
            found(wb, "", "");
            wb.project.search.confirm
        };
        assert!(write(&mut wb, "b.rs", "straw\n"));
        assert!(!write(&mut wb, "a.rs", "straw\n"));
        assert!(!write(&mut wb, "a.rs", "needle\n"));
        wb.project.search.confirm = true;
        found(&mut wb, "*.rs", "");
        assert!(!wb.project.search.confirm);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A replacement lost on the way may have written any file: all is read
    /// again, and the window does not say for ever that it replaces.
    #[test]
    fn a_replacement_that_is_lost_is_told() {
        let mut wb = Workbench::new(crate::Options::default());
        let shop = std::env::temp_dir().join("vyron-replace-lost");
        wb.project.search.replacing_in.clone_from(&shop);
        wb.project.search.replaced_open.files = 3;
        let work = |_: &vyron_panel::task::Worker<()>| panic!("a bug in the work");
        wb.project.search.replace_job = Some(Task::spawn("vyron-replace", &wb.repaint, work));
        let start = std::time::Instant::now();
        while wb.project.search.is_busy() {
            assert!(start.elapsed().as_secs() < 30, "for ever");
            std::thread::sleep(std::time::Duration::from_millis(5));
            wb.poll_project();
        }
        let told = wb.files_told();
        let whole = Changes::anything_in(By::Tool, real(&shop));
        assert_eq!(told.iter().map(|c| &**c).collect::<Vec<_>>(), [&whole]);
        let t = wb.strings();
        let title = t.command(CommandId::ReplaceInProject);
        let said = wb.message().unwrap().text.clone();
        assert!(said.ends_with(&fill(t.task_lost, &[&title])), "{said}");
        // Said once: the next one does not count these.
        assert_eq!(wb.project.search.replaced_open, Replaced::default());
    }
}
