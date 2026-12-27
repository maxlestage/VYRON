//! Knowledge Map: who knows which part of the code (`vyron-understand`). The
//! project as a map, each file in the colour of the person who knows it
//! best; the bus factor, the files only one person knows, those whose
//! knowledge is gone, and whom to ask about the file open.

use crate::hotspots::{group_by, squarify};
use egui::{Color32, Frame, Margin, Rect, RichText, ScrollArea, Sense, Stroke, Ui, pos2, vec2};
use std::path::{Path, PathBuf};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_panel::host::Host;
use vyron_panel::look::{Palette, mix};
use vyron_panel::modal;
use vyron_panel::task::{self, Task};
use vyron_panel::tool::Tool;
use vyron_understand::knowledge::{FileKnowledge, KNOWS, Knowledge};

/// The people who get a colour of their own; the others share one.
pub const COLOURED: usize = 10;

/// The Knowledge Map window.
#[derive(Default)]
pub struct KnowledgeState {
    /// Whether it is open.
    pub open: bool,
    /// The project read.
    pub root: Option<PathBuf>,
    /// What was found.
    pub data: Option<Knowledge>,
    /// The person whose knowledge is lit up.
    pub selected: Option<usize>,
    job: Option<Task<Knowledge>>,
}

impl KnowledgeState {
    /// Whether the project is being read.
    pub fn reading(&self) -> bool {
        self.job.is_some()
    }
}

impl KnowledgeState {
    fn read(&mut self, host: &dyn Host) {
        // The work before is told to stop.
        self.job = None;
        let Some(root) = self.root.clone() else {
            return;
        };
        let exclude = host.exclude();
        self.job = Some(Task::spawn("vyron-knowledge", &host.repaint(), move |w| {
            vyron_understand::knowledge::scan(&root, &exclude, w.stop_flag())
        }));
    }
}

impl KnowledgeState {
    /// Lets go of the project read: what is asked for it, what was found.
    fn forget(&mut self) {
        self.job = None;
        self.root = None;
        self.data = None;
        self.selected = None;
    }
}

impl Tool for KnowledgeState {
    fn is_open(&self) -> bool {
        self.open
    }

    /// Opens the Knowledge Map and reads the project.
    fn show(&mut self, host: &mut dyn Host) {
        let root = host.root();
        if root != self.root {
            self.forget();
        }
        self.root = root;
        self.open = true;
        self.read(host);
    }

    fn leave(&mut self, _host: &mut dyn Host, _left: &std::path::Path) {
        self.forget();
    }

    /// Takes what the reading found.
    fn poll(&mut self, host: &mut dyn Host) {
        if let Some(data) = task::take(&mut self.job, host, |t| t.km_title) {
            if self.selected.is_some_and(|p| p >= data.people.len()) {
                self.selected = None;
            }
            self.data = Some(data);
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

/// The colour of a person: one of [`COLOURED`] hues, far apart, then grey.
pub fn person_colour(person: usize, colors: &Palette) -> Color32 {
    if person >= COLOURED {
        return mix(colors.surface, colors.text_muted, 0.55);
    }
    // The golden angle keeps neighbours apart.
    let hue = (0.58 + person as f32 * 0.618_034).fract();
    let dark = colors.background.r() < 128;
    let value = if dark { 0.86 } else { 0.68 };
    egui::ecolor::Hsva::new(hue, 0.58, value, 1.0).into()
}

/// The colour of a file with nobody in it.
fn calm(colors: &Palette) -> Color32 {
    mix(colors.surface, colors.text_muted, 0.16)
}

/// The colour of a file: that of who knows it best, pale when shared; or,
/// when a person is lit up, as strong as their share of it.
fn file_colour(f: &FileKnowledge, selected: Option<usize>, colors: &Palette) -> Color32 {
    let calm = calm(colors);
    let (person, share) = match selected {
        Some(p) => (p, f.share_of(p)),
        None => match f.owner() {
            Some(p) => (p, f.top()),
            None => return calm,
        },
    };
    if share <= 0.0 {
        return if selected.is_some() {
            mix(colors.surface, calm, 0.6)
        } else {
            calm
        };
    }
    let t = ((share - KNOWS * 0.5) / (0.85 - KNOWS * 0.5)).clamp(0.0, 1.0) as f32;
    mix(calm, person_colour(person, colors), 0.3 + 0.7 * t)
}

/// Text that reads on `fill`.
fn ink(fill: Color32) -> Color32 {
    let l = 0.299 * f32::from(fill.r()) + 0.587 * f32::from(fill.g()) + 0.114 * f32::from(fill.b());
    if l > 150.0 {
        Color32::from_gray(20)
    } else {
        Color32::from_gray(235)
    }
}

/// The name of a file.
fn name(file: &Path) -> String {
    file.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// A share, in per cent.
fn percent(share: f64) -> String {
    format!("{:.0} %", share * 100.0)
}

/// The window of the Knowledge Map; `true` when the person closed it.
fn window(
    me: &mut KnowledgeState,
    host: &mut dyn Host,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) -> bool {
    if !me.open {
        return false;
    }
    let current: Option<PathBuf> = match (&me.root, host.active_path()) {
        (Some(root), Some(path)) => path.strip_prefix(root).ok().map(Path::to_path_buf),
        _ => None,
    };
    let mut goto: Option<PathBuf> = None;
    let mut pick: Option<Option<usize>> = None;
    let subtitle = match &me.data {
        Some(d) if d.in_git => fill(t.km_summary, &[&d.people.len(), &d.files.len()]),
        _ => String::new(),
    };
    let state = &*me;
    let header = modal::show(
        ctx,
        "vyron-knowledge",
        t,
        colors,
        (vyron_panel::icons::PEOPLE, t.km_title, &subtitle),
        (1180.0, 720.0),
        Some(t.pw_refresh),
        |ui| {
            if state.root.is_none() {
                ui.label(RichText::new(t.tm_no_folder).color(colors.text_muted));
                return;
            }
            ui.label(
                RichText::new(t.km_intro)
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
            if !data.in_git {
                let why = host.git_waits().unwrap_or_else(|| t.km_no_git.to_owned());
                ui.label(RichText::new(why).size(12.5).color(colors.warning));
                return;
            }
            tiles(ui, data, state.reading(), t, colors);
            ui.add_space(6.0);
            let avail = ui.available_size();
            let side = 330.0_f32.min(avail.x * 0.34);
            ui.horizontal_top(|ui| {
                let size = vec2(avail.x - side - 12.0, avail.y - 26.0);
                map(ui, data, state.selected, size, t, colors, &mut goto);
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    ui.set_width(side);
                    ui.set_max_height(avail.y - 26.0);
                    ScrollArea::vertical()
                        .id_salt("vyron-knowledge-side")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            if let Some(rel) = &current {
                                this_file(ui, data, rel, t, colors);
                                ui.add_space(10.0);
                            }
                            people(ui, data, state.selected, t, colors, &mut pick);
                            ui.add_space(10.0);
                            risks(ui, data, t, colors, &mut goto);
                        });
                });
            });
            legend(ui, t, colors);
        },
    );
    if let Some(p) = pick {
        me.selected = p;
    }
    if header.refresh {
        me.read(host);
    }
    if let Some(rel) = goto {
        let root = me.root.clone().unwrap_or_default();
        me.open = false;
        host.open_path(root.join(rel));
    } else if header.close {
        me.open = false;
        // The work before is told to stop.
        me.job = None;
        return true;
    }
    false
}

/// A figure and what it is.
fn tile(
    ui: &mut Ui,
    width: f32,
    label: &str,
    value: String,
    color: Color32,
    help: &str,
    colors: &Palette,
) {
    Frame::new()
        .fill(colors.background)
        .corner_radius(10)
        .inner_margin(Margin::symmetric(10, 7))
        .show(ui, |ui| {
            ui.set_width(width - 20.0);
            ui.vertical(|ui| {
                ui.add(
                    egui::Label::new(RichText::new(label).size(11.0).color(colors.text_muted))
                        .truncate(),
                );
                ui.label(RichText::new(value).size(18.0).strong().color(color));
            });
        })
        .response
        .on_hover_text(help);
}

/// The bus factor, the people still around, and the two risks.
fn tiles(ui: &mut Ui, data: &Knowledge, reading: bool, t: &Strings, colors: &Palette) {
    let (bus, leaving) = data.bus_factor();
    let islands = data.islands().len();
    let gone = data.gone().len();
    let spinner = if reading { 24.0 } else { 0.0 };
    let width = ((ui.available_width() - 3.0 * 8.0 - spinner) / 4.0).max(120.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let bus_colour = match bus {
            0 | 1 => colors.error,
            2 => colors.warning,
            _ => colors.success,
        };
        let mut help = t.km_bus_help.to_owned();
        if !leaving.is_empty() {
            let names: Vec<&str> = leaving
                .iter()
                .filter_map(|&p| data.people.get(p).map(|p| p.name.as_str()))
                .collect();
            help = format!("{help}\n{}", fill(t.km_bus_who, &[&names.join(", ")]));
        }
        tile(
            ui,
            width,
            t.km_bus,
            bus.to_string(),
            bus_colour,
            &help,
            colors,
        );
        tile(
            ui,
            width,
            t.km_active,
            format!("{} / {}", data.active_count(), data.people.len()),
            colors.text,
            t.km_active_help,
            colors,
        );
        tile(
            ui,
            width,
            t.km_islands,
            islands.to_string(),
            if islands > 0 {
                colors.warning
            } else {
                colors.success
            },
            t.km_islands_help,
            colors,
        );
        tile(
            ui,
            width,
            t.km_gone,
            gone.to_string(),
            if gone > 0 {
                colors.error
            } else {
                colors.success
            },
            t.km_gone_help,
            colors,
        );
        if reading {
            vyron_panel::spinner::spinner(ui);
        }
    });
}

/// The map: the folders of the project, and their files in them.
fn map(
    ui: &mut Ui,
    data: &Knowledge,
    selected: Option<usize>,
    size: egui::Vec2,
    t: &Strings,
    colors: &Palette,
    goto: &mut Option<PathBuf>,
) {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 6.0, mix(colors.surface, colors.background, 0.5));
    let groups = group_by(&data.files, |f| &f.file, |f| f.lines);
    let sizes: Vec<f64> = groups
        .iter()
        .map(|g| g.1.iter().map(|f| f.lines as f64).sum())
        .collect();
    let pointer = response.hover_pos();
    let mut hovered: Option<&FileKnowledge> = None;
    let font = egui::FontId::proportional(11.0);
    for ((folder, files), g) in groups.iter().zip(squarify(&sizes, rect.shrink(2.0))) {
        if g.width() < 2.0 || g.height() < 2.0 {
            continue;
        }
        let titled = g.height() > 40.0 && g.width() > 50.0;
        let inner = if titled {
            Rect::from_min_max(pos2(g.left() + 1.0, g.top() + 15.0), g.max - vec2(1.0, 1.0))
        } else {
            g.shrink(1.0)
        };
        if titled {
            painter.with_clip_rect(g).text(
                g.left_top() + vec2(4.0, 1.0),
                egui::Align2::LEFT_TOP,
                folder,
                font.clone(),
                colors.text_muted,
            );
        }
        let values: Vec<f64> = files.iter().map(|f| f.lines as f64).collect();
        for (f, r) in files.iter().zip(squarify(&values, inner)) {
            if r.width() < 1.0 || r.height() < 1.0 {
                continue;
            }
            let fill = file_colour(f, selected, colors);
            let over = pointer.is_some_and(|p| r.contains(p));
            let lost = data.lost(f);
            painter.rect(
                r,
                2.0,
                if over {
                    mix(fill, colors.text, 0.2)
                } else {
                    fill
                },
                if lost {
                    Stroke::new(1.5, colors.error)
                } else {
                    Stroke::new(1.0, colors.surface)
                },
                egui::StrokeKind::Inside,
            );
            if r.width() > 54.0 && r.height() > 16.0 {
                painter.with_clip_rect(r.shrink(2.0)).text(
                    r.left_top() + vec2(4.0, 2.0),
                    egui::Align2::LEFT_TOP,
                    name(&f.file),
                    font.clone(),
                    ink(fill),
                );
            }
            if over {
                hovered = Some(f);
            }
        }
    }
    if let Some(f) = hovered {
        response
            .clone()
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_ui_at_pointer(|ui| {
                ui.label(RichText::new(f.file.display().to_string()).strong());
                let when = if f.last > 0 {
                    vyron_panel::ago(t, data.now - f.last)
                } else {
                    "—".to_owned()
                };
                ui.label(fill(t.km_file_tip, &[&f.lines, &when]));
                knowers(ui, data, f, 5, t, colors);
            });
        if response.clicked() {
            *goto = Some(f.file.clone());
        }
    }
}

/// The people who know `f`, at most `most`, each with their share.
fn knowers(
    ui: &mut Ui,
    data: &Knowledge,
    f: &FileKnowledge,
    most: usize,
    t: &Strings,
    colors: &Palette,
) {
    if f.shares.is_empty() {
        ui.label(
            RichText::new(t.km_unknown)
                .size(12.0)
                .color(colors.text_muted),
        );
        return;
    }
    for &(p, share) in f.shares.iter().take(most) {
        let Some(person) = data.people.get(p) else {
            continue;
        };
        ui.horizontal(|ui| {
            swatch(ui, person_colour(p, colors));
            ui.label(RichText::new(&person.name).size(12.5));
            if !data.active(p) {
                modal::chip(ui, t.km_left, colors.error, colors);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(percent(share))
                        .size(12.0)
                        .color(colors.text_muted),
                );
            });
        });
    }
}

/// A square of a person's colour.
fn swatch(ui: &mut Ui, colour: Color32) {
    let (r, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
    ui.painter().rect_filled(r, 3.0, colour);
}

/// Who knows the file in the editor: whom to ask.
fn this_file(ui: &mut Ui, data: &Knowledge, rel: &Path, t: &Strings, colors: &Palette) {
    Frame::new()
        .fill(mix(colors.surface, colors.accent, 0.08))
        .corner_radius(8)
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(
                egui::Label::new(RichText::new(fill(t.km_this_file, &[&name(rel)])).strong())
                    .truncate(),
            );
            ui.add_space(2.0);
            match data.file(rel) {
                Some(f) => knowers(ui, data, f, 4, t, colors),
                None => {
                    ui.label(
                        RichText::new(t.km_unknown)
                            .size(12.0)
                            .color(colors.text_muted),
                    );
                }
            }
        });
}

/// The people, who knows the most first: click one to light up what they
/// know.
fn people(
    ui: &mut Ui,
    data: &Knowledge,
    selected: Option<usize>,
    t: &Strings,
    colors: &Palette,
    pick: &mut Option<Option<usize>>,
) {
    ui.label(RichText::new(t.km_people).strong());
    ui.label(RichText::new(t.km_pick).size(11.0).color(colors.text_muted));
    ui.add_space(4.0);
    for (i, person) in data.people.iter().enumerate().take(COLOURED) {
        let on = selected == Some(i);
        let when = vyron_panel::ago(t, data.now - person.last);
        let row = Frame::new()
            .fill(if on {
                mix(colors.surface, person_colour(i, colors), 0.22)
            } else {
                Color32::TRANSPARENT
            })
            .corner_radius(6)
            .inner_margin(Margin::symmetric(6, 3))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    swatch(ui, person_colour(i, colors));
                    ui.add(
                        egui::Label::new(RichText::new(&person.name).size(12.5).color(colors.text))
                            .truncate(),
                    );
                    if !data.active(i) {
                        modal::chip(ui, t.km_left, colors.error, colors);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(percent(person.share))
                                .size(12.0)
                                .color(colors.text_muted),
                        );
                    });
                });
            })
            .response
            .interact(Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(fill(
                t.km_person_tip,
                &[
                    &percent(person.share),
                    &person.owned,
                    &person.commits,
                    &when,
                ],
            ));
        if row.clicked() {
            *pick = Some(if on { None } else { Some(i) });
        }
    }
    if data.people.len() > COLOURED {
        let rest: f64 = data.people[COLOURED..].iter().map(|p| p.share).sum();
        ui.horizontal(|ui| {
            ui.add_space(6.0);
            swatch(ui, person_colour(COLOURED, colors));
            ui.label(
                RichText::new(format!("{} ({})", t.km_more, data.people.len() - COLOURED))
                    .size(12.5)
                    .color(colors.text_muted),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(percent(rest))
                        .size(12.0)
                        .color(colors.text_muted),
                );
            });
        });
    }
}

/// The files only one person knows, and those whose knowledge is gone.
fn risks(ui: &mut Ui, data: &Knowledge, t: &Strings, colors: &Palette, goto: &mut Option<PathBuf>) {
    let lists = [
        (
            t.km_gone,
            t.km_gone_help,
            data.gone(),
            t.km_none_gone,
            colors.error,
        ),
        (
            t.km_islands,
            t.km_islands_help,
            data.islands(),
            t.km_none_islands,
            colors.warning,
        ),
    ];
    for (title, help, files, none, colour) in lists {
        ui.horizontal(|ui| {
            ui.label(RichText::new(title).strong().color(colour));
            ui.label(RichText::new(files.len().to_string()).color(colors.text_muted));
        });
        ui.label(RichText::new(help).size(11.0).color(colors.text_muted));
        if files.is_empty() {
            ui.label(RichText::new(none).size(12.0).color(colors.success));
        }
        for f in files.iter().take(8) {
            ui.horizontal(|ui| {
                if let Some(p) = f.owner() {
                    swatch(ui, person_colour(p, colors));
                }
                let link = ui
                    .add(
                        egui::Label::new(
                            RichText::new(name(&f.file)).monospace().color(colors.text),
                        )
                        .truncate()
                        .sense(Sense::click()),
                    )
                    .on_hover_text(f.file.display().to_string())
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if link.clicked() {
                    *goto = Some(f.file.clone());
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let who = f
                        .owner()
                        .and_then(|p| data.people.get(p))
                        .map(|p| format!("{} {}", p.name, percent(f.top())))
                        .unwrap_or_default();
                    ui.add(
                        egui::Label::new(RichText::new(who).size(11.0).color(colors.text_muted))
                            .truncate(),
                    );
                });
            });
        }
        ui.add_space(8.0);
    }
}

/// What the colours say.
fn legend(ui: &mut Ui, t: &Strings, colors: &Palette) {
    ui.horizontal(|ui| {
        let item = |ui: &mut Ui, fill: Color32, stroke: Option<Color32>, text: &str| {
            let (r, _) = ui.allocate_exact_size(vec2(14.0, 10.0), Sense::hover());
            ui.painter().rect(
                r,
                2.0,
                fill,
                Stroke::new(1.5, stroke.unwrap_or(Color32::TRANSPARENT)),
                egui::StrokeKind::Inside,
            );
            ui.label(RichText::new(text).size(11.0).color(colors.text_muted));
            ui.add_space(8.0);
        };
        let strong = person_colour(0, colors);
        item(ui, strong, None, t.km_legend_owner);
        item(
            ui,
            mix(calm(colors), strong, 0.35),
            None,
            t.km_legend_shared,
        );
        item(ui, calm(colors), Some(colors.error), t.km_legend_gone);
        item(ui, calm(colors), None, t.km_legend_none);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::{self, Folder, Stage};
    use vyron_panel::fake::Fake;

    #[test]
    fn people_get_colours_apart() {
        let themes = vyron_settings::ThemeSet::built_in();
        let colors = vyron_panel::look::Palette::of(&themes.all()[0]);
        let hues: Vec<Color32> = (0..COLOURED).map(|p| person_colour(p, &colors)).collect();
        for (i, a) in hues.iter().enumerate() {
            for b in &hues[i + 1..] {
                assert_ne!(a, b);
            }
        }
        // Beyond the coloured ones, the same grey.
        assert_eq!(
            person_colour(COLOURED, &colors),
            person_colour(COLOURED + 5, &colors)
        );
        assert_eq!(ink(Color32::WHITE), Color32::from_gray(20));
        assert_eq!(ink(Color32::BLACK), Color32::from_gray(235));
        assert_eq!(percent(0.666), "67 %");
    }

    /// Commits every file of `root`, as `name` did `days` ago.
    fn commit(root: &Path, name: &str, days: u64) {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        let date = format!("{} +0000", now.unwrap().as_secs() - days * 86_400);
        let email = format!("{}@example.com", name[..4].to_lowercase());
        for args in [
            &["init", "-q"][..],
            &["add", "-A"],
            &["commit", "-q", "-m", "Work"],
        ] {
            let done = std::process::Command::new("git")
                .current_dir(root)
                .args(["-c", &format!("user.name={name}")])
                .args(["-c", &format!("user.email={email}")])
                .args(["-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"])
                .args(args)
                .env("GIT_AUTHOR_DATE", &date)
                .env("GIT_COMMITTER_DATE", &date)
                .status();
            assert!(done.unwrap().success(), "git {args:?}");
        }
    }

    #[test]
    fn a_project_shows_who_knows_what_and_the_knowledge_that_is_gone() {
        let folder = Folder::with(&[("src/legacy.rs", &"// old\n".repeat(40))]);
        commit(&folder.0, "Paul Martin", 300);
        std::fs::write(folder.0.join("src/engine.rs"), "// new\n".repeat(60)).unwrap();
        commit(&folder.0, "Nora Petit", 10);
        let mut host = Fake::on(&folder.0);
        let legacy = folder.0.join("src").join("legacy.rs");
        host.active = Some(legacy.clone());
        let mut stage = Stage::<KnowledgeState>::open(host);
        stage.wait(|p| !p.view.reading());

        stage.assert_shows(&["People: 2 · files: 2", "1 / 2"]);
        // The value of a tile comes right after its name.
        let after = |stage: &Stage<KnowledgeState>, label: &str| {
            let texts = stage.texts();
            let at = texts.iter().position(|t| t == label);
            texts[at.expect("the label") + 1].clone()
        };
        assert_eq!(after(&stage, "Bus factor"), "2");
        assert_eq!(after(&stage, "Known by one person alone"), "1");
        assert_eq!(after(&stage, "Knowledge gone"), "1");
        // The file in the editor: whom to ask, and that he left.
        assert_eq!(after(&stage, "Who knows legacy.rs"), "Paul Martin");
        stage.assert_shows(&["gone", "60 %", "40 %"]);
        stage.assert_shows(&["Paul Martin 100 %", "Nora Petit 100 %"]);

        // A person is lit up, and no more at the second click.
        for lit in [Some(0), None] {
            stage.click("Nora Petit");
            assert_eq!(stage.view().selected, lit);
        }

        // The last place its name is written: the list of what is gone.
        let texts = stage.placed();
        let (_, link) = texts.iter().rfind(|(t, _)| t == "legacy.rs").unwrap();
        stage.click_at(link.center());
        assert_eq!(stage.host().opened, [legacy]);
        assert!(!stage.view().is_open());
    }

    #[test]
    fn who_knows_a_project_left_is_not_told_of_the_next_one() {
        let (first, second) = (
            Folder::with(&[("src/cart.rs", &"// old\n".repeat(40))]),
            Folder::with(&[("src/page.rs", &"// new\n".repeat(40))]),
        );
        commit(&first.0, "Paul Martin", 20);
        commit(&second.0, "Nora Petit", 10);
        let mut stage = Stage::<KnowledgeState>::open(Fake::on(&first.0));
        stage.wait(|p| !p.view.reading());
        stage.view().selected = Some(0);
        let paul = stage.view().data.clone().expect("read");
        let (job, held) = stage::held(paul);
        stage.view().job = Some(job);

        // Its window closed, nothing of it is kept either.
        stage.view().open = false;
        stage.goes_to(Some(&second.0));
        held.go();
        stage.draw();
        let view = stage.view();
        assert!(view.data.is_none() && view.root.is_none() && view.selected.is_none());
        stage.view().open = true;
        stage.goes_to(Some(&second.0));
        stage.wait(|p| p.view.data.is_some());
        stage.assert_shows(&["Nora Petit"]);
        stage.assert_hides(&["Paul Martin"]);
    }
}
