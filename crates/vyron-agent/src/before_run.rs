//! Before a command of the agent runs: the files Git cannot give back are
//! copied, and the person says yes knowing what is not. No command runs
//! while something has no copy that the person was not told. It then waits
//! until nothing else runs in the project.

use crate::mission::{self, Limit, Person};
use crate::tools::{ToLose, Workspace, is_built};
use crate::{Allowed, Approval, Update, rule};
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use vyron_core::process::{Turn, Who};
use vyron_filesystem::copies::{Missed, NotKept};

/// The longest a command waits for its turn: a server that is measured never
/// ends, and it then starts beside it.
const TURN: Duration = Duration::from_secs(300);

/// What is said of the copies when a command is asked about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Copying {
    /// The files are copied first, but for these.
    First {
        /// Folders, with a `/` at their end, and files too large: the data
        /// of the person before what a build makes again.
        not_kept: Vec<String>,
        /// How many more files are not copied: too many, or too large.
        beyond: usize,
    },
    /// After a yes: these could not be copied.
    Failed {
        /// The files.
        files: Vec<String>,
        /// Why, for the first of them.
        why: NotKept,
    },
    /// No copy can be kept.
    Unknown,
    /// It runs in a copy of the project: there is nothing to keep.
    Aside,
    /// The same, behind the wall of the system: it reads and changes nothing
    /// else.
    Walled {
        /// It has the network of the computer.
        online: bool,
    },
}

impl Copying {
    fn of(found: &ToLose, asked: &Asked) -> Copying {
        if let Some(online) = asked.walled.filter(|_| found.in_copy) {
            return Copying::Walled { online };
        }
        if found.in_copy {
            return Copying::Aside;
        }
        if found.unknown {
            return Copying::Unknown;
        }
        Copying::First {
            not_kept: found.names(),
            beyond: found.beyond,
        }
    }

    /// Whether everything is copied.
    pub fn is_whole(&self) -> bool {
        match self {
            Copying::First { not_kept, beyond } => not_kept.is_empty() && *beyond == 0,
            Copying::Aside | Copying::Walled { .. } => true,
            Copying::Failed { .. } | Copying::Unknown => false,
        }
    }
}

/// What is about to start, and how the person is asked about it.
pub(crate) struct Asked<'a> {
    /// What they allow, for the next time.
    pub key: String,
    /// It is behind the wall, with the network or not; `None` when nothing is
    /// around it.
    pub walled: Option<bool>,
    /// The question.
    pub question: &'a dyn Fn(Copying) -> Update,
    /// What the model is told when they refuse.
    pub refused: &'a str,
}

impl Asked<'_> {
    /// What « always » is for: with the network is something else.
    fn key(&self) -> (String, bool) {
        (self.key.clone(), self.walled == Some(true))
    }
}

/// What the person knew had no copy when they said yes.
#[derive(Debug, Clone, Default)]
pub(crate) struct Accepted {
    named: BTreeSet<String>,
    beyond: bool,
    unknown: bool,
    /// The files whose copy failed, and why.
    failed: Vec<(String, NotKept)>,
}

impl Accepted {
    /// Whether nothing new is without a copy. What a build makes again never
    /// makes a question come back.
    fn covers(&self, found: &ToLose) -> bool {
        (self.unknown || !found.unknown)
            && (self.beyond || found.beyond == 0)
            && (found.named.iter()).all(|n| is_built(n) || self.named.contains(n))
    }

    fn add(&mut self, found: &ToLose) {
        self.named.extend(found.named.iter().cloned());
        self.beyond |= found.beyond > 0;
        self.unknown |= found.unknown;
    }
}

/// Copies what a command could lose, or the tool of a server: a program like
/// another. Asks the person whether it runs,
/// unless they always allowed it and nothing new is without a copy. Then
/// waits for its turn, to be kept until the command ends. When one more
/// command is too many, they are asked that first. What they always allow
/// without the network is asked again with it.
pub(crate) fn allowed(
    ws: &Workspace,
    this: &Asked,
    person: &Person,
    cancel: &AtomicBool,
    always: &mut Allowed,
    send: &mut impl FnMut(Update),
) -> Result<Turn, String> {
    if !always.meter.has_room(Limit::Commands, person, cancel, send) {
        return Err(mission::ENDED.into());
    }
    let key = this.key();
    let mut known = always.commands.get(&key).cloned();
    // Told by the steps of the mission, and reviewed with its copy.
    let enclosed = ws.is_copy() && this.walled == Some(false);
    if known.is_none() && rule::may_go_alone(ws.level(), enclosed) {
        known = Some(Accepted::default());
    }
    let asked = known.is_none();
    // The files whose copy failed, and that the person gives up.
    let mut lost: BTreeSet<String> = BTreeSet::new();
    let mut failing = Vec::new();
    let mut found = ws.to_lose(cancel);
    let mut turn = None;
    let missed = loop {
        // Told first what is known not to be copied, then what could not be.
        let question = match &known {
            Some(known) if rule::may_go_on(known.covers(&found)) => {
                // Before the copies: what it waits for may write, and the
                // person too.
                if turn.is_none() {
                    let its = in_turn(ws, cancel, always, send)?;
                    let waited = its.waited.is_some();
                    turn = Some(its);
                    if waited {
                        found = ws.to_lose(cancel);
                        continue;
                    }
                }
                let missed = if found.unknown || found.in_copy {
                    Missed::default()
                } else {
                    ws.copies().before_command(&found.keep, cancel)
                };
                // Told already, for the same reason, and the person always
                // allows this command: there is nothing new to say.
                let told = |m: &(String, NotKept)| lost.contains(&m.0) || known.failed.contains(m);
                let new = missed.0.iter().filter(|m| !told(m)).cloned();
                let (files, whys): (Vec<_>, Vec<_>) = new.unzip();
                let Some(why) = whys.into_iter().next() else {
                    break missed;
                };
                failing = missed.0;
                Copying::Failed { files, why }
            }
            _ => Copying::of(&found, this),
        };
        if cancel.load(Ordering::Relaxed) {
            return Err("Stopped.".into());
        }
        // Nothing runs while the person thinks.
        turn = None;
        send((this.question)(question.clone()));
        let answer = match person.answer(cancel, Some(&always.permit)) {
            Some(Approval::Refused) => {
                return Err(this.refused.to_owned());
            }
            None => {
                always.may_start(send)?;
                return Err("Stopped.".into());
            }
            Some(answer) => answer,
        };
        match question {
            // There is no « always » here. Under one that was said before, the
            // same failure is not asked about at each command.
            Copying::Failed { files, .. } => {
                lost.extend(files);
                if let Some(known) = &mut known {
                    known.failed = std::mem::take(&mut failing);
                    if let Some(kept) = always.commands.get_mut(&key) {
                        kept.clone_from(known);
                    }
                }
            }
            _ => {
                let known = known.get_or_insert_default();
                known.add(&found);
                if answer == Approval::Always {
                    always.commands.insert(key.clone(), known.clone());
                }
            }
        }
        // The answer may have taken an hour.
        found = ws.to_lose(cancel);
    };
    if cancel.load(Ordering::Relaxed) {
        return Err("Stopped.".into());
    }
    let mut copies = Copying::of(&found, this);
    if let Copying::First { not_kept, .. } = &mut copies {
        not_kept.splice(..0, missed.0.into_iter().map(|(file, _)| file));
    }
    if !asked && !copies.is_whole() {
        send(Update::NotCopied(copies));
    }
    turn.ok_or_else(|| "Stopped.".into())
}

/// Waits until nothing VYRON started runs in the project any more, and says
/// for whom. Stopping the agent, or leaving the folder, ends the wait.
fn in_turn(
    ws: &Workspace,
    cancel: &AtomicBool,
    always: &mut Allowed,
    send: &mut impl FnMut(Update),
) -> Result<Turn, String> {
    let permit = always.permit.clone();
    let goes_on = || !cancel.load(Ordering::Relaxed) && permit.may_run();
    let mut waits = |who| send(Update::Waits(Some(who)));
    let turn = (ws.runs()).in_turn(Who::Agent, ws.root(), TURN, &goes_on, &mut waits);
    match turn {
        Some(turn) => {
            if turn.waited.is_some() {
                send(Update::Waits(None));
            }
            Ok(turn)
        }
        None => {
            always.may_start(send)?;
            Err("Stopped.".into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(named: &[&str], beyond: usize) -> ToLose {
        ToLose {
            named: named.iter().map(|n| n.to_string()).collect(),
            beyond,
            ..ToLose::default()
        }
    }

    #[test]
    fn a_yes_holds_until_something_new_has_no_copy() {
        let mut yes = Accepted::default();
        yes.add(&found(&["config/"], 0));
        assert!(yes.covers(&found(&["config/"], 0)));
        assert!(yes.covers(&found(&[], 0)));
        // Made by the command itself, and again by the next one.
        assert!(yes.covers(&found(&["config/", "target/", "a/node_modules/"], 0)));
        assert!(!yes.covers(&found(&["config/", "data/"], 0)));
        assert!(!yes.covers(&found(&[], 3)));
        yes.add(&found(&[], 1));
        assert!(yes.covers(&found(&[], 3)));
        let nowhere = ToLose {
            unknown: true,
            ..ToLose::default()
        };
        assert!(!yes.covers(&nowhere));
        yes.add(&nowhere);
        assert!(yes.covers(&nowhere));
    }
}
