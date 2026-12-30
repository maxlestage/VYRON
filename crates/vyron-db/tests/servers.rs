//! Database Studio against real servers: PostgreSQL, MySQL and MariaDB.
//!
//! Each test takes the address of its server from the environment
//! (`VYRON_TEST_POSTGRES`, `VYRON_TEST_MYSQL`, `VYRON_TEST_MARIADB`: an
//! account that may create tables in an empty database) and is skipped
//! without it, unless `VYRON_TEST_SERVERS=required` (the CI), where a
//! missing server fails. `VYRON_TEST_CA` is the certificate authority that
//! signed the certificates of the servers, for `localhost`: with it, the
//! encrypted connections are tested too.

use vyron_db::audit::{self, Kind};
use vyron_db::diff::{self, Change};
use vyron_db::tls::Security;
use vyron_db::{Column, Conn, Engine, Index, Source, Table, Value};

fn server(var: &str) -> Option<String> {
    match std::env::var(var) {
        Ok(url) if !url.trim().is_empty() => Some(url),
        _ => {
            assert!(
                std::env::var("VYRON_TEST_SERVERS").as_deref() != Ok("required"),
                "{var} is not set, and the servers are required"
            );
            eprintln!("{var} is not set: skipped");
            None
        }
    }
}

/// Runs SQL that must work.
fn must(c: &mut Conn, sql: &str) -> Vec<vyron_db::Rows> {
    let (rows, error) = c.run(sql, 1000);
    assert_eq!(error, None, "{sql}");
    rows
}

fn table<'a>(tables: &'a [Table], name: &str) -> &'a Table {
    tables
        .iter()
        .find(|t| t.name == name)
        .unwrap_or_else(|| panic!("no table {name}"))
}

fn column<'a>(t: &'a Table, name: &str) -> &'a Column {
    t.columns
        .iter()
        .find(|c| c.name == name)
        .unwrap_or_else(|| panic!("no column {name} in {}", t.name))
}

/// The tables of the test, and only them.
fn ours(c: &mut Conn) -> Vec<Table> {
    c.tables()
        .expect("the tables are read")
        .into_iter()
        .filter(|t| t.name.starts_with("vy_"))
        .collect()
}

fn with(url: &str, more: &str) -> String {
    format!("{url}{}{more}", if url.contains('?') { '&' } else { '?' })
}

fn exercise(url: &str) {
    let source = Source::parse(url).expect("an address");
    let engine = source.engine();
    let mysql = engine == Engine::Mysql;
    let (mut c, security) = Conn::open_secured(&source, false).expect("the server answers");
    assert!(security.is_some(), "a server says how safe its link is");

    // What a run before may have left.
    for sql in [
        "DROP VIEW IF EXISTS vy_big",
        "DROP TABLE IF EXISTS vy_orders",
        "DROP TABLE IF EXISTS vy_customers",
        "DROP TABLE IF EXISTS vy_log",
        "DROP TABLE IF EXISTS vy_tags",
    ] {
        must(&mut c, sql);
    }
    let (serial, blob) = if mysql {
        ("INT AUTO_INCREMENT", "BLOB")
    } else {
        ("SERIAL", "BYTEA")
    };
    let created = must(
        &mut c,
        &format!(
            "CREATE TABLE vy_customers (
               id {serial} PRIMARY KEY,
               name VARCHAR(80) NOT NULL,
               email VARCHAR(120),
               password VARCHAR(120),
               city VARCHAR(40) DEFAULT 'Lyon',
               born DATE,
               picture {blob}
             );
             CREATE TABLE vy_orders (
               id {serial} PRIMARY KEY,
               customer INTEGER,
               total NUMERIC(10,2) NOT NULL,
               FOREIGN KEY (customer) REFERENCES vy_customers (id)
             );
             CREATE INDEX vy_orders_total ON vy_orders (total);
             CREATE TABLE vy_log (line VARCHAR(200));
             CREATE VIEW vy_big AS SELECT * FROM vy_orders WHERE total > 10;"
        ),
    );
    assert!(created.iter().all(|r| r.affected == Some(0)), "{created:?}");

    // Values that break naive quoting, written as VYRON writes them.
    let names = ["O'Brien", "back\\slash \"quoted\"", "Zoë 日本"];
    let text = |s: &str| Value::Text(s.to_owned()).literal(engine);
    let picture = Value::Blob(vec![0, 255, 1]).literal(engine);
    for (i, name) in names.iter().enumerate() {
        let rows = must(
            &mut c,
            &format!(
                "INSERT INTO vy_customers (name, email, password, born, picture) \
                 VALUES ({}, {}, {}, '1990-05-17', {picture})",
                text(name),
                text(&format!("person{i}@example.com")),
                text(&format!("sunshine{i}")),
            ),
        );
        assert_eq!(rows[0].affected, Some(1));
    }
    must(
        &mut c,
        "INSERT INTO vy_orders (customer, total) VALUES (1, 12.50), (1, 40), (3, 7);
         INSERT INTO vy_log VALUES ('started'), ('stopped')",
    );

    // The schema, as Database Studio shows it.
    let tables = ours(&mut c);
    let listed: Vec<&str> = tables.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(
        listed,
        ["vy_customers", "vy_log", "vy_orders", "vy_big"],
        "the tables first, then the views"
    );
    let customers = table(&tables, "vy_customers");
    let columns: Vec<&str> = customers.columns.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(
        columns,
        ["id", "name", "email", "password", "city", "born", "picture"]
    );
    assert!(column(customers, "id").primary);
    assert!(!column(customers, "name").nullable);
    assert!(column(customers, "email").nullable);
    let default = column(customers, "city")
        .default
        .clone()
        .unwrap_or_default();
    assert!(
        default.starts_with("'Lyon'"),
        "the default as SQL: {default}"
    );
    assert_eq!(column(customers, "email").default, None);
    let orders = table(&tables, "vy_orders");
    assert_eq!(
        column(orders, "customer").refers,
        Some(("vy_customers".to_owned(), "id".to_owned()))
    );
    assert!(
        orders
            .indexes
            .iter()
            .any(|i| i.name == "vy_orders_total" && i.columns == ["total"] && !i.unique),
        "{:?}",
        orders.indexes
    );
    assert!(table(&tables, "vy_big").view);

    // The rows come back as they were written.
    let rows = must(
        &mut c,
        "SELECT name, born, picture FROM vy_customers ORDER BY id",
    );
    let got: Vec<String> = rows[0].rows.iter().map(|r| r[0].shown()).collect();
    assert_eq!(got, names);
    assert_eq!(rows[0].rows[0][1].shown(), "1990-05-17");
    assert_eq!(rows[0].rows[0][2], Value::Blob(vec![0, 255, 1]));
    let rows = must(&mut c, "SELECT total FROM vy_orders ORDER BY id");
    assert_eq!(rows[0].rows[0][0].shown(), "12.50");
    let rows = must(&mut c, "SELECT email FROM vy_customers WHERE id = 99");
    assert!(rows[0].rows.is_empty() && rows[0].columns == ["email"]);

    // A page, filtered and sorted; more rows than kept are said.
    let page = vyron_db::page_sql("vy_customers", "city = 'Lyon'", Some(("id", false)), 0, 2);
    let rows = must(&mut c, &page);
    assert_eq!(rows[0].rows.len(), 2);
    assert_eq!(rows[0].rows[0][1].shown(), "Zoë 日本");
    let count = vyron_db::count_sql("vy_customers", "city = 'Lyon' -- all of them");
    assert_eq!(must(&mut c, &count)[0].rows[0][0].shown(), "3");
    let (rows, error) = c.run("SELECT * FROM vy_customers", 2);
    assert_eq!(error, None);
    assert!(rows[0].more && rows[0].rows.len() == 2);

    // A cell changed and a row deleted, in one transaction.
    let key = |id: i64| vec![("id".to_owned(), Value::Int(id))];
    let changes = vec![
        vyron_db::update_sql(
            engine,
            "vy_customers",
            &[("city".to_owned(), Value::Text("Saint-Jean-d'Angély".into()))],
            &key(1),
        ),
        vyron_db::delete_sql(engine, "vy_customers", &key(2)),
    ];
    assert_eq!(c.apply(&changes), Ok(2));
    let rows = must(&mut c, "SELECT id, city FROM vy_customers ORDER BY id");
    assert_eq!(rows[0].rows.len(), 2);
    assert_eq!(rows[0].rows[0][1].shown(), "Saint-Jean-d'Angély");
    // One that fails undoes the others: the customer with orders stays.
    let refused = c.apply(&[
        vyron_db::delete_sql(engine, "vy_customers", &key(3)),
        vyron_db::delete_sql(engine, "vy_customers", &key(1)),
    ]);
    assert!(refused.is_err(), "a foreign key refuses");
    let rows = must(&mut c, "SELECT count(*) FROM vy_customers");
    assert_eq!(rows[0].rows[0][0].shown(), "2");
    // An error says what the server said.
    let (_, error) = c.run("SELECT nothing FROM vy_nowhere", 10);
    assert!(error.unwrap_or_default().contains("vy_nowhere"));

    // Read only: looking works, changing does not.
    {
        let mut reader = Conn::open(&source, true).expect("read only");
        must(&mut reader, "SELECT * FROM vy_customers");
        let (_, error) = reader.run("UPDATE vy_customers SET city = 'Paris'", 10);
        assert!(error.is_some(), "read only refuses to change rows");
        let (_, error) = reader.run("DROP TABLE vy_log", 10);
        assert!(error.is_some(), "read only refuses to change the schema");
    }
    let rows = must(
        &mut c,
        "SELECT count(*) FROM vy_customers WHERE city = 'Paris'",
    );
    assert_eq!(rows[0].rows[0][0].shown(), "0");

    // The plan: a table read whole is pointed out.
    let plan = c.plan("SELECT * FROM vy_log").expect("a plan");
    assert!(
        plan.iter()
            .any(|s| s.full_scan && s.table.as_deref() == Some("vy_log")),
        "{plan:?}"
    );
    assert!(
        !c.plan("SELECT * FROM vy_orders WHERE id = 2")
            .expect("a plan")
            .is_empty()
    );

    // The audit: what is kept in clear, and who is connected.
    let found = audit::audit(&mut c, &tables, 200);
    let kinds: Vec<Kind> = found.issues.iter().map(|i| i.kind).collect();
    for kind in [Kind::PlainPassword, Kind::Email, Kind::NoPrimaryKey] {
        assert!(kinds.contains(&kind), "{kind:?} in {kinds:?}");
    }
    assert!(
        found
            .issues
            .iter()
            .any(|i| i.kind == Kind::PlainPassword && i.table == "vy_customers"),
        "{:?}",
        found.issues
    );
    let report = found.markdown("test");
    assert!(!report.contains("sunshine0") && !report.contains("person0@example.com"));

    // Compare: the schema wanted, the migration written for this engine,
    // and the server brought to it for real.
    let mut wanted = tables.clone();
    let name_type = column(customers, "name").ty.clone();
    let number_type = column(orders, "customer").ty.clone();
    {
        let customers = wanted
            .iter_mut()
            .find(|t| t.name == "vy_customers")
            .unwrap();
        // A column more, a wider one, one that may no longer be NULL, a
        // default changed, an index more.
        customers.columns.push(Column {
            name: "phone".into(),
            ty: name_type.clone(),
            nullable: true,
            ..Column::default()
        });
        let city = customers
            .columns
            .iter_mut()
            .find(|c| c.name == "city")
            .unwrap();
        city.ty = city.ty.replace("40", "60");
        city.default = Some("'Nantes'".into());
        customers
            .columns
            .iter_mut()
            .find(|c| c.name == "email")
            .unwrap()
            .nullable = false;
        customers.columns.retain(|c| c.name != "born");
        customers.indexes.push(Index {
            name: "vy_customers_city".into(),
            columns: vec!["city".into(), "name".into()],
            unique: false,
        });
        let orders = wanted.iter_mut().find(|t| t.name == "vy_orders").unwrap();
        orders.indexes.retain(|i| i.name != "vy_orders_total");
    }
    wanted.retain(|t| t.name != "vy_log");
    wanted.push(Table {
        name: "vy_tags".into(),
        columns: vec![
            Column {
                name: "id".into(),
                ty: number_type.clone(),
                primary: true,
                ..Column::default()
            },
            Column {
                name: "label".into(),
                ty: name_type,
                default: Some("'new'".into()),
                ..Column::default()
            },
            Column {
                name: "customer".into(),
                ty: number_type,
                nullable: true,
                refers: Some(("vy_customers".into(), "id".into())),
                ..Column::default()
            },
        ],
        indexes: vec![Index {
            name: "vy_tags_label".into(),
            columns: vec!["label".into()],
            unique: true,
        }],
        ..Table::default()
    });
    let changes = diff::diff(&tables, &wanted);
    assert!(
        changes
            .iter()
            .any(|c| matches!(c, Change::DropColumn(_, name) if name == "born") && c.loses_data())
    );
    assert!(
        changes
            .iter()
            .any(|c| matches!(c, Change::DropTable(name) if name == "vy_log") && c.loses_data())
    );
    let migration = diff::migration(&changes, engine);
    let (_, error) = c.run(&migration, 10);
    assert_eq!(error, None, "{migration}");
    let now = ours(&mut c);
    let left = diff::diff(&now, &wanted);
    assert!(left.is_empty(), "after\n{migration}\nstill {left:#?}");
    // And back: the first schema again.
    let back = diff::migration(&diff::diff(&now, &tables), engine);
    let (_, error) = c.run(&back, 10);
    assert_eq!(error, None, "{back}");
    let left = diff::diff(&ours(&mut c), &tables);
    assert!(left.is_empty(), "after\n{back}\nstill {left:#?}");

    drop(c);
    encryption(url, &source);

    let mut c = Conn::open(&source, false).expect("the server answers");
    for sql in [
        "DROP VIEW IF EXISTS vy_big",
        "DROP TABLE IF EXISTS vy_tags",
        "DROP TABLE IF EXISTS vy_orders",
        "DROP TABLE IF EXISTS vy_customers",
        "DROP TABLE IF EXISTS vy_log",
    ] {
        must(&mut c, sql);
    }
}

/// How safe the connection is, whatever the address asks.
/// What the server is like from the inside, with somebody else at work on it:
/// their query is seen, then stopped, and their session stays.
fn administration(url: &str) {
    let source = Source::parse(url).expect("an address");
    let mysql = source.engine() == Engine::Mysql;
    let mut c = Conn::open(&source, false).expect("the server answers");
    must(&mut c, "DROP TABLE IF EXISTS vy_rooms");
    must(
        &mut c,
        "CREATE TABLE vy_rooms (id INTEGER PRIMARY KEY, name VARCHAR(80));
         CREATE INDEX vy_rooms_name ON vy_rooms (name);
         INSERT INTO vy_rooms VALUES (1, 'first'), (2, 'second')",
    );
    assert_eq!(c.clean(), Ok(Vec::new()));
    assert_eq!(c.check(), Ok(Vec::new()));

    let mut other = Conn::open(&source, false).expect("a second one");
    let work = std::thread::spawn(move || {
        let sleeps = if mysql {
            "SELECT SLEEP(60)"
        } else {
            "SELECT pg_sleep(60)"
        };
        let (rows, error) = other.run(sleeps, 1);
        // The session is still there: only its query was stopped. MySQL
        // gives 1 back rather than an error for this very query.
        let stopped = error.is_some() || rows[0].rows[0][0].shown() == "1";
        (stopped, other.run("SELECT 1", 1).1)
    });
    // Read only, one looks all the same.
    let mut looks = Conn::open(&source, true).expect("a third one");
    let start = std::time::Instant::now();
    let (health, at_work) = loop {
        let health = looks.health(false).expect("what it is like");
        let is_it =
            |s: &&vyron_db::admin::Session| s.busy && s.sql.to_lowercase().contains("sleep(60)");
        if let Some(found) = health.sessions.iter().find(is_it).cloned() {
            break (health, found);
        }
        assert!(start.elapsed().as_secs() < 20, "{health:?}");
        std::thread::sleep(std::time::Duration::from_millis(50));
    };
    assert!(!at_work.own && !at_work.user.is_empty(), "{at_work:?}");
    assert_eq!(health.sessions.iter().filter(|s| s.own).count(), 1);
    assert!(!health.version.is_empty() && health.size.is_some_and(|size| size > 0));
    let rooms = health.tables.iter().find(|t| t.table == "vy_rooms");
    let rooms = rooms.expect("the size of the table");
    assert!(rooms.data > 0 && rooms.rows == Some(2), "{rooms:?}");
    if !mysql {
        let unused: Vec<&str> = health.unused.iter().map(|u| u.index.as_str()).collect();
        assert!(unused.contains(&"vy_rooms_name"), "{unused:?}");
        assert!(!unused.contains(&"vy_rooms_pkey"), "{unused:?}");
    }
    c.stop_query(at_work.id).expect("it is stopped");
    assert_eq!(work.join().unwrap(), (true, None));
    assert!(
        start.elapsed().as_secs() < 50,
        "it was stopped, not waited for"
    );
    for unused in &health.unused {
        if unused.table == "vy_rooms" {
            must(&mut c, &unused.drop_sql(source.engine()));
        }
    }
    must(&mut c, "DROP TABLE vy_rooms");
}

fn encryption(url: &str, source: &Source) {
    let open = |more: &str| {
        let source = Source::parse(&with(url, more)).expect("an address");
        Conn::open_secured(&source, true).map(|(_, security)| security)
    };
    // Asked in clear, in clear.
    assert_eq!(open("sslmode=disable"), Ok(Some(Security::Plain)));
    // The servers of the tests are on this machine: nothing to report.
    let (_, security) = Conn::open_secured(source, true).expect("the server answers");
    assert_eq!(audit::link(source, security), None);
    let Ok(authority) = std::env::var("VYRON_TEST_CA") else {
        eprintln!("VYRON_TEST_CA is not set: the encrypted connections are not tested");
        return;
    };
    // Nothing asked: encrypted since the server can, its certificate not
    // checked since no authority the system trusts signed it.
    assert_eq!(security, Some(Security::Encrypted));
    assert_eq!(open("sslmode=require"), Ok(Some(Security::Encrypted)));
    // Checked or nothing: nothing.
    let refused = open("sslmode=verify-full");
    assert!(refused.is_err(), "{refused:?}");
    // With the authority that signed it, the server is proven.
    assert_eq!(
        open(&format!("sslrootcert={authority}")),
        Ok(Some(Security::Verified))
    );
    assert_eq!(
        open(&format!("sslmode=verify-full&sslrootcert={authority}")),
        Ok(Some(Security::Verified))
    );
    // A wrong password stays wrong, however it is asked.
    let wrong = url.replacen(":", ":wrong-", 2).replacen(":wrong-", ":", 1);
    if wrong != url {
        let source = Source::parse(&wrong).expect("an address");
        assert!(Conn::open(&source, true).is_err());
    }
}

#[test]
fn postgresql_for_real() {
    if let Some(url) = server("VYRON_TEST_POSTGRES") {
        exercise(&url);
        administration(&url);
    }
}

#[test]
fn mysql_for_real() {
    if let Some(url) = server("VYRON_TEST_MYSQL") {
        exercise(&url);
        administration(&url);
    }
}

#[test]
fn mariadb_for_real() {
    if let Some(url) = server("VYRON_TEST_MARIADB") {
        exercise(&url);
        administration(&url);
    }
}
