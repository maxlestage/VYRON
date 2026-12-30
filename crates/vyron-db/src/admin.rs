//! What a database is like from the inside: how large its tables are, who
//! works in it at this moment, the indexes nothing uses; and its upkeep.
//! Nothing here reads a row of the person.

use crate::{Conn, Engine, Value, ident};

/// The most tables, sessions or indexes read.
const MOST: usize = 500;

/// The largest file whose tables are measured without being asked: all of it
/// is read for that.
const LARGE: u64 = 1024 * 1024 * 1024;

/// What a database is like now.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Health {
    /// The version of its engine.
    pub version: String,
    /// All it takes on the disk, in bytes.
    pub size: Option<u64>,
    /// What cleaning it would give back, when it says so.
    pub free: Option<u64>,
    /// Its tables, the largest first.
    pub tables: Vec<Size>,
    /// They were not measured: the file is large, and nobody asked.
    pub unmeasured: bool,
    /// Those who are connected to it, the busiest first. None for a file.
    pub sessions: Vec<Session>,
    /// The indexes nothing used since the server counts.
    pub unused: Vec<Unused>,
}

/// How large a table is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Size {
    /// Its name, as [`crate::Table::name`].
    pub table: String,
    /// Its rows, as the server estimates them.
    pub rows: Option<u64>,
    /// Its rows on the disk, in bytes.
    pub data: u64,
    /// Its indexes, in bytes.
    pub indexes: u64,
}

impl Size {
    /// All of it.
    pub fn all(&self) -> u64 {
        self.data + self.indexes
    }
}

/// Somebody, or a program, connected to the database.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Session {
    /// Its number on the server.
    pub id: u64,
    /// The account.
    pub user: String,
    /// The program, or where it comes from.
    pub from: String,
    /// Whether it runs a query now.
    pub busy: bool,
    /// What it does, as the server says it.
    pub state: String,
    /// For how long, in seconds.
    pub seconds: u64,
    /// Its query, or its last one.
    pub sql: String,
    /// The sessions that keep it waiting.
    pub waits_for: Vec<u64>,
    /// It is this one.
    pub own: bool,
}

/// An index nothing used.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Unused {
    /// Its name, with its schema when it is not the usual one.
    pub index: String,
    /// Its table.
    pub table: String,
    /// What it takes, in bytes, when the server says so.
    pub size: Option<u64>,
}

impl Unused {
    /// The SQL that takes it away.
    pub fn drop_sql(&self, engine: Engine) -> String {
        match engine {
            Engine::Mysql => format!("DROP INDEX {} ON {};", one(&self.index), ident(&self.table)),
            _ => format!("DROP INDEX {};", ident(&self.index)),
        }
    }
}

/// A name of MySQL, where a dot is part of it.
fn one(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// A text of a cell.
fn text(row: &[Value], at: usize) -> String {
    match row.get(at) {
        None | Some(Value::Null) => String::new(),
        Some(value) => value.shown(),
    }
}

fn number(row: &[Value], at: usize) -> Option<u64> {
    let shown = text(row, at);
    // Some engines count in fractions, and before a table is measured below 0.
    let whole = shown.split('.').next().unwrap_or_default();
    whole
        .parse::<i64>()
        .ok()
        .and_then(|n| u64::try_from(n).ok())
}

const PG_SIZES: &str = "SELECT CASE WHEN n.nspname = 'public' THEN c.relname \
     ELSE n.nspname || '.' || c.relname END, c.reltuples::bigint, \
     pg_table_size(c.oid), pg_indexes_size(c.oid) \
     FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace \
     WHERE c.relkind IN ('r', 'm') AND n.nspname <> 'information_schema' \
     AND n.nspname NOT LIKE 'pg\\_%' \
     ORDER BY pg_total_relation_size(c.oid) DESC, 1";

const PG_SESSIONS: &str = "SELECT pid, usename, \
     COALESCE(NULLIF(application_name, ''), client_addr::text, ''), state = 'active', state, \
     EXTRACT(EPOCH FROM now() - COALESCE(CASE WHEN state = 'active' THEN query_start \
     ELSE state_change END, backend_start))::bigint, query, \
     array_to_string(pg_blocking_pids(pid), ','), pid = pg_backend_pid() \
     FROM pg_stat_activity \
     WHERE datname = current_database() AND backend_type = 'client backend' \
     ORDER BY 4 DESC NULLS LAST, 6 DESC NULLS LAST";

/// Not those that keep a rule: unique, or of a constraint.
const PG_UNUSED: &str = "SELECT CASE WHEN s.schemaname = 'public' THEN s.indexrelname \
     ELSE s.schemaname || '.' || s.indexrelname END, \
     CASE WHEN s.schemaname = 'public' THEN s.relname ELSE s.schemaname || '.' || s.relname END, \
     pg_relation_size(s.indexrelid) \
     FROM pg_stat_user_indexes s JOIN pg_index i ON i.indexrelid = s.indexrelid \
     WHERE s.idx_scan = 0 AND NOT i.indisunique AND NOT i.indisprimary \
     ORDER BY 3 DESC, 1";

const MY_SIZES: &str = "SELECT table_name, table_rows, data_length, index_length, data_free \
     FROM information_schema.tables \
     WHERE table_schema = DATABASE() AND table_type = 'BASE TABLE' \
     ORDER BY data_length + index_length DESC, table_name";

/// Of what the server counts itself, when it does and shows it.
const MY_UNUSED: &str = "SELECT DISTINCT u.index_name, u.object_name \
     FROM sys.schema_unused_indexes u JOIN information_schema.statistics s \
     ON s.table_schema = u.object_schema AND s.table_name = u.object_name \
     AND s.index_name = u.index_name \
     WHERE u.object_schema = DATABASE() AND s.non_unique = 1 ORDER BY 2, 1";

const LITE_SIZES: &str = "SELECT m.tbl_name, \
     SUM(CASE WHEN m.type = 'table' THEN d.pgsize ELSE 0 END), \
     SUM(CASE WHEN m.type = 'index' THEN d.pgsize ELSE 0 END) \
     FROM dbstat d JOIN sqlite_schema m ON m.name = d.name \
     WHERE m.tbl_name NOT LIKE 'sqlite\\_%' ESCAPE '\\' \
     GROUP BY m.tbl_name ORDER BY SUM(d.pgsize) DESC, 1";

impl Conn {
    /// The rows of one query.
    fn cells(&mut self, sql: &str) -> Result<Vec<Vec<Value>>, String> {
        let (mut rows, error) = self.run(sql, MOST);
        match error {
            Some(e) => Err(e),
            None => Ok(rows.pop().unwrap_or_default().rows),
        }
    }

    fn value(&mut self, sql: &str) -> Option<Vec<Value>> {
        self.cells(sql).ok()?.into_iter().next()
    }

    /// What the database is like now. What the account may not see is left
    /// out, and so are the tables of a very large file unless all of it is to
    /// be read (`whole`).
    pub fn health(&mut self, whole: bool) -> Result<Health, String> {
        match self.engine() {
            Engine::Sqlite => self.health_of_file(whole),
            Engine::Postgres => self.health_of_postgres(),
            Engine::Mysql => self.health_of_mysql(),
        }
    }

    fn health_of_file(&mut self, whole: bool) -> Result<Health, String> {
        let mut pragma = |name: &str| {
            let row = self.value(&format!("PRAGMA {name}"))?;
            number(&row, 0)
        };
        let page = pragma("page_size").unwrap_or_default();
        let size = pragma("page_count").map(|count| count * page);
        let free = pragma("freelist_count").map(|count| count * page);
        let version = self.value("SELECT sqlite_version()");
        let unmeasured = !whole && size.is_some_and(|size| size > LARGE);
        let sizes = match unmeasured {
            true => Vec::new(),
            false => self.cells(LITE_SIZES)?,
        };
        Ok(Health {
            version: version.map(|row| text(&row, 0)).unwrap_or_default(),
            size,
            free,
            unmeasured,
            tables: (sizes.iter())
                .map(|row| Size {
                    table: text(row, 0),
                    rows: None,
                    data: number(row, 1).unwrap_or_default(),
                    indexes: number(row, 2).unwrap_or_default(),
                })
                .collect(),
            ..Health::default()
        })
    }

    fn health_of_postgres(&mut self) -> Result<Health, String> {
        let version = self.value("SHOW server_version");
        let size = self.value("SELECT pg_database_size(current_database())");
        let sizes = self.cells(PG_SIZES)?;
        let sessions = self.cells(PG_SESSIONS).unwrap_or_default();
        let unused = self.cells(PG_UNUSED).unwrap_or_default();
        let yes = |row: &[Value], at| matches!(&*text(row, at), "t" | "true" | "1");
        Ok(Health {
            version: version.map(|row| text(&row, 0)).unwrap_or_default(),
            size: size.and_then(|row| number(&row, 0)),
            free: None,
            unmeasured: false,
            tables: (sizes.iter())
                .map(|row| Size {
                    table: text(row, 0),
                    rows: number(row, 1),
                    data: number(row, 2).unwrap_or_default(),
                    indexes: number(row, 3).unwrap_or_default(),
                })
                .collect(),
            sessions: (sessions.iter())
                .map(|row| Session {
                    id: number(row, 0).unwrap_or_default(),
                    user: text(row, 1),
                    from: text(row, 2),
                    busy: yes(row, 3),
                    state: text(row, 4),
                    seconds: number(row, 5).unwrap_or_default(),
                    sql: text(row, 6),
                    waits_for: text(row, 7)
                        .split(',')
                        .filter_map(|n| n.parse().ok())
                        .collect(),
                    own: yes(row, 8),
                })
                .collect(),
            unused: (unused.iter())
                .map(|row| Unused {
                    index: text(row, 0),
                    table: text(row, 1),
                    size: number(row, 2),
                })
                .collect(),
        })
    }

    fn health_of_mysql(&mut self) -> Result<Health, String> {
        let about = self.value("SELECT version(), CONNECTION_ID(), DATABASE()");
        let about = about.unwrap_or_default();
        let (own, database) = (number(&about, 1), text(&about, 2));
        let sizes = self.cells(MY_SIZES)?;
        let list = self.cells("SHOW FULL PROCESSLIST").unwrap_or_default();
        let unused = self.cells(MY_UNUSED).unwrap_or_default();
        let tables: Vec<Size> = (sizes.iter())
            .map(|row| Size {
                table: text(row, 0),
                rows: number(row, 1),
                data: number(row, 2).unwrap_or_default(),
                indexes: number(row, 3).unwrap_or_default(),
            })
            .collect();
        // Id, User, Host, db, Command, Time, State, Info.
        let mut sessions: Vec<Session> = (list.iter())
            .filter(|row| text(row, 3) == database)
            .map(|row| {
                let (command, state) = (text(row, 4), text(row, 6));
                let id = number(row, 0).unwrap_or_default();
                Session {
                    id,
                    user: text(row, 1),
                    from: text(row, 2),
                    busy: command != "Sleep" && command != "Daemon",
                    state: if state.is_empty() { command } else { state },
                    seconds: number(row, 5).unwrap_or_default(),
                    sql: text(row, 7),
                    waits_for: Vec::new(),
                    own: Some(id) == own,
                }
            })
            .collect();
        sessions.sort_by_key(|s| std::cmp::Reverse((s.busy, s.seconds)));
        Ok(Health {
            version: text(&about, 0),
            size: Some(tables.iter().map(Size::all).sum()),
            free: sizes.iter().map(|row| number(row, 4)).sum(),
            unmeasured: false,
            tables,
            sessions,
            unused: (unused.iter())
                .map(|row| Unused {
                    index: text(row, 0),
                    table: text(row, 1),
                    size: None,
                })
                .collect(),
        })
    }

    /// Stops the query a session runs; the session itself stays. A file has
    /// none.
    pub fn stop_query(&mut self, session: u64) -> Result<(), String> {
        let sql = match self.engine() {
            Engine::Sqlite => return Ok(()),
            Engine::Postgres => format!("SELECT pg_cancel_backend({session})"),
            Engine::Mysql => format!("KILL QUERY {session}"),
        };
        self.cells(&sql).map(drop)
    }

    /// Whether [`Conn::check`] has something to look at.
    pub fn can_check(engine: Engine) -> bool {
        engine != Engine::Postgres
    }

    /// Looks for what is damaged in the database: what is wrong, a line
    /// each. PostgreSQL has nothing for it without an extension.
    pub fn check(&mut self) -> Result<Vec<String>, String> {
        match self.engine() {
            Engine::Postgres => Ok(Vec::new()),
            Engine::Sqlite => {
                let found = self.cells("PRAGMA integrity_check(100)")?;
                let mut wrong: Vec<String> = found.iter().map(|row| text(row, 0)).collect();
                wrong.retain(|line| line != "ok");
                // table, rowid, the table it leads to.
                let orphans = self.cells("PRAGMA foreign_key_check")?;
                wrong.extend(orphans.iter().map(|row| {
                    format!(
                        "{} (rowid {}) → {}",
                        text(row, 0),
                        text(row, 1),
                        text(row, 2)
                    )
                }));
                Ok(wrong)
            }
            Engine::Mysql => {
                let names = self.own_tables()?;
                self.on_each("CHECK TABLE", &names)
            }
        }
    }

    /// Gives back the room that deleted rows left, and counts the tables
    /// again so that queries are planned well. What went wrong, a line each.
    /// The tables are held while it goes on.
    pub fn clean(&mut self) -> Result<Vec<String>, String> {
        match self.engine() {
            Engine::Sqlite => {
                self.cells("VACUUM")?;
                self.cells("ANALYZE").map(|_| Vec::new())
            }
            Engine::Postgres => self.cells("VACUUM (ANALYZE)").map(|_| Vec::new()),
            Engine::Mysql => {
                let names = self.own_tables()?;
                self.on_each("OPTIMIZE TABLE", &names)
            }
        }
    }

    /// The tables of MySQL.
    fn own_tables(&mut self) -> Result<Vec<String>, String> {
        let rows = self.cells(MY_SIZES)?;
        Ok(rows.iter().map(|row| text(row, 0)).collect())
    }

    /// Runs an upkeep of MySQL on each table: Table, Op, Msg_type, Msg_text.
    fn on_each(&mut self, what: &str, tables: &[String]) -> Result<Vec<String>, String> {
        let mut wrong = Vec::new();
        for table in tables {
            let said = self.cells(&format!("{what} {}", one(table)))?;
            let bad =
                |row: &&Vec<Value>| matches!(&*text(row, 2).to_lowercase(), "error" | "warning");
            wrong.extend(
                said.iter()
                    .filter(bad)
                    .map(|row| format!("{table}: {}", text(row, 3))),
            );
        }
        Ok(wrong)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Source;

    #[test]
    fn a_file_says_its_size_and_gives_back_what_was_deleted() {
        let file = std::env::temp_dir().join(format!("vyron-health-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&file);
        let source = Source::Sqlite(file.clone());
        let mut conn = Conn::open(&source, false).unwrap();
        let sql = "CREATE TABLE goods (name TEXT);
            CREATE INDEX goods_name ON goods (name);
            CREATE TABLE small (n INTEGER);
            INSERT INTO goods SELECT hex(randomblob(500)) FROM
                (WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c WHERE x < 400)
                 SELECT x FROM c)";
        assert_eq!(conn.run(sql, 1).1, None);
        let health = conn.health(false).unwrap();
        assert!(health.version.starts_with("3."), "{health:?}");
        let names: Vec<&str> = health.tables.iter().map(|t| t.table.as_str()).collect();
        assert_eq!(names, ["goods", "small"]);
        assert!(health.tables[0].data > 400_000 && health.tables[0].indexes > 400_000);
        assert!(health.size.unwrap() >= health.tables.iter().map(Size::all).sum());
        assert_eq!((health.free, health.sessions.len()), (Some(0), 0));

        assert_eq!(conn.run("DELETE FROM goods", 1).1, None);
        let before = conn.health(false).unwrap();
        assert!(before.free.unwrap() > 400_000);
        assert_eq!(conn.clean(), Ok(Vec::new()));
        let after = conn.health(false).unwrap();
        assert_eq!(after.free, Some(0));
        assert!(after.size < before.size);
        assert_eq!(conn.check(), Ok(Vec::new()));

        // Read only, it is looked at, and not cleaned.
        let mut conn = Conn::open(&source, true).unwrap();
        assert_eq!(conn.health(false).unwrap(), after);
        assert!(conn.clean().is_err());
        drop(conn);
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn a_row_that_leads_nowhere_is_found() {
        let mut conn = Conn::open(&Source::Sqlite(":memory:".into()), false).unwrap();
        let sql = "PRAGMA foreign_keys = OFF;
            CREATE TABLE a (id INTEGER PRIMARY KEY);
            CREATE TABLE b (a INTEGER REFERENCES a (id));
            INSERT INTO b VALUES (7)";
        assert_eq!(conn.run(sql, 1).1, None);
        assert_eq!(conn.check().unwrap(), ["b (rowid 1) → a"]);
    }

    #[test]
    fn an_index_is_dropped_by_its_name() {
        let unused = |index: &str| Unused {
            index: index.into(),
            table: "goods".into(),
            size: None,
        };
        let pg = unused("sales.goods_name").drop_sql(Engine::Postgres);
        assert_eq!(pg, "DROP INDEX \"sales\".\"goods_name\";");
        let my = unused("by.name").drop_sql(Engine::Mysql);
        assert_eq!(my, "DROP INDEX \"by.name\" ON \"goods\";");
    }
}
