//! What VYRON runs at this moment, for the person and for the agent: who runs
//! something, and in which folder.
//!
//! What the person starts, starts at once. What the agent starts waits for
//! its folder to be free: two builds of one project wait for each other, or
//! spoil what the other one does. Another VYRON is not seen, nor a task in a
//! terminal, nor what an external agent starts in its copy.

use crate::Strings;
use crate::i18n::fill;
use crate::paths::real;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// How often what waits looks whether it still has to.
const LOOK: Duration = Duration::from_millis(100);

/// Who runs something.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Who {
    /// Test Radar.
    TestRadar,
    /// Performance Observatory.
    Observatory,
    /// Build Flow.
    BuildFlow,
    /// Build Center.
    BuildCenter,
    /// A workflow of the project.
    Workflow,
    /// The development container of the project, being started.
    DevContainer,
    /// The agent.
    Agent,
}

impl Who {
    /// Its name in the window.
    pub fn title(self, t: &Strings) -> &'static str {
        match self {
            Who::TestRadar => t.tr_title,
            Who::Observatory => t.po_title,
            Who::BuildFlow => t.bf_title,
            Who::BuildCenter => t.bc_title,
            Who::Workflow => t.wf_title,
            Who::DevContainer => t.cn_title,
            Who::Agent => t.agent,
        }
    }

    /// Its name in English, for a model.
    pub fn name(self) -> &'static str {
        match self {
            Who::TestRadar => "Test Radar",
            Who::Observatory => "Performance Observatory",
            Who::BuildFlow => "Build Flow",
            Who::BuildCenter => "Build Center",
            Who::Workflow => "a workflow of the project",
            Who::DevContainer => "the development container of the project",
            Who::Agent => "another command of the agent",
        }
    }
}

impl Strings {
    /// What is said under a measure when something else ran meanwhile:
    /// nothing when it was alone.
    pub fn ran_beside(&self, others: &[Who]) -> Option<String> {
        let names: Vec<&str> = others.iter().map(|who| who.title(self)).collect();
        (!names.is_empty()).then(|| fill(self.run_beside, &[&names.join(", ")]))
    }
}

/// What runs in a window of VYRON. Its copies are the same list.
#[derive(Debug, Clone, Default)]
pub struct Runs(Arc<Shared>);

#[derive(Debug, Default)]
struct Shared {
    list: Mutex<List>,
    /// Told when one leaves.
    left: Condvar,
}

#[derive(Debug, Default)]
struct List {
    next: u64,
    going: Vec<Going>,
}

/// One that runs.
#[derive(Debug)]
struct Going {
    number: u64,
    who: Who,
    folder: PathBuf,
    /// Who ran something while it did, in any folder.
    beside: BTreeSet<Who>,
    /// Told to stop: its folder is refused, or goes.
    told: bool,
}

impl List {
    /// Who has to end before something starts in `folder`: whoever runs in
    /// it, in a folder above or in one of its own.
    fn before(&self, folder: &Path) -> Option<Who> {
        let near = |g: &&Going| g.folder.starts_with(folder) || folder.starts_with(&g.folder);
        self.going.iter().find(near).map(|g| g.who)
    }

    fn add(&mut self, who: Who, folder: PathBuf) -> u64 {
        self.next += 1;
        for going in &mut self.going {
            going.beside.insert(who);
        }
        self.going.push(Going {
            number: self.next,
            who,
            folder,
            beside: self.going.iter().map(|g| g.who).collect(),
            told: false,
        });
        self.next
    }
}

impl Runs {
    fn list(&self) -> MutexGuard<'_, List> {
        self.0.list.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn place(&self, list: &mut List, who: Who, folder: PathBuf) -> Place {
        Place {
            runs: self.clone(),
            number: list.add(who, folder),
        }
    }

    /// Something the person starts: it waits for nobody. To be kept as long
    /// as it runs.
    pub fn enter(&self, who: Who, folder: &Path) -> Place {
        let folder = real(folder);
        self.place(&mut self.list(), who, folder)
    }

    /// Tells what runs in this folder, or in one of its own, to stop.
    pub fn stop_in(&self, folder: &Path) {
        let folder = real(folder);
        let mut list = self.list();
        let its = list
            .going
            .iter_mut()
            .filter(|g| g.folder.starts_with(&folder));
        its.for_each(|going| going.told = true);
    }

    /// Waits, on the thread that calls it and for `most` at most, until what
    /// was told to stop in this folder did: Windows keeps the folder of a
    /// program that runs.
    pub fn wait_stopped(&self, folder: &Path, most: Duration) {
        let folder = real(folder);
        let end = Instant::now() + most;
        let mut list = self.list();
        let runs = |g: &Going| g.told && g.folder.starts_with(&folder);
        while list.going.iter().any(runs) && Instant::now() < end {
            let timed = self.0.left.wait_timeout(list, LOOK);
            list = timed.unwrap_or_else(PoisonError::into_inner).0;
        }
    }

    /// Something that waits for its turn, on the thread that calls it: until
    /// nothing runs in this folder, for `most` at most. It then starts beside
    /// what still runs, which may be a server that never ends. `waits` is
    /// told for whom, each time that changes. None once `goes_on` says no.
    pub fn in_turn(
        &self,
        who: Who,
        folder: &Path,
        most: Duration,
        goes_on: &dyn Fn() -> bool,
        waits: &mut dyn FnMut(Who),
    ) -> Option<Turn> {
        let folder = real(folder);
        let start = Instant::now();
        let mut waited: Option<Who> = None;
        let mut list = self.list();
        loop {
            if !goes_on() {
                return None;
            }
            let Some(before) = list.before(&folder).filter(|_| start.elapsed() < most) else {
                return Some(Turn {
                    place: self.place(&mut list, who, folder),
                    waited: waited.map(|who| (who, start.elapsed())),
                });
            };
            if waited != Some(before) {
                waited = Some(before);
                // It may ask something of this list.
                drop(list);
                waits(before);
                list = self.list();
                continue;
            }
            let timed = self.0.left.wait_timeout(list, LOOK);
            list = timed.unwrap_or_else(PoisonError::into_inner).0;
        }
    }
}

/// The place of what runs, given back when this is dropped, however the run
/// ends.
#[derive(Debug)]
#[must_use = "its place is given back when this is dropped"]
pub struct Place {
    runs: Runs,
    number: u64,
}

impl Place {
    /// Who else ran something since it started, in any folder.
    pub fn beside(&self) -> Vec<Who> {
        let list = self.runs.list();
        let own = list.going.iter().find(|g| g.number == self.number);
        own.map_or_else(Vec::new, |g| g.beside.iter().copied().collect())
    }

    /// Whether it was told to stop, by [`Runs::stop_in`].
    pub fn told_to_stop(&self) -> bool {
        let list = self.runs.list();
        list.going.iter().any(|g| g.number == self.number && g.told)
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let number = self.number;
        self.runs.list().going.retain(|g| g.number != number);
        self.runs.0.left.notify_all();
    }
}

/// The turn of something that waits when it has to.
#[derive(Debug)]
#[must_use = "its place is given back when this is dropped"]
pub struct Turn {
    /// Its place, to be kept as long as it runs.
    pub place: Place,
    /// Whom it waited for last, and how long in all; none when its folder was
    /// free.
    pub waited: Option<(Who, Duration)>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::channel;

    const LONG: Duration = Duration::from_secs(60);

    fn folder(name: &str) -> PathBuf {
        std::env::temp_dir().join("vyron-runs-no-such").join(name)
    }

    /// The turn of the agent in this folder, when it may not wait.
    fn at_once(runs: &Runs, folder: &Path) -> Option<Turn> {
        let asked = AtomicBool::new(false);
        let once = || !asked.swap(true, Ordering::Relaxed);
        runs.in_turn(Who::Agent, folder, LONG, &once, &mut |_| {})
    }

    #[test]
    fn who_waits_for_whom() {
        let shop = folder("shop");
        for (other, waits) in [
            (folder("shop"), true),
            (folder("shop/site"), true),
            (folder(""), true),
            (folder("shop-2"), false),
            (folder("till"), false),
        ] {
            for who in [
                Who::TestRadar,
                Who::Observatory,
                Who::BuildFlow,
                Who::BuildCenter,
                Who::Workflow,
                Who::Agent,
            ] {
                let runs = Runs::default();
                let going = runs.enter(who, &other);
                let turn = at_once(&runs, &shop);
                assert_eq!(turn.is_none(), waits, "{who:?} in {}", other.display());
                drop((going, turn));
                assert!(at_once(&runs, &shop).is_some_and(|t| t.waited.is_none()));
            }
        }
    }

    #[test]
    fn what_the_person_starts_never_waits() {
        let runs = Runs::default();
        let turn = at_once(&runs, &folder("shop")).unwrap();
        let tests = runs.enter(Who::TestRadar, &folder("shop"));
        let build = runs.enter(Who::BuildFlow, &folder("shop"));
        assert_eq!(turn.place.beside(), [Who::TestRadar, Who::BuildFlow]);
        assert_eq!(tests.beside(), [Who::BuildFlow, Who::Agent]);
        drop(tests);
        // What ran beside it is still said once it is over.
        assert_eq!(build.beside(), [Who::TestRadar, Who::Agent]);
    }

    #[test]
    fn it_starts_as_soon_as_its_folder_is_free() {
        let runs = Runs::default();
        let tests = runs.enter(Who::TestRadar, &folder("shop"));
        let build = runs.enter(Who::BuildFlow, &folder("shop"));
        let (says, said) = channel();
        let others = runs.clone();
        let agent = std::thread::spawn(move || {
            let mut waits = |who| says.send(who).unwrap();
            others.in_turn(Who::Agent, &folder("shop"), LONG, &|| true, &mut waits)
        });
        assert_eq!(said.recv(), Ok(Who::TestRadar));
        drop(tests);
        assert_eq!(said.recv(), Ok(Who::BuildFlow));
        drop(build);
        let turn = agent.join().unwrap().unwrap();
        assert_eq!(turn.waited.map(|w| w.0), Some(Who::BuildFlow));
        // They were over: nothing slowed it down.
        assert_eq!(turn.place.beside(), []);
    }

    #[test]
    fn a_server_does_not_hold_it_for_ever() {
        let runs = Runs::default();
        let server = runs.enter(Who::Observatory, &folder("shop"));
        let mut told = Vec::new();
        let most = Duration::from_millis(150);
        let mut waits = |who| told.push(who);
        let turn = runs.in_turn(Who::Agent, &folder("shop"), most, &|| true, &mut waits);
        let turn = turn.unwrap();
        let (who, waited) = turn.waited.unwrap();
        assert_eq!((who, told), (Who::Observatory, vec![Who::Observatory]));
        assert!(waited >= most);
        assert_eq!(turn.place.beside(), [Who::Observatory]);
        drop(server);
    }

    #[test]
    fn what_runs_in_a_folder_that_goes_is_told() {
        let runs = Runs::default();
        let build = runs.enter(Who::BuildFlow, &folder("shop"));
        let below = runs.enter(Who::Observatory, &folder("shop/site"));
        let other = runs.enter(Who::Observatory, &folder("shop-2"));
        let above = runs.enter(Who::Observatory, &folder(""));
        runs.stop_in(&folder("shop"));
        let told = [&build, &below, &other, &above].map(Place::told_to_stop);
        assert_eq!(told, [true, true, false, false]);
        // It waits for these two only, and not for ever.
        runs.wait_stopped(&folder("shop"), Duration::from_millis(1));
        let ends = std::thread::spawn(move || drop((build, below)));
        runs.wait_stopped(&folder("shop"), LONG);
        ends.join().unwrap();
        runs.wait_stopped(&folder("shop"), LONG);
        drop((other, above));
    }

    #[test]
    fn stopping_ends_the_wait_and_takes_no_place() {
        let runs = Runs::default();
        let tests = runs.enter(Who::TestRadar, &folder("shop"));
        let goes_on = AtomicBool::new(true);
        let stops = &mut |_| goes_on.store(false, Ordering::Relaxed);
        let may = || goes_on.load(Ordering::Relaxed);
        let turn = runs.in_turn(Who::Agent, &folder("shop"), LONG, &may, stops);
        assert!(turn.is_none());
        assert_eq!(tests.beside(), []);
    }

    #[test]
    fn a_run_that_breaks_gives_its_place_back() {
        let runs = Runs::default();
        let others = runs.clone();
        let broke = std::thread::spawn(move || {
            let _place = others.enter(Who::TestRadar, &folder("shop"));
            panic!("a bug in the work");
        });
        assert!(broke.join().is_err());
        assert!(at_once(&runs, &folder("shop")).is_some());
    }

    #[test]
    fn two_that_wait_do_not_start_together() {
        let runs = Runs::default();
        let tests = runs.enter(Who::TestRadar, &folder("shop"));
        let (says, said) = channel();
        let agents: Vec<_> = (0..2)
            .map(|_| {
                let (runs, says) = (runs.clone(), says.clone());
                std::thread::spawn(move || {
                    let mut waits = |who| says.send(who).unwrap();
                    let shop = folder("shop");
                    let turn = runs.in_turn(Who::Agent, &shop, LONG, &|| true, &mut waits);
                    turn.unwrap().place.beside()
                })
            })
            .collect();
        for _ in 0..2 {
            assert_eq!(said.recv(), Ok(Who::TestRadar));
        }
        drop(tests);
        for agent in agents {
            assert_eq!(agent.join().unwrap(), []);
        }
    }
}
