//! The work given to the workers of a team: a workflow of a project, at one
//! commit. Someone who writes in the project asks for it; a worker of the team
//! takes it, says how it goes, and gives back what it made.
//!
//! A worker sees nothing else: neither the notes, nor the files, nor who is
//! there. What it may do lasts as long as the job it has.

use super::{Answer, Caller, Store, broken, happened, number, reach, read};
use rusqlite::{OptionalExtension, Row, Transaction, params};
use vyron_collaboration::wire::*;
use vyron_platform_core::{DeviceId, JobId, WorkspaceId};

/// Without a word for this long, a worker is gone, and its job is lost.
pub const SILENT: i64 = 120;
/// How long a job waits for a worker: a day.
const WAITED_FOR: i64 = 24 * 3600;
/// How many jobs of a workspace are kept, the last ones.
const MOST_KEPT: i64 = 50;
/// How many may wait or run in a workspace.
const MOST_WAITING: i64 = 20;
/// The longest log that is kept: its end.
const MOST_LINES: usize = 200_000;

fn word(state: WorkState) -> &'static str {
    match state {
        WorkState::Waits => "waits",
        WorkState::Runs | WorkState::Asks => "runs",
        WorkState::Done => "done",
        WorkState::Stopped => "stopped",
        WorkState::Failed | WorkState::Other => "failed",
    }
}

fn state_of(word: &str) -> WorkState {
    match word {
        "waits" => WorkState::Waits,
        "runs" => WorkState::Runs,
        "done" => WorkState::Done,
        "stopped" => WorkState::Stopped,
        _ => WorkState::Failed,
    }
}

/// Why it did not run, as the file has it: a word, or nothing.
fn why_of(word: &str) -> Option<NotRun> {
    serde_json::from_value(serde_json::Value::String(word.to_owned()))
        .ok()
        .filter(|_| !word.is_empty())
}

fn why_word(why: Option<NotRun>) -> String {
    let word = why.and_then(|why| serde_json::to_value(why).ok());
    let word = word.and_then(|word| word.as_str().map(str::to_owned));
    word.unwrap_or_default()
}

/// The name of a commit, whole.
fn is_commit(text: &str) -> bool {
    let digit = |b: u8| matches!(b, b'0'..=b'9' | b'a'..=b'f');
    matches!(text.len(), 40 | 64) && text.bytes().all(digit)
}

/// The end of a text, from the start of a line.
fn end_of(text: &str, most: usize) -> &str {
    if text.len() <= most {
        return text;
    }
    let mut from = text.len() - most;
    while !text.is_char_boundary(from) {
        from += 1;
    }
    let end = &text[from..];
    end.split_once('\n').map_or(end, |(_, end)| end)
}

const COLUMNS: &str =
    "id, workflow, at_commit, branch, by, at, state, worker, steps, why, asked_to_stop";

fn job(row: &Row) -> rusqlite::Result<Job> {
    let steps: String = row.get(8)?;
    let (state, why): (String, String) = (row.get(6)?, row.get(9)?);
    Ok(Job {
        job: read(row, 0)?,
        workflow: row.get(1)?,
        commit: row.get(2)?,
        branch: row.get(3)?,
        by: row.get(4)?,
        at: row.get(5)?,
        state: state_of(&state),
        worker: row.get(7)?,
        steps: serde_json::from_str(&steps).unwrap_or_default(),
        why: why_of(&why),
        lines: String::new(),
    })
}

/// Whether the computer of the caller has a job under way in this workspace:
/// it may then give it files, and read them.
pub(super) fn works_there(
    tx: &Transaction,
    workspace: WorkspaceId,
    device: DeviceId,
) -> Answer<bool> {
    let sql = "SELECT 1 FROM jobs WHERE workspace = ?1 AND device = ?2 AND state = 'runs'";
    let both = params![workspace.to_string(), device.to_string()];
    let there = tx.query_row(sql, both, |_| Ok(())).optional();
    Ok(there.map_err(broken)?.is_some())
}

/// The jobs whose worker does not speak any more are lost, and those that
/// nobody took are given up.
fn give_up(tx: &Transaction, now: i64) -> Answer<()> {
    let sql = "UPDATE jobs SET state = 'failed', why = 'gone' WHERE state = 'runs' AND heard < ?1";
    tx.execute(sql, [now - SILENT]).map_err(broken)?;
    let sql = "UPDATE jobs SET state = 'stopped', why = 'nobody' WHERE state = 'waits' AND at < ?1";
    tx.execute(sql, [now - WAITED_FOR]).map_err(broken)?;
    Ok(())
}

impl Store {
    /// Someone asks for a workflow to be run by a worker.
    pub fn ask_job(&self, caller: &Caller, workspace: WorkspaceId, ask: &AskJob) -> Answer<JobId> {
        let named = |text: &str| {
            let good = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_');
            (1..=100).contains(&text.len()) && text.chars().all(good)
        };
        let branch = super::name(&ask.branch)?;
        if !named(&ask.workflow) || !is_commit(&ask.commit) {
            return Err(Refusal::Unreadable);
        }
        self.whole(|tx, now| {
            if reach(tx, workspace, caller.person)?.1 != Access::Write {
                return Err(Refusal::Forbidden);
            }
            let at = workspace.to_string();
            let sql = "SELECT remote IS NOT NULL FROM workspaces WHERE id = ?1";
            let has: bool = tx.query_row(sql, [&at], |r| r.get(0)).map_err(broken)?;
            if !has {
                // A worker would not know where to take the project.
                return Err(Refusal::Missing);
            }
            let sql = "SELECT count(*) FROM jobs WHERE workspace = ?1 AND state IN ('waits', 'runs')";
            let many: i64 = tx.query_row(sql, [&at], |r| r.get(0)).map_err(broken)?;
            if many >= MOST_WAITING {
                return Err(Refusal::Busy);
            }
            let job = JobId::random().map_err(broken)?;
            tx.execute(
                "INSERT INTO jobs VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'waits', NULL, '', '[]', '', '', 0, ?7)",
                params![
                    job.to_string(),
                    at,
                    ask.workflow,
                    ask.commit,
                    branch,
                    caller.name,
                    now
                ],
            )
            .map_err(broken)?;
            let sql = "DELETE FROM jobs WHERE workspace = ?1 AND state NOT IN ('waits', 'runs')
                       AND id NOT IN (SELECT id FROM jobs WHERE workspace = ?1
                                      ORDER BY rowid DESC LIMIT ?2)";
            tx.execute(sql, params![at, MOST_KEPT]).map_err(broken)?;
            let what = Happened::Job { job };
            happened(tx, workspace, &caller.name, now, &what)?;
            Ok(job)
        })
    }

    /// The jobs of a workspace, the last ones first.
    pub fn jobs(&self, caller: &Caller, workspace: WorkspaceId) -> Answer<Jobs> {
        self.whole(|tx, now| {
            reach(tx, workspace, caller.person)?;
            give_up(tx, now)?;
            let sql = format!(
                "SELECT {COLUMNS} FROM jobs WHERE workspace = ?1 ORDER BY rowid DESC LIMIT ?2"
            );
            let mut all = tx.prepare(&sql).map_err(broken)?;
            let rows = all.query_map(params![workspace.to_string(), MOST_KEPT], job);
            let rows = rows.map_err(broken)?;
            let jobs = rows.collect::<Result<_, _>>().map_err(broken)?;
            // Whether anyone would take one now.
            let (team, _) = reach(tx, workspace, caller.person)?;
            let sql = "SELECT count(*) FROM members WHERE team = ?1 AND role = 'worker'";
            let workers = tx.query_row(sql, [team.to_string()], |row| number(row, 0));
            let workers = workers.map_err(broken)? as usize;
            Ok(Jobs { jobs, workers })
        })
    }

    /// One of them, with what it wrote.
    pub fn job(&self, caller: &Caller, workspace: WorkspaceId, id: JobId) -> Answer<Job> {
        self.whole(|tx, now| {
            reach(tx, workspace, caller.person)?;
            give_up(tx, now)?;
            let sql = format!("SELECT {COLUMNS}, lines FROM jobs WHERE workspace = ?1 AND id = ?2");
            let both = params![workspace.to_string(), id.to_string()];
            let found = tx.query_row(&sql, both, |row| {
                Ok(Job {
                    lines: row.get(11)?,
                    ..job(row)?
                })
            });
            found.optional().map_err(broken)?.ok_or(Refusal::Missing)
        })
    }

    /// Someone who writes there stops a job: one that waits is over at once, a
    /// worker stops the other at its next word.
    pub fn stop_job(&self, caller: &Caller, workspace: WorkspaceId, id: JobId) -> Answer<()> {
        self.whole(|tx, now| {
            if reach(tx, workspace, caller.person)?.1 != Access::Write {
                return Err(Refusal::Forbidden);
            }
            let sql = "UPDATE jobs SET asked_to_stop = 1,
                              state = CASE state WHEN 'waits' THEN 'stopped' ELSE state END
                       WHERE workspace = ?1 AND id = ?2 AND state IN ('waits', 'runs')";
            let done = tx.execute(sql, params![workspace.to_string(), id.to_string()]);
            if done.map_err(broken)? == 0 {
                return Err(Refusal::Missing);
            }
            happened(tx, workspace, &caller.name, now, &Happened::Job { job: id })
        })
    }

    /// A worker takes the oldest job of its teams, when there is one.
    pub fn take_job(&self, caller: &Caller) -> Answer<Option<Given>> {
        self.whole(|tx, now| {
            let (person, device) = (caller.person.to_string(), caller.device.to_string());
            let sql = "SELECT 1 FROM members WHERE person = ?1 AND role = 'worker' LIMIT 1";
            let worker = tx.query_row(sql, [&person], |_| Ok(())).optional();
            if worker.map_err(broken)?.is_none() {
                return Err(Refusal::Forbidden);
            }
            // One at a time: what it had and does not speak of any more is
            // lost, it started again.
            let sql = "UPDATE jobs SET state = 'failed', why = 'gone' WHERE device = ?1 AND state = 'runs'";
            tx.execute(sql, [&device]).map_err(broken)?;
            let sql = "SELECT j.id, j.workspace, w.name, w.remote, j.workflow, j.at_commit
                       FROM jobs j JOIN workspaces w ON w.id = j.workspace
                       JOIN members m ON m.team = w.team
                       WHERE j.state = 'waits' AND m.person = ?1 AND m.role = 'worker'
                         AND w.remote IS NOT NULL
                       ORDER BY j.rowid LIMIT 1";
            let row = |row: &Row| {
                Ok(Given {
                    job: read(row, 0)?,
                    workspace: read(row, 1)?,
                    name: row.get(2)?,
                    remote: row.get(3)?,
                    workflow: row.get(4)?,
                    commit: row.get(5)?,
                })
            };
            let given = tx.query_row(sql, [&person], row).optional();
            let Some(given) = given.map_err(broken)? else {
                return Ok(None);
            };
            let sql = "UPDATE jobs SET state = 'runs', device = ?1, worker = ?2, heard = ?3
                       WHERE id = ?4";
            let all = params![device, caller.name, now, given.job.to_string()];
            tx.execute(sql, all).map_err(broken)?;
            let what = Happened::Job { job: given.job };
            happened(tx, given.workspace, &caller.name, now, &what)?;
            Ok(Some(given))
        })
    }

    /// A worker says how its job goes; whether it goes on.
    pub fn tell_job(&self, caller: &Caller, id: JobId, told: &TellJob) -> Answer<GoesOn> {
        let steps = serde_json::to_string(&told.steps).map_err(broken)?;
        if told.steps.len() > 200 || steps.len() > 100_000 {
            return Err(Refusal::Unreadable);
        }
        self.whole(|tx, now| {
            let sql = "SELECT workspace, steps, asked_to_stop FROM jobs
                       WHERE id = ?1 AND device = ?2 AND state = 'runs'";
            let both = params![id.to_string(), caller.device.to_string()];
            let row = |row: &Row| -> rusqlite::Result<(WorkspaceId, String, bool)> {
                Ok((read(row, 0)?, row.get(1)?, row.get(2)?))
            };
            let there = tx.query_row(sql, both, row).optional().map_err(broken)?;
            let (workspace, before, stop) = there.ok_or(Refusal::Missing)?;
            let state = word(told.state);
            let sql = "UPDATE jobs SET state = ?1, steps = ?2, lines = ?3, why = ?4, heard = ?5
                       WHERE id = ?6";
            let lines = end_of(&told.lines, MOST_LINES);
            let all = params![state, steps, lines, why_word(told.why), now, id.to_string()];
            tx.execute(sql, all).map_err(broken)?;
            // Not for each line: when a step moves, or at the end.
            if state != "runs" || before != steps {
                let what = Happened::Job { job: id };
                happened(tx, workspace, &caller.name, now, &what)?;
            }
            Ok(GoesOn { stop })
        })
    }

    /// What nobody speaks of any more is given up.
    pub(super) fn clean_jobs(&self) -> Answer<()> {
        self.whole(give_up)
    }
}
