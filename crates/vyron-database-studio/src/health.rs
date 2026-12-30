//! The Health tab of Database Studio: how large the tables are, who works in
//! the database, the indexes nothing uses, and the upkeep. Looking changes
//! nothing; stopping a query and cleaning ask twice, and not in read only.

use crate::DatabaseStudioState;
use egui::{Button, Grid, Label, RichText, ScrollArea, Ui};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_db::admin::{Health, Session};
use vyron_db::{Conn, Engine};
use vyron_panel::look::Palette;
use vyron_panel::modal::chip;
use vyron_panel::spinner;

/// The most tables shown, the largest ones.
const TABLES: usize = 100;

/// How much of a query is shown.
const QUERY: usize = 300;

/// What the tab holds.
#[derive(Default)]
pub struct HealthState {
    /// What the database was like, when it was looked at.
    pub seen: Option<Health>,
    /// It is being looked at, or its upkeep goes on.
    pub running: bool,
    /// What the last upkeep found, and which it was.
    pub told: Option<(Work, Vec<String>)>,
    /// What waits for a second click.
    sure: Option<Ask>,
}

/// An upkeep of the whole database.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Work {
    /// Looks for what is damaged.
    Check,
    /// Gives back the room of what was deleted.
    Clean,
}

/// What the person asks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ask {
    /// To look again.
    Look,
    /// To measure the tables of a large file.
    Measure,
    /// An upkeep.
    Work(Work),
    /// To stop the query of this session.
    Stop(u64),
    /// This SQL in the editor.
    Sql(String),
    /// The rows of this table.
    Pick(String),
}

/// For how long, in few letters: the same in every language.
fn lasts(seconds: u64) -> String {
    match seconds {
        0..60 => format!("{seconds} s"),
        60..3_600 => format!("{} min", seconds / 60),
        3_600..86_400 => format!("{} h {:02}", seconds / 3_600, seconds % 3_600 / 60),
        _ => format!("{} d", seconds / 86_400),
    }
}

/// The tab. What the person asks, once they are sure.
pub fn tab(
    ui: &mut Ui,
    state: &mut DatabaseStudioState,
    t: &'static Strings,
    colors: &Palette,
) -> Option<Ask> {
    let engine = state.engine();
    let read_only = state.read_only;
    let its = &mut state.health;
    if its.seen.is_none() && !its.running {
        return Some(Ask::Look);
    }
    let muted = |text: String| RichText::new(text).size(12.0).color(colors.text_muted);
    let mut asked = None;
    ui.horizontal_wrapped(|ui| {
        if let Some(seen) = &its.seen {
            let size = seen.size.map(|size| t.size(size)).unwrap_or_default();
            let about = [engine.name(), &seen.version, &size];
            let about: Vec<&str> = about.into_iter().filter(|text| !text.is_empty()).collect();
            ui.label(RichText::new(about.join(" · ")).strong());
            if let Some(free) = seen.free.filter(|free| *free > 0) {
                ui.label(muted(fill(t.dbh_free, &[&t.size(free)])));
            }
        }
        if its.running {
            spinner::spinner(ui);
            return;
        }
        if ui.button(t.dbh_look).clicked() {
            asked = Some(Ask::Look);
        }
        if Conn::can_check(engine) && ui.button(t.dbh_check).clicked() {
            asked = Some(Ask::Work(Work::Check));
        }
        let clean = Ask::Work(Work::Clean);
        let waits = its.sure.as_ref() == Some(&clean);
        let text = if waits { t.dbh_sure } else { t.dbh_clean };
        let r = ui.add_enabled(!read_only, Button::new(text));
        let hint = if read_only {
            t.dbh_read_only
        } else {
            t.dbh_clean_hint
        };
        if r.on_hover_text(hint).on_disabled_hover_text(hint).clicked() {
            asked = Some(clean);
        }
    });
    if let Some((work, wrong)) = &its.told {
        let (text, color) = match (work, wrong.is_empty()) {
            (Work::Check, true) => (t.dbh_sound.to_owned(), colors.success),
            (Work::Clean, true) => (t.dbh_cleaned.to_owned(), colors.success),
            (_, false) => (wrong.join("\n"), colors.error),
        };
        ui.add(Label::new(RichText::new(text).size(12.5).color(color)).wrap());
    }
    let Some(seen) = &its.seen else {
        return asked;
    };
    ui.add_space(6.0);
    let title = |ui: &mut Ui, text: String| {
        ui.add_space(8.0);
        ui.label(RichText::new(text).size(13.5).strong());
    };
    let scroll = ScrollArea::vertical().id_salt("vyron-db-health");
    scroll.auto_shrink([false, false]).show(ui, |ui| {
        if engine != Engine::Sqlite {
            title(ui, fill(t.dbh_sessions, &[&t.count(seen.sessions.len())]));
            for session in &seen.sessions {
                let stop = Ask::Stop(session.id);
                let waits = its.sure.as_ref() == Some(&stop);
                if at_work(ui, session, (read_only, waits), t, colors) {
                    asked = Some(stop);
                }
            }
        }
        if !seen.unused.is_empty() {
            title(ui, fill(t.dbh_unused, &[&t.count(seen.unused.len())]));
            ui.add(Label::new(muted(t.dbh_unused_why.to_owned())).wrap());
            for one in &seen.unused {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&one.index).monospace().size(12.0));
                    let size = one.size.map(|size| format!(" · {}", t.size(size)));
                    ui.label(muted(format!("{}{}", one.table, size.unwrap_or_default())));
                    if ui.small_button(t.dbh_drop).clicked() {
                        asked = Some(Ask::Sql(one.drop_sql(engine)));
                    }
                });
            }
        }
        if seen.unmeasured {
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(muted(t.dbh_large.to_owned()));
                if ui.button(t.dbh_measure).clicked() {
                    asked = Some(Ask::Measure);
                }
            });
            return;
        }
        title(ui, fill(t.dbh_tables, &[&t.count(seen.tables.len())]));
        let grid = Grid::new("vyron-db-sizes").num_columns(4).striped(true);
        grid.spacing([24.0, 4.0]).show(ui, |ui| {
            for name in [t.dbh_table, t.dbh_rows, t.dbh_data, t.dbh_indexes] {
                ui.label(muted(name.to_owned()));
            }
            ui.end_row();
            for one in seen.tables.iter().take(TABLES) {
                let name = RichText::new(&one.table).monospace().size(12.0);
                if ui.link(name).clicked() {
                    asked = Some(Ask::Pick(one.table.clone()));
                }
                let rows = one.rows.map(|rows| t.count(rows as usize));
                ui.label(muted(rows.unwrap_or_else(|| "–".to_owned())));
                ui.label(RichText::new(t.size(one.data)).size(12.0));
                ui.label(RichText::new(t.size(one.indexes)).size(12.0));
                ui.end_row();
            }
        });
    });
    // What changes something is asked twice, the second time on the same
    // button.
    match asked {
        Some(ask @ (Ask::Stop(_) | Ask::Work(Work::Clean))) if its.sure.as_ref() != Some(&ask) => {
            its.sure = Some(ask);
            None
        }
        Some(ask) => {
            its.sure = None;
            Some(ask)
        }
        None => None,
    }
}

/// Somebody connected. Whether their query is to be stopped.
fn at_work(
    ui: &mut Ui,
    session: &Session,
    (read_only, sure): (bool, bool),
    t: &Strings,
    colors: &Palette,
) -> bool {
    let mut stop = false;
    let muted = |text: String| RichText::new(text).size(12.0).color(colors.text_muted);
    ui.horizontal(|ui| {
        let color = if session.busy {
            colors.success
        } else {
            colors.text_muted
        };
        chip(ui, &session.state, color, colors);
        ui.label(RichText::new(&session.user).strong());
        ui.label(muted(format!(
            "{} · {} · {}",
            session.from,
            lasts(session.seconds),
            session.id
        )));
        if session.own {
            chip(ui, t.dbh_own, colors.info, colors);
        }
        if !session.waits_for.is_empty() {
            let who: Vec<String> = session.waits_for.iter().map(u64::to_string).collect();
            let text = fill(t.dbh_waits, &[&who.join(", ")]);
            ui.label(RichText::new(text).size(12.0).color(colors.warning));
        }
        if session.busy && !session.own {
            let text = if sure { t.dbh_sure } else { t.dbh_stop };
            let r = ui.add_enabled(!read_only, Button::new(text).small());
            stop = r.on_disabled_hover_text(t.dbh_read_only).clicked();
        }
    });
    // What this window asks to draw the list is not worth a line.
    if !session.own && !session.sql.trim().is_empty() {
        let one = session.sql.split_whitespace().collect::<Vec<_>>().join(" ");
        let mut shown: String = one.chars().take(QUERY).collect();
        if shown.len() < one.len() {
            shown.push('…');
        }
        ui.indent(("vyron-db-session", session.id), |ui| {
            ui.add(Label::new(RichText::new(shown).monospace().size(11.5)).wrap());
        });
    }
    stop
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Tab;
    use crate::stage::Folder;
    use crate::tests::{SHOP, ask, database, opened, settled};
    use vyron_db::admin::{Size, Unused};

    /// A file says its tables and its room; it is checked in read only, and
    /// cleaned only without, once the person said so twice.
    #[test]
    fn a_file_is_looked_at_checked_then_cleaned() {
        let folder = Folder::with(&[]);
        let path = database(&folder, "shop.db", SHOP);
        let much = "CREATE TABLE old (text TEXT);
            INSERT INTO old SELECT hex(randomblob(50000)) FROM customers;
            DELETE FROM old";
        ask(&path, much);
        let size = || path.metadata().unwrap().len();
        let before = size();
        let mut stage = opened(&folder, true);
        stage.click("Health");
        settled(&mut stage);
        stage.assert_shows(&["Tables (3)", "customers", "could be given back"]);
        // A file has nobody else in it.
        stage.assert_hides(&["Connected now"]);
        stage.click("Look for damage");
        settled(&mut stage);
        stage.assert_shows(&["Nothing is damaged."]);
        stage.click("Clean");
        settled(&mut stage);
        assert_eq!(size(), before);

        stage.click("Read only");
        settled(&mut stage);
        stage.click("Clean");
        stage.assert_shows(&["Sure? Click again"]);
        assert_eq!(size(), before);
        stage.click("Sure? Click again");
        settled(&mut stage);
        stage.assert_shows(&["The database was cleaned."]);
        stage.assert_hides(&["could be given back"]);
        assert!(size() < before);
        // That of the list, below the name of the table picked.
        let placed = stage.placed();
        let name = placed.iter().rfind(|(text, _)| text == "customers");
        stage.click_at(name.unwrap().1.center());
        settled(&mut stage);
        assert_eq!(stage.view().studio.tab, Tab::Data);
    }

    /// What a server says: who waits for whom, what is stopped only when one
    /// may write, and an index taken away by SQL that is read first.
    #[test]
    fn a_server_says_who_is_at_work_on_it() {
        let folder = Folder::with(&[]);
        database(&folder, "shop.db", SHOP);
        let mut stage = opened(&folder, true);
        let session = |id, busy, own, waits_for: &[u64]| Session {
            id,
            user: "nora".into(),
            from: "till".into(),
            busy,
            state: if busy { "active" } else { "idle" }.into(),
            seconds: 75,
            sql: "UPDATE goods\n  SET n = 1".into(),
            waits_for: waits_for.to_vec(),
            own,
        };
        let seen = Health {
            version: "19.1".into(),
            tables: vec![Size {
                table: "goods".into(),
                rows: Some(12_000),
                data: 2_000_000,
                indexes: 0,
            }],
            sessions: vec![
                session(7, true, false, &[8]),
                session(8, false, false, &[]),
                session(9, true, true, &[]),
            ],
            unused: vec![Unused {
                index: "goods_old".into(),
                table: "goods".into(),
                size: Some(5_000_000),
            }],
            ..Health::default()
        };
        let studio = &mut stage.view().studio;
        studio.tab = Tab::Health;
        studio.source = vyron_db::Source::parse("postgres://nora@localhost/shop");
        studio.health.seen = Some(seen);
        stage.draw();
        stage.assert_shows(&[
            "PostgreSQL · 19.1",
            "Connected now (3)",
            "till · 1 min · 7",
            "waits for 8",
            "UPDATE goods SET n = 1",
            "this window",
            "Indexes nothing uses (1)",
            "12,000",
        ]);
        // Read only: nobody is stopped.
        stage.click("Stop its query");
        stage.assert_hides(&["Sure? Click again"]);
        stage.view().studio.read_only = false;
        stage.draw();
        stage.click("Stop its query");
        stage.assert_shows(&["Sure? Click again"]);
        stage.click("Write the SQL");
        let studio = &mut stage.view().studio;
        assert_eq!(studio.tab, Tab::Sql);
        assert_eq!(studio.sql, "DROP INDEX \"goods_old\";");
        // A very large file is read whole only when it is asked.
        studio.tab = Tab::Health;
        studio.health.seen = Some(Health {
            unmeasured: true,
            ..Health::default()
        });
        stage.draw();
        stage.assert_hides(&["Tables ("]);
        stage.click("Measure the tables");
        settled(&mut stage);
        stage.assert_shows(&["Tables (2)"]);
    }
}
