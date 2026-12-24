//! What the window shows while the changes of others are brought in: what is
//! new, what is here now, what is left to settle, and how to go back.

use super::online::{explain, notice};
use super::online_publish::{Ask, Project, connection, file_row, refused};
use super::*;
use crate::domains::online::publish::{Part, Publishing};
use crate::domains::online::take::{choices, clash_text, is_to_settle};
use crate::domains::online::words::{Trouble, list, shown};
use std::time::{SystemTime, UNIX_EPOCH};
use vyron_git::online::{Arrived, Back, ClashKind, Halfway, How, Incoming, Side, Taken, Undo};
use vyron_panel::chrome;
use vyron_panels::git::change_color;

/// How many files are named before the others are only counted.
const NAMED: usize = 30;

/// What can be long scrolls; the buttons stay under it.
fn page(ui: &mut Ui, salt: &str, add: impl FnOnce(&mut Ui)) {
    // On two lines when they are long, in a small window.
    let footer = if ui.available_width() < 640.0 {
        74.0
    } else {
        44.0
    };
    let height = (ui.available_height() - footer).max(80.0);
    ScrollArea::vertical()
        .id_salt(salt)
        .auto_shrink([false, false])
        .max_height(height)
        .show(ui, |ui| {
            ui.set_max_width(ui.available_width() - 8.0);
            add(ui);
        });
    ui.add_space(8.0);
}

/// What is new online, before anything changes here.
pub(super) fn arrived(
    ui: &mut Ui,
    w: &Publishing,
    incoming: &Incoming,
    project: &Project,
    ask: &mut Option<Ask>,
    t: &'static Strings,
    colors: &Palette,
) {
    let (from, own) = (&incoming.branch, &project.branch);
    let question = match incoming.how {
        How::Follows => None,
        How::Rewritten => Some(fill(t.ol_rewritten, &[from])),
        How::Unknown => Some(fill(t.ol_unknown, &[from])),
        How::Apart => Some(fill(t.ol_apart, &[own, from, from])),
    };
    let sure = question.is_none();
    page(ui, "vyron-take-new", |ui| {
        // Bringing it in was asked, and not possible.
        troubles(ui, w, project, t, colors);
        if let Some(text) = &question {
            notice(ui, icons::WARNING, colors.warning, text, colors, |ui| {
                if incoming.how != How::Apart {
                    ui.add_space(4.0);
                    explain(ui, t.ol_rewritten_help, colors);
                }
            });
            ui.add_space(12.0);
        }
        // Rewritten, what was added cannot be told from what was redone.
        if sure {
            let title = RichText::new(fill(t.ol_news, &[from])).size(15.0).strong();
            ui.add(egui::Label::new(title).wrap());
            ui.add_space(4.0);
            commits(ui, &incoming.commits, incoming.more, t, colors);
        }
        if !incoming.files.is_empty() {
            ui.add_space(10.0);
            ui.label(RichText::new(t.ol_news_files).strong());
            for (path, change) in incoming.files.iter().take(NAMED) {
                ui.horizontal(|ui| {
                    let letter = RichText::new(change.letter())
                        .monospace()
                        .color(change_color(*change, colors));
                    ui.label(letter);
                    let name = shown(path);
                    ui.add(egui::Label::new(&name).truncate())
                        .on_hover_text(name);
                });
            }
            more(ui, incoming.files.len().saturating_sub(NAMED), colors);
        }
    });
    ui.horizontal_wrapped(|ui| {
        let text = if sure { t.ol_take } else { t.ol_take_new };
        if chrome::primary(ui, true, text.to_owned(), colors) {
            *ask = Some(Ask::Bring);
        }
        if ui.button(t.ol_not_now).clicked() {
            *ask = Some(Ask::Close);
        }
        explain(ui, t.ol_take_help, colors);
    });
}

/// How many are not named.
fn more(ui: &mut Ui, count: usize, colors: &Palette) {
    if count > 0 {
        explain(ui, &format!("+ {count}"), colors);
    }
}

/// The last commits of others: what, who and when.
fn commits(ui: &mut Ui, commits: &[Arrived], others: usize, t: &'static Strings, colors: &Palette) {
    for commit in commits {
        ui.add(egui::Label::new(RichText::new(&commit.subject).color(colors.text)).truncate())
            .on_hover_text(&commit.subject);
        explain(
            ui,
            &format!("{} · {}", commit.author, since(commit.time, t)),
            colors,
        );
        ui.add_space(4.0);
    }
    more(ui, others, colors);
}

/// How long ago it was.
fn since(time: i64, t: &'static Strings) -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let now = i64::try_from(now).unwrap_or(i64::MAX);
    vyron_panel::ago(t, now.saturating_sub(time).max(0))
}

/// Said in the middle, with its sign.
fn heading(ui: &mut Ui, text: &str, colors: &Palette) {
    ui.horizontal_top(|ui| {
        ui.label(RichText::new(icons::PASS).size(20.0).color(colors.success));
        ui.add(egui::Label::new(RichText::new(text).size(16.0).strong()).wrap());
    });
    ui.add_space(6.0);
}

/// Nothing is new.
pub(super) fn latest(ui: &mut Ui, ask: &mut Option<Ask>, t: &'static Strings, colors: &Palette) {
    ui.add_space((ui.available_height() * 0.3).min(160.0));
    ui.vertical_centered(|ui| {
        ui.label(RichText::new(icons::PASS).size(30.0).color(colors.success));
        ui.add_space(6.0);
        ui.add(egui::Label::new(t.ol_latest).wrap());
        ui.add_space(14.0);
        if ui.button(t.close).clicked() {
            *ask = Some(Ask::Close);
        }
    });
}

/// What others changed is here.
pub(super) fn taken(
    ui: &mut Ui,
    w: &mut Publishing,
    taken: &Taken,
    project: &Project,
    ask: &mut Option<Ask>,
    t: &'static Strings,
    colors: &Palette,
) {
    let settled = w.clashes.is_empty();
    page(ui, "vyron-take-done", |ui| {
        heading(ui, t.ol_took, colors);
        explain(ui, t.ol_took_none, colors);
        ui.add_space(6.0);
        if let Some(left) = &taken.left {
            ui.add(egui::Label::new(fill(t.ol_took_left, &[&taken.branch])).wrap());
            if taken.left_work {
                let text = fill(t.ol_took_left_work, &[left, &taken.branch]);
                ui.add(egui::Label::new(text).wrap());
            }
        }
        troubles(ui, w, project, t, colors);
        // What is to be done comes first.
        clash_list(ui, w, ask, t, colors);
        if !taken.joined.is_empty() {
            let text = fill(t.ol_took_joined, &[&list(&taken.joined)]);
            notice(ui, icons::EYE, colors.info, &text, colors, |_| {});
            ui.add_space(8.0);
        }
        if !taken.by_hand.is_empty() {
            explain(ui, t.ol_took_commits, colors);
        }
        if !taken.now_away.is_empty() {
            let text = fill(t.oa_now_away, &[&list(&taken.now_away)]);
            notice(ui, icons::CLOUD, colors.info, &text, colors, |ui| {
                ui.add_space(4.0);
                if ui.button(t.oa_choose).clicked() {
                    *ask = Some(Ask::Folders);
                }
            });
            ui.add_space(8.0);
        }
        if !taken.to_download.is_empty() {
            let text = fill(t.ob_new_version, &[&list(&taken.to_download)]);
            notice(ui, icons::CLOUD, colors.info, &text, colors, |_| {});
            ui.add_space(8.0);
        }
        if !taken.submodules.is_empty() {
            let text = fill(t.ol_took_submodules, &[&list(&taken.submodules)]);
            notice(ui, icons::WARNING, colors.warning, &text, colors, |_| {});
        }
        ui.add_space(6.0);
        if !taken.commits.is_empty() {
            let title = RichText::new(fill(t.ol_news, &[&taken.branch])).strong();
            ui.add(egui::Label::new(title).wrap());
            ui.add_space(2.0);
            commits(ui, &taken.commits, taken.more, t, colors);
            ui.add_space(6.0);
        }
        let count = fill(t.ol_took_files, &[&taken.files.len()]);
        ui.label(RichText::new(count).strong());
        names(ui, &taken.files, colors);
    });
    ui.horizontal_wrapped(|ui| {
        if settled && chrome::primary(ui, !w.is_busy(), t.ol_to_publish_now.to_owned(), colors) {
            *ask = Some(Ask::Again);
        }
        put_back(ui, w, ask, t, colors);
        if ui.button(t.close).clicked() {
            *ask = Some(Ask::Close);
        }
    });
}

/// Some files by their names.
fn names(ui: &mut Ui, files: &[PathBuf], colors: &Palette) {
    for path in files.iter().take(NAMED) {
        let text = RichText::new(shown(path)).size(12.5);
        ui.add(egui::Label::new(text).truncate())
            .on_hover_text(shown(path));
    }
    more(ui, files.len().saturating_sub(NAMED), colors);
}

/// The work was put back there.
pub(super) fn was_put_back(
    ui: &mut Ui,
    w: &mut Publishing,
    (undo, back): (Undo, &Back),
    project: &Project,
    ask: &mut Option<Ask>,
    t: &'static Strings,
    colors: &Palette,
) {
    page(ui, "vyron-take-back", |ui| {
        let text = match undo {
            Undo::Before => t.ol_put_back_done,
            Undo::Forth => t.ol_forth_done,
        };
        heading(ui, text, colors);
        troubles(ui, w, project, t, colors);
        if !back.left.is_empty() {
            let text = fill(t.ol_back_left, &[&list(&back.left)]);
            notice(ui, icons::WARNING, colors.warning, &text, colors, |_| {});
            ui.add_space(8.0);
        }
        clash_list(ui, w, ask, t, colors);
        if !back.files.is_empty() {
            let count = fill(t.ol_took_files, &[&back.files.len()]);
            ui.label(RichText::new(count).strong());
            names(ui, &back.files, colors);
        }
    });
    ui.horizontal_wrapped(|ui| {
        if ui.button(t.close).clicked() {
            *ask = Some(Ask::Close);
        }
        put_back(ui, w, ask, t, colors);
    });
}

/// It could not be brought in: why, and what to do.
pub(super) fn not_taken(
    wb: &mut Workbench,
    ui: &mut Ui,
    w: &mut Publishing,
    project: &Project,
    ask: &mut Option<Ask>,
    t: &'static Strings,
    colors: &Palette,
) {
    w.sign_in.follow(&project.address, &wb.online, &wb.state);
    // Not while the token chosen is missing.
    let ready = w
        .sign_in
        .way(&project.address, &wb.online, &wb.state)
        .is_some();
    let to_settle = w.trouble.as_ref().is_some_and(is_to_settle) && !w.clashes.is_empty();
    // The last file was settled here: what was refused for it can be done.
    let all_settled =
        w.trouble.is_none() && w.refused.is_none() && w.clashes.is_empty() && w.halfway.is_none();
    page(ui, "vyron-take-not", |ui| {
        if !to_settle {
            refused(ui, w, project, ask, t, colors);
        }
        if w.trouble.as_ref().is_some_and(Trouble::is_sign_in) {
            connection(wb, ui, w, project, t, colors);
        }
        clash_list(ui, w, ask, t, colors);
        if all_settled {
            heading(ui, t.ol_settle_all, colors);
        }
    });
    ui.horizontal_wrapped(|ui| {
        if all_settled {
            if chrome::primary(ui, !w.is_busy(), t.ol_take.to_owned(), colors) {
                *ask = Some(Ask::Take);
            }
            let publish = Button::new(t.ol_to_publish_now);
            if ui.add_enabled(!w.is_busy(), publish).clicked() {
                *ask = Some(Ask::Again);
            }
        }
        let again = match w.halfway {
            Some(Halfway::Unfinished) => Some(Ask::Finish),
            Some(Halfway::Moved) => None,
            // The notice has its own buttons.
            None if w.trouble.is_none() || to_settle => None,
            None => Some(Ask::Same),
        };
        if let Some(again) = again
            && chrome::primary(ui, ready, t.ol_try_again.to_owned(), colors)
        {
            *ask = Some(again);
        }
        put_back(ui, w, ask, t, colors);
        if ui.button(t.close).clicked() {
            *ask = Some(Ask::Close);
        }
    });
}

/// What went wrong since, under what was done. That files are to be settled
/// is said by their list, when they are in it.
fn troubles(ui: &mut Ui, w: &Publishing, project: &Project, t: &'static Strings, colors: &Palette) {
    let is_told = |trouble: &&Trouble| !is_to_settle(trouble) || w.clashes.is_empty();
    if let Some(trouble) = w.trouble.as_ref().filter(is_told) {
        let text = trouble.text_at(project.address.kind(), t);
        notice(ui, icons::WARNING, colors.warning, &text, colors, |_| {});
        ui.add_space(8.0);
    }
}

/// The files both sides changed, with what can be done of each.
pub(super) fn clash_list(
    ui: &mut Ui,
    w: &Publishing,
    ask: &mut Option<Ask>,
    t: &'static Strings,
    colors: &Palette,
) {
    if w.clashes.is_empty() {
        return;
    }
    let free = !w.is_busy();
    let title = fill(t.ol_settle, &[&w.clashes.len()]);
    notice(ui, icons::WARNING, colors.warning, &title, colors, |ui| {
        ui.add_space(2.0);
        explain(ui, t.ol_settle_help, colors);
        for clash in w.clashes.iter().take(NAMED) {
            let path = shown(&clash.path);
            ui.add_space(8.0);
            let name = RichText::new(&path).strong();
            ui.add(egui::Label::new(name).truncate())
                .on_hover_text(&path);
            explain(ui, clash_text(clash.kind, t), colors);
            ui.add_space(2.0);
            // The three can be longer than a narrow window.
            ui.horizontal_wrapped(|ui| {
                let button = |ui: &mut Ui, text: &str| {
                    let r = ui.add_enabled(free, Button::new(text));
                    let name = format!("{text} · {path}");
                    r.widget_info(|| WidgetInfo::labeled(Role::Button, free, &name));
                    r.clicked()
                };
                if clash.kind == ClashKind::Lines && button(ui, t.ol_open_file) {
                    *ask = Some(Ask::Open(clash.path.clone()));
                }
                let [mine, online] = choices(clash.kind, t);
                for (text, side) in [(mine, Side::Mine), (online, Side::Online)] {
                    if button(ui, text) {
                        *ask = Some(Ask::Choose(clash.path.clone(), side));
                    }
                }
            });
        }
        more(ui, w.clashes.len().saturating_sub(NAMED), colors);
    });
    ui.add_space(10.0);
}

/// Goes back, or forth again, in two clicks.
pub(super) fn put_back(
    ui: &mut Ui,
    w: &mut Publishing,
    ask: &mut Option<Ask>,
    t: &'static Strings,
    colors: &Palette,
) {
    // Cut short, it can only go back.
    let undo = match (w.undo, w.halfway) {
        (_, Some(_)) => Undo::Before,
        (Some(undo), None) => undo,
        (None, None) => return,
    };
    let text = match (undo, w.undo_asked) {
        (Undo::Before, false) => RichText::new(t.ol_put_back),
        (Undo::Before, true) => RichText::new(t.ol_put_back_sure).color(colors.warning),
        (Undo::Forth, false) => RichText::new(t.ol_forth),
        (Undo::Forth, true) => RichText::new(t.ol_forth_sure).color(colors.warning),
    };
    if ui.add_enabled(!w.is_busy(), Button::new(text)).clicked() {
        if w.undo_asked {
            *ask = Some(Ask::PutBack);
        }
        w.undo_asked = !w.undo_asked;
    }
}

/// The copies put aside whose work is nowhere else, folded.
pub(super) fn kept_aside(
    ui: &mut Ui,
    w: &mut Publishing,
    ask: &mut Option<Ask>,
    t: &'static Strings,
    colors: &Palette,
) {
    if w.aside.is_empty() {
        return;
    }
    let arrow = if w.aside_open {
        icons::CHEVRON_DOWN
    } else {
        icons::CHEVRON_RIGHT
    };
    let title = format!("{arrow}  {}", fill(t.ol_aside, &[&w.aside.len()]));
    if ui
        .add(Button::new(RichText::new(title).strong()).frame(false))
        .clicked()
    {
        w.aside_open = !w.aside_open;
    }
    if w.aside_open {
        explain(ui, t.ol_aside_help, colors);
        let free = !w.is_busy();
        let mut select = None;
        for kept in &w.aside {
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                let age = RichText::new(since(kept.time, t)).color(colors.text_muted);
                ui.label(age);
                let sure = w.forget_asked == Some(kept.number);
                let text = if sure {
                    RichText::new(t.ol_aside_forget_sure).color(colors.warning)
                } else {
                    RichText::new(t.ol_aside_forget)
                };
                if ui.add_enabled(free, Button::new(text).small()).clicked() {
                    if sure {
                        *ask = Some(Ask::Forget(kept.number));
                    }
                    w.forget_asked = (!sure).then_some(kept.number);
                }
            });
            for file in kept.files.iter().take(NAMED) {
                let key = (file.path.clone(), Part::Aside(kept.number));
                let selected = w.selected.as_ref() == Some(&key);
                if file_row(ui, file, None, selected, t, colors) {
                    select = Some(key);
                }
            }
            more(ui, kept.files.len().saturating_sub(NAMED), colors);
        }
        if select.is_some() {
            w.selected = select;
        }
    }
    ui.add_space(10.0);
}
