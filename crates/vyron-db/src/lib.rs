//! Databases in VYRON (Database Studio): a SQLite file, a PostgreSQL
//! server or a MySQL / MariaDB server opened, its tables, views, columns, keys and indexes read, SQL
//! run and its rows brought back, the plan the database picks for a query,
//! and the statements that would change or lose data told apart before
//! they run.

pub mod admin;
pub mod audit;
pub mod diff;
pub mod tls;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// A value of a cell.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// No value.
    Null,
    /// A whole number.
    Int(i64),
    /// A number with a fraction.
    Real(f64),
    /// Text (PostgreSQL gives every value as text).
    Text(String),
    /// Bytes.
    Blob(Vec<u8>),
}

impl Value {
    /// The value as shown in a cell.
    pub fn shown(&self) -> String {
        match self {
            Value::Null => "NULL".to_owned(),
            Value::Int(n) => n.to_string(),
            Value::Real(x) => x.to_string(),
            Value::Text(s) => s.clone(),
            Value::Blob(b) => format!("<{} bytes>", b.len()),
        }
    }

    /// Whether it reads as a number (to align it on the right).
    pub fn numeric(&self) -> bool {
        match self {
            Value::Int(_) | Value::Real(_) => true,
            Value::Text(s) => !s.is_empty() && s.parse::<f64>().is_ok(),
            _ => false,
        }
    }

    /// The value written in SQL.
    pub fn literal(&self, engine: Engine) -> String {
        match self {
            Value::Null => "NULL".to_owned(),
            Value::Int(n) => n.to_string(),
            Value::Real(x) => x.to_string(),
            Value::Text(s) => format!("'{}'", s.replace('\'', "''")),
            Value::Blob(b) => {
                let hex: String = b.iter().map(|x| format!("{x:02x}")).collect();
                match engine {
                    Engine::Sqlite | Engine::Mysql => format!("X'{hex}'"),
                    Engine::Postgres => format!("'\\x{hex}'::bytea"),
                }
            }
        }
    }

    /// What a person typed in a cell: `NULL`, a number, or text.
    pub fn typed(text: &str, column_type: &str) -> Value {
        let ty = column_type.to_ascii_lowercase();
        if text == "NULL" {
            return Value::Null;
        }
        if ty.contains("int") {
            if let Ok(n) = text.trim().parse() {
                return Value::Int(n);
            }
        } else if (ty.contains("real") || ty.contains("float") || ty.contains("double"))
            && let Ok(x) = text.trim().parse()
        {
            return Value::Real(x);
        }
        Value::Text(text.to_owned())
    }

    /// The value as JSON.
    pub fn json(&self) -> serde_json::Value {
        match self {
            Value::Null => serde_json::Value::Null,
            Value::Int(n) => (*n).into(),
            Value::Real(x) => serde_json::Number::from_f64(*x)
                .map_or(serde_json::Value::Null, serde_json::Value::Number),
            Value::Text(s) => s.clone().into(),
            Value::Blob(b) => b
                .iter()
                .map(|x| format!("{x:02x}"))
                .collect::<String>()
                .into(),
        }
    }
}

/// Which database.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Engine {
    /// A SQLite file.
    Sqlite,
    /// A PostgreSQL server.
    Postgres,
    /// A MySQL or MariaDB server.
    Mysql,
}

impl Engine {
    /// Its name.
    pub fn name(self) -> &'static str {
        match self {
            Engine::Sqlite => "SQLite",
            Engine::Postgres => "PostgreSQL",
            Engine::Mysql => "MySQL",
        }
    }
}

/// Where a database is.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Source {
    /// A SQLite file.
    Sqlite(PathBuf),
    /// A PostgreSQL address: `postgres://user:pass@host:5432/name`.
    Postgres(String),
    /// A MySQL or MariaDB address: `mysql://user:pass@host:3306/name`.
    Mysql(String),
}

impl Source {
    /// Which database it is.
    pub fn engine(&self) -> Engine {
        match self {
            Source::Sqlite(_) => Engine::Sqlite,
            Source::Postgres(_) => Engine::Postgres,
            Source::Mysql(_) => Engine::Mysql,
        }
    }

    /// The file or the address, as typed.
    pub fn text(&self) -> String {
        match self {
            Source::Sqlite(p) => p.display().to_string(),
            Source::Postgres(u) | Source::Mysql(u) => u.clone(),
        }
    }

    /// What it is called, the password hidden.
    pub fn label(&self) -> String {
        match self {
            Source::Sqlite(p) => p.file_name().map_or_else(
                || p.display().to_string(),
                |n| n.to_string_lossy().into_owned(),
            ),
            Source::Postgres(url) | Source::Mysql(url) => masked(url),
        }
    }

    /// What a person typed: a `postgres://` address or a file.
    pub fn parse(text: &str) -> Option<Source> {
        let text = text.trim();
        if text.is_empty() {
            return None;
        }
        if text.starts_with("postgres://") || text.starts_with("postgresql://") {
            return Some(Source::Postgres(text.to_owned()));
        }
        if text.starts_with("mysql://") || text.starts_with("mariadb://") {
            return Some(Source::Mysql(text.to_owned()));
        }
        let path = text.strip_prefix("sqlite://").unwrap_or(text);
        Some(Source::Sqlite(PathBuf::from(path)))
    }
}

/// What stands for a password.
const DOTS: &str = "••••";

/// Where the passwords of an address are, each with its name: none for the
/// one before the `@`, that of its option for those after the `?`.
fn passwords(url: &str) -> Vec<(&str, std::ops::Range<usize>)> {
    let Some(start) = url.find("://").map(|at| at + 3) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    let query = url[start..].find('?').map_or(url.len(), |at| start + at);
    // One written as it is may hold any sign: the last `@` ends it. Better too
    // much hidden, when the name of the base has one, than too little.
    if let Some(end) = url[start..query].rfind('@').map(|at| start + at)
        && let Some(colon) = url[start..end].find(':')
    {
        found.push(("", start + colon + 1..end));
    }
    let mut from = query + 1;
    for option in url.get(from..).unwrap_or_default().split('&') {
        if let Some((name, value)) = option.split_once('=')
            && name.to_lowercase().ends_with("password")
        {
            let value_at = from + name.len() + 1;
            found.push((name, value_at..value_at + value.len()));
        }
        from += option.len() + 1;
    }
    found
}

/// An address with its passwords hidden.
pub fn masked(url: &str) -> String {
    let mut out = url.to_owned();
    for (_, one) in passwords(url).into_iter().rev() {
        out.replace_range(one, DOTS);
    }
    out
}

/// An address that was shown [`masked`], and perhaps changed since, with the
/// passwords of the `real` one put back where the dots still are.
pub fn unmasked(shown: &str, real: &str) -> String {
    let mut out = shown.to_owned();
    let known = passwords(real);
    for (name, one) in passwords(shown).into_iter().rev() {
        if shown[one.clone()] == *DOTS
            && let Some((_, password)) = known.iter().find(|(of, _)| *of == name)
        {
            out.replace_range(one, &real[password.clone()]);
        }
    }
    out
}

/// A column of a table.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Column {
    /// Its name.
    pub name: String,
    /// Its type, as declared.
    pub ty: String,
    /// Whether it may be NULL.
    pub nullable: bool,
    /// Whether it is (part of) the primary key.
    pub primary: bool,
    /// Its default value.
    pub default: Option<String>,
    /// The table and column it refers to (foreign key).
    pub refers: Option<(String, String)>,
}

/// An index of a table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Index {
    /// Its name.
    pub name: String,
    /// Its columns, in order.
    pub columns: Vec<String>,
    /// Whether two rows may not share its values.
    pub unique: bool,
}

/// A table or a view.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Table {
    /// Its name (with its schema when it is not `public`).
    pub name: String,
    /// Whether it is a view.
    pub view: bool,
    /// How many rows, exactly or as estimated.
    pub rows: Option<u64>,
    /// Its columns.
    pub columns: Vec<Column>,
    /// Its indexes.
    pub indexes: Vec<Index>,
}

impl Table {
    /// The columns of its primary key.
    pub fn key(&self) -> Vec<&Column> {
        self.columns.iter().filter(|c| c.primary).collect()
    }
}

/// What a statement gave back.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Rows {
    /// The statement.
    pub sql: String,
    /// The names of the columns.
    pub columns: Vec<String>,
    /// The rows.
    pub rows: Vec<Vec<Value>>,
    /// How many rows it changed, for a statement that changes them.
    pub affected: Option<u64>,
    /// How long it took.
    pub took: Duration,
    /// Whether there were more rows than kept.
    pub more: bool,
}

/// A step of the plan of a query.
#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    /// How deep in the plan.
    pub depth: usize,
    /// What the database does.
    pub detail: String,
    /// Whether it reads a whole table without an index.
    pub full_scan: bool,
    /// The table read whole, when it is.
    pub table: Option<String>,
}

/// What a statement could do to the data, from the least to the worst.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Risk {
    /// It changes rows or the schema.
    Writes,
    /// `ALTER TABLE` that changes the type of a column: what does not fit
    /// in the new one is lost.
    Converts,
    /// `UPDATE` or `DELETE` without `WHERE`: every row.
    Everything(String),
    /// `DROP` or `TRUNCATE`, of a table or of a part of it: data lost for
    /// good.
    Destroys(String),
}

/// Splits SQL into its statements, leaving alone the `;` in quotes and
/// comments.
pub fn statements(sql: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut chars = sql.chars().peekable();
    let mut quote: Option<char> = None;
    while let Some(c) = chars.next() {
        current.push(c);
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None => match c {
                '\'' | '"' | '`' => quote = Some(c),
                '-' if chars.peek() == Some(&'-') => {
                    for c in chars.by_ref() {
                        current.push(c);
                        if c == '\n' {
                            break;
                        }
                    }
                }
                '/' if chars.peek() == Some(&'*') => {
                    let mut last = ' ';
                    for c in chars.by_ref() {
                        current.push(c);
                        if last == '*' && c == '/' {
                            break;
                        }
                        last = c;
                    }
                }
                ';' => {
                    current.pop();
                    if has_code(&current) {
                        out.push(current.trim().to_owned());
                    }
                    current.clear();
                }
                _ => {}
            },
        }
    }
    if has_code(&current) {
        out.push(current.trim().to_owned());
    }
    out
}

/// The statement without its comments.
fn code(sql: &str) -> String {
    let mut out = String::new();
    for line in sql.lines() {
        let line = line.split("--").next().unwrap_or("");
        out.push_str(line);
        out.push(' ');
    }
    while let (Some(a), Some(b)) = (out.find("/*"), out.find("*/")) {
        if b < a {
            break;
        }
        out.replace_range(a..b + 2, " ");
    }
    out
}

fn has_code(sql: &str) -> bool {
    !code(sql).trim().is_empty()
}

/// The first word of a statement, upper case.
pub fn verb(sql: &str) -> String {
    code(sql)
        .split_whitespace()
        .next()
        .unwrap_or("")
        .trim_start_matches('(')
        .to_ascii_uppercase()
}

/// A piece of SQL.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    /// A word or a number, as written.
    Word(String),
    /// A name in quotes, without them.
    Name(String),
    /// A text.
    Text,
    /// Anything else, a character at a time.
    Mark(char),
}

impl Token {
    /// Whether it is this word of SQL.
    fn is(&self, word: &str) -> bool {
        matches!(self, Token::Word(w) if w.eq_ignore_ascii_case(word))
    }

    /// Whether it is one of these words of SQL.
    fn among(&self, words: &[&str]) -> bool {
        words.iter().any(|w| self.is(w))
    }
}

/// The pieces of a statement, without its spaces and comments. As `mysql`
/// reads it, `\` escapes a quote and `#` starts a comment.
fn tokens(sql: &str, mysql: bool) -> Vec<Token> {
    let mut out = Vec::new();
    let mut chars = sql.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            c if c.is_whitespace() => {}
            '-' if chars.peek() == Some(&'-') => {
                chars.by_ref().find(|c| *c == '\n');
            }
            '#' if mysql => {
                chars.by_ref().find(|c| *c == '\n');
            }
            '/' if chars.peek() == Some(&'*') => {
                chars.next();
                let mut last = ' ';
                for c in chars.by_ref() {
                    if last == '*' && c == '/' {
                        break;
                    }
                    last = c;
                }
            }
            '\'' | '"' | '`' | '[' => {
                let end = if c == '[' { ']' } else { c };
                let mut name = String::new();
                while let Some(n) = chars.next() {
                    if mysql && n == '\\' && matches!(c, '\'' | '"') {
                        name.extend(chars.next());
                        continue;
                    }
                    if n == end {
                        // A quote written twice is one of the name.
                        if end == ']' || chars.peek() != Some(&end) {
                            break;
                        }
                        chars.next();
                    }
                    name.push(n);
                }
                out.push(if c == '\'' {
                    Token::Text
                } else {
                    Token::Name(name)
                });
            }
            c if c.is_alphanumeric() || c == '_' => {
                let mut word = String::from(c);
                while let Some(n) = chars.next_if(|n| n.is_alphanumeric() || matches!(n, '_' | '$'))
                {
                    word.push(n);
                }
                out.push(Token::Word(word));
            }
            c => out.push(Token::Mark(c)),
        }
    }
    out
}

/// Whether a condition names a column, in quotes or not.
pub fn names(condition: &str, column: &str) -> bool {
    tokens(condition, false).iter().any(|t| match t {
        Token::Word(w) | Token::Name(w) => w.to_lowercase() == column.to_lowercase(),
        _ => false,
    })
}

/// What an `ALTER TABLE` loses, the worst of its actions; nothing for one
/// that keeps all the data, or for another statement.
fn alter_loses(sql: &str) -> Option<Risk> {
    // The engine is not known here: the worst of the two readings.
    let read = |mysql| table_loses(&tokens(sql, mysql));
    read(false).max(read(true))
}

/// What an `ALTER TABLE` loses, from its pieces.
fn table_loses(all: &[Token]) -> Option<Risk> {
    if !all.first()?.is("ALTER") {
        return None;
    }
    // `ALTER TABLE`, or with a word or two between (`FOREIGN`, `ONLINE`…).
    let table = all.iter().take(4).position(|t| t.is("TABLE"))?;
    let mut rest = all.get(table + 1..)?;
    let skip = |rest: &mut &[Token], words: &[&str]| {
        let found = rest.len() >= words.len() && rest.iter().zip(words).all(|(t, w)| t.is(w));
        if found {
            *rest = &rest[words.len()..];
        }
        found
    };
    // The name of the table, then its actions, between commas.
    skip(&mut rest, &["IF", "EXISTS"]);
    skip(&mut rest, &["ONLY"]);
    rest = rest.get(1..)?;
    while rest.first() == Some(&Token::Mark('.')) {
        rest = rest.get(2..)?;
    }
    if rest.first() == Some(&Token::Mark('*')) {
        rest = &rest[1..];
    }
    // MariaDB: how long to wait for the table.
    if skip(&mut rest, &["WAIT"]) {
        rest = rest.get(1..)?;
    } else {
        skip(&mut rest, &["NOWAIT"]);
    }
    let mut depth = 0;
    let actions = rest.split(|t| {
        match t {
            Token::Mark('(') => depth += 1,
            Token::Mark(')') => depth -= 1,
            _ => {}
        }
        depth == 0 && *t == Token::Mark(',')
    });
    actions.filter_map(action_loses).max()
}

/// What an action of an `ALTER TABLE` loses.
fn action_loses(action: &[Token]) -> Option<Risk> {
    let (first, mut rest) = action.split_first()?;
    if first.is("DROP") {
        // A key, an index, a constraint: no data. But a column may be
        // called `key`: then no name comes after.
        let named = rest
            .get(1)
            .is_some_and(|t| !t.among(&["CASCADE", "RESTRICT"]));
        let keeps = ["CONSTRAINT", "PRIMARY", "FOREIGN", "INDEX", "KEY", "CHECK"];
        return (!(named && rest[0].among(&keeps))).then(|| Risk::Destroys("DROP".into()));
    }
    // The rows of a partition, the file of a table.
    for verb in ["TRUNCATE", "DISCARD"] {
        if first.is(verb) {
            return Some(Risk::Destroys(verb.into()));
        }
    }
    // MySQL writes the whole column again, its type with it.
    if first.among(&["MODIFY", "CHANGE", "CONVERT"]) {
        return Some(Risk::Converts);
    }
    if first.is("ALTER") {
        if rest.first()?.is("COLUMN") {
            rest = &rest[1..];
        }
        // After the name of the column.
        let what = rest.get(1..)?;
        if what.first()?.is("TYPE") || (what[0].is("SET") && what.get(1)?.is("DATA")) {
            return Some(Risk::Converts);
        }
    }
    None
}

/// The statement that an `EXPLAIN` is about, and whether it is run for it:
/// `EXPLAIN ANALYZE DELETE …` deletes. MariaDB also writes it `ANALYZE …`.
fn explained(sql: &str) -> Option<(bool, &str)> {
    const OPTIONS: [&str; 6] = [
        "VERBOSE",
        "EXTENDED",
        "PARTITIONS",
        "QUERY",
        "PLAN",
        "FORMAT",
    ];
    const RUN: [&str; 7] = [
        "SELECT", "WITH", "INSERT", "UPDATE", "DELETE", "REPLACE", "MERGE",
    ];
    let mut rest = sql;
    let (mut asked, mut runs) = (false, false);
    loop {
        rest = rest.trim_start();
        if let Some(comment) = rest.strip_prefix("--") {
            rest = comment.split_once('\n').map_or("", |(_, after)| after);
            continue;
        }
        if let Some(comment) = rest.strip_prefix("/*") {
            rest = comment.split_once("*/").map_or("", |(_, after)| after);
            continue;
        }
        let end = rest
            .find(|c: char| !c.is_alphanumeric() && c != '_')
            .unwrap_or(rest.len());
        let word = rest[..end].to_ascii_uppercase();
        match word.as_str() {
            "EXPLAIN" | "DESCRIBE" | "DESC" if !asked => asked = true,
            "ANALYZE" | "ANALYSE" if !runs => runs = true,
            w if (asked || runs) && OPTIONS.contains(&w) => {}
            // `(ANALYZE, BUFFERS)`, not a query in parentheses.
            "" if asked && rest.starts_with('(') => {
                let (options, after) = rest.split_once(')')?;
                let options = options.to_ascii_uppercase();
                if RUN.iter().any(|w| options[1..].trim_start().starts_with(w)) {
                    return Some((runs, rest));
                }
                runs |= options.contains("ANALYZE") || options.contains("ANALYSE");
                rest = after;
                continue;
            }
            // `FORMAT=JSON`.
            "" if (asked || runs) && rest.starts_with('=') => {
                let value = rest[1..].trim_start();
                rest = value.split_once(char::is_whitespace)?.1;
                continue;
            }
            // `ANALYZE TABLE t` explains nothing.
            w if asked || (runs && RUN.contains(&w)) => return Some((runs, rest)),
            _ => return None,
        }
        rest = &rest[end..];
    }
}

/// What a statement could do to the data, if anything.
pub fn risk(sql: &str) -> Option<Risk> {
    if let Some((runs, statement)) = explained(sql) {
        return if runs { risk(statement) } else { None };
    }
    let text = code(sql).to_ascii_uppercase();
    let words: Vec<&str> = text.split_whitespace().collect();
    let first = *words.first()?;
    let has = |w: &str| words.contains(&w);
    // `WITH … DELETE`: what matters is the statement after the `WITH`.
    let main = if first == "WITH" {
        *words
            .iter()
            .find(|w| matches!(**w, "UPDATE" | "DELETE" | "INSERT" | "MERGE"))?
    } else {
        first
    };
    match main {
        "SELECT" | "EXPLAIN" | "PRAGMA" | "SHOW" | "VALUES" | "TABLE" => None,
        "DROP" | "TRUNCATE" => Some(Risk::Destroys(main.to_owned())),
        "DELETE" | "UPDATE" if !has("WHERE") => Some(Risk::Everything(main.to_owned())),
        "ALTER" => Some(alter_loses(sql).unwrap_or(Risk::Writes)),
        _ => Some(Risk::Writes),
    }
}

/// A name written so that SQL takes it as is.
pub fn ident(name: &str) -> String {
    match name.split_once('.') {
        // A schema and a table.
        Some((schema, table)) if !name.contains('"') => {
            format!("{}.{}", ident(schema), ident(table))
        }
        _ => format!("\"{}\"", name.replace('"', "\"\"")),
    }
}

/// Whether a filter is one condition: what follows a `;` would run as a
/// statement of its own.
pub fn one_condition(filter: &str) -> bool {
    // Something after the filter, on its line and on the next, for a `;` at
    // its end to count and a comment not to.
    statements(&format!("{filter}\n1")).len() < 2
}

/// A filter that leaves alone what is written after it: SQLite lets a
/// `/* …` without its end go on to the end of the query, page limit
/// included.
fn ended(filter: &str) -> String {
    let filter = filter.trim();
    let ends = |end: &str| statements(&format!("{filter}{end}\n;1")).len() > 1;
    if !ends("") && ends(" */") {
        format!("{filter} */")
    } else {
        filter.to_owned()
    }
}

/// The query of a page of a table.
pub fn page_sql(
    table: &str,
    filter: &str,
    order: Option<(&str, bool)>,
    offset: usize,
    limit: usize,
) -> String {
    let mut sql = format!("SELECT * FROM {}", ident(table));
    if !filter.trim().is_empty() {
        sql.push_str(&format!(" WHERE {}", ended(filter)));
        // On a line of its own, what follows is not in the comment the
        // filter may end with (`#` in MySQL).
        if filter.contains("--") || filter.contains('#') {
            sql.push('\n');
        }
    }
    if let Some((column, up)) = order {
        sql.push_str(&format!(
            " ORDER BY {} {}",
            ident(column),
            if up { "ASC" } else { "DESC" }
        ));
    }
    sql.push_str(&format!(" LIMIT {limit} OFFSET {offset}"));
    sql
}

/// The most rows counted under a filter: beyond, there are “more than”.
pub const COUNTED: usize = 10_000;

/// The query of how many rows of a table match a filter, those after the
/// first [`COUNTED`] not looked for: at most one more than that is said.
pub fn count_sql(table: &str, filter: &str) -> String {
    // On a line of its own, the filter may end with a comment.
    format!(
        "SELECT count(*) FROM (SELECT 1 FROM {} WHERE {}\nLIMIT {}) AS matching",
        ident(table),
        ended(filter),
        COUNTED + 1
    )
}

/// The statement that sets the cells of one row, the row found by its key.
pub fn update_sql(
    engine: Engine,
    table: &str,
    set: &[(String, Value)],
    key: &[(String, Value)],
) -> String {
    let set: Vec<String> = set
        .iter()
        .map(|(c, v)| format!("{} = {}", ident(c), v.literal(engine)))
        .collect();
    let at: Vec<String> = key
        .iter()
        .map(|(c, v)| match v {
            Value::Null => format!("{} IS NULL", ident(c)),
            v => format!("{} = {}", ident(c), v.literal(engine)),
        })
        .collect();
    format!(
        "UPDATE {} SET {} WHERE {}",
        ident(table),
        set.join(", "),
        at.join(" AND ")
    )
}

/// The statement that deletes one row, found by its key.
pub fn delete_sql(engine: Engine, table: &str, key: &[(String, Value)]) -> String {
    let at: Vec<String> = key
        .iter()
        .map(|(c, v)| format!("{} = {}", ident(c), v.literal(engine)))
        .collect();
    format!("DELETE FROM {} WHERE {}", ident(table), at.join(" AND "))
}

/// The rows as CSV.
pub fn csv(rows: &Rows) -> String {
    let cell = |s: String| {
        if s.contains([',', '"', '\n', '\r']) {
            format!("\"{}\"", s.replace('"', "\"\""))
        } else {
            s
        }
    };
    let mut out = rows
        .columns
        .iter()
        .map(|c| cell(c.clone()))
        .collect::<Vec<_>>()
        .join(",");
    out.push('\n');
    for r in &rows.rows {
        let line: Vec<String> = r
            .iter()
            .map(|v| match v {
                Value::Null => String::new(),
                v => cell(v.shown()),
            })
            .collect();
        out.push_str(&line.join(","));
        out.push('\n');
    }
    out
}

/// The rows as a JSON array of objects.
pub fn json(rows: &Rows) -> String {
    let list: Vec<serde_json::Value> = rows
        .rows
        .iter()
        .map(|r| {
            let map: serde_json::Map<String, serde_json::Value> = rows
                .columns
                .iter()
                .zip(r)
                .map(|(c, v)| (c.clone(), v.json()))
                .collect();
            serde_json::Value::Object(map)
        })
        .collect();
    serde_json::to_string_pretty(&list).unwrap_or_default()
}

/// The rows as `INSERT` statements into `table`.
pub fn inserts(rows: &Rows, table: &str, engine: Engine) -> String {
    let columns: Vec<String> = rows.columns.iter().map(|c| ident(c)).collect();
    rows.rows
        .iter()
        .map(|r| {
            let values: Vec<String> = r.iter().map(|v| v.literal(engine)).collect();
            format!(
                "INSERT INTO {} ({}) VALUES ({});\n",
                ident(table),
                columns.join(", "),
                values.join(", ")
            )
        })
        .collect()
}

/// The schema as SQL, for a person or a model to read.
pub fn schema_text(tables: &[Table]) -> String {
    let mut out = String::new();
    for t in tables {
        out.push_str(if t.view { "VIEW " } else { "TABLE " });
        out.push_str(&t.name);
        out.push_str(" (\n");
        for c in &t.columns {
            out.push_str(&format!("  {} {}", c.name, c.ty));
            if c.primary {
                out.push_str(" PRIMARY KEY");
            }
            if !c.nullable {
                out.push_str(" NOT NULL");
            }
            if let Some((rt, rc)) = &c.refers {
                out.push_str(&format!(" REFERENCES {rt}({rc})"));
            }
            out.push('\n');
        }
        out.push_str(")\n");
        if let Some(n) = t.rows {
            out.push_str(&format!("-- about {n} rows\n"));
        }
    }
    out
}

/// An open database.
pub enum Conn {
    /// A SQLite file.
    Sqlite(rusqlite::Connection),
    /// A PostgreSQL server.
    Postgres(Box<postgres::Client>),
    /// A MySQL or MariaDB server.
    Mysql(Box<mysql::Conn>),
}

impl Conn {
    /// Opens a database; when `read_only`, nothing can be changed.
    pub fn open(source: &Source, read_only: bool) -> Result<Conn, String> {
        Conn::open_secured(source, read_only).map(|(c, _)| c)
    }

    /// Opens a database, and says how safe the connection to its server
    /// is (nothing for a file). The connection is encrypted whenever the
    /// server can, and its certificate checked whenever it can be; the
    /// address asks for more or less with `sslmode` and `sslrootcert`.
    pub fn open_secured(
        source: &Source,
        read_only: bool,
    ) -> Result<(Conn, Option<tls::Security>), String> {
        match source {
            Source::Sqlite(path) => {
                use rusqlite::OpenFlags;
                let flags = if read_only {
                    OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX
                } else {
                    OpenFlags::SQLITE_OPEN_READ_WRITE
                        | OpenFlags::SQLITE_OPEN_CREATE
                        | OpenFlags::SQLITE_OPEN_NO_MUTEX
                };
                let c = rusqlite::Connection::open_with_flags(path, flags)
                    .map_err(|e| e.to_string())?;
                c.busy_timeout(Duration::from_secs(3))
                    .map_err(|e| e.to_string())?;
                let _ = c.execute_batch("PRAGMA foreign_keys = ON");
                Ok((Conn::Sqlite(c), None))
            }
            Source::Postgres(url) => {
                let (mut client, security) = postgres_open(url)?;
                if read_only {
                    client
                        .batch_execute("SET SESSION CHARACTERISTICS AS TRANSACTION READ ONLY")
                        .map_err(|e| pg_error(&e))?;
                }
                Ok((Conn::Postgres(Box::new(client)), Some(security)))
            }
            Source::Mysql(url) => {
                use mysql::prelude::Queryable;
                let (mut c, security) = mysql_open(url)?;
                // Quotes as in standard SQL, so that the statements written
                // here work on every engine.
                c.query_drop(
                    "SET SESSION sql_mode = TRIM(BOTH ',' FROM \
                     CONCAT(@@SESSION.sql_mode, ',ANSI_QUOTES,NO_BACKSLASH_ESCAPES'))",
                )
                .map_err(|e| mysql_error(&e))?;
                // Row counts as they are now, not as cached a day ago
                // (MySQL; MariaDB does not know this setting).
                let _ = c.query_drop("SET SESSION information_schema_stats_expiry = 0");
                if read_only {
                    c.query_drop("SET SESSION TRANSACTION READ ONLY")
                        .map_err(|e| mysql_error(&e))?;
                }
                Ok((Conn::Mysql(Box::new(c)), Some(security)))
            }
        }
    }

    /// Which database it is.
    pub fn engine(&self) -> Engine {
        match self {
            Conn::Sqlite(_) => Engine::Sqlite,
            Conn::Postgres(_) => Engine::Postgres,
            Conn::Mysql(_) => Engine::Mysql,
        }
    }

    /// Its tables and views, with their columns, keys and indexes.
    pub fn tables(&mut self) -> Result<Vec<Table>, String> {
        match self {
            Conn::Sqlite(c) => sqlite_tables(c).map_err(|e| e.to_string()),
            Conn::Postgres(c) => postgres_tables(c).map_err(|e| e.to_string()),
            Conn::Mysql(c) => mysql_tables(c),
        }
    }

    /// Runs SQL, statement after statement, keeping at most `limit` rows
    /// of each. Stops at the first that fails, giving back the error and
    /// what ran before it.
    pub fn run(&mut self, sql: &str, limit: usize) -> (Vec<Rows>, Option<String>) {
        let mut out = Vec::new();
        for statement in statements(sql) {
            let start = Instant::now();
            let result = match self {
                Conn::Sqlite(c) => sqlite_run(c, &statement, limit),
                Conn::Postgres(c) => postgres_run(c, &statement, limit),
                Conn::Mysql(c) => mysql_run(c, &statement, limit),
            };
            match result {
                Ok(mut rows) => {
                    rows.took = start.elapsed();
                    rows.sql = statement;
                    out.push(rows);
                }
                Err(e) => return (out, Some(e)),
            }
        }
        (out, None)
    }

    /// Runs statements all together or not at all; how many rows they
    /// changed.
    pub fn apply(&mut self, list: &[String]) -> Result<u64, String> {
        let (_, error) = self.run("BEGIN", 1);
        if let Some(e) = error {
            return Err(e);
        }
        let mut changed = 0;
        for sql in list {
            let (done, error) = self.run(sql, 1);
            if let Some(e) = error {
                let _ = self.run("ROLLBACK", 1);
                return Err(format!("{sql}: {e}"));
            }
            changed += done.iter().filter_map(|r| r.affected).sum::<u64>();
        }
        let (_, error) = self.run("COMMIT", 1);
        match error {
            Some(e) => {
                let _ = self.run("ROLLBACK", 1);
                Err(e)
            }
            None => Ok(changed),
        }
    }

    /// The plan the database picks for a query.
    pub fn plan(&mut self, sql: &str) -> Result<Vec<Step>, String> {
        let sql = statements(sql).into_iter().next().unwrap_or_default();
        // Already an `EXPLAIN`, that might run it: its statement alone.
        let sql = explained(&sql).map_or(sql.as_str(), |(_, statement)| statement);
        match self {
            Conn::Sqlite(c) => {
                let mut st = c
                    .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
                    .map_err(|e| e.to_string())?;
                let rows = st
                    .query_map([], |r| {
                        Ok((
                            r.get::<_, i64>(0)?,
                            r.get::<_, i64>(1)?,
                            r.get::<_, String>(3)?,
                        ))
                    })
                    .map_err(|e| e.to_string())?;
                let mut found = Vec::new();
                for r in rows {
                    found.push(r.map_err(|e| e.to_string())?);
                }
                Ok(sqlite_plan(&found))
            }
            Conn::Postgres(c) => {
                let mut text = String::new();
                for m in c
                    .simple_query(&format!("EXPLAIN {sql}"))
                    .map_err(|e| e.to_string())?
                {
                    if let postgres::SimpleQueryMessage::Row(r) = m {
                        text.push_str(r.get(0).unwrap_or(""));
                        text.push('\n');
                    }
                }
                Ok(postgres_plan(&text))
            }
            // The plan as a table, asked by name: the newest MySQL draws
            // a tree when not told; MariaDB only knows the table.
            Conn::Mysql(c) => {
                Ok(mysql_plan(
                    &match mysql_run(c, &format!("EXPLAIN FORMAT=TRADITIONAL {sql}"), 200) {
                        Ok(rows) => rows,
                        Err(_) => mysql_run(c, &format!("EXPLAIN {sql}"), 200)?,
                    },
                ))
            }
        }
    }
}

/// The steps of a SQLite plan: (id, parent, detail).
pub fn sqlite_plan(found: &[(i64, i64, String)]) -> Vec<Step> {
    let depth_of = |mut parent: i64| {
        let mut depth = 0;
        while parent != 0 && depth < 64 {
            depth += 1;
            parent = found
                .iter()
                .find(|(id, ..)| *id == parent)
                .map_or(0, |(_, p, _)| *p);
        }
        depth
    };
    found
        .iter()
        .map(|(_, parent, detail)| {
            // "SCAN users" reads every row; "SEARCH users USING INDEX" does not.
            let full_scan = detail.starts_with("SCAN ")
                && !detail.contains("USING COVERING INDEX")
                && !detail.contains("USING INDEX");
            let table = full_scan.then(|| {
                detail
                    .trim_start_matches("SCAN ")
                    .split_whitespace()
                    .next()
                    .unwrap_or("")
                    .trim_start_matches("TABLE ")
                    .to_owned()
            });
            Step {
                depth: depth_of(*parent),
                detail: detail.clone(),
                full_scan,
                table: table.filter(|t| !t.is_empty() && t != "TABLE"),
            }
        })
        .collect()
}

/// The steps of a PostgreSQL plan, read from `EXPLAIN` text.
pub fn postgres_plan(text: &str) -> Vec<Step> {
    let mut out = Vec::new();
    for line in text.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let indent = line.len() - line.trim_start().len();
        let detail = line.trim().trim_start_matches("->").trim().to_owned();
        // Lines that only add a detail to the step above ("Filter: …").
        let note = !line.contains("->") && indent > 0;
        let depth = if note { indent / 6 + 1 } else { indent / 6 };
        let full_scan = detail.starts_with("Seq Scan on ");
        let table = full_scan.then(|| {
            detail
                .trim_start_matches("Seq Scan on ")
                .split_whitespace()
                .next()
                .unwrap_or("")
                .to_owned()
        });
        out.push(Step {
            depth,
            detail,
            full_scan,
            table,
        });
    }
    out
}

fn sqlite_value(v: rusqlite::types::ValueRef<'_>) -> Value {
    use rusqlite::types::ValueRef;
    match v {
        ValueRef::Null => Value::Null,
        ValueRef::Integer(n) => Value::Int(n),
        ValueRef::Real(x) => Value::Real(x),
        ValueRef::Text(t) => Value::Text(String::from_utf8_lossy(t).into_owned()),
        ValueRef::Blob(b) => Value::Blob(b.to_vec()),
    }
}

fn sqlite_run(c: &rusqlite::Connection, sql: &str, limit: usize) -> Result<Rows, String> {
    let mut st = c.prepare(sql).map_err(|e| e.to_string())?;
    let columns: Vec<String> = st.column_names().map(str::to_owned).collect();
    if columns.is_empty() {
        let before = c.total_changes();
        let n = st.execute([]).map_err(|e| e.to_string())?;
        // SQLite keeps the count of the last statement that changed rows:
        // one that changes none (`CREATE TABLE`) would show it again.
        let changed = c.total_changes() != before;
        return Ok(Rows {
            affected: Some(if changed { n as u64 } else { 0 }),
            ..Rows::default()
        });
    }
    let width = columns.len();
    let mut rows = Vec::new();
    let mut more = false;
    let mut q = st.query([]).map_err(|e| e.to_string())?;
    while let Some(r) = q.next().map_err(|e| e.to_string())? {
        if rows.len() >= limit {
            more = true;
            break;
        }
        let mut row = Vec::with_capacity(width);
        for i in 0..width {
            row.push(sqlite_value(r.get_ref(i).map_err(|e| e.to_string())?));
        }
        rows.push(row);
    }
    Ok(Rows {
        columns,
        rows,
        more,
        ..Rows::default()
    })
}

fn sqlite_tables(c: &rusqlite::Connection) -> rusqlite::Result<Vec<Table>> {
    let mut st = c.prepare(
        "SELECT name, type FROM sqlite_master WHERE type IN ('table','view') \
         AND name NOT LIKE 'sqlite_%' ORDER BY type, name",
    )?;
    let names: Vec<(String, String)> = st
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    let mut out = Vec::new();
    for (name, kind) in names {
        let mut columns: Vec<Column> = c
            .prepare("SELECT name, type, \"notnull\", dflt_value, pk FROM pragma_table_info(?1)")?
            .query_map([&name], |r| {
                Ok(Column {
                    name: r.get(0)?,
                    ty: r.get(1)?,
                    nullable: r.get::<_, i64>(2)? == 0,
                    default: r.get(3)?,
                    primary: r.get::<_, i64>(4)? > 0,
                    refers: None,
                })
            })?
            .collect::<Result<_, _>>()?;
        // Without a column named, a key refers to the primary key of the
        // other table, column by column.
        let keys: Vec<(String, String, String)> = c
            .prepare(
                "SELECT k.\"from\", k.\"table\", COALESCE(k.\"to\", \
                 (SELECT p.name FROM pragma_table_info(k.\"table\") p WHERE p.pk = k.seq + 1)) \
                 FROM pragma_foreign_key_list(?1) k",
            )?
            .query_map([&name], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get::<_, Option<String>>(2)?.unwrap_or_default(),
                ))
            })?
            .collect::<Result<_, _>>()?;
        for (from, table, to) in keys {
            if let Some(col) = columns.iter_mut().find(|c| c.name == from) {
                // The other table is not there, or has no primary key.
                let to = if to.is_empty() {
                    "rowid".to_owned()
                } else {
                    to
                };
                col.refers = Some((table, to));
            }
        }
        let index_names: Vec<(String, bool)> = c
            .prepare("SELECT name, \"unique\" FROM pragma_index_list(?1)")?
            .query_map([&name], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? == 1)))?
            .collect::<Result<_, _>>()?;
        let mut indexes = Vec::new();
        for (index, unique) in index_names {
            let cols: Vec<String> = c
                .prepare("SELECT name FROM pragma_index_info(?1) ORDER BY seqno")?
                .query_map([&index], |r| r.get::<_, Option<String>>(0))?
                .filter_map(|r| r.ok().flatten())
                .collect();
            indexes.push(Index {
                name: index,
                columns: cols,
                unique,
            });
        }
        let rows = c
            .query_row(&format!("SELECT COUNT(*) FROM {}", ident(&name)), [], |r| {
                r.get::<_, i64>(0)
            })
            .ok()
            .map(|n| n.max(0) as u64);
        out.push(Table {
            name,
            view: kind == "view",
            rows,
            columns,
            indexes,
        });
    }
    Ok(out)
}

fn postgres_run(c: &mut postgres::Client, sql: &str, limit: usize) -> Result<Rows, String> {
    use postgres::SimpleQueryMessage as M;
    use postgres::types::Type;
    // The rows come as text; what kind each column is (a number, bytes)
    // is asked first, for the statements that give rows.
    let kinds: Vec<Type> = if matches!(verb(sql).as_str(), "SELECT" | "WITH" | "TABLE" | "VALUES") {
        c.prepare(sql)
            .map(|st| st.columns().iter().map(|c| c.type_().clone()).collect())
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let messages = c.simple_query(sql).map_err(|e| pg_error(&e))?;
    let mut out = Rows::default();
    for m in messages {
        match m {
            M::RowDescription(cols) => {
                out.columns = cols.iter().map(|c| c.name().to_owned()).collect();
            }
            M::Row(r) => {
                if out.columns.is_empty() {
                    out.columns = r.columns().iter().map(|c| c.name().to_owned()).collect();
                }
                if out.rows.len() >= limit {
                    out.more = true;
                    continue;
                }
                let row = (0..r.len())
                    .map(|i| match r.get(i) {
                        Some(s) => postgres_value(s, kinds.get(i)),
                        None => Value::Null,
                    })
                    .collect();
                out.rows.push(row);
            }
            M::CommandComplete(n) if out.columns.is_empty() => out.affected = Some(n),
            _ => {}
        }
    }
    Ok(out)
}

/// A PostgreSQL value, sent as text, as a cell: whole numbers, decimal
/// numbers and bytes (`\x…`) as what they are, the rest as text.
fn postgres_value(text: &str, kind: Option<&postgres::types::Type>) -> Value {
    use postgres::types::Type;
    let as_text = || Value::Text(text.to_owned());
    match kind {
        Some(t) if [Type::INT2, Type::INT4, Type::INT8, Type::OID].contains(t) => {
            text.parse().map_or_else(|_| as_text(), Value::Int)
        }
        Some(t) if [Type::FLOAT4, Type::FLOAT8].contains(t) => match text.parse::<f64>() {
            Ok(x) if x.is_finite() => Value::Real(x),
            _ => as_text(),
        },
        Some(t) if *t == Type::BYTEA => text
            .strip_prefix("\\x")
            .filter(|hex| hex.len() % 2 == 0)
            .and_then(|hex| {
                (0..hex.len())
                    .step_by(2)
                    .map(|i| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok())
                    .collect::<Option<Vec<u8>>>()
            })
            .map_or_else(as_text, Value::Blob),
        _ => as_text(),
    }
}

/// Connects to a PostgreSQL server: encrypted when the server can, its
/// certificate checked when it can be, unless the address asks otherwise.
fn postgres_open(url: &str) -> Result<(postgres::Client, tls::Security), String> {
    use postgres::config::SslMode;
    use tls::Mode;
    use tokio_postgres_rustls::MakeRustlsConnect;
    let (url, options) = tls::options(url);
    let mut config: postgres::Config = url.parse().map_err(|e: postgres::Error| e.to_string())?;
    config.connect_timeout(Duration::from_secs(5));
    config.application_name("VYRON");
    let mut checked = false;
    let mut client = if options.mode == Mode::Disable {
        config.ssl_mode(SslMode::Disable);
        config.connect(postgres::NoTls).map_err(|e| pg_error(&e))?
    } else {
        tls::prepare();
        config.ssl_mode(if options.mode == Mode::Prefer {
            SslMode::Prefer
        } else {
            SslMode::Require
        });
        let strict = MakeRustlsConnect::new(tls::verified(options.root.as_deref())?);
        match config.connect(strict) {
            Ok(c) => {
                checked = true;
                c
            }
            // The certificate cannot be checked (self-signed, a private
            // authority): encrypted all the same, and said so.
            Err(e) if options.mode != Mode::Verify && e.to_string().contains("TLS handshake") => {
                config
                    .connect(MakeRustlsConnect::new(tls::unverified()?))
                    .map_err(|e| pg_error(&e))?
            }
            Err(e) if options.by_default && e.to_string().to_lowercase().contains("tls") => {
                return Err(format!("{} ({})", pg_error(&e), tls::UNCHECKED_HINT));
            }
            Err(e) => return Err(pg_error(&e)),
        }
    };
    // What the server says of this very connection.
    let encrypted = client
        .query_opt(
            "SELECT ssl FROM pg_stat_ssl WHERE pid = pg_backend_pid()",
            &[],
        )
        .ok()
        .flatten()
        .and_then(|row| row.try_get::<_, bool>(0).ok())
        .unwrap_or(matches!(options.mode, Mode::Require | Mode::Verify));
    let security = match (encrypted, checked) {
        (false, _) => tls::Security::Plain,
        (true, false) => tls::Security::Encrypted,
        (true, true) => tls::Security::Verified,
    };
    Ok((client, security))
}

/// Whether another way to connect to a MySQL server is worth trying: not
/// when the server answered (a wrong password stays wrong) or cannot be
/// reached at all.
fn mysql_retry(e: &mysql::Error) -> bool {
    use std::io::ErrorKind as K;
    match e {
        mysql::Error::MySqlError(_)
        | mysql::Error::UrlError(_)
        | mysql::Error::DriverError(
            mysql::DriverError::ConnectTimeout | mysql::DriverError::CouldNotConnect(_),
        ) => false,
        mysql::Error::IoError(io) => !matches!(
            io.kind(),
            K::ConnectionRefused
                | K::TimedOut
                | K::NotFound
                | K::AddrNotAvailable
                | K::HostUnreachable
                | K::NetworkUnreachable
        ),
        _ => true,
    }
}

/// Connects to a MySQL or MariaDB server: encrypted when the server can,
/// its certificate checked when it can be, unless the address asks
/// otherwise.
fn mysql_open(url: &str) -> Result<(mysql::Conn, tls::Security), String> {
    use mysql::prelude::Queryable;
    use tls::Mode;
    let url = url.replacen("mariadb://", "mysql://", 1);
    let (url, options) = tls::options(&url);
    let opts = mysql::Opts::from_url(&url).map_err(|e| e.to_string())?;
    let base = || {
        mysql::OptsBuilder::from_opts(opts.clone())
            .tcp_connect_timeout(Some(Duration::from_secs(5)))
    };
    let plain = || mysql::Conn::new(base()).map_err(|e| mysql_error(&e));
    let secure = |check: bool| {
        let mut ssl = mysql::SslOpts::default();
        if let Some(root) = &options.root {
            ssl = ssl.with_root_cert_path(Some(root.clone()));
        }
        if !check {
            ssl = ssl
                .with_danger_accept_invalid_certs(true)
                .with_danger_skip_domain_validation(true);
        }
        mysql::Conn::new(base().ssl_opts(Some(ssl)).prefer_socket(false))
    };
    let no_tls = |e: &mysql::Error| {
        matches!(
            e,
            mysql::Error::DriverError(mysql::DriverError::TlsNotSupported)
        )
    };
    let mut checked = false;
    let mut conn = if options.mode == Mode::Disable {
        plain()?
    } else {
        tls::prepare();
        match secure(true) {
            Ok(c) => {
                checked = true;
                c
            }
            Err(e) if options.by_default && mysql_retry(&e) => {
                return Err(format!("{} ({})", mysql_error(&e), tls::UNCHECKED_HINT));
            }
            Err(e) if options.mode == Mode::Verify || !mysql_retry(&e) => {
                return Err(mysql_error(&e));
            }
            Err(e) if no_tls(&e) => {
                if options.mode == Mode::Require {
                    return Err(mysql_error(&e));
                }
                plain()?
            }
            // The certificate cannot be checked (self-signed, a private
            // authority): encrypted all the same, and said so.
            Err(_) => match secure(false) {
                Ok(c) => c,
                Err(e) if options.mode == Mode::Require || !mysql_retry(&e) => {
                    return Err(mysql_error(&e));
                }
                Err(_) => plain()?,
            },
        }
    };
    // What the server says of this very connection.
    let cipher: Option<(String, String)> = conn
        .query_first("SHOW SESSION STATUS LIKE 'Ssl_cipher'")
        .unwrap_or(None);
    let encrypted = cipher.is_some_and(|(_, cipher)| !cipher.is_empty());
    let security = match (encrypted, checked) {
        (false, _) => tls::Security::Plain,
        (true, false) => tls::Security::Encrypted,
        (true, true) => tls::Security::Verified,
    };
    Ok((conn, security))
}

/// A PostgreSQL error with what the server said.
fn pg_error(e: &postgres::Error) -> String {
    match e.as_db_error() {
        Some(db) => match db.hint() {
            Some(hint) => format!("{} ({hint})", db.message()),
            None => db.message().to_owned(),
        },
        None => e.to_string(),
    }
}

fn postgres_tables(c: &mut postgres::Client) -> Result<Vec<Table>, postgres::Error> {
    let shown = |schema: &str, name: &str| {
        if schema == "public" {
            name.to_owned()
        } else {
            format!("{schema}.{name}")
        }
    };
    let mut out: Vec<Table> = Vec::new();
    for r in c.query(
        "SELECT t.table_schema, t.table_name, t.table_type, \
         COALESCE(cl.reltuples, -1)::float8 \
         FROM information_schema.tables t \
         LEFT JOIN pg_namespace n ON n.nspname = t.table_schema \
         LEFT JOIN pg_class cl ON cl.relname = t.table_name AND cl.relnamespace = n.oid \
         WHERE t.table_schema NOT IN ('pg_catalog', 'information_schema') \
         ORDER BY t.table_type, t.table_schema, t.table_name",
        &[],
    )? {
        let schema: String = r.get(0);
        let name: String = r.get(1);
        let kind: String = r.get(2);
        let estimate: f64 = r.get(3);
        out.push(Table {
            name: shown(&schema, &name),
            view: kind == "VIEW",
            rows: (estimate >= 0.0).then_some(estimate as u64),
            ..Table::default()
        });
    }
    for r in c.query(
        "SELECT table_schema, table_name, column_name, data_type, is_nullable, column_default \
         FROM information_schema.columns \
         WHERE table_schema NOT IN ('pg_catalog', 'information_schema') \
         ORDER BY table_schema, table_name, ordinal_position",
        &[],
    )? {
        let table = shown(&r.get::<_, String>(0), &r.get::<_, String>(1));
        if let Some(t) = out.iter_mut().find(|t| t.name == table) {
            t.columns.push(Column {
                name: r.get(2),
                ty: r.get(3),
                nullable: r.get::<_, String>(4) == "YES",
                default: r.get(5),
                primary: false,
                refers: None,
            });
        }
    }
    for r in c.query(
        "SELECT tc.table_schema, tc.table_name, kcu.column_name, tc.constraint_type, \
         ccu.table_schema, ccu.table_name, ccu.column_name \
         FROM information_schema.table_constraints tc \
         JOIN information_schema.key_column_usage kcu \
           ON tc.constraint_name = kcu.constraint_name AND tc.table_schema = kcu.table_schema \
         LEFT JOIN information_schema.constraint_column_usage ccu \
           ON tc.constraint_type = 'FOREIGN KEY' AND ccu.constraint_name = tc.constraint_name \
         WHERE tc.constraint_type IN ('PRIMARY KEY', 'FOREIGN KEY')",
        &[],
    )? {
        let table = shown(&r.get::<_, String>(0), &r.get::<_, String>(1));
        let column: String = r.get(2);
        let kind: String = r.get(3);
        let Some(col) = out
            .iter_mut()
            .find(|t| t.name == table)
            .and_then(|t| t.columns.iter_mut().find(|c| c.name == column))
        else {
            continue;
        };
        if kind == "PRIMARY KEY" {
            col.primary = true;
        } else if let (Some(s), Some(t), Some(c)) = (
            r.get::<_, Option<String>>(4),
            r.get::<_, Option<String>>(5),
            r.get::<_, Option<String>>(6),
        ) {
            col.refers = Some((shown(&s, &t), c));
        }
    }
    for r in c.query(
        "SELECT schemaname, tablename, indexname, indexdef FROM pg_indexes \
         WHERE schemaname NOT IN ('pg_catalog', 'information_schema')",
        &[],
    )? {
        let table = shown(&r.get::<_, String>(0), &r.get::<_, String>(1));
        let def: String = r.get(3);
        if let Some(t) = out.iter_mut().find(|t| t.name == table) {
            t.indexes.push(Index {
                name: r.get(2),
                columns: index_columns(&def),
                unique: def.starts_with("CREATE UNIQUE"),
            });
        }
    }
    Ok(out)
}

/// The columns of `CREATE INDEX … ON t USING btree (a, b)`.
pub fn index_columns(def: &str) -> Vec<String> {
    let Some(start) = def.rfind('(') else {
        return Vec::new();
    };
    def[start + 1..]
        .trim_end_matches(')')
        .split(',')
        .map(|s| s.trim().trim_matches('"').to_owned())
        .filter(|s| !s.is_empty())
        .collect()
}

/// The most files looked at when looking for the databases of a project.
pub const MAX_LOOKED: usize = 20_000;

/// A search for the databases of a project, seen from another thread.
#[derive(Debug, Default)]
pub struct Search {
    /// The files looked at so far.
    pub looked: AtomicUsize,
    /// Set to stop the search.
    pub cancel: AtomicBool,
}

/// What a search for databases found.
#[derive(Debug, Default)]
pub struct Found {
    /// The databases, and the file each was found in, relative to the root.
    pub databases: Vec<(Source, PathBuf)>,
    /// Whether the search stopped at the limit before the end.
    pub cut: bool,
}

/// The databases of a project: its SQLite files and the PostgreSQL
/// addresses of its `.env` files.
pub fn find(root: &Path) -> Vec<(Source, PathBuf)> {
    find_in(root, &[], &Search::default(), MAX_LOOKED).databases
}

/// The databases of a project, the folders nearest the root first, without
/// the folders of `skip` (those Git ignores), looking at `limit` files at
/// most. `search` tells how far it is, and stops it.
pub fn find_in(root: &Path, skip: &[PathBuf], search: &Search, limit: usize) -> Found {
    let mut found = Found::default();
    let out = &mut found.databases;
    let mut todo = std::collections::VecDeque::from([(root.to_path_buf(), 0)]);
    let mut looked = 0;
    while let Some((dir, depth)) = todo.pop_front() {
        if search.cancel.load(Ordering::Relaxed) {
            break;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut entries: Vec<_> = entries.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            let name = e.file_name().to_string_lossy().into_owned();
            let path = e.path();
            let Ok(kind) = e.file_type() else { continue };
            if kind.is_dir() {
                let skipped = name.starts_with('.')
                    || matches!(
                        name.as_str(),
                        "node_modules" | "target" | "dist" | "build" | "vendor" | "venv"
                    )
                    || skip.contains(&path);
                if !skipped && depth < 4 {
                    todo.push_back((path, depth + 1));
                }
                continue;
            }
            if looked >= limit {
                found.cut = true;
                break;
            }
            looked += 1;
            search.looked.store(looked, Ordering::Relaxed);
            let rel = path.strip_prefix(root).unwrap_or(&path).to_path_buf();
            if name == ".env" || name.starts_with(".env.") {
                if let Ok(text) = std::fs::read_to_string(&path) {
                    for s in database_urls(&text) {
                        if !out.iter().any(|(o, _)| o == &s) {
                            out.push((s, rel.clone()));
                        }
                    }
                }
            } else if is_sqlite(&path) {
                out.push((Source::Sqlite(path), rel));
            }
        }
        if found.cut {
            break;
        }
    }
    found.databases.sort_by(|a, b| a.1.cmp(&b.1));
    found
}

/// The PostgreSQL addresses written in a `.env` file.
pub fn postgres_urls(text: &str) -> Vec<String> {
    text.lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .filter_map(|l| {
            l.split_once('=')
                .map(|(_, v)| v.trim().trim_matches(['"', '\'']))
        })
        .filter(|v| v.starts_with("postgres://") || v.starts_with("postgresql://"))
        .map(str::to_owned)
        .collect()
}

/// The PostgreSQL, MySQL and MariaDB addresses written in a `.env` file.
pub fn database_urls(text: &str) -> Vec<Source> {
    let mut out: Vec<Source> = postgres_urls(text)
        .into_iter()
        .map(Source::Postgres)
        .collect();
    out.extend(
        text.lines()
            .filter(|l| !l.trim_start().starts_with('#'))
            .filter_map(|l| {
                l.split_once('=')
                    .map(|(_, v)| v.trim().trim_matches(['"', '\'']))
            })
            .filter(|v| v.starts_with("mysql://") || v.starts_with("mariadb://"))
            .map(|v| Source::Mysql(v.to_owned())),
    );
    out
}

/// A MySQL value as a cell (the text protocol gives most of them as text).
fn mysql_value(v: mysql::Value) -> Value {
    use mysql::Value as M;
    match v {
        M::NULL => Value::Null,
        M::Bytes(b) => match String::from_utf8(b) {
            Ok(s) => Value::Text(s),
            Err(e) => Value::Blob(e.into_bytes()),
        },
        M::Int(n) => Value::Int(n),
        M::UInt(n) => i64::try_from(n).map_or_else(|_| Value::Text(n.to_string()), Value::Int),
        M::Float(x) => Value::Real(f64::from(x)),
        M::Double(x) => Value::Real(x),
        M::Date(y, mo, d, h, mi, s, us) => Value::Text(if (h, mi, s, us) == (0, 0, 0, 0) {
            format!("{y:04}-{mo:02}-{d:02}")
        } else {
            format!("{y:04}-{mo:02}-{d:02} {h:02}:{mi:02}:{s:02}")
        }),
        M::Time(negative, days, h, mi, s, _) => Value::Text(format!(
            "{}{:02}:{mi:02}:{s:02}",
            if negative { "-" } else { "" },
            u32::from(h) + days * 24
        )),
    }
}

/// A MySQL error with what the server said.
fn mysql_error(e: &mysql::Error) -> String {
    match e {
        mysql::Error::MySqlError(e) => e.message.clone(),
        e => e.to_string(),
    }
}

fn mysql_run(c: &mut mysql::Conn, sql: &str, limit: usize) -> Result<Rows, String> {
    use mysql::prelude::Queryable;
    let mut result = c.query_iter(sql).map_err(|e| mysql_error(&e))?;
    let mut out = Rows::default();
    if let Some(set) = result.iter() {
        let columns: Vec<String> = set
            .columns()
            .as_ref()
            .iter()
            .map(|c| c.name_str().into_owned())
            .collect();
        if columns.is_empty() {
            out.affected = Some(set.affected_rows());
        } else {
            out.columns = columns;
            for row in set {
                let row = row.map_err(|e| mysql_error(&e))?;
                if out.rows.len() >= limit {
                    out.more = true;
                    continue;
                }
                out.rows
                    .push(row.unwrap().into_iter().map(mysql_value).collect());
            }
        }
    }
    Ok(out)
}

/// The rows of a query on the catalogue, as text.
fn mysql_texts(c: &mut mysql::Conn, sql: &str) -> Result<Vec<Vec<Option<String>>>, String> {
    let rows = mysql_run(c, sql, usize::MAX)?;
    Ok(rows
        .rows
        .into_iter()
        .map(|r| {
            r.into_iter()
                .map(|v| match v {
                    Value::Null => None,
                    v => Some(v.shown()),
                })
                .collect()
        })
        .collect())
}

fn mysql_tables(c: &mut mysql::Conn) -> Result<Vec<Table>, String> {
    let cell = |r: &[Option<String>], i: usize| r.get(i).cloned().flatten().unwrap_or_default();
    let mariadb = mysql_texts(c, "SELECT VERSION()")?
        .first()
        .is_some_and(|r| cell(r, 0).contains("MariaDB"));
    let mut out: Vec<Table> = mysql_texts(
        c,
        "SELECT TABLE_NAME, TABLE_TYPE, TABLE_ROWS FROM information_schema.TABLES \
         WHERE TABLE_SCHEMA = DATABASE() ORDER BY TABLE_TYPE, TABLE_NAME",
    )?
    .iter()
    .map(|r| Table {
        name: cell(r, 0),
        view: cell(r, 1) == "VIEW",
        rows: cell(r, 2).parse().ok(),
        ..Table::default()
    })
    .collect();
    for r in mysql_texts(
        c,
        "SELECT TABLE_NAME, COLUMN_NAME, COLUMN_TYPE, IS_NULLABLE, COLUMN_DEFAULT, COLUMN_KEY, \
         EXTRA FROM information_schema.COLUMNS WHERE TABLE_SCHEMA = DATABASE() \
         ORDER BY TABLE_NAME, ORDINAL_POSITION",
    )? {
        if let Some(t) = out.iter_mut().find(|t| t.name == cell(&r, 0)) {
            t.columns.push(Column {
                name: cell(&r, 1),
                ty: cell(&r, 2),
                nullable: cell(&r, 3) == "YES",
                default: r
                    .get(4)
                    .cloned()
                    .flatten()
                    .and_then(|d| mysql_default(&d, &cell(&r, 6), mariadb)),
                primary: cell(&r, 5) == "PRI",
                refers: None,
            });
        }
    }
    for r in mysql_texts(
        c,
        "SELECT TABLE_NAME, COLUMN_NAME, REFERENCED_TABLE_NAME, REFERENCED_COLUMN_NAME \
         FROM information_schema.KEY_COLUMN_USAGE \
         WHERE TABLE_SCHEMA = DATABASE() AND REFERENCED_TABLE_NAME IS NOT NULL",
    )? {
        if let Some(col) = out
            .iter_mut()
            .find(|t| t.name == cell(&r, 0))
            .and_then(|t| t.columns.iter_mut().find(|c| c.name == cell(&r, 1)))
        {
            col.refers = Some((cell(&r, 2), cell(&r, 3)));
        }
    }
    for r in mysql_texts(
        c,
        "SELECT TABLE_NAME, INDEX_NAME, NON_UNIQUE, COLUMN_NAME FROM information_schema.STATISTICS \
         WHERE TABLE_SCHEMA = DATABASE() ORDER BY TABLE_NAME, INDEX_NAME, SEQ_IN_INDEX",
    )? {
        let Some(t) = out.iter_mut().find(|t| t.name == cell(&r, 0)) else {
            continue;
        };
        let name = cell(&r, 1);
        match t.indexes.iter_mut().find(|i| i.name == name) {
            Some(i) => i.columns.push(cell(&r, 3)),
            None => t.indexes.push(Index {
                name,
                columns: vec![cell(&r, 3)],
                unique: cell(&r, 2) == "0",
            }),
        }
    }
    Ok(out)
}

/// The default of a column as SQL. MariaDB gives it as written (and
/// `NULL` when there is none); MySQL gives a text without its quotes and
/// an expression without its parentheses, told apart by `extra`.
pub fn mysql_default(default: &str, extra: &str, mariadb: bool) -> Option<String> {
    if mariadb {
        return (!default.eq_ignore_ascii_case("NULL")).then(|| default.to_owned());
    }
    let upper = default.to_ascii_uppercase();
    Some(
        if extra.to_ascii_uppercase().contains("DEFAULT_GENERATED") {
            if upper.starts_with("CURRENT_TIMESTAMP") || upper.starts_with("NOW(") {
                default.to_owned()
            } else {
                format!("({default})")
            }
        } else if upper.starts_with("CURRENT_TIMESTAMP") || default.parse::<f64>().is_ok() {
            default.to_owned()
        } else {
            format!("'{}'", default.replace('\'', "''"))
        },
    )
}

/// The steps of a MySQL plan drawn as a tree (`-> Table scan on t`), one
/// step a line, as deep as it is indented.
fn mysql_tree_plan(text: &str) -> Vec<Step> {
    text.lines()
        .filter(|l| !l.trim().is_empty())
        .map(|line| {
            let indent = line.len() - line.trim_start().len();
            let detail = line.trim().trim_start_matches("->").trim().to_owned();
            let table = detail
                .strip_prefix("Table scan on ")
                .and_then(|rest| rest.split_whitespace().next())
                .map(|t| t.trim_matches('`').to_owned());
            Step {
                depth: indent / 4,
                full_scan: table.is_some(),
                table,
                detail,
            }
        })
        .collect()
}

/// The steps of a MySQL plan, from the rows of `EXPLAIN`: a table, or a
/// tree in a single cell.
pub fn mysql_plan(rows: &Rows) -> Vec<Step> {
    if rows.columns.len() == 1 {
        let text: Vec<String> = rows
            .rows
            .iter()
            .filter_map(|r| r.first().map(Value::shown))
            .collect();
        return mysql_tree_plan(&text.join("\n"));
    }
    let at = |name: &str| {
        rows.columns
            .iter()
            .position(|c| c.eq_ignore_ascii_case(name))
    };
    let get = |r: &[Value], name: &str| {
        at(name)
            .and_then(|i| r.get(i))
            .filter(|v| **v != Value::Null)
            .map(Value::shown)
            .unwrap_or_default()
    };
    rows.rows
        .iter()
        .map(|r| {
            let access = get(r, "type");
            let table = get(r, "table");
            let mut detail = format!("{} {table}", get(r, "select_type"));
            if !access.is_empty() {
                detail.push_str(&format!(" — {access}"));
            }
            let key = get(r, "key");
            if !key.is_empty() {
                detail.push_str(&format!(", index {key}"));
            }
            let n = get(r, "rows");
            if !n.is_empty() {
                detail.push_str(&format!(", ~{n} rows"));
            }
            let extra = get(r, "Extra");
            if !extra.is_empty() {
                detail.push_str(&format!(" ({extra})"));
            }
            let depth = get(r, "id").parse::<usize>().unwrap_or(1).saturating_sub(1);
            let full_scan = access == "ALL";
            Step {
                depth,
                detail: detail.trim().to_owned(),
                full_scan,
                table: full_scan.then_some(table).filter(|t| !t.is_empty()),
            }
        })
        .collect()
}

/// Whether a file is a SQLite database (by its first bytes).
pub fn is_sqlite(path: &Path) -> bool {
    use std::io::Read;
    let Ok(mut f) = std::fs::File::open(path) else {
        return false;
    };
    let mut head = [0u8; 16];
    f.read_exact(&mut head).is_ok() && &head == b"SQLite format 3\0"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_explain_that_runs_its_statement_is_judged_by_it() {
        let everything = Some(Risk::Everything("DELETE".into()));
        for sql in [
            "EXPLAIN ANALYZE DELETE FROM t",
            "explain (analyze, buffers) delete from t",
            "EXPLAIN ANALYZE VERBOSE DELETE FROM t",
            "EXPLAIN -- what it costs\nANALYZE /* now */ DELETE FROM t",
            "EXPLAIN ANALYZE WITH x AS (SELECT 1) DELETE FROM t",
            "ANALYZE FORMAT=JSON DELETE FROM t",
            "ANALYZE DELETE FROM t",
        ] {
            assert_eq!(risk(sql), everything, "{sql}");
        }
        assert_eq!(
            risk("EXPLAIN ANALYZE UPDATE t SET a = 1 WHERE id = 3"),
            Some(Risk::Writes)
        );
        for sql in [
            "EXPLAIN DELETE FROM t",
            "EXPLAIN (COSTS OFF) DELETE FROM t",
            "EXPLAIN FORMAT=TRADITIONAL DELETE FROM t",
            "EXPLAIN QUERY PLAN DELETE FROM t",
            "EXPLAIN ANALYZE SELECT * FROM t",
            "EXPLAIN (SELECT 1)",
            "DESCRIBE t",
            "EXPLAIN",
        ] {
            assert_eq!(risk(sql), None, "{sql}");
        }
        assert_eq!(risk("ANALYZE TABLE t"), Some(Risk::Writes));
        assert_eq!(risk("ANALYZE"), Some(Risk::Writes));
    }

    #[test]
    fn the_limit_of_a_page_is_not_in_the_comment_of_its_filter() {
        let order = Some(("name", true));
        for filter in [
            "age > 3",
            "age > 3 -- all",
            "age > 3 # all",
            "age > 3 /* all */",
            "age > 3 /* all",
            "name = '/* no' -- all",
            "name = '-- no'",
        ] {
            let sql = page_sql("users", filter, order, 0, 100);
            let last = sql.lines().last().unwrap_or_default();
            assert!(last.ends_with(" ORDER BY \"name\" ASC LIMIT 100 OFFSET 0"));
            let before = last.trim_end_matches(" ORDER BY \"name\" ASC LIMIT 100 OFFSET 0");
            assert!(!before.contains("-- all") && !before.contains('#'), "{sql}");
            // The condition is cut nowhere.
            assert!(sql.contains(filter), "{sql}");
        }
        assert!(page_sql("users", "age > 3 /* all", order, 0, 100).contains("/* all */"));
        // What is in quotes is not a comment.
        assert!(!page_sql("users", "name = '/* no'", None, 0, 100).contains("*/"));
    }

    #[test]
    fn a_filter_is_one_condition() {
        for filter in ["", "id > 3", "name = 'a;b'", "id > 3 -- all; of them", "é"] {
            assert!(one_condition(filter), "{filter}");
        }
        for filter in ["id > 3; DELETE FROM t", "id > 3;", "1 = 1 ;\nDROP TABLE t"] {
            assert!(!one_condition(filter), "{filter}");
        }
    }

    #[test]
    fn splits_and_judges_statements() {
        let s = statements("SELECT 1; -- a; comment\nSELECT 'a;b'; /* x; */ UPDATE t SET a = 1;");
        assert_eq!(s.len(), 3);
        assert_eq!(s[1], "-- a; comment\nSELECT 'a;b'");
        assert_eq!(verb(&s[1]), "SELECT");
        assert_eq!(risk("select * from t"), None);
        assert_eq!(risk("  -- hi\nSELECT 1"), None);
        assert_eq!(
            risk("UPDATE t SET a = 1"),
            Some(Risk::Everything("UPDATE".into()))
        );
        assert_eq!(risk("delete from t where id = 3"), Some(Risk::Writes));
        assert_eq!(risk("DROP TABLE t"), Some(Risk::Destroys("DROP".into())));
        assert_eq!(risk("WITH x AS (SELECT 1) SELECT * FROM x"), None);
        assert_eq!(
            risk("WITH x AS (SELECT 1) DELETE FROM t"),
            Some(Risk::Everything("DELETE".into()))
        );
        assert!(statements("  ;; -- nothing\n").is_empty());
    }

    #[test]
    fn what_an_alter_table_loses_is_told() {
        let destroys = |sql: &str| matches!(risk(sql), Some(Risk::Destroys(_)));
        // A column dropped, as each engine writes it.
        for sql in [
            "ALTER TABLE \"orders\" DROP COLUMN \"note\"",
            "alter table orders drop note",
            "ALTER TABLE a.\"b c\" DROP note",
            "ALTER TABLE IF EXISTS ONLY shop.orders * DROP COLUMN IF EXISTS note CASCADE",
            "ALTER TABLE orders ADD COLUMN a NUMERIC(10, 2), DROP COLUMN note",
            "ALTER TABLE orders\n-- the note\nDROP /* for good */ COLUMN note",
            "ALTER TABLE orders ADD a TEXT DEFAULT '--', DROP b",
            "ALTER TABLE `orders` DROP `note`",
            "ALTER ONLINE IGNORE TABLE orders WAIT 5 DROP COLUMN note",
            "ALTER FOREIGN TABLE orders DROP COLUMN note",
            // A column whose name is a word of SQL.
            "ALTER TABLE orders DROP key",
            "ALTER TABLE orders DROP index CASCADE",
            // The rows of a partition, of a file.
            "ALTER TABLE visits DROP PARTITION p2020, p2021",
            "ALTER TABLE visits TRUNCATE PARTITION p2020",
            "ALTER TABLE visits DISCARD TABLESPACE",
        ] {
            assert!(destroys(sql), "{sql}: {:?}", risk(sql));
        }
        // What loses no data does not ask.
        for sql in [
            "ALTER TABLE orders ADD COLUMN note TEXT",
            "ALTER TABLE orders ADD COLUMN \"a, DROP COLUMN b\" TEXT DEFAULT ', DROP b'",
            "ALTER TABLE orders RENAME COLUMN note TO drop_note",
            "ALTER TABLE \"DROP\" RENAME TO kept",
            "ALTER TABLE orders DROP CONSTRAINT orders_total",
            "ALTER TABLE orders DROP PRIMARY KEY",
            "ALTER TABLE orders DROP FOREIGN KEY fk_customer",
            "ALTER TABLE orders DROP INDEX orders_total, DROP KEY other",
            "ALTER TABLE orders ALTER COLUMN note DROP DEFAULT",
            "ALTER TABLE orders ALTER note DROP NOT NULL",
            "ALTER TABLE orders ALTER COLUMN type SET DEFAULT 1",
        ] {
            assert_eq!(risk(sql), Some(Risk::Writes), "{sql}");
        }
        // The type of a column: what does not fit is lost.
        for sql in [
            "ALTER TABLE orders ALTER COLUMN total TYPE integer USING total::integer",
            "ALTER TABLE orders ALTER \"total\" SET DATA TYPE integer",
            "ALTER TABLE orders MODIFY COLUMN note VARCHAR(10)",
            "ALTER TABLE orders ADD a INT, CHANGE note text VARCHAR(10)",
        ] {
            assert_eq!(risk(sql), Some(Risk::Converts), "{sql}");
        }
        // The worst of the actions; and a statement cut short.
        assert!(destroys("ALTER TABLE t MODIFY a INT, DROP b, ADD c INT"));
        for sql in [
            "ALTER",
            "ALTER TABLE",
            "ALTER TABLE t",
            "ALTER TABLE t.",
            "ALTER TABLE t ALTER",
        ] {
            assert_eq!(risk(sql), Some(Risk::Writes), "{sql}");
        }
        assert!(destroys("ALTER TABLE t DROP"));
        // MySQL escapes a quote with `\` and has comments after `#`; for the
        // others, `\` is a character like any other.
        for sql in [
            r"ALTER TABLE t ADD a INT COMMENT 'l\'age', DROP COLUMN b",
            "ALTER TABLE t # it's no longer read\n DROP COLUMN b",
            r"ALTER TABLE t ADD a TEXT DEFAULT 'C:\', DROP COLUMN b",
        ] {
            assert!(destroys(sql), "{sql}");
        }
        // What Compare says loses data asks too, on each engine.
        let number = Column {
            name: "n".into(),
            ty: "INTEGER".into(),
            ..Column::default()
        };
        for change in [
            diff::Change::DropTable("t".into()),
            diff::Change::DropColumn("t".into(), "n".into()),
            diff::Change::AlterType("t".into(), number, "TEXT".into()),
        ] {
            assert!(change.loses_data());
            for engine in [Engine::Sqlite, Engine::Postgres, Engine::Mysql] {
                let sql = diff::change_sql(&change, engine);
                for s in statements(&sql) {
                    assert!(risk(&s) > Some(Risk::Writes), "{s}");
                }
            }
        }
    }

    #[test]
    fn finds_the_columns_a_condition_names() {
        assert!(names("age > 30 AND City = 'Lyon'", "city"));
        assert!(names("\"the city\" IS NULL", "the city"));
        assert!(names("lower(`city`) = 'lyon'", "city"));
        assert!(!names("note = 'city' -- city\n AND capacity > 3", "city"));
    }

    #[test]
    fn counts_the_rows_that_match_up_to_a_limit() {
        let mut db = Conn::open(&Source::Sqlite(":memory:".into()), false).unwrap();
        let mut count = |sql: &str| {
            let (rows, error) = db.run(sql, 1);
            assert_eq!(error, None, "{sql}");
            rows.last()
                .and_then(|r| r.rows.first()?.first().map(Value::shown))
        };
        let more = COUNTED + 500;
        count(&format!(
            "CREATE TABLE \"a t\" (n INTEGER);
             WITH RECURSIVE i(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM i WHERE n < {more})
             INSERT INTO \"a t\" SELECT n FROM i"
        ));
        let some = count(&count_sql("a t", " n <= 300 -- the first ones"));
        assert_eq!(some.as_deref(), Some("300"));
        assert_eq!(
            count(&count_sql("a t", "n > 0")),
            Some((COUNTED + 1).to_string())
        );
    }

    #[test]
    fn a_statement_that_changes_no_row_does_not_count_those_of_the_one_before() {
        let mut db = Conn::open(&Source::Sqlite(":memory:".into()), false).unwrap();
        let (done, error) = db.run(
            "CREATE TABLE t (id INTEGER PRIMARY KEY, a TEXT);
             INSERT INTO t (a) VALUES ('x'), ('y'), ('z');
             CREATE TABLE u (id INTEGER);
             ALTER TABLE t ADD COLUMN b TEXT;
             UPDATE t SET a = 'w' WHERE id > 1;
             CREATE INDEX t_a ON t (a);
             ALTER TABLE t DROP COLUMN b;
             DELETE FROM t WHERE id = 9;
             UPDATE t SET a = 'w' WHERE id > 1;
             UPDATE t SET a = 'w' WHERE id > 1;
             DROP TABLE t",
            10,
        );
        assert_eq!(error, None);
        let changed: Vec<Option<u64>> = done.iter().map(|r| r.affected).collect();
        assert_eq!(changed, [0, 3, 0, 0, 2, 0, 0, 0, 2, 2, 0].map(Some));
    }

    #[test]
    fn a_foreign_key_without_a_column_refers_to_the_primary_key() {
        let mut db = Conn::open(&Source::Sqlite(":memory:".into()), false).unwrap();
        let (_, error) = db.run(
            "CREATE TABLE countries (name TEXT, code TEXT PRIMARY KEY);
             CREATE TABLE towns (country TEXT, name TEXT, PRIMARY KEY (name, country));
             CREATE TABLE people (
                 id INTEGER PRIMARY KEY, born TEXT REFERENCES countries,
                 town TEXT, country TEXT REFERENCES countries (code),
                 FOREIGN KEY (town, born) REFERENCES towns);",
            10,
        );
        assert_eq!(error, None);
        let refers = |tables: &[Table], column: &str| {
            let people = tables.iter().find(|t| t.name == "people").unwrap();
            let c = people.columns.iter().find(|c| c.name == column).unwrap();
            c.refers.clone().unwrap()
        };
        let to = |table: &str, column: &str| (table.to_owned(), column.to_owned());
        let tables = db.tables().unwrap();
        assert_eq!(refers(&tables, "born"), to("countries", "code"));
        assert_eq!(refers(&tables, "country"), to("countries", "code"));
        // A key of two columns: each its own, in the order of the key.
        assert_eq!(refers(&tables, "town"), to("towns", "name"));
    }

    #[test]
    fn writes_sql() {
        assert_eq!(ident("we\"ird"), "\"we\"\"ird\"");
        assert_eq!(ident("sales.orders"), "\"sales\".\"orders\"");
        assert_eq!(
            page_sql("users", "age > 3", Some(("name", false)), 200, 100),
            "SELECT * FROM \"users\" WHERE age > 3 ORDER BY \"name\" DESC LIMIT 100 OFFSET 200"
        );
        assert_eq!(
            update_sql(
                Engine::Sqlite,
                "users",
                &[("name".into(), Value::Text("O'Neil".into()))],
                &[("id".into(), Value::Int(7))]
            ),
            "UPDATE \"users\" SET \"name\" = 'O''Neil' WHERE \"id\" = 7"
        );
        assert_eq!(
            delete_sql(
                Engine::Postgres,
                "t",
                &[("k".into(), Value::Blob(vec![1, 255]))]
            ),
            "DELETE FROM \"t\" WHERE \"k\" = '\\x01ff'::bytea"
        );
        assert_eq!(Value::typed("42", "INTEGER"), Value::Int(42));
        assert_eq!(Value::typed("NULL", "text"), Value::Null);
        assert_eq!(Value::typed("4.5", "REAL"), Value::Real(4.5));
        assert_eq!(Value::typed("x", "INTEGER"), Value::Text("x".into()));
        assert_eq!(
            masked("postgres://ana:s3cret@db:5432/shop"),
            "postgres://ana:••••@db:5432/shop"
        );
        assert_eq!(masked("postgres://db/shop"), "postgres://db/shop");
        // Hidden whole, whatever it holds; and put back as it was.
        for (real, shown) in [
            (
                "mysql://ana:a@b/c@db:3306/shop",
                "mysql://ana:••••@db:3306/shop",
            ),
            (
                "postgres://ana:x@db/shop?sslmode=require",
                "postgres://ana:••••@db/shop?sslmode=require",
            ),
            (
                "postgres://db/shop?user=ana&password=x&a=b",
                "postgres://db/shop?user=ana&password=••••&a=b",
            ),
            (
                "postgres://ana:x@db/shop?sslpassword=y",
                "postgres://ana:••••@db/shop?sslpassword=••••",
            ),
            (
                "postgres://db:5432/shop?application_name=a@b",
                "postgres://db:5432/shop?application_name=a@b",
            ),
            ("postgres://ana@db:5432/shop", "postgres://ana@db:5432/shop"),
        ] {
            assert_eq!(masked(real), shown);
            assert_eq!(unmasked(shown, real), real);
        }
        // Another server with the same password; then another password.
        let real = "postgres://ana:s3cret@db/shop";
        let other = unmasked("postgres://ana:••••@test:5433/shop", real);
        assert_eq!(other, "postgres://ana:s3cret@test:5433/shop");
        let typed = "postgres://ana:new@db/shop";
        assert_eq!(unmasked(typed, real), typed);
        assert_eq!(
            index_columns("CREATE UNIQUE INDEX a ON public.t USING btree (email, \"Name\")"),
            vec!["email", "Name"]
        );
        assert_eq!(
            postgres_urls(
                "# DATABASE_URL=postgres://old\nDATABASE_URL=\"postgres://a:b@h/db\"\nX=1\n"
            ),
            vec!["postgres://a:b@h/db"]
        );
        assert_eq!(
            Source::parse("postgresql://h/db").map(|s| s.engine()),
            Some(Engine::Postgres)
        );
        assert_eq!(
            Source::parse("data/app.db"),
            Some(Source::Sqlite("data/app.db".into()))
        );
    }

    #[test]
    fn reads_plans() {
        let steps = sqlite_plan(&[
            (2, 0, "SCAN orders".into()),
            (
                5,
                2,
                "SEARCH users USING INTEGER PRIMARY KEY (rowid=?)".into(),
            ),
        ]);
        assert!(steps[0].full_scan);
        assert_eq!(steps[0].table.as_deref(), Some("orders"));
        assert_eq!(steps[1].depth, 1);
        assert!(!steps[1].full_scan);
        let pg = postgres_plan(
            "Hash Join  (cost=1.09..2.20 rows=4 width=72)\n  Hash Cond: (o.user_id = u.id)\n  ->  Seq Scan on orders o  (cost=0.00..1.04 rows=4 width=40)\n  ->  Hash  (cost=1.04..1.04 rows=4 width=36)\n        ->  Seq Scan on users u  (cost=0.00..1.04 rows=4 width=36)\n",
        );
        assert_eq!(pg.len(), 5);
        assert!(pg[2].full_scan);
        assert_eq!(pg[2].table.as_deref(), Some("orders"));
        assert!(pg[4].depth > pg[3].depth);
    }

    #[test]
    fn works_on_a_real_sqlite_file() {
        let dir = std::env::temp_dir().join(format!("vyron-db-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("shop.db");
        let source = Source::Sqlite(file.clone());
        let mut db = Conn::open(&source, false).unwrap();
        let (done, error) = db.run(
            "CREATE TABLE users (id INTEGER PRIMARY KEY, email TEXT NOT NULL UNIQUE, name TEXT);
             CREATE TABLE orders (id INTEGER PRIMARY KEY, user_id INTEGER REFERENCES users(id), total REAL);
             INSERT INTO users (email, name) VALUES ('ana@example.com', 'Ana'), ('bo@example.com', NULL);
             INSERT INTO orders (user_id, total) VALUES (1, 9.5), (1, 20), (2, 3.25);",
            100,
        );
        assert_eq!(error, None);
        assert_eq!(done.len(), 4);
        assert_eq!(done[3].affected, Some(3));
        let tables = db.tables().unwrap();
        assert_eq!(tables.len(), 2);
        let orders = tables.iter().find(|t| t.name == "orders").unwrap();
        assert_eq!(orders.rows, Some(3));
        assert_eq!(
            orders.columns[1].refers,
            Some(("users".to_owned(), "id".to_owned()))
        );
        let users = tables.iter().find(|t| t.name == "users").unwrap();
        assert_eq!(users.key()[0].name, "id");
        assert!(
            users
                .indexes
                .iter()
                .any(|i| i.unique && i.columns == ["email"])
        );
        let (rows, _) = db.run(&page_sql("users", "", Some(("id", true)), 0, 1), 100);
        assert_eq!(
            rows[0].rows,
            vec![vec![
                Value::Int(1),
                Value::Text("ana@example.com".into()),
                Value::Text("Ana".into())
            ]]
        );
        let (rows, _) = db.run("SELECT * FROM orders ORDER BY id", 2);
        assert!(rows[0].more);
        assert_eq!(rows[0].rows.len(), 2);
        assert!(csv(&rows[0]).starts_with("id,user_id,total\n1,1,9.5\n"));
        assert!(json(&rows[0]).contains("\"total\": 9.5"));
        assert_eq!(
            inserts(&rows[0], "orders", Engine::Sqlite).lines().next(),
            Some("INSERT INTO \"orders\" (\"id\", \"user_id\", \"total\") VALUES (1, 1, 9.5);")
        );
        let plan = db.plan("SELECT * FROM orders WHERE total > 5").unwrap();
        assert!(
            plan.iter()
                .any(|s| s.full_scan && s.table.as_deref() == Some("orders"))
        );
        let (_, error) = db.run("SELECT nope FROM users", 10);
        assert!(error.unwrap().contains("nope"));
        assert!(schema_text(&tables).contains("user_id INTEGER REFERENCES users(id)"));
        // All the changes, or none.
        let rename = update_sql(
            Engine::Sqlite,
            "users",
            &[("name".into(), Value::Text("Bo".into()))],
            &[("id".into(), Value::Int(2))],
        );
        assert!(
            db.apply(&[rename.clone(), "UPDATE nope SET x = 1".into()])
                .is_err()
        );
        let (rows, _) = db.run("SELECT name FROM users WHERE id = 2", 10);
        assert_eq!(rows[0].rows[0][0], Value::Null);
        assert_eq!(db.apply(&[rename]), Ok(1));
        drop(db);
        // Read only: nothing can be changed.
        let mut ro = Conn::open(&source, true).unwrap();
        let (_, error) = ro.run("DELETE FROM orders", 10);
        assert!(error.is_some());
        std::fs::write(
            dir.join(".env"),
            "DATABASE_URL=postgres://a:b@localhost/shop\n",
        )
        .unwrap();
        let found = find(&dir);
        assert_eq!(found.len(), 2);
        assert!(found.iter().any(|(s, _)| s == &source));
        assert!(
            found
                .iter()
                .any(|(s, f)| s.engine() == Engine::Postgres && f == Path::new(".env"))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_search_leaves_out_what_it_is_told_and_stops_at_its_limit() {
        let dir = std::env::temp_dir().join(format!("vyron-db-find-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in ["a/b/c", "ignored", "src"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        let db = |p: &str| {
            let mut c = Conn::open(&Source::Sqlite(dir.join(p)), false).unwrap();
            assert_eq!(c.run("CREATE TABLE t (id INTEGER);", 10).1, None);
        };
        db("top.db");
        db("a/b/c/deep.db");
        db("ignored/old.db");
        for i in 0..30 {
            std::fs::write(dir.join(format!("src/f{i:02}.rs")), "fn f() {}\n").unwrap();
        }
        let names = |found: &Found| -> Vec<String> {
            found
                .databases
                .iter()
                .map(|(_, f)| f.to_string_lossy().replace('\\', "/"))
                .collect()
        };
        // Everything, but the folder left out.
        let search = Search::default();
        let all = find_in(&dir, &[dir.join("ignored")], &search, MAX_LOOKED);
        assert_eq!(names(&all), ["a/b/c/deep.db", "top.db"]);
        assert!(!all.cut);
        assert_eq!(search.looked.load(Ordering::Relaxed), 32);
        // At the limit: what is near the root is looked at first.
        let search = Search::default();
        let few = find_in(&dir, &[dir.join("ignored")], &search, 3);
        assert_eq!(names(&few), ["top.db"]);
        assert!(few.cut);
        assert_eq!(search.looked.load(Ordering::Relaxed), 3);
        // Stopped: nothing more is looked at.
        let search = Search::default();
        search.cancel.store(true, Ordering::Relaxed);
        let none = find_in(&dir, &[], &search, MAX_LOOKED);
        assert!(none.databases.is_empty());
        assert_eq!(search.looked.load(Ordering::Relaxed), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn knows_mysql_and_mariadb() {
        let s = Source::parse("mysql://app:secret@localhost:3306/shop").unwrap();
        assert_eq!(s.engine(), Engine::Mysql);
        assert_eq!(s.label(), "mysql://app:••••@localhost:3306/shop");
        assert_eq!(
            Source::parse("mariadb://app@db/shop").map(|s| s.engine()),
            Some(Engine::Mysql)
        );
        assert_eq!(Engine::Mysql.name(), "MySQL");
        assert_eq!(Value::Blob(vec![1, 255]).literal(Engine::Mysql), "X'01ff'");
        let env = "# DATABASE_URL=mysql://old\nDATABASE_URL=\"mysql://app:pw@db:3306/shop\"\nCACHE=postgres://u:p@h/c\n";
        let found = database_urls(env);
        assert_eq!(
            found,
            [
                Source::Postgres("postgres://u:p@h/c".into()),
                Source::Mysql("mysql://app:pw@db:3306/shop".into()),
            ]
        );
        // A connection that cannot be made says why, without waiting long.
        let started = Instant::now();
        assert!(Conn::open(&Source::Mysql("mysql://u:p@127.0.0.1:1/x".into()), true).is_err());
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn reads_mysql_plans_drawn_as_trees() {
        let rows = Rows {
            columns: vec!["EXPLAIN".into()],
            rows: vec![vec![Value::Text(
                "-> Nested loop inner join  (cost=1.1 rows=2)\n    \
                 -> Table scan on orders  (cost=0.45 rows=2)\n    \
                 -> Single-row index lookup on c using PRIMARY (id=orders.customer)\n"
                    .into(),
            )]],
            ..Rows::default()
        };
        let plan = mysql_plan(&rows);
        assert_eq!(plan.len(), 3);
        assert_eq!((plan[0].depth, plan[0].full_scan), (0, false));
        assert_eq!(plan[1].depth, 1);
        assert!(plan[1].full_scan);
        assert_eq!(plan[1].table.as_deref(), Some("orders"));
        assert!(plan[2].detail.starts_with("Single-row index lookup on c"));
        assert!(!plan[2].full_scan);
    }

    #[test]
    fn writes_mysql_defaults_as_sql() {
        // MySQL: a text comes without its quotes, an expression without
        // its parentheses.
        assert_eq!(mysql_default("Lyon", "", false).as_deref(), Some("'Lyon'"));
        assert_eq!(
            mysql_default("l'été", "", false).as_deref(),
            Some("'l''été'")
        );
        assert_eq!(mysql_default("0", "", false).as_deref(), Some("0"));
        assert_eq!(
            mysql_default("CURRENT_TIMESTAMP", "DEFAULT_GENERATED", false).as_deref(),
            Some("CURRENT_TIMESTAMP")
        );
        assert_eq!(
            mysql_default("uuid()", "DEFAULT_GENERATED", false).as_deref(),
            Some("(uuid())")
        );
        // MariaDB: as written, and NULL when there is none.
        assert_eq!(mysql_default("'Lyon'", "", true).as_deref(), Some("'Lyon'"));
        assert_eq!(mysql_default("NULL", "", true), None);
        assert_eq!(
            mysql_default("current_timestamp()", "", true).as_deref(),
            Some("current_timestamp()")
        );
    }

    #[test]
    fn reads_mysql_plans() {
        let t = |s: &str| Value::Text(s.into());
        let rows = Rows {
            columns: [
                "id",
                "select_type",
                "table",
                "partitions",
                "type",
                "possible_keys",
                "key",
                "key_len",
                "ref",
                "rows",
                "filtered",
                "Extra",
            ]
            .map(String::from)
            .to_vec(),
            rows: vec![
                vec![
                    t("1"),
                    t("SIMPLE"),
                    t("orders"),
                    Value::Null,
                    t("ALL"),
                    Value::Null,
                    Value::Null,
                    Value::Null,
                    Value::Null,
                    t("5000"),
                    t("10.00"),
                    t("Using where"),
                ],
                vec![
                    t("1"),
                    t("SIMPLE"),
                    t("users"),
                    Value::Null,
                    t("eq_ref"),
                    t("PRIMARY"),
                    t("PRIMARY"),
                    t("4"),
                    t("shop.orders.user_id"),
                    t("1"),
                    t("100.00"),
                    Value::Null,
                ],
            ],
            ..Rows::default()
        };
        let plan = mysql_plan(&rows);
        assert_eq!(plan.len(), 2);
        assert!(plan[0].full_scan);
        assert_eq!(plan[0].table.as_deref(), Some("orders"));
        assert_eq!(
            plan[0].detail,
            "SIMPLE orders — ALL, ~5000 rows (Using where)"
        );
        assert!(!plan[1].full_scan);
        assert_eq!(
            plan[1].detail,
            "SIMPLE users — eq_ref, index PRIMARY, ~1 rows"
        );
    }
}
