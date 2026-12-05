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
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::search::Query;
use vyron_filesystem::project::{Found, Job, list_files, search};

const CASE: &str = "\u{EAB1}";
const WORD: &str = "\u{EB7E}";

/// The files of the project, for Go to File and the search.
#[derive(Default)]
pub struct ProjectFiles {
    root: PathBuf,
    /// The files, relative to the root, with `/` between folders.
    names: Option<Arc<Vec<String>>>,
    job: Option<Job<Vec<String>>>,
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
    /// The query of the results shown, or being searched.
    searched: Option<(PathBuf, Query)>,
    results: Option<Arc<Found>>,
    job: Option<Job<Found>>,
    /// The files whose lines are hidden.
    folded: HashSet<PathBuf>,
}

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

    /// Lists the files of the project again, on a thread.
    pub(crate) fn list_project_files(&mut self) {
        let Some(root) = self.tree.as_ref().map(|t| t.root().to_path_buf()) else {
            self.files = ProjectFiles::default();
            return;
        };
        if self.files.root != root {
            self.files = ProjectFiles {
                root: root.clone(),
                ..ProjectFiles::default()
            };
        }
        let exclude = self.exclude.clone();
        let wake = self.waker();
        self.files.job = Some(Job::start(
            move |stop| names_of(list_files(&root, &exclude, stop).0),
            wake,
        ));
    }

    /// The files of the project, if they were listed.
    pub(crate) fn project_file_names(&self) -> Option<Arc<Vec<String>>> {
        self.files.names.clone()
    }

    /// Opens the palette for commands, files or a line; again, it closes.
    pub(crate) fn open_palette(&mut self, mode: Mode) {
        if self.palette.as_ref().is_some_and(|p| p.mode == mode) {
            self.palette = None;
            return;
        }
        if mode == Mode::Files {
            self.list_project_files();
        }
        self.palette = Some(PaletteState {
            mode,
            ..PaletteState::default()
        });
    }

    /// Shows the search of the project, with the selected text.
    pub(crate) fn open_project_search(&mut self) {
        self.left = LeftView::Search;
        if !self.settings.layout.left_sidebar {
            self.change_settings(|s| s.layout.left_sidebar = true);
        }
        let selected = self
            .active_document()
            .map(|d| d.buffer.selected_text())
            .filter(|s| !s.trim().is_empty() && !s.contains('\n'));
        if let Some(s) = selected {
            self.search.query = s;
        }
        self.search.focus = true;
    }

    /// Takes the answers of the threads.
    pub(crate) fn poll_project(&mut self) {
        if let Some(names) = self.files.job.as_ref().and_then(Job::answer) {
            self.files.names = Some(Arc::new(names));
            self.files.job = None;
        }
        if let Some(found) = self.search.job.as_ref().and_then(Job::answer) {
            self.search.results = Some(Arc::new(found));
            self.search.job = None;
        }
    }

    /// Starts the search again if what is looked for changed.
    fn search_if_changed(&mut self) {
        let Some(root) = self.tree.as_ref().map(|t| t.root().to_path_buf()) else {
            return;
        };
        let query = Query {
            text: self.search.query.clone(),
            case_sensitive: self.search.case_sensitive,
            whole_word: self.search.whole_word,
            regex: self.search.regex,
        };
        let wanted = Some((root.clone(), query.clone()));
        if self.search.searched == wanted {
            return;
        }
        self.search.searched = wanted;
        if query.text.chars().count() < 2 || query.error().is_some() {
            self.search.job = None;
            self.search.results = None;
            return;
        }
        let exclude = self.exclude.clone();
        let wake = self.waker();
        self.search.job = Some(Job::start(
            move |stop| {
                let files = list_files(&root, &exclude, stop).0;
                search(&root, &files, &query, stop)
            },
            wake,
        ));
    }

    /// Opens a file and puts the caret at a line and a column, from 0.
    pub(crate) fn open_at(&mut self, path: PathBuf, line: usize, column: usize) {
        let path = std::fs::canonicalize(&path).unwrap_or(path);
        self.goto = Some((path.clone(), line, column));
        self.open_path(path);
        self.apply_goto();
    }

    /// Puts the caret where it was asked, once the file is open.
    pub(crate) fn apply_goto(&mut self) {
        let Some((path, line, column)) = self.goto.clone() else {
            return;
        };
        let Some(i) = self.docs.iter().position(|d| d.is_file(&path)) else {
            if !self.opening.contains(&path) {
                self.goto = None;
            }
            return;
        };
        self.goto = None;
        self.activate(i);
        let d = &mut self.docs[i];
        let at = d.buffer.position_at(line, column);
        d.buffer.set_caret(at, false);
        d.view.scroll_to_caret = true;
    }
}

/// The search of the project, in the left sidebar.
pub fn search_view(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    if wb.tree.is_none() {
        ui.add_space(8.0);
        ui.label(RichText::new(t.files_no_folder).color(colors.text_muted));
        return;
    }
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let id = Id::unique("vyron-project-search");
        let r = ui.add(
            TextEdit::singleline(&mut wb.search.query)
                .hint_text(t.project_search_hint)
                .font(FontId::proportional(13.5))
                .desired_width(ui.available_width() - 3.0 * 28.0)
                .margin(Margin::symmetric(6, 5))
                .id(id),
        );
        if std::mem::take(&mut wb.search.focus) {
            r.request_focus();
        }
        let case = wb.search.case_sensitive;
        if icon_button(ui, CASE, t.match_case, 24.0, case, colors)
            .on_hover_text(t.match_case)
            .clicked()
        {
            wb.search.case_sensitive ^= true;
        }
        let word = wb.search.whole_word;
        if icon_button(ui, WORD, t.whole_word, 24.0, word, colors)
            .on_hover_text(t.whole_word)
            .clicked()
        {
            wb.search.whole_word ^= true;
        }
        let regex = wb.search.regex;
        if icon_button(ui, crate::find::REGEX, t.use_regex, 24.0, regex, colors)
            .on_hover_text(t.use_regex)
            .clicked()
        {
            wb.search.regex ^= true;
        }
    });
    wb.search_if_changed();
    ui.add_space(8.0);
    let status = if wb.search.query.chars().count() < 2 {
        t.search_empty.to_owned()
    } else if wb.search.job.is_some() {
        t.search_running.to_owned()
    } else {
        match &wb.search.results {
            Some(found) if found.lines == 0 => t.no_matches.to_owned(),
            Some(found) => fill(t.search_results, &[&found.lines, &found.files.len()]),
            None => String::new(),
        }
    };
    let error = Query {
        text: wb.search.query.clone(),
        regex: wb.search.regex,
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
    if let Some(found) = wb.search.results.clone()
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
    let Some(found) = wb.search.results.clone() else {
        return;
    };
    let root = wb.files_root();
    let mut open: Option<(PathBuf, usize, usize)> = None;
    ScrollArea::vertical()
        .id_salt("vyron-search-results")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for file in &found.files {
                let folded = wb.search.folded.contains(&file.path);
                let (rect, r) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::click());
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
                let r = r.on_hover_text(file.path.display().to_string());
                if r.clicked() {
                    if folded {
                        wb.search.folded.remove(&file.path);
                    } else {
                        wb.search.folded.insert(file.path.clone());
                    }
                }
                if folded {
                    continue;
                }
                for m in &file.lines {
                    let (rect, r) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::click());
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
                    let chars: Vec<char> = m.text.chars().collect();
                    let mut at = 0;
                    for range in &m.ranges {
                        let before: String = chars[at..range.start].iter().collect();
                        job.append(&before, 0.0, plain.clone());
                        let hit: String = chars[range.clone()].iter().collect();
                        job.append(&hit, 0.0, lit.clone());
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
                    let r = r.on_hover_cursor(egui::CursorIcon::PointingHand);
                    if r.clicked() {
                        open = Some((root.join(&file.path), m.line, m.column));
                    }
                }
            }
        });
    if let Some((path, line, column)) = open {
        wb.open_at(path, line, column);
    }
}

impl Workbench {
    /// The folder of the project, or nothing.
    fn files_root(&self) -> PathBuf {
        self.tree
            .as_ref()
            .map(|t| t.root().to_path_buf())
            .unwrap_or_default()
    }
}
