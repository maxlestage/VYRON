//! The agent of VYRON: a model that works alone in the project, one action
//! at a time, until the work is done.
//!
//! Each reply of the model names one action, as a JSON object; the agent
//! does it and gives back what came of it. The actions stay in the project
//! (no path leads out of it), a command runs only once the person allowed
//! it, and every file changed is kept as it was, to be reviewed and undone.
//! It speaks every protocol of [`vyron_ai`], so it works with any provider,
//! the free ones included: no provider has to know about tools.

pub mod aside;
mod before_run;
mod behind;
pub mod cited;
pub mod claims;
pub mod context;
pub mod door;
pub mod external;
pub mod index;
pub mod known;
pub mod lend;
pub mod lookup;
pub mod mission;
pub mod permit;
mod private_run;
pub mod proof;
pub mod protocol;
pub mod public;
pub mod relay;
pub mod review;
mod rule;
pub mod semantic;
pub mod servers;
pub mod solutions;
pub mod speed;
pub mod tools;
pub mod verdict;

use aside::Aside;
pub use before_run::Copying;
pub use mission::{Budget, Limit, Spent};
pub use permit::Permit;
pub use protocol::{Call, parse, words};
pub use relay::Handed;
pub use rule::{Autonomy, Reach, Specialty};
pub use tools::{Change, NotReverted, OnDisk, Planned, Proposed, Workspace, counts, revert};
pub use vyron_filesystem::is_private;
pub use vyron_understand::symbols;

use before_run::{Accepted, Asked, allowed};
use behind::Behind;
use claims::{Claim, Queue};
use mission::{Meter, Person};
use relay::{Next, Relay};
use rule::{Backup, Target, Wish};
use servers::{Server, Servers};
use std::collections::BTreeSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use vyron_ai::{Event, Level, Message, Provider, Role};
use vyron_core::process::{Runs, Turn, Who};
use vyron_filesystem::copies::{Copied, Keeper, NotKept};
use vyron_filesystem::{By, Changes};
use vyron_security::veil::{Hidden, Known};

/// The longest a command runs.
pub const COMMAND_LIMIT: Duration = Duration::from_secs(120);
/// The most characters of a result kept in full, in the older steps.
const OLD_RESULT: usize = 600;
/// The steps whose results are kept in full.
const RECENT: usize = 6;

/// What the model is told when its reply has no action.
const NUDGE: &str = "Your reply had no action block, so nothing was done. You act only by writing the block as text in your reply, for instance:\n```json\n{\"tool\":\"read_file\",\"path\":\"src/main.rs\"}\n```\nEvery tool is available. Write the next action now, or {\"tool\":\"finish\",\"summary\":\"What was done, in a few lines.\"} if the work is done.";

/// Said once to a model that finishes with no words: `...`, copied from an
/// example, in the place of all it found.
const NO_WORDS: &str = "Your summary says nothing, and it is all the person will read. Write finish again, with a summary in full sentences: what you found or did, the files by their path, and what is left.";

/// The most steps of a task, by how much the model thinks.
pub fn steps_for(level: Level) -> usize {
    match level {
        Level::Low => 24,
        Level::Medium => 40,
        Level::High => 60,
        Level::Extra => 80,
        Level::Max => 100,
    }
}

/// What the agent is asked.
pub struct Task {
    /// The model.
    pub provider: Provider,
    /// The root of the project.
    pub root: PathBuf,
    /// What to do, as the person wrote it.
    pub request: String,
    /// What goes with it: the selection, the active file.
    pub context: Option<String>,
    /// What the lines of the selection use, found in the project.
    pub beside: Vec<context::Piece>,
    /// The language of the person, in English: "French".
    pub language: String,
    /// What it may spend before the person is asked.
    pub budget: Budget,
    /// What it spent already, when it is taken up again.
    pub spent: Spent,
    /// The most characters sent at once.
    pub room: usize,
    /// The names never looked into.
    pub exclude: Vec<String>,
    /// The language servers of the editor, asked before the index.
    pub lookup: Option<lookup::Lookup>,
    /// The semantic search, when a model of embeddings is chosen.
    pub semantic: Option<semantic::Semantic>,
    /// The runs of the tests and the findings on the dependencies, for the
    /// tools of the project.
    pub sources: vyron_understand::brief::Sources,
    /// How far it goes by itself, and in which folders.
    pub reach: Reach,
    /// The agents that go on after the one of [`Task::reach`], in this order,
    /// [`relay::MOST`] in all: each starts from what those before gave back.
    /// With [`Task::copy`], or they only propose.
    pub then: Vec<Specialty>,
    /// Whether commands may run, once the person allows each. Not in a folder
    /// they do not trust yet: even its tests are its code.
    pub commands: Permit,
    /// What the team wrote down about the project: the entries pinned to a
    /// file come when the agent reads it.
    pub memory: Option<vyron_understand::memory::Memory>,
    /// Where the files are copied before they are changed or deleted.
    pub copies: Keeper,
    /// Where the versions of the files are kept, when the person wants it.
    pub history: Option<PathBuf>,
    /// What the window runs: its commands wait there for their turn.
    pub runs: Runs,
    /// It works in a copy of the project, made there: the project changes
    /// only with what the person accepts at the end. Only for a mission that
    /// [acts](Autonomy::Act): the others change nothing anyway.
    pub copy: Option<aside::Store>,
    /// The program that puts up a wall around the commands run in the copy,
    /// on a system that has one: VYRON itself, which calls
    /// [`vyron_sandbox::instead`] first.
    pub wall: Option<PathBuf>,
    /// Another place than this computer where the commands of the project
    /// run: its development container. Those of a copy run in one made for it.
    pub elsewhere: Option<Arc<dyn vyron_core::process::Room>>,
    /// Its part among the agents of the project, and how many may work at
    /// once: it waits for its turn, and for the files that others have. None
    /// for one that is alone whatever happens.
    pub among: Option<(Claim, usize)>,
    /// The servers of tools of the person, from their settings: they start
    /// with a mission that may run commands, and are asked about.
    pub servers: Vec<Server>,
}

/// An action, for the person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Act {
    /// Lists a folder.
    List(String),
    /// Reads a file, some of its lines.
    Read(String, Option<(usize, usize)>),
    /// Searches the project.
    Search(String),
    /// Looks for the symbols whose name holds a text.
    Symbols(String),
    /// Looks for where a name is defined.
    Definition(String),
    /// Looks for where a name is used.
    References(String),
    /// What uses a definition, and the tests that try it.
    Uses(String),
    /// Looks for the code that answers a question, by its meaning.
    Semantic(String),
    /// Asks a tool of the project (its name), about a file or the project.
    Project(String, String),
    /// Edits a file.
    Edit(String),
    /// Writes a file; whether it is new.
    Write(String, bool),
    /// Deletes a file.
    Delete(String),
    /// Runs a command.
    Run(String),
    /// Runs the tests: the command.
    Test(String),
    /// Runs a command several times, to know how long it takes.
    Measure(String),
    /// Uses a tool of a [server](servers) of the person: the name of each.
    Server(String, String),
}

/// Why the person is asked before a file is changed or deleted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Why {
    /// It is private: keys, passwords. A copy of it is kept.
    Private,
    /// No copy of it could be kept.
    NotKept(NotKept),
}

/// The answer of the person to a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Approval {
    /// Run it.
    Once,
    /// Run it, and every other command of this task.
    Always,
    /// Do not.
    Refused,
}

/// How the task ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Done: what the agent says of it.
    Done(String),
    /// The model failed: why.
    Failed(String),
    /// The person stopped it.
    Stopped,
    /// A limit was reached, and the person ended it there.
    Reached(Limit),
    /// The project could not be copied: nothing was started.
    NoCopy(aside::Problem),
}

impl Outcome {
    /// What the agent says of its work, when it got to its end.
    fn said(&self) -> Option<&str> {
        match self {
            Outcome::Done(said) => Some(said),
            _ => None,
        }
    }
}

/// Why the agent runs nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Held {
    /// The person does not trust the folder yet.
    NotTrusted,
    /// The [`Permit`] was withdrawn while it worked: another folder was
    /// opened, or this one is not trusted any more.
    Withdrawn,
}

impl Held {
    /// What the model is told, so that it does not try again.
    fn told(self) -> &'static str {
        match self {
            Held::NotTrusted => {
                "No command and no test runs here: the person does not trust this project yet. Do not try again: finish, and say what to run once they do."
            }
            Held::Withdrawn => {
                "No command and no test runs any more: the person opened another project, or no longer trusts this one. Do not try again: finish, and say what is left to run."
            }
        }
    }
}

/// What the agent says while it works.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Update {
    /// The project was copied: how many files, and what the copy lacks.
    Copied(usize, Vec<aside::Left>),
    /// The commands of the copy run in a container made for it, like that of
    /// the project; or on this computer, and why.
    Apart(Result<(), String>),
    /// This file was changed in the copy: its path in the project, that did
    /// not change.
    InCopy(String),
    /// What is told of the copy, just before the end.
    Back(Box<aside::Back>),
    /// What went with the request, of [`Task::beside`].
    Sent(Vec<context::Sent>),
    /// An agent of a mission that has several starts: which one.
    Turn(Specialty),
    /// It gave its work back.
    Handed(Box<Handed>),
    /// A new step starts.
    Step(usize),
    /// What it spent so far, and what it may.
    Spent(Spent, Budget),
    /// A limit is reached: as much again, or the end? Once, or not at all.
    Reached(Limit),
    /// A piece of what the model thinks.
    Thinking(String),
    /// What the model says it does.
    Said(String),
    /// An action, about to be done.
    Act(Act),
    /// What came of it: whether it worked, and what the model is told.
    Result(bool, String),
    /// A command waits for the person: run it?
    Approve {
        /// The command.
        command: String,
        /// What is said of the copies of the files it may change.
        copies: Copying,
    },
    /// The servers of tools of the person start: their names.
    Servers(Vec<String>),
    /// What came of one: how many tools it gives, or why none. Its last
    /// words are masked.
    Served(String, Result<usize, servers::Problem>),
    /// A tool of one waits for the person: use it?
    ApproveTool {
        /// The name of the server.
        server: String,
        /// That of the tool.
        tool: String,
        /// What it is given, as JSON on several lines.
        arguments: String,
        /// What is said of the copies of the files it may change.
        copies: Copying,
    },
    /// A command, or the tests, wait for this one to end; none once their turn
    /// came.
    Waits(Option<Who>),
    /// It waits for another agent; none once its turn came.
    Queued(Option<Queue>),
    /// A command always allowed runs, and this has no copy, as the person
    /// was told when they allowed it.
    NotCopied(Copying),
    /// A file that runs code (a build script, a manifest, a workflow…)
    /// waits for the person: change it? Its path in the project.
    ApproveFile(String),
    /// A private file (`.env`, a key…) waits for the person: read it, and
    /// send it to the model? Its path in the project.
    ApproveRead(String),
    /// A command the person let run reads this private file, or printed
    /// lines of it: they are for the model, as with [`Act::Read`]. Its path
    /// in the project, or the whole one outside of it.
    PrivateRead(String),
    /// A file waits for the person before it is changed or deleted: it is
    /// private, or VYRON could not keep a copy of it. Once, or not at all.
    ApproveTouch {
        /// Its path in the project.
        path: String,
        /// Whether it is deleted.
        delete: bool,
        /// Why it is asked.
        why: Why,
    },
    /// Files changed on the disk; after a command, anything may have.
    Changed(Changes),
    /// No command and no test runs, for the reason given: said once, and the
    /// model is told too.
    Held(Held),
    /// The tests ran: what came of them.
    Tested(Box<vyron_understand::test_radar::Run>),
    /// Tokens sent and received by a step.
    Usage(u64, u64),
    /// What is proved of the work, and what is not: just before the end, when
    /// there was a work.
    Verdict(Box<verdict::Verdict>),
    /// The end, with the files changed.
    End(Outcome, Vec<Change>),
}

/// What the model is told of its work.
fn system(task: &Task, others: bool, semantic: bool, ws: &Workspace, servers: &str) -> String {
    let specialty = task.reach.specialty;
    let level = task.reach.level;
    let acts = level.acts();
    let alone = level == Autonomy::Alone && ws.is_walled();
    let (os, shell) = match ws.is_elsewhere() {
        // The containers of a project are of Linux.
        true => ("linux", "sh"),
        false if cfg!(windows) => ("windows", "cmd"),
        false => (std::env::consts::OS, "sh"),
    };
    format!(
        r#"You are the agent of VYRON, a code editor. You work {alone}in the project of the person to do what they ask, one action at a time, with the tools below.{work}

Each reply: one short sentence on what you do next, then exactly ONE action, as a JSON object in a ```json block. You then receive its result, and reply with the next action.

You have no function calling here: you act by writing the block, as plain text in your reply. The editor reads it, does the action, and answers with what came of it. So every tool below is always available: never say you cannot act, write the block. Stop your reply right after the block: never guess its result.

Tools:
- {{"tool":"list_files","path":"src","depth":2}}: the files and folders under a folder ("." for the root).
- {{"tool":"read_file","path":"src/main.rs","start":1,"end":200}}: the lines of a file, numbered; start and end are optional.
- {{"tool":"search","query":"fn parse","path":"src","regex":false}}: the lines holding a text, in every file under path (optional).
- {{"tool":"symbols","query":"parse","path":"src"}}: the functions, types and constants whose name holds query, with their file and line; with the path of a file and no query, every symbol of the file.
- {{"tool":"definition","symbol":"Parser"}}: where a name is defined, with its first lines. Faster and surer than search to find a function or a type.
- {{"tool":"references","symbol":"Parser","path":"src"}}: the lines where a name is used, as a whole word and with its case.
- {{"tool":"uses","symbol":"Cart.total","path":"src/cart.rs"}}: the functions that use a function, a type or a constant, the tests that try it, even through others, and what it uses itself; path is optional. Ask it before changing one: what uses it may break, and its tests are the ones to run.
- {{"tool":"hotspots","path":"src/cart.rs"}}, {{"tool":"experts","path":"src/cart.rs"}}, {{"tool":"graph","path":"src/cart.rs"}}, {{"tool":"tests","path":"src/cart.rs"}}, {{"tool":"history","path":"src/cart.rs"}}, {{"tool":"dependencies"}}: what the tools of the project know of a file, or of the project without path: how often it changes, who knows it, what uses it and what it uses, its failing or unstable tests, its last commits, the dependencies and their known flaws. Ask them before changing a file others rely on, and be careful where they warn.
{semantic}{changes}{change}{run}{servers}- {{"tool":"finish","summary":"What was done, in a few lines."}}: when the work is done, or cannot be done.

Rules:
- Look before you change: read a file before editing it.
- To find a function or a type, ask definition or symbols before search.
- Paths are relative to the root of the project.
- •••• stands for a secret hidden from you: never write it back.
- Small changes, in the style of the code around them. Do only what was asked.
{copied}{there}{after}- When the request is a question, look in the project, then answer with finish.
- Write your sentences and the summary in {language}."#,
        semantic = if semantic {
            "- {\"tool\":\"semantic_search\",\"query\":\"where the price of an order is computed\",\"path\":\"src\"}: the pieces of code nearest a question by their meaning, even without its words. For a question about what the code does, when you do not know the names.\n"
        } else {
            ""
        },
        alone = if others { "" } else { "alone " },
        work = match specialty {
            Specialty::General => "",
            Specialty::Architect => ARCHITECT,
            Specialty::Developer => DEVELOPER,
            Specialty::Debug => DEBUGGER,
            Specialty::Review => REVIEWER,
            Specialty::Tests => TESTER,
            Specialty::Security => GUARD,
            Specialty::Performance => RACER,
            Specialty::Documentation => WRITER,
            Specialty::Release => PUBLISHER,
        },
        changes = match specialty {
            Specialty::Review => CHANGES,
            Specialty::Security => ALERTS,
            Specialty::Performance if acts && task.commands.may_run() => MEASURE,
            _ => "",
        },
        language = task.language,
        change = if level == Autonomy::Advise {
            ""
        } else {
            CHANGE
        },
        run = if !acts || !task.commands.may_run() {
            String::new()
        } else {
            format!(
                "- {{\"tool\":\"run_tests\",\"path\":\"src/cart.rs\"}}: runs the tests about a file (all of them without path) with the runner of the project{once}; with \"command\" instead, the command the project runs its tests with, when it has its own. Says what passed and failed, what changed since your first run of the same tests, and what Test Radar knows of them: unstable, slow. For a script of a shell, it checks its syntax without running it, then the tests of bats and ShellCheck when they are there: never run the script itself to prove a change.\n- {{\"tool\":\"run\",\"command\":\"cargo test\"}}: runs a command with {shell} at the root, on {os}, for {limit} s at most{once}. To build, test, format, check. Never something that waits for input or never ends (a server, a watcher).\n",
                limit = COMMAND_LIMIT.as_secs(),
                once = match alone {
                    true => "",
                    false => ", once the person allows it",
                },
            )
        },
        after = if level == Autonomy::Advise {
            "- This mission only reads and advises: nothing here changes a file or runs a command. When you know enough, answer with finish: what you found, and what you would change, file by file. Never say that you changed something.\n"
        } else if level == Autonomy::Propose && ws.is_copy() {
            "- No command runs here: finish once your changes are made.\n"
        } else if level == Autonomy::Propose {
            "- The person reviews your changes before they are written: they are proposed, not on the disk yet. read_file shows them; search, symbols and the tools of the project see the files as they are on the disk. No command runs: finish once the changes are proposed.\n"
        } else if !task.commands.may_run() {
            "- No command and no test runs here: the person does not trust this project yet. Finish, and say what to run once they do.\n"
        } else {
            "- To fix a bug or a failing test, prove it: run_tests before you change anything, to see what fails, then again after, to see it pass; say both in the summary. The person is told which tests ran after your last change, by the editor itself: only run_tests counts for that, not run, and without it the work is shown as not proved. A test Test Radar calls unstable may fail by chance: run it again before you believe it.\n- After changes, build or test when the project has a way to, and fix what fails.\n"
        },
        copied = match (ws.is_copy(), ws.is_walled()) {
            (false, _) => String::new(),
            (true, false) => IN_COPY.to_owned(),
            (true, true) => {
                let alone = if alone { ALONE } else { "" };
                format!("{IN_COPY}{WALLED}{alone}")
            }
        },
        there = match (&task.elsewhere, ws.is_elsewhere()) {
            _ if !acts || !task.commands.may_run() => "",
            (None, _) => "",
            (Some(_), true) if ws.is_copy() => IN_TWIN,
            (Some(_), true) => IN_CONTAINER,
            (Some(_), false) => NOT_IN_CONTAINER,
        },
    )
}

/// What an agent that reviews is told of its work.
const REVIEWER: &str = r#"

Your work here is to review what changed, and nothing else: nothing here changes a file nor runs a command, whatever you try. Read the changes of every file under review with the changes tool, then the code around them, what uses it and its tests. Look for what breaks: a wrong result, a case forgotten, a caller left behind, a flaw in security, a loss of data, a test that is missing. Leave taste aside. Finish with what you found, the most serious first, one line each: `path:line`, what is wrong, when it shows, what to do about it. Found nothing? Say so, and what you looked at. The editor checks by itself that each place you name is there, and tells the person which changed files you were not shown."#;

/// What an agent that writes tests is told of its work.
const TESTER: &str = r#"

Your work here is to write tests, and nothing else: any other file stays as it is, whatever you try. When you can run the tests, run them once before you write anything, then again after with the same command: the editor counts by itself the new ones it saw pass, and tells the person. Write them where the project keeps its own, in its style: what the code should do, the limits, the errors. A test that fails because the code is wrong is worth more than one that passes: leave it as it should be, do not weaken it, and say so when you finish."#;

/// What an agent that plans is told of its work.
const ARCHITECT: &str = r#"

Your work here is to say how to make the change, and nothing else: nothing here changes a file nor runs a command, whatever you try. First find the files it touches. Then, for each file of code you would change, ask the graph tool about it, one path at a time: what uses it is what the change can break. Finish with a plan: the files in the order to change them, one line each, `path:line`, what changes there, and who is reached by it; then the tests to change or to write; then what can go wrong, and what you are not sure of. After the path of a file to make, write (new), this very word. Prefer what the project already has to something new. The editor checks by itself that each file you name is there, and that you asked the graph about it, and tells the person."#;

/// What an agent that writes code with its tests is told of its work.
const DEVELOPER: &str = r#"

Your work here is to make the change with the tests that hold it. When you can run the tests, run them once before you write anything, then again after with the same command: the editor counts by itself the new ones it saw pass, and tells the person that the work is not proved without at least one. Read what uses the code you change before you change it, and an example of its tests before you write yours. A change without a new test is not finished."#;

/// What an agent that repairs is told of its work.
const DEBUGGER: &str = r#"

Your work here is to find why something fails, and to correct it. When you can run the tests, see it fail before you change any code: run the tests; when none fails for this reason, write the one that does, and run it. Then look for the cause, not the place where it shows: follow the value back to where it goes wrong. Change the code there, as little as you can, and run the same tests again. Never make a test pass by changing what it expects, unless the test itself is what is wrong: say why. The editor tells the person by itself which tests it saw fail, then pass once the code had changed: without one, the work is shown as not proved. Finish with the cause, in one sentence, then what you changed."#;

/// What an agent that answers the alerts is told of its work.
const GUARD: &str = r#"

Your work here is to go through the security alerts of the project, and nothing else: nothing here changes a file nor runs a command, whatever you try. A scanner that reads line by line found them: some are real, others are not. For each, read the code around it, and where its values come from: is it reached by what somebody else sends? Finish with one line for each alert, the most serious first, that starts with its `path:line` as you were given it: real or not, why, and what to do about it. Then what you found yourself that the scanner did not. Never write a way to attack: say what to correct. The editor checks by itself that each alert has its line, and tells the person which have none."#;

/// What an agent that makes something faster is told of its work.
const RACER: &str = r#"

Your work here is to make something faster, and to prove it. When you can run commands, begin with a command that does the slow thing and nothing else, long enough to be measured, and give it to the measure tool before you change any code: a time read by eye proves nothing. Then look for what costs: the work done again and again, a loop in a loop, a file read each time, what is looked for in a list instead of a table. Change that, as little as you can, and measure the same command again. Not faster? Take the change back, and try another cause. What the code gives must stay the same: run the tests last, once you change nothing more. The editor compares the measures by itself, and tells the person: without one before and one after, the work is shown as not proved. Finish with what cost, what you changed, and what it now costs elsewhere: memory, code harder to read."#;

/// What an agent that writes documents is told of its work.
const WRITER: &str = r#"

Your work here is to write documents, and nothing else: any other file stays as it is, whatever you try, and no command runs. Say only what you read in the code: before you describe a function, a command, a setting or a file, look at it, and never write what you guess. Write for somebody who comes to the project for the first time: what it does, then how to use it, short sentences, an example that is right. Keep to the language, the tone and the plan of the documents that are there; complete one rather than add another. Take out what is no longer true. The editor checks by itself that each file you name is there and that each link leads somewhere, and tells the person. Finish with what you wrote, and what you could not know."#;

/// What an agent that prepares a version is told of its work.
const PUBLISHER: &str = r#"

Your work here is to prepare the next version, and never to publish it: no command runs here, so no tag, no commit and nothing sent; the person does it. Start from what changed since the last version. Choose the number the way the project does: what breaks its users raises the first one, what is new the second, what only repairs the third; when the person gave one, take theirs. Write it in each file that says the version, but not in the files a tool writes again by itself: say which command does it. Then write its part in the changelog, above the others and in their form, for those who use the project: what changes for them, not the commits one by one. Read the code when a commit does not say enough. The editor checks by itself that the number is the same everywhere and that the changelog tells of it, and tells the person. Finish with the number and why, what may break, and what is left to do by hand."#;

/// What an agent that makes something faster is told of the measures.
const MEASURE: &str = r#"- {"tool":"measure","command":"python bench.py"}: runs a command 5 times, once the person allows it, and says how long it takes; after a change, compares it with what the same command took before.
"#;

/// What an agent that answers the alerts is told of them.
const ALERTS: &str = r#"- {"tool":"alerts","path":"src"}: what the security scanner finds under a folder, or in a file.
"#;

/// What an agent that reviews is told of the changes.
const CHANGES: &str = r#"- {"tool":"changes","path":"src/cart.rs"}: the lines that changed in a file since the last commit, as Git writes them; without path, those of all the files that hold in one answer. With "branch":true, what the commits of the branch changed instead. With "start":400, a long answer from this line on.
"#;

/// What the model is told of the tools that change the project.
const CHANGE: &str = r#"- {"tool":"edit_file","path":"src/main.rs","old":"the exact text","new":"its replacement"}: replaces a text found once in the file. Copy old exactly as read_file showed it, without the line numbers, with enough lines to be unique. Leave out of old the lines that hold ••••, and change a file that has some with edit_file, not write_file.
- {"tool":"write_file","path":"src/new.rs","content":"..."}: writes a whole file, new or not. For long content, leave content out and put the whole file in a fenced block right after the JSON block.
- {"tool":"delete_file","path":"old.txt"}: deletes a file. VYRON keeps a copy first. Delete a file only when the task needs it.
"#;

/// What the model is told of a copy.
const IN_COPY: &str = "- You work in a copy of the project: the person reviews your changes at the end, and only what they accept goes in the project. The copy has no Git history, no private file, and nothing Git ignores: when the tests need installed packages, install them there first, as the project does. Never leave the copy: no path outside of it, no program installed for the whole computer.\n";

/// What the model is told of the container of the project.
const IN_CONTAINER: &str = "- Commands and tests run in the development container of the project, which has its tools: those of the computer of the person are not there. The project is there under another name: in a command, write every path from the root of the project, never a whole path. What you install goes in the container only.\n";

/// The same, in the container made for a copy.
const IN_TWIN: &str = "- Commands and tests run in a container made for this copy, like the development container of the project: it has its tools, and what was installed in it; those of the computer of the person are not there. The copy is there under another name: in a command, write every path from its root, never a whole path. What you install outside of the copy goes away with this container. It has none of the folders that the container of the project has beside the project, but it has the same network: what a command changes in another container, like a database, stays changed.\n";

/// What the model is told of it when its work is in a copy.
const NOT_IN_CONTAINER: &str = "- The project has a development container, and the commands of this copy do not run in it, but on the computer of the person: a tool or a version may be missing. When one is, say so in the summary; do not install it for the whole computer.\n";

/// What the model is told of a mission that goes on without the person.
const ALONE: &str = "- You work without the person: commands and tests start at once, and nobody answers until the end, except for \"network\": true, that waits for them. Ask for the network only when nothing else can do. Go to the end by yourself: when something fails, find out why and correct it. The person reviews every change before it reaches the project.\n";

/// What the model is told of a wall.
const WALLED: &str = "- Commands and tests run behind a wall. They write only in the copy, in $HOME and in $TMPDIR, which are empty folders of their own; they read neither the files nor the keys of the person; they have no network, but for the servers they start themselves. A \"permission denied\" out of the copy is this wall: do not look for a way around it. When a command needs the Internet, to install packages for example, add \"network\":true to its action: the person is told, and decides.\n";

/// What the model is told to do: the project, what its agent starts from, the
/// request.
fn brief(task: &Task, ws: &Workspace, start: &str, beside: &str, others: &str) -> String {
    let name = task
        .root
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let files = ws.list(".", 1).unwrap_or_default();
    let mut text = format!("Project: {name}\n\nAt its root:\n{files}\n\n");
    if let Some(away) = ws.away_told() {
        text.push_str(&format!("{away}\n\n"));
    }
    if let Some(context) = &task.context {
        // Its secrets are hidden by the door, as those of the request.
        text.push_str(context);
        text.push_str("\n\n");
    }
    if !start.is_empty() {
        // The names of the files are those of the project: a name can hide a
        // secret, that the door hides.
        text.push_str(&format!("{}\n\n", start.trim_end()));
    }
    if task.reach.level != Autonomy::Advise && !task.reach.folders.is_empty() {
        text.push_str(&format!(
            "You may change files only in these folders: {}. The others can be read, and stay as they are.\n\n",
            task.reach.folders.join(", ")
        ));
    }
    text.push_str(beside);
    text.push_str(others);
    text.push_str("Request:\n");
    text.push_str(&task.request);
    text
}

/// The conversation, made to fit: the system and the request always, the
/// last steps in full, the older results shortened, the oldest steps left
/// out if it is still too long.
fn fit(history: &[Message], budget: usize) -> Vec<Message> {
    let mut out: Vec<Message> = history.to_vec();
    let recent = out.len().saturating_sub(RECENT * 2);
    for (i, m) in out.iter_mut().enumerate().skip(2) {
        if i < recent && m.content.chars().count() > OLD_RESULT {
            let head: String = m.content.chars().take(OLD_RESULT).collect();
            m.content = format!("{head}\n… (shortened: do it again if you need it)");
        }
    }
    let size = |list: &[Message]| {
        list.iter()
            .map(|m| m.content.chars().count())
            .sum::<usize>()
    };
    let mut dropped = false;
    // A step is a reply and its result: they go together.
    while size(&out) > budget && out.len() > 4 {
        out.drain(2..4);
        dropped = true;
    }
    if dropped && let Some(m) = out.get_mut(2) {
        m.content = format!("(Earlier steps were left out.)\n{}", m.content);
    }
    out
}

/// Asks the model for its next reply, passing on what it thinks: the reply,
/// and the tokens it took.
fn ask(
    provider: &Provider,
    messages: &[Message],
    known: Known,
    cancel: &AtomicBool,
    send: &mut impl FnMut(Update),
) -> Result<(String, u64), String> {
    let mut text = String::new();
    let mut error = None;
    let mut tokens = 0;
    let question = door::Question::from(messages.to_vec()).knowing(known);
    door::ask(
        provider,
        &question,
        &door::Back::Text,
        cancel,
        |e| match e {
            Event::Text(piece) => text.push_str(&piece),
            Event::Thinking(piece) => send(Update::Thinking(piece)),
            Event::Usage(i, o) => {
                tokens += i + o;
                send(Update::Usage(i, o));
            }
            Event::Error(e) => error = Some(e),
            Event::Done => {}
        },
    );
    match error {
        Some(e) => Err(e),
        None if tokens > 0 => Ok((text, tokens)),
        // The provider says nothing of them: about four characters each.
        None => {
            let sent: usize = messages.iter().map(|m| m.content.chars().count()).sum();
            let all = sent + text.chars().count();
            Ok((text, all.div_ceil(4) as u64))
        }
    }
}

/// Does the task: asks the model, does its actions, until it is done, it
/// fails, or the person stops it. At a limit of its budget, it asks them.
pub fn run(
    mut task: Task,
    cancel: &AtomicBool,
    answers: &Receiver<Approval>,
    mut send: impl FnMut(Update),
) {
    let legs = relay::legs(
        &task.reach,
        &std::mem::take(&mut task.then),
        task.copy.is_some(),
    );
    let relay = Relay::new(legs);
    let acts = relay.acts();
    task.reach = relay.now().clone();
    let claim = task.among.take().map(|(claim, most)| (claim, most.max(1)));
    if let Some((claim, most)) = &claim {
        // What it does shows at once in the project, its commands too: the
        // others would read half of it.
        let alone = acts && task.copy.is_none();
        let mut waited = false;
        let placed = claim.place(*most, alone, cancel, &mut |queue| {
            waited = true;
            send(Update::Queued(Some(queue)));
        });
        if waited {
            send(Update::Queued(None));
        }
        if !placed {
            claim.over([]);
            return send(Update::End(Outcome::Stopped, Vec::new()));
        }
    }
    let claim = claim.map(|(claim, _)| claim);
    // It keeps what waits for the person, and leaves the rest to the others.
    let over = |claim: Option<Claim>, changes: &[Change]| {
        if let Some(claim) = claim {
            let kept = changes.iter().filter(|c| c.proposed.is_some());
            claim.over(kept.map(|c| c.path.as_str()));
        }
    };
    let Some(store) = task.copy.take().filter(|_| acts) else {
        let mut ws = Workspace::new(&task.root, &task.exclude);
        ws.set_copies(task.copies.clone());
        ws.set_history(task.history.clone());
        ws.set_claim(claim.clone(), None);
        let outcome = work(task, relay, &mut ws, cancel, answers, &mut send);
        let changes = ws.changes();
        let verdict = ws.verdict(&changes, outcome.said(), &AtomicBool::new(false));
        send(Update::Verdict(Box::new(verdict)));
        over(claim, &changes);
        return send(Update::End(outcome, changes));
    };
    let copy = Aside::prepare(&task.root, &store, &task.exclude, cancel, aside::LIMITS);
    let copy = match copy {
        Ok(copy) => copy,
        Err(why) => {
            let outcome = match why {
                aside::Problem::Cancelled => Outcome::Stopped,
                why => Outcome::NoCopy(why),
            };
            over(claim, &[]);
            return send(Update::End(outcome, Vec::new()));
        }
    };
    send(Update::Copied(copy.files(), copy.left().to_vec()));
    let mut ws = Workspace::new(copy.root(), &task.exclude);
    ws.set_copy_of(&task.root, copy.left().iter().map(|l| l.path.clone()));
    let wanted = task.elsewhere.as_ref().filter(|_| task.commands.may_run());
    if let Some(made) = wanted.map(|room| room.of_copy(ws.root(), cancel)) {
        let apart = made.map(|room| ws.set_elsewhere(Some(room)));
        if !cancel.load(Ordering::Relaxed) {
            send(Update::Apart(apart));
        }
    }
    // What a container does not see needs no wall.
    if let Some(vyron) = task.wall.take().filter(|_| !ws.is_elsewhere()) {
        let own = copy.beside();
        ws.set_behind(Behind { vyron, own });
    }
    let copy = Arc::new(Mutex::new(copy));
    ws.set_claim(claim.clone(), Some(copy.clone()));
    // The servers of the editor know the project, not what changes here.
    task.lookup = None;
    let outcome = work(task, relay, &mut ws, cancel, answers, &mut send);
    ws.no_more_commands();
    let copy = copy.lock().unwrap_or_else(PoisonError::into_inner);
    let (mut changes, mut back) = copy.bring_back();
    // A command may write anywhere in the copy; the project, only where the
    // person said.
    changes.retain(|change| {
        let given = ws.comes_back(&change.path);
        if !given {
            back.outside.push(change.path.clone());
            return false;
        }
        // Changed by a command, that asks for no file.
        let free = ws.takes(&change.path);
        if !free {
            back.taken.push(change.path.clone());
        }
        free
    });
    let verdict = ws.verdict(&changes, outcome.said(), &AtomicBool::new(false));
    // It goes away before the end is told.
    drop(copy);
    drop(ws);
    send(Update::Back(Box::new(back)));
    send(Update::Verdict(Box::new(verdict)));
    over(claim, &changes);
    send(Update::End(outcome, changes));
}

/// Does the task in `ws`: how it ended.
fn work(
    task: Task,
    mut relay: Relay,
    ws: &mut Workspace,
    cancel: &AtomicBool,
    answers: &Receiver<Approval>,
    send: &mut impl FnMut(Update),
) -> Outcome {
    ws.set_runs(task.runs.clone());
    if !ws.is_copy() {
        ws.set_elsewhere(task.elsewhere.clone());
    }
    ws.set_reach(task.reach.clone());
    if relay.has_others() {
        ws.set_legs(relay.all().to_vec());
    }
    if let Some(m) = task.memory.clone() {
        ws.set_memory(m);
    }
    if let Some(l) = task.lookup.clone() {
        ws.set_lookup(l);
    }
    let mut task = task;
    ws.set_sources(std::mem::take(&mut task.sources));
    let semantic = task.semantic.take();
    let searches = semantic.is_some();
    if let Some(s) = semantic {
        ws.set_semantic(s);
    }
    // Only for a mission that runs programs, in a folder that is trusted.
    let programs = relay.acts() && task.commands.may_run();
    let mut servers = match programs {
        true => open_servers(&task, ws, cancel, send),
        false => Servers::default(),
    };
    let trusted = task.commands.may_run();
    let mut always = Allowed {
        permit: task.commands.clone(),
        held: if trusted {
            Held::Withdrawn
        } else {
            Held::NotTrusted
        },
        said: false,
        commands: Default::default(),
        files: Default::default(),
        reads: Default::default(),
        meter: Meter::start(task.budget, task.spent),
        news: None,
    };
    let person = Person::new(answers);
    // Said at once: the model is not offered the commands, and may never try
    // one. Below this level none runs anyway, and the person asked for that.
    if !trusted && relay.acts() {
        always.hold(send);
    }
    let mut first = true;
    // Whether the last one asks for something to be corrected.
    let mut asked = false;
    let outcome = loop {
        if relay.has_others() {
            task.reach = relay.now().clone();
            ws.hand_to(task.reach.clone());
            send(Update::Turn(task.reach.specialty));
        }
        let changes = match relay.has_others() {
            true => ws.so_far(),
            false => Vec::new(),
        };
        let others = relay.told(&changes, ws.proof(&changes), task.room / 4);
        // What one that only answers may not use is not told to it.
        let served = match ws.may_run() {
            Ok(()) => servers.told(task.room / 6),
            Err(_) => String::new(),
        };
        let system = system(&task, relay.has_others(), searches, ws, &served);
        let start = ws.starts_from(cancel);
        // At most half of what the model takes: the rest is for its work.
        let taken = system.len() + brief(&task, ws, &start, "", &others).len();
        let room = context::room(task.room / 2, taken.min(task.room / 2), context::BESIDE);
        let beside = context::beside(task.beside.clone(), room);
        let brief = brief(&task, ws, &start, &ws.hide_parts(&beside.parts), &others);
        if !beside.sent.is_empty() && first {
            send(Update::Sent(beside.sent));
        }
        first = false;
        // The door hides the secrets of the request everywhere: the tools must
        // know them too, not to write dots over one.
        ws.hide(&brief);
        let history = vec![
            Message::new(Role::System, system),
            Message::new(Role::User, brief),
        ];
        let desk = Desk {
            ws,
            servers: &mut servers,
            person: &person,
            always: &mut always,
            cancel,
        };
        let (ended, again) = one(&task, history, desk, send);
        let Outcome::Done(said) = ended else {
            break ended;
        };
        if !relay.has_others() {
            break Outcome::Done(said);
        }
        let handed = Handed {
            specialty: task.reach.specialty,
            given: ws.handed(&said, cancel),
            said: said.clone(),
            again,
        };
        send(Update::Handed(Box::new(handed.clone())));
        if let Next::Over { again } = relay.hand(handed) {
            asked = again;
            break Outcome::Done(said);
        }
    };
    if relay.has_others() {
        ws.judge(relay.judged_by(), asked);
    }
    always.meter.tell(&person, send);
    ws.copies().rest();
    outcome
}
/// What the agents of a mission work with, one after the other.
struct Desk<'a> {
    ws: &'a mut Workspace,
    servers: &'a mut Servers,
    person: &'a Person<'a>,
    always: &'a mut Allowed,
    cancel: &'a AtomicBool,
}

/// The tools that only read: asked the same again while nothing changed, they
/// say the same.
const READS: &[&str] = &[
    "list_files",
    "read_file",
    "search",
    "symbols",
    "definition",
    "references",
    "uses",
    "hotspots",
    "experts",
    "graph",
    "tests",
    "dependencies",
    "history",
    "alerts",
    "changes",
    "semantic_search",
];

/// The work of one agent, from what it is told to its answer: how it ended,
/// and whether it asks for something to be corrected.
fn one(
    task: &Task,
    mut history: Vec<Message>,
    desk: Desk,
    send: &mut impl FnMut(Update),
) -> (Outcome, bool) {
    let Desk {
        ws,
        servers,
        person,
        always,
        cancel,
    } = desk;
    let mut idle = 0;
    let mut asked_for_words = false;
    let mut sent_back: Option<String> = None;
    let mut last: Option<Call> = None;
    // What was read since a file may have changed.
    let mut read: Vec<Call> = Vec::new();
    loop {
        if cancel.load(Ordering::Relaxed) {
            return (Outcome::Stopped, false);
        }
        // Another folder is open, or this one is not trusted any more:
        // nothing of the mission goes on running.
        if !always.permit.may_run() {
            servers.close();
        }
        let meter = &mut always.meter;
        meter.tell(person, send);
        for limit in [Limit::Steps, Limit::Tokens, Limit::Time] {
            if !meter.has_room(limit, person, cancel, send) {
                break;
            }
        }
        if cancel.load(Ordering::Relaxed) {
            return (Outcome::Stopped, false);
        }
        if let Some(limit) = meter.ended() {
            return (Outcome::Reached(limit), false);
        }
        send(Update::Step(meter.step()));
        let question = fit(&history, task.room);
        let reply = match ask(&task.provider, &question, ws.known(), cancel, send) {
            Ok((reply, tokens)) => {
                meter.tokens(tokens);
                reply
            }
            Err(_) if cancel.load(Ordering::Relaxed) => return (Outcome::Stopped, false),
            Err(e) => return (Outcome::Failed(e), false),
        };
        if cancel.load(Ordering::Relaxed) {
            return (Outcome::Stopped, false);
        }
        // The words before the action; what follows it is a guess.
        let found = protocol::locate(&reply);
        let (said, kept) = match &found {
            Some((_, at)) => (words(&reply[..at.start]), reply[..at.end].to_owned()),
            None => (words(&reply), reply.clone()),
        };
        let call = found.map(|(c, _)| c);
        if !said.is_empty() && call.as_ref().is_none_or(|c| c.tool != "finish") {
            send(Update::Said(said.clone()));
        }
        ws.hide(&kept);
        history.push(Message::new(Role::Assistant, kept));
        let Some(call) = call else {
            // A reply without an action: once, it is asked again; twice,
            // it is the answer.
            idle += 1;
            if idle >= 3 && !said.is_empty() {
                return (Outcome::Done(said), false);
            }
            history.push(Message::new(Role::User, NUDGE));
            continue;
        };
        idle = 0;
        if call.tool == "finish" {
            let speaks = |text: &String| text.chars().any(char::is_alphanumeric);
            let summary = call.text("summary").map(str::to_owned);
            let summary = summary.filter(speaks).unwrap_or(said);
            if !speaks(&summary) && !asked_for_words && always.meter.steps_left() > 0 {
                asked_for_words = true;
                history.push(Message::new(Role::User, NO_WORDS));
                continue;
            }
            // What the person would read of it is told to the agent first,
            // once: it may still put it right.
            let specialty = task.reach.specialty;
            let first = sent_back.is_none();
            if first && always.meter.steps_left() > 1 && specialty != Specialty::General {
                sent_back = Some(summary.clone());
                let runs = ws.may_run().is_ok();
                let lacks = ws
                    .handed(&summary, cancel)
                    .and_then(|given| given.lacks(runs));
                if let Some(lacks) = lacks {
                    let told = format!(
                        "The editor checked your work, and this is missing:\n{lacks}\nPut it right, then write finish again with all of your answer, not only what changes. What cannot be done, say why."
                    );
                    history.push(Message::new(Role::User, told));
                    continue;
                }
            }
            // Asked for all of its answer again, a small model may only say
            // that it is done: what it said first is not lost.
            let summary = match sent_back {
                Some(first) if summary.len() * 3 < first.len() => format!("{first}\n\n{summary}"),
                _ => summary,
            };
            return (Outcome::Done(summary), call.flag("again"));
        }
        let known = read.contains(&call);
        let again = last.as_ref() == Some(&call);
        match READS.contains(&call.tool.as_str()) {
            true if !known => read.push(call.clone()),
            true => {}
            false => read.clear(),
        }
        let (ok, result) = match act(&call, ws, servers, cancel, person, always, send) {
            Ok(r) => (true, r),
            Err(e) => (false, e),
        };
        if cancel.load(Ordering::Relaxed) {
            return (Outcome::Stopped, false);
        }
        if let Some(limit) = always.meter.ended() {
            send(Update::Result(ok, result));
            return (Outcome::Reached(limit), false);
        }
        // Whatever the tool, the secrets it shows are not for the model.
        let result = ws.hide(&result);
        send(Update::Result(ok, result.clone()));
        let mut told = format!(
            "Result of {} ({}):\n{result}",
            call.tool,
            if ok { "done" } else { "failed" }
        );
        if let Some(news) = always.news.take() {
            told.push_str(&format!("\n\n{news}"));
        }
        if again {
            told.push_str("\n\nYou did exactly this just before: do something else, or finish.");
        } else if known {
            told.push_str(
                "\n\nYou already asked exactly this, and changed nothing since: the answer is the same. Do something else, or finish.",
            );
        }
        let left = always.meter.steps_left();
        if left == 1 {
            // What was found would be lost with one more tool.
            told.push_str(
                "\n\nOne reply is left: make it finish, with all you found and what is left to do. Whatever else you would do now is lost.",
            );
        } else if left < 3 {
            told.push_str(&format!(
                "\n\n{left} steps left: finish soon, saying what is left to do."
            ));
        } else if always.meter.is_half() {
            told.push_str(&format!(
                "\n\nHalf of your steps are gone, {left} are left: look only for what the answer still needs, then finish."
            ));
        }
        history.push(Message::new(Role::User, told));
        last = Some(call);
    }
}

/// Starts the servers of the person, and tells them what came of each.
fn open_servers(
    task: &Task,
    ws: &mut Workspace,
    cancel: &AtomicBool,
    send: &mut impl FnMut(Update),
) -> Servers {
    if task.servers.is_empty() {
        return Servers::default();
    }
    let names = task.servers.iter().map(|s| s.name.clone());
    send(Update::Servers(names.collect()));
    let permit = task.commands.clone();
    let stop = || cancel.load(Ordering::Relaxed) || !permit.may_run();
    let root = ws.root().to_owned();
    Servers::open(&task.servers, &root, &task.root, stop, |name, came| {
        let came = came.map_err(|why| servers::hidden(why, |text| ws.hide(text)));
        send(Update::Served(name.to_owned(), came));
    })
}

/// Makes a change that was planned: its copy first, then the question when
/// there is one.
fn touch(
    ws: &mut Workspace,
    planned: Planned,
    person: &Person,
    cancel: &AtomicBool,
    send: &mut impl FnMut(Update),
) -> Result<String, String> {
    let copied = may_touch(ws, &planned, person, cancel, send)?;
    let path = planned.path().to_owned();
    let done = ws.apply(planned, copied);
    // Nothing when it is only proposed.
    let written = ws.written();
    if ws.is_copy() {
        if done.is_ok() {
            send(Update::InCopy(path));
        }
    } else if !written.is_empty() {
        send(Update::Changed(written));
    }
    done
}

/// Copies the file about to be changed or deleted, and asks the person when
/// that cannot be, or when a private file is deleted. One question at most.
/// The copy; none in review, and when the person accepts the loss.
fn may_touch(
    ws: &Workspace,
    planned: &Planned,
    person: &Person,
    cancel: &AtomicBool,
    send: &mut impl FnMut(Update),
) -> Result<Option<Copied>, String> {
    let delete = planned.deletes();
    let mut path = told_apart(ws, planned.path(), is_private)?;
    let kept = ws.keep(planned);
    let target = Target {
        private: is_private(&path),
        ..rule::here()
    };
    let copy = match &kept {
        Ok(Some(_)) => Backup::Kept,
        // The disk does not change now.
        Ok(None) => Backup::Reviewed,
        Err(_) => Backup::None,
    };
    let asked = rule::asks(&match delete {
        true => Wish::Delete(target, copy),
        false => Wish::Write(target, copy),
    });
    let (copied, why) = match (kept, asked) {
        (Ok(copied), false) => return Ok(copied),
        (Ok(copied), true) => (copied, Why::Private),
        (Err(why), _) => (None, Why::NotKept(why)),
    };
    if planned.link().is_some() && path != planned.path() {
        // Only the link goes: the person is told both.
        path = format!("{} → {path}", planned.path());
    }
    send(Update::ApproveTouch { path, delete, why });
    // There is no « always » here: each file is another loss.
    let answer = person.answer(cancel, None);
    if matches!(answer, Some(Approval::Once | Approval::Always)) {
        return Ok(copied);
    }
    if let Some(copied) = copied {
        // The file is still there: a second one with the keys serves nobody.
        ws.copies().give_up(copied);
    }
    Err(match answer {
        Some(_) => tools::not_written(planned.path(), delete),
        None => "Stopped.".into(),
    })
}

/// Does an action.
fn act(
    call: &Call,
    ws: &mut Workspace,
    servers: &mut Servers,
    cancel: &AtomicBool,
    person: &Person,
    always: &mut Allowed,
    send: &mut impl FnMut(Update),
) -> Result<String, String> {
    if matches!(
        call.tool.as_str(),
        "run" | "run_tests" | "measure" | "server_tool"
    ) {
        always.may_start(send)?;
    }
    let path = call.text("path").unwrap_or("").to_owned();
    let need = |name: &str| -> Result<String, String> {
        call.text(name)
            .map(str::to_owned)
            .ok_or_else(|| format!("{} needs \"{name}\"", call.tool))
    };
    match call.tool.as_str() {
        "list_files" => {
            let shown = if path.is_empty() {
                ".".to_owned()
            } else {
                path.clone()
            };
            send(Update::Act(Act::List(shown)));
            ws.list(&path, call.number("depth").unwrap_or(2))
        }
        "read_file" => {
            let p = need("path")?;
            allowed_read(ws, &p, person, cancel, always, send)?;
            let (start, end) = (call.number("start"), call.number("end"));
            let range = start
                .or(end)
                .map(|_| (start.unwrap_or(1), end.unwrap_or(0)));
            send(Update::Act(Act::Read(p.clone(), range)));
            ws.read(&p, start, end).map(|(text, _)| text)
        }
        "search" => {
            let q = need("query")?;
            send(Update::Act(Act::Search(q.clone())));
            ws.search(&q, &path, call.flag("regex"), cancel)
        }
        "symbols" => {
            let q = call.text("query").unwrap_or("").to_owned();
            let shown = if q.trim().is_empty() {
                path.clone()
            } else {
                q.clone()
            };
            send(Update::Act(Act::Symbols(shown)));
            ws.symbols(&q, &path, cancel)
        }
        "definition" => {
            let name = need("symbol")?;
            send(Update::Act(Act::Definition(name.clone())));
            ws.definition(&name, cancel)
        }
        "hotspots" | "experts" | "graph" | "tests" | "dependencies" | "history" => {
            use vyron_understand::brief::Fact;
            let fact = match call.tool.as_str() {
                "hotspots" => Fact::Hotspots,
                "experts" => Fact::Experts,
                "graph" => Fact::Graph,
                "tests" => Fact::Tests,
                "dependencies" => Fact::Dependencies,
                _ => Fact::History,
            };
            send(Update::Act(Act::Project(call.tool.clone(), path.clone())));
            let told = ws.project_fact(fact, &path, cancel)?;
            if fact == Fact::Graph {
                ws.was_placed(&path);
            }
            Ok(told)
        }
        "alerts" => {
            send(Update::Act(Act::Project(call.tool.clone(), path.clone())));
            ws.alerts_of(&path, cancel)
        }
        "changes" => {
            send(Update::Act(Act::Project(call.tool.clone(), path.clone())));
            let which = match call.flag("branch") {
                true => tools::Which::Branch,
                false => ws.reviewed_first(),
            };
            ws.changes_of(&path, which, call.number("start"))
        }
        "semantic_search" => {
            let q = need("query")?;
            send(Update::Act(Act::Semantic(q.clone())));
            ws.semantic_search(&q, &path, cancel)
        }
        "references" => {
            let name = need("symbol")?;
            send(Update::Act(Act::References(name.clone())));
            ws.references(&name, &path, cancel)
        }
        "uses" => {
            let name = need("symbol")?;
            send(Update::Act(Act::Uses(name.clone())));
            ws.uses(&name, &path, cancel)
        }
        "edit_file" => {
            let p = need("path")?;
            let old = need("old")?;
            let new = call.text("new").unwrap_or("").to_owned();
            send(Update::Act(Act::Edit(p.clone())));
            let file = allowed_file(ws, &p, Wish::Write, person, cancel, always, send)?;
            let planned = ws.plan_edit(&p, &old, &new, call.flag("all"))?;
            let done = touch(ws, planned, person, cancel, send)?;
            always.meter.changed(file);
            Ok(done)
        }
        "write_file" => {
            let p = need("path")?;
            let content = need("content")?;
            send(Update::Act(Act::Write(p.clone(), !ws.has_file(&p))));
            let file = allowed_file(ws, &p, Wish::Write, person, cancel, always, send)?;
            let planned = ws.plan_write(&p, &content)?;
            let done = touch(ws, planned, person, cancel, send)?;
            always.meter.changed(file);
            Ok(done)
        }
        "delete_file" => {
            let p = need("path")?;
            send(Update::Act(Act::Delete(p.clone())));
            ws.may_delete()?;
            let file = allowed_file(ws, &p, Wish::Delete, person, cancel, always, send)?;
            let planned = ws.plan_delete(&p)?;
            let done = touch(ws, planned, person, cancel, send)?;
            always.meter.changed(file);
            Ok(done)
        }
        "run" | "measure" => {
            let command = need("command")?;
            let measured = call.tool == "measure";
            send(Update::Act(match measured {
                true => Act::Measure(command.clone()),
                false => Act::Run(command.clone()),
            }));
            ws.may_run()?;
            let online = ws.is_walled() && call.flag("network");
            let turn = allowed_command(ws, (&command, online), person, cancel, always, send)?;
            // The answer took its time: the folder may have changed.
            always.may_start(send)?;
            always.meter.command();
            let told = tell_named(ws, &command, send);
            ws.command_runs();
            let ran = match measured {
                true => ws.measure(&command, online, &always.permit, COMMAND_LIMIT, cancel),
                false => ws.run(&command, online, &always.permit, COMMAND_LIMIT, cancel),
            };
            let mut around = around(turn, ran.is_ok());
            if ran.is_err() {
                around.extend(ws.version_asked(&command));
            }
            by_command(ws, send);
            let (Ok(out) | Err(out)) = &ran;
            tell_shown(ws, &command, out, &told, send);
            ws.copies().after_command();
            // The command may have changed any file.
            ws.forget_symbols();
            ran.map(|said| said + &around)
                .map_err(|said| said + &around)
        }
        "run_tests" => {
            let (command, untested) = match call.text("command").map(str::trim) {
                Some(c) if !c.is_empty() => (c.to_owned(), None),
                _ => (ws.test_command(&path)?, ws.untested(&path)),
            };
            send(Update::Act(Act::Test(command.clone())));
            ws.may_run()?;
            let online = ws.is_walled() && call.flag("network");
            let turn = allowed_command(ws, (&command, online), person, cancel, always, send)?;
            always.may_start(send)?;
            always.meter.command();
            let told = tell_named(ws, &command, send);
            let ran = ws.run_tests(&command, online, &always.permit, cancel);
            let passed = ran.as_ref().is_ok_and(|(run, _)| proof::passed(run));
            let mut around = around(turn, passed);
            if !passed {
                around.extend(ws.version_asked(&command));
            }
            by_command(ws, send);
            ws.copies().after_command();
            let (run, mut text) = ran?;
            if let Some(why) = untested {
                text = format!("{text}\n{why}");
            }
            text.push_str(&around);
            tell_shown(ws, &command, &text, &told, send);
            ws.forget_symbols();
            send(Update::Tested(Box::new(run)));
            if passed { Ok(text) } else { Err(text) }
        }
        "server_tool" => {
            let (server, tool) = (need("server")?, need("name")?);
            let arguments = given(call)?;
            // Nobody is asked about a tool that is not there.
            servers.find(&server, &tool)?;
            send(Update::Act(Act::Server(server.clone(), tool.clone())));
            ws.may_run()?;
            let shown = serde_json::to_string_pretty(&arguments).unwrap_or_default();
            let asked = Asked {
                key: format!("\0{server}\0{tool}"),
                walled: None,
                question: &|copies| Update::ApproveTool {
                    server: server.clone(),
                    tool: tool.clone(),
                    arguments: shown.clone(),
                    copies,
                },
                refused: "The person refused to use this tool. Do not ask for it again: go on without it, or finish.",
            };
            let turn = allowed(ws, &asked, person, cancel, always, send)?;
            always.may_start(send)?;
            always.meter.command();
            for path in private_texts(ws, &arguments) {
                send(Update::PrivateRead(path));
            }
            ws.command_runs();
            let permit = always.permit.clone();
            let stop = || cancel.load(Ordering::Relaxed) || !permit.may_run();
            let said = servers.call(&server, &tool, &arguments, &stop);
            drop(turn);
            // It is a program like another: it may have changed anything.
            by_command(ws, send);
            ws.copies().after_command();
            ws.forget_symbols();
            said
        }
        other => Err(format!("{other} is not a tool")),
    }
}

/// Asks whether a command runs: see [`allowed`].
fn allowed_command(
    ws: &Workspace,
    (command, online): (&str, bool),
    person: &Person,
    cancel: &AtomicBool,
    always: &mut Allowed,
    send: &mut impl FnMut(Update),
) -> Result<Turn, String> {
    let asked = Asked {
        key: command.trim().to_owned(),
        walled: ws.is_walled().then_some(online),
        question: &|copies| Update::Approve {
            command: command.to_owned(),
            copies,
        },
        refused: "The person refused to run this command. Do not ask for it again: go on without it, or finish.",
    };
    allowed(ws, &asked, person, cancel, always, send)
}

/// What the tool of a server is given: an object, or one written as a text.
/// A secret hidden from the model is not sent as dots.
fn given(call: &Call) -> Result<serde_json::Value, String> {
    use serde_json::Value;
    let given = match call.args.get("arguments") {
        None | Some(Value::Null) => Value::Object(Default::default()),
        Some(Value::String(text)) => serde_json::from_str(text).unwrap_or(Value::Null),
        Some(given) => given.clone(),
    };
    if !given.is_object() {
        return Err("\"arguments\" is a JSON object, with what the tool takes".into());
    }
    if given.to_string().contains("••••") {
        return Err("•••• stands for a secret hidden from you: it cannot be sent. Go on without it, or finish and say what the person has to do.".into());
    }
    Ok(given)
}

/// The private files that the texts given to a tool name.
fn private_texts(ws: &Workspace, given: &serde_json::Value) -> BTreeSet<String> {
    use serde_json::Value;
    match given {
        Value::String(text) => private_run::named(ws.root(), text),
        Value::Array(all) => all.iter().flat_map(|v| private_texts(ws, v)).collect(),
        Value::Object(all) => all.values().flat_map(|v| private_texts(ws, v)).collect(),
        _ => BTreeSet::new(),
    }
}

/// What the model is told of what VYRON ran before and during a command: why
/// it took so long, or what may have made it fail. Its turn is over.
fn around(turn: Turn, went_well: bool) -> String {
    let beside = turn.place.beside();
    let mut out = String::new();
    if let Some((who, waited)) = turn.waited {
        out.push_str(&format!(
            "\nIt waited {} s before it started: {} was running in this project.",
            waited.as_secs(),
            who.name()
        ));
    }
    if !went_well && !beside.is_empty() {
        let names: Vec<_> = beside.iter().map(|who| who.name()).collect();
        out.push_str(&format!(
            "\n{} was running at the same time: it may have slowed this down, or be why it failed.",
            names.join(", ")
        ));
    }
    out
}

/// Tells what a command did, whether it failed or not: nobody knows, and it
/// may be anything. In a copy, the project is as it was.
fn by_command(ws: &Workspace, send: &mut impl FnMut(Update)) {
    if !ws.is_copy() {
        send(Update::Changed(Changes::anything_in(By::Agent, ws.root())));
    }
}

/// Tells the private files a command names, before it runs: it may take
/// them away. Gives them back.
fn tell_named(ws: &Workspace, command: &str, send: &mut impl FnMut(Update)) -> BTreeSet<String> {
    // Behind the wall, it reads none.
    if ws.is_walled() {
        return BTreeSet::new();
    }
    let named = private_run::named(ws.root(), command);
    for path in &named {
        send(Update::PrivateRead(path.clone()));
    }
    named
}

/// Tells the private files a command showed, besides those told: the ones it
/// printed lines of, and the ones it names that it made itself.
fn tell_shown(
    ws: &Workspace,
    command: &str,
    output: &str,
    told: &BTreeSet<String>,
    send: &mut impl FnMut(Update),
) {
    if ws.is_walled() {
        return;
    }
    let mut shown = private_run::named(ws.root(), command);
    shown.extend(private_run::printed(ws.root(), command, output));
    for path in shown.difference(told) {
        send(Update::PrivateRead(path.clone()));
    }
}

/// What the person allowed for the rest of the task: those commands, and
/// those files that run code. « Always » is for the one asked about, never
/// for every command after it.
#[derive(Debug)]
struct Allowed {
    /// With what the person knew had no copy.
    commands: std::collections::HashMap<(String, bool), Accepted>,
    files: std::collections::HashSet<String>,
    reads: std::collections::HashSet<String>,
    /// Whether a command may run at all, whatever the person says of it.
    permit: Permit,
    /// Why not, when it may not.
    held: Held,
    /// The person was told so.
    said: bool,
    /// What the mission spends.
    meter: Meter,
    /// What another agent changed, not told to the model yet.
    news: Option<String>,
}

impl Allowed {
    /// Refuses to start anything while the project may not run. Asked just
    /// before each start, and before the person is asked for nothing.
    fn may_start(&mut self, send: &mut impl FnMut(Update)) -> Result<(), String> {
        if rule::may_start(self.permit.may_run()) {
            return Ok(());
        }
        self.hold(send);
        Err(self.held.told().into())
    }

    /// Tells the person why nothing runs, once.
    fn hold(&mut self, send: &mut impl FnMut(Update)) {
        if !std::mem::replace(&mut self.said, true) {
            send(Update::Held(self.held));
        }
    }
}

/// Whether a file of the project runs code when the project is built,
/// tested, or pushed: a build script, a manifest with scripts, a Makefile,
/// a script, the settings of VYRON or of Cargo, and every file of the
/// continuous integration, of the one list of [`vyron_understand::ci`].
pub fn runs_code(path: &str) -> bool {
    let lower = vyron_understand::ci::spelled(path);
    let name = lower.rsplit('/').next().unwrap_or(&lower);
    const NAMES: [&str; 24] = [
        "build.rs",
        "cargo.toml",
        "package.json",
        "makefile",
        "gnumakefile",
        "cmakelists.txt",
        "justfile",
        "rakefile",
        "gemfile",
        "setup.py",
        "conftest.py",
        "pyproject.toml",
        "noxfile.py",
        "tox.ini",
        "build.gradle",
        "build.gradle.kts",
        "settings.gradle",
        "pom.xml",
        "dockerfile",
        "docker-compose.yml",
        ".envrc",
        ".pre-commit-config.yaml",
        "vite.config.js",
        // Its steps run commands, and some are given the keys of the person.
        "vyron.workflow.toml",
    ];
    const EXTENSIONS: [&str; 6] = [".sh", ".bash", ".zsh", ".ps1", ".bat", ".cmd"];
    const FOLDERS: [&str; 5] = [
        ".cargo/",
        ".vyron/",
        ".husky/",
        ".vscode/",
        ".devcontainer/",
    ];
    vyron_understand::ci::is_ci_file(path)
        || NAMES.contains(&name)
        || EXTENSIONS.iter().any(|e| name.ends_with(e))
        || FOLDERS
            .iter()
            .any(|f| lower.starts_with(f) || lower.contains(&format!("/{f}")))
}

/// Whether a variable of the environment holds a secret, and is kept from
/// the commands and the tests of the agent (their output goes to the model).
pub fn private_variable(name: &str) -> bool {
    // Some are the end of another word: `PGPASSWORD`. Not `PWD`, the folder
    // a shell is in.
    const ENDS: [&str; 8] = [
        "_KEY",
        "APIKEY",
        "TOKEN",
        "SECRET",
        "PASSWORD",
        "PASSWD",
        "PASSPHRASE",
        "_PWD",
    ];
    // Others only whole: `SSH_ASKPASS` is a program.
    const WORDS: [&str; 9] = [
        "PASS",
        "CREDENTIAL",
        "CREDENTIALS",
        "CREDS",
        "SECRETS",
        "JWT",
        "PAT",
        "AUTH",
        "COOKIE",
    ];
    // What may still come after, to say which one it is: `DB_PASSWORD_PROD`.
    const WHICH: [&str; 14] = [
        "PROD",
        "PRODUCTION",
        "LIVE",
        "STAGING",
        "PREPROD",
        "DEV",
        "DEVELOPMENT",
        "LOCAL",
        "TEST",
        "SANDBOX",
        "CI",
        "OLD",
        "NEW",
        "BACKUP",
    ];
    let upper = name.to_ascii_uppercase();
    let mut said = upper.as_str();
    // A number does not say so: Git reads `GIT_CONFIG_KEY_0`, a name.
    while let Some((before, last)) = said.rsplit_once('_')
        && WHICH.contains(&last)
    {
        said = before;
    }
    ENDS.iter().any(|end| said.ends_with(end))
        || WORDS.contains(&said.rsplit('_').next().unwrap_or_default())
        || upper.contains("API_KEY")
        || upper.contains("SECRET_")
        || upper.contains("ACCESS_KEY")
}

/// The variables of VYRON that hold a secret, by their name, and their values.
pub(crate) fn private_variables() -> impl Iterator<Item = (OsString, OsString)> {
    std::env::vars_os().filter(|(name, _)| private_variable(&name.to_string_lossy()))
}

/// The values no model may read, for the project at `root`: those of the
/// variables that hold a secret, and the passwords the others give among
/// other things. The address of a base is left to the commands and to the
/// tests, that need it; what they print of its password is hidden.
pub fn private_values(root: &Path) -> Known {
    values_of(std::env::vars_os(), root)
}

fn values_of(variables: impl Iterator<Item = (OsString, OsString)>, root: &Path) -> Known {
    // `.` has no name.
    let root = root.canonicalize().unwrap_or_else(|_| root.to_owned());
    let mut known = Known::default();
    for (name, value) in variables {
        let text = value.to_string_lossy();
        if !private_variable(&name.to_string_lossy()) {
            known.add(&text, &Hidden::of(&text));
            continue;
        }
        // Some only say where a key is, or in which folder a shell was, from
        // the root or not, and a base for trials has the name of the project
        // for a password: hidden, no path could be read.
        let name = root.file_name().is_some_and(|name| *name == *value);
        if !name && !root.join(&value).exists() {
            known.add_value(&text);
        }
    }
    known
}

/// The path of a file relative to the root; the one a link leads to, when
/// that is the one `asked` about: the person is told what it really is.
fn told_apart(ws: &Workspace, path: &str, asked: impl Fn(&str) -> bool) -> Result<String, String> {
    let (_, relative) = ws.resolve(path)?;
    if asked(&relative) {
        return Ok(relative);
    }
    Ok(ws.behind(path).filter(|p| asked(p)).unwrap_or(relative))
}

/// Asks the person before a private file is read and sent to the model.
fn allowed_read(
    ws: &Workspace,
    path: &str,
    person: &Person,
    cancel: &AtomicBool,
    always: &mut Allowed,
    send: &mut impl FnMut(Update),
) -> Result<(), String> {
    // Nobody is asked for a file that is not there.
    ws.may_be_here(path)?;
    let relative = told_apart(ws, path, is_private)?;
    if rule::may_read(is_private(&relative)) || always.reads.contains(&relative) {
        return Ok(());
    }
    send(Update::ApproveRead(relative.clone()));
    match person.answer(cancel, None) {
        Some(Approval::Once) => Ok(()),
        Some(Approval::Always) => {
            always.reads.insert(relative);
            Ok(())
        }
        Some(Approval::Refused) => Err(format!(
            "The person refused that you read {relative}: it is private (keys, passwords). Do not ask for it again: go on without it, or finish."
        )),
        None => Err("Stopped.".into()),
    }
}

/// Takes a file for this mission, after the agent that has it. What it read
/// of the file is not true any more when that one changed it: it reads it
/// again first.
fn after_the_others(
    ws: &mut Workspace,
    path: &str,
    person: &Person,
    cancel: &AtomicBool,
    always: &mut Allowed,
    send: &mut impl FnMut(Update),
) -> Result<(), String> {
    let since = Instant::now();
    let mut waited = false;
    let taken = ws.take(path, cancel, &mut |queue| {
        waited = true;
        send(Update::Queued(Some(queue)));
    });
    if waited {
        person.waited(since);
        send(Update::Queued(None));
    }
    let Some(changed) = taken? else {
        return Ok(());
    };
    if changed.iter().any(|other| other == path) {
        return Err(format!(
            "Another agent changed this while you waited for {path}: {}. Nothing was done yet, and {path} is yours now: read it again, then make your change on what it holds.",
            some(&changed)
        ));
    }
    if !changed.is_empty() {
        always.news = Some(format!(
            "While you waited, another agent changed: {}. Read them again before you rely on them.",
            some(&changed)
        ));
    }
    Ok(())
}

/// The first of these files, and how many more.
fn some(files: &[String]) -> String {
    const SHOWN: usize = 20;
    let shown = files.iter().take(SHOWN).cloned().collect::<Vec<_>>();
    match files.len().saturating_sub(SHOWN) {
        0 => shown.join(", "),
        more => format!("{}, and {more} more", shown.join(", ")),
    }
}

/// Asks the person before a file that runs code is changed, out of review
/// (in review, every change waits for them anyway), or when one more file is
/// too many. The path of the file in the project.
fn allowed_file(
    ws: &mut Workspace,
    path: &str,
    wish: fn(Target, Backup) -> Wish,
    person: &Person,
    cancel: &AtomicBool,
    always: &mut Allowed,
    send: &mut impl FnMut(Update),
) -> Result<String, String> {
    // First what no answer changes: nobody is asked for nothing.
    ws.may_change(
        path,
        matches!(wish(rule::here(), Backup::Later), Wish::Delete(..)),
    )?;
    // Alone, what would run it is behind the wall too, and it is not ticked
    // for the person at the end.
    let alone = ws.is_copy() && ws.is_walled() && ws.level() == Autonomy::Alone;
    let copy = match ws.is_reviewed() || alone {
        true => Backup::Reviewed,
        false => Backup::Later,
    };
    // What the workflows say they run in the project is theirs too.
    let leads = vyron_understand::ci::leads(ws.root());
    let runs = |p: &str| runs_code(p) || vyron_understand::ci::is_led_to(p, &leads);
    ws.may_be_here(path)?;
    let relative = told_apart(ws, path, runs)?;
    after_the_others(ws, &relative, person, cancel, always, send)?;
    let target = Target {
        runs_code: runs(&relative),
        ..rule::here()
    };
    if !always.meter.has_changed(&relative)
        && !always.meter.has_room(Limit::Files, person, cancel, send)
    {
        return Err(mission::ENDED.into());
    }
    if !rule::asks(&wish(target, copy)) || always.files.contains(&relative) {
        return Ok(relative);
    }
    send(Update::ApproveFile(relative.clone()));
    match person.answer(cancel, None) {
        Some(Approval::Once) => Ok(relative),
        Some(Approval::Always) => {
            always.files.insert(relative.clone());
            Ok(relative)
        }
        Some(Approval::Refused) => Err(format!(
            "The person refused that you change {relative}: it runs code when the project is built or tested. Do not ask for it again: go on without it, or finish."
        )),
        None => Err("Stopped.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_task_keeps_its_request_and_its_last_steps() {
        let mut history = vec![
            Message::new(Role::System, "rules"),
            Message::new(Role::User, "the request"),
        ];
        for i in 0..20 {
            history.push(Message::new(Role::Assistant, format!("step {i}")));
            history.push(Message::new(
                Role::User,
                format!("result {i} {}", "x".repeat(2000)),
            ));
        }
        let fitted = fit(&history, 20_000);
        assert_eq!(fitted[0].content, "rules");
        assert_eq!(fitted[1].content, "the request");
        assert_eq!(
            fitted.last().unwrap().content,
            history.last().unwrap().content
        );
        assert!(
            fitted[2]
                .content
                .starts_with("(Earlier steps were left out.)")
        );
        assert!(fitted.iter().map(|m| m.content.len()).sum::<usize>() <= 20_100);
        // Replies and results still alternate.
        for pair in fitted[2..].chunks(2) {
            assert_eq!(pair[0].role, Role::Assistant);
        }
    }

    #[test]
    fn the_password_of_an_address_is_known_without_its_address() {
        // Made here: it opens nothing.
        let password = "Zq8vRt2p".repeat(2);
        let given = [
            (
                "DATABASE_URL",
                format!("postgres://nora:{password}@db.internal/shop"),
            ),
            ("EDITOR", "vyron --wait".to_owned()),
            (
                "TRIAL_URL",
                "postgres://shop:shop@localhost/shop".to_owned(),
            ),
        ];
        let given = given.map(|(name, value)| (name.into(), value.into()));
        let mut known = values_of(given.into_iter(), Path::new("/work/shop"));
        let said = format!("nora could not sign in with {password} on db.internal");
        assert_eq!(
            known.hide(&said, 0..said.len()),
            "nora could not sign in with •••• on db.internal"
        );
        // What is in every sentence of the project stays there to read.
        let plain = "vyron opens /work/shop on localhost for nora";
        assert_eq!(known.hide(plain, 0..plain.len()), plain);
    }
}
