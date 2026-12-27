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
    let mut copy = false;
    let window = Id::unique("vyron-about");
    let escape = modal::escape(ctx, window);
    modal::veil(ctx, window);
    egui::Window::new(t.command(CommandId::About))
        .id(window)
        .order(Order::Foreground)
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
                ui.label(
                    RichText::new(commit_line(t, vyron_core::origin::get()))
                        .size(12.0)
                        .color(colors.text_muted),
                );
                ui.add_space(8.0);
                ui.label(t.about_text);
                ui.add_space(8.0);
                copy = ui
                    .button(format!("{}  {}", icons::COPY, t.about_copy))
                    .clicked();
            });
        });
    modal::ring_on_cross(ctx, window, colors);
    wb.app.about = open && !escape;
    if copy {
        ctx.copy_text(vyron_core::origin::identity());
        wb.say(Level::Info, t.about_copied.to_owned());
    }
}

/// The commit VYRON was built from, in the words of the person.
fn commit_line(t: &Strings, origin: Option<vyron_core::origin::Origin>) -> String {
    match origin {
        Some(o) if o.local => fill(t.about_commit_local, &[&o.short(), &o.date]),
        Some(o) => fill(t.about_commit, &[&o.short(), &o.date]),
        None => t.about_commit_unknown.to_owned(),
    }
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
        Confirm::LeaveAgent(_) => wb.external_loss_text(),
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
    let agent = matches!(question, Confirm::LeaveAgent(_));
    let mut answer = None;
    let modal = modal::ask(ctx, Id::unique("vyron-confirm"), |ui| {
        ui.set_max_width(380.0);
        modal::is_title(&ui.heading(if agent {
            t.xa_leave_title
        } else {
            t.unsaved_title
        }));
        ui.add_space(6.0);
        ui.label(text);
        ui.add_space(12.0);
        if agent {
            ui.horizontal_wrapped(|ui| {
                if ui.button(RichText::new(t.xa_leave_stay).strong()).clicked() {
                    answer = Some(Answer::Cancel);
                }
                if ui.button(t.xa_leave_go).clicked() {
                    answer = Some(Answer::DontSave);
                }
            });
            return;
        }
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

#[cfg(test)]
mod tests {
    use super::*;
    use vyron_core::Locale;
    use vyron_core::origin::Origin;

    #[test]
    fn the_commit_is_said_in_each_language_and_so_is_an_unknown_one() {
        let origin = |local| Origin {
            commit: "0123456789abcdef0123456789abcdef01234567",
            date: "2026-12-23",
            local,
        };
        let line = |locale: Locale, origin| commit_line(locale.strings(), origin);
        assert_eq!(
            line(Locale::Fr, Some(origin(false))),
            "Commit 0123456 du 2026-12-23"
        );
        for locale in Locale::ALL {
            let given = line(locale, Some(origin(false)));
            let local = line(locale, Some(origin(true)));
            let unknown = line(locale, None);
            assert!(given.contains("0123456") && given.contains("2026-12-23"));
            assert!(local.starts_with(&given) && local.len() > given.len());
            assert!(!unknown.contains("{}") && !unknown.contains("0123456"));
        }
    }
}
