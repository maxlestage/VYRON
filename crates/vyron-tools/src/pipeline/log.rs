//! The log of a job, read inside VYRON: what it said, its errors, and the
//! places of the project it speaks of.

use super::follow::{Refused, lost, with};
use super::{Ask, look_of};
use egui::{Color32, Label, RichText, ScrollArea, TextStyle, Ui};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_forge::runs::{Connector, Run, RunJob, State};
use vyron_panel::host::Host;
use vyron_panel::look::Palette;
use vyron_panel::modal::chip;
use vyron_panel::servers::Server;
use vyron_panel::task::Task;
use vyron_understand::builds::Problem;
use vyron_understand::pipeline::log::{Is, Line, places, read};

/// How often the log of a job that is going is read again.
const AGAIN: Duration = Duration::from_secs(10);
/// How many places of the project are shown.
const PLACES: usize = 50;
/// The longest line drawn, in characters: the rest is in the editor.
const WIDEST: usize = 2_000;

/// A log that was read.
#[derive(Debug, Default)]
pub struct Whole {
    /// Its lines.
    pub lines: Vec<Line>,
    /// Which of them are errors.
    pub errors: Vec<usize>,
    /// Its beginning was left out.
    pub cut: bool,
    /// The places of the project it says are wrong.
    pub places: Vec<Problem>,
}

type Got = (Option<Arc<dyn Connector>>, Result<Whole, Refused>);

/// The log being looked at.
pub struct Reading {
    /// The run it is of.
    pub run: u64,
    /// The number people know it by.
    pub number: u64,
    /// The job.
    pub job: RunJob,
    /// What was read.
    pub whole: Option<Whole>,
    /// Why it was not.
    pub trouble: Option<Refused>,
    task: Option<Task<Got>>,
    /// How the job was when it was last read.
    was: State,
    at: Instant,
    pace: Duration,
    /// Which error was gone to last.
    error: Option<usize>,
    /// The line to bring in view.
    go_to: Option<usize>,
}

impl Reading {
    pub(super) fn new(run: &Run, job: &RunJob) -> Reading {
        Reading {
            run: run.id,
            number: run.number,
            job: job.clone(),
            whole: None,
            trouble: None,
            task: None,
            was: job.state,
            at: Instant::now(),
            pace: AGAIN,
            error: None,
            go_to: None,
        }
    }

    /// What is known of its job now.
    pub(super) fn is_now(&mut self, job: &RunJob) {
        self.job = job.clone();
    }

    /// Whether more of it may come.
    pub fn is_going(&self) -> bool {
        self.job.state.going()
    }

    /// Whether it is time to read it again: its job is going, or has just
    /// ended.
    pub(super) fn is_due(&self) -> bool {
        let ended = self.was.going() && !self.job.state.going();
        self.task.is_none() && (ended || self.is_going() && self.at.elapsed() >= self.pace)
    }

    pub(super) fn read(
        &mut self,
        host: &dyn Host,
        server: Server,
        known: Option<Arc<dyn Connector>>,
        root: PathBuf,
        pace: Duration,
    ) {
        // As often as the runs, when the server counts the questions.
        self.pace = if server.is_signed() { AGAIN } else { pace };
        self.was = self.job.state;
        let (job, t) = (self.job.clone(), host.strings());
        let task = Task::spawn("vyron-pipeline-log", &host.repaint(), move |w| {
            with(&server, known, t, |connector| {
                let log = connector.log(&job, &|| !w.stopped())?;
                let lines = read(&log.text);
                let passed = job.state == State::Success;
                let errors = lines.iter().enumerate();
                let errors = errors.filter(|(_, line)| line.is == Is::Error);
                Ok(Whole {
                    errors: errors.map(|(at, _)| at).collect(),
                    cut: log.cut,
                    places: places(&lines, &server.path, &root, passed),
                    lines,
                })
            })
        });
        self.task = Some(task);
    }

    /// Takes the log that came, and gives the connector to keep.
    pub(super) fn poll(&mut self, t: &'static Strings) -> Option<Option<Arc<dyn Connector>>> {
        let ended = self.task.as_mut()?.poll()?;
        self.task = None;
        self.at = Instant::now();
        let (connector, whole) = lost(ended, t);
        match whole {
            Ok(whole) => {
                let first = self.whole.is_none();
                self.trouble = None;
                // To what went wrong, or to the end, as one would scroll.
                if first && !whole.errors.is_empty() {
                    self.error = Some(0);
                    self.go_to = whole.errors.first().copied();
                } else if first {
                    self.go_to = whole.lines.len().checked_sub(1);
                }
                self.whole = Some(whole);
            }
            Err(why) => self.trouble = Some(why),
        }
        Some(connector)
    }

    fn text(&self) -> String {
        let lines = self.whole.iter().flat_map(|whole| &whole.lines);
        lines.fold(String::new(), |text, line| text + &line.text + "\n")
    }
}

/// Draws the log in place of the graph; false when the person goes back.
pub(super) fn show(
    ui: &mut Ui,
    log: &mut Reading,
    server: Option<&Server>,
    ask: &mut Option<Ask>,
    t: &'static Strings,
    colors: &Palette,
) -> bool {
    let mut stays = true;
    ui.horizontal_wrapped(|ui| {
        let back = format!("{} {}", vyron_panel::icons::CHEVRON_LEFT, t.vp_log_back);
        stays = !ui.button(back).clicked();
        ui.label(RichText::new(&log.job.name).strong());
        let (icon, color, word) = look_of(log.job.state, t, colors);
        ui.label(RichText::new(icon).color(color));
        chip(ui, word, color, colors);
        if let Some(seconds) = log.job.seconds {
            muted(ui, &super::duration(seconds), colors);
        }
        muted(ui, &fill(t.vp_run_short, &[&log.number]), colors);
        if let (Some(page), Some(server)) = (&log.job.page, server) {
            let text = fill(t.vp_run_open, &[&server.address.host()]);
            if ui.link(RichText::new(text).size(12.0)).clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(page));
            }
        }
        if log.task.is_some() {
            vyron_panel::spinner::spinner(ui);
        }
    });
    if let Some(why) = &log.trouble {
        super::refusal(ui, why, ask, t, colors);
    } else if log.whole.is_none() {
        muted(ui, t.vp_log_loading, colors);
    }
    let Some(whole) = &log.whole else {
        return stays;
    };
    if whole.lines.is_empty() {
        muted(ui, t.vp_log_empty, colors);
        return stays;
    }
    let mut error = log.error;
    let mut go_to = log.go_to.take();
    ui.horizontal_wrapped(|ui| {
        if !whole.errors.is_empty() {
            let at = error.map_or(0, |at| at + 1);
            ui.label(
                RichText::new(fill(t.vp_log_error, &[&at, &whole.errors.len()]))
                    .size(12.0)
                    .color(colors.error),
            );
            if ui.button(t.vp_log_next).clicked() {
                let next = error.map_or(0, |at| (at + 1) % whole.errors.len());
                error = Some(next);
                go_to = Some(whole.errors[next]);
            }
        }
        if ui.button(t.vp_log_editor).clicked() {
            *ask = Some(Ask::Text(log.text()));
        }
        if ui.button(t.vp_log_copy).clicked() {
            ui.ctx().copy_text(log.text());
        }
        if whole.cut {
            muted(ui, t.vp_log_cut, colors);
        }
    });
    if !whole.places.is_empty() {
        muted(ui, t.vp_log_places, colors);
        ScrollArea::vertical()
            .id_salt("vyron-pipeline-places")
            .max_height(84.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for problem in whole.places.iter().take(PLACES) {
                    ui.horizontal(|ui| {
                        let place = format!("{}:{}", problem.file, problem.line);
                        if ui
                            .link(RichText::new(place).monospace().size(11.5))
                            .clicked()
                        {
                            let file = PathBuf::from(&problem.file);
                            *ask = Some(Ask::Place(file, problem.line, problem.column));
                        }
                        let said = RichText::new(&problem.message).size(12.0);
                        ui.add(Label::new(said).truncate());
                    });
                }
            });
    }
    ui.separator();
    lines(ui, whole, go_to, colors);
    log.error = error;
    stays
}

/// The lines, those in view alone.
fn lines(ui: &mut Ui, whole: &Whole, go_to: Option<usize>, colors: &Palette) {
    let height = ui.text_style_height(&TextStyle::Monospace);
    // As close as in a terminal, and as high as counted here.
    ui.spacing_mut().interact_size.y = height;
    ui.spacing_mut().item_spacing.y = 2.0;
    let row = height + ui.spacing().item_spacing.y;
    let mut area = ScrollArea::both()
        .id_salt("vyron-pipeline-log")
        .auto_shrink([false, false]);
    if let Some(line) = go_to {
        let above = (ui.available_height() / 2.0).min(6.0 * row);
        area = area.vertical_scroll_offset((line as f32 * row - above).max(0.0));
    }
    area.show_rows(ui, height, whole.lines.len(), |ui, shown| {
        for at in shown {
            let line = &whole.lines[at];
            let color = match line.is {
                Is::Error => colors.error,
                Is::Warning => colors.warning,
                Is::Title => colors.accent,
                Is::Command => colors.info,
                Is::Said => colors.text,
            };
            ui.horizontal(|ui| {
                let number = format!("{:>5}", at + 1);
                let number = RichText::new(number).monospace().color(colors.text_muted);
                ui.add(Label::new(number).selectable(false));
                ui.add(Label::new(shown_line(line, color)).extend());
            });
        }
    });
}

fn shown_line(line: &Line, color: Color32) -> RichText {
    let text: String = match line.text.char_indices().nth(WIDEST) {
        Some((at, _)) => format!("{}…", &line.text[..at]),
        None => line.text.clone(),
    };
    let text = RichText::new(text).monospace().color(color);
    match line.is {
        Is::Title => text.strong(),
        _ => text,
    }
}

fn muted(ui: &mut Ui, text: &str, colors: &Palette) {
    ui.label(RichText::new(text).size(12.0).color(colors.text_muted));
}
