//! The window that opens a project of a Git server by its address, and what
//! the Git view and the status bar say of the project once it is open.

use super::*;
use crate::domains::online::words::{
    bad_address, kind_name, list as path_list, progress_text, rights,
};
use crate::domains::online::{Opening, SignIn, count_text, full_address};
use vyron_git::online::{Address, BadAddress, Kind};
use vyron_panel::{chrome, modal};

/// The kinds of server one can choose, the last for the others.
const KINDS: [Kind; 7] = [
    Kind::GitLab,
    Kind::Gitea,
    Kind::GitHub,
    Kind::BitbucketServer,
    Kind::Azure,
    Kind::Bitbucket,
    Kind::Other,
];

/// The height of a branch in the list.
const ROW: f32 = 28.0;

/// What is asked in the window.
#[derive(Clone, Copy, PartialEq)]
enum Ask {
    Branches,
    Open,
    Resume,
    Again(bool),
    Stop,
}

/// Small text that explains, wrapped.
pub(super) fn explain(ui: &mut Ui, text: &str, colors: &Palette) {
    let text = RichText::new(text).size(12.0).color(colors.text_muted);
    ui.add(egui::Label::new(text).wrap());
}

/// A message in a box of its colour.
pub(super) fn notice(
    ui: &mut Ui,
    icon: &str,
    color: Color32,
    text: &str,
    colors: &Palette,
    more: impl FnOnce(&mut Ui),
) {
    Frame::new()
        .fill(mix(colors.surface, color, 0.10))
        .stroke(Stroke::new(1.0, mix(colors.border, color, 0.5)))
        .corner_radius(8)
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                ui.label(RichText::new(icon).color(color));
                ui.vertical(|ui| {
                    ui.add(egui::Label::new(RichText::new(text).color(colors.text)).wrap());
                    more(ui);
                });
            });
        });
}

/// A choice among several, and what it means under it.
pub(super) fn choice(ui: &mut Ui, chosen: bool, title: &str, help: &str, colors: &Palette) -> bool {
    let clicked = ui.radio(chosen, title).clicked();
    ui.indent(title, |ui| explain(ui, help, colors));
    clicked && !chosen
}

/// How to sign in to the host of `address`.
pub(super) fn sign_in(
    wb: &mut Workbench,
    ui: &mut Ui,
    address: &Address,
    s: &mut SignIn,
    t: &'static Strings,
    colors: &Palette,
) {
    if address.is_ssh() {
        explain(ui, t.ol_own_ssh, colors);
        return;
    }
    if choice(ui, !s.token, t.ol_own, t.ol_own_help, colors) {
        s.token = false;
    }
    ui.add_space(6.0);
    if ui.radio(s.token, t.ol_token).clicked() {
        s.token = true;
    }
    if !s.token {
        return;
    }
    let known = wb.online.known_token(address.origin(), &wb.state).is_some();
    ui.indent("vyron-online-token", |ui| {
        if known && !s.other {
            let text = if wb.state.git_tokens.contains_key(address.origin()) {
                t.ol_token_kept
            } else {
                t.ol_token_given
            };
            explain(ui, &fill(text, &[&address.host()]), colors);
            ui.horizontal(|ui| {
                if ui.button(t.ol_token_other).clicked() {
                    s.other = true;
                }
                if ui.button(t.ol_token_forget).clicked() {
                    wb.online_forget_token(address.origin());
                    s.other = false;
                }
            });
            return;
        }
        let id = Id::unique("vyron-online-token-field");
        ui.add(
            TextEdit::singleline(&mut s.text)
                .id(id)
                .password(true)
                .hint_text(t.ol_token_field)
                .desired_width(320.0)
                .font(egui::TextStyle::Monospace),
        )
        .widget_info(|| WidgetInfo::labeled(Role::PasswordInput, true, t.ol_token_field));
        if s.text.is_empty() {
            // Nor does the field remember what it held, to undo.
            egui::text_edit::TextEditState::default().store(ui.ctx(), id);
        }
        explain(ui, rights(address.kind(), t), colors);
        // The others have a name that goes with every token.
        if matches!(address.kind(), Kind::BitbucketServer | Kind::Other) {
            ui.add_space(4.0);
            let label = ui.label(RichText::new(t.ol_user).size(12.0));
            ui.add(TextEdit::singleline(&mut s.user).desired_width(320.0))
                .labelled_by(label.id);
        }
        ui.add_space(4.0);
        let mut keep = !s.forget;
        if ui.checkbox(&mut keep, t.ol_keep).changed() {
            s.forget = !keep;
        }
        if s.forget {
            explain(ui, t.ol_keep_not, colors);
        }
    });
}

/// A spinner, what is being done, and a way to stop it.
pub(super) fn working(
    ui: &mut Ui,
    text: &str,
    stopping: bool,
    t: &'static Strings,
    colors: &Palette,
) -> bool {
    let mut stop = false;
    ui.horizontal(|ui| {
        crate::spinner::spinner(ui);
        let text = if stopping { t.ol_stopping } else { text };
        ui.label(RichText::new(text).color(colors.text));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            stop = ui.add_enabled(!stopping, Button::new(t.cancel)).clicked();
        });
    });
    stop
}

/// The window that opens a project by its address.
pub(super) fn window(
    wb: &mut Workbench,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) {
    if !wb.online.opening.open {
        return;
    }
    // Out of the workbench while it is drawn.
    let mut o = std::mem::take(&mut wb.online.opening);
    let mut ask = None;
    let title = t.command(CommandId::OpenOnlineProject);
    let header = modal::show(
        ctx,
        "vyron-online-open",
        t,
        colors,
        (icons::GLOBE, title.trim_end_matches('…'), ""),
        (620.0, 520.0),
        None,
        |ui| {
            let footer = 44.0;
            ScrollArea::vertical()
                .id_salt("vyron-online-open-body")
                .auto_shrink([false, false])
                .max_height((ui.available_height() - footer).max(60.0))
                .show(ui, |ui| {
                    // Room for the scroll bar.
                    ui.set_max_width(ui.available_width() - 8.0);
                    if o.remote.is_some() {
                        branches(ui, &mut o, &mut ask, t, colors);
                    } else {
                        address(wb, ui, &mut o, &mut ask, t, colors);
                    }
                    if let Some(trouble) = &o.trouble {
                        ui.add_space(10.0);
                        let text = trouble.text(t);
                        notice(ui, icons::WARNING, colors.warning, &text, colors, |_| {});
                    }
                });
            ui.add_space(8.0);
            bottom(wb, ui, &mut o, &mut ask, t, colors);
        },
    );
    if header.close {
        // What comes later would come as a surprise.
        o.stop();
        o.open = false;
        o.trouble = None;
        o.already = None;
        o.sign_in.text.clear();
    }
    wb.online.opening = o;
    match ask {
        Some(Ask::Branches) => wb.online_ask_branches(),
        Some(Ask::Open) => wb.online_open_branch(),
        Some(Ask::Resume) => wb.online_resume(),
        Some(Ask::Again(sure)) => wb.online_again(sure),
        Some(Ask::Stop) => wb.online.opening.stop(),
        None => {}
    }
}

/// The address, the server when it is not known, and the sign-in.
fn address(
    wb: &mut Workbench,
    ui: &mut Ui,
    o: &mut Opening,
    ask: &mut Option<Ask>,
    t: &'static Strings,
    colors: &Palette,
) {
    explain(ui, t.ol_intro, colors);
    ui.add_space(12.0);
    let idle = !o.working();
    let label = ui.label(RichText::new(t.ol_address).strong());
    let field = ui
        .add_enabled(
            idle,
            TextEdit::singleline(&mut o.address)
                .hint_text("https://github.com/…")
                .desired_width(f32::INFINITY)
                .margin(Margin::symmetric(8, 6)),
        )
        .labelled_by(label.id);
    if std::mem::take(&mut o.focus) {
        field.request_focus();
    }
    if field.changed() {
        o.trouble = None;
    }
    let entered = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
    // Of what was typed: the software of a server is asked once.
    if let Ok(typed) = Address::parse(&o.address)
        && o.kind.is_none()
        && Kind::of_host(typed.host()).is_none()
    {
        o.kind = wb.online.known_kind(&typed);
    }
    let address = match o.parsed() {
        Ok(address) => address,
        Err(bad) => {
            // Not at the first letters: they are all wrong.
            let early = bad == BadAddress::Unreadable && field.has_focus() && !entered;
            match bad_address(bad, t).filter(|_| !early) {
                Some(why) => {
                    ui.add_space(4.0);
                    let text = RichText::new(format!("{}  {why}", icons::WARNING))
                        .size(12.0)
                        .color(colors.warning);
                    ui.add(egui::Label::new(text).wrap());
                }
                None => explain(ui, t.ol_address_help, colors),
            }
            return;
        }
    };
    ui.add_space(4.0);
    let known = Kind::of_host(address.host());
    ui.horizontal(|ui| {
        ui.label(RichText::new(icons::CHECK).color(colors.success));
        let text = RichText::new(full_address(&address)).color(colors.text);
        ui.add(egui::Label::new(text).truncate());
        if let Some(kind) = known {
            modal::chip(ui, kind_name(kind, t), colors.info, colors);
        }
    });
    ui.add_enabled_ui(idle, |ui| {
        if known.is_none() && !address.is_ssh() {
            ui.add_space(10.0);
            let label = ui.label(RichText::new(t.ol_server).strong());
            let chosen = o.kind.unwrap_or(Kind::Other);
            egui::ComboBox::from_id_salt("vyron-online-kind")
                .selected_text(kind_name(chosen, t))
                .width(260.0)
                .show_ui(ui, |ui| {
                    for kind in KINDS {
                        // The one of the cloud is known by its address.
                        if kind != Kind::Bitbucket {
                            ui.selectable_value(&mut o.kind, Some(kind), kind_name(kind, t));
                        }
                    }
                })
                .response
                .labelled_by(label.id);
            explain(ui, &fill(t.ol_server_help, &[&address.host()]), colors);
        }
        ui.add_space(12.0);
        ui.label(RichText::new(t.ol_signin).strong());
        ui.add_space(4.0);
        o.sign_in.follow(&address, &wb.online, &wb.state);
        let mut s = std::mem::take(&mut o.sign_in);
        sign_in(wb, ui, &address, &mut s, t, colors);
        o.sign_in = s;
    });
    if entered && idle && o.sign_in.way(&address, &wb.online, &wb.state).is_some() {
        *ask = Some(Ask::Branches);
    }
}

/// The branches of the project, to choose the one to open; or what to do
/// with the copy already here.
fn branches(
    ui: &mut Ui,
    o: &mut Opening,
    ask: &mut Option<Ask>,
    t: &'static Strings,
    colors: &Palette,
) {
    let idle = !o.working();
    let Some(remote) = &o.remote else {
        return;
    };
    let name = remote.address.full_name();
    let mut back = false;
    ui.horizontal(|ui| {
        ui.label(RichText::new(icons::GLOBE).color(colors.accent));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            back = ui.add_enabled(idle, Button::new(t.ol_back)).clicked();
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                let text = RichText::new(full_address(&remote.address)).strong();
                ui.add(egui::Label::new(text).truncate());
            });
        });
    });
    ui.add_space(8.0);
    if let Some(already) = &o.already {
        let text = fill(t.ol_already, &[&name, &already.branch]);
        notice(ui, icons::FOLDER, colors.info, &text, colors, |ui| {
            ui.add_space(4.0);
            explain(ui, t.ol_already_help, colors);
            if let Some(ignored) = &already.ignored {
                ui.add_space(6.0);
                let text = fill(t.ol_again_ignored, &[&path_list(ignored)]);
                let text = RichText::new(text).size(12.0).color(colors.warning);
                ui.add(egui::Label::new(text).wrap());
            }
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                if chrome::primary(ui, idle, t.ol_resume.to_owned(), colors) {
                    *ask = Some(Ask::Resume);
                }
                let sure = already.ignored.is_some();
                let again = if sure { t.ol_again_confirm } else { t.ol_again };
                if ui.add_enabled(idle, Button::new(again)).clicked() {
                    *ask = Some(Ask::Again(sure));
                }
            });
        });
        ui.add_space(10.0);
    }
    ui.label(RichText::new(t.ol_branch).strong());
    let mut found = false;
    if remote.branches.len() > 8 {
        let field = ui.add(
            TextEdit::singleline(&mut o.find)
                .hint_text(t.ol_branch_find)
                .desired_width(f32::INFINITY),
        );
        found = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        field.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, t.ol_branch_find));
    }
    ui.add_space(4.0);
    let wanted = o.find.trim().to_lowercase();
    // The first one of the project comes first.
    let mut list: Vec<&String> = remote
        .branches
        .iter()
        .filter(|b| b.to_lowercase().contains(&wanted))
        .collect();
    list.sort_by_key(|b| **b != remote.default);
    if list.is_empty() {
        explain(ui, t.ol_branch_none, colors);
    }
    let mut chosen = None;
    // Enter takes the first one found; once more, it opens it.
    if found && idle && !list.iter().any(|b| **b == o.branch) {
        ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter));
        chosen = list.first().map(|b| (*b).clone());
    }
    ScrollArea::vertical()
        .id_salt("vyron-online-branches")
        .max_height(if o.already.is_some() { 150.0 } else { 280.0 })
        .auto_shrink([false, true])
        .show_rows(ui, ROW, list.len(), |ui, range| {
            for branch in &list[range] {
                let selected = **branch == o.branch;
                let size = vec2(ui.available_width(), ROW);
                let (rect, r) = ui.allocate_exact_size(size, Sense::click());
                r.widget_info(|| {
                    WidgetInfo::selected(Role::RadioButton, idle, selected, branch.as_str())
                });
                let fill = if selected {
                    mix(colors.surface, colors.accent, 0.18)
                } else if r.hovered() {
                    mix(colors.surface, colors.text, 0.06)
                } else {
                    Color32::TRANSPARENT
                };
                let painter = ui.painter_at(rect);
                painter.rect_filled(rect, 6.0, fill);
                painter.text(
                    rect.left_center() + vec2(10.0, 0.0),
                    Align2::LEFT_CENTER,
                    icons::BRANCH,
                    FontId::proportional(13.0),
                    colors.text_muted,
                );
                let first = **branch == remote.default;
                let room = rect.width() - if first { 130.0 } else { 40.0 };
                let mut line = egui::text::LayoutJob::simple_singleline(
                    (*branch).clone(),
                    FontId::proportional(13.0),
                    colors.text,
                );
                line.wrap = egui::text::TextWrapping::truncate_at_width(room.max(20.0));
                let line = painter.layout_job(line);
                let at = rect.left_center() + vec2(32.0, -line.size().y / 2.0);
                painter.galley(at, line, colors.text);
                if first {
                    painter.text(
                        rect.right_center() - vec2(10.0, 0.0),
                        Align2::RIGHT_CENTER,
                        t.ol_branch_default,
                        FontId::proportional(11.0),
                        colors.info,
                    );
                }
                if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && idle {
                    chosen = Some((*branch).clone());
                }
            }
        });
    if let Some(branch) = chosen {
        o.branch = branch;
        o.already = None;
        o.trouble = None;
    }
    if back {
        o.changed();
    }
}

/// What is being done, or the button of the window.
fn bottom(
    wb: &Workbench,
    ui: &mut Ui,
    o: &mut Opening,
    ask: &mut Option<Ask>,
    t: &'static Strings,
    colors: &Palette,
) {
    if o.working() {
        let text = match (&o.remote, o.parsed()) {
            (Some(remote), _) => progress_text(o.progress, &remote.address, t),
            (None, Ok(address)) => progress_text(o.progress, &address, t),
            (None, Err(_)) => String::new(),
        };
        if working(ui, &text, o.stopping(), t, colors) {
            *ask = Some(Ask::Stop);
        }
        return;
    }
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        if let Some(remote) = &o.remote {
            // The copy here has buttons of its own.
            if o.already.is_some() {
                return;
            }
            let text = fill(t.ol_open_button, &[&remote.address.full_name(), &o.branch]);
            let ready = remote.branches.contains(&o.branch);
            // Enter opens it, unless it is for what has the keyboard.
            let entered = ready
                && ui.memory(|m| m.focused().is_none())
                && ui.input(|i| i.key_pressed(Key::Enter));
            if chrome::primary(ui, ready, text, colors) || entered {
                *ask = Some(Ask::Open);
            }
        } else {
            let ready = o
                .parsed()
                .is_ok_and(|a| o.sign_in.way(&a, &wb.online, &wb.state).is_some());
            if chrome::primary(ui, ready, t.ol_see_branches.to_owned(), colors) {
                *ask = Some(Ask::Branches);
            }
        }
    });
}

/// What the Git view says first of an online project: where it comes from
/// and what is only here.
pub(crate) fn card(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    let Some(p) = wb.online.project() else {
        return;
    };
    let (name, branch) = (p.address.full_name(), p.branch.clone());
    let server = p.address.host().to_owned();
    let trouble = p.trouble.as_ref().map(|trouble| trouble.text(t));
    let mut again = false;
    let special = &p.special;
    let mut apart = Vec::new();
    for (count, text) in [
        (special.lfs.len(), t.ol_special_lfs),
        (special.submodules.len(), t.ol_special_submodules),
        (special.absent.len(), t.ol_special_absent),
    ] {
        if count > 0 {
            apart.push(fill(text, &[&count]));
        }
    }
    if let Some(work) = &p.unpublished
        && !work.inside.is_empty()
    {
        apart.push(fill(t.ol_inside, &[&path_list(&work.inside)]));
    }
    let known = p.unpublished.as_ref().map(|u| (u.files.len(), u.commits));
    // Without the rest of the Git view, the button to publish is here.
    let alone = wb.is_restricted();
    Frame::new()
        .fill(mix(colors.surface, colors.info, 0.08))
        .stroke(Stroke::new(1.0, mix(colors.border, colors.info, 0.4)))
        .corner_radius(8)
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let lines = [
                (icons::GLOBE, &name, colors.text),
                (icons::BRANCH, &branch, colors.text),
                (icons::PLUG, &server, colors.text_muted),
            ];
            for (icon, text, color) in lines {
                let text = RichText::new(format!("{icon}  {text}")).color(color);
                ui.add(egui::Label::new(text).truncate())
                    .on_hover_text(t.ol_card);
            }
            ui.add_space(4.0);
            if let Some(text) = &trouble {
                let text = RichText::new(text).size(12.0).color(colors.warning);
                ui.add(egui::Label::new(text).wrap());
                ui.add_space(4.0);
                again = ui.button(t.ol_try_again).clicked();
                return;
            }
            match known {
                None => explain(ui, t.ol_looking, colors),
                Some((0, 0)) => explain(ui, t.ol_clean, colors),
                Some((files, commits)) => {
                    if files > 0 {
                        ui.label(RichText::new(count_text(files, t)).strong());
                    }
                    if commits > 0 {
                        ui.label(fill(t.ol_commits, &[&commits]));
                    }
                    explain(ui, t.ol_card_help, colors);
                }
            }
            for text in &apart {
                explain(ui, text, colors);
            }
            if alone {
                ui.add_space(6.0);
                let publish = CommandId::PublishOnline;
                let text = format!("{}  {}", icons::SEND, t.command(publish));
                if chrome::primary(ui, true, text, colors) {
                    wb.queue.push(publish);
                }
            }
        });
    ui.add_space(8.0);
    if again {
        wb.online_retry();
    }
}

/// In the status bar: what is not published, one click from the window that
/// publishes it.
pub(super) fn status(
    wb: &mut Workbench,
    ui: &mut Ui,
    t: &'static Strings,
    colors: &Palette,
    room: f32,
) {
    let Some(p) = wb.online.project() else {
        return;
    };
    let commits = p.unpublished.as_ref().map_or(0, |u| u.commits);
    let text = match (p.count(), commits) {
        (0, 0) => return,
        (0, n) => fill(t.ol_commits, &[&n]),
        (n, _) => fill(t.ol_to_publish, &[&n]),
    };
    if room <= 40.0 {
        return;
    }
    let text = RichText::new(format!("{}  {text}", icons::SEND))
        .size(11.5)
        .color(colors.info);
    let height = ui.available_height();
    let r = ui
        .allocate_ui(vec2(room * 0.6, height), |ui| {
            ui.add(Button::new(text).frame(false).truncate())
        })
        .inner
        .on_hover_text(t.ol_card_help);
    if r.clicked() {
        wb.queue.push(CommandId::PublishOnline);
    }
}
