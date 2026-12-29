//! The commands the person made: several gestures under one name, done one
//! after the other. A step begins once the one before is over; the first one
//! that fails, or a window that waits for an answer, stops the rest.
//!
//! They come from the settings of the person only, never from a project, and
//! what they start goes through the same questions as by hand.

use crate::keys;
use crate::look::Palette;
use crate::tasks::Begun;
use crate::workbench::Workbench;
use egui::{Event, Modifiers};
use std::time::{Duration, Instant};
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_core::process::Ended;
use vyron_core::steps::{MOST, Step};
use vyron_core::{CommandId, Strings};
use vyron_editor_view::lsp::Pending;
use vyron_filesystem::tasks;
use vyron_panels::own::{Choice, Form, Given, Listens, Wants};

/// How many frames a window that closes, or a text that takes the keyboard,
/// is given.
const FRAMES: u16 = 30;
/// How long a formatting is waited for: a server may never answer.
const FORMATS: Duration = Duration::from_secs(10);

/// One of them, while it runs.
#[derive(Debug)]
pub(crate) struct Run {
    name: String,
    steps: Vec<Step>,
    /// The step that comes.
    next: usize,
    /// The task of the step before, until it ends.
    task: Option<String>,
    /// The step before asked for what was copied, some frames ago.
    pasting: Option<u16>,
    /// For how many frames something has been in the way.
    held: u16,
    /// Since when the step before is over but for what it began.
    since: Instant,
    /// What went wrong since the step before began, and what was only said.
    wrong: Option<String>,
    warned: Option<String>,
}

/// What a frame did for the step that comes.
enum Turn {
    /// It waits, until this moment at the latest.
    Waits(Duration),
    /// It is done.
    Done,
    /// It cannot be.
    Stops(String),
}

impl Run {
    /// Something was said while it runs: it may be why it stops.
    pub(crate) fn hears(&mut self, level: Level, text: &str) {
        let kept = match level {
            Level::Error => &mut self.wrong,
            Level::Warn => &mut self.warned,
            _ => return,
        };
        kept.get_or_insert_with(|| text.to_owned());
    }
}

impl Workbench {
    /// Runs the command of the person that has this name.
    pub(crate) fn run_own(&mut self, name: &str) {
        let t = self.strings();
        if let Some(run) = &self.navigation.own_run {
            let text = fill(t.own_busy, &[&run.name]);
            self.say(Level::Info, text);
            return;
        }
        if self.navigation.macros.is_recording() {
            self.say(Level::Info, t.own_recording.to_owned());
            return;
        }
        let mut all = self.config.settings.commands.iter();
        let Some(own) = all.find(|own| own.name == name) else {
            return;
        };
        let steps = own.steps.iter().take(MOST).map(|line| Step::read(line));
        let steps: Vec<Step> = steps.collect();
        // Before the first one is done: half of it is not what was wanted.
        let unknown = steps.iter().enumerate().find_map(|(i, step)| match step {
            Step::Unknown(line) => Some((i + 1, line)),
            _ => None,
        });
        if let Some((at, line)) = unknown {
            let why = fill(t.own_w_unknown, &[line]);
            let text = fill(t.own_stopped, &[&name, &at, &steps.len(), &why]);
            self.say(Level::Warn, text);
            return;
        }
        if steps.is_empty() {
            self.say(Level::Info, t.own_bad_steps.to_owned());
            return;
        }
        self.message = None;
        self.navigation.own_run = Some(Run {
            name: name.to_owned(),
            steps,
            next: 0,
            task: None,
            pasting: None,
            held: 0,
            since: Instant::now(),
            wrong: None,
            warned: None,
        });
    }

    /// The person wants no more of its steps. The task it waits for goes on.
    pub(crate) fn stop_own(&mut self) {
        if let Some(run) = self.navigation.own_run.take() {
            let text = fill(self.strings().own_given_up, &[&run.name]);
            self.say(Level::Info, text);
        }
    }

    /// What it does now, for the status bar.
    pub(crate) fn own_running(&self) -> Option<String> {
        let t = self.strings();
        let run = self.navigation.own_run.as_ref()?;
        Some(match &run.task {
            Some(task) => fill(t.own_waits, &[&run.name, task]),
            None => {
                let at = run.next.max(1);
                fill(t.own_running, &[&run.name, &at, &run.steps.len()])
            }
        })
    }

    /// Does the next step, when the one before is over: before the frame is
    /// drawn, so that the text gets the keys.
    pub(crate) fn own_tick(&mut self, ctx: &egui::Context) {
        let Some(run) = &self.navigation.own_run else {
            return;
        };
        // What goes wrong is of the step before, until the next one begins.
        let (name, mut at, of) = (run.name.clone(), run.next, run.steps.len());
        let turn = match self.own_waits(ctx) {
            Some(turn) => turn,
            None => {
                let step = self.navigation.own_run.as_mut().and_then(|run| {
                    (run.wrong, run.warned) = (None, None);
                    run.steps.get(run.next).cloned()
                });
                match step {
                    Some(step) => {
                        at += 1;
                        self.own_step(ctx, step)
                    }
                    // The last one is over, and nothing went wrong.
                    None => {
                        self.navigation.own_run = None;
                        return;
                    }
                }
            }
        };
        match turn {
            Turn::Waits(most) => ctx.request_repaint_after(most),
            Turn::Done => {
                if let Some(run) = &mut self.navigation.own_run {
                    run.next += 1;
                    run.held = 0;
                    run.since = Instant::now();
                }
                ctx.request_repaint();
            }
            Turn::Stops(why) => {
                self.navigation.own_run = None;
                let t = self.strings();
                let at = at.clamp(1, of);
                let text = fill(t.own_stopped, &[&name, &at, &of, &why]);
                self.say(Level::Warn, text);
            }
        }
    }

    /// What the step before still does, if it does, and whether it went wrong;
    /// none once the next one can begin.
    fn own_waits(&mut self, ctx: &egui::Context) -> Option<Turn> {
        let soon = Turn::Waits(Duration::ZERO);
        let t = self.strings();
        // What it was asked is done at the end of the frame.
        if !self.queue.is_empty() {
            return Some(soon);
        }
        let run = self.navigation.own_run.as_mut()?;
        if let Some(why) = run.wrong.take() {
            return Some(Turn::Stops(why));
        }
        if let Some(frames) = &mut run.pasting {
            // The window gives it at the next frame, or never when nothing was
            // copied.
            *frames += 1;
            if *frames <= 2 {
                return Some(soon);
            }
            run.pasting = None;
        }
        let last = run.next >= run.steps.len();
        let since = run.since;
        if run.task.is_some() {
            // The last one is not waited for: its terminal says how it ends.
            if !last {
                return self.own_task_waits();
            }
            run.task = None;
        }
        let formats = since.elapsed() < FORMATS && self.is_formatting();
        let works = formats
            || self.navigation.macros.is_playing()
            || self.app.extensions.running.is_some()
            || self.docs.iter().any(|doc| doc.saving.is_some());
        if works {
            return Some(Turn::Waits(Duration::from_millis(50)));
        }
        if last {
            return None;
        }
        // Keys would go to it, and the rest would be done behind its back.
        let asks = self.app.confirm.is_some()
            || self.app.palette.is_some()
            || self.running.kits.asks()
            || crate::modal::is_open(ctx);
        let run = self.navigation.own_run.as_mut()?;
        if asks {
            run.held += 1;
            return Some(match run.held > FRAMES {
                true => Turn::Stops(t.own_w_window.to_owned()),
                false => soon,
            });
        }
        None
    }

    /// The same, for the task of the step before.
    fn own_task_waits(&mut self) -> Option<Turn> {
        let t = self.strings();
        let run = self.navigation.own_run.as_ref()?;
        let title = run.task.clone()?;
        let warned = run.warned.clone();
        let later = Turn::Waits(Duration::from_millis(200));
        let not_started = || fill(t.own_w_not_started, &[&title]);
        let ended = match &self.running.tasks.begun {
            // The versions the project asks for are being looked at.
            None if self.running.kits.looks() => return Some(later),
            None if self.running.kits.asks() => {
                return Some(Turn::Stops(t.own_w_window.to_owned()));
            }
            None => return Some(Turn::Stops(warned.unwrap_or_else(not_started))),
            Some(Begun { run: None }) => {
                return Some(Turn::Stops(fill(t.own_w_unseen, &[&title])));
            }
            Some(begun) => {
                let tabs = self.running.terminal.tabs.iter();
                let tab = tabs.into_iter().find(|tab| tab.run == begun.run);
                match tab.map(|tab| (tab.over(), tab.error.is_some())) {
                    Some((Some((ended, _)), _)) => ended.clone(),
                    Some((None, false)) => return Some(later),
                    Some((None, true)) => return Some(Turn::Stops(not_started())),
                    // Its terminal was closed.
                    None => Ended::Stopped,
                }
            }
        };
        if !matches!(ended, Ended::Succeeded) {
            return Some(Turn::Stops(fill(t.own_w_failed, &[&title])));
        }
        self.navigation.own_run.as_mut()?.task = None;
        Some(Turn::Waits(Duration::ZERO))
    }

    /// Whether a document is being formatted, to be saved or not.
    fn is_formatting(&self) -> bool {
        let lsp = &self.language.lsp;
        !lsp.format_saves.is_empty()
            || self.language.ruff.is_running()
            || (lsp.pending.values()).any(|p| matches!(p, Pending::Format { .. }))
    }

    /// Does this step.
    fn own_step(&mut self, ctx: &egui::Context, step: Step) -> Turn {
        // What is offered while typing takes Enter and Tab: a person sees it,
        // these steps do not.
        self.language.lsp.menu = None;
        self.ai.inline = None;
        match step {
            Step::Command(command) => {
                self.queue.push(command);
                Turn::Done
            }
            Step::Keys(shortcut) => {
                let mac = ctx.os() == egui::os::OperatingSystem::Mac;
                match keys::pressed(&shortcut, mac) {
                    Some(event) => self.own_presses(ctx, event),
                    None => match self.own_has_keyboard(ctx) {
                        Turn::Done => {
                            ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
                            if let Some(run) = &mut self.navigation.own_run {
                                run.pasting = Some(0);
                            }
                            Turn::Done
                        }
                        turn => turn,
                    },
                }
            }
            // Typed, what is after the end of a line would be left out.
            Step::Text(text) if text.contains('\n') => self.own_presses(ctx, Event::Paste(text)),
            Step::Text(text) => self.own_presses(ctx, Event::Text(text)),
            Step::Task(title) => self.own_runs_task(title),
            Step::Extension { id, command } => {
                let locale = self.config.settings.locale();
                let there = self.app.extensions.commands(locale);
                let mut there = there.iter();
                if !there.any(|one| one.extension == id && one.command == command) {
                    let text = self.strings().own_w_extension;
                    return Turn::Stops(fill(text, &[&format!("{id}/{command}")]));
                }
                self.run_extension(&id, &command);
                Turn::Done
            }
            Step::Unknown(line) => Turn::Stops(fill(self.strings().own_w_unknown, &[&line])),
        }
    }

    /// Gives the keyboard to the text: done once it has it.
    fn own_has_keyboard(&mut self, ctx: &egui::Context) -> Turn {
        let t = self.strings();
        let there = match self.active_document() {
            _ if self.neovim_running() => Some(crate::nvim_view::screen_id()),
            Some(doc) if self.text_shown() => Some(crate::editor::id(doc.id, self.navigation.pane)),
            _ => None,
        };
        let Some(there) = there else {
            return Turn::Stops(t.own_w_editor.to_owned());
        };
        if ctx.memory(|m| m.focused()) == Some(there) {
            return Turn::Done;
        }
        if self.neovim_running() {
            ctx.memory_mut(|m| m.request_focus(there));
        } else {
            self.focus_editor = true;
        }
        let Some(run) = &mut self.navigation.own_run else {
            return Turn::Done;
        };
        run.held += 1;
        match run.held > FRAMES {
            true => Turn::Stops(t.own_w_editor.to_owned()),
            false => Turn::Waits(Duration::ZERO),
        }
    }

    /// Types this in the text.
    fn own_presses(&mut self, ctx: &egui::Context, event: Event) -> Turn {
        let turn = self.own_has_keyboard(ctx);
        if matches!(turn, Turn::Done) {
            ctx.input_mut(|i| i.events.push(event));
        }
        turn
    }

    /// Runs the task of the project that has this title.
    fn own_runs_task(&mut self, title: String) -> Turn {
        let t = self.strings();
        let Some(root) = self.open_root() else {
            return Turn::Stops(t.tasks_no_folder.to_owned());
        };
        if !self.may_run_in(&root) {
            let run = self.navigation.own_run.as_ref();
            let warned = run.and_then(|run| run.warned.clone());
            let not_started = || fill(t.own_w_not_started, &[&title]);
            return Turn::Stops(warned.unwrap_or_else(not_started));
        }
        let rooms = &self.running.rooms;
        let (list, _) = rooms.written(&root, || tasks::detect(&root));
        let Some(task) = list.into_iter().find(|task| task.title() == title) else {
            return Turn::Stops(fill(t.own_w_no_task, &[&title]));
        };
        self.running.tasks.begun = None;
        if let Some(run) = &mut self.navigation.own_run {
            run.task = Some(title);
        }
        self.run_task(task);
        Turn::Done
    }

    /// The commands of the person whose shortcut was just pressed. `free` is
    /// false when something else has the keyboard.
    pub(crate) fn own_shortcuts(&mut self, ctx: &egui::Context, free: bool) {
        let mac = ctx.os() == egui::os::OperatingSystem::Mac;
        let mut pressed = None;
        for own in &self.config.settings.commands {
            let Ok(shortcut) = own.keys.parse() else {
                continue;
            };
            let Some(Event::Key { key, modifiers, .. }) = keys::pressed(&shortcut, mac) else {
                continue;
            };
            if free && takes(ctx, key, modifiers) {
                pressed = Some(own.name.clone());
                break;
            }
        }
        // What the keys of a macro press does not start one; what its own
        // steps press is told that one runs.
        if let Some(name) = pressed
            && !self.navigation.macros.is_playing()
        {
            self.run_own(&name);
        }
    }
}

/// Whether this key is known by its place: with a French keyboard, a digit is
/// written with Shift.
fn is_there(key: egui::Key) -> bool {
    crate::workbench::by_place(key) || matches!(key.name().as_bytes(), [b'0'..=b'9'])
}

/// Takes these very keys out of what was pressed. Exactly: `Mod+Shift+9` is
/// not `Mod+9`.
fn takes(ctx: &egui::Context, key: egui::Key, held: Modifiers) -> bool {
    let mac = ctx.os() == egui::os::OperatingSystem::Mac;
    // Away from a Mac, Command is Control.
    let plain = |m: &Modifiers| {
        let command = m.command || (!mac && m.ctrl);
        (command, mac && m.ctrl, m.alt, m.shift)
    };
    ctx.input_mut(|i| {
        let before = i.events.len();
        i.events.retain(|e| {
            !matches!(e, Event::Key { key: k, physical_key, pressed: true, modifiers, .. }
                if (*k == key || (is_there(key) && *physical_key == Some(key)))
                    && plain(modifiers) == plain(&held))
        });
        let taken = i.events.len() < before;
        if taken && held.alt {
            // Alt and a key also write a character.
            i.events.retain(|e| !matches!(e, Event::Text(_)));
        }
        taken
    })
}

/// The window of the commands of the person.
impl Workbench {
    /// Opens it, with the tasks of the project as they are now.
    pub(crate) fn show_own(&mut self) {
        self.navigation.own.open = true;
        let root = self.open_root().filter(|root| !self.is_held(root));
        let rooms = &self.running.rooms;
        let tasks = root.map(|root| rooms.written(&root, || tasks::detect(&root)).0);
        let tasks = tasks.unwrap_or_default();
        self.navigation.own_tasks = tasks.iter().map(tasks::Task::title).collect();
    }

    /// Opens its form with the last macro, to be read again and named.
    pub(crate) fn keep_macro(&mut self) {
        let macros = &mut self.navigation.macros;
        let recording = macros.is_recording();
        if recording {
            macros.stop();
        }
        let (mut steps, lost) = macros.as_steps(&self.config.keymap);
        // It was opened to choose this very command.
        if recording && steps.last() == Some(&Step::Command(CommandId::CommandPalette)) {
            steps.pop();
        }
        if steps.is_empty() {
            let keys = self.config.keymap.label(CommandId::ToggleMacroRecording);
            let text = fill(self.strings().own_no_macro, &[&keys.unwrap_or_default()]);
            self.say(Level::Info, text);
            return;
        }
        self.show_own();
        match &mut self.navigation.own.form {
            // What was being made is not thrown away.
            Some(form) if !form.is_blank() => form.goes_on(steps, lost),
            form => *form = Some(Form::new(steps, lost)),
        }
    }

    /// While the form listens, the keys pressed are for it: before anything
    /// else does what they do.
    pub(crate) fn own_hears(&mut self, ctx: &egui::Context) {
        let own = &mut self.navigation.own;
        let Some(form) = own.form.as_mut().filter(|form| form.listens.is_some()) else {
            return;
        };
        if !own.open {
            form.listens = None;
            return;
        }
        let heard = ctx.input_mut(|i| {
            let mut heard = None;
            i.events.retain(|event| {
                let control = |key: &str| format!("Mod+{key}").parse().ok();
                let keys = match event {
                    Event::Key { pressed: false, .. } => return true,
                    Event::Key { key, modifiers, .. } => keys::from_egui(*key, *modifiers),
                    Event::Copy => control("C"),
                    Event::Cut => control("X"),
                    Event::Paste(_) => control("V"),
                    Event::Text(_) | Event::Ime(_) => return false,
                    _ => return true,
                };
                heard = heard.take().or(keys);
                false
            });
            heard
        });
        if let Some(keys) = heard {
            // Alone, Escape gives up: no shortcut is only that.
            let escape = keys.key == "Escape" && form.listens == Some(Listens::Shortcut);
            form.hears((!escape).then_some(keys));
            ctx.request_repaint();
        }
    }

    /// What can be a step, by its name.
    fn own_choices(&self) -> Vec<Choice> {
        let t = self.strings();
        let security = self.config.settings.layout.security_tools;
        let commands = CommandId::ALL.into_iter();
        let commands = commands.filter(|c| security || !c.is_security());
        // They would wait for themselves.
        let commands = commands.filter(|c| {
            let not = [
                CommandId::ToggleMacroRecording,
                CommandId::KeepMacro,
                CommandId::ShowOwnCommands,
            ];
            !not.contains(c)
        });
        let commands = commands.map(|c| Choice {
            from: crate::view::category_of(c, t).to_owned(),
            name: t.command(c).to_owned(),
            step: Step::Command(c),
        });
        let tasks = self.navigation.own_tasks.iter().map(|title| Choice {
            from: t.own_task.to_owned(),
            name: title.clone(),
            step: Step::Task(title.clone()),
        });
        let added = self.app.extensions.commands(self.config.settings.locale());
        let added = added.into_iter().map(|c| Choice {
            from: c.name,
            name: c.title,
            step: Step::Extension {
                id: c.extension,
                command: c.command,
            },
        });
        commands.chain(tasks).chain(added).collect()
    }
}

/// Draws the window, when it is open.
pub(crate) fn window(
    wb: &mut Workbench,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) {
    if !wb.navigation.own.open {
        return;
    }
    let choices = wb.own_choices();
    let taken = wb.config.settings.shortcuts();
    let mut own = std::mem::take(&mut wb.navigation.own);
    let given = Given {
        all: &wb.config.settings.commands,
        taken: &taken,
        choices: &choices,
        macro_keys: wb.navigation.macros.keys(),
        mac: ctx.os() == egui::os::OperatingSystem::Mac,
        t,
        colors,
    };
    let mut wants = None;
    let title = t.command(CommandId::ShowOwnCommands);
    let header = crate::modal::show(
        ctx,
        "vyron-own",
        t,
        colors,
        (crate::icons::KEYWORD, title, ""),
        (760.0, 620.0),
        None,
        |ui| wants = own.show(ui, &given),
    );
    wb.navigation.own = own;
    let mut closes = header.close;
    match wants {
        Some(Wants::Run(name)) => {
            closes = true;
            wb.run_own(&name);
        }
        Some(Wants::Remove(name)) => wb.change_settings(|s| s.remove_command(&name)),
        Some(Wants::Save(old, command)) => {
            wb.navigation.own.form = None;
            wb.change_settings(|s| s.put_command(old.as_deref(), command));
        }
        Some(Wants::Macro) => wb.keep_macro(),
        None => {}
    }
    if closes {
        wb.navigation.own.open = false;
        wb.focus_editor = wb.text_shown();
    }
}
