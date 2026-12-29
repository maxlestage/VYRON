//! The files a project made, that the team keeps together.
//!
//! What they are is in the file of the server; what they hold is beside it, in
//! `files`, a folder for each workspace, each content under its print. A
//! content is given to someone only through a workspace they reach: knowing
//! its print opens nothing, and nobody learns that another team has it.
//!
//! A content is there before what names it is whole, and goes away after: cut
//! at any moment, nothing names what is not there.

use super::{Answer, Caller, Store, broken, happened, reach};
use rusqlite::{OptionalExtension, Row, Transaction, params};
use std::path::{Path, PathBuf};
use vyron_collaboration::wire::*;
use vyron_platform_core::{ArtifactId, TaskId, WorkspaceId};

/// How long what was announced waits for its contents: a day.
const WAITED_FOR: i64 = 24 * 3600;
/// The most groups of files of one workspace.
const MOST_KEPT: i64 = 500;
/// The longest path of a file.
const MOST_PATH: usize = 1000;
/// The longest word of where the files come from.
const MOST_MADE: usize = 256 * 1024;

/// Whether this is a print: it names a file.
fn is_print(text: &str) -> bool {
    let digit = |b: u8| matches!(b, b'0'..=b'9' | b'a'..=b'f');
    text.len() == 64 && text.bytes().all(digit)
}

/// Whether a file can be put in a folder of any system, and stays in it.
fn is_sound(piece: &Piece) -> bool {
    let part = |part: &str| !["", ".", ".."].contains(&part);
    let hidden = |c: char| c.is_control() || matches!(c, '\\' | ':');
    piece.path.len() <= MOST_PATH
        && piece.path.split('/').all(part)
        && !piece.path.contains(hidden)
        && is_print(&piece.print)
        && piece.size <= MOST_PIECE
}

/// What waits, before a content is taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Expected {
    /// It was announced, and has this many bytes.
    Bytes(u64),
    /// It is there already.
    There,
}

impl Store {
    /// Where the contents are.
    fn contents(&self) -> PathBuf {
        self.folder.join("files")
    }

    fn content_at(&self, workspace: WorkspaceId, print: &str) -> PathBuf {
        self.contents().join(workspace.to_string()).join(print)
    }

    /// A new file for a content that comes: it is put in its place once it is
    /// whole.
    pub fn aside(&self) -> Answer<PathBuf> {
        let folder = self.contents().join("coming");
        std::fs::create_dir_all(&folder).map_err(broken)?;
        Ok(folder.join(TaskId::random().map_err(broken)?.to_string()))
    }

    /// Someone has files for the team: which of their contents are not there.
    /// Announced again once they are all there, the files are kept.
    pub fn keep(
        &self,
        caller: &Caller,
        workspace: WorkspaceId,
        keep: &Keep,
        most: u64,
    ) -> Answer<Awaited> {
        let mut paths: Vec<&str> = keep.files.iter().map(|file| &*file.path).collect();
        paths.sort_unstable();
        let twice = paths.windows(2).any(|two| two[0] == two[1]);
        let few = (1..=MOST_PIECES).contains(&keep.files.len());
        if !few || twice || !keep.files.iter().all(is_sound) || keep.made.len() > MOST_MADE {
            return Err(Refusal::Unreadable);
        }
        self.whole(|tx, now| {
            sends(tx, workspace, caller)?;
            let (at, id) = (workspace.to_string(), keep.id.to_string());
            let sql = "SELECT whole FROM artifacts WHERE workspace = ?1 AND id = ?2";
            let there = tx.query_row(sql, [&at, &id], |row| row.get::<_, bool>(0));
            let there = there.optional().map_err(broken)?;
            if there == Some(true) {
                return Ok(Awaited::default());
            }
            // What was announced under this name before does not count: these
            // are the files now.
            let sql = "DELETE FROM artifacts WHERE workspace = ?1 AND id = ?2";
            tx.execute(sql, [&at, &id]).map_err(broken)?;
            let sql = "SELECT count(*) FROM artifacts WHERE workspace = ?1";
            let many: i64 = tx.query_row(sql, [&at], |r| r.get(0)).map_err(broken)?;
            if many >= MOST_KEPT {
                return Err(Refusal::Full);
            }
            tx.execute(
                "INSERT INTO artifacts VALUES (?1, ?2, ?3, ?4, ?5, 0)",
                params![at, id, keep.made, caller.name, now],
            )
            .map_err(broken)?;
            let sql = "INSERT INTO pieces VALUES (?1, ?2, ?3, ?4, ?5, ?6)";
            for file in &keep.files {
                let size = super::kept(file.size);
                tx.execute(sql, params![at, id, file.path, file.print, size, file.runs])
                    .map_err(broken)?;
            }
            // One print has one size, or one of the two is not what it says.
            let sql = "SELECT count(*) FROM (SELECT 1 FROM pieces WHERE workspace = ?1
                       GROUP BY print HAVING min(size) <> max(size))";
            let odd: i64 = tx.query_row(sql, [&at], |r| r.get(0)).map_err(broken)?;
            if odd > 0 {
                return Err(Refusal::Unreadable);
            }
            // What was announced takes its place at once: two who send at the
            // same time do not go past it together.
            let sql = "SELECT coalesce(sum(size), 0) FROM
                       (SELECT DISTINCT workspace, print, size FROM pieces)";
            let all = tx.query_row(sql, [], |row| super::number(row, 0));
            if all.map_err(broken)? > most {
                return Err(Refusal::Full);
            }
            let sql = "SELECT DISTINCT print FROM pieces p WHERE workspace = ?1 AND artifact = ?2
                       AND NOT EXISTS (SELECT 1 FROM contents c
                                       WHERE c.workspace = p.workspace AND c.print = p.print)
                       ORDER BY print";
            let missing: Vec<String> = {
                let mut all = tx.prepare(sql).map_err(broken)?;
                let rows = all.query_map([&at, &id], |row| row.get(0));
                let rows = rows.map_err(broken)?;
                rows.collect::<Result<_, _>>().map_err(broken)?
            };
            if missing.is_empty() {
                let sql = "UPDATE artifacts SET whole = 1 WHERE workspace = ?1 AND id = ?2";
                tx.execute(sql, [&at, &id]).map_err(broken)?;
                let files = keep.files.len();
                let what = Happened::Kept { id: keep.id, files };
                happened(tx, workspace, &caller.name, now, &what)?;
            }
            Ok(Awaited { missing })
        })
    }

    /// Whether this content is awaited from someone who may write there.
    pub fn expects(
        &self,
        caller: &Caller,
        workspace: WorkspaceId,
        print: &str,
    ) -> Answer<Expected> {
        self.whole(|tx, _| {
            sends(tx, workspace, caller)?;
            expected(tx, workspace, print)
        })
    }

    /// The whole content that was awaited is in this file: it takes its place.
    pub fn arrived(
        &self,
        caller: &Caller,
        workspace: WorkspaceId,
        print: &str,
        aside: &Path,
    ) -> Answer<()> {
        self.whole(|tx, _| {
            sends(tx, workspace, caller)?;
            if expected(tx, workspace, print)? == Expected::There {
                return Ok(());
            }
            let to = self.content_at(workspace, print);
            let folder = to.parent().unwrap_or(&to);
            std::fs::create_dir_all(folder).map_err(broken)?;
            std::fs::rename(aside, &to).map_err(broken)?;
            let sql = "INSERT INTO contents VALUES (?1, ?2)";
            tx.execute(sql, params![workspace.to_string(), print])
                .map_err(broken)?;
            Ok(())
        })
    }

    /// Where a content of a workspace is, and its size.
    pub fn content(
        &self,
        caller: &Caller,
        workspace: WorkspaceId,
        print: &str,
    ) -> Answer<(PathBuf, u64)> {
        self.whole(|tx, _| {
            reach(tx, workspace, caller.person)?;
            let sql = "SELECT p.size FROM pieces p
                       JOIN contents c ON c.workspace = p.workspace AND c.print = p.print
                       WHERE p.workspace = ?1 AND p.print = ?2 LIMIT 1";
            let size = tx.query_row(sql, params![workspace.to_string(), print], |row| {
                super::number(row, 0)
            });
            let size = size.optional().map_err(broken)?.ok_or(Refusal::Missing)?;
            Ok((self.content_at(workspace, print), size))
        })
    }

    /// The files of a workspace, the last that came first.
    pub fn artifacts(&self, caller: &Caller, workspace: WorkspaceId) -> Answer<Artifacts> {
        self.whole(|tx, _| {
            reach(tx, workspace, caller.person)?;
            let at = workspace.to_string();
            let sql = "SELECT id, made, by, at FROM artifacts
                       WHERE workspace = ?1 AND whole = 1 ORDER BY at DESC, id";
            let mut all = tx.prepare(sql).map_err(broken)?;
            let row = |row: &Row| {
                Ok(Artifact {
                    id: super::read(row, 0)?,
                    made: row.get(1)?,
                    by: row.get(2)?,
                    at: row.get(3)?,
                    files: Vec::new(),
                })
            };
            let rows = all.query_map([&at], row).map_err(broken)?;
            let mut artifacts: Vec<Artifact> = rows.collect::<Result<_, _>>().map_err(broken)?;
            let sql = "SELECT path, print, size, runs FROM pieces
                       WHERE workspace = ?1 AND artifact = ?2 ORDER BY path";
            let mut all = tx.prepare(sql).map_err(broken)?;
            for one in &mut artifacts {
                let row = |row: &Row| {
                    Ok(Piece {
                        path: row.get(0)?,
                        print: row.get(1)?,
                        size: super::number(row, 2)?,
                        runs: row.get(3)?,
                    })
                };
                let rows = all.query_map(params![at, one.id.to_string()], row);
                let rows = rows.map_err(broken)?;
                one.files = rows.collect::<Result<_, _>>().map_err(broken)?;
            }
            Ok(Artifacts { artifacts })
        })
    }

    /// Takes files away, and the contents that nothing names any more.
    pub fn drop_artifact(
        &self,
        caller: &Caller,
        workspace: WorkspaceId,
        id: ArtifactId,
    ) -> Answer<()> {
        self.whole(|tx, now| {
            writes(tx, workspace, caller)?;
            let sql = "DELETE FROM artifacts WHERE workspace = ?1 AND id = ?2";
            let done = tx.execute(sql, params![workspace.to_string(), id.to_string()]);
            if done.map_err(broken)? == 0 {
                return Err(Refusal::Missing);
            }
            happened(tx, workspace, &caller.name, now, &Happened::Dropped { id })
        })?;
        self.sweep()
    }

    /// Forgets the files announced that never came, and the contents that
    /// nothing names.
    pub(super) fn clean_files(&self) -> Answer<()> {
        self.whole(|tx, now| {
            let sql = "DELETE FROM artifacts WHERE whole = 0 AND at < ?1";
            tx.execute(sql, [now - WAITED_FOR]).map_err(broken)?;
            Ok(())
        })?;
        let coming = std::fs::read_dir(self.contents().join("coming"));
        for one in coming.into_iter().flatten().flatten() {
            let old = |time: std::time::SystemTime| {
                let long = std::time::Duration::from_secs(WAITED_FOR as u64);
                time.elapsed().is_ok_and(|age| age > long)
            };
            if one.metadata().and_then(|m| m.modified()).is_ok_and(old) {
                let _ = std::fs::remove_file(one.path());
            }
        }
        self.sweep()
    }

    /// Takes the contents that nothing names away. They are forgotten first:
    /// cut in the middle, a file is left that nothing names, and not a name
    /// without its file.
    fn sweep(&self) -> Answer<()> {
        self.whole(|tx, _| {
            let sql = "DELETE FROM contents AS c WHERE NOT EXISTS
                       (SELECT 1 FROM pieces p WHERE p.workspace = c.workspace AND p.print = c.print)";
            tx.execute(sql, []).map_err(broken)?;
            Ok(())
        })?;
        // Nothing comes nor goes meanwhile: what arrives takes the same turn.
        self.whole(|tx, _| {
            let sql = "SELECT 1 FROM contents WHERE workspace = ?1 AND print = ?2";
            let folders = std::fs::read_dir(self.contents());
            for folder in folders.into_iter().flatten().flatten() {
                let name = folder.file_name();
                let Some(workspace) = name.to_str().filter(|name| *name != "coming") else {
                    continue;
                };
                let files = std::fs::read_dir(folder.path());
                for file in files.into_iter().flatten().flatten() {
                    let name = file.file_name();
                    let Some(print) = name.to_str().filter(|name| is_print(name)) else {
                        continue;
                    };
                    let named = tx.query_row(sql, [workspace, print], |_| Ok(()));
                    if named.optional().map_err(broken)?.is_none() {
                        let _ = std::fs::remove_file(file.path());
                    }
                }
            }
            Ok(())
        })
    }
}

/// Whether the caller sends files there: they write in it, or they are a
/// worker that has one of its jobs.
fn sends(tx: &Transaction, workspace: WorkspaceId, caller: &Caller) -> Answer<()> {
    match super::jobs::works_there(tx, workspace, caller.device)? {
        true => Ok(()),
        false => writes(tx, workspace, caller),
    }
}

/// Whether the caller writes there.
fn writes(tx: &Transaction, workspace: WorkspaceId, caller: &Caller) -> Answer<()> {
    match reach(tx, workspace, caller.person)?.1 {
        Access::Write => Ok(()),
        Access::Read | Access::None => Err(Refusal::Forbidden),
    }
}

fn expected(tx: &Transaction, workspace: WorkspaceId, print: &str) -> Answer<Expected> {
    let both = params![workspace.to_string(), print];
    let sql = "SELECT size FROM pieces WHERE workspace = ?1 AND print = ?2 LIMIT 1";
    let size = tx.query_row(sql, both, |row| super::number(row, 0));
    let size = size.optional().map_err(broken)?.ok_or(Refusal::Missing)?;
    let sql = "SELECT 1 FROM contents WHERE workspace = ?1 AND print = ?2";
    let there = tx.query_row(sql, both, |_| Ok(())).optional();
    Ok(match there.map_err(broken)? {
        Some(()) => Expected::There,
        None => Expected::Bytes(size),
    })
}
