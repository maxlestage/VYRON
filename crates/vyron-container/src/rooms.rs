//! The containers VYRON joined, for all the parts of its window.

use crate::engine::Docker;
use crate::run::Joined;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use vyron_core::process::{Room, written_for};

/// The containers joined since VYRON is open. Its copies are the same list:
/// once the last one goes, the containers stop, but for those whose project
/// wants them to go on.
#[derive(Debug, Clone, Default)]
pub struct Rooms {
    list: Arc<List>,
    docker: Option<Docker>,
}

#[derive(Debug, Default)]
struct List {
    joined: Mutex<Vec<Arc<Joined>>>,
    changes: AtomicU64,
}

impl List {
    fn all(&self) -> MutexGuard<'_, Vec<Arc<Joined>>> {
        self.joined.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Rooms {
    /// Those this program runs, whatever this computer has.
    pub fn of_docker(docker: Docker) -> Rooms {
        Rooms {
            list: Arc::default(),
            docker: Some(docker),
        }
    }

    /// Who runs them; none when it is not on this computer.
    pub fn docker(&self) -> Option<Docker> {
        self.docker.clone().or_else(Docker::here)
    }

    /// Adds the container of a project, in the place of the one it had.
    pub fn enter(&self, joined: Joined) {
        let mut all = self.list.all();
        all.retain(|one| one.root != joined.root);
        all.push(Arc::new(joined));
        self.list.changes.fetch_add(1, Ordering::Relaxed);
    }

    /// The container of this project is no longer there.
    pub fn leave(&self, root: &Path) {
        self.list.all().retain(|one| one.root != root);
        self.list.changes.fetch_add(1, Ordering::Relaxed);
    }

    /// How many times one was joined or left: what runs in them looks again
    /// when it changes.
    pub fn changes(&self) -> u64 {
        self.list.changes.load(Ordering::Relaxed)
    }

    /// The same, for what runs a command: see [`Rooms::of`].
    pub fn room(&self, folder: &Path) -> Option<Arc<dyn Room>> {
        self.of(folder).map(|joined| joined as Arc<dyn Room>)
    }

    /// Makes commands for where those of this folder run: see
    /// [`vyron_core::process::written_for`].
    pub fn written<T>(&self, folder: &Path, write: impl FnOnce() -> T) -> T {
        written_for(self.room(folder), write)
    }

    /// The container where the commands of this folder run: that of the
    /// project it is in.
    pub fn of(&self, folder: &Path) -> Option<Arc<Joined>> {
        let all = self.list.all();
        let near = all.iter().filter(|one| folder.starts_with(&one.root));
        near.max_by_key(|one| one.root.components().count())
            .cloned()
    }
}

impl Drop for List {
    fn drop(&mut self) {
        for joined in self.all().drain(..) {
            if !joined.inside.goes_on {
                joined.docker.stop_behind(&joined.inside);
            }
        }
    }
}
