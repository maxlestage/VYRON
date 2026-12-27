//! What went to a model with a question, for the person: each file, why, and
//! how much of it.

use egui::{RichText, Ui};
use vyron_agent::context::{Sent, Why};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_panel::look::Palette;

/// What went to the AI, folded under this title.
pub fn sent_under(
    ui: &mut Ui,
    id: &str,
    title: String,
    sent: &[Sent],
    t: &'static Strings,
    colors: &Palette,
) {
    if sent.is_empty() {
        return;
    }
    let small = |text: String| RichText::new(text).size(12.0);
    // A file of a tool or a private one is left out on purpose.
    let missing = |s: &&Sent| s.why == Why::Changed && !s.is_whole();
    if sent.iter().any(|s| missing(&s)) {
        ui.add(egui::Label::new(small(t.sent_short.to_owned()).color(colors.warning)).wrap());
    }
    let title = small(title).color(colors.text_muted);
    egui::CollapsingHeader::new(title)
        .id_salt(id)
        .show(ui, |ui| {
            let height = ui.text_style_height(&egui::TextStyle::Body);
            egui::ScrollArea::vertical()
                .id_salt((id, "list"))
                .max_height(160.0)
                .auto_shrink([false, true])
                .show_rows(ui, height, sent.len(), |ui, rows| {
                    for s in &sent[rows] {
                        let line = small(sent_row(s, t));
                        let line = line.color(if missing(&s) {
                            colors.warning
                        } else {
                            colors.text_muted
                        });
                        ui.add(egui::Label::new(line).truncate());
                    }
                });
        });
}

/// A file, why it went or not, and how much of it.
pub fn sent_row(s: &Sent, t: &Strings) -> String {
    let why = match s.why {
        Why::Changed => t.sent_changed,
        Why::Generated => t.sent_generated,
        Why::Private => t.sent_private,
        Why::Around => t.sent_around,
        Why::Used => t.sent_used,
        Why::Reported => t.sent_reported,
        Why::Joined => t.sent_joined,
        Why::Remembered => t.sent_remembered,
        Why::Rules => t.sent_rules,
    };
    let lines = fill(t.sent_lines, &[&s.lines, &s.of]);
    let how = match (s.why, s.lines) {
        (Why::Private | Why::Rules, _) => None,
        (_, 0) => Some(t.sent_name),
        // All of a single line: nothing to count.
        (_, 1) if s.of == 1 => None,
        _ => Some(lines.as_str()),
    };
    let said = [Some(why), how].into_iter().flatten().collect::<Vec<_>>();
    fill(t.sent_row, &[&s.path, &said.join(" · ")])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_says_the_file_why_and_how_much() {
        let t = vyron_core::Locale::Fr.strings();
        let row = |why, lines| {
            let path = "src/a.rs".to_owned();
            sent_row(
                &Sent {
                    path,
                    why,
                    lines,
                    of: 90,
                },
                t,
            )
        };
        assert_eq!(
            row(Why::Changed, 12),
            "src/a.rs : modifié · 12 lignes sur 90"
        );
        assert_eq!(
            row(Why::Generated, 0),
            "src/a.rs : écrit par un outil · son nom seulement"
        );
        assert_eq!(
            row(Why::Private, 0),
            "src/a.rs : privé, ses lignes restent sur cet ordinateur"
        );
    }
}
