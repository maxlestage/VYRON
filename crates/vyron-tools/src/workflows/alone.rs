//! The workflows that start by themselves, when the person saves or commits.
//!
//! What starts is what the person agreed to, word for word, in a folder they
//! trust. Only what they do themselves starts it: never what a workflow
//! writes, so that none can start itself again. What is done while one runs
//! asks for one more run at most.

use super::{FILE, Page, Part, Wish, WorkflowsState, page};
use std::collections::{HashSet, VecDeque};
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_panel::host::Host;
use vyron_panel::task::{self, Task};
use vyron_workflow::{Agreed, Alone, Start, Workflow};

/// What is to start.
#[derive(Default)]
pub(super) struct Waits {
    /// What the person did since the file was read.
    did: HashSet<Start>,
    reading: Option<Task<Found>>,
    /// Those that wait for their turn.
    next: VecDeque<Workflow>,
    /// What was said, and is not said again until the window is opened.
    said: HashSet<String>,
}

/// What the file says of what the person did.
#[derive(Default)]
struct Found {
    ready: Vec<Workflow>,
    /// The names of those that changed since the person agreed.
    changed: Vec<String>,
    /// Whether it cannot be read, or is wrong.
    wrong: bool,
}

impl Waits {
    /// Whether nothing is to start.
    #[cfg(test)]
    pub(super) fn is_calm(&self) -> bool {
        self.did.is_empty() && self.reading.is_none() && self.next.is_empty()
    }

    /// What was said can be said again.
    pub(super) fn forget_said(&mut self) {
        self.said.clear();
    }
}

impl WorkflowsState {
    /// The person did this, in the project open.
    pub fn person_did(&mut self, what: Start) {
        self.waits.did.insert(what);
    }

    /// Says why nothing started, once.
    pub(super) fn says_once(&mut self, host: &mut dyn Host, text: String) {
        if self.waits.said.insert(text.clone()) {
            host.say(Level::Warn, text);
        }
    }

    /// Starts what is to start, one after the other.
    pub(super) fn poll_alone(&mut self, host: &mut dyn Host) {
        let waits = &self.waits;
        if waits.did.is_empty() && waits.reading.is_none() && waits.next.is_empty() {
            return;
        }
        // Nothing of a folder that is not trusted is even read.
        let Some(root) = host.root().filter(|root| !host.is_held(root)) else {
            self.waits = Waits::default();
            return;
        };
        // The person looks at the window: it does not change under their eyes.
        if self.open {
            return;
        }
        self.enter(Some(root.clone()));
        let t = host.strings();
        if let Some(found) = task::take(&mut self.waits.reading, host, |t| t.wf_title) {
            if found.wrong {
                self.says_once(host, fill(t.wf_faults, &[&FILE]));
            }
            for name in found.changed {
                self.says_once(host, fill(t.wf_alone_held, &[&name]));
            }
            self.waits.next.extend(found.ready);
        }
        while !self.running() && self.given.is_none() {
            let Some(workflow) = self.waits.next.pop_front() else {
                break;
            };
            self.begin(
                host,
                Wish {
                    workflow,
                    part: Part::Changed,
                    keys: None,
                    alone: true,
                },
            );
        }
        let busy = self.running() || self.given.is_some() || self.waits.reading.is_some();
        if busy || self.waits.did.is_empty() {
            return;
        }
        let did = std::mem::take(&mut self.waits.did);
        let Some(dir) = host.kept_file("workflows") else {
            return;
        };
        let known = host.project_now(&root);
        let work = move |_: &task::Worker<()>| {
            if !root.join(FILE).exists() {
                return Found::default();
            }
            let agreed = known.wait().map(|known| known.file(&dir, ""));
            let agreed = agreed.map_or_else(Agreed::default, |dir| Agreed::read(&dir));
            if agreed.is_empty() {
                return Found::default();
            }
            // One with the task of a project inside was agreed to when the
            // window showed it: that project was trusted.
            let Page::Read(all) = page(&root, &|_| false, t) else {
                return Found {
                    wrong: true,
                    ..Found::default()
                };
            };
            let mut found = Found::default();
            for workflow in all {
                if !workflow.start.iter().any(|start| did.contains(start)) {
                    continue;
                }
                match agreed.of(&workflow) {
                    Alone::Yes => found.ready.push(workflow),
                    Alone::Changed => found.changed.push(workflow.name),
                    Alone::No => {}
                }
            }
            found
        };
        self.waits.reading = Some(Task::spawn("vyron-workflow-alone", &host.repaint(), work));
    }

    /// The person stopped one: what waited behind it does not start.
    pub(super) fn waits_no_more(&mut self) {
        self.waits.did.clear();
        self.waits.next.clear();
    }
}
