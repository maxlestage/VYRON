//! Code Radar: the notes left in the comments of the project, with their
//! age, and the secrets forgotten in its code (`vyron-understand`).

use egui::{Color32, RichText, ScrollArea, Ui};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_panel::host::Host;
use vyron_panel::look::Palette;
use vyron_panel::modal::{self, chip};
use vyron_panel::task::{self, Task};
use vyron_panel::tool::Tool;
use vyron_panel::unread::Unread;
use vyron_understand::radar::{Kind, Marker, Radar};

/// Which list is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    /// The notes.
    #[default]
    Notes,
    /// The secrets.
    Secrets,
}

/// The Code Radar window.
#[derive(Default)]
pub struct RadarState {
    /// Whether it is open.
    pub open: bool,
    /// The project read.
    pub root: Option<PathBuf>,
    /// What was found.
    pub radar: Option<Radar>,
    job: Option<Task<Radar>>,
    /// Which list.
    pub tab: Tab,
    /// The kinds of notes hidden.
    pub hidden: HashSet<Kind>,
    /// The oldest notes first, instead of file by file.
    pub oldest: bool,
    /// What the last reading of the project left out.
    unread: Unread,
}

impl RadarState {
    /// Whether the project is being read.
    pub fn scanning(&self) -> bool {
        self.job.is_some()
    }
}

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

fn kind_color(kind: Kind, colors: &Palette) -> Color32 {
    match kind {
        Kind::Bug | Kind::Fixme => colors.error,
        Kind::Hack | Kind::Xxx => colors.warning,
        Kind::Todo => colors.info,
    }
}

impl RadarState {
    /// Lets go of the project read: what is asked for it, what was found.
    fn forget(&mut self) {
        self.job = None;
        self.root = None;
        self.radar = None;
        self.unread = Unread::default();
    }
}

impl Tool for RadarState {
    fn is_open(&self) -> bool {
        self.open
    }

    fn unread(&self) -> Option<&Unread> {
        Some(&self.unread)
    }

    /// Opens Code Radar and reads the project again.
    fn show(&mut self, host: &mut dyn Host) {
        let root = host.root();
        if root != self.root {
            self.forget();
        }
        self.root = root.clone();
        self.open = true;
        // The work before is told to stop.
        self.job = None;
        let Some(root) = root else {
            return;
        };
        let exclude = host.exclude();
        self.unread = host.unread();
        self.job = Some(Task::spawn("vyron-radar", &host.repaint(), move |w| {
            vyron_understand::radar::scan(&root, &exclude, w.stop_flag())
        }));
    }

    fn leave(&mut self, _host: &mut dyn Host, _left: &std::path::Path) {
        self.forget();
    }

    /// Takes what the reading found.
    fn poll(&mut self, host: &mut dyn Host) {
        if let Some(radar) = task::take(&mut self.job, host, |t| t.rd_title) {
            self.radar = Some(radar);
        }
    }

    fn window(
        &mut self,
        host: &mut dyn Host,
        ctx: &egui::Context,
        t: &'static Strings,
        colors: &Palette,
    ) -> bool {
        window(self, host, ctx, t, colors)
    }
}

/// The window of Code Radar; `true` when the person closed it.
fn window(
    me: &mut RadarState,
    host: &mut dyn Host,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) -> bool {
    if !me.open {
        return false;
    }
    let mut closed = false;
    let mut goto: Option<(PathBuf, usize)> = None;
    let subtitle = match &me.radar {
        Some(r) if r.cut => format!("{} · {}", fill(t.rd_summary, &[&r.files]), t.rd_cut),
        Some(r) => fill(t.rd_summary, &[&r.files]),
        None => String::new(),
    };
    let state = &mut *me;
    let header = modal::show(
        ctx,
        "vyron-radar",
        t,
        colors,
        (vyron_panel::icons::RADAR, t.rd_title, &subtitle),
        (920.0, 640.0),
        Some(t.pw_refresh),
        |ui| {
            if state.root.is_none() {
                ui.label(RichText::new(t.tm_no_folder).color(colors.text_muted));
                return;
            }
            if state.scanning() {
                ui.horizontal(|ui| {
                    vyron_panel::spinner::spinner(ui);
                    ui.label(t.rd_scanning);
                });
            }
            let Some(radar) = &state.radar else {
                return;
            };
            ui.horizontal(|ui| {
                for (tab, label) in [
                    (Tab::Notes, fill(t.rd_notes, &[&radar.markers.len()])),
                    (Tab::Secrets, fill(t.rd_secrets, &[&radar.secrets.len()])),
                ] {
                    let mut text = RichText::new(label);
                    if tab == Tab::Secrets && !radar.secrets.is_empty() {
                        text = text.color(colors.error);
                    }
                    if ui.selectable_label(state.tab == tab, text).clicked() {
                        state.tab = tab;
                    }
                }
            });
            ui.separator();
            match state.tab {
                Tab::Notes => notes(
                    ui,
                    NoteFilters {
                        hidden: &mut state.hidden,
                        oldest: &mut state.oldest,
                    },
                    radar,
                    t,
                    colors,
                    &mut goto,
                ),
                Tab::Secrets => secrets(ui, radar, t, colors, &mut goto),
            }
        },
    );
    if header.refresh {
        me.show(host);
    }
    if let Some((rel, line)) = goto {
        let root = me.root.clone().unwrap_or_default();
        me.open = false;
        host.open_file(root.join(rel), line, 0);
    } else if header.close {
        me.open = false;
        // The work before is told to stop.
        me.job = None;
        closed = true;
    }
    closed
}

/// The filters of the notes.
struct NoteFilters<'a> {
    hidden: &'a mut HashSet<Kind>,
    oldest: &'a mut bool,
}

fn notes(
    ui: &mut Ui,
    f: NoteFilters<'_>,
    radar: &Radar,
    t: &'static Strings,
    colors: &Palette,
    goto: &mut Option<(PathBuf, usize)>,
) {
    if radar.markers.is_empty() {
        ui.label(RichText::new(t.rd_no_notes).color(colors.text_muted));
        return;
    }
    ui.horizontal(|ui| {
        for kind in Kind::ALL {
            let count = radar.markers.iter().filter(|m| m.kind == kind).count();
            if count == 0 {
                continue;
            }
            let on = !f.hidden.contains(&kind);
            let text = RichText::new(format!("{} {count}", kind.word()))
                .monospace()
                .color(if on {
                    kind_color(kind, colors)
                } else {
                    colors.text_muted
                });
            if ui.selectable_label(on, text).clicked() {
                if on {
                    f.hidden.insert(kind);
                } else {
                    f.hidden.remove(&kind);
                }
            }
        }
        ui.separator();
        if ui.selectable_label(!*f.oldest, t.rd_by_file).clicked() {
            *f.oldest = false;
        }
        if ui.selectable_label(*f.oldest, t.rd_oldest).clicked() {
            *f.oldest = true;
        }
    });
    ui.add_space(4.0);
    let mut shown: Vec<&Marker> = radar
        .markers
        .iter()
        .filter(|m| !f.hidden.contains(&m.kind))
        .collect();
    if *f.oldest {
        // The oldest first; the ones not committed at the end.
        shown.sort_by_key(|m| m.time.unwrap_or(i64::MAX));
    }
    let now = now_secs();
    ScrollArea::vertical()
        .id_salt("vyron-radar-notes")
        .auto_shrink([false, false])
        .show_rows(ui, 24.0, shown.len(), |ui, range| {
            let mut last: Option<&Path> =
                range.start.checked_sub(1).map(|i| shown[i].file.as_path());
            for m in &shown[range] {
                if !*f.oldest && last != Some(m.file.as_path()) {
                    last = Some(m.file.as_path());
                    ui.label(
                        RichText::new(m.file.display().to_string())
                            .size(11.5)
                            .strong()
                            .color(colors.text_muted),
                    );
                }
                ui.horizontal(|ui| {
                    ui.set_height(20.0);
                    ui.add_space(8.0);
                    chip(ui, m.kind.word(), kind_color(m.kind, colors), colors);
                    let place = if *f.oldest {
                        format!("{}:{}", m.file.display(), m.line + 1)
                    } else {
                        format!("{}", m.line + 1)
                    };
                    ui.label(
                        RichText::new(place)
                            .monospace()
                            .size(11.5)
                            .color(colors.text_muted),
                    );
                    let text = if m.text.is_empty() {
                        "…"
                    } else {
                        m.text.as_str()
                    };
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let age = match (m.time, &m.author) {
                            (Some(time), Some(author)) => {
                                format!("{author} · {}", vyron_panel::ago(t, (now - time).max(0)))
                            }
                            _ => t.rd_not_committed.to_owned(),
                        };
                        ui.label(RichText::new(age).size(11.5).color(colors.text_muted));
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            let link = ui
                                .add(
                                    egui::Label::new(RichText::new(text).color(colors.text))
                                        .truncate()
                                        .sense(egui::Sense::click()),
                                )
                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                            if link.clicked() {
                                *goto = Some((m.file.clone(), m.line));
                            }
                        });
                    });
                });
            }
        });
}

use crate::secret_name;

fn secrets(
    ui: &mut Ui,
    radar: &Radar,
    t: &'static Strings,
    colors: &Palette,
    goto: &mut Option<(PathBuf, usize)>,
) {
    if radar.secrets.is_empty() {
        ui.label(RichText::new(t.rd_no_secrets).color(colors.success));
        return;
    }
    ui.label(
        RichText::new(t.rd_secrets_help)
            .size(12.0)
            .color(colors.text_muted),
    );
    ui.add_space(4.0);
    ScrollArea::vertical()
        .id_salt("vyron-radar-secrets")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for s in &radar.secrets {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(vyron_panel::icons::KEY).color(if s.sure {
                        colors.error
                    } else {
                        colors.warning
                    }));
                    ui.label(RichText::new(secret_name(s, t)).strong());
                    if !s.sure {
                        chip(ui, t.rd_maybe, colors.warning, colors);
                    }
                    ui.label(
                        RichText::new(&s.preview)
                            .monospace()
                            .color(colors.text_muted),
                    );
                    let place = format!("{}:{}", s.file.display(), s.line + 1);
                    if ui
                        .link(RichText::new(place).monospace().size(12.0))
                        .clicked()
                    {
                        *goto = Some((s.file.clone(), s.line));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if s.in_test {
                            chip(ui, t.rd_in_test, colors.text_muted, colors)
                                .on_hover_text(t.rd_in_test_help);
                        } else if s.in_git {
                            chip(ui, t.rd_in_git, colors.error, colors)
                                .on_hover_text(t.rd_in_git_help);
                        } else {
                            chip(ui, t.rd_local, colors.text_muted, colors);
                        }
                    });
                });
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::{Folder, Stage};
    use vyron_panel::fake::Fake;

    /// Runs Git in the folder, as Nora, `ago` seconds in the past.
    fn git(root: &Path, ago: i64, args: &[&str]) {
        let date = format!("{} +0000", now_secs() - ago);
        let out = std::process::Command::new("git")
            .current_dir(root)
            .args(["-c", "user.name=Nora Petit"])
            .args(["-c", "user.email=nora@example.com"])
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .env("GIT_AUTHOR_DATE", &date)
            .env("GIT_COMMITTER_DATE", &date)
            .output()
            .expect("git");
        assert!(out.status.success(), "git {args:?}: {out:?}");
    }

    /// Where `name` of the folder `src` is, as the radar writes it.
    fn src(name: &str) -> PathBuf {
        Path::new("src").join(name)
    }

    /// A project with a note of forty days, one of three days and one that
    /// is not committed; and the token `secret` in the code.
    fn project(secret: &str) -> Folder {
        let day = 86_400;
        let cart = "fn total() {}\n// TODO: round the total\n";
        let folder = Folder::with(&[("src/pay.rs", "// FIXME(nora): try the card again\n")]);
        let root = &folder.0;
        git(root, 0, &["init", "-q"]);
        git(root, 0, &["add", "-A"]);
        git(root, 40 * day + 60, &["commit", "-q", "-m", "Pay"]);
        std::fs::write(root.join(src("cart.rs")), cart).unwrap();
        std::fs::write(
            root.join(src("mail.rs")),
            format!("fn send() {{}}\n\nconst TOKEN: &str = \"{secret}\";\n"),
        )
        .unwrap();
        git(root, 0, &["add", "-A"]);
        git(root, 3 * day + 60, &["commit", "-q", "-m", "Cart"]);
        std::fs::write(
            root.join(src("cart.rs")),
            format!("{cart}/* HACK: one currency */\n"),
        )
        .unwrap();
        folder
    }

    /// Those of `parts` on screen, from the top down.
    fn in_order(stage: &Stage<RadarState>, parts: &[&str]) -> Vec<String> {
        let mut placed = stage.placed();
        placed.sort_by(|a, b| a.1.top().total_cmp(&b.1.top()));
        let texts = placed.into_iter().map(|(text, _)| text);
        texts.filter(|t| parts.contains(&t.as_str())).collect()
    }

    #[test]
    fn the_notes_of_the_comments_show_their_age_and_lead_to_their_line() {
        let folder = project("");
        let mut stage = Stage::<RadarState>::open(Fake::on(&folder.0));
        stage.wait(|p| p.view.radar.is_some());
        let (cart, pay) = (src("cart.rs"), src("pay.rs"));
        stage.assert_shows(&[
            "3 files read",
            "Notes (3)",
            "Secrets (0)",
            "FIXME 1",
            "HACK 1",
            "TODO 1",
            &cart.display().to_string(),
            &pay.display().to_string(),
            "Nora Petit · a month ago",
            "Nora Petit · 3 days ago",
            "not committed yet",
        ]);
        stage.assert_hides(&["BUG", "XXX"]);
        let notes = ["round the total", "one currency", "try the card again"];
        assert_eq!(in_order(&stage, &notes), notes);

        stage.click("Oldest first");
        assert_eq!(
            in_order(&stage, &notes),
            ["try the card again", "round the total", "one currency"]
        );
        stage.assert_shows(&[
            &format!("{}:1", pay.display()),
            &format!("{}:2", cart.display()),
            &format!("{}:3", cart.display()),
        ]);
        stage.click("FIXME 1");
        assert_eq!(
            in_order(&stage, &notes),
            ["round the total", "one currency"]
        );

        stage.click("round the total");
        assert_eq!(stage.host().places, [(folder.0.join(cart), 1, 0)]);
        assert!(!stage.view().is_open(), "it leaves the place to the file");
    }

    #[test]
    fn a_token_in_the_code_shows_masked_and_leads_to_its_line() {
        // Built here, so that this file holds no real-looking token.
        let token = format!("ghp_{}", "A1b2C3d4E5".repeat(4));
        let folder = project(&token);
        let mut stage = Stage::<RadarState>::open(Fake::on(&folder.0));
        stage.wait(|p| p.view.radar.is_some());
        stage.click("Secrets (1)");
        stage.assert_shows(&[
            "GitHub token",
            "ghp_A1b2…",
            "In Git: it is in the history, revoke it",
        ]);
        stage.assert_hides(&[&token, "round the total"]);
        let mail = src("mail.rs");
        stage.click(&format!("{}:3", mail.display()));
        assert_eq!(stage.host().places, [(folder.0.join(mail), 2, 0)]);
    }

    #[test]
    fn nothing_is_left_of_a_project_once_it_is_closed() {
        let first = Folder::with(&[("shop.js", "// TODO: the coupons\n")]);
        let mut stage = Stage::<RadarState>::open(Fake::on(&first.0));
        stage.wait(|p| p.view.radar.is_some());
        stage.assert_shows(&["the coupons"]);
        // Closed, the tool lets it go too: its buttons cannot write there.
        stage.view().open = false;
        stage.goes_to(None);
        assert_eq!(stage.view().root, None);
        stage.view().open = true;
        stage.draw();
        stage.assert_hides(&["the coupons"]);
        stage.assert_shows(&["Open a project folder first."]);
    }
}
