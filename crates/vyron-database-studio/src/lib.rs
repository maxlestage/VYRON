//! Database Studio: a SQLite file or a PostgreSQL server of the project
//! opened in VYRON — its tables browsed and edited, SQL run, the plan of a
//! query read, the relations drawn, and the model asked to write or
//! explain SQL (`vyron-db`).

pub mod health;
pub mod tools;

#[cfg(test)]
#[path = "../../vyron-panel/tests/stage/mod.rs"]
mod stage;

use egui::{
    Align2, Color32, FontId, Frame, Margin, Rect, RichText, ScrollArea, Sense, Ui, pos2, vec2,
};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::Sender;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_core::paths::real;
use vyron_core::process::plain;
use vyron_db::{Conn, Engine, Risk, Rows, Source, Step, Table, Value};
use vyron_filesystem::project::Job as Thread;
use vyron_filesystem::{By, Changes, What};
use vyron_panel::ai_job::{AiJob, hides_secret};
use vyron_panel::host::{Host, MarkdownView};
use vyron_panel::look::{Palette, mix};
use vyron_panel::modal::{self, chip};
use vyron_panel::task::{Ended, Task};
use vyron_panel::unread::{self, Unread};
use vyron_panel::{icons, spinner};

/// How many rows a page of a table has.
pub const PAGE: usize = 200;
/// How many rows a statement of the SQL tab keeps.
const KEPT: usize = 5000;
/// The height of a row of the grid.
const ROW: f32 = 22.0;

/// The tabs of the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    /// The rows of the table picked.
    #[default]
    Data,
    /// Its columns, keys and indexes.
    Structure,
    /// SQL, its results and its plan.
    Sql,
    /// The tables and the keys between them, drawn.
    Relations,
    /// The schema compared with another database, and the migration.
    Compare,
    /// The personal data and the security faults of the database.
    Audit,
    /// Its size, who works in it, and its upkeep.
    Health,
}

/// What the model is asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    /// Write SQL from a sentence.
    Write,
    /// Explain the SQL of the editor.
    Explain,
    /// Explain the plan and what would make it faster.
    Plan,
    /// Say how to protect what the audit found.
    Audit,
}

/// What the worker is asked.
enum Job {
    Tables,
    Page(String),
    /// How many rows match the filter of the page.
    Count(String),
    /// Opens the database again, read only or not.
    Reopen(bool),
    Run(String),
    Plan(String),
    Apply(Vec<String>),
    Audit(Vec<Table>, usize),
    /// What it is like, reading all of a large file or not.
    Health(bool),
    /// Stops the query of a session.
    Stop(u64),
    Upkeep(health::Work),
}

/// What the worker answers.
enum Reply {
    Opened(Result<Option<vyron_db::tls::Security>, String>),
    Tables(Result<Vec<Table>, String>),
    /// The query of the page, and its rows.
    Page(String, Result<Rows, String>),
    /// The query that counted, and what it found.
    Count(String, Option<u64>),
    /// Whether it is now read only, and what went wrong if it is as before.
    Reopened(bool, Result<Option<vyron_db::tls::Security>, String>),
    Ran(Vec<Rows>, Option<String>),
    Plan(Result<Vec<Step>, String>),
    Applied(Result<u64, String>),
    Audited(vyron_db::audit::Audit),
    Health(Result<vyron_db::admin::Health, String>),
    Stopped(Result<(), String>),
    /// What an upkeep found.
    Kept(health::Work, Result<Vec<String>, String>),
}

/// The task that holds the connection: it reads the jobs sent, and sends
/// back a reply for each.
struct Worker {
    jobs: Sender<Job>,
    replies: Task<(), Reply>,
}

/// The search for the databases of the project, on a thread of its own:
/// it stops when this is dropped.
pub struct Finding {
    thread: Thread<vyron_db::Found>,
    search: Arc<vyron_db::Search>,
}

impl Finding {
    /// The files looked at so far.
    pub fn looked(&self) -> usize {
        self.search.looked.load(Ordering::Relaxed)
    }
}

impl Drop for Finding {
    fn drop(&mut self) {
        self.search.cancel.store(true, Ordering::Relaxed);
    }
}

/// The Database Studio window.
pub struct DatabaseStudioState {
    /// Whether it is open.
    pub open: bool,
    /// The project.
    pub root: Option<PathBuf>,
    /// The databases found in the project, and the file each was found in.
    pub found: Vec<(Source, PathBuf)>,
    /// The search for them, while it runs.
    pub finding: Option<Finding>,
    /// The files looked at, when the search stopped at its limit.
    pub cut: Option<usize>,
    /// What that search left out of the project.
    unread: Unread,
    /// A file or an address, as it is typed: the password of one that was
    /// found, or opened, is hidden.
    pub address: String,
    /// The address that `address` was shown from.
    real: String,
    /// Whether nothing may be changed.
    pub read_only: bool,
    /// The database open.
    pub source: Option<Source>,
    /// Whether its file is not there yet: SQLite makes it.
    is_new: bool,
    /// How safe the connection to its server is (nothing for a file).
    pub security: Option<vyron_db::tls::Security>,
    /// Its tables and views.
    pub tables: Vec<Table>,
    /// The table picked.
    pub selected: Option<String>,
    /// The tab shown.
    pub tab: Tab,
    /// Only the tables holding this.
    pub table_find: String,
    /// The `WHERE` of the data tab.
    pub filter: String,
    /// The column the data is sorted by, and whether up.
    pub order: Option<(String, bool)>,
    /// The first row of the page.
    pub offset: usize,
    /// The page of rows shown.
    pub page: Option<Rows>,
    /// The filter of the page asked for last; `filter` may be being typed.
    filtered: String,
    /// How many rows match it, once known.
    matching: Option<u64>,
    /// The query of the page asked for last.
    page_sql: String,
    /// How many pages were asked for and did not come yet.
    pages: usize,
    /// Whether that page is read again by itself, after a change: it then
    /// says nothing of the error on screen.
    reloading: bool,
    /// Cells changed and not yet applied: (row, column) → text.
    pub edits: BTreeMap<(usize, usize), String>,
    /// Rows to delete, not yet applied.
    pub deletes: BTreeSet<usize>,
    /// The cell being typed in.
    pub editing: Option<(usize, usize, String)>,
    /// The SQL of the editor.
    pub sql: String,
    /// What it gave.
    pub results: Vec<Rows>,
    /// The plan of the query.
    pub plan: Option<Vec<Step>>,
    /// What went wrong last.
    pub error: Option<String>,
    /// The statements run, the last first.
    pub history: Vec<String>,
    /// SQL that loses data, waiting for a second click.
    pub confirm: Option<String>,
    /// A sentence for the model.
    pub ask: String,
    /// What the model is asked, and its answer.
    pub ai: Option<(Purpose, AiJob)>,
    /// Whether the database is being read or written.
    pub busy: usize,
    /// The Compare tab.
    pub compare: tools::CompareState,
    /// The Audit tab.
    pub audit: tools::AuditState,
    /// The Health tab.
    pub health: health::HealthState,
    worker: Option<Worker>,
    /// The SQL the model wrote has dots in place of a secret.
    hidden: bool,
}

impl Default for DatabaseStudioState {
    fn default() -> Self {
        DatabaseStudioState {
            open: false,
            root: None,
            found: Vec::new(),
            finding: None,
            cut: None,
            unread: Unread::default(),
            address: String::new(),
            real: String::new(),
            read_only: true,
            source: None,
            is_new: false,
            tables: Vec::new(),
            selected: None,
            tab: Tab::Data,
            table_find: String::new(),
            filter: String::new(),
            order: None,
            offset: 0,
            page: None,
            filtered: String::new(),
            matching: None,
            page_sql: String::new(),
            pages: 0,
            reloading: false,
            edits: BTreeMap::new(),
            deletes: BTreeSet::new(),
            editing: None,
            sql: String::new(),
            results: Vec::new(),
            plan: None,
            error: None,
            history: Vec::new(),
            confirm: None,
            ask: String::new(),
            ai: None,
            busy: 0,
            compare: Default::default(),
            audit: Default::default(),
            health: Default::default(),
            security: None,
            worker: None,
            hidden: false,
        }
    }
}

impl DatabaseStudioState {
    /// The table picked.
    pub fn table(&self) -> Option<&Table> {
        let name = self.selected.as_deref()?;
        self.tables.iter().find(|t| t.name == name)
    }

    /// Which database is open.
    pub fn engine(&self) -> Engine {
        self.source.as_ref().map_or(Engine::Sqlite, Source::engine)
    }

    /// Whether the rows shown can be changed.
    pub fn editable(&self) -> bool {
        !self.read_only && self.table().is_some_and(|t| !t.view && !t.key().is_empty())
    }

    /// The statements that apply the changes waiting.
    pub fn changes(&self) -> Vec<String> {
        let (Some(table), Some(page)) = (self.table(), &self.page) else {
            return Vec::new();
        };
        // A script may have changed the key since the page was read: without
        // the whole of it, no row can be told from the others.
        if !table.key().iter().all(|k| page.columns.contains(&k.name)) {
            return Vec::new();
        }
        let engine = self.engine();
        let key_of = |r: usize| -> Vec<(String, Value)> {
            table
                .key()
                .iter()
                .filter_map(|k| {
                    let i = page.columns.iter().position(|c| c == &k.name)?;
                    Some((k.name.clone(), page.rows.get(r)?.get(i)?.clone()))
                })
                .collect()
        };
        let mut out = Vec::new();
        let mut by_row: BTreeMap<usize, Vec<(String, Value)>> = BTreeMap::new();
        for ((r, c), text) in &self.edits {
            if self.deletes.contains(r) {
                continue;
            }
            let name = &page.columns[*c];
            let ty = table
                .columns
                .iter()
                .find(|col| &col.name == name)
                .map_or("", |col| col.ty.as_str());
            by_row
                .entry(*r)
                .or_default()
                .push((name.clone(), Value::typed(text, ty)));
        }
        for (r, set) in by_row {
            out.push(vyron_db::update_sql(engine, &table.name, &set, &key_of(r)));
        }
        for r in &self.deletes {
            out.push(vyron_db::delete_sql(engine, &table.name, &key_of(*r)));
        }
        out
    }

    fn send(&mut self, job: Job) {
        let page = matches!(job, Job::Page(_));
        if let Some(w) = &self.worker
            && w.jobs.send(job).is_ok()
        {
            self.busy += 1;
            self.pages += usize::from(page);
        }
    }

    /// Reads the page of the table picked, with the filter as it is typed.
    fn read_page(&mut self) {
        // The window says why, see `one_condition`.
        if !vyron_db::one_condition(&self.filter) {
            return;
        }
        if self.filtered != self.filter.trim() {
            self.filtered = self.filter.trim().to_owned();
            self.matching = None;
        }
        self.forget_changes();
        self.read_again();
    }

    /// Forgets the changes waiting: sent, or about other rows than those to
    /// come.
    fn forget_changes(&mut self) {
        self.edits.clear();
        self.deletes.clear();
        self.editing = None;
    }

    /// Gives the changes waiting to the same rows of another page, found by
    /// their key: a script may have moved them. Says how many have no row
    /// or no column any more.
    fn keep_changes(&mut self, rows: &Rows) -> usize {
        let before = self.edits.len() + self.deletes.len();
        let edits = std::mem::take(&mut self.edits);
        let deletes = std::mem::take(&mut self.deletes);
        let editing = self.editing.take();
        let (Some(page), Some(table)) = (&self.page, self.table()) else {
            return before;
        };
        let place = |list: &[String], name: &str| list.iter().position(|c| c == name);
        // Where each column of the key is, in both pages.
        let key: Option<Vec<(usize, usize)>> = table
            .key()
            .iter()
            .map(|k| {
                Some((
                    place(&page.columns, &k.name)?,
                    place(&rows.columns, &k.name)?,
                ))
            })
            .collect();
        let Some(key) = key.filter(|k| !k.is_empty()) else {
            return before;
        };
        let row = |r: usize| {
            let old = page.rows.get(r)?;
            rows.rows
                .iter()
                .position(|new| key.iter().all(|&(a, b)| old.get(a) == new.get(b)))
        };
        let cell =
            |r: usize, c: usize| Some((row(r)?, place(&rows.columns, page.columns.get(c)?)?));
        let edits: BTreeMap<(usize, usize), String> = edits
            .into_iter()
            .filter_map(|((r, c), text)| Some((cell(r, c)?, text)))
            .collect();
        let deletes: BTreeSet<usize> = deletes.into_iter().filter_map(row).collect();
        let editing = editing.and_then(|(r, c, text)| {
            let (r, c) = cell(r, c)?;
            Some((r, c, text))
        });
        let left = before - edits.len() - deletes.len();
        self.edits = edits;
        self.deletes = deletes;
        self.editing = editing;
        left
    }

    /// Says how many changes waiting could not be kept, if any did not:
    /// after the error of the script, not instead of it.
    fn say_left_out(&mut self, left: usize, t: &Strings) {
        if left > 0 {
            let told = fill(t.db_left_out, &[&left]);
            self.error = Some(match self.error.take() {
                Some(e) => format!("{e}\n{told}"),
                None => told,
            });
        }
    }

    /// Reads the page of the table picked again, as it was asked for. The
    /// changes waiting are kept until it comes.
    fn read_again(&mut self) {
        let Some(table) = self.selected.clone() else {
            return;
        };
        let order = self.order.as_ref().map(|(c, up)| (c.as_str(), *up));
        let sql = vyron_db::page_sql(&table, &self.filtered, order, self.offset, PAGE);
        self.page_sql.clone_from(&sql);
        self.send(Job::Page(sql));
    }

    /// The query that counts the rows of the filter of the page.
    fn count_sql(&self) -> String {
        let table = self.selected.as_deref().unwrap_or_default();
        vyron_db::count_sql(table, &self.filtered)
    }

    /// Knows how many rows match the filter: from the page itself when it
    /// is the last one, else counted, after the page.
    fn count_matching(&mut self) {
        let Some(shown) = self.page.as_ref().map(|p| p.rows.len()) else {
            return;
        };
        if self.filtered.is_empty() || self.matching.is_some() {
            return;
        }
        if shown == PAGE {
            let sql = self.count_sql();
            self.send(Job::Count(sql));
        } else if shown > 0 || self.offset == 0 {
            self.matching = Some((self.offset + shown) as u64);
        }
    }

    /// How many rows there are in all, as shown: those of the table, or
    /// those that match the filter.
    fn total(&self) -> String {
        let counted = vyron_db::COUNTED as u64;
        let total = if self.filtered.is_empty() {
            self.table().and_then(|t| t.rows)
        } else {
            self.matching
        };
        match total {
            Some(n) if !self.filtered.is_empty() && n > counted => format!("{counted}+"),
            Some(n) => n.to_string(),
            None => "?".to_owned(),
        }
    }

    /// Picks a table and reads its first page.
    pub fn pick(&mut self, name: &str) {
        if self.selected.as_deref() != Some(name) {
            self.selected = Some(name.to_owned());
            self.filter.clear();
            self.order = None;
            self.offset = 0;
            self.page = None;
        }
        self.read_page();
    }
}

/// A database as a person writes where it is, and it still opens: the one
/// found in the project and the one typed in the address are then the same.
fn typed(source: Source) -> Source {
    match source {
        Source::Sqlite(path) => Source::Sqlite(plain(&path)),
        server => server,
    }
}

impl DatabaseStudioState {
    /// Takes what the search for databases found, once it is over; the
    /// first one is proposed.
    pub fn take_found(&mut self) {
        if let Some(finding) = &self.finding
            && let Some(found) = finding.thread.answer()
        {
            self.cut = found.cut.then(|| finding.looked());
            let found = found.databases.into_iter();
            self.found = found.map(|(source, from)| (typed(source), from)).collect();
            self.finding = None;
        }
        if self.finding.is_none()
            && self.source.is_none()
            && self.address.is_empty()
            && let Some((first, _)) = self.found.first()
        {
            (self.address, self.real) = shown(first);
        }
    }
}

/// An address as it is shown, its password hidden, and as it is.
fn shown(source: &Source) -> (String, String) {
    let real = source.text();
    match source {
        Source::Sqlite(_) => (real.clone(), real),
        Source::Postgres(_) | Source::Mysql(_) => (vyron_db::masked(&real), real),
    }
}

/// The database that an address names: `real` has the password hidden in it.
fn typed_in(address: &str, real: &str) -> Option<Source> {
    Source::parse(&vyron_db::unmasked(address, real))
}

impl DatabaseStudioState {
    /// Opens Database Studio and looks for the project's databases.
    pub fn show(&mut self, app: &dyn Host) {
        let root = app.root();
        let slot = app.repaint();
        let wake = move || {
            if let Some(ctx) = slot.get() {
                ctx.request_repaint();
            }
        };
        let state = self;
        let unread = app.unread();
        let first = matches!(state.unread, Unread::NotRead);
        // One downloaded since is looked for too.
        if root != state.root || !(first || state.unread.is(&unread)) {
            state.unread = unread;
            // Looked for on a thread: a big project never makes the
            // interface wait. Folders Git ignores are left out.
            state.found.clear();
            state.cut = None;
            let ignored = app.ignored_folders();
            state.finding = root.clone().map(|root| {
                let search = Arc::new(vyron_db::Search::default());
                let seen = search.clone();
                let thread = Thread::start(
                    move |_| {
                        let skip = ignored(&root);
                        vyron_db::find_in(&root, &skip, &seen, vyron_db::MAX_LOOKED)
                    },
                    wake,
                );
                Finding { thread, search }
            });
            state.root = root;
        } else {
            state.take_found();
        }
        state.open = true;
    }

    /// The person leaves the project open, for another one or for none: its
    /// databases are neither looked for nor proposed any more. The one that
    /// is open stays, with what was not sent to it: it is theirs.
    pub fn leave(&mut self) {
        let proposed = self.found.first().map(|(first, _)| shown(first).0);
        if self.source.is_none() && proposed.is_some_and(|first| first == self.address) {
            self.address.clear();
        }
        self.finding = None;
        self.found.clear();
        self.cut = None;
        self.unread = Unread::default();
        self.root = None;
    }

    /// Opens a database: a file of the project or a server.
    fn connect(&mut self, source: Source, app: &dyn Host) {
        let source = match source {
            Source::Sqlite(p) if p.is_relative() => {
                Source::Sqlite(self.root.as_ref().map_or(p.clone(), |r| r.join(&p)))
            }
            s => s,
        };
        let source = typed(source);
        // One just typed too: its password was seen long enough.
        (self.address, self.real) = shown(&source);
        // Looked at before the thread, which makes it.
        let is_new = matches!(&source, Source::Sqlite(path) if !path.exists());
        let mut read_only = self.read_only;
        let (jobs, inbox) = std::sync::mpsc::channel::<Job>();
        let opened = source.clone();
        let replies = Task::spawn("vyron-database", &app.repaint(), move |w| {
            let tell = |r: Reply| w.send(r);
            let (mut conn, mut security) = match Conn::open_secured(&opened, read_only) {
                Ok((c, security)) => {
                    tell(Reply::Opened(Ok(security)));
                    (c, security)
                }
                Err(e) => {
                    tell(Reply::Opened(Err(e)));
                    return;
                }
            };
            for job in inbox {
                let reply = match job {
                    Job::Tables => Reply::Tables(conn.tables()),
                    Job::Page(sql) => {
                        let (mut rows, error) = conn.run(&sql, PAGE);
                        let page = match error {
                            Some(e) => Err(e),
                            None => Ok(rows.pop().unwrap_or_default()),
                        };
                        Reply::Page(sql, page)
                    }
                    Job::Count(sql) => {
                        let (rows, _) = conn.run(&sql, 1);
                        let found = rows
                            .last()
                            .and_then(|r| r.rows.first()?.first()?.shown().parse().ok());
                        Reply::Count(sql, found)
                    }
                    // On this thread: what was asked before is done as it
                    // was then, and what is asked after as it is now.
                    Job::Reopen(only) => match Conn::open_secured(&opened, only) {
                        Ok((again, how)) => {
                            conn = again;
                            security = how;
                            read_only = only;
                            Reply::Reopened(only, Ok(security))
                        }
                        Err(e) => Reply::Reopened(read_only, Err(e)),
                    },
                    Job::Run(sql) => {
                        let (rows, error) = conn.run(&sql, KEPT);
                        Reply::Ran(rows, error)
                    }
                    Job::Plan(sql) => Reply::Plan(conn.plan(&sql)),
                    Job::Apply(list) => Reply::Applied(conn.apply(&list)),
                    Job::Audit(tables, sample) => {
                        let mut audit = vyron_db::audit::audit(&mut conn, &tables, sample);
                        // And the connection itself.
                        if let Some(issue) = vyron_db::audit::link(&opened, security) {
                            audit.add(issue);
                        }
                        Reply::Audited(audit)
                    }
                    Job::Health(whole) => Reply::Health(conn.health(whole)),
                    Job::Stop(session) => Reply::Stopped(conn.stop_query(session)),
                    Job::Upkeep(work) => Reply::Kept(
                        work,
                        match work {
                            health::Work::Check => conn.check(),
                            health::Work::Clean => conn.clean(),
                        },
                    ),
                };
                tell(reply);
            }
        });
        let state = self;
        state.is_new = is_new;
        state.worker = Some(Worker { jobs, replies });
        state.busy = 1;
        state.source = Some(source);
        state.tables.clear();
        state.selected = None;
        state.page = None;
        state.pages = 0;
        state.forget_changes();
        state.results.clear();
        state.plan = None;
        state.error = None;
        state.confirm = None;
        state.security = None;
        state.health = Default::default();
        state.audit = tools::AuditState {
            sample: state.audit.sample,
            ..Default::default()
        };
    }

    /// Takes what the database answered, and the answer of the model.
    pub fn poll(&mut self, app: &mut dyn Host) {
        let t = app.strings();
        let mut replies = Vec::new();
        let mut lost = false;
        if let Some(w) = &mut self.worker {
            replies = w.replies.items();
            // The connection's task ends when the database is left, or on a
            // bug: then nothing will answer any more.
            if let Some(ended) = w.replies.poll() {
                replies.extend(w.replies.items());
                lost = ended == Ended::Lost;
            }
        }
        if lost {
            self.worker = None;
            self.busy = 0;
            self.audit.running = false;
            self.health.running = false;
            self.error = Some(fill(t.task_lost, &[&t.db_title]));
        }
        for reply in replies {
            let state = &mut *self;
            state.busy = state.busy.saturating_sub(1);
            if matches!(reply, Reply::Page(..)) {
                state.pages = state.pages.saturating_sub(1);
            }
            match reply {
                Reply::Opened(Ok(security)) => {
                    state.security = security;
                    state.send(Job::Tables);
                }
                Reply::Opened(Err(e)) => {
                    state.worker = None;
                    state.busy = 0;
                    state.error = Some(e);
                }
                Reply::Reopened(read_only, done) => {
                    // The box says how the database is open, whatever was
                    // asked.
                    state.read_only = read_only;
                    match done {
                        Ok(security) => state.security = security,
                        Err(e) => state.error = Some(e),
                    }
                }
                Reply::Tables(Ok(tables)) => {
                    state.tables_read(tables, t);
                    state.tell_file(app, false);
                }
                // The error of a script that stopped matters more.
                Reply::Tables(Err(e)) => {
                    state.error.get_or_insert(e);
                }
                // A page nobody waits for any more: another was asked since.
                Reply::Page(sql, _) if state.pages > 0 || sql != state.page_sql => {}
                Reply::Page(_, Err(e)) => {
                    if std::mem::take(&mut state.reloading) {
                        state.error.get_or_insert(e);
                    } else {
                        state.error = Some(e);
                    }
                }
                Reply::Page(_, Ok(rows)) => {
                    if state.reloading && rows.rows.is_empty() && state.offset > 0 {
                        // There are fewer pages than before.
                        state.offset = 0;
                        state.read_again();
                        continue;
                    }
                    if std::mem::take(&mut state.reloading) {
                        let left = state.keep_changes(&rows);
                        state.say_left_out(left, t);
                    } else {
                        state.error = None;
                        // What was changed meanwhile was so on other rows.
                        state.forget_changes();
                    }
                    state.page = Some(rows);
                    state.count_matching();
                }
                Reply::Count(sql, found) => {
                    if sql == state.count_sql() {
                        state.matching = found;
                    }
                }
                Reply::Plan(Err(e)) => {
                    state.plan = None;
                    state.error = Some(e);
                }
                Reply::Ran(rows, error) => {
                    let changed = rows.iter().any(|r| r.affected.is_some())
                        || rows.iter().any(|r| vyron_db::risk(&r.sql).is_some());
                    state.results = rows;
                    state.error = error;
                    if changed {
                        state.send(Job::Tables);
                        state.tell_file(app, true);
                    }
                }
                Reply::Plan(Ok(steps)) => {
                    state.error = None;
                    state.plan = Some(steps);
                }
                Reply::Applied(Ok(n)) => {
                    app.say(Level::Info, fill(t.db_applied, &[&n]));
                    state.error = None;
                    state.forget_changes();
                    state.send(Job::Tables);
                    state.tell_file(app, true);
                }
                Reply::Applied(Err(e)) => {
                    state.error = Some(e);
                }
                Reply::Audited(audit) => {
                    state.audit.running = false;
                    state.audit.result = Some(audit);
                }
                Reply::Health(seen) => {
                    state.health.running = false;
                    match seen {
                        Ok(seen) => state.health.seen = Some(seen),
                        Err(e) => {
                            // Not asked again for ever.
                            state.health.seen.get_or_insert_default();
                            state.error = Some(e);
                        }
                    }
                }
                Reply::Stopped(done) => {
                    if let Err(e) = done {
                        state.error = Some(e);
                    }
                    state.send(Job::Health(false));
                }
                Reply::Kept(work, done) => {
                    match done {
                        Ok(wrong) => state.health.told = Some((work, wrong)),
                        Err(e) => state.error = Some(e),
                    }
                    if work == health::Work::Clean {
                        state.tell_file(app, true);
                    }
                    state.send(Job::Health(false));
                }
            }
        }
        self.compare.poll(&fill(t.task_lost, &[&t.db_title]));
        let mut done = None;
        if let Some((purpose, job)) = &mut self.ai
            && job.poll()
            && job.done
        {
            done = Some(*purpose);
        }
        if done == Some(Purpose::Write)
            && let Some((_, job)) = &self.ai
            && job.error.is_none()
        {
            let sql = job.code();
            if !sql.is_empty() {
                self.hidden = hides_secret(&sql, &self.ask);
                if self.hidden {
                    self.error = Some(t.ai_answer_hidden.to_owned());
                }
                self.sql = sql;
                self.tab = Tab::Sql;
            }
        }
    }

    /// Tells the window of the file of the database, once it was `written`, or
    /// made. SQLite writes it in its own way: no door is gone through.
    fn tell_file(&mut self, app: &mut dyn Host, written: bool) {
        let Some(Source::Sqlite(path)) = &self.source else {
            return;
        };
        let made = self.is_new && path.exists();
        let what = match made {
            true => What::Created,
            false => What::Written,
        };
        if made || written {
            app.changed(Changes::one(By::Tool, real(path), what));
            self.is_new = false;
        }
    }

    /// Takes the tables read, and reads the page again: the table picked
    /// stays with its filter, its order and its page as long as it has the
    /// columns they need.
    fn tables_read(&mut self, tables: Vec<Table>, t: &Strings) {
        let before = self.table().cloned();
        self.tables = tables;
        self.matching = None;
        self.reloading = true;
        let Some(before) = before.filter(|_| self.table().is_some()) else {
            let left = self.edits.len() + self.deletes.len();
            self.forget_changes();
            self.say_left_out(left, t);
            self.selected = None;
            match self.tables.first().map(|t| t.name.clone()) {
                Some(name) => self.pick(&name),
                None => self.reloading = false,
            }
            return;
        };
        let gone: Vec<String> = {
            let now = self.table().map(|t| t.columns.as_slice()).unwrap_or(&[]);
            before
                .columns
                .into_iter()
                .map(|c| c.name)
                .filter(|name| !now.iter().any(|c| &c.name == name))
                .collect()
        };
        if self.order.as_ref().is_some_and(|(c, _)| gone.contains(c)) {
            self.order = None;
            self.offset = 0;
        }
        if gone.iter().any(|c| vyron_db::names(&self.filtered, c)) {
            self.filter.clear();
            self.filtered.clear();
            self.offset = 0;
        }
        self.read_again();
    }

    /// Runs the SQL of the editor, asking first when it would lose data.
    fn run_sql(&mut self, confirmed: bool, t: &Strings) {
        let state = self;
        let sql = state.sql.trim().to_owned();
        if sql.is_empty() {
            return;
        }
        // Run as it is, the dots would become the password.
        state.hidden &= hides_secret(&sql, "");
        if state.hidden {
            state.error = Some(t.ai_answer_hidden.to_owned());
            return;
        }
        let risks: Vec<Risk> = vyron_db::statements(&sql)
            .iter()
            .filter_map(|s| vyron_db::risk(s))
            .collect();
        if state.read_only && !risks.is_empty() {
            state.error = Some(t.db_read_only_blocks.to_owned());
            return;
        }
        let dangerous = risks.iter().any(|r| *r != Risk::Writes);
        if dangerous && !confirmed {
            state.confirm = Some(sql);
            return;
        }
        state.confirm = None;
        state.history.retain(|h| h != &sql);
        state.history.insert(0, sql.clone());
        state.history.truncate(50);
        state.plan = None;
        state.send(Job::Run(sql));
    }

    /// Audits the open database, in its thread.
    fn start_audit(&mut self) {
        let tables = self.tables.clone();
        self.audit.running = true;
        let sample = self.audit.sample;
        self.send(Job::Audit(tables, sample));
    }

    /// Does what the Health tab asked.
    fn keep_up(&mut self, ask: health::Ask) {
        let job = match ask {
            health::Ask::Look => Job::Health(false),
            health::Ask::Measure => Job::Health(true),
            health::Ask::Work(work) => {
                self.health.told = None;
                Job::Upkeep(work)
            }
            health::Ask::Stop(session) => Job::Stop(session),
            health::Ask::Sql(sql) => {
                self.sql = sql;
                self.tab = Tab::Sql;
                return;
            }
            health::Ask::Pick(table) => {
                self.tab = Tab::Data;
                self.pick(&table);
                return;
            }
        };
        self.error = None;
        self.health.running = true;
        self.send(job);
    }

    /// Asks the model to write, explain or speed up SQL.
    fn ask_ai(&mut self, purpose: Purpose, app: &mut dyn Host) {
        let t = app.strings();
        let state = &*self;
        let engine = state.engine().name();
        let schema = vyron_db::schema_text(&state.tables);
        let (system, question) = match purpose {
            Purpose::Write => (
                fill(t.db_ai_write_system, &[&engine]),
                format!("{schema}\n\n{}", state.ask.trim()),
            ),
            Purpose::Explain => (
                fill(t.db_ai_explain_system, &[&engine]),
                format!("{schema}\n\n```sql\n{}\n```", state.sql.trim()),
            ),
            Purpose::Audit => (
                fill(t.db_audit_ai_system, &[&engine]),
                state
                    .audit
                    .result
                    .as_ref()
                    .map(|a| format!("{schema}\n\n{}", a.markdown(engine)))
                    .unwrap_or_default(),
            ),
            Purpose::Plan => {
                let plan: Vec<String> = state
                    .plan
                    .iter()
                    .flatten()
                    .map(|s| format!("{}{}", "  ".repeat(s.depth), s.detail))
                    .collect();
                (
                    fill(t.db_ai_plan_system, &[&engine]),
                    format!(
                        "{schema}\n\n```sql\n{}\n```\n\n{}",
                        state.sql.trim(),
                        plan.join("\n")
                    ),
                )
            }
        };
        let job = app.ask_ai(&system, question);
        self.ai = Some((purpose, job));
    }
}

/// The window of Database Studio.
///
/// Says whether it was closed, so the editor takes the keys back.
pub fn window(
    state: &mut DatabaseStudioState,
    app: &mut dyn Host,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) -> bool {
    if !state.open {
        return false;
    }
    let mut asked = Asked {
        markdown: Some(app.markdown_view()),
        tools: tools::Asked {
            answer: Some(app.answer_view()),
            ..Default::default()
        },
        ..Asked::default()
    };
    state.take_found();
    if state.finding.is_some() {
        // The number of files looked at moves.
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
    }
    // Mod+Enter runs the SQL, from anywhere in the window.
    if state.tab == Tab::Sql
        && state.worker.is_some()
        && ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter))
    {
        asked.run = Some(false);
    }
    // Escape in a cell being typed in leaves the cell, not the window.
    if state.tab == Tab::Data
        && state.editing.is_some()
        && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
    {
        state.editing = None;
    }
    let subtitle = match &state.source {
        Some(s) => {
            let n = state.tables.iter().filter(|t| !t.view).count();
            let words = if n == 1 {
                t.db_summary_one
            } else {
                t.db_summary
            };
            fill(words, &[&s.label(), &n])
        }
        None => String::new(),
    };
    unread::say(ctx, app, &state.unread);
    let header = modal::show(
        ctx,
        "vyron-database-studio",
        t,
        colors,
        (icons::DATABASE, t.db_title, &subtitle),
        (1280.0, 820.0),
        state.source.as_ref().map(|_| t.pw_refresh),
        |ui| {
            connection(ui, state, t, colors, &mut asked);
            if let Some(e) = &state.error {
                Frame::new()
                    .fill(mix(colors.surface, colors.error, 0.14))
                    .corner_radius(6)
                    .inner_margin(Margin::symmetric(8, 4))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new(e).color(colors.error));
                    });
            }
            if state.source.is_none() || state.worker.is_none() {
                found(ui, state, t, colors, &mut asked);
                return;
            }
            ui.add_space(4.0);
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(230.0);
                    tables(ui, state, t, colors, &mut asked);
                });
                ui.separator();
                ui.vertical(|ui| {
                    tabs(ui, state, t, colors);
                    match state.tab {
                        Tab::Data => data_tab(ui, state, t, colors, &mut asked),
                        Tab::Structure => structure_tab(ui, state, t, colors),
                        Tab::Sql => sql_tab(ui, state, t, colors, &mut asked),
                        Tab::Relations => relations_tab(ui, state, t, colors, &mut asked),
                        Tab::Compare => tools::compare_tab(ui, state, t, colors, &mut asked.tools),
                        Tab::Audit => tools::audit_tab(ui, state, t, colors, &mut asked.tools),
                        Tab::Health => asked.health = health::tab(ui, state, t, colors),
                    }
                });
            });
        },
    );
    if header.refresh {
        if state.worker.is_some() {
            state.error = None;
        }
        state.send(Job::Tables);
    }
    if asked.reopen {
        let read_only = state.read_only;
        state.send(Job::Reopen(read_only));
    }
    if let Some(source) = asked.connect {
        state.connect(source, app);
    }
    let picked = asked.pick.is_some();
    if let Some(name) = asked.pick {
        state.pick(&name);
    }
    if asked.page {
        state.read_page();
    }
    if !vyron_db::one_condition(&state.filter) && (asked.page || picked) {
        state.error = Some(t.db_filter_one.to_owned());
    }
    if let Some(confirmed) = asked.run {
        state.run_sql(confirmed, t);
    }
    if asked.plan {
        let sql = state.sql.clone();
        state.send(Job::Plan(sql));
    }
    if asked.apply {
        let list = state.changes();
        if !list.is_empty() {
            state.send(Job::Apply(list));
        }
    }
    if let Some(purpose) = asked.ai {
        state.ask_ai(purpose, app);
    }
    if let Some(ask) = asked.health {
        state.keep_up(ask);
    }
    tools::act(state, app, ctx, asked.tools, t);
    if let Some(text) = asked.copy {
        ctx.copy_text(text);
        app.say(Level::Info, t.db_copied.to_owned());
    }
    if header.close {
        state.open = false;
        if let Some((_, job)) = &mut state.ai {
            job.stop();
        }
        return true;
    }
    false
}

/// What the window asks the workbench to do.
#[derive(Default)]
struct Asked {
    connect: Option<Source>,
    /// Open the database again, as “Read only” now says.
    reopen: bool,
    pick: Option<String>,
    page: bool,
    run: Option<bool>,
    plan: bool,
    apply: bool,
    ai: Option<Purpose>,
    copy: Option<String>,
    tools: tools::Asked,
    health: Option<health::Ask>,
    /// How the window draws Markdown.
    markdown: Option<MarkdownView>,
}

/// The address, read only, open.
fn connection(
    ui: &mut Ui,
    state: &mut DatabaseStudioState,
    t: &Strings,
    colors: &Palette,
    asked: &mut Asked,
) {
    ui.horizontal(|ui| {
        let label = ui.label(RichText::new(t.db_address).color(colors.text_muted));
        let field = ui
            .add(
                egui::TextEdit::singleline(&mut state.address)
                    .hint_text(t.db_address_hint)
                    .desired_width(520.0)
                    .font(egui::TextStyle::Monospace),
            )
            .labelled_by(label.id);
        let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if (ui.button(t.db_open).clicked() || enter)
            && let Some(source) = typed_in(&state.address, &state.real)
        {
            asked.connect = Some(source);
        }
        if ui
            .checkbox(&mut state.read_only, t.db_read_only)
            .on_hover_text(t.db_read_only_why)
            .changed()
        {
            asked.reopen = true;
        }
        if state.busy > 0 {
            spinner::spinner(ui);
        }
        tools::link_chip(ui, state, t, colors);
    });
}

/// The databases found in the project.
fn found(
    ui: &mut Ui,
    state: &mut DatabaseStudioState,
    t: &Strings,
    colors: &Palette,
    asked: &mut Asked,
) {
    ui.add_space(10.0);
    ui.label(
        RichText::new(t.db_intro)
            .size(12.5)
            .color(colors.text_muted),
    );
    ui.add_space(8.0);
    if let Some(finding) = &state.finding {
        ui.horizontal(|ui| {
            spinner::spinner(ui);
            ui.label(
                RichText::new(fill(t.db_looking, &[&finding.looked()])).color(colors.text_muted),
            );
        });
        return;
    }
    if let Some(looked) = state.cut {
        ui.label(RichText::new(fill(t.db_cut, &[&looked])).color(colors.warning));
        ui.add_space(4.0);
    }
    if state.found.is_empty() {
        if state.cut.is_none() {
            ui.label(RichText::new(t.db_none_found).color(colors.text_muted));
        }
        return;
    }
    ui.label(RichText::new(t.db_found).strong());
    for (i, (source, from)) in state.found.iter().enumerate() {
        ui.horizontal(|ui| {
            chip(ui, source.engine().name(), colors.accent, colors);
            ui.push_id(("found", i), |ui| {
                if ui.button(source.label()).clicked() {
                    asked.connect = Some(source.clone());
                }
            });
            ui.label(
                RichText::new(from.display().to_string())
                    .monospace()
                    .size(11.5)
                    .color(colors.text_muted),
            );
        });
    }
}

/// The tables and views, with their rows.
fn tables(
    ui: &mut Ui,
    state: &mut DatabaseStudioState,
    t: &Strings,
    colors: &Palette,
    asked: &mut Asked,
) {
    ui.add(
        egui::TextEdit::singleline(&mut state.table_find)
            .hint_text(t.db_find_table)
            .desired_width(220.0),
    );
    let find = vyron_core::folded(&state.table_find);
    ScrollArea::vertical()
        .id_salt("vyron-db-tables")
        .max_height(ui.available_height() - 4.0)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for table in &state.tables {
                if !find.is_empty() && !vyron_core::folded(&table.name).contains(&find) {
                    continue;
                }
                let picked = state.selected.as_deref() == Some(table.name.as_str());
                let icon = if table.view { icons::EYE } else { icons::TABLE };
                let count = table.rows.map(|n| n.to_string()).unwrap_or_default();
                let response = ui.horizontal(|ui| {
                    let r = ui.selectable_label(
                        picked,
                        RichText::new(format!("{icon}  {}", table.name)).size(12.5),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(count)
                                .monospace()
                                .size(11.0)
                                .color(colors.text_muted),
                        );
                    });
                    r
                });
                if response.inner.clicked() {
                    asked.pick = Some(table.name.clone());
                    if state.tab == Tab::Relations {
                        state.tab = Tab::Data;
                    }
                }
            }
            if state.tables.is_empty() && state.busy == 0 {
                ui.label(RichText::new(t.db_no_tables).color(colors.text_muted));
            }
        });
}

fn tabs(ui: &mut Ui, state: &mut DatabaseStudioState, t: &Strings, colors: &Palette) {
    ui.horizontal(|ui| {
        for (tab, label) in [
            (Tab::Data, t.db_data),
            (Tab::Structure, t.db_structure),
            (Tab::Sql, t.db_sql),
            (Tab::Relations, t.db_relations),
            (Tab::Compare, t.db_compare),
            (Tab::Audit, t.db_audit),
            (Tab::Health, t.dbh_title),
        ] {
            if ui.selectable_label(state.tab == tab, label).clicked() {
                state.tab = tab;
            }
        }
        if let Some(table) = state.table() {
            ui.add_space(12.0);
            ui.separator();
            let icon = if table.view { icons::EYE } else { icons::TABLE };
            ui.label(RichText::new(icon).color(colors.text_muted));
            ui.label(
                RichText::new(&table.name)
                    .monospace()
                    .strong()
                    .color(colors.accent),
            );
            if table.view {
                chip(ui, t.db_view, colors.info, colors);
            }
        }
    });
    ui.separator();
}

/// The rows of the table picked, a page at a time, editable.
fn data_tab(
    ui: &mut Ui,
    state: &mut DatabaseStudioState,
    t: &Strings,
    colors: &Palette,
    asked: &mut Asked,
) {
    if state.table().is_none() {
        ui.label(RichText::new(t.db_pick_table).color(colors.text_muted));
        return;
    }
    ui.horizontal(|ui| {
        let label = ui.label(RichText::new("WHERE").monospace().color(colors.text_muted));
        let field = ui
            .add(
                egui::TextEdit::singleline(&mut state.filter)
                    .hint_text(t.db_filter_hint)
                    .desired_width(380.0)
                    .font(egui::TextStyle::Monospace),
            )
            .labelled_by(label.id);
        if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            state.offset = 0;
            asked.page = true;
        }
        let shown = state.page.as_ref().map_or(0, |p| p.rows.len());
        let total = state.total();
        if ui
            .add_enabled(state.offset > 0, egui::Button::new("◀"))
            .clicked()
        {
            state.offset = state.offset.saturating_sub(PAGE);
            asked.page = true;
        }
        ui.label(
            RichText::new(fill(
                t.db_rows_of,
                &[
                    &(if shown == 0 { 0 } else { state.offset + 1 }),
                    &(state.offset + shown),
                    &total,
                ],
            ))
            .size(12.0)
            .color(colors.text_muted),
        );
        let more = state
            .page
            .as_ref()
            .is_some_and(|p| p.more || p.rows.len() == PAGE);
        if ui.add_enabled(more, egui::Button::new("▶")).clicked() {
            state.offset += PAGE;
            asked.page = true;
        }
        if !state.editable() {
            let why = if state.read_only {
                t.db_read_only
            } else {
                t.db_no_key
            };
            chip(ui, why, colors.text_muted, colors);
        }
    });
    let pending = state.edits.len() + state.deletes.len();
    if pending > 0 {
        let changes = state.changes();
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(fill(t.db_pending, &[&pending]))
                    .color(colors.warning)
                    .strong(),
            );
            if ui
                .add_enabled(!state.read_only, egui::Button::new(t.db_apply))
                .on_hover_text(changes.join(";\n"))
                .clicked()
            {
                asked.apply = true;
            }
            if ui.button(t.db_discard).clicked() {
                state.edits.clear();
                state.deletes.clear();
                state.editing = None;
            }
            if ui.button(t.db_copy_sql).clicked() {
                asked.copy = Some(format!("{};\n", changes.join(";\n")));
            }
        });
    }
    let Some(page) = state.page.clone() else {
        spinner::spinner(ui);
        return;
    };
    let editable = state.editable();
    let height = ui.available_height() - 4.0;
    let event = grid(
        ui,
        "data",
        &page,
        height,
        Some(&mut *state),
        editable,
        colors,
    );
    match event {
        Some(GridEvent::Sort(c)) => {
            let name = page.columns[c].clone();
            state.order = match &state.order {
                Some((n, true)) if n == &name => Some((name, false)),
                Some((n, false)) if n == &name => None,
                _ => Some((name, true)),
            };
            state.offset = 0;
            asked.page = true;
        }
        Some(GridEvent::Copy(text)) => asked.copy = Some(text),
        None => {}
    }
}

/// What happened in a grid.
enum GridEvent {
    Sort(usize),
    Copy(String),
}

/// The widths of the columns, from what they hold.
fn widths(rows: &Rows) -> Vec<f32> {
    rows.columns
        .iter()
        .enumerate()
        .map(|(c, name)| {
            let longest = rows
                .rows
                .iter()
                .take(60)
                .map(|r| r.get(c).map_or(0, |v| v.shown().chars().count().min(60)))
                .max()
                .unwrap_or(0)
                .max(name.chars().count() + 2);
            (longest as f32 * 7.4 + 22.0).clamp(60.0, 340.0)
        })
        .collect()
}

/// A grid of rows; with `state`, its cells can be changed (double click)
/// and its rows deleted.
fn grid(
    ui: &mut Ui,
    salt: &str,
    rows: &Rows,
    height: f32,
    mut state: Option<&mut DatabaseStudioState>,
    editable: bool,
    colors: &Palette,
) -> Option<GridEvent> {
    const NUMBERS: f32 = 52.0;
    let widths = widths(rows);
    let total = NUMBERS + widths.iter().sum::<f32>();
    let mut event = None;
    let font = FontId::monospace(12.0);
    let order = state.as_ref().and_then(|s| s.order.clone());
    ScrollArea::horizontal()
        .id_salt(("vyron-db-grid-h", salt))
        .max_height(height.max(120.0))
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.set_min_width(total);
            ui.spacing_mut().item_spacing.y = 0.0;
            let (head, _) = ui.allocate_exact_size(vec2(total, ROW + 4.0), Sense::hover());
            ui.painter()
                .rect_filled(head, 4.0, mix(colors.surface, colors.background, 0.6));
            let mut x = head.left() + NUMBERS;
            for (c, w) in widths.iter().enumerate() {
                let r = Rect::from_min_size(pos2(x, head.top()), vec2(*w, head.height()));
                let response = ui
                    .interact(r, ui.scope_id().with((salt, "col", c)), Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Button, true, rows.columns[c].clone())
                });
                if response.hovered() {
                    ui.painter()
                        .rect_filled(r, 2.0, mix(colors.surface, colors.accent, 0.14));
                }
                let arrow = match &order {
                    Some((n, true)) if n == &rows.columns[c] => " ▲",
                    Some((n, false)) if n == &rows.columns[c] => " ▼",
                    _ => "",
                };
                ui.painter().with_clip_rect(r.shrink2(vec2(4.0, 0.0))).text(
                    pos2(r.left() + 8.0, r.center().y),
                    Align2::LEFT_CENTER,
                    format!("{}{arrow}", rows.columns[c]),
                    FontId::proportional(12.5),
                    colors.text,
                );
                if response.clicked() {
                    event = Some(GridEvent::Sort(c));
                }
                x += w;
            }
            ScrollArea::vertical()
                .id_salt(("vyron-db-grid-v", salt))
                .max_height((height - ROW - 4.0).max(80.0))
                .auto_shrink([true, false])
                .show_rows(ui, ROW, rows.rows.len(), |ui, range| {
                    for r in range {
                        let (rect, response) =
                            ui.allocate_exact_size(vec2(total, ROW), Sense::click());
                        let deleted = state.as_ref().is_some_and(|s| s.deletes.contains(&r));
                        let painter = ui.painter().clone();
                        if r % 2 == 1 {
                            painter.rect_filled(
                                rect,
                                0.0,
                                mix(Color32::TRANSPARENT, colors.text, 0.025),
                            );
                        }
                        if deleted {
                            painter.rect_filled(rect, 0.0, mix(colors.surface, colors.error, 0.22));
                        }
                        // The number of the row; with editing, a click there
                        // deletes the row (or takes the deletion back).
                        let number = Rect::from_min_size(rect.min, vec2(NUMBERS, ROW));
                        let first = state.as_ref().map_or(0, |s| s.offset);
                        painter.text(
                            pos2(number.right() - 8.0, number.center().y),
                            Align2::RIGHT_CENTER,
                            if editable && response.hovered() {
                                icons::TRASH.to_owned()
                            } else {
                                (first + r + 1).to_string()
                            },
                            if editable && response.hovered() {
                                FontId::proportional(12.0)
                            } else {
                                FontId::monospace(11.0)
                            },
                            if deleted {
                                colors.error
                            } else {
                                colors.text_muted
                            },
                        );
                        let pointer = response.interact_pointer_pos();
                        if editable
                            && response.clicked()
                            && pointer.is_some_and(|p| number.contains(p))
                            && let Some(s) = state.as_deref_mut()
                            && !s.deletes.remove(&r)
                        {
                            s.deletes.insert(r);
                        }
                        let mut x = rect.left() + NUMBERS;
                        for (c, w) in widths.iter().enumerate() {
                            let cell = Rect::from_min_size(pos2(x, rect.top()), vec2(*w, ROW));
                            let value = &rows.rows[r][c];
                            let edited = state.as_ref().and_then(|s| s.edits.get(&(r, c)).cloned());
                            let typing = state
                                .as_ref()
                                .and_then(|s| s.editing.as_ref())
                                .is_some_and(|(er, ec, _)| *er == r && *ec == c);
                            if typing {
                                if let Some(s) = state.as_deref_mut()
                                    && let Some((_, _, text)) = s.editing.as_mut()
                                {
                                    let field = ui.put(
                                        cell.shrink(1.0),
                                        egui::TextEdit::singleline(text)
                                            .font(egui::TextStyle::Monospace)
                                            .margin(vec2(4.0, 2.0)),
                                    );
                                    field.request_focus();
                                    let done = ui.input(|i| i.key_pressed(egui::Key::Enter));
                                    if done || field.lost_focus() {
                                        let text = text.clone();
                                        if text != value.shown() {
                                            s.edits.insert((r, c), text);
                                        }
                                        s.editing = None;
                                    }
                                }
                            } else {
                                let (shown, colour) = match (&edited, value) {
                                    (Some(text), _) => (text.clone(), colors.warning),
                                    (None, Value::Null) => ("NULL".to_owned(), colors.text_muted),
                                    (None, v) if v.numeric() => (v.shown(), colors.info),
                                    (None, v) => (v.shown(), colors.text),
                                };
                                let shown: String = shown
                                    .chars()
                                    .take(200)
                                    .map(|ch| if ch == '\n' { '⏎' } else { ch })
                                    .collect();
                                let right = edited.is_none() && value.numeric();
                                if edited.is_some() {
                                    painter.rect_filled(
                                        cell,
                                        0.0,
                                        mix(colors.surface, colors.warning, 0.18),
                                    );
                                }
                                let colour = if deleted { colors.text_muted } else { colour };
                                painter.with_clip_rect(cell.shrink2(vec2(6.0, 0.0))).text(
                                    if right {
                                        pos2(cell.right() - 8.0, cell.center().y)
                                    } else {
                                        pos2(cell.left() + 8.0, cell.center().y)
                                    },
                                    if right {
                                        Align2::RIGHT_CENTER
                                    } else {
                                        Align2::LEFT_CENTER
                                    },
                                    shown,
                                    font.clone(),
                                    colour,
                                );
                            }
                            painter.vline(
                                cell.right(),
                                cell.y_range(),
                                egui::Stroke::new(
                                    1.0,
                                    mix(colors.surface, colors.text_muted, 0.12),
                                ),
                            );
                            let here = pointer.is_some_and(|p| cell.contains(p));
                            if response.double_clicked() && here && editable {
                                if let Some(s) = state.as_deref_mut() {
                                    let start = edited.clone().unwrap_or_else(|| value.shown());
                                    s.editing = Some((r, c, start));
                                }
                            } else if response.secondary_clicked() && here {
                                event = Some(GridEvent::Copy(value.shown()));
                            }
                            x += w;
                        }
                        if deleted {
                            // Struck through until it is applied.
                            painter.hline(
                                (rect.left() + NUMBERS)..=x,
                                rect.center().y,
                                egui::Stroke::new(1.0, colors.error),
                            );
                        }
                    }
                });
        });
    event
}

/// The columns, keys and indexes of the table picked.
fn structure_tab(ui: &mut Ui, state: &DatabaseStudioState, t: &Strings, colors: &Palette) {
    let Some(table) = state.table() else {
        ui.label(RichText::new(t.db_pick_table).color(colors.text_muted));
        return;
    };
    ScrollArea::vertical()
        .id_salt("vyron-db-structure")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            egui::Grid::new("vyron-db-columns")
                .striped(true)
                .spacing(vec2(18.0, 6.0))
                .show(ui, |ui| {
                    for head in [t.db_column, t.db_type, t.db_null, t.db_default, t.db_refers] {
                        ui.label(RichText::new(head).strong().color(colors.text_muted));
                    }
                    ui.end_row();
                    for c in &table.columns {
                        ui.horizontal(|ui| {
                            if c.primary {
                                ui.label(RichText::new(icons::KEY).color(colors.warning))
                                    .on_hover_text(t.db_primary);
                            }
                            ui.label(RichText::new(&c.name).monospace().strong());
                        });
                        ui.label(RichText::new(&c.ty).monospace().color(colors.info));
                        // A primary key never holds NULL, whatever the database says.
                        if c.nullable && !c.primary {
                            ui.label(RichText::new(icons::CHECK).color(colors.text_muted));
                        } else {
                            ui.label("");
                        }
                        ui.label(
                            RichText::new(c.default.clone().unwrap_or_default())
                                .monospace()
                                .color(colors.text_muted),
                        );
                        match &c.refers {
                            Some((rt, rc)) => {
                                ui.label(
                                    RichText::new(format!("→ {rt}.{rc}"))
                                        .monospace()
                                        .color(colors.accent),
                                );
                            }
                            None => {
                                ui.label("");
                            }
                        }
                        ui.end_row();
                    }
                });
            ui.add_space(12.0);
            ui.label(RichText::new(t.db_indexes).strong());
            if table.indexes.is_empty() {
                ui.label(RichText::new(t.db_no_indexes).color(colors.text_muted));
            }
            for i in &table.indexes {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&i.name).monospace());
                    ui.label(
                        RichText::new(format!("({})", i.columns.join(", ")))
                            .monospace()
                            .color(colors.info),
                    );
                    if i.unique {
                        chip(ui, t.db_unique, colors.accent, colors);
                    }
                });
            }
        });
}

/// The SQL editor, its results, its plan, and the model.
fn sql_tab(
    ui: &mut Ui,
    state: &mut DatabaseStudioState,
    t: &'static Strings,
    colors: &Palette,
    asked: &mut Asked,
) {
    // Ask in words.
    ui.horizontal(|ui| {
        ui.label(RichText::new(icons::SPARKLE).color(colors.accent));
        let field = ui.add(
            egui::TextEdit::singleline(&mut state.ask)
                .hint_text(t.db_ask_hint)
                .desired_width(ui.available_width() - 150.0),
        );
        let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let busy = state.ai.as_ref().is_some_and(|(_, j)| !j.done);
        if ui
            .add_enabled(
                !busy && !state.ask.trim().is_empty(),
                egui::Button::new(t.db_ask),
            )
            .clicked()
            || (enter && !busy && !state.ask.trim().is_empty())
        {
            asked.ai = Some(Purpose::Write);
        }
    });
    let editor_height = 150.0;
    ScrollArea::vertical()
        .id_salt("vyron-db-sql")
        .max_height(editor_height)
        .show(ui, |ui| {
            ui.add(
                egui::TextEdit::multiline(&mut state.sql)
                    .code_editor()
                    .hint_text(t.db_sql_hint)
                    .desired_rows(7)
                    .desired_width(f32::INFINITY),
            );
        });
    ui.horizontal(|ui| {
        let empty = state.sql.trim().is_empty();
        if ui
            .add_enabled(
                !empty,
                egui::Button::new(format!("{}  {}", icons::PLAY, t.db_run)),
            )
            .on_hover_text("Ctrl+Enter")
            .clicked()
        {
            asked.run = Some(false);
        }
        if ui
            .add_enabled(!empty, egui::Button::new(t.db_plan))
            .clicked()
        {
            asked.plan = true;
        }
        if ui
            .add_enabled(!empty, egui::Button::new(t.db_explain))
            .clicked()
        {
            asked.ai = Some(Purpose::Explain);
        }
        if !state.history.is_empty() {
            egui::ComboBox::from_id_salt("vyron-db-history")
                .selected_text(t.db_history)
                .width(120.0)
                .show_ui(ui, |ui| {
                    for h in state.history.clone() {
                        let one: String = h.split_whitespace().collect::<Vec<_>>().join(" ");
                        let one: String = one.chars().take(80).collect();
                        if ui.selectable_label(false, one).clicked() {
                            state.sql = h;
                        }
                    }
                });
        }
        // The worst of the script.
        if let Some(r) = vyron_db::statements(&state.sql)
            .iter()
            .filter_map(|s| vyron_db::risk(s))
            .max()
        {
            let (text, colour) = match r {
                Risk::Writes => (t.db_risk_writes.to_owned(), colors.warning),
                Risk::Converts => (t.db_cmp_loses.to_owned(), colors.error),
                Risk::Everything(v) => (fill(t.db_risk_everything, &[&v]), colors.error),
                Risk::Destroys(v) => (fill(t.db_risk_destroys, &[&v]), colors.error),
            };
            chip(ui, &text, colour, colors);
        }
    });
    // The question is about the SQL as it was: changed, it is asked again
    // when it is run.
    if state.confirm.as_deref() != Some(state.sql.trim()) {
        state.confirm = None;
    }
    if state.confirm.is_some() {
        Frame::new()
            .fill(mix(colors.surface, colors.error, 0.14))
            .corner_radius(6)
            .inner_margin(Margin::symmetric(8, 6))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(t.db_confirm).color(colors.error).strong());
                    if ui.button(t.db_run_anyway).clicked() {
                        asked.run = Some(true);
                    }
                    if ui.button(t.db_cancel).clicked() {
                        state.confirm = None;
                    }
                });
            });
    }
    // The answer of the model.
    if let Some((_, job)) = &state.ai {
        vyron_panel::ai_job::sent(ui, job, t, colors);
    }
    if let Some((purpose, job)) = &state.ai
        && (*purpose != Purpose::Write || job.error.is_some() || !job.done)
    {
        Frame::new()
            .fill(mix(colors.surface, colors.accent, 0.07))
            .corner_radius(6)
            .inner_margin(Margin::same(8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ScrollArea::vertical()
                    .id_salt("vyron-db-ai")
                    .max_height(170.0)
                    .show(ui, |ui| {
                        if let Some(e) = &job.error {
                            ui.label(RichText::new(e).color(colors.error));
                        } else if job.answer.is_empty() {
                            ui.horizontal(|ui| {
                                spinner::spinner(ui);
                                ui.label(RichText::new(t.db_thinking).color(colors.text_muted));
                            });
                        } else if let Some(markdown) = asked.markdown {
                            markdown(ui, &job.answer, t, colors);
                        }
                    });
            });
    }
    if let Some(plan) = &state.plan {
        plan_view(ui, plan, t, colors, asked);
    }
    results(ui, state, t, colors, asked);
}

/// The plan of the query, its full scans pointed out.
fn plan_view(ui: &mut Ui, plan: &[Step], t: &Strings, colors: &Palette, asked: &mut Asked) {
    Frame::new()
        .fill(colors.background)
        .corner_radius(6)
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(t.db_plan).strong());
                if ui.small_button(t.db_plan_ai).clicked() {
                    asked.ai = Some(Purpose::Plan);
                }
            });
            for s in plan {
                ui.horizontal(|ui| {
                    ui.add_space(s.depth as f32 * 18.0);
                    let colour = if s.full_scan {
                        colors.warning
                    } else {
                        colors.text
                    };
                    ui.label(
                        RichText::new(&s.detail)
                            .monospace()
                            .size(12.0)
                            .color(colour),
                    );
                    if let Some(table) = &s.table {
                        chip(ui, &fill(t.db_full_scan, &[table]), colors.warning, colors);
                    }
                });
            }
        });
}

/// What the statements gave.
fn results(
    ui: &mut Ui,
    state: &mut DatabaseStudioState,
    t: &Strings,
    colors: &Palette,
    asked: &mut Asked,
) {
    let results = state.results.clone();
    let engine = state.engine();
    let table = state
        .selected
        .clone()
        .unwrap_or_else(|| "result".to_owned());
    for (i, r) in results.iter().enumerate() {
        ui.horizontal(|ui| {
            let took = vyron_panel::took(t, r.took);
            match r.affected {
                Some(n) if r.columns.is_empty() => {
                    ui.label(
                        RichText::new(fill(t.db_affected, &[&n, &took])).color(colors.success),
                    );
                }
                _ => {
                    let more = if r.more { "+" } else { "" };
                    ui.label(
                        RichText::new(fill(
                            t.db_returned,
                            &[&format!("{}{more}", r.rows.len()), &took],
                        ))
                        .color(colors.text_muted),
                    );
                    ui.push_id(("export", i), |ui| {
                        if ui.small_button("CSV").clicked() {
                            asked.copy = Some(vyron_db::csv(r));
                        }
                        if ui.small_button("JSON").clicked() {
                            asked.copy = Some(vyron_db::json(r));
                        }
                        if ui.small_button("INSERT").clicked() {
                            asked.copy = Some(vyron_db::inserts(r, &table, engine));
                        }
                    });
                }
            }
        });
        if !r.columns.is_empty() {
            let height =
                (ui.available_height() - 8.0).min(ROW * (r.rows.len() as f32 + 2.0) + 10.0);
            if let Some(GridEvent::Copy(text)) = grid(
                ui,
                &format!("result-{i}"),
                r,
                height.max(90.0),
                None,
                false,
                colors,
            ) {
                asked.copy = Some(text);
            }
        }
    }
}

/// The tables as boxes, and their foreign keys as lines.
fn relations_tab(
    ui: &mut Ui,
    state: &mut DatabaseStudioState,
    t: &Strings,
    colors: &Palette,
    asked: &mut Asked,
) {
    if state.tables.is_empty() {
        ui.label(RichText::new(t.db_no_tables).color(colors.text_muted));
        return;
    }
    const W: f32 = 210.0;
    const LINE: f32 = 17.0;
    const SHOWN: usize = 10;
    let n = state.tables.len();
    let per_row = (n as f32).sqrt().ceil().max(1.0) as usize;
    let height_of = |t: &Table| (t.columns.len().min(SHOWN) as f32 + 1.6) * LINE + 10.0;
    ScrollArea::both()
        .id_salt("vyron-db-relations")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let origin = ui.cursor().min + vec2(10.0, 10.0);
            // Where each box goes: a grid, each row as tall as its tallest.
            let mut boxes: Vec<Rect> = Vec::new();
            let mut y = origin.y;
            for chunk in state.tables.chunks(per_row) {
                let tallest = chunk.iter().map(height_of).fold(0.0, f32::max);
                for (k, table) in chunk.iter().enumerate() {
                    let x = origin.x + k as f32 * (W + 70.0);
                    boxes.push(Rect::from_min_size(pos2(x, y), vec2(W, height_of(table))));
                }
                y += tallest + 50.0;
            }
            let full = boxes
                .iter()
                .fold(Rect::NOTHING, |a, b| a.union(*b))
                .expand(10.0);
            ui.allocate_rect(full, Sense::hover());
            let painter = ui.painter();
            // The keys first, under the boxes.
            for (i, table) in state.tables.iter().enumerate() {
                for (k, c) in table.columns.iter().enumerate().take(SHOWN) {
                    let Some((rt, _)) = &c.refers else { continue };
                    let Some(j) = state.tables.iter().position(|t| &t.name == rt) else {
                        continue;
                    };
                    let from = boxes[i];
                    let to = boxes[j];
                    let start_y = from.top() + (k as f32 + 1.6) * LINE + 4.0;
                    let (start, end) = if to.center().x >= from.center().x {
                        (
                            pos2(from.right(), start_y),
                            pos2(to.left(), to.top() + LINE * 0.8),
                        )
                    } else {
                        (
                            pos2(from.left(), start_y),
                            pos2(to.right(), to.top() + LINE * 0.8),
                        )
                    };
                    let bend = (end.x - start.x).abs().max(60.0) * 0.5;
                    let dir = if end.x >= start.x { 1.0 } else { -1.0 };
                    let curve = egui::epaint::CubicBezierShape::from_points_stroke(
                        [
                            start,
                            pos2(start.x + bend * dir, start.y),
                            pos2(end.x - bend * dir, end.y),
                            end,
                        ],
                        false,
                        Color32::TRANSPARENT,
                        egui::Stroke::new(1.5, mix(colors.surface, colors.accent, 0.7)),
                    );
                    painter.add(curve);
                    painter.circle_filled(end, 3.5, colors.accent);
                }
            }
            for (i, table) in state.tables.iter().enumerate() {
                let r = boxes[i];
                let picked = state.selected.as_deref() == Some(table.name.as_str());
                painter.rect_filled(r, 8.0, colors.background);
                painter.rect_stroke(
                    r,
                    8.0,
                    egui::Stroke::new(
                        if picked { 2.0 } else { 1.0 },
                        if picked {
                            colors.accent
                        } else {
                            mix(colors.surface, colors.text_muted, 0.4)
                        },
                    ),
                    egui::StrokeKind::Inside,
                );
                let head = Rect::from_min_size(r.min, vec2(W, LINE * 1.4));
                painter.rect_filled(head, 8.0, mix(colors.background, colors.accent, 0.16));
                painter.text(
                    pos2(head.left() + 8.0, head.center().y),
                    Align2::LEFT_CENTER,
                    format!(
                        "{}  {}",
                        if table.view { icons::EYE } else { icons::TABLE },
                        table.name
                    ),
                    FontId::proportional(13.0),
                    colors.text,
                );
                for (k, c) in table.columns.iter().enumerate().take(SHOWN) {
                    let y = r.top() + (k as f32 + 1.6) * LINE + 4.0;
                    let mark = if c.primary {
                        "🔑"
                    } else if c.refers.is_some() {
                        "→"
                    } else {
                        " "
                    };
                    painter.text(
                        pos2(r.left() + 8.0, y),
                        Align2::LEFT_CENTER,
                        format!("{mark} {}", c.name),
                        FontId::monospace(11.5),
                        if c.primary {
                            colors.warning
                        } else {
                            colors.text
                        },
                    );
                    painter.text(
                        pos2(r.right() - 8.0, y),
                        Align2::RIGHT_CENTER,
                        c.ty.to_lowercase(),
                        FontId::monospace(10.5),
                        colors.text_muted,
                    );
                }
                if table.columns.len() > SHOWN {
                    painter.text(
                        pos2(r.left() + 8.0, r.bottom() - 8.0),
                        Align2::LEFT_CENTER,
                        fill(t.db_more_columns, &[&(table.columns.len() - SHOWN)]),
                        FontId::proportional(10.5),
                        colors.text_muted,
                    );
                }
                let response = ui
                    .interact(r, ui.scope_id().with(("table-box", i)), Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Button, true, table.name.clone())
                });
                if response.clicked() {
                    asked.pick = Some(table.name.clone());
                    state.tab = Tab::Data;
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::{Folder, Stage};
    use egui::{Key, Modifiers};
    use vyron_panel::ai_job::Piece;
    use vyron_panel::fake::Fake;

    /// The studio on stage, and what it copied last.
    #[derive(Default)]
    pub(crate) struct Bench {
        pub(crate) studio: DatabaseStudioState,
        pub(crate) copied: String,
    }

    /// Writes a SQLite file of a test.
    pub(crate) fn database(folder: &Folder, name: &str, sql: &str) -> PathBuf {
        let path = folder.0.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        ask(&path, sql);
        path
    }

    /// Runs SQL on a file, beside the studio; the rows of its last
    /// statement, as they are shown.
    pub(crate) fn ask(path: &std::path::Path, sql: &str) -> Vec<Vec<String>> {
        let mut conn = Conn::open(&Source::Sqlite(path.to_path_buf()), false).unwrap();
        let (rows, error) = conn.run(sql, 1000);
        assert_eq!(error, None);
        let rows = rows.into_iter().next_back().unwrap_or_default().rows;
        rows.iter()
            .map(|r| r.iter().map(Value::shown).collect())
            .collect()
    }

    /// A shop: its customers and their orders, without a view.
    pub(crate) const SHOP: &str = "
        CREATE TABLE customers (
            id INTEGER PRIMARY KEY, name TEXT NOT NULL, email TEXT, city TEXT DEFAULT 'Lyon');
        CREATE UNIQUE INDEX customers_email ON customers (email);
        INSERT INTO customers VALUES
            (1, 'Nora Petit', 'nora@example.com', 'Lyon'),
            (2, 'Hugo Blanc', 'hugo@example.com', 'Nantes'),
            (3, 'Anna Roux', NULL, 'Lyon');
        CREATE TABLE orders (
            id INTEGER PRIMARY KEY, customer_id INTEGER NOT NULL REFERENCES customers (id),
            total REAL);
        INSERT INTO orders VALUES (10, 1, 42.5), (11, 1, 7.25), (12, 2, 99.75), (13, 3, 15.5);";

    /// Opens the studio on the project, then its `shop.db` in a click, as
    /// found; to change it, “Read only” is unticked first.
    pub(crate) fn opened(folder: &Folder, read_only: bool) -> Stage<Bench> {
        let host = Fake::on(&folder.0);
        let mut bench = Bench::default();
        bench.studio.show(&host);
        let mut stage = Stage::with(host, bench, |ui, bench, host, t, colors| {
            let ctx = ui.ctx().clone();
            bench.studio.poll(host);
            let closed = window(&mut bench.studio, host, &ctx, t, colors);
            ctx.output(|o| {
                for command in &o.commands {
                    if let egui::OutputCommand::CopyText(text) = command {
                        bench.copied.clone_from(text);
                    }
                }
            });
            closed
        });
        // An image of a stage lasts a quarter of a second, a click seven of
        // them: two in a row make a double click, three do not.
        stage
            .ctx()
            .options_mut(|o| o.input_options.max_double_click_delay = 2.0);
        stage.wait(|p| p.view.studio.finding.is_none());
        stage.assert_shows(&["Databases found in the project"]);
        if !read_only {
            stage.click("Read only");
        }
        stage.click("shop.db");
        settled(&mut stage);
        stage
    }

    /// Waits until the database has answered everything it was asked.
    pub(crate) fn settled(stage: &mut Stage<Bench>) {
        stage.wait(|p| p.view.studio.busy == 0);
    }

    /// Those of `texts` on screen, in the order they are drawn.
    fn in_order(stage: &Stage<Bench>, texts: &[&str]) -> Vec<String> {
        let mut shown = stage.texts();
        shown.retain(|s| texts.contains(&s.as_str()));
        shown
    }

    #[test]
    fn a_database_found_opens_in_a_click_and_its_rows_are_sorted_and_filtered() {
        let folder = Folder::with(&[]);
        database(&folder, "data/shop.db", SHOP);
        let mut stage = opened(&folder, true);
        // The first table, its rows, and how many each table has.
        stage.assert_shows(&[
            "shop.db · 2 tables",
            "customers",
            "Nora Petit",
            "hugo@example.com",
            "NULL",
            "rows 1–3 of 3",
        ]);
        let reads = |stage: &Stage<Bench>, text: &str| stage.texts().iter().any(|s| s == text);
        assert!(reads(&stage, "4"), "the count of the orders, in the list");
        stage.click("orders");
        settled(&mut stage);
        stage.assert_shows(&["customer_id", "rows 1–4 of 4"]);
        stage.assert_hides(&["Nora Petit"]);
        // Sorted by a column, up then down.
        let totals = ["42.5", "7.25", "99.75", "15.5"];
        assert_eq!(in_order(&stage, &totals), totals);
        stage.click("total");
        settled(&mut stage);
        stage.assert_shows(&["total ▲"]);
        assert_eq!(in_order(&stage, &totals), ["7.25", "15.5", "42.5", "99.75"]);
        stage.click("total ▲");
        settled(&mut stage);
        assert_eq!(in_order(&stage, &totals), ["99.75", "42.5", "15.5", "7.25"]);
        // Only the rows of a condition.
        stage.write("condition, e.g.", "total > 20");
        stage.key(Key::Enter, Modifiers::NONE);
        settled(&mut stage);
        assert_eq!(in_order(&stage, &totals), ["99.75", "42.5"]);
        // A condition that is wrong is said, with the words of the database.
        stage.write("total > 20", "price > 20");
        stage.key(Key::Enter, Modifiers::NONE);
        settled(&mut stage);
        stage.assert_shows(&["no such column: price"]);
    }

    #[test]
    fn a_long_table_is_read_a_page_at_a_time() {
        let folder = Folder::with(&[]);
        let sql = "CREATE TABLE visits (id INTEGER PRIMARY KEY, page TEXT);
            WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 250)
            INSERT INTO visits SELECT i, 'page-' || i FROM n;";
        database(&folder, "shop.db", sql);
        let mut stage = opened(&folder, true);
        let reads = |stage: &Stage<Bench>, text: &str| stage.texts().iter().any(|s| s == text);
        stage.assert_shows(&["rows 1–200 of 250"]);
        assert!(reads(&stage, "page-1"));
        stage.click("▶");
        settled(&mut stage);
        stage.assert_shows(&["rows 201–250 of 250"]);
        assert!(reads(&stage, "page-201") && !reads(&stage, "page-1"));
        stage.click("◀");
        settled(&mut stage);
        stage.assert_shows(&["rows 1–200 of 250"]);
        assert!(reads(&stage, "page-1") && !reads(&stage, "page-201"));
    }

    /// A double click on a cell, its new text, Enter.
    fn type_in(stage: &mut Stage<Bench>, cell: &str, text: &str) {
        // Long enough after the last click not to make one with it.
        stage.draw();
        stage.draw();
        stage.click(cell);
        stage.click(cell);
        stage.write(cell, text);
        stage.key(Key::Enter, Modifiers::NONE);
    }

    #[test]
    fn cells_and_rows_changed_wait_then_are_written_in_the_file() {
        let folder = Folder::with(&[]);
        let path = database(&folder, "shop.db", SHOP);
        let rows = |sql: &str| ask(&path, sql);
        let mut stage = opened(&folder, false);
        type_in(&mut stage, "Nantes", "Brest");
        stage.assert_shows(&["Brest", "1 change waiting"]);
        // A click on the number of a row deletes it: the row of Anna.
        let anna = stage.placed();
        let anna = &anna.iter().find(|(s, _)| s == "Anna Roux").unwrap().1;
        let number = stage.placed();
        let number = number
            .iter()
            .find(|(s, r)| s == "3" && (r.center().y - anna.center().y).abs() < 4.0)
            .unwrap();
        stage.click_at(number.1.center());
        stage.assert_shows(&["2 changes waiting"]);
        stage.click("Copy the SQL");
        assert_eq!(
            stage.view().copied,
            "UPDATE \"customers\" SET \"city\" = 'Brest' WHERE \"id\" = 2;\n\
             DELETE FROM \"customers\" WHERE \"id\" = 3;\n"
        );
        // Nothing is written before it is applied; discarded, all is back.
        assert_eq!(
            rows("SELECT city FROM customers WHERE id = 2"),
            [["Nantes"]]
        );
        stage.click("Discard");
        stage.assert_shows(&["Nantes"]);
        stage.assert_hides(&["Brest", "changes waiting"]);
        // Again, and applied.
        type_in(&mut stage, "Nantes", "Brest");
        stage.click("Apply (in one transaction)");
        settled(&mut stage);
        assert_eq!(rows("SELECT city FROM customers WHERE id = 2"), [["Brest"]]);
        assert_eq!(stage.host().said[1].1, "1 row changed.");
        stage.assert_shows(&["Brest"]);
        stage.assert_hides(&["changes waiting", "Nantes"]);
    }

    /// The window is told when a file of the project is made or written, and
    /// only then.
    #[test]
    fn a_database_that_is_written_is_told() {
        let folder = Folder::with(&[]);
        database(&folder, "shop.db", SHOP);
        let mut stage = opened(&folder, false);
        assert_eq!(stage.host().changes, []);
        let run = |stage: &mut Stage<Bench>, sql: &str| {
            stage.view().studio.sql = sql.into();
            stage.view().studio.run_sql(true, &vyron_core::i18n::EN);
            settled(stage);
            std::mem::take(&mut stage.host().changes)
        };
        let written = |name: &str, what| {
            let path = real(&folder.0).join(name);
            [Changes::one(By::Tool, path, what)]
        };
        assert_eq!(run(&mut stage, "SELECT city FROM customers"), []);
        let sql = "UPDATE customers SET city = 'Brest' WHERE id = 2";
        assert_eq!(run(&mut stage, sql), written("shop.db", What::Written));

        // One that was not there.
        let new = folder.0.join("new.db").display().to_string();
        stage.view().studio.address = new;
        stage.click("Open");
        settled(&mut stage);
        let mut told = std::mem::take(&mut stage.host().changes);
        told.extend(run(&mut stage, "CREATE TABLE notes (id INTEGER)"));
        assert_eq!(told[0], written("new.db", What::Created)[0], "{told:?}");
        assert!(told[1..].iter().all(|c| c.files[0].what == What::Written));
    }

    #[test]
    fn the_structure_tells_the_types_the_defaults_the_keys_and_the_indexes() {
        let folder = Folder::with(&[]);
        database(&folder, "shop.db", SHOP);
        let mut stage = opened(&folder, true);
        stage.click("Structure");
        stage.assert_shows(&[
            "email",
            "INTEGER",
            "'Lyon'",
            "customers_email",
            "(email)",
            "unique",
        ]);
        // Only the key has its mark, and what may be NULL a tick.
        let count = |stage: &Stage<Bench>, icon: &str| {
            let texts = stage.texts();
            texts.iter().filter(|s| s.as_str() == icon).count()
        };
        assert_eq!(count(&stage, icons::KEY), 1);
        assert_eq!(count(&stage, icons::CHECK), 2);
        // The table picked on the left is the one described.
        stage.click("orders");
        settled(&mut stage);
        stage.assert_shows(&["customer_id", "REAL", "→ customers.id", "No index."]);
        stage.assert_hides(&["customers_email", "'Lyon'"]);
        assert_eq!(count(&stage, icons::CHECK), 1);
    }

    #[test]
    fn sql_is_run_its_plan_read_and_its_rows_copied() {
        let folder = Folder::with(&[]);
        database(&folder, "shop.db", SHOP);
        let mut stage = opened(&folder, true);
        stage.click("SQL");
        let query = "SELECT c.name, sum(o.total) AS spent FROM orders o \
             JOIN customers c ON c.id = o.customer_id GROUP BY c.id ORDER BY spent DESC";
        stage.write("SELECT …", query);
        stage.key(Key::Enter, Modifiers::COMMAND);
        settled(&mut stage);
        stage.assert_shows(&["3 rows · ", "spent"]);
        assert_eq!(
            in_order(&stage, &["Nora Petit", "49.75", "Hugo Blanc", "99.75"]),
            ["Hugo Blanc", "99.75", "Nora Petit", "49.75"]
        );
        stage.click("CSV");
        assert_eq!(
            stage.view().copied,
            "name,spent\nHugo Blanc,99.75\nNora Petit,49.75\nAnna Roux,15.5\n"
        );
        // The plan says which table is read whole, and which by its key.
        stage.click("Query plan");
        settled(&mut stage);
        let plan = stage.view().studio.plan.clone().unwrap();
        let whole: Vec<_> = plan.iter().filter_map(|s| s.table.clone()).collect();
        assert_eq!(whole.len(), 1, "{plan:?}");
        stage.assert_shows(&["SCAN ", "SEARCH ", &format!("reads all of {}", whole[0])]);
        // The model is asked with the schema, the query and its plan.
        stage.host().answer = "An index on customer_id would help.".into();
        stage.click("Why is it slow? (AI)");
        let asked = stage.host().asked.pop().unwrap();
        for part in ["customer_id", "sum(o.total)", "SCAN "] {
            assert!(asked.contains(part), "{asked}");
        }
        stage.assert_shows(&["An index on customer_id would help."]);
    }

    #[test]
    fn sql_that_loses_data_is_refused_read_only_then_asked_twice() {
        let folder = Folder::with(&[]);
        let path = database(&folder, "shop.db", SHOP);
        let left = || ask(&path, "SELECT count(*) FROM orders");
        let mut stage = opened(&folder, true);
        stage.click("SQL");
        stage.write("SELECT …", "DELETE FROM orders");
        stage.assert_shows(&["DELETE without WHERE: every row"]);
        stage.click("Run");
        stage.assert_shows(&["The database is open read only"]);
        assert_eq!(left(), [["4"]]);
        // Opened again to be changed: asked first, then done.
        stage.click("Read only");
        stage.click("Open");
        settled(&mut stage);
        stage.click("Run");
        settled(&mut stage);
        stage.assert_shows(&["This statement touches every row"]);
        assert_eq!(left(), [["4"]]);
        stage.click("Run anyway");
        settled(&mut stage);
        stage.assert_shows(&["4 rows changed · "]);
        stage.assert_hides(&["This statement touches every row"]);
        assert_eq!(left(), [["0"]]);
    }

    /// Puts SQL in the editor and runs it.
    fn run(stage: &mut Stage<Bench>, sql: &str) {
        stage.view().studio.sql = sql.to_owned();
        stage.view().studio.tab = Tab::Sql;
        stage.draw();
        stage.click("Run");
        settled(stage);
    }

    #[test]
    fn the_risk_shown_is_the_worst_of_the_script() {
        let folder = Folder::with(&[]);
        database(&folder, "shop.db", SHOP);
        let mut stage = opened(&folder, true);
        stage.click("SQL");
        stage.write("SELECT …", "SELECT 1; INSERT INTO orders VALUES (1, 1, 1)");
        stage.assert_shows(&["changes data"]);
        stage.view().studio.sql =
            "SELECT 1; DELETE FROM orders; DROP TABLE orders; UPDATE orders SET total = 1".into();
        stage.draw();
        stage.assert_shows(&["DROP: lost for good"]);
        stage.assert_hides(&["changes data", "every row"]);
        stage.view().studio.sql =
            "ALTER TABLE orders ALTER COLUMN total TYPE integer; INSERT INTO orders VALUES (1, 1, 1)"
                .into();
        stage.draw();
        stage.assert_shows(&["loses data"]);
    }

    #[test]
    fn escape_in_a_cell_leaves_the_cell_then_closes_the_studio() {
        let folder = Folder::with(&[]);
        database(&folder, "shop.db", SHOP);
        let mut stage = opened(&folder, false);
        stage.draw();
        stage.click("Nantes");
        stage.click("Nantes");
        stage.write("Nantes", "Brest");
        assert!(stage.view().studio.editing.is_some());
        stage.key(Key::Escape, Modifiers::NONE);
        assert!(!stage.closed(), "only the cell is left");
        assert_eq!(stage.view().studio.editing, None);
        stage.assert_shows(&["Nantes"]);
        stage.assert_hides(&["Brest", "changes waiting"]);
        stage.key(Key::Escape, Modifiers::NONE);
        assert!(stage.closed());
    }

    #[test]
    fn the_error_of_a_script_stays_once_the_tables_are_read_again() {
        let folder = Folder::with(&[]);
        let path = database(&folder, "shop.db", SHOP);
        let mut stage = opened(&folder, false);
        run(
            &mut stage,
            "UPDATE orders SET total = 1 WHERE id = 10; SELECT nope FROM orders;
             UPDATE orders SET total = 2 WHERE id = 11",
        );
        stage.assert_shows(&["1 row changed", "no such column: nope"]);
        assert_eq!(
            ask(&path, "SELECT total FROM orders WHERE id < 12"),
            [["1"], ["7.25"]]
        );
        // Then a page asked for by the person is read, and it goes.
        stage.click("Data");
        stage.click("city");
        settled(&mut stage);
        stage.assert_hides(&["no such column"]);
    }

    #[test]
    fn under_a_filter_the_total_is_that_of_the_rows_that_match() {
        let folder = Folder::with(&[]);
        let sql = "CREATE TABLE visits (id INTEGER PRIMARY KEY, page TEXT);
            WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 700)
            INSERT INTO visits SELECT i, 'page-' || i FROM n;";
        let path = database(&folder, "shop.db", sql);
        let mut stage = opened(&folder, false);
        stage.write("condition, e.g.", "id = 2");
        stage.key(Key::Enter, Modifiers::NONE);
        settled(&mut stage);
        stage.assert_shows(&["rows 1–1 of 1"]);
        // More than a page: counted.
        stage.write("id = 2", "id > 200");
        stage.key(Key::Enter, Modifiers::NONE);
        settled(&mut stage);
        stage.assert_shows(&["rows 1–200 of 500"]);
        stage.click("▶");
        settled(&mut stage);
        stage.assert_shows(&["rows 201–400 of 500"]);
        // A filter being typed says nothing of the page shown.
        stage.write("id > 200", "id > 2000");
        stage.assert_shows(&["rows 201–400 of 500"]);
        stage.write("id > 2000", "id > 200");
        // Counted again once the rows may have changed.
        ask(&path, "DELETE FROM visits WHERE id > 690");
        stage.view().studio.send(Job::Tables);
        settled(&mut stage);
        stage.assert_shows(&["rows 201–400 of 490"]);
        // Without it, the whole table again.
        stage.write("id > 200", " ");
        stage.click("◀");
        settled(&mut stage);
        stage.assert_shows(&["rows 1–200 of 690"]);
        // The count stops at a limit, and says so.
        let studio = &mut stage.view().studio;
        studio.filtered = "id > 200".into();
        studio.matching = Some(vyron_db::COUNTED as u64 + 1);
        assert_eq!(studio.total(), "10000+");
        studio.matching = None;
        assert_eq!(studio.total(), "?");
    }

    #[test]
    fn a_filter_runs_nothing_but_itself() {
        let folder = Folder::with(&[]);
        let sql = "CREATE TABLE visits (id INTEGER PRIMARY KEY);
            INSERT INTO visits VALUES (1), (2), (3);";
        let path = database(&folder, "shop.db", sql);
        let mut stage = opened(&folder, false);
        stage.write("condition, e.g.", "id > 1; DELETE FROM visits; --");
        stage.key(Key::Enter, Modifiers::NONE);
        settled(&mut stage);
        stage.assert_shows(&["The filter is a single condition"]);
        stage.write("id > 1; DELETE FROM visits; --", "id > 1");
        stage.key(Key::Enter, Modifiers::NONE);
        settled(&mut stage);
        stage.assert_shows(&["rows 1–2 of 2"]);
        stage.assert_hides(&["The filter is a single condition"]);
        assert_eq!(ask(&path, "SELECT count(*) FROM visits"), [["3"]]);
    }

    #[test]
    fn a_plan_that_fails_leaves_none_of_the_query_before() {
        let folder = Folder::with(&[]);
        database(&folder, "shop.db", SHOP);
        let mut stage = opened(&folder, true);
        stage.click("SQL");
        stage.write("SELECT …", "SELECT * FROM orders");
        stage.click("Query plan");
        settled(&mut stage);
        stage.assert_shows(&["SCAN orders"]);
        stage.write("SELECT * FROM orders", "SELECT * FROM nope");
        stage.click("Query plan");
        settled(&mut stage);
        stage.assert_shows(&["no such table: nope"]);
        stage.assert_hides(&["SCAN orders", "reads all of"]);
    }

    #[test]
    fn a_script_leaves_the_table_its_filter_its_order_and_its_page() {
        let folder = Folder::with(&[]);
        let sql = format!(
            "{SHOP} CREATE TABLE visits (id INTEGER PRIMARY KEY, page TEXT, seen INTEGER);
             WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 250)
             INSERT INTO visits SELECT i, 'page-' || i, i FROM n;"
        );
        database(&folder, "shop.db", &sql);
        let mut stage = opened(&folder, false);
        stage.click("visits");
        settled(&mut stage);
        stage.write("condition, e.g.", "id > 10");
        stage.key(Key::Enter, Modifiers::NONE);
        settled(&mut stage);
        stage.click("seen");
        settled(&mut stage);
        stage.click("▶");
        settled(&mut stage);
        stage.assert_shows(&["rows 201–240 of 240", "seen ▲"]);
        run(
            &mut stage,
            "UPDATE visits SET page = 'changed' WHERE id = 215",
        );
        stage.click("Data");
        stage.assert_shows(&["rows 201–240 of 240", "seen ▲", "id > 10", "changed"]);
        // A condition half typed waits for its Enter.
        stage.write("id > 10", "id > 10 AND");
        run(
            &mut stage,
            "UPDATE visits SET page = 'again' WHERE id = 215",
        );
        stage.click("Data");
        stage.assert_shows(&["rows 201–240 of 240", "id > 10 AND", "again"]);
        stage.assert_hides(&["incomplete", "syntax"]);
        stage.write("id > 10 AND", "id > 10");
        // The page is no longer there: the first one.
        run(&mut stage, "DELETE FROM visits WHERE id > 100");
        stage.click("Data");
        stage.assert_shows(&["rows 1–90 of 90", "seen ▲", "id > 10"]);
        // The column of the order goes, and the order with it; not the filter.
        run(
            &mut stage,
            "ALTER TABLE visits RENAME COLUMN seen TO viewed",
        );
        stage.click("Data");
        assert_eq!(stage.view().studio.order, None);
        stage.assert_shows(&["rows 1–90 of 90", "viewed", "id > 10"]);
        stage.assert_hides(&["no such column"]);
        // The column of the filter: the filter too.
        run(&mut stage, "ALTER TABLE visits RENAME COLUMN id TO number");
        stage.click("Data");
        stage.assert_shows(&["rows 1–100 of 100", "condition, e.g."]);
        stage.assert_hides(&["no such column"]);
        // The table itself: the first one.
        run(&mut stage, "DROP TABLE visits");
        stage.click("Run anyway");
        settled(&mut stage);
        stage.click("Data");
        stage.assert_shows(&["rows 1–3 of 3", "Nora Petit"]);
    }

    #[test]
    fn a_filter_that_ends_with_a_comment_keeps_the_page_short() {
        let folder = Folder::with(&[]);
        let sql = format!(
            "{SHOP} CREATE TABLE visits (id INTEGER PRIMARY KEY);
             WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 250)
             INSERT INTO visits SELECT i FROM n;"
        );
        database(&folder, "shop.db", &sql);
        let mut stage = opened(&folder, true);
        stage.click("visits");
        settled(&mut stage);
        let mut before = "condition, e.g.".to_owned();
        for filter in ["id > 10 -- all", "id > 10 /* all", "id > 10 /* all */"] {
            stage.write(&before, filter);
            stage.key(Key::Enter, Modifiers::NONE);
            settled(&mut stage);
            stage.assert_shows(&["rows 1–200 of 240"]);
            before = filter.to_owned();
        }
    }

    #[test]
    fn a_script_leaves_the_cells_changed_and_not_sent() {
        let folder = Folder::with(&[]);
        let path = database(&folder, "shop.db", SHOP);
        let city = || ask(&path, "SELECT city FROM customers ORDER BY id");
        let mut stage = opened(&folder, false);
        type_in(&mut stage, "Nantes", "Brest");
        // The rows move: the change stays with its own.
        run(
            &mut stage,
            "INSERT INTO customers VALUES (0, 'Lea Morel', NULL, 'Metz')",
        );
        stage.click("Data");
        stage.assert_shows(&["1 change waiting", "Brest", "Metz"]);
        stage.assert_hides(&["Nantes", "Changes left out"]);
        // So does it when the tables are read again.
        stage.view().studio.send(Job::Tables);
        settled(&mut stage);
        stage.assert_shows(&["1 change waiting", "Brest"]);
        stage.click("Apply (in one transaction)");
        settled(&mut stage);
        assert_eq!(city(), [["Metz"], ["Lyon"], ["Brest"], ["Lyon"]]);
        // Sent, it no longer waits.
        stage.assert_hides(&["changes waiting", "Changes left out"]);
    }

    #[test]
    fn a_change_to_a_row_no_longer_there_is_said_to_be_left_out() {
        let folder = Folder::with(&[]);
        let sql = format!("{SHOP} CREATE TABLE visits (id INTEGER PRIMARY KEY, page TEXT);");
        let path = database(&folder, "shop.db", &sql);
        let mut stage = opened(&folder, false);
        type_in(&mut stage, "Nantes", "Brest");
        // A script that fails leaves it, and its row.
        run(&mut stage, "DELETE FROM customers WHERE id = 2");
        stage.click("Data");
        stage.assert_shows(&["FOREIGN KEY constraint failed", "1 change waiting"]);
        run(
            &mut stage,
            "DELETE FROM orders WHERE customer_id = 2; DELETE FROM customers WHERE id = 2",
        );
        stage.click("Data");
        stage.assert_shows(&["no longer on this page: 1"]);
        stage.assert_hides(&["changes waiting", "Brest"]);

        // Nor is a row found without the whole of its key.
        type_in(&mut stage, "nora@example.com", "petit@example.com");
        run(
            &mut stage,
            "ALTER TABLE customers RENAME COLUMN id TO number",
        );
        stage.click("Data");
        stage.assert_shows(&["no longer on this page: 1"]);
        stage.assert_hides(&["changes waiting", "petit@example.com"]);
        let left = ask(&path, "SELECT email FROM customers ORDER BY number");
        assert_eq!(left[0], ["nora@example.com"]);

        // Nor when its table goes.
        type_in(&mut stage, "Nora Petit", "Nora P.");
        run(&mut stage, "DROP TABLE orders; DROP TABLE customers");
        stage.click("Run anyway");
        settled(&mut stage);
        stage.click("Data");
        stage.assert_shows(&["no longer on this page: 1", "page"]);
        stage.assert_hides(&["changes waiting"]);
    }

    #[test]
    fn pages_that_come_one_after_the_other_leave_the_changes_too() {
        let folder = Folder::with(&[]);
        database(&folder, "shop.db", SHOP);
        let mut stage = opened(&folder, false);
        type_in(&mut stage, "Nantes", "Brest");
        for _ in 0..3 {
            stage.view().studio.send(Job::Tables);
        }
        settled(&mut stage);
        stage.assert_shows(&["1 change waiting", "Brest"]);
    }

    #[test]
    fn a_single_table_is_counted_as_one() {
        let folder = Folder::with(&[]);
        database(
            &folder,
            "shop.db",
            "CREATE TABLE visits (id INTEGER PRIMARY KEY)",
        );
        let mut stage = opened(&folder, true);
        assert!(stage.texts().iter().any(|t| t == "shop.db · 1 table"));
        stage.click("Audit");
        stage.click("Audit the database");
        settled(&mut stage);
        stage.assert_shows(&["1 table, 0 rows read"]);
    }

    #[test]
    fn the_question_goes_when_the_sql_is_no_longer_the_one_asked_about() {
        let folder = Folder::with(&[]);
        let path = database(&folder, "shop.db", SHOP);
        let left = || ask(&path, "SELECT count(*) FROM orders");
        let mut stage = opened(&folder, false);
        run(&mut stage, "DELETE FROM orders");
        stage.assert_shows(&["This statement touches every row", "Run anyway"]);
        stage.write("DELETE FROM orders", "DELETE FROM orders WHERE true");
        stage.assert_hides(&["This statement touches every row", "Run anyway"]);
        assert_eq!(left(), [["4"]]);
        // Written back, it is asked again, not run.
        stage.write("DELETE FROM orders WHERE true", "DELETE FROM orders");
        stage.assert_hides(&["Run anyway"]);
        stage.click("Run");
        settled(&mut stage);
        assert_eq!(left(), [["4"]]);
        stage.click("Run anyway");
        settled(&mut stage);
        assert_eq!(left(), [["0"]]);
    }

    #[test]
    fn read_only_holds_for_the_connection_as_soon_as_it_is_ticked() {
        let folder = Folder::with(&[]);
        let path = database(&folder, "shop.db", SHOP);
        let city = || ask(&path, "SELECT city FROM customers WHERE id = 2");
        let update = "UPDATE customers SET city = 'Paris' WHERE id = 2";
        let mut stage = opened(&folder, false);
        type_in(&mut stage, "Nantes", "Brest");
        stage.click("Read only");
        settled(&mut stage);
        // The database itself refuses, whatever is sent to it.
        stage.view().studio.send(Job::Run(update.into()));
        settled(&mut stage);
        stage.assert_shows(&["attempt to write a readonly database"]);
        // The change waiting is kept, and cannot be applied.
        stage.assert_shows(&["1 change waiting", "Brest"]);
        stage.click("Apply (in one transaction)");
        settled(&mut stage);
        assert_eq!(city(), [["Nantes"]]);
        // Unticked, the same connection is one that writes.
        stage.click("Read only");
        settled(&mut stage);
        stage.click("Apply (in one transaction)");
        settled(&mut stage);
        assert_eq!(city(), [["Brest"]]);
        stage.assert_hides(&["changes waiting", "readonly"]);
    }

    // Windows does not let go of a file that is open.
    #[cfg(unix)]
    #[test]
    fn a_mode_that_cannot_be_had_is_not_said_to_be() {
        let folder = Folder::with(&[]);
        let path = database(&folder, "shop.db", SHOP);
        let mut stage = opened(&folder, false);
        // The file is no longer where it was: it cannot be opened again.
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        stage.click("Read only");
        settled(&mut stage);
        assert!(!stage.view().studio.read_only);
        assert!(stage.view().studio.error.is_some());
        stage.assert_shows(&["customers"]);
    }

    #[test]
    fn the_views_are_not_counted_as_tables() {
        let folder = Folder::with(&[]);
        let sql = format!("{SHOP} CREATE VIEW big AS SELECT * FROM orders WHERE total > 20;");
        database(&folder, "shop.db", &sql);
        let stage = opened(&folder, true);
        stage.assert_shows(&["shop.db · 2 tables", "big"]);
    }

    #[test]
    fn sql_asked_in_words_goes_in_the_editor_ready_to_run() {
        let folder = Folder::with(&[]);
        database(&folder, "shop.db", SHOP);
        let mut stage = opened(&folder, true);
        stage.click("SQL");
        stage.write("Ask in words", "the customers of Lyon");
        stage.click("Write the SQL");
        let asked = stage.host().asked.pop().unwrap();
        for part in ["customers", "city", "the customers of Lyon"] {
            assert!(asked.contains(part), "{asked}");
        }
        // The answer comes piece by piece, as from a real model.
        let work = Task::spawn("vyron-test-sql", &Default::default(), |w| {
            for piece in [
                "```sql\nSELECT name ",
                "FROM customers WHERE city = 'Lyon'\n```",
            ] {
                w.send(Piece::Text(piece.into()));
            }
            w.send(Piece::Done);
        });
        let job = AiJob::running(work, String::new());
        stage.view().studio.ai = Some((Purpose::Write, job));
        stage.wait(|p| !p.view.studio.sql.is_empty());
        stage.assert_shows(&["SELECT name FROM customers WHERE city = 'Lyon'"]);
        stage.click("Run");
        settled(&mut stage);
        stage.assert_shows(&["2 rows · ", "Nora Petit", "Anna Roux"]);
        stage.assert_hides(&["Hugo Blanc"]);
    }

    #[test]
    fn sql_with_dots_in_place_of_a_secret_does_not_run() {
        let folder = Folder::with(&[]);
        database(&folder, "shop.db", SHOP);
        let mut stage = opened(&folder, false);
        let t = vyron_core::Locale::En.strings();
        stage.click("SQL");
        let sql = "UPDATE customers SET city = '••••' WHERE id = 1";
        stage.write("Ask in words", "set the password of Nora");
        let work = Task::spawn("vyron-test-sql", &Default::default(), move |w| {
            w.send(Piece::Text(format!("```sql\n{sql}\n```")));
            w.send(Piece::Done);
        });
        let job = AiJob::running(work, String::new());
        stage.view().studio.ai = Some((Purpose::Write, job));
        stage.wait(|p| !p.view.studio.sql.is_empty());
        stage.assert_shows(&[t.ai_answer_hidden]);
        stage.click("Run");
        settled(&mut stage);
        stage.assert_shows(&[t.ai_answer_hidden]);
        let city = || {
            ask(
                &folder.0.join("shop.db"),
                "SELECT city FROM customers WHERE id = 1",
            )
        };
        assert_eq!(city(), [["Lyon"]]);
        // The real value there, it runs.
        stage.view().studio.sql = sql.replace("••••", "Nice");
        stage.click("Run");
        settled(&mut stage);
        assert_eq!(city(), [["Nice"]]);
    }

    #[test]
    fn the_relations_draw_each_table_with_its_columns_and_lead_to_its_rows() {
        let folder = Folder::with(&[]);
        let columns: Vec<String> = (1..=13).map(|i| format!("size_{i} INTEGER")).collect();
        let sql = format!("{SHOP} CREATE TABLE stock ({});", columns.join(", "));
        database(&folder, "shop.db", &sql);
        let mut stage = opened(&folder, true);
        // The key of the drawing is in the fonts of egui, not in the stage's.
        stage
            .ctx()
            .set_missing_glyph_policy(egui::MissingGlyphPolicy::Tofu);
        stage.click("Relations");
        stage.assert_shows(&["🔑 id", "→ customer_id", "real", "size_10", "+ 3 columns"]);
        stage.assert_hides(&["size_11"]);
        // Each table is in the list on the left, and as a box.
        let texts = stage.texts();
        for name in ["customers", "orders", "stock"] {
            let label = format!("{}  {name}", icons::TABLE);
            assert_eq!(texts.iter().filter(|s| **s == label).count(), 2, "{name}");
        }
        // A click on a box shows the rows of its table.
        stage.click("→ customer_id");
        settled(&mut stage);
        assert_eq!(stage.view().studio.tab, Tab::Data);
        stage.assert_shows(&["rows 1–4 of 4", "99.75"]);
    }

    /// Polls until `done`, at most ten seconds.
    fn until(mut done: impl FnMut() -> bool) {
        let start = std::time::Instant::now();
        while !done() {
            assert!(
                start.elapsed() < std::time::Duration::from_secs(10),
                "too long"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    #[test]
    fn a_connection_that_stops_unexpectedly_says_so_and_is_no_longer_busy() {
        let (jobs, _inbox) = std::sync::mpsc::channel::<Job>();
        let replies = Task::spawn("vyron-test-lost-database", &Default::default(), |_| {
            panic!("a bug in the driver")
        });
        let mut state = DatabaseStudioState {
            worker: Some(Worker { jobs, replies }),
            busy: 1,
            ..Default::default()
        };
        let mut app = vyron_panel::fake::Fake::default();
        until(|| {
            state.poll(&mut app);
            state.worker.is_none()
        });
        let t = app.strings();
        assert_eq!(state.busy, 0);
        assert_eq!(state.error, Some(fill(t.task_lost, &[&t.db_title])));
    }

    #[test]
    fn a_comparison_that_stops_unexpectedly_says_so() {
        let mut state = tools::CompareState::default();
        state.read(
            Source::Sqlite(PathBuf::from("/nowhere/a.db")),
            Default::default(),
        );
        // A read that stops on a bug, in place of the real one.
        state.lose_for_tests();
        until(|| {
            state.poll("lost");
            !state.reading()
        });
        assert_eq!(state.tables, Some(Err("lost".to_owned())));
    }

    #[test]
    fn a_database_in_a_folder_git_ignores_is_not_proposed() {
        let root = std::env::temp_dir().join(format!("vyron-dbs-skip-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for folder in ["data", "ignored"] {
            std::fs::create_dir_all(root.join(folder)).unwrap();
            std::fs::write(root.join(folder).join("shop.db"), b"SQLite format 3\0").unwrap();
        }
        // The window of the tests says that Git ignores `ignored`.
        let app = vyron_panel::fake::Fake {
            root: Some(root.clone()),
            ..Default::default()
        };
        let mut state = DatabaseStudioState::default();
        state.show(&app);
        let start = std::time::Instant::now();
        while state.finding.is_some() && start.elapsed().as_secs() < 10 {
            state.take_found();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let found: Vec<_> = state.found.iter().map(|(_, file)| file.clone()).collect();
        assert_eq!(found, [PathBuf::from("data/shop.db")]);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_database_found_is_named_as_a_person_does() {
        let dir = std::env::temp_dir().join(format!("vyron-dbs-typed-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("data")).unwrap();
        // The folder of a project has the path of the disk.
        let root = dir.canonicalize().unwrap();
        let file = root.join("data").join("shop.db");
        std::fs::write(&file, b"SQLite format 3\0").unwrap();
        let app = vyron_panel::fake::Fake {
            root: Some(root.clone()),
            ..Default::default()
        };
        let mut state = DatabaseStudioState::default();
        state.show(&app);
        until(|| {
            state.take_found();
            state.finding.is_none()
        });
        assert_eq!(state.address, vyron_core::paths::readable(&file));
        // Opened by its name in the project, it is the one found.
        let name = PathBuf::from("data").join("shop.db");
        state.connect(Source::Sqlite(name), &app);
        assert_eq!(state.source.as_ref(), Some(&state.found[0].0));
        drop(state);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The password of an address found, or typed then opened, is never on
    /// screen; the rest is changed without typing it again.
    #[test]
    fn the_password_of_an_address_is_not_shown() {
        let folder = Folder::with(&[]);
        let real = "postgres://ana:s3cret@127.0.0.1:1/shop";
        std::fs::write(folder.0.join(".env"), format!("DATABASE_URL={real}\n")).unwrap();
        let host = Fake::on(&folder.0);
        let mut studio = DatabaseStudioState::default();
        studio.show(&host);
        until(|| {
            studio.take_found();
            studio.finding.is_none()
        });
        assert_eq!(studio.address, "postgres://ana:••••@127.0.0.1:1/shop");
        let asked = typed_in(&studio.address, &studio.real).unwrap();
        assert_eq!(asked.text(), real);
        // Another base of the same server.
        studio.address = studio.address.replace("/shop", "/test");
        let asked = typed_in(&studio.address, &studio.real).unwrap();
        assert_eq!(asked.text(), real.replace("/shop", "/test"));
        let typed = Source::parse("mysql://ana:other@127.0.0.1:1/shop").unwrap();
        studio.connect(typed, &host);
        assert_eq!(studio.address, "mysql://ana:••••@127.0.0.1:1/shop");
        assert_eq!(typed_in(&studio.address, &studio.real), studio.source);
        // The one compared with, too.
        let other = Source::parse(real).unwrap();
        studio.compare.read(other, Default::default());
        assert!(!studio.compare.address.contains("s3cret"));
    }

    #[test]
    fn the_databases_come_when_the_search_is_over() {
        let (go, wait) = std::sync::mpsc::channel::<()>();
        let search = Arc::new(vyron_db::Search::default());
        let seen = search.clone();
        let thread = Thread::start(
            move |_| {
                seen.looked.store(12, Ordering::Relaxed);
                let _ = wait.recv();
                vyron_db::Found {
                    databases: vec![(
                        Source::Sqlite(PathBuf::from("/p/app.db")),
                        PathBuf::from("app.db"),
                    )],
                    cut: true,
                }
            },
            || {},
        );
        let mut state = DatabaseStudioState {
            finding: Some(Finding {
                thread,
                search: search.clone(),
            }),
            ..Default::default()
        };
        // While it runs: nothing found yet, nothing proposed.
        std::thread::sleep(std::time::Duration::from_millis(20));
        state.take_found();
        assert!(state.found.is_empty());
        assert_eq!(state.finding.as_ref().map(Finding::looked), Some(12));
        assert!(state.address.is_empty());
        // Over: what it found, the first proposed, and the limit said.
        go.send(()).unwrap();
        let start = std::time::Instant::now();
        while state.finding.is_some() && start.elapsed().as_secs() < 10 {
            state.take_found();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(state.found.len(), 1);
        assert_eq!(state.cut, Some(12));
        assert_eq!(state.address, "/p/app.db");
        // A search nobody waits for any more is stopped.
        let search = Arc::new(vyron_db::Search::default());
        drop(Finding {
            thread: Thread::start(|_| vyron_db::Found::default(), || {}),
            search: search.clone(),
        });
        assert!(search.cancel.load(Ordering::Relaxed));
    }

    #[test]
    fn writes_the_changes_waiting() {
        let mut s = DatabaseStudioState {
            read_only: false,
            selected: Some("users".into()),
            tables: vec![Table {
                name: "users".into(),
                columns: vec![
                    vyron_db::Column {
                        name: "id".into(),
                        ty: "INTEGER".into(),
                        primary: true,
                        ..Default::default()
                    },
                    vyron_db::Column {
                        name: "age".into(),
                        ty: "INTEGER".into(),
                        nullable: true,
                        ..Default::default()
                    },
                ],
                ..Default::default()
            }],
            page: Some(Rows {
                columns: vec!["id".into(), "age".into()],
                rows: vec![
                    vec![Value::Int(1), Value::Int(30)],
                    vec![Value::Int(2), Value::Null],
                ],
                ..Default::default()
            }),
            ..Default::default()
        };
        assert!(s.editable());
        s.edits.insert((0, 1), "31".into());
        s.deletes.insert(1);
        assert_eq!(
            s.changes(),
            vec![
                "UPDATE \"users\" SET \"age\" = 31 WHERE \"id\" = 1".to_owned(),
                "DELETE FROM \"users\" WHERE \"id\" = 2".to_owned(),
            ]
        );
        s.read_only = true;
        assert!(!s.editable());
        let w = widths(s.page.as_ref().unwrap());
        assert_eq!(w.len(), 2);
        assert!(w.iter().all(|w| *w >= 60.0));
    }

    #[test]
    fn the_databases_of_a_project_left_are_not_proposed_and_one_open_stays() {
        let first = Folder::with(&[]);
        database(&first, "shop.db", SHOP);
        let mut stage = opened(&first, true);
        assert!(stage.view().studio.source.is_some());
        stage.view().studio.leave();
        let studio = &stage.view().studio;
        assert!(studio.found.is_empty() && studio.finding.is_none() && studio.root.is_none());
        // Whoever works in it goes on.
        assert!(studio.source.is_some() && !studio.tables.is_empty());

        // Only proposed, it goes with its project.
        let host = Fake::on(&first.0);
        let mut studio = DatabaseStudioState::default();
        studio.show(&host);
        let start = std::time::Instant::now();
        while studio.address.is_empty() {
            assert!(start.elapsed() < std::time::Duration::from_secs(20));
            std::thread::sleep(std::time::Duration::from_millis(5));
            studio.take_found();
        }
        studio.leave();
        assert_eq!(studio.address, "");
        // An address the person wrote is theirs.
        studio.address = "postgres://nora@example.com/shop".to_owned();
        studio.leave();
        assert_eq!(studio.address, "postgres://nora@example.com/shop");
    }
}
