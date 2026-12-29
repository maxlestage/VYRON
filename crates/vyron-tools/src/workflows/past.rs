//! The runs that were kept: read in the background, shown in a list, and gone
//! on with when they were cut.

use super::{Going, Shown};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_filesystem::Exclude;
use vyron_panel::host::Host;
use vyron_panel::task::{self, Task};
use vyron_understand::observatory::shown;
use vyron_workflow::{Agreed, Alone, Book, Deliveries, Delivery, Past, Stands, Workflow};

/// What the window shows.
#[derive(Default)]
pub(super) enum Seen {
    /// The workflows of the file.
    #[default]
    Now,
    /// The runs that were kept.
    List,
    /// What they teach of the workflow chosen.
    Lessons,
    /// One of them, and when it was.
    One(Box<Going>, String),
    /// What went to the targets of the project.
    Deliveries,
}

/// What was read of the runs of a project.
struct Read {
    book: Book,
    runs: Vec<Past>,
    delivered: std::io::Result<Vec<Delivery>>,
    changed: HashMap<PathBuf, PathBuf>,
    /// How many were forgotten first, when the person asked for it.
    forgotten: Option<std::io::Result<usize>>,
    agreed: Agreed,
    /// Why their choice could not be kept.
    unkept: Option<std::io::Error>,
}

/// What is done before they are read.
enum First {
    Nothing,
    /// They are all forgotten.
    Forget,
    /// What went to the targets is forgotten.
    Undeliver,
    /// This workflow starts by itself from now on, or does not.
    Alone(Box<Workflow>, bool),
}

/// The runs kept for the project.
#[derive(Default)]
pub(super) struct Kept {
    pub(super) seen: Seen,
    /// The person is asked whether to forget them all.
    pub(super) asks: bool,
    /// The last first.
    pub(super) runs: Vec<Past>,
    /// How many times they were read: what they taught goes with one of them.
    pub(super) turn: u64,
    /// What went to the targets, the last first.
    pub(super) delivered: Vec<Delivery>,
    /// Why that could not be read.
    pub(super) undelivered: Option<String>,
    book: Option<Book>,
    /// Those the person lets start by themselves, once it was read.
    agreed: Option<Agreed>,
    /// Those that were cut, as they were left.
    left: Vec<Going>,
    /// For one that was cut, by its file: a file of the project that changed
    /// since.
    changed: HashMap<PathBuf, PathBuf>,
    reading: Option<Task<Option<Read>>>,
    /// The one that goes on, or did: until they are read again, it is still
    /// written here as cut.
    resumed: Option<PathBuf>,
}

impl Kept {
    /// Reads them again, in the background.
    pub(super) fn read(&mut self, root: &Path, host: &mut dyn Host) {
        self.start(root, host, First::Nothing);
    }

    /// Forgets them all, then reads what is left: one that goes on.
    pub(super) fn forget(&mut self, root: &Path, host: &mut dyn Host) {
        self.start(root, host, First::Forget);
    }

    /// Forgets what went to the targets, but what goes there now.
    pub(super) fn undeliver(&mut self, root: &Path, host: &mut dyn Host) {
        self.start(root, host, First::Undeliver);
    }

    /// Keeps whether this workflow, as it is shown, starts by itself.
    pub(super) fn let_start(
        &mut self,
        root: &Path,
        host: &mut dyn Host,
        workflow: Workflow,
        yes: bool,
    ) {
        self.start(root, host, First::Alone(Box::new(workflow), yes));
    }

    /// Whether this one starts by itself; none until it is known.
    pub(super) fn alone(&self, workflow: &Workflow) -> Option<Alone> {
        self.agreed.as_ref().map(|agreed| agreed.of(workflow))
    }

    fn start(&mut self, root: &Path, host: &mut dyn Host, first: First) {
        let Some(dir) = host.kept_file("workflows") else {
            return;
        };
        let (known, root) = (host.project_now(root), root.to_path_buf());
        let exclude = Exclude::clone(&host.exclude());
        let work = move |w: &task::Worker<()>| {
            let its = known.wait()?.file(&dir, "");
            let book = Book::new(its.clone());
            let deliveries = Deliveries::new(its.clone());
            let (mut forgotten, mut unkept) = (None, None);
            let mut erased = Ok(());
            match first {
                First::Nothing => {}
                First::Forget => forgotten = Some(book.erase()),
                First::Undeliver => erased = deliveries.erase(),
                First::Alone(workflow, yes) => unkept = Agreed::say(&its, &workflow, yes).err(),
            }
            let agreed = Agreed::read(&its);
            let runs = book.all();
            let mut changed = HashMap::new();
            for past in last_of_each(&runs).filter(|past| past.can_resume()) {
                if let Some(file) = past.changed_since(&root, &exclude, w.stop_flag()) {
                    changed.insert(past.file().to_path_buf(), file);
                }
            }
            Some(Read {
                book,
                runs,
                delivered: erased.and_then(|()| deliveries.all()),
                changed,
                forgotten,
                agreed,
                unkept,
            })
        };
        self.reading = Some(Task::spawn("vyron-workflows-kept", &host.repaint(), work));
    }

    /// Takes what was read.
    pub(super) fn poll(&mut self, host: &mut dyn Host) {
        let read = task::take(&mut self.reading, host, |t| t.wf_title);
        if let Some(read) = read.flatten() {
            let t = host.strings();
            match read.forgotten {
                None => {}
                Some(Ok(count)) => {
                    host.say(Level::Info, fill(t.wf_forgotten, &[&t.count(count)]));
                }
                Some(Err(e)) => {
                    let why = t.plain(&e.to_string());
                    host.say(Level::Error, fill(t.wf_unforgotten, &[&why]));
                }
            }
            if let Some(e) = read.unkept {
                let why = t.plain(&e.to_string());
                host.say(Level::Error, fill(t.wf_alone_unkept, &[&why]));
            }
            self.agreed = Some(read.agreed);
            self.resumed = None;
            let cut = last_of_each(&read.runs).filter(|past| past.can_resume());
            self.left = cut.map(Going::of).collect();
            self.runs = read.runs;
            self.turn += 1;
            (self.delivered, self.undelivered) = match read.delivered {
                Ok(all) => (all, None),
                Err(e) => (Vec::new(), Some(t.plain(&e.to_string()))),
            };
            self.book = Some(read.book);
            self.changed = read.changed;
        }
    }

    /// The last run of this workflow, when it was cut and can go on.
    pub(super) fn cut(&self, workflow: &Workflow) -> Option<&Past> {
        // What puts the project somewhere starts again from its question:
        // half of it was for what was there then.
        if workflow.target.is_some() || workflow.goes_back {
            return None;
        }
        let past = self.runs.iter().find(|p| p.workflow.id == workflow.id)?;
        let cut = past.can_resume() && self.resumed.as_deref() != Some(past.file());
        (cut && past.is_of(workflow)).then_some(past)
    }

    /// This one goes on: it is not offered again.
    pub(super) fn goes_on(&mut self, file: PathBuf) {
        self.resumed = Some(file);
    }

    /// What that run had done, to show it before it goes on.
    pub(super) fn left_at(&self, workflow: &Workflow) -> Option<&Going> {
        self.cut(workflow)?;
        let mut left = self.left.iter();
        left.find(|going| going.workflow.id == workflow.id)
    }

    /// A file that changed since this one was cut.
    pub(super) fn changed(&self, past: &Past) -> Option<&Path> {
        self.changed.get(past.file()).map(PathBuf::as_path)
    }

    /// Whether nothing is being read, nor kept.
    #[cfg(test)]
    pub(super) fn is_calm(&self) -> bool {
        self.reading.is_none()
    }

    /// The runs of the project, once they were read.
    pub(super) fn book(&self) -> Option<&Book> {
        self.book.as_ref()
    }

    /// Shows this one.
    pub(super) fn look(&mut self, at: usize, t: &Strings) {
        if let Some(past) = self.runs.get(at) {
            self.seen = Seen::One(Box::new(Going::of(past)), when(past.at, t));
        }
    }
}

/// The last run of each workflow.
fn last_of_each(runs: &[Past]) -> impl Iterator<Item = &Past> {
    let first = |at: usize| {
        let id = &runs[at].workflow.id;
        !runs[..at].iter().any(|past| past.workflow.id == *id)
    };
    (0..runs.len())
        .filter(move |at| first(*at))
        .map(|at| &runs[at])
}

impl Going {
    /// A run that was kept, as it was left.
    pub(super) fn of(past: &Past) -> Going {
        // Only one that runs in another window shows since when it does.
        let ago = jiff::Timestamp::now().as_millisecond() - past.last;
        let ago = Duration::from_millis(u64::try_from(ago).unwrap_or_default());
        let started = Instant::now().checked_sub(ago).unwrap_or_else(Instant::now);
        let step = |step: &vyron_workflow::PastStep| Shown {
            started: step.started.then_some(started),
            left: step.left.clone(),
            output: step.said.iter().map(|line| shown(line)).collect(),
            cut: step.cut,
            asks: false,
            interrupted: step.left.is_none() && step.started && past.stands != Stands::Runs,
        };
        Going {
            workflow: past.workflow.clone(),
            steps: past.steps.iter().map(step).collect(),
            started: Instant::now(),
            task: None,
            over: past.over().map(|over| (over, Vec::new())),
            left: None,
            answers: Default::default(),
            not: None,
        }
    }
}

/// The day and the time here, and how long ago.
pub(crate) fn when(at: i64, t: &Strings) -> String {
    let now = jiff::Timestamp::now().as_second();
    let ago = vyron_panel::ago(t, now - at.div_euclid(1000));
    let Ok(at) = jiff::Timestamp::from_millisecond(at) else {
        return ago;
    };
    let at = at.to_zoned_datetime(jiff::tz::TimeZone::system());
    format!("{} · {ago}", at.strftime("%Y-%m-%d %H:%M"))
}
