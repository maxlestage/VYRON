//! What writes the lines of one task.

use crate::writer::Order;
use crate::{Entry, What, Who};
use std::sync::mpsc::Sender;

/// Writes the lines of one task: all bear its number and its project. One
/// that is of [`Scribe::nowhere`] writes nothing.
#[derive(Debug, Clone, Default)]
pub struct Scribe {
    to: Option<Sender<Order>>,
    task: String,
    project: String,
    project_id: String,
    agent: Option<Who>,
}

impl Scribe {
    /// One that writes nothing: VYRON keeps no file, or for a test.
    pub fn nowhere() -> Scribe {
        Scribe::default()
    }

    pub(crate) fn new(to: Sender<Order>) -> Scribe {
        Scribe {
            to: Some(to),
            ..Scribe::default()
        }
    }

    /// For a task of this number, done by `agent`.
    pub fn of(self, task: impl Into<String>, agent: Who) -> Scribe {
        Scribe {
            task: task.into(),
            agent: Some(agent),
            ..self
        }
    }

    /// In the project of this folder; its identity, when it is known.
    pub fn at(self, project: impl Into<String>, id: impl Into<String>) -> Scribe {
        Scribe {
            project: project.into(),
            project_id: id.into(),
            ..self
        }
    }

    /// The folder of the project, or nothing.
    pub fn project(&self) -> &str {
        &self.project
    }

    /// Writes what the agent of this task did.
    pub fn agent(&self, what: What, on: impl Into<String>, said: impl Into<String>) {
        let who = self.agent.clone().unwrap_or(Who::Agent);
        self.write(Entry::new(who, what).on(on).said(said));
    }

    /// Writes what came of what the agent did.
    pub fn came(&self, ok: bool, on: impl Into<String>) {
        let who = self.agent.clone().unwrap_or(Who::Agent);
        self.write(Entry::new(who, What::Came).on(on).ok(ok));
    }

    /// Writes how the task ended, and whether its tests prove the work:
    /// `None` when there was nothing to prove.
    pub fn ended(&self, on: impl Into<String>, said: impl Into<String>, proved: Option<bool>) {
        let who = self.agent.clone().unwrap_or(Who::Agent);
        let mut entry = Entry::new(who, What::Ended).on(on).said(said);
        entry.ok = proved;
        self.write(entry);
    }

    /// Writes what the person did of it.
    pub fn person(&self, what: What, on: impl Into<String>, said: impl Into<String>) {
        self.write(Entry::new(Who::Person, what).on(on).said(said));
    }

    /// Writes the answer of the person about `on`.
    pub fn answered(&self, yes: bool, on: impl Into<String>, said: impl Into<String>) {
        let entry = Entry::new(Who::Person, What::Answered);
        self.write(entry.on(on).said(said).ok(yes));
    }

    fn write(&self, entry: Entry) {
        if let Some(to) = &self.to {
            // Its thread is gone only with the window.
            let _ = to.send(Order::Write(Box::new(Entry {
                task: self.task.clone(),
                project: self.project.clone(),
                project_id: self.project_id.clone(),
                ..entry
            })));
        }
    }
}
