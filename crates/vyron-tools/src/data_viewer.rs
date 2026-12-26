//! Data Viewer: CSV, TSV, JSON and JSON Lines files as tables
//! ([`crate::data`]): sorted by a column, filtered, each column described;
//! JSON that is not a table as a tree.

use crate::data::{Column, Data, Kind, Table};
use egui::{
    Align, Align2, Color32, FontId, Frame, Layout, Margin, Rect, RichText, ScrollArea, Sense,
    TextEdit, Ui, pos2, vec2,
};
use std::path::{Path, PathBuf};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_panel::host::Host;
use vyron_panel::look::{Palette, mix};
use vyron_panel::modal::{self, chip};
use vyron_panel::task::{self, Task};
use vyron_panel::tool::Tool;
use vyron_panel::unread::Unread;

/// The height of a row.
const ROW: f32 = 22.0;
/// The width of the column of row numbers.
const NUMBERS: f32 = 56.0;
/// The most children of a JSON node shown.
const MOST_CHILDREN: usize = 500;

/// A column sorted by, and whether from the largest.
type Sort = (usize, bool);

/// What reading a file gives.
type Loaded = (PathBuf, Result<Data, String>);

/// The Data Viewer window.
#[derive(Default)]
pub struct DataViewerState {
    /// Whether it is open.
    pub open: bool,
    /// The file read.
    pub path: Option<PathBuf>,
    /// What it holds.
    pub data: Option<Data>,
    /// Why it could not be read.
    pub error: Option<String>,
    /// Only the rows that hold this.
    pub filter: String,
    /// The column sorted by, and whether from the largest.
    pub sort: Option<(usize, bool)>,
    /// The column described.
    pub column: Option<usize>,
    /// The cell chosen: row (in the table) and column.
    pub cell: Option<(usize, usize)>,
    /// The data files of the project.
    pub candidates: Vec<PathBuf>,
    /// The width of each column.
    widths: Vec<f32>,
    /// The rows shown, in order, and the filter and sort they follow.
    rows: Option<(String, Option<Sort>, Vec<usize>)>,
    /// What the column described holds.
    stats: Option<(usize, Column)>,
    job: Option<Task<Loaded>>,
    scan: Option<Task<Vec<PathBuf>>>,
    /// What the last reading of the project left out.
    unread: Unread,
}

impl DataViewerState {
    /// Whether a file is being read.
    pub fn reading(&self) -> bool {
        self.job.is_some()
    }

    /// The rows shown, in order (indexes in the table).
    pub fn rows(&mut self) -> &[usize] {
        let Some(Data::Table(table)) = &self.data else {
            return &[];
        };
        let fresh = self
            .rows
            .as_ref()
            .is_some_and(|(f, s, _)| f == &self.filter && s == &self.sort);
        if !fresh {
            let mut rows = table.filter(&self.filter);
            if let Some((c, descending)) = self.sort {
                table.sort(&mut rows, c, descending);
            }
            self.rows = Some((self.filter.clone(), self.sort, rows));
        }
        self.rows.as_ref().map_or(&[], |r| &r.2)
    }

    /// What column `c` holds, counted once.
    pub fn stats(&mut self, c: usize) -> Option<&Column> {
        let Some(Data::Table(table)) = &self.data else {
            return None;
        };
        if self.stats.as_ref().is_none_or(|s| s.0 != c) {
            self.stats = Some((c, table.column(c)));
        }
        self.stats.as_ref().map(|s| &s.1)
    }

    /// Sorts by column `c`: from the smallest, then the largest, then as
    /// in the file.
    pub fn click_column(&mut self, c: usize) {
        self.sort = match self.sort {
            Some((s, false)) if s == c => Some((c, true)),
            Some((s, true)) if s == c => None,
            _ => Some((c, false)),
        };
        self.column = Some(c);
    }
}

/// The width of each column: by its name and its first cells.
fn widths(table: &Table) -> Vec<f32> {
    (0..table.columns.len())
        .map(|c| {
            let longest = table
                .rows
                .iter()
                .take(300)
                .map(|r| r[c].chars().take(60).count())
                .max()
                .unwrap_or(0)
                .max(table.columns[c].chars().count() + 3);
            (longest as f32 * 7.6 + 18.0).clamp(56.0, 340.0)
        })
        .collect()
}

impl DataViewerState {
    /// Opens the Data Viewer: on the file in the editor when it is data,
    /// else on the one read before, else on the first of the project.
    fn show_data_viewer(&mut self, host: &mut dyn Host) {
        self.open = true;
        let active = host.active_path();
        if let Some(path) = active.filter(|p| crate::data::is_data(p)) {
            if self.path.as_ref() != Some(&path) || self.data.is_none() {
                self.load_data(host, path);
            }
        } else if let Some(path) = self.path.clone() {
            self.load_data(host, path);
        }
        self.scan_data_files(host);
    }

    /// Looks for the data files of the project, in the background.
    fn scan_data_files(&mut self, host: &mut dyn Host) {
        let Some(root) = host.root() else {
            return;
        };
        let exclude = host.exclude();
        self.unread = host.unread();
        let job = Task::spawn("vyron-data-files", &host.repaint(), move |w| {
            let (files, _) = vyron_filesystem::project::list_files(&root, &exclude, w.stop_flag());
            let mut found: Vec<PathBuf> = files
                .into_iter()
                .filter(|f| crate::data::is_data(f))
                .filter(|f| {
                    // Not the files of tools: lock files, settings.
                    let name = f.file_name().map(|n| n.to_string_lossy().to_lowercase());
                    !name.is_some_and(|n| {
                        n.ends_with("lock.json")
                            || n == "package.json"
                            || n == "tsconfig.json"
                            || n.starts_with('.')
                    })
                })
                .map(|f| root.join(f))
                .collect();
            found.sort();
            found.truncate(200);
            found
        });
        self.scan = Some(job);
    }

    /// Reads a data file, in the background.
    pub(crate) fn load_data(&mut self, host: &mut dyn Host, path: PathBuf) {
        let state = &mut *self;
        state.path = Some(path.clone());
        state.error = None;
        state.filter.clear();
        state.sort = None;
        state.column = None;
        state.cell = None;
        self.read(host, path);
    }

    /// The file was written: it is read again, and shown as the person chose.
    pub fn read_again(&mut self, host: &mut dyn Host) {
        if let Some(path) = self.path.clone().filter(|_| self.open) {
            self.read(host, path);
        } else {
            // It is once its window opens.
            self.data = None;
        }
    }

    fn read(&mut self, host: &mut dyn Host, path: PathBuf) {
        let job = Task::spawn("vyron-data-viewer", &host.repaint(), move |_| {
            let data = crate::data::read(&path);
            (path, data)
        });
        self.job = Some(job);
    }

    /// Takes what was read.
    fn data_viewer_poll(&mut self, host: &mut dyn Host) {
        let state = &mut *self;
        if let Some(found) = task::take(&mut state.scan, host, |t| t.dv_title) {
            state.candidates = found;
            if state.path.is_none()
                && state.job.is_none()
                && let Some(first) = state.candidates.first().cloned()
            {
                self.load_data(host, first);
                return;
            }
        }
        let state = &mut *self;
        if let Some((path, read)) = task::take(&mut state.job, host, |t| t.dv_title)
            && state.path.as_ref() == Some(&path)
        {
            state.rows = None;
            state.stats = None;
            match read {
                Ok(data) => {
                    let (rows, columns);
                    (rows, columns, state.widths) = match &data {
                        Data::Table(t) => (t.rows.len(), t.columns.len(), widths(t)),
                        Data::Tree(_) => (0, 0, Vec::new()),
                    };
                    // Read again, it may not have what was chosen any more.
                    state.sort = state.sort.filter(|&(c, _)| c < columns);
                    state.column = state.column.filter(|&c| c < columns);
                    state.cell = state.cell.filter(|&(r, c)| r < rows && c < columns);
                    state.error = None;
                    state.data = Some(data);
                }
                Err(e) => {
                    state.error = Some(e);
                    state.data = None;
                }
            }
        }
    }
}

impl Tool for DataViewerState {
    fn is_open(&self) -> bool {
        self.open
    }

    fn unread(&self) -> Option<&Unread> {
        Some(&self.unread)
    }

    fn show(&mut self, host: &mut dyn Host) {
        self.show_data_viewer(host);
    }

    fn leave(&mut self, _host: &mut dyn Host, left: &Path) {
        self.scan = None;
        self.candidates.clear();
        self.unread = Unread::default();
        // A file picked elsewhere is of no project: it stays.
        if self.path.as_ref().is_none_or(|path| path.starts_with(left)) {
            *self = DataViewerState {
                open: self.open,
                ..DataViewerState::default()
            };
        }
    }

    fn poll(&mut self, host: &mut dyn Host) {
        self.data_viewer_poll(host);
    }

    fn window(
        &mut self,
        host: &mut dyn Host,
        ctx: &egui::Context,
        t: &'static Strings,
        colors: &Palette,
    ) -> bool {
        window(self, host, ctx, t, colors)
    }
}

/// The name of a file.
fn name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The word for a kind of column.
fn kind_name(kind: Kind, t: &Strings) -> &'static str {
    match kind {
        Kind::Empty => t.dv_kind_empty,
        Kind::Bool => t.dv_kind_bool,
        Kind::Integer => t.dv_kind_integer,
        Kind::Number => t.dv_kind_number,
        Kind::Date => t.dv_kind_date,
        Kind::Text => t.dv_kind_text,
    }
}

/// The colour of a kind of column.
fn kind_colour(kind: Kind, colors: &Palette) -> Color32 {
    match kind {
        Kind::Integer | Kind::Number => colors.info,
        Kind::Date => colors.accent,
        Kind::Bool => colors.warning,
        Kind::Text => colors.success,
        Kind::Empty => colors.text_muted,
    }
}

/// A number, shortly.
fn short(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e15 {
        format!("{n:.0}")
    } else if n.abs() >= 1000.0 {
        format!("{n:.1}")
    } else {
        format!("{n:.3}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_owned()
    }
}

/// What the window asks the workbench to do.
#[derive(Default)]
struct Asked {
    load: Option<PathBuf>,
    pick: bool,
}

/// The window of the Data Viewer.
fn window(
    me: &mut DataViewerState,
    host: &mut dyn Host,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) -> bool {
    if !me.open {
        return false;
    }
    let mut closed = false;
    let active = host.active_path();
    let mut asked = Asked::default();
    let subtitle = match &me.data {
        Some(Data::Table(table)) => fill(t.dv_summary, &[&table.rows.len(), &table.columns.len()]),
        _ => me.path.as_deref().map(name).unwrap_or_default(),
    };
    let state = &mut *me;
    let header = modal::show(
        ctx,
        "vyron-data-viewer",
        t,
        colors,
        (vyron_panel::icons::TABLE, t.dv_title, &subtitle),
        (1200.0, 760.0),
        Some(t.pw_refresh),
        |ui| {
            ui.label(
                RichText::new(t.dv_intro)
                    .size(12.0)
                    .color(colors.text_muted),
            );
            ui.add_space(4.0);
            toolbar(ui, state, active.as_deref(), t, &mut asked);
            if let Some(e) = &state.error {
                ui.label(RichText::new(fill(t.dv_error, &[&t.plain(e)])).color(colors.error));
            }
            match &state.data {
                None => {
                    if state.reading() {
                        ui.horizontal(|ui| {
                            vyron_panel::spinner::spinner(ui);
                            ui.label(RichText::new(t.pw_reading).color(colors.text_muted));
                        });
                    } else if state.path.is_none() {
                        ui.add_space(20.0);
                        ui.label(RichText::new(t.dv_no_file).color(colors.text_muted));
                    }
                }
                Some(Data::Tree(value)) => {
                    let value = value.clone();
                    ScrollArea::vertical()
                        .id_salt("vyron-data-tree")
                        .auto_shrink([false, false])
                        .show(ui, |ui| node(ui, "$", &value, "$".to_owned(), 0, t, colors));
                }
                Some(Data::Table(_)) => {
                    let avail = ui.available_size();
                    let side = 270.0_f32.min(avail.x * 0.28);
                    ui.horizontal_top(|ui| {
                        ui.vertical(|ui| {
                            ui.set_width(avail.x - side - 12.0);
                            table(ui, state, avail.y - 36.0, t, colors);
                            cell(ui, state, t, colors);
                        });
                        ui.add_space(8.0);
                        ui.vertical(|ui| {
                            ui.set_width(side);
                            column(ui, state, t, colors);
                        });
                    });
                }
            }
        },
    );
    if header.refresh
        && let Some(path) = me.path.clone()
    {
        me.load_data(host, path);
    }
    if let Some(path) = asked.load {
        me.load_data(host, path);
    }
    if asked.pick
        && let Some(path) = host.pick_file()
    {
        me.load_data(host, path);
    }
    if header.close {
        me.open = false;
        closed = true;
    }
    closed
}

/// The file, the filter, how many rows.
fn toolbar(
    ui: &mut Ui,
    state: &mut DataViewerState,
    active: Option<&Path>,
    t: &Strings,
    asked: &mut Asked,
) {
    ui.horizontal(|ui| {
        let current = state.path.as_deref().map(name).unwrap_or_default();
        let mut choices: Vec<PathBuf> = Vec::new();
        if let Some(a) = active.filter(|a| crate::data::is_data(a)) {
            choices.push(a.to_path_buf());
        }
        for c in &state.candidates {
            if !choices.contains(c) {
                choices.push(c.clone());
            }
        }
        egui::ComboBox::from_id_salt("vyron-data-file")
            .selected_text(current)
            .width(240.0)
            .show_ui(ui, |ui| {
                for c in &choices {
                    let on = state.path.as_ref() == Some(c);
                    if ui
                        .selectable_label(on, name(c))
                        .on_hover_text(vyron_core::paths::readable(c))
                        .clicked()
                        && !on
                    {
                        asked.load = Some(c.clone());
                    }
                }
                ui.separator();
                if ui.button(t.ll_pick).clicked() {
                    asked.pick = true;
                }
            })
            .response
            .on_hover_text(t.dv_file);
        if state.reading() {
            vyron_panel::spinner::spinner(ui);
        }
        let Some(Data::Table(table)) = &state.data else {
            return;
        };
        if let Some(sep) = table.separator {
            let shown = match sep {
                '\t' => "⇥".to_owned(),
                c => c.to_string(),
            };
            ui.label(
                RichText::new(fill(t.dv_separator, &[&shown]))
                    .size(11.5)
                    .color(ui.visuals().weak_text_color()),
            );
        }
        let total = table.rows.len();
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add(
                TextEdit::singleline(&mut state.filter)
                    .hint_text(t.dv_filter_hint)
                    .desired_width(260.0),
            );
            let shown = state.rows().len();
            ui.label(
                RichText::new(fill(t.dv_shown, &[&shown, &total]))
                    .size(11.5)
                    .color(ui.visuals().weak_text_color()),
            );
        });
    });
}

/// The table: the names of the columns, then the rows, drawn.
fn table(ui: &mut Ui, state: &mut DataViewerState, height: f32, t: &Strings, colors: &Palette) {
    let rows = state.rows().to_vec();
    let Some(Data::Table(table)) = &state.data else {
        return;
    };
    let widths = state.widths.clone();
    let total: f32 = NUMBERS + widths.iter().sum::<f32>();
    let mut clicked_column = None;
    let mut clicked_cell = None;
    let font = FontId::monospace(12.0);
    ScrollArea::horizontal()
        .id_salt("vyron-data-h")
        .max_height(height.max(120.0))
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.set_min_width(total);
            ui.spacing_mut().item_spacing.y = 0.0;
            // The names of the columns, each a button that sorts.
            let (head, _) = ui.allocate_exact_size(vec2(total, ROW + 4.0), Sense::hover());
            ui.painter()
                .rect_filled(head, 4.0, mix(colors.surface, colors.background, 0.6));
            let mut x = head.left() + NUMBERS;
            for (c, w) in widths.iter().enumerate() {
                let r = Rect::from_min_size(pos2(x, head.top()), vec2(*w, head.height()));
                let response = ui
                    .interact(r, ui.scope_id().with(("data-col", c)), Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(format!(
                        "{} · {}\n{}",
                        table.columns[c],
                        kind_name(table.kinds[c], t),
                        t.dv_sort_help
                    ));
                if response.hovered() || state.column == Some(c) {
                    ui.painter()
                        .rect_filled(r, 2.0, mix(colors.surface, colors.accent, 0.14));
                }
                let arrow = match state.sort {
                    Some((s, false)) if s == c => " ▲",
                    Some((s, true)) if s == c => " ▼",
                    _ => "",
                };
                let painter = ui.painter().with_clip_rect(r.shrink2(vec2(4.0, 0.0)));
                painter.circle_filled(
                    pos2(r.left() + 9.0, r.center().y),
                    3.0,
                    kind_colour(table.kinds[c], colors),
                );
                painter.text(
                    pos2(r.left() + 16.0, r.center().y),
                    Align2::LEFT_CENTER,
                    format!("{}{arrow}", table.columns[c]),
                    FontId::proportional(12.5),
                    colors.text,
                );
                if response.clicked() {
                    clicked_column = Some(c);
                }
                x += w;
            }
            ScrollArea::vertical()
                .id_salt("vyron-data-v")
                .max_height((height - ROW - 4.0).max(80.0))
                .auto_shrink([true, false])
                .show_rows(ui, ROW, rows.len(), |ui, range| {
                    for (k, &r) in rows[range.clone()].iter().enumerate() {
                        let (rect, response) =
                            ui.allocate_exact_size(vec2(total, ROW), Sense::click());
                        let painter = ui.painter();
                        if (range.start + k) % 2 == 1 {
                            painter.rect_filled(
                                rect,
                                0.0,
                                mix(Color32::TRANSPARENT, colors.text, 0.025),
                            );
                        }
                        if state.cell.is_some_and(|(row, _)| row == r) {
                            painter.rect_filled(
                                rect,
                                0.0,
                                mix(Color32::TRANSPARENT, colors.accent, 0.22),
                            );
                        }
                        painter.text(
                            pos2(rect.left() + NUMBERS - 8.0, rect.center().y),
                            Align2::RIGHT_CENTER,
                            (r + 1).to_string(),
                            FontId::monospace(11.0),
                            colors.text_muted,
                        );
                        let mut x = rect.left() + NUMBERS;
                        for (c, w) in widths.iter().enumerate() {
                            let cell_rect = Rect::from_min_size(pos2(x, rect.top()), vec2(*w, ROW));
                            let text = &table.rows[r][c];
                            let shown: String = text
                                .chars()
                                .take(120)
                                .map(|ch| if ch == '\n' { '⏎' } else { ch })
                                .collect();
                            let numeric = table.kinds[c].numeric();
                            let clip = painter.with_clip_rect(cell_rect.shrink2(vec2(6.0, 0.0)));
                            clip.text(
                                if numeric {
                                    pos2(cell_rect.right() - 8.0, cell_rect.center().y)
                                } else {
                                    pos2(cell_rect.left() + 8.0, cell_rect.center().y)
                                },
                                if numeric {
                                    Align2::RIGHT_CENTER
                                } else {
                                    Align2::LEFT_CENTER
                                },
                                shown,
                                font.clone(),
                                if numeric { colors.info } else { colors.text },
                            );
                            painter.vline(
                                cell_rect.right(),
                                cell_rect.y_range(),
                                egui::Stroke::new(
                                    1.0,
                                    mix(colors.surface, colors.text_muted, 0.12),
                                ),
                            );
                            if response.clicked()
                                && response
                                    .interact_pointer_pos()
                                    .is_some_and(|p| cell_rect.contains(p))
                            {
                                clicked_cell = Some((r, c));
                            }
                            x += w;
                        }
                    }
                });
        });
    if let Some(c) = clicked_column {
        state.click_column(c);
    }
    if let Some(cell) = clicked_cell {
        state.cell = Some(cell);
        state.column = Some(cell.1);
    }
}

/// The cell chosen, whole.
fn cell(ui: &mut Ui, state: &DataViewerState, t: &Strings, colors: &Palette) {
    let (Some(Data::Table(table)), Some((r, c))) = (&state.data, state.cell) else {
        return;
    };
    let Some(text) = table.rows.get(r).and_then(|row| row.get(c)) else {
        return;
    };
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(fill(t.dv_cell, &[&(r + 1), &table.columns[c]]))
                .size(11.5)
                .color(colors.text_muted),
        );
        if ui.small_button(t.ll_copy).clicked() {
            ui.ctx().copy_text(text.clone());
        }
        ui.add(egui::Label::new(RichText::new(text).monospace().size(12.0)).truncate())
            .on_hover_text(text);
    });
}

/// What the column chosen holds.
fn column(ui: &mut Ui, state: &mut DataViewerState, t: &Strings, colors: &Palette) {
    let Some(c) = state.column else {
        ui.add_space(8.0);
        ui.label(
            RichText::new(t.dv_pick_column)
                .size(12.0)
                .color(colors.text_muted),
        );
        return;
    };
    let rows = match &state.data {
        Some(Data::Table(table)) => table.rows.len(),
        _ => 0,
    };
    let Some(col) = state.stats(c).cloned() else {
        return;
    };
    Frame::new()
        .fill(colors.background)
        .corner_radius(8)
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(egui::Label::new(RichText::new(&col.name).strong().size(14.0)).truncate());
            chip(
                ui,
                kind_name(col.kind, t),
                kind_colour(col.kind, colors),
                colors,
            );
            ui.add_space(6.0);
            let percent = if rows > 0 {
                format!("{:.0} %", col.filled as f64 * 100.0 / rows as f64)
            } else {
                "—".to_owned()
            };
            ui.label(RichText::new(fill(t.dv_filled, &[&percent])).size(12.0));
            let distinct = if col.distinct >= crate::data::MOST_DISTINCT {
                format!("{}+", col.distinct)
            } else {
                col.distinct.to_string()
            };
            ui.label(RichText::new(fill(t.dv_distinct, &[&distinct])).size(12.0));
            if let Some((lo, hi)) = col.range {
                ui.label(RichText::new(fill(t.dv_range, &[&short(lo), &short(hi)])).size(12.0));
            }
            if let Some(mean) = col.mean {
                ui.label(RichText::new(fill(t.dv_mean, &[&short(mean)])).size(12.0));
            }
            if !col.spread.is_empty() {
                ui.add_space(6.0);
                let most = col.spread.iter().copied().max().unwrap_or(1).max(1);
                let (r, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::hover());
                let w = r.width() / col.spread.len() as f32;
                for (k, &n) in col.spread.iter().enumerate() {
                    let h = n as f32 / most as f32 * r.height();
                    ui.painter().rect_filled(
                        Rect::from_min_max(
                            pos2(r.left() + k as f32 * w + 1.0, r.bottom() - h),
                            pos2(r.left() + (k + 1) as f32 * w - 1.0, r.bottom()),
                        ),
                        1.0,
                        colors.info,
                    );
                }
            }
            if !col.top.is_empty() {
                ui.add_space(8.0);
                ui.label(RichText::new(t.dv_top).size(11.5).color(colors.text_muted));
                let most = col.top[0].1.max(1);
                for (value, n) in &col.top {
                    let (r, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::hover());
                    let mut bar = r;
                    bar.set_width(r.width() * *n as f32 / most as f32);
                    ui.painter().rect_filled(
                        bar,
                        3.0,
                        mix(colors.surface, kind_colour(col.kind, colors), 0.22),
                    );
                    let p = ui.painter().with_clip_rect(r);
                    p.text(
                        r.left_center() + vec2(5.0, 0.0),
                        Align2::LEFT_CENTER,
                        value.chars().take(40).collect::<String>(),
                        FontId::monospace(11.5),
                        colors.text,
                    );
                    p.text(
                        r.right_center() - vec2(5.0, 0.0),
                        Align2::RIGHT_CENTER,
                        n.to_string(),
                        FontId::monospace(11.0),
                        colors.text_muted,
                    );
                }
            }
        });
}

/// The path of a child: `$.users[3].name`.
fn child_path(path: &str, key: &str, index: Option<usize>) -> String {
    match index {
        Some(i) => format!("{path}[{i}]"),
        None if key.chars().all(|c| c.is_alphanumeric() || c == '_') && !key.is_empty() => {
            format!("{path}.{key}")
        }
        None => format!("{path}[{}]", serde_json::Value::String(key.to_owned())),
    }
}

/// A node of a JSON tree, and its children.
fn node(
    ui: &mut Ui,
    key: &str,
    value: &serde_json::Value,
    path: String,
    depth: usize,
    t: &Strings,
    colors: &Palette,
) {
    use serde_json::Value;
    let menu = |response: egui::Response, value: &Value, path: &str| {
        response.context_menu(|ui| {
            if ui.button(t.dv_copy_path).clicked() {
                ui.ctx().copy_text(path.to_owned());
                ui.close();
            }
            if ui.button(t.dv_copy_value).clicked() {
                let text = match value {
                    Value::String(s) => s.clone(),
                    other => serde_json::to_string_pretty(other).unwrap_or_default(),
                };
                ui.ctx().copy_text(text);
                ui.close();
            }
        });
    };
    match value {
        Value::Object(map) => {
            let head = RichText::new(format!("{key}  {{{}}}", map.len()))
                .monospace()
                .size(12.5);
            let r = egui::CollapsingHeader::new(head)
                .id_salt(&path)
                .default_open(depth < 2)
                .show(ui, |ui| {
                    for (k, v) in map.iter().take(MOST_CHILDREN) {
                        node(ui, k, v, child_path(&path, k, None), depth + 1, t, colors);
                    }
                    if map.len() > MOST_CHILDREN {
                        ui.label(
                            RichText::new(fill(t.dv_more, &[&(map.len() - MOST_CHILDREN)]))
                                .color(colors.text_muted),
                        );
                    }
                });
            menu(r.header_response.on_hover_text(&path), value, &path);
        }
        Value::Array(items) => {
            let head = RichText::new(format!("{key}  [{}]", items.len()))
                .monospace()
                .size(12.5);
            let r = egui::CollapsingHeader::new(head)
                .id_salt(&path)
                .default_open(depth < 2)
                .show(ui, |ui| {
                    for (i, v) in items.iter().enumerate().take(MOST_CHILDREN) {
                        node(
                            ui,
                            &i.to_string(),
                            v,
                            child_path(&path, "", Some(i)),
                            depth + 1,
                            t,
                            colors,
                        );
                    }
                    if items.len() > MOST_CHILDREN {
                        ui.label(
                            RichText::new(fill(t.dv_more, &[&(items.len() - MOST_CHILDREN)]))
                                .color(colors.text_muted),
                        );
                    }
                });
            menu(r.header_response.on_hover_text(&path), value, &path);
        }
        scalar => {
            let (text, colour) = match scalar {
                Value::String(s) => (format!("\"{s}\""), colors.success),
                Value::Number(n) => (n.to_string(), colors.info),
                Value::Bool(b) => (b.to_string(), colors.warning),
                _ => ("null".to_owned(), colors.text_muted),
            };
            let r = ui
                .horizontal(|ui| {
                    ui.add_space(18.0);
                    ui.label(
                        RichText::new(format!("{key}:"))
                            .monospace()
                            .size(12.5)
                            .color(colors.text_muted),
                    );
                    ui.add(
                        egui::Label::new(RichText::new(text).monospace().size(12.5).color(colour))
                            .truncate(),
                    );
                })
                .response
                .interact(Sense::click())
                .on_hover_text(&path);
            menu(r, value, &path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::{Folder, Stage};
    use vyron_panel::fake::Fake;

    #[test]
    fn writes_paths_and_numbers() {
        assert_eq!(child_path("$", "users", None), "$.users");
        assert_eq!(child_path("$.users", "", Some(3)), "$.users[3]");
        assert_eq!(child_path("$", "a b", None), "$[\"a b\"]");
        assert_eq!(short(3.0), "3");
        assert_eq!(short(2.5), "2.5");
        assert_eq!(short(1.0 / 3.0), "0.333");
        assert_eq!(short(12345.678), "12345.7");
    }

    #[test]
    fn sorts_and_filters_the_rows() {
        let mut state = DataViewerState {
            data: Some(Data::Table(crate::data::csv_table(
                "name,score\nAda,12\nBob,9\nCy,100\n",
                None,
            ))),
            ..DataViewerState::default()
        };
        assert_eq!(state.rows(), [0, 1, 2]);
        state.click_column(1);
        assert_eq!(state.rows(), [1, 0, 2]);
        state.click_column(1);
        assert_eq!(state.rows(), [2, 0, 1]);
        state.click_column(1);
        assert_eq!(state.rows(), [0, 1, 2]);
        state.filter = "b".into();
        assert_eq!(state.rows(), [1]);
        assert_eq!(state.stats(1).unwrap().range, Some((9.0, 100.0)));
    }

    /// Those of `cells` in the table, row after row.
    fn in_order(stage: &Stage<DataViewerState>, cells: &[&str]) -> Vec<String> {
        let texts = stage.texts().into_iter();
        // What the column holds comes after the table.
        let table = texts.take_while(|t| !t.starts_with("Cells filled"));
        table.filter(|t| cells.contains(&t.as_str())).collect()
    }

    #[test]
    fn a_csv_file_shows_as_a_table_sorted_filtered_and_described() {
        let folder = Folder::with(&[
            (
                "data/orders.csv",
                "city;amount\nLyon;12.5\nOslo;9\nLyon;100\nPorto;\n",
            ),
            ("package.json", "{}"),
        ]);
        let mut stage = Stage::<DataViewerState>::open(Fake::on(&folder.0));
        stage.wait(|p| p.view.data.is_some());
        stage.assert_shows(&[
            "orders.csv",
            "Rows: 4 · columns: 2",
            "Separator: ;",
            "Rows shown: 4 of 4",
        ]);
        let amounts = ["12.5", "9", "100"];
        assert_eq!(in_order(&stage, &amounts), amounts);

        // As numbers, not as text; then from the largest.
        stage.click("amount");
        assert_eq!(in_order(&stage, &amounts), ["9", "12.5", "100"]);
        stage.assert_shows(&[
            "numbers",
            "Cells filled: 75 %",
            "Different values: 3",
            "From 9 to 100",
            "Mean: 40.5",
        ]);
        stage.click("amount ▲");
        assert_eq!(in_order(&stage, &["9", "12.5"]), ["12.5", "9"]);
        stage.assert_shows(&["amount ▼"]);

        stage.click("Oslo");
        stage.assert_shows(&["Row 2 · city", "Cells filled: 100 %"]);
        let texts = stage.texts();
        let top = texts.iter().position(|t| t == "Most frequent").unwrap();
        assert_eq!(
            texts[top + 1..top + 7],
            ["Lyon", "2", "Oslo", "1", "Porto", "1"]
        );

        stage.write("Filter the rows…", "LYON");
        stage.assert_shows(&["Rows shown: 2 of 4"]);
        assert_eq!(in_order(&stage, &["12.5", "9"]), ["12.5"]);
    }

    #[test]
    fn json_shows_as_a_tree_and_a_broken_file_says_where() {
        let folder = Folder::with(&[
            ("broken.json", "{\n  \"name\": oops\n}\n"),
            (
                "shop.json",
                r#"{"owner": {"name": "Nora Petit", "age": 41}, "open": true, "days": [1, 2, 3]}"#,
            ),
        ]);
        let mut host = Fake::on(&folder.0);
        host.active = Some(folder.0.join("broken.json"));
        let mut stage = Stage::<DataViewerState>::open(host);
        stage.wait(|p| p.view.error.is_some() && p.view.candidates.len() == 2);
        stage.assert_shows(&["Could not read it: ", "line 2 column 11"]);

        // The other file of the project, chosen in the list.
        let places = stage.placed();
        let file = places.iter().rfind(|(t, _)| t == "broken.json").unwrap();
        stage.click_at(file.1.center());
        stage.click("shop.json");
        stage.wait(|p| p.view.data.is_some());
        stage.assert_hides(&["Could not read it"]);
        stage.assert_shows(&["$  {3}", "owner  {2}", "\"Nora Petit\"", "41", "true"]);
        // A branch folds.
        stage.click("owner  {2}");
        stage.draw();
        stage.assert_shows(&["owner  {2}", "days  [3]"]);
        stage.assert_hides(&["Nora Petit"]);
    }

    #[test]
    fn a_file_of_data_is_let_go_with_its_project() {
        let first = Folder::with(&[("clients.csv", "name,city\nNora Petit,Lyon\n")]);
        let second = Folder::with(&[("stock.csv", "item,left\nlamp,3\n")]);
        let mut stage = Stage::<DataViewerState>::open(Fake::on(&first.0));
        stage.wait(|p| p.view.data.is_some());
        stage.assert_shows(&["Nora Petit"]);
        stage.goes_to(Some(&second.0));
        assert!(
            !stage
                .view()
                .candidates
                .contains(&first.0.join("clients.csv"))
        );
        stage.wait(|p| p.view.data.is_some());
        stage.assert_shows(&["lamp"]);
        stage.assert_hides(&["Nora Petit"]);
        stage.goes_to(None);
        stage.assert_hides(&["lamp", "stock.csv"]);
        assert!(stage.view().candidates.is_empty());
    }
}
