//! The tasks of a connection to another computer: making it, with the
//! questions of `ssh`, and using it for one thing at a time.

use super::Kept;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;
use vyron_filesystem::{Away, By, Changes, Exclude};
use vyron_panel::task::{Ended, Repaint, Task, Worker};
use vyron_panels::terminal::HISTORY;
use vyron_ssh::ask::{Asks, Door, Question, Secret};
use vyron_ssh::commands::Shell;
use vyron_ssh::mirror::{
    Agreed, Brought, Empty, LARGEST, List, Look, News, Removed, Sent, Stays, Trouble, Went,
};
use vyron_ssh::{Address, Fault, Kind, Link, Mirror, Ssh, Why, Wire};

/// Why there is no connection, or no folder at its end.
#[derive(Debug)]
pub(crate) enum Cannot {
    /// This computer has no `ssh`.
    NoProgram,
    /// `ssh` says why.
    Why(Why),
    /// The folder, or its copy.
    Trouble(Trouble),
    /// There is no such folder there.
    NoFolder,
    /// It is a file, or its name cannot be read.
    NotFolder,
    /// It has to ask the person, who is not looking.
    Asks,
    /// It fell.
    Lost,
}

impl Cannot {
    /// Whether it may work in a moment, without the person.
    pub(crate) fn is_tried_again(&self) -> bool {
        match self {
            Cannot::Lost => true,
            Cannot::Why(why) => {
                matches!(why, Why::NoSuchHost | Why::Silent | Why::Other(_))
            }
            Cannot::Trouble(trouble) => match trouble {
                Trouble::There(fault) => fault.is_over(),
                Trouble::Here(_) | Trouble::Busy => true,
                Trouble::TooMany | Trouble::Newer | Trouble::Other | Trouble::Waits(_) => false,
            },
            _ => false,
        }
    }
}

impl From<Trouble> for Cannot {
    fn from(trouble: Trouble) -> Cannot {
        match trouble {
            Trouble::There(fault) => fault.into(),
            trouble => Cannot::Trouble(trouble),
        }
    }
}

impl From<Fault> for Cannot {
    fn from(fault: Fault) -> Cannot {
        match fault {
            Fault::Missing => Cannot::NoFolder,
            Fault::NotFile => Cannot::NotFolder,
            Fault::Stopped => Cannot::Why(Why::Stopped),
            fault => Cannot::Trouble(Trouble::There(fault)),
        }
    }
}

/// A connection, and the `ssh` that carries it.
pub(super) struct Line {
    wire: Wire,
    link: Link,
    /// The folders there where nothing is shown.
    empty: Empty,
}

impl Line {
    /// Whether it is over.
    pub(super) fn is_over(&mut self) -> bool {
        self.wire.over().is_some() || self.link.is_over()
    }

    /// It, or why it fell during a work.
    fn after(mut self) -> Result<Line, Cannot> {
        if self.wire.over().is_none() {
            return Ok(self);
        }
        Err(match self.link.why() {
            // `ssh` said nothing: the other computer closed it.
            Why::Other(words) if words.is_empty() => Cannot::Lost,
            why => Cannot::Why(why),
        })
    }
}

/// A folder of another computer that was read, and its connection.
pub(crate) struct Arrived {
    pub(super) mirror: Arc<Mirror>,
    pub(super) line: Line,
    pub(super) list: Arc<List>,
    pub(super) away: Arc<Away>,
    pub(super) waiting: Vec<String>,
    /// What is not there any more went from here.
    pub(super) changes: Changes,
}

/// Where a connection being made is.
enum Step {
    /// These files wait, whatever happens to it.
    Waits(Vec<String>),
    /// It is made: the names are read.
    Names,
}

/// Who wanted a connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Way {
    /// The person, who can answer.
    Asked,
    /// VYRON, after a fall: nothing is asked.
    Quiet,
}

/// A question of `ssh`, in front of the person.
#[derive(Debug)]
pub(crate) struct Asked {
    question: Question,
    /// What is typed.
    pub(crate) typed: String,
    pub(crate) focus: bool,
}

impl Asked {
    pub(crate) fn asks(&self) -> Asks {
        self.question.asks
    }

    pub(crate) fn text(&self) -> &str {
        self.question.text.trim()
    }

    pub(crate) fn fingerprint(&self) -> Option<&str> {
        self.question.fingerprint()
    }
}

/// A connection being made, for the files or for something else.
pub(crate) struct Connecting<T = Arrived> {
    pub(crate) address: Address,
    pub(crate) way: Way,
    door: Door,
    task: Task<Result<T, Cannot>, Step>,
    pub(crate) asked: Option<Asked>,
    /// The files that wait, once known.
    pub(super) waiting: Option<Vec<String>>,
    pub(crate) reads_names: bool,
    /// What the person answered, kept once it opened the door.
    given: Vec<(String, Secret)>,
    /// The questions a kept answer was given to: not twice.
    used: Vec<String>,
    /// The person was to be asked.
    left: bool,
}

/// What making a connection needs.
pub(super) struct Work {
    pub(super) ssh: Ssh,
    pub(super) shelf: PathBuf,
    /// The copy, when it is here already.
    pub(super) known: Option<Arc<Mirror>>,
    pub(super) exclude: Exclude,
}

impl Connecting {
    pub(super) fn begin(
        work: Work,
        address: Address,
        way: Way,
        repaint: &Repaint,
        wake: impl Fn() + Send + 'static,
    ) -> Result<Connecting, Cannot> {
        let ssh = work.ssh.clone();
        let made = move |ssh: &Ssh, to: &Address, w: &Worker<Step>| arrive(ssh, &work, to, w);
        Connecting::make(ssh, address, way, repaint, wake, made)
    }
}

impl Connecting<Shell> {
    /// The connection of the commands: the person said yes for this folder.
    pub(super) fn for_commands(
        ssh: Ssh,
        address: Address,
        repaint: &Repaint,
        wake: impl Fn() + Send + 'static,
    ) -> Result<Connecting<Shell>, Cannot> {
        let made = |ssh: &Ssh, to: &Address, w: &Worker<Step>| {
            ssh.commands(to, w.stop_flag()).map_err(Cannot::Why)
        };
        Connecting::make(ssh, address, Way::Asked, repaint, wake, made)
    }
}

impl Connecting<()> {
    /// The connection of a terminal, and what to start in it: the person said
    /// yes for this folder. It is followed until the shell there `began`.
    pub(super) fn for_terminal(
        ssh: Ssh,
        address: Address,
        folder: &str,
        began: Arc<AtomicBool>,
        repaint: &Repaint,
        wake: impl Fn() + Send + 'static,
    ) -> Result<(Connecting<()>, vyron_terminal::Start), Cannot> {
        let (door, ssh) = prepare(&ssh, wake)?;
        let start = ssh.terminal(&address, folder).map_err(Cannot::Why)?;
        let start = vyron_terminal::Start {
            shell: Some((start.program, start.args)),
            variables: start.variables,
            history: HISTORY,
            ..Default::default()
        };
        // The terminal has the connection: here is only when it is made.
        let made = move |_: &Ssh, _: &Address, w: &Worker<Step>| {
            while !began.load(Ordering::Relaxed) {
                if w.stopped() {
                    return Err(Cannot::Why(Why::Stopped));
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Ok(())
        };
        let connecting = Connecting::with(door, ssh, address, Way::Asked, repaint, made);
        Ok((connecting, start))
    }
}

/// The `ssh` that asks its questions here, and where they come.
fn prepare(ssh: &Ssh, wake: impl Fn() + Send + 'static) -> Result<(Door, Ssh), Cannot> {
    let cannot = |e: std::io::Error| Cannot::Why(Why::NotStarted(e.to_string()));
    let door = Door::open(wake).map_err(cannot)?;
    let program = answers().map_err(cannot)?;
    let ssh = ssh.clone().asking(&door, program);
    Ok((door, ssh))
}

impl<T: Send + 'static> Connecting<T> {
    fn make(
        ssh: Ssh,
        address: Address,
        way: Way,
        repaint: &Repaint,
        wake: impl Fn() + Send + 'static,
        made: impl FnOnce(&Ssh, &Address, &Worker<Step>) -> Result<T, Cannot> + Send + 'static,
    ) -> Result<Connecting<T>, Cannot> {
        let (door, ssh) = prepare(&ssh, wake)?;
        Ok(Connecting::with(door, ssh, address, way, repaint, made))
    }

    fn with(
        door: Door,
        ssh: Ssh,
        address: Address,
        way: Way,
        repaint: &Repaint,
        made: impl FnOnce(&Ssh, &Address, &Worker<Step>) -> Result<T, Cannot> + Send + 'static,
    ) -> Connecting<T> {
        let to = address.clone();
        let task = Task::spawn("vyron-ssh-connect", repaint, move |w| made(&ssh, &to, w));
        Connecting {
            address,
            way,
            door,
            task,
            asked: None,
            waiting: None,
            reads_names: false,
            given: Vec::new(),
            used: Vec::new(),
            left: false,
        }
    }

    /// Follows it; gives its end.
    pub(super) fn follow(&mut self, kept: &mut Vec<Kept>) -> Option<Result<T, Cannot>> {
        for step in self.task.items() {
            match step {
                Step::Waits(files) => self.waiting = Some(files),
                Step::Names => self.reads_names = true,
            }
        }
        self.asked.take_if(|asked| asked.question.is_over());
        if self.asked.is_none()
            && let Some(question) = self.door.next()
        {
            self.meet(question, kept);
        }
        let ended = match self.task.poll()? {
            Ended::Done(ended) => ended,
            Ended::Lost => Err(Cannot::Lost),
        };
        if ended.is_ok() {
            let computer = self.address.computer();
            for (question, answer) in self.given.drain(..) {
                kept.retain(|k| !(k.computer == computer && k.question == question));
                kept.push(Kept {
                    computer: computer.clone(),
                    question,
                    answer,
                });
            }
        }
        Some(match ended {
            // Whatever `ssh` says of an answer it did not get.
            Err(_) if self.left => Err(Cannot::Asks),
            ended => ended,
        })
    }

    /// Answers a question with what is kept for these very words, once; else
    /// the person does.
    fn meet(&mut self, question: Question, kept: &mut Vec<Kept>) {
        let computer = self.address.computer();
        let is_it = |k: &Kept| k.computer == computer && k.question == question.text;
        if question.asks == Asks::Secret {
            if self.used.contains(&question.text) {
                // It was not the right one.
                kept.retain(|k| !is_it(k));
            } else if let Some(known) = kept.iter().find(|k| is_it(k)) {
                self.used.push(question.text.clone());
                question.give(known.answer.clone());
                return;
            }
        }
        if self.way == Way::Quiet {
            self.left = true;
            self.task.stop();
            question.refuse();
            return;
        }
        self.asked = Some(Asked {
            question,
            typed: String::new(),
            focus: true,
        });
    }

    /// The person answers yes, or with what they typed.
    pub(crate) fn answer(&mut self) {
        let Some(asked) = self.asked.take() else {
            return;
        };
        match asked.asks() {
            Asks::Secret => {
                let answer = Secret::new(asked.typed);
                let words = asked.question.text.clone();
                self.given.retain(|(question, _)| *question != words);
                self.given.push((words, answer.clone()));
                asked.question.give(answer);
            }
            Asks::Host | Asks::Confirm => asked.question.accept(),
            Asks::Notice => {}
        }
    }

    /// The person gives up.
    pub(crate) fn stop(&mut self) {
        self.task.stop();
        if let Some(asked) = self.asked.take() {
            asked.question.refuse();
        }
    }

    pub(crate) fn stopping(&self) -> bool {
        self.task.stopping()
    }
}

/// The program that answers `ssh`: this one, even once an update replaced
/// its file.
fn answers() -> std::io::Result<PathBuf> {
    let program = std::env::current_exe()?;
    if cfg!(target_os = "linux") && !program.exists() {
        return Ok(format!("/proc/{}/exe", std::process::id()).into());
    }
    Ok(program)
}

/// Makes the connection, and reads the names there.
fn arrive(ssh: &Ssh, work: &Work, address: &Address, w: &Worker<Step>) -> Result<Arrived, Cannot> {
    if let Some(mirror) = &work.known {
        // Even without a connection: what was saved is known.
        mirror.touch()?;
        mirror.gather()?;
        w.send(Step::Waits(mirror.waiting()?));
    }
    let (wire, link) = ssh.files(address, w.stop_flag()).map_err(Cannot::Why)?;
    w.send(Step::Names);
    let mut line = Line {
        wire,
        link,
        empty: Empty::new(),
    };
    let read = read(&mut line.wire, work, address, w.stop_flag());
    // What `ssh` says is better than « it is over ».
    let line = line.after()?;
    let (mirror, list, away, changes) = read?;
    Ok(Arrived {
        waiting: mirror.waiting()?,
        mirror,
        line,
        list: Arc::new(list),
        away: Arc::new(away),
        changes,
    })
}

fn read(
    wire: &mut Wire,
    work: &Work,
    address: &Address,
    stop: &AtomicBool,
) -> Result<(Arc<Mirror>, List, Away, Changes), Cannot> {
    let real = wire.real(address.path().as_bytes(), stop)?;
    if wire.look(&real, true, stop)?.kind != Kind::Folder {
        return Err(Cannot::NotFolder);
    }
    let mirror = match &work.known {
        Some(mirror) => mirror.clone(),
        None => {
            let folder = String::from_utf8(real).map_err(|_| Cannot::NotFolder)?;
            let written = vyron_git::as_git_writes;
            let mirror = Mirror::open(&work.shelf, &address.at(&folder), written)?;
            // Of before, when it was here under another writing.
            mirror.gather()?;
            Arc::new(mirror)
        }
    };
    let list = mirror.list(wire, &work.exclude, stop)?;
    let changes = mirror.follow_list(wire, &list, stop)?;
    let away = mirror.away(&list)?;
    Ok((mirror, list, away, changes))
}

/// What a connection does.
pub(super) enum Doing {
    /// These files; the last ones asked for, or not.
    Bringing(Vec<String>, bool),
    /// Files that are here, and changed there.
    Renewing(Vec<String>),
    Sending,
    Reading(String),
    /// What changes there, with what the settings hide.
    Looking(Look, Arc<Exclude>),
    /// The same, of all the files: Git may have changed any.
    LookingAgain(Arc<Exclude>),
    Renaming(Rename),
    /// This file or folder.
    Deleting(String),
}

impl Doing {
    /// Whether the person asked for something that a cut leaves unsure.
    pub(super) fn changes_names(&self) -> bool {
        matches!(self, Doing::Renaming(_) | Doing::Deleting(_))
    }
}

/// A file or a folder gets another name.
#[derive(Debug, Clone)]
pub(super) struct Rename {
    pub(super) from: String,
    pub(super) to: String,
}

/// The list once it is another one, and what is only there.
pub(super) type Lists = Option<(Arc<List>, Arc<Away>)>;

/// What it did.
pub(super) enum Did {
    Brought(Brought),
    /// With what still waits, when it could be read.
    Sent(Sent, Option<Vec<String>>),
    Read(String, Result<Option<Vec<u8>>, Fault>),
    Looked(Look, Result<News, Trouble>),
    /// With what moved here too.
    Renamed(Rename, Result<Result<(), Stays>, Trouble>, Changes),
    /// With what went from here too.
    Deleted(String, Result<Result<Removed, Stays>, Trouble>, Changes),
}

/// A connection given back after a work, or why it fell.
pub(super) struct Back {
    pub(super) line: Result<Line, Cannot>,
    pub(super) did: Did,
    pub(super) lists: Lists,
}

/// A connection at work.
pub(super) struct Job {
    pub(super) doing: Doing,
    pub(super) task: Task<Back>,
}

impl Job {
    pub(super) fn begin(
        mirror: Arc<Mirror>,
        list: Option<Arc<List>>,
        mut line: Line,
        doing: Doing,
        agrees: impl Fn(&str) -> Option<Agreed> + Send + 'static,
        repaint: &Repaint,
    ) -> Job {
        let what = match &doing {
            Doing::Bringing(files, last) => Doing::Bringing(files.clone(), *last),
            Doing::Renewing(files) => Doing::Renewing(files.clone()),
            Doing::Sending => Doing::Sending,
            Doing::Reading(file) => Doing::Reading(file.clone()),
            Doing::Looking(look, exclude) => Doing::Looking(look.clone(), exclude.clone()),
            Doing::LookingAgain(exclude) => Doing::LookingAgain(exclude.clone()),
            Doing::Renaming(rename) => Doing::Renaming(rename.clone()),
            Doing::Deleting(path) => Doing::Deleting(path.clone()),
        };
        let work = move |w: &Worker<()>| {
            let (wire, stop) = (&mut line.wire, w.stop_flag());
            let empty = List::default();
            let list = list.as_deref().unwrap_or(&empty);
            let mut new = None;
            let did = match what {
                Doing::Bringing(files, last) => {
                    let done = AtomicUsize::new(0);
                    let brought = mirror.bring(wire, list, &files, &done, stop);
                    // Not each time: a large folder comes in many parts.
                    if last || brought.stopped.is_some() {
                        new = Some(list.clone());
                    }
                    Did::Brought(brought)
                }
                Doing::Renewing(files) => {
                    let done = AtomicUsize::new(0);
                    Did::Brought(mirror.bring(wire, list, &files, &done, stop))
                }
                Doing::Sending => {
                    let sent = mirror.send(wire, agrees, stop);
                    // What was made here is in the list too.
                    let there = sent.files.iter().filter(|(file, went)| {
                        let is_new = || list.files.binary_search(file).is_err();
                        matches!(went, Went::There) && is_new() && mirror.path(file).exists()
                    });
                    let there: Vec<String> = there.map(|(file, _)| file.clone()).collect();
                    if !there.is_empty() {
                        new = Some(list.with(&there));
                    }
                    Did::Sent(sent, mirror.waiting().ok())
                }
                Doing::Reading(file) => {
                    let read = mirror.there(wire, list, &file, stop);
                    let bytes = read.map(|text| text.map(|text| text.bytes));
                    Did::Read(file, bytes)
                }
                Doing::Looking(look, exclude) => {
                    let mut news = mirror.news(wire, list, &exclude, &look, &mut line.empty, stop);
                    if let Ok(news) = &mut news {
                        new = news.list.take();
                    }
                    Did::Looked(look, news)
                }
                Doing::LookingAgain(exclude) => {
                    let mut news = mirror.all_news(wire, list, &exclude, stop);
                    if let Ok(news) = &mut news {
                        new = news.list.take();
                    }
                    Did::Looked(Look::default(), news)
                }
                Doing::Renaming(rename) => {
                    let mut door =
                        vyron_filesystem::Door::of_project(mirror.folder(), By::Person, None);
                    let (from, to) = (mirror.path(&rename.from), mirror.path(&rename.to));
                    let here = || goes_to(&mut door, &from, &to);
                    let done = mirror.rename(wire, &rename.from, &rename.to, here, stop);
                    if matches!(done, Ok(Ok(()))) {
                        new = Some(list.renamed(&rename.from, &rename.to));
                    }
                    Did::Renamed(rename, done, door.close())
                }
                Doing::Deleting(path) => {
                    let done = mirror.remove(wire, list, &path, &AtomicUsize::new(0), stop);
                    let mut changes = Changes::new(By::Person);
                    if let Ok(Ok(removed)) = &done {
                        changes = goes_here(&mirror, &path, removed);
                        new = Some(list.without(&removed.files));
                    }
                    Did::Deleted(path, done, changes)
                }
            };
            Back {
                line: line.after(),
                did,
                lists: new.and_then(|list| lists(&mirror, list)),
            }
        };
        Job {
            doing,
            task: Task::spawn("vyron-ssh-work", repaint, work),
        }
    }
}

/// Keeps a new list, and finds what is only there.
fn lists(mirror: &Mirror, list: List) -> Lists {
    let kept = mirror.keep_list(&list).and_then(|()| mirror.away(&list));
    match kept {
        Ok(away) => Some((Arc::new(list), Arc::new(away))),
        Err(trouble) => {
            tracing::warn!("the list could not be kept: {trouble:?}");
            None
        }
    }
}

/// What has another name there takes it here, when it is here.
fn goes_to(door: &mut vyron_filesystem::Door, from: &Path, to: &Path) -> std::io::Result<()> {
    if from.symlink_metadata().is_err() {
        return Ok(());
    }
    if let Some(folder) = to.parent().filter(|folder| !folder.is_dir()) {
        door.folder(folder)?;
    }
    door.rename(from, to)
}

/// What was deleted there goes from here, to the trash of this computer; for
/// good when it has none.
fn goes_here(mirror: &Mirror, path: &str, removed: &Removed) -> Changes {
    let mut door = vyron_filesystem::Door::of_project(mirror.folder(), By::Person, None);
    let whole = mirror.path(path);
    let all = !removed.folder_stays && removed.failed.is_none();
    if all && whole.symlink_metadata().is_ok() && door.trash(&whole).is_ok() {
        let _ = mirror.gone(&removed.files);
        return door.close();
    }
    for file in &removed.files {
        let here = mirror.path(file);
        if here.symlink_metadata().is_err() || door.trash(&here).is_ok() {
            continue;
        }
        if let Err(error) = door.remove(&here) {
            tracing::warn!("{file} could not go from here: {error}");
        }
    }
    let _ = mirror.gone(&removed.files);
    door.close()
}

/// The largest file that comes, in megabytes: for its message.
pub(super) const LARGEST_MB: usize = LARGEST / (1024 * 1024);
