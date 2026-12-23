//! The windows that say or ask one thing.

use super::*;

pub(super) fn about(
    wb: &mut Workbench,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) {
    if !wb.app.about {
        return;
    }
    let mut open = true;
    egui::Window::new(t.command(CommandId::About))
        .id(Id::unique("vyron-about"))
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .show(ctx, |ui| {
            ui.set_width(340.0);
            ui.vertical_centered(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(72.0, 72.0), Sense::hover());
                crate::logo::paint(ui.painter(), r, true);
                ui.add_space(6.0);
                ui.label(
                    RichText::new(vyron_core::NAME)
                        .font(strong(30.0))
                        .color(colors.text)
                        .extra_letter_spacing(4.0),
                );
                ui.label(
                    RichText::new(format!(
                        "{} · v{}",
                        vyron_core::TAGLINE,
                        vyron_core::VERSION
                    ))
                    .color(colors.text_muted),
                );
                ui.add_space(8.0);
                ui.label(t.about_text);
            });
        });
    wb.app.about = open;
}

pub(super) fn confirm(wb: &mut Workbench, ctx: &egui::Context, t: &'static Strings) {
    let Some(question) = wb.app.confirm else {
        return;
    };
    let text = match question {
        Confirm::Close(id) => {
            let title = wb
                .docs
                .iter()
                .find(|d| d.id == id)
                .map(|d| d.title())
                .unwrap_or_default();
            fill(t.unsaved_text, &[&title])
        }
        Confirm::Quit => {
            let dirty: Vec<String> = wb
                .docs
                .iter()
                .filter(|d| d.is_dirty())
                .map(|d| d.title())
                .collect();
            if dirty.len() == 1 {
                fill(t.unsaved_text, &[&dirty[0]])
            } else {
                fill(t.unsaved_many, &[&dirty.len()])
            }
        }
    };
    let mut answer = None;
    let modal = egui::Modal::new(Id::unique("vyron-confirm")).show(ctx, |ui| {
        ui.set_max_width(380.0);
        ui.heading(t.unsaved_title);
        ui.add_space(6.0);
        ui.label(text);
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if ui.button(RichText::new(t.save).strong()).clicked() {
                answer = Some(Answer::Save);
            }
            if ui.button(t.dont_save).clicked() {
                answer = Some(Answer::DontSave);
            }
            if ui.button(t.cancel).clicked() {
                answer = Some(Answer::Cancel);
            }
        });
    });
    if modal.should_close() && answer.is_none() {
        answer = Some(Answer::Cancel);
    }
    if let Some(answer) = answer {
        wb.answer(answer);
    }
}
