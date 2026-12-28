//! The servers of a project that runs in its container: those it has there.
//! A container without one leaves the work to that of this computer.

use super::*;
use vyron_container::Joined;
use vyron_core::process::{Room, Sides};

/// The server of a language in the container of a project.
pub(super) enum There {
    /// The project runs on this computer, or its container has none.
    None,
    /// Its container is asked.
    Looking,
    /// This one.
    Found(&'static Spec, Arc<Sides>),
}

impl Workbench {
    /// Once a container was joined or left, the servers start again where
    /// the project now runs.
    pub(super) fn lsp_follow_rooms(&mut self) {
        let now = self.running.rooms.changes();
        let there = &mut self.language.lsp.there;
        if there.seen == now {
            return;
        }
        *there = InPlaces::default();
        there.seen = now;
        self.language.lsp.offers.clear();
        self.lsp_stop();
    }

    /// The server of the container for a file of its project.
    pub(super) fn lsp_there(&mut self, path: &Path, language: Language) -> There {
        if self.language.lsp.chosen.contains(&language) {
            return There::None;
        }
        let Some(joined) = self.running.rooms.of(path) else {
            return There::None;
        };
        if self.is_held(&joined.root) {
            return There::None;
        }
        let key = (Room::name(&*joined), language);
        let there = &mut self.language.lsp.there;
        if let Some(mut looking) = there.looking.remove(&key) {
            match looking.poll() {
                None => {
                    there.looking.insert(key, looking);
                    return There::Looking;
                }
                Some(task::Ended::Done(found)) => {
                    there.found.insert(key.clone(), found);
                }
                Some(task::Ended::Lost) => {
                    there.found.insert(key.clone(), None);
                }
            }
        }
        match there.found.get(&key).copied() {
            Some(None) => There::None,
            Some(Some(spec)) => match self.lsp_place_of(&joined) {
                Some(place) => There::Found(spec, place),
                None => There::None,
            },
            None => {
                let root = joined.root.clone();
                let room: Arc<dyn Room> = joined;
                let look = move |w: &task::Worker<()>| {
                    let there = |s: &&Spec| {
                        let ask = format!("command -v {}", s.program);
                        let (stop, may) = (w.stop_flag(), || true);
                        let room = Some(room.clone());
                        toolchain::answer(&ask, &root, &[], room, stop, &may).is_some()
                    };
                    servers::for_language(language).iter().find(there)
                };
                let look = Task::spawn("vyron-lsp-there", &self.repaint, look);
                self.language.lsp.there.looking.insert(key, look);
                There::Looking
            }
        }
    }

    /// The two sides of this container, for its servers and its debugger: the
    /// sources of the libraries they lead to are brought once.
    pub(crate) fn lsp_place_of(&mut self, joined: &Arc<Joined>) -> Option<Arc<Sides>> {
        let name = Room::name(&**joined);
        let places = &mut self.language.lsp.there.places;
        if let Some(place) = places.get(&name) {
            return Some(place.clone());
        }
        let own = vyron_platform_core::TaskId::random().ok()?;
        // Open documents have the real names of their files.
        let folder = std::env::temp_dir().canonicalize().ok()?;
        let shelf = folder.join(format!("vyron-there-{own}"));
        let place = Arc::new(Sides::new(joined.clone(), shelf));
        places.insert(name, place.clone());
        Some(place)
    }

    /// The server that led to this file of its container, brought to be read.
    pub(super) fn lsp_that_brought(&self, path: &Path, language: Language) -> Option<usize> {
        let specs = servers::for_language(language);
        let of = |s: &Server| {
            let brought = s.place.as_ref().is_some_and(|p| p.is_brought(path));
            brought && specs.iter().any(|spec| spec.program == s.spec.program)
        };
        self.language.lsp.servers.iter().position(of)
    }

    /// Looks again for the server of a language where the open project runs.
    /// Whether it is there; nothing while its container is asked.
    pub(super) fn lsp_look_again(&mut self, language: Language) -> Option<bool> {
        let root = self.explorer.tree.as_ref().map(|t| t.root().to_path_buf());
        if let Some(root) = root {
            match self.lsp_there(&root, language) {
                There::Looking => return None,
                There::Found(..) => return Some(true),
                There::None => {}
            }
        }
        Some(self.lsp_find(language).is_some())
    }

    /// Forgets what is known of the servers of a language, to look again.
    pub(super) fn lsp_forget_found(&mut self, language: Language) {
        let lsp = &mut self.language.lsp;
        lsp.found.remove(&language);
        lsp.told.remove(&language);
        lsp.there.found.retain(|(_, l), _| *l != language);
    }
}

/// Starts a server where it runs.
pub(super) fn start_in_place(
    spec: &Spec,
    program: &Path,
    place: Option<&Arc<Sides>>,
    root: &Path,
    wake: impl Fn(std::time::Duration) + Send + std::marker::Sync + 'static,
) -> std::io::Result<Client> {
    match place {
        None => Client::start(program, spec.args, root, wake),
        Some(place) => Client::start_there(place.clone(), spec.program, spec.args, root, wake),
    }
}
