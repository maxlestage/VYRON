//! What must be read to the end: a file VYRON keeps was damaged, or cannot be
//! written. A message of the status bar is one line, for a few seconds; these
//! stay, whole, until the person closes them.

use super::*;

/// Something to read, in the band under the title bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    /// The sentences.
    pub text: String,
    /// The file they speak of, shown under them.
    pub path: Option<PathBuf>,
}

impl Notice {
    /// Sentences with no file.
    pub(crate) fn new(text: &str) -> Notice {
        Notice {
            text: text.to_owned(),
            path: None,
        }
    }

    /// Sentences that end with the place of a file: it goes on its own line.
    pub(crate) fn with(text: &str, path: PathBuf) -> Notice {
        Notice {
            text: fill(text, &[&""]).trim_end().to_owned(),
            path: Some(path),
        }
    }
}

impl Workbench {
    /// Shows something in the band. The same thing is not said twice there.
    pub(crate) fn notice(&mut self, notice: Notice) {
        match &notice.path {
            Some(path) => tracing::warn!("{} {}", notice.text, path.display()),
            None => tracing::warn!("{}", notice.text),
        }
        if !self.notices.contains(&notice) {
            self.notices.push(notice);
        }
    }
}

/// The band, with what to answer, then everything to read and one button to
/// close it. Nothing when there is nothing.
pub(super) fn notices(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    let asked = wb.project.identity.question();
    if wb.notices.is_empty() && asked.is_none() {
        return;
    }
    let mut answer = None;
    let tallest = ui.ctx().content_rect().height() / 3.0;
    let mut close = false;
    egui::Panel::top("vyron-notices")
        .resizable(false)
        .show_separator_line(false)
        .frame(
            Frame::new()
                .fill(mix(colors.surface, colors.warning, 0.12))
                .stroke(Stroke::new(1.0, mix(colors.border, colors.warning, 0.5)))
                .corner_radius(8.0)
                .inner_margin(Margin::same(10))
                .outer_margin(Margin::symmetric(6, 4)),
        )
        .show(ui, |ui| {
            ScrollArea::vertical()
                .id_salt("vyron-notices-list")
                .max_height(tallest)
                // Or it stays as high as the band was at first, and cuts the
                // answers.
                .min_scrolled_height(tallest)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    if let Some(asked) = asked {
                        answer = crate::identity::question(ui, asked, t, colors);
                    }
                    for notice in &wb.notices {
                        let text = RichText::new(&notice.text).color(colors.text);
                        ui.add(egui::Label::new(text).wrap());
                        if let Some(path) = &notice.path {
                            let path = vyron_core::paths::readable(path);
                            ui.horizontal_wrapped(|ui| {
                                let shown = RichText::new(&path).monospace();
                                ui.add(egui::Label::new(shown.color(colors.text_muted)).wrap());
                                if ui.button(t.ex_copy_path).clicked() {
                                    ui.ctx().copy_text(path);
                                }
                            });
                        }
                        ui.add_space(4.0);
                    }
                });
            if wb.notices.is_empty() {
                return;
            }
            let button = Button::new(RichText::new(t.sf_got_it).color(colors.accent_text));
            close = ui
                .add(button.fill(colors.accent).corner_radius(6.0))
                .clicked();
        });
    if close {
        wb.notices.clear();
    }
    if let Some(yes) = answer {
        wb.answer_which_project(yes);
    }
}
