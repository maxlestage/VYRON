//! What VYRON says of a mission that ended: what is proved, what is not, and
//! what nobody checked. The words of the agent are above, and are its own.

use crate::changes::FileChange;
use egui::{Color32, Frame, Label, Margin, RichText, Ui};
use vyron_agent::verdict::{Proof, Sensitive, Unchecked, Verdict};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_panel::icons;
use vyron_panel::look::Palette;
use vyron_security::secrets::Secret;

/// The most secrets, or sensitive files, shown one by one.
const SHOWN: usize = 6;

/// The most names in a sentence.
const NAMED: usize = 3;

/// Whether the work got to its end, and what the tests prove of it:
/// « Done · not proved: VYRON saw no test run ».
pub fn title(proof: Proof, done: bool, t: &Strings) -> String {
    let word = if done { t.vd_done } else { t.vd_unfinished };
    let proof = match proof {
        Proof::Passed => t.vd_passed,
        Proof::Failing => t.vd_failing,
        Proof::Broken => t.vd_broken,
        Proof::Older => t.vd_older,
        Proof::Missing => t.vd_missing,
        Proof::Nothing => t.vd_nothing,
    };
    format!("{word} · {proof}")
}

/// Its sign and its colour. Only what is done and proved is a success.
fn look(proof: Proof, done: bool, colors: &Palette) -> (&'static str, Color32) {
    match proof {
        Proof::Passed if done => (icons::CHECK, colors.success),
        Proof::Failing => (icons::ERROR, colors.error),
        Proof::Nothing => (icons::INFO, colors.text_muted),
        _ => (icons::WARNING, colors.warning),
    }
}

/// The first of these names, and how many more there are.
fn names(all: &[String]) -> String {
    let mut out = all[..all.len().min(NAMED)].join(", ");
    if all.len() > NAMED {
        out.push_str(&format!(" +{}", all.len() - NAMED));
    }
    out
}

fn unchecked(what: &Unchecked, t: &Strings) -> String {
    match what {
        Unchecked::NotWritten => t.vd_not_written.to_owned(),
        Unchecked::OnlyRead => t.vd_only_read.to_owned(),
        Unchecked::NotAgain(commands) => fill(t.vd_not_again, &[&names(commands)]),
        Unchecked::Skipped(n) => fill(t.vd_skipped, &[n]),
        Unchecked::TestsGone(tests) => fill(t.vd_tests_gone, &[&names(tests)]),
        Unchecked::TestsChanged(files) => fill(t.vd_tests_changed, &[&names(files)]),
        Unchecked::CommandsAfter(n) => fill(t.vd_commands_after, &[n]),
        Unchecked::ByCommands(n) => fill(t.vd_by_commands, &[n]),
        Unchecked::NotRead(files) => fill(t.vd_not_read, &[&names(files)]),
    }
}

/// Shows what is proved of the work, `done` when it got to its end by
/// itself. `files` are its changes, as the person left them: refused in
/// part, they are not what the tests tried, and nothing is said of what is
/// gone.
pub fn show(
    ui: &mut Ui,
    verdict: &Verdict,
    done: bool,
    files: &[FileChange],
    t: &Strings,
    colors: &Palette,
) {
    let gone = |path: &str| files.iter().any(|f| f.path() == path && f.is_gone());
    let nothing_left = !files.is_empty() && files.iter().all(FileChange::is_gone);
    if nothing_left || !verdict.is_worth_saying() {
        return;
    }
    let secrets = verdict
        .secrets
        .iter()
        .map(|secret| (path_of(secret), secret));
    let secrets: Vec<_> = secrets.filter(|(path, _)| !gone(path)).collect();
    let sensitive = verdict.sensitive.iter();
    let sensitive: Vec<_> = sensitive.filter(|(path, _)| !gone(path)).collect();
    let line = |ui: &mut Ui, text: String, color: Color32| {
        ui.add(Label::new(RichText::new(text).size(12.0).color(color)).wrap());
    };
    Frame::new()
        .fill(colors.surface_alt)
        .corner_radius(8.0)
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let (icon, color) = look(verdict.proof, done, colors);
            let title = format!("{icon}  {}", title(verdict.proof, done, t));
            ui.add(Label::new(RichText::new(title).strong().size(12.5).color(color)).wrap());
            let mut left: Vec<String> = Vec::new();
            if verdict.proof == Proof::Passed && files.iter().any(FileChange::is_left_out) {
                left.push(t.vd_in_part.to_owned());
            }
            if !secrets.is_empty() {
                let count = fill(t.vd_secrets, &[&secrets.len()]);
                line(ui, format!("{}  {count}", icons::WARNING), colors.error);
                for (path, secret) in secrets.iter().take(SHOWN) {
                    line(ui, of_secret(path, secret, t), colors.text);
                }
                more(ui, secrets.len(), colors);
            } else if verdict.secrets.is_empty() && verdict.looked > 0 {
                let none = fill(t.vd_no_secret, &[&verdict.looked]);
                line(ui, format!("{}  {none}", icons::CHECK), colors.text_muted);
            }
            if !sensitive.is_empty() {
                line(ui, t.vd_sensitive.to_owned(), colors.text);
                for (path, why) in sensitive.iter().take(SHOWN) {
                    let why = match why {
                        Sensitive::Private => t.vd_private,
                        Sensitive::Runs => t.vd_runs,
                    };
                    line(ui, format!("• {path} · {why}"), colors.warning);
                }
                more(ui, sensitive.len(), colors);
            }
            left.extend(verdict.unchecked.iter().map(|what| unchecked(what, t)));
            if !left.is_empty() {
                line(ui, t.vd_unchecked.to_owned(), colors.text);
                for text in left {
                    line(ui, format!("• {text}"), colors.text_muted);
                }
            }
        });
}

/// The file of a secret, as the changes name it.
fn path_of(secret: &Secret) -> String {
    secret.file.to_string_lossy().replace('\\', "/")
}

/// Where a secret is, and what it looks like: never its value.
fn of_secret(path: &str, secret: &Secret, t: &Strings) -> String {
    let place = format!("• {path}:{} · {}", secret.line + 1, secret.preview);
    if secret.sure {
        return place;
    }
    format!("{place} · {}", t.gc_maybe)
}

fn more(ui: &mut Ui, all: usize, colors: &Palette) {
    if all > SHOWN {
        let more = RichText::new(format!("+{}", all - SHOWN)).size(12.0);
        ui.label(more.color(colors.text_muted));
    }
}

#[cfg(test)]
mod tests;
