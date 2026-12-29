//! The window that opens a project of a Git server by its address, and what
//! the Git view and the status bar say of the project once it is open.

use super::online_accounts::{self, Act, Rows};
use super::online_folders;
use super::*;
use crate::domains::online::accounts::Screen;
use crate::domains::online::shelf::Doing;
use crate::domains::online::words::{
    agreed_list, bad_address, fault_text, kind_name, list as path_list, progress_text, rights,
};
use crate::domains::online::{
    Opening, SignIn, TokenField, count_text, full_address, host, kept_token,
};
use vyron_git::online::{Address, BadAddress, Fault, Halfway, Kind};
use vyron_panel::{chrome, modal};
use vyron_panels::git::ARROW_DOWN;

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
#[derive(Clone)]
enum Ask {
    Branches,
    /// The branch chosen; only the names of its files when it is to choose
    /// its folders.
    Open(bool),
    /// It is stopped, to choose the folders.
    Fewer,
    Resume,
    /// In a folder of the person, whole.
    Clone,
    Again(bool),
    Stop,
    /// Back to the list the project was chosen in.
    BackToList,
    /// Something of the accounts.
    Account(Act),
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

/// The field a token is typed in.
pub(super) fn token_field(
    ui: &mut Ui,
    which: TokenField,
    text: &mut String,
    t: &'static Strings,
) -> egui::Response {
    let field = ui.add(
        TextEdit::singleline(text)
            .id(which.id())
            .password(true)
            .hint_text(t.ol_token_field)
            .desired_width(320.0)
            .font(egui::TextStyle::Monospace),
    );
    field.widget_info(|| WidgetInfo::labeled(Role::PasswordInput, true, t.ol_token_field));
    if text.is_empty() {
        // Nor does the field remember what it held, to undo.
        which.empty(ui.ctx());
    }
    field
}

/// How to sign in to the host of `address`.
pub(super) fn sign_in(
    wb: &mut Workbench,
    ui: &mut Ui,
    address: &Address,
    (which, s): (TokenField, &mut SignIn),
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
    let known = wb
        .online
        .known_token(address.account(), &wb.state)
        .is_some();
    ui.indent("vyron-online-token", |ui| {
        if known && !s.other {
            let text = if kept_token(address.account(), &wb.state).is_some() {
                t.ol_token_kept
            } else {
                t.ol_token_given
            };
            explain(ui, &fill(text, &[&host(address.account())]), colors);
            ui.horizontal(|ui| {
                if ui.button(t.ol_token_other).clicked() {
                    s.other = true;
                }
                if ui.button(t.ol_token_forget).clicked() {
                    // Not now: what it empties is out of the workbench.
                    wb.online.forget_wanted = Some(address.account().to_owned());
                    ui.ctx().request_repaint();
                    s.other = false;
                }
            });
            return;
        }
        token_field(ui, which, &mut s.text, t);
        if known {
            let place = host(address.account());
            explain(ui, &fill(t.ac_replaces_token, &[&place]), colors);
        }
        explain(ui, &rights(address.kind(), t), colors);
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
    working_until(ui, text, stopping, t.cancel, t, colors)
}

/// The same, the button that stops it having this name.
pub(super) fn working_until(
    ui: &mut Ui,
    text: &str,
    stopping: bool,
    button: &str,
    t: &'static Strings,
    colors: &Palette,
) -> bool {
    let mut stop = false;
    ui.horizontal(|ui| {
        crate::spinner::spinner(ui);
        let text = if stopping { t.ol_stopping } else { text };
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            stop = ui.add_enabled(!stopping, Button::new(button)).clicked();
            // On two lines in a narrow panel, that a long one would widen.
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.add(egui::Label::new(RichText::new(text).color(colors.text)).wrap());
            });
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
    let on_branches = wb.online.opening.remote.is_some();
    let listing = !on_branches && wb.online.accounts.screen == Screen::Projects;
    if listing {
        online_accounts::escape(wb, ctx);
    }
    // Out of the workbench while it is drawn.
    let mut o = std::mem::take(&mut wb.online.opening);
    let mut ask = None;
    let mut act = None;
    let title = t.command(match o.cloning {
        true => CommandId::GitClone,
        false => CommandId::OpenOnlineProject,
    });
    let header = modal::show(
        ctx,
        "vyron-online-open",
        t,
        colors,
        (icons::GLOBE, title.trim_end_matches('…'), ""),
        (620.0, 600.0),
        listing.then_some(t.ac_refresh),
        |ui| {
            // A sentence can come above the buttons, on two lines as they are.
            let footer_id = egui::Id::unique("vyron-online-open-footer");
            let tall = o.offers_parts(wb.now) || on_branches && o.already.is_none() && !o.working();
            let footer = ui.data(|d| d.get_temp::<f32>(footer_id));
            let footer = footer.filter(|_| tall).unwrap_or(36.0).max(36.0) + 12.0;
            let height = (ui.available_height() - footer).max(60.0);
            let by_address = on_branches || wb.online.accounts.screen == Screen::Address;
            ScrollArea::vertical()
                .id_salt("vyron-online-open-body")
                .auto_shrink([false, false])
                .max_height(height)
                .show(ui, |ui| {
                    // Room for the scroll bar.
                    ui.set_max_width(ui.available_width() - 8.0);
                    if !by_address {
                        online_accounts::body(wb, ui, (&mut o, height), &mut act, t, colors);
                        return;
                    }
                    if o.remote.is_some() {
                        branches(ui, &mut o, &mut ask, t, colors);
                    } else {
                        address(wb, ui, &mut o, &mut ask, t, colors);
                    }
                    if let Some(trouble) = &o.trouble {
                        ui.add_space(10.0);
                        let kind = o.asked_address().map_or(Kind::Other, Address::kind);
                        let text = trouble.text_at(kind, t);
                        notice(ui, icons::WARNING, colors.warning, &text, colors, |_| {});
                    }
                });
            ui.add_space(8.0);
            let shown = ui.scope(|ui| {
                if by_address || o.working() {
                    bottom(wb, ui, &mut o, &mut ask, t, colors);
                } else {
                    online_accounts::bottom(wb, ui, &mut act, t, colors);
                }
            });
            let used = shown.response.rect.height();
            ui.data_mut(|d| d.insert_temp(footer_id, used));
        },
    );
    if header.refresh && !o.working() {
        act = Some(Act::Refresh);
    }
    let ask = ask.or(act.map(Ask::Account));
    let shelf = matches!(ask, Some(Ask::Account(Act::Shelf)));
    if header.close || shelf {
        // What comes later would come as a surprise.
        o.stop();
        o.open = false;
        o.trouble = None;
        o.already = None;
        o.sign_in.text.clear();
        TokenField::Opening.empty(ctx);
        wb.online.accounts.close();
        TokenField::Account.empty(ctx);
    }
    wb.online.opening = o;
    match ask {
        Some(Ask::Branches) => wb.online_ask_branches(),
        Some(Ask::Open(light)) => wb.online_open_branch(light),
        Some(Ask::Fewer) => wb.online.opening.stop_to_choose(),
        Some(Ask::Resume) => wb.online_resume(),
        Some(Ask::Clone) => wb.online_clone(),
        Some(Ask::Again(sure)) => wb.online_again(sure),
        Some(Ask::Stop) => wb.online.opening.stop(),
        Some(Ask::BackToList) => wb.online.accounts.focus = true,
        // Nothing is asked by a window that closes.
        Some(Ask::Account(act)) if !header.close => online_accounts::run(wb, act),
        Some(Ask::Account(_)) => {}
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
    let idle = !o.working();
    let intro = if o.cloning { t.cl_help } else { t.ol_intro };
    explain(ui, intro, colors);
    ui.add_space(8.0);
    let choose = format!("{}  {}", icons::GLOBE, t.ac_choose);
    ui.horizontal(|ui| {
        if ui.add_enabled(idle, Button::new(choose)).clicked() {
            *ask = Some(Ask::Account(Act::Choose));
        }
        // An account that cannot be listed is forgotten from here too.
        if !wb.online.sites(&wb.state).is_empty()
            && ui.add_enabled(idle, Button::new(t.ac_manage)).clicked()
        {
            *ask = Some(Ask::Account(Act::Manage));
        }
    });
    explain(ui, t.ac_choose_help, colors);
    ui.add_space(12.0);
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
        o.kind = wb.online.known_kind(typed.account(), &wb.state);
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
        sign_in(wb, ui, &address, (TokenField::Opening, &mut s), t, colors);
        o.sign_in = s;
    });
    if entered && idle && o.sign_in.way(&address, &wb.online, &wb.state).is_some() {
        *ask = Some(Ask::Branches);
    }
}

/// The list of the branches.
fn branches_id() -> egui::Id {
    egui::Id::unique("vyron-online-branches")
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
            // From the list, one goes back to it as it was.
            let text = if o.from.is_some() {
                t.ac_back
            } else {
                t.ol_back
            };
            back = ui.add_enabled(idle, Button::new(text)).clicked();
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                let text = RichText::new(full_address(&remote.address)).strong();
                ui.add(egui::Label::new(text).truncate());
            });
        });
    });
    ui.add_space(8.0);
    if o.from.as_ref().is_some_and(|project| project.archived) {
        let text = t.ac_archived_note;
        notice(ui, icons::ARCHIVE, colors.info, text, colors, |_| {});
        ui.add_space(10.0);
    }
    if let Some(already) = &o.already {
        let text = fill(t.ol_already, &[&name, &already.branch]);
        notice(ui, icons::FOLDER, colors.info, &text, colors, |ui| {
            ui.add_space(4.0);
            explain(ui, t.ol_already_help, colors);
            if let Some(also) = &already.also {
                ui.add_space(6.0);
                let text = fill(t.ol_again_ignored, &[&agreed_list(also, t)]);
                let text = RichText::new(text).size(12.0).color(colors.warning);
                egui::ScrollArea::vertical()
                    .id_salt("online-again-also")
                    .max_height(120.0)
                    .show(ui, |ui| ui.add(egui::Label::new(text).wrap()));
            }
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                if chrome::primary(ui, idle, t.ol_resume.to_owned(), colors) {
                    *ask = Some(Ask::Resume);
                }
                let sure = already.also.is_some();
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
    let first = std::mem::take(&mut o.focus);
    let wanted = |find: &str| {
        let find = vyron_core::folded(find.trim());
        let has = |b: &&String| vyron_core::folded(b).contains(&find);
        // The first one of the project comes first.
        let mut list: Vec<&String> = remote.branches.iter().filter(has).collect();
        list.sort_by_key(|b| **b != remote.default);
        list
    };
    // The arrows move in the list while one types too.
    let focused = ui.memory(|m| m.focused());
    let find_id = egui::Id::unique("vyron-online-branch-find");
    let mut list = wanted(&o.find);
    let at = list.iter().position(|b| **b == o.branch);
    let mut bring = first.then_some(at).flatten();
    let mut chosen = None;
    if idle
        && focused.is_none_or(|f| f == find_id || f == branches_id())
        && let Some(to) = online_accounts::moved(ui, at, list.len(), 8)
    {
        bring = Some(to);
        chosen = list.get(to).map(|b| (*b).clone());
    }
    if remote.branches.len() > 8 {
        let field = ui.add(
            TextEdit::singleline(&mut o.find)
                .id(find_id)
                .hint_text(t.ol_branch_find)
                .desired_width(f32::INFINITY),
        );
        found = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        field.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, t.ol_branch_find));
        if first {
            field.request_focus();
        }
        if field.changed() {
            list = wanted(&o.find);
            bring = Some(0);
        }
    } else if first {
        ui.memory_mut(|m| m.request_focus(branches_id()));
    }
    ui.add_space(4.0);
    if list.is_empty() {
        explain(ui, t.ol_branch_none, colors);
    }
    // Enter takes the first one found; once more, it opens it.
    if found && idle && !list.iter().any(|b| **b == o.branch) {
        ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter));
        chosen = list.first().map(|b| (*b).clone());
    }
    let rows = Rows {
        id: branches_id(),
        label: t.ol_branch,
        count: list.len(),
        row: ROW,
        height: if o.already.is_some() { 150.0 } else { 280.0 },
        shown: bring,
    };
    ui.scope(|ui| {
        rows.show(ui, &mut o.scroll, |ui, i| {
            let Some(branch) = list.get(i) else {
                return;
            };
            let selected = **branch == o.branch;
            let name = (Role::RadioButton, branch.as_str());
            let (rect, r) = online_accounts::row(ui, ROW, name, (selected, idle), colors);
            let painter = ui.painter_at(rect);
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
            if r.clicked() && idle {
                chosen = Some((*branch).clone());
            }
        });
    });
    if let Some(branch) = chosen {
        o.branch = branch;
        o.already = None;
        o.trouble = None;
    }
    if back {
        if o.from.is_some() {
            *ask = Some(Ask::BackToList);
        }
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
        if o.offers_parts(wb.now) {
            notice(ui, icons::CLOUD, colors.info, t.oa_hint, colors, |ui| {
                ui.add_space(4.0);
                if ui.button(t.oa_hint_button).clicked() {
                    *ask = Some(Ask::Fewer);
                }
            });
            ui.add_space(6.0);
        }
        let text = o
            .asked_address()
            .map(|address| progress_text(o.progress, address, t))
            .unwrap_or_default();
        if working(ui, &text, o.stopping(), t, colors) {
            *ask = Some(Ask::Stop);
        }
        return;
    }
    if let Some(remote) = &o.remote {
        // The copy here has buttons of its own.
        if o.already.is_some() {
            return;
        }
        let (help, text) = match o.cloning {
            true => (t.cl_help, t.cl_button_named),
            false => (t.oa_choose_help, t.ol_open_button),
        };
        explain(ui, help, colors);
        ui.add_space(4.0);
        let text = fill(text, &[&remote.address.full_name(), &o.branch]);
        let ready = remote.branches.contains(&o.branch);
        // Enter opens it, unless it is for what has the keyboard.
        let entered = ready
            && ui.memory(|m| m.focused().is_none_or(|f| f == branches_id()))
            && ui.input(|i| i.key_pressed(Key::Enter));
        let line = Layout::right_to_left(Align::Center).with_main_wrap(true);
        let size = vec2(ui.available_width(), ui.spacing().interact_size.y);
        ui.allocate_ui_with_layout(size, line, |ui| {
            if chrome::primary(ui, ready, text, colors) || entered {
                *ask = Some(match o.cloning {
                    true => Ask::Clone,
                    false => Ask::Open(false),
                });
            }
            if o.cloning {
                return;
            }
            let choose = ui.add_enabled(ready, Button::new(t.oa_choose));
            if choose.on_hover_text(t.oa_choose_help).clicked() {
                *ask = Some(Ask::Open(true));
            }
            let clone = ui.add_enabled(ready, Button::new(t.cl_button));
            if clone.on_hover_text(t.cl_help).clicked() {
                *ask = Some(Ask::Clone);
            }
        });
        return;
    }
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        let ready = o
            .parsed()
            .is_ok_and(|a| o.sign_in.way(&a, &wb.online, &wb.state).is_some());
        if chrome::primary(ui, ready, t.ol_see_branches.to_owned(), colors) {
            *ask = Some(Ask::Branches);
        }
        if wb.online.has_copies() {
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                if ui
                    .button(t.command(CommandId::ShowOnlineProjects))
                    .clicked()
                {
                    *ask = Some(Ask::Account(Act::Shelf));
                }
            });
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
    let trouble = p.trouble.as_ref();
    let trouble = trouble.map(|trouble| trouble.text_at(p.address.kind(), t));
    let mut again = false;
    let past = p.history;
    let mut bringing = p
        .bringing
        .as_ref()
        .map(|b| (t.oh_past_working, b.stopping(), b.progress));
    // Asked from the list, then opened meanwhile: it is waited for.
    if let Some(acting) = wb
        .online
        .shelf
        .acting()
        .filter(|a| wb.online_open_at(&a.dir).is_some())
        && acting.can_stop()
    {
        let text = match acting.what {
            Doing::Updating => t.oh_updating,
            _ => t.oh_past_working,
        };
        bringing = Some((text, acting.stopping(), acting.progress));
    }
    let address = p.address.clone();
    let light = p.away().map_or(0, |away| away.len());
    let coming = p.download_line(t);
    let not_come = online_folders::why_not(p, t);
    let ends_undo = p.ends_undo();
    let mut parts = None;
    let special = &p.special;
    let mut apart = Vec::new();
    for (count, text) in [
        (p.large_to_download(), t.ol_special_lfs),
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
    let to_settle = p.to_settle;
    let halfway = p.halfway.filter(|_| !p.publishing.is_busy());
    let undo_asked = p.publishing.undo_asked;
    let mut finish = false;
    let mut back = false;
    let mut shelf = false;
    let mut stop = false;
    let known = p
        .unpublished
        .as_ref()
        .map(|u| (u.files.len(), u.made_here()));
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
            if let Some(halfway) = halfway {
                let text = fault_text(&Fault::Halfway(halfway), Kind::Other, t);
                let text = RichText::new(text).size(12.0).color(colors.warning);
                ui.add(egui::Label::new(text).wrap());
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    // The branch changed since: it can only go back.
                    finish = halfway == Halfway::Unfinished && ui.button(t.ol_try_again).clicked();
                    let text = if undo_asked {
                        t.ol_put_back_sure
                    } else {
                        t.ol_put_back
                    };
                    back = ui.button(text).clicked();
                });
                return;
            }
            if to_settle > 0 {
                let text = fill(t.ol_settle, &[&to_settle]);
                let text = RichText::new(text).strong().color(colors.warning);
                let r = ui.add(Button::new(text).frame(false));
                if r.on_hover_text(t.ol_settle_help).clicked() {
                    wb.queue.push(CommandId::PublishOnline);
                }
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
            if light > 0 {
                ui.add_space(6.0);
                parts = online_folders::card(
                    ui,
                    light,
                    coming,
                    not_come.as_ref(),
                    ends_undo,
                    t,
                    colors,
                );
            }
            ui.add_space(6.0);
            let pull = CommandId::GitPull;
            let text = RichText::new(format!("{ARROW_DOWN}  {}", t.ol_take_card));
            if ui
                .add(Button::new(text).wrap())
                .on_hover_text(t.ol_take_help)
                .clicked()
            {
                wb.queue.push(pull);
            }
            if let Some((text, stopping, progress)) = bringing {
                ui.add_space(4.0);
                stop = working(ui, text, stopping, t, colors);
                if let Some(progress) = progress.filter(|_| !stopping) {
                    explain(ui, &progress_text(Some(progress), &address, t), colors);
                }
            } else if past == Some(false) {
                ui.add_space(4.0);
                // It says there what it takes before it is asked.
                let text = RichText::new(format!("{}  {}…", icons::HISTORY, t.oh_past));
                let r = ui.add(Button::new(text).wrap());
                shelf = r.on_hover_text(t.oh_past_help).clicked();
            }
            if alone {
                ui.add_space(4.0);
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
    if shelf {
        // On the project open.
        wb.queue.push(CommandId::ShowOnlineProjects);
    }
    if stop {
        wb.online_stop_history();
    }
    if let Some(parts) = parts {
        online_folders::run(wb, parts);
    }
    if finish {
        wb.online_finish_taking();
    }
    if back {
        if undo_asked {
            wb.online_put_back();
        } else if let Some(p) = wb.online.project_mut() {
            p.publishing.undo_asked = true;
        }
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
    let commits = p.unpublished.as_ref().map_or(0, |u| u.made_here());
    // Nothing can be published before they are settled.
    let settle = p.to_settle > 0;
    let text = match (p.count(), commits) {
        _ if settle => fill(t.ol_settle, &[&p.to_settle]),
        (0, 0) => return,
        (0, n) => fill(t.ol_commits, &[&n]),
        (n, _) => fill(t.ol_to_publish, &[&n]),
    };
    let (icon, color, help) = if settle {
        (icons::WARNING, colors.warning, t.ol_settle_help)
    } else {
        (icons::SEND, colors.info, t.ol_card_help)
    };
    if room <= 40.0 {
        return;
    }
    let text = RichText::new(format!("{icon}  {text}"))
        .size(11.5)
        .color(color);
    let height = ui.available_height();
    let r = ui
        .allocate_ui(vec2(room * 0.6, height), |ui| {
            ui.add(Button::new(text).frame(false).truncate())
        })
        .inner
        .on_hover_text(help);
    if r.clicked() {
        wb.queue.push(CommandId::PublishOnline);
    }
}
