//! Color Studio: the colours written in the code of the project in one
//! palette, their contrast, those that should be one, and those a CSS
//! variable names (`vyron-editor-view`'s `colors`).

use crate::rewrite::Rewriting;
use egui::{Color32, Frame, Margin, RichText, ScrollArea, Sense, Ui};
use std::collections::BTreeMap;
use std::path::PathBuf;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_editor_view::colors::{Color, Grade, Studio, contrast, grade};
use vyron_panel::host::Host;
use vyron_panel::look::Palette;
use vyron_panel::modal::{self, chip};
use vyron_panel::task::{self, Task};
use vyron_panel::tool::Tool;
use vyron_panel::unread::Unread;

/// Which part of the window shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Tab {
    /// The palette.
    #[default]
    Palette,
    /// The contrast of the rules.
    Contrast,
}

/// The Color Studio window.
#[derive(Default)]
pub struct ColorStudioState {
    /// Whether it is open.
    pub open: bool,
    /// The project read.
    pub root: Option<PathBuf>,
    /// What was found.
    pub data: Option<Studio>,
    /// Which part shows.
    pub tab: Tab,
    /// Whether the palette goes by hue rather than by use.
    pub by_hue: bool,
    /// The colour chosen, as `#rrggbb`.
    pub selected: Option<String>,
    /// The colour it is compared with.
    pub with: Option<String>,
    job: Option<Task<Studio>>,
    /// What it is writing.
    writing: Option<Rewriting>,
    /// What the last reading of the project left out.
    unread: Unread,
}

impl ColorStudioState {
    /// Whether the project is being read, or written.
    pub fn reading(&self) -> bool {
        self.job.is_some() || self.writing.is_some()
    }
}

/// What the window asks the workbench to do.
#[derive(Default)]
struct Asked {
    /// Rewrite these uses: `(use, new text)`.
    rewrite: Vec<(usize, String)>,
    goto: Option<(PathBuf, usize, usize)>,
    copy: Option<String>,
}

/// An egui colour.
fn paint(c: Color) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r, c.g, c.b, (c.a * 255.0).round() as u8)
}

impl ColorStudioState {
    /// Opens Color Studio and reads the project.
    fn show_color_studio(&mut self, host: &mut dyn Host) {
        let root = host.root();
        if root != self.root {
            self.forget();
        }
        self.root = root;
        self.open = true;
        self.read_colors(host);
    }

    fn read_colors(&mut self, host: &mut dyn Host) {
        // The work before is told to stop.
        self.job = None;
        let Some(root) = self.root.clone() else {
            return;
        };
        let exclude = host.exclude();
        self.unread = host.unread();
        self.job = Some(Task::spawn("vyron-colors", &host.repaint(), move |w| {
            vyron_editor_view::colors::scan(&root, &exclude, w.stop_flag())
        }));
    }

    /// Takes what the reading found, and what the writing did.
    fn color_studio_poll(&mut self, host: &mut dyn Host) {
        let t = host.strings();
        let said = |uses, files| fill(t.co_written, &[&uses, &files]);
        let work = self.writing.as_mut();
        if work.is_some_and(|work| work.is_over(host, t.co_title, said)) {
            self.writing = None;
            self.read_colors(host);
        }
        if let Some(data) = task::take(&mut self.job, host, |t| t.co_title) {
            self.data = Some(data);
        }
    }

    /// Writes uses of colours anew, file by file, leaving alone the files
    /// open with unsaved changes; then the project is read again.
    fn rewrite_colors(&mut self, host: &mut dyn Host, edits: Vec<(usize, String)>) {
        let (Some(root), Some(data), None) = (&self.root, &self.data, &self.writing) else {
            return;
        };
        let mut by_file: BTreeMap<PathBuf, Vec<(usize, usize, String, String)>> = BTreeMap::new();
        for (i, new) in edits {
            if let Some(u) = data.uses.get(i) {
                by_file.entry(u.file.clone()).or_default().push((
                    u.line,
                    u.column,
                    u.text.clone(),
                    new,
                ));
            }
        }
        let replaced = vyron_editor_view::colors::replaced;
        self.writing = Some(Rewriting::start(host, root, by_file, replaced));
    }

    fn act_on_colors(&mut self, host: &mut dyn Host, asked: Asked) {
        if let Some(text) = asked.copy {
            if let Some(ctx) = host.repaint().get() {
                ctx.copy_text(text.clone());
            }
            let t = host.strings();
            let shown: String = text.chars().take(40).collect();
            host.say(Level::Info, fill(t.co_copied, &[&shown]));
        }
        if !asked.rewrite.is_empty() {
            self.rewrite_colors(host, asked.rewrite);
        }
        if let Some((rel, line, column)) = asked.goto
            && let Some(root) = self.root.clone()
        {
            self.open = false;
            host.open_file(root.join(rel), line, column);
        }
    }
}

impl ColorStudioState {
    /// Lets go of the project read: what is asked for it, what was found.
    /// What is being written goes on.
    fn forget(&mut self) {
        self.job = None;
        self.root = None;
        self.data = None;
        self.selected = None;
        self.with = None;
        self.unread = Unread::default();
    }
}

impl Tool for ColorStudioState {
    fn is_open(&self) -> bool {
        self.open
    }

    fn unread(&self) -> Option<&Unread> {
        Some(&self.unread)
    }

    fn show(&mut self, host: &mut dyn Host) {
        self.show_color_studio(host);
    }

    fn leave(&mut self, _host: &mut dyn Host, _left: &std::path::Path) {
        self.forget();
    }

    fn close(&mut self) {
        *self = Self {
            writing: self.writing.take(),
            ..Self::default()
        };
    }

    fn poll(&mut self, host: &mut dyn Host) {
        self.color_studio_poll(host);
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

/// The name of a grade.
fn grade_name(g: Grade, t: &Strings) -> &'static str {
    match g {
        Grade::Aaa => t.co_aaa,
        Grade::Aa => t.co_aa,
        Grade::LargeOnly => t.co_large,
        Grade::Fail => t.co_fail,
    }
}

/// The colour of a grade.
fn grade_colour(g: Grade, colors: &Palette) -> Color32 {
    match g {
        Grade::Aaa | Grade::Aa => colors.success,
        Grade::LargeOnly => colors.warning,
        Grade::Fail => colors.error,
    }
}

/// A contrast as shown: `4.48:1`, and its grade.
fn contrast_chip(ui: &mut Ui, ratio: f32, t: &Strings, colors: &Palette) {
    let g = grade(ratio);
    ui.label(
        RichText::new(format!("{ratio:.2}:1"))
            .monospace()
            .size(12.0),
    );
    chip(ui, grade_name(g, t), grade_colour(g, colors), colors);
}

/// The palette as CSS variables.
pub fn as_css(studio: &Studio) -> String {
    let mut out = String::from(":root {\n");
    let mut n = 0;
    for s in &studio.swatches {
        match s.names.first() {
            Some(name) => out.push_str(&format!("  {name}: {};\n", s.color.hex())),
            None => {
                n += 1;
                out.push_str(&format!("  --color-{n}: {};\n", s.color.hex()));
            }
        }
    }
    out.push_str("}\n");
    out
}

/// The window of Color Studio; `true` when the person closed it.
fn window(
    me: &mut ColorStudioState,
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
        Some(d) => fill(t.co_summary, &[&d.swatches.len(), &d.uses.len(), &d.files]),
        None => String::new(),
    };
    let state = &mut *me;
    let header = modal::show(
        ctx,
        "vyron-color-studio",
        t,
        colors,
        (vyron_panel::icons::PAINTCAN, t.co_title, &subtitle),
        (1180.0, 760.0),
        Some(t.pw_refresh),
        |ui| {
            if state.root.is_none() {
                ui.label(RichText::new(t.tm_no_folder).color(colors.text_muted));
                return;
            }
            ui.label(
                RichText::new(t.co_intro)
                    .size(12.0)
                    .color(colors.text_muted),
            );
            ui.add_space(6.0);
            let reading = state.reading();
            let Some(data) = &state.data else {
                ui.horizontal(|ui| {
                    vyron_panel::spinner::spinner(ui);
                    ui.label(RichText::new(t.pw_reading).color(colors.text_muted));
                });
                return;
            };
            if data.uses.is_empty() {
                ui.add_space(12.0);
                ui.label(RichText::new(t.co_none).color(colors.text_muted));
                return;
            }
            tiles(ui, data, t, colors);
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                for (value, label) in [(Tab::Palette, t.co_palette), (Tab::Contrast, t.co_contrast)]
                {
                    if ui.selectable_label(state.tab == value, label).clicked() {
                        state.tab = value;
                    }
                }
                if reading {
                    vyron_panel::spinner::spinner(ui);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button(t.co_export).clicked() {
                        asked.copy = Some(as_css(data));
                    }
                    if state.tab == Tab::Palette {
                        ui.add_space(8.0);
                        if ui.selectable_label(state.by_hue, t.co_by_hue).clicked() {
                            state.by_hue = true;
                        }
                        if ui.selectable_label(!state.by_hue, t.co_by_use).clicked() {
                            state.by_hue = false;
                        }
                    }
                });
            });
            ui.add_space(4.0);
            if state.tab == Tab::Contrast {
                contrast_list(ui, data, t, colors, &mut asked);
                return;
            }
            let avail = ui.available_size();
            let side = 440.0_f32.min(avail.x * 0.45);
            let mut pick = None;
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(avail.x - side - 12.0);
                    ui.set_max_height(avail.y);
                    grid(
                        ui,
                        data,
                        state.by_hue,
                        state.selected.as_deref(),
                        colors,
                        &mut pick,
                    );
                });
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    ui.set_width(side);
                    let chosen = state
                        .selected
                        .as_ref()
                        .and_then(|k| data.swatches.iter().position(|s| &s.color.key() == k));
                    detail(
                        ui,
                        data,
                        (chosen, !reading),
                        &mut state.with,
                        t,
                        colors,
                        &mut asked,
                    );
                });
            });
            if let Some(k) = pick {
                state.selected = Some(k);
            }
        },
    );
    if header.refresh {
        me.read_colors(host);
    }
    if header.close && asked.goto.is_none() {
        me.open = false;
        // The work before is told to stop.
        me.job = None;
        closed = true;
    }
    me.act_on_colors(host, asked);
    closed
}

/// A figure and what it is.
fn tile(ui: &mut Ui, width: f32, label: &str, value: String, colour: Color32, colors: &Palette) {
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
                ui.label(RichText::new(value).size(18.0).strong().color(colour));
            });
        });
}

/// The figures of the palette.
fn tiles(ui: &mut Ui, data: &Studio, t: &Strings, colors: &Palette) {
    let width = ((ui.available_width() - 4.0 * 8.0) / 5.0).max(120.0);
    let vars = data.swatches.iter().map(|s| s.names.len()).sum::<usize>();
    let hard = data.hard_to_read();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        tile(
            ui,
            width,
            t.co_colors,
            data.swatches.len().to_string(),
            colors.text,
            colors,
        );
        tile(
            ui,
            width,
            t.co_uses,
            data.uses.len().to_string(),
            colors.text,
            colors,
        );
        tile(
            ui,
            width,
            t.co_near,
            data.near.len().to_string(),
            if data.near.is_empty() {
                colors.text_muted
            } else {
                colors.warning
            },
            colors,
        );
        tile(
            ui,
            width,
            t.co_hard,
            hard.to_string(),
            if hard == 0 {
                colors.text_muted
            } else {
                colors.error
            },
            colors,
        );
        tile(
            ui,
            width,
            t.co_vars,
            vars.to_string(),
            colors.accent,
            colors,
        );
    });
}

/// The swatches, each with how many times it is written.
fn grid(
    ui: &mut Ui,
    data: &Studio,
    by_hue: bool,
    selected: Option<&str>,
    colors: &Palette,
    pick: &mut Option<String>,
) {
    let mut order: Vec<usize> = (0..data.swatches.len()).collect();
    if by_hue {
        order.sort_by(|&a, &b| {
            let key = |i: usize| {
                let (h, s, l) = data.swatches[i].color.hsl();
                // The greys after the colours, from light to dark.
                if s < 8.0 { (1, 0.0, -l) } else { (0, h, l) }
            };
            let (x, y) = (key(a), key(b));
            x.0.cmp(&y.0)
                .then(x.1.total_cmp(&y.1))
                .then(x.2.total_cmp(&y.2))
        });
    }
    ScrollArea::vertical()
        .id_salt("vyron-colors-grid")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                for i in order {
                    let s = &data.swatches[i];
                    let key = s.color.key();
                    let on = selected == Some(key.as_str());
                    let (rect, r) = ui.allocate_exact_size(egui::vec2(64.0, 64.0), Sense::click());
                    let hex = s.color.hex();
                    r.widget_info(|| {
                        egui::WidgetInfo::selected(egui::Role::Button, true, on, &hex)
                    });
                    let r = r.on_hover_text(format!("{} · {}", hex, s.uses.len()));
                    let painter = ui.painter();
                    let tile = egui::Rect::from_min_size(rect.min, egui::vec2(64.0, 44.0));
                    // A checkerboard under the colours that let it through.
                    if s.color.a < 0.999 {
                        for cx in 0..8 {
                            for cy in 0..5 {
                                let shade = if (cx + cy) % 2 == 0 { 200 } else { 150 };
                                let cell = egui::Rect::from_min_size(
                                    tile.min + egui::vec2(cx as f32 * 8.0, cy as f32 * 8.8),
                                    egui::vec2(8.0, 8.8),
                                );
                                painter.rect_filled(
                                    cell.intersect(tile),
                                    0.0,
                                    Color32::from_gray(shade),
                                );
                            }
                        }
                    }
                    painter.rect_filled(tile, 8.0, paint(s.color));
                    painter.rect_stroke(
                        tile,
                        8.0,
                        egui::Stroke::new(
                            if on { 2.5 } else { 1.0 },
                            if on { colors.accent } else { colors.border },
                        ),
                        egui::StrokeKind::Inside,
                    );
                    painter.text(
                        egui::pos2(rect.left() + 2.0, rect.bottom() - 9.0),
                        egui::Align2::LEFT_CENTER,
                        s.color.hex(),
                        egui::FontId::monospace(10.0),
                        colors.text_muted,
                    );
                    painter.text(
                        egui::pos2(tile.right() - 5.0, tile.bottom() - 9.0),
                        egui::Align2::RIGHT_CENTER,
                        s.uses.len().to_string(),
                        egui::FontId::proportional(11.0),
                        if s.color.luminance() > 0.4 {
                            Color32::BLACK
                        } else {
                            Color32::WHITE
                        },
                    );
                    if !data.near_of(i).is_empty() {
                        painter.circle_filled(
                            tile.right_top() + egui::vec2(-7.0, 7.0),
                            4.0,
                            colors.warning,
                        );
                    }
                    if r.clicked() {
                        *pick = Some(key);
                    }
                }
            });
        });
}

/// The colour chosen: its values, its contrast, its near duplicates and
/// where it is written. Its uses are not written again while others are, nor
/// before the project is read again: they are `free` then.
fn detail(
    ui: &mut Ui,
    data: &Studio,
    (chosen, free): (Option<usize>, bool),
    with: &mut Option<String>,
    t: &Strings,
    colors: &Palette,
    asked: &mut Asked,
) {
    let Some(i) = chosen else {
        ui.add_space(8.0);
        ui.label(RichText::new(t.co_pick).size(12.0).color(colors.text_muted));
        return;
    };
    let s = &data.swatches[i];
    ScrollArea::vertical()
        .id_salt("vyron-colors-detail")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            Frame::new()
                .fill(colors.background)
                .corner_radius(8)
                .inner_margin(Margin::same(10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let (rect, _) =
                            ui.allocate_exact_size(egui::vec2(56.0, 56.0), Sense::hover());
                        ui.painter().rect_filled(rect, 10.0, paint(s.color));
                        ui.painter().rect_stroke(
                            rect,
                            10.0,
                            egui::Stroke::new(1.0, colors.border),
                            egui::StrokeKind::Inside,
                        );
                        ui.vertical(|ui| {
                            for value in [s.color.hex(), s.color.css_rgb(), s.color.css_hsl()] {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(&value).monospace().size(12.5));
                                    if ui
                                        .small_button(vyron_panel::icons::COPY)
                                        .on_hover_text(t.co_copy)
                                        .clicked()
                                    {
                                        asked.copy = Some(value.clone());
                                    }
                                });
                            }
                        });
                    });
                    let files = {
                        let mut f: Vec<&PathBuf> =
                            s.uses.iter().map(|&u| &data.uses[u].file).collect();
                        f.sort();
                        f.dedup();
                        f.len()
                    };
                    ui.label(RichText::new(fill(t.co_used, &[&s.uses.len(), &files])).size(12.0));
                    if !s.names.is_empty() {
                        ui.label(
                            RichText::new(fill(t.co_named, &[&s.names.join(", ")]))
                                .size(12.0)
                                .color(colors.accent),
                        );
                    }
                    ui.add_space(6.0);
                    egui::Grid::new("vyron-colors-contrast")
                        .spacing(egui::vec2(10.0, 4.0))
                        .show(ui, |ui| {
                            for (label, other) in [
                                (t.co_on_white, Color::rgb(255, 255, 255)),
                                (t.co_on_black, Color::rgb(0, 0, 0)),
                            ] {
                                ui.label(RichText::new(label).size(12.0).color(colors.text_muted));
                                ui.horizontal(|ui| {
                                    contrast_chip(ui, contrast(s.color, other), t, colors)
                                });
                                ui.end_row();
                            }
                            let name = ui.label(
                                RichText::new(t.co_with).size(12.0).color(colors.text_muted),
                            );
                            ui.horizontal(|ui| {
                                let current = with.clone().unwrap_or_default();
                                egui::ComboBox::from_id_salt("vyron-colors-with")
                                    .selected_text(RichText::new(&current).monospace())
                                    .width(110.0)
                                    .show_ui(ui, |ui| {
                                        for o in data.swatches.iter().take(60) {
                                            let k = o.color.key();
                                            if ui
                                                .selectable_label(
                                                    current == k,
                                                    RichText::new(&k).monospace(),
                                                )
                                                .clicked()
                                            {
                                                *with = Some(k);
                                            }
                                        }
                                    })
                                    .response
                                    .labelled_by(name.id);
                                if let Some(other) = with
                                    .as_deref()
                                    .and_then(vyron_editor_view::colors::parse_hex)
                                {
                                    contrast_chip(ui, contrast(s.color, other), t, colors);
                                }
                            });
                            ui.end_row();
                        });
                    // Colours that should be this one.
                    let near = data.near_of(i);
                    if !near.is_empty() {
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(t.co_near_title)
                                .size(11.5)
                                .color(colors.warning),
                        );
                        for (j, d) in near {
                            let o = &data.swatches[j];
                            ui.horizontal(|ui| {
                                let (r, _) =
                                    ui.allocate_exact_size(egui::vec2(16.0, 16.0), Sense::hover());
                                ui.painter().rect_filled(r, 4.0, paint(o.color));
                                ui.label(RichText::new(o.color.hex()).monospace().size(12.0));
                                ui.label(
                                    RichText::new(format!("ΔE {d:.1} · ×{}", o.uses.len()))
                                        .size(11.5)
                                        .color(colors.text_muted),
                                );
                                if ui
                                    .add_enabled(free, egui::Button::new(t.co_merge).small())
                                    .on_hover_text(fill(
                                        t.co_merge_tip,
                                        &[&o.uses.len(), &o.color.hex()],
                                    ))
                                    .clicked()
                                {
                                    asked.rewrite = o
                                        .uses
                                        .iter()
                                        .map(|&u| (u, data.uses[u].written_as(s.color)))
                                        .collect();
                                }
                            });
                        }
                    }
                    // Literals that a variable names.
                    let literal = data.could_be_var(i);
                    if let (false, Some(name)) = (literal.is_empty(), s.names.first()) {
                        ui.add_space(8.0);
                        ui.add(
                            egui::Label::new(
                                RichText::new(fill(t.co_could_var, &[&literal.len(), name]))
                                    .size(12.0)
                                    .color(colors.info),
                            )
                            .wrap(),
                        );
                        let through = egui::Button::new(fill(t.co_use_var, &[name])).small();
                        if ui.add_enabled(free, through).clicked() {
                            asked.rewrite = literal
                                .iter()
                                .map(|&u| (u, format!("var({name})")))
                                .collect();
                        }
                    }
                });
            ui.add_space(8.0);
            ui.label(
                RichText::new(t.co_places)
                    .size(11.5)
                    .color(colors.text_muted),
            );
            for &u in s.uses.iter().take(200) {
                let w = &data.uses[u];
                let link = ui
                    .add(
                        egui::Label::new(
                            RichText::new(format!(
                                "{}:{}  {}",
                                w.file.display(),
                                w.line + 1,
                                w.text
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
                    asked.goto = Some((w.file.clone(), w.line, w.column));
                }
            }
        });
}

/// The rules with text on a background, the hardest to read first.
fn contrast_list(ui: &mut Ui, data: &Studio, t: &Strings, colors: &Palette, asked: &mut Asked) {
    ui.label(
        RichText::new(t.co_pairs_intro)
            .size(12.0)
            .color(colors.text_muted),
    );
    ui.add_space(4.0);
    if data.pairs.is_empty() {
        ui.add_space(8.0);
        ui.label(RichText::new(t.co_no_pairs).color(colors.text_muted));
        return;
    }
    ScrollArea::vertical()
        .id_salt("vyron-colors-pairs")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for p in &data.pairs {
                Frame::new()
                    .fill(colors.background)
                    .corner_radius(8)
                    .inner_margin(Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            // The text as it shows.
                            let (rect, _) =
                                ui.allocate_exact_size(egui::vec2(120.0, 30.0), Sense::hover());
                            ui.painter().rect_filled(rect, 6.0, paint(p.bg));
                            ui.painter().text(
                                rect.center(),
                                egui::Align2::CENTER_CENTER,
                                "Aa Bb 123",
                                egui::FontId::proportional(14.0),
                                paint(p.fg),
                            );
                            ui.vertical(|ui| {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&p.selector).monospace().size(12.5),
                                    )
                                    .truncate(),
                                );
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(format!("{} / {}", p.fg.hex(), p.bg.hex()))
                                            .monospace()
                                            .size(11.5)
                                            .color(colors.text_muted),
                                    );
                                    let link = ui
                                        .add(
                                            egui::Label::new(
                                                RichText::new(format!(
                                                    "{}:{}",
                                                    p.file.display(),
                                                    p.line + 1
                                                ))
                                                .monospace()
                                                .size(11.5)
                                                .color(colors.accent),
                                            )
                                            .sense(Sense::click()),
                                        )
                                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                                    if link.clicked() {
                                        asked.goto = Some((p.file.clone(), p.line, 0));
                                    }
                                });
                            });
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let g = grade(p.ratio);
                                    chip(ui, grade_name(g, t), grade_colour(g, colors), colors);
                                    ui.label(
                                        RichText::new(format!("{:.2}:1", p.ratio))
                                            .monospace()
                                            .strong()
                                            .color(grade_colour(g, colors)),
                                    );
                                },
                            );
                        });
                    });
                ui.add_space(4.0);
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::{Folder, Stage};
    use vyron_editor_view::colors::Swatch;
    use vyron_panel::fake::Fake;

    #[test]
    fn exports_the_palette() {
        let studio = Studio {
            swatches: vec![
                Swatch {
                    color: Color::rgb(30, 144, 255),
                    uses: vec![],
                    names: vec!["--brand".into()],
                },
                Swatch {
                    color: Color::rgb(0, 0, 0),
                    uses: vec![],
                    names: vec![],
                },
            ],
            ..Studio::default()
        };
        assert_eq!(
            as_css(&studio),
            ":root {\n  --brand: #1e90ff;\n  --color-1: #000000;\n}\n"
        );
    }

    /// The text drawn right after `label`: the figure of a tile.
    fn after(stage: &Stage<ColorStudioState>, label: &str) -> String {
        let texts = stage.texts();
        let at = texts.iter().position(|t| t == label).expect(label);
        texts[at + 1].clone()
    }

    /// Six colours written, four different, two of them almost the same.
    fn styles() -> Folder {
        Folder::with(&[
            (
                "app.css",
                ":root { --brand: #1e90ff; }\n\
                 .buy { color: #ffffff; background: #1e90ff; }\n\
                 .note { color: #767676; background: #ffffff; }\n",
            ),
            ("page.css", ".link { border-color: #1e90fe; }\n"),
        ])
    }

    #[test]
    fn a_colour_picked_takes_the_place_of_its_double_and_goes_through_its_variable() {
        let folder = styles();
        let mut stage = Stage::<ColorStudioState>::open(Fake::on(&folder.0));
        stage.wait(|p| p.view.data.is_some());
        stage.assert_shows(&["4 colours · 6 uses · 2 files read"]);
        assert_eq!(after(&stage, "Colours"), "4");
        assert_eq!(after(&stage, "Uses"), "6");
        assert_eq!(after(&stage, "Almost the same"), "1");
        assert_eq!(after(&stage, "Low contrast"), "1");
        assert_eq!(after(&stage, "Variables"), "1");

        stage.click("#1e90ff");
        stage.assert_shows(&[
            "rgb(30, 144, 255)",
            "hsl(210, 100%, 56%)",
            "Written 2 times in 1 files",
            "Named --brand",
            "3.24:1",
            "6.49:1",
            "app.css:1  #1e90ff",
            "app.css:2  #1e90ff",
        ]);
        stage.click("Merge here");
        stage.wait(|p| !p.view.reading());
        let page = folder.0.join("page.css");
        assert_eq!(
            std::fs::read_to_string(&page).unwrap(),
            ".link { border-color: #1e90ff; }\n"
        );
        stage.assert_shows(&["3 colours · 6 uses", "Written 3 times in 2 files"]);
        stage.assert_hides(&["#1e90fe", "Merge here"]);

        // The variable itself keeps its value.
        stage.assert_shows(&["2 uses in style sheets could go through var(--brand)"]);
        stage.click("Write var(--brand)");
        stage.wait(|p| !p.view.reading());
        let app = std::fs::read_to_string(folder.0.join("app.css")).unwrap();
        assert!(app.starts_with(
            ":root { --brand: #1e90ff; }\n.buy { color: #ffffff; background: var(--brand); }\n"
        ));
        assert_eq!(
            std::fs::read_to_string(&page).unwrap(),
            ".link { border-color: var(--brand); }\n"
        );
        stage.assert_shows(&["Written 1 times in 1 files"]);
    }

    /// What another button asks while files are written would be dropped
    /// without a word: it cannot be clicked before.
    #[test]
    fn nothing_else_is_asked_while_files_are_written() {
        const BUTTONS: [&str; 2] = ["Merge here", "Write var(--brand)"];
        let folder = styles();
        let mut stage = Stage::<ColorStudioState>::open(Fake::on(&folder.0));
        stage.wait(|p| p.view.data.is_some());
        stage.click("#1e90ff");
        assert!(BUTTONS.iter().all(|button| stage.is_enabled(button)));
        let (go, wait) = std::sync::mpsc::channel::<()>();
        let files = BTreeMap::from([(PathBuf::from("app.css"), vec![()])]);
        let long = move |text: &str, _: &[()]| {
            let _ = wait.recv();
            (text.to_owned(), 0)
        };
        let work = Rewriting::start(stage.host(), &folder.0, files, long);
        stage.view().writing = Some(work);
        stage.draw();
        for button in BUTTONS {
            assert!(!stage.is_enabled(button), "{button}");
        }
        drop(go);
        stage.wait(|p| !p.view.reading());
        assert!(BUTTONS.iter().all(|button| stage.is_enabled(button)));
    }

    #[test]
    fn the_rules_hard_to_read_come_first_and_lead_to_their_line() {
        let folder = styles();
        let mut stage = Stage::<ColorStudioState>::open(Fake::on(&folder.0));
        stage.wait(|p| p.view.data.is_some());
        stage.click("Contrast");
        let rules: Vec<String> = stage
            .texts()
            .into_iter()
            .filter(|t| t.starts_with('.') || t.ends_with(":1") || t.starts_with("AA"))
            .filter(|t| !t.contains("css"))
            .collect();
        assert_eq!(
            rules,
            [".buy", "AA large text", "3.24:1", ".note", "AA", "4.54:1"]
        );
        stage.assert_shows(&["#ffffff / #1e90ff", "#767676 / #ffffff"]);
        stage.click("app.css:3");
        assert_eq!(stage.host().places, [(folder.0.join("app.css"), 2, 0)]);
        assert!(!stage.view().is_open(), "it leaves the place to the file");
    }

    #[test]
    fn nothing_is_left_of_a_project_once_it_is_closed() {
        let first = Folder::with(&[("shop.css", "a { color: #12ab9f; }\n")]);
        let mut stage = Stage::<ColorStudioState>::open(Fake::on(&first.0));
        stage.wait(|p| p.view.data.is_some());
        stage.assert_shows(&["#12ab9f"]);
        // Closed, the tool lets it go too: its buttons cannot write there.
        stage.view().open = false;
        stage.goes_to(None);
        assert_eq!(stage.view().root, None);
        stage.view().open = true;
        stage.draw();
        stage.assert_hides(&["#12ab9f"]);
        stage.assert_shows(&["Open a project folder first."]);
    }
}
