//! The history of a copy, that comes only when the person asks for it.
//!
//! A copy starts with the last commit alone. Here all those before it come,
//! with the files they had: a copy brought without them (`--filter`) would
//! ask the network in the middle of an ordinary command. Only a light copy has
//! them without: there, nothing is ever asked by an ordinary command. The tags
//! do not come: they could not be told from those the person made.

use super::access::fault;
use super::copy::{BASE, Copy, NO_SUCH_REF, no_branch};
use super::take::is_absent;
use super::{Access, Fault, OnProgress};
use std::collections::HashSet;

/// Where the history arrives; nothing stays there.
const PAST: &str = "refs/vyron/history";

/// How much of the history came.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum History {
    /// All of it is here.
    Whole,
    /// The host has thrown away what comes before the version of this copy:
    /// all that it still has came.
    Cut,
}

impl Copy {
    /// Whether the past of the version of this copy is here: of the one that
    /// came from the host, and of the commits made over it.
    pub fn has_history(&self) -> Result<bool, Fault> {
        let head = ["rev-parse", "-q", "--verify", "HEAD^{commit}"];
        // None on a branch just begun, without a commit.
        let from: &[&str] = if self.ask(&head).is_ok() {
            &[BASE, "HEAD"]
        } else {
            &[BASE]
        };
        self.is_whole(from)
    }

    /// Whether nothing is missing before these commits. Git itself only says
    /// whether something is missing somewhere, for ever once an old commit
    /// put aside has lost its past.
    pub(super) fn is_whole(&self, from: &[&str]) -> Result<bool, Fault> {
        // Without this file, the repository is not shallow.
        let cut = match std::fs::read_to_string(self.git_dir().join("shallow")) {
            Err(e) if is_absent(&e) => return Ok(true),
            other => other?,
        };
        let cut: HashSet<&str> = cut.lines().collect();
        let mut args = vec!["rev-list"];
        args.extend(from);
        let before = self.line(&args)?;
        Ok(!before.lines().any(|id| cut.contains(id)))
    }

    /// Brings all the commits before those that are here. The files, the
    /// branch and what the copy started from do not change. Stopped or
    /// failed, the copy is as before, and it can be asked again.
    pub fn bring_history(&self, access: &Access, on: OnProgress) -> Result<History, Fault> {
        if self.has_history()? {
            return Ok(History::Whole);
        }
        if self.git_dir().join("shallow.lock").exists() {
            // Not of a Git that is dead: resuming the copy took that away.
            return Err(Fault::Used("shallow.lock".into()));
        }
        let brought = self.all_before(access, on);
        let _ = self.ground.forget(PAST);
        if brought
            .as_ref()
            .is_err_and(|e| !matches!(e, Fault::Used(_)))
        {
            // What was received is of no use, and can be large.
            self.ground.sweep_fetch();
        }
        brought
    }

    fn all_before(&self, access: &Access, on: OnProgress) -> Result<History, Fault> {
        match self.past_of(&format!("refs/heads/{}", self.branch()), access, on) {
            Ok(_) if self.has_history()? => return Ok(History::Whole),
            // The branch was redone online, or deleted: the host may still
            // give the version this copy started from.
            Ok(_) | Err(Fault::NoBranch(_)) => {}
            Err(fault) => return Err(fault),
        }
        let base = self.line(&["rev-parse", "--verify", BASE])?;
        let given = self.past_of(&base, access, on)?;
        Ok(if given && self.has_history()? {
            History::Whole
        } else {
            History::Cut
        })
    }

    /// Brings `from`, a branch or a commit of the host, with all its past.
    /// False when the host does not have this commit any more, or gives none
    /// that is asked by its name.
    fn past_of(&self, from: &str, access: &Access, on: OnProgress) -> Result<bool, Fault> {
        let address = self.address();
        let said = self
            .ground
            .bring(address, from, PAST, &["--unshallow"], access, on)?;
        let has = |words: &str| said.err.contains(words);
        // A command of the person can have brought it all meanwhile.
        if said.ok || has("does not make sense") {
            return Ok(true);
        }
        let by_name = from.starts_with("refs/");
        if by_name && has(NO_SUCH_REF) {
            return Err(no_branch(address, self.branch(), access, on));
        }
        if !by_name && (has(NO_SUCH_REF) || has("not our ref") || has("unadvertised object")) {
            return Ok(false);
        }
        if has("shallow.lock") {
            return Err(Fault::Used("shallow.lock".into()));
        }
        Err(fault(&said.err, address))
    }
}
