//! What the agents ask the [one rule](vyron_platform_core::permission), in
//! its own words.

pub use vyron_platform_core::permission::Autonomy;
use vyron_platform_core::permission::{
    Actor, Answer, Lock, Place, Why, decide, held_back, refusal,
};
pub(crate) use vyron_platform_core::permission::{Backup, Target, Wish};

/// How far a mission goes, as the person chose before it started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reach {
    /// What it does by itself.
    pub level: Autonomy,
    /// The folders whose files it may change, relative to the root of the
    /// project with `/`. Empty: all of the project.
    pub folders: Vec<String>,
}

impl Reach {
    /// This level, in the whole project.
    pub fn at(level: Autonomy) -> Reach {
        Reach {
            level,
            folders: Vec::new(),
        }
    }
}

/// Why the mission keeps an agent from this, for the model. `given`: the
/// file is in the folders of the mission.
pub(crate) fn kept_from(reach: &Reach, given: bool, wish: &Wish) -> Result<(), String> {
    let Some(why) = held_back(reach.level, given, wish) else {
        return Ok(());
    };
    let folders = reach.folders.join(", ");
    Err(match why {
        Why::Advice => "This mission only reads and advises: no file changes and nothing runs, whatever you try. Finish, and say what you would change or run.".into(),
        Why::NotGiven => format!(
            "This file is not in the folders the person gave this mission ({folders}): it stays as it is. Do not try another way: go on without it, or finish and say why it should change."
        ),
        _ => "Nothing runs here: the person reviews your changes before they are written, so the disk does not have them yet. Finish, and say what to run or test once they are written.".into(),
    })
}

/// A file of the project, with nothing against it: the paths that lead out,
/// and the files that are only online, were refused before.
pub(crate) fn here() -> Target {
    Target {
        place: Place::Project,
        lock: Lock::Free,
        private: false,
        runs_code: false,
    }
}

/// Whether the person is asked before this.
pub(crate) fn asks(wish: &Wish) -> bool {
    decide(Actor::Agent, wish, &[]) != Answer::Allowed
}

/// Whether a file may be read, and sent to the model, without a question.
pub(crate) fn may_read(private: bool) -> bool {
    !asks(&Wish::Read {
        place: Place::Project,
        private,
    })
}

/// Whether a file may be touched at all: `protected` when it is read-only on
/// the disk.
pub(crate) fn may_touch(protected: bool) -> bool {
    let lock = match protected {
        true => Lock::Disk,
        false => Lock::Free,
    };
    let target = Target { lock, ..here() };
    refusal(Actor::Agent, &Wish::Write(target, Backup::Later)).is_none()
}

/// Whether a program may start at all, once the person says yes to it.
pub(crate) fn may_start(trusted: bool) -> bool {
    refusal(Actor::Agent, &run(trusted, false, false)).is_none()
}

/// A program the agent would start, with nothing else against it.
pub(crate) fn a_run() -> Wish {
    run(true, false, false)
}

/// Whether an accepted change is written though what it replaces could not be
/// copied: `sure` once the person said so.
pub(crate) fn may_replace(sure: bool) -> bool {
    let agreed: &[Why] = if sure { &[Why::NoCopy] } else { &[] };
    let wish = Wish::Write(here(), Backup::None);
    decide(Actor::External, &wish, agreed) == Answer::Allowed
}

/// Whether an external agent changes a file without a question: in its copy,
/// what it does is reviewed.
pub(crate) fn may_propose(in_copy: bool) -> bool {
    let place = match in_copy {
        true => Place::Project,
        false => Place::Outside,
    };
    let target = Target { place, ..here() };
    decide(Actor::External, &Wish::Write(target, Backup::Reviewed), &[]) == Answer::Allowed
}

/// Whether a command the person said yes to starts: not while something it
/// can change has no copy that they were not told of.
pub(crate) fn may_go_on(told_of_all: bool) -> bool {
    let wish = run(true, false, !told_of_all);
    decide(Actor::Agent, &wish, &[Why::Command]) == Answer::Allowed
}

fn run(trusted: bool, late: bool, at_risk: bool) -> Wish {
    Wish::Run {
        trusted,
        late,
        at_risk,
    }
}
