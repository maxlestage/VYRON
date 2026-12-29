//! The windows of the projects of another computer: the one that opens a
//! folder there, with the questions of `ssh`, and the one that says where the
//! project open is with it.

use super::online::{explain, notice, working};
use super::*;
use crate::domains::ssh::{
    Asked, Cannot, Connecting, Forget, GitIs, Held, Project, SearchThere, State, UNUSED_DAYS, words,
};
use vyron_ssh::Address;
use vyron_ssh::ask::Asks;
use vyron_ssh::mirror::{Copy, Seen, Went};

/// The most files named in the window: beyond, only their number.
const MOST_NAMED: usize = 200;

/// The most names in a line that says what is not shown.
const FEW: usize = 5;

/// The field of the address, and the one of a password.
const ADDRESS: &str = "vyron-ssh-address";
const PASSWORD: &str = "vyron-ssh-password";

/// What the person answers.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Answer {
    Yes,
    No,
}

/// The computer, its folder and what is being done, or a question.
fn connecting<T: Send + 'static>(
    ui: &mut Ui,
    c: &mut Connecting<T>,
    t: &'static Strings,
    colors: &Palette,
) -> Option<Answer> {
    let computer = c.address.host().to_owned();
    if let Some(asked) = &mut c.asked {
        return question(ui, asked, &computer, t, colors);
    }
    let text = match c.reads_names {
        true => fill(t.ss_reading, &[&computer]),
        false => fill(t.ss_connecting, &[&computer]),
    };
    working(ui, &text, c.stopping(), t, colors).then_some(Answer::No)
}

/// A question of `ssh`, with its words.
fn question(
    ui: &mut Ui,
    asked: &mut Asked,
    computer: &str,
    t: &'static Strings,
    colors: &Palette,
) -> Option<Answer> {
    let mut answer = None;
    let host = asked.asks() == Asks::Host;
    let (icon, title) = match asked.asks() {
        Asks::Host => (icons::SHIELD, fill(t.ss_unknown, &[&computer])),
        Asks::Notice => (icons::KEY, fill(t.ss_touch, &[&computer])),
        _ => (icons::KEY, fill(t.ss_asked, &[&computer])),
    };
    let color = if host { colors.warning } else { colors.info };
    notice(ui, icon, color, &title, colors, |ui| {
        ui.add_space(6.0);
        let mono = |text: &str| {
            RichText::new(text)
                .monospace()
                .size(12.0)
                .color(colors.text)
        };
        match asked.fingerprint() {
            Some(print) => {
                explain(ui, t.ss_fingerprint, colors);
                ui.add(egui::Label::new(mono(print)).wrap());
                ui.add_space(4.0);
                explain(ui, t.ss_compare_it, colors);
            }
            // As `ssh` says it: it is what the person knows.
            None => {
                ui.add(egui::Label::new(mono(asked.text())).wrap());
            }
        }
        ui.add_space(8.0);
        let mut sent = false;
        if asked.asks() == Asks::Secret {
            let label = t.ss_answer;
            let field = ui.add(
                TextEdit::singleline(&mut asked.typed)
                    .id(egui::Id::unique(PASSWORD))
                    .password(true)
                    .hint_text(label)
                    .desired_width(320.0),
            );
            field.widget_info(|| WidgetInfo::labeled(Role::PasswordInput, true, label));
            if std::mem::take(&mut asked.focus) {
                field.request_focus();
            }
            sent = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            explain(ui, t.ss_kept_until, colors);
            ui.add_space(8.0);
        }
        ui.horizontal(|ui| {
            let yes = match asked.asks() {
                Asks::Host => Some(t.ss_right_one),
                Asks::Confirm => Some(t.ss_yes),
                Asks::Secret => Some(t.ss_go_on),
                Asks::Notice => None,
            };
            let no = ui.button(t.cancel);
            // Chosen before anything is typed: a yes is never by mistake.
            if asked.asks() != Asks::Secret && std::mem::take(&mut asked.focus) {
                no.request_focus();
            }
            if no.clicked() {
                answer = Some(Answer::No);
            }
            if yes.is_some_and(|yes| ui.button(yes).clicked()) || sent {
                answer = Some(Answer::Yes);
            }
        });
    });
    if answer.is_some() {
        forget_typed(ui.ctx());
    }
    answer
}

/// Nor does the field remember what it held, to undo.
fn forget_typed(ctx: &egui::Context) {
    egui::text_edit::TextEditState::default().store(ctx, egui::Id::unique(PASSWORD));
}

fn give<T: Send + 'static>(c: &mut Connecting<T>, answer: Option<Answer>) {
    match answer {
        Some(Answer::Yes) => c.answer(),
        Some(Answer::No) => c.stop(),
        None => {}
    }
}

/// What is asked in the window that opens a folder.
enum Ask {
    Open(Address),
    Copy(PathBuf),
    /// To forget this copy: asked first.
    Forget(Copy),
    /// The person said so.
    Forgotten,
}

/// The window that opens a folder of another computer.
pub(super) fn window(
    wb: &mut Workbench,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) {
    state_window(wb, ctx, t, colors);
    if !wb.ssh.opening.open {
        return;
    }
    let mut o = std::mem::take(&mut wb.ssh.opening);
    let mut ask = None;
    let title = t.command(CommandId::OpenSshFolder);
    let header = modal::show(
        ctx,
        "vyron-ssh-open",
        t,
        colors,
        (icons::PLUG, title.trim_end_matches('…'), ""),
        (600.0, 520.0),
        None,
        |ui| {
            ScrollArea::vertical()
                .id_salt("vyron-ssh-open-body")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.set_max_width(ui.available_width() - 8.0);
                    if let Some(c) = &mut o.connecting {
                        let address = RichText::new(c.address.to_string()).monospace();
                        ui.label(address.color(colors.text_muted));
                        ui.add_space(10.0);
                        let answer = connecting(ui, c, t, colors);
                        give(c, answer);
                        return;
                    }
                    if let Some(forget) = &o.forget {
                        match forgetting(ui, forget, t, colors) {
                            Some(Answer::Yes) => ask = Some(Ask::Forgotten),
                            Some(Answer::No) => o.forget = None,
                            None => {}
                        }
                        return;
                    }
                    ask = address(ui, &mut o, t, colors);
                    if let Some((address, cannot)) = &o.trouble {
                        ui.add_space(10.0);
                        trouble(ui, cannot, address.host(), t, colors);
                    }
                    copies(wb, ui, &mut ask, t, colors);
                });
        },
    );
    if header.close {
        if let Some(c) = &mut o.connecting {
            c.stop();
        }
        o.open = false;
        o.trouble = None;
        o.forget = o.forget.filter(Forget::is_going);
        forget_typed(ctx);
    }
    wb.ssh.opening = o;
    match ask {
        Some(Ask::Open(address)) => wb.ssh_open(address),
        Some(Ask::Copy(folder)) => wb.ssh_open_copy(folder),
        Some(Ask::Forget(copy)) => wb.ssh_ask_forget(copy),
        Some(Ask::Forgotten) => wb.ssh_forget(),
        None => {}
    }
}

fn trouble(ui: &mut Ui, cannot: &Cannot, computer: &str, t: &'static Strings, colors: &Palette) {
    let color = match cannot {
        Cannot::Why(vyron_ssh::Why::AnotherKey) => colors.error,
        _ => colors.warning,
    };
    let text = cannot.text(computer, t);
    notice(ui, icons::WARNING, color, &text, colors, |_| {});
}

/// The field of the address, and the computers `ssh` knows by a name.
fn address(
    ui: &mut Ui,
    o: &mut crate::domains::ssh::Opening,
    t: &'static Strings,
    colors: &Palette,
) -> Option<Ask> {
    let mut ask = None;
    let label = ui.label(RichText::new(t.ss_address).color(colors.text));
    ui.add_space(4.0);
    let read = Address::read(o.address.trim());
    ui.horizontal(|ui| {
        let open = Button::new(RichText::new(t.ss_open).color(colors.accent_text))
            .fill(colors.accent)
            .corner_radius(6.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let clicked = ui.add_enabled(read.is_ok(), open).clicked();
            let field = ui
                .add(
                    TextEdit::singleline(&mut o.address)
                        .id(egui::Id::unique(ADDRESS))
                        .hint_text("nora@example.com:/srv/shop")
                        .desired_width(ui.available_width())
                        .font(egui::TextStyle::Monospace),
                )
                .labelled_by(label.id);
            if std::mem::take(&mut o.focus) {
                field.request_focus();
            }
            let enter = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            if (clicked || enter)
                && let Ok(address) = &read
            {
                ask = Some(Ask::Open(address.clone()));
            }
        });
    });
    ui.add_space(4.0);
    match &read {
        Err(wrong) if !o.address.trim().is_empty() => {
            let text = RichText::new(words::wrong(*wrong, t)).size(12.0);
            ui.add(egui::Label::new(text.color(colors.warning)).wrap());
        }
        _ => explain(ui, t.ss_help, colors),
    }
    if !o.hosts.is_empty() {
        ui.add_space(10.0);
        explain(ui, t.ss_hosts, colors);
        ui.add_space(2.0);
        let mut chosen = None;
        ui.horizontal_wrapped(|ui| {
            for host in &o.hosts {
                if ui.button(host).clicked() {
                    chosen = Some(host.clone());
                }
            }
        });
        if let Some(host) = chosen {
            // The folder is still to be said.
            o.address = format!("{host}:");
            let id = egui::Id::unique(ADDRESS);
            let end = egui::text::CCursor::new(o.address.chars().count());
            let mut state = egui::text_edit::TextEditState::load(ui.ctx(), id).unwrap_or_default();
            let range = egui::text::CCursorRange::one(end);
            state.cursor.set_char_range(Some(range));
            state.store(ui.ctx(), id);
            o.focus = true;
            o.trouble = None;
        }
    }
    ask
}

/// The copies that are here: they open whatever the network.
fn copies(
    wb: &Workbench,
    ui: &mut Ui,
    ask: &mut Option<Ask>,
    t: &'static Strings,
    colors: &Palette,
) {
    if wb.ssh.places().is_empty() {
        return;
    }
    ui.add_space(14.0);
    ui.label(RichText::new(t.ss_copies).strong().color(colors.text));
    ui.add_space(4.0);
    for place in wb.ssh.places() {
        let name = place.folder.file_name().unwrap_or_default();
        let text = format!("{}  {}", icons::FOLDER, name.to_string_lossy());
        ui.horizontal(|ui| {
            if ui.button(text).clicked() {
                *ask = Some(Ask::Copy(place.folder.clone()));
            }
            let mut after = place.address.to_string();
            if place.waiting > 0 {
                after = format!("{after} · {}", left(place.waiting, t));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let forget = ui.button(t.ss_forget);
                let named = fill(t.ss_forget_ask, &[&place.address]);
                forget.widget_info(|| WidgetInfo::labeled(Role::Button, true, &named));
                if forget.clicked() {
                    *ask = Some(Ask::Forget(place.clone()));
                }
                let after = RichText::new(after).size(12.0).color(colors.text_muted);
                let after = egui::Label::new(after).truncate();
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| ui.add(after));
            });
        });
    }
    ui.add_space(6.0);
    explain(ui, &fill(t.ss_kept_days, &[&UNUSED_DAYS]), colors);
}

/// The question before a copy is forgotten.
fn forgetting(
    ui: &mut Ui,
    forget: &Forget,
    t: &'static Strings,
    colors: &Palette,
) -> Option<Answer> {
    let computer = forget.copy.address.host();
    let title = fill(t.ss_forget_ask, &[&forget.copy.address]);
    if forget.is_going() {
        ui.horizontal(|ui| {
            crate::spinner::spinner(ui);
            ui.add(egui::Label::new(&title).wrap());
        });
        return None;
    }
    let mut answer = None;
    let (color, sure) = match forget.waits {
        0 => (colors.info, t.ss_forget_yes),
        _ => (colors.warning, t.ss_forget_anyway),
    };
    notice(ui, icons::WARNING, color, &title, colors, |ui| {
        ui.add_space(6.0);
        if let Some(trouble) = &forget.trouble {
            explain(ui, trouble, colors);
        } else {
            if forget.waits > 0 {
                explain(ui, &words::waits(forget.waits, computer, t), colors);
            }
            explain(ui, &fill(t.ss_forget_text, &[&computer]), colors);
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let no = ui.button(t.cancel);
            if ui.memory(|m| m.focused().is_none()) {
                no.request_focus();
            }
            if no.clicked() {
                answer = Some(Answer::No);
            }
            if ui.button(sure).clicked() {
                answer = Some(Answer::Yes);
            }
        });
    });
    answer
}

/// How many files are not there yet.
fn left(files: usize, t: &'static Strings) -> String {
    match files {
        1 => t.ss_left_one.to_owned(),
        n => fill(t.ss_left, &[&t.count(n)]),
    }
}

/// Where the project open is with its computer, in a line.
fn where_it_is(p: &Project, t: &'static Strings) -> String {
    let computer = p.computer();
    match p.state() {
        State::Connecting => fill(t.ss_connecting, &[&computer]),
        State::Connected => fill(t.ss_connected, &[&computer]),
        State::Sending(1) => fill(t.ss_sending_one, &[&computer]),
        State::Sending(n) => fill(t.ss_sending, &[&t.count(n), &computer]),
        State::Bringing(came, of) if of > 1 => {
            fill(t.ss_bringing, &[&t.count(came), &t.count(of), &computer])
        }
        State::Bringing(..) => fill(t.ss_bringing_one, &[&computer]),
        State::Lost => fill(t.ss_not_connected, &[&computer]),
    }
}

/// What the state window asks.
enum Act {
    Answer(Answer),
    /// To a question for the connection of the commands.
    AnswerPrograms(Answer),
    /// To a question for the connection of a terminal.
    AnswerTerminal(Answer),
    /// No program runs there any more.
    Forbid,
    Retry,
    Compare(String),
    Mine(String),
    Theirs(String),
    Quit,
}

fn state_window(wb: &mut Workbench, ctx: &egui::Context, t: &'static Strings, colors: &Palette) {
    let closing = wb.ssh_was_closing();
    let may_run = wb.may_run_there();
    let Some(p) = wb.ssh.project_mut().filter(|p| p.window) else {
        return;
    };
    let mut act = None;
    let title = fill(t.ss_status, &[&p.computer()]);
    let address = p.address().to_string();
    let header = modal::show(
        ctx,
        "vyron-ssh-state",
        t,
        colors,
        (icons::PLUG, &title, &address),
        (600.0, 460.0),
        None,
        |ui| {
            ScrollArea::vertical()
                .id_salt("vyron-ssh-state-body")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.set_max_width(ui.available_width() - 8.0);
                    let computer = p.computer().to_owned();
                    if let Some(c) = p.connecting() {
                        act = connecting(ui, c, t, colors).map(Act::Answer);
                    } else if let Some(c) = p.programs.asking() {
                        act = connecting(ui, c, t, colors).map(Act::AnswerPrograms);
                    } else if let Some(c) = p.programs.asking_terminal() {
                        act = connecting(ui, c, t, colors).map(Act::AnswerTerminal);
                    } else if p.state() == State::Lost {
                        if let Some(cannot) = p.trouble() {
                            trouble(ui, cannot, &computer, t, colors);
                        } else {
                            ui.label(where_it_is(p, t));
                        }
                        ui.add_space(8.0);
                        if ui.button(t.ss_retry).clicked() {
                            act = Some(Act::Retry);
                        }
                    } else {
                        ui.label(RichText::new(where_it_is(p, t)).color(colors.text));
                    }
                    ui.add_space(12.0);
                    waiting(ui, p, &mut act, t, colors);
                    left_there(ui, p, t, colors);
                    if may_run {
                        ui.add_space(12.0);
                        explain(ui, &fill(t.ss_may_run, &[&computer]), colors);
                        ui.add_space(4.0);
                        if ui.button(t.ss_forbid).clicked() {
                            act = Some(Act::Forbid);
                        }
                    }
                    if closing {
                        ui.add_space(12.0);
                        explain(ui, t.ss_close_help, colors);
                        ui.add_space(4.0);
                        if ui.button(t.ss_close).clicked() {
                            act = Some(Act::Quit);
                        }
                    }
                });
        },
    );
    if header.close {
        p.window = false;
        // Answered later, by « Try again ».
        if let Some(c) = p.connecting().filter(|c| c.asked.is_some()) {
            c.stop();
        }
        if let Some(c) = p.programs.asking() {
            c.stop();
        }
        if let Some(c) = p.programs.asking_terminal() {
            c.stop();
        }
        forget_typed(ctx);
        wb.ssh_stays_open();
    }
    match act {
        Some(Act::Answer(answer)) => {
            if let Some(c) = wb.ssh.project_mut().and_then(Project::connecting) {
                give(c, Some(answer));
            }
        }
        Some(Act::AnswerPrograms(answer)) => {
            if let Some(c) = wb.ssh.project_mut().and_then(|p| p.programs.asking()) {
                give(c, Some(answer));
            }
        }
        Some(Act::AnswerTerminal(answer)) => {
            if let Some(c) = wb
                .ssh
                .project_mut()
                .and_then(|p| p.programs.asking_terminal())
            {
                give(c, Some(answer));
            }
        }
        Some(Act::Forbid) => wb.ssh_forbid(),
        Some(Act::Retry) => wb.ssh_retry(),
        Some(Act::Compare(file)) => wb.ssh_compare(&file),
        Some(Act::Mine(file)) => wb.ssh_send_anyway(&file),
        Some(Act::Theirs(file)) => wb.ssh_take_theirs(&file),
        Some(Act::Quit) => wb.queue.push(CommandId::Quit),
        None => {}
    }
}

/// In the place of a terminal of the other computer that waits for the person,
/// or whose folder is not open any more. True when it takes the place.
pub(crate) fn terminal_held(
    wb: &mut Workbench,
    ui: &mut Ui,
    held: Held,
    t: &'static Strings,
    colors: &Palette,
) {
    let terminal = &wb.running.terminal;
    let tab = terminal.tabs.get(terminal.active);
    let Some(there) = tab.and_then(|tab| tab.there.as_ref()) else {
        return;
    };
    match held {
        Held::Closed => {
            notice(
                ui,
                icons::INFO,
                colors.info,
                t.ss_term_closed,
                colors,
                |_| {},
            );
        }
        Held::Asks => {
            let title = fill(t.ss_run_ask, &[&there.computer]);
            let what = fill(t.ss_term_what, &[&there.folder]);
            let mut answer = None;
            notice(ui, icons::SHIELD, colors.info, &title, colors, |ui| {
                ui.add_space(6.0);
                explain(ui, &what, colors);
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button(t.cancel).clicked() {
                        answer = Some(Answer::No);
                    }
                    if ui.button(t.ss_allow).clicked() {
                        answer = Some(Answer::Yes);
                    }
                });
            });
            match answer {
                Some(Answer::Yes) => {
                    wb.ssh_allow();
                    wb.running.terminal.focus = true;
                }
                Some(Answer::No) => wb.terminal_close(wb.running.terminal.active),
                None => {}
            }
        }
    }
}

/// Under what the search of the project found here: the same search there.
/// Says whether it took the place of the line about what was not searched.
pub(crate) fn search_there(
    wb: &mut Workbench,
    ui: &mut Ui,
    t: &'static Strings,
    colors: &Palette,
) -> bool {
    let Some(search) = wb.ssh_search_there() else {
        return false;
    };
    let Some(p) = wb.ssh.project() else {
        return false;
    };
    let computer = p.computer().to_owned();
    let place = p.address().path().to_owned();
    let mut done = true;
    ui.add_space(4.0);
    match search {
        SearchThere::Offered => {
            done = false;
            let r = ui.button(fill(t.ss_search_there, &[&computer]));
            if r.on_hover_text(t.ss_search_help).clicked() {
                wb.ssh_search();
            }
        }
        SearchThere::Asks => {
            done = false;
            let title = fill(t.ss_run_ask, &[&computer]);
            notice(ui, icons::SHIELD, colors.info, &title, colors, |ui| {
                ui.add_space(6.0);
                explain(ui, &fill(t.ss_run_what, &[&place]), colors);
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button(t.cancel).clicked() {
                        wb.ssh_search_stop();
                    }
                    if ui.button(t.ss_allow).clicked() {
                        wb.ssh_allow();
                    }
                });
            });
        }
        SearchThere::Going => {
            let text = fill(t.ss_searching, &[&computer]);
            if working(ui, &text, false, t, colors) {
                wb.ssh_search_stop();
            }
        }
        SearchThere::Failed(why) => {
            done = false;
            notice(ui, icons::WARNING, colors.warning, &why, colors, |ui| {
                ui.add_space(6.0);
                if ui.button(t.ss_retry).clicked() {
                    wb.ssh_search();
                }
            });
        }
        SearchThere::Coming(n) => {
            let text = fill(t.ss_found_coming, &[&t.count(n)]);
            ui.horizontal(|ui| {
                crate::spinner::spinner(ui);
                explain(ui, &text, colors);
            });
        }
        SearchThere::Done(0) => explain(ui, &fill(t.ss_searched, &[&computer]), colors),
        SearchThere::Done(n) => {
            explain(
                ui,
                &fill(t.ss_found_more, &[&computer, &t.count(n)]),
                colors,
            );
            if ui.button(t.ss_found_bring).clicked() {
                wb.ssh_search_more();
            }
        }
    }
    done
}

/// In place of the Git view, while the Git of the other computer does not
/// answer. True when it takes the place.
pub(crate) fn git_card(
    wb: &mut Workbench,
    ui: &mut Ui,
    t: &'static Strings,
    colors: &Palette,
) -> bool {
    let (Some(is), Some(p)) = (wb.ssh_git(), wb.ssh.project()) else {
        return false;
    };
    let computer = p.computer().to_owned();
    let place = p.address().path().to_owned();
    // It answers, and says why there is nothing to show.
    let is = match (is, &wb.git.state.error) {
        (GitIs::There, Some(why)) if wb.git.state.status.is_none() => GitIs::Failed(why.clone()),
        (GitIs::There, _) => return false,
        (is, _) => is,
    };
    ui.add_space(6.0);
    match is {
        GitIs::There => {}
        GitIs::None => {
            ui.label(RichText::new(t.git_not_repo).strong());
            ui.add_space(4.0);
            explain(ui, t.git_not_repo_help, colors);
        }
        GitIs::Asks => {
            let title = fill(t.ss_run_ask, &[&computer]);
            notice(ui, icons::SHIELD, colors.info, &title, colors, |ui| {
                ui.add_space(6.0);
                explain(ui, &fill(t.ss_git_what, &[&place]), colors);
                ui.add_space(8.0);
                if ui.button(t.ss_allow).clicked() {
                    wb.ssh_allow();
                }
            });
        }
        GitIs::Connecting => {
            ui.horizontal(|ui| {
                crate::spinner::spinner(ui);
                explain(ui, &fill(t.ss_connecting, &[&computer]), colors);
            });
        }
        GitIs::Away => explain(ui, &fill(t.ss_offline, &[&computer]), colors),
        GitIs::Failed(why) => {
            notice(ui, icons::WARNING, colors.warning, &why, colors, |ui| {
                ui.add_space(6.0);
                if ui.button(t.ss_retry).clicked() {
                    wb.ssh_git_again();
                }
            });
        }
    }
    true
}

/// The files that are not there yet: first those that wait for the person.
fn waiting(ui: &mut Ui, p: &Project, act: &mut Option<Act>, t: &'static Strings, colors: &Palette) {
    let computer = p.computer();
    if p.waiting() == 0 {
        explain(ui, &fill(t.ss_all_there, &[&computer]), colors);
        return;
    }
    for (file, went) in p.stuck() {
        let text = words::stuck(file, went, computer, t);
        let connected = p.is_connected();
        notice(ui, icons::WARNING, colors.warning, &text, colors, |ui| {
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                let mut button = |text: &str, enabled: bool, what: fn(String) -> Act| {
                    // The name of the file goes with it for who does not see.
                    let r = ui.add_enabled(enabled, Button::new(text));
                    let name = format!("{text} · {file}");
                    r.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, &name));
                    if r.clicked() {
                        *act = Some(what(file.clone()));
                    }
                };
                match went {
                    Went::Moved(Seen::Other(_)) => {
                        button(t.ss_compare, connected, Act::Compare);
                        button(t.ss_mine, connected, Act::Mine);
                        button(&fill(t.ss_theirs, &[&computer]), connected, Act::Theirs);
                    }
                    Went::Moved(Seen::Gone) => button(t.ss_put_back, connected, Act::Mine),
                    Went::InPlace => button(t.ss_write_in_place, connected, Act::Mine),
                    Went::Leads => button(t.ss_send_there, connected, Act::Mine),
                    Went::Failed(_) | Went::Refused(_) => {
                        button(t.ss_retry, connected, Act::Mine);
                    }
                    Went::There => {}
                }
            });
        });
        ui.add_space(6.0);
    }
    let others: Vec<&String> = p.others().collect();
    if others.is_empty() {
        return;
    }
    explain(ui, &fill(t.ss_waits, &[&computer]), colors);
    ui.add_space(4.0);
    for file in others.iter().take(MOST_NAMED) {
        let name = RichText::new(file.as_str()).monospace().size(12.0);
        ui.add(egui::Label::new(name.color(colors.text)).truncate());
    }
    if let Some(more) = others.len().checked_sub(MOST_NAMED).filter(|n| *n > 0) {
        explain(ui, &fill(t.ss_more, &[&t.count(more)]), colors);
    }
}

/// What the explorer does not show: the folders the account may not read, and
/// the names that cannot be written here.
fn left_there(ui: &mut Ui, p: &Project, t: &'static Strings, colors: &Palette) {
    let Some(list) = p.list() else {
        return;
    };
    let odd: Vec<String> = list.odd.iter().map(|odd| odd.path.clone()).collect();
    for (text, names) in [(t.ss_closed, &list.closed), (t.ss_odd, &odd)] {
        if names.is_empty() {
            continue;
        }
        let mut shown = names[..names.len().min(FEW)].join(", ");
        if names.len() > FEW {
            shown = format!("{shown}, …");
        }
        ui.add_space(8.0);
        explain(ui, &fill(text, &[&t.count(names.len()), &shown]), colors);
    }
}

/// The computer in the status bar, and what it is doing.
pub(super) fn chip(
    wb: &mut Workbench,
    ui: &mut Ui,
    t: &'static Strings,
    colors: &Palette,
    room: f32,
) {
    let Some(p) = wb.ssh.project() else {
        return;
    };
    let name = fill(t.ss_status, &[&p.computer()]);
    let short = match (p.state(), p.waiting()) {
        (State::Lost, 0) => t.ss_s_lost.to_owned(),
        (State::Lost, n) => format!("{} · {}", t.ss_s_lost, left(n, t)),
        (State::Connecting, _) => t.ss_s_connecting.to_owned(),
        (State::Connected | State::Bringing(..), 0) => String::new(),
        (_, n) => left(n, t),
    };
    let text = match short.is_empty() {
        true => format!("{}  {name}", icons::PLUG),
        false => format!("{}  {name} · {short}", icons::PLUG),
    };
    let color = match p.state() {
        _ if !p.stuck().is_empty() => colors.warning,
        State::Lost => colors.warning,
        State::Connecting => colors.text_muted,
        _ => colors.success,
    };
    let hover = where_it_is(p, t);
    let r = fitted(ui, room, icons::PLUG, &text, color).on_hover_text(hover);
    if r.clicked() {
        wb.queue.push(CommandId::ShowSshFolder);
    }
}

/// In the explorer: that nothing runs, and what the person has to look at.
pub(super) fn banner(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    let Some(p) = wb.ssh.project() else {
        return;
    };
    let mut open = false;
    ui.add_space(6.0);
    // It stays while the connection is tried again: the files under it would
    // move each time, under the pointer of the person.
    let cut = p.is_cut();
    if cut || !p.stuck().is_empty() {
        let text = match p.stuck().iter().next() {
            Some((file, went)) => words::stuck(file, went, p.computer(), t),
            None => match (p.trouble(), p.waiting()) {
                // It waits for the person: what they have to do comes first.
                (Some(cannot), _) if !cannot.is_tried_again() => cannot.text(p.computer(), t),
                (_, 0) => fill(t.ss_not_connected, &[&p.computer()]),
                _ => wb.ssh_kept_here(p),
            },
        };
        notice(ui, icons::WARNING, colors.warning, &text, colors, |ui| {
            ui.add_space(6.0);
            open = ui.button(t.ss_look).clicked();
        });
        ui.add_space(6.0);
    }
    let reads = matches!(p.state(), State::Bringing(..) | State::Connecting);
    if reads && !cut && p.is_wanted() || matches!(p.state(), State::Bringing(_, 2..)) {
        ui.horizontal(|ui| {
            crate::spinner::spinner(ui);
            let text = RichText::new(where_it_is(p, t)).color(colors.text_muted);
            ui.add(egui::Label::new(text).wrap());
        });
    }
    explain(ui, &wb.trust_reason(), colors);
    ui.add_space(6.0);
    if open {
        wb.queue.push(CommandId::ShowSshFolder);
    }
}
