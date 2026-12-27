//! Who has which file, when several agents work in one project at once.
//!
//! The first agent that changes a file has it until what it did there is
//! written or refused; another one that wants it waits, then goes on from
//! what the file has become. An agent never waits for one that waits for it:
//! the second to ask is told no, and finishes without that file.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

/// How often an agent that waits looks whether the person stopped it.
const LOOK: Duration = Duration::from_millis(100);

/// The agents of one project. A clone is the same ones.
#[derive(Clone, Default)]
pub struct Claims(Arc<Shared>);

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

#[derive(Default)]
struct State {
    next: u64,
    members: BTreeMap<u64, Member>,
    /// Who has each file, by its path as [`key`] writes it.
    held: BTreeMap<String, u64>,
}

/// One agent.
struct Member {
    /// What it was asked, for the one that waits for it.
    name: String,
    /// It works now, rather than waits for its turn or is over.
    works: bool,
    /// It writes in the project itself.
    alone: bool,
    /// The file it waits for.
    wants: Option<String>,
}

/// What an agent waits for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Queue {
    /// A place: as many as this work already.
    Place(usize),
    /// One writes in the project itself, or it does and others work: that
    /// one works alone.
    Alone,
    /// A file that another one has.
    File {
        /// Its path in the project.
        path: String,
        /// What the other one was asked.
        by: String,
    },
}

/// What came of asking for a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Taken {
    /// It has it, at once.
    Now,
    /// It has it, after another one: the project may have changed.
    Later,
    /// It never will: the one that has it, asked this, waits for it.
    Never(String),
    /// The person stopped it while it waited.
    Stopped,
}

/// The same name for the paths that may be one file: some disks do not tell
/// the case apart.
fn key(path: &str) -> String {
    path.to_lowercase()
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl State {
    /// What one that may not start yet waits for.
    fn before(&self, id: u64, most: usize, alone: bool) -> Option<Queue> {
        let others = self.members.iter().filter(|(other, _)| **other != id);
        let at_work: Vec<_> = others.map(|(_, m)| m).filter(|m| m.works).collect();
        if at_work.iter().any(|m| m.alone) || (alone && !at_work.is_empty()) {
            return Some(Queue::Alone);
        }
        (at_work.len() >= most).then_some(Queue::Place(at_work.len()))
    }

    /// Whether `from` waits for `id`, through others or not.
    fn waits_for(&self, from: u64, id: u64) -> bool {
        let mut at = from;
        // Each one waits for one other at most: no longer than all of them.
        for _ in 0..=self.members.len() {
            let wants = self.members.get(&at).and_then(|m| m.wants.as_ref());
            let Some(next) = wants.and_then(|file| self.held.get(file)) else {
                return false;
            };
            if *next == id {
                return true;
            }
            at = *next;
        }
        false
    }
}

impl Claims {
    /// One more agent, asked `name`. It has its place and its files until
    /// what this gives, and every clone of it, is dropped.
    pub fn join(&self, name: &str) -> Claim {
        let mut state = self.0.lock();
        state.next += 1;
        let id = state.next;
        let member = Member {
            name: name.to_owned(),
            works: false,
            alone: false,
            wants: None,
        };
        state.members.insert(id, member);
        drop(state);
        let of = self.0.clone();
        Claim(Arc::new(Leaves { of, id }))
    }

    /// How many work now.
    pub fn at_work(&self) -> usize {
        self.0.lock().members.values().filter(|m| m.works).count()
    }
}

/// The part of one agent among the others.
#[derive(Clone)]
pub struct Claim(Arc<Leaves>);

struct Leaves {
    of: Arc<Shared>,
    id: u64,
}

impl Drop for Leaves {
    fn drop(&mut self) {
        let mut state = self.of.lock();
        state.members.remove(&self.id);
        state.held.retain(|_, by| *by != self.id);
        drop(state);
        self.of.changed.notify_all();
    }
}

impl fmt::Debug for Claim {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Claim").field(&self.0.id).finish()
    }
}

impl Claim {
    /// Waits for a place among `most`; `alone`, for all the others to end,
    /// and they wait for it. Says what it waits for each time that changes.
    /// False when the person stopped it before.
    pub fn place(
        &self,
        most: usize,
        alone: bool,
        cancel: &AtomicBool,
        waits: &mut dyn FnMut(Queue),
    ) -> bool {
        let Leaves { of, id } = &*self.0;
        let mut state = of.lock();
        let mut told = None;
        loop {
            if cancel.load(Ordering::Relaxed) {
                return false;
            }
            let before = state.before(*id, most.max(1), alone);
            let Some(queue) = before else {
                if let Some(me) = state.members.get_mut(id) {
                    (me.works, me.alone) = (true, alone);
                }
                return true;
            };
            if told.as_ref() != Some(&queue) {
                waits(queue.clone());
                told = Some(queue);
            }
            state = match of.changed.wait_timeout(state, LOOK) {
                Ok((state, _)) => state,
                Err(e) => e.into_inner().0,
            };
        }
    }

    /// Takes a file it is about to change, after the one that has it. While
    /// it waits, its place is for another.
    pub fn take(&self, path: &str, cancel: &AtomicBool, waits: &mut dyn FnMut(Queue)) -> Taken {
        let Leaves { of, id } = &*self.0;
        let file = key(path);
        let mut state = of.lock();
        let mut told = None;
        let taken = loop {
            let by = state.held.get(&file).copied().filter(|by| by != id);
            let Some(by) = by else {
                state.held.insert(file, *id);
                break match told {
                    None => return Taken::Now,
                    Some(_) => Taken::Later,
                };
            };
            let name = state.members.get(&by).map(|m| m.name.clone());
            let name = name.unwrap_or_default();
            if state.waits_for(by, *id) {
                break Taken::Never(name);
            }
            if cancel.load(Ordering::Relaxed) {
                break Taken::Stopped;
            }
            if told != Some(by) {
                waits(Queue::File {
                    path: path.to_owned(),
                    by: name,
                });
                told = Some(by);
                if let Some(me) = state.members.get_mut(id) {
                    (me.wants, me.works) = (Some(file.clone()), false);
                }
                of.changed.notify_all();
            }
            state = match of.changed.wait_timeout(state, LOOK) {
                Ok((state, _)) => state,
                Err(e) => e.into_inner().0,
            };
        };
        if let Some(me) = state.members.get_mut(id) {
            // It goes on at once, one too many for a moment: what it began
            // is sooner over than what did not start.
            (me.wants, me.works) = (None, true);
        }
        taken
    }

    /// Takes a file without waiting: false when another one has it.
    pub fn takes(&self, path: &str) -> bool {
        let Leaves { of, id } = &*self.0;
        let mut state = of.lock();
        *state.held.entry(key(path)).or_insert(*id) == *id
    }

    /// It works no more, and keeps only these files, until what it did there
    /// is written or refused.
    pub fn over<'a>(&self, files: impl IntoIterator<Item = &'a str>) {
        let Leaves { of, id } = &*self.0;
        let kept: BTreeSet<String> = files.into_iter().map(key).collect();
        let mut state = of.lock();
        if let Some(me) = state.members.get_mut(id) {
            (me.works, me.wants) = (false, None);
        }
        let before = state.held.len();
        state
            .held
            .retain(|file, by| by != id || kept.contains(file));
        let freed = state.held.len() != before;
        drop(state);
        if freed || kept.is_empty() {
            of.changed.notify_all();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    static GO: AtomicBool = AtomicBool::new(false);

    /// Runs `work` aside: what it waits for, then what came of it.
    fn aside<T: Send + 'static>(
        work: impl FnOnce(&mut dyn FnMut(Queue)) -> T + Send + 'static,
    ) -> (mpsc::Receiver<Queue>, std::thread::JoinHandle<T>) {
        let (says, said) = mpsc::channel();
        let work = std::thread::spawn(move || work(&mut |queue| says.send(queue).unwrap()));
        (said, work)
    }

    fn soon(said: &mpsc::Receiver<Queue>) -> Queue {
        said.recv_timeout(Duration::from_secs(20)).unwrap()
    }

    #[test]
    fn two_that_want_one_file_go_one_after_the_other() {
        let claims = Claims::default();
        let (cart, tax) = (claims.join("the cart"), claims.join("the taxes"));
        assert_eq!(cart.take("src/Cart.rs", &GO, &mut |_| ()), Taken::Now);
        // Another file is not the same one, and its own is still its own.
        assert_eq!(cart.take("src/a.rs", &GO, &mut |_| ()), Taken::Now);
        assert_eq!(cart.take("src/cart.rs", &GO, &mut |_| ()), Taken::Now);
        let (said, second) = aside(move |waits| (tax.take("src/cart.rs", &GO, waits), tax));
        let waited = Queue::File {
            path: "src/cart.rs".into(),
            by: "the cart".into(),
        };
        assert_eq!(soon(&said), waited);
        // Over, it keeps what waits for the person.
        cart.over(["src/cart.rs"]);
        std::thread::sleep(LOOK * 3);
        assert!(!second.is_finished());
        cart.over([]);
        let (taken, tax) = second.join().unwrap();
        assert_eq!(taken, Taken::Later);
        assert_eq!(cart.0.of.lock().held.len(), 1);
        drop(tax);
        assert!(cart.0.of.lock().held.is_empty());
    }

    #[test]
    fn one_that_fails_leaves_its_files_to_the_others() {
        let claims = Claims::default();
        let (lost, next) = (claims.join("lost"), claims.join("next"));
        assert_eq!(lost.take("a", &GO, &mut |_| ()), Taken::Now);
        let (said, second) = aside(move |waits| next.take("a", &GO, waits));
        soon(&said);
        let ended = std::thread::spawn(move || {
            let _held = lost;
            panic!("a bug in an agent");
        });
        assert!(ended.join().is_err());
        assert_eq!(second.join().unwrap(), Taken::Later);
    }

    #[test]
    fn none_waits_for_one_that_waits_for_it() {
        let claims = Claims::default();
        let all = ["one", "two", "three"].map(|name| claims.join(name));
        let [one, two, three] = all.clone();
        for (each, file) in all.iter().zip(["a", "b", "c"]) {
            assert_eq!(each.take(file, &GO, &mut |_| ()), Taken::Now);
        }
        let (said, first) = aside(move |waits| one.take("b", &GO, waits));
        soon(&said);
        let (said, second) = aside(move |waits| two.take("c", &GO, waits));
        soon(&said);
        // The third closes the circle: it is told so, and the others go on.
        let none = &mut |queue| panic!("{queue:?}");
        assert_eq!(three.take("a", &GO, none), Taken::Never("one".into()));
        three.over([]);
        assert_eq!(second.join().unwrap(), Taken::Later);
        all[1].over([]);
        assert_eq!(first.join().unwrap(), Taken::Later);
    }

    #[test]
    fn a_place_is_waited_for_and_one_that_waits_gives_its_own() {
        let claims = Claims::default();
        let [one, two, three] = ["one", "two", "three"].map(|name| claims.join(name));
        assert!(one.place(2, false, &GO, &mut |_| ()));
        assert!(two.place(2, false, &GO, &mut |_| ()));
        assert_eq!(claims.at_work(), 2);
        let (said, third) = aside(move |waits| (three.place(2, false, &GO, waits), three));
        assert_eq!(soon(&said), Queue::Place(2));
        assert_eq!(one.take("a", &GO, &mut |_| ()), Taken::Now);
        let (said, second) = aside(move |waits| (two.take("a", &GO, waits), two));
        soon(&said);
        // The place of the one that waits for a file.
        let (placed, three) = third.join().unwrap();
        assert!(placed);
        drop(one);
        let (taken, _two) = second.join().unwrap();
        assert_eq!((taken, claims.at_work()), (Taken::Later, 2));
        drop(three);
        assert_eq!(claims.at_work(), 1);
    }

    #[test]
    fn one_that_writes_in_the_project_works_alone() {
        let claims = Claims::default();
        let [one, own, last] = ["one", "own", "last"].map(|name| claims.join(name));
        assert!(one.place(3, false, &GO, &mut |_| ()));
        let (said, second) = aside(move |waits| (own.place(3, true, &GO, waits), own));
        assert_eq!(soon(&said), Queue::Alone);
        one.over([]);
        let (placed, own) = second.join().unwrap();
        assert!(placed);
        let (said, third) = aside(move |waits| last.place(3, false, &GO, waits));
        assert_eq!(soon(&said), Queue::Alone);
        own.over(["a"]);
        assert!(third.join().unwrap());
    }

    #[test]
    fn the_person_stops_one_that_waits() {
        let claims = Claims::default();
        let (one, two) = (claims.join("one"), claims.join("two"));
        assert_eq!(one.take("a", &GO, &mut |_| ()), Taken::Now);
        assert!(one.place(1, false, &GO, &mut |_| ()));
        let stop = AtomicBool::new(true);
        assert_eq!(two.take("a", &stop, &mut |_| ()), Taken::Stopped);
        assert!(!two.place(1, false, &stop, &mut |_| ()));
        // It wants nothing any more: the first one is not refused for it.
        assert_eq!(two.take("b", &GO, &mut |_| ()), Taken::Now);
        let gone = AtomicBool::new(true);
        assert_eq!(one.take("b", &gone, &mut |_| ()), Taken::Stopped);
    }
}
