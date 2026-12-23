//! Whether an agent may start a program that holds code of the project.
//!
//! The window answers for the person: they trust the folder, or not yet. It
//! can take its answer back while the agent works, because another folder was
//! opened or this one is not trusted any more: nothing more is started then.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// The leave to run what a project holds, for one task. The window keeps a
/// copy of it, to [withdraw](Permit::withdraw) it. Withdrawn, it does not
/// come back: a new task asks for its own.
#[derive(Debug, Clone)]
pub struct Permit(Arc<AtomicBool>);

impl Permit {
    /// The answer for a task: `trusted` when the person trusts the folder.
    pub fn new(trusted: bool) -> Permit {
        Permit(Arc::new(AtomicBool::new(trusted)))
    }

    /// Takes the leave back, for every copy of it.
    pub fn withdraw(&self) {
        self.0.store(false, Ordering::SeqCst);
    }

    /// Whether what the project holds may run, now: asked just before each
    /// start, never kept.
    pub fn may_run(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

/// Two copies of the same leave.
impl PartialEq for Permit {
    fn eq(&self, other: &Permit) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for Permit {}
