//! The notes of a shared project, put together with those of the others: on
//! this computer they are Project Memory, on the server a document.
//!
//! Three things are known at each time: what was put together last, what is
//! here now, and what the server has. What was written on both sides since is
//! kept, as after a merge of Git ([`Memory::together`]). Without a connection
//! nothing is lost: what is here waits for the next time.

use std::path::PathBuf;
use std::time::{Duration, Instant};
use vyron_collaboration::client::{Client, Trouble};
use vyron_collaboration::wire::Document;
use vyron_panel::host::Host;
use vyron_panel::task::{Ended, Task};
use vyron_platform_core::WorkspaceId;
use vyron_understand::memory::Memory;

/// The name of the document.
pub(super) const NAME: &str = "notes";
/// How long after a trouble it is tried again: a second, then twice as long
/// each time, up to this.
const AGAIN: Duration = Duration::from_secs(20);

/// What was put together.
struct Together {
    /// What was sent of this computer.
    sent: String,
    /// What came of it, and how many times the document was written.
    all: String,
    written: u64,
}

/// Where the notes are.
#[derive(Default)]
pub(super) struct Notes {
    /// What was put together last; none before the first look.
    base: Option<String>,
    /// How many times the notes of here had changed when they were sent.
    sent: Option<u64>,
    /// How many times the document was written, as it is known here, and as it
    /// was heard.
    known: u64,
    heard: u64,
    task: Option<(u64, Task<Result<Together, Trouble>>)>,
    /// Whether the person could write there then.
    wrote: bool,
    /// Not before then, after a trouble; and how many there were in a row.
    wait: Option<Instant>,
    troubles: u32,
    /// What the server has is to be looked at.
    looks: bool,
    /// The person was told of the trouble that goes on.
    told: bool,
}

impl Notes {
    /// The server says that the document was written.
    pub(super) fn written(&mut self, times: u64) {
        self.heard = self.heard.max(times);
    }

    /// What the server has is looked at again, whatever was heard.
    pub(super) fn look(&mut self) {
        self.back();
        self.looks = true;
    }

    /// The server answers again: nothing waits for a trouble that is over.
    pub(super) fn back(&mut self) {
        (self.wait, self.troubles) = (None, 0);
    }

    fn later(&mut self) {
        let wait = Duration::from_secs(1 << self.troubles.min(5)).min(AGAIN);
        self.troubles += 1;
        self.wait = Some(Instant::now() + wait);
    }

    /// Puts together what changed, here or there. A trouble is given once,
    /// when it begins and is not only the network.
    pub(super) fn follow(
        &mut self,
        host: &mut dyn Host,
        client: &Client,
        (workspace, kept): (WorkspaceId, Option<PathBuf>),
        writes: bool,
    ) -> Option<Trouble> {
        let mut trouble = None;
        if let Some((turn, task)) = &mut self.task
            && let Some(ended) = task.poll()
        {
            let turn = *turn;
            self.task = None;
            match ended {
                Ended::Done(Ok(all)) => {
                    self.told = false;
                    self.troubles = 0;
                    if host.take_notes(&all.sent, &all.all) {
                        // The notes changed by this are those that were put
                        // together: only what the person wrote meanwhile goes
                        // again.
                        self.sent = match host.notes() {
                            Some(now) if now == all.all => host.notes_changed(),
                            _ => Some(turn),
                        };
                        self.known = all.written;
                        self.heard = self.heard.max(all.written);
                        if let Some(path) = &kept {
                            let to = workspace.to_string();
                            // Lost, everything is put together again.
                            let _ = vyron_settings::keep_put_together(path, &to, NAME, &all.all);
                        }
                        self.base = Some(all.all);
                    } else {
                        self.later();
                    }
                }
                Ended::Done(Err(why)) => {
                    self.later();
                    let quiet = why == Trouble::Unreachable;
                    if !quiet && !std::mem::replace(&mut self.told, true) {
                        trouble = Some(why);
                    }
                }
                Ended::Lost => self.later(),
            }
        }
        if self.task.is_some() || self.wait.is_some_and(|until| Instant::now() < until) {
            return trouble;
        }
        self.wait = None;
        // Read-only notes, or a file that cannot be read, wait too.
        let Some(turn) = host.notes_changed() else {
            return trouble;
        };
        // Once they may write, what only stayed here goes.
        let same = self.sent == Some(turn) && self.wrote == writes;
        if same && self.known >= self.heard && !self.looks {
            return trouble;
        }
        let Some(here) = host.notes() else {
            return trouble;
        };
        let base = self.base.clone().or_else(|| {
            let path = kept.as_deref()?;
            vyron_settings::put_together(path, &workspace.to_string(), NAME)
        });
        let client = client.clone();
        let task = Task::spawn("vyron-team-notes", &host.repaint(), move |_| {
            together(&client, workspace, base.as_deref(), here, writes)
        });
        self.looks = false;
        self.wrote = writes;
        self.task = Some((turn, task));
        trouble
    }
}

/// Reads what the server has, puts both together, and writes that there when
/// the person may.
fn together(
    client: &Client,
    workspace: WorkspaceId,
    base: Option<&str>,
    here: String,
    writes: bool,
) -> Result<Together, Trouble> {
    let read = |text: &str| Memory::parse(text).ok();
    let base = base.and_then(read).unwrap_or_default();
    let ours = read(&here).ok_or(Trouble::NotOne)?;
    let join = |there: &Document| -> Option<String> {
        let theirs = read(&there.text)?;
        Memory::together(&base, &ours, theirs).text().ok()
    };
    if !writes {
        // A guest has what the others write, and keeps their own words here.
        let there = client.document(workspace, NAME)?;
        let all = join(&there).ok_or(Trouble::NotOne)?;
        return Ok(Together {
            sent: here,
            all,
            written: there.written,
        });
    }
    // Notes of a newer VYRON are not written over: it says so once.
    let mut unreadable = false;
    let done = client.bring_together(workspace, NAME, &mut |there| {
        let all = join(there);
        unreadable |= all.is_none();
        // Nobody wrote anything yet: nothing to begin with.
        all.filter(|_| there.written > 0 || !ours.entries.is_empty())
    })?;
    if unreadable {
        return Err(Trouble::NotOne);
    }
    let all = match done.text.is_empty() {
        true => here.clone(),
        false => done.text,
    };
    Ok(Together {
        sent: here,
        all,
        written: done.written,
    })
}
