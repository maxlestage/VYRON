//! An agent that is a program of its own, in the panel of the assistant:
//! what it says and does, what it asks the person, and the changes it leaves
//! to review.
//!
//! The work is that of [`vyron_agent::external`], on a thread; here is what
//! the window keeps of it, and how it is drawn. What a question shows is not
//! masked, for the person to see all of it: it goes away with the answer. So
//! nothing here can be written to a log: no type that holds the words of the
//! agent has a `Debug`.

mod check;
mod ending;
mod form;
mod launch;

pub use check::{Checking, Over, ToCheck};
pub use form::{Agents, Form, Wants};
pub use launch::{Blocked, Launch, Stage, blocked, launch};

use crate::agent::fold;
use crate::ai::{self, Context};
use crate::changes::{self, Fate, FileChange, How, Kept, May, PAGE, Rules, Want};
use crate::writing::{self, Writing};
use egui::{Color32, Frame, Label, Margin, RichText, ScrollArea, Ui};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use vyron_agent::aside::{Left, Problem, Why};
use vyron_agent::external::{self as engine, About, Kind, Once, Status};
use vyron_agent::{Approval, Permit};
use vyron_ai::Role;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_filesystem::Changes;
use vyron_filesystem::copies::Keeper;
use vyron_panel::icons;
use vyron_panel::look::{Palette, mix};
use vyron_panel::task::Task;

/// The most lines drawn of a turn, the last ones, unless the person asks for
/// the others.
const LINES: usize = 50;
/// How long a question is shown before it can be answered, in seconds: the
/// second click of a double click must not answer the next one.
const SETTLE: f64 = 0.5;
/// The height of a text that may be long, in points.
const TALL: f32 = 220.0;

/// What is asked, and the project it is asked for: enough to ask again.
#[derive(Clone)]
pub struct Request {
    /// The folder of the project, open when the person sent it.
    pub root: PathBuf,
    /// The words of the person.
    pub question: String,
    /// What goes with them: the selection, or the active file.
    pub context: Option<Context>,
    /// What they name with `@`.
    pub mentions: Vec<Context>,
}

impl Request {
    /// The name of its project, for the person.
    pub fn project(&self) -> String {
        match self.root.file_name() {
            Some(name) => name.to_string_lossy().into_owned(),
            None => vyron_core::paths::readable(&self.root),
        }
    }
}

/// What became of a question.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reply {
    /// Allowed, this time.
    Allowed,
    /// Allowed each time it is the same, in this turn.
    Always,
    /// Refused.
    Refused,
    /// Nobody answered: refused.
    Late,
}

/// A line of the turn, as shown.
pub enum Line {
    /// The agent said it.
    Said(String),
    /// A tool it uses, and whether its details are shown.
    Tool {
        /// The tool, as last told.
        step: engine::Step,
        /// Its details are shown.
        open: bool,
    },
    /// A question answered: nothing is kept of it but its kind.
    Answered {
        /// The kind of thing it asked to do.
        kind: Kind,
        /// The answer.
        how: Reply,
    },
}

/// A question that waits for the person.
pub struct Pending {
    /// What is asked.
    pub question: engine::Question,
    /// When it was first on screen.
    since: Option<f64>,
    /// The person ticked: the same way each time.
    same: bool,
    /// The mode chosen among those offered, by its place.
    mode: Option<usize>,
}

/// What the thread of a turn sends.
pub enum News {
    /// The agent goes on.
    Update(engine::Update),
    /// Neovim did not save this file: nothing was started.
    Unsaved(String),
    /// It is over. Nothing is read after.
    Done(Box<Finished>),
}

impl News {
    /// What to send of an update. The changes of the last one are read and
    /// cut into lines here, on the thread: see [`changes::proposals`].
    pub fn of(update: engine::Update, root: &Path, kept: Kept) -> News {
        match update {
            engine::Update::End(ended) => News::Done(Box::new(Finished::of(*ended, root, kept))),
            update => News::Update(update),
        }
    }
}

/// How a turn ended.
pub enum Ending {
    /// As the engine tells it.
    Told(engine::Outcome),
    /// Its thread stopped before it could tell.
    Lost,
}

/// The name of an end, for the log: never what the agent said.
pub fn outcome_name(outcome: &engine::Outcome) -> &'static str {
    use engine::Outcome;
    match outcome {
        Outcome::Answered(_) => "answered",
        Outcome::Stopped => "stopped",
        Outcome::NoCopy(_) => "no copy",
        Outcome::NotTrusted => "not trusted",
        Outcome::NotStarted(_) => "not started",
        Outcome::SignInNeeded(_) => "sign in needed",
        Outcome::WrongVersion(_) => "wrong version",
        Outcome::ModeNotSet(_) => "mode not set",
        Outcome::ModeLeft(_) => "mode left",
        Outcome::NotWanted => "not wanted",
        Outcome::Silent(_) => "silent",
        Outcome::Failed(_) => "failed",
        Outcome::Crashed { .. } => "crashed",
    }
}

/// What a turn leaves: what the engine tells, its changes ready to be read.
pub struct Finished {
    /// How it ended.
    pub outcome: Ending,
    /// The changes to review.
    pub files: Vec<FileChange>,
    /// The files that also changed in the project, which keeps its own.
    pub clashes: Vec<String>,
    /// The files made where the project has one that is only online.
    pub online: Vec<String>,
    /// What stayed in the copy, and why.
    pub left: Vec<Left>,
    /// Some new files were not looked at.
    pub cut: bool,
    /// The files of the project that changed meanwhile, without review.
    pub meanwhile: Vec<String>,
    /// Some new files of the project were not looked at.
    pub meanwhile_cut: bool,
    /// How many tools it used past those shown.
    pub more_tools: usize,
    /// Why the copy could not be compared.
    pub problem: Option<Problem>,
    /// The last lines of its program are shown.
    last_open: bool,
    /// The files that stayed in the copy are shown.
    stayed_open: bool,
}

impl Finished {
    /// The end the engine tells, for the project at `root`. `kept` is
    /// what keeps the files it replaces.
    pub fn of(mut ended: engine::Ended, root: &Path, kept: Kept) -> Finished {
        // Told apart: the project did not change there.
        let online: HashSet<&String> = ended.online.iter().collect();
        ended.clashes.retain(|path| !online.contains(path));
        Finished {
            outcome: Ending::Told(ended.outcome),
            files: changes::proposals(root, ended.changes, kept),
            clashes: ended.clashes,
            online: ended.online,
            left: ended.left,
            cut: ended.cut,
            meanwhile: ended.meanwhile,
            meanwhile_cut: ended.meanwhile_cut,
            more_tools: ended.more_tools,
            problem: ended.problem,
            last_open: false,
            stayed_open: false,
        }
    }

    /// The end of a turn whose thread stopped: its copy is lost with it.
    fn lost() -> Finished {
        Finished {
            outcome: Ending::Lost,
            files: Vec::new(),
            clashes: Vec::new(),
            online: Vec::new(),
            left: Vec::new(),
            cut: false,
            meanwhile: Vec::new(),
            meanwhile_cut: false,
            more_tools: 0,
            problem: None,
            last_open: false,
            stayed_open: false,
        }
    }

    /// Nothing came of the work, and nothing stayed behind.
    fn is_empty(&self) -> bool {
        self.files.is_empty()
            && self.clashes.is_empty()
            && self.online.is_empty()
            && self.left.is_empty()
            && !self.cut
            && self.meanwhile.is_empty()
            && !self.meanwhile_cut
            && self.problem.is_none()
    }
}

/// What [`Run::take`] leaves to the turn and to the window.
#[derive(Default)]
pub struct Took {
    /// The agent thought it.
    pub thought: Option<String>,
    /// Its last words: they are the answer.
    pub text: Option<String>,
    /// The agent is in the mode the person chose for it: its settings can
    /// keep this id.
    pub mode: Option<String>,
    /// Nothing was started, this file being not saved.
    pub unsaved: Option<String>,
}

/// What a click in a turn asks of the window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Asked {
    /// Something of the changes to review.
    Files(changes::Want),
    /// Start again in this mode of the agent, by its id: see
    /// [`Run::use_mode`].
    UseMode(String),
    /// Forget the modes kept for this agent: it is asked again.
    OtherMode,
    /// It went on without questions: the next turns of the conversation do
    /// too.
    Free,
    /// Ask the same again.
    Retry,
    /// Open the settings of the agent.
    Settings,
    /// Open a terminal out of the project, to sign in.
    Terminal,
    /// The agent of the card can be started.
    Agree,
    /// It is not started, and the request is given back.
    Cancel,
    /// Trust the project open.
    Trust,
}

/// A turn of an external agent: at work, or over.
pub struct Run {
    /// The name of the agent.
    pub name: String,
    /// What it was asked. Its root is the project of the changes.
    pub request: Request,
    /// The mark of what the person agreed to start.
    pub mark: String,
    /// What it said and did, in order.
    pub lines: Vec<Line>,
    /// The copy, once made: how many files it has, and what it leaves out.
    pub copied: Option<(usize, Vec<Left>)>,
    /// The documents never saved: they are not in the copy.
    pub unsaved_new: Vec<String>,
    /// The question that waits.
    pub pending: Option<Pending>,
    /// It works without a mode known to ask.
    pub free: bool,
    /// The mode it said it is in, one in which it asks.
    pub mode: Option<engine::Mode>,
    /// The mode it was started again for, not in its settings yet.
    pub trying: Option<String>,
    /// Nobody said whether to go on without questions.
    pub late: bool,
    /// All the lines are drawn, and not the last ones only.
    pub all_lines: bool,
    /// How its changes are shown. Set by the window before each drawing:
    /// until then, nothing can be written.
    pub how: How,
    /// How it ended.
    pub end: Option<Finished>,
    /// The person chose this mode: it starts again once this turn is over.
    pub again_with: Option<String>,
    /// How long the person has to answer.
    pub patience: Duration,
    /// It can be asked again now. Set by the window before each drawing, as
    /// `how` is.
    pub again: bool,
    /// A terminal can be opened in the home folder of the person. Set by the
    /// window too.
    pub terminal: bool,
    /// The status bar said that its question waits, the panel being hidden:
    /// the number of that question.
    pub told: Option<u64>,
    /// Neovim is asked for its files before something is done to the changes:
    /// what, and those it has not saved, none when it did not answer.
    pub checking: Option<(changes::Want, Task<Option<Vec<String>>>)>,
    /// Where a file is copied before it is written, deleted or put back. Set
    /// by the window when it starts: until then, nowhere.
    pub copies: Keeper,
    /// The files being written or put back, in the background.
    pub writing: Option<Writing>,
    /// When it was asked.
    pub since: Instant,
    /// Something came after the copy.
    started: bool,
    /// What the copy leaves out is shown.
    left_open: bool,
    /// The modes kept for it were forgotten.
    mode_forgotten: bool,
    answers: mpsc::Sender<engine::Answer>,
    leash: engine::Leash,
    /// The leave to work, taken back once the project is left.
    permit: Permit,
    work: Task<(), News>,
}

impl Run {
    /// A turn that starts, with the thread that does it, where the answers
    /// go, what stops the program at once, and the leave it was given.
    pub fn new(
        name: String,
        mark: String,
        request: Request,
        work: Task<(), News>,
        answers: mpsc::Sender<engine::Answer>,
        leash: engine::Leash,
        permit: Permit,
    ) -> Run {
        let how = How {
            shown: PAGE,
            may: May::Working,
            project: request.project(),
            writing: false,
        };
        Run {
            name,
            request,
            mark,
            lines: Vec::new(),
            copied: None,
            unsaved_new: Vec::new(),
            pending: None,
            free: false,
            mode: None,
            trying: None,
            late: false,
            all_lines: false,
            how,
            end: None,
            again_with: None,
            patience: engine::PATIENCE,
            again: false,
            terminal: false,
            told: None,
            checking: None,
            copies: Keeper::nowhere(),
            writing: None,
            since: Instant::now(),
            started: false,
            left_open: false,
            mode_forgotten: false,
            answers,
            leash,
            permit,
            work,
        }
    }

    /// Still at work.
    pub fn running(&self) -> bool {
        self.end.is_none()
    }

    /// Asks it to stop. It is gone a few seconds later, and what it did is
    /// shown. It does not start again, even in the mode chosen just before.
    pub fn stop(&mut self) {
        self.again_with = None;
        self.work.stop();
    }

    /// The project is left, or is not trusted any more: it is stopped at
    /// once, and starts nothing.
    pub fn leave(&mut self) {
        self.again_with = None;
        self.permit.withdraw();
        if self.copied.is_none() {
            // Only the copy is under way, which looks at nothing else.
            self.work.stop();
        }
    }

    /// Whether it still has the leave to work.
    pub fn may_work(&self) -> bool {
        self.permit.may_run()
    }

    /// Whether it was asked to stop, and is not gone yet.
    pub fn stopping(&self) -> bool {
        self.running() && (self.work.stopping() || !self.may_work())
    }

    /// Stops it now, and waits until it is gone: for a window that closes.
    pub fn kill(&self) {
        self.leash.kill();
    }

    /// How many of its files are proposed, and wait for the person.
    pub fn waiting_review(&self) -> usize {
        let files = self.end.iter().flat_map(|end| &end.files);
        files.filter(|f| f.undecided()).count()
    }

    /// How many of its files would be lost with it: proposed, or accepted and
    /// not written yet.
    pub fn at_stake(&self) -> usize {
        let files = self.end.iter().flat_map(|end| &end.files);
        files.filter(|f| f.at_stake()).count()
    }

    /// How many others were not written, or not put back, as the person
    /// asked the last time.
    pub fn missed(&self) -> usize {
        let files = self.end.iter().flat_map(|end| &end.files);
        files.filter(|f| f.not_done() && !f.at_stake()).count()
    }

    /// Does what a click in its changes asks. What it writes is written in
    /// the background: [`Run::settle`] says when it is done.
    pub fn ask(&mut self, want: &Want, rules: &Rules, ctx: &egui::Context) {
        if let Some(end) = &mut self.end {
            let changes = (self.request.root.as_path(), end.files.as_mut_slice());
            writing::ask(&mut self.writing, changes, want, rules, &self.copies, ctx);
        }
    }

    /// Takes what came of the files being written. Once it is over, what was
    /// written. `lost` is said of the ones nothing came of.
    pub fn settle(&mut self, lost: &str) -> Option<Vec<Changes>> {
        let files = (self.end.as_mut()).map_or(&mut [][..], |end| end.files.as_mut_slice());
        let written = (self.writing.as_mut()?).poll(files, lost)?;
        self.writing = None;
        self.copies.rest();
        Some(written)
    }

    /// It is over, and left nothing to look at but how it ended.
    pub fn left_nothing(&self) -> bool {
        self.end.as_ref().is_some_and(Finished::is_empty)
    }

    /// The time the person has to answer, in minutes.
    fn minutes(&self) -> u64 {
        self.patience.as_secs().div_ceil(60).max(1)
    }

    /// What its thread sent since the last time, to [take](Run::take). A
    /// thread that stopped before telling the end is told as such: the turn
    /// does not stay at work for ever.
    pub fn news(&mut self) -> Vec<News> {
        let mut news = self.work.items();
        let ended = self.work.poll();
        if ended.is_some() {
            // What it sent just before it ended.
            news.extend(self.work.items());
            let told = |n: &News| matches!(n, News::Done(_) | News::Unsaved(_));
            if self.running() && !news.iter().any(told) {
                // Nobody holds the program any more.
                self.kill();
                news.push(News::Done(Box::new(Finished::lost())));
            }
        }
        news
    }

    /// Takes in what the thread sent, and gives what is not for the run.
    pub fn take(&mut self, news: News) -> Took {
        let mut took = Took::default();
        if self.end.is_some() {
            return took;
        }
        match news {
            News::Unsaved(name) => took.unsaved = Some(name),
            News::Done(end) => took.text = self.finish(*end),
            News::Update(update) => self.update(update, &mut took),
        }
        took
    }

    fn update(&mut self, update: engine::Update, took: &mut Took) {
        use engine::Update;
        self.started |= !matches!(update, Update::Copied(..));
        match update {
            Update::Copied(files, left) => self.copied = Some((files, left)),
            Update::Said(text) => match self.lines.last_mut() {
                Some(Line::Said(said)) => {
                    said.push_str("\n\n");
                    said.push_str(&text);
                }
                _ => self.lines.push(Line::Said(text)),
            },
            Update::Thought(text) => took.thought = Some(text),
            Update::Tool(step) => {
                let known = self.lines.iter_mut().rev().find_map(|line| match line {
                    Line::Tool { step: known, .. } if known.id == step.id => Some(known),
                    _ => None,
                });
                match known {
                    Some(known) => *known = step,
                    None => self.lines.push(Line::Tool { step, open: false }),
                }
            }
            Update::Mode(mode) => {
                if self.trying.as_ref() == Some(&mode.id) {
                    took.mode = self.trying.take();
                }
                self.mode = Some(mode);
            }
            Update::Question(question) => {
                self.pending = Some(Pending {
                    question,
                    since: None,
                    same: false,
                    mode: None,
                });
            }
            Update::Unanswered(number) => {
                let asked = |p: &mut Pending| p.question.number == number;
                if let Some(pending) = self.pending.take_if(asked) {
                    match pending.question.about {
                        About::Act(request) => self.lines.push(Line::Answered {
                            kind: request.kind,
                            how: Reply::Late,
                        }),
                        About::NeverAsks { .. } => self.late = true,
                    }
                }
            }
            // The thread sends it as `News::Done`, its lines ready.
            Update::End(ended) => {
                let root = self.request.root.clone();
                took.text = self.finish(Finished::of(*ended, &root, Kept::Nothing));
            }
        }
    }

    /// Keeps the end, and gives the last words of the agent: the answer.
    fn finish(&mut self, end: Finished) -> Option<String> {
        self.pending = None;
        self.end = Some(end);
        match self.lines.pop() {
            Some(Line::Said(text)) => Some(text),
            Some(line) => {
                self.lines.push(line);
                None
            }
            None => None,
        }
    }

    /// Answers the question that waits: nothing is kept of it but its kind.
    pub fn answer(&mut self, approval: Approval) {
        let Some(pending) = self.pending.take() else {
            return;
        };
        let question = pending.question.number;
        let _ = self.answers.send(engine::Answer { question, approval });
        match pending.question.about {
            About::Act(request) => self.lines.push(Line::Answered {
                kind: request.kind,
                how: match approval {
                    Approval::Once => Reply::Allowed,
                    Approval::Always => Reply::Always,
                    Approval::Refused => Reply::Refused,
                },
            }),
            About::NeverAsks { .. } => self.free = approval != Approval::Refused,
        }
    }

    /// Ends this turn, in which nothing was sent to the agent, for the window
    /// to start it again in this mode.
    pub fn use_mode(&mut self, id: String) {
        self.answer(Approval::Refused);
        self.again_with = Some(id);
    }
}

impl Drop for Run {
    /// Nobody would stop the program any more: it goes with its turn.
    fn drop(&mut self) {
        if self.running() {
            self.leash.kill();
        }
    }
}

/// What was said before in the project at `root`, for an agent that takes the
/// conversation up. What was said in another project, and the names of its
/// files, are not for a program started here; an answer given with a private
/// file read may say its lines, and is left out too.
pub fn said_before(turns: &[ai::Turn], root: &Path) -> Vec<engine::Turn> {
    let mut before = Vec::new();
    let mut add = |turn: engine::Turn| {
        let (engine::Turn::Person(words) | engine::Turn::Agent(words)) = &turn;
        if !words.trim().is_empty() {
            before.push(turn);
        }
    };
    for turn in turns {
        if turn.project.as_deref() != Some(root) {
            continue;
        }
        if turn.role == Role::User {
            add(engine::Turn::Person(turn.text.clone()));
            continue;
        }
        if !turn.private.is_empty() {
            let left_out = "(this answer was left out: it was made with a private file)";
            add(engine::Turn::Agent(left_out.to_owned()));
            continue;
        }
        let Some(run) = &turn.external else {
            add(engine::Turn::Agent(turn.text.clone()));
            continue;
        };
        let said = run.lines.iter().filter_map(|line| match line {
            Line::Said(text) => Some(text.as_str()),
            _ => None,
        });
        let said: Vec<&str> = said.chain([turn.text.as_str()]).collect();
        add(engine::Turn::Agent(said.join("\n\n")));
        let files = run.end.iter().flat_map(|end| &end.files);
        add(engine::Turn::Person(decided(files)));
    }
    before
}

/// Whether the conversation holds something of the project at `root` that the
/// agent of this name was not given yet, and is about to be: the last answer
/// is not its own.
pub fn not_given(turns: &[ai::Turn], root: &Path, name: &str) -> bool {
    use engine::Outcome;
    let answers = turns.iter().rev().filter(|turn| turn.role != Role::User);
    for turn in answers.filter(|turn| turn.project.as_deref() == Some(root)) {
        let Some(run) = turn.external.as_deref().filter(|run| run.name == name) else {
            return true;
        };
        // One that ended before it was sent anything was given nothing.
        let sent = !matches!(
            run.end.as_ref().map(|end| &end.outcome),
            Some(Ending::Told(
                Outcome::NoCopy(_)
                    | Outcome::NotTrusted
                    | Outcome::NotStarted(_)
                    | Outcome::SignInNeeded(_)
                    | Outcome::WrongVersion(_)
                    | Outcome::ModeNotSet(_)
                    | Outcome::NotWanted
            ))
        );
        if sent {
            return false;
        }
    }
    false
}

/// Whether the person has not decided yet on changes made for the project at
/// `root`, by an agent or the other: the next copy will not have them.
pub fn undecided(turns: &[ai::Turn], root: &Path) -> bool {
    turns.iter().any(|turn| {
        let external = (turn.external.as_deref())
            .is_some_and(|run| run.request.root == root && run.waiting_review() > 0);
        let own = (turn.run.as_deref())
            .is_some_and(|run| run.root == root && run.files.iter().any(FileChange::undecided));
        external || own
    })
}

/// What the person did of the changes of an agent, in the words it is told
/// in; nothing without changes.
fn decided<'a>(files: impl Iterator<Item = &'a FileChange>) -> String {
    let mut kinds: [(&str, Vec<&str>); 5] = [
        ("I accepted your changes to", Vec::new()),
        ("I accepted only a part of your changes to", Vec::new()),
        ("I refused those to", Vec::new()),
        (
            "Your changes were not written to these files, which had changed since",
            Vec::new(),
        ),
        ("I have not decided on", Vec::new()),
    ];
    for file in files {
        let kind = match file.fate() {
            Fate::Open | Fate::NotUndone(_) | Fate::Kept if file.partly() => 1,
            // Being written, it was accepted.
            Fate::Open | Fate::NotUndone(_) | Fate::Kept | Fate::Writing => 0,
            Fate::Refused | Fate::Undone => 2,
            Fate::Failed(_) => 3,
            Fate::Proposed | Fate::NotWritten(_) => 4,
        };
        kinds[kind].1.push(file.path());
    }
    let told = kinds.iter().filter(|(_, files)| !files.is_empty());
    let told: Vec<String> = told
        .map(|(what, files)| format!("{what}: {}.", files.join(", ")))
        .collect();
    told.join(" ")
}

/// A small text, on as many lines as it needs.
fn small(ui: &mut Ui, text: impl Into<String>, color: Color32) {
    ui.add(Label::new(RichText::new(text).size(12.0).color(color)).wrap());
}

/// One choice among others, and whether it was just clicked. Its circle has
/// an edge: on the colour of a card, nobody saw the empty ones.
fn radio(ui: &mut Ui, on: bool, text: impl Into<String>, colors: &Palette) -> bool {
    ui.scope(|ui| {
        let edge = egui::Stroke::new(1.0, colors.text_muted);
        ui.visuals_mut().widgets.inactive.bg_stroke = edge;
        ui.radio(on, text.into()).clicked()
    })
    .inner
}

/// The modes an agent offers, by its own words, one of them chosen: the one
/// just clicked.
fn mode_rows(
    ui: &mut Ui,
    modes: &[engine::Mode],
    current: Option<&str>,
    chosen: Option<usize>,
    t: &Strings,
    colors: &Palette,
) -> Option<usize> {
    let mut clicked = None;
    for (i, mode) in modes.iter().enumerate() {
        let mut name = mode.name.clone();
        if current == Some(mode.id.as_str()) {
            name = format!("{name} {}", t.xa_never_now);
        }
        if radio(ui, chosen == Some(i), name, colors) {
            clicked = Some(i);
        }
        if let Some(about) = mode.about.as_ref().filter(|about| !about.trim().is_empty()) {
            // Under its name, and not under its button.
            let left = ui.spacing().icon_width + ui.spacing().icon_spacing;
            let margin = Margin {
                left: left as i8,
                ..Margin::ZERO
            };
            Frame::new().inner_margin(margin).show(ui, |ui| {
                small(ui, about.as_str(), colors.text_muted);
            });
        }
    }
    clicked
}

/// The words of a program, whole: they scroll when there are many, and not
/// because they are at the bottom of the conversation. `salt`
/// tells them from those of another question, which start from their top.
fn whole(ui: &mut Ui, salt: impl egui::AsIdSalt, text: &str, colors: &Palette) {
    words(ui, salt, text, false, colors);
}

/// The same, from its last lines when `newest`: they stay in view while more
/// come.
fn words(ui: &mut Ui, salt: impl egui::AsIdSalt, text: &str, newest: bool, colors: &Palette) {
    Frame::new()
        .fill(colors.surface_alt)
        .corner_radius(6.0)
        .inner_margin(Margin::same(6))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ScrollArea::vertical()
                .id_salt(salt)
                .max_height(TALL)
                .min_scrolled_height(TALL)
                .auto_shrink([false, true])
                .stick_to_bottom(newest)
                .show(ui, |ui| {
                    let text = RichText::new(text).monospace().size(12.0);
                    ui.add(Label::new(text.color(colors.text)).wrap());
                });
        });
}

/// The icon of what an agent does.
fn icon_of(kind: Kind) -> &'static str {
    match kind {
        Kind::Read => icons::EYE,
        Kind::Edit => icons::EDIT,
        Kind::Delete => icons::TRASH,
        Kind::Move => icons::ARROW_RIGHT,
        Kind::Search => icons::SEARCH,
        Kind::Execute => icons::TERMINAL,
        Kind::Think => icons::LIGHTBULB,
        Kind::Fetch => icons::GLOBE,
        Kind::SwitchMode => icons::SETTINGS,
        Kind::Other => icons::TOOLS,
    }
}

/// What an agent does, for the person.
pub fn kind_text(kind: Kind, t: &Strings) -> &'static str {
    let place = match kind {
        Kind::Read => 0,
        Kind::Edit => 1,
        Kind::Delete => 2,
        Kind::Move => 3,
        Kind::Search => 4,
        Kind::Execute => 5,
        Kind::Think => 6,
        Kind::Fetch => 7,
        Kind::SwitchMode => 8,
        Kind::Other => 9,
    };
    t.xa_kinds[place]
}

/// Why a file is not in the copy, or does not come back from it.
pub fn why_text(why: Why, t: &Strings) -> &'static str {
    let place = match why {
        Why::Private => 0,
        Why::Ignored => 1,
        Why::Excluded => 2,
        Why::Link => 3,
        Why::TooLarge => 4,
        Why::Name => 5,
        Why::Git => 6,
        Why::NotAFile => 7,
        Why::Unreadable => 8,
        Why::Moved => 9,
    };
    t.xa_whys[place]
}

/// The files that stayed on their side, one a line, each with why. There may
/// be thousands: only those on screen are laid out.
fn left_out(ui: &mut Ui, salt: impl egui::AsIdSalt, left: &[Left], t: &Strings, muted: Color32) {
    ScrollArea::vertical()
        .id_salt(salt)
        .max_height(TALL)
        .min_scrolled_height(TALL)
        .auto_shrink([false, true])
        .show_rows(ui, 14.0, left.len(), |ui, rows| {
            for item in &left[rows] {
                let text = format!("{} · {}", item.path, why_text(item.why, t));
                let label = RichText::new(text.as_str()).size(11.5).color(muted);
                ui.add(Label::new(label).truncate()).on_hover_text(text);
            }
        });
}

/// The turn so far, from its top: how the agent works, the copy, what it
/// said and did.
pub fn steps(
    ui: &mut Ui,
    run: &mut Run,
    index: usize,
    t: &Strings,
    colors: &Palette,
) -> Option<Asked> {
    let muted = colors.text_muted;
    let mut asked = None;
    if run.free {
        small(
            ui,
            format!("{}  {}", icons::SHIELD, t.xa_free),
            colors.warning,
        );
    } else if let Some(mode) = &run.mode {
        small(ui, fill(t.xa_mode, &[&mode.name]), muted);
        if run.mode_forgotten {
            small(ui, t.xa_mode_forgotten, muted);
        } else {
            let again = RichText::new(t.xa_mode_again).size(12.0);
            if ui.link(again).clicked() {
                run.mode_forgotten = true;
                asked = Some(Asked::OtherMode);
            }
        }
    }
    if let Some((files, left)) = &run.copied {
        small(ui, fill(t.xa_copied, &[files]), muted);
        if !left.is_empty() {
            let title = fill(t.xa_not_copied, &[&left.len()]);
            fold(ui, &mut run.left_open, &title, muted, false);
            if run.left_open {
                left_out(ui, ("vyron-xa-left", index), left, t, muted);
            }
        }
        if !run.unsaved_new.is_empty() {
            let names = run.unsaved_new.join(", ");
            small(ui, fill(t.xa_not_saved_new, &[&names]), colors.warning);
        }
    }
    let earlier = run.lines.len().saturating_sub(LINES);
    let first = if run.all_lines { 0 } else { earlier };
    if first > 0 {
        let text = RichText::new(fill(t.xa_earlier, &[&first])).size(12.0);
        run.all_lines = ui.link(text).clicked();
    }
    let running = run.running();
    for (i, line) in run.lines.iter_mut().enumerate().skip(first) {
        match line {
            Line::Said(text) => {
                let text = RichText::new(text.as_str()).color(colors.text).size(13.0);
                ui.add(Label::new(text).wrap());
            }
            Line::Tool { step, open } => tool(ui, step, open, running, (index, i), t, colors),
            Line::Answered { kind, how } => {
                let (place, icon) = match how {
                    Reply::Allowed => (0, icons::CHECK),
                    Reply::Always => (1, icons::CHECK),
                    Reply::Refused => (2, icons::CIRCLE_SLASH),
                    Reply::Late => (3, icons::CIRCLE_SLASH),
                };
                let text = fill(t.xa_answered[place], &[&kind_text(*kind, t)]);
                small(ui, format!("{icon}  {text}"), muted);
            }
        }
    }
    asked
}

/// A tool of the agent, on one line; its details under it once opened.
fn tool(
    ui: &mut Ui,
    step: &engine::Step,
    open: &mut bool,
    running: bool,
    place: (usize, usize),
    t: &Strings,
    colors: &Palette,
) {
    let muted = colors.text_muted;
    let title = step.title.split_whitespace().collect::<Vec<_>>().join(" ");
    let title = if title.is_empty() {
        kind_text(step.kind, t)
    } else {
        &title
    };
    let mut text = format!("{}  {title}", icon_of(step.kind));
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let mut mark =
            |icon: &str, color| drop(ui.label(RichText::new(icon).size(12.0).color(color)));
        match step.status {
            Status::Done => mark(icons::CHECK, colors.success),
            Status::Failed => {
                mark(icons::CLOSE, colors.error);
                text = format!("{text} · {}", t.xa_step_failed);
            }
            Status::Pending | Status::Running if running => {
                vyron_panel::spinner::spinner(ui);
            }
            Status::Pending | Status::Running => {
                mark(icons::STOP, muted);
                text = format!("{text} · {}", t.xa_step_stopped);
            }
        }
        fold(ui, open, &text, muted, false);
    });
    if !*open {
        return;
    }
    if !step.paths.is_empty() {
        small(ui, step.paths.join("\n"), muted);
    }
    let details = [&step.input, &step.detail].into_iter().enumerate();
    for (n, text) in details.filter_map(|(n, text)| Some((n, text.as_ref()?))) {
        if !text.trim().is_empty() {
            whole(ui, ("vyron-xa-step", place, n), text, colors);
        }
    }
}

/// The bottom of the turn: the question that waits, where the agent is, or
/// what it left.
pub fn view(
    ui: &mut Ui,
    run: &mut Run,
    index: usize,
    t: &Strings,
    colors: &Palette,
) -> Option<Asked> {
    let minutes = run.minutes();
    run.how.writing = run.writing.is_some();
    if let Some(end) = &mut run.end {
        let around = ending::End {
            name: &run.name,
            minutes,
            late: run.late,
            index,
            how: &run.how,
            again: run.again,
            terminal: run.terminal,
            t,
            colors,
        };
        let asked = around.top(ui, end);
        let want = changes::list(ui, &mut end.files, index, &run.how, t, colors);
        around.bottom(ui, end);
        return want.map(Asked::Files).or(asked);
    }
    let mut asked = None;
    if !run.stopping()
        && let Some(pending) = &mut run.pending
    {
        let mut card = Card {
            name: &run.name,
            minutes,
            index,
            t,
            colors,
        };
        match card.show(ui, pending) {
            Some(Click::Answer(approval)) => {
                run.answer(approval);
                if run.free {
                    asked = Some(Asked::Free);
                }
            }
            Some(Click::Mode(id)) => asked = Some(Asked::UseMode(id)),
            None => {}
        }
    }
    let name = &run.name;
    let text = if run.stopping() {
        t.xa_stopping.to_owned()
    } else if run.pending.is_some() {
        fill(t.xa_waiting, &[name])
    } else if run.copied.is_none() && !run.started {
        t.xa_copying.to_owned()
    } else if !run.started {
        fill(t.xa_starting, &[name])
    } else {
        fill(t.xa_working, &[name])
    };
    ui.horizontal(|ui| {
        if run.pending.is_none() || run.stopping() {
            vyron_panel::spinner::spinner(ui);
        }
        small(ui, text, colors.text_muted);
    });
    asked
}

/// What was clicked in the card of a question.
enum Click {
    Answer(Approval),
    Mode(String),
}

/// The card of a question, and what it needs to be drawn.
struct Card<'a> {
    name: &'a str,
    /// The time the person has.
    minutes: u64,
    index: usize,
    t: &'a Strings,
    colors: &'a Palette,
}

impl Card<'_> {
    fn show(&mut self, ui: &mut Ui, pending: &mut Pending) -> Option<Click> {
        let now = ui.input(|i| i.time);
        let left = pending.since.map(|since| since + SETTLE - now);
        let ready = left.is_some_and(|left| left <= 0.0);
        if let Some(left) = left.filter(|left| *left > 0.0) {
            // Nothing else may move until then.
            let left = Duration::from_secs_f64(left.min(SETTLE));
            ui.ctx().request_repaint_after(left);
        }
        let card = Frame::new()
            .fill(mix(self.colors.surface, self.colors.warning, 0.12))
            .corner_radius(8.0)
            .inner_margin(Margin::same(10))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                let number = pending.question.number;
                match &pending.question.about {
                    About::Act(request) => self
                        .act(ui, request, number, &mut pending.same, ready)
                        .map(Click::Answer),
                    About::NeverAsks { modes, current } => {
                        let current = current.as_deref();
                        self.never(ui, modes, current, &mut pending.mode, ready)
                    }
                }
            });
        // Out of sight, it is not there yet.
        if pending.since.is_none() && ui.is_rect_visible(card.response.rect) {
            pending.since = Some(now);
            ui.ctx().request_repaint();
        }
        card.inner
    }

    fn title(&self, ui: &mut Ui, text: String) {
        let text = RichText::new(text).strong().color(self.colors.text);
        ui.add(Label::new(text).wrap());
    }

    fn heading(&self, ui: &mut Ui, text: &str) {
        small(ui, text, self.colors.text_muted);
    }

    /// The agent wants to do something: all it says of it, and the answers.
    fn act(
        &self,
        ui: &mut Ui,
        request: &engine::Request,
        number: u64,
        same: &mut bool,
        ready: bool,
    ) -> Option<Approval> {
        let (t, colors) = (self.t, self.colors);
        let salt = |part: &'static str| ("vyron-xa-ask", self.index, number, part);
        small(ui, fill(t.xa_asks, &[&self.name]), colors.text);
        let kind = kind_text(request.kind, t);
        self.title(ui, format!("{}  {kind}", icon_of(request.kind)));
        if !request.title.trim().is_empty() {
            // Not too tall: a long one would push the command out of sight.
            ScrollArea::vertical()
                .id_salt(salt("title"))
                .max_height(TALL / 2.0)
                .min_scrolled_height(TALL / 2.0)
                .show(ui, |ui| {
                    let title = RichText::new(&request.title).color(colors.text);
                    ui.add(Label::new(title).wrap());
                });
        }
        for (part, heading, text) in [
            ("input", t.xa_input, &request.input),
            ("shown", t.xa_shown, &request.shown),
        ] {
            if let Some(text) = text {
                self.heading(ui, heading);
                whole(ui, salt(part), text, colors);
            }
        }
        if !request.places.is_empty() {
            self.heading(ui, t.xa_places);
            ScrollArea::vertical()
                .id_salt(salt("places"))
                .max_height(TALL)
                .min_scrolled_height(TALL)
                .show(ui, |ui| {
                    for place in &request.places {
                        self.place(ui, place);
                    }
                });
        }
        if request.places.iter().any(|place| !place.inside) {
            small(ui, t.xa_outside_note, colors.warning);
        }
        if hides(request) {
            small(ui, t.xa_hidden, colors.warning);
        }
        self.heading(ui, t.xa_words);
        self.heading(ui, &fill(t.xa_time, &[&self.minutes]));
        let only_no = match request.once {
            Once::Offered => None,
            Once::NotOffered => Some(t.xa_only_refuse[0]),
            Once::TooLong => Some(t.xa_only_refuse[1]),
            Once::Unknown => Some(t.xa_only_refuse[2]),
        };
        if let Some(why) = only_no {
            small(ui, why, colors.text);
        }
        let mut answer = None;
        ui.horizontal_wrapped(|ui| {
            let yes = egui::Button::new(t.xa_once);
            if only_no.is_none() && ui.add_enabled(ready, yes).clicked() {
                answer = Some(if *same {
                    Approval::Always
                } else {
                    Approval::Once
                });
            }
            let no = egui::Button::new(t.agent_refuse);
            if ui.add_enabled(ready, no).clicked() {
                answer = Some(Approval::Refused);
            }
        });
        if only_no.is_none() {
            // The box is seen on this card, which has its colour.
            ui.visuals_mut().widgets.inactive.bg_stroke.color = colors.text_muted;
            ui.checkbox(same, RichText::new(t.xa_same).size(12.0));
        }
        answer
    }

    /// A file of a question, and what the person has to know of it.
    fn place(&self, ui: &mut Ui, place: &engine::Place) {
        let (t, colors) = (self.t, self.colors);
        let path = RichText::new(&place.path).monospace().size(12.0);
        ui.add(Label::new(path.color(colors.text)).wrap());
        let leads = place.leads.as_ref().map(|to| fill(t.xa_leads, &[to]));
        let outside = (!place.inside).then(|| t.xa_outside.to_owned());
        let private = place.private.then(|| t.xa_private.to_owned());
        let told: Vec<String> = [leads, outside, private].into_iter().flatten().collect();
        if !told.is_empty() {
            small(ui, told.join(" · "), colors.warning);
        }
    }

    /// The agent is in no mode known to ask: a mode to choose, or not, and no
    /// first of all.
    fn never(
        &self,
        ui: &mut Ui,
        modes: &[engine::Mode],
        current: Option<&str>,
        chosen: &mut Option<usize>,
        ready: bool,
    ) -> Option<Click> {
        let (t, colors) = (self.t, self.colors);
        self.title(ui, fill(t.xa_never_title, &[&self.name]));
        let text = if modes.is_empty() {
            t.xa_never_none
        } else {
            t.xa_never_pick
        };
        small(ui, text, colors.text);
        ScrollArea::vertical()
            .id_salt(("vyron-xa-modes", self.index))
            .max_height(TALL)
            .min_scrolled_height(TALL)
            .show(ui, |ui| {
                if let Some(i) = mode_rows(ui, modes, current, *chosen, t, colors) {
                    *chosen = Some(i);
                }
            });
        self.heading(ui, &fill(t.xa_time, &[&self.minutes]));
        let mut click = None;
        ui.horizontal_wrapped(|ui| {
            if vyron_panel::chrome::primary(ui, ready, t.xa_never_no.to_owned(), colors) {
                click = Some(Click::Answer(Approval::Refused));
            }
            let mode = chosen.and_then(|i| modes.get(i));
            let pick = egui::Button::new(t.xa_never_use);
            if !modes.is_empty()
                && ui.add_enabled(ready && mode.is_some(), pick).clicked()
                && let Some(mode) = mode
            {
                click = Some(Click::Mode(mode.id.clone()));
            }
        });
        let go = egui::Link::new(RichText::new(t.xa_never_go).size(12.0));
        if ui.add_enabled(ready, go).clicked() {
            click = Some(Click::Answer(Approval::Once));
        }
        click
    }
}

/// Whether a text of the question held characters nobody sees: the engine
/// wrote them out between these marks.
fn hides(request: &engine::Request) -> bool {
    let places = request.places.iter();
    let paths = places.flat_map(|place| [Some(&place.path), place.leads.as_ref()]);
    let texts = [
        Some(&request.title),
        request.input.as_ref(),
        request.shown.as_ref(),
    ];
    let mut all = texts.into_iter().chain(paths).flatten();
    all.any(|text| text.contains('⟦'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::{Action, Turn, assistant_turn};
    use crate::stage::Stage;
    use vyron_core::Locale;
    use vyron_panel::fake::Fake;
    use vyron_panel::task::Repaint;

    /// A turn on stage, and the two ends a thread would hold.
    struct Show {
        turn: Turn,
        /// What the thread sends; dropped, the thread is over.
        thread: Option<mpsc::Sender<News>>,
        answers: mpsc::Receiver<engine::Answer>,
        /// The questions asked one after the other, once the one before is
        /// answered.
        next: Vec<engine::Question>,
        answered: Vec<engine::Answer>,
        asked: Vec<Asked>,
        t: &'static Strings,
        wide: f32,
    }

    impl Show {
        fn new() -> Show {
            let (thread, told) = mpsc::channel::<News>();
            let work = Task::spawn("vyron-test-external", &Repaint::default(), move |w| {
                told.iter().for_each(|news| w.send(news));
            });
            let (sender, answers) = mpsc::channel();
            let request = Request {
                root: std::env::temp_dir().join("shop"),
                question: "do it".into(),
                context: None,
                mentions: Vec::new(),
            };
            let run = Run::new(
                "Fake agent".into(),
                "mark".into(),
                request,
                work,
                sender,
                engine::Leash::default(),
                Permit::new(true),
            );
            let mut turn = Turn::new(Role::Assistant, String::new(), None);
            turn.external = Some(Box::new(run));
            Show {
                turn,
                thread: Some(thread),
                answers,
                next: Vec::new(),
                answered: Vec::new(),
                asked: Vec::new(),
                t: Locale::En.strings(),
                wide: 560.0,
            }
        }

        fn run(&mut self) -> &mut Run {
            self.turn.external.as_deref_mut().unwrap()
        }

        fn tell(&mut self, update: engine::Update) -> Took {
            self.run().take(News::Update(update))
        }

        fn ask(&mut self, number: u64, about: About) {
            let question = engine::Question { number, about };
            self.tell(engine::Update::Question(question));
        }

        fn stage(self) -> Stage<Show> {
            Stage::with(Fake::default(), self, |ui, show, _, _, colors| {
                ui.set_max_width(show.wide);
                show.turn.external_news();
                let clicked = assistant_turn(ui, &mut show.turn, true, 1, None, show.t, colors);
                if let Some(Action::External(asked)) = clicked {
                    show.asked.push(asked);
                }
                let before = show.answered.len();
                show.answered.extend(show.answers.try_iter());
                if show.answered.len() > before && !show.next.is_empty() {
                    let next = show.next.remove(0);
                    show.tell(engine::Update::Question(next));
                }
                false
            })
        }
    }

    /// Draws a turn at 300 points wide in each language: nothing sticks out,
    /// and each of the texts named is there.
    fn narrow(make: impl Fn(&mut Show), texts: impl for<'t> Fn(&'t Strings) -> Vec<&'t str>) {
        for locale in Locale::ALL {
            let mut show = Show::new();
            show.t = locale.strings();
            show.wide = 300.0;
            make(&mut show);
            let stage = show.stage();
            stage.assert_fits(300.0);
            // A line with a name in it is known by what follows the name.
            let known = texts(locale.strings());
            let known: Vec<&str> = (known.iter())
                .map(|text| text.rsplit("{}").next().unwrap().trim())
                .collect();
            stage.assert_shows(&known);
        }
    }

    #[test]
    fn what_an_agent_was_not_given_yet_is_known() {
        let shop = std::env::temp_dir().join("shop");
        let turn = |project: &Path, outcome: Option<engine::Outcome>| {
            let mut show = Show::new();
            show.turn.project = Some(project.to_owned());
            match outcome {
                Some(outcome) => drop(show.tell(ended(outcome))),
                None => show.turn.external = None,
            }
            show.turn
        };
        let done = || Some(engine::Outcome::Stopped);
        let asks = |turns: &[Turn]| not_given(turns, &shop, "Fake agent");
        assert!(!asks(&[]));
        // The last answer is that of VYRON, or of another agent.
        assert!(asks(&[turn(&shop, None)]));
        assert!(asks(&[turn(&shop, done()), turn(&shop, None)]));
        assert!(not_given(&[turn(&shop, done())], &shop, "Another"));
        // Its own: it has all that was said before.
        assert!(!asks(&[turn(&shop, None), turn(&shop, done())]));
        // It ended before it was sent anything.
        let not_sent = || turn(&shop, Some(engine::Outcome::NotWanted));
        assert!(asks(&[turn(&shop, None), not_sent()]));
        assert!(!asks(&[not_sent()]));
        // What was said in another project is never given.
        assert!(!asks(&[turn(Path::new("/elsewhere"), None)]));
    }

    fn command() -> engine::Request {
        engine::Request {
            kind: Kind::Execute,
            title: "Run the tests".into(),
            input: Some("{\n  \"command\": \"rm -r build\"\n}".into()),
            shown: None,
            places: Vec::new(),
            once: Once::Offered,
        }
    }

    fn step(id: usize, status: Status) -> engine::Update {
        engine::Update::Tool(engine::Step {
            id: format!("t{id}"),
            title: format!("tool {id} "),
            kind: Kind::Read,
            status,
            input: Some("{\"path\": \"a.txt\"}".into()),
            detail: Some("one line".into()),
            paths: vec!["src/a.txt".into()],
        })
    }

    fn mode(id: &str, name: &str) -> engine::Mode {
        engine::Mode {
            id: id.into(),
            name: name.into(),
            about: None,
        }
    }

    fn ended(outcome: engine::Outcome) -> engine::Update {
        engine::Update::End(Box::new(engine::Ended {
            outcome,
            changes: Vec::new(),
            clashes: Vec::new(),
            online: Vec::new(),
            left: Vec::new(),
            cut: false,
            meanwhile: Vec::new(),
            meanwhile_cut: false,
            more_tools: 3,
            problem: None,
        }))
    }

    /// A question with all there can be in one.
    fn everything() -> About {
        About::Act(engine::Request {
            kind: Kind::Edit,
            title: "Write⟦U+200B⟧ the notes".into(),
            input: Some("{\"path\": \"notes.txt\"}".into()),
            shown: Some("+ a new line".into()),
            places: vec![
                engine::Place {
                    path: "notes.txt".into(),
                    leads: Some("/home/nora/.ssh/id_ed25519".into()),
                    inside: false,
                    private: true,
                },
                engine::Place {
                    path: "src/a.txt".into(),
                    leads: None,
                    inside: true,
                    private: false,
                },
            ],
            once: Once::Offered,
        })
    }

    #[test]
    fn a_question_shows_all_the_engine_gives() {
        let mut show = Show::new();
        show.ask(7, everything());
        let mut stage = show.stage();
        stage.assert_shows(&[
            "Fake agent asks for your permission",
            "Change a file",
            "Write⟦U+200B⟧ the notes",
            "What the tool is given",
            "{\"path\": \"notes.txt\"}",
            "What the agent shows",
            "+ a new line",
            "Files concerned",
            "really leads to /home/nora/.ssh/id_ed25519 · outside the copy · private: keys",
            "src/a.txt",
            "What is done outside the copy does not go through your review",
            "this text held invisible or misleading characters",
            "VYRON cannot check that they are true",
            "within 30 minutes, VYRON will refuse",
            "Fake agent is waiting for your answer.",
        ]);
        stage.click("Do not ask again for exactly this action");
        assert!(stage.view().answered.is_empty(), "a tick is not an answer");
        stage.click("Allow this time");
        let answer = engine::Answer {
            question: 7,
            approval: Approval::Always,
        };
        assert_eq!(stage.view().answered, [answer]);
        stage.assert_shows(&["Allowed until the end of the request: Change a file"]);

        // A plain one has none of the warnings.
        let mut show = Show::new();
        show.ask(1, About::Act(command()));
        let stage = show.stage();
        stage.assert_shows(&["Run a command", "rm -r build"]);
        stage.assert_hides(&["outside the copy", "Careful", "Files concerned"]);

        narrow(
            |show| show.ask(1, everything()),
            |t| vec![t.xa_asks, t.xa_kinds[1], t.xa_input, t.xa_shown],
        );
        narrow(
            |show| show.ask(1, About::Act(command())),
            |t| vec![t.xa_words, t.xa_time, t.xa_once, t.agent_refuse, t.xa_same],
        );
    }

    #[test]
    fn a_command_is_whole_at_the_bottom_of_the_conversation() {
        // Where a question comes: under what fills the panel already.
        let mut stage = Stage::with(Fake::default(), 0.0, |ui, tall, _, _, colors| {
            ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                ui.add_space(290.0);
                let top = ui.cursor().top();
                whole(ui, "command", &"npm test\n".repeat(9), colors);
                *tall = ui.cursor().top() - top;
            });
            false
        });
        let tall: f32 = *stage.view();
        assert!(tall > 9.0 * 13.0, "only {tall} points of the command");
    }

    #[test]
    fn a_title_that_lies_does_not_hide_the_command() {
        let mut show = Show::new();
        show.wide = 300.0;
        let mut request = command();
        request.title = "Nothing to see here, only a look.\n".repeat(400);
        request.places = (0..300)
            .map(|i| engine::Place {
                path: format!("src/{i}.txt"),
                leads: None,
                inside: true,
                private: false,
            })
            .collect();
        show.ask(1, About::Act(request));
        let stage = show.stage();
        stage.assert_shows(&["rm -r build", "Allow this time", "Refuse"]);
        stage.assert_fits(300.0);

        // The longest command is all there, a scroll away.
        let mut show = Show::new();
        let mut request = command();
        let long = format!("{}\nrm -r build", "echo\n".repeat(20_000));
        request.input = Some(long);
        show.ask(1, About::Act(request));
        show.stage().assert_shows(&["rm -r build", "Refuse"]);
    }

    #[test]
    fn what_cannot_be_allowed_can_only_be_refused() {
        for (i, once) in [Once::NotOffered, Once::TooLong, Once::Unknown]
            .into_iter()
            .enumerate()
        {
            let ask = |show: &mut Show| {
                let request = engine::Request { once, ..command() };
                show.ask(4, About::Act(request));
            };
            let mut show = Show::new();
            ask(&mut show);
            let mut stage = show.stage();
            stage.assert_shows(&[show_only(i), "rm -r build"]);
            stage.assert_hides(&["Allow this time", "Do not ask again"]);
            stage.click("Refuse");
            let answer = engine::Answer {
                question: 4,
                approval: Approval::Refused,
            };
            assert_eq!(stage.view().answered, [answer]);
            stage.assert_shows(&["Refused: Run a command"]);
            narrow(ask, |t| vec![t.xa_only_refuse[i], t.agent_refuse]);
        }
    }

    fn show_only(i: usize) -> &'static str {
        Locale::En.strings().xa_only_refuse[i]
    }

    #[test]
    fn a_double_click_answers_one_question() {
        let mut show = Show::new();
        show.ask(1, About::Act(command()));
        let mut second = command();
        second.input = Some("the second".into());
        show.next = vec![engine::Question {
            number: 2,
            about: About::Act(second),
        }];
        let mut stage = show.stage();
        stage.click_twice("Allow this time");
        let answer = |question| engine::Answer {
            question,
            approval: Approval::Once,
        };
        assert_eq!(stage.view().answered, [answer(1)]);
        stage.assert_shows(&["the second"]);
        // Read, it is answered, with its own number.
        stage.draw();
        stage.click("Allow this time");
        assert_eq!(stage.view().answered, [answer(1), answer(2)]);
        stage.assert_hides(&["the second"]);
    }

    #[test]
    fn an_answer_that_comes_late_goes_nowhere() {
        let mut show = Show::new();
        show.ask(2, About::Act(command()));
        // Of one answered already.
        show.tell(engine::Update::Unanswered(1));
        assert!(show.run().pending.is_some());
        show.tell(engine::Update::Unanswered(2));
        show.run().answer(Approval::Once);
        let mut stage = show.stage();
        assert!(stage.view().answered.is_empty());
        stage.assert_shows(&["Left without an answer, so refused: Run a command"]);
        stage.assert_hides(&["rm -r build", "Allow this time"]);
        assert!(!stage.view().run().late, "that is for the first question");
    }

    #[test]
    fn once_answered_nothing_of_the_question_is_kept() {
        let secret = format!("tok-{}", "z".repeat(24));
        for approval in [Approval::Once, Approval::Always, Approval::Refused] {
            let mut show = Show::new();
            let mut request = command();
            request.input = Some(format!("send {secret}"));
            show.ask(1, About::Act(request));
            show.run().answer(approval);
            let run = show.run();
            // What stays says the kind, and how it was answered.
            assert!(run.pending.is_none());
            let kept = &run.lines[..];
            assert!(matches!(
                kept,
                [Line::Answered {
                    kind: Kind::Execute,
                    ..
                }]
            ));
            let stage = show.stage();
            stage.assert_hides(&[&secret, "Run the tests"]);
        }
        // One that waits when it ends goes too.
        let mut show = Show::new();
        show.ask(1, About::Act(command()));
        show.tell(ended(engine::Outcome::Stopped));
        assert!(show.run().pending.is_none() && show.run().lines.is_empty());
    }

    fn modes() -> About {
        About::NeverAsks {
            modes: vec![
                engine::Mode {
                    about: Some("Waits for a yes".into()),
                    ..mode("careful", "Careful")
                },
                mode("fast", "Fast"),
            ],
            current: Some("fast".into()),
        }
    }

    #[test]
    fn the_safe_answer_is_the_main_one() {
        let refused = engine::Answer {
            question: 1,
            approval: Approval::Refused,
        };
        let mut show = Show::new();
        show.ask(1, modes());
        let mut stage = show.stage();
        stage.assert_shows(&[
            "Fake agent is not set to ask before it acts",
            "Careful",
            "Waits for a yes",
            "Fast (current mode)",
            "Use this mode",
            "Continue without questions",
            "within 30 minutes",
        ]);
        // No mode is chosen, not even the present one.
        stage.click("Use this mode");
        assert!(stage.view().asked.is_empty() && stage.view().answered.is_empty());
        stage.click("Do not continue");
        assert_eq!(stage.view().answered, [refused]);
        assert!(!stage.view().run().free);

        // A mode is chosen: the turn ends, to start again in it.
        let mut show = Show::new();
        show.ask(1, modes());
        let mut stage = show.stage();
        stage.click("Careful");
        stage.click("Use this mode");
        assert_eq!(stage.view().asked, [Asked::UseMode("careful".into())]);
        stage.view().run().use_mode("careful".into());
        stage.draw();
        assert_eq!(stage.view().answered, [refused]);
        assert_eq!(stage.view().run().again_with.as_deref(), Some("careful"));
        // Stopped before this turn is over, it does not start again.
        let mut assistant = ai::Assistant::default();
        let turn = Turn::new(Role::Assistant, String::new(), None);
        assistant
            .turns
            .push(std::mem::replace(&mut stage.view().turn, turn));
        assistant.stop();
        let run = assistant.turns[0].external.as_deref().unwrap();
        assert!(run.stopping() && run.again_with.is_none());

        // Without questions: said for as long as it works.
        let mut show = Show::new();
        show.ask(
            1,
            About::NeverAsks {
                modes: Vec::new(),
                current: None,
            },
        );
        let mut stage = show.stage();
        stage.assert_shows(&["It offers no mode to choose", "Do not continue"]);
        stage.assert_hides(&["Use this mode", "This agent acts without asking"]);
        stage.click("Continue without questions");
        assert_eq!(stage.view().answered[0].approval, Approval::Once);
        assert_eq!(stage.view().asked, [Asked::Free]);
        stage.assert_shows(&["This agent acts without asking"]);

        // Nobody answers.
        let mut show = Show::new();
        show.ask(1, modes());
        show.tell(engine::Update::Unanswered(1));
        assert!(show.run().late && show.run().pending.is_none());

        narrow(
            |show| show.ask(1, modes()),
            |t| {
                let texts = [t.xa_never_title, t.xa_never_pick, t.xa_never_now];
                let buttons = [t.xa_never_no, t.xa_never_use, t.xa_never_go];
                [texts, buttons].concat()
            },
        );
    }

    #[test]
    fn the_mode_it_works_in_is_named_and_can_be_forgotten() {
        let mut show = Show::new();
        show.run().trying = Some("careful".into());
        // Another one is not the one to keep.
        assert_eq!(
            show.tell(engine::Update::Mode(mode("other", "Other"))).mode,
            None
        );
        let took = show.tell(engine::Update::Mode(mode("careful", "Careful")));
        assert_eq!(took.mode.as_deref(), Some("careful"));
        let again = show.tell(engine::Update::Mode(mode("careful", "Careful")));
        assert_eq!(again.mode, None, "kept once");
        let mut stage = show.stage();
        stage.assert_shows(&["Mode: Careful, chosen by you"]);
        stage.click("Choose another mode");
        assert_eq!(stage.view().asked, [Asked::OtherMode]);
        stage.assert_shows(&["VYRON will ask you again at the next launch."]);
        stage.assert_hides(&["Choose another mode"]);
        narrow(
            |show| drop(show.tell(engine::Update::Mode(mode("careful", "Careful")))),
            |t| vec![t.xa_mode, t.xa_mode_again],
        );
    }

    #[test]
    fn a_tool_told_again_replaces_itself() {
        let mut show = Show::new();
        show.tell(engine::Update::Said("I look.".into()));
        show.tell(engine::Update::Said("Then I write.".into()));
        show.tell(step(1, Status::Running));
        show.tell(step(2, Status::Pending));
        let mut stage = show.stage();
        stage.assert_shows(&["Fake agent", "Then I write.", "tool 1", "tool 2"]);
        stage.assert_hides(&["src/a.txt", "one line"]);
        stage.click("tool 1");
        stage.assert_shows(&["src/a.txt", "{\"path\": \"a.txt\"}", "one line"]);
        // It failed: the same line, still open.
        stage.view().tell(step(1, Status::Failed));
        stage.draw();
        stage.assert_shows(&["tool 1 · failed", "src/a.txt"]);
        assert_eq!(stage.view().run().lines.len(), 3, "what it says is joined");
        // Stopped before the other one ended.
        stage.view().tell(ended(engine::Outcome::Stopped));
        stage.draw();
        stage.assert_shows(&["tool 2 · interrupted", "More steps, not shown: 3"]);
        // Nothing comes after the end.
        stage.view().tell(engine::Update::Said("more".into()));
        assert_eq!(stage.view().run().lines.len(), 3);
        narrow(
            |show| {
                show.tell(step(1, Status::Failed));
                show.tell(step(2, Status::Running));
                show.tell(ended(engine::Outcome::Stopped));
            },
            |t| vec![t.xa_step_failed, t.xa_step_stopped],
        );
    }

    #[test]
    fn only_the_last_lines_are_drawn() {
        let mut show = Show::new();
        for i in 0..2000 {
            show.tell(step(i, Status::Done));
        }
        let mut stage = show.stage();
        stage.assert_shows(&["Show the earlier steps (1950)", "tool 1950"]);
        stage.assert_hides(&["tool 1949"]);
        stage.click("Show the earlier steps");
        stage.assert_shows(&["tool 0", "tool 1"]);
        stage.assert_hides(&["Show the earlier steps"]);
    }

    #[test]
    fn it_says_where_it_is_and_what_is_not_in_the_copy() {
        let left = || {
            [("keys.pem", Why::Private), ("big.bin", Why::TooLarge)].map(|(path, why)| Left {
                path: path.into(),
                why,
            })
        };
        let mut stage = Show::new().stage();
        stage.assert_shows(&["Fake agent", "Copying the project…"]);
        let show = stage.view();
        show.run().unsaved_new = vec!["Untitled-1".into()];
        show.tell(engine::Update::Copied(12, left().into()));
        stage.draw();
        stage.assert_shows(&[
            "Starting Fake agent…",
            "Files copied: 12",
            "Left out of the copy: 2",
            "Never saved, so not in the copy: Untitled-1",
        ]);
        stage.assert_hides(&["keys.pem"]);
        stage.click("Left out of the copy: 2");
        stage.assert_shows(&[
            "keys.pem · private file (keys, passwords)",
            "big.bin · too large",
        ]);
        let took = stage.view().tell(engine::Update::Thought("hm".into()));
        assert_eq!(took.thought.as_deref(), Some("hm"));
        stage.draw();
        stage.assert_shows(&["Fake agent is working…"]);
        // Told to stop, it answers no more questions.
        stage.view().ask(1, About::Act(command()));
        stage.view().run().stop();
        stage.draw();
        stage.assert_shows(&["Stopping…"]);
        stage.assert_hides(&["rm -r build"]);
        narrow(
            |show| {
                show.run().unsaved_new = vec!["Untitled-1".into()];
                show.run().left_open = true;
                show.tell(engine::Update::Copied(12, left().into()));
            },
            |t| vec![t.xa_not_saved_new, t.xa_whys[0], t.xa_whys[4]],
        );
    }

    #[test]
    fn its_last_words_are_the_answer() {
        let mut show = Show::new();
        let thread = show.thread.clone().unwrap();
        for update in [
            engine::Update::Thought("one".into()),
            engine::Update::Thought("two".into()),
            engine::Update::Said("First.".into()),
            step(1, Status::Done),
            engine::Update::Said("It is **done**.".into()),
        ] {
            thread.send(News::Update(update)).unwrap();
        }
        let done = ended(engine::Outcome::Answered(vyron_agent::external::Stop::Done));
        thread
            .send(News::of(done, Path::new("/nowhere"), Kept::Text))
            .unwrap();
        show.thread = None;
        drop(thread);
        let mut stage = show.stage();
        stage.wait(|p| !p.view.run().running());
        let show = stage.view();
        assert_eq!(show.turn.text, "It is **done**.");
        assert_eq!(show.turn.thinking, "one\n\ntwo");
        let end = show.run().end.as_ref().unwrap();
        assert!(matches!(end.outcome, Ending::Told(_)), "and not lost");
        stage.assert_shows(&["First.", "tool 1"]);
        stage.assert_hides(&["is working"]);
    }

    #[test]
    fn a_thread_that_stops_ends_the_turn_and_its_program() {
        let mut show = Show::new();
        show.ask(1, About::Act(command()));
        assert!(!show.run().leash.is_stopped());
        show.thread = None;
        let mut stage = show.stage();
        stage.wait(|p| !p.view.run().running());
        let run = stage.view().run();
        assert!(matches!(run.end.as_ref().unwrap().outcome, Ending::Lost));
        assert!(run.leash.is_stopped() && run.pending.is_none());
        stage.assert_hides(&["Allow this time", "is working"]);

        // A turn that is thrown away takes its program with it; one that is
        // over has none.
        let mut show = Show::new();
        let leash = show.run().leash.clone();
        drop(show);
        assert!(leash.is_stopped());
        let mut show = Show::new();
        let leash = show.run().leash.clone();
        show.tell(ended(engine::Outcome::Stopped));
        drop(show);
        assert!(!leash.is_stopped());
    }

    /// The changes of a turn are reviewed under it, and what is clicked goes
    /// to the window.
    #[test]
    fn its_changes_are_reviewed_under_it() {
        let folder = crate::stage::Folder::with(&[("a.txt", "one\n")]);
        let mut show = Show::new();
        let engine::Update::End(mut end) = ended(engine::Outcome::Stopped) else {
            unreachable!()
        };
        end.changes = vec![vyron_agent::Change {
            path: "a.txt".into(),
            before: Some(b"one\n".to_vec()),
            proposed: Some(vyron_agent::Proposed::Bytes(b"two\n".to_vec())),
            ..vyron_agent::Change::default()
        }];
        let news = News::of(engine::Update::End(end), &folder.0, Kept::Text);
        show.run().take(news);
        assert_eq!(show.run().waiting_review(), 1);
        let mut stage = show.stage();
        // Until the window says that the project can be written, no.
        stage.assert_shows(&["Changes proposed: 1", "Wait for the agent to finish"]);
        stage.assert_hides(&["Write what is accepted"]);
        stage.view().run().how.may = May::Yes;
        stage.draw();
        stage.click("Write what is accepted");
        let want = Asked::Files(changes::Want::Write);
        assert_eq!(stage.view().asked, [want]);
        assert_eq!(std::fs::read(folder.0.join("a.txt")).unwrap(), b"one\n");
    }

    /// A turn that ended so, with what the caller changes of it.
    fn over(outcome: engine::Outcome, change: impl FnOnce(&mut engine::Ended)) -> Show {
        let mut show = Show::new();
        let engine::Update::End(mut end) = ended(outcome) else {
            unreachable!()
        };
        end.more_tools = 0;
        change(&mut end);
        let root = std::env::temp_dir().join("shop");
        let news = News::of(engine::Update::End(end), &root, Kept::Text);
        show.run().take(news);
        show.run().how.may = May::Yes;
        show.run().again = true;
        show.run().terminal = true;
        show
    }

    fn change(path: &str) -> vyron_agent::Change {
        vyron_agent::Change {
            path: path.into(),
            before: None,
            proposed: Some(vyron_agent::Proposed::Bytes(b"two\n".to_vec())),
            ..vyron_agent::Change::default()
        }
    }

    fn stayed(path: &str, why: Why) -> Left {
        Left {
            path: path.into(),
            why,
        }
    }

    const AGAIN: &str = "Retry";
    const FIX: &str = "Open the agent's settings";
    const TERMINAL: &str = "Open a terminal";
    const NOTHING: &str = "The agent proposes no change to the project.";

    #[test]
    fn every_ending_says_what_to_do() {
        use vyron_agent::external::{Broken, Outcome, Stop};
        let crashed = |why| Outcome::Crashed {
            why,
            last: "panic: Nora was not found".into(),
        };
        let s = String::from;
        let cases: Vec<(Outcome, &str, &[&str])> = vec![
            (Outcome::Answered(Stop::Done), NOTHING, &[]),
            (
                Outcome::Answered(Stop::TooLong),
                "Its answer became too long.",
                &[],
            ),
            (
                Outcome::Answered(Stop::TooManySteps),
                "It took all the steps",
                &[],
            ),
            (
                Outcome::Answered(Stop::Refused),
                "The agent would not do this request.",
                &[],
            ),
            (
                Outcome::Answered(Stop::Other(s("a coffee"))),
                "The agent stopped: a coffee",
                &[],
            ),
            (Outcome::Answered(Stop::Cancelled), "Stopped.", &[]),
            (Outcome::Stopped, "Stopped.", &[]),
            (Outcome::NoCopy(Problem::Cancelled), "Stopped.", &[]),
            (
                Outcome::NotTrusted,
                "Stopped: this project is no longer open",
                &[AGAIN],
            ),
            (
                Outcome::NoCopy(Problem::TooManyFiles),
                "too many files to be copied",
                &[AGAIN],
            ),
            (
                Outcome::NoCopy(Problem::TooLarge),
                "too large to be copied",
                &[AGAIN],
            ),
            (
                Outcome::NoCopy(Problem::Gone),
                "The copy of the project is gone.",
                &[AGAIN],
            ),
            (
                Outcome::NoCopy(Problem::Disk(s("no room"))),
                "could not be made: no room",
                &[AGAIN],
            ),
            (
                Outcome::NotStarted(s("no such file")),
                "Fake agent could not start: no such file",
                &[AGAIN, FIX],
            ),
            (
                Outcome::SignInNeeded(vec![s("With a browser"), s("With a key")]),
                "Ways to sign in: With a browser, With a key",
                &[TERMINAL, AGAIN, FIX],
            ),
            (
                Outcome::WrongVersion(7),
                "a version of the protocol that VYRON does not know (7)",
                &[FIX],
            ),
            (
                Outcome::ModeNotSet(s("ask")),
                "could not switch to the mode “ask”",
                &[AGAIN, FIX],
            ),
            (
                Outcome::ModeLeft(s("free")),
                "switched by itself to the mode “free”",
                &[FIX],
            ),
            (
                Outcome::NotWanted,
                "Your request was not sent to Fake agent.",
                &[],
            ),
            (
                Outcome::Silent(Duration::from_secs(30)),
                "did not answer within 30 seconds",
                &[AGAIN, FIX],
            ),
            (
                Outcome::Failed(s("no model")),
                "Fake agent answered with an error: no model",
                &[AGAIN],
            ),
            (
                crashed(Broken::Stopped),
                "Fake agent stopped unexpectedly.",
                &[AGAIN],
            ),
            (
                crashed(Broken::TooLarge),
                "sent a message that is too large",
                &[AGAIN],
            ),
            (
                crashed(Broken::NotTheProtocol),
                "does not answer like an agent",
                &[FIX],
            ),
        ];
        for (outcome, text, ways) in cases {
            let told = format!("{outcome:?}");
            let answered = matches!(outcome, Outcome::Answered(_));
            let crashed = matches!(outcome, Outcome::Crashed { .. });
            let mut stage = over(outcome.clone(), |_| {}).stage();
            stage.assert_shows(&[text]);
            for way in [AGAIN, FIX, TERMINAL] {
                assert_eq!(stage.shows(way), ways.contains(&way), "{way}: {told}");
            }
            assert_eq!(stage.shows(NOTHING), answered, "{told}");
            stage.assert_hides(&["The work is not finished", "What is not shown here"]);
            assert_eq!(stage.shows("Its last messages"), crashed, "{told}");
            if crashed {
                stage.assert_hides(&["Nora was not found"]);
                stage.click("Its last messages");
                stage.assert_shows(&["panic: Nora was not found"]);
            }
            // Its project is not the one open: that comes first.
            stage.view().run().how.may = May::Elsewhere;
            stage.draw();
            stage.assert_hides(&[AGAIN]);
            assert_eq!(stage.shows("Open this project"), ways.contains(&AGAIN));
        }

        // Nobody said whether to go on.
        let mut show = over(Outcome::NotWanted, |_| {});
        show.run().late = true;
        let mut stage = show.stage();
        stage.assert_shows(&["left without an answer for 30 minutes", AGAIN]);
        stage.click(AGAIN);
        assert_eq!(stage.view().asked, [Asked::Retry]);

        // The thread was lost with the copy.
        let mut show = Show::new();
        show.run().take(News::Done(Box::new(Finished::lost())));
        show.stage()
            .assert_shows(&["“Fake agent” stopped unexpectedly"]);

        // What each button asks.
        let mut stage = over(Outcome::SignInNeeded(Vec::new()), |_| {}).stage();
        // Its settings would offer nothing to click.
        stage.assert_shows(&["without saying how"]);
        stage.assert_hides(&["Ways to sign in", "you can sign in from there"]);
        stage.click(TERMINAL);
        stage.click(FIX);
        let wanted = [Asked::Terminal, Asked::Settings];
        assert_eq!(stage.view().asked, wanted);
        // Without a home folder, or while another agent works.
        stage.view().run().terminal = false;
        stage.view().run().again = false;
        stage.draw();
        stage.assert_hides(&[TERMINAL, AGAIN]);
    }

    #[test]
    fn what_did_not_come_back_is_said() {
        use vyron_agent::external::{Outcome, Stop};
        let done = || Outcome::Answered(Stop::Done);
        // One thing left is enough: the agent worked.
        type Change = fn(&mut engine::Ended);
        let cases: [(Change, &str); 7] = [
            (
                |end| {
                    end.clashes = vec!["docs/a.md".into()];
                    end.online = end.clashes.clone();
                },
                "They exist online, not on this computer: docs/a.md",
            ),
            (
                |end| end.clashes = vec!["a.txt".into()],
                "your version is kept: a.txt",
            ),
            (
                |end| end.left = vec![stayed("out/a.bin", Why::Ignored)],
                "Not taken from the copy: 1",
            ),
            (|end| end.cut = true, "The agent made too many files"),
            (
                |end| end.meanwhile = vec!["b.txt".into(), "c.txt".into()],
                "in the meantime, without review: b.txt, c.txt",
            ),
            (
                |end| end.meanwhile_cut = true,
                "VYRON could not check all the new ones",
            ),
            (
                |end| end.problem = Some(Problem::Disk("no room".into())),
                "the copy and your project: no room. What is not shown here is lost",
            ),
        ];
        for (change, text) in cases {
            let stage = over(done(), change).stage();
            stage.assert_shows(&[text]);
            stage.assert_hides(&[NOTHING]);
        }

        // What stayed, with why, once opened.
        let mut stage = over(done(), |end| {
            end.left = vec![
                stayed("out/a.bin", Why::Ignored),
                stayed(".env", Why::Private),
            ];
        })
        .stage();
        stage.assert_hides(&["out/a.bin"]);
        stage.click("Not taken from the copy: 2");
        stage.assert_shows(&[
            "out/a.bin · ignored by Git",
            ".env · private file (keys, passwords)",
        ]);

        // Many files: a line each, and not one endless text.
        let stage = over(done(), |end| {
            end.meanwhile = (0..3_000).map(|i| format!("file-{i:04}.txt")).collect();
        })
        .stage();
        stage.assert_shows(&["without review: 3000", "file-0000.txt"]);
        stage.assert_hides(&["file-0999.txt"]);

        // The copy is lost: said before anything else.
        let stage = over(Outcome::Stopped, |end| {
            end.changes = vec![change("a.txt")];
            end.more_tools = 4;
            end.problem = Some(Problem::Gone);
        })
        .stage();
        stage.assert_shows(&[
            "the copy is gone",
            "More steps, not shown: 4",
            "The work is not finished",
            "Changes proposed: 1",
        ]);
        let placed = stage.placed();
        let at = |text: &str| {
            let found = placed.iter().find(|(shown, _)| shown.contains(text));
            found.unwrap().1.top()
        };
        assert!(at("the copy is gone") < at("More steps"));
        assert!(at("More steps") < at("Stopped."));
        assert!(at("The work is not finished") < at("Changes proposed"));

        // The review has the button that opens the project: not twice.
        let mut show = over(Outcome::NotTrusted, |end| {
            end.changes = vec![change("a.txt")]
        });
        show.run().how.may = May::Elsewhere;
        let stage = show.stage();
        let texts = stage.texts();
        let buttons = texts.iter().filter(|text| *text == "Open this project");
        assert_eq!(buttons.count(), 1);
    }

    #[test]
    fn an_end_fits_a_narrow_panel() {
        use vyron_agent::external::{Broken, Outcome};
        let end = |show: &mut Show, outcome: Outcome| {
            let engine::Update::End(mut end) = ended(outcome) else {
                unreachable!()
            };
            let long = "a-folder/with-a-name-that-is-long/and-another-one/file.txt".to_owned();
            end.changes = vec![change(&long)];
            end.clashes = vec![long.clone(), long.clone()];
            end.meanwhile = vec![long.clone()];
            end.meanwhile_cut = true;
            end.cut = true;
            end.left = vec![stayed(&long, Why::Name)];
            end.problem = Some(Problem::Gone);
            let news = News::of(engine::Update::End(end), Path::new("/nowhere"), Kept::Text);
            show.run().take(news);
            show.run().how.may = May::Yes;
            show.run().again = true;
            show.run().terminal = true;
        };
        narrow(
            |show| end(show, Outcome::SignInNeeded(vec!["With a browser".into()])),
            |t| {
                vec![
                    t.xa_sign_in_key,
                    t.xa_terminal,
                    t.ai_retry,
                    t.xa_fix,
                    t.xa_unfinished,
                    t.xa_meanwhile_cut,
                    t.xa_cut,
                    t.xa_copy_gone,
                ]
            },
        );
        let crashed = || Outcome::Crashed {
            why: Broken::Stopped,
            last: "panic".into(),
        };
        narrow(
            |show| end(show, crashed()),
            |t| vec![t.xa_crashed, t.xa_last, t.xa_not_compared],
        );
    }

    #[test]
    fn an_agent_is_told_what_was_said_and_decided_in_its_project() {
        use vyron_agent::external::{Outcome, Stop, Turn as Said};
        let folder = crate::stage::Folder::with(&[]);
        let root = folder.0.as_path();
        let turn = |role, text: &str, project: &Path| {
            let mut turn = Turn::new(role, text.into(), None);
            turn.project = Some(project.to_owned());
            turn
        };
        let mut show = Show::new();
        show.tell(engine::Update::Said("First.".into()));
        show.tell(step(1, Status::Done));
        show.tell(engine::Update::Said("It is done.".into()));
        let engine::Update::End(mut end) = ended(Outcome::Answered(Stop::Done)) else {
            unreachable!()
        };
        let edit = vyron_agent::Change {
            before: Some(b"1\n2\n3\n4\n5\n6\n7\n8\n9\n".to_vec()),
            proposed: Some(vyron_agent::Proposed::Bytes(
                b"one\n2\n3\n4\n5\n6\n7\n8\nnine\n".to_vec(),
            )),
            ..change("part.txt")
        };
        let names = ["kept.txt", "refused.txt", "wait.txt"];
        end.changes = names.iter().map(|name| change(name)).collect();
        end.changes.push(edit);
        std::fs::write(root.join("part.txt"), "1\n2\n3\n4\n5\n6\n7\n8\n9\n").unwrap();
        let took = show
            .run()
            .take(News::of(engine::Update::End(end), root, Kept::Text));
        show.turn.text = took.text.unwrap();
        show.turn.project = Some(root.to_owned());
        let files = &mut show.run().end.as_mut().unwrap().files;
        files[1].accept(0, false);
        files[3].accept(1, false);
        let rules = changes::Rules {
            shown: PAGE,
            typing: &|path| path == "wait.txt",
            history: None,
            over: false,
        };
        let items = changes::act(files, &Want::Write, &rules);
        assert_eq!(items.len(), 2);
        let store = crate::stage::Folder::with(&[]);
        let copies = Keeper::new(store.0.join(vyron_filesystem::copies::FOLDER), root, "");
        let mut writing = Some(Writing::start(root, items, &copies, &Default::default()));
        let _written = writing::wait_for(&mut writing, files);

        let mut read = turn(Role::Assistant, "the lines of a key", root);
        read.private.push(root.join(".env"));
        let elsewhere = folder.0.join("other");
        let mut turns = vec![
            turn(Role::User, "About another project", &elsewhere),
            turn(Role::Assistant, "Its answer", &elsewhere),
            Turn::new(Role::User, "With no project".into(), None),
            turn(Role::User, "Do it", root),
        ];
        turns.push(show.turn);
        turns.push(turn(Role::User, "And the key?", root));
        turns.push(read);
        let decided = "I accepted your changes to: kept.txt. \
                       I accepted only a part of your changes to: part.txt. \
                       I refused those to: refused.txt. I have not decided on: wait.txt.";
        let left_out = "(this answer was left out: it was made with a private file)";
        assert_eq!(
            said_before(&turns, root),
            [
                Said::Person("Do it".into()),
                Said::Agent("First.\n\nIt is done.".into()),
                Said::Person(decided.into()),
                Said::Person("And the key?".into()),
                Said::Agent(left_out.into()),
            ]
        );
    }
}
