//! What VYRON says of a mission that ended: what is proved, what is not, and
//! what nobody checked. The words of the agent are above, and are its own.

use crate::changes::FileChange;
use egui::{Color32, Frame, Label, Margin, RichText, Ui};
use std::time::Duration;
use vyron_agent::cited::Absent;
use vyron_agent::speed::{Moved, Speed};
use vyron_agent::verdict::{Given, Proof, Release, Sensitive, Unchecked, Verdict};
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
        (_, Some(given)) if given.is_no_code() => of_an_answer(given, t),
        (Proof::Passed, Some(Given::Repair(_))) if verdict.holds() == Some(false) => t.vd_no_repair,
        (Proof::Passed, Some(Given::Speed(_))) if verdict.holds() == Some(false) => t.vd_not_faster,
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

/// What is said of an agent that only read: how far it went, and whether what
/// it says is there.
fn of_an_answer(given: &Given, t: &Strings) -> &'static str {
    let (nothing, none, whole, part) = match given {
        Given::Plan(plan) => (
            plan.places == 0,
            t.vd_plan_none,
            t.vd_plan_whole,
            t.vd_plan_part,
        ),
        Given::Alerts(alerts) => (
            alerts.asked == 0 && given.holds(),
            t.vd_alerts_none,
            t.vd_alerts_whole,
            t.vd_alerts_part,
        ),
        Given::Review(review) => (
            review.files == 0,
            t.vd_review_none,
            t.vd_review_whole,
            t.vd_review_part,
        ),
        Given::Documents(written) => (
            written.files == 0,
            t.vd_documents_none,
            t.vd_documents_whole,
            t.vd_documents_part,
        ),
        Given::Release(release) => (
            release.to.is_none(),
            t.vd_release_none,
            t.vd_release_whole,
            t.vd_release_part,
        ),
        Given::Tests(_) | Given::Repair(_) | Given::Speed(_) => return t.vd_nothing,
    };
    match given.holds() {
        _ if nothing => none,
        true => whole,
        false => part,
    }
}

/// Its sign and its colour. Only what is done and proved is a success.
fn look(verdict: &Verdict, done: bool, colors: &Palette) -> (&'static str, Color32) {
    let proved = verdict.holds() == Some(true);
    match (verdict.proof, &verdict.given) {
        // Reading proves nothing of the code: whole, it is no success of it.
        (_, Some(given)) if given.is_no_code() => match done && given.holds() {
            true => (icons::INFO, colors.text),
            false => (icons::WARNING, colors.warning),
        },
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
        Unchecked::TestsAdded(files) => fill(t.vd_tests_added, &[&names(files)]),
        Unchecked::CommandsAfter(n) => fill(t.vd_commands_after, &[n]),
        Unchecked::ByCommands(n) => fill(t.vd_by_commands, &[n]),
        Unchecked::NotRead(files) => fill(t.vd_not_read, &[&names(files)]),
        Unchecked::ToCorrect => t.vd_to_correct.to_owned(),
        Unchecked::Usual(files) => fill(t.vd_usual, &[&names(files)]),
    }
}

/// A time, for the person: seconds, or thousandths of one when it is short.
fn time(time: Duration) -> String {
    match time.as_millis() {
        ms @ 0..1_000 => format!("{ms} ms"),
        _ => format!("{:.2} s", time.as_secs_f64()),
    }
}

/// What a command took before and after, on its median.
fn of_speed(speed: &Speed, t: &Strings) -> String {
    let command = &speed.command;
    let (Some(before), Some(after), Some(moved)) = (speed.before, speed.after, speed.moved())
    else {
        return fill(t.vd_half_measured, &[command]);
    };
    let text = match moved {
        Moved::Faster => t.vd_faster,
        Moved::Slower => t.vd_slower,
        Moved::Alike => t.vd_alike,
    };
    fill(text, &[command, &time(before.median), &time(after.median)])
}

/// What is said of a version that was prepared, and that it is not published.
fn of_release(release: &Release, t: &Strings) -> Vec<Option<String>> {
    let Some(to) = &release.to else {
        return Vec::new();
    };
    vec![
        Some(match &release.from {
            Some(from) => fill(t.vd_release, &[to, from]),
            None => fill(t.vd_release_first, &[to]),
        }),
        release.back.then(|| t.vd_release_back.to_owned()),
        (!release.left.is_empty()).then(|| fill(t.vd_release_left, &[&names(&release.left)])),
        (!release.told).then(|| t.vd_release_told.to_owned()),
        Some(t.vd_release_yours.to_owned()),
    ]
}

/// What came of an agent that has one work, a sentence each.
pub(crate) fn of_its_work(given: &Given, t: &Strings) -> Vec<String> {
    let count = |text: &str, all: &[String]| {
        (!all.is_empty()).then(|| fill(text, &[&all.len(), &names(all)]))
    };
    let list = |text: &str, all: &[String]| (!all.is_empty()).then(|| fill(text, &[&names(all)]));
    // So many of them, but for those left out.
    let part = |text: &str, all: usize, left: &[String]| {
        (all > 0).then(|| fill(text, &[&all.saturating_sub(left.len()), &all]))
    };
    let places = |all: usize, absent: &[Absent]| match (all, absent.len()) {
        (0, _) => None,
        (_, 0) => Some(fill(t.vd_places, &[&all])),
        (_, absent) => Some(fill(t.vd_places_absent, &[&all, &absent])),
    };
    let said = match given {
        Given::Tests(new) => vec![
            count(t.vd_new_passed, &new.passed),
            count(t.vd_new_failed, &new.failed),
            list(t.vd_new_unknown, &new.unknown),
        ],
        Given::Repair(repair) => vec![
            count(t.vd_fixed, &repair.fixed),
            count(t.vd_still, &repair.failing),
        ],
        Given::Review(review) => vec![
            part(t.vd_review_read, review.files, &review.unread),
            list(t.vd_review_unread, &review.unread),
            places(review.places, &review.absent),
        ],
        Given::Plan(plan) => vec![
            part(t.vd_plan_placed, plan.files, &plan.unseen),
            list(t.vd_plan_unseen, &plan.unseen),
            count(t.vd_plan_new, &plan.new),
            // One to make is not lost.
            places(plan.places - plan.new.len().min(plan.places), &plan.absent),
        ],
        Given::Alerts(alerts) => vec![
            part(t.vd_alerts_told, alerts.asked, &alerts.unanswered),
            list(t.vd_alerts_left, &alerts.unanswered),
            (alerts.more > 0).then(|| fill(t.vd_alerts_more, &[&alerts.more])),
            places(alerts.places, &alerts.absent),
        ],
        Given::Speed(all) => all.iter().map(|speed| Some(of_speed(speed, t))).collect(),
        Given::Documents(written) => vec![
            (written.files > 0).then(|| fill(t.vd_documents, &[&written.files])),
            places(written.places, &written.absent),
            count(t.vd_links, &written.links),
        ],
        Given::Release(release) => of_release(release, t),
    };
    said.into_iter().flatten().collect()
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
