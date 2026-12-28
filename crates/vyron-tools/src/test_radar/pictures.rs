//! What was on the screen when the test chosen failed.

use super::Asked;
use egui::{RichText, Sense, TextureHandle, Ui};
use std::path::PathBuf;
use vyron_core::Strings;
use vyron_filesystem::projects::Known;
use vyron_markdown::picture;
use vyron_panel::host::Host;
use vyron_panel::look::Palette;
use vyron_panel::task::{Ended, Task};
use vyron_understand::test_radar::{Run, Shots, Stats};

/// Where the pictures of the projects are kept.
const FOLDER: &str = "test-shots";
/// The largest side drawn, in pixels.
const LARGEST: usize = 1600;

/// The pictures of the test chosen.
#[derive(Default)]
pub(super) struct Pictures {
    /// Their names.
    of: Vec<String>,
    /// Their files, once the project is known.
    files: Vec<PathBuf>,
    reading: Option<Task<Vec<Option<egui::ColorImage>>, ()>>,
    shown: Vec<Option<Shown>>,
}

/// A picture read, then given to the graphics card once it is drawn.
enum Shown {
    Read(egui::ColorImage),
    Drawn(TextureHandle),
}

impl Shown {
    fn texture(&mut self, ctx: &egui::Context) -> TextureHandle {
        match self {
            Shown::Drawn(texture) => texture.clone(),
            Shown::Read(picture) => {
                let options = egui::TextureOptions::LINEAR;
                let picture = std::mem::take(picture);
                let texture = ctx.load_texture("vyron-test-shot", picture, options);
                *self = Shown::Drawn(texture.clone());
                texture
            }
        }
    }
}

impl Pictures {
    /// Reads those of the test chosen, when it is another one.
    pub fn follow(&mut self, host: &mut dyn Host, chosen: Option<&Stats>, project: &Known) {
        let names = chosen.map_or(&[][..], |chosen| &chosen.shots);
        if names != self.of
            && let Some(known) = project.now()
        {
            let shots = known.and_then(|project| shots_of(host, &project));
            let files: Vec<PathBuf> = shots
                .iter()
                .flat_map(|shots| names.iter().filter_map(|name| shots.file(name)))
                .collect();
            let (wanted, t) = (files.clone(), host.strings());
            *self = Pictures {
                of: names.to_vec(),
                reading: (!files.is_empty()).then(|| {
                    Task::spawn("vyron-test-shots", &host.repaint(), move |_| {
                        let read = |file: &PathBuf| picture::decode(file, LARGEST, t).ok();
                        let read = wanted.iter().map(read);
                        read.map(|p| p.map(|p| p.texture_image())).collect()
                    })
                }),
                files,
                shown: Vec::new(),
            };
        }
        if let Some(reading) = &mut self.reading
            && let Some(ended) = reading.poll()
        {
            self.reading = None;
            if let Ended::Done(read) = ended {
                self.shown = read.into_iter().map(|p| p.map(Shown::Read)).collect();
            }
        }
    }

    #[cfg(test)]
    pub fn are_shown(&self) -> bool {
        self.shown.iter().any(Option::is_some)
    }

    /// Draws them, no wider than there is room: a click opens one.
    pub(super) fn show(&mut self, ui: &mut Ui, t: &Strings, colors: &Palette, asked: &mut Asked) {
        let high = 260.0 / self.shown.len().max(1) as f32;
        let shown = self.files.iter().zip(&mut self.shown);
        for (file, picture) in shown.filter_map(|(file, p)| Some((file, p.as_mut()?))) {
            let texture = picture.texture(ui.ctx());
            let title = RichText::new(t.tr_shot).size(11.5);
            ui.label(title.color(colors.text_muted));
            let size = texture.resolution_vec2();
            let width = ui.available_width().min(size.x);
            let scale = (width / size.x).min(high / size.y);
            let picture = egui::Image::new((texture.id(), size * scale));
            let picture = ui.add(picture.sense(Sense::click()));
            picture.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, t.tr_shot));
            let picture = picture.on_hover_text(t.tr_shot_open);
            if picture
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                asked.picture = Some(file.clone());
            }
            ui.add_space(6.0);
        }
    }
}

fn shots_of(host: &mut dyn Host, project: &vyron_filesystem::projects::Project) -> Option<Shots> {
    let dir = host.kept_file(FOLDER)?;
    Some(Shots::of(&dir, project))
}

/// Keeps those of a run, on the thread of the tests; says why one could not.
pub(super) fn keep(dir: Option<PathBuf>, project: &Known, run: &mut Run) -> Option<String> {
    if run.results.iter().all(|result| result.shots.is_empty()) {
        return None;
    }
    let Some((dir, project)) = dir.zip(project.wait()) else {
        run.results.iter_mut().for_each(|r| r.shots.clear());
        return None;
    };
    let kept = Shots::of(&dir, &project).keep(run);
    kept.err().map(|e| e.to_string())
}

/// Where they are kept, for [`keep`].
pub(super) fn folder(host: &mut dyn Host) -> Option<PathBuf> {
    host.kept_file(FOLDER)
}

/// Forgets those of a project.
pub(super) fn forget(
    host: &mut dyn Host,
    project: &vyron_filesystem::projects::Project,
) -> std::io::Result<()> {
    shots_of(host, project).map_or(Ok(()), |shots| shots.clear())
}
