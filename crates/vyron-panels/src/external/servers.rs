//! The servers of tools (MCP) in the settings: those the person added, and
//! the form that adds or changes one. What is typed is looked at as for an
//! external agent: see [`super::form`].

use super::form::{Bad, Click, LONGEST, WIDE, find, is_variable, lines, listed, wrong_start};
use super::small;
use crate::agent::fold;
use egui::{Align, Label, RichText, TextEdit, Ui};
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};
use std::time::Instant;
use vyron_agent::external::{Found, Leash, Outcome};
use vyron_agent::servers::{NoTools, Problem, Server, far};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_panel::icons;
use vyron_panel::look::Palette;
use vyron_panel::task::{Ended, Task};
use vyron_settings::ToolServer;

/// What the settings have of a server that the agents may use, for a
/// mission. One without a name or without a program is left out.
pub fn of_settings(server: &ToolServer) -> Option<Server> {
    (server.on && !server.name.is_empty() && !server.program.is_empty()).then(|| Server {
        name: server.name.clone(),
        program: server.program.clone().into(),
        args: server.args.clone(),
        keep: server.keep.clone(),
    })
}

/// What the notice of a server says of it: the JSON that most editors read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Notice {
    name: String,
    program: String,
    args: Vec<String>,
    /// The variables it gives a value to: only their names, as a value may be
    /// a key.
    variables: Vec<String>,
    /// It wants a key, written among what is sent with each request.
    key: bool,
}

impl Notice {
    /// Reads it, when this text is one: the first server it has.
    fn read(text: &str) -> Option<Notice> {
        let text = text.trim().trim_end_matches(',');
        if !text.starts_with(['{', '"']) {
            return None;
        }
        // Copied from the middle of the file: without its braces.
        let whole = || serde_json::from_str(&format!("{{{text}}}"));
        let all: Map<String, Value> = serde_json::from_str(text).or_else(|_| whole()).ok()?;
        let is_one =
            |one: &Map<String, Value>| one.contains_key("command") || one.contains_key("url");
        if is_one(&all) {
            return Some(Notice::of("", &all));
        }
        let inside = |name: &str| all.get(name).and_then(Value::as_object);
        let servers = inside("mcpServers").or(inside("servers")).unwrap_or(&all);
        let mut each = servers
            .iter()
            .filter_map(|(name, one)| Some((name, one.as_object()?)));
        let (name, one) = each.find(|(_, one)| is_one(one))?;
        Some(Notice::of(name, one))
    }

    fn of(name: &str, one: &Map<String, Value>) -> Notice {
        let text = |value: &Value| value.as_str().map(str::to_owned);
        let args = one.get("args").and_then(Value::as_array);
        let env = one.get("env").and_then(Value::as_object);
        Notice {
            name: name.to_owned(),
            program: (one.get("command").or(one.get("url")))
                .and_then(text)
                .unwrap_or_default(),
            args: args.into_iter().flatten().filter_map(text).collect(),
            variables: env.into_iter().flat_map(Map::keys).cloned().collect(),
            key: one.get("headers").is_some_and(|all| !all.is_null()),
        }
    }
}

/// What is wrong with a server at an address: `found` is that one, when it is
/// one where VYRON goes.
fn wrong_address(found: Option<&Path>, keep: &[String]) -> Vec<Bad> {
    let mut bad = Vec::new();
    let Some(address) = found.and_then(Path::to_str) else {
        return vec![Bad::Address];
    };
    let after = address.split(['?', '&', '#']).skip(1);
    let after: Vec<String> = after.map(str::to_owned).collect();
    if !vyron_agent::external::secret_arguments(&after).is_empty() {
        bad.push(Bad::Secret);
    }
    if keep.len() > 1 || !keep.iter().all(|name| is_variable(name)) {
        bad.push(Bad::Variable);
    }
    bad
}

/// The part of the settings about the servers of tools, while they are open.
#[derive(Default)]
pub struct Servers {
    /// The one being added or changed, in place of the list.
    pub form: Option<Form>,
    /// What a click asks of the window, once it is drawn.
    pub wants: Option<Wants>,
    /// The one about to be taken away, by its name: the person is asked.
    removing: Option<String>,
}

/// What a click in this part of the settings asks of the window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wants {
    /// Choose the program among the files.
    Choose,
    /// Save what is typed, if nothing is wrong with it: see [`Form::save`].
    Save,
    /// Try the server as typed: see [`Form::to_try`].
    Try,
    /// Take the server of this name away.
    Remove(String),
}

/// What came of a server that was tried: the names of its tools.
pub type Tried = Result<Vec<String>, NoTools>;

/// A trial at work. Dropped, it leaves nothing running.
pub struct Trying {
    of: ToolServer,
    work: Task<Tried>,
    leash: Leash,
    since: Instant,
}

impl Trying {
    /// This server, now tried by `work`, that `leash` stops at once.
    pub fn new(of: ToolServer, work: Task<Tried>, leash: Leash) -> Trying {
        let since = Instant::now();
        Trying {
            of,
            work,
            leash,
            since,
        }
    }
}

impl Drop for Trying {
    fn drop(&mut self) {
        self.leash.kill();
    }
}

/// The form of a server, as typed.
#[derive(Default)]
pub struct Form {
    /// The name it has in the settings; none for a new one.
    editing: Option<String>,
    name: String,
    program: String,
    /// One per line, as the variables.
    args: String,
    keep: String,
    /// The agents may not use it.
    off: bool,
    external: bool,
    advanced: bool,
    /// The program, by its full path.
    found: Option<PathBuf>,
    bad: Vec<Bad>,
    /// It could not be saved, or only tried: what is wrong is looked for
    /// again as the person types; its name counts in the first case.
    saving: bool,
    trying: bool,
    /// Something was typed since it was last looked at.
    changed: bool,
    /// The keyboard goes to the name.
    focus: bool,
    at_work: Option<Trying>,
    /// What was tried, and what came of it; none when it was lost.
    tried: Option<(ToolServer, Option<Tried>)>,
    /// The notice that was pasted, until something else is.
    notice: Option<Notice>,
}

impl Form {
    fn of(server: &ToolServer) -> Form {
        Form {
            editing: Some(server.name.clone()),
            name: server.name.clone(),
            program: server.program.clone(),
            args: server.args.join("\n"),
            keep: server.keep.join("\n"),
            off: !server.on,
            external: server.external,
            advanced: !server.keep.is_empty() || server.external,
            changed: true,
            ..Form::default()
        }
    }

    /// The server, as typed.
    fn typed(&self) -> ToolServer {
        let far = self.is_far();
        ToolServer {
            name: self.name.trim().to_owned(),
            program: self.program.trim().to_owned(),
            // Neither is for one that is somewhere else.
            args: if far { Vec::new() } else { lines(&self.args) },
            keep: lines(&self.keep),
            on: !self.off,
            external: self.external && !far,
        }
    }

    /// Whether an address was typed in the place of the program.
    fn is_far(&self) -> bool {
        far::is_like_an_address(&self.program)
    }

    /// The person chose this file as its program.
    pub fn choose(&mut self, program: &Path) {
        self.program = program.display().to_string();
        self.changed = true;
    }

    /// Looks for the program typed, and again for what is wrong. `all` are
    /// the servers there are, `root` the project open. Costs nothing while
    /// nothing is typed.
    pub fn look(&mut self, all: &[ToolServer], root: Option<&Path>) {
        if std::mem::take(&mut self.changed) {
            self.fill_from_notice();
            self.look_now(all, root);
        }
    }

    /// Fills the form when what is in the place of the program is the notice
    /// of a server, pasted there.
    fn fill_from_notice(&mut self) {
        let Some(notice) = Notice::read(&self.program) else {
            return;
        };
        self.program.clone_from(&notice.program);
        self.args = notice.args.join("\n");
        self.keep = notice.variables.join("\n");
        if self.name.trim().is_empty() {
            self.name.clone_from(&notice.name);
        }
        self.advanced |= !notice.variables.is_empty();
        self.notice = Some(notice);
    }

    fn look_now(&mut self, all: &[ToolServer], root: Option<&Path>) {
        self.found = match self.is_far() {
            true => far::address(&self.program).map(PathBuf::from),
            false => find(&self.program),
        };
        self.bad.clear();
        if self.saving {
            let own = self.editing.as_ref();
            let own = own.and_then(|own| all.iter().position(|s| s.name == *own));
            let others = all.iter().enumerate().filter(|(i, _)| Some(*i) != own);
            let others = others.map(|(_, server)| server.name.as_str());
            self.bad.extend(super::form::wrong_name(&self.name, others));
        }
        if self.saving || self.trying {
            let typed = self.typed();
            let found = self.found.as_deref();
            let wrong = match self.is_far() {
                true => wrong_address(found, &typed.keep),
                false => wrong_start(found, &typed.args, &typed.keep, root),
            };
            self.advanced |= wrong.contains(&Bad::Variable);
            self.bad.extend(wrong);
        }
    }

    /// The server to keep, its program by its full path, if nothing is wrong
    /// with it.
    fn right(&mut self, all: &[ToolServer], root: Option<&Path>) -> Option<ToolServer> {
        // Installed since it was typed, or gone.
        self.look_now(all, root);
        let found = self.found.as_ref().filter(|_| self.bad.is_empty())?;
        Some(ToolServer {
            program: found.display().to_string(),
            ..self.typed()
        })
    }

    /// What to save, and the name it had: only when nothing is wrong.
    pub fn save(
        &mut self,
        all: &[ToolServer],
        root: Option<&Path>,
    ) -> Option<(Option<String>, ToolServer)> {
        self.saving = true;
        let server = self.right(all, root)?;
        Some((self.editing.clone(), server))
    }

    /// What to try, as it is typed and for the engine, if nothing is wrong
    /// with it; a name is not needed.
    pub fn to_try(
        &mut self,
        all: &[ToolServer],
        root: Option<&Path>,
    ) -> Option<(ToolServer, Server)> {
        self.trying = true;
        let server = self.right(all, root)?;
        let to_try = ToolServer {
            name: "-".into(),
            on: true,
            ..server
        };
        Some((self.typed(), of_settings(&to_try)?))
    }

    /// A trial of it is at work.
    pub fn trial_started(&mut self, trying: Trying) {
        self.tried = None;
        self.at_work = Some(trying);
    }

    /// Nobody looks at the form any more: what it tries is stopped at once.
    pub fn leave(&mut self) {
        self.at_work = None;
    }

    /// Takes what came of the trial at work.
    pub fn poll(&mut self) {
        let Some(ended) = self.at_work.as_mut().and_then(|t| t.work.poll()) else {
            return;
        };
        let came = match ended {
            Ended::Done(tried) => Some(tried),
            Ended::Lost => None,
        };
        self.tried = self.at_work.take().map(|t| (t.of.clone(), came));
    }

    /// Draws the form: what a click asks of the window, and whether the
    /// person gives it up.
    fn show(&mut self, ui: &mut Ui, t: &Strings, colors: &Palette) -> (Option<Wants>, bool) {
        let muted = colors.text_muted;
        let wide = ui.available_width().min(WIDE);
        let mut wants = None;
        let mut typed = false;
        let of = match &self.editing {
            Some(name) => fill(t.xa_form_of, &[name]),
            None => t.ts_new.to_owned(),
        };
        let of = RichText::new(of).size(13.0).strong().color(colors.text);
        ui.add(Label::new(of).wrap());
        let title = |ui: &mut Ui, text: &str| -> egui::Id {
            ui.add_space(4.0);
            ui.label(RichText::new(text).size(12.5).color(colors.text))
                .id
        };
        let bad = std::mem::take(&mut self.bad);
        let told = |ui: &mut Ui, of: &[fn(&Bad) -> bool]| {
            for bad in bad.iter().filter(|bad| of.iter().any(|of| of(bad))) {
                let text = match bad {
                    Bad::Name => t.ts_bad_name.to_owned(),
                    Bad::Secret => t.ts_bad_secret.to_owned(),
                    bad => bad.text(t),
                };
                small(ui, format!("{}  {text}", icons::ERROR), colors.error);
            }
        };
        let id = title(ui, t.xa_name);
        let field = TextEdit::singleline(&mut self.name)
            .hint_text(t.ts_name_hint)
            .char_limit(LONGEST)
            .desired_width(wide);
        let r = ui.add(field).labelled_by(id);
        if std::mem::take(&mut self.focus) {
            r.request_focus();
        }
        typed |= r.changed();
        told(ui, &[|bad| *bad == Bad::Name]);

        let id = title(ui, t.ts_program);
        ui.horizontal_wrapped(|ui| {
            let field = TextEdit::singleline(&mut self.program)
                .hint_text(t.ts_program_hint)
                .desired_width((wide - 100.0).max(120.0));
            typed |= ui.add(field).labelled_by(id).changed();
            if ui.button(t.ms_choose).clicked() {
                wants = Some(Wants::Choose);
            }
        });
        let far = self.is_far();
        if let Some(found) = &self.found {
            match found.to_str().filter(|_| far) {
                Some(at) => small(ui, fill(t.ts_goes_to, &[&far::computer(at)]), muted),
                None => small(ui, fill(t.xa_found, &[&found.display()]), muted),
            }
        }
        match &self.notice {
            Some(notice) if notice.key && far => {
                small(ui, t.ts_notice_key.to_owned(), colors.warning);
            }
            Some(notice) if !notice.variables.is_empty() => {
                let names = notice.variables.join(", ");
                small(ui, fill(t.ts_notice_variables, &[&names]), colors.warning);
            }
            None if self.program.is_empty() => small(ui, t.ts_notice.to_owned(), muted),
            _ => {}
        }
        told(
            ui,
            &[|bad| matches!(bad, Bad::Program | Bad::Inside | Bad::Address)],
        );

        let list = |ui: &mut Ui, text: &mut String, id: egui::Id| {
            let field = TextEdit::multiline(text)
                .font(egui::TextStyle::Monospace)
                .desired_rows(2)
                .desired_width(wide);
            ui.add(field).labelled_by(id).changed()
        };
        if far {
            let id = title(ui, t.ts_key);
            let field = TextEdit::singleline(&mut self.keep)
                .hint_text("SHOP_TOKEN")
                .desired_width(wide);
            typed |= ui.add(field).labelled_by(id).changed();
            small(ui, t.ts_key_hint, muted);
            told(ui, &[|bad| *bad == Bad::Variable]);
        } else {
            let id = title(ui, t.xa_args);
            typed |= list(ui, &mut self.args, id);
            small(ui, t.ts_args_hint, muted);
        }
        told(ui, &[|bad| matches!(bad, Bad::Argument(_) | Bad::Secret)]);

        ui.add_space(4.0);
        let mut on = !self.off;
        ui.checkbox(&mut on, t.ts_on);
        self.off = !on;
        if !far {
            ui.add_space(4.0);
            fold(ui, &mut self.advanced, t.xa_advanced, muted, false);
        }
        if self.advanced && !far {
            let id = title(ui, t.xa_keep);
            typed |= list(ui, &mut self.keep, id);
            small(ui, t.ts_keep_hint, muted);
            told(ui, &[|bad| *bad == Bad::Variable]);
            ui.add_space(4.0);
            ui.checkbox(&mut self.external, t.ts_external);
            small(ui, t.ts_external_hint, muted);
        }
        self.bad = bad;
        self.changed |= typed;
        ui.add_space(8.0);
        if self.trial(ui, t, colors) {
            wants = Some(Wants::Try);
        }
        ui.add_space(8.0);
        let mut cancel = false;
        ui.horizontal_wrapped(|ui| {
            if vyron_panel::chrome::primary(ui, true, t.save.to_owned(), colors) {
                wants = Some(Wants::Save);
            }
            cancel = ui.button(t.cancel).clicked();
        });
        (wants, cancel)
    }

    /// The button that tries it, what it does, and what came of it. Whether
    /// it was clicked.
    fn trial(&mut self, ui: &mut Ui, t: &Strings, colors: &Palette) -> bool {
        if let Some(trying) = &self.at_work {
            let seconds = trying.since.elapsed().as_secs();
            let mut stop = false;
            ui.horizontal(|ui| {
                vyron_panel::spinner::spinner(ui);
                small(ui, fill(t.xc_running, &[&seconds]), colors.text);
            });
            stop |= ui.button(t.xc_stop).clicked();
            if stop {
                self.at_work = None;
            }
            return false;
        }
        let label = format!("{}  {}", icons::CHECK, t.xc_check);
        let clicked = ui.button(label).clicked();
        // Always there: the click on the button is a yes to this.
        let about = match self.is_far() {
            true => t.ts_about_check_far,
            false => t.ts_about_check,
        };
        small(ui, about, colors.text_muted);
        let Some((of, came)) = &self.tried else {
            return clicked;
        };
        let now = self.typed();
        let same = of.program == now.program && of.args == now.args && of.keep == now.keep;
        if !same {
            small(ui, t.xc_changed, colors.text);
            return clicked;
        }
        match came {
            Some(Ok(tools)) => {
                let text = match tools.len() {
                    0 => t.ts_works_none.to_owned(),
                    many => fill(t.ts_works, &[&many, &tools.join(", ")]),
                };
                small(ui, format!("{}  {text}", icons::CHECK), colors.success);
            }
            Some(Err(why)) => {
                let text = no_tools(why, t);
                small(ui, format!("{}  {text}", icons::ERROR), colors.error);
            }
            None => small(ui, t.ts_gone, colors.error),
        }
        clicked
    }
}

/// Why a server gave no tools when it was tried.
fn no_tools(why: &NoTools, t: &Strings) -> String {
    match why {
        NoTools::Talk(why) => problem(why, t),
        NoTools::Start(Found::Inside(file)) => fill(t.xc_inside, &[file]),
        NoTools::Start(Found::NotRunnable) => t.xc_not_runnable.to_owned(),
        NoTools::Start(Found::Needs(name)) => fill(t.xc_needs, &[name]),
        NoTools::Start(Found::TooWide) => t.xc_too_wide.to_owned(),
        NoTools::Start(Found::NoFolder(why)) => fill(t.xc_no_folder, &[&t.plain(why)]),
        NoTools::Start(Found::Trouble(Outcome::NotStarted(why))) => {
            fill(t.ts_not_started, &[&t.plain(why)])
        }
        NoTools::Start(_) => t.ts_gone.to_owned(),
    }
}

/// Why a server gives no tools, for the person.
pub fn problem(why: &Problem, t: &Strings) -> String {
    let with = |text: &str, said: &str| match said.trim() {
        "" => text.to_owned(),
        said => format!("{text}\n{said}"),
    };
    match why {
        Problem::NotStarted(why) => fill(t.ts_not_started, &[&t.plain(why)]),
        Problem::Unreachable(why) => with(t.ts_unreachable, &t.plain(why)),
        Problem::NeedsKey => t.ts_needs_key.to_owned(),
        Problem::Gone(last) => with(t.ts_gone, last),
        Problem::OtherVersion => t.ts_other_version.to_owned(),
        Problem::TooLong(within) => fill(t.ts_silent, &[&within.as_secs()]),
        Problem::Refused(why) => with(t.ts_refused, why),
        Problem::TooLarge => t.ts_too_large.to_owned(),
        Problem::Stopped => t.xc_stopped.to_owned(),
    }
}

impl Servers {
    /// Opens the form of a new server.
    fn add(&mut self) {
        self.form = Some(Form {
            focus: true,
            ..Form::default()
        });
    }

    /// Draws the servers added, or the form of one of them.
    pub fn rows(&mut self, ui: &mut Ui, all: &[ToolServer], t: &Strings, colors: &Palette) {
        let Some(form) = &mut self.form else {
            return self.list(ui, all, t, colors);
        };
        let (wants, cancel) = form.show(ui, t, colors);
        self.wants = wants.or(self.wants.take());
        if cancel {
            self.form = None;
        }
    }

    fn list(&mut self, ui: &mut Ui, all: &[ToolServer], t: &Strings, colors: &Palette) {
        if all.is_empty() {
            small(ui, t.ts_none, colors.text_muted);
        }
        let shown = all.iter().map(|server| {
            let off = (!server.on).then_some(t.ts_off);
            (server.name.as_str(), server.program.as_str(), off)
        });
        match listed(ui, shown, &mut self.removing, &|_| false, t, colors) {
            Some(Click::Edit(name)) => {
                let server = all.iter().find(|server| server.name == name);
                self.form = server.map(Form::of);
                // It takes the place of the list: from its first field.
                ui.scroll_to_cursor(Some(Align::Min));
            }
            Some(Click::Remove(name)) => self.wants = Some(Wants::Remove(name)),
            None => {}
        }
        ui.add_space(4.0);
        if ui.button(format!("{}  {}", icons::ADD, t.ts_add)).clicked() {
            self.add();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::{Folder, Stage};
    use std::time::Duration;
    use vyron_core::Locale;
    use vyron_panel::fake::Fake;

    /// The part of the settings on stage, with what the window does of it.
    struct Part {
        servers: Servers,
        all: Vec<ToolServer>,
        saved: Vec<(Option<String>, ToolServer)>,
        removed: Vec<String>,
        to_try: Vec<(ToolServer, Server)>,
        t: &'static Strings,
        wide: f32,
    }

    fn drawn(locale: Locale, all: Vec<ToolServer>, wide: f32) -> Stage<Part> {
        let part = Part {
            servers: Servers::default(),
            all,
            saved: Vec::new(),
            removed: Vec::new(),
            to_try: Vec::new(),
            t: locale.strings(),
            wide,
        };
        Stage::with(Fake::default(), part, |ui, part, _, _, colors| {
            ui.set_max_width(part.wide);
            part.servers.rows(ui, &part.all, part.t, colors);
            let wants = part.servers.wants.take();
            let form = part.servers.form.as_mut();
            match wants {
                Some(Wants::Save) => part.saved.extend(form.unwrap().save(&part.all, None)),
                Some(Wants::Try) => part.to_try.extend(form.unwrap().to_try(&part.all, None)),
                Some(Wants::Remove(name)) => part.removed.push(name),
                Some(Wants::Choose) | None => {}
            }
            if let Some(form) = &mut part.servers.form {
                form.look(&part.all, None);
            }
            false
        })
    }

    /// A program there is on any computer that runs this test.
    fn here() -> String {
        std::env::current_exe().unwrap().display().to_string()
    }

    fn tickets() -> ToolServer {
        ToolServer {
            name: "Tickets".into(),
            program: here(),
            args: vec!["--shop".into()],
            keep: vec!["NORA_TOKEN".into()],
            on: true,
            external: false,
        }
    }

    #[test]
    fn the_agents_get_only_those_that_are_whole_and_on() {
        let given = of_settings(&tickets()).unwrap();
        assert_eq!(given.program, PathBuf::from(here()));
        assert_eq!(given.args, ["--shop"]);
        assert_eq!(given.keep, ["NORA_TOKEN"]);
        let without = |change: fn(&mut ToolServer)| {
            let mut server = tickets();
            change(&mut server);
            of_settings(&server)
        };
        assert_eq!(without(|s| s.on = false), None);
        assert_eq!(without(|s| s.name.clear()), None);
        assert_eq!(without(|s| s.program.clear()), None);
    }

    #[test]
    fn what_is_wrong_with_a_server_is_told_and_not_saved() {
        let t = Locale::En.strings();
        let mut stage = drawn(Locale::En, vec![tickets()], 560.0);
        stage.tall(1600.0);
        stage.assert_hides(&[t.ts_none]);
        stage.click(t.ts_add);
        stage.assert_shows(&[t.xa_name, t.xa_program, t.xa_args, t.ts_about_check]);
        stage.assert_hides(&[t.xa_keep, t.ts_bad_name]);
        stage.click(t.save);
        stage.assert_shows(&[t.ts_bad_name, t.xa_bad_program]);
        let form = stage.view().servers.form.as_mut().unwrap();
        // The same name, but for its capitals.
        form.name = "tickets".into();
        form.args = "--token=of-nora".into();
        form.keep = "NORA_TOKEN=1".into();
        form.choose(Path::new(&here()));
        stage.draw();
        stage.assert_shows(&[t.ts_bad_name, t.ts_bad_secret, t.xa_bad_variable]);
        stage.assert_hides(&[t.xa_bad_program]);
        // It cannot be tried either.
        stage.click(t.xc_check);
        assert!(stage.view().to_try.is_empty() && stage.view().saved.is_empty());
        let form = stage.view().servers.form.as_mut().unwrap();
        form.name = " Base ".into();
        form.args = "--read-only\n\n".into();
        form.keep = "NORA_TOKEN".into();
        form.changed = true;
        stage.draw();
        stage.click(t.ts_external);
        stage.click(t.ts_on);
        stage.click(t.save);
        let expected = ToolServer {
            name: "Base".into(),
            args: vec!["--read-only".into()],
            on: false,
            external: true,
            ..tickets()
        };
        assert_eq!(stage.view().saved, [(None, expected)]);
    }

    /// What the notice of a server gives is pasted whole, in any of its forms;
    /// the values of its variables are not kept.
    #[test]
    fn the_notice_of_a_server_fills_the_form() {
        let program = here().replace('\\', "\\\\");
        let one = format!(
            r#"{{"command": "{program}", "args": ["-y", "@shop/tickets"], "env": {{"SHOP_KEY": "of-nora"}}}}"#
        );
        for text in [
            format!(r#"{{"mcpServers": {{"tickets": {one}}}}}"#),
            format!(r#"{{ "servers": {{ "tickets": {one}, "other": {{"url": "https://a"}} }} }}"#),
            format!(r#""tickets": {one},"#),
            one.clone(),
        ] {
            let mut stage = drawn(Locale::En, Vec::new(), 560.0);
            stage.tall(1600.0);
            let t = Locale::En.strings();
            stage.click(t.ts_add);
            stage.assert_shows(&[t.ts_notice]);
            let form = stage.view().servers.form.as_mut().unwrap();
            form.program = text.clone();
            form.changed = true;
            stage.draw();
            let form = stage.view().servers.form.as_mut().unwrap();
            let name = if text == one { "" } else { "tickets" };
            assert_eq!((&*form.name, &*form.program), (name, &*here()), "{text}");
            assert_eq!(
                (&*form.args, &*form.keep),
                ("-y\n@shop/tickets", "SHOP_KEY")
            );
            stage.draw();
            stage.assert_shows(&["SHOP_KEY"]);
            stage.assert_hides(&["of-nora"]);
        }
        let far = r#"{"mcpServers": {"far": {"type": "http", "url": "https://a"}}}"#;
        let far = Notice::read(far).unwrap();
        assert_eq!((&*far.program, far.key), ("https://a", false));
        for other in [
            "npx",
            "/usr/bin/node",
            "{",
            "{}",
            r#"{"a": 1}"#,
            r#""a b/node""#,
        ] {
            assert_eq!(Notice::read(other), None, "{other}");
        }
    }

    /// One at an address: its key is in a variable, and the rest is for a
    /// program.
    #[test]
    fn a_server_at_an_address_is_added() {
        let t = Locale::En.strings();
        let mut stage = drawn(Locale::En, Vec::new(), 560.0);
        stage.tall(1600.0);
        stage.click(t.ts_add);
        let far = r#"{"mcpServers": {"tickets": {"type": "http", "url": "https://shop.example.com/mcp",
            "headers": {"Authorization": "Bearer of-nora"}}}}"#;
        let form = stage.view().servers.form.as_mut().unwrap();
        form.program = far.into();
        form.changed = true;
        stage.draw();
        stage.draw();
        stage.assert_shows(&["shop.example.com", t.ts_notice_key, t.ts_key]);
        stage.assert_shows(&[t.ts_about_check_far]);
        stage.assert_hides(&["of-nora", t.xa_args, t.xa_advanced, t.ts_about_check]);
        stage.write("SHOP_TOKEN", "SHOP_KEY");
        stage.click(t.save);
        let server = ToolServer {
            name: "tickets".into(),
            program: "https://shop.example.com/mcp".into(),
            args: Vec::new(),
            keep: vec!["SHOP_KEY".into()],
            on: true,
            external: false,
        };
        assert_eq!(stage.view().saved, [(None, server)]);
        // Not in clear on a network, nor with a key in it.
        for (address, wrong) in [
            ("http://shop.example.com/mcp", t.ts_bad_address),
            (
                "https://shop.example.com/mcp?api_key=of-nora",
                t.ts_bad_secret,
            ),
        ] {
            let form = stage.view().servers.form.as_mut().unwrap();
            form.program = address.into();
            form.changed = true;
            stage.draw();
            stage.draw();
            stage.assert_shows(&[wrong]);
        }
    }

    #[test]
    fn a_program_of_the_project_is_not_a_server() {
        let project = Folder::with(&[("tools/server", ""), ("run.py", "")]);
        let root = project.0.as_path();
        let wrong = |change: &dyn Fn(&mut Form)| {
            let mut form = Form::of(&tickets());
            change(&mut form);
            assert!(form.save(&[tickets()], Some(root)).is_none());
            assert!(form.to_try(&[tickets()], Some(root)).is_none());
            form.bad
        };
        let inside = root.join("tools").join("server").display().to_string();
        assert_eq!(wrong(&|f| f.program = inside.clone()), [Bad::Inside]);
        let file = Bad::Argument("run.py".into());
        assert_eq!(wrong(&|f| f.args = "run.py".into()), [file]);
        // Its own name is not taken.
        let kept = Form::of(&tickets()).save(&[tickets()], Some(root));
        assert_eq!(kept, Some((Some("Tickets".into()), tickets())));
    }

    #[test]
    fn the_list_says_which_is_off_and_asks_before_it_removes() {
        let t = Locale::En.strings();
        let off = ToolServer {
            on: false,
            ..tickets()
        };
        let mut stage = drawn(Locale::En, vec![off], 560.0);
        stage.assert_shows(&["Tickets", t.ts_off]);
        stage.click(t.xa_remove);
        assert!(stage.view().removed.is_empty());
        stage.click(t.xa_remove);
        assert_eq!(stage.view().removed, ["Tickets"]);
        stage.view().all.clear();
        stage.draw();
        stage.assert_shows(&[t.ts_none]);
    }

    /// Tries the server on stage, that gives this.
    fn try_it(stage: &mut Stage<Part>, came: Tried) {
        let t = stage.view().t;
        stage.click(t.xc_check);
        let (typed, _) = stage.view().to_try.pop().unwrap();
        let work = Task::spawn("vyron-test-server", &Default::default(), move |_| came);
        let form = stage.view().servers.form.as_mut().unwrap();
        form.trial_started(Trying::new(typed, work, Leash::default()));
        let since = Instant::now();
        while form.at_work.is_some() {
            assert!(since.elapsed() < Duration::from_secs(20));
            std::thread::sleep(Duration::from_millis(5));
            form.poll();
        }
        stage.draw();
    }

    #[test]
    fn what_came_of_a_trial_is_told_until_something_else_is_typed() {
        for locale in Locale::ALL {
            let t = locale.strings();
            let mut stage = drawn(locale, vec![tickets()], 300.0);
            stage.tall(2400.0);
            stage.assert_fits(300.0);
            stage.click(t.xa_edit);
            stage.assert_fits(300.0);
            let tools = vec!["find_order".to_owned(), "write".to_owned()];
            try_it(&mut stage, Ok(tools));
            stage.assert_shows(&["(2)", "find_order, write"]);
            stage.assert_fits(300.0);
            let gone = Problem::Gone("no access".into());
            for (why, words) in [
                (NoTools::Talk(gone), [t.ts_gone, "no access"]),
                (
                    NoTools::Talk(Problem::OtherVersion),
                    [t.ts_other_version; 2],
                ),
                (
                    NoTools::Talk(Problem::TooLong(Duration::from_secs(9))),
                    ["9"; 2],
                ),
                (NoTools::Talk(Problem::TooLarge), [t.ts_too_large; 2]),
                (
                    NoTools::Talk(Problem::Refused("closed".into())),
                    [t.ts_refused, "closed"],
                ),
                (NoTools::Start(Found::NotRunnable), [t.xc_not_runnable; 2]),
                (NoTools::Start(Found::Inside("a.py".into())), ["a.py"; 2]),
            ] {
                try_it(&mut stage, Err(why));
                stage.assert_shows(&words);
                stage.assert_hides(&["find_order"]);
                stage.assert_fits(300.0);
            }
            try_it(&mut stage, Ok(Vec::new()));
            stage.assert_shows(&[t.ts_works_none]);
            stage.view().servers.form.as_mut().unwrap().args = "--other".into();
            stage.draw();
            stage.assert_shows(&[t.xc_changed]);
            stage.assert_hides(&[t.ts_works_none]);
        }
    }

    #[test]
    fn a_trial_nobody_waits_for_is_stopped() {
        let mut form = Form::of(&tickets());
        let (typed, _) = form.to_try(&[], None).unwrap();
        let (end, ended) = std::sync::mpsc::channel();
        let work = Task::spawn("vyron-test-server", &Default::default(), move |w| {
            while !w.stopped() {
                std::thread::sleep(Duration::from_millis(5));
            }
            let _ = end.send(());
            Err(NoTools::Talk(Problem::Stopped))
        });
        let leash = Leash::default();
        form.trial_started(Trying::new(typed, work, leash.clone()));
        form.leave();
        assert!(leash.is_stopped());
        assert!(ended.recv_timeout(Duration::from_secs(20)).is_ok());
    }
}
