//! What goes on here, for the console of the person: the agents, the workflows
//! and the pipeline of the project, told to the server of their team when they
//! ticked it, and what they answer from there.
//!
//! The server only carries it, and is not believed: an answer that comes is
//! looked at here. It is for the very question that waits, and yes is said
//! only to what [`yes_from_afar`] lets be done; the rest is answered at this
//! computer. A no, and a stop, are always heard.
//!
//! Nothing secret goes: what looks like a secret is masked, and a command that
//! had one is shown with it hidden and cannot be allowed from there. No line
//! of a private file is told.

use crate::workbench::Workbench;
use std::collections::HashMap;
use std::time::{Duration, Instant};
use vyron_agent::external::{About, Once};
use vyron_agent::{Approval, Copying, Outcome};
use vyron_ai::Role;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_core::paths::name_of;
use vyron_panel::diff_view::Row;
use vyron_panels::agent::{self, Ask};
use vyron_panels::changes::FileChange;
use vyron_panels::{external, noted};
use vyron_security::secrets::mask_text;
use vyron_tools::team::{Asked, AsksTo, FromAfar, Work, WorkChange, WorkKind, WorkState, WorkStep};

/// How often it is told, at most.
const TOLD: Duration = Duration::from_secs(1);
/// The most lines of a file, and the most letters of all of them.
const MOST_LINES: usize = 1500;
const MOST_LETTERS: usize = 200_000;
/// The longest command, or text, that is told whole.
const MOST_WHOLE: usize = 8_000;
/// How many of the works that are over are told, the last ones.
const MOST_OVER: usize = 5;

/// What was told of a work.
struct Known {
    id: String,
    since: i64,
    /// What it asked the last time, and its number.
    asked: Option<String>,
    number: u64,
    /// The files it changed, once it was over: they are not written again.
    changes: Option<Vec<WorkChange>>,
    /// Whether it is still there.
    seen: bool,
}

/// What is told to the console.
#[derive(Default)]
pub(crate) struct Afar {
    works: HashMap<Key, Known>,
    next: u64,
    last: Option<Instant>,
}

/// Which work it is, here: where it is in the memory of VYRON. It is not told.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Key {
    Agent(usize),
    Workflow(Instant),
    Pipeline(u64),
}

fn now() -> i64 {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    since.map_or(0, |since| since.as_secs() as i64)
}

impl Afar {
    fn known(&mut self, key: Key) -> &mut Known {
        let next = &mut self.next;
        let known = self.works.entry(key).or_insert_with(|| {
            *next += 1;
            Known {
                id: format!("w-{next}"),
                since: now(),
                asked: None,
                number: 0,
                changes: None,
                seen: true,
            }
        });
        known.seen = true;
        known
    }

    /// The number of what a work asks: another one when it asks something
    /// else, or the same again.
    fn asks(&mut self, key: Key, what: Option<(AsksTo, String, bool)>) -> Option<Asked> {
        let known = self.known(key);
        let Some((to, what, yes)) = what else {
            known.asked = None;
            return None;
        };
        if known.asked.as_ref() != Some(&what) {
            known.number += 1;
            known.asked = Some(what.clone());
        }
        let (told, whole) = told(&what);
        Some(Asked {
            number: known.number,
            to,
            what: told,
            yes: yes && whole,
        })
    }

    /// The work of this name, when it asks what has this number.
    fn asking(&self, id: &str, number: u64) -> Option<(Key, &str)> {
        let (key, known) = self.works.iter().find(|(_, known)| known.id == id)?;
        let what = known.asked.as_deref().filter(|_| known.number == number)?;
        Some((*key, what))
    }

    fn of(&self, id: &str) -> Option<Key> {
        let found = self.works.iter().find(|(_, known)| known.id == id);
        found.map(|(key, _)| *key)
    }
}

/// A text as it is told: its secrets masked, and not endless. Whether it is
/// all of it, word for word.
fn told(text: &str) -> (String, bool) {
    let masked = mask_text(text);
    let whole = masked == text && text.chars().count() <= MOST_WHOLE;
    let mut told: String = masked.chars().take(MOST_WHOLE).collect();
    if told.len() < masked.len() {
        told.push('…');
    }
    (told, whole)
}

/// A text in a line.
fn line(text: &str) -> String {
    let line = text.lines().find(|line| !line.trim().is_empty());
    let line = line.unwrap_or_default().trim();
    let mut short: String = line.chars().take(200).collect();
    if short.len() < line.len() {
        short.push('…');
    }
    mask_text(&short)
}

/// What an agent of VYRON asks: to do what, what exactly, and whether yes can
/// be said from afar.
fn asked(ask: &Ask, t: &Strings) -> (AsksTo, String, bool) {
    match ask {
        // What has no copy could be lost for good.
        Ask::Command(command, copies) => {
            let safe = !matches!(copies, Copying::Failed { .. } | Copying::Unknown);
            (AsksTo::Run, command.clone(), safe)
        }
        Ask::Tool {
            server,
            tool,
            arguments,
            ..
        } => (
            AsksTo::Use,
            format!("{server} · {tool}\n{arguments}"),
            false,
        ),
        Ask::File(path) => (AsksTo::Change, path.clone(), false),
        Ask::Read(path) => (AsksTo::Read, path.clone(), false),
        Ask::Touch { path, delete, .. } => {
            let to = if *delete {
                AsksTo::Delete
            } else {
                AsksTo::Change
            };
            (to, path.clone(), false)
        }
        Ask::More(limit) => (
            AsksTo::Spend,
            vyron_panels::mission::name(*limit, t).to_owned(),
            true,
        ),
    }
}

/// What an agent that is not of VYRON asks. It does it itself, with the rights
/// of the person: yes is for a command whose files are in the copy.
fn asked_by_other(about: &About, t: &Strings) -> (AsksTo, String, bool) {
    use vyron_agent::external::Kind;
    let request = match about {
        About::NeverAsks { .. } => return (AsksTo::Other, t.af_never_asks.to_owned(), false),
        About::Act(request) => request,
    };
    let mut what = request.title.clone();
    for more in [&request.input, &request.shown].into_iter().flatten() {
        what.push('\n');
        what.push_str(more);
    }
    for place in &request.places {
        what.push('\n');
        what.push_str(place.leads.as_ref().unwrap_or(&place.path));
    }
    let to = match request.kind {
        Kind::Execute => AsksTo::Run,
        Kind::Edit | Kind::Move => AsksTo::Change,
        Kind::Delete => AsksTo::Delete,
        Kind::Read => AsksTo::Read,
        _ => AsksTo::Other,
    };
    let inside = request.places.iter().all(|p| p.inside && !p.private);
    let yes = request.once == Once::Offered
        && inside
        && matches!(request.kind, Kind::Execute | Kind::Edit | Kind::Read);
    (to, what, yes)
}

/// The files a work changed, with their lines.
fn changes(files: &[FileChange]) -> Vec<WorkChange> {
    let mut left = MOST_LETTERS;
    let one = |file: &FileChange| {
        let (added, removed) = file.lines();
        let mut lines = String::new();
        let rows = file.told_rows();
        if !vyron_filesystem::is_private(file.path()) && rows.len() <= MOST_LINES {
            for row in rows {
                let (sign, text) = match row {
                    Row::Same(text) => (' ', text.as_str()),
                    Row::Added(text) => ('+', text.as_str()),
                    Row::Removed(text) => ('-', text.as_str()),
                    Row::Skipped(_) => ('@', "…"),
                };
                lines.push(sign);
                lines.push_str(text.trim_end_matches(['\n', '\r']));
                lines.push('\n');
            }
            lines = mask_text(&lines);
        }
        if lines.len() > left {
            lines.clear();
        }
        left -= lines.len();
        WorkChange {
            path: file.path().to_owned(),
            added,
            removed,
            lines,
        }
    };
    files
        .iter()
        .filter(|file| !file.is_gone())
        .take(50)
        .map(one)
        .collect()
}

impl Workbench {
    /// What goes on, told when it changed; and what the person answered from
    /// their console.
    pub(crate) fn afar_poll(&mut self, ctx: &egui::Context) {
        let answers = self.understand.team.heard_from_afar();
        if !self.understand.team.tells_work() {
            if self.app.afar.last.take().is_some() {
                self.app.afar = Afar::default();
            }
            return;
        }
        for answer in answers {
            self.heeds(answer);
        }
        if let Some(at) = self.app.afar.last
            && let Some(wait) = TOLD.checked_sub(at.elapsed())
        {
            ctx.request_repaint_after(wait);
            return;
        }
        self.app.afar.last = Some(Instant::now());
        let works = self.works();
        self.understand.team.tell_work(works);
    }

    /// All that goes on here, and what was over a moment ago.
    fn works(&mut self) -> Vec<Work> {
        let t = self.strings();
        let mut afar = std::mem::take(&mut self.app.afar);
        afar.works.values_mut().for_each(|known| known.seen = false);
        let (mut going, mut over) = (Vec::new(), Vec::new());
        let mut question = String::new();
        for turn in self.ai.assistant.all_turns() {
            if turn.role == Role::User {
                question = line(&turn.text);
            }
            let work = if let Some(run) = turn.run.as_deref() {
                agent_work(&mut afar, run, &question, t)
            } else if let Some(run) = turn.external.as_deref() {
                external_work(&mut afar, run, t)
            } else {
                continue;
            };
            match work.state {
                WorkState::Runs | WorkState::Asks | WorkState::Waits => going.push(work),
                _ => over.push(work),
            }
        }
        // The last ones that are over, as they are read.
        over.drain(..over.len().saturating_sub(MOST_OVER));
        going.append(&mut over);
        if let Some(run) = self.understand.workflows.at_work(t) {
            let key = Key::Workflow(run.started);
            let asks = run
                .asks
                .map(|(_, question, yes)| (AsksTo::Step, question, yes));
            let asks = afar.asks(key, asks);
            let known = afar.known(key);
            going.push(Work {
                id: known.id.clone(),
                kind: WorkKind::Workflow,
                title: line(&run.name),
                project: name_of(&run.root),
                state: if asks.is_some() {
                    WorkState::Asks
                } else {
                    run.state
                },
                said: line(&run.said),
                since: known.since,
                stops: run.state == WorkState::Runs,
                steps: run.steps,
                changes: Vec::new(),
                asks,
            });
        }
        if let Some((run, name)) = self.understand.pipeline.followed() {
            let known = afar.known(Key::Pipeline(run.id));
            known.since = run.started;
            let jobs = run.jobs.iter().map(|job| WorkStep {
                name: line(&job.name),
                state: of_the_ci(job.state),
            });
            going.push(Work {
                id: known.id.clone(),
                kind: WorkKind::Pipeline,
                title: line(&name),
                project: line(&run.branch),
                state: of_the_ci(run.state),
                said: format!("#{}", run.number),
                since: known.since,
                stops: false,
                steps: jobs.collect(),
                changes: Vec::new(),
                asks: None,
            });
        }
        afar.works.retain(|_, known| known.seen);
        self.app.afar = afar;
        going
    }

    /// What the person answered from their console.
    fn heeds(&mut self, answer: FromAfar) {
        let t = self.strings();
        match answer {
            FromAfar::Stop { work } => {
                let Some(key) = self.app.afar.of(&work) else {
                    return;
                };
                match key {
                    Key::Workflow(started) => self.understand.workflows.stop_from_afar(started),
                    Key::Agent(at) => {
                        for turn in self.ai.assistant.all_turns_mut() {
                            if let Some(run) = turn.run.as_deref().filter(|run| place(*run) == at) {
                                run.stop();
                            } else if let Some(run) = &mut turn.external
                                && place(&**run) == at
                            {
                                run.stop();
                            }
                        }
                    }
                    Key::Pipeline(_) => return,
                }
                self.say(Level::Info, t.af_stopped.to_owned());
            }
            FromAfar::Answer { work, number, yes } => {
                let Some((key, what)) = self.app.afar.asking(&work, number) else {
                    return;
                };
                let what = what.to_owned();
                if self.answer_from_afar(key, &what, yes) {
                    // The same asked again right after is another question.
                    self.app.afar.known(key).asked = None;
                    let text = if yes { t.af_allowed } else { t.af_refused };
                    self.say(Level::Info, fill(text, &[&line(&what)]));
                }
            }
        }
    }

    /// Answers the work, when it still asks this. Whether it was answered.
    fn answer_from_afar(&mut self, key: Key, what: &str, yes: bool) -> bool {
        let t = self.strings();
        let lets = |(_, now, may): &(AsksTo, String, bool)| {
            // Word for word what was shown, and all of it.
            now == what && (!yes || *may && told(now).1)
        };
        let approval = match yes {
            true => Approval::Once,
            false => Approval::Refused,
        };
        match key {
            Key::Workflow(started) => {
                let run = self.understand.workflows.at_work(t);
                let run = run.filter(|run| run.started == started);
                let Some((step, question, may)) = run.and_then(|run| run.asks) else {
                    return false;
                };
                if !lets(&(AsksTo::Step, question, may)) {
                    return false;
                }
                self.understand.workflows.answer_from_afar(step, yes);
                true
            }
            Key::Agent(at) => {
                for turn in self.ai.assistant.all_turns_mut() {
                    if let Some(run) = turn.run.as_deref_mut().filter(|run| place(*run) == at) {
                        let Some(ask) = run.pending.clone().filter(|ask| lets(&asked(ask, t)))
                        else {
                            return false;
                        };
                        noted::answered(&run.scribe, &ask, approval);
                        let _ = run.answers.send(approval);
                        run.pending = None;
                        return true;
                    }
                    if let Some(run) = turn.external.as_deref_mut().filter(|run| place(*run) == at)
                    {
                        let about = run.pending.as_ref().map(|pending| &pending.question.about);
                        if !about.is_some_and(|about| lets(&asked_by_other(about, t))) {
                            return false;
                        }
                        run.answer(approval);
                        return true;
                    }
                }
                false
            }
            Key::Pipeline(_) => false,
        }
    }
}

/// Where a run is in memory: it stays there as long as its conversation.
fn place<T>(run: &T) -> usize {
    std::ptr::from_ref(run) as usize
}

fn of_the_ci(state: vyron_forge::runs::State) -> WorkState {
    use vyron_forge::runs::State;
    match state {
        State::Queued => WorkState::Waits,
        State::Running => WorkState::Runs,
        State::Success => WorkState::Done,
        State::Failure => WorkState::Failed,
        State::Cancelled | State::Skipped | State::Neutral => WorkState::Stopped,
    }
}

fn agent_work(afar: &mut Afar, run: &agent::Run, question: &str, t: &Strings) -> Work {
    let key = Key::Agent(place(run));
    let asks = afar.asks(key, run.pending.as_ref().map(|ask| asked(ask, t)));
    let known = afar.known(key);
    let (state, said) = match &run.outcome {
        None if asks.is_some() => (WorkState::Asks, String::new()),
        None if run.queued.is_some() => (WorkState::Waits, String::new()),
        None => {
            let step = fill(t.agent_step, &[&run.step.max(1), &run.budget.steps]);
            (WorkState::Runs, step)
        }
        // The page shows words, not Markdown.
        Some(Outcome::Done(said)) => {
            let said = said.replace("**", "").replace('`', "");
            (WorkState::Done, line(&said))
        }
        Some(Outcome::Failed(_) | Outcome::NoCopy(_)) => (WorkState::Failed, String::new()),
        Some(_) => (WorkState::Stopped, String::new()),
    };
    let changes = known_changes(known, run.running(), &run.files);
    Work {
        id: known.id.clone(),
        kind: WorkKind::Agent,
        title: question.to_owned(),
        project: name_of(&run.root),
        state,
        said,
        since: known.since,
        stops: run.running(),
        steps: Vec::new(),
        changes,
        asks,
    }
}

fn external_work(afar: &mut Afar, run: &external::Run, t: &Strings) -> Work {
    let key = Key::Agent(place(run));
    let about = run.pending.as_ref().map(|pending| &pending.question.about);
    let asks = afar.asks(key, about.map(|about| asked_by_other(about, t)));
    let known = afar.known(key);
    let state = match (&run.end, &asks) {
        (None, Some(_)) => WorkState::Asks,
        (None, None) => WorkState::Runs,
        (Some(end), _) => match &end.outcome {
            external::Ending::Told(vyron_agent::external::Outcome::Answered(_)) => WorkState::Done,
            external::Ending::Told(vyron_agent::external::Outcome::Stopped) => WorkState::Stopped,
            _ => WorkState::Failed,
        },
    };
    let files = run.end.as_ref().map_or(&[][..], |end| &end.files);
    let changes = known_changes(known, run.running(), files);
    Work {
        id: known.id.clone(),
        kind: WorkKind::Agent,
        title: line(&run.request.question),
        project: run.request.project(),
        state,
        said: run.name.clone(),
        since: known.since,
        stops: run.running(),
        steps: Vec::new(),
        changes,
        asks,
    }
}

/// The files of a work that is over, written down once for each thing that
/// became of them.
fn known_changes(known: &mut Known, running: bool, files: &[FileChange]) -> Vec<WorkChange> {
    if running || files.is_empty() {
        known.changes = None;
        return Vec::new();
    }
    let still = files.iter().filter(|file| !file.is_gone()).count().min(50);
    let all = known.changes.take().filter(|all| all.len() == still);
    known
        .changes
        .insert(all.unwrap_or_else(|| changes(files)))
        .clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{Receiver, channel};
    use vyron_agent::{Permit, Proposed, Why};
    use vyron_filesystem::copies::Keeper;
    use vyron_panel::task::Task;
    use vyron_panels::ai::Turn;

    /// An agent at work, and where its answers go.
    fn agent(wb: &mut Workbench, question: &str) -> Receiver<Approval> {
        let (answers, said) = channel();
        let mut turn = Turn::new(Role::Assistant, String::new(), None);
        turn.run = Some(Box::new(agent::Run {
            steps: Vec::new(),
            thinking: String::new(),
            step: 3,
            budget: vyron_agent::Budget::steps(10),
            spent: Default::default(),
            pending: None,
            touched: Vec::new(),
            answers,
            // It works until it is told to stop.
            updates: Task::spawn("vyron-test-agent", &Default::default(), |w| {
                while !w.stopped() {
                    std::thread::sleep(Duration::from_millis(2));
                }
            }),
            outcome: None,
            files: Vec::new(),
            root: "/home/nora/shop".into(),
            lookups: None,
            permit: Permit::new(true),
            tests: Vec::new(),
            verdict: None,
            may: vyron_panels::changes::May::Yes,
            read_only: None,
            copies: Keeper::nowhere(),
            history: None,
            turn_after: None,
            writing: None,
            copy: None,
            elsewhere: false,
            specialty: Default::default(),
            then: Vec::new(),
            now: Default::default(),
            scribe: Default::default(),
            acts: true,
            queued: None,
            claim: None,
        }));
        let turns = &mut wb.ai.assistant.turns;
        turns.push(Turn::new(Role::User, question.to_owned(), None));
        turns.push(turn);
        said
    }

    fn asks(wb: &mut Workbench, at: usize, ask: Ask) -> Work {
        let run = wb.ai.assistant.turns[at * 2 + 1].run.as_mut().unwrap();
        run.pending = Some(ask);
        wb.works().remove(at)
    }

    fn run_this(command: &str) -> Ask {
        let copies = Copying::First {
            not_kept: Vec::new(),
            beyond: 0,
        };
        Ask::Command(command.into(), copies)
    }

    fn answer(work: &Work, number: u64, yes: bool) -> FromAfar {
        let work = work.id.clone();
        FromAfar::Answer { work, number, yes }
    }

    #[test]
    fn a_command_is_allowed_from_afar_once_and_only_while_it_is_asked() {
        let mut wb = Workbench::new(crate::Options::default());
        let said = agent(&mut wb, "Prices in cents\nand more");
        let other = agent(&mut wb, "Another one");
        let work = wb.works().remove(0);
        assert_eq!(
            (work.title.as_str(), work.project.as_str()),
            ("Prices in cents", "shop")
        );
        assert_eq!((work.state, work.stops), (WorkState::Runs, true));
        let work = asks(&mut wb, 0, run_this("cargo test"));
        let asked = work.asks.clone().unwrap();
        assert_eq!(
            (asked.to, asked.what.as_str(), asked.yes),
            (AsksTo::Run, "cargo test", true)
        );
        assert_eq!(work.state, WorkState::Asks);
        // Neither another number, nor another work, nor one that is not there.
        wb.heeds(answer(&work, asked.number + 1, true));
        let second = wb_second(&mut wb);
        wb.heeds(answer(&second, asked.number, true));
        assert!(said.try_recv().is_err() && other.try_recv().is_err());
        // It asks something else by then: the yes was not for that.
        let run = wb.ai.assistant.turns[1].run.as_mut().unwrap();
        run.pending = Some(run_this("rm -rf build"));
        wb.heeds(answer(&work, asked.number, true));
        assert!(said.try_recv().is_err());
        let work = wb.works().remove(0);
        let next = work.asks.clone().unwrap();
        assert!(next.number > asked.number);
        wb.heeds(answer(&work, next.number, true));
        assert_eq!(said.try_recv(), Ok(Approval::Once));
        wb.heeds(answer(&work, next.number, true));
        assert!(said.try_recv().is_err(), "once");
        // The same command asked again, before anything else was told, is
        // another question.
        let run = wb.ai.assistant.turns[1].run.as_mut().unwrap();
        run.pending = Some(run_this("rm -rf build"));
        let again = wb.works().remove(0).asks.unwrap();
        assert!(again.number > next.number);
        wb.ai.assistant.turns[1].run.as_mut().unwrap().pending = None;
        let again = asks(&mut wb, 0, run_this("rm -rf build"));
        assert!(again.asks.unwrap().number > next.number);
        assert!(other.try_recv().is_err());
    }

    fn wb_second(wb: &mut Workbench) -> Work {
        wb.works().remove(1)
    }

    #[test]
    fn what_could_be_lost_or_seen_is_allowed_here_only_and_refused_from_anywhere() {
        let mut wb = Workbench::new(crate::Options::default());
        let said = agent(&mut wb, "Clean");
        let delete = Ask::Touch {
            path: "notes.md".into(),
            delete: true,
            why: Why::Private,
        };
        let long = "x".repeat(MOST_WHOLE + 1);
        let token = format!("curl -H 'Authorization: Bearer ghp_{}'", "aB3".repeat(12));
        for (ask, to) in [
            (delete, AsksTo::Delete),
            (Ask::Read(".env".into()), AsksTo::Read),
            (Ask::File("package.json".into()), AsksTo::Change),
            (run_this(&long), AsksTo::Run),
            (
                Ask::Command("make clean".into(), Copying::Unknown),
                AsksTo::Run,
            ),
            (run_this(&token), AsksTo::Run),
        ] {
            let work = asks(&mut wb, 0, ask);
            let asked = work.asks.clone().unwrap();
            assert_eq!((asked.to, asked.yes), (to, false));
            assert!(!asked.what.contains("aB3aB3"), "a secret goes nowhere");
            // The server says yes all the same: it is not believed.
            wb.heeds(answer(&work, asked.number, true));
            assert!(said.try_recv().is_err());
            wb.heeds(answer(&work, asked.number, false));
            assert_eq!(said.try_recv(), Ok(Approval::Refused));
        }
    }

    #[test]
    fn an_agent_is_stopped_from_afar_and_what_it_did_is_read_there() {
        let mut wb = Workbench::new(crate::Options::default());
        let _said = agent(&mut wb, "One");
        let _other = agent(&mut wb, "Two");
        let work = wb.works().remove(0);
        wb.heeds(FromAfar::Stop {
            work: "w-99".into(),
        });
        wb.heeds(FromAfar::Stop {
            work: work.id.clone(),
        });
        let end = Instant::now() + Duration::from_secs(20);
        let over = |wb: &mut Workbench, at: usize| {
            let run = wb.ai.assistant.turns[at].run.as_mut().unwrap();
            run.updates.poll().is_some()
        };
        while !over(&mut wb, 1) {
            assert!(Instant::now() < end, "it goes on");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!over(&mut wb, 3), "the other one goes on");

        let changed = |path: &str, before: &str, after: &str| {
            let change = vyron_agent::Change {
                path: path.into(),
                before: Some(before.into()),
                proposed: Some(Proposed::Bytes(after.into())),
                ..Default::default()
            };
            vyron_panels::changes::file_change(std::path::Path::new("/nowhere"), change)
        };
        let run = wb.ai.assistant.turns[1].run.as_mut().unwrap();
        run.outcome = Some(Outcome::Done("**Done**.\nAll of it.".into()));
        run.files = vec![
            changed("src/cart.rs", "a\nb\n", "a\nc\n"),
            changed(".env", "KEY=one\n", "KEY=two\n"),
        ];
        let work = wb
            .works()
            .into_iter()
            .find(|one| one.title == "One")
            .unwrap();
        assert_eq!((work.state, work.said.as_str()), (WorkState::Done, "Done."));
        assert!(!work.stops);
        let lines: Vec<&str> = work.changes.iter().map(|c| c.lines.as_str()).collect();
        assert!(lines[0].contains("-b\n+c\n"), "{lines:?}");
        assert_eq!(lines[1], "", "nothing of a private file");
        assert_eq!((work.changes[0].added, work.changes[0].removed), (1, 1));
    }
}
