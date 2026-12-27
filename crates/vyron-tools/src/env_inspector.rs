//! Env Inspector: the `.env` files of the project side by side, checked
//! against the variables its code reads ([`crate::env`]).

use crate::env::{Inspection, Problem, is_secret};
use crate::rewrite::rewrite_file;
use egui::{Align, Color32, Frame, Layout, Margin, RichText, ScrollArea, Sense, Ui};
use std::path::{Path, PathBuf};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_panel::host::Host;
use vyron_panel::look::Palette;
use vyron_panel::modal::{self, chip};
use vyron_panel::task::{self, Task};
use vyron_panel::tool::Tool;
use vyron_panel::unread::Unread;

/// The Env Inspector window.
#[derive(Default)]
pub struct EnvInspectorState {
    /// Whether it is open.
    pub open: bool,
    /// The project read.
    pub root: Option<PathBuf>,
    /// What was found.
    pub data: Option<Inspection>,
    /// Whether the values show, secrets too.
    pub reveal: bool,
    /// The key chosen.
    pub selected: Option<String>,
    job: Option<Task<Inspection>>,
    /// What the last reading of the project left out.
    unread: Unread,
}

impl EnvInspectorState {
    /// Whether the project is being read.
    pub fn reading(&self) -> bool {
        self.job.is_some()
    }
}

/// What the window asks the workbench to do.
#[derive(Default)]
struct Asked {
    ignore: Option<PathBuf>,
    add_missing: Option<usize>,
    create_example: bool,
    goto: Option<(PathBuf, usize)>,
}

impl EnvInspectorState {
    /// Opens the Env Inspector and reads the project.
    fn show_env_inspector(&mut self, host: &mut dyn Host) {
        let root = host.root();
        if root != self.root {
            self.forget();
        }
        self.root = root;
        self.open = true;
        self.read_env(host);
    }

    fn read_env(&mut self, host: &mut dyn Host) {
        // The work before is told to stop.
        self.job = None;
        let Some(root) = self.root.clone() else {
            return;
        };
        let exclude = host.exclude();
        self.unread = host.unread();
        self.job = Some(Task::spawn("vyron-env", &host.repaint(), move |w| {
            crate::env::inspect(&root, &exclude, w.stop_flag())
        }));
    }

    /// Takes what the reading found.
    fn env_inspector_poll(&mut self, host: &mut dyn Host) {
        if let Some(data) = task::take(&mut self.job, host, |t| t.ei_title) {
            self.data = Some(data);
        }
    }

    /// Writes a file of the project, says so, and reads the project again.
    fn write_env_file(
        &mut self,
        host: &mut dyn Host,
        rel: &Path,
        change: impl FnOnce(&str) -> String,
    ) {
        let Some(root) = self.root.clone() else {
            return;
        };
        let t = host.strings();
        if rewrite_file(host, &root, rel, change) {
            host.say(Level::Info, fill(t.ei_written, &[&rel.display()]));
        }
        self.read_env(host);
    }

    fn act_on_env(&mut self, host: &mut dyn Host, asked: Asked) {
        let Some(root) = self.root.clone() else {
            return;
        };
        if let Some(rel) = asked.ignore {
            let name = rel.to_string_lossy().replace('\\', "/");
            self.write_env_file(host, Path::new(".gitignore"), |old| {
                let end = match old {
                    "" => "",
                    _ if old.ends_with('\n') => "",
                    _ => "\n",
                };
                format!("{old}{end}/{name}\n")
            });
        }
        if let Some(i) = asked.add_missing
            && let Some(data) = &self.data
            && let Some(file) = data.files.get(i)
        {
            let missing = data.missing(i);
            let values: Vec<(String, String)> = missing
                .iter()
                .map(|k| {
                    let example = data
                        .files
                        .iter()
                        .filter(|f| f.example)
                        .find_map(|f| f.get(k))
                        .map_or("", |v| v.value.as_str());
                    ((*k).to_owned(), example.to_owned())
                })
                .collect();
            let rel = file.path.clone();
            self.write_env_file(host, &rel, |old| {
                let values: Vec<(&str, &str)> =
                    (values.iter()).map(|(k, v)| (&**k, &**v)).collect();
                crate::env::with_keys(old, &values)
            });
        }
        if asked.create_example
            && let Some(data) = &self.data
        {
            let text = data.example_text();
            self.write_env_file(host, Path::new(".env.example"), |_| text);
        }
        if let Some((rel, line)) = asked.goto {
            self.open = false;
            host.open_file(root.join(rel), line, 0);
        }
    }
}

impl EnvInspectorState {
    /// Lets go of the project read: what is asked for it, what was found.
    fn forget(&mut self) {
        self.job = None;
        self.root = None;
        self.data = None;
        self.selected = None;
        // The values of the next project are asked for again.
        self.reveal = false;
        self.unread = Unread::default();
    }
}

impl Tool for EnvInspectorState {
    fn is_open(&self) -> bool {
        self.open
    }

    fn unread(&self) -> Option<&Unread> {
        Some(&self.unread)
    }

    fn show(&mut self, host: &mut dyn Host) {
        self.show_env_inspector(host);
    }

    fn leave(&mut self, _host: &mut dyn Host, _left: &std::path::Path) {
        self.forget();
    }

    fn poll(&mut self, host: &mut dyn Host) {
        self.env_inspector_poll(host);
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

/// A value as shown: masked when secret, unless asked.
pub fn shown_value(key: &str, value: &str, reveal: bool) -> String {
    if value.is_empty() {
        return String::new();
    }
    if is_secret(key) && !reveal {
        return "••••••".to_owned();
    }
    let one: String = value
        .chars()
        .take(32)
        .map(|c| if c == '\n' { '⏎' } else { c })
        .collect();
    if value.chars().count() > 32 {
        format!("{one}…")
    } else {
        one
    }
}

/// The window of the Env Inspector; `true` when the person closed it.
fn window(
    me: &mut EnvInspectorState,
    host: &mut dyn Host,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) -> bool {
    if !me.open {
        return false;
    }
    let mut closed = false;
    let mut asked = Asked::default();
    let subtitle = match &me.data {
        Some(d) => fill(t.ei_summary, &[&d.files.len(), &d.keys().len()]),
        None => String::new(),
    };
    let state = &mut *me;
    let header = modal::show(
        ctx,
        "vyron-env-inspector",
        t,
        colors,
        (vyron_panel::icons::VARIABLES, t.ei_title, &subtitle),
        (1180.0, 740.0),
        Some(t.pw_refresh),
        |ui| {
            if state.root.is_none() {
                ui.label(RichText::new(t.tm_no_folder).color(colors.text_muted));
                return;
            }
            ui.label(
                RichText::new(t.ei_intro)
                    .size(12.0)
                    .color(colors.text_muted),
            );
            ui.add_space(4.0);
            let Some(data) = &state.data else {
                ui.horizontal(|ui| {
                    vyron_panel::spinner::spinner(ui);
                    ui.label(RichText::new(t.pw_reading).color(colors.text_muted));
                });
                return;
            };
            if data.files.is_empty() && data.usages.is_empty() {
                ui.add_space(12.0);
                ui.label(RichText::new(t.ei_none).color(colors.text_muted));
                return;
            }
            findings(ui, data, host.git_waits().as_deref(), t, colors, &mut asked);
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.checkbox(&mut state.reveal, t.ei_show_values);
                if state.reading() {
                    vyron_panel::spinner::spinner(ui);
                }
            });
            let avail = ui.available_size();
            let side = 320.0_f32.min(avail.x * 0.32);
            let Some(data) = state.data.as_ref() else {
                return;
            };
            let mut pick = None;
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(avail.x - side - 12.0);
                    ui.set_max_height(avail.y);
                    grid(
                        ui,
                        data,
                        state.reveal,
                        state.selected.as_deref(),
                        t,
                        colors,
                        &mut pick,
                    );
                });
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    ui.set_width(side);
                    detail(
                        ui,
                        data,
                        state.selected.as_deref(),
                        state.reveal,
                        t,
                        colors,
                        &mut asked,
                    );
                });
            });
            if let Some(k) = pick {
                state.selected = if state.selected.as_deref() == Some(k.as_str()) {
                    None
                } else {
                    Some(k)
                };
            }
        },
    );
    if header.refresh {
        me.read_env(host);
    }
    if header.close && asked.goto.is_none() {
        me.open = false;
        // The work before is told to stop.
        me.job = None;
        closed = true;
    }
    me.act_on_env(host, asked);
    closed
}

/// A line of the findings: a dot of colour, what it says, maybe a button.
fn finding(
    ui: &mut Ui,
    colour: Color32,
    text: &str,
    button: Option<&str>,
    colors: &Palette,
) -> bool {
    let mut clicked = false;
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), Sense::hover());
        ui.painter().circle_filled(r.center(), 4.0, colour);
        ui.add(egui::Label::new(RichText::new(text).size(12.5).color(colors.text)).wrap());
        if let Some(b) = button {
            clicked = ui.small_button(b).clicked();
        }
    });
    clicked
}

/// What is wrong, the worst first, each with what to do.
fn findings(
    ui: &mut Ui,
    data: &Inspection,
    git_waits: Option<&str>,
    t: &Strings,
    colors: &Palette,
    asked: &mut Asked,
) {
    Frame::new()
        .fill(colors.background)
        .corner_radius(8)
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let mut any = false;
            // Nobody can say then whether a commit would take a file.
            if let Some(why) = git_waits.filter(|_| !data.files.is_empty()) {
                any = true;
                finding(ui, colors.warning, why, None, colors);
            }
            for f in data.files.iter().filter(|f| f.exposed) {
                any = true;
                let text = fill(t.ei_exposed, &[&f.path.display()]);
                if finding(ui, colors.error, &text, Some(t.ei_ignore), colors) {
                    asked.ignore = Some(f.path.clone());
                }
            }
            for i in 0..data.files.len() {
                let missing = data.missing(i);
                if missing.is_empty() {
                    continue;
                }
                any = true;
                let text = fill(
                    t.ei_missing,
                    &[&data.files[i].path.display(), &missing.join(", ")],
                );
                if finding(ui, colors.warning, &text, Some(t.ei_add_missing), colors) {
                    asked.add_missing = Some(i);
                }
            }
            let undefined = data.undefined();
            if !undefined.is_empty() {
                any = true;
                finding(
                    ui,
                    colors.warning,
                    &fill(t.ei_undefined, &[&undefined.join(", ")]),
                    None,
                    colors,
                );
            }
            for i in 0..data.files.len() {
                for (key, var) in data.broken_refs(i) {
                    any = true;
                    let text = fill(t.ei_broken, &[&data.files[i].path.display(), &key, &var]);
                    finding(ui, colors.warning, &text, None, colors);
                }
                for p in &data.files[i].problems {
                    any = true;
                    let file = data.files[i].path.display();
                    let text = match p {
                        Problem::Twice { key, line } => {
                            fill(t.ei_twice, &[&file, &(line + 1), key])
                        }
                        Problem::Unreadable { line } => {
                            fill(t.ei_unreadable, &[&file, &(line + 1)])
                        }
                        Problem::Unclosed { line } => fill(t.ei_unclosed, &[&file, &(line + 1)]),
                    };
                    finding(ui, colors.warning, &text, None, colors);
                }
            }
            let unused = data.unused();
            if !unused.is_empty() {
                any = true;
                finding(
                    ui,
                    colors.text_muted,
                    &fill(t.ei_unused, &[&unused.join(", ")]),
                    None,
                    colors,
                );
            }
            let has_env = data.files.iter().any(|f| !f.example);
            if !data.files.iter().any(|f| f.example) && (has_env || !data.usages.is_empty()) {
                any = true;
                if finding(
                    ui,
                    colors.info,
                    t.ei_no_example,
                    Some(t.ei_create_example),
                    colors,
                ) {
                    asked.create_example = true;
                }
            }
            if !any {
                finding(ui, colors.success, t.ei_all_good, None, colors);
            }
        });
}

/// The keys, one per row; the files, one per column; then the code.
fn grid(
    ui: &mut Ui,
    data: &Inspection,
    reveal: bool,
    selected: Option<&str>,
    t: &Strings,
    colors: &Palette,
    pick: &mut Option<String>,
) {
    let keys = data.keys();
    ScrollArea::both()
        .id_salt("vyron-env-grid")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            egui::Grid::new("vyron-env-grid-table")
                .striped(true)
                .spacing(egui::vec2(16.0, 6.0))
                .show(ui, |ui| {
                    ui.label(RichText::new(t.ei_key).strong());
                    ui.label(RichText::new(t.ei_code).strong());
                    for f in &data.files {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(f.path.display().to_string())
                                    .strong()
                                    .monospace(),
                            );
                            if f.example {
                                chip(ui, t.ei_example, colors.info, colors);
                            }
                        });
                    }
                    ui.end_row();
                    for key in &keys {
                        let on = selected == Some(key.as_str());
                        let name = ui
                            .horizontal(|ui| {
                                let r = ui.selectable_label(on, RichText::new(key).monospace());
                                if is_secret(key) {
                                    chip(ui, t.ei_secret, colors.warning, colors);
                                }
                                r
                            })
                            .inner;
                        if name.clicked() {
                            *pick = Some(key.clone());
                        }
                        match data.usages.get(key) {
                            Some(u) => {
                                ui.label(
                                    RichText::new(fill(t.ei_reads, &[&u.len()])).color(colors.info),
                                );
                            }
                            None => {
                                ui.label(RichText::new("—").color(colors.text_muted));
                            }
                        }
                        let expected = data.usages.contains_key(key)
                            || data.files.iter().any(|f| f.example && f.get(key).is_some());
                        for f in &data.files {
                            match f.get(key) {
                                Some(v) if v.value.is_empty() => {
                                    ui.label(RichText::new(t.ei_empty).italics().color(
                                        if f.example {
                                            colors.text_muted
                                        } else {
                                            colors.warning
                                        },
                                    ));
                                }
                                Some(v) => {
                                    ui.label(
                                        RichText::new(shown_value(key, &v.value, reveal))
                                            .monospace()
                                            .color(colors.text),
                                    );
                                }
                                None => {
                                    ui.label(RichText::new("—").color(if expected && !f.example {
                                        colors.error
                                    } else {
                                        colors.text_muted
                                    }));
                                }
                            }
                        }
                        ui.end_row();
                    }
                });
        });
}

/// The key chosen: its values, and where the code reads it.
fn detail(
    ui: &mut Ui,
    data: &Inspection,
    selected: Option<&str>,
    reveal: bool,
    t: &Strings,
    colors: &Palette,
    asked: &mut Asked,
) {
    let Some(key) = selected else {
        ui.add_space(8.0);
        ui.label(RichText::new(t.ei_pick).size(12.0).color(colors.text_muted));
        return;
    };
    Frame::new()
        .fill(colors.background)
        .corner_radius(8)
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(key).monospace().strong().size(14.0));
            ui.add_space(6.0);
            ui.label(
                RichText::new(t.ei_values)
                    .size(11.5)
                    .color(colors.text_muted),
            );
            for f in &data.files {
                if let Some(v) = f.get(key) {
                    ui.horizontal(|ui| {
                        let link = ui
                            .add(
                                egui::Label::new(
                                    RichText::new(format!("{}:{}", f.path.display(), v.line + 1))
                                        .monospace()
                                        .size(12.0)
                                        .color(colors.accent),
                                )
                                .sense(Sense::click()),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                        if link.clicked() {
                            asked.goto = Some((f.path.clone(), v.line));
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let text = if v.value.is_empty() {
                                RichText::new(t.ei_empty).italics().color(colors.text_muted)
                            } else {
                                RichText::new(shown_value(key, &v.value, reveal)).monospace()
                            };
                            ui.add(egui::Label::new(text.size(12.0)).truncate());
                        });
                    });
                }
            }
            ui.add_space(8.0);
            ui.label(
                RichText::new(t.ei_where)
                    .size(11.5)
                    .color(colors.text_muted),
            );
            match data.usages.get(key) {
                None => {
                    ui.label(
                        RichText::new(t.ei_never_read)
                            .size(12.0)
                            .color(colors.text_muted),
                    );
                }
                Some(list) => {
                    ScrollArea::vertical()
                        .id_salt("vyron-env-usages")
                        .max_height(260.0)
                        .show(ui, |ui| {
                            for u in list {
                                let link = ui
                                    .add(
                                        egui::Label::new(
                                            RichText::new(format!(
                                                "{}:{}",
                                                u.file.display(),
                                                u.line + 1
                                            ))
                                            .monospace()
                                            .size(12.0)
                                            .color(colors.accent),
                                        )
                                        .truncate()
                                        .sense(Sense::click()),
                                    )
                                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                                if link.clicked() {
                                    asked.goto = Some((u.file.clone(), u.line));
                                }
                            }
                        });
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::{Folder, Stage};
    use vyron_panel::fake::Fake;

    #[test]
    fn masks_secrets() {
        assert_eq!(shown_value("API_TOKEN", "abc", false), "••••••");
        assert_eq!(shown_value("API_TOKEN", "abc", true), "abc");
        assert_eq!(shown_value("API_URL", "http://x", false), "http://x");
        assert_eq!(shown_value("API_TOKEN", "", false), "");
        assert_eq!(shown_value("NOTE", "a\nb", false), "a⏎b");
        assert!(shown_value("LONG", &"x".repeat(40), false).ends_with('…'));
    }

    /// The Env Inspector on a project, read.
    fn inspecting(folder: &Folder) -> Stage<EnvInspectorState> {
        let mut stage = Stage::<EnvInspectorState>::open(Fake::on(&folder.0));
        stage.wait(|p| !p.view.reading());
        stage
    }

    #[test]
    fn a_project_shows_its_missing_and_unread_keys_and_hides_its_secrets() {
        let folder = Folder::with(&[
            (
                ".env",
                "API_URL=https://api.example.com\nAPI_TOKEN=nora-demo-42\nOLD_FLAG=on\n",
            ),
            (".env.example", "API_URL=\nAPI_TOKEN=\nREGION=eu-west\n"),
            (
                "src/main.py",
                "import os\nurl = os.getenv('API_URL')\ntoken = os.getenv('API_TOKEN')\n\
                 region = os.getenv('REGION')\nsender = os.getenv('MAIL_FROM')\n",
            ),
        ]);
        let mut stage = inspecting(&folder);
        stage.assert_shows(&[
            "Files: 2 · variables: 5",
            ".env lacks these keys of the example: REGION",
            "Read by the code, defined in no file: MAIL_FROM",
            "Defined, but read by no code: OLD_FLAG",
            "https://api.example.com",
            "••••••",
        ]);
        stage.assert_hides(&["nora-demo-42"]);
        stage.click("Show the values");
        stage.assert_shows(&["nora-demo-42"]);

        // The missing key is written with the value of the example.
        stage.click("Add them");
        stage.wait(|p| !p.view.reading());
        stage.assert_hides(&["lacks these keys"]);
        let env = std::fs::read_to_string(folder.0.join(".env")).unwrap();
        assert!(env.ends_with("OLD_FLAG=on\nREGION=eu-west\n"), "{env}");
        assert_eq!(
            stage.host().said,
            [(Level::Info, ".env updated.".to_owned())]
        );

        // A key leads to where the code reads it.
        let main = Path::new("src").join("main.py");
        stage.click("API_TOKEN");
        stage.assert_shows(&[".env:2"]);
        stage.click(&format!("{}:3", main.display()));
        assert_eq!(stage.host().places, [(folder.0.join(main), 2, 0)]);
        assert!(!stage.view().is_open());
    }

    #[test]
    fn a_file_git_would_commit_is_ignored_and_its_example_made() {
        let folder = Folder::with(&[(
            ".env",
            "HOST=first\nHOST=second\nnot a variable\nDB_PASSWORD=nora-demo-42\n\
             SITE=http://${DOMAIN}/\n",
        )]);
        // What this person ignores everywhere does not count here.
        let nowhere = folder.0.join(".git").join("none").display().to_string();
        for args in [
            vec!["init", "-q"],
            vec!["config", "core.excludesFile", &nowhere],
        ] {
            let made = std::process::Command::new("git")
                .current_dir(&folder.0)
                .args(args)
                .status();
            assert!(made.unwrap().success());
        }
        let mut stage = inspecting(&folder);
        stage.assert_shows(&[
            ".env is not ignored by Git",
            ".env, line 2: HOST is already defined above",
            ".env, line 3: this is not a KEY=value line.",
            ".env: SITE refers to DOMAIN, defined nowhere.",
        ]);
        // The value that counts is the second.
        stage.assert_shows(&["second"]);
        stage.assert_hides(&["first"]);

        stage.click("Add it to .gitignore");
        stage.wait(|p| !p.view.reading());
        stage.assert_hides(&["is not ignored by Git"]);
        let ignored = std::fs::read_to_string(folder.0.join(".gitignore")).unwrap();
        assert_eq!(ignored, "/.env\n");

        stage.click("Make .env.example");
        stage.wait(|p| !p.view.reading());
        stage.assert_shows(&["Files: 2 · variables: 3", ".env.example"]);
        stage.assert_hides(&["No example file"]);
        let example = std::fs::read_to_string(folder.0.join(".env.example")).unwrap();
        assert!(
            example.ends_with("HOST=\nDB_PASSWORD=\nSITE=\n"),
            "{example}"
        );
    }

    #[test]
    fn nothing_is_left_of_a_project_once_it_is_closed() {
        let first = Folder::with(&[(".env", "SHOP_PORT=8080\n")]);
        let mut stage = Stage::<EnvInspectorState>::open(Fake::on(&first.0));
        stage.wait(|p| p.view.data.is_some());
        stage.assert_shows(&["SHOP_PORT"]);
        // Closed, the tool lets it go too: its buttons cannot write there.
        stage.view().open = false;
        stage.goes_to(None);
        assert_eq!(stage.view().root, None);
        stage.view().open = true;
        stage.draw();
        stage.assert_hides(&["SHOP_PORT"]);
        stage.assert_shows(&["Open a project folder first."]);
    }
}
