//! The workflows of a project that the person lets start by themselves.
//!
//! The file of a project says when a workflow would start; it never makes it
//! start. The person agrees to the steps they see, on their computer. Once
//! one word of them changes, nobody agreed any more.

use crate::file::Workflow;
use crate::history::WorkflowKept;
use serde::{Deserialize, Serialize};
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;
use vyron_core::safe_file::{self, Held};

/// The format of the file.
const VERSION: u32 = 1;
/// The name of the file, beside the runs of the project.
const NAME: &str = "alone.json";
/// How long another window is waited for.
const WAIT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Kept {
    version: u32,
    alone: Vec<One>,
}

/// A workflow as the person saw it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct One {
    start: Vec<String>,
    workflow: WorkflowKept,
}

impl From<&Workflow> for One {
    fn from(workflow: &Workflow) -> One {
        let start = workflow.start.iter().map(|start| start.word().to_owned());
        One {
            start: start.collect(),
            workflow: workflow.into(),
        }
    }
}

/// Whether a workflow starts by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Alone {
    /// The person never said so.
    No,
    /// They did, and it is still the same.
    Yes,
    /// They did, and it changed since: it does not.
    Changed,
}

/// Those the person agreed to, for a project.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Agreed(Vec<One>);

impl Agreed {
    /// Reads what is kept in the folder of the runs of a project. What cannot
    /// be read agrees to nothing.
    pub fn read(folder: &Path) -> Agreed {
        let bytes = std::fs::read(folder.join(NAME)).unwrap_or_default();
        let kept = serde_json::from_slice::<Kept>(&bytes).ok();
        Agreed(
            kept.filter(|k| k.version == VERSION)
                .map_or_else(Vec::new, |k| k.alone),
        )
    }

    /// Whether there is none.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether this one starts by itself.
    pub fn of(&self, workflow: &Workflow) -> Alone {
        match self.0.iter().find(|one| one.workflow.id == workflow.id) {
            None => Alone::No,
            Some(one) if *one == workflow.into() => Alone::Yes,
            Some(_) => Alone::Changed,
        }
    }

    /// Keeps what the person says of this one, as they see it.
    pub fn say(folder: &Path, workflow: &Workflow, yes: bool) -> io::Result<Agreed> {
        let file: PathBuf = folder.join(NAME);
        let _held = Held::lock(&file, WAIT)?;
        let there = std::fs::read(&file).unwrap_or_default();
        let there = serde_json::from_slice(&there).unwrap_or_default();
        if safe_file::is_newer(&there, VERSION) {
            return Err(io::ErrorKind::Unsupported.into());
        }
        let Agreed(mut alone) = Agreed::read(folder);
        alone.retain(|one| one.workflow.id != workflow.id);
        if yes {
            alone.push(workflow.into());
        }
        let kept = Kept {
            version: VERSION,
            alone,
        };
        let how = safe_file::How {
            private: true,
            previous: false,
        };
        safe_file::write(&file, &serde_json::to_vec_pretty(&kept)?, how, |_| false)?;
        Ok(Agreed(kept.alone))
    }
}
