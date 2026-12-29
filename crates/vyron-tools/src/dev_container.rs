//! The development container of the project: what it asks of this computer,
//! shown before anything starts, then its start, its stop and its end
//! (`vyron_container`). The terminals and the tasks of the project run in it
//! once it is joined.

use egui::{Color32, Frame, Margin, RichText, ScrollArea, Ui, vec2};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::Duration;
use vyron_container::{
    Again, Ask, Command, Description, Docker, Fault, Inside, Joined, Moment, Phase, Refused, Seen,
    Source, Step, There, Together, Tools, Unfit, Wrong,
};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_core::paths::shown;
use vyron_core::process::Who;
use vyron_panel::host::{Host, Window};
use vyron_panel::icons;
use vyron_panel::look::Palette;
use vyron_panel::modal::{self, chip};
use vyron_panel::task::{Ended, Task};
use vyron_panel::tool::Tool;

/// How many of the last lines are shown while it starts.
const LINES: usize = 500;

/// What the project describes, and what Docker has of it.
struct Looked {
    files: Vec<PathBuf>,
    /// The description read, among them.
    file: Option<PathBuf>,
    described: Option<Result<Description, Wrong>>,
    there: Result<Option<There>, Fault>,
    /// Its containers, when it has several and they could be read.
    together: Option<Result<Together, Fault>>,
}

/// What is being done with a container.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Doing {
    Start,
    Stop,
    Remove,
}

/// It, going on.
struct Going {
    doing: Doing,
    /// Gives the name of the container when it starts.
    task: Task<Result<Option<String>, Fault>, Step>,
    phase: Option<Phase>,
    command: Option<String>,
    lines: VecDeque<String>,
}

/// What was found to ask more of this computer than was shown.
struct More {
    /// The description, as it was read.
    of: Description,
    asks: Vec<Ask>,
    tools: Option<Tools>,
    /// Whether nothing was made with them yet.
    waits: bool,
}

/// The window of the development container.
#[derive(Default)]
pub struct DevContainerState {
    open: bool,
    root: Option<PathBuf>,
    /// The project is not whole on this computer.
    elsewhere: bool,
    /// The project whose folder was looked at for the status bar, and whether
    /// it describes a container.
    known: Option<(PathBuf, bool)>,
    peeking: Option<Task<bool>>,
    looking: Option<Task<Looked>>,
    looked: Option<Looked>,
    /// What goes on, in the projects left too.
    going: HashMap<PathBuf, Going>,
    /// How it failed last, for the project open.
    fault: Option<Fault>,
    /// What its tools and its Compose files ask too, once they came.
    more: Option<More>,
    /// What is asked a second time.
    sure: Option<Sure>,
}

/// A button that takes something away.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sure {
    Anew,
    Remove,
}

fn look(
    root: &Path,
    chosen: Option<&Path>,
    (docker, held): (Option<&Docker>, bool),
    stop: &Stop,
) -> Looked {
    let files = vyron_container::found(root);
    let there = match docker {
        Some(docker) if !files.is_empty() => docker.there(root, stop),
        Some(_) => Ok(None),
        None => Err(Fault::NoDocker),
    };
    let known = |file: &&Path| files.iter().any(|f| f == file);
    let made = there.as_ref().ok().and_then(Option::as_ref);
    // The one the person chose, or the one there is, or the usual one.
    let file = chosen.filter(known);
    let file = file.or_else(|| made.map(|there| there.file.as_path()).filter(known));
    let file = file.or(files.first().map(PathBuf::as_path));
    let file = file.map(Path::to_path_buf);
    let here = |name: &str| std::env::var(name).ok();
    let described = file
        .as_ref()
        .map(|file| vyron_container::read(root, file, &here));
    let together = match (docker, &described, &there) {
        // Docker reads those of a folder that is trusted.
        (Some(docker), Some(Ok(described)), Ok(_)) if !held => {
            docker.together(root, described, stop)
        }
        _ => None,
    };
    Looked {
        described,
        files,
        file,
        there,
        together,
    }
}

type Stop = std::sync::atomic::AtomicBool;

impl DevContainerState {
    /// Whether the project open describes a container, as far as is known.
    pub fn describes(&self, root: &Path) -> bool {
        self.known
            .as_ref()
            .is_some_and(|(of, yes)| of == root && *yes)
    }

    /// Whether Docker is being asked for this project.
    pub fn is_busy(&self) -> bool {
        self.looking.is_some() || self.peeking.is_some() || !self.going.is_empty()
    }

    fn look(&mut self, host: &dyn Host, chosen: Option<PathBuf>) {
        let (Some(root), Some(rooms)) = (self.root.clone(), host.rooms()) else {
            return;
        };
        let held = host.is_held(&root);
        self.looking = Some(Task::spawn(
            "vyron-container-look",
            &host.repaint(),
            move |w| {
                let docker = rooms.docker();
                let docker = (docker.as_ref(), held);
                look(&root, chosen.as_deref(), docker, w.stop_flag())
            },
        ));
    }

    /// Reads it again, the same description chosen.
    fn look_again(&mut self, host: &dyn Host) {
        let chosen = self.looked.as_ref().and_then(|l| l.file.clone());
        self.look(host, chosen);
    }

    /// Whether the project describes one, for the status bar.
    fn peek(&mut self, host: &dyn Host) {
        let root = host.root();
        if self.known.as_ref().map(|(of, _)| of) == root.as_ref() {
            return;
        }
        self.peeking = None;
        self.known = root.clone().map(|root| (root, false));
        if let Some(root) = root.filter(|_| host.rooms().is_some()) {
            let look = move |_: &_| !vyron_container::found(&root).is_empty();
            let task = Task::spawn("vyron-container-peek", &host.repaint(), look);
            self.peeking = Some(task);
        }
    }

    /// Starts what is described, as the window shows it.
    fn start(&mut self, host: &mut dyn Host, again: Again) {
        let (Some(root), Some(rooms)) = (self.root.clone(), host.rooms()) else {
            return;
        };
        let Some(looked) = &self.looked else {
            return;
        };
        let Some(Ok(described)) = &looked.described else {
            return;
        };
        if self.going.contains_key(&root) || !host.may_run(&root) {
            return;
        }
        if again == Again::Anew {
            rooms.leave(&root);
        }
        self.fault = None;
        let described = described.clone();
        // Those just shown; the ones of a container that is there may have
        // changed since.
        let more = self
            .more
            .take_if(|more| more.of != described || !more.waits);
        drop(more);
        let tools = self.more.as_ref().and_then(|more| more.tools.clone());
        let asks = all_asks(&root, looked, self.more.as_ref());
        let place = host.runs().enter(Who::DevContainer, &root);
        let project = root.clone();
        let task = Task::spawn("vyron-container-start", &host.repaint(), move |w| {
            let docker = rooms.docker().ok_or(Fault::NoDocker)?;
            let mut say = |step| {
                if place.told_to_stop() {
                    w.stop_flag().store(true, Ordering::Relaxed);
                }
                w.send(step);
            };
            // Asked just above, and shown before.
            let seen = Seen {
                tools: tools.as_ref(),
                asks: &asks,
            };
            let stop = w.stop_flag();
            let inside = docker.start(&project, &described, (again, seen), stop, &mut say)?;
            rooms.enter(Joined {
                docker,
                inside,
                name: described.name.clone(),
                root: project,
            });
            Ok(Some(described.name))
        });
        self.goes(root, Doing::Start, task);
    }

    fn goes(
        &mut self,
        root: PathBuf,
        doing: Doing,
        task: Task<Result<Option<String>, Fault>, Step>,
    ) {
        let going = Going {
            doing,
            task,
            phase: None,
            command: None,
            lines: VecDeque::new(),
        };
        self.going.insert(root, going);
    }

    /// Stops the container, or takes it away with its image.
    fn end(&mut self, host: &mut dyn Host, doing: Doing) {
        let (Some(root), Some(rooms)) = (self.root.clone(), host.rooms()) else {
            return;
        };
        let there = self.looked.as_ref().and_then(|l| l.there.as_ref().ok());
        let Some(Some(there)) = there else {
            return;
        };
        if self.going.contains_key(&root) {
            return;
        }
        rooms.leave(&root);
        self.fault = None;
        let (there, project) = (there.clone(), root.clone());
        let task = Task::spawn("vyron-container-end", &host.repaint(), move |_| {
            let docker = rooms.docker().ok_or(Fault::NoDocker)?;
            if doing == Doing::Stop {
                docker.stop(&there)?;
            } else {
                docker.remove(&there)?;
                // Made here, from a file or with tools, it has its own images.
                docker.remove_images(&project, &there.file)?;
            }
            Ok(None)
        });
        self.goes(root, doing, task);
    }

    fn poll_going(&mut self, host: &mut dyn Host) {
        let t = host.strings();
        let mut over = Vec::new();
        for (root, going) in &mut self.going {
            let ended = going.task.poll();
            for step in going.task.items() {
                match step {
                    Step::Begins(phase) => {
                        going.phase = Some(phase);
                        going.command = None;
                    }
                    Step::Runs(command) => going.command = Some(command),
                    Step::Line(line) => going.lines.push_back(line),
                }
            }
            let beyond = going.lines.len().saturating_sub(LINES);
            going.lines.drain(..beyond);
            if let Some(ended) = ended {
                over.push((root.clone(), going.doing, ended));
            }
        }
        for (root, doing, ended) in over {
            self.going.remove(&root);
            let mine = host.root().as_ref() == Some(&root);
            let said = match ended {
                Ended::Done(Ok(Some(name))) => {
                    if let Some(more) = self.more.as_mut().filter(|_| mine) {
                        more.waits = false;
                    }
                    Some((Level::Info, fill(t.cn_ready, &[&name])))
                }
                Ended::Done(Err(fault @ (Fault::Asks(_) | Fault::More(_)))) => {
                    let said = told(&fault, t);
                    if mine {
                        self.asks_more(&root, fault);
                    }
                    Some((Level::Warn, said))
                }
                Ended::Done(Ok(None) | Err(Fault::Stopped)) => None,
                Ended::Done(Err(fault)) => {
                    let said = told(&fault, t);
                    if mine {
                        self.fault = Some(fault);
                    }
                    Some((Level::Warn, said))
                }
                Ended::Lost => Some((Level::Error, fill(t.task_lost, &[&t.cn_title]))),
            };
            if doing == Doing::Start {
                host.run_over(&root, said);
            } else if let Some((level, said)) = said {
                host.say(level, said);
            }
            if mine && self.open {
                self.look_again(host);
            }
        }
    }

    /// Keeps what was just found, with what was before for this description.
    fn asks_more(&mut self, root: &Path, fault: Fault) {
        let described = self.looked.as_ref().and_then(|l| l.described.as_ref());
        let Some(Ok(described)) = described else {
            return;
        };
        let kept = self.more.take().filter(|more| more.of == *described);
        let mut more = kept.unwrap_or_else(|| More {
            of: described.clone(),
            asks: Vec::new(),
            tools: None,
            waits: true,
        });
        match fault {
            Fault::Asks(tools) => {
                more.asks.extend(tools.asks(root, described));
                more.tools = Some(tools);
            }
            Fault::More(asks) => more.asks.extend(asks),
            _ => {}
        }
        self.more = Some(more);
    }

    fn poll_look(&mut self, host: &mut dyn Host) {
        if let Some(ended) = self.peeking.as_mut().and_then(Task::poll) {
            self.peeking = None;
            if let (Ended::Done(yes), Some((_, known))) = (ended, &mut self.known) {
                *known = yes;
            }
        }
        if let Some(ended) = self.looking.as_mut().and_then(Task::poll) {
            self.looking = None;
            if let Ended::Done(looked) = ended {
                // One that was stopped elsewhere is not joined any more.
                if let (Some(root), Ok(there)) = (&self.root, &looked.there)
                    && let Some(rooms) = host.rooms()
                    && let Some(joined) = rooms.of(root)
                    && !there
                        .as_ref()
                        .is_some_and(|there| there.running && there.id == joined.inside.id)
                {
                    rooms.leave(root);
                }
                self.looked = Some(looked);
            }
        }
    }
}

impl Tool for DevContainerState {
    fn is_open(&self) -> bool {
        self.open
    }

    fn show(&mut self, host: &mut dyn Host) {
        self.open = true;
        self.sure = None;
        let root = host.root();
        if root != self.root {
            (self.looked, self.fault, self.more) = (None, None, None);
            self.root = root;
        }
        self.elsewhere = host.rooms().is_none();
        self.look_again(host);
    }

    fn at_work(&self, t: &'static Strings) -> Option<String> {
        let going = self.root.as_ref().and_then(|root| self.going.get(root));
        going.map(|_| t.cn_title.to_owned())
    }

    fn away(&self, left: &Path) -> Option<String> {
        let going = self.going.get(left)?;
        let started = going.doing == Doing::Start && !going.task.stopping();
        started.then(|| going.command.clone().unwrap_or_else(|| "docker".to_owned()))
    }

    fn leave(&mut self, host: &mut dyn Host, left: &Path) {
        if !host.goes_on(left)
            && let Some(going) = self.going.get(left)
        {
            going.task.stop();
        }
        *self = Self {
            open: self.open,
            going: std::mem::take(&mut self.going),
            ..Self::default()
        };
    }

    fn close(&mut self) {
        self.open = false;
    }

    fn poll(&mut self, host: &mut dyn Host) {
        self.peek(host);
        self.poll_going(host);
        self.poll_look(host);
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

/// Why it did not work, in one line.
fn told(fault: &Fault, t: &Strings) -> String {
    match fault {
        Fault::NoDocker => t.cn_no_docker.to_owned(),
        Fault::Silent(_) => t.cn_silent.to_owned(),
        Fault::Failed { phase, code, .. } => {
            let code = code.map_or_else(|| "?".to_owned(), |c| c.to_string());
            fill(t.cn_failed, &[&at(*phase, t), &code])
        }
        Fault::Tool(name, why) => fill(t.cn_tool_failed, &[name, &refused(why, t)]),
        Fault::Asks(_) => t.cn_tools_ask.to_owned(),
        Fault::More(_) => t.cn_compose_asks.to_owned(),
        Fault::Unfit(Unfit::Absent) => t.cn_no_compose.to_owned(),
        Fault::Unfit(Unfit::NoService(name)) => fill(t.cn_no_service, &[name]),
        Fault::Unfit(Unfit::NoProject(name)) => fill(t.cn_no_project, &[name]),
        Fault::Stopped => t.cn_stopped.to_owned(),
    }
}

fn refused(why: &Refused, t: &Strings) -> String {
    match why {
        Refused::Name => t.cn_t_name.to_owned(),
        Refused::Account => t.cn_t_account.to_owned(),
        Refused::Answer(said) => fill(t.cn_t_answer, &[said]),
        Refused::Broken(what) => fill(t.cn_t_broken, &[what]),
        Refused::Changed => t.cn_t_changed.to_owned(),
        Refused::Loop => t.cn_t_loop.to_owned(),
    }
}

fn at(phase: Phase, t: &Strings) -> String {
    match phase {
        Phase::Here => t.cn_p_here.to_owned(),
        Phase::Reading => t.cn_p_reading.to_owned(),
        Phase::Getting => t.cn_p_getting.to_owned(),
        Phase::Building => t.cn_p_building.to_owned(),
        Phase::Fetching => t.cn_p_fetching.to_owned(),
        Phase::Adding => t.cn_p_adding.to_owned(),
        Phase::Starting => t.cn_p_starting.to_owned(),
        Phase::Inside(moment) => fill(t.cn_p_inside, &[&moment.name()]),
    }
}

fn wrong(wrong: &Wrong, t: &Strings) -> String {
    match wrong {
        Wrong::Unreadable(why) => fill(t.cn_w_unreadable, &[why]),
        Wrong::NotJson(line) => fill(t.cn_w_json, &[line]),
        Wrong::NoImage => t.cn_w_no_image.to_owned(),
        Wrong::Shape(name) => fill(t.cn_w_shape, &[name]),
    }
}

/// All that a start asks of this computer, as far as is known, once each: what
/// opens it comes first.
fn all_asks(root: &Path, looked: &Looked, more: Option<&More>) -> Vec<Ask> {
    let Some(Ok(described)) = &looked.described else {
        return Vec::new();
    };
    let together = looked.together.as_ref().and_then(|read| read.as_ref().ok());
    let more = more.filter(|more| more.of == *described);
    let mut asks: Vec<Ask> = Vec::new();
    let found = together.into_iter().flat_map(|together| &together.asks);
    let found = found.chain(more.into_iter().flat_map(|more| &more.asks));
    for ask in described.asks(root).iter().chain(found) {
        if !asks.contains(ask) {
            asks.push(ask.clone());
        }
    }
    asks.sort_by_key(|ask| !ask.is_serious());
    asks
}

fn asked(ask: &Ask, t: &Strings) -> String {
    match ask {
        Ask::RunsHere(command) => fill(t.cn_runs_here, &[command]),
        Ask::AllRights => t.cn_all_rights.to_owned(),
        Ask::Folder(folder) => fill(t.cn_mount, &[folder]),
        Ask::Reads(folder) => fill(t.cn_mount_read, &[folder]),
        Ask::Option(option) => fill(t.cn_option, &[option]),
        Ask::Right(right) => fill(t.cn_right, &[right]),
        Ask::Variable(name) => fill(t.cn_variable, &[name]),
        Ask::Port(port) => match port.strip_prefix("127.0.0.1:") {
            Some(port) => {
                let (here, there) = port.split_once(':').unwrap_or((port, port));
                let same = here == there;
                fill(t.cn_port, &[&if same { here } else { port }])
            }
            None => fill(t.cn_port_network, &[port]),
        },
    }
}

enum Action {
    Start(Again),
    Halt,
    End(Doing),
    Terminal,
    Choose(PathBuf),
    Open(PathBuf),
}

fn window(
    me: &mut DevContainerState,
    host: &mut dyn Host,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) -> bool {
    if !me.open {
        return false;
    }
    if me.is_busy() {
        ctx.request_repaint_after(Duration::from_millis(150));
    }
    let root = me.root.as_deref();
    let joined = root.and_then(|root| host.rooms()?.of(root));
    let joined = joined.map(|joined| joined.inside.clone());
    let mut action = None;
    let header = modal::show(
        ctx,
        "vyron-dev-container",
        t,
        colors,
        (icons::CONTAINER, t.cn_title, ""),
        (860.0, 720.0),
        Some(t.pw_refresh),
        |ui| action = contents(ui, me, joined.as_ref(), t, colors),
    );
    let mut closed = header.close;
    if header.refresh && me.looking.is_none() {
        me.look_again(host);
    }
    match action {
        Some(Action::Start(again)) => me.start(host, again),
        Some(Action::Halt) => {
            let root = me.root.as_ref();
            if let Some(going) = root.and_then(|root| me.going.get(root)) {
                going.task.stop();
            }
        }
        Some(Action::End(doing)) => me.end(host, doing),
        Some(Action::Terminal) => {
            closed = true;
            host.show_window(Window::Terminal);
        }
        Some(Action::Choose(file)) => me.look(host, Some(file)),
        Some(Action::Open(path)) => {
            closed = true;
            host.open_path(path);
        }
        None => {}
    }
    if closed {
        me.open = false;
    }
    closed
}

fn muted(text: impl Into<String>, colors: &Palette) -> RichText {
    RichText::new(text).size(12.0).color(colors.text_muted)
}

fn plain(text: impl Into<String>, color: Color32) -> RichText {
    RichText::new(text).size(13.0).color(color)
}

fn contents(
    ui: &mut Ui,
    state: &mut DevContainerState,
    joined: Option<&Inside>,
    t: &Strings,
    colors: &Palette,
) -> Option<Action> {
    ui.label(muted(t.cn_intro, colors));
    ui.add_space(8.0);
    let Some(root) = state.root.clone() else {
        ui.label(plain(t.tm_no_folder, colors.text));
        return None;
    };
    if state.elsewhere {
        ui.label(plain(t.cn_elsewhere, colors.text));
        return None;
    }
    let going = state.going.get(&root);
    let Some(looked) = &state.looked else {
        ui.horizontal(|ui| {
            vyron_panel::spinner::spinner(ui);
            ui.label(plain(t.cn_looking, colors.text));
        });
        return None;
    };
    let Some(file) = &looked.file else {
        ui.label(plain(t.cn_none, colors.text));
        return None;
    };
    let mut action = None;
    ui.horizontal_wrapped(|ui| {
        if looked.files.len() > 1 {
            let list = egui::ComboBox::from_id_salt("vyron-container-which")
                .selected_text(shown(&root.join(file), Some(&root)))
                .width(320.0);
            let list = ui.add_enabled_ui(going.is_none(), |ui| {
                list.show_ui(ui, |ui| {
                    for one in &looked.files {
                        let name = shown(&root.join(one), Some(&root));
                        if ui.selectable_label(one == file, name).clicked() {
                            action = Some(Action::Choose(one.clone()));
                        }
                    }
                })
            });
            list.inner
                .response
                .widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, t.cn_which));
        } else {
            ui.label(muted(shown(&root.join(file), Some(&root)), colors).monospace());
        }
        if ui.button(RichText::new(t.cn_open).size(12.0)).clicked() {
            action = Some(Action::Open(root.join(file)));
        }
    });
    ui.add_space(6.0);
    let described = match &looked.described {
        Some(Ok(described)) => described,
        Some(Err(why)) => {
            ui.label(plain(wrong(why, t), colors.error));
            return action;
        }
        None => return action,
    };
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(&described.name).size(16.0).strong());
        let (text, color) = match &looked.there {
            _ if joined.is_some() => (t.cn_joined, colors.success),
            Ok(Some(there)) if there.running => (t.cn_running, colors.accent),
            Ok(Some(_)) => (t.cn_stopped, colors.text_muted),
            Ok(None) => (t.cn_absent, colors.text_muted),
            Err(_) => ("", colors.text_muted),
        };
        if !text.is_empty() {
            chip(ui, text, color, colors);
        }
    });
    let from = match &described.source {
        Source::Image(image) => fill(t.cn_from_image, &[image]),
        Source::Build(build) => fill(t.cn_from_file, &[&shown(&build.file, Some(&root))]),
        Source::Compose(compose) => {
            let files = compose.files.iter().map(|file| shown(file, Some(&root)));
            let files = files.collect::<Vec<_>>().join(", ");
            fill(t.cn_from_compose, &[&files, &compose.service])
        }
    };
    let together = looked.together.as_ref();
    let folder = match together {
        Some(Ok(together)) => &together.folder,
        _ => &described.folder,
    };
    ui.label(muted(
        match folder.is_empty() {
            true => from,
            false => format!("{from} · {}", fill(t.cn_folder, &[folder])),
        },
        colors,
    ));
    if let Some(Ok(together)) = together
        && together.names.len() > 1
    {
        let others = together.names[1..].join(", ");
        ui.label(muted(fill(t.cn_with, &[&others]), colors));
    }
    ui.add_space(8.0);
    match &looked.there {
        Err(fault) => {
            ui.label(plain(told(fault, t), colors.warning));
            if let Fault::Silent(said) = fault {
                output(ui, "vyron-container-silent", said.lines(), colors);
            }
        }
        Ok(there) => {
            let has = (there.as_ref(), joined.is_some());
            let picked = buttons(ui, described, has, going, &mut state.sure, t, colors);
            action = picked.or(action);
        }
    }
    ui.add_space(8.0);
    if let Some(going) = going {
        progress(ui, going, t, colors);
        return action;
    }
    if let Some(fault) = &state.fault {
        ui.label(plain(told(fault, t), colors.error));
        if let Fault::Failed { said, .. } | Fault::Silent(said) = fault {
            output(ui, "vyron-container-said", said.lines(), colors);
        }
        ui.add_space(8.0);
    }
    let more = state.more.as_ref().filter(|more| more.of == *described);
    if let Some(more) = more.filter(|more| more.waits) {
        let text = match more.tools {
            Some(_) => t.cn_tools_ask,
            None => t.cn_compose_asks,
        };
        ui.label(plain(text, colors.warning));
        ui.add_space(8.0);
    }
    if state.fault.is_none() && matches!(described.source, Source::Compose(_)) {
        match &looked.together {
            Some(Ok(_)) => {}
            Some(Err(fault @ Fault::Unfit(_))) => {
                ui.label(plain(told(fault, t), colors.warning));
            }
            // A command of the project may write what is not there yet.
            other => {
                ui.label(plain(t.cn_compose_unread, colors.warning));
                if let Some(Err(Fault::Failed { said, .. })) = other {
                    output(ui, "vyron-container-compose", said.lines(), colors);
                }
            }
        }
        ui.add_space(4.0);
    }
    let asks = all_asks(&root, looked, state.more.as_ref());
    ScrollArea::vertical()
        .id_salt("vyron-container-asks")
        .auto_shrink([false, true])
        .show(ui, |ui| details(ui, (described, &asks), joined, t, colors));
    action
}

/// What can be done now.
fn buttons(
    ui: &mut Ui,
    described: &Description,
    (there, joined): (Option<&There>, bool),
    going: Option<&Going>,
    sure: &mut Option<Sure>,
    t: &Strings,
    colors: &Palette,
) -> Option<Action> {
    let mut action = None;
    let main = |icon: &str, label: &str, color: Color32| {
        let text = RichText::new(format!("{icon}  {label}")).size(13.0);
        egui::Button::new(text.color(colors.accent_text))
            .fill(color)
            .corner_radius(8)
            .min_size(vec2(120.0, 28.0))
    };
    // The description may have changed since, or be another one.
    let changed = there.is_some_and(|there| there.print != described.print);
    ui.horizontal_wrapped(|ui| {
        if let Some(going) = going {
            *sure = None;
            // What stops or takes away is short, and not to be cut.
            let can = going.doing == Doing::Start && !going.task.stopping();
            let button = main(icons::STOP, t.cn_stop, colors.error);
            if ui.add_enabled(can, button).clicked() {
                action = Some(Action::Halt);
            }
            return;
        }
        if joined {
            let button = main(icons::TERMINAL, t.cn_terminal, colors.accent);
            if ui.add(button).clicked() {
                action = Some(Action::Terminal);
            }
        } else {
            let running = there.is_some_and(|there| there.running);
            let label = if running { t.cn_join } else { t.cn_start };
            if ui.add(main(icons::PLAY, label, colors.accent)).clicked() {
                action = Some(Action::Start(Again::AsItIs));
            }
        }
        let Some(there) = there else {
            return;
        };
        if there.running && ui.button(t.cn_stop).clicked() {
            action = Some(Action::End(Doing::Stop));
        }
        let mut twice = |ui: &mut Ui, what, label, hint| {
            let asks = *sure == Some(what);
            let text = match asks {
                true => RichText::new(format!("{label} : {}", t.cn_sure)).color(colors.error),
                false => RichText::new(label),
            };
            let clicked = ui.button(text).on_hover_text(hint).clicked();
            if clicked {
                *sure = (!asks).then_some(what);
            }
            clicked && asks
        };
        if twice(ui, Sure::Anew, t.cn_anew, t.cn_anew_hint) {
            action = Some(Action::Start(Again::Anew));
        }
        if twice(ui, Sure::Remove, t.cn_remove, t.cn_remove_hint) {
            action = Some(Action::End(Doing::Remove));
        }
    });
    if changed && going.is_none() {
        ui.add_space(4.0);
        ui.label(plain(t.cn_changed, colors.warning));
    }
    match sure {
        Some(Sure::Anew) => drop(ui.label(muted(t.cn_anew_hint, colors))),
        Some(Sure::Remove) => drop(ui.label(muted(t.cn_remove_hint, colors))),
        None => {}
    }
    action
}

fn progress(ui: &mut Ui, going: &Going, t: &Strings, colors: &Palette) {
    ui.horizontal_wrapped(|ui| {
        vyron_panel::spinner::spinner(ui);
        let phase = going.phase.map(|phase| at(phase, t));
        let text = phase.unwrap_or_else(|| t.cn_looking.to_owned());
        ui.label(plain(text, colors.text));
    });
    if let Some(command) = &going.command {
        ui.label(muted(command, colors).monospace());
    }
    ui.add_space(6.0);
    if !going.lines.is_empty() {
        let lines = going.lines.iter().map(String::as_str);
        output(ui, "vyron-container-lines", lines, colors);
    }
}

fn output<'a>(ui: &mut Ui, id: &str, lines: impl Iterator<Item = &'a str>, colors: &Palette) {
    let text = lines.collect::<Vec<_>>().join("\n");
    Frame::new()
        .fill(colors.background)
        .corner_radius(8)
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            ScrollArea::vertical()
                .id_salt(id)
                .max_height(360.0)
                .auto_shrink([false, true])
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    ui.add(egui::Label::new(muted(text, colors).monospace()).wrap());
                });
        });
}

/// What the description says: what it asks, what it runs, what is not done.
fn details(
    ui: &mut Ui,
    (described, asks): (&Description, &[Ask]),
    joined: Option<&Inside>,
    t: &Strings,
    colors: &Palette,
) {
    let title = |ui: &mut Ui, text: &str| {
        ui.add_space(8.0);
        ui.label(RichText::new(text).size(13.0).strong());
        ui.add_space(2.0);
    };
    let row = |ui: &mut Ui, (icon, color): (&str, Color32), text: String| {
        ui.horizontal_top(|ui| {
            ui.label(plain(icon, color));
            ui.add(egui::Label::new(plain(text, colors.text)).wrap());
        });
    };
    if joined.is_some() {
        ui.label(muted(t.cn_used_by, colors));
    }
    title(ui, t.cn_asks);
    if asks.is_empty() {
        ui.label(muted(t.cn_asks_nothing, colors));
    }
    for ask in asks {
        let look = match ask.is_serious() {
            true => (icons::WARNING, colors.warning),
            false => (icons::INFO, colors.text_muted),
        };
        row(ui, look, asked(ask, t));
    }
    if !described.tools.is_empty() {
        title(ui, t.cn_tools);
        for tool in &described.tools {
            let look = (icons::TOOLS, colors.text_muted);
            row(ui, look, tool.shown());
        }
    }
    if !described.inside.is_empty() {
        title(ui, t.cn_inside);
        for (moment, commands) in &described.inside {
            for command in commands {
                run(ui, *moment, command, colors);
            }
        }
    }
    let by_image = joined.map_or(&[][..], |inside| &inside.left_out);
    if !described.left_out.is_empty() || !by_image.is_empty() {
        title(ui, t.cn_left_out);
        let look = (icons::INFO, colors.text_muted);
        for name in &described.left_out {
            row(ui, look, name.clone());
        }
        for name in by_image {
            row(ui, look, fill(t.cn_image_asks, &[name]));
        }
    }
}

fn run(ui: &mut Ui, moment: Moment, command: &Command, colors: &Palette) {
    ui.horizontal_top(|ui| {
        ui.label(muted(moment.name(), colors));
        let text = plain(command.shown(), colors.text).monospace();
        ui.add(egui::Label::new(text).wrap());
    });
}

#[cfg(test)]
mod tests;
