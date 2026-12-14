//! Jupyter notebooks (`.ipynb`) shown as what they are: cells of text and of
//! code, with what running them gave (text, errors, pictures). The code runs
//! in the Python of the computer (the project's virtual environment first),
//! the variables kept from one cell to the next; no Jupyter needed.
//!
//! The notebook is a view over its document: the cells are read from its
//! text, and written back to it as Jupyter writes them, so saving, undoing
//! and the JSON stay those of any file.

use egui::{Color32, FontId, Frame, Margin, RichText, Ui, vec2};
use std::collections::{HashMap, VecDeque};
use vyron_editor_view::document::Document;
use vyron_insight::notebook::{Cell, CellKind, Event, Kernel, Notebook, Shown};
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
    pub version: Option<u64>,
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
pub fn short_python(path: &std::path::Path) -> String {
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
