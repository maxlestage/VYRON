//! The Git of the other computer: it runs there, in the folder open, once the
//! person said yes for it. It has a connection of its own: neither a search
//! nor a file that comes waits for it.
//!
//! The Git view, the margins, the differences and the history ask it, always
//! in a task that says so (`vyron_git::elsewhere`): any other tool finds no
//! repository, as before. What changes something waits until what was saved
//! here is there; what it did is then looked at.

use super::line::{Cannot, Connecting};
use super::*;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use vyron_git::GitError;
use vyron_git::elsewhere::{self, Answer, Asked, There};
use vyron_panels::git::Touches;
use vyron_ssh::commands::{Done, Order, Shell};

/// The most Git may answer at once.
const MOST: usize = 64 * 1024 * 1024;
/// How long after its connection fell another one is made.
const AFTER: f64 = 5.0;
/// What `sh` says of a program that is not there.
const NO_PROGRAM: i32 = 127;

/// The Git of a folder there, and its connection.
pub(super) struct GitThere {
    shell: Mutex<Shell>,
    folder: String,
    computer: String,
    stop: AtomicBool,
    over: AtomicBool,
    t: &'static vyron_core::Strings,
}

impl GitThere {
    fn run(&self, order: &Order) -> Result<Done, GitError> {
        let failed = |why: String| Err(GitError::Failed(why));
        let Ok(mut shell) = self.shell.lock() else {
            self.over.store(true, Ordering::Relaxed);
            return failed(words::fault(&vyron_ssh::Fault::Lost, self.t));
        };
        let done = shell.run(order, MOST, &self.stop);
        self.over.store(shell.is_over(), Ordering::Relaxed);
        match done {
            Ok(done) if done.code == NO_PROGRAM => {
                failed(fill(self.t.ss_git_missing, &[&self.computer]))
            }
            Ok(done) => Ok(done),
            Err(fault) => failed(words::fault(&fault, self.t)),
        }
    }

    fn is_over(&self) -> bool {
        self.over.load(Ordering::Relaxed)
    }
}

impl There for GitThere {
    fn git(&self, asked: Asked) -> Result<Answer, GitError> {
        let folder = match asked.folder.is_empty() {
            true => self.folder.clone(),
            false => format!("{}/{}", self.folder.trim_end_matches('/'), asked.folder),
        };
        let mut order = Order::new(folder, "git").words(asked.words);
        for (name, value) in asked.variables {
            order = order.variable(name, value);
        }
        if let Some(input) = asked.input {
            order = order.input(input);
        }
        let done = self.run(&order)?;
        Ok(Answer {
            code: done.code,
            out: done.out,
            said: done.said,
        })
    }

    fn lines(&self, folder: &str, files: &[&str]) -> Result<String, GitError> {
        // With two files at least, each line comes after the name of its own.
        let order = Order::new(folder, "grep").words(["-s", "", "--"]);
        let order = order.words(files.iter().copied()).word("/dev/null");
        let said = String::from_utf8_lossy(&self.run(&order)?.out).into_owned();
        let named = |line: &str| {
            let of = |file: &&str| line.strip_prefix(*file).is_some_and(|l| l.starts_with(':'));
            files.iter().any(of)
        };
        // « Binary file … matches »: what it holds is not known.
        match said.lines().find(|line| !named(line)) {
            Some(other) => Err(GitError::Failed(other.to_owned())),
            None => Ok(said),
        }
    }
}

/// Whether a command that changes something may start.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Turn {
    /// What was saved here is still leaving.
    Waits,
    Goes,
    /// Why it does not.
    Not(String),
}

/// The turn of a command, that waits for it in its task.
#[derive(Clone)]
pub(crate) struct Go(Arc<Mutex<Turn>>);

impl Go {
    fn new() -> Go {
        Go(Arc::new(Mutex::new(Turn::Waits)))
    }

    fn turn(&self) -> Turn {
        let turn = self.0.lock();
        turn.map_or(Turn::Not(String::new()), |turn| turn.clone())
    }

    /// Says it, once.
    fn say(&self, turn: Turn) {
        if let Ok(mut now) = self.0.lock()
            && *now == Turn::Waits
        {
            *now = turn;
        }
    }

    /// Waits for it, then runs `work`.
    pub(crate) fn then<T>(
        &self,
        work: impl FnOnce() -> Result<T, GitError>,
    ) -> Result<T, GitError> {
        loop {
            match self.turn() {
                Turn::Waits => std::thread::sleep(Duration::from_millis(20)),
                Turn::Goes => return elsewhere::changing(work),
                Turn::Not(why) => return Err(GitError::Failed(why)),
            }
        }
    }
}

/// Git there, for the project open.
#[derive(Default)]
pub(crate) struct GitLine {
    there: Option<Arc<GitThere>>,
    pub(super) connecting: Option<Connecting<Shell>>,
    /// Why there is none, until the person asks again.
    failed: Option<String>,
    again_at: f64,
    /// A command that changes something, from the click to its end.
    going: Option<Go>,
    /// It may have changed any file: they are looked at again.
    looks: bool,
    /// The file whose differences are shown, that was asked for.
    pub(super) wanted: Option<PathBuf>,
}

impl GitLine {
    /// Whether Git changes something there now: nothing else does.
    pub(super) fn is_acting(&self) -> bool {
        let turn = self.going.as_ref().map(Go::turn);
        matches!(turn, Some(Turn::Goes))
    }

    /// Whether everything is to be looked at again; asked once.
    pub(super) fn takes_look(&mut self) -> bool {
        !self.is_acting() && std::mem::take(&mut self.looks)
    }

    /// The files are connected again: it is tried again too.
    pub(super) fn again(&mut self) {
        self.failed = None;
        self.again_at = 0.0;
    }
}

/// Nobody asks this computer any more, and what runs there stops.
fn leave(there: &Arc<GitThere>) {
    there.stop.store(true, Ordering::Relaxed);
    let there: Arc<dyn There> = there.clone();
    elsewhere::remove(&there);
}

impl Drop for GitLine {
    fn drop(&mut self) {
        // It would wait for ever.
        if let Some(go) = &self.going {
            go.say(Turn::Not(String::new()));
        }
        if let Some(there) = &self.there {
            leave(there);
        }
        if let Some(connecting) = &mut self.connecting {
            connecting.stop();
        }
    }
}

/// Where the Git of the project is, for its view.
pub(crate) enum GitIs {
    /// No repository begins in this folder.
    None,
    /// The person is asked whether a program may run there.
    Asks,
    Connecting,
    /// There is no connection with the computer.
    Away,
    Failed(String),
    /// It answers.
    There,
}

impl Workbench {
    /// Where the Git of the project open on another computer is; none for a
    /// project of this one.
    pub(crate) fn ssh_git(&self) -> Option<GitIs> {
        let p = self.ssh.project()?;
        let git = &p.programs.git;
        Some(match p.list() {
            Some(list) if !list.git => GitIs::None,
            _ if !self.may_run_there() => GitIs::Asks,
            _ if let Some(why) = &git.failed => GitIs::Failed(why.clone()),
            _ if git.there.as_ref().is_some_and(|there| !there.is_over()) => GitIs::There,
            _ if p.is_connected() || p.connecting.is_some() => GitIs::Connecting,
            _ => GitIs::Away,
        })
    }

    /// Whether the Git of the project open can be asked now.
    pub(crate) fn git_answers(&self) -> bool {
        matches!(self.ssh_git(), None | Some(GitIs::There))
    }

    /// Why Git does not answer in a project of another computer; or, when it
    /// does, why what asks it here cannot.
    pub(crate) fn ssh_git_why(&self) -> Option<String> {
        let (is, p) = (self.ssh_git()?, self.ssh.project()?);
        let t = self.strings();
        let text = match is {
            GitIs::None => return None,
            GitIs::Failed(why) => return Some(why),
            GitIs::Asks => t.ss_git_asks,
            GitIs::Connecting => t.ss_connecting,
            GitIs::Away => t.ss_offline,
            GitIs::There => t.ss_git_not_here,
        };
        Some(fill(text, &[&p.computer()]))
    }

    /// The person asks for Git again.
    pub(crate) fn ssh_git_again(&mut self) {
        if let Some(p) = &mut self.ssh.project {
            p.programs.git.again();
        }
        self.git.state.error = None;
        self.git_refresh();
    }

    /// Follows the connection of Git, and gives their turn to the commands.
    pub(super) fn ssh_git_poll(&mut self) {
        // Those of the projects closed end what they do.
        let git = &self.git.state;
        if git.action.is_none() && git.elsewhere.is_empty() {
            self.ssh.git_parting.drain(..).for_each(|g| leave(&g));
        }
        let (now, t) = (self.now, self.strings());
        let (allowed, written) = (self.may_run_there(), self.ssh_all_is_written());
        let ssh = self.ssh_program();
        let (repaint, wake) = (self.repaint.clone(), self.waker());
        let Some(p) = &mut self.ssh.project else {
            return;
        };
        let connected = p.is_connected();
        let computer = p.computer().to_owned();
        let git = &mut p.programs.git;
        if let Some(there) = git.there.take_if(|there| there.is_over()) {
            leave(&there);
            git.again_at = now + AFTER;
        }
        // A command waits for what was saved to be there.
        if git
            .going
            .as_ref()
            .is_some_and(|go| go.turn() == Turn::Waits)
        {
            let sends = matches!(p.job.as_ref().map(|job| &job.doing), Some(Doing::Sending));
            let leaves = !written || p.recount || sends || p.is_leaving();
            let turn = if !connected {
                Some(Turn::Not(fill(t.ss_git_left, &[&computer])))
            } else if leaves {
                None
            } else if let Some(file) = p.stuck.keys().next() {
                Some(Turn::Not(fill(t.ss_git_stuck, &[file, &computer])))
            } else {
                Some(Turn::Goes)
            };
            if let (Some(turn), Some(go)) = (turn, &p.programs.git.going) {
                go.say(turn);
            }
        }
        let git = &mut p.programs.git;
        if let Some(connecting) = &mut git.connecting {
            let ended = connecting.follow(&mut self.ssh.kept);
            if connecting.asked.is_some() {
                p.window_asks |= !p.window;
                p.window = true;
            }
            let Some(ended) = ended else {
                return;
            };
            git.connecting = None;
            match ended {
                Ok(shell) => {
                    let there = Arc::new(GitThere {
                        shell: Mutex::new(shell),
                        folder: p.mirror.address().folder().to_owned(),
                        computer,
                        stop: AtomicBool::new(false),
                        over: AtomicBool::new(false),
                        t,
                    });
                    elsewhere::set(p.mirror.folder(), there.clone());
                    git.there = Some(there);
                }
                Err(Cannot::Why(Why::Stopped)) => {
                    git.failed = Some(fill(t.ss_git_stopped, &[&computer]));
                }
                Err(cannot) => git.failed = Some(cannot.text(&computer, t)),
            }
            p.asked_enough();
            self.git_refresh();
            return;
        }
        let has = p.list.as_ref().is_some_and(|list| list.git);
        let waits = git.there.is_some() || git.failed.is_some() || now < git.again_at;
        if !allowed || !connected || !has || waits {
            return;
        }
        let address = p.mirror.address().clone();
        let began = ssh
            .ok_or(Cannot::NoProgram)
            .and_then(|ssh| Connecting::for_commands(ssh, address, &repaint, wake));
        match began {
            Ok(connecting) => git.connecting = Some(connecting),
            Err(cannot) => git.failed = Some(cannot.text(&computer, t)),
        }
    }

    /// Whether each file saved is on the disk, and known to be.
    fn ssh_all_is_written(&self) -> bool {
        let formats = &self.language.lsp.format_saves;
        let mut docs = self.docs.iter();
        self.all_is_told() && !docs.any(|d| d.saving.is_some() || formats.contains_key(&d.id))
    }

    /// A command that may change something there is asked for: its turn, or
    /// why it does not start. None for a project of this computer.
    pub(crate) fn ssh_git_begins(&mut self) -> Option<Result<Go, String>> {
        let answers = self.git_answers();
        let why = self.ssh_git_why();
        let p = self.ssh.project.as_mut()?;
        if !answers {
            return Some(Err(why.unwrap_or_default()));
        }
        let go = Go::new();
        p.programs.git.going = Some(go.clone());
        Some(Ok(go))
    }

    /// It is over: what it touched is looked at there. False for a project
    /// of this computer.
    pub(crate) fn ssh_git_did(&mut self, touches: &Touches) -> bool {
        let Some(p) = &mut self.ssh.project else {
            return false;
        };
        p.programs.git.going = None;
        match touches {
            Touches::Nothing => {}
            Touches::File(path) => {
                if let Some(name) = p.mirror.name(path) {
                    let folder = name.rsplit_once('/').map_or("", |(folder, _)| folder);
                    p.programs.look_at(folder.to_owned(), name.clone());
                }
            }
            Touches::Anything(_) | Touches::Commit(_) => p.programs.git.looks = true,
        }
        true
    }

    /// Asks for the file whose differences are shown, when it is only there:
    /// what is said meanwhile.
    pub(crate) fn ssh_diff_waits(&mut self, path: &Path) -> Option<String> {
        let t = self.strings();
        let p = self.ssh.project.as_mut()?;
        let there = p.away.as_ref().is_some_and(|away| away.contains(path));
        if !there || path.symlink_metadata().is_ok() {
            p.programs.git.wanted = None;
            return None;
        }
        let name = p.mirror.name(path)?;
        if p.programs.git.wanted.as_deref() != Some(path) {
            p.programs.git.wanted = Some(path.to_path_buf());
            p.ask_for(vec![name.clone()], true);
        }
        let text = match p.is_connected() {
            true => t.ss_coming,
            false => t.ss_not_now,
        };
        Some(fill(text, &[&name, &p.computer()]))
    }

    /// The person does not allow it any more: what runs stops, and nothing of
    /// what it said stays shown.
    pub(super) fn ssh_git_forget(&mut self) {
        let t = self.strings();
        if let Some(p) = &self.ssh.project
            && let Some(go) = &p.programs.git.going
        {
            go.say(Turn::Not(fill(t.ss_git_left, &[&p.computer()])));
        }
        self.git.readings.clear();
        let state = &mut self.git.state;
        (state.repo, state.status, state.job) = (None, None, None);
        (state.error, state.diff, state.diff_head) = (None, None, None);
        state.marks.clear();
        state.dirs.clear();
        state.stashes.clear();
        state.stale = true;
        self.git.history = Default::default();
        for doc in &mut self.docs {
            doc.git = Default::default();
        }
    }

    /// The project is left: a command that began ends; one that waits does
    /// not start.
    pub(super) fn ssh_git_leave(&mut self, p: &mut Project) {
        let git = &mut p.programs.git;
        if git.is_acting() {
            self.ssh.git_parting.extend(git.there.take());
        } else if let Some(go) = &git.going {
            let why = fill(self.strings().ss_git_left, &[&p.mirror.address().host()]);
            go.say(Turn::Not(why));
        }
    }
}
