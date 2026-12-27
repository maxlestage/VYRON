//! The accounts, in the window that opens an online project: which site,
//! its token, the list of the projects, and the accounts to forget.

use super::online::{explain, notice, token_field, working};
use super::*;
use crate::domains::online::accounts::{Accounts, Doing, More, SITES, Screen, Site};
use crate::domains::online::words::{PURPOSE, Trouble, forge_text};
use crate::domains::online::{Opening, TokenField, host};
use egui::text::{CCursor, CCursorRange};
use egui::text_edit::TextEditState;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use vyron_forge as forge;
use vyron_git::online::Fault;
use vyron_panel::{ago, chrome};

/// The height of a project in the list: its path, and what it is about.
const ROW: f32 = 44.0;

/// What is asked in these screens.
#[derive(Clone)]
pub(super) enum Act {
    /// The projects of the account shown last, or a site to connect.
    Choose,
    ByAddress,
    /// The projects kept here, in their window.
    Shelf,
    Manage,
    OtherSite,
    /// One of the public sites.
    Take(&'static str),
    Next,
    UseToken,
    GiveAnother,
    KindChosen,
    /// The site sends to this address.
    Moved(String),
    Connect,
    BackToSite,
    LeaveToken,
    /// What is being asked is not wanted any more.
    Stop,
    /// A page, in the browser.
    Page(String),
    /// The projects of this account.
    Projects(String),
    Refresh,
    TryAgain,
    More,
    StopSearch,
    /// The branches of the project of this row.
    Project(usize),
    ReplaceToken,
    AskForget(String),
    Forget(String),
    Erase(String),
}

/// Does what was asked.
pub(super) fn run(wb: &mut Workbench, act: Act) {
    match act {
        Act::Choose => wb.online_choose_from(),
        Act::ByAddress => wb.online_by_address(),
        Act::Shelf => wb.run(CommandId::ShowOnlineProjects),
        Act::Manage => wb.online.accounts.show(Screen::Accounts),
        Act::OtherSite => wb.online_other_site(),
        Act::Take(site) => wb.online_take_site(site),
        Act::Next => wb.online_site(),
        Act::UseToken => wb.online_use_token(),
        Act::GiveAnother => wb.online_give_another(),
        Act::KindChosen => wb.online_kind(),
        Act::Moved(to) => wb.online_moved(to),
        Act::Connect => wb.online_connect(false),
        Act::BackToSite => wb.online_site_back(),
        Act::LeaveToken => wb.online_token_back(),
        Act::Stop => wb.online.accounts.stop(),
        Act::Page(page) => wb.app.open_url = Some(page),
        Act::Projects(key) => wb.online_projects(&key),
        Act::Refresh => wb.online_read_again(),
        Act::TryAgain => wb.online_try_again(),
        Act::More => wb.online_more(),
        Act::StopSearch => wb.online.accounts.list.stop(),
        Act::Project(row) => wb.online_choose(row),
        Act::ReplaceToken => wb.online_another_token(),
        Act::AskForget(key) => {
            wb.online.accounts.show(Screen::Accounts);
            wb.online.accounts.asked = Some(key);
        }
        Act::Forget(key) => {
            wb.online.accounts.asked = None;
            wb.online_forget(&key);
        }
        Act::Erase(key) => wb.online_erase(&key),
    }
}

/// The contents of a screen, in a window that shows `height` of them.
pub(super) fn body(
    wb: &mut Workbench,
    ui: &mut Ui,
    (o, height): (&mut Opening, f32),
    act: &mut Option<Act>,
    t: &'static Strings,
    colors: &Palette,
) {
    match wb.online.accounts.screen {
        // Drawn by the window itself.
        Screen::Address => {}
        Screen::Site => site(wb, ui, act, t, colors),
        Screen::Kind => kind(&mut wb.online.accounts, ui, act, t, colors),
        Screen::Token => token(wb, ui, act, t, colors),
        Screen::Projects => projects(wb, ui, (o, height), act, t, colors),
        Screen::Accounts => accounts(wb, ui, act, t, colors),
    }
}

/// The buttons under a screen, or what is being done.
pub(super) fn bottom(
    wb: &Workbench,
    ui: &mut Ui,
    act: &mut Option<Act>,
    t: &'static Strings,
    colors: &Palette,
) {
    let a = &wb.online.accounts;
    let doing = a.looking().map(|site| fill(t.ac_looking, &[&site]));
    let doing = doing.or_else(|| {
        let (site, doing) = a.connecting()?;
        Some(match doing {
            Doing::Keychain => t.ac_keychain.to_owned(),
            Doing::Server => fill(t.ac_connecting, &[&site]),
        })
    });
    if let Some(text) = doing {
        if working(ui, &text, false, t, colors) {
            *act = Some(Act::Stop);
        }
        return;
    }
    let by_address = (t.ac_by_address, Act::ByAddress);
    // Another account can be seen, or this one forgotten, whatever happens.
    let manage = (!wb.online.sites(&wb.state).is_empty()).then_some((t.ac_manage, Act::Manage));
    let mut left = Vec::new();
    let mut main = None;
    match a.screen {
        Screen::Address => {}
        Screen::Site => {
            left.push(by_address);
            left.extend(manage);
            main = Some(match &a.place {
                Some(place) => {
                    let waits = a.wait_left(place.address.account(), wb.now).is_some();
                    (t.ac_use_token, Act::UseToken, !waits)
                }
                None => (t.ac_next, Act::Next, !a.site.trim().is_empty()),
            });
        }
        Screen::Kind => {
            left.push((t.ac_back, Act::BackToSite));
            if a.chosen == Some(None) {
                main = Some((t.ac_by_address, Act::ByAddress, true));
            } else {
                left.push(by_address);
                main = Some((t.ac_next, Act::KindChosen, a.is_told()));
            }
        }
        Screen::Token => {
            left.push((t.ac_back, Act::LeaveToken));
            left.push(by_address);
            left.extend(manage);
            main = Some((t.ac_connect, Act::Connect, can_connect(a, wb.now)));
        }
        Screen::Projects => {
            left.push(by_address);
            if wb.online.has_copies() {
                left.push((t.command(CommandId::ShowOnlineProjects), Act::Shelf));
            }
        }
        Screen::Accounts => {
            if !wb.online.listed(&wb.state).is_empty() {
                left.push((t.ac_back, Act::Choose));
            }
            left.push(by_address);
            main = Some((t.ac_other, Act::OtherSite, true));
        }
    }
    ui.horizontal(|ui| {
        for (text, asked) in left {
            if ui.button(text).clicked() {
                *act = Some(asked);
            }
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if let Some((text, asked, ready)) = main
                && chrome::primary(ui, ready, text.to_owned(), colors)
            {
                *act = Some(asked);
            }
        });
    });
}

/// The title of a screen.
fn heading(ui: &mut Ui, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).size(15.0).strong()).wrap());
    ui.add_space(4.0);
}

/// Whether the token typed can be tried.
fn can_connect(a: &Accounts, now: f64) -> bool {
    let key = a.place.as_ref().map(|place| place.address.account());
    let waits = key.is_some_and(|key| a.wait_left(key, now).is_some());
    !a.token.trim().is_empty() && !waits
}

/// What went wrong while connecting. What to do about it is on the screen
/// already, but for a site that sends elsewhere.
fn went_wrong(
    ui: &mut Ui,
    trouble: &Trouble,
    wait: Option<f64>,
    act: &mut Option<Act>,
    t: &'static Strings,
    colors: &Palette,
) {
    let Some(text) = trouble_text(ui, trouble, wait, t) else {
        return;
    };
    ui.add_space(10.0);
    // Nothing is wrong yet: the rest of the address is to be written.
    let (icon, color) = match trouble {
        Trouble::Forge {
            fault: forge::Fault::NoOrganization,
            ..
        } => (icons::INFO, colors.info),
        _ => (icons::WARNING, colors.warning),
    };
    notice(ui, icon, color, &text, colors, |ui| {
        if let Trouble::Forge {
            fault: forge::Fault::Moved { to: Some(to) },
            ..
        } = trouble
        {
            ui.add_space(6.0);
            if ui.button(t.ac_use_address).clicked() {
                *act = Some(Act::Moved(to.clone()));
            }
        }
    });
}

/// The sentence of what went wrong: the time to wait as it is now, and
/// nothing once it is over.
fn trouble_text(
    ui: &Ui,
    trouble: &Trouble,
    wait: Option<f64>,
    t: &'static Strings,
) -> Option<String> {
    let Trouble::Forge {
        fault: forge::Fault::TooMany { .. },
        host,
        kind,
    } = trouble
    else {
        return Some(trouble.text(t));
    };
    let wait = Duration::from_secs_f64(wait?.max(0.0));
    // The time goes by on the screen too.
    ui.ctx().request_repaint_after(Duration::from_secs(1));
    let fault = forge::Fault::TooMany { wait };
    Some(forge_text(&fault, host, *kind, t))
}

/// Which site.
fn site(
    wb: &mut Workbench,
    ui: &mut Ui,
    act: &mut Option<Act>,
    t: &'static Strings,
    colors: &Palette,
) {
    let now = wb.now;
    let a = &mut wb.online.accounts;
    heading(ui, t.ac_site_title);
    explain(ui, t.ac_token_what, colors);
    ui.add_space(12.0);
    let label = ui.label(RichText::new(t.ac_site).strong());
    let field = ui
        .add(
            TextEdit::singleline(&mut a.site)
                .hint_text("https://…")
                .desired_width(f32::INFINITY)
                .margin(Margin::symmetric(8, 6)),
        )
        .labelled_by(label.id);
    if std::mem::take(&mut a.focus) {
        field.request_focus();
        // What is typed goes on from what is there: the name of an
        // organization, after the address of its site.
        let mut state = TextEditState::load(ui.ctx(), field.id).unwrap_or_default();
        let end = CCursor::new(a.site.chars().count());
        state.cursor.set_char_range(Some(CCursorRange::one(end)));
        state.store(ui.ctx(), field.id);
    }
    if field.changed() {
        // What was found was for another address.
        a.stop();
        a.trouble = None;
        a.place = None;
    }
    if field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && !a.site.trim().is_empty() {
        field.request_focus();
        *act = Some(match a.place {
            Some(_) => Act::UseToken,
            None => Act::Next,
        });
    }
    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        for site in SITES {
            if ui.button(*site).clicked() {
                *act = Some(Act::Take(site));
            }
        }
    });
    ui.add_space(6.0);
    explain(ui, t.ac_site_help, colors);
    let mut wait = None;
    if let Some(place) = &a.place {
        wait = a.wait_left(place.address.account(), now);
        if a.connecting().is_none() && a.trouble.is_none() {
            ui.add_space(10.0);
            let text = fill(t.ac_has_token, &[&place.name()]);
            notice(ui, icons::KEY, colors.info, &text, colors, |ui| {
                ui.add_space(6.0);
                if ui.button(t.ol_token_other).clicked() {
                    *act = Some(Act::GiveAnother);
                }
            });
        }
    }
    if let Some(trouble) = &a.trouble {
        went_wrong(ui, trouble, wait, act, t, colors);
        // The sentence says to give the token again.
        if *trouble == Trouble::Locked {
            ui.add_space(6.0);
            if ui.button(t.ol_token_other).clicked() {
                *act = Some(Act::GiveAnother);
            }
        }
    }
}

/// The software of a server that does not tell it.
fn kind(
    a: &mut Accounts,
    ui: &mut Ui,
    act: &mut Option<Act>,
    t: &'static Strings,
    colors: &Palette,
) {
    let Some(place) = &a.place else {
        return;
    };
    heading(ui, &fill(t.ac_unknown, &[&host(place.address.account())]));
    explain(ui, t.ac_unknown_help, colors);
    ui.add_space(10.0);
    // One that is a site alone is known by its name: it is not this server.
    let kinds = forge::Kind::ALL.into_iter().filter(|k| !k.is_one_site());
    let names = kinds.map(|kind| {
        let name = match kind {
            forge::Kind::GitHub
            | forge::Kind::GitLab
            | forge::Kind::Bitbucket
            | forge::Kind::BitbucketServer => kind.name(),
            forge::Kind::Gitea => t.ol_gitea,
            // The one of the cloud is known by its name.
            forge::Kind::Azure => "Azure DevOps Server",
        };
        (Some(kind), name)
    });
    for (kind, name) in names.chain([(None, t.ol_server_other)]) {
        let r = ui.radio(a.chosen == Some(kind), name);
        // The one that is chosen already, or the first.
        if a.focus && a.chosen.is_none_or(|chosen| chosen == kind) {
            a.focus = false;
            r.request_focus();
        }
        if r.clicked() {
            a.choose(kind);
        }
        ui.add_space(2.0);
        // Once it is chosen, Enter goes on.
        if r.has_focus()
            && a.chosen == Some(kind)
            && a.is_told()
            && ui.input(|i| i.key_pressed(Key::Enter))
        {
            // The Enter that chooses it is not the one that goes on.
            if !r.clicked() {
                *act = Some(Act::KindChosen);
            }
        }
    }
    if a.chosen == Some(None) {
        ui.add_space(8.0);
        notice(
            ui,
            icons::INFO,
            colors.info,
            t.ac_not_listed,
            colors,
            |_| {},
        );
    } else if let Some(server) = &mut a.server {
        let (label, help) = match a.chosen {
            Some(Some(forge::Kind::Azure)) => (t.ac_collection, t.ac_collection_help),
            _ => (t.ac_server_at, t.ac_server_at_help),
        };
        ui.add_space(8.0);
        let label = ui.label(RichText::new(label).strong());
        let field = ui
            .add(
                TextEdit::singleline(server)
                    .desired_width(f32::INFINITY)
                    .margin(Margin::symmetric(8, 6)),
            )
            .labelled_by(label.id);
        if field.changed() {
            a.trouble = None;
        }
        if field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && a.is_told() {
            *act = Some(Act::KindChosen);
        }
        explain(ui, help, colors);
    }
    if let Some(trouble) = &a.trouble {
        went_wrong(ui, trouble, None, act, t, colors);
    }
}

/// The token of an account, in three steps.
fn token(
    wb: &mut Workbench,
    ui: &mut Ui,
    act: &mut Option<Act>,
    t: &'static Strings,
    colors: &Palette,
) {
    let now = wb.now;
    let Some(place) = wb.online.accounts.place.clone() else {
        return;
    };
    let Some(kind) = place.kind else {
        return;
    };
    let key = place.address.account();
    let connected = wb.online.account(key, &wb.state);
    let known = wb.online.known_token(key, &wb.state).is_some();
    let site = place.name();
    let a = &mut wb.online.accounts;
    heading(ui, &fill(t.ac_token_title, &[&site]));
    if a.lacks {
        notice(
            ui,
            icons::WARNING,
            colors.warning,
            t.ac_cannot_list,
            colors,
            |_| {},
        );
    } else if known {
        let text = match &connected {
            Some(account) => fill(t.ac_replaces, &[&site, &account.login]),
            None => fill(t.ac_replaces_token, &[&site]),
        };
        explain(ui, &text, colors);
    } else {
        explain(ui, t.ac_token_what, colors);
    }
    // No real account was tried yet, on any site: only the servers of the
    // tests. A site leaves this notice once a trial of it is written in the
    // journal of the roadmap.
    let public = kind.is_one_site() || forge::Kind::known(&place.address).is_some();
    let untried = if public {
        t.ac_untried.to_owned()
    } else {
        let software = match kind {
            forge::Kind::Gitea => t.ol_gitea,
            _ => kind.name(),
        };
        fill(t.ac_untried_server, &[&software])
    };
    ui.add_space(8.0);
    notice(ui, icons::INFO, colors.info, &untried, colors, |_| {});

    let page = forge::token_page(kind, &place.address, PURPOSE);
    ui.add_space(12.0);
    ui.label(t.ac_step_page);
    ui.add_space(4.0);
    ui.indent("vyron-online-step-page", |ui| {
        let text = format!("{}  {}", icons::GLOBE, t.ac_open_page);
        if ui.button(text).clicked() {
            *act = Some(Act::Page(page.address.clone()));
        }
        // Without a browser here, it is opened on another computer.
        let text = RichText::new(&page.address)
            .size(11.0)
            .color(colors.text_muted);
        ui.add(egui::Label::new(text).truncate().selectable(true));
        match kind {
            forge::Kind::Bitbucket => explain(ui, t.ac_step_bitbucket, colors),
            forge::Kind::Azure => explain(ui, t.ac_step_azure, colors),
            forge::Kind::BitbucketServer => explain(ui, t.ac_step_bitbucket_server, colors),
            _ => {}
        }
    });

    ui.add_space(8.0);
    let step = if page.ticked {
        t.ac_step_ticked
    } else {
        t.ac_step_tick
    };
    ui.label(step);
    ui.indent("vyron-online-step-rights", |ui| {
        for right in page.boxes {
            let text = format!("{}  {right}", icons::CHECK);
            ui.label(RichText::new(text).strong());
        }
        if kind == forge::Kind::GitHub {
            explain(ui, t.ac_step_github, colors);
        }
        explain(ui, t.ac_step_date, colors);
    });

    ui.add_space(8.0);
    ui.label(t.ac_step_paste);
    ui.add_space(4.0);
    ui.indent("vyron-online-step-paste", |ui| {
        let field = token_field(ui, TokenField::Account, &mut a.token, t);
        if std::mem::take(&mut a.focus) {
            field.request_focus();
        }
        if field.changed() && !a.token.is_empty() {
            a.trouble = None;
        }
        if field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && can_connect(a, now) {
            *act = Some(Act::Connect);
            field.request_focus();
        }
        ui.add_space(2.0);
        let mut keep = !a.forget;
        if ui.checkbox(&mut keep, t.ol_keep).changed() {
            a.forget = !keep;
        }
        if a.forget {
            explain(ui, t.ol_keep_not, colors);
        }
    });
    if let Some(trouble) = &a.trouble {
        let wait = a.wait_left(key, now);
        went_wrong(ui, trouble, wait, act, t, colors);
        if ui.ctx().data(|d| d.get_temp(seen_id())) != Some(trouble.text(t)) {
            // It is under the steps: it is not left out of sight.
            ui.scroll_to_cursor(Some(Align::BOTTOM));
            ui.ctx()
                .data_mut(|d| d.insert_temp(seen_id(), trouble.text(t)));
        }
    } else {
        ui.ctx().data_mut(|d| d.remove::<String>(seen_id()));
    }
}

/// Where what was scrolled to last is kept.
fn seen_id() -> egui::Id {
    egui::Id::unique("vyron-online-token-trouble-seen")
}

/// A list of `count` rows that is one stop for Tab. The rows are drawn when
/// they are seen only. `scroll` is where it is, and `shown` a row to bring
/// into view.
pub(super) struct Rows<'a> {
    pub id: egui::Id,
    /// What a screen reader calls it.
    pub label: &'a str,
    pub count: usize,
    pub row: f32,
    pub height: f32,
    pub shown: Option<usize>,
}

impl Rows<'_> {
    pub(super) fn show(self, ui: &mut Ui, scroll: &mut f32, mut row: impl FnMut(&mut Ui, usize)) {
        ui.spacing_mut().item_spacing.y = 2.0;
        let step = self.row + ui.spacing().item_spacing.y;
        // Not over what is under a short list: it is framed when it has the
        // keyboard.
        let height = self.height.min(self.count.max(1) as f32 * step);
        if let Some(shown) = self.shown {
            let top = shown as f32 * step;
            let lowest = top + self.row - height;
            *scroll = scroll.clamp(lowest.min(top), top).max(0.0);
        }
        let seen = ScrollArea::vertical()
            .id_salt(self.id)
            .max_height(height)
            .min_scrolled_height(height.min(self.row * 2.0))
            .auto_shrink([false, true])
            .vertical_scroll_offset(*scroll)
            .show_rows(ui, self.row, self.count, |ui, range| {
                range.for_each(|i| row(ui, i));
            });
        *scroll = seen.state.clamped_offset().y;
        let r = ui.interact(seen.inner_rect, self.id, Sense::focusable_noninteractive());
        r.widget_info(|| WidgetInfo::labeled(Role::ListBox, true, self.label));
        if r.has_focus() {
            // The arrows move in it, and do not leave it.
            let filter = egui::EventFilter {
                vertical_arrows: true,
                ..egui::EventFilter::default()
            };
            ui.memory_mut(|m| m.set_focus_lock_filter(self.id, filter));
            vyron_panel::chrome::shows_keyboard(ui.ctx(), self.id);
            ui.painter().rect_stroke(
                seen.inner_rect,
                6.0,
                // Seen on a light theme too, and as on a button.
                ui.visuals().widgets.active.bg_stroke,
                egui::StrokeKind::Inside,
            );
        }
    }
}

/// The row the arrows and the pages lead to, among `count`, when one of
/// these keys was pressed: the first one to begin with, when none is chosen.
/// The field above does not see the key.
pub(super) fn moved(ui: &Ui, from: Option<usize>, count: usize, page: usize) -> Option<usize> {
    let none = egui::Modifiers::NONE;
    let last = count.checked_sub(1)?;
    ui.input_mut(|i| {
        let mut pressed = false;
        let mut keys = |key| {
            let times = i.count_and_consume_key(none, key);
            pressed |= times > 0;
            times
        };
        let down = keys(Key::ArrowDown) + keys(Key::PageDown) * page;
        // From above the list, the first step leads to its first row.
        let to = from.map_or(down.saturating_sub(1), |from| from + down);
        let to = to
            .min(last)
            .saturating_sub(keys(Key::ArrowUp) + keys(Key::PageUp) * page);
        pressed.then_some(to)
    })
}

/// The field that searches the projects.
fn find_id() -> egui::Id {
    egui::Id::unique("vyron-online-projects-find")
}

/// Empties the search on Escape, before the window takes the key to close.
pub(super) fn escape(wb: &mut Workbench, ctx: &egui::Context) {
    let list = &mut wb.online.accounts.list;
    if wb.online.accounts.screen == Screen::Projects
        && !list.find.is_empty()
        && !egui::Popup::is_any_open(ctx)
        && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape))
    {
        list.find.clear();
        list.typed(wb.now);
        wb.online.opening.trouble = None;
        wb.online.accounts.focus = true;
    }
}

/// The projects of an account.
fn projects(
    wb: &mut Workbench,
    ui: &mut Ui,
    (o, height): (&mut Opening, f32),
    act: &mut Option<Act>,
    t: &'static Strings,
    colors: &Palette,
) {
    let top = ui.cursor().top();
    let now = wb.now;
    let accounts = wb.online.listed(&wb.state);
    let a = &mut wb.online.accounts;
    let shown = |key: &str| a.list.key.as_deref() == Some(key);
    let Some(account) = accounts.iter().find(|x| shown(&x.key)) else {
        return;
    };
    let idle = !o.working();
    let wait = a.wait_left(&account.key, now);
    // Before the list draws: it would close, then leave the key to the rest.
    let popup = egui::Popup::is_any_open(ui.ctx());

    ui.horizontal(|ui| {
        ui.label(RichText::new(icons::GLOBE).color(colors.accent));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.add_enabled(idle, Button::new(t.ac_manage)).clicked() {
                *act = Some(Act::Manage);
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                if accounts.len() < 2 {
                    let name = RichText::new(account.name()).strong();
                    ui.add(egui::Label::new(name).truncate());
                    return;
                }
                let r = ui
                    .add_enabled_ui(idle, |ui| {
                        egui::ComboBox::from_id_salt("vyron-online-account")
                            .selected_text(account.name())
                            .width(ui.available_width().min(300.0))
                            .truncate()
                            .show_ui(ui, |ui| {
                                for other in &accounts {
                                    let this = other.key == account.key;
                                    if ui.selectable_label(this, other.name()).clicked() && !this {
                                        *act = Some(Act::Projects(other.key.clone()));
                                    }
                                }
                            })
                            .response
                    })
                    .inner;
                let name = account.name();
                r.widget_info(|| {
                    let label = format!("{}: {name}", t.ac_account);
                    WidgetInfo::labeled(Role::ComboBox, idle, label)
                });
            });
        });
    });
    ui.add_space(6.0);

    // The keys of the list serve while one types.
    let list_id = egui::Id::unique("vyron-online-projects");
    let focused = ui.memory(|m| m.focused());
    let first = std::mem::take(&mut a.focus);
    let keys = idle && !popup && !first && focused.is_none_or(|f| f == find_id() || f == list_id);
    let mut count = a.list.len();
    let mut more = a.list.more().filter(|_| a.list.is_read());
    let per_page = ((height - 160.0) / ROW).max(1.0) as usize;
    let mut bring = None;
    if keys
        && let Some(to) = moved(
            ui,
            Some(a.list.selected),
            count + usize::from(more.is_some()),
            per_page,
        )
    {
        a.list.selected = to;
        bring = Some(to);
    }
    let filter = egui::EventFilter {
        horizontal_arrows: true,
        vertical_arrows: true,
        // Escape empties the words first.
        escape: !a.list.find.is_empty(),
        ..egui::EventFilter::default()
    };
    let field = ui.add_enabled(
        idle,
        TextEdit::singleline(&mut a.list.find)
            .id(find_id())
            .event_filter(filter)
            .hint_text(t.ac_find)
            .desired_width(f32::INFINITY)
            .margin(Margin::symmetric(8, 6)),
    );
    field.widget_info(|| WidgetInfo::labeled(Role::TextInput, idle, t.ac_find));
    if first {
        field.request_focus();
        bring = Some(a.list.selected);
    }
    if field.changed() {
        a.list.typed(now);
        o.trouble = None;
        count = a.list.len();
        more = a.list.more().filter(|_| a.list.is_read());
        bring = Some(0);
    }
    let last = count + usize::from(more.is_some());
    a.list.selected = a.list.selected.min(last.saturating_sub(1));
    let enter = ui.input(|i| i.key_pressed(Key::Enter));
    let entered = enter && field.lost_focus();
    if entered {
        field.request_focus();
    }
    let reading = a.list.reading();
    // The server said when it can be asked again.
    let can_read = reading.is_none() && wait.is_none();
    if keys && enter && (entered || focused != Some(find_id())) {
        if a.list.selected < count {
            *act = Some(Act::Project(a.list.selected));
        } else if more.is_some() && can_read {
            *act = Some(Act::More);
        }
    }

    ui.add_space(4.0);
    if count > 0 {
        explain(ui, t.ac_pick, colors);
    } else if a.list.is_read() && reading.is_none() {
        let words = a.list.words();
        let text = match more {
            _ if words.is_empty() && more.is_none() => Some(t.ac_none.to_owned()),
            _ if words.is_empty() => None,
            Some(_) => Some(fill(t.ac_none_yet, &[&words])),
            None => Some(fill(t.ac_none_found, &[&words])),
        };
        if let Some(text) = text {
            ui.add(egui::Label::new(RichText::new(text).color(colors.text)).wrap());
        }
    }
    ui.add_space(4.0);
    // What is under the list says how much is left for it.
    let tail_id = list_id.with("tail");
    let tail = ui.data(|d| d.get_temp::<f32>(tail_id)).unwrap_or(0.0);
    if last > 0 {
        let used = ui.cursor().top() - top;
        let rows = Rows {
            id: list_id,
            label: t.ac_find,
            count: last,
            row: ROW,
            height: (height - used - tail - 6.0).max(ROW * 2.5),
            shown: bring,
        };
        let secs = SystemTime::now().duration_since(UNIX_EPOCH);
        let secs = secs.map_or(0, |d| d.as_secs() as i64);
        let mut scroll = a.list.scroll;
        let list = &a.list;
        ui.scope(|ui| {
            rows.show(ui, &mut scroll, |ui, i| {
                let selected = i == list.selected;
                if let Some(p) = list.project(i).filter(|_| i < count) {
                    if project_row(ui, p, (selected, idle, secs), t, colors) {
                        *act = Some(Act::Project(i));
                    }
                    return;
                }
                let text = match (reading, more) {
                    (Some(More::List), _) => t.ac_loading,
                    (Some(More::Search), _) => t.ac_searching,
                    (None, Some(More::Search)) => t.ac_more_find,
                    (None, _) => t.ac_more,
                };
                if more_row(ui, text, (selected, idle && can_read), colors) {
                    *act = Some(Act::More);
                }
            });
        });
        a.list.scroll = scroll;
    }
    let bottom = ui.cursor().top();

    // What is being read, when the last row does not say it.
    if let Some(reading) = reading {
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            crate::spinner::spinner(ui);
            let text = match (a.list.doing(), reading) {
                _ if a.list.stopping() => t.ol_stopping,
                (Doing::Keychain, _) => t.ac_keychain,
                (Doing::Server, More::List) => t.ac_loading,
                (Doing::Server, More::Search) => t.ac_searching,
            };
            ui.label(text);
            if reading == More::Search && a.list.is_slow(now) && !a.list.stopping() {
                explain(ui, t.ac_slow, colors);
                if ui.button(t.ac_stop).clicked() {
                    *act = Some(Act::StopSearch);
                }
            }
        });
        // A search says why it is long after a while.
        ui.ctx().request_repaint_after(Duration::from_secs(1));
    }
    let trouble = o.trouble.as_ref().or(a.list.trouble.as_ref());
    if let Some(trouble) = trouble {
        list_trouble(ui, trouble, (wait, &account.key), act, t, colors);
    }
    if a.list.is_read() && trouble.is_none() {
        let mut said = Vec::new();
        // A token that says what it may do sees all the projects.
        let rights = a.list.rights.as_ref();
        let chosen = rights.is_none_or(|rights| rights.list == forge::May::Unsaid);
        if a.list.is_incomplete() {
            said.push(t.ac_incomplete);
        } else if account.kind == forge::Kind::GitHub && more.is_none() && chosen {
            said.push(t.ac_github_missing);
        }
        match account.kind {
            forge::Kind::Bitbucket => said.push(t.ac_order_workspace),
            forge::Kind::Azure if count > 0 => said.push(t.ac_order_name),
            forge::Kind::BitbucketServer if count > 0 => said.push(t.ac_order_server),
            _ => {}
        }
        if let Some(rights) = rights {
            if rights.list == forge::May::PublicOnly {
                said.push(t.ac_public_only);
            }
            if rights.publish == forge::May::No {
                said.push(t.ac_read_only);
            }
        }
        for text in said {
            ui.add_space(4.0);
            explain(ui, text, colors);
        }
    }
    let under = ui.min_rect().bottom().max(bottom) - bottom;
    if (under - tail).abs() > 0.5 {
        ui.data_mut(|d| d.insert_temp(tail_id, under));
        ui.ctx().request_repaint();
    }
}

/// What went wrong with the list or with a project of it, and what helps.
fn list_trouble(
    ui: &mut Ui,
    trouble: &Trouble,
    (wait, key): (Option<f64>, &str),
    act: &mut Option<Act>,
    t: &'static Strings,
    colors: &Palette,
) {
    use forge::Fault as F;
    ui.add_space(6.0);
    let Some(text) = trouble_text(ui, trouble, wait, t) else {
        // It can be asked again.
        if ui.button(t.ol_try_again).clicked() {
            *act = Some(Act::TryAgain);
        }
        return;
    };
    let mut buttons = Vec::new();
    match trouble {
        Trouble::Forge { fault, .. } => match fault {
            F::BadToken => {
                buttons.push((t.ol_token_other, Act::ReplaceToken));
                buttons.push((t.ac_forget, Act::AskForget(key.to_owned())));
            }
            F::MissingRight { .. } => buttons.push((t.ol_token_other, Act::ReplaceToken)),
            F::KeptOut => {
                buttons.push((t.ol_try_again, Act::TryAgain));
                buttons.push((t.ol_token_other, Act::ReplaceToken));
            }
            F::Moved { to: Some(to) } => {
                buttons.push((t.ac_use_address, Act::Moved(to.clone())));
            }
            _ => buttons.push((t.ol_try_again, Act::TryAgain)),
        },
        Trouble::Git(_) | Trouble::Fault(Fault::SignIn | Fault::Forbidden) => {
            buttons.push((t.ol_token_other, Act::ReplaceToken));
        }
        Trouble::Gone(..) => buttons.push((t.ac_refresh, Act::Refresh)),
        Trouble::Locked => {
            buttons.push((t.ol_try_again, Act::TryAgain));
            buttons.push((t.ol_token_other, Act::ReplaceToken));
        }
        Trouble::NoKeychain | Trouble::Forgotten | Trouble::BadToken => {
            buttons.push((t.ol_token_other, Act::ReplaceToken));
        }
        Trouble::Lost => buttons.push((t.ol_try_again, Act::TryAgain)),
        _ => {}
    }
    notice(ui, icons::WARNING, colors.warning, &text, colors, |ui| {
        if buttons.is_empty() {
            return;
        }
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            for (text, asked) in buttons {
                // Nothing is asked before the server said.
                let ready = !matches!(asked, Act::TryAgain) || wait.is_none();
                if ui.add_enabled(ready, Button::new(text)).clicked() {
                    *act = Some(asked);
                }
            }
        });
    });
}

/// Draws a row, chosen or not; says where it is and whether it was clicked.
/// It does not take the keyboard: the list has it.
pub(super) fn row(
    ui: &mut Ui,
    height: f32,
    (role, name): (Role, &str),
    (selected, idle): (bool, bool),
    colors: &Palette,
) -> (egui::Rect, egui::Response) {
    let size = vec2(ui.available_width(), height);
    let (rect, r) = ui.allocate_exact_size(size, Sense::CLICK);
    r.widget_info(|| WidgetInfo::selected(role, idle, selected, name));
    let fill = if selected {
        mix(colors.surface, colors.accent, 0.18)
    } else if r.hovered() && idle {
        mix(colors.surface, colors.text, 0.06)
    } else {
        Color32::TRANSPARENT
    };
    ui.painter_at(rect).rect_filled(rect, 6.0, fill);
    let cursor = if idle {
        egui::CursorIcon::PointingHand
    } else {
        egui::CursorIcon::Default
    };
    (rect, r.on_hover_cursor(cursor))
}

/// A project: its path, what it is, how long ago it changed, and what it is
/// about. Says whether it was clicked.
fn project_row(
    ui: &mut Ui,
    p: &forge::Project,
    (selected, idle, secs): (bool, bool, i64),
    t: &'static Strings,
    colors: &Palette,
) -> bool {
    let empty = p.files == forge::Files::Empty;
    let closed = p.files == forge::Files::Closed;
    let disabled = p.files == forge::Files::Disabled;
    let marks = [
        (
            p.visibility == forge::Visibility::Private,
            t.ac_private,
            colors.info,
        ),
        (
            p.visibility == forge::Visibility::Internal,
            t.ac_internal,
            colors.info,
        ),
        (p.archived, t.ac_archived, colors.warning),
        (empty, t.ac_empty, colors.text_muted),
        (closed, t.ac_closed, colors.text_muted),
        (disabled, t.ac_disabled, colors.text_muted),
    ];
    let marks: Vec<_> = marks.iter().filter(|(on, ..)| *on).collect();
    let mut name = p.path.clone();
    for (_, text, _) in &marks {
        name = format!("{name}, {text}");
    }
    let (rect, r) = row(
        ui,
        ROW,
        (Role::RadioButton, &name),
        (selected, idle),
        colors,
    );
    if !ui.is_rect_visible(rect) {
        return false;
    }
    let painter = ui.painter_at(rect);
    let small = FontId::proportional(11.0);
    let about = p.description.as_deref().filter(|d| !d.is_empty());
    // A name without a line under it is in the middle of its row.
    let line = match about {
        Some(_) => rect.top() + 14.0,
        None => rect.center().y,
    };
    let mut right = rect.right() - 10.0;
    if let Some(updated) = p.updated {
        let text = ago(t, secs.saturating_sub(updated));
        let drawn = painter.text(
            pos2(right, line),
            Align2::RIGHT_CENTER,
            text,
            small.clone(),
            colors.text_muted,
        );
        right = drawn.left() - 8.0;
    }
    for (_, text, color) in marks.into_iter().rev() {
        let text = painter.layout_no_wrap((*text).to_owned(), small.clone(), *color);
        let size = text.size() + vec2(12.0, 4.0);
        let chip = egui::Rect::from_min_size(pos2(right - size.x, line - size.y / 2.0), size);
        painter.rect_filled(chip, 6.0, mix(colors.surface, *color, 0.18));
        painter.galley(chip.min + vec2(6.0, 2.0), text, *color);
        right = chip.left() - 6.0;
    }
    let left = rect.left() + 10.0;
    let color = if empty || closed || disabled {
        colors.text_muted
    } else {
        colors.text
    };
    let path = shortened(&painter, &p.path, (right - left - 6.0).max(40.0), color);
    let whole = path.text() == p.path;
    painter.galley(pos2(left, line - path.size().y / 2.0), path, color);
    if let Some(about) = about {
        let about = about.lines().next().unwrap_or_default().to_owned();
        let mut job = egui::text::LayoutJob::simple_singleline(
            about,
            FontId::proportional(12.0),
            colors.text_muted,
        );
        job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 20.0);
        let about = painter.layout_job(job);
        let at = pos2(left, rect.top() + 31.0 - about.size().y / 2.0);
        painter.galley(at, about, colors.text_muted);
    }
    let r = if whole { r } else { r.on_hover_text(&p.path) };
    r.clicked() && idle
}

/// The path in this width: the groups go first, the name of the project
/// stays.
fn shortened(painter: &egui::Painter, path: &str, width: f32, color: Color32) -> Arc<egui::Galley> {
    let font = FontId::proportional(14.0);
    let mut text = path.to_owned();
    let mut rest = path;
    loop {
        let galley = painter.layout_no_wrap(text.clone(), font.clone(), color);
        if galley.size().x <= width {
            return galley;
        }
        let Some((_, after)) = rest.split_once('/') else {
            let mut job = egui::text::LayoutJob::simple_singleline(text, font, color);
            job.wrap = egui::text::TextWrapping::truncate_at_width(width);
            return painter.layout_job(job);
        };
        rest = after;
        text = format!("…/{rest}");
    }
}

/// The last row, that reads more. Says whether it was clicked.
fn more_row(ui: &mut Ui, text: &str, (selected, ready): (bool, bool), colors: &Palette) -> bool {
    let (rect, r) = row(ui, ROW, (Role::Button, text), (selected, ready), colors);
    let color = if ready {
        colors.accent
    } else {
        colors.text_muted
    };
    let font = FontId::proportional(13.0);
    let center = Align2::CENTER_CENTER;
    ui.painter_at(rect)
        .text(rect.center(), center, text, font, color);
    r.clicked() && ready
}

/// The accounts, to see their projects or to forget them.
fn accounts(
    wb: &mut Workbench,
    ui: &mut Ui,
    act: &mut Option<Act>,
    t: &'static Strings,
    colors: &Palette,
) {
    let sites = wb.online.sites(&wb.state);
    let keychain = wb.config.keys.in_keychain();
    let a = &mut wb.online.accounts;
    let mut focus = std::mem::take(&mut a.focus);
    heading(ui, t.ac_accounts);
    if let Some(said) = &a.said {
        notice(ui, icons::CHECK, colors.success, said, colors, |_| {});
        ui.add_space(8.0);
    }
    for site in &sites {
        // The one asked about has the keyboard, else the first.
        let here = a.asked.as_ref().is_none_or(|asked| *asked == site.key);
        let mut none = false;
        let focus = if here { &mut focus } else { &mut none };
        account(ui, (a, focus), site, keychain, act, t, colors);
        ui.add_space(8.0);
    }
}

/// A site in the list of the accounts.
fn account(
    ui: &mut Ui,
    (a, focus): (&mut Accounts, &mut bool),
    site: &Site,
    keychain: bool,
    act: &mut Option<Act>,
    t: &'static Strings,
    colors: &Palette,
) {
    let name = host(&site.key).to_owned();
    let asked = a.asked.as_deref() == Some(&site.key);
    let link = |ui: &mut Ui, act: &mut Option<Act>| {
        if let Some(page) = &site.page
            && ui.link(t.ac_site_tokens).clicked()
        {
            *act = Some(Act::Page(page.clone()));
        }
    };
    let card = Frame::new()
        .fill(colors.surface_alt)
        .stroke(Stroke::new(1.0, colors.border))
        .corner_radius(8)
        .inner_margin(Margin::same(10));
    card.show(ui, |ui| {
        ui.set_width(ui.available_width());
        let title = site
            .account
            .as_ref()
            .map_or_else(|| name.clone(), |a| a.name());
        ui.add(egui::Label::new(RichText::new(title).strong()).truncate());
        if site.used {
            let place = if site.kept {
                t.ac_in_keychain
            } else {
                t.ac_in_memory
            };
            let text = if site.account.is_none() {
                format!("{} · {place}", t.ac_bare)
            } else {
                place.to_owned()
            };
            explain(ui, &text, colors);
        }
        if asked {
            ui.add_space(6.0);
            let text = fill(t.ac_forget_ask, &[&name]);
            ui.add(egui::Label::new(text).wrap());
            link(ui, act);
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                let text = RichText::new(t.ac_forget).color(colors.error);
                if ui.button(text).clicked() {
                    *act = Some(Act::Forget(site.key.clone()));
                }
                let r = ui.button(t.cancel);
                if std::mem::take(focus) {
                    r.request_focus();
                }
                if r.clicked() {
                    a.asked = None;
                    a.focus = true;
                }
            });
        } else if site.used {
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                if site.lists {
                    let r = ui.button(t.ac_see);
                    if std::mem::take(focus) {
                        r.request_focus();
                    }
                    if r.clicked() {
                        *act = Some(Act::Projects(site.key.clone()));
                    }
                }
                let r = ui.button(t.ac_forget);
                if std::mem::take(focus) {
                    r.request_focus();
                }
                if r.clicked() {
                    a.asked = Some(site.key.clone());
                    a.said = None;
                    a.focus = true;
                }
            });
        }
        if !site.left {
            return;
        }
        ui.add_space(6.0);
        if site.writing {
            ui.horizontal(|ui| {
                crate::spinner::spinner(ui);
                explain(ui, t.ac_forgetting, colors);
            });
            return;
        }
        let text = if keychain {
            t.ac_refused
        } else {
            t.ac_refused_none
        };
        let text = fill(text, &[&name]);
        notice(ui, icons::WARNING, colors.warning, &text, colors, |ui| {
            ui.add_space(6.0);
            link(ui, act);
            // Without a keychain, only the next start of VYRON helps.
            if keychain && ui.button(t.ol_try_again).clicked() {
                *act = Some(Act::Erase(site.key.clone()));
            }
        });
    });
}
