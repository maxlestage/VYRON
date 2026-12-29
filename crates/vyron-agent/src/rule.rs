//! What the agents ask the [one rule](vyron_platform_core::permission), in
//! its own words.

use vyron_platform_core::permission::{
    Actor, Answer, Lock, Place, Why, decide, decide_at, held_back, refusal,
};
pub use vyron_platform_core::permission::{Autonomy, Specialty};
pub(crate) use vyron_platform_core::permission::{Backup, Kind, Target, Wish};

/// How far a mission goes, as the person chose before it started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reach {
    /// What it does by itself.
    pub level: Autonomy,
    /// The folders whose files it may change, relative to the root of the
    /// project with `/`. Empty: all of the project.
    pub folders: Vec<String>,
    /// What it is there for.
    pub specialty: Specialty,
}

impl Reach {
    /// This level, in the whole project.
    pub fn at(level: Autonomy) -> Reach {
        Reach {
            level,
            folders: Vec::new(),
            specialty: Specialty::General,
        }
    }

    /// This agent, as far as it goes by itself.
    pub fn of(specialty: Specialty) -> Reach {
        Reach {
            specialty,
            ..Reach::at(specialty.most())
        }
    }

    /// The same, no further than what its agent is there for. One that
    /// writes tests only acts in a copy: a command could change the rest of
    /// the project, that never comes back from there.
    pub(crate) fn kept_to_its_work(mut self, in_copy: bool) -> Reach {
        let most = match self.specialty {
            Specialty::Tests if !in_copy => Autonomy::Propose,
            specialty => specialty.most(),
        };
        self.level = self.level.min(most);
        self
    }
}

/// What a mission says of a file.
#[derive(Debug, Clone, Copy)]
pub(crate) struct InMission {
    /// It is in the folders the person gave.
    pub given: bool,
    /// What it is, for an agent that changes one kind of them.
    pub kind: Kind,
}

/// Why the mission keeps an agent from this, for the model.
pub(crate) fn kept_from(reach: &Reach, file: InMission, wish: &Wish) -> Result<(), String> {
    let level = held_back(reach.level, file.given, wish);
    let Some(why) = level.or_else(|| reach.specialty.held_back(file.kind, wish)) else {
        return Ok(());
    };
    let folders = reach.folders.join(", ");
    Err(match why {
        Why::Advice => "This mission only reads and advises: no file changes and nothing runs, whatever you try. Finish, and say what you would change or run.".into(),
        Why::NotGiven => format!(
            "This file is not in the folders the person gave this mission ({folders}): it stays as it is. Do not try another way: go on without it, or finish and say why it should change."
        ),
        Why::NotATest => "You only write tests here: this file is not one of tests, and it stays as it is, whatever you try. A file of tests is in a folder of tests, or has the name of one, as the project does. If the code has to change for a test to pass, leave the test as it should be, and say so when you finish.".into(),
        Why::NotADocument => "You only write documents here: this file is not one, and it stays as it is, whatever you try. A document is a file of Markdown or of a format like it, a README, or a text in a folder of docs. If the code has to change for a document to be true, write what is true today, and say so when you finish.".into(),
        Why::NotOfARelease => "You only prepare a version here: this file stays as it is, whatever you try. A version changes the changelog and the other documents, the files that say its number, and those a tool writes from them. If something else has to change first, say so when you finish.".into(),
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

/// Whether a file may be touched at all: `protected` when it is read-only, on
/// the disk or by the settings of the person, which are answered the same.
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

/// Whether a command starts without a question, in the copy of a mission that
/// goes on alone: `enclosed` behind the wall, without the network.
pub(crate) fn may_go_alone(level: Autonomy, enclosed: bool) -> bool {
    let wish = Wish::Run {
        trusted: true,
        late: false,
        at_risk: false,
        enclosed,
    };
    decide_at(level, true, Actor::Agent, &wish, &[]) == Answer::Allowed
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
        enclosed: false,
    }
}
