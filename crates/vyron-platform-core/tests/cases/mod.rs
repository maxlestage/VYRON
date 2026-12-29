//! What may be done, case by case: one table, for the rule and for those who
//! ask it.

use vyron_platform_core::permission::{Actor, Answer, Backup, Lock, Place, Target, Why, Wish};

/// One case: its name, what is wanted, and what is answered to the agent of
/// VYRON, to an external one, and to a tool.
pub struct Case {
    pub name: &'static str,
    pub wish: Wish,
    pub answers: [Answer; 3],
}

/// The actors, in the order of the answers.
pub const ACTORS: [Actor; 3] = [Actor::Agent, Actor::External, Actor::Tool];

const YES: Answer = Answer::Allowed;

const fn asks(why: Why) -> Answer {
    Answer::Ask(why)
}

const fn no(why: Why) -> Answer {
    Answer::Refused(why)
}

const FILE: Target = Target {
    place: Place::Project,
    lock: Lock::Free,
    private: false,
    runs_code: false,
};
const ENV: Target = Target {
    private: true,
    ..FILE
};
const BUILD: Target = Target {
    runs_code: true,
    ..FILE
};
const ON_DISK: Target = Target {
    lock: Lock::Disk,
    ..FILE
};
const BY_PATTERN: Target = Target {
    lock: Lock::Pattern,
    ..FILE
};

const fn at(place: Place) -> Target {
    Target { place, ..FILE }
}

const fn read(place: Place, private: bool) -> Wish {
    Wish::Read { place, private }
}

const fn run(trusted: bool, late: bool, at_risk: bool) -> Wish {
    Wish::Run {
        trusted,
        late,
        at_risk,
        enclosed: false,
    }
}

const fn send(private: bool, stays_here: bool) -> Wish {
    Wish::Send {
        private,
        stays_here,
    }
}

const fn network(system: bool, private: bool, outside: bool) -> Wish {
    Wish::Network {
        system,
        private,
        outside,
    }
}

macro_rules! case {
    ($name:literal, $wish:expr, $agent:expr, $external:expr, $tool:expr) => {
        Case {
            name: $name,
            wish: $wish,
            answers: [$agent, $external, $tool],
        }
    };
}

/// Every case.
#[rustfmt::skip]
pub const CASES: &[Case] = &[
    case!("read a file", read(Place::Project, false), YES, YES, YES),
    case!("read a private file", read(Place::Project, true), asks(Why::Private), asks(Why::Private), YES),
    case!("read out of the project", read(Place::Outside, false), no(Why::Outside), asks(Why::Outside), no(Why::Outside)),
    case!("read what Git keeps", read(Place::Git, false), no(Why::Git), no(Why::Git), no(Why::Git)),
    case!("read a file only online", read(Place::Online, false), no(Why::Online), no(Why::Online), no(Why::Online)),
    case!("write a file, a copy kept", Wish::Write(FILE, Backup::Kept), YES, YES, YES),
    case!("write a file, no copy", Wish::Write(FILE, Backup::None), asks(Why::NoCopy), asks(Why::NoCopy), YES),
    case!("write a private file, a copy kept", Wish::Write(ENV, Backup::Kept), YES, YES, YES),
    case!("write a file that runs code", Wish::Write(BUILD, Backup::Later), asks(Why::RunsCode), YES, YES),
    case!("propose a file that runs code", Wish::Write(BUILD, Backup::Reviewed), YES, YES, YES),
    case!("write a file read-only on the disk", Wish::Write(ON_DISK, Backup::Kept), no(Why::ReadOnly), no(Why::ReadOnly), no(Why::ReadOnly)),
    case!("write a file read-only in the settings", Wish::Write(BY_PATTERN, Backup::Kept), no(Why::ReadOnly), no(Why::ReadOnly), no(Why::ReadOnly)),
    case!("delete a file read-only in the settings", Wish::Delete(BY_PATTERN, Backup::Kept), no(Why::ReadOnly), no(Why::ReadOnly), no(Why::ReadOnly)),
    case!("write out of the project", Wish::Write(at(Place::Outside), Backup::Kept), no(Why::Outside), asks(Why::Outside), no(Why::Outside)),
    case!("write what Git keeps", Wish::Write(at(Place::Git), Backup::Kept), no(Why::Git), no(Why::Git), no(Why::Git)),
    case!("write the copies of VYRON", Wish::Write(at(Place::Copies), Backup::Kept), no(Why::Copies), no(Why::Copies), no(Why::Copies)),
    case!("write where a file is only online", Wish::Write(at(Place::Online), Backup::Kept), no(Why::Online), no(Why::Online), no(Why::Online)),
    case!("delete a file, a copy kept", Wish::Delete(FILE, Backup::Kept), YES, YES, YES),
    case!("delete a file, no copy", Wish::Delete(FILE, Backup::None), asks(Why::NoCopy), asks(Why::NoCopy), YES),
    case!("delete a private file, a copy kept", Wish::Delete(ENV, Backup::Kept), asks(Why::Private), YES, YES),
    case!("delete a file that runs code", Wish::Delete(BUILD, Backup::Later), asks(Why::RunsCode), YES, YES),
    case!("delete a file read-only on the disk", Wish::Delete(ON_DISK, Backup::Kept), no(Why::ReadOnly), no(Why::ReadOnly), no(Why::ReadOnly)),
    case!("run in a trusted folder", run(true, false, false), asks(Why::Command), asks(Why::Command), YES),
    case!("run in a folder not trusted", run(false, false, false), no(Why::NotTrusted), no(Why::NotTrusted), no(Why::NotTrusted)),
    case!("run while changes wait", run(true, true, false), no(Why::NotWritten), no(Why::NotWritten), no(Why::NotWritten)),
    case!("send a file to a model", send(false, false), YES, YES, YES),
    case!("send a private file to a model", send(true, false), asks(Why::Private), no(Why::Private), asks(Why::Private)),
    case!("send a private file to a model of this computer", send(true, true), asks(Why::Private), no(Why::Private), YES),
    case!("go on the network", network(false, false, false), asks(Why::Network), asks(Why::Network), YES),
    case!("go on the network with a variable of the system", network(true, false, false), asks(Why::Network), asks(Why::Network), asks(Why::System)),
    case!("go on the network with a private file", network(false, true, false), asks(Why::Network), asks(Why::Network), asks(Why::Private)),
    case!("go on the network with a file out of the project", network(false, false, true), asks(Why::Network), asks(Why::Network), asks(Why::Outside)),
];
