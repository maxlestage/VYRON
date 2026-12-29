//! The conversation with the assistant, found again at the next launch: one
//! for each project, kept in the data of VYRON on this computer. It is
//! written a moment after each message and each action of the agent, so that
//! a mission cut short by the end of VYRON is offered again.
//!
//! What is kept, and what is not, is in [`vyron_panels::talk`]. The window
//! that shows it holds its lock: another one on the same project starts with
//! an empty conversation, that is not kept.

use crate::ai::Turn;
use crate::view::Notice;
use crate::workbench::{RightView, Workbench};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};
use vyron_agent::Specialty;
use vyron_core::log::Level;
use vyron_core::safe_file::{self, Found, Held, How};
use vyron_panel::task::{Ended, Task};
use vyron_panels::talk::{End, Talk};
use vyron_panels::team::{Beside, State};

/// Only the person can read it. No copy before it: what is erased is.
const HOW: How = How {
    private: true,
    previous: false,
};

/// The least time between two writings.
const REST: Duration = Duration::from_secs(1);

/// How long a conversation nobody opened again is kept.
const KEPT_FOR: Duration = Duration::from_secs(90 * 24 * 3600);

/// The file of a conversation, whose lock is held.
struct Place {
    file: PathBuf,
    /// None on a disk without locks.
    held: Option<Held>,
    /// The number of the last writing done: one made in the background never
    /// undoes a newer one.
    done: Arc<Mutex<u64>>,
}

impl Drop for Place {
    fn drop(&mut self) {
        self.held = None;
        if !self.file.exists() {
            let _ = std::fs::remove_file(self.file.with_extension("lock"));
        }
    }
}

/// What came of reading a conversation.
enum Opened {
    /// Its file, what it says, and where a damaged one was set aside.
    Kept(Place, Talk, Option<PathBuf>),
    /// A newer VYRON wrote it: it is left as it is.
    Newer(PathBuf),
    /// It is not to be written: another window has it, or it cannot be read.
    Left,
}

/// What this window keeps of the conversations.
#[derive(Default)]
pub(crate) struct Talks {
    /// The project whose conversation is shown.
    of: Option<PathBuf>,
    /// It is being read.
    reading: Option<Task<Opened>>,
    /// Where it is kept; none when it is not.
    place: Option<Place>,
    /// What was last written (see [`signature`]).
    written: u64,
    /// The number of the last writing asked for.
    number: u64,
    /// The writing under way.
    writing: Option<Task<std::io::Result<()>>>,
    /// The person started again before it was read: it is not shown.
    unwanted: bool,
    /// When it was asked for.
    asked: Option<Instant>,
    /// The conversations of the projects left since the launch, as they were:
    /// what the agent changed there can still be undone. With each, whether
    /// what is on the disk was read before, and is there.
    left: HashMap<PathBuf, (bool, Vec<Turn>, Vec<Beside>)>,
    /// What is shown was found in `left`, all of it.
    whole: bool,
    /// The agent was at work, or waited, when another project was opened: its
    /// last words stay until the person says something there.
    stays: bool,
}

/// What tells whether there is something new to keep.
fn signature<'a>(turns: impl IntoIterator<Item = &'a Turn>) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for turn in turns {
        (turn.role == vyron_ai::Role::User).hash(&mut h);
        turn.text.len().hash(&mut h);
        turn.private.len().hash(&mut h);
        if let Some(run) = &turn.run {
            let last = run.steps.last();
            let over = matches!(last, Some(crate::agent::Step::Act(_, Some(_), _)));
            (run.steps.len(), over, run.touched.len()).hash(&mut h);
            run.outcome.is_some().hash(&mut h);
        }
        let mission = turn.past.as_ref().and_then(|p| p.mission.as_ref());
        mission.map(|m| m.end == End::Interrupted).hash(&mut h);
    }
    h.finish()
}

/// Writes it, unless a newer writing is done; erased, there is no file.
fn write(file: &Path, done: &Mutex<u64>, number: u64, talk: &Talk) -> std::io::Result<()> {
    let mut done = done.lock().unwrap_or_else(|e| e.into_inner());
    if *done > number {
        return Ok(());
    }
    if talk.is_empty() {
        erase(file)?;
    } else {
        let bytes = serde_json::to_vec(talk).map_err(std::io::Error::other)?;
        safe_file::write(file, &bytes, HOW, |_| false)?;
    }
    *done = number;
    Ok(())
}

/// Erases a conversation, and what was set aside of it, damaged.
fn erase(file: &Path) -> std::io::Result<()> {
    while let Some(aside) = safe_file::last_aside(file) {
        std::fs::remove_file(aside)?;
    }
    match std::fs::remove_file(file) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Erases the conversations nobody opened for long.
fn forget_old(folder: &Path) {
    let limit = SystemTime::now() - KEPT_FOR;
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let file = entry.path();
        let when = entry.metadata().and_then(|m| m.modified());
        if file.extension().is_some_and(|e| e == "json")
            && when.is_ok_and(|when| when < limit)
            && let Ok(held) = Held::lock(&file, Duration::ZERO)
            && erase(&file).is_ok()
        {
            drop(held);
            let _ = std::fs::remove_file(file.with_extension("lock"));
        }
    }
}

/// Takes the file of a conversation and reads it.
fn read(file: PathBuf) -> Opened {
    if let Some(folder) = file.parent()
        && let Err(e) = std::fs::create_dir_all(folder)
    {
        tracing::warn!("could not make {}: {e}", folder.display());
        return Opened::Left;
    }
    let held = match Held::lock(&file, Duration::ZERO) {
        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
            tracing::debug!("the conversation of this project is in another window");
            return Opened::Left;
        }
        held => held.ok(),
    };
    let (talk, aside) = match safe_file::read(&file, HOW, Talk::read) {
        Found::Missing => (Talk::default(), None),
        Found::Damaged(Some(aside)) => (Talk::default(), Some(aside)),
        Found::Good(talk) | Found::Previous(talk) => (talk, None),
        Found::Newer => return Opened::Newer(file),
        Found::Damaged(None) => return Opened::Left,
        Found::Unreadable(e) => {
            tracing::warn!("could not read {}: {e}", file.display());
            return Opened::Left;
        }
    };
    let done = Arc::default();
    Opened::Kept(Place { file, held, done }, talk, aside)
}

impl Workbench {
    /// The messages said in the project whose conversation is kept, but for
    /// an answer being written.
    fn talk_turns(&self) -> impl Iterator<Item = &Turn> {
        let turns = &self.ai.assistant.turns;
        let whole = turns.len() - usize::from(self.ai.assistant.answering.is_some());
        let of = self.ai.talks.of.clone();
        let ours = move |turn: &&Turn| of.is_some() && turn.project == of;
        turns[..whole.min(turns.len())].iter().filter(ours)
    }

    /// The same, with those of the other agents.
    fn talk_all(&self) -> impl Iterator<Item = &Turn> {
        let beside = self.ai.assistant.beside.iter().flat_map(|b| &b.turns);
        self.talk_turns().chain(beside)
    }

    /// Follows the conversation: that of the project open is shown, and kept
    /// as it goes.
    pub(crate) fn talk_poll(&mut self) {
        self.talk_follow(false);
        self.talk_read();
        if let Some(writing) = &mut self.ai.talks.writing {
            let Some(ended) = writing.poll() else {
                return;
            };
            self.ai.talks.writing = None;
            if let Ended::Done(Err(e)) = ended {
                self.talk_unsaved(&e);
            }
        }
        if self.ai.talks.place.is_none() || signature(self.talk_all()) == self.ai.talks.written {
            return;
        }
        let since = self.ai.talks.asked.map(|asked| asked.elapsed());
        if let Some(rest) = since.and_then(|since| REST.checked_sub(since)) {
            if let Some(ctx) = self.repaint.get() {
                ctx.request_repaint_after(rest);
            }
            return;
        }
        let Some((file, done, number, mut talk, mut known)) = self.talk_to_write() else {
            return;
        };
        self.ai.talks.asked = Some(Instant::now());
        let work = Task::spawn("vyron-conversation", &self.repaint, move |_| {
            talk.hide(&mut known);
            write(&file, &done, number, &talk)
        });
        self.ai.talks.writing = Some(work);
    }

    /// What is to be written now, and where.
    #[allow(clippy::type_complexity)]
    fn talk_to_write(
        &mut self,
    ) -> Option<(
        PathBuf,
        Arc<Mutex<u64>>,
        u64,
        Talk,
        vyron_security::veil::Known,
    )> {
        let root = self.ai.talks.of.clone()?;
        let written = signature(self.talk_all());
        let mut known = self.ai.assistant.known.clone();
        let talk = if self.config.settings.ai.keep_conversations {
            let t = self.strings();
            let mut talk = Talk::of(self.talk_turns(), &root, t);
            for beside in &self.ai.assistant.beside {
                known.merge(&beside.known);
                talk.beside.push(Talk::of(&beside.turns, &root, t).said);
            }
            talk.beside.retain(|said| !said.is_empty());
            talk
        } else {
            Talk::default()
        };
        let place = self.ai.talks.place.as_ref()?;
        let (file, done) = (place.file.clone(), place.done.clone());
        self.ai.talks.written = written;
        self.ai.talks.number += 1;
        Some((file, done, self.ai.talks.number, talk, known))
    }

    /// Writes what is not written yet, now: the project is left, or the
    /// window closes.
    pub(crate) fn talk_keep(&mut self) {
        if signature(self.talk_all()) == self.ai.talks.written && self.ai.talks.writing.is_none() {
            return;
        }
        if let Some((file, done, number, mut talk, mut known)) = self.talk_to_write() {
            talk.hide(&mut known);
            if let Err(e) = write(&file, &done, number, &talk) {
                self.talk_unsaved(&e);
            }
        }
        self.ai.talks.writing = None;
    }

    /// The window closes: it is written, and left to the next one.
    pub(crate) fn talk_close(&mut self) {
        self.talk_keep();
        self.ai.talks = Talks::default();
    }

    fn talk_unsaved(&mut self, e: &std::io::Error) {
        tracing::warn!("could not keep the conversation: {e}");
        let t = self.strings();
        self.say(Level::Warn, t.talk_unsaved.to_owned());
        // Not tried again and again: the next message is.
        self.ai.talks.place = None;
    }

    /// Another project is open: its conversation takes the place of the one
    /// before, once nothing is at work in it, nor waits for the person; what
    /// was at work stays until something is `said` in the other one.
    fn talk_follow(&mut self, said: bool) {
        let Some(root) = self.open_root() else {
            return;
        };
        if self.ai.talks.of.as_ref() == Some(&root) {
            self.ai.talks.stays = false;
            return;
        }
        let assistant = &self.ai.assistant;
        let at_work =
            assistant.is_answering() || assistant.any_agent_running() || self.agent_writes();
        let waits = |turn: &Turn| {
            let own = turn.run.as_deref().map_or(0, |run| run.at_stake());
            own + turn.external.as_deref().map_or(0, |run| run.at_stake()) > 0
        };
        if at_work || self.ai.assistant.all_turns().any(waits) {
            self.ai.talks.stays = true;
            return;
        }
        if self.ai.talks.stays && !said {
            return;
        }
        self.ai.talks.stays = false;
        self.talk_keep();
        let talks = &mut self.ai.talks;
        let before = talks.of.replace(root.clone());
        talks.place = None;
        talks.asked = None;
        talks.unwanted = false;
        // What was said with no project open, or here, stays.
        let turns = std::mem::take(&mut self.ai.assistant.turns);
        let (gone, here): (Vec<_>, Vec<_>) = turns
            .into_iter()
            .partition(|turn| turn.project.is_some() && turn.project.as_ref() == before.as_ref());
        let assistant = &mut self.ai.assistant;
        let beside = std::mem::take(&mut assistant.beside);
        if let Some(before) = before
            && !(gone.is_empty() && beside.is_empty())
        {
            let whole = talks.reading.is_none();
            talks.left.insert(before, (whole, gone, beside));
        }
        let (whole, mut shown, beside) = talks.left.remove(&root).unwrap_or_default();
        self.ai.assistant.beside = beside;
        self.ai.assistant.shown = self.ai.assistant.next_id();
        talks.whole = whole;
        shown.extend(here);
        self.ai.assistant.turns = shown;
        self.ai.assistant.to_end = true;
        self.ai.talks.written = signature([]);
        let Some(folder) = self.paths.as_ref().map(|p| p.conversations.clone()) else {
            return;
        };
        let project = self.identity_now(&root);
        let work = Task::spawn("vyron-conversation", &self.repaint, move |_| {
            let Some(project) = project.wait() else {
                return Opened::Left;
            };
            forget_old(&folder);
            read(project.file(&folder, ".json"))
        });
        self.ai.talks.reading = Some(work);
    }

    /// Takes the conversation read: it comes before what was said since.
    fn talk_read(&mut self) {
        let talks = &mut self.ai.talks;
        let Some(ended) = talks.reading.as_mut().and_then(Task::poll) else {
            return;
        };
        talks.reading = None;
        let unwanted = std::mem::take(&mut talks.unwanted);
        let (place, mut talk, aside) = match ended {
            Ended::Done(Opened::Kept(place, talk, aside)) => (place, talk, aside),
            Ended::Done(Opened::Newer(file)) => return self.tell_newer(&file),
            _ => return,
        };
        let Some(root) = talks.of.clone() else {
            return;
        };
        talks.place = Some(place);
        if let Some(aside) = aside {
            let t = self.strings();
            self.notice(Notice::with(t.talk_lost, aside));
        }
        // Left and found again since the launch: it is there already.
        let there = self.ai.talks.whole;
        if !self.config.settings.ai.keep_conversations || there {
            // Written again, or erased.
            self.ai.talks.written = 0;
            return;
        }
        if unwanted {
            // The person started again from nothing: those beside stay.
            talk.said.clear();
        }
        for said in std::mem::take(&mut talk.beside) {
            let assistant = &mut self.ai.assistant;
            let id = assistant.next_id();
            let of = Talk {
                said,
                ..Talk::default()
            };
            assistant.beside.push(Beside {
                id,
                turns: of.turns(&root),
                known: Default::default(),
            });
        }
        // The one shown comes last in the list.
        self.ai.assistant.shown = self.ai.assistant.next_id();
        let turns = &mut self.ai.assistant.turns;
        let since = std::mem::take(turns);
        turns.extend(talk.turns(&root));
        let written = signature(self.talk_all());
        self.ai.talks.written = if unwanted { 0 } else { written };
        let cut = |turns: &[Turn]| State::of(turns) == State::Interrupted;
        let assistant = &self.ai.assistant;
        let beside = assistant.beside.iter().any(|b| cut(&b.turns));
        let interrupted = beside || cut(&assistant.turns);
        self.ai.assistant.turns.extend(since);
        self.ai.assistant.to_end = true;
        if interrupted {
            self.layout.right = RightView::Ai;
            if !self.config.settings.layout.right_sidebar {
                self.change_settings(|s| s.layout.right_sidebar = true);
            }
            let t = self.strings();
            self.say(Level::Info, t.talk_waits.to_owned());
        }
    }

    /// Something is about to be said in the project open: its conversation is
    /// the one shown.
    pub(crate) fn talk_here(&mut self) {
        self.talk_follow(true);
        // Whatever the person was reading: what they ask is under it.
        self.ai.assistant.to_end = true;
    }

    /// The person starts again from nothing: what was kept is erased, that
    /// of now and not a moment later.
    pub(crate) fn talk_erase(&mut self) {
        self.ai.talks.unwanted = self.ai.talks.reading.is_some();
        if self.ai.assistant.turns.is_empty() {
            self.talk_keep();
        }
    }

    /// The mission the person looks at, interrupted by the end of VYRON.
    fn talk_interrupted(&mut self) -> Option<&mut vyron_panels::talk::Mission> {
        let past = self.ai.assistant.turns.last_mut()?.past.as_mut()?;
        let mission = past.mission.as_mut()?;
        (mission.end == End::Interrupted).then_some(mission)
    }

    /// The person gives it up.
    pub(crate) fn talk_give_up(&mut self) {
        if let Some(mission) = self.talk_interrupted() {
            mission.end = End::Stopped;
        }
    }

    /// The person resumes it: the same task, with what was done of it.
    pub(crate) fn talk_resume(&mut self) {
        if self.ai.assistant.is_answering() {
            return;
        }
        let Some(mission) = self.talk_interrupted().cloned() else {
            return;
        };
        let turns = &self.ai.assistant.turns;
        let place = turns.len() - 1;
        let asked = |turn: &&Turn| turn.role == vyron_ai::Role::User;
        let Some(request) = turns.iter().rev().find(asked).map(|t| t.text.clone()) else {
            return;
        };
        let before = crate::agent::Before {
            brief: mission.brief(),
            spent: mission.spent.into(),
        };
        // The same agent: one this VYRON does not know only reads.
        self.ai.assistant.specialty = match mission.specialty.as_str() {
            "" => Specialty::General,
            id => Specialty::from_id(id).unwrap_or(Specialty::Review),
        };
        // One of them it does not know is left out: nobody does its work.
        let then = mission.then.iter().filter_map(|id| Specialty::from_id(id));
        self.ai.assistant.then = then.collect();
        self.start_mission(request, None, Vec::new(), Some(before));
        // It did not start, its model having no key for one: it still waits.
        if self.ai.assistant.agent_running()
            && let Some(past) = &mut self.ai.assistant.turns[place].past
            && let Some(mission) = &mut past.mission
        {
            mission.end = End::Stopped;
        }
    }
}
