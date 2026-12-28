//! The terminals of the other computer: the `ssh` of the system in a tab of
//! the bottom panel, with the shell of the person there. Each has its own
//! connection, made once the person said yes for this folder; its questions
//! are asked where those of the files are, and not in the terminal, where a
//! program there could imitate them.

use super::line::{Cannot, Connecting};
use super::*;
use std::sync::atomic::AtomicBool;
use vyron_panels::terminal::{Tab, There};

/// The connection of a terminal, until its shell begins.
pub(super) struct Opened {
    connecting: Connecting<()>,
    began: Arc<AtomicBool>,
}

impl Programs {
    /// The connection of a terminal that asks something.
    pub(crate) fn asking_terminal(&mut self) -> Option<&mut Connecting<()>> {
        let mut all = self.terminals.iter_mut().map(|one| &mut one.connecting);
        all.find(|c| c.asked.is_some())
    }
}

/// Why a terminal of the other computer does not start now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Held {
    /// The person is asked whether something may run there.
    Asks,
    /// The folder it is for is not the one open.
    Closed,
}

impl Workbench {
    /// Where a terminal starts for this folder, when it is one of the project
    /// open on another computer.
    pub(crate) fn ssh_there(&self, folder: &Path) -> Option<There> {
        let p = self.ssh.project()?;
        let mut place = p.address().path().trim_end_matches('/').to_owned();
        for name in folder.strip_prefix(p.folder()).ok()? {
            place.push('/');
            place.push_str(name.to_str()?);
        }
        if place.is_empty() {
            place.push('/');
        }
        Some(There::new(
            p.computer().to_owned(),
            p.address().to_string(),
            place,
        ))
    }

    /// The file here that a terminal there names, when it is of the project
    /// open: never one of this computer that has the same name.
    pub(crate) fn ssh_named(&self, there: &There, name: &str) -> Option<PathBuf> {
        let p = self.ssh.project()?;
        if there.address != p.address().to_string() {
            return None;
        }
        let file = named(p.address().path(), &there.folder, name)?;
        // On Windows a name there can be a way out of the folder here.
        let path = p.mirror.path(&file);
        let is_inside = path.starts_with(p.folder());
        let known = p
            .list()
            .is_some_and(|l| l.files.binary_search(&file).is_ok());
        (is_inside && known).then_some(path)
    }

    /// Prepares the `ssh` of a terminal that is about to start, once it may.
    /// What it could not is written in the tab.
    pub(crate) fn ssh_terminal(&mut self, index: usize) -> Result<(), Held> {
        let allowed = self.may_run_there();
        let ssh = self.ssh_program();
        let (repaint, wake) = (self.repaint.clone(), self.waker());
        let t = self.strings();
        let Some(tab) = self.running.terminal.tabs.get_mut(index) else {
            return Ok(());
        };
        let Some(there) = &mut tab.there else {
            // Of this computer.
            return Ok(());
        };
        let Some(p) = self.ssh.project.as_mut() else {
            return Err(Held::Closed);
        };
        if there.address != p.address().to_string() {
            return Err(Held::Closed);
        }
        if !allowed {
            return Err(Held::Asks);
        }
        let began = Arc::new(AtomicBool::new(false));
        let made = ssh.ok_or(Cannot::NoProgram).and_then(|ssh| {
            let address = p.address().clone();
            Connecting::for_terminal(ssh, address, &there.folder, began.clone(), &repaint, wake)
        });
        match made {
            Ok((connecting, start)) => {
                there.began = began.clone();
                there.ssh = Some(start);
                p.programs.terminals.push(Opened { connecting, began });
            }
            Err(cannot) => tab.error = Some(cannot.text(p.computer(), t)),
        }
        Ok(())
    }

    /// Follows the connections of the terminals.
    pub(super) fn ssh_terminals_poll(&mut self) {
        let Some(p) = &mut self.ssh.project else {
            return;
        };
        let tabs = &self.running.terminal.tabs;
        let before = p.programs.terminals.len();
        let kept = &mut self.ssh.kept;
        p.programs.terminals.retain_mut(|one| {
            let mine = tabs.iter().find(|tab| {
                let there = tab.there.as_ref();
                there.is_some_and(|there| Arc::ptr_eq(&there.began, &one.began))
            });
            if mine.is_none_or(|tab| tab.exited().is_some()) {
                // Its `ssh` asks nothing any more.
                one.connecting.stop();
                return false;
            }
            one.connecting.follow(kept).is_none()
        });
        if p.programs.asking_terminal().is_some() {
            p.window_asks |= !p.window;
            p.window = true;
        } else if p.programs.terminals.len() < before && p.asked_enough() {
            self.running.terminal.focus = true;
        }
    }

    /// Ends the terminals of the folder open.
    pub(super) fn ssh_terminals_end(&mut self) {
        let Some(place) = self.ssh.project().map(|p| p.address().to_string()) else {
            return;
        };
        for i in (0..self.running.terminal.tabs.len()).rev() {
            let there = self.running.terminal.tabs[i].there.as_ref();
            if there.is_some_and(|there| there.address == place) {
                self.terminal_close(i);
            }
        }
    }

    /// Whether a terminal is where the project open is: there, for that one
    /// folder of another computer, in the container that was joined, or else
    /// here.
    pub(crate) fn is_where_we_are(&self, tab: &Tab) -> bool {
        let place = self.ssh.project().map(|p| p.address().to_string());
        let folder = self.terminal_folder().filter(|_| place.is_none());
        let room = folder.and_then(|folder| self.running.rooms.of(&folder));
        tab.there.as_ref().map(|there| &there.address) == place.as_ref()
            && tab.inside.as_ref().map(|run| &run.of().inside.id)
                == room.as_ref().map(|room| &room.inside.id)
    }

    /// Runs a line of the person in a terminal of the folder there; before
    /// their yes, it is only written in it.
    pub(crate) fn terminal_run_there(&mut self, text: String) {
        if !self.may_run_there() {
            self.terminal_type(&text);
            return;
        }
        self.show_terminal_of_the_project();
        let t = &self.running.terminal;
        let shown = t.tabs.get(t.active);
        if shown.is_some_and(|tab| tab.exited().is_some()) {
            self.terminal_new();
        }
        let t = &mut self.running.terminal;
        if let Some(tab) = t.tabs.get_mut(t.active) {
            tab.run_when_ready(text);
        }
    }
}

/// The name, in the project whose folder there is `root`, of what a shell
/// started in `folder` calls `name`; none for what is elsewhere there.
fn named(root: &str, folder: &str, name: &str) -> Option<String> {
    let mut whole = Vec::new();
    let from = if name.starts_with('/') { "" } else { folder };
    for part in from.split('/').chain(name.split('/')) {
        match part {
            "" | "." => {}
            ".." => _ = whole.pop(),
            part => whole.push(part),
        }
    }
    let root = root.split('/').filter(|part| !part.is_empty());
    let mut whole = whole.into_iter();
    for part in root {
        if whole.next() != Some(part) {
            return None;
        }
    }
    Some(whole.collect::<Vec<_>>().join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_there_is_one_of_the_project_or_none() {
        let file = |name| named("/srv/shop/", "/srv/shop/src", name);
        assert_eq!(file("cart.py").as_deref(), Some("src/cart.py"));
        assert_eq!(file("./../notes.md").as_deref(), Some("notes.md"));
        assert_eq!(file("/srv/shop//a b.txt").as_deref(), Some("a b.txt"));
        assert_eq!(file("/srv/shopping/cart.py"), None);
        assert_eq!(file("../../other/cart.py"), None);
        assert_eq!(file("/etc/passwd"), None);
        assert_eq!(named("/", "/", "etc/hosts").as_deref(), Some("etc/hosts"));
    }
}
