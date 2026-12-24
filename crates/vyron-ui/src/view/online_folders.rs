//! The window that chooses the folders to download, and what the card of the
//! project says when only some of its files are on this computer.

use super::online::{explain, notice, working_until};
use super::online_accounts::{Rows, moved};
use super::*;
use crate::domains::online::Project;
use crate::domains::online::folders::{Choosing, Folder, Tick};
use crate::domains::online::words::Trouble;
use egui::accesskit;
use vyron_git::online::Fault;
use vyron_panel::{chrome, modal};

/// The height of a folder in the list.
const ROW: f32 = 28.0;

/// How far a folder is from the one it is in.
const STEP: f32 = 16.0;

/// How many of these steps are drawn: the names keep their place.
const DEEPEST: usize = 10;

/// What is asked by the window, or by the card.
pub(super) enum Act {
    /// The window that chooses.
    Choose,
    /// The folders ticked.
    Download,
    /// All of them.
    All,
    Stop,
    SignIn,
    /// The folders could not be read: once more.
    Again,
}

/// Does what was asked.
pub(super) fn run(wb: &mut Workbench, act: Act) {
    match act {
        Act::Choose => wb.online_folders(),
        Act::Download => wb.online_download_chosen(),
        Act::All => wb.online_download_all(),
        Act::Stop => wb.online_stop_download(),
        Act::Again => wb.online_folders_again(),
        Act::SignIn => {
            if let Some(p) = wb.online.project_mut() {
                let choosing = p.choosing_mut();
                choosing.open = false;
                choosing.signs_in = true;
            }
            wb.online_project_sign_in();
        }
    }
}

/// How many files are only online, and what to do about it.
pub(super) fn card(
    ui: &mut Ui,
    away: usize,
    coming: Option<(String, bool, &str)>,
    trouble: Option<&(String, bool)>,
    ends_undo: bool,
    t: &'static Strings,
    colors: &Palette,
) -> Option<Act> {
    let mut act = None;
    let text = match away {
        1 => t.oa_card_one.to_owned(),
        n => fill(t.oa_card, &[&n]),
    };
    let text = RichText::new(format!("{}  {text}", icons::CLOUD)).color(colors.text);
    ui.add(egui::Label::new(text).wrap());
    if let Some((text, stopping, button)) = coming {
        ui.add_space(4.0);
        if working_until(ui, &text, stopping, button, t, colors) {
            act = Some(Act::Stop);
        }
        return act;
    }
    if let Some((text, signs_in)) = trouble {
        ui.add_space(4.0);
        if not_downloaded(ui, text, *signs_in, t, colors) {
            act = Some(Act::SignIn);
        }
    }
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        if ui.button(t.oa_choose).clicked() {
            act = Some(Act::Choose);
        }
        if ui.button(t.oa_download_all).clicked() {
            act = Some(Act::All);
        }
    });
    if ends_undo {
        explain(ui, t.oa_ends_undo, colors);
    }
    act
}

/// Why the last download failed, in words, and whether another way to sign in
/// may help.
pub(super) fn why_not(p: &Project, t: &'static Strings) -> Option<(String, bool)> {
    // That of a large file is told on its page.
    let (_, trouble) = p.last_trouble().filter(|(order, _)| !order.is_large())?;
    let text = match trouble {
        // It says the same, and where.
        Trouble::Fault(Fault::SignIn) => t.oh_sign_in.to_owned(),
        trouble => trouble.text_at(p.address.kind(), t),
    };
    Some((text, trouble.is_sign_in()))
}

/// Says it, with the button that gives a token when that may help. Whether it
/// was clicked.
fn not_downloaded(
    ui: &mut Ui,
    text: &str,
    signs_in: bool,
    t: &'static Strings,
    colors: &Palette,
) -> bool {
    let mut clicked = false;
    notice(ui, icons::WARNING, colors.warning, text, colors, |ui| {
        if signs_in {
            ui.add_space(6.0);
            clicked = ui.button(t.oh_sign_in_go).clicked();
        }
    });
    clicked
}

fn list_id() -> Id {
    Id::unique("vyron-online-folders-list")
}

fn find_id() -> Id {
    Id::unique("vyron-online-folders-find")
}

/// The window that chooses folders.
pub(super) fn window(
    wb: &mut Workbench,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) {
    let Some(p) = wb.online.project_mut().filter(|p| p.choosing().open) else {
        return;
    };
    // Out of the project while it is drawn.
    let mut c = std::mem::take(p.choosing_mut());
    // Escape empties the search first, then closes the window.
    if !c.find.is_empty()
        && !egui::Popup::is_any_open(ctx)
        && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape))
    {
        c.find.clear();
        c.searched();
        c.focus = true;
    }
    let mut act = None;
    let label = p.label();
    let title = (icons::CLOUD, t.oa_choose_title, label.as_str());
    let header = modal::show(
        ctx,
        "vyron-online-folders",
        t,
        colors,
        title,
        (620.0, 640.0),
        None,
        |ui| body(ui, p, &mut c, &mut act, t, colors),
    );
    if header.close {
        // What is being downloaded goes on: the explorer says it.
        c.open = false;
    }
    *p.choosing_mut() = c;
    if let Some(act) = act {
        run(wb, act);
    }
}

fn body(
    ui: &mut Ui,
    p: &Project,
    c: &mut Choosing,
    act: &mut Option<Act>,
    t: &'static Strings,
    colors: &Palette,
) {
    let top = ui.cursor().top();
    let height = ui.available_height();
    if c.needs_all {
        let text = t.oa_needs_all;
        notice(ui, icons::CLOUD, colors.info, text, colors, |_| {});
    } else {
        explain(ui, t.oa_choose_help, colors);
    }
    ui.add_space(8.0);
    if p.download().is_some() && (!c.is_read() || c.trouble.is_some()) {
        // The folders are read once it ends: until then, where it is and what
        // stops it.
        bottom(ui, p, c, act, t, colors);
        return;
    }
    let trouble = c
        .trouble
        .as_ref()
        .map(|why| why.text_at(p.address.kind(), t));
    if let Some(text) = trouble.or_else(|| p.no_list(t)) {
        notice(ui, icons::WARNING, colors.warning, &text, colors, |ui| {
            ui.add_space(6.0);
            if ui.button(t.ol_try_again).clicked() {
                *act = Some(Act::Again);
            }
        });
        return;
    }
    if !c.is_read() {
        ui.horizontal(|ui| {
            crate::spinner::spinner(ui);
            ui.label(t.loading);
        });
        return;
    }
    let idle = p.download().is_none();
    keys(ui, c, idle, height, act);
    let shown = if c.has_any() {
        search(ui, c, idle, t)
    } else {
        explain(ui, t.oa_no_folders, colors);
        None
    };
    // What is under the list says how much is left for it.
    let tail_id = list_id().with("tail");
    let tail = ui.data(|d| d.get_temp::<f32>(tail_id)).unwrap_or(120.0);
    let used = ui.cursor().top() - top;
    if c.len() > 0 {
        let room = (height - used - tail - 20.0).max(ROW * 3.0);
        list(ui, c, (idle, shown, room), t, colors);
    } else if c.has_any() {
        ui.add_space(4.0);
        explain(ui, t.oa_no_folder, colors);
    }
    // The buttons keep their place, however many folders are shown.
    let left = height - (ui.cursor().top() - top) - tail;
    ui.add_space(left.max(8.0));
    let under = ui.scope(|ui| bottom(ui, p, c, act, t, colors));
    let used = under.response.rect.height();
    if (used - tail).abs() > 0.5 {
        ui.data_mut(|d| d.insert_temp(tail_id, used));
        // Drawn again before it is shown, or the buttons would jump.
        ui.ctx()
            .request_discard("what is under the folders changed");
    }
}

/// What the keys do: in the field, the down arrow goes to the list; there
/// they move, tick, unfold and download.
fn keys(ui: &Ui, c: &mut Choosing, idle: bool, height: f32, act: &mut Option<Act>) {
    let none = egui::Modifiers::NONE;
    let pressed = |key| ui.input_mut(|i| i.consume_key(none, key));
    match ui.memory(|m| m.focused()) {
        Some(id) if id == find_id() => {
            if c.len() > 0 && (pressed(Key::ArrowDown) || pressed(Key::Enter)) {
                ui.memory_mut(|m| m.request_focus(list_id()));
            }
        }
        Some(id) if id == list_id() => {
            let page = ((height - 200.0) / ROW).max(1.0) as usize;
            if c.cursor == 0 && pressed(Key::ArrowUp) {
                ui.memory_mut(|m| m.request_focus(find_id()));
            }
            if let Some(to) = moved(ui, Some(c.cursor), c.len(), page) {
                c.cursor = to;
                c.follow = true;
            }
            for (key, open) in [(Key::ArrowRight, true), (Key::ArrowLeft, false)] {
                if pressed(key) {
                    c.fold(c.cursor, open);
                    c.follow = true;
                }
            }
            if pressed(Key::Space) && idle {
                c.toggle(c.cursor);
            }
            if pressed(Key::Enter) && idle && c.count() > 0 {
                *act = Some(Act::Download);
            }
        }
        _ => {}
    }
}

/// The field that searches. Says which row to show, when it changed.
fn search(ui: &mut Ui, c: &mut Choosing, idle: bool, t: &'static Strings) -> Option<usize> {
    let filter = egui::EventFilter {
        horizontal_arrows: true,
        vertical_arrows: true,
        // Escape empties the words first.
        escape: !c.find.is_empty(),
        ..egui::EventFilter::default()
    };
    let field = ui.add(
        TextEdit::singleline(&mut c.find)
            .id(find_id())
            .event_filter(filter)
            .hint_text(t.oa_find_folder)
            .desired_width(f32::INFINITY)
            .margin(Margin::symmetric(8, 6)),
    );
    field.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, t.oa_find_folder));
    if std::mem::take(&mut c.focus) && idle {
        field.request_focus();
    }
    if field.changed() {
        c.searched();
        c.follow = true;
    }
    ui.add_space(6.0);
    std::mem::take(&mut c.follow).then_some(c.cursor)
}

/// What is said of the files of a folder.
fn files_text(folder: &Folder, t: &'static Strings) -> String {
    match (folder.files, folder.files - folder.away.min(folder.files)) {
        (_, _) if folder.away == 0 => t.oa_all_here.to_owned(),
        (1, _) => t.oa_files_in_one.to_owned(),
        (files, 0) => fill(t.oa_files_in, &[&files]),
        (files, here) => fill(t.oa_files_part, &[&files, &here]),
    }
}

/// The folders. Only those in view are drawn.
fn list(
    ui: &mut Ui,
    c: &mut Choosing,
    (idle, shown, height): (bool, Option<usize>, f32),
    t: &'static Strings,
    colors: &Palette,
) {
    let rows = Rows {
        id: list_id(),
        label: t.oa_choose_title,
        count: c.len(),
        row: ROW,
        height,
        shown,
    };
    let focused = ui.memory(|m| m.has_focus(list_id()));
    let mut scroll = c.scroll;
    let mut under = None;
    let mut clicked = None;
    ui.scope(|ui| {
        rows.show(ui, &mut scroll, |ui, i| {
            let Some(folder) = c.folder(i) else {
                return;
            };
            let on_it = i == c.cursor;
            let look = Look {
                tick: c.tick(i),
                unfolded: c.unfolded(i),
                flat: c.is_searching(),
                cursor: on_it && focused,
                idle,
            };
            let (r, to_fold) = row(ui, folder, &look, t, colors);
            if on_it {
                under = Some(r.id);
            }
            if to_fold {
                clicked = Some((i, look.unfolded));
            } else if r.clicked() && idle {
                clicked = Some((i, None));
            }
        });
    });
    c.scroll = scroll;
    if let Some((i, fold)) = clicked {
        c.cursor = i;
        ui.memory_mut(|m| m.request_focus(list_id()));
        match fold {
            Some(open) => c.fold(i, !open),
            None => c.toggle(i),
        }
    }
    if focused {
        let filter = egui::EventFilter {
            horizontal_arrows: true,
            vertical_arrows: true,
            ..egui::EventFilter::default()
        };
        ui.memory_mut(|m| m.set_focus_lock_filter(list_id(), filter));
    }
    // The list has the keyboard: a screen reader is told which row it is on.
    if let Some(row) = under {
        ui.ctx().accesskit_node_builder(list_id(), |node| {
            node.set_active_descendant(row.accesskit_id());
        });
    }
}

/// How the row of a folder is drawn.
struct Look {
    tick: Tick,
    /// Whether it shows its own folders, when it has some.
    unfolded: Option<bool>,
    /// By its whole path, and not under the one it is in.
    flat: bool,
    /// The keys are on it.
    cursor: bool,
    idle: bool,
}

/// A folder: whether it comes, its name, and how many files it has. Says
/// whether the arrow before it was clicked.
fn row(
    ui: &mut Ui,
    folder: &Folder,
    look: &Look,
    t: &'static Strings,
    colors: &Palette,
) -> (egui::Response, bool) {
    let size = vec2(ui.available_width(), ROW);
    let (rect, r) = ui.allocate_exact_size(size, Sense::CLICK);
    let free = look.idle && look.tick.is_free();
    let count = files_text(folder, t);
    let name = format!("{}, {count}", folder.full);
    r.widget_info(|| WidgetInfo::selected(Role::CheckBox, free, look.tick.is_on(), &name));
    let unfolded = look.unfolded;
    let mixed = look.tick == Tick::Inside;
    ui.ctx().accesskit_node_builder(r.id, |node| {
        if let Some(open) = unfolded {
            node.set_expanded(open);
        }
        if mixed {
            node.set_toggled(accesskit::Toggled::Mixed);
        }
    });
    let depth = if look.flat {
        0
    } else {
        folder.depth.min(DEEPEST)
    };
    let left = rect.left() + 6.0 + depth as f32 * STEP;
    let box_at = pos2(left + 26.0, rect.center().y);
    let to_fold = r.clicked()
        && look.unfolded.is_some()
        && (r.interact_pointer_pos()).is_some_and(|at| at.x < box_at.x - 9.0);

    let painter = ui.painter_at(rect);
    let fill = match (look.cursor, r.hovered()) {
        (true, _) => mix(colors.surface, colors.accent, 0.18),
        (_, true) => mix(colors.surface, colors.text, 0.06),
        _ => Color32::TRANSPARENT,
    };
    painter.rect_filled(rect, 6.0, fill);
    if let Some(open) = look.unfolded {
        let glyph = match open {
            true => icons::CHEVRON_DOWN,
            false => icons::CHEVRON_RIGHT,
        };
        let at = pos2(left + 8.0, rect.center().y);
        painter.text(
            at,
            Align2::CENTER_CENTER,
            glyph,
            icon(12.0),
            colors.text_muted,
        );
    }
    tick_box(&painter, box_at, look.tick, free, colors);
    let glyph = match look.unfolded {
        Some(true) => icons::FOLDER_OPENED,
        _ => icons::FOLDER,
    };
    let at = pos2(left + 46.0, rect.center().y);
    painter.text(
        at,
        Align2::CENTER_CENTER,
        glyph,
        icon(14.0),
        colors.text_muted,
    );
    let count = painter.text(
        rect.right_center() - vec2(10.0, 0.0),
        Align2::RIGHT_CENTER,
        &count,
        FontId::proportional(11.5),
        colors.text_muted,
    );
    let start = left + 60.0;
    let shown = if look.flat {
        &folder.full
    } else {
        folder.name()
    };
    let mut line = egui::text::LayoutJob::simple_singleline(
        shown.to_owned(),
        FontId::proportional(13.0),
        colors.text,
    );
    let room = (count.left() - 10.0 - start).max(20.0);
    line.wrap = egui::text::TextWrapping::truncate_at_width(room);
    let line = painter.layout_job(line);
    let at = pos2(start, rect.center().y - line.size().y / 2.0);
    let cut = line.elided;
    painter.galley(at, line, colors.text);
    let r = if free || look.unfolded.is_some() {
        r.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        r
    };
    let r = if cut {
        r.on_hover_text(&folder.full)
    } else {
        r
    };
    (r, to_fold)
}

/// The box of a row: painted, for the whole row to be what is clicked.
fn tick_box(painter: &egui::Painter, at: egui::Pos2, tick: Tick, free: bool, colors: &Palette) {
    let rect = Rect::from_center_size(at, vec2(15.0, 15.0));
    let on = tick.is_on() || tick == Tick::Inside;
    let color = if free {
        colors.accent
    } else {
        colors.text_muted
    };
    if on {
        painter.rect_filled(rect, 3.0, color);
    } else {
        let line = Stroke::new(1.0, mix(colors.border, colors.text_muted, 0.6));
        painter.rect(rect, 3.0, colors.background, line, egui::StrokeKind::Inside);
    }
    // Drawn: no letter of the font is as clear at this size.
    let line = Stroke::new(
        1.8,
        if free {
            colors.accent_text
        } else {
            colors.surface
        },
    );
    let point = |x: f32, y: f32| at + vec2(x, y);
    match tick {
        Tick::Inside => {
            painter.line_segment([point(-3.5, 0.0), point(3.5, 0.0)], line);
        }
        _ if on => {
            let points = vec![point(-3.8, 0.2), point(-1.2, 3.0), point(4.0, -3.2)];
            painter.add(egui::Shape::line(points, line));
        }
        _ => {}
    }
}

/// What is to be known before, and the buttons; or where the download is.
fn bottom(
    ui: &mut Ui,
    p: &Project,
    c: &Choosing,
    act: &mut Option<Act>,
    t: &'static Strings,
    colors: &Palette,
) {
    if let Some((text, stopping, button)) = p.download_line(t) {
        if working_until(ui, &text, stopping, button, t, colors) {
            *act = Some(Act::Stop);
        }
        return;
    }
    if let Some((text, signs_in)) = why_not(p, t) {
        if not_downloaded(ui, &text, signs_in, t, colors) {
            *act = Some(Act::SignIn);
        }
        ui.add_space(6.0);
    }
    if p.ends_undo() {
        let text = t.oa_ends_undo;
        ui.add(egui::Label::new(RichText::new(text).size(12.0).color(colors.warning)).wrap());
        ui.add_space(2.0);
    }
    explain(ui, t.oa_choose_size, colors);
    ui.add_space(6.0);
    let line = Layout::right_to_left(Align::Center).with_main_wrap(true);
    let size = vec2(ui.available_width(), ui.spacing().interact_size.y);
    ui.allocate_ui_with_layout(size, line, |ui| {
        let count = c.count();
        let text = match count {
            0 => t.oa_download.to_owned(),
            1 => t.oa_download_one.to_owned(),
            n => fill(t.oa_download_some, &[&n]),
        };
        if chrome::primary(ui, count > 0, text, colors) {
            *act = Some(Act::Download);
        }
        if ui.button(t.oa_download_all).clicked() {
            *act = Some(Act::All);
        }
    });
}
