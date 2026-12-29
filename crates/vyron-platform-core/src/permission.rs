//! The one rule of what may be done, by whom, and when the person is asked.
//!
//! It knows neither the disk nor the window: who calls it finds the facts,
//! asks the question, and keeps the answer. What stands in the way of the act
//! itself (the door of the files, the leave to run) asks the same rule once
//! more, just before.

/// Who acts for the person. The person is not here: what they do themselves
/// is theirs, and their windows confirm it where it is needed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Actor {
    /// The agent of VYRON.
    Agent,
    /// An agent of another program, for what it asks and what it proposes.
    /// It works in a copy of the project, with the rights of the person: what
    /// it does without asking is not here.
    External,
    /// A tool of VYRON.
    Tool,
}

impl Actor {
    /// Each of them.
    pub const ALL: [Actor; 3] = [Actor::Agent, Actor::External, Actor::Tool];
}

/// Where a file is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Place {
    /// In the project.
    Project,
    /// Out of it, or where a link of the project leads out.
    Outside,
    /// In what Git keeps.
    Git,
    /// In the copies VYRON keeps.
    Copies,
    /// In the project, and only online: nothing is there.
    Online,
}

/// Who keeps a file from being changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Lock {
    /// Nobody.
    Free,
    /// The disk: the file is read-only there.
    Disk,
    /// The person, by the patterns of their settings.
    Pattern,
}

/// What brings back a file once it is changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Backup {
    /// A copy is kept, or there is nothing to lose.
    Kept,
    /// Nothing: no copy could be made.
    None,
    /// It is made after this answer, then the rule is asked again.
    Later,
    /// Nothing is written yet: the person reviews the change first.
    Reviewed,
}

/// The file somebody wants to change. Each fact is to be given: one that is
/// forgotten does not compile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Target {
    /// Where it is.
    pub place: Place,
    /// What protects it.
    pub lock: Lock,
    /// It holds keys or passwords.
    pub private: bool,
    /// It runs code when the project is built, tested or pushed.
    pub runs_code: bool,
}

/// What somebody wants to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Wish {
    /// Read a file.
    Read {
        /// Where it is.
        place: Place,
        /// It holds keys or passwords.
        private: bool,
    },
    /// Make or change a file.
    Write(Target, Backup),
    /// Delete a file.
    Delete(Target, Backup),
    /// Start a program in the project.
    Run {
        /// The person trusts the folder.
        trusted: bool,
        /// Changes wait for the person: the disk does not have them.
        late: bool,
        /// Something the program can change has no copy that the person was
        /// not told of.
        at_risk: bool,
        /// It is behind the wall of the system, in a copy that the person
        /// reviews, and without the network of the computer.
        enclosed: bool,
    },
    /// Give the text of a file to a model.
    Send {
        /// It holds keys or passwords.
        private: bool,
        /// The model is on this computer: nothing leaves.
        stays_here: bool,
    },
    /// Go on the network, for a request the person or the project wrote.
    Network {
        /// It takes a variable of the system: keys are often there.
        system: bool,
        /// It takes a file that holds keys or passwords.
        private: bool,
        /// It takes a file that is out of the project.
        outside: bool,
    },
}

/// How far an agent goes by itself, as the person chose for its mission. A
/// level takes from what the rule allows: see [`held_back`]. Only the last
/// one is also a yes, given once for one question: see [`agreed_before`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Autonomy {
    /// It reads, explains and advises: it changes nothing, and runs nothing.
    Advise,
    /// It proposes its changes, and runs nothing: the person writes them.
    Propose,
    /// It changes the files and runs what the person agrees to.
    Act,
    /// The same, in a copy, and what runs behind the wall of the system runs
    /// without a question.
    Alone,
}

impl Autonomy {
    /// Each of them, from the one that may the least.
    pub const ALL: [Autonomy; 4] = [
        Autonomy::Advise,
        Autonomy::Propose,
        Autonomy::Act,
        Autonomy::Alone,
    ];

    /// Whether it changes files and runs programs, once allowed.
    pub fn acts(self) -> bool {
        self >= Autonomy::Act
    }
}

/// What an agent is there for. As a level, it takes from what the rule
/// allows, and never adds to it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Specialty {
    /// Whatever it is asked.
    #[default]
    General,
    /// It says how to make a change, file by file: it only reads.
    Architect,
    /// It changes the code, and writes the tests that go with it.
    Developer,
    /// It finds why something fails, and corrects it.
    Debug,
    /// It reviews what changed: it only reads.
    Review,
    /// It writes tests, and no other file.
    Tests,
    /// It answers each alert of the scanner: it only reads.
    Security,
    /// It makes something faster, and measures it.
    Performance,
    /// It writes documents, and no other file.
    Documentation,
    /// It prepares a version, and never publishes it: it runs nothing.
    Release,
}

/// What a file is, for the agents that change one kind of them only.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Kind {
    /// It is one of tests.
    pub test: bool,
    /// It is a document, for people to read.
    pub document: bool,
    /// A new version of the project changes it.
    pub release: bool,
}

impl Specialty {
    /// Each of them, in the order they are shown.
    pub const ALL: [Specialty; 10] = [
        Specialty::General,
        Specialty::Architect,
        Specialty::Developer,
        Specialty::Debug,
        Specialty::Review,
        Specialty::Tests,
        Specialty::Security,
        Specialty::Performance,
        Specialty::Documentation,
        Specialty::Release,
    ];

    /// Its name on the disk.
    pub fn id(self) -> &'static str {
        match self {
            Specialty::General => "general",
            Specialty::Architect => "architect",
            Specialty::Developer => "developer",
            Specialty::Debug => "debug",
            Specialty::Review => "review",
            Specialty::Tests => "tests",
            Specialty::Security => "security",
            Specialty::Performance => "performance",
            Specialty::Documentation => "documentation",
            Specialty::Release => "release",
        }
    }

    /// The one kept under this name, if this VYRON knows it.
    pub fn from_id(id: &str) -> Option<Specialty> {
        Specialty::ALL.into_iter().find(|each| each.id() == id)
    }

    /// The most it does by itself, whatever the person chose.
    pub fn most(self) -> Autonomy {
        match self {
            Specialty::Architect | Specialty::Review | Specialty::Security => Autonomy::Advise,
            // They run nothing: no document needs it, and what is published is
            // published by a command.
            Specialty::Documentation | Specialty::Release => Autonomy::Propose,
            Specialty::General
            | Specialty::Developer
            | Specialty::Debug
            | Specialty::Tests
            | Specialty::Performance => Autonomy::Alone,
        }
    }

    /// Why it is kept from it, whatever the rule and its level say: `file` is
    /// what it would change.
    pub fn held_back(self, file: Kind, wish: &Wish) -> Option<Why> {
        let changes = matches!(wish, Wish::Write(..) | Wish::Delete(..));
        let runs = matches!(wish, Wish::Run { .. });
        match (self.most(), self) {
            (Autonomy::Advise, _) if changes || runs => Some(Why::Advice),
            (Autonomy::Propose, _) if runs => Some(Why::NotWritten),
            (_, Specialty::Tests) if changes && !file.test => Some(Why::NotATest),
            (_, Specialty::Documentation) if changes && !file.document => Some(Why::NotADocument),
            (_, Specialty::Release) if changes && !file.release => Some(Why::NotOfARelease),
            _ => None,
        }
    }
}

/// Why it is asked, or refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Why {
    /// The folder is not trusted.
    NotTrusted,
    /// The changes are not written yet.
    NotWritten,
    /// It is out of the project.
    Outside,
    /// It is what Git keeps.
    Git,
    /// It is a copy VYRON keeps.
    Copies,
    /// It is only online.
    Online,
    /// The file is protected.
    ReadOnly,
    /// It holds keys or passwords.
    Private,
    /// It runs code when the project is built, tested or pushed.
    RunsCode,
    /// It could not be brought back.
    NoCopy,
    /// It starts a program.
    Command,
    /// It takes a variable of the system with it.
    System,
    /// It goes on the network.
    Network,
    /// The mission only advises.
    Advice,
    /// The person gave the mission some folders, and it is in none of them.
    NotGiven,
    /// The agent only writes tests, and it is none.
    NotATest,
    /// The agent only writes documents, and it is none.
    NotADocument,
    /// The agent only prepares a version, and no version changes this.
    NotOfARelease,
}

/// What the rule says.
#[must_use]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Answer {
    /// It may be done.
    Allowed,
    /// The person is asked, for this reason first.
    Ask(Why),
    /// It is not done, whatever the person says to it.
    Refused(Why),
}

/// Whether it may be done, once the person agreed to `agreed`: a yes answers
/// a question, and never lifts a refusal.
pub fn decide(who: Actor, wish: &Wish, agreed: &[Why]) -> Answer {
    if let Some(why) = refusal(who, wish) {
        return Answer::Refused(why);
    }
    let asked = questions(who, wish).into_iter().flatten();
    let mut left = asked.filter(|why| !agreed.contains(why));
    left.next().map_or(Answer::Allowed, Answer::Ask)
}

/// Why it is never done, if so. It is asked again just before the act, by
/// what does it: the answer of the person can have taken an hour.
pub fn refusal(who: Actor, wish: &Wish) -> Option<Why> {
    match *wish {
        Wish::Read { place, .. } => out_of_reach(who, place),
        Wish::Write(target, _) | Wish::Delete(target, _) => {
            out_of_reach(who, target.place).or(match target.lock {
                Lock::Free => None,
                Lock::Disk | Lock::Pattern => Some(Why::ReadOnly),
            })
        }
        Wish::Run { trusted: false, .. } => Some(Why::NotTrusted),
        Wish::Run { late: true, .. } => Some(Why::NotWritten),
        // It keeps what it is given, by its own rules.
        Wish::Send { private: true, .. } if who == Actor::External => Some(Why::Private),
        Wish::Run { .. } | Wish::Send { .. } | Wish::Network { .. } => None,
    }
}

/// Why the level of its mission keeps an agent from it, whatever the rule
/// says: `given` when the file is in the folders the person gave the mission,
/// or when they gave it the whole project.
pub fn held_back(level: Autonomy, given: bool, wish: &Wish) -> Option<Why> {
    match (*wish, level) {
        (Wish::Read { .. } | Wish::Send { .. } | Wish::Network { .. }, _) => None,
        (Wish::Write(..) | Wish::Delete(..) | Wish::Run { .. }, Autonomy::Advise) => {
            Some(Why::Advice)
        }
        (Wish::Run { .. }, Autonomy::Propose) => Some(Why::NotWritten),
        (Wish::Write(_, copy) | Wish::Delete(_, copy), Autonomy::Propose)
            if copy != Backup::Reviewed =>
        {
            Some(Why::NotWritten)
        }
        (Wish::Write(..) | Wish::Delete(..), _) if !given => Some(Why::NotGiven),
        _ => None,
    }
}

/// What the person said yes to when they chose this level: what is enclosed
/// touches nothing but a copy, and they review it before it comes out. Nothing
/// else, whatever the level.
pub fn agreed_before(level: Autonomy, wish: &Wish) -> Option<Why> {
    match (level, *wish) {
        (Autonomy::Alone, Wish::Run { enclosed: true, .. }) => Some(Why::Command),
        _ => None,
    }
}

/// What the rule says to an agent whose mission has this level: what
/// [`decide`] says, or a refusal.
pub fn decide_at(level: Autonomy, given: bool, who: Actor, wish: &Wish, agreed: &[Why]) -> Answer {
    match refusal(who, wish).or_else(|| held_back(level, given, wish)) {
        Some(why) => Answer::Refused(why),
        None => {
            let mut agreed = agreed.to_vec();
            agreed.extend(agreed_before(level, wish));
            decide(who, wish, &agreed)
        }
    }
}

fn out_of_reach(who: Actor, place: Place) -> Option<Why> {
    match place {
        Place::Project => None,
        // It could go there by itself: that it asks is the best there is.
        Place::Outside if who == Actor::External => None,
        Place::Outside => Some(Why::Outside),
        Place::Git => Some(Why::Git),
        Place::Copies => Some(Why::Copies),
        Place::Online => Some(Why::Online),
    }
}

/// What the person is asked, in this order. A tool works for the gesture of
/// the person, that says yes to all this but for what leaves this computer;
/// what an external agent proposes is read by the person before.
fn questions(who: Actor, wish: &Wish) -> [Option<Why>; 3] {
    let when = |asked: bool, why: Why| asked.then_some(why);
    match (who, *wish) {
        // Asked of the agent when it reads: what it reads goes to its model.
        (Actor::Agent, Wish::Send { private, .. }) => [when(private, Why::Private), None, None],
        (
            _,
            Wish::Send {
                private,
                stays_here,
            },
        ) => [when(private && !stays_here, Why::Private), None, None],
        (
            Actor::Tool,
            Wish::Network {
                system,
                private,
                outside,
            },
        ) => [
            when(private, Why::Private),
            when(outside, Why::Outside),
            when(system, Why::System),
        ],
        (_, Wish::Network { .. }) => [Some(Why::Network), None, None],
        (
            Actor::Tool,
            Wish::Read { .. } | Wish::Write(..) | Wish::Delete(..) | Wish::Run { .. },
        ) => [None, None, None],
        (_, Wish::Read { place, private }) => [
            when(place == Place::Outside, Why::Outside),
            when(private, Why::Private),
            None,
        ],
        (Actor::External, Wish::Write(target, copy) | Wish::Delete(target, copy)) => [
            when(target.place == Place::Outside, Why::Outside),
            when(copy == Backup::None, Why::NoCopy),
            None,
        ],
        (Actor::Agent, Wish::Write(_, Backup::Reviewed) | Wish::Delete(_, Backup::Reviewed)) => {
            [None, None, None]
        }
        (Actor::Agent, Wish::Write(target, copy)) => [
            when(target.runs_code, Why::RunsCode),
            when(copy == Backup::None, Why::NoCopy),
            None,
        ],
        (Actor::Agent, Wish::Delete(target, copy)) => [
            when(target.runs_code, Why::RunsCode),
            // One question for both: the file is lost, whatever it holds.
            match copy {
                Backup::None => Some(Why::NoCopy),
                Backup::Kept => when(target.private, Why::Private),
                Backup::Later | Backup::Reviewed => None,
            },
            None,
        ],
        (_, Wish::Run { at_risk, .. }) => [Some(Why::Command), when(at_risk, Why::NoCopy), None],
    }
}
