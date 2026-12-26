//! Code Tours: the guided walks of a project through its code
//! (`vyron_understand::tours`). The list of the tours in a window; a tour
//! taken step by step in a card over the editor, the line of each step
//! selected in its file; a tour recorded step by step from the caret.

use crate::look::{Palette, mix};
use crate::modal::{self, chip};
use crate::workbench::Workbench;
use egui::{Align2, Frame, Margin, RichText, ScrollArea, TextEdit, vec2};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_panel::unread::Unread;
use vyron_understand::tours::{self, Found, Tour};

/// A step being written: where, and what to say.
#[derive(Debug, Clone, Default)]
pub struct StepForm {
    /// The file, from the root of the project.
    pub file: String,
    /// The line, from 1.
    pub line: usize,
    /// The text of the line, to find it again.
    pub code: String,
    /// Its title.
    pub title: String,
    /// What to know, in Markdown.
    pub description: String,
    /// The step changed, by its number; None for a new one.
    pub editing: Option<usize>,
}

/// The Code Tours.
#[derive(Default)]
pub struct ToursState {
    /// The window of the list is open.
    pub open: bool,
    /// The project.
    pub root: Option<PathBuf>,
    /// Its tours.
    pub tours: Vec<Found>,
    /// The tour taken, and its step.
    pub playing: Option<(usize, usize)>,
    /// The tour the steps are added to.
    pub recording: Option<usize>,
    /// A step being written.
    pub form: Option<StepForm>,
    /// The title of a new tour.
    pub new_title: String,
    /// Why a tour could not be written.
    pub error: Option<String>,
    /// The step text field takes the keyboard at the next frame.
    focus: bool,
    /// The line to select once its file is open.
    select: Option<(PathBuf, usize)>,
    /// What was being written in the projects left.
    waiting: HashMap<PathBuf, Unfinished>,
}

/// What was being written of the tours of a project left.
struct Unfinished {
    /// The tour the steps are added to, by its file.
    recording: Option<PathBuf>,
    /// The one of the step being changed, and that step.
    playing: Option<(PathBuf, usize)>,
    form: Option<StepForm>,
    new_title: String,
}

impl ToursState {
    fn tour(&self, i: usize) -> Option<&Tour> {
        self.tours.get(i).and_then(|f| f.tour.as_ref().ok())
    }

    /// The tour taken, and its step.
    pub fn step(&self) -> Option<(&Tour, usize)> {
        let (tour, step) = self.playing?;
        self.tour(tour).map(|t| (t, step))
    }
}

impl Workbench {
    fn tours_load(&mut self) {
        let root = self.explorer.tree.as_ref().map(|t| t.root().to_path_buf());
        let state = &mut self.project.tours;
        // The same tours, by their file, if they are still there.
        let playing = state
            .playing
            .and_then(|(i, s)| state.tours.get(i).map(|f| (f.path.clone(), s)));
        let recording = state
            .recording
            .and_then(|i| state.tours.get(i).map(|f| f.path.clone()));
        state.tours = root.as_deref().map(tours::load).unwrap_or_default();
        let at = |path: &PathBuf| state.tours.iter().position(|f| &f.path == path);
        state.playing = playing.and_then(|(p, s)| at(&p).map(|i| (i, s)));
        state.recording = recording.and_then(|p| at(&p));
        state.root = root;
    }

    /// The project is left: its tour ends. One being written waits there.
    pub(crate) fn tours_leave(&mut self, left: &Path) {
        let before = std::mem::take(&mut self.project.tours);
        let file = |i: usize| before.tours.get(i).map(|f| f.path.clone());
        let changes = before.form.as_ref().is_some_and(|f| f.editing.is_some());
        let unfinished = Unfinished {
            recording: before.recording.and_then(file),
            playing: (before.playing.filter(|_| changes))
                .and_then(|(i, step)| file(i).zip(Some(step))),
            form: before.form,
            new_title: before.new_title,
        };
        let mut waiting = before.waiting;
        if unfinished.recording.is_some()
            || unfinished.form.is_some()
            || !unfinished.new_title.trim().is_empty()
        {
            waiting.insert(left.to_path_buf(), unfinished);
        }
        self.project.tours = ToursState {
            open: before.open,
            waiting,
            ..ToursState::default()
        };
    }

    /// Whether the tours of `folder` are to be read: their list is open, or
    /// one was being written there.
    pub(crate) fn tours_wait(&self, folder: &Path) -> bool {
        let tours = &self.project.tours;
        tours.open || tours.waiting.contains_key(folder)
    }

    /// Reads the tours of the project open, and gives back what was being
    /// written there.
    pub(crate) fn tours_enter(&mut self) {
        self.tours_load();
        let state = &mut self.project.tours;
        state.error = None;
        let root = state.root.as_ref();
        let Some(back) = root.and_then(|root| state.waiting.remove(root)) else {
            return;
        };
        let at = |path: PathBuf| state.tours.iter().position(|f| f.path == path);
        state.recording = back.recording.and_then(at);
        state.playing = back.playing.and_then(|(p, step)| at(p).map(|i| (i, step)));
        state.form = back.form;
        state.new_title = back.new_title;
    }

    /// Opens the list of the tours.
    pub(crate) fn show_tours(&mut self) {
        self.tours_load();
        self.project.tours.open = true;
        self.project.tours.error = None;
    }

    /// Takes a tour from its first step.
    pub(crate) fn tour_start(&mut self, tour: usize) {
        self.project.tours.open = false;
        self.project.tours.playing = Some((tour, 0));
        self.tour_go();
    }

    /// Goes to the step of the tour taken: opens its file, selects its line.
    pub(crate) fn tour_go(&mut self) {
        let Some(root) = self.project.tours.root.clone() else {
            return;
        };
        let Some((tour, step)) = self.project.tours.step() else {
            self.project.tours.playing = None;
            return;
        };
        let Some(s) = tour.steps.get(step).cloned() else {
            return;
        };
        let Some(file) = &s.file else {
            return;
        };
        let path = root.join(file);
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        let line = tours::locate(&s, &text).unwrap_or(0);
        self.open_at(path.clone(), line, 0);
        self.project.tours.select = Some((path, line));
        self.tour_select();
    }

    /// Selects the line of the step, once its file is open.
    pub(crate) fn tour_select(&mut self) {
        let Some((path, line)) = self.project.tours.select.clone() else {
            return;
        };
        let Some(d) = self.docs.iter_mut().find(|d| d.is_file(&path)) else {
            return;
        };
        self.project.tours.select = None;
        let rope = d.buffer.rope();
        let line = line.min(rope.len_lines().saturating_sub(1));
        let start = rope.line_to_char(line);
        let text = rope.line(line);
        let end = start + text.trim_end_matches(['\n', '\r']).chars().count();
        d.buffer.select(start, end);
        d.view.scroll_to_caret = true;
    }

    /// The step before or after; the end of the tour after the last one.
    pub(crate) fn tour_step(&mut self, forward: bool) {
        let Some((tour, step)) = self.project.tours.playing else {
            return;
        };
        let count = self.project.tours.tour(tour).map_or(0, |t| t.steps.len());
        if forward && step + 1 >= count {
            self.project.tours.playing = None;
            return;
        }
        let step = if forward {
            step + 1
        } else {
            step.saturating_sub(1)
        };
        self.project.tours.playing = Some((tour, step));
        self.tour_go();
    }

    /// Writes a step at the line of the caret, in the tour recorded; asks
    /// for the tour first when none is.
    pub(crate) fn tour_add_step(&mut self) {
        self.tours_load();
        let root = self.project.tours.root.clone();
        let here = self.active_document().and_then(|d| {
            let path = d.path.clone()?;
            let rope = d.buffer.rope();
            let line = rope.char_to_line(d.buffer.selection().head);
            let code = rope.line(line).to_string();
            Some((path, line, code.trim_end().to_owned()))
        });
        let (Some(root), Some((path, line, code))) = (root, here) else {
            return;
        };
        if self.project.tours.recording.is_none() {
            self.project.tours.open = true;
            return;
        }
        self.project.tours.form = Some(StepForm {
            file: tours::relative(&root, &path),
            line: line + 1,
            code,
            ..StepForm::default()
        });
        self.project.tours.focus = true;
    }

    fn tour_write(&mut self, i: usize, tour: Tour) {
        let state = &mut self.project.tours;
        let (Some(root), Some(found)) = (&state.root, state.tours.get(i)) else {
            return;
        };
        let file = root.join(&found.path);
        if self.online_keeps_from_writing(&file) {
            return;
        }
        let state = &self.project.tours;
        let (Some(root), Some(found)) = (state.root.clone(), state.tours.get(i)) else {
            return;
        };
        let path = found.path.clone();
        if self.tour_put(&root, &path, &tour)
            && let Some(found) = self.project.tours.tours.get_mut(i)
        {
            found.tour = Ok(tour);
            self.project.tours.error = None;
        }
    }

    /// Writes a tour, and tells it; the window says why when it cannot.
    fn tour_put(&mut self, root: &Path, path: &Path, tour: &Tour) -> bool {
        let mut door = self.notes_door(root);
        let saved = tours::save(&mut door, root, path, tour);
        self.files_changed(door.close());
        let error = saved.err().map(|e| self.strings().plain(&e.to_string()));
        let written = error.is_none();
        if !written {
            self.project.tours.error = error;
        }
        written
    }

    fn tour_create(&mut self) {
        let title = self.project.tours.new_title.trim().to_owned();
        let Some(root) = self.project.tours.root.clone() else {
            return;
        };
        if title.is_empty() {
            return;
        }
        let path = tours::new_path(&root, &title);
        if self.online_keeps_from_writing(&root.join(&path)) {
            return;
        }
        let tour = Tour {
            title,
            ..Tour::default()
        };
        if !self.tour_put(&root, &path, &tour) {
            return;
        }
        self.project.tours.new_title.clear();
        self.tours_load();
        self.project.tours.recording = self.project.tours.tours.iter().position(|f| f.path == path);
        self.project.tours.open = false;
    }

    fn tour_save_step(&mut self, form: StepForm) {
        let Some(i) = self
            .project
            .tours
            .recording
            .or(self.project.tours.playing.map(|p| p.0))
        else {
            return;
        };
        let Some(mut tour) = self.project.tours.tour(i).cloned() else {
            return;
        };
        let title = form.title.trim();
        let mut step = form
            .editing
            .and_then(|n| tour.steps.get(n).cloned())
            .unwrap_or_default();
        step.title = (!title.is_empty()).then(|| title.to_owned());
        step.description = form.description.trim().to_owned();
        if form.editing.is_none() {
            step.file = Some(form.file);
            step.line = Some(form.line);
            step.pattern = tours::pattern_for(&form.code);
        }
        match form.editing {
            Some(n) if n < tour.steps.len() => tour.steps[n] = step,
            _ => tour.steps.push(step),
        }
        self.tour_write(i, tour);
        self.project.tours.form = None;
    }

    fn tour_delete_step(&mut self, n: usize) {
        let Some((i, _)) = self.project.tours.playing else {
            return;
        };
        let Some(mut tour) = self.project.tours.tour(i).cloned() else {
            return;
        };
        if n < tour.steps.len() {
            tour.steps.remove(n);
        }
        let left = tour.steps.len();
        self.tour_write(i, tour);
        self.project.tours.form = None;
        if left == 0 {
            self.project.tours.playing = None;
        } else {
            self.project.tours.playing = Some((i, n.min(left - 1)));
            self.tour_go();
        }
    }
}

/// What a click asked for, done once the window is drawn.
enum Ask {
    Start(usize),
    Record(usize),
    Create,
    Save(StepForm),
    Delete(usize),
}

/// Shows the windows and the card of Code Tours.
pub fn window(wb: &mut Workbench, ctx: &egui::Context, t: &'static Strings, colors: &Palette) {
    wb.tour_select();
    let mut asks = Vec::new();
    list(wb, ctx, t, colors, &mut asks);
    form(wb, ctx, t, colors, &mut asks);
    card(wb, ctx, t, colors);
    for ask in asks {
        match ask {
            Ask::Start(i) => wb.tour_start(i),
            Ask::Record(i) => {
                wb.project.tours.recording = Some(i);
                wb.project.tours.open = false;
            }
            Ask::Create => wb.tour_create(),
            Ask::Save(form) => wb.tour_save_step(form),
            Ask::Delete(n) => wb.tour_delete_step(n),
        }
    }
}

fn list(
    wb: &mut Workbench,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
    asks: &mut Vec<Ask>,
) {
    if !wb.project.tours.open {
        return;
    }
    let subtitle = if wb.project.tours.root.is_none() {
        String::new()
    } else if wb.project.tours.tours.len() == 1 {
        t.ct_summary_one.to_owned()
    } else {
        fill(t.ct_summary, &[&wb.project.tours.tours.len()])
    };
    // Tours can be among what is online only.
    wb.say_unread(ctx, &Unread::NotRead);
    let state = &mut wb.project.tours;
    let header = modal::show(
        ctx,
        "vyron-tours",
        t,
        colors,
        (crate::icons::TOUR, t.ct_title, &subtitle),
        (760.0, 560.0),
        Some(t.pw_refresh),
        |ui| {
            if state.root.is_none() {
                ui.label(RichText::new(t.tm_no_folder).color(colors.text_muted));
                return;
            }
            if let Some(e) = &state.error {
                ui.label(RichText::new(e).color(colors.error));
            }
            ui.horizontal(|ui| {
                let field = TextEdit::singleline(&mut state.new_title)
                    .hint_text(t.ct_new_hint)
                    .desired_width(ui.available_width() - 150.0)
                    .margin(Margin::symmetric(8, 5))
                    .show(ui)
                    .response;
                let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                let ok = !state.new_title.trim().is_empty();
                if ui
                    .add_enabled(
                        ok,
                        egui::Button::new(format!("{}  {}", crate::icons::ADD, t.ct_new)),
                    )
                    .clicked()
                    || (enter && ok)
                {
                    asks.push(Ask::Create);
                }
            });
            ui.add_space(8.0);
            if state.tours.is_empty() {
                ui.label(RichText::new(t.ct_empty).color(colors.text_muted));
                return;
            }
            ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                for (i, found) in state.tours.iter().enumerate() {
                    Frame::new()
                        .fill(mix(colors.surface, colors.text, 0.03))
                        .stroke(egui::Stroke::new(
                            1.0,
                            mix(colors.surface, colors.border, 0.8),
                        ))
                        .corner_radius(10)
                        .inner_margin(Margin::symmetric(12, 10))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(found.title()).strong().size(14.0));
                                match &found.tour {
                                    Ok(tour) => {
                                        let steps = if tour.steps.len() == 1 {
                                            t.ct_step_one.to_owned()
                                        } else {
                                            fill(t.ct_steps, &[&tour.steps.len()])
                                        };
                                        chip(ui, &steps, colors.accent, colors);
                                        if tour.primary == Some(true) {
                                            chip(ui, t.ct_primary, colors.success, colors);
                                        }
                                        if state.recording == Some(i) {
                                            chip(ui, t.ct_recording, colors.error, colors);
                                        }
                                    }
                                    Err(_) => {
                                        chip(ui, t.ct_unreadable, colors.error, colors);
                                    }
                                }
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        let Ok(tour) = &found.tour else {
                                            return;
                                        };
                                        if ui
                                            .add_enabled(
                                                !tour.steps.is_empty(),
                                                egui::Button::new(format!(
                                                    "{}  {}",
                                                    crate::icons::PLAY,
                                                    t.ct_start
                                                )),
                                            )
                                            .clicked()
                                        {
                                            asks.push(Ask::Start(i));
                                        }
                                        if ui
                                            .button(format!(
                                                "{}  {}",
                                                crate::icons::RECORD,
                                                t.ct_record
                                            ))
                                            .on_hover_text(t.ct_record_hint)
                                            .clicked()
                                        {
                                            asks.push(Ask::Record(i));
                                        }
                                    },
                                );
                            });
                            if let Ok(Tour {
                                description: Some(d),
                                ..
                            }) = &found.tour
                                && !d.trim().is_empty()
                            {
                                ui.label(RichText::new(d).color(colors.text_muted));
                            }
                            ui.label(
                                RichText::new(found.path.to_string_lossy())
                                    .size(11.0)
                                    .color(colors.text_muted),
                            );
                        });
                    ui.add_space(6.0);
                }
            });
        },
    );
    if header.close {
        wb.project.tours.open = false;
    }
    if header.refresh {
        wb.show_tours();
    }
}

fn form(
    wb: &mut Workbench,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
    asks: &mut Vec<Ask>,
) {
    let state = &mut wb.project.tours;
    let Some(f) = &mut state.form else {
        return;
    };
    let tour = state
        .recording
        .or(state.playing.map(|p| p.0))
        .and_then(|i| state.tours.get(i))
        .map(Found::title)
        .unwrap_or_default();
    let subtitle = format!("{tour} · {}:{}", f.file, f.line);
    let mut save = false;
    let mut delete = false;
    let focus = std::mem::take(&mut state.focus);
    let header = modal::show(
        ctx,
        "vyron-tour-step",
        t,
        colors,
        (crate::icons::TOUR, t.ct_step_title, &subtitle),
        (620.0, 380.0),
        None,
        |ui| {
            if !f.code.trim().is_empty() {
                Frame::new()
                    .fill(colors.background)
                    .corner_radius(6)
                    .inner_margin(Margin::symmetric(8, 4))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new(f.code.trim()).monospace().size(12.5));
                    });
                ui.add_space(6.0);
            }
            let title = TextEdit::singleline(&mut f.title)
                .hint_text(t.ct_title_hint)
                .desired_width(f32::INFINITY)
                .margin(Margin::symmetric(8, 5))
                .show(ui)
                .response;
            if focus {
                title.request_focus();
            }
            ui.add_space(6.0);
            TextEdit::multiline(&mut f.description)
                .hint_text(t.ct_description_hint)
                .desired_width(f32::INFINITY)
                .desired_rows(8)
                .show(ui);
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let ok = !f.description.trim().is_empty() || !f.title.trim().is_empty();
                if ui
                    .add_enabled(
                        ok,
                        egui::Button::new(t.ct_save).fill(mix(colors.surface, colors.accent, 0.35)),
                    )
                    .clicked()
                {
                    save = true;
                }
                if f.editing.is_some() && ui.button(t.ct_delete_step).clicked() {
                    delete = true;
                }
                ui.label(
                    RichText::new(t.ct_markdown)
                        .size(11.0)
                        .color(colors.text_muted),
                );
            });
        },
    );
    if save {
        asks.push(Ask::Save(f.clone()));
    } else if delete {
        if let Some(n) = f.editing {
            asks.push(Ask::Delete(n));
        }
    } else if header.close {
        state.form = None;
    }
}

/// The card of the step taken, over the editor; or, while a tour is
/// recorded, what is recorded.
fn card(wb: &mut Workbench, ctx: &egui::Context, t: &'static Strings, colors: &Palette) {
    if wb.project.tours.form.is_some() || wb.project.tours.open {
        return;
    }
    let mut go: Option<bool> = None;
    let mut end = false;
    let mut edit = None;
    let mut stop = false;
    let mut add = false;
    let state = &mut wb.project.tours;
    let playing = state.step().map(|(tour, n)| (tour.clone(), n));
    let recording = state
        .recording
        .and_then(|i| state.tours.get(i))
        .map(|f| (f.title(), f.tour.as_ref().map_or(0, |t| t.steps.len())));
    if playing.is_none() && recording.is_none() {
        return;
    }
    egui::Area::new(egui::Id::unique("vyron-tour-card"))
        .order(egui::Order::Foreground)
        .anchor(Align2::RIGHT_BOTTOM, vec2(-28.0, -44.0))
        .show(ctx, |ui| {
            Frame::new()
                .fill(colors.surface)
                .stroke(egui::Stroke::new(
                    1.0,
                    mix(colors.border, colors.accent, 0.45),
                ))
                .corner_radius(12)
                .shadow(ui.visuals().popup_shadow)
                .inner_margin(Margin::same(12))
                .show(ui, |ui| {
                    ui.set_width(400.0);
                    if let Some((tour, n)) = &playing {
                        let step = &tour.steps[(*n).min(tour.steps.len().saturating_sub(1))];
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(crate::icons::TOUR).color(colors.accent));
                            ui.label(
                                RichText::new(&tour.title)
                                    .color(colors.text_muted)
                                    .size(12.0),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if crate::chrome::icon_button(
                                        ui,
                                        crate::icons::CLOSE,
                                        t.ct_end,
                                        22.0,
                                        false,
                                        colors,
                                    )
                                    .clicked()
                                    {
                                        end = true;
                                    }
                                    ui.label(
                                        RichText::new(fill(
                                            t.ct_progress,
                                            &[&(n + 1), &tour.steps.len()],
                                        ))
                                        .color(colors.text_muted)
                                        .size(12.0),
                                    );
                                },
                            );
                        });
                        // The progress, a segment for each step.
                        let (rect, _) = ui.allocate_exact_size(
                            vec2(ui.available_width(), 3.0),
                            egui::Sense::hover(),
                        );
                        let count = tour.steps.len().max(1);
                        let w = rect.width() / count as f32;
                        for i in 0..count {
                            let r = egui::Rect::from_min_size(
                                rect.min + vec2(i as f32 * w + 1.0, 0.0),
                                vec2(w - 2.0, 3.0),
                            );
                            let c = if i <= *n {
                                colors.accent
                            } else {
                                mix(colors.surface, colors.text, 0.12)
                            };
                            ui.painter().rect_filled(r, 2.0, c);
                        }
                        ui.add_space(4.0);
                        if let Some(title) = &step.title {
                            ui.label(RichText::new(title).strong().size(15.0));
                        }
                        if let Some(place) = step.file.as_ref().or(step.directory.as_ref()) {
                            let place = match step.line {
                                Some(l) if step.file.is_some() => format!("{place}:{l}"),
                                _ => place.clone(),
                            };
                            ui.label(
                                RichText::new(place)
                                    .monospace()
                                    .size(11.5)
                                    .color(colors.text_muted),
                            );
                        }
                        ScrollArea::vertical()
                            .id_salt(("vyron-tour-step", n))
                            .max_height(280.0)
                            .show(ui, |ui| {
                                let blocks = crate::markdown::parse(&step.description);
                                crate::markdown::inline(ui, &blocks, colors, t, &mut |_, _, _| {});
                            });
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            if ui
                                .add_enabled(
                                    *n > 0,
                                    egui::Button::new(format!("←  {}", t.ct_previous)),
                                )
                                .clicked()
                            {
                                go = Some(false);
                            }
                            let last = n + 1 >= tour.steps.len();
                            let next = if last {
                                t.ct_finish.to_owned()
                            } else {
                                format!("{}  →", t.ct_next)
                            };
                            if ui
                                .add(egui::Button::new(next).fill(mix(
                                    colors.surface,
                                    colors.accent,
                                    0.35,
                                )))
                                .clicked()
                            {
                                go = Some(true);
                            }
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui.small_button(t.ct_edit).clicked() {
                                        edit = Some((*n, step.clone()));
                                    }
                                },
                            );
                        });
                    } else if let Some((title, steps)) = &recording {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(crate::icons::RECORD).color(colors.error));
                            let steps = if *steps == 1 {
                                t.ct_step_one.to_owned()
                            } else {
                                fill(t.ct_steps, &[steps])
                            };
                            ui.label(
                                RichText::new(fill(t.ct_recording_tour, &[title, &steps]))
                                    .size(12.5),
                            );
                        });
                        ui.horizontal(|ui| {
                            if ui
                                .button(format!("{}  {}", crate::icons::ADD, t.ct_add_here))
                                .clicked()
                            {
                                add = true;
                            }
                            if ui.button(t.ct_stop).clicked() {
                                stop = true;
                            }
                        });
                    }
                });
        });
    if end {
        wb.project.tours.playing = None;
    }
    if let Some(forward) = go {
        wb.tour_step(forward);
    }
    if let Some((n, step)) = edit {
        wb.project.tours.form = Some(StepForm {
            file: step
                .file
                .clone()
                .or(step.directory.clone())
                .unwrap_or_default(),
            line: step.line.unwrap_or(0),
            code: String::new(),
            title: step.title.clone().unwrap_or_default(),
            description: step.description.clone(),
            editing: Some(n),
        });
        wb.project.tours.focus = true;
    }
    if stop {
        wb.project.tours.recording = None;
    }
    if add {
        wb.tour_add_step();
    }
}
