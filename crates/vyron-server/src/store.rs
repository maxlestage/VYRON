//! What the server keeps, in one SQLite file, and who may do what with it.
//!
//! Every right is looked at here, in the same transaction as what it lets do:
//! nothing can change between the two. What a person does not reach is not
//! there, for them: [`Refusal::Missing`], whether it exists or not.
//!
//! No secret is kept: only their prints. Whoever copies the file opens no
//! session with it.

mod artifacts;
mod jobs;

pub use artifacts::Expected;
pub use jobs::SILENT;
use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};
use std::fmt::Display;
use std::path::Path;
use std::str::FromStr;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use vyron_collaboration::proof::{self, is_signed, print, to_join, to_open};
use vyron_collaboration::wire::*;
use vyron_platform_core::{DeviceId, PersonId, ServerId, TeamId, WorkspaceId};

/// The version of the file. One of a newer server is not opened.
const VERSION: i64 = 2;

/// How long an invitation is good, in seconds: a week.
const INVITED_FOR: i64 = 7 * 24 * 3600;
/// How long what was drawn can be signed.
const DRAWN_FOR: i64 = 60;
/// How long a code opens the console: five minutes.
const CODE_FOR: i64 = 5 * 60;
/// The letters of a code: none that looks like another.
const CODE: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
/// How long a session lasts: a day of work.
const SESSION_FOR: i64 = 12 * 3600;
/// How long what happened is kept: ninety days.
const KEPT_FOR: i64 = 90 * 24 * 3600;
/// The most events given at once.
pub const MOST_EVENTS: usize = 200;

const TABLES: &str = "
CREATE TABLE about (name TEXT PRIMARY KEY, value TEXT NOT NULL) STRICT;
CREATE TABLE people (
    id TEXT PRIMARY KEY, name TEXT NOT NULL, admin INTEGER NOT NULL, since INTEGER NOT NULL
) STRICT;
CREATE TABLE devices (
    id TEXT PRIMARY KEY, person TEXT NOT NULL REFERENCES people ON DELETE CASCADE,
    name TEXT NOT NULL, key TEXT NOT NULL UNIQUE, since INTEGER NOT NULL, seen INTEGER NOT NULL
) STRICT;
CREATE TABLE sessions (
    print TEXT PRIMARY KEY, device TEXT NOT NULL REFERENCES devices ON DELETE CASCADE,
    until INTEGER NOT NULL
) STRICT;
CREATE TABLE drawn (
    print TEXT PRIMARY KEY, device TEXT NOT NULL REFERENCES devices ON DELETE CASCADE,
    until INTEGER NOT NULL
) STRICT;
CREATE TABLE codes (
    print TEXT PRIMARY KEY, device TEXT NOT NULL REFERENCES devices ON DELETE CASCADE,
    until INTEGER NOT NULL
) STRICT;
CREATE TABLE teams (id TEXT PRIMARY KEY, name TEXT NOT NULL, since INTEGER NOT NULL) STRICT;
CREATE TABLE members (
    team TEXT NOT NULL REFERENCES teams ON DELETE CASCADE,
    person TEXT NOT NULL REFERENCES people ON DELETE CASCADE,
    role TEXT NOT NULL, PRIMARY KEY (team, person)
) STRICT;
CREATE TABLE invitations (
    print TEXT PRIMARY KEY, until INTEGER NOT NULL,
    team TEXT REFERENCES teams ON DELETE CASCADE, role TEXT,
    person TEXT REFERENCES people ON DELETE CASCADE
) STRICT;
CREATE TABLE workspaces (
    id TEXT PRIMARY KEY, team TEXT NOT NULL REFERENCES teams ON DELETE CASCADE,
    name TEXT NOT NULL, remote TEXT, since INTEGER NOT NULL
) STRICT;
CREATE TABLE accesses (
    workspace TEXT NOT NULL REFERENCES workspaces ON DELETE CASCADE,
    person TEXT NOT NULL REFERENCES people ON DELETE CASCADE,
    access TEXT NOT NULL, PRIMARY KEY (workspace, person)
) STRICT;
CREATE TABLE documents (
    workspace TEXT NOT NULL REFERENCES workspaces ON DELETE CASCADE,
    name TEXT NOT NULL, written INTEGER NOT NULL, text TEXT NOT NULL,
    by TEXT NOT NULL, at INTEGER NOT NULL, PRIMARY KEY (workspace, name)
) STRICT;
CREATE TABLE events (
    number INTEGER PRIMARY KEY AUTOINCREMENT,
    workspace TEXT NOT NULL REFERENCES workspaces ON DELETE CASCADE,
    by TEXT NOT NULL, at INTEGER NOT NULL, what TEXT NOT NULL
) STRICT;
CREATE INDEX events_of ON events (workspace, number);
CREATE TABLE notices (
    person TEXT PRIMARY KEY REFERENCES people ON DELETE CASCADE,
    address TEXT NOT NULL, language TEXT NOT NULL
) STRICT;
CREATE TABLE artifacts (
    workspace TEXT NOT NULL REFERENCES workspaces ON DELETE CASCADE,
    id TEXT NOT NULL, made TEXT NOT NULL, by TEXT NOT NULL, at INTEGER NOT NULL,
    whole INTEGER NOT NULL, PRIMARY KEY (workspace, id)
) STRICT;
CREATE TABLE pieces (
    workspace TEXT NOT NULL, artifact TEXT NOT NULL, path TEXT NOT NULL,
    print TEXT NOT NULL, size INTEGER NOT NULL, runs INTEGER NOT NULL,
    PRIMARY KEY (workspace, artifact, path),
    FOREIGN KEY (workspace, artifact) REFERENCES artifacts ON DELETE CASCADE
) STRICT;
CREATE INDEX pieces_of ON pieces (workspace, print);
CREATE TABLE contents (
    workspace TEXT NOT NULL REFERENCES workspaces ON DELETE CASCADE,
    print TEXT NOT NULL, PRIMARY KEY (workspace, print)
) STRICT;
";

/// What each version after the first added. A file of before gets what it lacks
/// when it is opened.
const ADDED: [&str; VERSION as usize - 1] = ["
CREATE TABLE jobs (
    id TEXT PRIMARY KEY, workspace TEXT NOT NULL REFERENCES workspaces ON DELETE CASCADE,
    workflow TEXT NOT NULL, at_commit TEXT NOT NULL, branch TEXT NOT NULL,
    by TEXT NOT NULL, at INTEGER NOT NULL, state TEXT NOT NULL,
    device TEXT REFERENCES devices ON DELETE SET NULL, worker TEXT NOT NULL,
    steps TEXT NOT NULL, lines TEXT NOT NULL, why TEXT NOT NULL,
    asked_to_stop INTEGER NOT NULL, heard INTEGER NOT NULL
) STRICT;
CREATE INDEX jobs_of ON jobs (workspace, at);
"];

/// The time, in seconds since 1970; another one in the tests.
pub type Clock = Box<dyn Fn() -> i64 + Send + Sync>;

/// Who asks, once their session was looked at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Caller {
    /// The person.
    pub person: PersonId,
    /// The computer they are at.
    pub device: DeviceId,
    /// Their name.
    pub name: String,
    /// Whether the server is theirs to run.
    pub admin: bool,
}

/// Someone the server knows, for the one who runs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Known {
    /// Who.
    pub person: PersonId,
    /// Their name.
    pub name: String,
    /// Whether the server is theirs to run.
    pub admin: bool,
    /// How many computers they have.
    pub devices: usize,
    /// When one of them last opened a session.
    pub seen: i64,
}

/// Where a person wants to be told that something waits for them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    /// The address, that whoever has it can write to.
    pub address: String,
    /// The language they read: `fr`.
    pub language: String,
}

/// What the server keeps.
pub struct Store {
    db: Mutex<Connection>,
    /// Where the contents of the files are, beside the file.
    folder: std::path::PathBuf,
    server: ServerId,
    name: String,
    now: Clock,
}

type Answer<T> = Result<T, Refusal>;

/// What goes wrong with the file is for the log: nobody else can do anything
/// about it.
fn broken(error: impl Display) -> Refusal {
    tracing::error!("the file of the server: {error}");
    Refusal::Broken
}

/// Reads an identity, or a word, of the file.
fn read<T: FromStr>(row: &Row, at: usize) -> rusqlite::Result<T> {
    let text: String = row.get(at)?;
    let wrong = || {
        let what = format!("{text:?} is not one of ours");
        rusqlite::Error::FromSqlConversionFailure(at, rusqlite::types::Type::Text, what.into())
    };
    text.parse().map_err(|_| wrong())
}

/// A number that only grows from 0, as the file has it.
fn number(row: &Row, at: usize) -> rusqlite::Result<u64> {
    let there: i64 = row.get(at)?;
    Ok(there.max(0).unsigned_abs())
}

/// The same, to write it or to look for it.
fn kept(number: u64) -> i64 {
    i64::try_from(number).unwrap_or(i64::MAX)
}

fn word_of(role: Role) -> &'static str {
    match role {
        Role::Worker => "worker",
        Role::Guest => "guest",
        Role::Member => "member",
        Role::Owner => "owner",
    }
}

fn role_of(word: &str) -> Option<Role> {
    [Role::Worker, Role::Guest, Role::Member, Role::Owner]
        .into_iter()
        .find(|role| word_of(*role) == word)
}

fn word_for(access: Access) -> &'static str {
    match access {
        Access::None => "none",
        Access::Read => "read",
        Access::Write => "write",
    }
}

fn access_of(word: &str) -> Option<Access> {
    [Access::None, Access::Read, Access::Write]
        .into_iter()
        .find(|access| word_for(*access) == word)
}

/// A name as people give them: on a line, neither empty nor endless.
fn name(text: &str) -> Answer<String> {
    let text = text.trim();
    let hidden = |c: char| {
        c.is_control()
            || matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
    };
    let good = !text.is_empty() && text.chars().count() <= MOST_NAME && !text.contains(hidden);
    good.then(|| text.to_owned()).ok_or(Refusal::Unreadable)
}

/// The address of a project, without anything that opens it.
fn remote(text: &str) -> Answer<String> {
    let text = text.trim();
    let good = !text.is_empty() && text.len() <= 500 && text.bytes().all(|b| b.is_ascii_graphic());
    // `https://nora:secret@…` has no place here; `git@…` is a way to say ssh.
    let after = text.split_once("://").map(|(_, after)| after);
    let opens = after.is_some_and(|after| after.split('/').next().unwrap_or("").contains('@'));
    (good && !opens)
        .then(|| text.to_owned())
        .ok_or(Refusal::Unreadable)
}

/// The name of a document: it is in an address.
fn document(name: &str) -> Answer<&str> {
    let letters = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-';
    let good = (1..=40).contains(&name.len()) && name.bytes().all(letters);
    good.then_some(name).ok_or(Refusal::Missing)
}

impl Store {
    /// Makes the file of a new server.
    pub fn create(path: &Path, called: &str) -> Result<(), String> {
        let called = name(called).map_err(|_| "this name cannot be read".to_owned())?;
        if path.exists() {
            return Err(format!("{} is there already", path.display()));
        }
        let said = |e: rusqlite::Error| format!("{}: {e}", path.display());
        let mut db = Connection::open(path).map_err(said)?;
        let server = ServerId::random().map_err(|e| e.to_string())?;
        let tx = db.transaction().map_err(said)?;
        tx.execute_batch(TABLES).map_err(said)?;
        for added in ADDED {
            tx.execute_batch(added).map_err(said)?;
        }
        tx.pragma_update(None, "user_version", VERSION)
            .map_err(said)?;
        for (name, value) in [("server", server.to_string()), ("name", called)] {
            tx.execute("INSERT INTO about VALUES (?1, ?2)", params![name, value])
                .map_err(said)?;
        }
        tx.commit().map_err(said)
    }

    /// Opens it.
    pub fn open(path: &Path) -> Result<Store, String> {
        let now = || {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs() as i64)
        };
        Store::at(path, Box::new(now))
    }

    /// The same, with this clock.
    pub fn at(path: &Path, now: Clock) -> Result<Store, String> {
        if !path.is_file() {
            return Err(format!(
                "{} is not there: vyron-server init makes it",
                path.display()
            ));
        }
        let said = |e: rusqlite::Error| format!("{}: {e}", path.display());
        let mut db = Connection::open(path).map_err(said)?;
        db.busy_timeout(Duration::from_secs(5)).map_err(said)?;
        // Nobody else brings it up to date meanwhile, and a cut leaves it as
        // it was.
        let tx = db
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(said)?;
        let version: i64 = tx
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .map_err(said)?;
        if !(1..=VERSION).contains(&version) {
            return Err(format!(
                "{} is of another version of the server ({version}, this one knows {VERSION})",
                path.display()
            ));
        }
        if version < VERSION {
            for added in &ADDED[version as usize - 1..] {
                tx.execute_batch(added).map_err(said)?;
            }
            tx.pragma_update(None, "user_version", VERSION)
                .map_err(said)?;
        }
        tx.commit().map_err(said)?;
        db.pragma_update(None, "foreign_keys", true).map_err(said)?;
        db.pragma_update_and_check(None, "journal_mode", "wal", |_| Ok(()))
            .map_err(said)?;
        let about = |name: &str| -> Result<String, String> {
            let sql = "SELECT value FROM about WHERE name = ?1";
            db.query_row(sql, [name], |row| row.get(0)).map_err(said)
        };
        let server = about("server")?;
        let server = server.parse().map_err(|_| "its identity is damaged")?;
        let name = about("name")?;
        Ok(Store {
            db: Mutex::new(db),
            folder: path.parent().unwrap_or(Path::new("")).to_owned(),
            server,
            name,
            now,
        })
    }

    fn db(&self) -> MutexGuard<'_, Connection> {
        // A question that panicked left its transaction, which was undone.
        self.db.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Does `work` whole, or not at all.
    fn whole<T>(&self, work: impl FnOnce(&Transaction, i64) -> Answer<T>) -> Answer<T> {
        let now = (self.now)();
        let mut db = self.db();
        // Another program (the command line) may write too: the lock is taken
        // before anything is read.
        let kind = rusqlite::TransactionBehavior::Immediate;
        let tx = db.transaction_with_behavior(kind).map_err(broken)?;
        let done = work(&tx, now)?;
        tx.commit().map_err(broken)?;
        Ok(done)
    }

    /// Who the server is.
    pub fn hello(&self) -> Hello {
        Hello {
            server: self.server,
            name: self.name.clone(),
            api: vyron_collaboration::wire::VERSION,
        }
    }

    /// A person comes with an invitation, or brings another computer.
    pub fn join(&self, join: &Join) -> Answer<Joined> {
        // It has the key it gives: nobody takes the place of another with a
        // key they read somewhere.
        let text = to_join(self.server, &join.invitation, &join.key);
        if !is_signed(&text, &join.signature, &join.key) {
            return Err(Refusal::Unreadable);
        }
        let device_name = name(&join.device)?;
        let person_name = name(&join.name)?;
        self.whole(|tx, now| {
            let sql = "DELETE FROM invitations WHERE print = ?1 AND until > ?2
                       RETURNING team, role, person";
            let row =
                |row: &Row| -> rusqlite::Result<(Option<String>, Option<String>, Option<String>)> {
                    Ok((row.get(0)?, row.get(1)?, row.get(2)?))
                };
            let found = tx
                .query_row(sql, params![print(&join.invitation), now], row)
                .optional()
                .map_err(broken)?;
            let (team, role, person) = found.ok_or(Refusal::Invitation)?;
            let person = match person {
                Some(there) => there.parse().map_err(|_| Refusal::Broken)?,
                None => {
                    let person = PersonId::random().map_err(broken)?;
                    // Without a team, it is one to run the server.
                    let admin = team.is_none();
                    tx.execute(
                        "INSERT INTO people VALUES (?1, ?2, ?3, ?4)",
                        params![person.to_string(), person_name, admin, now],
                    )
                    .map_err(broken)?;
                    person
                }
            };
            if let (Some(team), Some(role)) = (team, role) {
                tx.execute(
                    "INSERT INTO members VALUES (?1, ?2, ?3)",
                    params![team, person.to_string(), role],
                )
                .map_err(broken)?;
                let team = team.parse().map_err(|_| Refusal::Broken)?;
                happened_to(tx, team, &person_name, now, &Happened::Came)?;
            }
            let device = DeviceId::random().map_err(broken)?;
            let added = tx.execute(
                "INSERT OR IGNORE INTO devices VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
                params![
                    device.to_string(),
                    person.to_string(),
                    device_name,
                    join.key,
                    now
                ],
            );
            // A key is of one computer.
            match added.map_err(broken)? {
                0 => Err(Refusal::Unreadable),
                _ => Ok(Joined { person, device }),
            }
        })
    }

    /// Draws something for a computer to sign. One that is not known is given
    /// something too: the server does not say which are.
    pub fn draw(&self, device: DeviceId) -> Answer<Drawn> {
        let drawn = proof::secret().map_err(broken)?;
        self.whole(|tx, now| {
            tx.execute("DELETE FROM drawn WHERE until <= ?1", [now])
                .map_err(broken)?;
            tx.execute("DELETE FROM sessions WHERE until <= ?1", [now])
                .map_err(broken)?;
            // The key is that of a computer that is there, or nothing is kept.
            tx.execute(
                "INSERT INTO drawn SELECT ?1, id, ?2 FROM devices WHERE id = ?3",
                params![print(&drawn), now + DRAWN_FOR, device.to_string()],
            )
            .map_err(broken)
        })?;
        Ok(Drawn { drawn })
    }

    /// Opens a session for a computer that signed what was drawn for it.
    pub fn open_session(&self, open: &Open) -> Answer<Session> {
        let token = proof::secret().map_err(broken)?;
        let until = self.whole(|tx, now| {
            let device = open.device.to_string();
            // Once: what was drawn is gone, whatever the signature is worth.
            let sql = "DELETE FROM drawn WHERE print = ?1 AND device = ?2 AND until > ?3";
            let used = tx.execute(sql, params![print(&open.drawn), device, now]);
            if used.map_err(broken)? == 0 {
                return Ok(None);
            }
            let sql = "SELECT key FROM devices WHERE id = ?1";
            let key: String = tx
                .query_row(sql, [&device], |row| row.get(0))
                .map_err(broken)?;
            let text = to_open(self.server, open.device, &open.drawn);
            if !is_signed(&text, &open.signature, &key) {
                return Ok(None);
            }
            let until = now + SESSION_FOR;
            tx.execute(
                "INSERT INTO sessions VALUES (?1, ?2, ?3)",
                params![print(&token), device, until],
            )
            .map_err(broken)?;
            tx.execute(
                "UPDATE devices SET seen = ?1 WHERE id = ?2",
                params![now, device],
            )
            .map_err(broken)?;
            Ok(Some(until))
        })?;
        let until = until.ok_or(Refusal::Session)?;
        Ok(Session { token, until })
    }

    /// Gives a code to come in the console, in a browser. It is short, to be
    /// typed on a phone: good once, for five minutes, and one at a time.
    pub fn console_code(&self, caller: &Caller) -> Answer<Code> {
        let mut drawn = [0; 10];
        getrandom::fill(&mut drawn).map_err(broken)?;
        // 32 letters: each has the same chance.
        let letter = |byte: &u8| char::from(CODE[usize::from(byte % 32)]);
        let code: String = drawn.iter().map(letter).collect();
        let until = self.whole(|tx, now| {
            let device = caller.device.to_string();
            tx.execute("DELETE FROM codes WHERE device = ?1", [&device])
                .map_err(broken)?;
            let sql = "INSERT INTO codes VALUES (?1, ?2, ?3)";
            tx.execute(sql, params![print(&code), device, now + CODE_FOR])
                .map_err(broken)?;
            Ok(now + CODE_FOR)
        })?;
        let (first, last) = code.split_at(5);
        Ok(Code {
            code: format!("{first}-{last}"),
            until,
        })
    }

    /// Opens a session of the console with a code. It is that of the computer
    /// that asked for it, and ends with it.
    pub fn enter(&self, code: &str) -> Answer<Session> {
        // As a person types it.
        let typed = code.chars().filter(|c| !c.is_whitespace() && *c != '-');
        let code: String = typed.map(|c| c.to_ascii_uppercase()).collect();
        let token = proof::secret().map_err(broken)?;
        let until = self.whole(|tx, now| {
            let sql = "DELETE FROM codes WHERE print = ?1 AND until > ?2 RETURNING device";
            let device = tx.query_row(sql, params![print(&code), now], |row| row.get(0));
            let device: Option<String> = device.optional().map_err(broken)?;
            let device = device.ok_or(Refusal::Invitation)?;
            let until = now + SESSION_FOR;
            tx.execute(
                "INSERT INTO sessions VALUES (?1, ?2, ?3)",
                params![print(&token), device, until],
            )
            .map_err(broken)?;
            Ok(until)
        })?;
        Ok(Session { token, until })
    }

    /// Who has this session.
    pub fn caller(&self, token: &str) -> Answer<Caller> {
        let now = (self.now)();
        let sql = "SELECT p.id, d.id, p.name, p.admin FROM sessions s
                   JOIN devices d ON d.id = s.device JOIN people p ON p.id = d.person
                   WHERE s.print = ?1 AND s.until > ?2";
        let row = |row: &Row| {
            Ok(Caller {
                person: read(row, 0)?,
                device: read(row, 1)?,
                name: row.get(2)?,
                admin: row.get(3)?,
            })
        };
        let found = self.db().query_row(sql, params![print(token), now], row);
        found.optional().map_err(broken)?.ok_or(Refusal::Session)
    }

    /// Where a person wants to be told.
    pub fn notice(&self, person: PersonId) -> Answer<Option<Notice>> {
        let sql = "SELECT address, language FROM notices WHERE person = ?1";
        let row = |row: &Row| {
            Ok(Notice {
                address: row.get(0)?,
                language: row.get(1)?,
            })
        };
        let found = self.db().query_row(sql, [person.to_string()], row);
        found.optional().map_err(broken)
    }

    /// Changes it, or forgets it.
    pub fn set_notice(&self, person: PersonId, notice: Option<&Notice>) -> Answer<()> {
        self.whole(|tx, _| {
            let sql = "DELETE FROM notices WHERE person = ?1";
            tx.execute(sql, [person.to_string()]).map_err(broken)?;
            if let Some(notice) = notice {
                let sql = "INSERT INTO notices VALUES (?1, ?2, ?3)";
                let all = params![person.to_string(), notice.address, notice.language];
                tx.execute(sql, all).map_err(broken)?;
            }
            Ok(())
        })
    }

    /// The name of a computer.
    pub fn device_name(&self, device: DeviceId) -> Answer<String> {
        let sql = "SELECT name FROM devices WHERE id = ?1";
        let found = self
            .db()
            .query_row(sql, [device.to_string()], |row| row.get(0));
        found.optional().map_err(broken)?.ok_or(Refusal::Missing)
    }

    /// Ends a session.
    pub fn close_session(&self, token: &str) -> Answer<()> {
        let sql = "DELETE FROM sessions WHERE print = ?1";
        let done = self.db().execute(sql, [print(token)]);
        done.map(|_| ()).map_err(broken)
    }

    /// The person, and what they reach.
    pub fn me(&self, caller: &Caller) -> Answer<Me> {
        self.whole(|tx, _| {
            let person = caller.person.to_string();
            let devices = {
                let sql = "SELECT id, name, since, seen FROM devices WHERE person = ?1 ORDER BY since, id";
                let mut all = tx.prepare(sql).map_err(broken)?;
                let row = |row: &Row| {
                    Ok(Device {
                        device: read(row, 0)?,
                        name: row.get(1)?,
                        since: row.get(2)?,
                        seen: row.get(3)?,
                    })
                };
                let rows = all.query_map([&person], row).map_err(broken)?;
                rows.collect::<Result<_, _>>().map_err(broken)?
            };
            let mut teams = Vec::new();
            {
                let sql = "SELECT t.id, t.name, m.role FROM members m JOIN teams t ON t.id = m.team
                           WHERE m.person = ?1 ORDER BY t.name, t.id";
                let mut all = tx.prepare(sql).map_err(broken)?;
                let row = |row: &Row| -> rusqlite::Result<(TeamId, String, String)> {
                    Ok((read(row, 0)?, row.get(1)?, row.get(2)?))
                };
                let rows = all.query_map([&person], row).map_err(broken)?;
                for row in rows {
                    let (team, name, role) = row.map_err(broken)?;
                    let role = role_of(&role).ok_or(Refusal::Broken)?;
                    let workspaces = workspaces(tx, team, caller.person)?;
                    teams.push(Mine {
                        team,
                        name,
                        role,
                        workspaces,
                    });
                }
            }
            Ok(Me {
                person: caller.person,
                name: caller.name.clone(),
                device: caller.device,
                devices,
                teams,
            })
        })
    }

    /// Takes a computer out: its sessions end with it. The person does it for
    /// theirs, and the one who runs the server for all.
    pub fn forget_device(&self, caller: &Caller, device: DeviceId) -> Answer<()> {
        self.whole(|tx, _| {
            let sql = "DELETE FROM devices WHERE id = ?1 AND (person = ?2 OR ?3)";
            let person = caller.person.to_string();
            let done = tx.execute(sql, params![device.to_string(), person, caller.admin]);
            match done.map_err(broken)? {
                0 => Err(Refusal::Missing),
                _ => Ok(()),
            }
        })
    }

    /// Invites another computer of the same person.
    pub fn invite_device(&self, caller: &Caller) -> Answer<Invitation> {
        self.invitation(None, None, Some(caller.person))
    }

    /// Invites someone who will run the server.
    pub fn invite_admin(&self) -> Answer<Invitation> {
        self.invitation(None, None, None)
    }

    fn invitation(
        &self,
        team: Option<TeamId>,
        role: Option<Role>,
        person: Option<PersonId>,
    ) -> Answer<Invitation> {
        self.whole(|tx, now| invitation(tx, now, team, role, person))
    }

    /// Makes a team, whose owner is the one who makes it.
    pub fn make_team(&self, caller: &Caller, make: &Make) -> Answer<TeamId> {
        if !caller.admin {
            return Err(Refusal::Forbidden);
        }
        let name = name(&make.name)?;
        self.whole(|tx, now| {
            let team = TeamId::random().map_err(broken)?;
            tx.execute(
                "INSERT INTO teams VALUES (?1, ?2, ?3)",
                params![team.to_string(), name, now],
            )
            .map_err(broken)?;
            tx.execute(
                "INSERT INTO members VALUES (?1, ?2, 'owner')",
                params![team.to_string(), caller.person.to_string()],
            )
            .map_err(broken)?;
            Ok(team)
        })
    }

    /// Who is in a team of the person.
    pub fn team(&self, caller: &Caller, team: TeamId) -> Answer<Team> {
        self.whole(|tx, _| {
            let role = role_in(tx, team, caller.person)?;
            // A worker does not learn who is there.
            role.filter(|role| *role != Role::Worker)
                .ok_or(Refusal::Missing)?;
            let sql = "SELECT name FROM teams WHERE id = ?1";
            let name = tx.query_row(sql, [team.to_string()], |row| row.get(0));
            let name = name.map_err(broken)?;
            let sql = "SELECT p.id, p.name, m.role FROM members m JOIN people p ON p.id = m.person
                       WHERE m.team = ?1 ORDER BY p.name, p.id";
            let mut all = tx.prepare(sql).map_err(broken)?;
            let row = |row: &Row| -> rusqlite::Result<(PersonId, String, String)> {
                Ok((read(row, 0)?, row.get(1)?, row.get(2)?))
            };
            let rows = all.query_map([team.to_string()], row).map_err(broken)?;
            let mut people = Vec::new();
            for row in rows {
                let (person, name, role) = row.map_err(broken)?;
                let role = role_of(&role).ok_or(Refusal::Broken)?;
                people.push(Person { person, name, role });
            }
            Ok(Team { team, name, people })
        })
    }

    /// Invites someone in a team.
    pub fn invite(&self, caller: &Caller, team: TeamId, invite: Invite) -> Answer<Invitation> {
        self.whole(|tx, now| {
            owns(tx, team, caller.person)?;
            invitation(tx, now, Some(team), Some(invite.role), None)
        })
    }

    /// Changes what someone is in a team.
    pub fn set_role(
        &self,
        caller: &Caller,
        team: TeamId,
        person: PersonId,
        role: Role,
    ) -> Answer<()> {
        self.whole(|tx, _| {
            owns(tx, team, caller.person)?;
            let sql = "UPDATE members SET role = ?1 WHERE team = ?2 AND person = ?3";
            let done = tx.execute(
                sql,
                params![word_of(role), team.to_string(), person.to_string()],
            );
            if done.map_err(broken)? == 0 {
                return Err(Refusal::Missing);
            }
            has_an_owner(tx, team)
        })
    }

    /// Takes someone out of a team: an owner does it, or the person leaves.
    pub fn take_out(&self, caller: &Caller, team: TeamId, person: PersonId) -> Answer<()> {
        self.whole(|tx, now| {
            match caller.person == person {
                true => role_in(tx, team, person)?
                    .map(|_| ())
                    .ok_or(Refusal::Missing)?,
                false => owns(tx, team, caller.person)?,
            }
            let sql = "SELECT name FROM people WHERE id = ?1";
            let who = tx.query_row(sql, [person.to_string()], |row| row.get(0));
            let who: String = who.optional().map_err(broken)?.ok_or(Refusal::Missing)?;
            let of_the_team = "SELECT id FROM workspaces WHERE team = ?1";
            let both = params![team.to_string(), person.to_string()];
            let sql = "DELETE FROM members WHERE team = ?1 AND person = ?2";
            if tx.execute(sql, both).map_err(broken)? == 0 {
                return Err(Refusal::Missing);
            }
            // What was decided for them alone does not wait for them.
            let sql =
                format!("DELETE FROM accesses WHERE person = ?2 AND workspace IN ({of_the_team})");
            tx.execute(&sql, both).map_err(broken)?;
            has_an_owner(tx, team)?;
            happened_to(tx, team, &caller.name, now, &Happened::Left { who })
        })
    }

    /// Makes a workspace in a team, by someone who works there.
    pub fn make_workspace(
        &self,
        caller: &Caller,
        team: TeamId,
        make: &Make,
    ) -> Answer<WorkspaceId> {
        let name = name(&make.name)?;
        let remote = make.remote.as_deref().map(remote).transpose()?;
        self.whole(|tx, now| {
            match role_in(tx, team, caller.person)? {
                None => return Err(Refusal::Missing),
                Some(Role::Worker | Role::Guest) => return Err(Refusal::Forbidden),
                Some(Role::Member | Role::Owner) => {}
            }
            let workspace = WorkspaceId::random().map_err(broken)?;
            tx.execute(
                "INSERT INTO workspaces VALUES (?1, ?2, ?3, ?4, ?5)",
                params![workspace.to_string(), team.to_string(), name, remote, now],
            )
            .map_err(broken)?;
            Ok(workspace)
        })
    }

    /// Says where a project is for Git now, by someone who writes there.
    pub fn set_address(&self, caller: &Caller, workspace: WorkspaceId, to: &str) -> Answer<()> {
        let to = remote(to)?;
        self.whole(|tx, now| {
            if reach(tx, workspace, caller.person)?.1 != Access::Write {
                return Err(Refusal::Forbidden);
            }
            let sql = "UPDATE workspaces SET remote = ?1 WHERE id = ?2";
            tx.execute(sql, params![to, workspace.to_string()])
                .map_err(broken)?;
            happened(tx, workspace, &caller.name, now, &Happened::Moved)
        })
    }

    /// Decides what someone of the team may do with one of its workspaces. An
    /// owner always reaches all of them.
    pub fn set_access(
        &self,
        caller: &Caller,
        workspace: WorkspaceId,
        person: PersonId,
        access: Option<Access>,
    ) -> Answer<()> {
        self.whole(|tx, _| {
            let (team, _) = reach(tx, workspace, caller.person)?;
            owns(tx, team, caller.person)?;
            role_in(tx, team, person)?.ok_or(Refusal::Missing)?;
            let both = params![workspace.to_string(), person.to_string()];
            tx.execute(
                "DELETE FROM accesses WHERE workspace = ?1 AND person = ?2",
                both,
            )
            .map_err(broken)?;
            if let Some(access) = access {
                let word = word_for(access);
                tx.execute(
                    "INSERT INTO accesses VALUES (?1, ?2, ?3)",
                    params![workspace.to_string(), person.to_string(), word],
                )
                .map_err(broken)?;
            }
            Ok(())
        })
    }

    /// What a person may do with a workspace now.
    pub fn access(&self, person: PersonId, workspace: WorkspaceId) -> Answer<Access> {
        self.whole(|tx, _| match reach(tx, workspace, person) {
            Ok((_, access)) => Ok(access),
            Err(Refusal::Missing) => Ok(Access::None),
            Err(why) => Err(why),
        })
    }

    /// A document of a workspace; an empty one when nobody wrote it.
    pub fn document(
        &self,
        caller: &Caller,
        workspace: WorkspaceId,
        name: &str,
    ) -> Answer<Document> {
        let name = document(name)?;
        self.whole(|tx, _| {
            reach(tx, workspace, caller.person)?;
            let sql =
                "SELECT written, text, by, at FROM documents WHERE workspace = ?1 AND name = ?2";
            let row = |row: &Row| {
                Ok(Document {
                    written: number(row, 0)?,
                    text: row.get(1)?,
                    by: Some(row.get(2)?),
                    at: row.get(3)?,
                })
            };
            let found = tx.query_row(sql, params![workspace.to_string(), name], row);
            let found = found.optional().map_err(broken)?;
            Ok(found.unwrap_or(Document {
                written: 0,
                text: String::new(),
                by: None,
                at: 0,
            }))
        })
    }

    /// Writes a document over what was read.
    pub fn write(
        &self,
        caller: &Caller,
        workspace: WorkspaceId,
        name: &str,
        write: &Write,
    ) -> Answer<Written> {
        let name = document(name)?;
        if write.text.len() > MOST_DOCUMENT {
            return Err(Refusal::Unreadable);
        }
        self.whole(|tx, now| {
            if reach(tx, workspace, caller.person)?.1 != Access::Write {
                return Err(Refusal::Forbidden);
            }
            let sql = "SELECT written FROM documents WHERE workspace = ?1 AND name = ?2";
            let both = params![workspace.to_string(), name];
            let there = tx.query_row(sql, both, |row| number(row, 0));
            let there = there.optional().map_err(broken)?.unwrap_or(0);
            if there != write.over {
                return Err(Refusal::Changed { written: there });
            }
            let written = there + 1;
            tx.execute(
                "INSERT OR REPLACE INTO documents VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    workspace.to_string(),
                    name,
                    kept(written),
                    write.text,
                    caller.name,
                    now
                ],
            )
            .map_err(broken)?;
            let document = name.to_owned();
            let what = Happened::Wrote { document, written };
            happened(tx, workspace, &caller.name, now, &what)?;
            Ok(Written { written })
        })
    }

    /// What happened in a workspace after this number.
    pub fn events(&self, person: PersonId, workspace: WorkspaceId, after: u64) -> Answer<Events> {
        self.whole(|tx, _| {
            reach(tx, workspace, person)?;
            let sql = "SELECT number, by, at, what FROM events
                       WHERE workspace = ?1 AND number > ?2 ORDER BY number LIMIT ?3";
            let mut all = tx.prepare(sql).map_err(broken)?;
            let row = |row: &Row| -> rusqlite::Result<(u64, String, i64, String)> {
                Ok((number(row, 0)?, row.get(1)?, row.get(2)?, row.get(3)?))
            };
            let one_more = MOST_EVENTS as i64 + 1;
            let most = params![workspace.to_string(), kept(after), one_more];
            let rows = all.query_map(most, row).map_err(broken)?;
            let mut events = Vec::new();
            for row in rows {
                let (number, by, at, what) = row.map_err(broken)?;
                let what = serde_json::from_str(&what).map_err(broken)?;
                events.push(Event {
                    number,
                    workspace,
                    by,
                    at,
                    what,
                });
            }
            let more = events.len() > MOST_EVENTS;
            events.truncate(MOST_EVENTS);
            Ok(Events { events, more })
        })
    }

    /// The number of the last thing that happened there: 0 when nothing did.
    pub fn last_number(&self, person: PersonId, workspace: WorkspaceId) -> Answer<u64> {
        self.whole(|tx, _| {
            reach(tx, workspace, person)?;
            let sql = "SELECT coalesce(max(number), 0) FROM events WHERE workspace = ?1";
            let last = tx.query_row(sql, [workspace.to_string()], |row| number(row, 0));
            last.map_err(broken)
        })
    }

    /// Everyone the server knows, for the one who runs it.
    pub fn people(&self) -> Answer<Vec<Known>> {
        let sql = "SELECT p.id, p.name, p.admin, count(d.id), coalesce(max(d.seen), 0)
                   FROM people p LEFT JOIN devices d ON d.person = p.id
                   GROUP BY p.id ORDER BY p.name, p.id";
        let db = self.db();
        let mut all = db.prepare(sql).map_err(broken)?;
        let row = |row: &Row| {
            Ok(Known {
                person: read(row, 0)?,
                name: row.get(1)?,
                admin: row.get(2)?,
                devices: number(row, 3)? as usize,
                seen: row.get(4)?,
            })
        };
        let rows = all.query_map([], row).map_err(broken)?;
        rows.collect::<Result<_, _>>().map_err(broken)
    }

    /// Takes a person out of the server: their computers, their sessions and
    /// their places. What they wrote stays. Refused when a team would have no
    /// owner left.
    pub fn remove_person(&self, person: PersonId) -> Answer<()> {
        self.whole(|tx, _| {
            let sql = "SELECT team FROM members WHERE person = ?1 AND role = 'owner'";
            let teams: Vec<TeamId> = {
                let mut all = tx.prepare(sql).map_err(broken)?;
                let rows = all.query_map([person.to_string()], |row| read(row, 0));
                let rows = rows.map_err(broken)?;
                rows.collect::<Result<_, _>>().map_err(broken)?
            };
            let done = tx.execute("DELETE FROM people WHERE id = ?1", [person.to_string()]);
            if done.map_err(broken)? == 0 {
                return Err(Refusal::Missing);
            }
            teams
                .into_iter()
                .try_for_each(|team| has_an_owner(tx, team))
        })
    }

    /// Copies all that is kept, but what the files hold, to a new file, whole,
    /// while the server runs.
    pub fn copy_to(&self, file: &Path) -> Result<(), String> {
        if file.exists() {
            return Err(format!("{} is there already", file.display()));
        }
        let to = file.to_str().ok_or("this name cannot be written")?;
        let done = self.db().execute("VACUUM INTO ?1", [to]);
        done.map(|_| ())
            .map_err(|e| format!("{}: {e}", file.display()))
    }

    /// Forgets what is over: old events, invitations nobody used.
    pub fn clean(&self) -> Answer<()> {
        self.whole(|tx, now| {
            for (sql, before) in [
                ("DELETE FROM events WHERE at < ?1", now - KEPT_FOR),
                ("DELETE FROM invitations WHERE until <= ?1", now),
                ("DELETE FROM sessions WHERE until <= ?1", now),
                ("DELETE FROM drawn WHERE until <= ?1", now),
                ("DELETE FROM codes WHERE until <= ?1", now),
            ] {
                tx.execute(sql, [before]).map_err(broken)?;
            }
            Ok(())
        })?;
        self.clean_jobs()?;
        self.clean_files()
    }
}

fn invitation(
    tx: &Transaction,
    now: i64,
    team: Option<TeamId>,
    role: Option<Role>,
    person: Option<PersonId>,
) -> Answer<Invitation> {
    let invitation = proof::secret().map_err(broken)?;
    let until = now + INVITED_FOR;
    tx.execute(
        "INSERT INTO invitations VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            print(&invitation),
            until,
            team.map(|team| team.to_string()),
            role.map(word_of),
            person.map(|person| person.to_string())
        ],
    )
    .map_err(broken)?;
    Ok(Invitation { invitation, until })
}

/// What a person is in a team.
fn role_in(tx: &Transaction, team: TeamId, person: PersonId) -> Answer<Option<Role>> {
    let sql = "SELECT role FROM members WHERE team = ?1 AND person = ?2";
    let both = params![team.to_string(), person.to_string()];
    let word: Option<String> = tx
        .query_row(sql, both, |row| row.get(0))
        .optional()
        .map_err(broken)?;
    word.map(|word| role_of(&word).ok_or_else(|| broken(format!("the role {word:?}"))))
        .transpose()
}

/// Whether a person decides who is in a team.
fn owns(tx: &Transaction, team: TeamId, person: PersonId) -> Answer<()> {
    match role_in(tx, team, person)? {
        None => Err(Refusal::Missing),
        Some(Role::Owner) => Ok(()),
        Some(Role::Worker | Role::Guest | Role::Member) => Err(Refusal::Forbidden),
    }
}

/// Undoes what would leave a team to nobody.
fn has_an_owner(tx: &Transaction, team: TeamId) -> Answer<()> {
    let sql = "SELECT count(*) FROM members WHERE team = ?1 AND role = 'owner'";
    let owners: i64 = tx
        .query_row(sql, [team.to_string()], |row| row.get(0))
        .map_err(broken)?;
    (owners > 0).then_some(()).ok_or(Refusal::Last)
}

/// What a person may do with what they are in the team, and what was decided for
/// them.
fn allowed(role: Role, decided: Option<Access>) -> Access {
    match (role, decided) {
        (Role::Owner, _) => Access::Write,
        // A worker sees nothing but the jobs it is given.
        (Role::Worker, _) => Access::None,
        // A guest never writes, whatever was decided when they were more.
        (Role::Guest, Some(access)) => access.min(Access::Read),
        (Role::Guest, None) => Access::Read,
        (Role::Member, Some(access)) => access,
        (Role::Member, None) => Access::Write,
    }
}

/// The team of a workspace, and what the person may do there. What they do not
/// reach is not there.
fn reach(tx: &Transaction, workspace: WorkspaceId, person: PersonId) -> Answer<(TeamId, Access)> {
    let sql = "SELECT w.team, m.role, a.access FROM workspaces w
               JOIN members m ON m.team = w.team AND m.person = ?2
               LEFT JOIN accesses a ON a.workspace = w.id AND a.person = ?2
               WHERE w.id = ?1";
    let row = |row: &Row| -> rusqlite::Result<(TeamId, String, Option<String>)> {
        Ok((read(row, 0)?, row.get(1)?, row.get(2)?))
    };
    let both = params![workspace.to_string(), person.to_string()];
    let found = tx.query_row(sql, both, row).optional().map_err(broken)?;
    let (team, role, decided) = found.ok_or(Refusal::Missing)?;
    let role = role_of(&role).ok_or(Refusal::Broken)?;
    // A word that is not known gives nothing.
    let decided = decided.map(|word| access_of(&word).unwrap_or(Access::None));
    match allowed(role, decided) {
        Access::None => Err(Refusal::Missing),
        access => Ok((team, access)),
    }
}

/// The workspaces of a team that the person reaches.
fn workspaces(tx: &Transaction, team: TeamId, person: PersonId) -> Answer<Vec<Workspace>> {
    let sql = "SELECT id, name, remote FROM workspaces WHERE team = ?1 ORDER BY name, id";
    let mut all = tx.prepare(sql).map_err(broken)?;
    let row = |row: &Row| -> rusqlite::Result<(WorkspaceId, String, Option<String>)> {
        Ok((read(row, 0)?, row.get(1)?, row.get(2)?))
    };
    let rows = all.query_map([team.to_string()], row).map_err(broken)?;
    let mut found = Vec::new();
    for row in rows {
        let (workspace, name, remote) = row.map_err(broken)?;
        match reach(tx, workspace, person) {
            Ok((_, access)) => found.push(Workspace {
                workspace,
                name,
                remote,
                access,
            }),
            Err(Refusal::Missing) => {}
            Err(why) => return Err(why),
        }
    }
    Ok(found)
}

/// Writes down that something happened in a workspace.
fn happened(
    tx: &Transaction,
    workspace: WorkspaceId,
    by: &str,
    at: i64,
    what: &Happened,
) -> Answer<()> {
    let what = serde_json::to_string(what).map_err(broken)?;
    let sql = "INSERT INTO events (workspace, by, at, what) VALUES (?1, ?2, ?3, ?4)";
    let done = tx.execute(sql, params![workspace.to_string(), by, at, what]);
    done.map(|_| ()).map_err(broken)
}

/// The same in every workspace of a team.
fn happened_to(tx: &Transaction, team: TeamId, by: &str, at: i64, what: &Happened) -> Answer<()> {
    let what = serde_json::to_string(what).map_err(broken)?;
    let sql = "INSERT INTO events (workspace, by, at, what)
               SELECT id, ?2, ?3, ?4 FROM workspaces WHERE team = ?1 ORDER BY id";
    let done = tx.execute(sql, params![team.to_string(), by, at, what]);
    done.map(|_| ()).map_err(broken)
}
