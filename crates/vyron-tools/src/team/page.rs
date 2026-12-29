//! The window of Team.

use super::files::Act;
use super::jobs;
use super::{Doing, Talk, TeamState, trouble_text};
use egui::{Frame, Margin, RichText, ScrollArea, Stroke, Ui};
use vyron_collaboration::wire::{Mine, Person, Role};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::paths::name_of;
use vyron_panel::host::Host;
use vyron_panel::icons;
use vyron_panel::look::{Palette, mix};
use vyron_panel::modal::{self, chip};
use vyron_platform_core::WorkspaceId;

/// What is asked in the window, done once it is drawn.
enum Ask {
    /// Something of the server.
    Do(Doing),
    /// The same, once the person says yes.
    Question(Option<Doing>),
    /// The project is this workspace; none: it is not shared any more.
    Share(Option<WorkspaceId>),
    /// The others see the file looked at, or not.
    ShowFile(bool),
    /// Their console shows what goes on here, or not.
    ShowWork(bool),
    /// Something of the files of the project.
    Files(Act),
    /// Something of the workers.
    Jobs(jobs::Act),
}

/// The window; whether it was closed.
pub(super) fn window(
    me: &mut TeamState,
    host: &mut dyn Host,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) -> bool {
    if !me.open {
        return false;
    }
    let mut ask = None;
    let remote = host.git_repo().and_then(|repo| repo.remote_url("origin"));
    let project = host.root().map(|root| name_of(&root));
    let subtitle = me.place.as_ref().map_or("", |place| place.called.as_str());
    let subtitle = subtitle.to_owned();
    let state = &mut *me;
    let header = modal::show(
        ctx,
        "vyron-team",
        t,
        colors,
        (icons::PEOPLE, t.eq_title, &subtitle),
        (860.0, 680.0),
        state.place.is_some().then_some(t.pw_refresh),
        |ui| {
            if let Some(trouble) = &state.trouble {
                ui.label(RichText::new(trouble).size(12.5).color(colors.warning));
            }
            if state.place.is_none() {
                join(ui, state, &mut ask, t, colors);
                return;
            }
            talk(ui, state, t, colors);
            console(ui, state, t, colors);
            ScrollArea::vertical()
                .id_salt("vyron-team-all")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if let Some(project) = &project {
                        here(ui, state, project, remote.as_deref(), &mut ask, t, colors);
                        if state.workspace().is_some() {
                            title(ui, t.eq_files);
                            let writes = state.writes();
                            card(ui, colors, |ui| {
                                if let Some(act) = state.files.show(ui, writes, t, colors) {
                                    ask = Some(Ask::Files(act));
                                }
                            });
                            title(ui, t.jo_title);
                            card(ui, colors, |ui| {
                                let known = state.workspace().and_then(|one| one.remote.as_deref());
                                if let Some(act) = state.jobs.show(ui, (writes, known), t, colors) {
                                    ask = Some(Ask::Jobs(act));
                                }
                            });
                        }
                    }
                    teams(ui, state, &mut ask, t, colors);
                    computers(ui, state, &mut ask, t, colors);
                });
        },
    );
    if header.refresh {
        me.read(host);
        me.files.changed();
        me.jobs.changed();
    }
    if header.close {
        me.open = false;
        me.invitation = None;
        me.code = None;
        me.question = None;
    }
    match ask {
        Some(Ask::Do(doing)) => me.ask(host, doing),
        Some(Ask::Question(question)) => me.question = question,
        Some(Ask::Share(workspace)) => me.share(host, workspace),
        Some(Ask::ShowFile(shows)) => me.show_file(host, shows),
        Some(Ask::ShowWork(shows)) => me.show_work(host, shows),
        Some(Ask::Jobs(act)) => {
            if let (Some(client), Some((_, workspace))) = (&me.client, &me.project) {
                me.jobs.ask(host, client, *workspace, act);
            }
        }
        Some(Ask::Files(act)) => {
            if let (Some(client), Some((_, workspace))) = (&me.client, &me.project) {
                me.files.ask(host, client, *workspace, act);
            }
        }
        None => {}
    }
    header.close
}

fn muted(ui: &mut Ui, text: &str, colors: &Palette) {
    ui.label(RichText::new(text).size(12.0).color(colors.text_muted));
}

fn title(ui: &mut Ui, text: &str) {
    ui.add_space(8.0);
    ui.label(RichText::new(text).strong().size(14.0));
}

fn card(ui: &mut Ui, colors: &Palette, draw: impl FnOnce(&mut Ui)) {
    Frame::new()
        .fill(mix(colors.surface, colors.background, 0.45))
        .stroke(Stroke::new(1.0, colors.border))
        .corner_radius(10)
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            draw(ui);
        });
    ui.add_space(6.0);
}

/// Joining the server of one's team.
fn join(
    ui: &mut Ui,
    state: &mut TeamState,
    ask: &mut Option<Ask>,
    t: &'static Strings,
    colors: &Palette,
) {
    ui.label(RichText::new(t.eq_about).color(colors.text));
    muted(ui, t.eq_about_more, colors);
    ui.add_space(8.0);
    let coming = &mut state.coming;
    for (label, hint, text) in [
        (t.eq_address, "https://equipe.example.com", &mut coming.web),
        (t.eq_invitation, "", &mut coming.invitation),
        (t.eq_your_name, "Nora Petit", &mut coming.name),
        (t.eq_this_computer, "", &mut coming.device),
    ] {
        let label = ui.label(RichText::new(label).size(12.5).color(colors.text_muted));
        let field = egui::TextEdit::singleline(text)
            .hint_text(hint)
            .desired_width(420.0);
        ui.add(field).labelled_by(label.id);
        ui.add_space(2.0);
    }
    let coming = &state.coming;
    let all = [
        &coming.web,
        &coming.invitation,
        &coming.name,
        &coming.device,
    ];
    let busy = state.doing.is_some();
    let ready = !busy && all.iter().all(|text| !text.trim().is_empty());
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        let send = egui::Button::new(RichText::new(t.eq_join).color(colors.accent_text));
        if ui.add_enabled(ready, send.fill(colors.accent)).clicked() {
            *ask = Some(Ask::Do(Doing::Join(coming.clone())));
        }
        if busy {
            vyron_panel::spinner::spinner(ui);
        }
    });
}

/// How the talk with the server is.
fn talk(ui: &mut Ui, state: &TeamState, t: &'static Strings, colors: &Palette) {
    ui.horizontal_wrapped(|ui| {
        let host = state.host_name();
        match state.talk {
            Talk::Open => {
                chip(ui, t.eq_open, colors.success, colors);
                muted(ui, &host, colors);
            }
            Talk::Opening => {
                vyron_panel::spinner::spinner(ui);
                muted(ui, &host, colors);
            }
            Talk::Cut => {
                chip(ui, t.eq_cut, colors.warning, colors);
                muted(ui, t.eq_cut_more, colors);
            }
            Talk::Over(trouble) => {
                chip(ui, t.eq_over, colors.error, colors);
                let text = trouble_text(trouble, &host, t);
                ui.label(RichText::new(text).size(12.5).color(colors.warning));
            }
        }
        if state.doing.is_some() || state.reading.is_some() {
            vyron_panel::spinner::spinner(ui);
        }
    });
    if let Some(given) = &state.invitation {
        let web = state.place.as_ref().map_or("", |place| place.web.as_str());
        let (how, what, more) = match state.for_a_worker {
            true => {
                let command = format!(
                    "vyron-worker join worker {web} {} builder",
                    given.invitation
                );
                (t.eq_given_worker, command, t.eq_given_worker_more)
            }
            false => (t.eq_given, given.invitation.clone(), t.eq_given_more),
        };
        card(ui, colors, |ui| {
            ui.label(RichText::new(how).color(colors.text));
            ui.horizontal_wrapped(|ui| {
                let text = RichText::new(&what).monospace().size(12.5);
                ui.add(egui::Label::new(text).selectable(true));
                if ui.button(t.ex_copy).clicked() {
                    ui.ctx().copy_text(what.clone());
                }
            });
            muted(ui, more, colors);
        });
    }
}

/// The way to the console, in a browser: its address, and the code.
fn console(ui: &mut Ui, state: &TeamState, t: &'static Strings, colors: &Palette) {
    let (Some(code), Some(place)) = (&state.code, &state.place) else {
        return;
    };
    let address = format!("{}/console", place.web);
    card(ui, colors, |ui| {
        ui.label(RichText::new(t.eq_console_how).color(colors.text));
        ui.horizontal_wrapped(|ui| {
            if ui.link(RichText::new(&address).size(13.0)).clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(&address));
            }
            let text = RichText::new(&code.code).monospace().strong().size(16.0);
            ui.add(egui::Label::new(text).selectable(true));
            if ui.button(t.ex_copy).clicked() {
                ui.ctx().copy_text(code.code.clone());
            }
        });
        muted(ui, t.eq_console_more, colors);
    });
}

/// The project that is open: shared or not, and who is on it.
fn here(
    ui: &mut Ui,
    state: &TeamState,
    project: &str,
    remote: Option<&str>,
    ask: &mut Option<Ask>,
    t: &'static Strings,
    colors: &Palette,
) {
    title(ui, &fill(t.eq_project, &[&project]));
    if state.project.is_some() {
        card(ui, colors, |ui| {
            if let Some(shared) = state.workspace() {
                ui.label(RichText::new(fill(t.eq_shared, &[&shared.name])).color(colors.success));
                if !state.writes() {
                    muted(ui, t.eq_only_read, colors);
                }
            }
            let mut alone = true;
            for one in state.others() {
                alone = false;
                ui.horizontal(|ui| {
                    ui.label(RichText::new("●").size(10.0).color(colors.success));
                    ui.label(RichText::new(&one.name).strong());
                    if let Some(file) = &one.file {
                        ui.label(
                            RichText::new(file)
                                .monospace()
                                .size(11.5)
                                .color(colors.text_muted),
                        );
                    }
                });
            }
            if alone {
                muted(ui, t.eq_nobody, colors);
            }
            let mut shows = state.place.as_ref().is_some_and(|place| place.shows_file);
            if ui.checkbox(&mut shows, t.eq_show_file).changed() {
                *ask = Some(Ask::ShowFile(shows));
            }
            if ui.button(t.eq_stop).clicked() {
                *ask = Some(Ask::Share(None));
            }
        });
        return;
    }
    card(ui, colors, |ui| {
        muted(ui, t.eq_not_shared, colors);
        if state.me.as_ref().is_some_and(|me| me.teams.is_empty()) {
            muted(ui, t.eq_team_first, colors);
        }
        let there = state.matching(remote);
        for (team, workspace) in &there {
            let text = fill(t.eq_share_there, &[&workspace.name, &team.name]);
            if ui.button(text).clicked() {
                *ask = Some(Ask::Share(Some(workspace.workspace)));
            }
        }
        let teams = state.me.iter().flat_map(|me| &me.teams);
        for team in teams.filter(|team| team.role >= Role::Member) {
            // One made for it is there already.
            if there.iter().any(|(one, _)| one.team == team.team) {
                continue;
            }
            let free = state.doing.is_none();
            let text = fill(t.eq_share_new, &[&team.name]);
            if ui.add_enabled(free, egui::Button::new(text)).clicked() {
                *ask = Some(Ask::Do(Doing::Share {
                    team: team.team,
                    name: project.to_owned(),
                }));
            }
            // Those that are there, under another address.
            for other in &team.workspaces {
                let text = fill(t.eq_share_there, &[&other.name, &team.name]);
                if ui.small_button(text).clicked() {
                    *ask = Some(Ask::Share(Some(other.workspace)));
                }
            }
        }
    });
}

fn role_name(role: Role, t: &'static Strings) -> &'static str {
    match role {
        Role::Owner => t.eq_owner,
        Role::Member => t.eq_member,
        Role::Guest => t.eq_guest,
        Role::Worker => t.eq_worker,
    }
}

/// The teams of the person, and who is in them.
fn teams(
    ui: &mut Ui,
    state: &mut TeamState,
    ask: &mut Option<Ask>,
    t: &'static Strings,
    colors: &Palette,
) {
    title(ui, t.eq_teams);
    let Some(me) = &state.me else {
        return;
    };
    let free = state.doing.is_none();
    if me.teams.is_empty() {
        muted(ui, t.eq_no_team, colors);
    }
    for mine in &me.teams {
        card(ui, colors, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(&mine.name).strong().size(13.5));
                chip(ui, role_name(mine.role, t), colors.info, colors);
            });
            let people = state.teams.iter().find(|team| team.team == mine.team);
            for one in people.iter().flat_map(|team| &team.people) {
                let is_me = one.person == me.person;
                person(
                    ui,
                    mine,
                    one,
                    (is_me, free),
                    &state.question,
                    ask,
                    t,
                    colors,
                );
            }
            if mine.role == Role::Owner {
                ui.horizontal(|ui| {
                    for (role, text) in [
                        (Role::Member, t.eq_invite_member),
                        (Role::Guest, t.eq_invite_guest),
                        (Role::Worker, t.eq_invite_worker),
                    ] {
                        if ui.add_enabled(free, egui::Button::new(text)).clicked() {
                            *ask = Some(Ask::Do(Doing::Invite(mine.team, role)));
                        }
                    }
                });
            }
        });
    }
    ui.horizontal(|ui| {
        let field = egui::TextEdit::singleline(&mut state.team_name).hint_text(t.eq_team_name);
        ui.add(field.desired_width(220.0));
        let ready = free && !state.team_name.trim().is_empty();
        if ui
            .add_enabled(ready, egui::Button::new(t.eq_make_team))
            .clicked()
        {
            *ask = Some(Ask::Do(Doing::MakeTeam(state.team_name.clone())));
        }
    });
}

/// Someone of a team, and what an owner decides for them.
#[allow(clippy::too_many_arguments)]
fn person(
    ui: &mut Ui,
    team: &Mine,
    one: &Person,
    (is_me, free): (bool, bool),
    question: &Option<Doing>,
    ask: &mut Option<Ask>,
    t: &'static Strings,
    colors: &Palette,
) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(&one.name).size(13.0));
        let owner = team.role == Role::Owner;
        if owner && !is_me {
            let mut role = one.role;
            egui::ComboBox::from_id_salt(("vyron-team-role", one.person, team.team))
                .selected_text(role_name(role, t))
                .width(120.0)
                .show_ui(ui, |ui| {
                    for each in [Role::Guest, Role::Member, Role::Owner] {
                        ui.selectable_value(&mut role, each, role_name(each, t));
                    }
                });
            if role != one.role && free {
                *ask = Some(Ask::Do(Doing::SetRole(team.team, one.person, role)));
            }
        } else {
            muted(ui, role_name(one.role, t), colors);
        }
        if !owner && !is_me {
            return;
        }
        let out = Doing::TakeOut(team.team, one.person);
        let (word, sure) = match is_me {
            true => (t.eq_leave_team, t.eq_leave_team_sure),
            false => (t.eq_take_out, t.eq_take_out_sure),
        };
        if question.as_ref() == Some(&out) {
            let text = RichText::new(sure).color(colors.error);
            if ui.add_enabled(free, egui::Button::new(text)).clicked() {
                *ask = Some(Ask::Do(out));
            }
            if ui.button(t.cancel).clicked() {
                *ask = Some(Ask::Question(None));
            }
        } else if ui.small_button(word).clicked() {
            *ask = Some(Ask::Question(Some(out)));
        }
    });
}

/// The computers of the person, and leaving the server.
fn computers(
    ui: &mut Ui,
    state: &TeamState,
    ask: &mut Option<Ask>,
    t: &'static Strings,
    colors: &Palette,
) {
    title(ui, t.eq_computers);
    let free = state.doing.is_none();
    let sure = |ui: &mut Ui, doing: Doing, (word, sure): (&str, &str), ask: &mut Option<Ask>| {
        if state.question.as_ref() == Some(&doing) {
            let text = RichText::new(sure).color(colors.error);
            if ui.add_enabled(free, egui::Button::new(text)).clicked() {
                *ask = Some(Ask::Do(doing));
            }
            if ui.button(t.cancel).clicked() {
                *ask = Some(Ask::Question(None));
            }
        } else if ui.small_button(word).clicked() {
            *ask = Some(Ask::Question(Some(doing)));
        }
    };
    card(ui, colors, |ui| {
        if let Some(me) = &state.me {
            for one in &me.devices {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&one.name).size(13.0));
                    if one.device == me.device {
                        muted(ui, t.eq_this_one, colors);
                    } else {
                        let words = (t.eq_forget, t.eq_forget_sure);
                        sure(ui, Doing::ForgetDevice(one.device), words, ask);
                    }
                });
            }
        }
        let mut shows = state.place.as_ref().is_some_and(|place| place.shows_work);
        if ui.checkbox(&mut shows, t.eq_show_work).changed() {
            *ask = Some(Ask::ShowWork(shows));
        }
        muted(ui, t.eq_show_work_why, colors);
        ui.horizontal(|ui| {
            let add = egui::Button::new(t.eq_add_computer);
            let there = matches!(state.talk, Talk::Open);
            if ui.add_enabled(free && there, add).clicked() {
                *ask = Some(Ask::Do(Doing::InviteDevice));
            }
            let page = egui::Button::new(t.eq_console);
            if ui.add_enabled(free && there, page).clicked() {
                *ask = Some(Ask::Do(Doing::Console));
            }
            sure(ui, Doing::Leave, (t.eq_leave, t.eq_leave_sure), ask);
        });
    });
}
