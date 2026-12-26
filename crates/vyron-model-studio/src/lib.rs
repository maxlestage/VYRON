//! Model Studio: to make AI models in VYRON. A file of weights read and
//! checked (its tensors, its parameters, whether loading it runs code),
//! the memory a model needs to answer and to be trained, a data set
//! checked before training, the curves of a training run and what they
//! say, and new model projects (Ollama, LoRA, PyTorch, scikit-learn) from
//! templates. The model writes the model card and advises on training.
//!
//! - [`models`]: a file of weights read without running it, the memory a
//!   model needs, and the new projects;
//! - [`ml_data`]: a data set checked before training;
//! - [`ml_runs`]: the curves of a training run and what they say.

pub mod ml_data;
pub mod ml_runs;
pub mod models;

#[cfg(test)]
#[path = "../../vyron-panel/tests/stage/mod.rs"]
mod stage;

use egui::{Color32, Frame, Margin, RichText, ScrollArea, Sense, Stroke, Ui, pos2, vec2};
use ml_data::{Fault, Personal};
use ml_runs::{Finding, Run};
use models::{Kit, Model, Precision, Safety, Shape, Training};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_core::paths::readable;
use vyron_core::process::plain;
use vyron_core::{Language, Strings};
use vyron_filesystem::Door;
use vyron_panel::ai_job::AiJob;
use vyron_panel::host::{AnswerView, Host};
use vyron_panel::look::{Palette, mix};
use vyron_panel::modal::{self, chip};
use vyron_panel::task::{self, Task};
use vyron_panel::unread::{self, Unread};
use vyron_panel::{icons, spinner};

/// The tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    /// A file of weights.
    #[default]
    Model,
    /// The memory a model needs.
    Memory,
    /// A data set.
    Data,
    /// The curves of a training run.
    Runs,
    /// A new project.
    New,
}

/// A dataset's report and, when it has a validation sibling, the lines it
/// shares with it.
pub type DataCheck = (ml_data::Report, Option<(PathBuf, Vec<usize>)>);

/// The Model Studio window.
pub struct ModelStudioState {
    /// Whether it is open.
    pub open: bool,
    /// The tab shown.
    pub tab: Tab,
    /// The files of the project: weights, data sets, runs.
    pub found: (Vec<PathBuf>, Vec<PathBuf>, Vec<PathBuf>),
    /// What was not there when they were looked for.
    unread: Unread,
    /// The file of weights, and what it holds.
    pub model_path: String,
    /// What it holds.
    pub model: Option<Result<Model, String>>,
    /// The file read: the field may have changed since.
    model_read: PathBuf,
    model_job: Option<Task<Result<Model, String>>>,
    /// The parameters, as written (`8b`).
    pub params: String,
    /// The layers, the width, the share of key/value heads.
    pub shape: Shape,
    /// The precision of the weights.
    pub precision: Precision,
    /// The context, in tokens.
    pub context: u32,
    /// The tokens of a batch, to train.
    pub batch: u32,
    /// The data set, and what was found.
    pub data_path: String,
    /// What was found, and the examples shared with its validation set.
    pub data: Option<Result<DataCheck, String>>,
    /// The file checked: the field may have changed since.
    data_checked: PathBuf,
    /// The most tokens an example may hold.
    pub data_context: usize,
    /// The run.
    pub run_path: String,
    /// Its curves.
    pub run: Option<Result<Run, String>>,
    /// The file read: the field may have changed since.
    run_read: PathBuf,
    /// The curves hidden.
    pub hidden: HashSet<String>,
    /// The project to make.
    pub kit: Kit,
    /// Its name.
    pub name: String,
    /// What the model answers.
    pub ai: Option<AiJob>,
}

impl Default for ModelStudioState {
    fn default() -> Self {
        ModelStudioState {
            open: false,
            tab: Tab::Model,
            found: Default::default(),
            unread: Unread::default(),
            model_path: String::new(),
            model: None,
            model_read: PathBuf::new(),
            model_job: None,
            params: "8b".to_owned(),
            shape: Shape {
                parameters: 8e9,
                layers: 32,
                hidden: 4096,
                kv_ratio: 0.25,
                context: 0,
            },
            precision: Precision::Q4,
            context: 8192,
            batch: 2048,
            data_path: String::new(),
            data: None,
            data_checked: PathBuf::new(),
            data_context: 4096,
            run_path: String::new(),
            run: None,
            run_read: PathBuf::new(),
            hidden: HashSet::new(),
            kit: Kit::Ollama,
            name: String::new(),
            ai: None,
        }
    }
}

impl ModelStudioState {
    /// Whether a file of weights is being read.
    pub fn reading(&self) -> bool {
        self.model_job.is_some()
    }

    /// Whether what is known of the weights is about the file of the field.
    fn model_known(&self) -> bool {
        self.model.is_some() && self.model_read == Path::new(self.model_path.trim())
    }

    /// Whether the report is about the data set of the field.
    fn data_known(&self) -> bool {
        self.data.is_some() && self.data_checked == Path::new(self.data_path.trim())
    }

    /// Whether the curves are those of the run of the field.
    fn run_known(&self) -> bool {
        self.run.is_some() && self.run_read == Path::new(self.run_path.trim())
    }
}

/// The files of a project that Model Studio reads, a few levels deep.
pub fn discover(root: &Path) -> (Vec<PathBuf>, Vec<PathBuf>, Vec<PathBuf>) {
    let (mut weights, mut data, mut runs) = (Vec::new(), Vec::new(), Vec::new());
    let mut stack = vec![(root.to_path_buf(), 0)];
    let mut seen = 0;
    while let Some((dir, depth)) = stack.pop() {
        let Ok(read) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut entries: Vec<PathBuf> = read.flatten().map(|e| e.path()).collect();
        entries.sort();
        for p in entries {
            seen += 1;
            if seen > 20_000 {
                break;
            }
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if p.is_dir() {
                let skip = name.starts_with('.')
                    || matches!(
                        name,
                        "node_modules" | "target" | "__pycache__" | "venv" | "dist" | "build"
                    );
                if !skip && depth < 5 {
                    stack.push((p, depth + 1));
                }
                continue;
            }
            if ml_runs::is_run(&p) {
                runs.push(p);
            } else if models::is_model(&p) {
                weights.push(p);
            } else if ml_data::is_dataset(&p)
                && (name.ends_with(".jsonl")
                    || name.contains("train")
                    || name.contains("data")
                    || p.parent().is_some_and(|d| d.ends_with("data")))
            {
                data.push(p);
            }
        }
    }
    (weights, data, runs)
}

#[derive(Default)]
struct Asked {
    inspect: bool,
    analyse: bool,
    read_run: bool,
    create: bool,
    ollama: bool,
    pick: Option<Tab>,
    active: Option<Tab>,
    open: Option<(PathBuf, usize)>,
    ai: Option<Tab>,
    to_editor: bool,
    from_model: bool,
    /// How the window shows an answer of the model.
    answer: Option<AnswerView>,
}

impl ModelStudioState {
    /// Opens the Model Studio, with the files of the project.
    pub fn show(&mut self, app: &mut dyn Host) {
        let s = &mut *self;
        s.open = true;
        if let Some(root) = app.root() {
            s.unread = app.unread();
            s.found = discover(&root);
            if s.model_path.is_empty()
                && let Some(p) = s.found.0.first()
            {
                s.model_path = typed(p);
            }
            if s.data_path.is_empty()
                && let Some(p) = s.found.1.first()
            {
                s.data_path = typed(p);
            }
            if s.run_path.is_empty()
                && let Some(p) = s.found.2.first()
            {
                s.run_path = typed(p);
            }
            if s.name.is_empty() {
                let folder = root.file_name().map_or_else(
                    || root.display().to_string(),
                    |n| n.to_string_lossy().into_owned(),
                );
                s.name = models::model_name(&folder);
            }
        }
        // The file shown, if it is one of these.
        if let Some(path) = app.active_path() {
            let s = &mut *self;
            if models::is_model(&path)
                && !path
                    .extension()
                    .is_some_and(|e| e == "bin" && path.metadata().is_ok_and(|m| m.len() < 1024))
            {
                s.model_path = typed(&path);
                s.tab = Tab::Model;
            } else if ml_runs::is_run(&path) {
                s.run_path = typed(&path);
                s.tab = Tab::Runs;
            } else if ml_data::is_dataset(&path) {
                s.data_path = typed(&path);
                s.tab = Tab::Data;
            }
        }
        // What was found is read at once, if it is not too big to read
        // while the window opens; a model is read in the background.
        let small =
            |p: &str| std::fs::metadata(p.trim()).is_ok_and(|m| m.is_file() && m.len() < 32 << 20);
        let s = &*self;
        let (model, data, run) = (
            !(s.model_known() || s.reading() && s.model_read == Path::new(s.model_path.trim()))
                && !s.model_path.trim().is_empty(),
            !s.data_known() && small(&s.data_path),
            !s.run_known() && !s.run_path.trim().is_empty(),
        );
        if model {
            self.inspect_model(app);
        }
        if data {
            self.analyse_dataset();
        }
        if run {
            self.read_run();
        }
    }

    /// The person leaves the project `left`, for another one or for none:
    /// its files are not proposed any more. One picked elsewhere stays.
    pub fn leave(&mut self, left: &Path) {
        let left = plain(left);
        let its = |path: &str| Path::new(path.trim()).starts_with(&left);
        self.found = Default::default();
        self.unread = Unread::default();
        self.name.clear();
        self.ai = None;
        if its(&self.model_path) {
            self.model_path.clear();
            self.model = None;
            self.model_job = None;
        }
        if its(&self.data_path) {
            self.data_path.clear();
            self.data = None;
        }
        if its(&self.run_path) {
            self.run_path.clear();
            self.run = None;
            self.hidden.clear();
        }
    }

    /// Reads the file of weights, in the background (it may be large).
    fn inspect_model(&mut self, app: &dyn Host) {
        let path = PathBuf::from(self.model_path.trim());
        if path.as_os_str().is_empty() {
            return;
        }
        self.model_read.clone_from(&path);
        self.model_job = Some(Task::spawn(
            "vyron-model-studio",
            &app.repaint(),
            move |_| models::inspect(&path),
        ));
        self.ai = None;
    }

    /// Takes what was read, and what the model answers.
    pub fn poll(&mut self, t: &Strings) {
        let s = &mut *self;
        if let Some(ended) = s.model_job.as_mut().and_then(Task::poll) {
            let m = task::done_or(ended, &fill(t.task_lost, &[&t.ms_inspect]));
            s.model_job = None;
            if let Ok(model) = &m
                && model.parameters() > 0
            {
                let mut shape = model.shape();
                if shape.kv_ratio == 1.0 {
                    shape.kv_ratio = s.shape.kv_ratio;
                }
                s.shape = shape;
                s.params = models::count(shape.parameters)
                    .replace(' ', "")
                    .to_ascii_lowercase();
                if let Some((dtype, _)) = model.by_dtype().first()
                    && let Some(p) = Precision::of_dtype(dtype)
                {
                    s.precision = p;
                }
            }
            s.model = Some(m);
        }
        if let Some(job) = &mut s.ai {
            job.poll();
        }
    }

    /// Checks the data set.
    fn analyse_dataset(&mut self) {
        let s = &mut *self;
        let path = PathBuf::from(s.data_path.trim());
        s.ai = None;
        s.data = Some(match std::fs::read_to_string(&path) {
            Err(e) => Err(e.to_string()),
            Ok(text) => {
                let report = ml_data::analyse(&text, &path, s.data_context);
                let shared = ml_data::sibling(&path).and_then(|other| {
                    let o = std::fs::read_to_string(&other).ok()?;
                    Some((other.clone(), ml_data::overlap(&text, &path, &o, &other)))
                });
                Ok((report, shared))
            }
        });
        s.data_checked = path;
    }

    /// Reads the run.
    fn read_run(&mut self) {
        let s = &mut *self;
        s.run_read = PathBuf::from(s.run_path.trim());
        s.run = Some(ml_runs::read(&s.run_read));
        s.ai = None;
        // Values of another scale than the losses are hidden at first: the
        // learning rate would flatten every curve.
        s.hidden.clear();
        if let Some(Ok(run)) = &s.run {
            for series in &run.series {
                let name = series.name.to_ascii_lowercase();
                if name.contains("learning_rate")
                    || name == "lr"
                    || name.ends_with("/lr")
                    || name == "epoch"
                {
                    s.hidden.insert(series.name.clone());
                }
            }
        }
    }

    /// Makes the project chosen.
    fn create_model_project(&mut self, app: &mut dyn Host) {
        let t = app.strings();
        let root = app.root().or_else(|| std::env::current_dir().ok());
        let Some(root) = root else {
            return;
        };
        let s = &*self;
        let name = models::model_name(&s.name);
        let name = if name.is_empty() {
            "my-model".to_owned()
        } else {
            name
        };
        let kit = s.kit;
        let dir = root.join(&name);
        if app.keeps_from_writing(&dir) {
            return;
        }
        let mut door = match app.root() {
            Some(root) => app.door(&root),
            // Where VYRON was started from: no project holds it.
            None => Door::of_person(None),
        };
        let created = models::create(&mut door, kit, &dir, &name);
        app.changed(door.close());
        match created {
            Ok(files) => {
                app.say(
                    Level::Info,
                    fill(t.ms_created, &[&name, &kit.name(), &readable(&dir)]),
                );
                if let Some(main) = files.iter().find(|f| f.ends_with(kit.main())) {
                    app.open_file(main.clone(), 0, 0);
                }
                if let Some(root) = app.root() {
                    self.unread = app.unread();
                    self.found = discover(&root);
                }
                let s = &mut *self;
                if kit == Kit::Lora {
                    s.data_path = typed(&dir.join("data/train.jsonl"));
                }
                s.name = name;
            }
            Err(e) => app.say(
                Level::Error,
                fill(t.ms_create_failed, &[&readable(&dir), &e]),
            ),
        }
    }

    /// Builds the Ollama model of the project made, in a terminal.
    fn ollama_create(&mut self, app: &mut dyn Host) {
        let root = app.root();
        let name = models::model_name(&self.name);
        let Some(root) = root else { return };
        if name.is_empty() {
            return;
        }
        // The terminal opens at the root of the project: the file is named
        // from there, by the name of the model (letters, digits, `-`, `_`).
        // The path of the project is never typed in the shell: a folder
        // named `a"; rm …` would run what follows the quote.
        let file = if root.join(&name).join("Modelfile").is_file() {
            format!("{name}/Modelfile")
        } else {
            "Modelfile".to_owned()
        };
        app.run_in_terminal(
            format!("ollama create {name}"),
            format!("ollama create {name} -f {file}"),
        );
    }

    /// Asks the model about the tab shown.
    fn ask_model_studio(&mut self, tab: Tab, app: &mut dyn Host) {
        let t = app.strings();
        let s = &*self;
        let question = match tab {
            Tab::Model => {
                let Some(Ok(m)) = &s.model else { return };
                let mut q = format!(
                    "File: {}\nFormat: {}\nSize: {}\nParameters: {}\nSafety: {}\n",
                    s.model_path,
                    m.format.name(),
                    t.size_by_thousands(m.size as f64),
                    models::count(m.parameters() as f64),
                    safety_text(t, &m.safety)
                );
                for (d, n) in m.by_dtype() {
                    q.push_str(&format!("- {d}: {}\n", models::count(n as f64)));
                }
                for (k, v) in m
                    .metadata
                    .iter()
                    .filter(|(k, _)| !k.starts_with("tokenizer."))
                    .take(40)
                {
                    q.push_str(&format!(
                        "{k} = {}\n",
                        v.chars().take(200).collect::<String>()
                    ));
                }
                q
            }
            Tab::Data => {
                let Some(Ok((r, shared))) = &s.data else {
                    return;
                };
                let mut q = format!(
                    "Data set: {}\nShape: {}\nExamples: {}\nTokens: {} (mean {}, longest {})\n",
                    readable(&s.data_checked),
                    r.shape.as_ref().map_or("?", |s| s.name()),
                    r.examples,
                    r.tokens,
                    r.mean(),
                    r.longest
                );
                for (f, lines) in &r.faults {
                    q.push_str(&format!("- {}: {} lines\n", fault_text(t, *f), lines.len()));
                }
                for (p, lines) in &r.personal {
                    q.push_str(&format!(
                        "- personal data {}: {} lines\n",
                        personal_text(t, *p),
                        lines.len()
                    ));
                }
                for (l, n) in r.labels.iter().take(20) {
                    q.push_str(&format!("label {l}: {n}\n"));
                }
                if let Some((_, lines)) = shared {
                    q.push_str(&format!(
                        "Examples shared with the validation set: {}\n",
                        lines.len()
                    ));
                }
                q.push_str(&format!(
                    "Model size planned: {} parameters; memory with QLoRA: {}\n",
                    s.params,
                    t.size_by_thousands(models::training(&s.shape, Training::Qlora, s.batch).total)
                ));
                q
            }
            Tab::Runs => {
                let Some(Ok(run)) = &s.run else { return };
                let mut q = format!("Run: {}\n", s.run_path);
                for series in &run.series {
                    let n = series.points.len();
                    let pick: Vec<String> = series
                        .points
                        .iter()
                        .step_by((n / 12).max(1))
                        .map(|(x, y)| format!("{x}:{y:.4}"))
                        .collect();
                    q.push_str(&format!("{}: {}\n", series.name, pick.join(" ")));
                }
                for f in ml_runs::diagnose(run) {
                    q.push_str(&format!("- {}\n", finding_text(t, &f)));
                }
                q
            }
            _ => return,
        };
        let system = match tab {
            Tab::Model => t.ms_ai_card_system,
            Tab::Data => t.ms_ai_data_system,
            _ => t.ms_ai_runs_system,
        };
        let job = app.ask_ai(system, question);
        self.ai = Some(job);
    }
}

/// How safe a file is, in words.
pub fn safety_text(t: &Strings, s: &Safety) -> String {
    match s {
        Safety::Data => t.ms_safe_data.to_owned(),
        Safety::Usual => t.ms_safe_usual.to_owned(),
        Safety::Unknown(g) => fill(t.ms_safe_unknown, &[&g.join(", ")]),
        Safety::Dangerous(g) => fill(t.ms_safe_dangerous, &[&g.join(", ")]),
        Safety::Unread => t.ms_safe_unread.to_owned(),
        Safety::KerasCode(g) => fill(t.ms_safe_keras_code, &[&g.join(", ")]),
        Safety::KerasUnread => t.ms_safe_keras_unread.to_owned(),
    }
}

/// A fault of a data set, in words.
pub fn fault_text(t: &Strings, f: Fault) -> &'static str {
    match f {
        Fault::Invalid => t.ms_f_invalid,
        Fault::OtherShape => t.ms_f_other_shape,
        Fault::Empty => t.ms_f_empty,
        Fault::Duplicate => t.ms_f_duplicate,
        Fault::BadRole => t.ms_f_bad_role,
        Fault::NoAnswer => t.ms_f_no_answer,
        Fault::Order => t.ms_f_order,
        Fault::TooLong => t.ms_f_too_long,
        Fault::NoLabel => t.ms_f_no_label,
    }
}

/// Personal data, in words.
pub fn personal_text(t: &Strings, p: Personal) -> &'static str {
    match p {
        Personal::Email => t.ms_p_email,
        Personal::Phone => t.ms_p_phone,
        Personal::Card => t.ms_p_card,
        Personal::Iban => t.ms_p_iban,
        Personal::Secret => t.ms_p_secret,
    }
}

/// What the curves say, in words.
pub fn finding_text(t: &Strings, f: &Finding) -> String {
    match f {
        Finding::NotANumber { series, step } => fill(t.ms_r_nan, &[series, step]),
        Finding::Infinite { series, step } => fill(t.ms_r_infinite, &[series, step]),
        Finding::Overfitting {
            best_step,
            best,
            last,
        } => fill(
            t.ms_r_overfitting,
            &[best_step, &format!("{best:.4}"), &format!("{last:.4}")],
        ),
        Finding::Diverging { from, to } => fill(
            t.ms_r_diverging,
            &[&format!("{from:.4}"), &format!("{to:.4}")],
        ),
        Finding::Plateau { value } => fill(t.ms_r_plateau, &[&format!("{value:.4}")]),
        Finding::Learning { from, to } => fill(
            t.ms_r_learning,
            &[&format!("{from:.4}"), &format!("{to:.4}")],
        ),
    }
}

/// The window.
///
/// Says whether it was closed, so the editor takes the keys back.
pub fn window(
    state: &mut ModelStudioState,
    app: &mut dyn Host,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) -> bool {
    if !state.open {
        return false;
    }
    let mut asked = Asked {
        answer: Some(app.answer_view()),
        ..Asked::default()
    };
    let total_ram = models::memory_here() as f64;
    unread::say(ctx, app, &state.unread);
    let header = modal::show(
        ctx,
        "vyron-model-studio",
        t,
        colors,
        (icons::BEAKER, t.ms_title, t.ms_subtitle),
        (1180.0, 840.0),
        None,
        |ui| {
            ui.horizontal(|ui| {
                for (tab, label) in [
                    (Tab::Model, t.ms_tab_model),
                    (Tab::Memory, t.ms_tab_memory),
                    (Tab::Data, t.ms_tab_data),
                    (Tab::Runs, t.ms_tab_runs),
                    (Tab::New, t.ms_tab_new),
                ] {
                    if ui.selectable_label(state.tab == tab, label).clicked() && state.tab != tab {
                        state.tab = tab;
                        if let Some(job) = &mut state.ai {
                            job.stop();
                        }
                        state.ai = None;
                    }
                }
            });
            ui.separator();
            ScrollArea::vertical()
                .id_salt("vyron-model-studio-body")
                .auto_shrink([false, false])
                .show(ui, |ui| match state.tab {
                    Tab::Model => model_tab(ui, state, t, colors, &mut asked),
                    Tab::Memory => memory_tab(ui, state, t, colors, total_ram, &mut asked),
                    Tab::Data => data_tab(ui, state, t, colors, &mut asked),
                    Tab::Runs => runs_tab(ui, state, t, colors, &mut asked),
                    Tab::New => new_tab(ui, state, t, colors, &mut asked),
                });
        },
    );
    if let Some(tab) = asked.pick
        && let Some(p) = app.pick_file()
    {
        let s = &mut *state;
        let text = typed(&p);
        match tab {
            Tab::Model => {
                s.model_path = text;
                asked.inspect = true;
            }
            Tab::Data => {
                s.data_path = text;
                asked.analyse = true;
            }
            _ => {
                s.run_path = text;
                asked.read_run = true;
            }
        }
    }
    if let Some(tab) = asked.active
        && let Some(p) = app.active_path()
    {
        let s = &mut *state;
        let text = typed(&p);
        match tab {
            Tab::Model => {
                s.model_path = text;
                asked.inspect = true;
            }
            Tab::Data => {
                s.data_path = text;
                asked.analyse = true;
            }
            _ => {
                s.run_path = text;
                asked.read_run = true;
            }
        }
    }
    if asked.inspect {
        state.inspect_model(app);
    }
    if asked.analyse {
        state.analyse_dataset();
    }
    if asked.read_run {
        state.read_run();
    }
    if asked.create {
        state.create_model_project(app);
    }
    if asked.ollama {
        state.ollama_create(app);
    }
    if asked.from_model
        && let Some(Ok(m)) = &state.model
    {
        let shape = m.shape();
        let s = &mut *state;
        if shape.parameters > 0.0 {
            s.shape.parameters = shape.parameters;
            s.params = models::count(shape.parameters)
                .replace(' ', "")
                .to_ascii_lowercase();
        }
        if shape.layers > 0 {
            s.shape.layers = shape.layers;
        }
        if shape.hidden > 0 {
            s.shape.hidden = shape.hidden;
        }
        s.tab = Tab::Memory;
    }
    if let Some(tab) = asked.ai {
        state.ask_model_studio(tab, app);
    }
    if asked.to_editor
        && let Some(job) = &state.ai
    {
        let text = job.answer.clone();
        state.open = false;
        app.open_scratch(&text, Language::Markdown);
    }
    if let Some((p, line)) = asked.open {
        state.open = false;
        app.open_file(p, line.saturating_sub(1), 0);
    }
    if header.close {
        state.open = false;
        if let Some(job) = &mut state.ai {
            job.stop();
        }
        return true;
    }
    false
}

/// A path in a field: as a person writes it, and it still opens the file.
fn typed(path: &Path) -> String {
    plain(path).display().to_string()
}

fn muted(ui: &mut Ui, text: &str, colors: &Palette) {
    ui.add(egui::Label::new(RichText::new(text).size(12.0).color(colors.text_muted)).wrap());
}

/// Says that what follows is about the file `read`, and not about the one
/// typed since, which the button `action` reads.
fn other_file(ui: &mut Ui, read: &Path, action: &str, t: &Strings, colors: &Palette) {
    let name = read
        .file_name()
        .map_or_else(|| readable(read), |n| n.to_string_lossy().into_owned());
    ui.add_space(4.0);
    ui.label(
        RichText::new(format!(
            "{}  {}",
            icons::WARNING,
            fill(t.ms_other_file, &[&name, &action])
        ))
        .color(colors.warning),
    )
    .on_hover_text(readable(read));
}

fn heading(ui: &mut Ui, text: &str, colors: &Palette) {
    ui.add_space(6.0);
    ui.label(RichText::new(text).strong().size(13.5).color(colors.text));
    ui.add_space(2.0);
}

/// The field of a file, the files found, and the buttons to choose one.
fn file_row(
    ui: &mut Ui,
    path: &mut String,
    found: &[PathBuf],
    tab: Tab,
    action: &str,
    t: &Strings,
    asked: &mut Asked,
) -> bool {
    let mut go = false;
    ui.horizontal(|ui| {
        let r = ui.add(
            egui::TextEdit::singleline(path)
                .hint_text(t.ms_path_hint)
                .font(egui::TextStyle::Monospace)
                .desired_width(560.0),
        );
        if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            go = true;
        }
        if ui
            .add_enabled(!path.trim().is_empty(), egui::Button::new(action))
            .clicked()
        {
            go = true;
        }
        if ui.button(t.ms_choose).clicked() {
            asked.pick = Some(tab);
        }
        if ui.button(t.ms_active_file).clicked() {
            asked.active = Some(tab);
        }
    });
    if !found.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(t.ms_found).size(11.5));
            for p in found.iter().take(12) {
                let name = p
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let parent = p
                    .parent()
                    .and_then(|d| d.file_name())
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let chosen = *path == typed(p);
                if ui
                    .selectable_label(
                        chosen,
                        RichText::new(format!("{parent}/{name}"))
                            .monospace()
                            .size(11.0),
                    )
                    .on_hover_text(readable(p))
                    .clicked()
                {
                    *path = typed(p);
                    go = true;
                }
            }
        });
    }
    go
}

fn ai_block(
    ui: &mut Ui,
    job: Option<&AiJob>,
    label: &str,
    tab: Tab,
    t: &'static Strings,
    colors: &Palette,
    asked: &mut Asked,
) {
    ui.add_space(8.0);
    let busy = job.is_some_and(|j| !j.done);
    ui.horizontal(|ui| {
        if ui
            .add_enabled(
                !busy,
                egui::Button::new(format!("{}  {label}", icons::SPARKLE)),
            )
            .clicked()
        {
            asked.ai = Some(tab);
        }
        if job.is_some_and(|j| j.done && j.error.is_none() && !j.answer.is_empty())
            && ui.button(t.ms_to_editor).clicked()
        {
            asked.to_editor = true;
        }
    });
    let Some(job) = job else { return };
    ui.add_space(4.0);
    if let Some(answer) = asked.answer {
        answer(ui, job, t, colors);
    }
}

fn stat(ui: &mut Ui, label: &str, value: &str, colors: &Palette) {
    Frame::new()
        .fill(colors.surface)
        .corner_radius(8)
        .inner_margin(Margin::symmetric(12, 6))
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new(value).strong().size(17.0).color(colors.text));
                ui.label(RichText::new(label).size(11.0).color(colors.text_muted));
            });
        });
}

fn model_tab(
    ui: &mut Ui,
    s: &mut ModelStudioState,
    t: &'static Strings,
    colors: &Palette,
    asked: &mut Asked,
) {
    muted(ui, t.ms_model_intro, colors);
    ui.add_space(6.0);
    if file_row(
        ui,
        &mut s.model_path,
        &s.found.0,
        Tab::Model,
        t.ms_inspect,
        t,
        asked,
    ) {
        asked.inspect = true;
    }
    if s.reading() {
        ui.horizontal(|ui| {
            spinner::spinner(ui);
            ui.label(t.ms_reading);
        });
        return;
    }
    if s.model.is_some() && !s.model_known() {
        other_file(ui, &s.model_read, t.ms_inspect, t, colors);
    }
    let m = match &s.model {
        None => return,
        Some(Err(e)) => {
            ui.label(RichText::new(fill(t.ms_failed, &[&t.plain(e)])).color(colors.error));
            return;
        }
        Some(Ok(m)) => m,
    };
    ui.add_space(8.0);
    // Whether loading it runs code: first, it matters most.
    let (color, icon) = match &m.safety {
        Safety::Data | Safety::Usual => (colors.success, icons::CHECK),
        Safety::Unknown(_) | Safety::KerasCode(_) | Safety::KerasUnread => {
            (colors.warning, icons::WARNING)
        }
        Safety::Dangerous(_) | Safety::Unread => (colors.error, icons::ERROR),
    };
    Frame::new()
        .fill(mix(colors.background, color, 0.10))
        .corner_radius(8)
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(icon).color(color).size(16.0));
                ui.add(
                    egui::Label::new(RichText::new(safety_text(t, &m.safety)).color(colors.text))
                        .wrap(),
                );
            });
            if m.format.runs_code() {
                muted(ui, t.ms_pickle_advice, colors);
            }
        });
    ui.add_space(8.0);
    ui.horizontal_wrapped(|ui| {
        stat(ui, t.ms_format, m.format.name(), colors);
        stat(ui, t.ms_size, &t.size_by_thousands(m.size as f64), colors);
        if m.parameters() > 0 {
            stat(
                ui,
                t.ms_parameters,
                &models::count(m.parameters() as f64),
                colors,
            );
            stat(ui, t.ms_tensors, &m.tensors.len().to_string(), colors);
        }
        let shape = m.shape();
        if shape.layers > 0 {
            stat(ui, t.ms_layers, &shape.layers.to_string(), colors);
        }
        if let Some(a) = m.metadata.get("general.architecture") {
            stat(ui, t.ms_architecture, a, colors);
        }
    });
    if m.parameters() > 0
        && ui
            .button(format!("{}  {}", icons::GRAPH, t.ms_to_memory))
            .clicked()
    {
        asked.from_model = true;
    }
    if !m.globals.is_empty() {
        heading(ui, t.ms_globals, colors);
        ui.horizontal_wrapped(|ui| {
            for g in &m.globals {
                let c = match models::verdict(g) {
                    models::Verdict::Dangerous => colors.error,
                    models::Verdict::Unknown => colors.warning,
                    models::Verdict::Usual => colors.text_muted,
                };
                chip(ui, g, c, colors);
            }
        });
    }
    let dtypes = m.by_dtype();
    if !dtypes.is_empty() {
        heading(ui, t.ms_dtypes, colors);
        let total = m.parameters().max(1) as f64;
        for (d, n) in &dtypes {
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{d:>8}")).monospace());
                let (rect, _) = ui.allocate_exact_size(vec2(260.0, 10.0), Sense::hover());
                ui.painter().rect_filled(rect, 3.0, colors.surface);
                let mut fill_rect = rect;
                fill_rect.set_width(rect.width() * (*n as f64 / total) as f32);
                ui.painter().rect_filled(fill_rect, 3.0, colors.accent);
                ui.label(
                    RichText::new(models::count(*n as f64))
                        .size(11.5)
                        .color(colors.text_muted),
                );
            });
        }
    }
    let blocks = m.blocks();
    if !blocks.is_empty() {
        heading(ui, &fill(t.ms_blocks, &[&blocks.len()]), colors);
        egui::Grid::new("vyron-ms-blocks")
            .striped(true)
            .show(ui, |ui| {
                for (name, n, p) in blocks.iter().take(200) {
                    ui.label(RichText::new(name).monospace().size(11.5));
                    ui.label(
                        RichText::new(fill(t.ms_n_tensors, &[n]))
                            .size(11.5)
                            .color(colors.text_muted),
                    );
                    ui.label(RichText::new(models::count(*p as f64)).size(11.5));
                    ui.end_row();
                }
            });
    }
    let meta: Vec<(&String, &String)> = m
        .metadata
        .iter()
        .filter(|(k, _)| !k.starts_with("tokenizer.ggml.merges"))
        .collect();
    if !meta.is_empty() {
        heading(ui, t.ms_metadata, colors);
        egui::Grid::new("vyron-ms-meta")
            .striped(true)
            .show(ui, |ui| {
                for (k, v) in meta.iter().take(120) {
                    ui.label(
                        RichText::new(*k)
                            .monospace()
                            .size(11.5)
                            .color(colors.text_muted),
                    );
                    let v: String = v.chars().take(160).collect();
                    ui.label(RichText::new(v).size(11.5));
                    ui.end_row();
                }
            });
    }
    ai_block(
        ui,
        s.ai.as_ref(),
        t.ms_ai_card,
        Tab::Model,
        t,
        colors,
        asked,
    );
}

/// Which memories a need fits in.
fn fits(ui: &mut Ui, need: f64, ram: f64, t: &Strings, colors: &Palette) {
    ui.horizontal_wrapped(|ui| {
        for gb in [8.0, 12.0, 16.0, 24.0, 48.0, 80.0] {
            let ok = need <= gb * 1e9 * 0.95;
            chip(
                ui,
                &format!("GPU {gb:.0} G{}", t.byte_letter),
                if ok {
                    colors.success
                } else {
                    colors.text_muted
                },
                colors,
            );
        }
        if ram > 0.0 {
            let ok = need <= ram * 0.8;
            chip(
                ui,
                &fill(t.ms_this_computer, &[&t.size_by_thousands(ram)]),
                if ok { colors.success } else { colors.error },
                colors,
            );
        }
    });
}

fn memory_tab(
    ui: &mut Ui,
    s: &mut ModelStudioState,
    t: &'static Strings,
    colors: &Palette,
    ram: f64,
    _asked: &mut Asked,
) {
    muted(ui, t.ms_memory_intro, colors);
    ui.add_space(6.0);
    egui::Grid::new("vyron-ms-shape")
        .spacing(vec2(12.0, 6.0))
        .show(ui, |ui| {
            ui.label(t.ms_parameters);
            let r = ui.add(
                egui::TextEdit::singleline(&mut s.params)
                    .desired_width(100.0)
                    .hint_text("8b"),
            );
            if r.changed()
                && let Some(p) = models::parse_count(&s.params)
            {
                s.shape.parameters = p;
            }
            ui.end_row();
            let l = ui.label(t.ms_layers);
            ui.add(egui::DragValue::new(&mut s.shape.layers).range(0..=512))
                .labelled_by(l.id);
            ui.end_row();
            let l = ui.label(t.ms_hidden);
            ui.add(
                egui::DragValue::new(&mut s.shape.hidden)
                    .range(0..=65_536)
                    .speed(64),
            )
            .labelled_by(l.id);
            ui.end_row();
            let l = ui.label(t.ms_kv_ratio).on_hover_text(t.ms_kv_ratio_hint);
            ui.add(egui::Slider::new(&mut s.shape.kv_ratio, 0.03..=1.0).step_by(0.01))
                .labelled_by(l.id);
            ui.end_row();
            let l = ui.label(t.ms_context);
            ui.add(
                egui::DragValue::new(&mut s.context)
                    .range(256..=1_048_576)
                    .speed(256),
            )
            .labelled_by(l.id);
            ui.end_row();
        });
    heading(ui, t.ms_precision, colors);
    ui.horizontal_wrapped(|ui| {
        for p in Precision::ALL {
            if ui.selectable_label(s.precision == p, p.name()).clicked() {
                s.precision = p;
            }
        }
    });
    let need = models::inference(&s.shape, s.precision, s.context);
    heading(ui, t.ms_to_answer, colors);
    ui.horizontal_wrapped(|ui| {
        stat(ui, t.ms_weights, &t.size_by_thousands(need.weights), colors);
        stat(ui, t.ms_kv_cache, &t.size_by_thousands(need.extra), colors);
        stat(ui, t.ms_total, &t.size_by_thousands(need.total), colors);
    });
    fits(ui, need.total, ram, t, colors);
    // Every precision at a glance.
    egui::Grid::new("vyron-ms-precisions")
        .striped(true)
        .show(ui, |ui| {
            for p in Precision::ALL {
                let n = models::inference(&s.shape, p, s.context);
                ui.label(RichText::new(p.name()).monospace().size(11.5));
                ui.label(RichText::new(t.size_by_thousands(n.total)).size(11.5));
                ui.end_row();
            }
        });
    heading(ui, t.ms_to_train, colors);
    ui.horizontal(|ui| {
        let l = ui.label(t.ms_batch_tokens);
        ui.add(
            egui::DragValue::new(&mut s.batch)
                .range(128..=262_144)
                .speed(128),
        )
        .labelled_by(l.id);
    });
    for (how, label) in [
        (Training::Full, t.ms_train_full),
        (Training::Lora, t.ms_train_lora),
        (Training::Qlora, t.ms_train_qlora),
    ] {
        let n = models::training(&s.shape, how, s.batch);
        ui.horizontal(|ui| {
            ui.label(RichText::new(label).strong());
            ui.label(RichText::new(t.size_by_thousands(n.total)).color(colors.text));
        });
        fits(ui, n.total, 0.0, t, colors);
    }
    muted(ui, t.ms_memory_note, colors);
}

fn data_tab(
    ui: &mut Ui,
    s: &mut ModelStudioState,
    t: &'static Strings,
    colors: &Palette,
    asked: &mut Asked,
) {
    muted(ui, t.ms_data_intro, colors);
    ui.add_space(6.0);
    if file_row(
        ui,
        &mut s.data_path,
        &s.found.1,
        Tab::Data,
        t.ms_check,
        t,
        asked,
    ) {
        asked.analyse = true;
    }
    ui.horizontal(|ui| {
        let l = ui.label(t.ms_data_context);
        if ui
            .add(
                egui::DragValue::new(&mut s.data_context)
                    .range(0..=1_048_576)
                    .speed(256),
            )
            .labelled_by(l.id)
            .changed()
            && s.data_known()
        {
            asked.analyse = true;
        }
    });
    if s.data.is_some() && !s.data_known() {
        other_file(ui, &s.data_checked, t.ms_check, t, colors);
    }
    let (r, shared) = match &s.data {
        None => return,
        Some(Err(e)) => {
            ui.label(RichText::new(fill(t.ms_failed, &[&t.plain(e)])).color(colors.error));
            return;
        }
        Some(Ok(d)) => d,
    };
    ui.add_space(8.0);
    ui.horizontal_wrapped(|ui| {
        stat(
            ui,
            t.ms_shape,
            r.shape.as_ref().map_or("?", |s| s.name()),
            colors,
        );
        stat(ui, t.ms_examples, &r.examples.to_string(), colors);
        stat(ui, t.ms_tokens, &models::count(r.tokens as f64), colors);
        stat(ui, t.ms_mean, &r.mean().to_string(), colors);
        stat(ui, t.ms_longest, &r.longest.to_string(), colors);
        let faulty = r.faulty();
        stat(ui, t.ms_faulty, &faulty.to_string(), colors);
    });
    // Sizes.
    heading(ui, t.ms_sizes, colors);
    let most = *r.sizes.iter().max().unwrap_or(&1).max(&1) as f32;
    for (i, label) in ["≤ 128", "≤ 512", "≤ 2048", "≤ 8192", "> 8192"]
        .iter()
        .enumerate()
    {
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("{label:>7}")).monospace().size(11.5));
            let (rect, _) = ui.allocate_exact_size(vec2(260.0, 10.0), Sense::hover());
            ui.painter().rect_filled(rect, 3.0, colors.surface);
            let mut bar = rect;
            bar.set_width(rect.width() * r.sizes[i] as f32 / most);
            ui.painter().rect_filled(bar, 3.0, colors.accent);
            ui.label(
                RichText::new(r.sizes[i].to_string())
                    .size(11.5)
                    .color(colors.text_muted),
            );
        });
    }
    let path = &s.data_checked;
    if r.faults.is_empty()
        && r.personal.is_empty()
        && shared.as_ref().is_none_or(|(_, l)| l.is_empty())
    {
        ui.add_space(6.0);
        ui.label(
            RichText::new(format!("{}  {}", icons::CHECK, t.ms_data_clean)).color(colors.success),
        );
    }
    if !r.faults.is_empty() {
        heading(ui, t.ms_faults, colors);
        for (f, lines) in &r.faults {
            let warn = matches!(f, Fault::Duplicate | Fault::TooLong | Fault::OtherShape);
            line_list(
                ui,
                fault_text(t, *f),
                lines,
                if warn { colors.warning } else { colors.error },
                path,
                colors,
                asked,
            );
        }
    }
    if !r.personal.is_empty() {
        heading(ui, t.ms_personal, colors);
        muted(ui, t.ms_personal_hint, colors);
        for (p, lines) in &r.personal {
            line_list(
                ui,
                personal_text(t, *p),
                lines,
                colors.warning,
                path,
                colors,
                asked,
            );
        }
    }
    if let Some((other, lines)) = shared {
        heading(ui, t.ms_shared, colors);
        let name = other
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if lines.is_empty() {
            ui.label(RichText::new(fill(t.ms_shared_none, &[&name])).color(colors.success));
        } else {
            line_list(
                ui,
                &fill(t.ms_shared_some, &[&name]),
                lines,
                colors.error,
                other,
                colors,
                asked,
            );
        }
    }
    if !r.labels.is_empty() {
        heading(ui, t.ms_labels, colors);
        let most = r.labels.first().map_or(1, |l| l.1).max(1) as f32;
        for (l, n) in r.labels.iter().take(30) {
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{l:>14}")).monospace().size(11.5));
                let (rect, _) = ui.allocate_exact_size(vec2(220.0, 10.0), Sense::hover());
                ui.painter().rect_filled(rect, 3.0, colors.surface);
                let mut bar = rect;
                bar.set_width(rect.width() * *n as f32 / most);
                ui.painter().rect_filled(bar, 3.0, colors.accent);
                ui.label(RichText::new(n.to_string()).size(11.5));
            });
        }
        if r.unbalanced() {
            ui.label(
                RichText::new(format!("{}  {}", icons::WARNING, t.ms_unbalanced))
                    .color(colors.warning),
            );
        }
    }
    ai_block(ui, s.ai.as_ref(), t.ms_ai_data, Tab::Data, t, colors, asked);
}

/// A fault and its lines: a click opens the file there.
fn line_list(
    ui: &mut Ui,
    label: &str,
    lines: &[usize],
    color: Color32,
    path: &Path,
    colors: &Palette,
    asked: &mut Asked,
) {
    ui.horizontal_wrapped(|ui| {
        chip(ui, &format!("{label} · {}", lines.len()), color, colors);
        // Several examples may be on the same line: one link for them all.
        // The list may be long and is drawn at each image: not copied.
        let mut different = lines
            .chunk_by(|a, b| a == b)
            .filter_map(|same| same.first());
        for l in different.by_ref().take(12) {
            if ui.link(RichText::new(l.to_string()).size(11.5)).clicked() {
                asked.open = Some((path.to_path_buf(), *l));
            }
        }
        if different.next().is_some() {
            ui.label(RichText::new("…").color(colors.text_muted));
        }
    });
}

/// The colours of the curves.
fn series_colour(i: usize, colors: &Palette) -> Color32 {
    let list = [
        colors.accent,
        colors.warning,
        colors.success,
        colors.info,
        colors.error,
        colors.text_muted,
    ];
    list[i % list.len()]
}

fn runs_tab(
    ui: &mut Ui,
    s: &mut ModelStudioState,
    t: &'static Strings,
    colors: &Palette,
    asked: &mut Asked,
) {
    muted(ui, t.ms_runs_intro, colors);
    ui.add_space(6.0);
    if file_row(
        ui,
        &mut s.run_path,
        &s.found.2,
        Tab::Runs,
        t.ms_read,
        t,
        asked,
    ) {
        asked.read_run = true;
    }
    if s.run.is_some() && !s.run_known() {
        other_file(ui, &s.run_read, t.ms_read, t, colors);
    }
    let run = match &s.run {
        None => return,
        Some(Err(e)) => {
            ui.label(RichText::new(fill(t.ms_failed, &[&t.plain(e)])).color(colors.error));
            return;
        }
        Some(Ok(r)) => r,
    };
    ui.add_space(6.0);
    for f in ml_runs::diagnose(run) {
        let color = match f {
            Finding::Learning { .. } => colors.success,
            Finding::Plateau { .. } => colors.warning,
            _ => colors.error,
        };
        Frame::new()
            .fill(mix(colors.background, color, 0.10))
            .corner_radius(6)
            .inner_margin(Margin::symmetric(10, 5))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add(
                    egui::Label::new(RichText::new(finding_text(t, &f)).color(colors.text)).wrap(),
                );
            });
        ui.add_space(3.0);
    }
    // Which curves.
    ui.horizontal_wrapped(|ui| {
        for (i, series) in run.series.iter().enumerate() {
            let shown = !s.hidden.contains(&series.name);
            let text = RichText::new(format!("● {}", series.name)).color(if shown {
                series_colour(i, colors)
            } else {
                colors.text_muted
            });
            if ui.selectable_label(shown, text).clicked() {
                if shown {
                    s.hidden.insert(series.name.clone());
                } else {
                    s.hidden.remove(&series.name);
                }
            }
        }
    });
    chart(ui, run, &s.hidden, colors);
    ai_block(ui, s.ai.as_ref(), t.ms_ai_runs, Tab::Runs, t, colors, asked);
}

/// The curves, on one chart, each on its own scale when they differ much.
fn chart(ui: &mut Ui, run: &Run, hidden: &HashSet<String>, colors: &Palette) {
    let shown: Vec<(usize, &ml_runs::Series)> = run
        .series
        .iter()
        .enumerate()
        .filter(|(_, s)| !hidden.contains(&s.name))
        .collect();
    let (rect, response) = ui.allocate_exact_size(
        vec2(ui.available_width().min(1080.0), 300.0),
        Sense::hover(),
    );
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 8.0, colors.surface);
    if shown.is_empty() {
        return;
    }
    let inner = rect.shrink2(vec2(48.0, 18.0));
    let xs = shown.iter().flat_map(|(_, s)| s.points.iter().map(|p| p.0));
    let (x0, x1) = xs.fold((f64::MAX, f64::MIN), |(a, b), x| (a.min(x), b.max(x)));
    let finite = |s: &ml_runs::Series| -> (f64, f64) {
        s.points
            .iter()
            .map(|p| p.1)
            .filter(|v| v.is_finite())
            .fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(v), b.max(v)))
    };
    // One scale for the losses together; the others each their own.
    let losses: Vec<&ml_runs::Series> = shown
        .iter()
        .map(|(_, s)| *s)
        .filter(|s| s.name.contains("loss"))
        .collect();
    let loss_range = losses
        .iter()
        .map(|s| finite(s))
        .fold((f64::MAX, f64::MIN), |(a, b), (c, d)| (a.min(c), b.max(d)));
    let x_of = |x: f64| inner.left() + ((x - x0) / (x1 - x0).max(1e-12)) as f32 * inner.width();
    for k in 0..=4 {
        let y = inner.top() + inner.height() * k as f32 / 4.0;
        painter.line_segment(
            [pos2(inner.left(), y), pos2(inner.right(), y)],
            Stroke::new(1.0, mix(colors.surface, colors.border, 0.6)),
        );
        if loss_range.0 <= loss_range.1 {
            let v = loss_range.1 - (loss_range.1 - loss_range.0) * k as f64 / 4.0;
            painter.text(
                pos2(rect.left() + 6.0, y),
                egui::Align2::LEFT_CENTER,
                format!("{v:.3}"),
                egui::FontId::monospace(10.0),
                colors.text_muted,
            );
        }
    }
    painter.text(
        pos2(inner.left(), rect.bottom() - 4.0),
        egui::Align2::LEFT_BOTTOM,
        format!("{} {x0}", run.axis),
        egui::FontId::monospace(10.0),
        colors.text_muted,
    );
    painter.text(
        pos2(inner.right(), rect.bottom() - 4.0),
        egui::Align2::RIGHT_BOTTOM,
        format!("{x1}"),
        egui::FontId::monospace(10.0),
        colors.text_muted,
    );
    for (i, series) in &shown {
        let (lo, hi) = if series.name.contains("loss") {
            loss_range
        } else {
            finite(series)
        };
        if lo > hi {
            continue;
        }
        let y_of =
            |v: f64| inner.bottom() - ((v - lo) / (hi - lo).max(1e-12)) as f32 * inner.height();
        let points: Vec<egui::Pos2> = series
            .points
            .iter()
            .filter(|p| p.1.is_finite())
            .map(|p| pos2(x_of(p.0), y_of(p.1)))
            .collect();
        let color = series_colour(*i, colors);
        if points.len() == 1 {
            painter.circle_filled(points[0], 3.0, color);
        }
        painter.add(egui::Shape::line(points.clone(), Stroke::new(1.8, color)));
        if !series.name.contains("loss") || series.points.len() <= 40 {
            for p in points.iter().step_by((points.len() / 40).max(1)) {
                painter.circle_filled(*p, 2.0, color);
            }
        }
        // The best of a validation loss.
        if run.eval().is_some_and(|e| e.name == series.name)
            && let Some((x, v)) = series.best()
        {
            let at = pos2(x_of(x), y_of(v));
            painter.circle_stroke(at, 6.0, Stroke::new(2.0, colors.success));
        }
    }
    if let Some(pos) = response.hover_pos()
        && inner.contains(pos)
    {
        let x = x0 + ((pos.x - inner.left()) / inner.width()) as f64 * (x1 - x0);
        painter.line_segment(
            [pos2(pos.x, inner.top()), pos2(pos.x, inner.bottom())],
            Stroke::new(1.0, colors.text_muted),
        );
        let mut lines = vec![format!("{} {x:.0}", run.axis)];
        for (_, s) in &shown {
            if let Some(p) = s
                .points
                .iter()
                .min_by(|a, b| (a.0 - x).abs().total_cmp(&(b.0 - x).abs()))
            {
                lines.push(format!("{}: {:.4}", s.name, p.1));
            }
        }
        let text = lines.join("\n");
        let g = painter.layout_no_wrap(text, egui::FontId::monospace(11.0), colors.text);
        let at = pos2(
            (pos.x + 10.0).min(rect.right() - g.size().x - 8.0),
            inner.top() + 4.0,
        );
        painter.rect_filled(
            egui::Rect::from_min_size(at, g.size()).expand(5.0),
            5.0,
            colors.background,
        );
        painter.galley(at, g, colors.text);
    }
}

fn new_tab(
    ui: &mut Ui,
    s: &mut ModelStudioState,
    t: &'static Strings,
    colors: &Palette,
    asked: &mut Asked,
) {
    muted(ui, t.ms_new_intro, colors);
    ui.add_space(8.0);
    for kit in Kit::ALL {
        let (title, text) = match kit {
            Kit::Ollama => (kit.name(), t.ms_kit_ollama),
            Kit::Lora => (kit.name(), t.ms_kit_lora),
            Kit::Pytorch => (kit.name(), t.ms_kit_pytorch),
            Kit::Sklearn => (kit.name(), t.ms_kit_sklearn),
        };
        let chosen = s.kit == kit;
        let r = Frame::new()
            .fill(if chosen {
                mix(colors.background, colors.accent, 0.12)
            } else {
                colors.surface
            })
            .stroke(Stroke::new(
                1.0,
                if chosen { colors.accent } else { colors.border },
            ))
            .corner_radius(8)
            .inner_margin(Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(title).strong().color(colors.text));
                muted(ui, text, colors);
            })
            .response
            .interact(Sense::click());
        if r.clicked() {
            s.kit = kit;
        }
        ui.add_space(4.0);
    }
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label(t.ms_name);
        ui.add(
            egui::TextEdit::singleline(&mut s.name)
                .hint_text("my-model")
                .desired_width(220.0),
        );
        if ui
            .button(format!("{}  {}", icons::ADD, t.ms_create))
            .clicked()
        {
            asked.create = true;
        }
        if s.kit == Kit::Ollama
            && ui
                .button(format!("{}  {}", icons::PLAY, t.ms_ollama_create))
                .on_hover_text(t.ms_ollama_hint)
                .clicked()
        {
            asked.ollama = true;
        }
    });
    let name = models::model_name(&s.name);
    if !name.is_empty() {
        muted(ui, &fill(t.ms_new_where, &[&name]), colors);
    }
}

#[cfg(test)]
mod tests;
