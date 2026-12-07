//! Two schemas compared: the tables, columns, keys and indexes one has and
//! the other lacks or holds differently, and the SQL that brings the first
//! to the second, written for its engine. What loses data is told apart.

use crate::{Column, Engine, Index, Table, ident};

/// A difference between two schemas, as a step of the migration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// A table to create.
    AddTable(Table),
    /// A table to drop (its data is lost).
    DropTable(String),
    /// A column to add.
    AddColumn(String, Column),
    /// A column to drop (its data is lost).
    DropColumn(String, String),
    /// A column whose type changes: (table, the column as it must become,
    /// its type before).
    AlterType(String, Column, String),
    /// A column that may become NULL, or not: (table, the column as it must
    /// become).
    AlterNull(String, Column),
    /// A column whose default changes: (table, the column as it must
    /// become).
    AlterDefault(String, Column),
    /// An index to create.
    AddIndex(String, Index),
    /// An index to drop.
    DropIndex(String, String),
}

impl Change {
    /// The table it is about.
    pub fn table(&self) -> &str {
        match self {
            Change::AddTable(t) => &t.name,
            Change::DropTable(t)
            | Change::AddColumn(t, _)
            | Change::DropColumn(t, _)
            | Change::AlterType(t, _, _)
            | Change::AlterNull(t, _)
            | Change::AlterDefault(t, _)
            | Change::AddIndex(t, _)
            | Change::DropIndex(t, _) => t,
        }
    }

    /// Whether data can be lost.
    pub fn loses_data(&self) -> bool {
        matches!(
            self,
            Change::DropTable(_) | Change::DropColumn(..) | Change::AlterType(..)
        )
    }

    /// Whether it adds, removes or changes.
    pub fn kind(&self) -> Kind {
        match self {
            Change::AddTable(_) | Change::AddColumn(..) | Change::AddIndex(..) => Kind::Added,
            Change::DropTable(_) | Change::DropColumn(..) | Change::DropIndex(..) => Kind::Removed,
            _ => Kind::Changed,
        }
    }
}

/// What a change does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Something new.
    Added,
    /// Something gone.
    Removed,
    /// Something different.
    Changed,
}

/// An index the database made itself (for a key or a unique constraint):
/// it comes with its table and is not compared.
fn automatic(table: &Table, index: &Index) -> bool {
    let key: Vec<&str> = table.key().iter().map(|c| c.name.as_str()).collect();
    index.name.starts_with("sqlite_autoindex_")
        || index.name == "PRIMARY"
        || index.name.ends_with("_pkey")
        || (!key.is_empty() && index.columns.iter().map(String::as_str).eq(key))
        || foreign_key_index(table, index)
}

/// Whether an index is the one MySQL and MariaDB create by themselves
/// under a foreign key: on that column alone, named after it or after
/// the constraint.
fn foreign_key_index(table: &Table, index: &Index) -> bool {
    let [column] = index.columns.as_slice() else {
        return false;
    };
    let name = index.name.to_ascii_lowercase();
    !index.unique
        && table
            .columns
            .iter()
            .any(|c| &c.name == column && c.refers.is_some())
        && (name == column.to_ascii_lowercase()
            || name.contains("_ibfk_")
            || name.starts_with("fk_")
            || name.ends_with("_fk")
            || name.contains("_fk_"))
}

/// A type as compared: lower case, without spaces, and the names that mean
/// the same thing on the engines made one.
fn same_type(a: &str, b: &str) -> bool {
    let norm = |t: &str| {
        let t = t.to_ascii_lowercase().replace(' ', "");
        match t.as_str() {
            "int4" | "int" | "int(11)" => "integer".to_owned(),
            "int8" | "bigint(20)" => "bigint".to_owned(),
            "int2" => "smallint".to_owned(),
            "bool" | "tinyint(1)" => "boolean".to_owned(),
            "charactervarying" => "varchar".to_owned(),
            "doubleprecision" | "float8" => "double".to_owned(),
            "timestampwithouttimezone" => "timestamp".to_owned(),
            "timestampwithtimezone" => "timestamptz".to_owned(),
            _ => t,
        }
    };
    norm(a) == norm(b)
}

/// A default as compared: without the casts PostgreSQL adds.
fn same_default(a: &Option<String>, b: &Option<String>) -> bool {
    let norm = |d: &Option<String>| {
        d.as_deref().map(|d| {
            let d = d.trim();
            let d = d.split("::").next().unwrap_or(d);
            d.trim_matches(['(', ')']).to_ascii_lowercase()
        })
    };
    norm(a) == norm(b)
}

/// What turns the schema `from` into `to`, the tables in order.
pub fn diff(from: &[Table], to: &[Table]) -> Vec<Change> {
    let mut out = Vec::new();
    let tables =
        |list: &[Table]| -> Vec<Table> { list.iter().filter(|t| !t.view).cloned().collect() };
    let (from, to) = (tables(from), tables(to));
    for t in &to {
        let Some(old) = from.iter().find(|o| o.name == t.name) else {
            out.push(Change::AddTable(t.clone()));
            continue;
        };
        for c in &t.columns {
            match old.columns.iter().find(|o| o.name == c.name) {
                None => out.push(Change::AddColumn(t.name.clone(), c.clone())),
                Some(o) => {
                    if !same_type(&o.ty, &c.ty) {
                        out.push(Change::AlterType(t.name.clone(), c.clone(), o.ty.clone()));
                    } else if o.nullable != c.nullable {
                        out.push(Change::AlterNull(t.name.clone(), c.clone()));
                    }
                    if !same_default(&o.default, &c.default) {
                        out.push(Change::AlterDefault(t.name.clone(), c.clone()));
                    }
                }
            }
        }
        for o in &old.columns {
            if !t.columns.iter().any(|c| c.name == o.name) {
                out.push(Change::DropColumn(t.name.clone(), o.name.clone()));
            }
        }
        let indexes = |table: &Table| -> Vec<Index> {
            table
                .indexes
                .iter()
                .filter(|i| !automatic(table, i))
                .cloned()
                .collect()
        };
        let (new_indexes, old_indexes) = (indexes(t), indexes(old));
        for i in &old_indexes {
            if !new_indexes.contains(i) {
                out.push(Change::DropIndex(t.name.clone(), i.name.clone()));
            }
        }
        for i in &new_indexes {
            if !old_indexes.contains(i) {
                out.push(Change::AddIndex(t.name.clone(), i.clone()));
            }
        }
    }
    for o in &from {
        if !to.iter().any(|t| t.name == o.name) {
            out.push(Change::DropTable(o.name.clone()));
        }
    }
    out
}

/// A column as written in `CREATE TABLE` or `ADD COLUMN`.
fn column_sql(c: &Column) -> String {
    let mut s = format!("{} {}", ident(&c.name), c.ty);
    if !c.nullable {
        s.push_str(" NOT NULL");
    }
    if let Some(d) = &c.default {
        s.push_str(&format!(" DEFAULT {d}"));
    }
    s
}

fn index_sql(table: &str, i: &Index) -> String {
    let cols: Vec<String> = i.columns.iter().map(|c| ident(c)).collect();
    format!(
        "CREATE {}INDEX {} ON {} ({});",
        if i.unique { "UNIQUE " } else { "" },
        ident(&i.name),
        ident(table),
        cols.join(", ")
    )
}

/// The SQL of one change, for an engine; a SQL comment when the engine
/// cannot do it with `ALTER TABLE`.
pub fn change_sql(change: &Change, engine: Engine) -> String {
    let rebuild = |table: &str, what: &str| {
        format!(
            "-- SQLite cannot {what} of {table} with ALTER TABLE: create the new table, \
             copy the rows (INSERT INTO … SELECT), drop the old one and rename the new one."
        )
    };
    match change {
        Change::AddTable(t) => {
            let mut lines: Vec<String> = t.columns.iter().map(column_sql).collect();
            let key: Vec<String> = t.key().iter().map(|c| ident(&c.name)).collect();
            if !key.is_empty() {
                lines.push(format!("PRIMARY KEY ({})", key.join(", ")));
            }
            for c in &t.columns {
                if let Some((table, column)) = &c.refers {
                    lines.push(format!(
                        "FOREIGN KEY ({}) REFERENCES {} ({})",
                        ident(&c.name),
                        ident(table),
                        ident(column)
                    ));
                }
            }
            let mut sql = format!(
                "CREATE TABLE {} (\n  {}\n);",
                ident(&t.name),
                lines.join(",\n  ")
            );
            for i in t.indexes.iter().filter(|i| !automatic(t, i)) {
                sql.push('\n');
                sql.push_str(&index_sql(&t.name, i));
            }
            sql
        }
        Change::DropTable(t) => format!("DROP TABLE {};", ident(t)),
        Change::AddColumn(t, c) => {
            format!("ALTER TABLE {} ADD COLUMN {};", ident(t), column_sql(c))
        }
        Change::DropColumn(t, c) => {
            format!("ALTER TABLE {} DROP COLUMN {};", ident(t), ident(c))
        }
        Change::AlterType(t, c, _) => match engine {
            Engine::Postgres => format!(
                "ALTER TABLE {} ALTER COLUMN {} TYPE {} USING {}::{};",
                ident(t),
                ident(&c.name),
                c.ty,
                ident(&c.name),
                c.ty
            ),
            Engine::Mysql => format!("ALTER TABLE {} MODIFY COLUMN {};", ident(t), column_sql(c)),
            Engine::Sqlite => rebuild(t, &format!("change the type of {}", c.name)),
        },
        Change::AlterNull(t, c) => match engine {
            Engine::Postgres => format!(
                "ALTER TABLE {} ALTER COLUMN {} {} NOT NULL;",
                ident(t),
                ident(&c.name),
                if c.nullable { "DROP" } else { "SET" }
            ),
            Engine::Mysql => format!("ALTER TABLE {} MODIFY COLUMN {};", ident(t), column_sql(c)),
            Engine::Sqlite => rebuild(t, &format!("change whether {} may be NULL", c.name)),
        },
        Change::AlterDefault(t, c) => match (engine, &c.default) {
            (Engine::Sqlite, _) => rebuild(t, &format!("change the default of {}", c.name)),
            (_, Some(d)) => format!(
                "ALTER TABLE {} ALTER COLUMN {} SET DEFAULT {d};",
                ident(t),
                ident(&c.name)
            ),
            (_, None) => format!(
                "ALTER TABLE {} ALTER COLUMN {} DROP DEFAULT;",
                ident(t),
                ident(&c.name)
            ),
        },
        Change::AddIndex(t, i) => index_sql(t, i),
        Change::DropIndex(t, i) => match engine {
            Engine::Mysql => format!("DROP INDEX {} ON {};", ident(i), ident(t)),
            _ => format!("DROP INDEX {};", ident(i)),
        },
    }
}

/// The whole migration: in a transaction where the engine allows it, what
/// loses data marked.
pub fn migration(changes: &[Change], engine: Engine) -> String {
    if changes.is_empty() {
        return String::new();
    }
    let mut out = String::new();
    // MySQL commits by itself around each change of schema.
    let transaction = engine != Engine::Mysql;
    if transaction {
        out.push_str("BEGIN;\n\n");
    }
    for c in changes {
        if c.loses_data() {
            out.push_str("-- ⚠ Loses data: check that a backup exists.\n");
        }
        out.push_str(&change_sql(c, engine));
        out.push_str("\n\n");
    }
    if transaction {
        out.push_str("COMMIT;\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn col(name: &str, ty: &str, primary: bool) -> Column {
        Column {
            name: name.into(),
            ty: ty.into(),
            nullable: !primary,
            primary,
            ..Column::default()
        }
    }

    fn table(name: &str, columns: Vec<Column>) -> Table {
        Table {
            name: name.into(),
            columns,
            ..Table::default()
        }
    }

    #[test]
    fn finds_what_differs() {
        let from = vec![
            table(
                "users",
                vec![
                    col("id", "INTEGER", true),
                    col("name", "TEXT", false),
                    col("age", "INTEGER", false),
                ],
            ),
            table("old_logs", vec![col("id", "INTEGER", true)]),
        ];
        let mut users = table(
            "users",
            vec![
                col("id", "integer", true),
                Column {
                    nullable: false,
                    ..col("name", "TEXT", false)
                },
                col("age", "BIGINT", false),
                Column {
                    default: Some("'fr'".into()),
                    ..col("lang", "TEXT", false)
                },
            ],
        );
        users.indexes.push(Index {
            name: "users_name".into(),
            columns: vec!["name".into()],
            unique: true,
        });
        let mut orders = table(
            "orders",
            vec![col("id", "INTEGER", true), col("user_id", "INTEGER", false)],
        );
        orders.columns[1].refers = Some(("users".into(), "id".into()));
        let to = vec![users, orders];
        let changes = diff(&from, &to);
        let names: Vec<String> = changes
            .iter()
            .map(|c| match c {
                Change::AddTable(t) => format!("+table {}", t.name),
                Change::DropTable(t) => format!("-table {t}"),
                Change::AddColumn(t, c) => format!("+{t}.{}", c.name),
                Change::DropColumn(t, c) => format!("-{t}.{c}"),
                Change::AlterType(t, c, was) => format!("~{t}.{} {was}→{}", c.name, c.ty),
                Change::AlterNull(t, c) => format!("~{t}.{} null={}", c.name, c.nullable),
                Change::AlterDefault(t, c) => format!("~{t}.{} default", c.name),
                Change::AddIndex(t, i) => format!("+{t} index {}", i.name),
                Change::DropIndex(t, i) => format!("-{t} index {i}"),
            })
            .collect();
        assert_eq!(
            names,
            [
                "~users.name null=false",
                "~users.age INTEGER→BIGINT",
                "+users.lang",
                "+users index users_name",
                "+table orders",
                "-table old_logs",
            ]
        );
        assert_eq!(changes.iter().filter(|c| c.loses_data()).count(), 2);
        // Nothing differs between a schema and itself.
        assert!(diff(&to, &to).is_empty());
    }

    #[test]
    fn writes_the_migration_for_each_engine() {
        let from = vec![table("users", vec![col("id", "INTEGER", true)])];
        let to = vec![table(
            "users",
            vec![col("id", "BIGINT", true), col("email", "TEXT", false)],
        )];
        let changes = diff(&from, &to);
        let pg = migration(&changes, Engine::Postgres);
        assert!(pg.starts_with("BEGIN;"));
        assert!(pg.contains(
            "ALTER TABLE \"users\" ALTER COLUMN \"id\" TYPE BIGINT USING \"id\"::BIGINT;"
        ));
        assert!(pg.contains("ALTER TABLE \"users\" ADD COLUMN \"email\" TEXT;"));
        assert!(pg.contains("-- ⚠ Loses data"));
        let my = migration(&changes, Engine::Mysql);
        assert!(!my.contains("BEGIN"));
        assert!(my.contains("MODIFY COLUMN \"id\" BIGINT NOT NULL;"));
        let lite = migration(&changes, Engine::Sqlite);
        assert!(lite.contains("-- SQLite cannot change the type of id"));
        let created = change_sql(
            &Change::AddTable(Table {
                name: "t".into(),
                columns: vec![col("id", "INTEGER", true)],
                ..Table::default()
            }),
            Engine::Sqlite,
        );
        assert_eq!(
            created,
            "CREATE TABLE \"t\" (\n  \"id\" INTEGER NOT NULL,\n  PRIMARY KEY (\"id\")\n);"
        );
    }

    #[test]
    fn a_migration_really_brings_a_database_to_the_other() {
        use crate::{Conn, Source};
        let dir = std::env::temp_dir().join(format!("vyron-diff-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let open = |name: &str, sql: &str| {
            let mut c = Conn::open(&Source::Sqlite(dir.join(name)), false).unwrap();
            let (_, e) = c.run(sql, 10);
            assert!(e.is_none(), "{e:?}");
            c
        };
        let mut old = open(
            "old.db",
            "CREATE TABLE users (id INTEGER PRIMARY KEY, name TEXT); CREATE TABLE logs (id INTEGER PRIMARY KEY);",
        );
        let mut new = open(
            "new.db",
            "CREATE TABLE users (id INTEGER PRIMARY KEY, name TEXT, email TEXT); \
             CREATE UNIQUE INDEX users_email ON users (email); \
             CREATE TABLE orders (id INTEGER PRIMARY KEY, user_id INTEGER REFERENCES users (id));",
        );
        let changes = diff(&old.tables().unwrap(), &new.tables().unwrap());
        let sql = migration(&changes, Engine::Sqlite);
        let (_, e) = old.run(&sql, 10);
        assert!(e.is_none(), "{e:?}\n{sql}");
        assert!(diff(&old.tables().unwrap(), &new.tables().unwrap()).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
