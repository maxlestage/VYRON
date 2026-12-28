//! What happened to the project of a window, told to all those who asked.
//!
//! Those who listen are a list written in the code of the window
//! ([`Listener`]); [`publish`] tells each of them, in the order of the list,
//! on the thread that calls it. [`Announced`] keeps what was said to be
//! open, so that each project opened is closed once, and only once.
//!
//! An event tells a fact. It never gives a right: whoever wants to run
//! something of a folder asks for its trust where it is kept, even after
//! [`PlatformEvent::FolderTrusted`]. And what protects the person is called
//! by its name before the event, never through this list.

use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use vyron_platform_core::{Changes, ProjectId};

/// A folder open in a window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    /// The folder.
    pub folder: PathBuf,
    /// Which project it is, when that is already known: nobody waits for it.
    pub id: Option<ProjectId>,
}

/// What happened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlatformEvent {
    /// A folder is open, its settings read.
    ProjectOpened(Place),
    /// A folder is about to be left: the window still shows it.
    ProjectClosed(Place),
    /// The person said to trust the folder open.
    FolderTrusted(Place),
    /// Files were written, in the project or not: the work is over. Shared:
    /// there may be thousands of them.
    FilesChanged(Arc<Changes>),
    /// The person did it themselves, in this window, and it is over. Neither
    /// an agent, a tool, the automatic save nor another program says it.
    PersonDid(Deed),
}

/// What the person did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Deed {
    /// They opened this file, in a tab: not one of the last session, that
    /// comes back by itself.
    Opened(PathBuf),
    /// They saved this file.
    Saved(PathBuf),
    /// They committed in this repository.
    Committed(PathBuf),
}

/// One that is told what happens to `C`, the window.
pub struct Listener<C> {
    /// Its name, for the log.
    pub name: &'static str,
    /// What it does of an event: it forgets, stops or starts, and never
    /// waits, reads a file, changes the project of the window, nor counts on
    /// another having heard before it.
    pub hear: fn(&mut C, &PlatformEvent),
}

// Not derived: that would ask it of the window too.
impl<C> Clone for Listener<C> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<C> Copy for Listener<C> {}

/// A listener that did not do well.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trouble {
    /// Its name.
    pub listener: &'static str,
    /// What happened to it.
    pub why: Why,
}

/// What happened to a listener.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Why {
    /// It failed, saying this. The others were told all the same.
    Failed(String),
    /// It held the window this long.
    Slow(Duration),
}

/// Half an image at sixty a second: longer than this is seen.
const SLOW: Duration = Duration::from_millis(8);

/// Tells each of `listeners`, in their order. One that fails does not keep
/// the others from hearing; one that never ends cannot be stopped.
pub fn publish<C>(to: &mut C, listeners: &[Listener<C>], event: &PlatformEvent) -> Vec<Trouble> {
    let mut troubles = Vec::new();
    for Listener { name, hear } in listeners {
        let start = Instant::now();
        let ended = catch_unwind(AssertUnwindSafe(|| hear(to, event)));
        let took = start.elapsed();
        let why = match ended {
            Err(said) => Why::Failed(words(&*said)),
            Ok(()) if took > SLOW => Why::Slow(took),
            Ok(()) => continue,
        };
        troubles.push(Trouble {
            listener: name,
            why,
        });
    }
    troubles
}

/// The words of a failure.
fn words(said: &(dyn Any + Send)) -> String {
    let short = said.downcast_ref::<&str>().map(|s| (*s).to_owned());
    short
        .or_else(|| said.downcast_ref::<String>().cloned())
        .unwrap_or_default()
}

/// What was last said to be open.
#[derive(Debug, Clone, Default)]
pub struct Announced {
    open: Option<Place>,
}

impl Announced {
    /// The folder said to be open.
    pub fn folder(&self) -> Option<&Path> {
        self.open.as_ref().map(|p| p.folder.as_path())
    }

    /// The window goes to `next`, or to no folder: what to say of the one it
    /// leaves. Nothing when it stays in it, or had none.
    pub fn leaving(&mut self, next: Option<&Path>) -> Option<PlatformEvent> {
        if self.folder() == next {
            return None;
        }
        self.open.take().map(PlatformEvent::ProjectClosed)
    }

    /// The window is in `place`: what to say of it. Nothing when it was
    /// already said, or while another folder was not said to be left.
    pub fn entered(&mut self, place: Place) -> Option<PlatformEvent> {
        if self.open.is_some() {
            return None;
        }
        self.open = Some(place.clone());
        Some(PlatformEvent::ProjectOpened(place))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(folder: &str) -> Place {
        Place {
            folder: PathBuf::from(folder),
            id: None,
        }
    }

    /// A window that writes down what its listeners do.
    #[derive(Default)]
    struct Heard(Vec<String>);

    #[test]
    fn each_is_told_in_the_order_of_the_list() {
        let list = [
            Listener::<Heard> {
                name: "one",
                hear: |w, _| w.0.push("one".into()),
            },
            Listener {
                name: "two",
                hear: |w, event| {
                    if let PlatformEvent::ProjectOpened(place) = event {
                        w.0.push(format!("two in {}", place.folder.display()));
                    }
                },
            },
        ];
        let mut window = Heard::default();
        let event = PlatformEvent::ProjectOpened(at("shop"));
        assert_eq!(publish(&mut window, &list, &event), []);
        assert_eq!(window.0, ["one", "two in shop"]);
        // An event it has no use for is only heard.
        publish(
            &mut window,
            &list,
            &PlatformEvent::FolderTrusted(at("shop")),
        );
        assert_eq!(window.0, ["one", "two in shop", "one"]);
    }

    #[test]
    fn one_that_fails_does_not_keep_the_others_from_hearing() {
        let list = [
            Listener::<Heard> {
                name: "breaks",
                hear: |_, _| panic!("a drawer is stuck"),
            },
            Listener {
                name: "counts",
                hear: |w, _| panic!("{} drawers", w.0.len()),
            },
            Listener {
                name: "sleeps",
                hear: |_, _| std::thread::sleep(SLOW * 2),
            },
            Listener {
                name: "last",
                hear: |w, _| w.0.push("last".into()),
            },
        ];
        let mut window = Heard::default();
        let troubles = publish(
            &mut window,
            &list,
            &PlatformEvent::ProjectClosed(at("shop")),
        );
        assert_eq!(window.0, ["last"]);
        // The last may be slow too, on a machine that is busy.
        let names: Vec<_> = troubles.iter().take(3).map(|t| t.listener).collect();
        assert_eq!(names, ["breaks", "counts", "sleeps"]);
        assert_eq!(troubles[0].why, Why::Failed("a drawer is stuck".into()));
        assert_eq!(troubles[1].why, Why::Failed("0 drawers".into()));
        assert!(matches!(troubles[2].why, Why::Slow(took) if took > SLOW));
    }

    #[test]
    fn each_project_opened_is_closed_once() {
        let mut said = Announced::default();
        // Nothing was open.
        assert_eq!(said.leaving(Some(Path::new("shop"))), None);
        assert_eq!(said.leaving(None), None);
        let shop = PlatformEvent::ProjectOpened(at("shop"));
        assert_eq!(said.entered(at("shop")), Some(shop));
        // The same folder, opened again: nothing happened.
        assert_eq!(said.leaving(Some(Path::new("shop"))), None);
        assert_eq!(said.entered(at("shop")), None);
        assert_eq!(said.folder(), Some(Path::new("shop")));
        // Another one.
        let left = PlatformEvent::ProjectClosed(at("shop"));
        assert_eq!(said.leaving(Some(Path::new("site"))), Some(left));
        assert_eq!(said.leaving(Some(Path::new("site"))), None);
        assert!(said.entered(at("site")).is_some());
        // None.
        let left = PlatformEvent::ProjectClosed(at("site"));
        assert_eq!(said.leaving(None), Some(left));
        assert_eq!(said.leaving(None), None);
        assert_eq!(said.folder(), None);
    }

    #[test]
    fn an_event_can_go_to_another_thread() {
        // What keeps the events (a journal) will write a copy of them there.
        fn goes<T: Clone + Send + Sync + 'static>() {}
        goes::<PlatformEvent>();
    }
}
