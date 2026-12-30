//! Two tabs of Database Studio. Compare: the schema of the open database
//! set against another one (a file, a server, another engine), what differs
//! listed, and the migration SQL that brings one to the other, what loses
//! data marked. Audit: the personal data, the passwords in clear or badly
//! hashed, the tokens and the structural faults of the database, from a
//! sample of each table, every value masked; the model says how to
//! protect them.

use crate::{DatabaseStudioState, Purpose, Tab};
use egui::{Color32, Frame, Margin, RichText, ScrollArea, Ui};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_db::audit::{Audit, Kind, Severity};
use vyron_db::diff::{self, Change};
use vyron_db::{Conn, Source, Table};
use vyron_panel::host::{AnswerView, Host};
use vyron_panel::look::{Palette, mix};
use vyron_panel::modal::chip;
use vyron_panel::task::{self, Task};
use vyron_panel::{icons, spinner};

/// The rows read in each table by the audit, unless more are asked.
pub const AUDIT_SAMPLE: usize = 200;

/// Every row: as many as a `LIMIT` takes on every engine.
pub const AUDIT_ALL: usize = i64::MAX as usize;

/// The depths of the audit one picks from.
const AUDIT_DEPTHS: [usize; 4] = [AUDIT_SAMPLE, 2_000, 20_000, AUDIT_ALL];

/// What reading the other database gives.
type Read = Result<Vec<Table>, String>;

/// The Compare tab.
#[derive(Default)]
pub struct CompareState {
    /// The other database, as typed: a password that was read is hidden.
    pub address: String,
    /// The address that `address` was shown from.
    real: String,
    /// The other database read.
    pub other: Option<Source>,
    /// Its tables, or why it could not be read.
    pub tables: Option<Read>,
    /// Whether the migration changes the open database (to match the
    /// other), rather than the other.
    pub to_other: bool,
    job: Option<Task<Read>>,
}

impl CompareState {
    /// Whether the other database is being read.
    pub fn reading(&self) -> bool {
        self.job.is_some()
    }

    /// Reads the schema of another database, read only, in the background.
    pub fn read(
        &mut self,
        source: Source,
        repaint: std::sync::Arc<std::sync::OnceLock<egui::Context>>,
    ) {
        (self.address, self.real) = crate::shown(&source);
        let opened = source.clone();
        self.job = Some(Task::spawn("vyron-database-compare", &repaint, move |_| {
            Conn::open(&opened, true).and_then(|mut c| c.tables())
        }));
        self.other = Some(source);
        self.tables = None;
    }

    /// Puts a read that stops on a bug in place of the one running.
    #[cfg(test)]
    pub(crate) fn lose_for_tests(&mut self) {
        self.job = Some(Task::spawn(
            "vyron-test-lost-compare",
            &Default::default(),
            |_| panic!("a bug while reading"),
        ));
    }

    /// Takes the schema read; `lost` says why there is none when reading
    /// stopped unexpectedly.
    pub fn poll(&mut self, lost: &str) {
        if let Some(ended) = self.job.as_mut().and_then(Task::poll) {
            self.job = None;
            self.tables = Some(task::done_or(ended, lost));
        }
    }
}

/// The Audit tab.
pub struct AuditState {
    /// What the audit found.
    pub result: Option<Audit>,
    /// Whether it is running.
    pub running: bool,
    /// How many rows of each table it reads.
    pub sample: usize,
}

impl Default for AuditState {
    fn default() -> Self {
        Self {
            result: None,
            running: false,
            sample: AUDIT_SAMPLE,
        }
    }
}

/// A number of rows as shown: `2 000`, or the word for all of them.
fn depth_text(sample: usize, all: &str) -> String {
    if sample == AUDIT_ALL {
        return all.to_owned();
    }
    let digits = sample.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push('\u{202F}');
        }
        out.push(c);
    }
    out
}

/// How safe the connection to the server is, beside the address: a word,
/// and what to add to the address to ask for more.
pub fn link_chip(ui: &mut Ui, state: &DatabaseStudioState, t: &Strings, colors: &Palette) {
    use vyron_db::tls::Security;
    let (Some(security), Some(Source::Postgres(url) | Source::Mysql(url))) =
        (state.security, &state.source)
    else {
        return;
    };
    let (text, colour, help) = match security {
        Security::Verified => (t.db_tls_verified, colors.success, t.db_tls_verified_help),
        Security::Encrypted => (t.db_tls_encrypted, colors.warning, t.db_tls_encrypted_help),
        Security::Plain if vyron_db::tls::local(url) => {
            (t.db_tls_plain, colors.text_muted, t.db_tls_plain_help)
        }
        Security::Plain => (t.db_tls_plain, colors.error, t.db_tls_plain_help),
    };
    chip(ui, &format!("{}  {text}", icons::LOCK), colour, colors).on_hover_text(help);
}

/// What the tabs ask Database Studio to do.
#[derive(Default)]
pub struct Asked {
    /// Read another database to compare.
    pub compare: Option<Source>,
    /// Run the audit.
    pub audit: bool,
    /// Put SQL in the editor of the SQL tab.
    pub to_editor: Option<String>,
    /// Copy a text.
    pub copy: Option<String>,
    /// Ask the model.
    pub ai: Option<Purpose>,
    /// Show the rows of a table.
    pub pick: Option<String>,
    /// How the window shows an answer of the model.
    pub answer: Option<AnswerView>,
}

/// The changes between the open database and the other, in the direction
/// chosen, and the engine their SQL is written for.
pub fn changes(state: &DatabaseStudioState) -> Option<(Vec<Change>, vyron_db::Engine)> {
    let other = state.compare.tables.as_ref()?.as_ref().ok()?;
    let other_engine = state.compare.other.as_ref()?.engine();
    Some(if state.compare.to_other {
        (diff::diff(&state.tables, other), state.engine())
    } else {
        (diff::diff(other, &state.tables), other_engine)
    })
}

fn kind_colour(c: &Change, colors: &Palette) -> (Color32, &'static str) {
    match c.kind() {
        diff::Kind::Added => (colors.success, "+"),
        diff::Kind::Removed => (colors.error, "−"),
        diff::Kind::Changed => (colors.warning, "~"),
    }
}

/// The Compare tab.
pub fn compare_tab(
    ui: &mut Ui,
    state: &mut DatabaseStudioState,
    t: &Strings,
    colors: &Palette,
    asked: &mut Asked,
) {
    ui.label(
        RichText::new(t.db_cmp_intro)
            .size(12.0)
            .color(colors.text_muted),
    );
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        let field = ui.add(
            egui::TextEdit::singleline(&mut state.compare.address)
                .hint_text(t.db_cmp_hint)
                .desired_width(460.0)
                .font(egui::TextStyle::Monospace),
        );
        let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let source = crate::typed_in(&state.compare.address, &state.compare.real);
        let ok = source.is_some() && !state.compare.reading();
        if (ui
            .add_enabled(ok, egui::Button::new(t.db_cmp_run))
            .clicked()
            || (enter && ok))
            && let Some(s) = source
        {
            asked.compare = Some(s);
        }
        if state.compare.reading() {
            spinner::spinner(ui);
        }
    });
    // The other databases of the project, one click away.
    let open = state.source.clone();
    let others: Vec<Source> = state
        .found
        .iter()
        .map(|(s, _)| s.clone())
        .filter(|s| Some(s) != open.as_ref())
        .collect();
    if !others.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(t.db_cmp_found)
                    .size(11.5)
                    .color(colors.text_muted),
            );
            for s in others {
                if ui.small_button(s.label()).clicked() {
                    asked.compare = Some(s);
                }
            }
        });
    }
    ui.add_space(6.0);
    let other_label = match (&state.compare.other, &state.compare.tables) {
        (_, Some(Err(e))) => {
            ui.label(RichText::new(fill(t.db_cmp_failed, &[&t.plain(e)])).color(colors.error));
            return;
        }
        (Some(o), Some(Ok(_))) => o.label(),
        _ => return,
    };
    ui.horizontal(|ui| {
        ui.radio_value(
            &mut state.compare.to_other,
            false,
            fill(t.db_cmp_bring_other, &[&other_label]),
        );
        ui.radio_value(
            &mut state.compare.to_other,
            true,
            fill(t.db_cmp_bring_this, &[&other_label]),
        );
    });
    let Some((list, engine)) = changes(state) else {
        return;
    };
    if list.is_empty() {
        ui.label(RichText::new(t.db_cmp_same).color(colors.success).strong());
        return;
    }
    let count = |k: diff::Kind| list.iter().filter(|c| c.kind() == k).count();
    let losing = list.iter().filter(|c| c.loses_data()).count();
    ui.label(
        RichText::new(fill(
            t.db_cmp_summary,
            &[
                &count(diff::Kind::Added),
                &count(diff::Kind::Removed),
                &count(diff::Kind::Changed),
                &losing,
            ],
        ))
        .strong(),
    );
    let sql = diff::migration(&list, engine);
    ui.horizontal(|ui| {
        if ui
            .button(format!("{}  {}", icons::COPY, t.db_cmp_copy))
            .clicked()
        {
            asked.copy = Some(sql.clone());
        }
        if state.compare.to_other
            && ui
                .button(format!("{}  {}", icons::EDIT, t.db_cmp_to_editor))
                .on_hover_text(t.db_cmp_to_editor_help)
                .clicked()
        {
            asked.to_editor = Some(sql.clone());
        }
        chip(ui, engine.name(), colors.accent, colors);
    });
    ui.add_space(4.0);
    ScrollArea::vertical()
        .id_salt("vyron-db-compare")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for c in &list {
                let (colour, sign) = kind_colour(c, colors);
                Frame::new()
                    .fill(mix(colors.surface, colour, 0.06))
                    .corner_radius(6)
                    .inner_margin(Margin::symmetric(8, 4))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal_top(|ui| {
                            ui.label(RichText::new(sign).strong().monospace().color(colour));
                            ui.label(
                                RichText::new(c.table())
                                    .monospace()
                                    .strong()
                                    .color(colors.accent),
                            );
                            if c.loses_data() {
                                chip(ui, t.db_cmp_loses, colors.error, colors);
                            }
                            ui.add(
                                egui::Label::new(
                                    RichText::new(diff::change_sql(c, engine))
                                        .monospace()
                                        .size(11.5)
                                        .color(colors.text),
                                )
                                .wrap(),
                            );
                        });
                    });
            }
        });
}

/// The name and the advice of a kind of issue.
pub fn kind_texts(kind: Kind, t: &Strings) -> (&'static str, &'static str) {
    match kind {
        Kind::PlainPassword => (t.db_k_plain_password, t.db_a_plain_password),
        Kind::WeakPasswordHash => (t.db_k_weak_hash, t.db_a_weak_hash),
        Kind::Card => (t.db_k_card, t.db_a_card),
        Kind::Iban => (t.db_k_iban, t.db_a_iban),
        Kind::Token => (t.db_k_token, t.db_a_token),
        Kind::Superuser => (t.db_k_superuser, t.db_a_superuser),
        Kind::Unencrypted => (t.db_k_unencrypted, t.db_a_unencrypted),
        Kind::UnverifiedServer => (t.db_k_unverified, t.db_a_unverified),
        Kind::Email => (t.db_k_email, t.db_a_email),
        Kind::Phone => (t.db_k_phone, t.db_a_phone),
        Kind::Ip => (t.db_k_ip, t.db_a_ip),
        Kind::NoPrimaryKey => (t.db_k_no_key, t.db_a_no_key),
        Kind::UnindexedForeignKey => (t.db_k_fk_index, t.db_a_fk_index),
    }
}

fn severity_colour(s: Severity, colors: &Palette) -> Color32 {
    match s {
        Severity::High => colors.error,
        Severity::Medium => colors.warning,
        Severity::Low => colors.info,
    }
}

fn severity_name(s: Severity, t: &Strings) -> &'static str {
    match s {
        Severity::High => t.ax_high,
        Severity::Medium => t.ax_medium,
        Severity::Low => t.ax_low,
    }
}

/// The Audit tab.
pub fn audit_tab(
    ui: &mut Ui,
    state: &mut DatabaseStudioState,
    t: &'static Strings,
    colors: &Palette,
    asked: &mut Asked,
) {
    ui.label(
        RichText::new(fill(
            t.db_audit_intro,
            &[&depth_text(state.audit.sample, t.db_audit_all_the)],
        ))
        .size(12.0)
        .color(colors.text_muted),
    );
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        let b = egui::Button::new(
            RichText::new(format!("{}  {}", icons::SHIELD, t.db_audit_run))
                .color(colors.accent_text),
        )
        .fill(colors.accent);
        if ui.add_enabled(!state.audit.running, b).clicked() {
            asked.audit = true;
        }
        ui.label(RichText::new(t.db_audit_depth).color(colors.text_muted));
        egui::ComboBox::from_id_salt("vyron-db-audit-depth")
            .selected_text(depth_text(state.audit.sample, t.db_audit_all))
            .width(90.0)
            .show_ui(ui, |ui| {
                for depth in AUDIT_DEPTHS {
                    ui.selectable_value(
                        &mut state.audit.sample,
                        depth,
                        depth_text(depth, t.db_audit_all),
                    );
                }
            });
        if state.audit.running {
            spinner::spinner(ui);
            ui.label(RichText::new(t.db_audit_running).color(colors.text_muted));
        }
    });
    let Some(audit) = &state.audit.result else {
        return;
    };
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        for (value, label, colour) in [
            (audit.count(Severity::High), t.ax_high, colors.error),
            (audit.count(Severity::Medium), t.ax_medium, colors.warning),
            (audit.count(Severity::Low), t.ax_low, colors.info),
            (audit.personal_columns(), t.db_audit_personal, colors.accent),
        ] {
            Frame::new()
                .fill(mix(colors.surface, colour, 0.08))
                .corner_radius(8)
                .inner_margin(Margin::symmetric(14, 6))
                .show(ui, |ui| {
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(value.to_string())
                                .size(20.0)
                                .strong()
                                .color(colour),
                        );
                        ui.label(RichText::new(label).size(11.0).color(colors.text_muted));
                    });
                });
        }
        ui.vertical(|ui| {
            ui.label(
                RichText::new(fill(
                    if audit.tables == 1 {
                        t.db_audit_read_one
                    } else {
                        t.db_audit_read
                    },
                    &[&audit.tables, &audit.rows],
                ))
                .size(11.5)
                .color(colors.text_muted),
            );
            ui.horizontal(|ui| {
                if ui
                    .small_button(format!("{}  {}", icons::COPY, t.db_audit_copy))
                    .clicked()
                {
                    asked.copy =
                        Some(audit.markdown(
                            &state.source.as_ref().map(Source::label).unwrap_or_default(),
                        ));
                }
                let writing = state
                    .ai
                    .as_ref()
                    .is_some_and(|(p, j)| *p == Purpose::Audit && !j.done);
                if !audit.issues.is_empty()
                    && ui
                        .add_enabled(
                            !writing,
                            egui::Button::new(format!("{}  {}", icons::SPARKLE, t.db_audit_ai))
                                .small(),
                        )
                        .clicked()
                {
                    asked.ai = Some(Purpose::Audit);
                }
            });
        });
    });
    ui.add_space(6.0);
    if audit.issues.is_empty() {
        ui.label(
            RichText::new(t.db_audit_clean)
                .color(colors.success)
                .strong(),
        );
    }
    ScrollArea::vertical()
        .id_salt("vyron-db-audit")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if let Some((Purpose::Audit, job)) = &state.ai {
                if let Some(answer) = asked.answer {
                    answer(ui, job, t, colors);
                }
                ui.add_space(8.0);
            }
            for issue in &audit.issues {
                let severity = issue.kind.severity();
                let colour = severity_colour(severity, colors);
                let (name, advice) = kind_texts(issue.kind, t);
                let row = Frame::new()
                    .fill(mix(colors.surface, colour, 0.06))
                    .corner_radius(6)
                    .inner_margin(Margin::symmetric(8, 5))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            chip(ui, severity_name(severity, t), colour, colors);
                            ui.label(RichText::new(name).strong().color(colors.text));
                            if !issue.table.is_empty() {
                                let place = match &issue.column {
                                    Some(c) => format!("{}.{c}", issue.table),
                                    None => issue.table.clone(),
                                };
                                ui.label(
                                    RichText::new(place)
                                        .monospace()
                                        .size(12.0)
                                        .color(colors.accent),
                                );
                            }
                            if issue.sample > 0 {
                                ui.label(
                                    RichText::new(fill(
                                        t.db_audit_seen,
                                        &[&issue.count, &issue.sample],
                                    ))
                                    .size(11.5)
                                    .color(colors.text_muted),
                                );
                            }
                            if let Some(e) = &issue.example {
                                ui.label(
                                    RichText::new(e)
                                        .monospace()
                                        .size(11.5)
                                        .color(colors.text_muted),
                                );
                            }
                            if issue.kind.personal() {
                                chip(ui, t.db_audit_gdpr, colors.accent, colors);
                            }
                        });
                        ui.add(
                            egui::Label::new(
                                RichText::new(advice).size(12.0).color(colors.text_muted),
                            )
                            .wrap(),
                        );
                    })
                    .response;
                if !issue.table.is_empty()
                    && row
                        .interact(egui::Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                {
                    asked.pick = Some(issue.table.clone());
                }
            }
        });
}

/// Does what the tabs asked.
pub(crate) fn act(
    state: &mut DatabaseStudioState,
    app: &mut dyn Host,
    ctx: &egui::Context,
    asked: Asked,
    t: &Strings,
) {
    if let Some(source) = asked.compare {
        state.compare.read(source, app.repaint());
    }
    if asked.audit {
        state.start_audit();
    }
    if let Some(sql) = asked.to_editor {
        state.sql = sql;
        state.tab = Tab::Sql;
    }
    if let Some(text) = asked.copy {
        ctx.copy_text(text);
        app.say(vyron_core::log::Level::Info, t.db_copied.to_owned());
    }
    if let Some(purpose) = asked.ai {
        state.ask_ai(purpose, app);
    }
    if let Some(table) = asked.pick {
        state.tab = Tab::Data;
        state.pick(&table);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::Folder;
    use crate::tests::{SHOP, ask, database, opened, settled};

    #[test]
    fn two_schemas_are_compared_and_the_migration_makes_them_the_same() {
        let folder = Folder::with(&[]);
        let path = database(
            &folder,
            "shop.db",
            &format!("{SHOP} ALTER TABLE orders ADD COLUMN note TEXT;"),
        );
        database(
            &folder,
            "staging.db",
            &format!(
                "{SHOP} CREATE TABLE coupons (code TEXT PRIMARY KEY, percent INTEGER);
                 CREATE INDEX orders_total ON orders (total);"
            ),
        );
        let mut stage = opened(&folder, false);
        stage.click("Compare");
        // The other database of the project, one click away.
        stage.click("staging.db");
        stage.wait(|p| p.view.studio.compare.tables.is_some());
        stage.assert_shows(&[
            "Bring staging.db up to this one",
            "1 added · 2 removed · 0 changed · 1 losing data",
            "ALTER TABLE \"orders\" ADD COLUMN \"note\" TEXT;",
            "DROP TABLE \"coupons\";",
            "DROP INDEX \"orders_total\";",
            "loses data",
        ]);
        // The other way round: the opposite.
        stage.click("Bring this one up to staging.db");
        stage.assert_shows(&[
            "2 added · 1 removed · 0 changed · 1 losing data",
            "ALTER TABLE \"orders\" DROP COLUMN \"note\";",
            "CREATE TABLE \"coupons\"",
            "CREATE INDEX \"orders_total\" ON \"orders\" (\"total\");",
        ]);
        stage.click("Copy the migration");
        let copied = stage.view().copied.clone();
        assert!(copied.contains("DROP COLUMN \"note\""), "{copied}");
        // Read in the SQL tab, then run: nothing differs any more.
        stage.click("Into the SQL editor");
        assert_eq!(stage.view().studio.tab, Tab::Sql);
        assert_eq!(stage.view().studio.sql, copied);
        stage.click("Run");
        settled(&mut stage);
        // It drops a column: asked first.
        stage.assert_shows(&["This statement touches every row or deletes data for good."]);
        stage.click("Run anyway");
        settled(&mut stage);
        assert_eq!(ask(&path, "SELECT count(*) FROM coupons"), [["0"]]);
        stage.click("Compare");
        stage.assert_shows(&["The two schemas are the same."]);
        stage.assert_hides(&["DROP COLUMN", "losing data"]);
    }

    #[test]
    fn the_audit_shows_what_is_at_risk_masked_and_leads_to_the_table() {
        let folder = Folder::with(&[]);
        let token = format!("ghp_{}", "A1b2C3d4E5".repeat(4));
        let weak = "0123456789abcdef".repeat(2);
        database(
            &folder,
            "shop.db",
            &format!(
                "{SHOP} CREATE TABLE accounts (login TEXT, password TEXT, api TEXT);
                 INSERT INTO accounts VALUES
                     ('nora', 'tulips by the lake', '{token}'), ('hugo', '{weak}', NULL);"
            ),
        );
        let mut stage = opened(&folder, true);
        stage.click("Audit");
        stage.assert_shows(&["The audit reads 200 rows of each table"]);
        stage.click("Audit the database");
        stage.wait(|p| p.view.studio.audit.result.is_some());
        stage.assert_shows(&[
            "3 tables, 9 rows read",
            "Passwords in clear",
            "accounts.password",
            "1 of 2 read",
            "tuli•••",
            "Passwords hashed with MD5 or SHA",
            "Tokens or keys stored as is",
            "ghp_•••",
            "Email addresses",
            "customers.email",
            "2 of 2 read",
            "n•••@example.com",
            "Table without a primary key",
            "Foreign key without an index",
            "orders.customer_id",
        ]);
        // Never a value itself.
        stage.assert_hides(&["tulips", &token, &weak, "nora@"]);
        // The figures are those of the list.
        let audit = stage.view().studio.audit.result.clone().unwrap();
        for (severity, label) in [
            (Severity::High, "serious"),
            (Severity::Medium, "to fix"),
            (Severity::Low, "suggestion"),
        ] {
            let texts = stage.texts();
            // The figure is drawn just before its name, the first time.
            let at = texts.iter().position(|s| s == label).unwrap();
            assert_eq!(texts[at - 1], audit.count(severity).to_string(), "{label}");
            // Then one chip an issue.
            let chips = texts.iter().filter(|s| *s == label).count() - 1;
            assert_eq!(chips, audit.count(severity), "{label}");
        }
        // The model sees the masked report, and its answer is shown.
        stage.host().answer = "Hash the passwords with Argon2id first.".into();
        stage.click("How to protect this data");
        let asked = stage.host().asked.pop().unwrap();
        assert!(asked.contains("`accounts.password`"), "{asked}");
        assert!(!asked.contains("tulips") && !asked.contains(&token));
        stage.assert_shows(&["Hash the passwords with Argon2id first."]);
        // A click on an issue shows the rows of its table.
        stage.click("orders.customer_id");
        settled(&mut stage);
        assert_eq!(stage.view().studio.tab, Tab::Data);
        stage.assert_shows(&["rows 1–4 of 4", "99.75"]);
    }
}
