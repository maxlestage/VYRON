//! What the person is told of the copies before a command of the agent runs:
//! the files Git cannot give back are copied, and what is not is named.

use egui::{Color32, RichText, Ui};
use vyron_agent::Copying;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_panel::kept::why_text;
use vyron_panel::look::Palette;

/// The most names in the sentence; the others are shown on hover.
const NAMED: usize = 3;
/// The most names shown on hover.
const ON_HOVER: usize = 40;

/// Names in a sentence: the first ones, how many more, and how many files
/// are not even named.
fn names(list: &[String], beyond: usize, t: &Strings) -> String {
    let mut shown: Vec<String> = list.iter().take(NAMED).cloned().collect();
    if list.len() > NAMED {
        shown.push(format!("+ {}", list.len() - NAMED));
    }
    if beyond > 0 {
        shown.push(fill(t.fk_beyond, &[&beyond]));
    }
    shown.join(", ")
}

/// What is asked when files could not be copied after a yes.
pub(crate) fn failed(copies: &Copying, t: &Strings) -> String {
    match copies {
        Copying::Failed { files, why } => {
            let names = names(files, 0, t);
            fill(t.fk_command_failed, &[&names, &why_text(why, t)])
        }
        _ => String::new(),
    }
}

/// Tells what has no copy, all the names on hover; nothing when everything
/// is copied.
pub(crate) fn not_copied(ui: &mut Ui, copies: &Copying, color: Color32, t: &Strings) {
    let (text, all) = match copies {
        Copying::First { not_kept, beyond } if !copies.is_whole() => (
            fill(t.fk_command_not, &[&names(not_kept, *beyond, t)]),
            not_kept.as_slice(),
        ),
        Copying::Unknown => (t.fk_command_unknown.to_owned(), &[][..]),
        _ => return,
    };
    let label = egui::Label::new(RichText::new(text).size(12.0).color(color)).wrap();
    let shown = ui.add(label);
    if all.len() > NAMED {
        let mut lines = all[..all.len().min(ON_HOVER)].join("\n");
        if all.len() > ON_HOVER {
            lines.push_str(&format!("\n+ {}", all.len() - ON_HOVER));
        }
        shown.on_hover_text(lines);
    }
}

/// Under a command that waits for a yes: what is copied first, and what is
/// not.
pub(crate) fn told(ui: &mut Ui, copies: &Copying, t: &Strings, colors: &Palette) {
    if matches!(copies, Copying::First { .. }) {
        let first = RichText::new(t.fk_command);
        let first = first.size(12.0).color(colors.text_muted);
        ui.add(egui::Label::new(first).wrap());
    }
    not_copied(ui, copies, colors.text, t);
}

#[cfg(test)]
mod tests {
    use super::*;
    use vyron_core::Locale;

    #[test]
    fn a_few_names_are_said_and_the_others_counted() {
        let t = Locale::En.strings();
        let list = |n: usize| -> Vec<String> { (0..n).map(|i| format!("d{i}/")).collect() };
        assert_eq!(names(&list(2), 0, t), "d0/, d1/");
        assert_eq!(names(&list(3), 0, t), "d0/, d1/, d2/");
        assert_eq!(
            names(&list(5), 12, t),
            "d0/, d1/, d2/, + 2, 12 more files, too many or too large"
        );
        assert_eq!(names(&[], 12, t), "12 more files, too many or too large");
    }
}
