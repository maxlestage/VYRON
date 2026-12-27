//! Hotspots: the project as a map, each file of code as big as its lines
//! and as hot as the commits that changed it (`vyron-understand`).

use egui::{Color32, Rect, RichText, ScrollArea, Sense, Stroke, Ui, pos2, vec2};
use std::path::PathBuf;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_panel::host::Host;
use vyron_panel::look::{Palette, mix};
use vyron_panel::modal;
use vyron_panel::task::{self, Task};
use vyron_panel::tool::Tool;
use vyron_panel::unread::Unread;
use vyron_understand::hotspots::{FileHeat, Hotspots};

/// The Hotspots window.
pub struct HotspotsState {
    /// Whether it is open.
    pub open: bool,
    /// The project read.
    pub root: Option<PathBuf>,
    /// The period, in days.
    pub days: u32,
    /// What was found.
    pub data: Option<Hotspots>,
    job: Option<Task<Hotspots>>,
    /// What the last reading of the project left out.
    unread: Unread,
}

impl Default for HotspotsState {
    fn default() -> Self {
        HotspotsState {
            open: false,
            root: None,
            days: 90,
            data: None,
            job: None,
            unread: Unread::default(),
        }
    }
}

impl HotspotsState {
    /// Whether the project is being read.
    pub fn reading(&self) -> bool {
        self.job.is_some()
    }
}

impl HotspotsState {
    fn read(&mut self, host: &dyn Host) {
        // The reading before is told to stop.
        self.job = None;
        let Some(root) = self.root.clone() else {
            return;
        };
        let exclude = host.exclude();
        self.unread = host.unread();
        let days = self.days;
        self.job = Some(Task::spawn("vyron-hotspots", &host.repaint(), move |w| {
            vyron_understand::hotspots::scan(&root, &exclude, days, w.stop_flag())
        }));
    }
}

impl HotspotsState {
    /// Lets go of the project read: what is asked for it, what was found.
    fn forget(&mut self) {
        self.job = None;
        self.root = None;
        self.data = None;
        self.unread = Unread::default();
    }
}

impl Tool for HotspotsState {
    fn is_open(&self) -> bool {
        self.open
    }

    fn unread(&self) -> Option<&Unread> {
        Some(&self.unread)
    }

    /// Opens Hotspots and reads the project.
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
        if let Some(data) = task::take(&mut self.job, host, |t| t.hs_title) {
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

/// Lays out `values` (the largest first) in `rect`, each as a rectangle of
/// an area in proportion, as square as can be (Bruls, Huizing and van Wijk).
pub fn squarify(values: &[f64], rect: Rect) -> Vec<Rect> {
    let total: f64 = values.iter().sum();
    let mut out = vec![Rect::NOTHING; values.len()];
    if total <= 0.0 || rect.width() <= 0.0 || rect.height() <= 0.0 {
        return out;
    }
    let scale = f64::from(rect.area()) / total;
    let areas: Vec<f64> = values.iter().map(|v| v * scale).collect();
    let worst = |row: &[f64], side: f64| {
        let sum: f64 = row.iter().sum();
        let max = row.iter().copied().fold(0.0, f64::max);
        let min = row.iter().copied().fold(f64::INFINITY, f64::min);
        if min <= 0.0 {
            return f64::INFINITY;
        }
        (side * side * max / (sum * sum)).max(sum * sum / (side * side * min))
    };
    let mut rest = rect;
    let mut i = 0;
    while i < areas.len() {
        let side = f64::from(rest.width().min(rest.height()));
        let mut end = i + 1;
        let mut best = worst(&areas[i..end], side);
        while end < areas.len() {
            let w = worst(&areas[i..=end], side);
            if w > best {
                break;
            }
            best = w;
            end += 1;
        }
        let sum: f64 = areas[i..end].iter().sum();
        if rest.width() >= rest.height() {
            // A column on the left.
            let thick = (sum / f64::from(rest.height().max(1e-3))) as f32;
            let mut y = rest.top();
            for k in i..end {
                let h = (areas[k] / f64::from(thick.max(1e-3))) as f32;
                out[k] = Rect::from_min_size(pos2(rest.left(), y), vec2(thick, h));
                y += h;
            }
            rest.min.x += thick;
        } else {
            // A row on the top.
            let thick = (sum / f64::from(rest.width().max(1e-3))) as f32;
            let mut x = rest.left();
            for k in i..end {
                let w = (areas[k] / f64::from(thick.max(1e-3))) as f32;
                out[k] = Rect::from_min_size(pos2(x, rest.top()), vec2(w, thick));
                x += w;
            }
            rest.min.y += thick;
        }
        i = end;
    }
    out
}

/// The colour of a file: from calm to hot.
fn heat(commits: usize, most: usize, colors: &Palette) -> Color32 {
    let calm = mix(colors.surface, colors.text_muted, 0.16);
    if commits == 0 || most == 0 {
        return calm;
    }
    let t = (commits as f32 / most as f32).sqrt();
    let cool = mix(colors.surface, colors.info, 0.45);
    if t < 0.5 {
        mix(cool, colors.warning, t * 2.0)
    } else {
        mix(colors.warning, colors.error, (t - 0.5) * 2.0)
    }
}

/// The window of Hotspots; `true` when the person closed it.
fn window(
    me: &mut HotspotsState,
    host: &mut dyn Host,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) -> bool {
    if !me.open {
        return false;
    }
    let mut goto: Option<PathBuf> = None;
    let mut period: Option<u32> = None;
    let subtitle = match &me.data {
        Some(d) => fill(
            t.hs_summary,
            &[
                &d.files.len(),
                &d.files.iter().map(|f| f.lines).sum::<usize>(),
            ],
        ),
        None => String::new(),
    };
    let state = &*me;
    let header = modal::show(
        ctx,
        "vyron-hotspots",
        t,
        colors,
        (vyron_panel::icons::FLAME, t.hs_title, &subtitle),
        (1100.0, 680.0),
        Some(t.pw_refresh),
        |ui| {
            if state.root.is_none() {
                ui.label(RichText::new(t.tm_no_folder).color(colors.text_muted));
                return;
            }
            ui.horizontal(|ui| {
                for (days, label) in [
                    (30, fill(t.hs_days, &[&30])),
                    (90, fill(t.hs_days, &[&90])),
                    (365, t.hs_year.to_owned()),
                ] {
                    if ui.selectable_label(state.days == days, label).clicked()
                        && state.days != days
                    {
                        period = Some(days);
                    }
                }
                if state.reading() {
                    vyron_panel::spinner::spinner(ui);
                }
                ui.label(RichText::new(t.hs_help).size(11.5).color(colors.text_muted));
            });
            let Some(data) = &state.data else {
                return;
            };
            if !data.in_git {
                let why = host.git_waits().unwrap_or_else(|| t.hs_no_git.to_owned());
                ui.label(RichText::new(why).size(12.0).color(colors.warning));
            }
            ui.add_space(4.0);
            let avail = ui.available_size();
            let side = 300.0_f32.min(avail.x * 0.3);
            ui.horizontal_top(|ui| {
                let size = vec2(avail.x - side - 12.0, avail.y - 24.0);
                map(ui, data, size, t, colors, &mut goto);
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    ui.set_width(side);
                    top(ui, data, t, colors, &mut goto);
                });
            });
            legend(ui, t, colors);
        },
    );
    if let Some(days) = period {
        me.days = days;
        me.read(host);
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
        // Told to stop.
        me.job = None;
        return true;
    }
    false
}

/// The folder of a file, `depth` levels down at most; `/` for the root.
fn folder(file: &std::path::Path, depth: usize) -> String {
    let parts: Vec<String> = file
        .parent()
        .into_iter()
        .flat_map(|p| p.components())
        .take(depth)
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    if parts.is_empty() {
        "/".to_owned()
    } else {
        parts.join("/")
    }
}

/// Puts a file in its group.
fn push<'a, T>(key: String, f: &'a T, out: &mut Vec<(String, Vec<&'a T>)>) {
    match out.iter_mut().find(|g| g.0 == key) {
        Some(g) => g.1.push(f),
        None => out.push((key, vec![f])),
    }
}

/// The files by folder, the biggest folder first. A folder that holds
/// most of the code (`crates/`, `packages/`, `src/`) is split into its
/// own folders.
pub fn groups(files: &[FileHeat]) -> Vec<(String, Vec<&FileHeat>)> {
    group_by(files, |f| &f.file, |f| f.lines)
}

/// [`groups`], for any kind of file: `path` gives its path, `lines` its
/// size.
pub fn group_by<T>(
    files: &[T],
    path: impl Fn(&T) -> &std::path::Path,
    lines: impl Fn(&T) -> usize,
) -> Vec<(String, Vec<&T>)> {
    let size = |g: &[&T]| g.iter().map(|f| lines(f)).sum::<usize>();
    let total: usize = files.iter().map(&lines).sum();
    let mut out: Vec<(String, Vec<&T>)> = Vec::new();
    let mut first: Vec<(String, Vec<&T>)> = Vec::new();
    for f in files {
        push(folder(path(f), 1), f, &mut first);
    }
    for (key, group) in first {
        let deeper: std::collections::HashSet<String> =
            group.iter().map(|f| folder(path(f), 2)).collect();
        if key != "/" && size(&group) * 2 > total && deeper.len() > 1 {
            for f in group {
                push(folder(path(f), 2), f, &mut out);
            }
        } else {
            for f in group {
                push(key.clone(), f, &mut out);
            }
        }
    }
    out.sort_by_key(|a| std::cmp::Reverse(size(&a.1)));
    out
}

/// The map: the folders of the root, and their files in them.
fn map(
    ui: &mut Ui,
    data: &Hotspots,
    size: egui::Vec2,
    t: &'static Strings,
    colors: &Palette,
    goto: &mut Option<PathBuf>,
) {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 6.0, mix(colors.surface, colors.background, 0.5));
    let groups = groups(&data.files);
    let lines = |g: &[&FileHeat]| g.iter().map(|f| f.lines as f64).sum::<f64>();
    let sizes: Vec<f64> = groups.iter().map(|g| lines(&g.1)).collect();
    let most = data.most_commits();
    let pointer = response.hover_pos();
    let mut hovered: Option<&FileHeat> = None;
    let font = egui::FontId::proportional(11.0);
    for ((name, files), g) in groups.iter().zip(squarify(&sizes, rect.shrink(2.0))) {
        if g.width() < 2.0 || g.height() < 2.0 {
            continue;
        }
        // Room for the name of the folder, when there is room.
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
                name,
                font.clone(),
                colors.text_muted,
            );
        }
        let values: Vec<f64> = files.iter().map(|f| f.lines as f64).collect();
        for (f, r) in files.iter().zip(squarify(&values, inner)) {
            if r.width() < 1.0 || r.height() < 1.0 {
                continue;
            }
            let fill = heat(f.commits, most, colors);
            let over = pointer.is_some_and(|p| r.contains(p));
            painter.rect(
                r,
                2.0,
                if over {
                    mix(fill, colors.text, 0.2)
                } else {
                    fill
                },
                Stroke::new(1.0, colors.surface),
                egui::StrokeKind::Inside,
            );
            if r.width() > 54.0 && r.height() > 16.0 {
                let name = f
                    .file
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                painter.with_clip_rect(r.shrink(2.0)).text(
                    r.left_top() + vec2(4.0, 2.0),
                    egui::Align2::LEFT_TOP,
                    name,
                    font.clone(),
                    if f.commits > 0 && fill.r() > 140 {
                        Color32::WHITE
                    } else {
                        colors.text
                    },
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
                ui.label(fill(t.hs_tip, &[&f.lines, &f.commits]));
            });
        if response.clicked() {
            *goto = Some(f.file.clone());
        }
    }
}

/// The files to look at first.
fn top(
    ui: &mut Ui,
    data: &Hotspots,
    t: &'static Strings,
    colors: &Palette,
    goto: &mut Option<PathBuf>,
) {
    ui.label(RichText::new(t.hs_top).strong());
    ui.add_space(4.0);
    let top = data.top(12);
    if top.is_empty() {
        ui.label(
            RichText::new(t.hs_quiet)
                .size(12.0)
                .color(colors.text_muted),
        );
        return;
    }
    let best = top[0].score().max(1e-6);
    let most = data.most_commits();
    ScrollArea::vertical()
        .id_salt("vyron-hotspots-top")
        .show(ui, |ui| {
            for f in top {
                let name = f
                    .file
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let link = ui
                    .add(
                        egui::Label::new(RichText::new(name).monospace().color(colors.text))
                            .truncate()
                            .sense(Sense::click()),
                    )
                    .on_hover_text(f.file.display().to_string())
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if link.clicked() {
                    *goto = Some(f.file.clone());
                }
                // A bar as long as the score, as hot as the file.
                let (bar, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 6.0), Sense::hover());
                ui.painter()
                    .rect_filled(bar, 3.0, mix(colors.surface, colors.text_muted, 0.12));
                let mut filled = bar;
                filled.set_width(bar.width() * (f.score() / best) as f32);
                ui.painter()
                    .rect_filled(filled, 3.0, heat(f.commits, most, colors));
                let parent = f
                    .file
                    .parent()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default();
                ui.add(
                    egui::Label::new(
                        RichText::new(format!(
                            "{} · {parent}",
                            fill(t.hs_tip, &[&f.lines, &f.commits])
                        ))
                        .size(11.0)
                        .color(colors.text_muted),
                    )
                    .truncate(),
                );
                ui.add_space(4.0);
            }
        });
}

/// From stable to hot.
fn legend(ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(t.hs_cold).size(11.0).color(colors.text_muted));
        let (bar, _) = ui.allocate_exact_size(vec2(160.0, 8.0), Sense::hover());
        let steps = 32;
        for i in 0..steps {
            let x0 = bar.left() + bar.width() * i as f32 / steps as f32;
            let x1 = bar.left() + bar.width() * (i + 1) as f32 / steps as f32;
            let c = heat(1 + i * 100 / steps, 100, colors);
            ui.painter().rect_filled(
                Rect::from_min_max(pos2(x0, bar.top()), pos2(x1, bar.bottom())),
                0.0,
                c,
            );
        }
        ui.label(RichText::new(t.hs_hot).size(11.0).color(colors.text_muted));
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::{Folder, Stage};
    use std::path::Path;
    use vyron_panel::fake::Fake;

    #[test]
    fn the_map_fills_the_rectangle_in_proportion() {
        let rect = Rect::from_min_size(pos2(10.0, 20.0), vec2(600.0, 400.0));
        let values = [6.0, 6.0, 4.0, 3.0, 2.0, 2.0, 1.0];
        let rects = squarify(&values, rect);
        let total: f64 = values.iter().sum();
        for (v, r) in values.iter().zip(&rects) {
            assert!(rect.expand(0.5).contains_rect(*r), "{r:?}");
            let expected = (*v / total) as f32 * rect.area();
            assert!(
                (r.area() - expected).abs() < 1.0,
                "{} {}",
                r.area(),
                expected
            );
        }
        // Squarish: no sliver.
        for r in &rects {
            let ratio = r.width().max(r.height()) / r.width().min(r.height());
            assert!(ratio < 4.0, "{r:?}");
        }
        assert!(squarify(&[], rect).is_empty());
        // A workspace is split by its crates.
        let heat = |p: &str, lines| FileHeat {
            file: PathBuf::from(p),
            lines,
            commits: 0,
        };
        let files = [
            heat("crates/ui/src/view.rs", 500),
            heat("crates/core/src/lib.rs", 300),
            heat("site/index.css", 100),
            heat("build.rs", 10),
        ];
        let names: Vec<String> = groups(&files).into_iter().map(|g| g.0).collect();
        assert_eq!(names, ["crates/ui", "crates/core", "site", "/"]);
        assert_eq!(squarify(&[0.0], rect), [Rect::NOTHING]);
    }

    /// Commits every file of `root`, `days` ago.
    fn commit(root: &Path, days: u64) {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        let date = format!("{} +0000", now.unwrap().as_secs() - days * 86_400);
        for args in [
            &["init", "-q"][..],
            &["add", "-A"],
            &["commit", "-q", "-m", "Work"],
        ] {
            let done = std::process::Command::new("git")
                .current_dir(root)
                .args(["-c", "user.name=Nora Petit"])
                .args(["-c", "user.email=nora@example.com"])
                .args(["-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"])
                .args(args)
                .env("GIT_AUTHOR_DATE", &date)
                .env("GIT_COMMITTER_DATE", &date)
                .status();
            assert!(done.unwrap().success(), "git {args:?}");
        }
    }

    #[test]
    fn the_code_that_changes_most_comes_first_over_the_period_chosen() {
        let folder = Folder::with(&[
            ("src/parser.rs", &"// one\n".repeat(40)),
            ("src/tables.rs", &"// data\n".repeat(100)),
            ("notes.txt", "Not code.\n"),
        ]);
        commit(&folder.0, 60);
        for (word, days) in [("two", 5), ("three", 2)] {
            let text = format!("// {word}\n").repeat(40);
            std::fs::write(folder.0.join("src/parser.rs"), text).unwrap();
            commit(&folder.0, days);
        }
        let mut stage = Stage::<HotspotsState>::open(Fake::on(&folder.0));
        stage.wait(|p| !p.view.reading());
        // Smaller, but changed three times: before the big one.
        stage.assert_shows(&["2 code files · 140 lines"]);
        let top = |stage: &Stage<HotspotsState>| -> Vec<String> {
            let texts = stage.texts().into_iter();
            texts.filter(|t| t.contains("commits: ")).collect()
        };
        assert_eq!(
            top(&stage),
            [
                "40 lines · commits: 3 · src",
                "100 lines · commits: 1 · src"
            ]
        );
        stage.assert_hides(&["not in Git", "notes.txt"]);

        stage.click("30 days");
        stage.wait(|p| !p.view.reading());
        assert_eq!(top(&stage), ["40 lines · commits: 2 · src"]);

        // Now only the map shows the other file: a click opens it.
        stage.click("tables.rs");
        let opened = [folder.0.join("src").join("tables.rs")];
        assert_eq!(stage.host().opened, opened);
        assert!(!stage.view().is_open());
    }

    #[test]
    fn nothing_is_left_of_a_project_once_it_is_closed() {
        let first = Folder::with(&[("shop.js", "let a = 1;\nlet b = 2;\n")]);
        let mut stage = Stage::<HotspotsState>::open(Fake::on(&first.0));
        stage.wait(|p| p.view.data.is_some());
        stage.assert_shows(&["shop.js"]);
        // Closed, the tool lets it go too: its buttons cannot write there.
        stage.view().open = false;
        stage.goes_to(None);
        assert_eq!(stage.view().root, None);
        stage.view().open = true;
        stage.draw();
        stage.assert_hides(&["shop.js"]);
        stage.assert_shows(&["Open a project folder first."]);
    }
}
