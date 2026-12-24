//! The window that publishes the changes of an online project: what goes and
//! where, then exactly what will be sent, then what the server answered.

use super::online::{choice, explain, notice, sign_in, working};
use super::online_take::{self, clash_list, kept_aside, put_back};
use super::*;
use crate::domains::online::parts::Order;
use crate::domains::online::publish::{Differences, Part, Publishing, Stage, Warning};
use crate::domains::online::words::{
    Trouble, fault_text, kept_text, progress_text, shown, why_text,
};
use crate::domains::online::{TokenField, count_text};
use vyron_git::Change;
use vyron_git::online::{Address, Changed, Fault, Kind, Published, Sent, Side, Why};
use vyron_panel::{chrome, modal};
use vyron_panels::git::{ARROW_DOWN, change_color};

/// Under this width, the differences go under the choices.
const TWO_COLUMNS: f32 = 720.0;

/// What is asked in the window.
pub(super) enum Ask {
    Check,
    Send,
    Back,
    Stop,
    Settle,
    Decide(bool),
    Again,
    Close,
    Page(String),
    /// The changes of others, or those of another branch.
    Take,
    TakeFrom(String),
    /// What the window shows of them.
    Bring,
    /// What was not possible, or was cut short.
    Same,
    Finish,
    PutBack,
    /// A new branch, instead of bringing them in.
    OnNew,
    Choose(PathBuf, Side),
    Open(PathBuf),
    Forget(u32),
    /// The window that chooses the folders to download.
    Folders,
    /// The online version of this file, to see the differences with it.
    Compare(PathBuf),
    /// The download of one.
    StopCompare,
    /// A token, for the server of the project.
    SignIn,
}

/// What the window shows of the project.
pub(super) struct Project {
    pub address: Address,
    /// `github.com/nora/app`.
    full: String,
    pub branch: String,
    /// How many files are still only here.
    left: usize,
    /// The file whose online version is being downloaded, where that is, and
    /// whether it was asked to stop.
    comparing: Option<(PathBuf, String, bool)>,
    /// The one whose online version did not come, and why.
    not_compared: Option<(PathBuf, String, bool)>,
    /// Downloading ends what lets the last update be undone.
    ends_undo: bool,
}

impl Project {
    /// What the window shows of this project.
    fn of(p: &crate::domains::online::Project, t: &'static Strings) -> Project {
        let compared = |order: &Order| Some(p.in_project(order.compared()?));
        let comparing = p.download().and_then(|(order, progress, stopping)| {
            let text = progress_text(progress, &p.address, t);
            Some((compared(order)?, text, stopping))
        });
        let not_compared = p.last_trouble().and_then(|(order, trouble)| {
            let text = match trouble {
                Trouble::Fault(Fault::SignIn) => t.oh_sign_in.to_owned(),
                trouble => trouble.text_at(p.address.kind(), t),
            };
            Some((compared(order)?, text, trouble.is_sign_in()))
        });
        Project {
            address: p.address.clone(),
            full: p.full_address(),
            branch: p.branch.clone(),
            left: p.count(),
            comparing,
            not_compared,
            ends_undo: p.ends_undo(),
        }
    }
}

/// The window that publishes.
pub(super) fn window(
    wb: &mut Workbench,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) {
    let Some(p) = wb.online.project_mut().filter(|p| p.publishing.open) else {
        return;
    };
    // Out of the workbench while it is drawn.
    let mut w = std::mem::take(&mut p.publishing);
    let project = Project::of(p, t);
    let mut ask = None;
    let (icon, title) = if w.is_taking() {
        (ARROW_DOWN, t.ol_take_card)
    } else {
        (icons::SEND, t.command(CommandId::PublishOnline))
    };
    let header = modal::show(
        ctx,
        "vyron-online-publish",
        t,
        colors,
        (icon, title.trim_end_matches('…'), ""),
        (980.0, 660.0),
        None,
        |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(icons::GLOBE).color(colors.info));
                let text = format!("{} · {}", project.full, project.branch);
                ui.add(egui::Label::new(RichText::new(text).color(colors.text_muted)).truncate());
            });
            ui.add_space(6.0);
            match w.stage.clone() {
                Stage::Saving => waiting(ui, t.ol_saving, colors),
                Stage::Reading | Stage::Freezing => waiting(ui, t.ol_looking, colors),
                Stage::Choosing => choosing(wb, ui, &mut w, &project, &mut ask, t, colors),
                Stage::Checking => checking(ui, &mut w, &project, &mut ask, t, colors),
                Stage::Sending | Stage::Asking | Stage::Taking => {
                    let text = progress_text(w.progress, &project.address, t);
                    if !w.can_stop() {
                        waiting(ui, &text, colors);
                        return;
                    }
                    ui.add_space((ui.available_height() * 0.3).min(160.0));
                    if working(ui, &text, w.stopping(), t, colors) {
                        ask = Some(Ask::Stop);
                    }
                }
                Stage::New(incoming) => {
                    online_take::arrived(ui, &w, &incoming, &project, &mut ask, t, colors);
                }
                Stage::Latest => online_take::latest(ui, &mut ask, t, colors),
                Stage::Taken(taken) => {
                    online_take::taken(ui, &mut w, &taken, &project, &mut ask, t, colors);
                }
                Stage::PutBack(undo, back) => {
                    let done = (undo, &*back);
                    online_take::was_put_back(ui, &mut w, done, &project, &mut ask, t, colors);
                }
                Stage::NotTaken => {
                    online_take::not_taken(wb, ui, &mut w, &project, &mut ask, t, colors);
                }
                Stage::Done(done) => finished(ui, &done, &project, &mut ask, t, colors),
                Stage::Unsure(why) => {
                    let why = why.map(|f| fault_text(&f, project.address.kind(), t));
                    unsure(wb, ui, &mut w, why, &project, &mut ask, t, colors);
                }
            }
        },
    );
    if header.close || matches!(ask, Some(Ask::Close)) {
        w.open = false;
        w.sign_in.text.clear();
        TokenField::Publishing.empty(ctx);
        w.closed();
    }
    if let Some(p) = wb.online.project_mut() {
        p.publishing = w;
    }
    match ask {
        Some(Ask::Check) => wb.online_check(),
        Some(Ask::Send) => wb.online_send(),
        Some(Ask::Settle) => wb.online_settle(),
        Some(Ask::Decide(arrived)) => wb.online_decide(arrived),
        Some(Ask::Again) => wb.online_publish(None),
        Some(Ask::Page(url)) => wb.app.open_url = Some(url),
        Some(Ask::Back) => {
            if let Some(p) = wb.online.project_mut() {
                p.publishing.back();
            }
        }
        Some(Ask::Stop) => {
            if let Some(p) = wb.online.project() {
                p.publishing.stop();
            }
        }
        Some(Ask::Take) => wb.online_take(true),
        Some(Ask::TakeFrom(branch)) => wb.online_take_from(branch),
        Some(Ask::Bring) => wb.online_bring_in(),
        Some(Ask::Same) => wb.online_take_again(),
        Some(Ask::Finish) => wb.online_finish_taking(),
        Some(Ask::PutBack) => wb.online_put_back(),
        Some(Ask::OnNew) => wb.online_on_new(),
        Some(Ask::Choose(path, side)) => wb.online_side(path, side),
        Some(Ask::Open(path)) => {
            if let Some(p) = wb.online.project_mut() {
                p.publishing.open = false;
                p.publishing.closed();
            }
            wb.online_open_clash(&path);
        }
        Some(Ask::Forget(number)) => wb.online_forget_aside(number),
        Some(Ask::Folders) => wb.online_folders(),
        Some(Ask::Compare(path)) => wb.online_compare(&path),
        Some(Ask::StopCompare) => wb.online_stop_download(),
        Some(Ask::SignIn) => {
            if let Some(p) = wb.online.project_mut() {
                p.publishing.open = false;
                p.publishing.closed();
            }
            wb.online_project_sign_in();
        }
        Some(Ask::Close) | None => {}
    }
}

/// Something short is being done.
fn waiting(ui: &mut Ui, text: &str, colors: &Palette) {
    ui.add_space((ui.available_height() * 0.3).min(160.0));
    ui.vertical_centered(|ui| {
        crate::spinner::spinner(ui);
        ui.add_space(6.0);
        ui.label(RichText::new(text).color(colors.text_muted));
    });
}

/// The choices on the left, the differences on the right, and the buttons
/// under them; one above the other in a small window.
fn halves(
    ui: &mut Ui,
    w: &mut Publishing,
    footer: f32,
    t: &'static Strings,
    colors: &Palette,
    left: impl FnOnce(&mut Ui, &mut Publishing),
) {
    let height = (ui.available_height() - footer).max(80.0);
    let width = ui.available_width();
    if width < TWO_COLUMNS {
        ScrollArea::vertical()
            .id_salt("vyron-publish-all")
            .auto_shrink([false, false])
            .max_height(height)
            .show(ui, |ui| {
                ui.set_max_width(ui.available_width() - 8.0);
                left(ui, w);
                ui.add_space(10.0);
                ui.allocate_ui(vec2(ui.available_width(), 260.0), |ui| {
                    differences(ui, w, t, colors);
                });
            });
        return;
    }
    let side = (width * 0.40).clamp(320.0, 400.0);
    ui.allocate_ui_with_layout(
        vec2(width, height),
        Layout::left_to_right(Align::Min),
        |ui| {
            ui.allocate_ui_with_layout(vec2(side, height), Layout::top_down(Align::Min), |ui| {
                ScrollArea::vertical()
                    .id_salt("vyron-publish-left")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_max_width(side - 12.0);
                        left(ui, w);
                    });
            });
            let rest = vec2(ui.available_width(), height);
            ui.allocate_ui_with_layout(rest, Layout::top_down(Align::Min), |ui| {
                differences(ui, w, t, colors);
            });
        },
    );
}

/// The differences of the file selected.
fn differences(ui: &mut Ui, w: &Publishing, t: &'static Strings, colors: &Palette) {
    let room = ui.available_size();
    Frame::new()
        .fill(colors.background)
        .stroke(Stroke::new(1.0, colors.border))
        .corner_radius(8)
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            ui.set_min_size(room - vec2(18.0, 18.0));
            ui.set_max_size(room - vec2(18.0, 18.0));
            let Some((path, part)) = &w.selected else {
                explain(ui, t.ol_choose_file, colors);
                return;
            };
            let name = RichText::new(shown(path)).monospace().color(colors.text);
            ui.add(egui::Label::new(name).truncate());
            ui.add_space(4.0);
            let Some(what) = w.differences() else {
                crate::spinner::spinner(ui);
                return;
            };
            let size =
                |n: Option<u64>| n.map_or_else(|| t.ol_no_file.to_owned(), vyron_panel::size);
            match &*what {
                Differences::Text { lines, .. } if lines.is_empty() => {
                    explain(ui, t.ol_same_text, colors);
                }
                Differences::Text { old, new, lines } => {
                    let salt = format!("vyron-publish-{part:?}-{}", shown(path));
                    vyron_panel::diff_view::numbered(ui, &salt, old, new, lines, t, colors);
                }
                Differences::Binary(before, after) => {
                    let text = fill(t.ol_binary, &[&size(*before), &size(*after)]);
                    explain(ui, &text, colors);
                }
                Differences::Large(n) => {
                    explain(ui, &fill(t.ol_too_large, &[&size(Some(*n))]), colors);
                }
                Differences::Link(to) => explain(ui, &fill(t.ol_link, &[to]), colors),
                Differences::Unreadable(why) => {
                    explain(ui, &fill(t.ol_unreadable, &[&t.plain(why)]), colors);
                }
                // What is beside the file says how to have it.
                Differences::Failed(Fault::Away) => {
                    explain(ui, why_text(Why::Unseen, t), colors);
                }
                Differences::Failed(fault) => {
                    explain(ui, &fault_text(fault, Kind::Other, t), colors)
                }
            }
        });
}

/// A file of a list: ticked or not when it can be, and selected to see its
/// differences.
pub(super) fn file_row(
    ui: &mut Ui,
    file: &Changed,
    ticked: Option<&mut bool>,
    selected: bool,
    t: &'static Strings,
    colors: &Palette,
) -> bool {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::click());
    if !ui.is_rect_visible(rect) {
        return false;
    }
    let path = shown(&file.path);
    r.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, &path));
    let fill = if selected {
        mix(colors.surface, colors.accent, 0.16)
    } else if r.hovered() {
        mix(colors.surface, colors.text, 0.06)
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, 6.0, fill);
    let mut x = rect.left() + 8.0;
    if let Some(on) = ticked {
        let free = file.blocked.is_none();
        let at = Rect::from_center_size(pos2(x + 8.0, rect.center().y), vec2(20.0, 20.0));
        let mut line = ui.new_child(egui::UiBuilder::new().max_rect(at));
        let tick = line.add_enabled(free, egui::Checkbox::without_text(on));
        let on = *on;
        tick.widget_info(|| WidgetInfo::selected(Role::CheckBox, free, on, &path));
        x += 26.0;
    }
    let painter = ui.painter_at(rect);
    let mark = if file.change == Change::Untracked {
        Change::Added
    } else {
        file.change
    };
    painter.text(
        pos2(rect.right() - 14.0, rect.center().y),
        Align2::CENTER_CENTER,
        mark.letter(),
        FontId::monospace(11.5),
        change_color(mark, colors),
    );
    let mut right = rect.right() - 28.0;
    if crate::domains::online::publish::is_private(&file.path) {
        let text = painter.text(
            pos2(right, rect.center().y),
            Align2::RIGHT_CENTER,
            t.ol_private_mark,
            FontId::proportional(11.0),
            colors.warning,
        );
        right = text.left() - 8.0;
    }
    // The name first: the end of a long path is what tells the files apart.
    let name = file.path.file_name().unwrap_or(file.path.as_os_str());
    let mut line = egui::text::LayoutJob::default();
    let format = |size: f32, color| egui::TextFormat::simple(FontId::proportional(size), color);
    line.append(&name.to_string_lossy(), 0.0, format(13.0, colors.text));
    if let Some(dir) = file.path.parent().filter(|d| !d.as_os_str().is_empty()) {
        line.append(&shown(dir), 8.0, format(11.5, colors.text_muted));
    }
    line.wrap = egui::text::TextWrapping::truncate_at_width((right - x).max(20.0));
    let line = painter.layout_job(line);
    painter.galley(
        pos2(x, rect.center().y - line.size().y / 2.0),
        line,
        colors.text,
    );
    r.on_hover_text(path).clicked()
}

/// What to publish, and where.
fn choosing(
    wb: &mut Workbench,
    ui: &mut Ui,
    w: &mut Publishing,
    project: &Project,
    ask: &mut Option<Ask>,
    t: &'static Strings,
    colors: &Palette,
) {
    if w.files.is_empty() && w.commits == 0 && w.clashes.is_empty() && w.aside.is_empty() {
        // It is not that all is published: it is not known.
        if w.trouble.is_some() || w.refused.is_some() {
            refused(ui, w, project, ask, t, colors);
            if ui.button(t.ol_try_again).clicked() {
                *ask = Some(Ask::Again);
            }
            return;
        }
        ui.add_space((ui.available_height() * 0.3).min(160.0));
        ui.vertical_centered(|ui| {
            ui.label(RichText::new(icons::PASS).size(30.0).color(colors.success));
            ui.add_space(6.0);
            ui.add(egui::Label::new(t.ol_nothing).wrap());
            ui.add_space(14.0);
            put_back(ui, w, ask, t, colors);
        });
        return;
    }
    w.sign_in.follow(&project.address, &wb.online, &wb.state);
    halves(ui, w, 44.0, t, colors, |ui, w| {
        refused(ui, w, project, ask, t, colors);
        clash_list(ui, w, ask, t, colors);
        // What is to be changed comes first.
        let failed = w.trouble.as_ref().is_some_and(Trouble::is_sign_in);
        if failed {
            connection(wb, ui, w, project, t, colors);
            ui.add_space(12.0);
        }
        choose_files(ui, w, project, ask, t, colors);
        kept_aside(ui, w, ask, t, colors);
        if w.commits > 0 {
            explain(ui, &fill(t.ol_commits, &[&w.commits]), colors);
            ui.add_space(8.0);
        }
        // The commits made by hand have theirs.
        if w.ticked() > 0 {
            let label = ui.label(RichText::new(t.ol_message).strong());
            ui.add(
                TextEdit::multiline(&mut w.message)
                    .hint_text(t.ol_message_hint)
                    .desired_rows(2)
                    .desired_width(f32::INFINITY),
            )
            .labelled_by(label.id);
            ui.add_space(10.0);
        }
        choose_branch(ui, w, project, t, colors);
        if w.unknown {
            ui.add_space(10.0);
            explain(ui, t.ol_identity, colors);
            for (text, value) in [(t.ol_name, &mut w.name), (t.ol_email, &mut w.email)] {
                ui.add_space(4.0);
                let label = ui.label(RichText::new(text).size(12.0));
                ui.add(TextEdit::singleline(value).desired_width(f32::INFINITY))
                    .labelled_by(label.id);
            }
        }
        if !failed {
            ui.add_space(10.0);
            connection(wb, ui, w, project, t, colors);
        }
    });
    ui.add_space(8.0);
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        let way = w.sign_in.way(&project.address, &wb.online, &wb.state);
        let ready = w.is_ready() && way.is_some();
        if chrome::primary(ui, ready, t.ol_check.to_owned(), colors) {
            *ask = Some(Ask::Check);
        }
        let count = format!("{} / {}", w.ticked(), w.files.len());
        ui.label(RichText::new(count).size(12.0).color(colors.text_muted));
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            put_back(ui, w, ask, t, colors);
        });
    });
}

/// How to sign in, folded as long as it is not needed.
pub(super) fn connection(
    wb: &mut Workbench,
    ui: &mut Ui,
    w: &mut Publishing,
    project: &Project,
    t: &'static Strings,
    colors: &Palette,
) {
    let arrow = if w.sign_in_open {
        icons::CHEVRON_DOWN
    } else {
        icons::CHEVRON_RIGHT
    };
    let title = RichText::new(format!("{arrow}  {}", t.ol_signin)).strong();
    if ui.add(Button::new(title).frame(false)).clicked() {
        w.sign_in_open = !w.sign_in_open;
    }
    if w.sign_in_open {
        ui.add_space(4.0);
        let mut s = std::mem::take(&mut w.sign_in);
        sign_in(
            wb,
            ui,
            &project.address,
            (TokenField::Publishing, &mut s),
            t,
            colors,
        );
        w.sign_in = s;
    }
}

/// Why the last try was not possible, and what to do.
pub(super) fn refused(
    ui: &mut Ui,
    w: &Publishing,
    project: &Project,
    ask: &mut Option<Ask>,
    t: &'static Strings,
    colors: &Palette,
) {
    // What went wrong since does not take the way out away.
    if w.refused.is_some()
        && let Some(trouble) = &w.trouble
    {
        let text = trouble.text_at(project.address.kind(), t);
        notice(ui, icons::WARNING, colors.warning, &text, colors, |_| {});
        ui.add_space(8.0);
    }
    let mut says = None;
    let (branch, new) = match &w.refused_on {
        Some((branch, new)) => (branch.as_str(), *new),
        None => (project.branch.as_str(), false),
    };
    let text = match (&w.refused, &w.trouble) {
        (Some(Sent::Moved), _) => fill(t.ol_moved, &[&branch]),
        (Some(Sent::Gone), _) if w.is_main_gone(&project.branch) => {
            fill(t.ol_gone_main, &[&branch])
        }
        (Some(Sent::Gone), _) => fill(t.ol_gone, &[&branch]),
        (Some(Sent::Restarted), _) => t.ol_restarted.to_owned(),
        (Some(Sent::Behind), _) => t.ol_behind.to_owned(),
        (Some(Sent::Protected(words)), _) => {
            says = Some(words.trim()).filter(|w| !w.is_empty());
            let text = if new {
                t.ol_protected_new
            } else {
                t.ol_protected
            };
            fill(text, &[&branch])
        }
        (Some(Sent::NameTaken(taken)), _) if taken == branch => fill(t.ol_taken, &[taken]),
        (Some(Sent::NameTaken(taken)), _) => fill(t.ol_taken_near, &[&branch, taken]),
        (_, Some(trouble)) => trouble.text_at(project.address.kind(), t),
        _ => return,
    };
    notice(ui, icons::WARNING, colors.warning, &text, colors, |ui| {
        if let Some(words) = says {
            ui.add_space(4.0);
            explain(ui, &fill(t.ol_host_says, &[&words]), colors);
        }
        // The files are not listed then: what helps is here.
        if let Some(Trouble::Fault(Fault::Blocked(path, Why::Unseen))) = &w.trouble
            && !w.files.iter().any(|file| file.path == *path)
        {
            ui.add_space(6.0);
            compare(ui, path, project, ask, t, colors);
        }
        let take = match &w.refused {
            Some(Sent::Moved | Sent::Restarted | Sent::Behind) => {
                Some((t.ol_take.to_owned(), Ask::Take))
            }
            // The main branch is the one that is gone, or is not known.
            Some(Sent::Gone) if w.is_main_gone(&project.branch) => None,
            Some(Sent::Gone) => {
                let text = fill(t.ol_take_from, &[&w.main]);
                Some((text, Ask::TakeFrom(w.main.clone())))
            }
            _ => None,
        };
        // A host that has not the version this work starts from, or that Git
        // cannot send it to without what others did since, takes it on no
        // branch. Where the person chooses it, it can be chosen already.
        let on_new = matches!(w.refused, Some(Sent::Moved | Sent::Gone))
            && !(w.new && w.stage == Stage::Choosing);
        if take.is_none() && !on_new {
            return;
        }
        if take.is_some() {
            explain(ui, t.ol_take_help, colors);
        }
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            if let Some((text, take)) = take
                && chrome::primary(ui, !w.is_busy(), text, colors)
            {
                *ask = Some(take);
            }
            if on_new && ui.button(t.ol_on_new).clicked() {
                *ask = Some(Ask::OnNew);
            }
        });
    });
    ui.add_space(10.0);
}

/// The files changed, to tick.
fn choose_files(
    ui: &mut Ui,
    w: &mut Publishing,
    project: &Project,
    ask: &mut Option<Ask>,
    t: &'static Strings,
    colors: &Palette,
) {
    if w.files.is_empty() {
        return;
    }
    ui.horizontal(|ui| {
        ui.label(RichText::new(t.ol_files).strong());
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            for (text, on) in [(t.ol_none, false), (t.ol_all, true)] {
                if ui.small_button(text).clicked() {
                    let paths: Vec<PathBuf> = w.files.iter().map(|f| f.path.clone()).collect();
                    for path in paths {
                        w.tick(&path, on);
                    }
                }
            }
        });
    });
    ui.add_space(2.0);
    let mut changes = Vec::new();
    let mut select = None;
    let mut programs = std::mem::take(&mut w.programs);
    ScrollArea::vertical()
        .id_salt("vyron-publish-files")
        .max_height(210.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for file in &w.files {
                let before = w.is_ticked(file);
                let mut on = before;
                let now = (file.path.clone(), Part::Now);
                let selected = w.selected.as_ref() == Some(&now);
                if file_row(ui, file, Some(&mut on), selected, t, colors) {
                    select = Some(now);
                }
                if on != before {
                    changes.push((file.path.clone(), on));
                }
                if let Some(why) = file.blocked {
                    ui.indent(&file.path, |ui| {
                        explain(ui, why_text(why, t), colors);
                        if why == Why::Unseen {
                            ui.add_space(4.0);
                            compare(ui, &file.path, project, ask, t, colors);
                        }
                    });
                }
                // The disk of Windows does not say what is a program.
                if cfg!(windows) && selected && on && file.before.is_none() {
                    ui.indent((&file.path, "program"), |ui| {
                        let mut program = programs.contains(&file.path);
                        if ui.checkbox(&mut program, t.ol_program).changed() {
                            if program {
                                programs.insert(file.path.clone());
                            } else {
                                programs.remove(&file.path);
                            }
                        }
                    });
                }
            }
        });
    w.programs = programs;
    for (path, on) in changes {
        w.tick(&path, on);
    }
    if select.is_some() {
        w.selected = select;
    }
    ui.add_space(10.0);
}

/// Under a file whose online version the person never saw: brings it, for the
/// differences to be shown.
fn compare(
    ui: &mut Ui,
    path: &Path,
    project: &Project,
    ask: &mut Option<Ask>,
    t: &'static Strings,
    colors: &Palette,
) {
    if let Some((_, text, stopping)) = project.comparing.as_ref().filter(|c| c.0 == path) {
        if working(ui, text, *stopping, t, colors) {
            *ask = Some(Ask::StopCompare);
        }
        return;
    }
    let idle = project.comparing.is_none();
    let button = Button::new(t.oa_compare).wrap();
    if ui.add_enabled(idle, button).clicked() {
        *ask = Some(Ask::Compare(path.to_path_buf()));
    }
    if project.ends_undo {
        explain(ui, t.oa_ends_undo, colors);
    }
    if let Some((_, text, signs_in)) = project.not_compared.as_ref().filter(|c| c.0 == path) {
        let text = RichText::new(text).size(12.0).color(colors.warning);
        ui.add(egui::Label::new(text).wrap());
        if *signs_in && ui.button(t.oh_sign_in_go).clicked() {
            *ask = Some(Ask::SignIn);
        }
    }
    ui.add_space(4.0);
}

/// On a new branch, or on the one the project was opened on.
fn choose_branch(
    ui: &mut Ui,
    w: &mut Publishing,
    project: &Project,
    t: &'static Strings,
    colors: &Palette,
) {
    ui.label(RichText::new(t.ol_where).strong());
    ui.add_space(2.0);
    if choice(ui, w.new, t.ol_new_branch, t.ol_new_branch_help, colors) {
        w.new = true;
        w.chosen = true;
    }
    if w.new {
        ui.indent("vyron-publish-branch", |ui| {
            let r = ui.add(TextEdit::singleline(&mut w.branch).desired_width(f32::INFINITY));
            r.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, t.ol_new_branch_name));
            if r.on_hover_text(t.ol_new_branch_name).changed() {
                w.named = !w.branch.is_empty();
            }
        });
    }
    ui.add_space(4.0);
    let current = fill(t.ol_current, &[&project.branch]);
    if choice(ui, !w.new, &current, t.ol_current_help, colors) {
        w.new = false;
        w.chosen = true;
    }
}

/// Exactly what will be sent, and the button that sends it.
fn checking(
    ui: &mut Ui,
    w: &mut Publishing,
    project: &Project,
    ask: &mut Option<Ask>,
    t: &'static Strings,
    colors: &Palette,
) {
    let Some(review) = w.review.clone() else {
        return;
    };
    let send = match review.files().len() {
        0 => fill(t.ol_send_commits, &[&project.full, &review.branch()]),
        1 => fill(t.ol_send_one, &[&project.full, &review.branch()]),
        n => fill(t.ol_send, &[&n, &project.full, &review.branch()]),
    };
    // The button says it all: on two lines when it is long.
    let back = 150.0;
    let room = (ui.available_width() - back - 40.0).max(80.0);
    let font = egui::TextStyle::Button.resolve(ui.style());
    let lines = ui
        .painter()
        .layout(send.clone(), font, colors.text, room)
        .size()
        .y;
    let footer = lines + 30.0;
    halves(ui, w, footer, t, colors, |ui, w| {
        explain(ui, t.ol_checked, colors);
        ui.add_space(8.0);
        if !w.warnings.is_empty() {
            warnings(ui, w, t, colors);
            ui.add_space(8.0);
        }
        let mut select = None;
        if !review.files().is_empty() {
            Frame::new()
                .fill(mix(colors.surface, colors.text, 0.04))
                .corner_radius(8)
                .inner_margin(Margin::same(10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.add(egui::Label::new(RichText::new(review.message()).strong()).wrap());
                    if let Some(author) = review.author() {
                        explain(ui, &fill(t.ol_signed, &[&author]), colors);
                    }
                });
            ui.add_space(8.0);
            ui.label(RichText::new(t.ol_files).strong());
            for file in review.files() {
                let key = (file.path.clone(), Part::Frozen);
                let selected = w.selected.as_ref() == Some(&key);
                if file_row(ui, file, None, selected, t, colors) {
                    select = Some(key);
                }
            }
            ui.add_space(8.0);
        }
        if !review.commits().is_empty() {
            ui.add(egui::Label::new(RichText::new(t.ol_by_hand).strong()).wrap());
            for commit in review.commits() {
                let text = format!("{}  {}", icons::CHECK, commit.subject);
                ui.add(egui::Label::new(RichText::new(text).size(12.5)).truncate());
            }
            ui.add_space(6.0);
            ui.label(RichText::new(t.ol_by_hand_files).strong());
            for file in review.earlier() {
                let key = (file.path.clone(), Part::Earlier);
                let selected = w.selected.as_ref() == Some(&key);
                if file_row(ui, file, None, selected, t, colors) {
                    select = Some(key);
                }
            }
        }
        if select.is_some() {
            w.selected = select;
        }
    });
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        if ui.button(t.ol_back).clicked() {
            *ask = Some(Ask::Back);
        }
        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
            let ready = w.warnings.is_empty() || w.looked;
            let text = RichText::new(&send).color(colors.accent_text);
            let button = Button::new(text).fill(colors.accent).wrap();
            if ui.add_enabled(ready, button).clicked() {
                *ask = Some(Ask::Send);
            }
        });
    });
}

/// What to look at before it can be read by others.
fn warnings(ui: &mut Ui, w: &mut Publishing, t: &'static Strings, colors: &Palette) {
    let mut select = None;
    let Publishing {
        warnings,
        looked,
        review,
        ..
    } = w;
    notice(
        ui,
        icons::WARNING,
        colors.warning,
        t.ol_warning,
        colors,
        |ui| {
            explain(ui, t.ol_warning_help, colors);
            ui.add_space(4.0);
            for warning in warnings.iter().take(30) {
                let Warning { path, part, secret } = warning;
                let mut text = match secret {
                    Some((line, start)) => fill(t.ol_warning_secret, &[&shown(path), line, start]),
                    None => fill(t.ol_warning_private, &[&shown(path)]),
                };
                if let Part::Past(i) = part
                    && let Some(past) = review.as_ref().and_then(|r| r.past().get(*i))
                {
                    text = fill(t.ol_warning_commit, &[&text, &past.subject]);
                }
                let text = RichText::new(text).size(12.0).color(colors.text);
                let label = egui::Label::new(text).wrap().sense(Sense::click());
                let r = ui
                    .add(label)
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if r.clicked() {
                    select = Some((path.clone(), *part));
                }
            }
            if warnings.len() > 30 {
                explain(ui, &format!("+ {}", warnings.len() - 30), colors);
            }
            ui.add_space(6.0);
            let text = RichText::new(t.ol_warning_ok).color(colors.text);
            ui.add(egui::Checkbox::new(looked, text));
        },
    );
    if select.is_some() {
        w.selected = select;
    }
}

/// The host has it.
fn finished(
    ui: &mut Ui,
    done: &Published,
    project: &Project,
    ask: &mut Option<Ask>,
    t: &'static Strings,
    colors: &Palette,
) {
    ui.add_space((ui.available_height() * 0.16).min(90.0));
    ui.vertical_centered(|ui| {
        ui.label(RichText::new(icons::PASS).size(44.0).color(colors.success));
        ui.add_space(8.0);
        let text = fill(t.ol_done, &[&done.branch]);
        ui.add(egui::Label::new(RichText::new(text).size(17.0).strong()).wrap());
        ui.add_space(2.0);
        explain(ui, &project.full, colors);
        explain(ui, t.ol_done_here, colors);
        if let Some(text) = kept_text(&done.kept, t) {
            ui.add_space(8.0);
            ui.add(egui::Label::new(RichText::new(text).color(colors.warning)).wrap());
        }
        ui.add_space(16.0);
        if let Some(url) = &done.propose {
            let text = if project.address.kind() == Kind::GitLab {
                t.ol_propose_gitlab
            } else {
                t.ol_propose
            };
            if chrome::primary(ui, true, format!("{}  {text}", icons::GLOBE), colors) {
                *ask = Some(Ask::Page(url.clone()));
            }
            explain(ui, t.ol_propose_help, colors);
            ui.add_space(8.0);
        }
        if let Some(url) = &done.page
            && ui.button(t.ol_see_page).clicked()
        {
            *ask = Some(Ask::Page(url.clone()));
        }
        if project.left > 0 {
            ui.add_space(14.0);
            explain(ui, &count_text(project.left, t), colors);
            if ui.button(t.command(CommandId::PublishOnline)).clicked() {
                *ask = Some(Ask::Again);
            }
        }
        ui.add_space(14.0);
        if ui.button(t.close).clicked() {
            *ask = Some(Ask::Close);
        }
    });
}

/// It is not known whether the host has it: nothing else is sent before it
/// is.
#[allow(clippy::too_many_arguments)]
fn unsure(
    wb: &mut Workbench,
    ui: &mut Ui,
    w: &mut Publishing,
    why: Option<String>,
    project: &Project,
    ask: &mut Option<Ask>,
    t: &'static Strings,
    colors: &Palette,
) {
    w.sign_in.follow(&project.address, &wb.online, &wb.state);
    let branch = w.pending.clone().unwrap_or_else(|| project.branch.clone());
    // Not while the token chosen is missing: nor with another sign-in.
    let ready = w
        .sign_in
        .way(&project.address, &wb.online, &wb.state)
        .is_some();
    ScrollArea::vertical()
        .id_salt("vyron-publish-unsure")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.set_max_width(ui.available_width() - 8.0);
            notice(
                ui,
                icons::WARNING,
                colors.warning,
                t.ol_unsure,
                colors,
                |ui| {
                    ui.add_space(4.0);
                    explain(ui, &fill(t.ol_unsure_help, &[&branch]), colors);
                    let kind = project.address.kind();
                    let trouble = w.trouble.as_ref().map(|trouble| trouble.text_at(kind, t));
                    if let Some(why) = trouble.or(why) {
                        ui.add_space(4.0);
                        explain(ui, &why, colors);
                    }
                    ui.add_space(8.0);
                    ui.horizontal_wrapped(|ui| {
                        if chrome::primary(ui, ready, t.ol_ask_again.to_owned(), colors) {
                            *ask = Some(Ask::Settle);
                        }
                        if let Some(url) = project.address.branch_page(&branch)
                            && ui.button(t.ol_see_page).clicked()
                        {
                            *ask = Some(Ask::Page(url));
                        }
                    });
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        if ui.button(t.ol_arrived).clicked() {
                            *ask = Some(Ask::Decide(true));
                        }
                        if ui.button(t.ol_arrived_not).clicked() {
                            *ask = Some(Ask::Decide(false));
                        }
                    });
                },
            );
            ui.add_space(12.0);
            ui.label(RichText::new(t.ol_signin).strong());
            let mut s = std::mem::take(&mut w.sign_in);
            sign_in(
                wb,
                ui,
                &project.address,
                (TokenField::Publishing, &mut s),
                t,
                colors,
            );
            w.sign_in = s;
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The words drawn.
    fn words(shape: &egui::Shape, into: &mut Vec<String>) {
        match shape {
            egui::Shape::Text(text) => into.push(text.galley.text().to_owned()),
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| words(s, into)),
            _ => {}
        }
    }

    #[test]
    fn work_that_waits_for_the_changes_of_others_is_not_sent_to_a_new_branch() {
        let t = vyron_core::Locale::En.strings();
        let themes = vyron_settings::ThemeSet::built_in();
        let colors = Palette::of(&themes.all()[0]);
        let ctx = egui::Context::default();
        ctx.set_fonts(crate::look::fonts());
        let project = Project {
            address: Address::parse("https://git.example.com/nora/app.git").unwrap(),
            full: "git.example.com/nora/app".into(),
            branch: "main".into(),
            left: 1,
            comparing: None,
            not_compared: None,
            ends_undo: false,
        };
        let drawn = |refused: Sent| {
            let mut w = Publishing::default();
            w.refused = Some(refused);
            let mut ask = None;
            let mut frame = ctx.run_ui(Default::default(), |ui| {
                super::refused(ui, &w, &project, &mut ask, t, &colors);
            });
            frame.textures_delta.clear();
            let mut found = Vec::new();
            for clipped in &frame.shapes {
                words(&clipped.shape, &mut found);
            }
            found
        };
        let has = |found: &[String], text: &str| found.iter().any(|f| f == text);
        let behind = drawn(Sent::Behind);
        assert!(has(&behind, t.ol_behind), "{behind:?}");
        assert!(has(&behind, t.ol_take) && !has(&behind, t.ol_on_new));
        // Where another branch would take it, it is offered.
        let moved = drawn(Sent::Moved);
        assert!(has(&moved, t.ol_take) && has(&moved, t.ol_on_new));
    }
}
