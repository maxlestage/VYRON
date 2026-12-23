//! The external agents in the settings: those the person added, and the form
//! that adds or changes one, so that nobody has a file to write.
//!
//! What is typed is looked at here; the window opens the files, and keeps
//! what is saved.

use super::small;
use crate::agent::fold;
use egui::{Align, FontId, Label, Layout, Response, RichText, TextEdit, Ui};
use std::path::{Path, PathBuf};
use vyron_agent::external as engine;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_panel::icons;
use vyron_panel::look::Palette;
use vyron_settings::ExternalAgent;

/// The longest name, in characters: it is on a button of the panel.
const LONGEST: usize = 40;
/// The widest a field is, in points.
const WIDE: f32 = 460.0;

/// The part of the settings about the external agents, while they are open.
#[derive(Default)]
pub struct Agents {
    /// The one being added or changed, in place of the list.
    pub form: Option<Form>,
    /// What a click asks of the window, once it is drawn.
    pub wants: Option<Wants>,
    /// The one about to be taken away, by its name: the person is asked.
    removing: Option<String>,
    /// The settings scroll to this part when they are drawn.
    show: bool,
}

/// What a click in this part of the settings asks of the window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wants {
    /// Choose the program among the files.
    Choose,
    /// Save what is typed, if nothing is wrong with it: see [`Form::save`].
    Save,
    /// Take the agent of this name away.
    Remove(String),
}

/// What is wrong with what is typed.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Bad {
    /// No name, or that of another agent.
    Name,
    /// The program is not there.
    Program,
    /// It is a file of the project open.
    Inside,
    /// An argument is a file of the project open: its path there.
    Argument(String),
    /// An argument looks like a password or a key.
    Secret,
    /// A line is not the name of a variable.
    Variable,
}

/// The form of an agent, as typed.
#[derive(Default)]
pub struct Form {
    /// The name it has in the settings; none for a new one.
    editing: Option<String>,
    name: String,
    program: String,
    /// One per line, as the two after.
    args: String,
    keep: String,
    asks: String,
    /// What most agents do not need is shown.
    advanced: bool,
    /// The program, by its full path.
    found: Option<PathBuf>,
    bad: Vec<Bad>,
    /// It could not be saved: what is wrong is looked for again as the person
    /// types.
    tried: bool,
    /// It was refused just now: the first thing wrong is brought into view.
    refused: bool,
    /// Something was typed since it was last looked at.
    changed: bool,
    /// The keyboard goes to the name.
    focus: bool,
}

/// The lines typed in a field, without the empty ones.
fn lines(text: &str) -> Vec<String> {
    let lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
    lines.map(str::to_owned).collect()
}

/// Whether it is the name of a variable, and nothing more.
fn is_variable(name: &str) -> bool {
    let first = name.chars().next();
    first.is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

impl Form {
    /// The form of an agent already added.
    fn of(agent: &ExternalAgent) -> Form {
        Form {
            editing: Some(agent.name.clone()),
            name: agent.name.clone(),
            program: agent.program.clone(),
            args: agent.args.join("\n"),
            keep: agent.keep.join("\n"),
            asks: agent.asks.join("\n"),
            advanced: !agent.keep.is_empty(),
            changed: true,
            ..Form::default()
        }
    }

    /// The person chose this file as its program.
    pub fn choose(&mut self, program: &Path) {
        self.program = program.display().to_string();
        self.changed = true;
    }

    /// Looks for the program typed, and again for what is wrong once the
    /// person tried to save. `all` are the agents there are, `root` the
    /// project open. Costs nothing while nothing is typed.
    pub fn look(&mut self, all: &[ExternalAgent], root: Option<&Path>) {
        if std::mem::take(&mut self.changed) {
            self.found = self.find();
            if self.tried {
                self.bad = self.wrong(all, root);
            }
        }
    }

    /// What to save, and the name it had: only when nothing is wrong.
    pub fn save(
        &mut self,
        all: &[ExternalAgent],
        root: Option<&Path>,
    ) -> Option<(Option<String>, ExternalAgent)> {
        // Installed since it was typed, or gone.
        self.found = self.find();
        self.tried = true;
        self.bad = self.wrong(all, root);
        // Out of sight, it could not be corrected.
        self.refused = !self.bad.is_empty();
        self.advanced |= self.bad.contains(&Bad::Variable);
        let found = self.found.as_ref().filter(|_| self.bad.is_empty())?;
        let agent = ExternalAgent {
            program: found.display().to_string(),
            ..self.typed()
        };
        Some((self.editing.clone(), agent))
    }

    /// The agent, as typed.
    fn typed(&self) -> ExternalAgent {
        ExternalAgent {
            name: self.name.trim().to_owned(),
            program: self.program.trim().to_owned(),
            args: lines(&self.args),
            keep: lines(&self.keep),
            asks: lines(&self.asks),
        }
    }

    /// The program typed, by its full path: `PATH` may name folders by where
    /// VYRON was started.
    fn find(&self) -> Option<PathBuf> {
        let program = Some(self.program.trim()).filter(|p| !p.is_empty())?;
        let found = vyron_core::process::which(program)?;
        Some(std::path::absolute(&found).unwrap_or(found))
    }

    /// All that is wrong with what is typed.
    fn wrong(&self, all: &[ExternalAgent], root: Option<&Path>) -> Vec<Bad> {
        let mut bad = Vec::new();
        let typed = self.typed();
        // Itself is not another one; two may have the same name in a file
        // written by hand.
        let own = (self.editing.as_ref()).and_then(|name| all.iter().position(|a| a.name == *name));
        let low = typed.name.to_lowercase();
        let taken =
            |(i, a): (usize, &ExternalAgent)| Some(i) != own && a.name.to_lowercase() == low;
        if typed.name.is_empty()
            || typed.name.chars().count() > LONGEST
            || typed.name.chars().any(char::is_control)
            || all.iter().enumerate().any(taken)
        {
            bad.push(Bad::Name);
        }
        let mut agent = engine::External {
            name: typed.name,
            program: self.found.clone().unwrap_or_default(),
            args: Vec::new(),
            keep: Vec::new(),
            asks: Vec::new(),
        };
        let from = |agent: &engine::External| engine::from_project(agent, root?);
        if self.found.is_none() {
            bad.push(Bad::Program);
        } else if from(&agent).is_some() {
            bad.push(Bad::Inside);
            agent.program = PathBuf::new();
        }
        agent.args.clone_from(&typed.args);
        if let Some(file) = from(&agent) {
            bad.push(Bad::Argument(file));
        }
        if !engine::secret_arguments(&typed.args).is_empty() {
            bad.push(Bad::Secret);
        }
        if !typed.keep.iter().all(|name| is_variable(name)) {
            bad.push(Bad::Variable);
        }
        bad
    }

    /// Says what is wrong under a field, if it is one of `kinds`.
    fn told(&mut self, ui: &mut Ui, t: &Strings, colors: &Palette, of: impl Fn(&Bad) -> bool) {
        for bad in self.bad.iter().filter(|bad| of(bad)) {
            let text = match bad {
                Bad::Name => t.xa_bad_name.to_owned(),
                Bad::Program => t.xa_bad_program.to_owned(),
                Bad::Inside => t.xa_bad_inside.to_owned(),
                Bad::Argument(file) => fill(t.xa_bad_argument, &[file]),
                Bad::Secret => t.xa_bad_secret.to_owned(),
                Bad::Variable => t.xa_bad_variable.to_owned(),
            };
            small(ui, format!("{}  {text}", icons::ERROR), colors.error);
            if std::mem::take(&mut self.refused) {
                let said = egui::Rect::from_min_max(ui.min_rect().left_bottom(), ui.cursor().min);
                ui.scroll_to_rect(said.expand(60.0), None);
            }
        }
    }

    /// Draws the form: what a click asks of the window, and whether the
    /// person gives it up.
    fn show(&mut self, ui: &mut Ui, t: &Strings, colors: &Palette) -> (Option<Wants>, bool) {
        let muted = colors.text_muted;
        let wide = ui.available_width().min(WIDE);
        let mut wants = None;
        let title = |ui: &mut Ui, text: &str| -> egui::Id {
            ui.add_space(4.0);
            ui.label(RichText::new(text).size(12.5).color(colors.text))
                .id
        };
        let id = title(ui, t.xa_name);
        let field = TextEdit::singleline(&mut self.name)
            .hint_text(t.xa_name_hint)
            .char_limit(LONGEST)
            .desired_width(wide);
        let r = ui.add(field).labelled_by(id);
        if std::mem::take(&mut self.focus) {
            r.request_focus();
        }
        self.changed |= r.changed();
        self.told(ui, t, colors, |bad| *bad == Bad::Name);

        let id = title(ui, t.xa_program);
        ui.horizontal_wrapped(|ui| {
            let field = TextEdit::singleline(&mut self.program)
                .hint_text(t.xa_program_hint)
                .desired_width((wide - 100.0).max(120.0));
            self.changed |= ui.add(field).labelled_by(id).changed();
            if ui.button(t.ms_choose).clicked() {
                wants = Some(Wants::Choose);
            }
        });
        if let Some(found) = &self.found {
            small(ui, fill(t.xa_found, &[&found.display()]), muted);
        }
        let of_program = |bad: &Bad| matches!(bad, Bad::Program | Bad::Inside);
        self.told(ui, t, colors, of_program);

        let list = |ui: &mut Ui, text: &mut String, id: egui::Id| -> Response {
            let field = TextEdit::multiline(text)
                .font(egui::TextStyle::Monospace)
                .desired_rows(2)
                .desired_width(wide);
            ui.add(field).labelled_by(id)
        };
        let id = title(ui, t.xa_args);
        self.changed |= list(ui, &mut self.args, id).changed();
        small(ui, t.xa_args_hint, muted);
        let of_args = |bad: &Bad| matches!(bad, Bad::Argument(_) | Bad::Secret);
        self.told(ui, t, colors, of_args);

        ui.add_space(4.0);
        fold(ui, &mut self.advanced, t.xa_advanced, muted, false);
        if self.advanced {
            let id = title(ui, t.xa_keep);
            self.changed |= list(ui, &mut self.keep, id).changed();
            small(ui, t.xa_keep_hint, muted);
            self.told(ui, t, colors, |bad| *bad == Bad::Variable);
            let id = title(ui, t.xa_modes);
            self.changed |= list(ui, &mut self.asks, id).changed();
            small(ui, t.xa_modes_hint, muted);
        }
        ui.add_space(6.0);
        let mut cancel = false;
        ui.horizontal_wrapped(|ui| {
            if vyron_panel::chrome::primary(ui, true, t.save.to_owned(), colors) {
                wants = Some(Wants::Save);
            }
            cancel = ui.button(t.cancel).clicked();
        });
        (wants, cancel)
    }
}

impl Agents {
    /// Opens the form of a new agent.
    pub fn add(&mut self) {
        self.show = true;
        self.removing = None;
        self.form = Some(Form {
            focus: true,
            ..Form::default()
        });
    }

    /// Opens the form of this agent, or the list when it is none of them.
    pub fn edit(&mut self, name: &str, all: &[ExternalAgent]) {
        self.show = true;
        self.removing = None;
        self.form = all.iter().find(|agent| agent.name == name).map(Form::of);
    }

    /// Draws the agents added, or the form of one of them.
    pub fn rows(&mut self, ui: &mut Ui, all: &[ExternalAgent], t: &Strings, colors: &Palette) {
        let top = ui.cursor().min;
        if let Some(form) = &mut self.form {
            let (wants, cancel) = form.show(ui, t, colors);
            self.wants = wants.or(self.wants.take());
            if cancel {
                self.form = None;
            }
        } else {
            self.list(ui, all, t, colors);
        }
        if std::mem::take(&mut self.show) {
            // The title of this part, above, is seen too.
            let all = egui::Rect::from_min_max(top, ui.min_rect().max).expand(132.0);
            ui.scroll_to_rect(all, Some(Align::Min));
        }
    }

    fn list(&mut self, ui: &mut Ui, all: &[ExternalAgent], t: &Strings, colors: &Palette) {
        if all.is_empty() {
            small(ui, t.xa_none, colors.text_muted);
        }
        let mut edit = None;
        for agent in all {
            ui.separator();
            if self.removing.as_ref() == Some(&agent.name) {
                small(ui, fill(t.xa_remove_sure, &[&agent.name]), colors.text);
                ui.horizontal_wrapped(|ui| {
                    if ui.button(t.xa_remove).clicked() {
                        self.wants = Some(Wants::Remove(agent.name.clone()));
                        self.removing = None;
                    }
                    if ui.button(t.cancel).clicked() {
                        self.removing = None;
                    }
                });
                continue;
            }
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button(t.xa_remove).clicked() {
                        self.removing = Some(agent.name.clone());
                    }
                    if ui.button(t.xa_edit).clicked() {
                        edit = Some(agent.name.clone());
                    }
                    ui.with_layout(Layout::top_down(Align::Min), |ui| {
                        let name = RichText::new(&agent.name).strong().color(colors.text);
                        ui.add(Label::new(name).truncate());
                        program(ui, &agent.program, colors);
                    });
                });
            });
        }
        if !all.is_empty() {
            ui.separator();
        }
        ui.add_space(4.0);
        if ui.button(format!("{}  {}", icons::ADD, t.xa_add)).clicked() {
            self.add();
        }
        if let Some(name) = edit {
            self.edit(&name, all);
        }
    }
}

/// The program of an agent, on one line: its end is what tells it, so that a
/// long path loses its start.
fn program(ui: &mut Ui, path: &str, colors: &Palette) {
    let font = FontId::monospace(11.5);
    let one = ui.fonts_mut(|f| f.glyph_width(&font, 'm')).max(1.0);
    let room = (ui.available_width() / one) as usize;
    let long = path.chars().count();
    let shown = if long > room {
        let end: String = path.chars().skip(long - room.saturating_sub(1)).collect();
        format!("…{end}")
    } else {
        path.to_owned()
    };
    let text = RichText::new(shown).font(font).color(colors.text_muted);
    ui.add(Label::new(text).truncate()).on_hover_text(path);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::{Folder, Stage};
    use vyron_core::Locale;
    use vyron_panel::fake::Fake;

    /// The part of the settings on stage, with what the window does of it.
    struct Part {
        agents: Agents,
        all: Vec<ExternalAgent>,
        root: Option<PathBuf>,
        saved: Vec<(Option<String>, ExternalAgent)>,
        removed: Vec<String>,
        t: &'static Strings,
        wide: f32,
    }

    fn part(locale: Locale, all: Vec<ExternalAgent>) -> Part {
        Part {
            agents: Agents::default(),
            all,
            root: None,
            saved: Vec::new(),
            removed: Vec::new(),
            t: locale.strings(),
            wide: 560.0,
        }
    }

    fn drawn(part: Part) -> Stage<Part> {
        Stage::with(Fake::default(), part, |ui, part, _, _, colors| {
            ui.set_max_width(part.wide);
            part.agents.rows(ui, &part.all, part.t, colors);
            let root = part.root.as_deref();
            match part.agents.wants.take() {
                Some(Wants::Save) => {
                    let form = part.agents.form.as_mut().unwrap();
                    part.saved.extend(form.save(&part.all, root));
                }
                Some(Wants::Remove(name)) => part.removed.push(name),
                Some(Wants::Choose) | None => {}
            }
            if let Some(form) = &mut part.agents.form {
                form.look(&part.all, root);
            }
            false
        })
    }

    /// A program there is on any computer that runs this test.
    fn here() -> String {
        std::env::current_exe().unwrap().display().to_string()
    }

    fn nora() -> ExternalAgent {
        ExternalAgent {
            name: "Agent of Nora".into(),
            program: here(),
            args: vec!["--talk".into(), "with a space".into()],
            keep: vec!["NORA_KEY".into()],
            asks: vec!["ask".into()],
        }
    }

    fn typed(change: impl FnOnce(&mut Form)) -> Form {
        let mut form = Form {
            name: " Other ".into(),
            program: format!(" {} ", here()),
            args: "--talk\n\n  --level=2 \n".into(),
            ..Form::default()
        };
        change(&mut form);
        form
    }

    #[test]
    fn what_is_typed_is_saved_clean() {
        let all = [nora()];
        let (old, agent) = typed(|_| {}).save(&all, None).unwrap();
        assert_eq!(old, None);
        let expected = ExternalAgent {
            name: "Other".into(),
            program: here(),
            args: vec!["--talk".into(), "--level=2".into()],
            ..ExternalAgent::default()
        };
        assert_eq!(agent, expected);
        // One already there comes back as it was, its own name not taken.
        let (old, agent) = Form::of(&all[0]).save(&all, None).unwrap();
        assert_eq!(old.as_deref(), Some("Agent of Nora"));
        assert_eq!(agent, all[0]);
    }

    #[test]
    fn what_is_wrong_is_not_saved() {
        let all = [nora()];
        let project = Folder::with(&[("run.sh", ""), ("tools/agent", "")]);
        let root = project.0.as_path();
        let wrong = |change: &dyn Fn(&mut Form)| {
            let mut form = typed(change);
            assert_eq!(form.save(&all, Some(root)), None);
            form.bad
        };
        assert_eq!(wrong(&|f| f.name = "  ".into()), [Bad::Name]);
        assert_eq!(wrong(&|f| f.name = "agent OF nora".into()), [Bad::Name]);
        assert_eq!(wrong(&|f| f.name = "n".repeat(41)), [Bad::Name]);
        assert_eq!(wrong(&|f| f.program = String::new()), [Bad::Program]);
        let gone = "no-such-agent-of-nora";
        assert_eq!(wrong(&|f| f.program = gone.into()), [Bad::Program]);
        let inside = root.join("tools").join("agent").display().to_string();
        assert_eq!(wrong(&|f| f.program = inside.clone()), [Bad::Inside]);
        let file = Bad::Argument("run.sh".into());
        assert_eq!(
            wrong(&|f| f.args = "--with=run.sh".into()),
            std::slice::from_ref(&file)
        );
        // Both are told at once.
        let both = wrong(&|f| {
            f.program = inside.clone();
            f.args = "run.sh".into();
        });
        assert_eq!(both, [Bad::Inside, file.clone()]);
        assert_eq!(
            wrong(&|f| f.args = "--token\nof-nora".into()),
            [Bad::Secret]
        );
        for line in ["NORA_KEY=1", "NORA KEY", "1_KEY", "é"] {
            let bad = wrong(&|f| f.keep = format!("NORA_ID\n{line}"));
            assert_eq!(bad, [Bad::Variable], "{line}");
        }
        // Without a project, there is nothing to compare with: the launch
        // does.
        assert!(
            typed(|f| f.args = "run.sh".into())
                .save(&all, None)
                .is_some()
        );
        assert!(typed(|f| f.keep = "_K1".into()).save(&all, None).is_some());
    }

    #[test]
    fn what_is_wrong_is_told_under_its_field_and_goes_once_corrected() {
        let mut stage = drawn(part(Locale::En, Vec::new()));
        let t = Locale::En.strings();
        stage.assert_shows(&[t.xa_none]);
        stage.click(t.xa_add);
        // Three fields, no more.
        stage.assert_shows(&[t.xa_name, t.xa_program, t.xa_args, t.xa_args_hint]);
        stage.assert_hides(&[t.xa_none, t.xa_keep, t.xa_modes, t.xa_bad_name]);
        stage.click(t.save);
        stage.assert_shows(&[t.xa_bad_name, t.xa_bad_program]);
        assert!(stage.view().saved.is_empty());
        let form = stage.view().agents.form.as_mut().unwrap();
        form.name = "Agent of Nora".into();
        form.choose(Path::new(&here()));
        form.keep = "NORA_KEY=1".into();
        stage.draw();
        stage.assert_hides(&[t.xa_bad_name, t.xa_bad_program]);
        stage.assert_shows(&[&fill(t.xa_found, &[&here()])]);
        // What is wrong out of sight is shown.
        stage.click(t.save);
        stage.assert_shows(&[t.xa_bad_variable, t.xa_keep_hint, t.xa_modes_hint]);
        let form = stage.view().agents.form.as_mut().unwrap();
        form.keep = "NORA_KEY".into();
        form.changed = true;
        stage.draw();
        stage.assert_hides(&[t.xa_bad_variable]);
        stage.click(t.save);
        let saved = &stage.view().saved;
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].1.keep, ["NORA_KEY"]);
        stage.click(t.cancel);
        stage.assert_shows(&[t.xa_none]);
    }

    #[test]
    fn one_is_taken_away_only_after_a_yes() {
        let mut stage = drawn(part(Locale::En, vec![nora()]));
        let t = Locale::En.strings();
        let sure = fill(t.xa_remove_sure, &[&"Agent of Nora"]);
        stage.click(t.xa_remove);
        stage.assert_shows(&[&sure]);
        stage.click(t.cancel);
        stage.assert_hides(&[&sure]);
        assert!(stage.view().removed.is_empty());
        stage.click(t.xa_remove);
        // The sentence says the word too: the button is under it.
        let last = stage
            .placed()
            .into_iter()
            .rfind(|(text, _)| text == t.xa_remove);
        stage.click_at(last.unwrap().1.center());
        assert_eq!(stage.view().removed, ["Agent of Nora"]);
        stage.click(t.xa_edit);
        stage.assert_shows(&[t.xa_modes, t.save]);
    }

    #[test]
    fn the_agents_and_their_form_fit_a_narrow_window() {
        for locale in Locale::ALL {
            let t = locale.strings();
            let long = ExternalAgent {
                name: "An agent with a name as long as it can".into(),
                program: format!("/tools/{}/the-agent", "of/nora/that/are/far/".repeat(4)),
                ..nora()
            };
            let mut narrow = part(locale, vec![nora(), long]);
            narrow.wide = 300.0;
            let mut stage = drawn(narrow);
            stage.assert_fits(300.0);
            // The end of the path is what tells the program.
            stage.assert_shows(&["the-agent", "…", t.xa_edit, t.xa_remove, t.xa_add]);
            stage.click(t.xa_remove);
            stage.assert_fits(300.0);
            let project = Folder::with(&[("run.sh", "")]);
            let part = stage.view();
            part.root = Some(project.0.clone());
            part.agents.add();
            let form = part.agents.form.as_mut().unwrap();
            form.args = "run.sh\n--token=of-nora".into();
            form.keep = "NORA_KEY=1".into();
            stage.draw();
            stage.click(t.save);
            stage.assert_fits(300.0);
            let argument = fill(t.xa_bad_argument, &[&"run.sh"]);
            stage.assert_shows(&[
                t.xa_bad_name,
                t.xa_bad_program,
                &argument,
                t.xa_bad_secret,
                t.xa_bad_variable,
                t.cancel,
            ]);
        }
    }
}
