//! What VYRON says of a mission that ended: what is proved, what is not, and
//! what nobody checked. The words of the agent are above, and are its own.

use crate::changes::FileChange;
use egui::{Color32, Frame, Label, Margin, RichText, Ui};
use vyron_agent::verdict::{Given, Proof, Sensitive, Unchecked, Verdict};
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
pub fn title(verdict: &Verdict, done: bool, t: &Strings) -> String {
    let word = if done { t.vd_done } else { t.vd_unfinished };
    let proof = match (verdict.proof, &verdict.given) {
        (_, Some(Given::Review(review))) if review.files == 0 => t.vd_review_none,
        (_, Some(given @ Given::Review(_))) if given.holds() => t.vd_review_whole,
        (_, Some(Given::Review(_))) => t.vd_review_part,
        (Proof::Passed, _) if verdict.holds() == Some(false) => t.vd_no_new_test,
        (Proof::Passed, _) => t.vd_passed,
        (Proof::Failing, _) => t.vd_failing,
        (Proof::Broken, _) => t.vd_broken,
        (Proof::Older, _) => t.vd_older,
        (Proof::Missing, _) => t.vd_missing,
        (Proof::Nothing, _) => t.vd_nothing,
    };
    format!("{word} · {proof}")
}

/// Its sign and its colour. Only what is done and proved is a success.
fn look(verdict: &Verdict, done: bool, colors: &Palette) -> (&'static str, Color32) {
    let proved = verdict.holds() == Some(true);
    match (verdict.proof, &verdict.given) {
        // Reading proves nothing of the code: whole, it is no success of it.
        (_, Some(given @ Given::Review(_))) if done && given.holds() => (icons::INFO, colors.text),
        (_, Some(Given::Review(_))) => (icons::WARNING, colors.warning),
        (Proof::Passed, _) if done && proved => (icons::CHECK, colors.success),
        (Proof::Failing, _) => (icons::ERROR, colors.error),
        (Proof::Nothing, _) => (icons::INFO, colors.text_muted),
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

/// What came of an agent that has one work, a sentence each.
fn of_its_work(given: &Given, t: &Strings) -> Vec<String> {
    let mut out = Vec::new();
    let mut tests = |text: &str, tests: &[String]| {
        if !tests.is_empty() {
            out.push(fill(text, &[&tests.len(), &names(tests)]));
        }
    };
    match given {
        Given::Tests(new) => {
            tests(t.vd_new_passed, &new.passed);
            tests(t.vd_new_failed, &new.failed);
            if !new.unknown.is_empty() {
                out.push(fill(t.vd_new_unknown, &[&names(&new.unknown)]));
            }
        }
        Given::Review(review) => {
            if review.files > 0 {
                let read = review.files.saturating_sub(review.unread.len());
                out.push(fill(t.vd_review_read, &[&read, &review.files]));
            }
            if !review.unread.is_empty() {
                out.push(fill(t.vd_review_unread, &[&names(&review.unread)]));
            }
            match (review.places, review.absent.len()) {
                (0, _) => {}
                (all, 0) => out.push(fill(t.vd_places, &[&all])),
                (all, absent) => out.push(fill(t.vd_places_absent, &[&all, &absent])),
            }
        }
    }
    out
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
            let (icon, color) = look(verdict, done, colors);
            let title = format!("{icon}  {}", title(verdict, done, t));
            ui.add(Label::new(RichText::new(title).strong().size(12.5).color(color)).wrap());
            for text in verdict.given.iter().flat_map(|given| of_its_work(given, t)) {
                line(ui, text, colors.text);
            }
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
