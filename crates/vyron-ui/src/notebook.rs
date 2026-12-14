//! Jupyter notebooks (`.ipynb`) shown as what they are: cells of text and of
//! code, with what running them gave (text, errors, pictures). The code runs
//! in the Python of the computer (the project's virtual environment first),
//! the variables kept from one cell to the next; no Jupyter needed.
//!
//! The notebook is a view over its document: the cells are read from its
//! text, and written back to it as Jupyter writes them, so saving, undoing
//! and the JSON stay those of any file.

use crate::chrome::icon_button;
use crate::document::Document;
use crate::icons;
use crate::look::{Palette, mix};
use crate::workbench::Workbench;
use egui::{
    Color32, FontId, Frame, Id, Key, Margin, Modifiers, RichText, ScrollArea, Stroke, TextEdit, Ui,
    vec2,
};
use std::collections::{HashMap, VecDeque};
use vyron_core::Language;
use vyron_core::i18n::{Strings, fill};
use vyron_insight::notebook::{Cell, CellKind, Event, Kernel, Notebook, Shown};

/// How long the cells wait, once changed, before their text is written in
/// the document.
const SETTLE: f64 = 0.4;

/// What wakes the window when the Python says something.
type Wake = std::sync::Arc<dyn Fn() + Send + Sync>;

/// The notebook of a document.
#[derive(Default)]
pub struct NotebookView {
    nb: Option<Notebook>,
    error: Option<String>,
    /// The version of the document the cells are in step with.
    version: Option<u64>,
    /// When the cells changed, not yet written in the document.
    changed_at: Option<f64>,
    selected: usize,
    /// The cell of text being written.
    editing: Option<usize>,
    kernel: Option<Kernel>,
    kernel_error: Option<String>,
    queue: VecDeque<usize>,
    running: Option<usize>,
    /// The text of the document shown instead of its cells.
    pub json: bool,
    images: HashMap<(usize, usize), egui::TextureHandle>,
    blocks: HashMap<usize, (String, Vec<crate::markdown::Placed>)>,
    /// A cell to give the keyboard to.
    focus: Option<usize>,
}

/// Whether a document is a notebook.
pub fn is_notebook(doc: &Document) -> bool {
    doc.path
        .as_ref()
        .and_then(|p| p.extension())
        .is_some_and(|e| e.eq_ignore_ascii_case("ipynb"))
}

impl NotebookView {
    /// Reads the cells again when the document changed by another way.
    fn read(&mut self, doc: &Document) {
        let version = doc.buffer.version();
        if self.version == Some(version) || self.changed_at.is_some() {
            return;
        }
        self.version = Some(version);
        let text = doc.buffer.text();
        if text.trim().is_empty() {
            // A new file: a new notebook, written at once.
            self.nb = Some(Notebook::new());
            self.error = None;
            self.changed_at = Some(f64::NEG_INFINITY);
            return;
        }
        match Notebook::parse(&text) {
            Ok(nb) => {
                self.nb = Some(nb);
                self.error = None;
                self.blocks.clear();
                self.images.clear();
            }
            Err(e) => {
                self.nb = None;
                self.error = Some(e);
            }
        }
    }

    /// Writes the cells in the document.
    fn write(&mut self, doc: &mut Document) {
        if self.changed_at.take().is_none() {
            return;
        }
        if let Some(nb) = &self.nb {
            let text = nb.to_json();
            if text != doc.buffer.text() {
                doc.buffer.set_text(&text);
            }
        }
        self.version = Some(doc.buffer.version());
    }

    fn changed(&mut self, now: f64) {
        self.changed_at = Some(now);
    }

    /// Runs a cell of code, after those waiting.
    fn run(&mut self, i: usize, doc: &Document, wake: Wake, now: f64) {
        let Some(nb) = &mut self.nb else {
            return;
        };
        if !nb.is_python() || nb.cells.get(i).is_none_or(|c| c.kind != CellKind::Code) {
            return;
        }
        if self.kernel.is_none() {
            let dir = doc
                .path
                .as_ref()
                .and_then(|p| p.parent())
                .map(std::path::Path::to_path_buf)
                .unwrap_or_else(std::env::temp_dir);
            match Kernel::start(&dir, move || wake()) {
                Ok(k) => {
                    self.kernel = Some(k);
                    self.kernel_error = None;
                }
                Err(e) => {
                    self.kernel_error = Some(e);
                    return;
                }
            }
        }
        if self.running != Some(i) && !self.queue.contains(&i) {
            nb.cells[i].outputs.clear();
            self.images.retain(|(c, _), _| *c != i);
            self.queue.push_back(i);
            self.changed(now);
        }
        self.next();
    }

    /// Starts the next cell waiting, if none runs.
    fn next(&mut self) {
        if self.running.is_some() {
            return;
        }
        let (Some(nb), Some(k)) = (&self.nb, &mut self.kernel) else {
            return;
        };
        while let Some(i) = self.queue.pop_front() {
            if let Some(cell) = nb.cells.get(i) {
                if k.run(&cell.source).is_ok() {
                    self.running = Some(i);
                }
                return;
            }
        }
    }

    /// Takes what the Python said.
    fn poll(&mut self, now: f64) -> Option<String> {
        let events = self.kernel.as_ref()?.poll();
        let mut stopped = None;
        for e in events {
            match e {
                Event::Output(o) => {
                    if let (Some(i), Some(nb)) = (self.running, &mut self.nb)
                        && let Some(cell) = nb.cells.get_mut(i)
                    {
                        cell.push_output(o);
                        self.images.retain(|(c, _), _| *c != i);
                        self.changed_at = Some(now);
                    }
                }
                Event::Done { count } => {
                    if let (Some(i), Some(nb)) = (self.running.take(), &mut self.nb)
                        && let Some(cell) = nb.cells.get_mut(i)
                    {
                        cell.count = Some(count);
                        self.changed_at = Some(now);
                    }
                }
                Event::Stopped(why) => stopped = Some(why),
            }
        }
        if stopped.is_some() {
            self.stop();
            return stopped;
        }
        self.next();
        None
    }

    /// Stops the Python: its variables are lost.
    fn stop(&mut self) {
        self.kernel = None;
        self.running = None;
        self.queue.clear();
    }

    fn busy(&self) -> bool {
        self.running.is_some() || !self.queue.is_empty()
    }
}

impl Workbench {
    /// Writes the cells of a notebook in its document, before a save.
    pub(crate) fn notebook_flush(&mut self, index: usize) {
        let Some(doc) = self.docs.get_mut(index) else {
            return;
        };
        if let Some(view) = self.notebooks.get_mut(&doc.id) {
            view.write(doc);
        }
    }

    /// Each frame: what the Pythons said, and the cells written once they
    /// settle.
    pub(crate) fn notebook_tick(&mut self, ctx: &egui::Context) {
        if self.notebooks.is_empty() {
            return;
        }
        let now = ctx.input(|i| i.time);
        let t = self.strings();
        let mut said = None;
        let ids: Vec<u64> = self.notebooks.keys().copied().collect();
        for id in ids {
            let Some(index) = self.docs.iter().position(|d| d.id == id) else {
                // Its document is closed: its Python goes with it.
                self.notebooks.remove(&id);
                continue;
            };
            let Some(view) = self.notebooks.get_mut(&id) else {
                continue;
            };
            if view.poll(now).is_some() {
                said = Some(t.nb_stopped);
            }
            if view.changed_at.is_some_and(|at| now - at >= SETTLE) {
                view.write(&mut self.docs[index]);
            }
            if view.busy() || view.changed_at.is_some() {
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
            }
        }
        if let Some(s) = said {
            self.say(vyron_core::log::Level::Warn, s.to_owned());
        }
    }

    /// Whether the active document is shown as a notebook.
    pub(crate) fn notebook_shown(&self) -> bool {
        self.active_document()
            .is_some_and(|d| is_notebook(d) && !self.notebooks.get(&d.id).is_some_and(|v| v.json))
    }
}

/// What a click in the notebook asked for.
enum Ask {
    Run(usize),
    RunAll,
    Stop,
    Clear,
    Add(CellKind),
    Up(usize),
    Down(usize),
    Delete(usize),
    Turn(usize, CellKind),
    Json,
}

/// The notebook of the active document, where its editor would be.
pub(crate) fn show(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    let Some(index) = wb.active else {
        return;
    };
    let doc_id = wb.docs[index].id;
    let now = ui.input(|i| i.time);
    let font_size = wb.settings().appearance.editor_font_size;
    let wake: Wake = std::sync::Arc::new(wb.waker());
    let view = wb.notebooks.entry(doc_id).or_default();
    view.read(&wb.docs[index]);
    let mut asks: Vec<Ask> = Vec::new();

    // The bar: run, stop, clear, add, and which Python.
    Frame::new()
        .inner_margin(Margin::symmetric(14, 6))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let python = view.nb.as_ref().is_some_and(Notebook::is_python);
                if ui
                    .add_enabled(
                        python,
                        egui::Button::new(format!("{}  {}", icons::PLAY, t.nb_run_all)),
                    )
                    .clicked()
                {
                    asks.push(Ask::RunAll);
                }
                if ui
                    .add_enabled(
                        view.kernel.is_some(),
                        egui::Button::new(format!("{}  {}", icons::STOP, t.nb_stop)),
                    )
                    .on_hover_text(t.nb_stop_help)
                    .clicked()
                {
                    asks.push(Ask::Stop);
                }
                if ui
                    .button(format!("{}  {}", icons::CLEAR, t.nb_clear))
                    .clicked()
                {
                    asks.push(Ask::Clear);
                }
                ui.separator();
                if ui
                    .button(format!("{}  {}", icons::ADD, t.nb_add_code))
                    .clicked()
                {
                    asks.push(Ask::Add(CellKind::Code));
                }
                if ui
                    .button(format!("{}  {}", icons::ADD, t.nb_add_text))
                    .clicked()
                {
                    asks.push(Ask::Add(CellKind::Markdown));
                }
                ui.separator();
                let mut full = None;
                let (status, color) = match (&view.kernel, &view.kernel_error, &view.nb) {
                    (_, _, Some(nb)) if !nb.is_python() => {
                        (fill(t.nb_other_language, &[&nb.language]), colors.warning)
                    }
                    (Some(k), _, _) => {
                        let state = if view.busy() { t.nb_busy } else { t.nb_ready };
                        full = Some(k.python.display().to_string());
                        (
                            fill(state, &[&short_python(&k.python)]),
                            if view.busy() {
                                colors.accent
                            } else {
                                colors.success
                            },
                        )
                    }
                    (None, Some(_), _) => (t.nb_no_python.to_owned(), colors.error),
                    (None, None, _) => (t.nb_not_started.to_owned(), colors.text_muted),
                };
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(t.nb_json).on_hover_text(t.nb_json_help).clicked() {
                        asks.push(Ask::Json);
                    }
                    let shown = ui.add(
                        egui::Label::new(RichText::new(status).size(12.0).color(color)).truncate(),
                    );
                    if let Some(full) = full {
                        shown.on_hover_text(full);
                    }
                    if view.busy() {
                        crate::spinner::spinner(ui);
                    }
                });
            });
        });

    if let Some(e) = &view.error {
        ui.label(RichText::new(fill(t.nb_unreadable, &[e])).color(colors.error));
        if ui.button(t.nb_json).clicked() {
            view.json = true;
        }
        return;
    }
    let Some(nb) = &mut view.nb else {
        return;
    };

    let mut changed = false;
    let mut edit_done = None;
    let mut select = None;
    let count = nb.cells.len();
    ScrollArea::vertical()
        .id_salt(("vyron-notebook", doc_id))
        .auto_shrink(false)
        .show(ui, |ui| {
            Frame::new()
                .inner_margin(Margin {
                    left: 14,
                    right: 18,
                    top: 4,
                    bottom: 60,
                })
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 8.0;
                    for (i, cell) in nb.cells.iter_mut().enumerate() {
                        let selected = view.selected == i;
                        let running = view.running == Some(i);
                        let waiting = view.queue.contains(&i);
                        let border = if running {
                            colors.accent
                        } else if selected {
                            mix(colors.border, colors.accent, 0.55)
                        } else {
                            mix(colors.background, colors.border, 0.7)
                        };
                        let r = Frame::new()
                            .fill(mix(colors.background, colors.surface, 0.5))
                            .stroke(Stroke::new(if selected { 1.5 } else { 1.0 }, border))
                            .corner_radius(8)
                            .inner_margin(Margin::symmetric(10, 8))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                // Its head: its number, and what can be done.
                                ui.horizontal(|ui| {
                                    let label = match cell.kind {
                                        CellKind::Code if running || waiting => "[*]".to_owned(),
                                        CellKind::Code => {
                                            format!(
                                                "[{}]",
                                                cell.count.map_or(" ".into(), |c| c.to_string())
                                            )
                                        }
                                        CellKind::Markdown => t.nb_text.to_owned(),
                                        CellKind::Raw => t.nb_raw.to_owned(),
                                    };
                                    ui.label(
                                        RichText::new(label)
                                            .monospace()
                                            .size(12.0)
                                            .color(colors.text_muted),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            let b = |ui: &mut Ui, icon, label| {
                                                icon_button(ui, icon, label, 22.0, false, colors)
                                                    .clicked()
                                            };
                                            if b(ui, icons::TRASH, t.nb_delete) {
                                                asks.push(Ask::Delete(i));
                                            }
                                            if i + 1 < count
                                                && b(ui, icons::CHEVRON_DOWN, t.nb_down)
                                            {
                                                asks.push(Ask::Down(i));
                                            }
                                            if i > 0 && b(ui, icons::CHEVRON_UP, t.nb_up) {
                                                asks.push(Ask::Up(i));
                                            }
                                            match cell.kind {
                                                CellKind::Code => {
                                                    if b(ui, icons::BOOK, t.nb_to_text) {
                                                        asks.push(Ask::Turn(i, CellKind::Markdown));
                                                    }
                                                    if b(ui, icons::PLAY, t.nb_run) {
                                                        asks.push(Ask::Run(i));
                                                    }
                                                }
                                                _ => {
                                                    if b(ui, icons::CODE, t.nb_to_code) {
                                                        asks.push(Ask::Turn(i, CellKind::Code));
                                                    }
                                                }
                                            }
                                        },
                                    );
                                });
                                let id = Id::unique(("vyron-nb-cell", doc_id, i));
                                match cell.kind {
                                    CellKind::Markdown if view.editing != Some(i) => {
                                        let source = cell.source.clone();
                                        let blocks = match view.blocks.get(&i) {
                                            Some((s, b)) if *s == source => b,
                                            _ => {
                                                let b = crate::markdown::parse(&source);
                                                view.blocks.insert(i, (source.clone(), b));
                                                &view.blocks[&i].1
                                            }
                                        };
                                        let r = ui.scope(|ui| {
                                            if source.trim().is_empty() {
                                                ui.label(
                                                    RichText::new(t.nb_empty_text)
                                                        .italics()
                                                        .color(colors.text_muted),
                                                );
                                            } else {
                                                crate::markdown::inline(
                                                    ui,
                                                    blocks,
                                                    colors,
                                                    t,
                                                    &mut |_, _, _| {},
                                                );
                                            }
                                        });
                                        let r =
                                            ui.interact(r.response.rect, id, egui::Sense::click());
                                        if r.double_clicked() {
                                            view.editing = Some(i);
                                            view.focus = Some(i);
                                        } else if r.clicked() {
                                            select = Some(i);
                                        }
                                    }
                                    kind => {
                                        let focused = ui.memory(|m| m.has_focus(id));
                                        if focused {
                                            select = Some(i);
                                            // Shift+Enter runs and goes on; Ctrl+Enter
                                            // runs and stays.
                                            let (go_on, stay) = ui.input_mut(|inp| {
                                                (
                                                    inp.consume_key(Modifiers::SHIFT, Key::Enter),
                                                    inp.consume_key(Modifiers::COMMAND, Key::Enter),
                                                )
                                            });
                                            if go_on || stay {
                                                if kind == CellKind::Code {
                                                    asks.push(Ask::Run(i));
                                                } else {
                                                    edit_done = Some(i);
                                                }
                                                if go_on {
                                                    if i + 1 == count {
                                                        asks.push(Ask::Add(CellKind::Code));
                                                    } else {
                                                        view.focus = Some(i + 1);
                                                    }
                                                }
                                            }
                                            if kind != CellKind::Code
                                                && ui.input(|inp| inp.key_pressed(Key::Escape))
                                            {
                                                edit_done = Some(i);
                                            }
                                        }
                                        let language =
                                            (kind == CellKind::Code).then_some(Language::Python);
                                        let size = font_size * 0.95;
                                        let mut layouter =
                                            |ui: &Ui, text: &dyn egui::TextBuffer, wrap: f32| {
                                                let mut job = crate::markdown::code_job(
                                                    text.as_str(),
                                                    language,
                                                    size,
                                                    colors,
                                                );
                                                job.wrap.max_width = wrap;
                                                ui.fonts_mut(|f| f.layout_job(job))
                                            };
                                        let r = ui.add(
                                            TextEdit::multiline(&mut cell.source)
                                                .id(id)
                                                .code_editor()
                                                .frame(Frame::new())
                                                .desired_rows(1)
                                                .desired_width(f32::INFINITY)
                                                .hint_text(if kind == CellKind::Code {
                                                    t.nb_code_hint
                                                } else {
                                                    t.nb_text_hint
                                                })
                                                .layouter(&mut layouter),
                                        );
                                        if view.focus == Some(i) {
                                            r.request_focus();
                                            view.focus = None;
                                        }
                                        if r.changed() {
                                            changed = true;
                                        }
                                        if r.lost_focus() && kind == CellKind::Markdown {
                                            edit_done = Some(i);
                                        }
                                    }
                                }
                                outputs(ui, cell, i, &mut view.images, colors, font_size);
                            });
                        if r.response.clicked() {
                            select = Some(i);
                        }
                    }
                    ui.label(RichText::new(t.nb_keys).size(11.0).color(colors.text_muted));
                });
        });
    if let Some(i) = select {
        view.selected = i;
    }
    if let Some(i) = edit_done
        && view.editing == Some(i)
    {
        view.editing = None;
    }
    if changed {
        view.changed(now);
    }

    // What was asked, once the cells are drawn.
    let busy = view.busy();
    for ask in asks {
        let doc = &wb.docs[index];
        let Some(view) = wb.notebooks.get_mut(&doc_id) else {
            continue;
        };
        match ask {
            Ask::Run(i) => view.run(i, doc, wake.clone(), now),
            Ask::RunAll => {
                let code: Vec<usize> = view.nb.as_ref().map_or(Vec::new(), |nb| {
                    (0..nb.cells.len())
                        .filter(|&i| nb.cells[i].kind == CellKind::Code)
                        .collect()
                });
                for i in code {
                    view.run(i, doc, wake.clone(), now);
                }
            }
            Ask::Stop => {
                view.stop();
                let s = t.nb_restarted.to_owned();
                wb.say(vyron_core::log::Level::Info, s);
            }
            Ask::Json => {
                view.json = true;
                let doc = &mut wb.docs[index];
                view.write(doc);
            }
            structural if !busy => {
                let Some(nb) = &mut view.nb else { continue };
                match structural {
                    Ask::Clear => {
                        for c in &mut nb.cells {
                            c.outputs.clear();
                            c.count = None;
                        }
                        view.images.clear();
                    }
                    Ask::Add(kind) => {
                        let at = (view.selected + 1).min(nb.cells.len());
                        nb.cells.insert(at, Cell::new(kind));
                        view.selected = at;
                        view.focus = Some(at);
                        if kind == CellKind::Markdown {
                            view.editing = Some(at);
                        }
                    }
                    Ask::Up(i) if i > 0 => {
                        nb.cells.swap(i, i - 1);
                        view.selected = i - 1;
                    }
                    Ask::Down(i) if i + 1 < nb.cells.len() => {
                        nb.cells.swap(i, i + 1);
                        view.selected = i + 1;
                    }
                    Ask::Delete(i) if i < nb.cells.len() => {
                        nb.cells.remove(i);
                        if nb.cells.is_empty() {
                            nb.cells.push(Cell::new(CellKind::Code));
                        }
                        view.selected = view.selected.min(nb.cells.len() - 1);
                    }
                    Ask::Turn(i, kind) => {
                        if let Some(c) = nb.cells.get_mut(i) {
                            c.kind = kind;
                            c.outputs.clear();
                            c.count = None;
                            if kind == CellKind::Markdown {
                                view.editing = Some(i);
                                view.focus = Some(i);
                            }
                        }
                    }
                    _ => {}
                }
                view.blocks.clear();
                view.images.clear();
                view.changed(now);
            }
            _ => {
                let s = t.nb_wait.to_owned();
                wb.say(vyron_core::log::Level::Info, s);
            }
        }
    }
}

/// Over the text of a notebook: the way back to its cells.
pub(crate) fn json_banner(wb: &mut Workbench, ui: &mut Ui, t: &Strings, colors: &Palette) {
    let Some(doc) = wb.active_document() else {
        return;
    };
    if !is_notebook(doc) {
        return;
    }
    let id = doc.id;
    Frame::new()
        .fill(mix(colors.background, colors.accent, 0.10))
        .inner_margin(Margin::symmetric(16, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(t.nb_json_shown).size(12.5).color(colors.text));
                if ui.button(t.nb_cells).clicked() {
                    let view = wb.notebooks.entry(id).or_default();
                    view.json = false;
                    view.version = None;
                }
            });
        });
}

/// What running a cell gave.
fn outputs(
    ui: &mut Ui,
    cell: &Cell,
    i: usize,
    images: &mut HashMap<(usize, usize), egui::TextureHandle>,
    colors: &Palette,
    font_size: f32,
) {
    if cell.outputs.is_empty() {
        return;
    }
    ui.add_space(4.0);
    let mono = FontId::monospace(font_size * 0.88);
    Frame::new()
        .fill(mix(colors.background, colors.text, 0.03))
        .corner_radius(6)
        .inner_margin(Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            for (k, o) in cell.outputs.iter().enumerate() {
                match &o.shown {
                    Shown::Stream { error, text } => {
                        let color = if *error { colors.warning } else { colors.text };
                        ui.label(RichText::new(shorten(text)).font(mono.clone()).color(color));
                    }
                    Shown::Text(text) => {
                        ui.label(
                            RichText::new(shorten(text))
                                .font(mono.clone())
                                .color(colors.text),
                        );
                    }
                    Shown::Error { name, value, trace } => {
                        ui.label(
                            RichText::new(format!("{name}: {value}"))
                                .strong()
                                .color(colors.error),
                        );
                        ui.label(RichText::new(shorten(trace)).font(mono.clone()).color(mix(
                            colors.text_muted,
                            colors.error,
                            0.35,
                        )));
                    }
                    Shown::Image(bytes) => {
                        let texture = match images.get(&(i, k)) {
                            Some(tex) => Some(tex.clone()),
                            _ => {
                                vyron_insight::game::decode_png(bytes, 4096).map(|(w, h, rgba)| {
                                    let image = egui::ColorImage::from_rgba_unmultiplied(
                                        [w as usize, h as usize],
                                        &rgba,
                                    );
                                    let tex = ui.ctx().load_texture(
                                        format!("vyron-nb-{i}-{k}"),
                                        image,
                                        egui::TextureOptions::LINEAR,
                                    );
                                    images.insert((i, k), tex.clone());
                                    tex
                                })
                            }
                        };
                        if let Some(tex) = texture {
                            let size = tex.resolution_vec2();
                            let scale = (ui.available_width() / size.x)
                                .min(IMAGE_HEIGHT / size.y)
                                .min(1.0);
                            ui.add(
                                egui::Image::new(&tex)
                                    .fit_to_exact_size(vec2(size.x * scale, size.y * scale))
                                    .bg_fill(Color32::WHITE),
                            );
                        }
                    }
                }
            }
        });
}

/// The interpreter as a person reads it: `python3`, or `python (.venv)`
/// when it lives in the project's virtual environment.
fn short_python(path: &std::path::Path) -> String {
    let name = path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    );
    let env = path
        .parent()
        .and_then(|bin| bin.parent())
        .and_then(|env| env.file_name())
        .map(|e| e.to_string_lossy().into_owned())
        .filter(|e| matches!(e.as_str(), ".venv" | "venv" | "env"));
    match env {
        Some(env) => format!("{name} ({env})"),
        None => name,
    }
}

/// The tallest a figure is drawn, so one chart never fills the page.
const IMAGE_HEIGHT: f32 = 380.0;

/// A long output, cut to its last lines.
fn shorten(text: &str) -> String {
    const KEEP: usize = 200;
    let text = text.strip_suffix('\n').unwrap_or(text);
    let lines: Vec<&str> = text.lines().collect();
    if lines.len() <= KEEP {
        return text.to_owned();
    }
    format!("…\n{}", lines[lines.len() - KEEP..].join("\n"))
}
