//! The file of the journal: written at its end, read, checked, erased.

use crate::entry::{Entry, Line, What, Who};
use rusqlite::functions::FunctionFlags;
use rusqlite::{Connection, ErrorCode, OptionalExtension, Row, Transaction, TransactionBehavior};
use sha2::{Digest, Sha256};
use std::fmt::Write as _;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;
use vyron_core::safe_file::{self, Held, How};

/// The format of the file.
const VERSION: i64 = 1;
/// How long another window is waited for.
const PATIENCE: Duration = Duration::from_secs(5);
/// The faults named at most: past these, they are counted.
const NAMED: usize = 50;

const TABLE: &str = "CREATE TABLE line (
    n INTEGER PRIMARY KEY,
    at INTEGER NOT NULL,
    task TEXT NOT NULL,
    project TEXT NOT NULL,
    project_id TEXT NOT NULL,
    who TEXT NOT NULL,
    what TEXT NOT NULL,
    about TEXT NOT NULL,
    said TEXT NOT NULL,
    ok INTEGER,
    seal TEXT NOT NULL
) STRICT;
CREATE INDEX line_task ON line (task);
PRAGMA user_version = 1;";

const COLUMNS: &str = "n, at, task, project, project_id, who, what, about, said, ok, seal";

/// Why the journal could not be read or written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trouble {
    /// A newer VYRON wrote it: it is left as it is.
    Newer,
    /// The file is damaged.
    Damaged(String),
    /// Something else: the disk, another program.
    Failed(String),
}

impl std::fmt::Display for Trouble {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Trouble::Newer => f.write_str("a newer VYRON wrote it"),
            Trouble::Damaged(why) | Trouble::Failed(why) => f.write_str(why),
        }
    }
}

impl From<io::Error> for Trouble {
    fn from(e: io::Error) -> Trouble {
        Trouble::Failed(e.to_string())
    }
}

impl From<rusqlite::Error> for Trouble {
    fn from(e: rusqlite::Error) -> Trouble {
        let damaged = matches!(
            e.sqlite_error_code(),
            Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase)
        );
        let missing = e.to_string();
        // Its table is gone, or has other columns.
        if damaged || missing.contains("no such table") || missing.contains("no such column") {
            Trouble::Damaged(missing)
        } else {
            Trouble::Failed(missing)
        }
    }
}

/// A line that does not fit the others.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fault {
    /// This line, or the one before, was changed.
    Changed(u64),
    /// The lines from this one to that one are not there.
    Missing(u64, u64),
    /// What says where the journal ends is gone: lines may be missing there.
    NoEnd,
}

/// What came of a check.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Check {
    /// How many lines there are.
    pub lines: u64,
    /// The first faults.
    pub faults: Vec<Fault>,
    /// The faults that are not named.
    pub more: u64,
}

impl Check {
    fn add(&mut self, fault: Fault) {
        if self.faults.contains(&fault) {
        } else if self.faults.len() < NAMED {
            self.faults.push(fault);
        } else {
            self.more += 1;
        }
    }
}

/// What was erased.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Erased {
    /// How many lines.
    pub lines: u64,
}

/// Which lines are wanted.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Search {
    /// Those of this folder only.
    pub project: Option<String>,
    /// Those that hold this, whatever its case.
    pub text: String,
    /// Those before this number.
    pub before: Option<u64>,
    /// How many at most.
    pub most: usize,
}

/// The number and the seal of a line.
#[derive(Debug, Clone, PartialEq, Eq)]
struct End {
    n: u64,
    seal: String,
}

/// The journal, open.
pub struct Book {
    file: PathBuf,
    base: Connection,
    aside: Option<PathBuf>,
}

impl Book {
    /// Opens the journal of this folder, and makes it if there is none. A
    /// damaged one is set aside, never erased: [`Book::aside`] says where.
    pub fn open(folder: &Path) -> Result<Book, Trouble> {
        let file = folder.join("journal.sqlite");
        let _held = lock(&file)?;
        let (base, damaged) = match Book::ready(&file) {
            Err(Trouble::Damaged(why)) => {
                let aside = safe_file::set_aside(&file)?;
                (Book::ready(&file)?, Some((why, aside)))
            }
            other => (other?, None),
        };
        let mut book = Book {
            file,
            base,
            aside: None,
        };
        if let Some((why, aside)) = damaged {
            let name = aside.file_name().unwrap_or_default().to_string_lossy();
            let started = Entry::new(Who::Vyron, What::Restarted).on(name).said(why);
            // It is not a cut: this line says what became of the others.
            book.add(&[started], true)?;
            book.aside = Some(aside);
        }
        Ok(book)
    }

    /// Where the damaged file found on opening is now.
    pub fn aside(&self) -> Option<&Path> {
        self.aside.as_deref()
    }

    /// The file, ready to be read and written. The lock is held.
    fn ready(file: &Path) -> Result<Connection, Trouble> {
        if !file.exists() {
            // Before SQLite, that would let the others of the computer read.
            let private = How {
                private: true,
                previous: false,
            };
            safe_file::write(file, b"", private, |_| false)?;
            let end = end_file(file);
            if !end.exists() {
                safe_file::write(&end, b"0 ", private, |_| false)?;
            }
        }
        let base = Connection::open(file)?;
        base.busy_timeout(PATIENCE)?;
        let version: i64 = base.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version > VERSION {
            return Err(Trouble::Newer);
        }
        // What is erased is written over; what is written is on the disk
        // before the end of the journal says so.
        base.execute_batch("PRAGMA secure_delete = ON; PRAGMA synchronous = FULL;")?;
        if version == 0 {
            base.execute_batch(&format!("BEGIN; {TABLE} COMMIT;"))?;
        }
        let said: String = base.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
        if said != "ok" {
            return Err(Trouble::Damaged(said));
        }
        base.prepare(&format!("SELECT {COLUMNS} FROM line LIMIT 0"))?;
        // `lower` of SQLite leaves `É` as it is.
        let how = FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC;
        base.create_scalar_function("folded", 1, how, |given| {
            Ok(vyron_core::folded(&given.get::<String>(0)?))
        })?;
        Ok(base)
    }

    /// Adds these lines at the end, all or none. Their secrets are masked.
    pub fn write(&mut self, entries: &[Entry]) -> Result<(), Trouble> {
        if entries.is_empty() {
            return Ok(());
        }
        let _held = lock(&self.file)?;
        self.add(entries, false)
    }

    /// Adds these lines. The lock is held.
    fn add(&mut self, entries: &[Entry], restarted: bool) -> Result<(), Trouble> {
        let end = read_end(&self.file);
        let work = begin(&mut self.base)?;
        let last = last(&work)?;
        let known = end.as_ref().map_or(0, |e| e.n);
        let mut at = End {
            n: known.max(last.n),
            seal: last.seal.clone(),
        };
        if !restarted && let Some(on) = cut(&work, &last, end.as_ref())? {
            let broken = Entry::new(Who::Vyron, What::Broken).on(on);
            at = put(&work, &at, &broken)?;
        }
        for entry in entries {
            at = put(&work, &at, &entry.clone().fit())?;
        }
        work.commit()?;
        write_end(&self.file, &at)?;
        Ok(())
    }

    /// The last lines that were looked for, the newest first.
    pub fn read(&self, search: &Search) -> Result<Vec<Line>, Trouble> {
        let mut ask = self.base.prepare(&format!(
            "SELECT {COLUMNS} FROM line
             WHERE n < ?1 AND (?2 IS NULL OR project = ?2)
               AND (?3 = '' OR task IN (SELECT task FROM line WHERE task <> ''
                      AND (instr(folded(about), ?3) OR instr(folded(said), ?3)))
                    OR instr(folded(about), ?3) OR instr(folded(said), ?3))
             ORDER BY n DESC LIMIT ?4"
        ))?;
        let before = search.before.map_or(i64::MAX, signed);
        let most = i64::try_from(search.most).unwrap_or(i64::MAX);
        let text = vyron_core::folded(search.text.trim());
        let found = ask.query_map((before, &search.project, text, most), |r| Ok(kept(r)?.0))?;
        Ok(found.collect::<Result<_, _>>()?)
    }

    /// Reads all of it, and says which lines do not fit.
    pub fn check(&self) -> Result<Check, Trouble> {
        let _held = lock(&self.file)?;
        let end = read_end(&self.file);
        let mut check = Check::default();
        let mut before = End {
            n: 0,
            seal: String::new(),
        };
        let mut ask = self
            .base
            .prepare(&format!("SELECT {COLUMNS} FROM line ORDER BY n"))?;
        let mut lines = ask.query([])?;
        let mut told = false;
        while let Some(row) = lines.next()? {
            let (line, stored) = kept(row)?;
            let first = check.lines == 0;
            let starts = matches!(line.entry.what, What::Erased | What::Restarted);
            check.lines += 1;
            let gap = line.n != before.n + 1;
            if gap && !(first && starts) {
                check.add(Fault::Missing(before.n + 1, line.n - 1));
            }
            // After a gap, the seal of the line before is not known: but for
            // a first line, and for one that says lines are gone.
            let known = !gap || first || line.entry.what == What::Broken;
            if known && seal(&before.seal, line.n, &line.entry) != stored {
                check.add(Fault::Changed(line.n));
            }
            if line.entry.what == What::Broken && !gap {
                check.add(Fault::Changed(line.n - 1));
            }
            if let Some(end) = end.as_ref().filter(|e| e.n == line.n) {
                told = true;
                if end.seal != stored {
                    check.add(Fault::Changed(line.n));
                }
            }
            before = End {
                n: line.n,
                seal: stored,
            };
        }
        match end {
            None if check.lines > 0 => check.add(Fault::NoEnd),
            Some(end) if !told && end.n > before.n => {
                check.add(Fault::Missing(before.n + 1, end.n));
            }
            _ => {}
        }
        Ok(check)
    }

    /// Erases all the lines, for the person, with the damaged files that were
    /// kept: the first line of what follows says so.
    pub fn erase(&mut self) -> Result<Erased, Trouble> {
        let _held = lock(&self.file)?;
        let end = read_end(&self.file);
        let work = begin(&mut self.base)?;
        let last = last(&work)?;
        let lines: i64 = work.query_row("SELECT count(*) FROM line", [], |r| r.get(0))?;
        work.execute("DELETE FROM line", [])?;
        let start = End {
            n: last.n.max(end.map_or(0, |e| e.n)),
            seal: String::new(),
        };
        let erased = Entry::new(Who::Person, What::Erased).on(lines.to_string());
        let at = put(&work, &start, &erased)?;
        work.commit()?;
        write_end(&self.file, &at)?;
        self.base.execute_batch("VACUUM")?;
        let folder = self.file.parent().unwrap_or(Path::new("."));
        for file in std::fs::read_dir(folder)?.flatten() {
            let name = file.file_name();
            if name.to_string_lossy().starts_with("journal.sqlite.damaged") {
                std::fs::remove_file(file.path())?;
            }
        }
        Ok(Erased {
            lines: unsigned(lines),
        })
    }
}

fn lock(file: &Path) -> Result<Held, Trouble> {
    Ok(Held::lock(file, PATIENCE)?)
}

fn begin(base: &mut Connection) -> Result<Transaction<'_>, Trouble> {
    Ok(base.transaction_with_behavior(TransactionBehavior::Immediate)?)
}

/// The numbers of SQLite have a sign.
fn signed(n: u64) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

fn unsigned(n: i64) -> u64 {
    u64::try_from(n).unwrap_or(0)
}

/// The last line; the number 0 when there is none.
fn last(base: &Connection) -> Result<End, Trouble> {
    let last = base
        .query_row(
            "SELECT n, seal FROM line ORDER BY n DESC LIMIT 1",
            [],
            |r| {
                Ok(End {
                    n: unsigned(r.get(0)?),
                    seal: r.get(1)?,
                })
            },
        )
        .optional()?;
    Ok(last.unwrap_or(End {
        n: 0,
        seal: String::new(),
    }))
}

/// Which lines are not as they were when the last was written, if so: what is
/// written now would hide it.
fn cut(base: &Connection, last: &End, end: Option<&End>) -> Result<Option<String>, Trouble> {
    let Some(end) = end else {
        return Ok((last.n > 0).then(|| "?".to_owned()));
    };
    if end.n > last.n {
        return Ok(Some(format!("{}-{}", last.n + 1, end.n)));
    }
    if end.n == 0 {
        return Ok(None);
    }
    let there: Option<String> = base
        .query_row("SELECT seal FROM line WHERE n = ?1", [signed(end.n)], |r| {
            r.get(0)
        })
        .optional()?;
    let same = there.is_none_or(|seal| seal == end.seal);
    Ok((!same).then(|| end.n.to_string()))
}

/// Writes a line after this one.
fn put(base: &Connection, after: &End, entry: &Entry) -> Result<End, Trouble> {
    let n = after.n + 1;
    let seal = seal(&after.seal, n, entry);
    base.prepare_cached(&format!(
        "INSERT INTO line ({COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)"
    ))?
    .execute((
        signed(n),
        signed(entry.at),
        &entry.task,
        &entry.project,
        &entry.project_id,
        entry.who.word(),
        entry.what.word(),
        &entry.on,
        &entry.said,
        entry.ok,
        &seal,
    ))?;
    Ok(End { n, seal })
}

/// A line as it is in the file, with its seal.
fn kept(row: &Row<'_>) -> rusqlite::Result<(Line, String)> {
    let who: String = row.get(5)?;
    let what: String = row.get(6)?;
    let entry = Entry {
        at: unsigned(row.get(1)?),
        task: row.get(2)?,
        project: row.get(3)?,
        project_id: row.get(4)?,
        who: Who::of(&who),
        what: What::of(&what),
        on: row.get(7)?,
        said: row.get(8)?,
        ok: row.get(9)?,
    };
    let n = unsigned(row.get(0)?);
    Ok((Line { n, entry }, row.get(10)?))
}

/// The seal of a line: of its words, each with its length, and of the seal
/// of the line before.
fn seal(before: &str, n: u64, entry: &Entry) -> String {
    let mut hash = Sha256::new();
    let ok = match entry.ok {
        None => "",
        Some(true) => "yes",
        Some(false) => "no",
    };
    for text in [
        before,
        &n.to_string(),
        &entry.at.to_string(),
        &entry.task,
        &entry.project,
        &entry.project_id,
        &entry.who.word(),
        entry.what.word(),
        &entry.on,
        &entry.said,
        ok,
    ] {
        hash.update((text.len() as u64).to_le_bytes());
        hash.update(text.as_bytes());
    }
    hash.finalize().iter().fold(String::new(), |mut hex, byte| {
        let _ = write!(hex, "{byte:02x}");
        hex
    })
}

/// Where the number and the seal of the last line are kept.
fn end_file(file: &Path) -> PathBuf {
    file.with_extension("end")
}

fn read_end(file: &Path) -> Option<End> {
    let text = std::fs::read_to_string(end_file(file)).ok()?;
    let (n, seal) = text.trim_end_matches('\n').split_once(' ')?;
    Some(End {
        n: n.parse().ok()?,
        seal: seal.to_owned(),
    })
}

fn write_end(file: &Path, end: &End) -> io::Result<()> {
    let how = How {
        private: true,
        previous: false,
    };
    let text = format!("{} {}\n", end.n, end.seal);
    safe_file::write(&end_file(file), text.as_bytes(), how, |_| false)
}

#[cfg(test)]
mod tests;
