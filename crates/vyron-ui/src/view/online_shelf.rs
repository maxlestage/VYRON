//! The window of the online projects kept on this computer: how large they
//! are, what they have that is only here, and what is done with them. What is
//! shown is what the tasks found: nothing is read while drawing.

use super::online::{explain, notice, working};
use super::online_accounts::{self, Rows};
use super::*;
use crate::domains::online::count_text;
use crate::domains::online::shelf::{Doing, Row, Shelf, Work};
use crate::domains::online::words::{
    Trouble, agreed_names, fault_text, list as path_list, progress_text,
};
use vyron_git::online::{Agreed, Fault, Kind, Known, Progress};
use vyron_panel::{chrome, modal};

/// The height of a project in the list.
const ROW: f32 = 54.0;

/// The least left under the list for the project chosen.
const DETAILS: f32 = 230.0;

/// What is asked in the window, of the project chosen.
enum Act {
    /// Another one is chosen.
    Choose(PathBuf),
    Open,
    OpenUpdate,
    Update,
    History,
    SignIn,
    Stop,
    /// To remove it: the person is asked first.
    Ask,
    /// The person said yes.
    Remove,
    /// Or no.
    Keep,
    /// There is none: the window that opens one.
    First,
}

/// What VYRON is doing in a project.
struct AtWork {
    what: Doing,
    progress: Option<Progress>,
    can_stop: bool,
    stopping: bool,
}

/// What is being done to this copy, if anything is.
fn at_work(wb: &Workbench, dir: &Path) -> Option<AtWork> {
    if let Some(acting) = wb.online.shelf.acting().filter(|a| a.dir == dir) {
        return Some(AtWork {
            what: acting.what,
            progress: acting.progress,
            can_stop: acting.can_stop(),
            stopping: acting.stopping(),
        });
    }
    let bringing = wb.online_open_at(dir)?.bringing.as_ref()?;
    Some(AtWork {
        what: Doing::History,
        progress: bringing.progress,
        can_stop: true,
        stopping: bringing.stopping(),
    })
}

/// What is being done, in a few words.
fn doing_text(what: Doing, t: &'static Strings) -> &'static str {
    match what {
        Doing::Checking => t.oh_remove_looking,
        Doing::Removing => t.oh_removing,
        Doing::Updating => t.oh_updating,
        Doing::History => t.oh_past_working,
    }
}

/// The list.
fn list_id() -> Id {
    Id::unique("vyron-online-shelf-list")
}

/// The window.
pub(super) fn window(
    wb: &mut Workbench,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) {
    // The window that opens a project goes before it: a token is given there.
    if !wb.online.shelf.open || wb.online.opening.open {
        return;
    }
    // Escape answers the question first.
    if wb.online.shelf.asked.is_some()
        && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
    {
        wb.online_remove_cancel();
    }
    let mut scroll = wb.online.shelf.scroll;
    let focus = wb.online.shelf.focus;
    let mut given = false;
    let mut act = None;
    let title = t.command(CommandId::ShowOnlineProjects);
    let total = total_text(&wb.online.shelf, t);
    let shown = &*wb;
    let header = modal::show(
        ctx,
        "vyron-online-shelf",
        t,
        colors,
        (icons::GLOBE, title.trim_end_matches('…'), &total),
        (720.0, 576.0),
        Some(t.ac_refresh),
        |ui| {
            // Nothing takes the keyboard while the window is only measured.
            given = focus && !ui.is_sizing_pass();
            body(shown, ui, (&mut scroll, given), &mut act, t, colors);
        },
    );
    wb.online.shelf.scroll = scroll;
    wb.online.shelf.focus &= !given;
    if header.close {
        wb.online_shelf_close();
        return;
    }
    if header.refresh {
        wb.online_shelf_refresh();
    }
    let Some(act) = act else {
        return;
    };
    if let Act::First = act {
        wb.queue.push(CommandId::OpenOnlineProject);
        return;
    }
    let Some(dir) = wb.online.shelf.chosen.clone() else {
        return;
    };
    match act {
        Act::Choose(dir) => {
            wb.online_remove_cancel();
            wb.online.shelf.chosen = Some(dir);
        }
        Act::Open => wb.online_shelf_open(&dir),
        Act::OpenUpdate => wb.online_shelf_open_update(&dir),
        Act::Update => wb.online_update(&dir),
        Act::History => wb.online_bring_history(&dir, None),
        Act::SignIn => wb.online_shelf_sign_in(&dir),
        Act::Stop => wb.online_shelf_stop(&dir),
        Act::Ask => wb.online_remove_ask(&dir),
        Act::Remove => wb.online_remove(),
        Act::Keep => wb.online_remove_cancel(),
        Act::First => {}
    }
}

/// How many projects there are, and what they take together.
fn total_text(shelf: &Shelf, t: &'static Strings) -> String {
    let count = shelf.rows.len();
    let (measured, bytes) = shelf.total();
    match count {
        0 => String::new(),
        // A part of it would pass for the whole.
        _ if measured < count => t.oh_measuring.to_owned(),
        1 => fill(t.oh_total_one, &[&human_size(bytes)]),
        _ => fill(t.oh_total, &[&count, &human_size(bytes)]),
    }
}

/// The list, then the project chosen.
fn body(
    wb: &Workbench,
    ui: &mut Ui,
    (scroll, first): (&mut f32, bool),
    act: &mut Option<Act>,
    t: &'static Strings,
    colors: &Palette,
) {
    let shelf = &wb.online.shelf;
    match &shelf.said {
        // The status bar can be behind the window.
        Some(said) => {
            let text = RichText::new(said).color(colors.info);
            ui.add(egui::Label::new(text).wrap());
        }
        None => explain(ui, t.oh_help, colors),
    }
    ui.add_space(8.0);
    if shelf.rows.is_empty() {
        ui.label(t.oh_none);
        ui.add_space(8.0);
        let open = t.command(CommandId::OpenOnlineProject).to_owned();
        if chrome::primary(ui, true, open, colors) {
            *act = Some(Act::First);
        }
        return;
    }
    let chosen = shelf.chosen.as_ref();
    let at = chosen.and_then(|dir| shelf.rows.iter().position(|r| r.dir == *dir));
    let asked = shelf.asked.as_ref().filter(|(dir, _)| Some(dir) == chosen);
    if first && asked.is_none() {
        ui.memory_mut(|m| m.request_focus(list_id()));
    }
    let mut bring = first.then_some(at).flatten();
    // Whole rows, with the space between them.
    let shown = ((ui.available_height() - DETAILS + 2.0) / (ROW + 2.0)).floor();
    let height = shown.max(1.0) * (ROW + 2.0) - 2.0;
    // The keys of the list, unless they are for a button or the question.
    let focused = ui.memory(|m| m.focused());
    if asked.is_none() && focused.is_none_or(|f| f == list_id()) {
        let page = (height / ROW).max(1.0) as usize;
        if let Some(to) = online_accounts::moved(ui, at, shelf.rows.len(), page) {
            bring = Some(to);
            *act = shelf.rows.get(to).map(|r| Act::Choose(r.dir.clone()));
        }
        // One that cannot be read is left alone.
        let usable = at.is_some_and(|i| shelf.rows[i].known.is_ok());
        // Delete asks, and never removes.
        if usable && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Delete)) {
            *act = Some(Act::Ask);
        }
        if usable && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
            *act = Some(Act::Open);
        }
    }
    let rows = Rows {
        id: list_id(),
        label: t.command(CommandId::ShowOnlineProjects),
        count: shelf.rows.len(),
        row: ROW,
        height,
        shown: bring,
    };
    ui.scope(|ui| {
        rows.show(ui, scroll, |ui, i| {
            let Some(row) = shelf.rows.get(i) else {
                return;
            };
            let clicked = project(wb, ui, row, at == Some(i), t, colors);
            if clicked && at != Some(i) {
                *act = Some(Act::Choose(row.dir.clone()));
            }
        });
    });
    ui.add_space(8.0);
    ui.separator();
    ui.add_space(4.0);
    let Some(row) = at.and_then(|i| shelf.rows.get(i)) else {
        return;
    };
    match asked {
        Some((_, agreed)) => question(ui, row, (agreed, first), act, t, colors),
        None => details(wb, ui, row, act, t, colors),
    }
}

/// The name of a project: that of its folder when it cannot be read.
fn name(row: &Row) -> String {
    match &row.known {
        Ok(known) => known.address.full_name(),
        Err(_) => {
            let name = row.dir.file_name().unwrap_or(row.dir.as_os_str());
            name.to_string_lossy().into_owned()
        }
    }
}

/// Why a copy cannot be used.
fn broken(fault: &Fault, dir: &Path, t: &'static Strings) -> String {
    match fault {
        Fault::Newer | Fault::LeftAside(_) | Fault::HalfTrashed(..) => {
            fault_text(fault, Kind::Other, t)
        }
        // Being taken away by another window.
        Fault::InUse => t.oh_state_other.to_owned(),
        _ => fill(t.oh_broken, &[&vyron_core::paths::readable(dir)]),
    }
}

/// What is only here and that VYRON never publishes: the person may not know
/// it, and « everything is published » would hide it.
fn apart(work: &Work) -> Agreed {
    Agreed {
        ignored: work.unpublished.ignored.clone(),
        apart: work.unpublished.apart.clone(),
    }
}

/// That a project has text that is not on the disk.
fn unsaved_text(trouble: &Trouble, t: &'static Strings) -> String {
    match trouble {
        Trouble::OtherWindow => t.oh_state_other.to_owned(),
        Trouble::KeptUnread => trouble.text(t),
        _ => t.oh_state_unsaved.to_owned(),
    }
}

/// What there is to say of a project under its name, and the colour of it.
fn state(wb: &Workbench, row: &Row, t: &'static Strings, colors: &Palette) -> (String, Color32) {
    if let Err(fault) = &row.known {
        return (broken(fault, &row.dir, t), colors.warning);
    }
    if let Some(at_work) = at_work(wb, &row.dir) {
        return (doing_text(at_work.what, t).to_owned(), colors.info);
    }
    let chosen = wb.online.shelf.chosen.as_ref() == Some(&row.dir);
    if let Some(trouble) = row.trouble.as_ref().filter(|_| !chosen) {
        // What was asked was not done. That of the one chosen is said in full
        // under the list.
        return (trouble.text_at(row.kind(), t), colors.warning);
    }
    let mut said = Vec::new();
    let mut color = colors.text_muted;
    if wb.online_open_at(&row.dir).is_some() {
        said.push(t.oh_state_here.to_owned());
    }
    if row.is_light() {
        said.push(t.oa_state.to_owned());
    }
    let unsaved = wb.online.shelf.unsaved(row);
    if let Some(trouble) = unsaved {
        said.push(unsaved_text(trouble, t));
        color = colors.warning;
    }
    match &row.work {
        Some(Ok(work)) => {
            if !work.unpublished.is_empty() {
                said.push(t.oh_state_work.to_owned());
                color = colors.warning;
            } else if !apart(work).is_empty() {
                said.push(t.oh_state_apart.to_owned());
            } else if unsaved.is_none() {
                said.push(t.ol_clean.trim_end_matches('.').to_owned());
            }
            if work.history {
                said.push(t.oh_state_past.to_owned());
            }
        }
        Some(Err(Trouble::OtherWindow)) => {
            said.push(t.oh_state_other.to_owned());
            color = colors.info;
        }
        Some(Err(trouble)) => {
            said.push(trouble.text_at(row.kind(), t));
            color = colors.warning;
        }
        None => said.push(t.ol_looking.to_owned()),
    }
    (said.join(" · "), color)
}

/// A line of text cut at this width.
fn cut(
    ui: &Ui,
    text: &str,
    font: FontId,
    color: Color32,
    width: f32,
) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(20.0));
    ui.painter().layout_job(job)
}

/// A project in the list. Says whether it was clicked.
fn project(
    wb: &Workbench,
    ui: &mut Ui,
    row: &Row,
    selected: bool,
    t: &'static Strings,
    colors: &Palette,
) -> bool {
    let project = name(row);
    let (state, tint) = state(wb, row, t, colors);
    let size = row.size.map(|s| human_size(s.total()));
    let size = size.unwrap_or_else(|| t.oh_measuring.to_owned());
    let known = row.known.as_ref().ok();
    let branch = known.map_or("", |k| k.branch.as_str());
    let server = known.map_or("", |k| k.address.host());
    // All that is seen, for who does not see it.
    let parts = [project.as_str(), branch, server, &size, &state];
    let said: Vec<&str> = parts.into_iter().filter(|p| !p.is_empty()).collect();
    let said = said.join(", ");
    let (rect, r) = online_accounts::row(
        ui,
        ROW,
        (Role::RadioButton, &said),
        (selected, true),
        colors,
    );
    if !ui.is_rect_visible(rect) {
        return false;
    }
    let painter = ui.painter_at(rect);
    let (left, right) = (rect.left() + 12.0, rect.right() - 12.0);
    let place = |y: f32, height: f32| rect.top() + y - height / 2.0;
    let size = painter.layout_no_wrap(size, FontId::proportional(12.5), colors.text_muted);
    let room = right - size.size().x - 12.0 - left;
    painter.galley(
        pos2(right - size.size().x, place(18.0, size.size().y)),
        size,
        colors.text_muted,
    );
    let muted = |text: &str, width| {
        let font = FontId::proportional(12.5);
        cut(ui, text, font, colors.text_muted, width)
    };
    let title = cut(ui, &project, strong(14.0), colors.text, room);
    let next = left + title.size().x + 12.0;
    painter.galley(pos2(left, place(18.0, title.size().y)), title, colors.text);
    if !branch.is_empty() && next + 40.0 < left + room {
        let branch = muted(&format!("{}  {branch}", icons::BRANCH), left + room - next);
        let at = pos2(next, place(18.0, branch.size().y));
        painter.galley(at, branch, colors.text_muted);
    }
    // What it holds matters more than where it comes from.
    let line = cut(ui, &state, FontId::proportional(12.5), tint, right - left);
    let rest = right - left - line.size().x - 16.0;
    painter.galley(pos2(left, place(38.0, line.size().y)), line, tint);
    if !server.is_empty() && rest > 60.0 {
        let server = muted(server, rest);
        let at = pos2(right - server.size().x, place(38.0, server.size().y));
        painter.galley(at, server, colors.text_muted);
    }
    r.clicked()
}

/// What is under the list, and its buttons, that are always seen.
fn with_buttons(ui: &mut Ui, add: impl FnOnce(&mut Ui), buttons: impl FnOnce(&mut Ui)) {
    let height = (ui.available_height() - 40.0).max(40.0);
    ScrollArea::vertical()
        .id_salt("vyron-online-shelf-details")
        .auto_shrink([false, false])
        .max_height(height)
        .show(ui, |ui| {
            // Room for the scroll bar.
            ui.set_max_width(ui.available_width() - 8.0);
            add(ui);
        });
    ui.add_space(8.0);
    ui.horizontal(buttons);
}

/// The project chosen: what it holds, what went wrong, what can be done.
fn details(
    wb: &Workbench,
    ui: &mut Ui,
    row: &Row,
    act: &mut Option<Act>,
    t: &'static Strings,
    colors: &Palette,
) {
    let known = match &row.known {
        Ok(known) => known,
        Err(fault) => {
            // Just said of it, it tells more.
            let text = match &row.trouble {
                Some(trouble) if *trouble != Trouble::Fault(Fault::Gone) => trouble.text(t),
                _ => broken(fault, &row.dir, t),
            };
            notice(ui, icons::WARNING, colors.warning, &text, colors, |ui| {
                // The other sentences have it.
                if matches!(fault, Fault::Newer | Fault::LeftAside(_)) {
                    explain(ui, &vyron_core::paths::readable(&row.dir), colors);
                }
            });
            return;
        }
    };
    let at_work = at_work(wb, &row.dir);
    let work = row.work.as_ref().and_then(|work| work.as_ref().ok());
    let past = work.map(|work| work.history);
    let buttons = &mut *act;
    let mut asked = None;
    with_buttons(
        ui,
        |ui| {
            if let Some(at_work) = &at_work {
                doing(ui, at_work, known, &mut asked, t, colors);
                ui.add_space(8.0);
            }
            if let Some(trouble) = &row.trouble {
                went_wrong(ui, trouble, row.kind(), &mut asked, t, colors);
                ui.add_space(8.0);
            }
            if wb.online_waits(&row.dir) && past == Some(false) && at_work.is_none() {
                notice(ui, icons::HISTORY, colors.info, t.oh_needs, colors, |_| {});
                ui.add_space(8.0);
            }
            holds(ui, row, wb.online.shelf.unsaved(row), t, colors);
            if row.is_light() {
                explain(ui, t.oa_state_help, colors);
            }
            if let Some(size) = row.size {
                let sizes = [human_size(size.files), human_size(size.git)];
                explain(ui, &fill(t.oh_size, &[&sizes[0], &sizes[1]]), colors);
            }
            if past == Some(false) {
                ui.add_space(8.0);
                ui.label(RichText::new(t.oh_past).size(12.5).strong());
                explain(ui, t.oh_past_help, colors);
            }
        },
        |ui| {
            // One thing at a time; a project at work is not opened either.
            let idle = wb.online.shelf.acting().is_none() && at_work.is_none();
            let button = |ui: &mut Ui, text: &str| {
                let button = ui.add_enabled(idle, Button::new(text));
                button.clicked()
            };
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if button(ui, t.oh_remove) {
                    *buttons = Some(Act::Ask);
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    let open = at_work.is_none();
                    if chrome::primary(ui, open, t.oh_open.to_owned(), colors) {
                        *buttons = Some(Act::Open);
                    }
                    if button(ui, t.oh_update) {
                        *buttons = Some(Act::Update);
                    }
                    if past == Some(false) && button(ui, t.oh_past) {
                        *buttons = Some(Act::History);
                    }
                });
            });
        },
    );
    *act = asked.or(act.take());
}

/// What VYRON is doing in it, and how to stop that.
fn doing(
    ui: &mut Ui,
    at_work: &AtWork,
    known: &Known,
    act: &mut Option<Act>,
    t: &'static Strings,
    colors: &Palette,
) {
    let text = doing_text(at_work.what, t);
    if at_work.can_stop {
        if working(ui, text, at_work.stopping, t, colors) {
            *act = Some(Act::Stop);
        }
        if let Some(progress) = at_work.progress.filter(|_| !at_work.stopping) {
            explain(
                ui,
                &progress_text(Some(progress), &known.address, t),
                colors,
            );
        }
        return;
    }
    ui.horizontal(|ui| {
        crate::spinner::spinner(ui);
        ui.label(text);
    });
}

/// Why the last thing asked was not done, and what helps.
fn went_wrong(
    ui: &mut Ui,
    trouble: &Trouble,
    kind: Kind,
    act: &mut Option<Act>,
    t: &'static Strings,
    colors: &Palette,
) {
    let sign_in = trouble.is_sign_in();
    let text = match trouble {
        // It says the same, and where.
        Trouble::Fault(Fault::SignIn) => t.oh_sign_in.to_owned(),
        trouble => trouble.text_at(kind, t),
    };
    let button = match trouble {
        _ if sign_in => Some((t.oh_sign_in_go, Act::SignIn)),
        Trouble::Decide => Some((t.oh_open_update, Act::OpenUpdate)),
        Trouble::ToSettle => Some((t.oh_open, Act::Open)),
        _ => None,
    };
    notice(ui, icons::WARNING, colors.warning, &text, colors, |ui| {
        if let Some((text, asks)) = button {
            ui.add_space(6.0);
            if ui.button(text).clicked() {
                *act = Some(asks);
            }
        }
    });
}

/// What a project holds that is only here.
fn holds(ui: &mut Ui, row: &Row, unsaved: Option<&Trouble>, t: &'static Strings, colors: &Palette) {
    if let Some(trouble) = unsaved {
        let text = RichText::new(unsaved_text(trouble, t)).color(colors.warning);
        ui.add(egui::Label::new(text).wrap());
    }
    let work = match &row.work {
        Some(Ok(work)) => work,
        Some(Err(Trouble::OtherWindow)) => {
            // What was asked can have said it already.
            if row.trouble != Some(Trouble::OtherWindow) {
                ui.label(t.oh_state_other);
            }
            return;
        }
        Some(Err(trouble)) => {
            // The same here.
            if row.trouble.as_ref() != Some(trouble) {
                let text = trouble.text_at(row.kind(), t);
                notice(ui, icons::WARNING, colors.warning, &text, colors, |_| {});
                ui.add_space(8.0);
            }
            return;
        }
        None => {
            ui.horizontal(|ui| {
                crate::spinner::spinner(ui);
                ui.label(t.ol_looking);
            });
            return;
        }
    };
    let found = &work.unpublished;
    let apart = agreed_names(&apart(work), t);
    let nothing_apart = apart.is_empty();
    if !nothing_apart {
        let names: Vec<PathBuf> = apart.into_iter().map(PathBuf::from).collect();
        explain(ui, &fill(t.oh_only_here, &[&path_list(&names)]), colors);
    }
    if found.is_empty() {
        if unsaved.is_none() && nothing_apart {
            ui.label(t.ol_clean);
        }
        return;
    }
    let mut said = Vec::new();
    if !found.files.is_empty() {
        said.push(count_text(found.files.len(), t));
    }
    if found.commits > 0 {
        said.push(fill(t.ol_commits, &[&found.commits]));
    }
    if said.is_empty() {
        said.push(t.oh_state_work.to_owned());
    }
    for text in said {
        ui.label(RichText::new(text).color(colors.warning));
    }
}

/// Whether the project is to go, with what goes with it: all of it, the
/// person agrees to what they can read.
fn question(
    ui: &mut Ui,
    row: &Row,
    (agreed, first): (&Agreed, bool),
    act: &mut Option<Act>,
    t: &'static Strings,
    colors: &Palette,
) {
    let names = agreed_names(agreed, t);
    let to_trash = !names.is_empty();
    with_buttons(
        ui,
        |ui| {
            if to_trash {
                ui.add(egui::Label::new(RichText::new(name(row)).strong()).truncate());
                ui.add(egui::Label::new(t.oh_also).wrap());
                ui.add_space(4.0);
                ui.indent("vyron-online-shelf-also", |ui| {
                    for name in &names {
                        let text = RichText::new(name).color(colors.warning);
                        ui.add(egui::Label::new(text).wrap());
                    }
                });
                ui.add_space(6.0);
                explain(ui, t.oh_trash_help, colors);
            } else {
                let text = RichText::new(fill(t.oh_remove_sure, &[&name(row)])).strong();
                ui.add(egui::Label::new(text).wrap());
                ui.add_space(6.0);
            }
            explain(ui, t.oh_other_programs, colors);
        },
        |ui| {
            let text = if to_trash {
                t.oh_trash_go
            } else {
                t.oh_remove_go
            };
            let text = RichText::new(text).color(colors.error);
            if ui.button(text).clicked() {
                *act = Some(Act::Remove);
            }
            let keep = ui.button(t.cancel);
            if first {
                // What changes nothing is what Enter answers.
                keep.request_focus();
            }
            if keep.clicked() {
                *act = Some(Act::Keep);
            }
        },
    );
}
