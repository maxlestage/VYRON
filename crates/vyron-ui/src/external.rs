//! An agent that is a program of its own, chosen in the settings: when it may
//! start, what it is given, and what the person decides of its changes. What
//! it says and proposes is drawn by [`vyron_panels::external`].
//!
//! Nothing here is written to the log but that an agent started or ended:
//! what it says, asks or was asked may hold what is private.

mod agents;

use crate::agent::{private, same_file};
use crate::ai::{Context, Turn};
use crate::ai_journal;
use crate::workbench::{Confirm, Leaving, RightView, Workbench};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use vyron_agent::aside::Store;
use vyron_agent::context::Sent;
use vyron_agent::external::{self as engine, About, ExternalTask, Leash, Outcome, TrustedFolder};
use vyron_agent::lend::{self, Lending};
use vyron_agent::{Approval, Permit};
use vyron_ai::Role;
use vyron_core::CommandId;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_filesystem::copies::Keeper;
use vyron_filesystem::{DocumentId, Stamp};
use vyron_journal::Who;
use vyron_panel::task::Task;
use vyron_panels::changes::{self, Kept, May, PAGE, Rules, Want};
pub use vyron_panels::external::*;
use vyron_panels::noted;
use vyron_settings::{Agreed, ExternalAgent};

/// How long the open files have to be saved.
const SAVED_WITHIN: Duration = Duration::from_secs(20);
/// How long Neovim has to say which of its files are not saved.
const NEOVIM_ANSWERS: Duration = Duration::from_secs(5);
/// What an external agent is told of a private file, instead of its text.
pub(crate) const PRIVATE: &str =
    "It is a private file: it is not in your copy, do not look for it.";

/// How long the files being written have to be, when the person leaves,
/// before they are asked.
const WRITTEN_WITHIN: Duration = Duration::from_secs(10);

/// The work of external agents that quitting, or another conversation, would
/// lose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Loss {
    /// How long the conversation is: one that went on has something else.
    turns: usize,
    /// One is at work.
    running: bool,
    /// How many files of theirs wait for the person, or to be written.
    waiting: usize,
    /// How many files, of any agent, were not written or put back as the
    /// person asked just before leaving.
    missed: usize,
}

/// The person asked to leave while files were being written for an agent, or
/// put back: what came of them is known first. Kept until they answer, or
/// until nothing is lost.
#[derive(Debug)]
pub(crate) struct Leave {
    leaving: Leaving,
    /// They are asked then, at the latest.
    until: Instant,
    /// How long the conversation was.
    turns: usize,
    /// The turns whose files were being written.
    places: Vec<usize>,
}

/// Why nothing starts for the project of a request.
enum Refused {
    /// Another project is open, or none.
    Elsewhere,
    /// It is not trusted.
    Untrusted,
}

/// Why a request does not start: another project is open, which the status
/// bar says, or what a card tells.
enum Held {
    Elsewhere,
    Because(Blocked),
}

/// The agent chosen, its program found: what the person agrees to.
struct Ready {
    from: ExternalAgent,
    agent: engine::External,
    servers: Vec<vyron_settings::ToolServer>,
    mark: String,
}

/// The file of `root` this one is, by its path in it; a file that is not
/// there yet counts by its folder.
fn path_in(path: &Path, root: &Path) -> Option<PathBuf> {
    if let Ok(inside) = path.strip_prefix(root) {
        return Some(inside.to_owned());
    }
    let real = path.canonicalize().ok().or_else(|| {
        let folder = path.parent()?.canonicalize().ok()?;
        Some(folder.join(path.file_name()?))
    })?;
    real.strip_prefix(root).ok().map(Path::to_owned)
}

/// What the agent is told a text is: its file by its path in the project,
/// where the copy has it too, and never by where it is on this computer.
fn told(c: &Context, root: &Path) -> String {
    let Some(file) = &c.file else {
        return c.label.clone();
    };
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let path = match path_in(file, root) {
        Some(inside) => inside.to_string_lossy().replace('\\', "/"),
        None => name.clone().into_owned(),
    };
    // The active file, or lines of it, is called by its name alone.
    if c.label.starts_with('@') || !c.label.contains(&*name) {
        path
    } else {
        c.label.replacen(&*name, &path, 1)
    }
}

/// The home folder of the person.
fn home() -> Option<PathBuf> {
    directories::UserDirs::new().map(|u| u.home_dir().to_path_buf())
}

impl Workbench {
    /// The folder of the project open.
    pub(crate) fn open_root(&self) -> Option<PathBuf> {
        let tree = self.explorer.tree.as_ref()?;
        Some(tree.root().to_path_buf())
    }

    /// The external agent of the panel, if one is chosen.
    pub(crate) fn external_chosen(&self) -> Option<&ExternalAgent> {
        self.config.settings.ai.external_agent()
    }

    /// The project of a request, if it is still the one open and trusted,
    /// with the leave the agent works with, taken back once it is not. The
    /// only way to an agent: neither can be forgotten.
    fn still_here(&self, root: &Path) -> Result<(TrustedFolder, Permit), Refused> {
        if self.open_root().as_deref() != Some(root) {
            return Err(Refused::Elsewhere);
        }
        let held = self.is_held(root);
        let permit = Permit::new(!held);
        match TrustedFolder::new(root.to_owned(), permit.clone()) {
            Ok(folder) => Ok((folder, permit)),
            Err(_) => Err(Refused::Untrusted),
        }
    }

    /// The copies of the agents that did not end well, of a VYRON stopped
    /// short, are removed.
    pub(crate) fn external_sweep(&mut self) {
        let Some(place) = self.paths.as_ref().map(|p| p.agent_copies.clone()) else {
            return;
        };
        let sweep = move |_: &_| vyron_agent::aside::sweep(&place);
        let work = Task::spawn("vyron-external-sweep", &self.repaint, sweep);
        self.ai.sweeping = Some(work);
    }

    /// What keeps the files that accepted changes replace.
    pub(crate) fn keeps_what_is_replaced(&self, copies: &Keeper) -> Kept {
        match self.history_place() {
            _ if copies.has_place() => Kept::Copied,
            Some(_) => Kept::Text,
            None => Kept::Nothing,
        }
    }

    /// Where the folders the agents work in go.
    pub(crate) fn agent_copies(&self) -> Store {
        Store {
            folder: match &self.paths {
                Some(paths) => paths.agent_copies.clone(),
                // Not the name of the store of what the agents touched.
                None => std::env::temp_dir().join("vyron-agent-work"),
            },
            away: self.away().cloned(),
        }
    }

    // ── Before it starts ────────────────────────────────────────────────

    /// Why none starts in a folder that is not trusted, or cannot be.
    fn external_untrusted(&self) -> Blocked {
        match self.ssh_runs_nothing() {
            Some(why) => Blocked::Online(why),
            None => Blocked::Untrusted {
                online: self.is_online(),
            },
        }
    }

    /// The agent of this name, if it may start for the project at `root`.
    fn external_ready(&self, name: &str, root: &Path) -> Result<Ready, Held> {
        match self.still_here(root) {
            Ok(_) => {}
            Err(Refused::Elsewhere) => return Err(Held::Elsewhere),
            Err(Refused::Untrusted) => {
                let why = self.external_untrusted();
                return Err(Held::Because(why));
            }
        }
        if let Some(why) = self.online_keeps_agents() {
            return Err(Held::Because(Blocked::Online(why)));
        }
        let agents = &self.config.settings.ai.external;
        let Some(from) = agents.iter().find(|agent| agent.name == name).cloned() else {
            // Taken away since, or renamed.
            return Err(Held::Because(Blocked::Removed(name.to_owned())));
        };
        let program = Some(from.program.trim()).filter(|p| !p.is_empty());
        let Some(program) = program.and_then(vyron_core::process::which) else {
            return Err(Held::Because(Blocked::Gone(from.name)));
        };
        let servers = self.config.settings.ai.given_servers();
        let mark = from.mark(&program, &servers);
        let agent = engine::External {
            name: from.name.clone(),
            program,
            args: from.args.clone(),
            keep: from.keep.clone(),
            asks: from.asks.clone(),
        };
        if let Some(file) = engine::from_project(&agent, root) {
            return Err(Held::Because(Blocked::Inside(from.name, file)));
        }
        Ok(Ready {
            from,
            agent,
            servers,
            mark,
        })
    }

    /// Nothing starts: the request is back in the field, and the person is
    /// told why.
    fn external_held(&mut self, question: String, why: Held) {
        self.ai.assistant.launch = None;
        self.ai.assistant.to_end = true;
        self.ai.assistant.give_back(question);
        match why {
            Held::Because(why) => self.ai.assistant.blocked = Some(why),
            Held::Elsewhere => {
                let t = self.strings();
                self.say(Level::Warn, t.xa_left_before.to_owned());
            }
        }
    }

    /// Asks the external agent of this name. `root` is the project open when
    /// the person sent it.
    pub(crate) fn external_ask(
        &mut self,
        name: &str,
        root: Option<PathBuf>,
        question: String,
        mut context: Option<Context>,
        mut mentions: Vec<Context>,
    ) {
        // A private file is not in the copy, and its text goes nowhere.
        for c in context.iter_mut().chain(&mut mentions) {
            if !crate::rule::may_give(private(c)) {
                PRIVATE.clone_into(&mut c.text);
                c.caret = None;
            }
        }
        let Some(root) = root else {
            self.external_held(question, Held::Because(Blocked::NoFolder));
            return;
        };
        let request = Request {
            root,
            question,
            context,
            mentions,
        };
        self.external_begin(name, request, None, None);
    }

    /// A request on its way: to the card that asks for a yes, or to the
    /// files to save. `name` is the agent it is for, `trying` the mode the
    /// person just chose for it, and `replaces` the turn it takes the place
    /// of.
    fn external_begin(
        &mut self,
        name: &str,
        request: Request,
        trying: Option<String>,
        replaces: Option<usize>,
    ) {
        let t = self.strings();
        let assistant = &mut self.ai.assistant;
        assistant.blocked = None;
        assistant.error = None;
        if assistant.missions().any(|run| run.running()) {
            // They would write under the copy it starts from.
            assistant.to_end = true;
            assistant.give_back(request.question);
            assistant.error = Some(t.team_external.to_owned());
            return;
        }
        let ready = match self.external_ready(name, &request.root) {
            Ok(ready) => ready,
            Err(why) => {
                self.external_held(request.question, why);
                return;
            }
        };
        // Without questions was for another agent, or for what it was.
        let free = &mut self.ai.assistant.free;
        free.take_if(|(root, mark)| *root != request.root || *mark != ready.mark);
        let stage = match self.state.agreed(&ready.from.name, &ready.mark) {
            Agreed::Yes => saving(),
            agreed => Stage::Agree {
                more: false,
                changed: agreed == Agreed::Changed,
            },
        };
        self.ai.assistant.launch = Some(Launch {
            request,
            from: ready.from,
            agent: ready.agent,
            servers: ready.servers,
            mark: ready.mark,
            trying,
            replaces,
            stage,
        });
        // It is under the conversation, that may be a long one.
        self.ai.assistant.to_end = true;
        self.external_save();
    }

    /// The person says that the agent of the card can start: only if it is
    /// still that one.
    fn external_agree(&mut self) {
        let Some(mut launch) = self.ai.assistant.launch.take() else {
            return;
        };
        let ready = match self.external_ready(&launch.from.name, &launch.request.root) {
            Ok(ready) => ready,
            Err(why) => {
                self.external_held(launch.request.question, why);
                return;
            }
        };
        if ready.from == launch.from && ready.mark == launch.mark {
            self.state.agree(&launch.from.name, launch.mark.clone());
            self.save_state();
            launch.stage = saving();
        } else {
            // What the person read is not what would start.
            launch.stage = Stage::Agree {
                more: false,
                changed: true,
            };
            launch.from = ready.from;
            launch.agent = ready.agent;
            launch.servers = ready.servers;
            launch.mark = ready.mark;
        }
        self.ai.assistant.launch = Some(launch);
        self.external_save();
    }

    /// The documents that are files of the project at `root`.
    fn docs_under(&self, root: &Path) -> Vec<usize> {
        let mine = |p: &PathBuf| path_in(p, root).is_some();
        (0..self.docs.len())
            .filter(|i| self.docs[*i].path.as_ref().is_some_and(mine))
            .collect()
    }

    /// The names of these documents, for a sentence.
    fn doc_names(&self, docs: &[usize]) -> String {
        let names: Vec<String> = docs.iter().map(|i| self.docs[*i].title()).collect();
        names.join(", ")
    }

    /// Whether the file of a document with changes is no longer the one it
    /// was read from: saving it would erase the other version.
    fn changed_on_both_sides(&self, i: usize) -> bool {
        let doc = &self.docs[i];
        let disk = &self.guard.disk;
        let last = disk.stamps.get(&doc.id).copied();
        let now = doc.path.as_deref().and_then(Stamp::of);
        disk.both.contains(&doc.id) || last != now
    }

    /// The agent works on the files of the disk: those with changes are
    /// saved first, as they are typed, and it starts once they all are.
    fn external_save(&mut self) {
        let Some(launch) = &self.ai.assistant.launch else {
            return;
        };
        let Stage::Saving {
            files,
            asked,
            since,
        } = &launch.stage
        else {
            return;
        };
        let (files, asked, since) = (files.clone(), *asked, *since);
        let root = launch.request.root.clone();
        match self.still_here(&root) {
            Ok(_) => {}
            Err(Refused::Elsewhere) => return self.external_stop_launch(Held::Elsewhere),
            Err(Refused::Untrusted) => {
                let why = self.external_untrusted();
                let why = Held::Because(why);
                return self.external_stop_launch(why);
            }
        }
        // What the person accepted is in the copy, whole.
        if self.agent_writes() {
            if let Some(launch) = &mut self.ai.assistant.launch
                && let Stage::Saving { since, .. } = &mut launch.stage
            {
                *since = Instant::now();
            }
            return;
        }
        let docs = self.docs_under(&root);
        // Its tab may have been closed since, its text saved or given up.
        let written = |id: DocumentId| {
            let format = &self.language.lsp.format_saves;
            !format.contains_key(&id) && self.docs.iter().all(|d| d.id != id || d.saving.is_none())
        };
        let mut waited: Vec<usize> = docs.clone();
        waited.retain(|i| !written(self.docs[*i].id));
        if !waited.is_empty() {
            if since.elapsed() > SAVED_WITHIN {
                let names = self.doc_names(&waited);
                self.external_stop_launch(Held::Because(Blocked::Unsaved(names)));
            }
            return;
        }
        if asked {
            // Typed in since, a file is saved all the same: it has a text
            // that was on screen when the person sent the request.
            let saved = &self.guard.disk.saved;
            let failed: Vec<DocumentId> = (files.iter().copied())
                .filter(|id| !saved.contains(id))
                .collect();
            let failed: Vec<usize> = failed.iter().filter_map(|id| self.index_of(*id)).collect();
            if failed.is_empty() {
                self.external_start();
            } else {
                let names = self.doc_names(&failed);
                self.external_stop_launch(Held::Because(Blocked::Unsaved(names)));
            }
            return;
        }
        let mut dirty = docs;
        dirty.retain(|i| self.docs[*i].is_dirty());
        let both: Vec<usize> = dirty
            .iter()
            .copied()
            .filter(|i| self.changed_on_both_sides(*i))
            .collect();
        if !both.is_empty() {
            let names = self.doc_names(&both);
            self.external_stop_launch(Held::Because(Blocked::Both(names)));
            return;
        }
        let (mut going, mut failed) = (Vec::new(), Vec::new());
        for i in dirty {
            // Known again once this save is done: an earlier one says nothing
            // of it.
            let id = self.docs[i].id;
            self.guard.disk.saved.remove(&id);
            if self.save_without_formatting(i) && self.docs[i].saving.is_some() {
                going.push(id);
            } else {
                failed.push(i);
            }
        }
        if !failed.is_empty() {
            let names = self.doc_names(&failed);
            self.external_stop_launch(Held::Because(Blocked::Unsaved(names)));
            return;
        }
        let nothing = going.is_empty();
        if let Some(launch) = &mut self.ai.assistant.launch {
            launch.stage = Stage::Saving {
                files: going,
                asked: true,
                since,
            };
        }
        if nothing {
            self.external_start();
        }
    }

    /// The request that waits does not start.
    fn external_stop_launch(&mut self, why: Held) {
        if let Some(launch) = self.ai.assistant.launch.take() {
            self.external_held(launch.request.question, why);
        }
    }

    // ── The start ───────────────────────────────────────────────────────

    /// Starts the agent, all that was asked for being there.
    fn external_start(&mut self) {
        let Some(launch) = self.ai.assistant.launch.take() else {
            return;
        };
        let request = launch.request;
        // Looked at again: the saving took a while.
        let (folder, permit) = match self.still_here(&request.root) {
            Ok(here) => here,
            Err(Refused::Elsewhere) => {
                return self.external_held(request.question, Held::Elsewhere);
            }
            Err(Refused::Untrusted) => {
                let why = self.external_untrusted();
                let why = Held::Because(why);
                return self.external_held(request.question, why);
            }
        };
        if let Some(place) = launch.replaces {
            self.external_take_away(place);
        }
        let t = self.strings();
        let mut known = std::mem::take(&mut self.ai.assistant.known);
        let (context, sent) = self.external_context(&request, &mut known);
        let earlier = &self.ai.assistant.turns[..self.ai.assistant.before_other()];
        let mut before = said_before(earlier, &request.root);
        for turn in &mut before {
            let (engine::Turn::Person(text) | engine::Turn::Agent(text)) = turn;
            *text = known.hide(text, 0..text.len());
        }
        // The turn on screen keeps what was typed.
        let words = known.hide(&request.question, 0..request.question.len());
        self.ai.assistant.known = known;
        let mut agent = launch.agent;
        if let Some(mode) = &launch.trying {
            agent.asks.retain(|id| id != mode);
            agent.asks.insert(0, mode.clone());
        }
        let name = agent.name.clone();
        // What it changes or deletes is copied before it is written here.
        let copies = self.paths.as_ref().map_or_else(Keeper::nowhere, |p| {
            let shown = vyron_security::secrets::mask_text(&words);
            Keeper::new(p.copies.clone(), &request.root, &shown)
        });
        let task = ExternalTask {
            agent,
            folder,
            place: self.agent_copies(),
            exclude: self.config.settings.files.exclude.clone(),
            request: words,
            before,
            context,
            language: t.agent_language.to_owned(),
            patience: engine::PATIENCE,
            lends: None,
            servers: launch
                .servers
                .iter()
                .filter_map(servers::of_settings)
                .collect(),
        };
        // Read on the thread of the agent: its tests, its dependencies.
        let sources = launch.from.lends.then(|| self.fact_sources(&request.root));
        let neovim = self.nvim_unsaved(&request.root, true);
        let kept = self.keeps_what_is_replaced(&copies);
        let root = request.root.clone();
        let leash = Leash::default();
        let (answers, given) = mpsc::channel();
        let held = leash.clone();
        let work = Task::spawn("vyron-external-agent", &self.repaint, move |w| {
            let mut task = task;
            // Neovim has files of its own.
            if let Some(unsaved) = neovim {
                let left = unsaved.wait(NEOVIM_ANSWERS);
                let left = left.map_or_else(|| "Neovim".to_owned(), |names| names.join(", "));
                if !left.is_empty() {
                    w.send(News::Unsaved(left));
                    return;
                }
            }
            task.lends = sources.map(|sources| Lending {
                program: lend::program(),
                sources: sources(),
            });
            let send = |update| w.send(News::of(update, &root, kept));
            vyron_agent::external::run(&task, w.stop_flag(), &held, &given, send);
        });
        tracing::info!(target: "agent", "{}", self.strings().log_agent_started);
        let scribe = self.ai_scribe(Some(&request.root), Who::External(name.clone()));
        ai_journal::given(&scribe, &request.question, &name);
        noted::sent_to(&scribe, &sent, "");
        let mut asked = Turn::new(
            Role::User,
            request.question.clone(),
            request.context.clone(),
        );
        asked.mentions.clone_from(&request.mentions);
        self.add_turn(asked);
        let never: Vec<usize> = (0..self.docs.len())
            .filter(|i| self.docs[*i].path.is_none() && self.docs[*i].is_dirty())
            .collect();
        let never = never.iter().map(|i| self.docs[*i].title()).collect();
        let mut run = Run::new(name, launch.mark, request, work, answers, leash, permit);
        run.trying = launch.trying;
        run.unsaved_new = never;
        run.copies = copies;
        run.scribe = scribe;
        let mut turn = Turn::new(Role::Assistant, String::new(), None);
        turn.external = Some(Box::new(run));
        turn.sent = sent;
        self.add_turn(turn);
    }

    /// What goes with a request: what the team wrote down, the selection or
    /// the active file, and what the person named.
    fn external_context(
        &mut self,
        request: &Request,
        known: &mut vyron_security::veil::Known,
    ) -> (Option<String>, Vec<Sent>) {
        let (context, mentions) = (request.context.as_ref(), &request.mentions);
        let focus = self.memory_focus(&request.question, context, mentions);
        let (mut text, mut sent) = self.team_context(&focus, known);
        let active = context.map(|c| ("Open in the editor", c));
        let named = mentions.iter().map(|c| ("Named in the request", c));
        for (what, c) in active.into_iter().chain(named) {
            let file = told(c, &request.root);
            let kept = !crate::rule::may_give(private(c));
            sent.push(crate::ai::joined_row(c, kept));
            if kept {
                text.push_str(&format!("{what}: {file}. {PRIVATE}\n"));
            } else {
                let c = Context {
                    label: file,
                    ..c.clone()
                };
                text.push_str(&format!("{what}, {}", c.block()));
            }
        }
        ((!text.is_empty()).then_some(text), sent)
    }

    /// Takes away a turn that left nothing, asked again: it and its request.
    fn external_take_away(&mut self, place: usize) {
        let turns = &mut self.ai.assistant.turns;
        let over = |t: &Turn| t.external.as_ref().is_some_and(|run| !run.running());
        if !turns.get(place).is_some_and(over) {
            return;
        }
        turns.remove(place);
        if let Some(asked) = place.checked_sub(1)
            && turns.get(asked).is_some_and(|t| t.role == Role::User)
        {
            turns.remove(asked);
        }
    }

    // ── While it works ──────────────────────────────────────────────────

    /// Takes what came of the agent, and goes on with a request that waits.
    pub(crate) fn external_poll(&mut self) {
        self.ai.sweeping.take_if(|work| work.poll().is_some());
        self.external_follow();
        self.external_settle();
        self.external_save();
        self.external_news();
        self.external_waits();
        self.external_checked();
        self.agents_checked();
        self.external_leaves();
    }

    /// Takes what came of the files being written, or put back, in any turn
    /// of the conversation.
    fn external_settle(&mut self) {
        let t = self.strings();
        let runs = self.ai.assistant.turns.iter_mut();
        let written: Vec<_> = runs
            .filter_map(|turn| {
                let run = turn.external.as_deref_mut()?;
                let lost = fill(t.task_lost, &[&run.name]);
                run.settle(&lost)
            })
            .flatten()
            .collect();
        self.all_changed(written);
    }

    /// Takes what the thread of the agent sent.
    fn external_news(&mut self) {
        let t = self.strings();
        let free = self.ai.assistant.free.clone();
        let Some(place) = self.ai.assistant.turns.len().checked_sub(1) else {
            return;
        };
        let turn = &mut self.ai.assistant.turns[place];
        let Some(run) = turn.external.as_deref_mut().filter(|r| r.running()) else {
            return;
        };
        let (mut mode, mut unsaved) = (None, None);
        for news in run.news() {
            let took = run.take(news);
            if let Some(thought) = took.thought {
                if !turn.thinking.is_empty() {
                    turn.thinking.push_str("\n\n");
                }
                turn.thinking.push_str(&thought);
            }
            if let Some(text) = took.text {
                turn.text = text;
            }
            mode = took.mode.or(mode);
            unsaved = took.unsaved.or(unsaved);
        }
        // The person said it once for the conversation, in this project.
        let never = |p: &Pending| matches!(p.question.about, About::NeverAsks { .. });
        if run.pending.as_ref().is_some_and(never)
            && free.is_some_and(|(root, mark)| root == run.request.root && mark == run.mark)
        {
            run.answer(Approval::Once);
        }
        let name = run.name.clone();
        let mut again = None;
        if let Some(end) = &run.end {
            let seconds = run.since.elapsed().as_secs();
            let how = match &end.outcome {
                Ending::Told(outcome) => outcome_name(outcome),
                Ending::Lost => "lost",
            };
            let files = end.files.len();
            tracing::debug!(target: "agent", "external agent ended: {how}");
            tracing::info!(target: "agent", "{}", fill(t.log_agent_ended, &[&seconds, &files]));
            let refused = matches!(end.outcome, Ending::Told(Outcome::NotWanted));
            again = (run.again_with.take())
                .filter(|_| refused)
                .map(|mode| (run.request.clone(), mode));
        }
        if let Some(files) = unsaved {
            // Nothing was started: the two turns go, the request comes back.
            let question = run.request.question.clone();
            self.ai.assistant.turns.truncate(place.saturating_sub(1));
            self.external_held(question, Held::Because(Blocked::Unsaved(files)));
            return;
        }
        if let Some(mode) = mode {
            // The agent is in it: it can be kept.
            self.change_agent(&name, |agent| {
                agent.asks.retain(|id| *id != mode);
                agent.asks.insert(0, mode);
            });
        }
        if let Some((request, mode)) = again {
            self.external_begin(&name, request, Some(mode), Some(place));
        }
    }

    /// A question that nobody can see waits: the status bar says so, once.
    fn external_waits(&mut self) {
        if self.shows_assistant() {
            return;
        }
        let turn = self.ai.assistant.turns.last_mut();
        let Some(run) = turn.and_then(|t| t.external.as_deref_mut()) else {
            return;
        };
        let number = run.pending.as_ref().map(|p| p.question.number);
        if number.is_none() || run.told == number || run.stopping() {
            return;
        }
        run.told = number;
        let name = run.name.clone();
        let text = fill(self.strings().xa_waiting, &[&name]);
        self.say(Level::Info, text);
    }

    /// Whether the panel of the assistant is on screen.
    fn shows_assistant(&self) -> bool {
        let open = self.config.settings.layout.right_sidebar && !self.layout.focus;
        open && self.layout.right == RightView::Ai
    }

    /// Changes an agent of the settings of the person.
    fn change_agent(&mut self, name: &str, change: impl FnOnce(&mut ExternalAgent)) {
        self.change_settings(|s| {
            if let Some(agent) = s.ai.external.iter_mut().find(|a| a.name == name) {
                change(agent);
            }
        });
    }

    /// A question to an agent that waits for the tools of the project does
    /// not start in another project.
    pub(crate) fn external_elsewhere(&mut self) {
        let open = self.open_root();
        let gone = |g: &mut crate::ai::Gathering| g.agent && g.root != open;
        if let Some(g) = self.ai.assistant.gathering.take_if(gone) {
            self.external_held(g.question, Held::Elsewhere);
        }
    }

    /// Another project is open, or none: what was said for the one left ends
    /// with it.
    pub(crate) fn external_leave(&mut self) {
        self.ai.assistant.blocked = None;
        self.ai.assistant.free = None;
        self.external_follow();
    }

    /// The folder open is trusted now: the card that asked for it goes,
    /// wherever the person did it from.
    pub(crate) fn external_trusted(&mut self) {
        let untrusted = |why: &mut Blocked| matches!(why, Blocked::Untrusted { .. });
        self.ai.assistant.blocked.take_if(untrusted);
    }

    /// A request, or an agent at work, does not outlive the project it is
    /// for: another one is open, or this one is not trusted any more.
    fn external_follow(&mut self) {
        self.external_elsewhere();
        let open = self.open_root();
        let assistant = &self.ai.assistant;
        if (assistant.launch.as_ref()).is_some_and(|l| Some(&l.request.root) != open.as_ref()) {
            self.external_stop_launch(Held::Elsewhere);
        }
        let Some(run) = self
            .ai
            .assistant
            .external_running()
            .filter(|r| r.may_work())
        else {
            return;
        };
        let root = &run.request.root;
        if Some(root) == open.as_ref() && !self.is_held(root) {
            return;
        }
        let name = run.name.clone();
        let last = self.ai.assistant.turns.last_mut();
        if let Some(run) = last.and_then(|turn| turn.external.as_deref_mut()) {
            run.leave();
        }
        let text = fill(self.strings().xa_left_project, &[&name]);
        self.say(Level::Warn, text);
    }

    // ── Leaving it ──────────────────────────────────────────────────────

    /// What would be lost with the conversation, if anything.
    fn external_loss(&self) -> Option<Loss> {
        let turns = &self.ai.assistant.turns;
        let runs = turns.iter().filter_map(|t| t.external.as_deref());
        let loss = Loss {
            turns: turns.len(),
            running: self.ai.assistant.external_running().is_some(),
            waiting: runs.map(Run::at_stake).sum(),
            missed: self.external_missed(),
        };
        (loss.running || loss.waiting > 0 || loss.missed > 0).then_some(loss)
    }

    /// How many files were not written, or put back, though the person asked
    /// for it just before leaving: they have not seen it.
    fn external_missed(&self) -> usize {
        let places = self.app.agent_leave.iter().flat_map(|l| &l.places);
        let turns = places.filter_map(|i| self.ai.assistant.all_turns().nth(*i));
        let missed = |turn: &Turn| {
            let own = turn.run.as_deref().map_or(0, |run| run.missed());
            own + turn.external.as_deref().map_or(0, Run::missed)
        };
        turns.map(missed).sum()
    }

    /// Asks before the work of an agent is lost: whether it did, or waits
    /// for the files being written to know if it has to.
    pub(crate) fn external_asks_first(&mut self, leaving: Leaving) -> bool {
        if self.external_writes_first(leaving) {
            return true;
        }
        let asks = self.external_loss().is_some();
        if asks {
            self.app.confirm = Some(Confirm::LeaveAgent(leaving));
        } else {
            self.app.agent_leave = None;
        }
        asks
    }

    /// Whether files are being written, or put back: the person leaves once
    /// what came of them is known, see [`Workbench::external_leaves`].
    fn external_writes_first(&mut self, leaving: Leaving) -> bool {
        let count = self.ai.assistant.turns.len();
        // Those beside are left with the window only.
        let turns = self.ai.assistant.all_turns().enumerate();
        let places: Vec<usize> = turns
            .filter(|(i, _)| *i < count || leaving == Leaving::Quit)
            .filter(|(_, turn)| crate::agent::writing_of(turn).is_some())
            .map(|(i, _)| i)
            .collect();
        if places.is_empty() {
            return false;
        }
        self.app.agent_leave.take_if(|l| l.leaving != leaving);
        let leave = self.app.agent_leave.get_or_insert_with(|| Leave {
            leaving,
            until: Instant::now() + WRITTEN_WITHIN,
            turns: count,
            places: Vec::new(),
        });
        for place in places {
            if !leave.places.contains(&place) {
                leave.places.push(place);
            }
        }
        let left = leave.until.saturating_duration_since(Instant::now());
        if let Some(ctx) = self.repaint.get() {
            ctx.request_repaint_after(left);
        }
        !left.is_zero()
    }

    /// The files written before leaving: once they are, the person leaves,
    /// or is asked if something is lost. A disk too slow does not hold them.
    fn external_leaves(&mut self) {
        let Some(leave) = &self.app.agent_leave else {
            return;
        };
        let leaving = leave.leaving;
        let turns = &self.ai.assistant.turns;
        if leaving == Leaving::NewConversation && turns.len() != leave.turns {
            // They went on with this one.
            self.app.agent_leave = None;
            return;
        }
        let writes = |i: &usize| {
            let turn = self.ai.assistant.all_turns().nth(*i);
            turn.and_then(crate::agent::writing_of).is_some()
        };
        let writes = leave.places.iter().any(writes);
        match self.app.confirm {
            // Asked already, it was too long: it may all be written since.
            Some(Confirm::LeaveAgent(_)) if writes || self.external_loss().is_some() => return,
            Some(Confirm::LeaveAgent(_)) => self.app.confirm = None,
            // Another question comes first.
            Some(_) => return,
            None if writes && Instant::now() < leave.until => return,
            None => {}
        }
        match leaving {
            Leaving::Quit => self.quit(),
            Leaving::NewConversation => self.new_conversation(),
        }
    }

    /// What the question says would be lost.
    pub(crate) fn external_loss_text(&self) -> String {
        let t = self.strings();
        let run = self.ai.assistant.external_running();
        let run = run.map(|run| fill(t.xa_leave_run, &[&run.name]));
        let loss = self.external_loss();
        let (waiting, missed) = loss.map_or((0, 0), |loss| (loss.waiting, loss.missed));
        let review = (waiting > 0).then(|| fill(t.xa_leave_review, &[&waiting]));
        let missed = (missed > 0).then(|| fill(t.xa_leave_missed, &[&missed]));
        let texts: Vec<String> = run.into_iter().chain(review).chain(missed).collect();
        texts.join("\n")
    }

    /// Starts another conversation, nothing of this one being lost, or as the
    /// person accepted. The files being written go on, and are still waited
    /// for by what reads or saves them.
    pub(crate) fn forget_conversation(&mut self) {
        for turn in &mut self.ai.assistant.turns {
            let own = turn.run.as_deref_mut().and_then(|run| run.writing.take());
            let other = (turn.external.as_deref_mut()).and_then(|run| run.writing.take());
            self.ai.left_writing.extend(own.into_iter().chain(other));
        }
        self.ai.assistant.clear();
        self.talk_erase();
    }

    /// The person accepts to lose it.
    pub(crate) fn external_give_up(&mut self, leaving: Leaving) {
        self.app.agent_leave = None;
        match leaving {
            Leaving::Quit => {
                self.app.agent_left = self.external_loss();
                self.quit_now();
            }
            Leaving::NewConversation => self.forget_conversation(),
        }
    }

    /// Neovim was asked to quit first, and is gone: VYRON goes on, unless
    /// there is more to lose than what the person accepted.
    pub(crate) fn external_quit_after_neovim(&mut self) {
        if self.app.agent_left.is_some() && self.app.agent_left == self.external_loss() {
            self.quit_now();
        } else {
            self.quit();
        }
    }

    /// The window goes: the agent and all it started are gone before it.
    pub(crate) fn external_close(&mut self) {
        if let Some(run) = self.ai.assistant.external_running() {
            run.kill();
        }
        // The one tried from the settings too.
        if let Some(form) = &mut self.ai.assistant.agents.form {
            form.leave();
        }
    }

    // ── What the person does ────────────────────────────────────────────

    /// Does what a click in a turn asked, or in the card of a request.
    pub(crate) fn external_asked(&mut self, place: usize, asked: Asked) {
        let turn = self.ai.assistant.turns.get_mut(place);
        let run = turn.and_then(|t| t.external.as_deref_mut());
        match asked {
            Asked::Agree => self.external_agree(),
            Asked::Cancel => {
                self.ai.assistant.stop();
                self.ai.assistant.focus = true;
            }
            Asked::Trust => self.trust_folder(),
            // That of the turn, or the one that could not start.
            Asked::Settings => {
                let end = run.as_ref().and_then(|run| run.end.as_ref());
                let signed_out = matches!(
                    end.map(|end| &end.outcome),
                    Some(Ending::Told(Outcome::SignInNeeded(_)))
                );
                let name = run.map(|run| run.name.clone());
                let blocked = self.ai.assistant.blocked.as_ref();
                let name = name.or_else(|| blocked?.agent().map(str::to_owned));
                self.open_agent(&name.unwrap_or_default());
                if signed_out && let Some(form) = &mut self.ai.assistant.agents.form {
                    form.to_sign_in();
                }
            }
            // Never in the project: it would work there without a copy.
            Asked::Terminal => self.agent_terminal(),
            Asked::Files(want) => self.external_files(place, want),
            Asked::Free => {
                if let Some(run) = run {
                    let free = (run.request.root.clone(), run.mark.clone());
                    self.ai.assistant.free = Some(free);
                }
            }
            Asked::UseMode(id) => {
                if let Some(run) = run {
                    run.use_mode(id);
                }
            }
            Asked::OtherMode => {
                if let Some(name) = run.map(|run| run.name.clone()) {
                    self.change_agent(&name, |agent| agent.asks.clear());
                }
            }
            Asked::Retry => {
                let Some(run) = run.filter(|run| !run.running()) else {
                    return;
                };
                let (request, nothing) = (run.request.clone(), run.left_nothing());
                // That of the turn, whichever is chosen since: its name is
                // over the button.
                let name = run.name.clone();
                if self.ai.assistant.is_answering() {
                    return;
                }
                let turns = &self.ai.assistant.turns;
                let last = place + 1 == turns.len();
                // Tried again, it is still a solution beside the other.
                self.ai.assistant.other = turns[place].solution;
                self.external_begin(&name, request, None, (last && nothing).then_some(place));
            }
        }
    }

    /// Whether the project is on this disk, or this window holds its copy.
    fn online_is_held(&self) -> bool {
        self.online.project().is_none_or(|p| p.copy().is_some())
    }

    /// Whether the changes made for the project at `root` can be written, or
    /// undone, now.
    fn may_write(&self, root: &Path) -> May {
        let held = self.online_is_held();
        let saving = self
            .ai
            .assistant
            .launch
            .as_ref()
            .is_some_and(Launch::saving);
        if self.open_root().as_deref() != Some(root) {
            May::Elsewhere
        } else if self.is_held(root) {
            May::Untrusted
        } else if !held {
            May::NotHeld
        } else if saving || self.ai.assistant.any_agent_running() {
            // The project must not move under a copy.
            May::Working
        } else {
            May::Yes
        }
    }

    /// Says to each turn, before it is drawn, what can be done of it now.
    pub(crate) fn external_before_drawing(&mut self) {
        let turns = &self.ai.assistant.turns;
        let at_work = self.ai.assistant.external_running().is_some();
        let any = turns.iter().any(|t| t.external.is_some());
        let missions = turns.iter().any(|t| t.run.is_some());
        let open = self.open_root().filter(|_| any || missions);
        let here = open.as_deref().filter(|_| any);
        let here = here.map(|root| self.may_write(root));
        let read_only = self.read_only_files().filter(|_| missions);
        let held = self.online_is_held();
        let again = !self.ai.assistant.is_answering();
        let terminal = any && home().is_some();
        // One that writes in the project itself works alone: nothing is
        // written under it.
        let alone = |run: &vyron_panels::agent::Run| {
            run.running() && run.copy.is_none() && run.acts && run.queued.is_none()
        };
        let at_work = at_work || self.ai.assistant.missions().any(alone);
        for turn in &mut self.ai.assistant.turns {
            if let Some(run) = turn.run.as_deref_mut() {
                run.read_only.clone_from(&read_only);
                run.may = if open.as_ref() != Some(&run.root) {
                    May::Elsewhere
                } else if !held {
                    May::NotHeld
                } else if at_work {
                    May::Working
                } else {
                    May::Yes
                };
            }
            let Some(run) = turn.external.as_deref_mut() else {
                continue;
            };
            run.how.may = match here {
                Some(here) if open.as_ref() == Some(&run.request.root) => here,
                _ => May::Elsewhere,
            };
            run.again = again;
            run.terminal = terminal;
        }
    }

    /// Where the local history is, when it is on.
    pub(crate) fn history_place(&self) -> Option<PathBuf> {
        let on = self.config.settings.files.local_history;
        let paths = self.paths.as_ref().filter(|_| on)?;
        Some(paths.history.clone())
    }

    /// Does what a click in the changes of a turn asked.
    pub(crate) fn external_files(&mut self, place: usize, want: Want) {
        let turn = self.ai.assistant.turns.get_mut(place);
        let Some(run) = turn.and_then(|t| t.external.as_deref_mut()) else {
            return;
        };
        let root = run.request.root.clone();
        let Some(end) = &mut run.end else {
            return;
        };
        match want {
            Want::Open(i) => {
                let path = end.files.get(i).map(|f| root.join(f.path()));
                if let Some(path) = path {
                    self.open_path(path);
                }
            }
            Want::RefuseAll => {
                noted::decided(&run.scribe, &mut end.files, changes::refuse_all);
            }
            Want::KeepAll => noted::decided(&run.scribe, &mut end.files, changes::keep_all),
            Want::More => run.how.shown += PAGE,
            Want::OpenProject => self.open_folder(root),
            Want::Trust => self.trust_folder(),
            Want::FindAgain => self.run(CommandId::ShowAgentFiles),
            Want::Write | Want::Undo(_) | Want::Anyway(_) => {
                if run.writing.is_some()
                    || run.checking.is_some()
                    || self.may_write(&root) != May::Yes
                {
                    return;
                }
                // Neovim says first which files it has not saved.
                let Some(unsaved) = self.nvim_unsaved(&root, false) else {
                    self.external_write(place, &want, Some(Vec::new()));
                    return;
                };
                let work = move |_: &_| unsaved.wait(NEOVIM_ANSWERS);
                let work = Task::spawn("vyron-external-check", &self.repaint, work);
                let turn = self.ai.assistant.turns.get_mut(place);
                if let Some(run) = turn.and_then(|t| t.external.as_deref_mut()) {
                    run.checking = Some((want, work));
                }
            }
        }
    }

    /// Neovim answered: what waited for it is done.
    fn external_checked(&mut self) {
        for place in 0..self.ai.assistant.turns.len() {
            let turn = &mut self.ai.assistant.turns[place];
            let Some(run) = turn.external.as_deref_mut() else {
                continue;
            };
            let ended = run.checking.as_mut().and_then(|(_, work)| work.poll());
            let Some(ended) = ended else {
                continue;
            };
            if let Some((want, _)) = run.checking.take() {
                let unsaved = match ended {
                    vyron_panel::task::Ended::Done(unsaved) => unsaved,
                    vyron_panel::task::Ended::Lost => None,
                };
                self.external_write(place, &want, unsaved);
            }
        }
    }

    /// Writes what is accepted, or undoes it, in the background. `neovim` has
    /// the names of the files Neovim has not saved; none when it did not say.
    fn external_write(&mut self, place: usize, want: &Want, neovim: Option<Vec<String>>) {
        let turn = self.ai.assistant.turns.get(place);
        let Some(run) = turn.and_then(|t| t.external.as_deref()) else {
            return;
        };
        let root = run.request.root.clone();
        // Neovim took a while to answer, or the window was not drawn since.
        if self.may_write(&root) != May::Yes {
            return;
        }
        let typed: Vec<PathBuf> = (self.docs.iter())
            .filter(|d| {
                let formats = &self.language.lsp.format_saves;
                d.is_dirty() || d.saving.is_some() || formats.contains_key(&d.id)
            })
            .filter_map(|d| d.path.clone())
            .collect();
        let typing = |path: &str| {
            let full = root.join(path);
            let named = |name: &String| full.file_name().is_some_and(|n| n == name.as_str());
            typed.iter().any(|open| same_file(open, &full))
                || neovim.as_ref().is_none_or(|names| names.iter().any(named))
        };
        let history = self.history_place();
        let read_only = self.read_only_files();
        let turn = self.ai.assistant.turns.get_mut(place);
        let Some(run) = turn.and_then(|t| t.external.as_deref_mut()) else {
            return;
        };
        let rules = Rules {
            shown: run.how.shown,
            typing: &typing,
            history: history.as_deref(),
            over: false,
            read_only,
        };
        let ctx = self.repaint.get().cloned().unwrap_or_default();
        run.ask(want, &rules, &ctx);
    }
}

/// The files to save were not looked at yet.
fn saving() -> Stage {
    Stage::Saving {
        files: Vec::new(),
        asked: false,
        since: Instant::now(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A project of its own, and what VYRON keeps next to it; gone at the
    /// end.
    struct Place(PathBuf);

    impl Drop for Place {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn trust_taken_back_while_saving_starts_nothing() {
        let name = format!("vyron-external-trust-{}", std::process::id());
        let place = Place(std::env::temp_dir().join(name));
        let shop = place.0.join("shop");
        std::fs::create_dir_all(&shop).unwrap();
        std::fs::write(shop.join("a.txt"), "a\n").unwrap();
        let shop = shop.canonicalize().unwrap();
        let mut wb = Workbench::new(crate::Options {
            folder: Some(shop.clone()),
            files: vec![shop.join("a.txt")],
            ..Default::default()
        });
        wb.change_settings(|s| {
            s.ai.external = vec![ExternalAgent {
                name: "Agent of Nora".into(),
                program: std::env::current_exe().unwrap().display().to_string(),
                ..ExternalAgent::default()
            }];
            s.ai.agent = "Agent of Nora".into();
        });
        let root = wb.open_root();
        let start = Instant::now();
        while wb.docs.is_empty() {
            assert!(start.elapsed() < Duration::from_secs(10), "not opened");
            std::thread::sleep(Duration::from_millis(2));
            wb.poll();
        }
        let doc = wb.active_document_mut().unwrap();
        doc.buffer.insert("typed ");
        let name = "Agent of Nora";
        wb.external_ask(name, root.clone(), "Shout".into(), None, Vec::new());
        let card = |wb: &Workbench| {
            let launch = wb.ai.assistant.launch.as_ref();
            launch.is_some_and(|l| !l.saving())
        };
        assert!(card(&wb), "{:?}", wb.ai.assistant.blocked);
        wb.external_agree();
        assert!(wb.ai.assistant.launch.as_ref().unwrap().saving());

        wb.app.restricted = true;
        wb.external_poll();
        let assistant = &wb.ai.assistant;
        assert!(assistant.launch.is_none() && assistant.turns.is_empty());
        let why = Blocked::Untrusted { online: false };
        assert_eq!(assistant.blocked, Some(why));
        assert_eq!(assistant.input, "Shout", "the request is given back");

        // Trusted again, it is not asked about twice.
        wb.app.restricted = false;
        wb.external_ask(name, root, "Shout".into(), None, Vec::new());
        assert!(wb.ai.assistant.launch.as_ref().unwrap().saving());
    }

    /// Saved before, then undone: when that text cannot be saved, the agent
    /// does not start on the other.
    #[test]
    fn a_save_that_fails_after_an_undo_starts_nothing() {
        let name = format!("vyron-external-undone-{}", std::process::id());
        let place = Place(std::env::temp_dir().join(name));
        let shop = place.0.join("shop");
        std::fs::create_dir_all(&shop).unwrap();
        std::fs::write(shop.join("a.txt"), "a\n").unwrap();
        let shop = shop.canonicalize().unwrap();
        let mut wb = Workbench::new(crate::Options {
            folder: Some(shop.clone()),
            files: vec![shop.join("a.txt")],
            ..Default::default()
        });
        wb.change_settings(|s| {
            s.ai.external = vec![ExternalAgent {
                name: "Agent of Nora".into(),
                program: std::env::current_exe().unwrap().display().to_string(),
                ..ExternalAgent::default()
            }];
            s.ai.agent = "Agent of Nora".into();
        });
        wb.wait_until_idle();
        wb.docs[0].buffer.insert("typed ");
        wb.save(0);
        wb.wait_until_idle();
        wb.docs[0].buffer.undo();
        let root = wb.open_root();
        wb.external_ask("Agent of Nora", root, "Shout".into(), None, Vec::new());
        wb.external_agree();
        assert!(wb.docs[0].saving.is_some());
        let mut answer = wb.worker.wait().unwrap();
        let vyron_filesystem::Response::Saved { result, .. } = &mut answer else {
            panic!("another answer came");
        };
        *result = Err("the disk is full".into());
        wb.on_response(answer);
        wb.external_poll();
        let assistant = &wb.ai.assistant;
        assert!(assistant.launch.is_none() && assistant.turns.is_empty());
        assert_eq!(assistant.blocked, Some(Blocked::Unsaved("a.txt".into())));
    }

    /// A window with a.txt open, where the agent of VYRON proposed a change
    /// to it that is being written.
    fn writing(place: &Place) -> (Workbench, PathBuf) {
        let shop = place.0.join("shop");
        std::fs::create_dir_all(&shop).unwrap();
        std::fs::write(shop.join("a.txt"), "one\n").unwrap();
        let shop = shop.canonicalize().unwrap();
        let file = shop.join("a.txt");
        let mut wb = Workbench::new(crate::Options {
            folder: Some(shop.clone()),
            files: vec![file.clone()],
            ..Default::default()
        });
        let start = Instant::now();
        while wb.docs.is_empty() {
            assert!(start.elapsed() < Duration::from_secs(60), "not opened");
            std::thread::sleep(Duration::from_millis(2));
            wb.poll();
        }
        let change = vyron_agent::Change {
            path: "a.txt".into(),
            before: Some("one\n".into()),
            proposed: Some(vyron_agent::Proposed::Bytes("two\n".into())),
            ..Default::default()
        };
        let (answers, _) = mpsc::channel();
        let store = place.0.join(vyron_filesystem::copies::FOLDER);
        let mut run = crate::agent::Run {
            steps: Vec::new(),
            thinking: String::new(),
            step: 0,
            budget: vyron_agent::Budget::steps(1),
            spent: Default::default(),
            pending: None,
            touched: Vec::new(),
            answers,
            updates: Task::spawn("vyron-test-agent", &Default::default(), |_| ()),
            outcome: Some(vyron_agent::Outcome::Done(String::new())),
            files: vec![changes::file_change(&shop, change)],
            copies: Keeper::new(store, &shop, ""),
            root: shop,
            lookups: None,
            permit: Permit::new(true),
            tests: Vec::new(),
            verdict: None,
            may: May::Yes,
            read_only: None,
            history: None,
            turn_after: None,
            writing: None,
            copy: None,
            elsewhere: false,
            specialty: Default::default(),
            then: Vec::new(),
            now: Default::default(),
            scribe: Default::default(),
            acts: false,
            queued: None,
            claim: None,
        };
        run.write_accepted(&Default::default());
        let mut turn = Turn::new(Role::Assistant, String::new(), None);
        turn.run = Some(Box::new(run));
        wb.ai.assistant.turns.push(turn);
        assert!(wb.agent_writes());
        (wb, file)
    }

    fn poll_until(wb: &mut Workbench, done: impl Fn(&Workbench) -> bool) {
        let start = Instant::now();
        while !done(wb) {
            assert!(start.elapsed() < Duration::from_secs(60), "still waiting");
            std::thread::sleep(Duration::from_millis(2));
            wb.poll();
        }
    }

    fn place(name: &str) -> Place {
        let name = format!("vyron-external-{name}-{}", std::process::id());
        let place = Place(std::env::temp_dir().join(name));
        let _ = std::fs::remove_dir_all(&place.0);
        place
    }

    /// The files are waited for, then the person is asked, and what is
    /// written meanwhile is not lost any more.
    #[test]
    fn a_disk_too_slow_does_not_hold_who_leaves() {
        let place = place("slow");
        let (mut wb, file) = writing(&place);
        wb.quit();
        wb.external_leaves();
        assert!(!wb.is_closing() && wb.app.confirm.is_none());
        // It lasts: what is not written yet would be lost.
        wb.app.agent_leave.as_mut().unwrap().until = Instant::now();
        wb.external_leaves();
        assert_eq!(wb.app.confirm, Some(Confirm::LeaveAgent(Leaving::Quit)));
        let said = fill(wb.strings().xa_leave_missed, &[&1]);
        assert_eq!(wb.external_loss_text(), said);
        assert!(!wb.is_closing());
        poll_until(&mut wb, Workbench::is_closing);
        assert_eq!(wb.app.confirm, None);
        assert_eq!(std::fs::read_to_string(file).unwrap(), "two\n");
    }

    /// An agent of VYRON works beside: an external one waits, and the
    /// request is given back.
    #[test]
    fn an_external_agent_waits_for_those_beside() {
        let place = place("beside");
        let (mut wb, file) = writing(&place);
        poll_until(&mut wb, |wb| !wb.agent_writes());
        let run = wb.ai.assistant.turns[0].run.as_deref_mut().unwrap();
        run.outcome = None;
        wb.ai.assistant.go_aside();
        let root = file.parent().unwrap().to_path_buf();
        wb.external_ask(
            "Agent of Nora",
            Some(root),
            "Shout".into(),
            None,
            Vec::new(),
        );
        let assistant = &wb.ai.assistant;
        assert!(assistant.launch.is_none() && assistant.turns.is_empty());
        assert_eq!(assistant.error.as_deref(), Some(wb.strings().team_external));
        assert_eq!(assistant.input, "Shout");
    }

    /// Left all the same, the files go on being written: what is open
    /// follows them, and is not saved over them.
    #[test]
    fn a_conversation_left_still_writes_its_files() {
        let place = place("left");
        let (mut wb, file) = writing(&place);
        wb.new_conversation();
        assert_eq!(wb.ai.assistant.turns.len(), 1, "it waits for them");
        wb.app.agent_leave.as_mut().unwrap().until = Instant::now();
        wb.external_leaves();
        wb.answer(crate::workbench::Answer::DontSave);
        assert!(wb.ai.assistant.turns.is_empty() && wb.app.agent_leave.is_none());
        assert!(wb.agent_writes() && wb.agent_writes_to(&file));
        assert!(!wb.save(0), "not over what is being written");
        poll_until(&mut wb, |wb| !wb.agent_writes());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "two\n");
        assert_eq!(wb.docs[0].buffer.text(), "two\n");
        assert!(wb.save(0));
    }
}
