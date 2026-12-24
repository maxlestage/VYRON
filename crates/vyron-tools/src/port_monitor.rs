//! Port Monitor: the ports listening on this computer, the process behind
//! each, the project's first, and the ports the project asks for that
//! something else holds ([`crate::ports`]).

use crate::ports::{Answer, Port, Wanted};
use egui::{Color32, Frame, Margin, RichText, ScrollArea, Sense, Ui};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_panel::host::Host;
use vyron_panel::look::Palette;
use vyron_panel::modal::{self, chip};
use vyron_panel::task::{self, Task};
use vyron_panel::tool::Tool;

/// How often the list is read again when live.
const EVERY: Duration = Duration::from_millis(2500);

/// A port and its process, to remember what answered on it.
type Key = (u16, u32);

fn key(p: &Port) -> Key {
    (p.port, p.process.as_ref().map_or(0, |p| p.pid))
}

/// What a reading brings back.
struct Read {
    ports: Vec<Port>,
    wanted: Vec<Wanted>,
    answers: Vec<(Key, Option<Answer>)>,
}

/// The Port Monitor window.
pub struct PortMonitorState {
    /// Whether it is open.
    pub open: bool,
    /// The project.
    pub root: Option<PathBuf>,
    /// The ports listening, the project's first.
    pub ports: Vec<Port>,
    /// The ports the project's files ask for.
    pub wanted: Vec<Wanted>,
    /// Whether the list was read at least once.
    pub read: bool,
    /// Only the project's ports.
    pub only_mine: bool,
    /// Only the ports, processes and commands holding this.
    pub find: String,
    /// Whether the list is read again by itself.
    pub live: bool,
    /// Where the search for a free port starts.
    pub free_from: u16,
    /// What answered on each port, once asked.
    answers: HashMap<Key, Option<Answer>>,
    /// The process to stop once the click is confirmed.
    confirm: Option<u32>,
    last: Option<Instant>,
    job: Option<Task<Read>>,
}

impl Default for PortMonitorState {
    fn default() -> Self {
        PortMonitorState {
            open: false,
            root: None,
            ports: Vec::new(),
            wanted: Vec::new(),
            read: false,
            only_mine: false,
            find: String::new(),
            live: true,
            free_from: 3000,
            answers: HashMap::new(),
            confirm: None,
            last: None,
            job: None,
        }
    }
}

impl PortMonitorState {
    /// Whether the ports are being read.
    pub fn reading(&self) -> bool {
        self.job.is_some()
    }

    /// The ports listed.
    fn shown(&self) -> Vec<&Port> {
        let find = self.find.trim().to_lowercase();
        self.ports
            .iter()
            .filter(|p| !self.only_mine || p.mine)
            .filter(|p| {
                find.is_empty()
                    || p.port.to_string().contains(&find)
                    || p.usual.is_some_and(|u| u.to_lowercase().contains(&find))
                    || p.process.as_ref().is_some_and(|pr| {
                        pr.name.to_lowercase().contains(&find)
                            || pr.command.to_lowercase().contains(&find)
                    })
            })
            .collect()
    }

    /// The ports the project asks for that a process not of the project
    /// holds.
    pub fn clashes(&self) -> Vec<(&Wanted, &Port)> {
        crate::ports::clashes(&self.wanted, &self.ports)
    }
}

/// What the window asks the workbench to do.
#[derive(Default)]
struct Asked {
    copy: Option<String>,
    browse: Option<String>,
    stop: Option<(u32, String)>,
    confirm: Option<Option<u32>>,
    goto: Option<(PathBuf, usize)>,
    /// Find a free port from this one.
    free: Option<u16>,
}

impl PortMonitorState {
    /// Opens Port Monitor and reads the ports.
    fn show_port_monitor(&mut self, host: &mut dyn Host) {
        let root = host.root();
        if root != self.root {
            // A reading still going looks for the ports of the other one.
            self.forget();
        }
        self.root = root;
        self.open = true;
        self.read_ports(host);
    }

    fn read_ports(&mut self, host: &mut dyn Host) {
        if self.job.is_some() {
            return;
        }
        let root = self.root.clone();
        let known: HashSet<Key> = self.answers.keys().copied().collect();
        let job = Task::spawn("vyron-ports", &host.repaint(), move |_| {
            let ports = crate::ports::scan(root.as_deref());
            let wanted = root
                .as_deref()
                .map(crate::ports::wanted)
                .unwrap_or_default();
            let new: Vec<Key> = ports
                .iter()
                .map(key)
                .filter(|k| !known.contains(k))
                .collect();
            // Each port asked at once: a slow one does not hold the
            // others up.
            let answers = std::thread::scope(|s| {
                let asks: Vec<_> = new
                    .iter()
                    .map(|&k| s.spawn(move || (k, crate::ports::ask(k.0))))
                    .collect();
                asks.into_iter().filter_map(|h| h.join().ok()).collect()
            });
            Read {
                ports,
                wanted,
                answers,
            }
        });
        self.job = Some(job);
        self.last = Some(Instant::now());
    }

    /// Takes what the reading found, and reads again when live.
    fn port_monitor_poll(&mut self, host: &mut dyn Host) {
        let state = &mut *self;
        if let Some(read) = task::take(&mut state.job, host, |t| t.pt_title) {
            state.read = true;
            state.answers.extend(read.answers);
            let live: HashSet<Key> = read.ports.iter().map(key).collect();
            state.answers.retain(|k, _| live.contains(k));
            state.ports = read.ports;
            for p in &mut state.ports {
                p.answer = state.answers.get(&key(p)).cloned().flatten();
            }
            state.wanted = read.wanted;
            if let Some(pid) = state.confirm
                && !state
                    .ports
                    .iter()
                    .any(|p| p.process.as_ref().is_some_and(|pr| pr.pid == pid))
            {
                state.confirm = None;
            }
        }
        if state.open
            && state.live
            && state.job.is_none()
            && state.last.is_some_and(|l| l.elapsed() >= EVERY)
        {
            self.read_ports(host);
        }
    }
}

impl PortMonitorState {
    /// Lets go of the project: the ports it asks for, those its processes
    /// hold.
    fn forget(&mut self) {
        self.job = None;
        self.root = None;
        self.wanted.clear();
        self.ports.clear();
        self.read = false;
        self.confirm = None;
    }
}

impl Tool for PortMonitorState {
    fn is_open(&self) -> bool {
        self.open
    }

    fn show(&mut self, host: &mut dyn Host) {
        self.show_port_monitor(host);
    }

    fn leave(&mut self, _host: &mut dyn Host, _left: &std::path::Path) {
        self.forget();
    }

    fn poll(&mut self, host: &mut dyn Host) {
        self.port_monitor_poll(host);
    }

    fn window(
        &mut self,
        host: &mut dyn Host,
        ctx: &egui::Context,
        t: &'static Strings,
        colors: &Palette,
    ) -> bool {
        window(self, host, ctx, t, colors)
    }
}

/// How long a process has run: `40 s`, `12 min`, `3 h 05`, `2 d`.
pub fn uptime(secs: u64) -> String {
    match secs {
        0..60 => format!("{secs} s"),
        60..3600 => format!("{} min", secs / 60),
        3600..86_400 => format!("{} h {:02}", secs / 3600, secs % 3600 / 60),
        _ => format!("{} d", secs / 86_400),
    }
}

/// What a process is called, for people.
fn named(p: &Port, t: &Strings) -> String {
    match &p.process {
        Some(pr) => format!("{} (pid {})", pr.name, pr.pid),
        None => t.pt_someone.to_owned(),
    }
}

/// The window of Port Monitor; `true` when the person closed it.
fn window(
    me: &mut PortMonitorState,
    host: &mut dyn Host,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) -> bool {
    if !me.open {
        return false;
    }
    let mut closed = false;
    if me.live {
        ctx.request_repaint_after(EVERY);
    }
    let mut asked = Asked::default();
    let subtitle = if me.read {
        let mine = me.ports.iter().filter(|p| p.mine).count();
        fill(t.pt_summary, &[&me.ports.len(), &mine])
    } else {
        String::new()
    };
    let state = &mut *me;
    let header = modal::show(
        ctx,
        "vyron-port-monitor",
        t,
        colors,
        (vyron_panel::icons::PLUG, t.pt_title, &subtitle),
        (1060.0, 740.0),
        Some(t.pw_refresh),
        |ui| {
            ui.label(
                RichText::new(t.pt_intro)
                    .size(12.0)
                    .color(colors.text_muted),
            );
            ui.add_space(6.0);
            if !state.read {
                ui.horizontal(|ui| {
                    vyron_panel::spinner::spinner(ui);
                    ui.label(RichText::new(t.pw_reading).color(colors.text_muted));
                });
                return;
            }
            tiles(ui, state, t, colors);
            ui.add_space(6.0);
            clashes(ui, state, t, colors, &mut asked);
            toolbar(ui, state, t, colors, &mut asked);
            ui.add_space(4.0);
            list(ui, state, t, colors, &mut asked);
        },
    );
    if header.refresh {
        me.last = None;
        me.read_ports(host);
    }
    if let Some(c) = asked.confirm {
        me.confirm = c;
    }
    if let Some(text) = asked.copy {
        ctx.copy_text(text.clone());
        host.say(Level::Info, fill(t.pt_copied, &[&text]));
    }
    if let Some(url) = asked.browse {
        ctx.open_url(egui::OpenUrl::new_tab(url));
    }
    if let Some(from) = asked.free {
        match crate::ports::free_port(from) {
            Some(port) => {
                ctx.copy_text(port.to_string());
                host.say(Level::Info, fill(t.pt_is_free, &[&port]));
            }
            None => host.say(Level::Warn, fill(t.pt_none_free, &[&from])),
        }
    }
    if let Some((pid, name)) = asked.stop {
        me.confirm = None;
        match crate::ports::stop(pid) {
            Ok(()) => host.say(Level::Info, fill(t.pt_stopped, &[&name, &pid])),
            Err(e) => host.say(Level::Error, fill(t.pt_not_stopped, &[&name, &e])),
        }
        // Give it a moment to let go of its port.
        me.last = Instant::now().checked_sub(EVERY - Duration::from_millis(400));
    }
    if let Some((rel, line)) = asked.goto
        && let Some(root) = me.root.clone()
    {
        me.open = false;
        host.open_file(root.join(rel), line, 0);
        return false;
    }
    if header.close {
        me.open = false;
        me.confirm = None;
        closed = true;
    }
    closed
}

/// A figure and what it is.
fn tile(ui: &mut Ui, width: f32, label: &str, value: String, colour: Color32, colors: &Palette) {
    Frame::new()
        .fill(colors.background)
        .corner_radius(10)
        .inner_margin(Margin::symmetric(10, 7))
        .show(ui, |ui| {
            ui.set_width(width - 20.0);
            ui.vertical(|ui| {
                ui.add(
                    egui::Label::new(RichText::new(label).size(11.0).color(colors.text_muted))
                        .truncate(),
                );
                ui.label(RichText::new(value).size(18.0).strong().color(colour));
            });
        });
}

/// The counts at a glance.
fn tiles(ui: &mut Ui, state: &PortMonitorState, t: &Strings, colors: &Palette) {
    let width = ((ui.available_width() - 3.0 * 8.0) / 4.0).max(120.0);
    let mine = state.ports.iter().filter(|p| p.mine).count();
    let open = state.ports.iter().filter(|p| p.open).count();
    let clashes = state.clashes().len();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        tile(
            ui,
            width,
            t.pt_listening,
            state.ports.len().to_string(),
            colors.text,
            colors,
        );
        tile(
            ui,
            width,
            t.pt_mine,
            mine.to_string(),
            colors.accent,
            colors,
        );
        let shade = if open > 0 {
            colors.warning
        } else {
            colors.text_muted
        };
        tile(ui, width, t.pt_network, open.to_string(), shade, colors);
        let shade = if clashes > 0 {
            colors.error
        } else {
            colors.text_muted
        };
        tile(ui, width, t.pt_clashes, clashes.to_string(), shade, colors);
    });
}

/// The ports the project asks for that something else holds.
fn clashes(
    ui: &mut Ui,
    state: &PortMonitorState,
    t: &Strings,
    colors: &Palette,
    asked: &mut Asked,
) {
    for (i, (w, p)) in state.clashes().into_iter().enumerate() {
        Frame::new()
            .fill(vyron_panel::look::mix(colors.surface, colors.error, 0.12))
            .corner_radius(8)
            .inner_margin(Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let place = format!("{}:{}", w.file.display(), w.line + 1);
                    ui.add(
                        egui::Label::new(
                            RichText::new(fill(t.pt_clash, &[&w.port, &place, &named(p, t)]))
                                .color(colors.text),
                        )
                        .truncate(),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.push_id(("clash", i), |ui| {
                            if ui.small_button(t.pt_free).clicked() {
                                asked.free = Some(w.port.saturating_add(1));
                            }
                            if ui.small_button(&place).clicked() {
                                asked.goto = Some((w.file.clone(), w.line));
                            }
                        });
                    });
                });
                ui.label(
                    RichText::new(&w.text)
                        .monospace()
                        .size(11.5)
                        .color(colors.text_muted),
                );
            });
        ui.add_space(4.0);
    }
}

/// The filters, the live switch, the search for a free port.
fn toolbar(
    ui: &mut Ui,
    state: &mut PortMonitorState,
    t: &Strings,
    colors: &Palette,
    asked: &mut Asked,
) {
    ui.horizontal(|ui| {
        if ui.selectable_label(!state.only_mine, t.rw_all).clicked() {
            state.only_mine = false;
        }
        if ui.selectable_label(state.only_mine, t.pt_mine).clicked() {
            state.only_mine = true;
        }
        ui.add_space(8.0);
        ui.add(
            egui::TextEdit::singleline(&mut state.find)
                .hint_text(t.pt_find)
                .desired_width(220.0),
        );
        ui.checkbox(&mut state.live, t.pt_live);
        if state.reading() {
            vyron_panel::spinner::spinner(ui);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button(t.pt_free).clicked() {
                asked.free = Some(state.free_from);
            }
            ui.add(
                egui::DragValue::new(&mut state.free_from)
                    .range(1024..=65_535)
                    .speed(1.0),
            )
            .labelled_by(
                ui.label(RichText::new(t.pt_free_from).color(colors.text_muted))
                    .id,
            );
        });
    });
}

/// The ports, one row each, then those the project asks for.
fn list(ui: &mut Ui, state: &PortMonitorState, t: &Strings, colors: &Palette, asked: &mut Asked) {
    let shown = state.shown();
    ScrollArea::vertical()
        .id_salt("vyron-ports-list")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if shown.is_empty() {
                let none = if state.ports.is_empty() {
                    t.pt_none
                } else {
                    t.pt_none_shown
                };
                ui.label(RichText::new(none).color(colors.text_muted));
            }
            let now = jiff::Timestamp::now().as_second().max(0) as u64;
            for p in shown {
                row(ui, p, now, state.confirm, t, colors, asked);
                ui.add_space(4.0);
            }
            if !state.wanted.is_empty() {
                ui.add_space(8.0);
                ui.label(RichText::new(t.pt_wanted).strong().color(colors.text));
                for (i, w) in state.wanted.iter().enumerate() {
                    wanted_row(ui, i, w, state, t, colors, asked);
                }
            }
        });
}

/// One port: its number, who holds it, what answers, what to do.
fn row(
    ui: &mut Ui,
    p: &Port,
    now: u64,
    confirm: Option<u32>,
    t: &Strings,
    colors: &Palette,
    asked: &mut Asked,
) {
    Frame::new()
        .fill(colors.background)
        .corner_radius(8)
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let colour = if p.mine { colors.accent } else { colors.text };
                ui.add_sized(
                    [64.0, 22.0],
                    egui::Label::new(
                        RichText::new(p.port.to_string())
                            .monospace()
                            .size(17.0)
                            .strong()
                            .color(colour),
                    ),
                );
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        match &p.process {
                            Some(pr) => {
                                let mut hover = pr.command.clone();
                                if let Some(cwd) = &pr.cwd {
                                    hover.push_str(&format!(
                                        "\n{}",
                                        vyron_core::paths::readable(cwd)
                                    ));
                                }
                                ui.label(RichText::new(&pr.name).strong().color(colors.text))
                                    .on_hover_text(hover);
                                ui.label(
                                    RichText::new(format!("pid {}", pr.pid))
                                        .monospace()
                                        .size(11.5)
                                        .color(colors.text_muted),
                                );
                            }
                            None => {
                                ui.label(RichText::new(t.pt_no_pid).color(colors.text_muted));
                            }
                        }
                        if p.mine {
                            chip(ui, t.pt_project, colors.accent, colors);
                        }
                        if p.open {
                            chip(ui, t.pt_open, colors.warning, colors)
                                .on_hover_text(t.pt_open_why);
                        } else {
                            chip(ui, t.pt_local, colors.text_muted, colors);
                        }
                        if let Some(u) = p.usual {
                            ui.label(RichText::new(u).size(12.0).color(colors.text_muted));
                        }
                    });
                    let mut said = Vec::new();
                    if let Some(a) = &p.answer {
                        said.push(format!("HTTP {}", a.status));
                        if let Some(s) = &a.server {
                            said.push(s.clone());
                        }
                        if let Some(title) = &a.title {
                            said.push(format!("“{title}”"));
                        }
                    }
                    if let Some(pr) = &p.process {
                        if pr.started > 0 && now >= pr.started {
                            said.push(fill(t.pt_for, &[&uptime(now - pr.started)]));
                        }
                        if pr.memory > 0 {
                            said.push(t.size(pr.memory));
                        }
                    }
                    said.push(p.addresses.join(", "));
                    ui.add(
                        egui::Label::new(
                            RichText::new(said.join(" · "))
                                .size(12.0)
                                .color(colors.text_muted),
                        )
                        .truncate(),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.push_id(("port", p.port, p.process.as_ref().map(|p| p.pid)), |ui| {
                        if let Some(pr) = &p.process {
                            if confirm == Some(pr.pid) {
                                let sure = egui::Button::new(
                                    RichText::new(fill(t.pt_sure, &[&pr.name])).color(colors.error),
                                );
                                if ui.add(sure).clicked() {
                                    asked.stop = Some((pr.pid, pr.name.clone()));
                                }
                            } else if ui.button(t.pt_stop).clicked() {
                                asked.confirm = Some(Some(pr.pid));
                            }
                        }
                        if ui.button(t.pt_copy_url).clicked() {
                            asked.copy = Some(p.url());
                        }
                        if p.answer.is_some() && ui.button(t.pt_browser).clicked() {
                            asked.browse = Some(p.url());
                        }
                    });
                });
            });
        });
}

/// A port the project asks for, and whether it is free.
fn wanted_row(
    ui: &mut Ui,
    i: usize,
    w: &Wanted,
    state: &PortMonitorState,
    t: &Strings,
    colors: &Palette,
    asked: &mut Asked,
) {
    let holder = state.ports.iter().find(|p| p.port == w.port);
    let (status, colour) = match holder {
        None => (t.pt_wanted_free.to_owned(), colors.success),
        Some(p) if p.mine => (t.pt_wanted_mine.to_owned(), colors.accent),
        Some(p) => (fill(t.pt_wanted_taken, &[&named(p, t)]), colors.error),
    };
    ui.horizontal(|ui| {
        ui.add_sized(
            [64.0, 18.0],
            egui::Label::new(
                RichText::new(w.port.to_string())
                    .monospace()
                    .strong()
                    .color(colors.text),
            ),
        );
        chip(ui, &status, colour, colors);
        let place = format!("{}:{}", w.file.display(), w.line + 1);
        ui.push_id(("wanted", i), |ui| {
            let link = ui
                .add(
                    egui::Label::new(
                        RichText::new(&place)
                            .monospace()
                            .size(12.0)
                            .color(colors.accent),
                    )
                    .sense(Sense::click()),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if link.clicked() {
                asked.goto = Some((w.file.clone(), w.line));
            }
        });
        ui.add(
            egui::Label::new(
                RichText::new(&w.text)
                    .monospace()
                    .size(12.0)
                    .color(colors.text_muted),
            )
            .truncate(),
        );
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::Process;
    use crate::stage::{self, Folder, Stage};
    use vyron_panel::fake::Fake;

    #[test]
    fn says_how_long() {
        assert_eq!(uptime(40), "40 s");
        assert_eq!(uptime(720), "12 min");
        assert_eq!(uptime(3 * 3600 + 5 * 60), "3 h 05");
        assert_eq!(uptime(2 * 86_400 + 10), "2 d");
    }

    /// A development server of the project, and a database that is not,
    /// on the port the project asks for.
    fn two_ports(folder: &Folder) -> Stage<PortMonitorState> {
        let port = |port: u16, name: &str, mine: bool| Port {
            port,
            addresses: vec![if mine { "0.0.0.0" } else { "127.0.0.1" }.to_owned()],
            process: Some(Process {
                pid: u32::from(port) + 1_000_000,
                name: name.to_owned(),
                // In the middle of a minute: the test may be slow.
                started: jiff::Timestamp::now().as_second() as u64 - 3 * 3600 - 5 * 60 - 20,
                memory: 48 * 1024 * 1024,
                ..Process::default()
            }),
            mine,
            open: mine,
            usual: crate::ports::usual(port),
            answer: mine.then(|| Answer {
                status: 200,
                server: Some("Vite".into()),
                title: Some("Nora's shop".into()),
            }),
        };
        let view = PortMonitorState {
            open: true,
            root: Some(folder.0.clone()),
            read: true,
            live: false,
            ports: vec![port(5173, "node", true), port(5432, "postgres", false)],
            wanted: crate::ports::wanted(&folder.0),
            ..PortMonitorState::default()
        };
        Stage::of(Fake::on(&folder.0), view)
    }

    const COMPOSE: &str = "services:\n  db:\n    ports:\n      - \"5432:5432\"\n";

    #[test]
    fn a_port_taken_from_the_project_is_told_and_leads_to_the_line_that_asks_for_it() {
        let folder = Folder::with(&[
            ("docker-compose.yml", COMPOSE),
            (".env", "PORT=5173\nMAIL_PORT=8025\n"),
        ]);
        let mut stage = two_ports(&folder);
        stage.assert_shows(&["2 ports open · 1 of the project"]);
        stage.assert_shows(&[
            "Port 5432 asked for by docker-compose.yml:4 is already taken by postgres (pid 1005432).",
            "HTTP 200 · Vite · “Nora's shop” · for 3 h 05 · 48.0 MB · 0.0.0.0",
            "PostgreSQL",
        ]);
        // Each port asked for, and who holds it.
        stage.assert_shows(&["held by the project", "taken by postgres (pid 1005432)"]);
        assert!(stage.texts().iter().any(|text| text == "free"), "8025");
        stage.assert_shows(&[".env:1", ".env:2", "MAIL_PORT=8025"]);
        // The free port offered is looked for after the one taken.
        stage.click("Find a free port");
        let (_, said) = stage.host().said.pop().expect("a port");
        let free = said.strip_suffix(" is free (copied).").expect("a free one");
        assert!(free.parse::<u16>().unwrap() > 5432, "{said}");
        stage.click("docker-compose.yml:4");
        let file = folder.0.join("docker-compose.yml");
        assert_eq!(stage.host().places, [(file, 3, 0)]);
        assert!(!stage.view().open);
    }

    #[test]
    fn the_list_is_filtered_and_a_process_is_stopped_only_once_confirmed() {
        let folder = Folder::with(&[]);
        let mut stage = two_ports(&folder);
        stage.assert_shows(&["pid 1005173", "pid 1005432"]);
        // The filter: drawn after the figure of the same name.
        let placed = stage.placed();
        let mine = placed.iter().rfind(|(text, _)| text == "The project's");
        stage.click_at(mine.expect("the filter").1.center());
        stage.assert_shows(&["pid 1005173"]);
        stage.assert_hides(&["postgres"]);
        stage.click("All");
        stage.write("Port, process, command…", "postgres");
        stage.assert_shows(&["pid 1005432"]);
        stage.assert_hides(&["pid 1005173"]);
        stage.write("postgres", "nothing like this");
        stage.assert_shows(&["No port matches."]);
        stage.write("nothing like this", "5173");
        stage.click("Copy the address");
        let said = stage.host().said.pop().map(|(_, text)| text);
        assert_eq!(said.as_deref(), Some("http://localhost:5173/ copied."));
        stage.click("Stop");
        stage.assert_shows(&["Stop node?"]);
        assert!(stage.host().said.is_empty(), "nothing is stopped yet");
    }

    // Elsewhere, the list of the ports is asked to a program of the system.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_server_of_the_project_is_found_with_what_it_answers() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let _ = stream.read(&mut [0; 1024]);
                let page = "<title>Orders of the day</title>";
                let _ = write!(stream, "HTTP/1.0 200 OK\r\nServer: shop-dev\r\n\r\n{page}");
            }
        });
        let env = format!("# The shop\nPORT={port}\n");
        let folder = Folder::with(&[(".env", &env)]);
        let mut stage = Stage::<PortMonitorState>::open(Fake::on(&folder.0));
        stage.wait(|p| p.view.read);
        stage.write("Port, process, command…", &port.to_string());
        stage.assert_shows(&[
            &format!("pid {}", std::process::id()),
            "HTTP 200 · shop-dev · “Orders of the day”",
            "this computer only",
            "held by the project",
            ".env:2",
        ]);
        stage.assert_hides(&["already taken by"]);
    }

    #[test]
    fn it_says_when_no_port_is_free() {
        let folder = Folder::with(&[]);
        let mut stage = two_ports(&folder);
        // The last port, taken here or by another program.
        let _taken = std::net::TcpListener::bind(("127.0.0.1", u16::MAX));
        stage.view().free_from = u16::MAX;
        stage.draw();
        stage.click("Find a free port");
        let said = (Level::Warn, "No free port from 65535 on.".to_owned());
        assert_eq!(stage.host().said, [said]);
    }

    #[test]
    fn the_ports_asked_for_are_those_of_the_project_open() {
        let first = Folder::with(&[("docker-compose.yml", COMPOSE)]);
        let second = Folder::with(&[]);
        let mut stage = two_ports(&first);
        let (job, held) = stage::held(Read {
            ports: Vec::new(),
            wanted: crate::ports::wanted(&first.0),
            answers: Vec::new(),
        });
        stage.view().job = Some(job);
        stage.view().confirm = Some(1_005_173);
        stage.view().read = false;
        stage.goes_to(Some(&second.0));
        assert_eq!(stage.view().confirm, None);
        held.go();
        // What is read is the second.
        stage.wait(|p| p.view.read);
        assert!(stage.view().wanted.is_empty(), "{:?}", stage.view().wanted);
    }
}
