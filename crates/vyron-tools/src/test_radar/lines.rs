//! The lines the tests run through: the last measure of the project, which
//! the margin of the editor shows too, and what Test Radar says of it.

use super::{Asked, TestRadarState, when};
use egui::{Frame, Margin, RichText, ScrollArea, Sense, Ui};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_filesystem::projects::Known;
use vyron_panel::host::Host;
use vyron_panel::look::Palette;
use vyron_panel::task::{Ended, Task};
use vyron_understand::covered::{self, Covered, Kept, Lack, ranges};

/// The last measure of the project in the window.
#[derive(Default)]
pub(super) struct Measured {
    /// The project.
    root: Option<PathBuf>,
    /// Which one it is.
    project: Option<Known>,
    /// Its last measure.
    pub covered: Option<Arc<Covered>>,
    /// Its reading, once.
    reading: Option<Task<Option<Covered>, ()>>,
    read: bool,
    /// Why the last one asked gave nothing.
    pub lack: Option<Lack>,
    /// Whether the command there tells its lines.
    can: Option<(String, bool)>,
}

impl Measured {
    /// Those of the project of the window: read once it is known.
    pub fn follow(&mut self, host: &mut dyn Host) {
        let root = host.root();
        if root != self.root {
            *self = Measured {
                project: root.as_deref().map(|root| host.project_now(root)),
                root,
                ..Measured::default()
            };
        }
        if !self.read
            && let Some(project) = &self.project
            && let Some(dir) = host.kept_file("tried-lines")
            && let Some(known) = project.now()
        {
            self.read = true;
            self.reading = known.map(|project| {
                Task::spawn("vyron-tried-lines", &host.repaint(), move |_| {
                    Kept::of(&dir, &project).read()
                })
            });
        }
        if let Some(reading) = &mut self.reading
            && let Some(ended) = reading.poll()
        {
            self.reading = None;
            // One measured meanwhile is later than the one kept.
            if let (Ended::Done(Some(kept)), None) = (ended, &self.covered) {
                self.covered = Some(Arc::new(kept));
            }
        }
    }

    /// The project is another one, in the same folder.
    pub fn read_again(&mut self) {
        self.root = None;
    }

    /// What a run asked for them gave, in the project `root`.
    pub fn take(&mut self, root: &Path, found: Result<Covered, Lack>) {
        if self.root.as_deref() != Some(root) {
            return;
        }
        match found {
            Ok(covered) => {
                self.covered = Some(Arc::new(covered));
                self.lack = None;
            }
            Err(lack) => self.lack = Some(lack),
        }
    }

    /// Forgets those of the project shown.
    pub fn forget(&mut self, host: &mut dyn Host) {
        self.covered = None;
        self.lack = None;
        let project = self.project.as_ref().and_then(Known::now).flatten();
        if let (Some(dir), Some(project)) = (host.kept_file("tried-lines"), project)
            && let Err(e) = Kept::of(&dir, &project).clear()
        {
            host.say(Level::Error, e.to_string());
        }
    }

    /// Whether this command tells its lines, looked for once.
    pub fn can(&mut self, command: &str, root: &Path) -> bool {
        if self.can.as_ref().is_none_or(|(asked, _)| asked != command) {
            let can = covered::measures(command, root);
            self.can = Some((command.to_owned(), can));
        }
        self.can.as_ref().is_some_and(|(_, can)| *can)
    }
}

/// Keeps a measure for the project, once it is known: on the thread of the
/// tests, as it may be long.
pub(super) fn keep(dir: Option<PathBuf>, project: &Known, covered: &Covered) -> Option<String> {
    let (dir, project) = (dir?, project.wait()?);
    let kept = Kept::of(&dir, &project).write(covered);
    kept.err().map(|e| e.to_string())
}

/// How many of the lines ran, when, and the button that measures them.
pub(super) fn row(
    ui: &mut Ui,
    state: &mut TestRadarState,
    t: &'static Strings,
    colors: &Palette,
    asked: &mut Asked,
) {
    let muted = |text: String| RichText::new(text).size(12.0).color(colors.text_muted);
    ui.horizontal_wrapped(|ui| {
        let command = state.command.trim().to_owned();
        let root = state.root.clone().unwrap_or_default();
        let can = !command.is_empty() && state.measured.can(&command, &root);
        let label = format!("{}  {}", vyron_panel::icons::BEAKER, t.tl_measure);
        let button = egui::Button::new(label);
        let button = ui.add_enabled(can && !state.running(), button);
        let button = button.on_hover_text(t.tl_measure_help);
        if button.on_disabled_hover_text(t.tl_cannot).clicked() {
            asked.lines = true;
        }
        let Some(covered) = &state.measured.covered else {
            ui.label(muted(t.tl_none.to_owned()));
            return;
        };
        let (ran, all) = covered.count();
        // Never 100 when one is left out.
        let part = ran * 100 / all.max(1);
        let text = fill(t.tl_tried, &[&part, &ran, &all]);
        ui.label(RichText::new(text).color(colors.text));
        ui.label(muted(fill(t.tl_when, &[&when(covered.at)])));
    });
    let Some(lack) = &state.measured.lack else {
        return;
    };
    let text = match lack {
        Lack::Never => t.tl_cannot.to_owned(),
        Lack::Nothing => t.tl_nothing.to_owned(),
        Lack::Needs { name, .. } => fill(t.tl_needs, &[name]),
    };
    ui.label(RichText::new(text).size(12.0).color(colors.warning));
    if let Lack::Needs { get, .. } = lack {
        for command in get {
            ui.horizontal(|ui| {
                let shown = RichText::new(command).monospace().size(12.0);
                ui.add(egui::Label::new(shown).truncate());
                let go = ui.small_button(t.tl_get);
                if go.on_hover_text(t.tl_get_help).clicked() {
                    asked.get = Some(command.clone());
                }
            });
        }
    }
}

/// The files with lines that no test runs, those with the most first.
pub(super) fn list(
    ui: &mut Ui,
    state: &TestRadarState,
    t: &Strings,
    colors: &Palette,
    asked: &mut Asked,
) {
    let Some(covered) = &state.measured.covered else {
        ui.label(RichText::new(t.tl_none).color(colors.text_muted));
        return;
    };
    let find = state.find.to_lowercase();
    let never = covered.never();
    let shown: Vec<_> = never
        .iter()
        .filter(|(file, _)| file.to_lowercase().contains(&find))
        .collect();
    if shown.is_empty() {
        ui.label(RichText::new(t.tl_all).color(colors.text_muted));
        return;
    }
    let area = ScrollArea::vertical().id_salt("vyron-tests-never");
    let height = 44.0;
    let rows = area.auto_shrink([false, false]);
    rows.show_rows(ui, height, shown.len(), |ui, rows| {
        for (file, lines) in &shown[rows] {
            let row = Frame::new()
                .fill(colors.background)
                .corner_radius(6)
                .inner_margin(Margin::symmetric(8, 4))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let name = RichText::new(*file).monospace().size(12.5);
                    ui.add(egui::Label::new(name).truncate().sense(Sense::click()));
                    let text = fill(t.tl_never, &[&lines.len(), &ranges(lines, 12)]);
                    let text = RichText::new(text).size(11.0).color(colors.text_muted);
                    ui.add(egui::Label::new(text).truncate());
                });
            let id = ui.scope_id().with(("vyron-never", *file));
            let row = ui.interact(row.response.rect, id, Sense::click());
            let row = row.on_hover_cursor(egui::CursorIcon::PointingHand);
            if row.clicked() {
                asked.goto = lines.first().map(|line| (PathBuf::from(*file), *line));
            }
        }
    });
}
