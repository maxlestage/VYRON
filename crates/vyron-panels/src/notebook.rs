//! Jupyter notebooks (`.ipynb`) shown as what they are: cells of text and of
//! code, with what running them gave (text, errors, pictures). The code runs
//! in the Python of the computer (the project's virtual environment first),
//! the variables kept from one cell to the next; no Jupyter needed.
//!
//! The notebook is a view over its document: the cells are read from its
//! text, and written back to it as Jupyter writes them, so saving, undoing
//! and the JSON stay those of any file.

use crate::ipynb::{Cell, CellKind, Event, Kernel, Notebook, Shown};
use egui::{Color32, FontId, Frame, Margin, RichText, Ui, vec2};
use std::collections::{HashMap, VecDeque};
use vyron_editor_view::document::Document;
use vyron_filesystem::TextVersion;
use vyron_panel::look::{Palette, mix};

/// How long the cells wait, once changed, before their text is written in
/// the document.
pub const SETTLE: f64 = 0.4;

/// What wakes the window when the Python says something.
pub type Wake = std::sync::Arc<dyn Fn() + Send + Sync>;

/// The notebook of a document.
#[derive(Default)]
pub struct NotebookView {
    /// The cells read from the document; none while it cannot be read.
    pub nb: Option<Notebook>,
    /// Why the document cannot be read as a notebook.
    pub error: Option<String>,
    /// The version of the document the cells are in step with.
    pub version: Option<TextVersion>,
    /// When the cells changed, not yet written in the document.
    pub changed_at: Option<f64>,
    /// The cell chosen, by its index.
    pub selected: usize,
    /// The cell of text being written.
    pub editing: Option<usize>,
    /// The Python that runs the cells, started at the first run.
    pub kernel: Option<Kernel>,
    /// Why the Python could not start.
    pub kernel_error: Option<String>,
    /// The cells waiting to run, in order.
    pub queue: VecDeque<usize>,
    /// The cell running now.
    pub running: Option<usize>,
    /// The text of the document shown instead of its cells.
    pub json: bool,
    /// The images the cells output, by cell and output.
    pub images: HashMap<(usize, usize), egui::TextureHandle>,
    /// The text cells laid out as Markdown, with the text they were laid out from.
    pub blocks: HashMap<usize, (String, Vec<vyron_markdown::Placed>)>,
    /// A cell to give the keyboard to.
    pub focus: Option<usize>,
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
    pub fn read(&mut self, doc: &Document) {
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

    /// Reads the cells again, others having written the file: what was not
    /// written from the old ones is let go, for it would take their work
    /// away. What runs goes on in its cell, wherever that is now.
    pub fn read_again(&mut self, doc: &Document) {
        let old = self.nb.take();
        self.changed_at = None;
        self.version = None;
        self.editing = None;
        self.read(doc);
        let now = self.nb.as_ref().map_or(&[][..], |nb| &nb.cells);
        self.selected = self.selected.min(now.len().saturating_sub(1));
        let place = |i: usize| {
            let source = &old.as_ref()?.cells.get(i)?.source;
            let is_it = |c: &Cell| c.kind == CellKind::Code && c.source == *source;
            if now.get(i).is_some_and(is_it) {
                return Some(i);
            }
            now.iter().position(is_it)
        };
        // Gone, it runs to its end all the same: what it says has no cell.
        self.running = self.running.map(|i| place(i).unwrap_or(usize::MAX));
        self.queue = self.queue.iter().filter_map(|i| place(*i)).collect();
    }

    /// Writes the cells in the document.
    pub fn write(&mut self, doc: &mut Document) {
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

    /// Notes the cells changed at `now`: they are written in the document soon.
    pub fn changed(&mut self, now: f64) {
        self.changed_at = Some(now);
    }

    /// Runs a cell of code, after those waiting.
    pub fn run(&mut self, i: usize, doc: &Document, wake: Wake, now: f64) {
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
    pub fn poll(&mut self, now: f64) -> Option<String> {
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
    pub fn stop(&mut self) {
        self.kernel = None;
        self.running = None;
        self.queue.clear();
    }

    /// Whether a cell runs or waits to.
    pub fn busy(&self) -> bool {
        self.running.is_some() || !self.queue.is_empty()
    }
}

/// What a click in the notebook asked for.
pub enum Ask {
    /// Follow a link of a cell of text.
    Follow(String),
    /// Run this cell.
    Run(usize),
    /// Run every cell of code, in order.
    RunAll,
    /// Stop the Python.
    Stop,
    /// Clear the outputs of every cell.
    Clear,
    /// Add a cell of this kind after the one chosen.
    Add(CellKind),
    /// Move this cell up.
    Up(usize),
    /// Move this cell down.
    Down(usize),
    /// Delete this cell.
    Delete(usize),
    /// Turn this cell into one of this kind.
    Turn(usize, CellKind),
    /// Show the text of the document instead of its cells, or back.
    Json,
}

/// What running a cell gave.
pub fn outputs(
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
                            _ => vyron_panel::image::decode_png(bytes, 4096).map(|(w, h, rgba)| {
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
                            }),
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
pub fn short_python(path: &std::path::Path) -> String {
    let name = path.file_name().map_or_else(
        || vyron_core::paths::readable(path),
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
pub const IMAGE_HEIGHT: f32 = 380.0;

/// A long output, cut to its last lines.
pub fn shorten(text: &str) -> String {
    const KEEP: usize = 200;
    let text = text.strip_suffix('\n').unwrap_or(text);
    let lines: Vec<&str> = text.lines().collect();
    if lines.len() <= KEEP {
        return text.to_owned();
    }
    format!("…\n{}", lines[lines.len() - KEEP..].join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::Stage;
    use serde_json::json;
    use std::path::PathBuf;
    use vyron_panel::fake::Fake;

    /// A picture of one pixel.
    const PIXEL: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";

    #[test]
    fn cells_read_again_drop_the_old_ones_and_follow_what_runs() {
        let book = |sources: &[&str]| {
            let cells = sources.iter().map(|source| {
                json!({"cell_type": "code", "metadata": {}, "execution_count": null,
                       "source": [source], "outputs": []})
            });
            let cells: Vec<_> = cells.collect();
            json!({"nbformat": 4, "nbformat_minor": 5, "metadata": {}, "cells": cells}).to_string()
        };
        let mut doc = Document::untitled(
            vyron_filesystem::DocumentIds::default().give(),
            "sales.ipynb".into(),
        );
        doc.buffer.load(&book(&["a", "b", "c"]));
        let mut view = NotebookView::default();
        view.read(&doc);
        // Not written yet when others write the file.
        view.changed(0.0);
        view.running = Some(1);
        view.queue = VecDeque::from([2, 0]);
        view.selected = 2;
        let new = book(&["new", "b"]);
        doc.buffer.load(&new);
        view.read_again(&doc);
        view.write(&mut doc);
        assert_eq!(doc.buffer.text(), new);
        assert_eq!(view.nb.as_ref().map(|nb| nb.cells.len()), Some(2));
        assert_eq!((view.running, view.selected), (Some(1), 1));
        assert!(view.queue.is_empty());
        // Its cell moves, then is gone: it still runs.
        doc.buffer.load(&book(&["b", "new"]));
        view.read_again(&doc);
        assert_eq!(view.running, Some(0));
        doc.buffer.load(&book(&["new"]));
        view.read_again(&doc);
        assert!(view.busy());
        assert!(view.running.is_some_and(|i| i > 0));
    }

    #[test]
    fn a_notebook_shows_what_each_cell_gave() {
        let code = |source: &str, outputs| {
            json!({"cell_type": "code", "metadata": {}, "execution_count": 1,
                   "source": [source], "outputs": outputs})
        };
        let long: String = (1..=300).map(|i| format!("row {i}\n")).collect();
        let text = json!({
            "nbformat": 4, "nbformat_minor": 4,
            "metadata": {"language_info": {"name": "python"}},
            "cells": [
                code("6 * 7", json!([
                    {"output_type": "stream", "name": "stdout", "text": ["working\n", "done\n"]},
                    {"output_type": "execute_result", "execution_count": 1, "metadata": {},
                     "data": {"text/plain": ["42"]}},
                ])),
                code("1 / 0", json!([
                    {"output_type": "error", "ename": "ZeroDivisionError",
                     "evalue": "division by zero",
                     "traceback": ["\u{1b}[31mTraceback\u{1b}[0m", "line 1"]},
                ])),
                code("plot()", json!([
                    {"output_type": "display_data", "metadata": {},
                     "data": {"image/png": PIXEL, "text/plain": ["<Figure>"]}},
                ])),
                code("rows()", json!([
                    {"output_type": "stream", "name": "stdout", "text": long},
                ])),
            ],
        })
        .to_string();
        let decoded = vyron_filesystem::text::decode(text.as_bytes()).unwrap();
        let doc = Document::from_file(
            vyron_filesystem::DocumentIds::default().give(),
            PathBuf::from("sums.ipynb"),
            decoded,
        );
        assert!(is_notebook(&doc));
        let view = (NotebookView::default(), doc, 0);

        // The cell chosen, as the page shows it.
        let mut stage = Stage::with(
            Fake::default(),
            view,
            |ui, (view, doc, chosen), _, _, colors| {
                view.read(doc);
                if let Some(e) = &view.error {
                    ui.label(format!("unreadable: {e}"));
                }
                let NotebookView { nb, images, .. } = view;
                if let Some(cell) = nb.as_ref().and_then(|nb| nb.cells.get(*chosen)) {
                    egui::ScrollArea::vertical()
                        .stick_to_bottom(true)
                        .show(ui, |ui| outputs(ui, cell, *chosen, images, colors, 14.0));
                }
                false
            },
        );
        stage.assert_shows(&["working\ndone", "42"]);
        stage.view().2 = 1;
        stage.draw();
        stage.assert_shows(&["ZeroDivisionError: division by zero", "Traceback\nline 1"]);
        stage.assert_hides(&["42", "\u{1b}"]);
        // The figure is drawn, and its text is not.
        stage.view().2 = 2;
        stage.draw();
        let sizes: Vec<_> = stage.view().0.images.iter().collect();
        assert_eq!(sizes.len(), 1);
        assert_eq!((sizes[0].0, sizes[0].1.resolution()), (&(2, 0), [1, 1]));
        stage.assert_hides(&["Figure"]);
        // A long output keeps its end.
        stage.view().2 = 3;
        stage.draw();
        stage.assert_shows(&["…\nrow 101\n", "row 300"]);
        stage.assert_hides(&["row 100\n"]);

        // A cell cleared is written in the document, the others kept.
        let (view, doc, chosen) = stage.view();
        view.nb.as_mut().unwrap().cells[0].outputs.clear();
        view.changed(0.0);
        view.write(doc);
        *chosen = 0;
        let written = Notebook::parse(&doc.buffer.text()).unwrap();
        assert!(written.cells[0].outputs.is_empty());
        assert_eq!(written.cells[1].outputs.len(), 1);
        stage.draw();
        stage.assert_hides(&["working"]);

        // The text is broken by hand: it says so, and shows no old cell.
        let (_, doc, chosen) = stage.view();
        doc.buffer.set_text("{\"cells\": [");
        *chosen = 1;
        stage.draw();
        stage.assert_shows(&["unreadable: "]);
        stage.assert_hides(&["ZeroDivisionError"]);
    }

    #[test]
    fn the_python_of_the_project_is_told_from_the_one_of_the_computer() {
        let bin = PathBuf::from("app").join(".venv").join("bin");
        assert_eq!(short_python(&bin.join("python")), "python (.venv)");
        let system = PathBuf::from("usr").join("bin").join("python3");
        assert_eq!(short_python(&system), "python3");
    }
}
