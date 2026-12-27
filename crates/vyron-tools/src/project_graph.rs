//! Project Graph: the files of the project as dots, linked to the files
//! they use, laid out by forces (`vyron-understand`).

use egui::{Color32, Pos2, Rect, RichText, ScrollArea, Sense, Stroke, Ui, Vec2, vec2};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_panel::host::Host;
use vyron_panel::look::{Palette, mix};
use vyron_panel::modal::{self, chip};
use vyron_panel::task::{self, Task};
use vyron_panel::tool::Tool;
use vyron_panel::unread::Unread;
use vyron_understand::graph::Graph;

/// Above this many files, the graph opens by folder.
const MOST_FILE_NODES: usize = 500;

/// A graph laid out: where each dot is, and what is chosen.
#[derive(Default)]
pub struct Layout {
    /// The graph shown.
    pub graph: Graph,
    /// Where each node is, in the world.
    pub pos: Vec<Vec2>,
    /// For each node, its cycle (index in `cycles`), if it is in one.
    pub cycle_of: Vec<Option<usize>>,
    /// The cycles.
    pub cycles: Vec<Vec<usize>>,
    /// How far a node may still move in a step: the layout calms down.
    heat: f32,
    /// The group of each node (its first folders), for its colour.
    group: Vec<usize>,
}

impl Layout {
    fn new(graph: Graph) -> Layout {
        let n = graph.nodes.len();
        let cycles = graph.cycles();
        let mut cycle_of = vec![None; n];
        for (i, c) in cycles.iter().enumerate() {
            for &v in c {
                cycle_of[v] = Some(i);
            }
        }
        // The colour: the first two folders.
        let mut keys: Vec<String> = Vec::new();
        let group = graph
            .nodes
            .iter()
            .map(|node| {
                let key: Vec<String> = node
                    .file
                    .components()
                    .take(2)
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect();
                let key = key.join("/");
                match keys.iter().position(|k| *k == key) {
                    Some(i) => i,
                    None => {
                        keys.push(key);
                        keys.len() - 1
                    }
                }
            })
            .collect::<Vec<_>>();
        // A start on a spiral, group by group: the same graph always
        // gets the same picture.
        let mut order: Vec<usize> = (0..n).collect();
        order.sort_by_key(|&i| group[i]);
        let mut pos = vec![Vec2::ZERO; n];
        for (k, &i) in order.iter().enumerate() {
            let a = k as f32 * 2.399_963; // the golden angle
            let r = 30.0 * (k as f32 + 1.0).sqrt();
            pos[i] = vec2(r * a.cos(), r * a.sin());
        }
        Layout {
            graph,
            pos,
            cycle_of,
            cycles,
            heat: 60.0,
            group,
        }
    }

    /// Whether the layout still moves.
    pub fn moving(&self) -> bool {
        self.heat > 0.5
    }

    /// One step of the forces: every dot pushes the others away, every
    /// link pulls its two ends together, and the centre holds them all.
    pub fn step(&mut self) {
        let n = self.pos.len();
        if n == 0 || !self.moving() {
            return;
        }
        let k = 80.0_f32;
        let mut moves = vec![Vec2::ZERO; n];
        for i in 0..n {
            for j in (i + 1)..n {
                let d = self.pos[i] - self.pos[j];
                let dist2 = d.length_sq().max(1.0);
                if dist2 > 250_000.0 {
                    continue; // Far enough not to matter.
                }
                let push = d * (k * k / dist2);
                moves[i] += push;
                moves[j] -= push;
            }
        }
        for &(a, b) in &self.graph.edges {
            let d = self.pos[a] - self.pos[b];
            let pull = d * (d.length() / k);
            moves[a] -= pull;
            moves[b] += pull;
        }
        let mut linked = vec![false; n];
        for &(a, b) in &self.graph.edges {
            linked[a] = true;
            linked[b] = true;
        }
        for ((p, m), linked) in self.pos.iter_mut().zip(&mut moves).zip(linked) {
            // The centre holds the lone files more: they stay near.
            *m -= *p * if linked { 0.03 } else { 0.12 };
            let len = m.length();
            if len > 0.0 {
                *p += *m / len * len.min(self.heat);
            }
        }
        self.heat *= 0.97;
    }

    /// The box around all the dots.
    fn bounds(&self) -> Rect {
        let mut r = Rect::NOTHING;
        for p in &self.pos {
            r.extend_with(p.to_pos2());
        }
        r
    }

    /// The radius of a node, in the world.
    fn radius(&self, i: usize) -> f32 {
        (3.0 + (self.graph.nodes[i].lines as f32).sqrt() * 0.35).min(18.0)
    }
}

/// The Project Graph window.
pub struct GraphState {
    /// Whether it is open.
    pub open: bool,
    /// The project read.
    pub root: Option<PathBuf>,
    /// The graph of the files, as read.
    pub files: Option<Graph>,
    /// A node for each folder instead of each file.
    pub by_folder: bool,
    /// The graph shown, laid out.
    pub layout: Option<Layout>,
    /// The chosen node.
    pub selected: Option<usize>,
    /// The search.
    pub search: String,
    /// The view: what world point is at the centre, and the zoom.
    pub pan: Vec2,
    /// The zoom.
    pub zoom: f32,
    fit: bool,
    dragging: Option<usize>,
    job: Option<Task<Graph>>,
    /// What the last reading of the project left out.
    unread: Unread,
}

impl Default for GraphState {
    fn default() -> Self {
        GraphState {
            open: false,
            root: None,
            files: None,
            by_folder: false,
            layout: None,
            selected: None,
            search: String::new(),
            pan: Vec2::ZERO,
            zoom: 1.0,
            fit: true,
            dragging: None,
            job: None,
            unread: Unread::default(),
        }
    }
}

impl GraphState {
    /// Whether the project is being read.
    pub fn reading(&self) -> bool {
        self.job.is_some()
    }

    /// Lays out the graph of the files, or of their folders.
    fn lay_out(&mut self) {
        let Some(files) = &self.files else {
            return;
        };
        let graph = if self.by_folder {
            files.by_folder().0
        } else {
            files.clone()
        };
        self.layout = Some(Layout::new(graph));
        self.selected = None;
        self.fit = true;
    }

    /// Chooses the first node whose path has the search in it.
    pub fn find(&mut self) {
        let needle = self.search.to_lowercase();
        if let Some(l) = &self.layout {
            self.selected = l
                .graph
                .nodes
                .iter()
                .position(|n| n.file.to_string_lossy().to_lowercase().contains(&needle));
            if let Some(i) = self.selected {
                self.pan = l.pos[i];
            }
        }
    }
}

impl GraphState {
    /// Opens Project Graph and reads the project.
    fn show_project_graph(&mut self, host: &mut dyn Host) {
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
        self.job = Some(Task::spawn("vyron-graph", &host.repaint(), move |w| {
            vyron_understand::graph::build(&root, &exclude, w.stop_flag())
        }));
    }

    /// Takes the graph read.
    fn project_graph_poll(&mut self, host: &mut dyn Host) {
        if let Some(graph) = task::take(&mut self.job, host, |t| t.pg_title) {
            self.by_folder = graph.nodes.len() > MOST_FILE_NODES;
            self.files = Some(graph);
            self.lay_out();
        }
    }
}

impl GraphState {
    /// Lets go of the project read: what is asked for it, what was found.
    fn forget(&mut self) {
        self.job = None;
        self.root = None;
        self.files = None;
        self.layout = None;
        self.selected = None;
        self.dragging = None;
        self.search.clear();
        self.unread = Unread::default();
    }
}

impl Tool for GraphState {
    fn is_open(&self) -> bool {
        self.open
    }

    fn unread(&self) -> Option<&Unread> {
        Some(&self.unread)
    }

    fn show(&mut self, host: &mut dyn Host) {
        self.show_project_graph(host);
    }

    fn leave(&mut self, _host: &mut dyn Host, _left: &std::path::Path) {
        self.forget();
    }

    fn poll(&mut self, host: &mut dyn Host) {
        self.project_graph_poll(host);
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

/// A colour for a group, around the wheel.
fn group_color(group: usize, colors: &Palette) -> Color32 {
    let hue = (group as f32 * 0.618_034).fract();
    let c = egui::ecolor::Hsva::new(hue, 0.55, 0.85, 1.0);
    mix(Color32::from(c), colors.text, 0.08)
}

/// The window of Project Graph.
fn window(
    me: &mut GraphState,
    host: &mut dyn Host,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) -> bool {
    if !me.open {
        return false;
    }
    let mut closed = false;
    let mut open: Option<PathBuf> = None;
    let mut relayout = false;
    let subtitle = match &me.layout {
        Some(l) => fill(
            if me.by_folder {
                t.pg_summary_folders
            } else {
                t.pg_summary
            },
            &[&l.graph.nodes.len(), &l.graph.edges.len()],
        ),
        None => String::new(),
    };
    let g = &mut *me;
    let header = modal::show(
        ctx,
        "vyron-graph",
        t,
        colors,
        (vyron_panel::icons::GRAPH, t.pg_title, &subtitle),
        (1180.0, 700.0),
        Some(t.pw_refresh),
        |ui| {
            if g.root.is_none() {
                ui.label(RichText::new(t.tm_no_folder).color(colors.text_muted));
                return;
            }
            if g.reading() {
                ui.horizontal(|ui| {
                    vyron_panel::spinner::spinner(ui);
                    ui.label(t.rd_scanning);
                });
            }
            if g.layout.as_ref().is_some_and(|l| l.graph.nodes.is_empty()) {
                ui.label(RichText::new(t.pg_empty).color(colors.text_muted));
                return;
            }
            if g.layout.is_none() {
                return;
            }
            ui.horizontal(|ui| {
                if ui.selectable_label(!g.by_folder, t.pg_files).clicked() && g.by_folder {
                    g.by_folder = false;
                    relayout = true;
                }
                if ui.selectable_label(g.by_folder, t.pg_folders).clicked() && !g.by_folder {
                    g.by_folder = true;
                    relayout = true;
                }
                if ui.button(t.pg_fit).clicked() {
                    g.fit = true;
                }
                ui.label(RichText::new(t.pg_help).size(11.5).color(colors.text_muted));
            });
            ui.add_space(4.0);
            let avail = ui.available_size();
            let side = 300.0_f32.min(avail.x * 0.3);
            ui.horizontal_top(|ui| {
                canvas(
                    ui,
                    g,
                    vec2(avail.x - side - 12.0, avail.y),
                    t,
                    colors,
                    &mut open,
                );
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    ui.set_width(side);
                    side_panel(ui, g, t, colors, &mut open);
                });
            });
        },
    );
    if relayout {
        me.lay_out();
    }
    if header.refresh {
        me.show_project_graph(host);
    }
    if let Some(rel) = open {
        let root = me.root.clone().unwrap_or_default();
        let path = root.join(rel);
        if path.is_file() {
            me.open = false;
            host.open_path(path);
        }
    } else if header.close {
        me.open = false;
        // The work before is told to stop.
        me.job = None;
        closed = true;
    }
    if me.open && me.layout.as_ref().is_some_and(Layout::moving) {
        ctx.request_repaint();
    }
    closed
}

/// A file or a folder as it is written: the folder at the root of the
/// project has an empty path.
fn place(path: &Path, t: &Strings) -> String {
    if path.as_os_str().is_empty() {
        t.rw_root.to_owned()
    } else {
        path.display().to_string()
    }
}

/// The drawing: links, then dots, then names.
fn canvas(
    ui: &mut Ui,
    g: &mut GraphState,
    size: Vec2,
    t: &'static Strings,
    colors: &Palette,
    open: &mut Option<PathBuf>,
) {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let Some(layout) = &mut g.layout else {
        return;
    };
    // More steps a frame for a small graph: it calms down sooner.
    let steps = (4_000 / layout.pos.len().max(1)).clamp(3, 30);
    for _ in 0..steps {
        layout.step();
    }
    if g.fit {
        let b = layout.bounds();
        if b.is_positive() || layout.pos.len() == 1 {
            g.pan = b.center().to_vec2();
            let zx = rect.width() / (b.width() + 80.0);
            let zy = rect.height() / (b.height() + 80.0);
            g.zoom = zx.min(zy).clamp(0.05, 2.5);
        }
        if !layout.moving() {
            g.fit = false;
        }
    }
    let (pan, zoom) = (g.pan, g.zoom);
    let to_world = |p: Pos2| (p - rect.center()) / zoom + pan;
    // The node under the pointer.
    let hover = response.hover_pos().and_then(|p| {
        let w = to_world(p);
        (0..layout.pos.len())
            .filter(|&i| (layout.pos[i] - w).length() <= layout.radius(i) + 4.0 / zoom)
            .min_by(|&a, &b| {
                (layout.pos[a] - w)
                    .length()
                    .total_cmp(&(layout.pos[b] - w).length())
            })
    });
    // Zoom at the pointer.
    if response.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll != 0.0
            && let Some(p) = response.hover_pos()
        {
            let before = to_world(p);
            g.zoom = (g.zoom * (scroll * 0.002).exp()).clamp(0.05, 4.0);
            let after = (p - rect.center()) / g.zoom + g.pan;
            g.pan += before - after;
            g.fit = false;
        }
    }
    // Drag a dot, or the whole view.
    if response.drag_started() {
        g.dragging = hover;
    }
    if response.dragged() {
        let d = response.drag_delta() / g.zoom;
        match g.dragging {
            Some(i) => layout.pos[i] += d,
            None => g.pan -= d,
        }
        g.fit = false;
    }
    if response.drag_stopped() {
        g.dragging = None;
    }
    if response.clicked() {
        g.selected = hover;
    }
    if response.double_clicked()
        && let Some(i) = hover
    {
        *open = Some(layout.graph.nodes[i].file.clone());
    }
    let (pan, zoom) = (g.pan, g.zoom);
    let to_screen = |p: Vec2| rect.center() + (p - pan) * zoom;
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 8.0, mix(colors.surface, colors.background, 0.5));
    let focus = g.selected.or(hover);
    let near: HashSet<usize> = match focus {
        Some(f) => layout
            .graph
            .edges
            .iter()
            .filter_map(|&(a, b)| {
                if a == f {
                    Some(b)
                } else if b == f {
                    Some(a)
                } else {
                    None
                }
            })
            .chain(std::iter::once(f))
            .collect(),
        None => HashSet::new(),
    };
    let faint = mix(colors.surface, colors.text_muted, 0.28);
    for &(a, b) in &layout.graph.edges {
        let cycle = layout.cycle_of[a].is_some() && layout.cycle_of[a] == layout.cycle_of[b];
        let (color, width) = match focus {
            Some(f) if a == f => (colors.accent, 1.8),
            Some(f) if b == f => (colors.info, 1.8),
            Some(_) => (mix(colors.surface, faint, 0.5), 1.0),
            None if cycle => (colors.error, 1.4),
            None => (faint, 1.0),
        };
        let pa = to_screen(layout.pos[a]);
        let pb = to_screen(layout.pos[b]);
        let dir = (pb - pa).normalized();
        let end = pb - dir * (layout.radius(b) * g.zoom + 2.0);
        painter.line_segment([pa, end], Stroke::new(width, color));
        if g.zoom > 0.5 || focus.is_some_and(|f| f == a || f == b) {
            let side = vec2(-dir.y, dir.x) * 3.5;
            painter.add(egui::Shape::convex_polygon(
                vec![end, end - dir * 7.0 + side, end - dir * 7.0 - side],
                color,
                Stroke::NONE,
            ));
        }
    }
    let font = egui::FontId::proportional(11.0);
    for i in 0..layout.pos.len() {
        let p = to_screen(layout.pos[i]);
        if !rect.expand(30.0).contains(p) {
            continue;
        }
        let r = (layout.radius(i) * g.zoom).max(2.0);
        let mut fill = group_color(layout.group[i], colors);
        if focus.is_some() && !near.contains(&i) {
            fill = mix(colors.surface, fill, 0.25);
        }
        let stroke = if Some(i) == g.selected {
            Stroke::new(2.5, colors.text)
        } else if layout.cycle_of[i].is_some() {
            Stroke::new(1.5, colors.error)
        } else {
            Stroke::new(1.0, colors.surface)
        };
        painter.circle(p, r, fill, stroke);
        let named = near.contains(&i) || r > 9.0 || g.zoom > 1.6;
        if named {
            let node = &layout.graph.nodes[i];
            let name = if g.by_folder {
                // The last two folders: `vyron-ui/src`.
                let parts: Vec<String> = node
                    .file
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect();
                match parts.as_slice() {
                    [] => t.rw_root.to_owned(),
                    all => all[all.len().saturating_sub(2)..].join("/"),
                }
            } else {
                node.file
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default()
            };
            painter.text(
                p + vec2(r + 3.0, 0.0),
                egui::Align2::LEFT_CENTER,
                name,
                font.clone(),
                if focus.is_some() && !near.contains(&i) {
                    colors.text_muted
                } else {
                    colors.text
                },
            );
        }
    }
    if let Some(i) = hover {
        let node = &layout.graph.nodes[i];
        response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_ui_at_pointer(|ui| {
                ui.label(RichText::new(place(&node.file, t)).strong());
                ui.label(fill(t.pg_lines, &[&node.lines]));
            });
    }
}

/// Search, the chosen file and its links, or the cycles.
fn side_panel(
    ui: &mut Ui,
    g: &mut GraphState,
    t: &'static Strings,
    colors: &Palette,
    open: &mut Option<PathBuf>,
) {
    let search = ui.add(
        egui::TextEdit::singleline(&mut g.search)
            .hint_text(t.pg_search)
            .desired_width(f32::INFINITY),
    );
    if search.changed() && !g.search.is_empty() {
        g.find();
    }
    ui.add_space(6.0);
    let Some(layout) = &g.layout else {
        return;
    };
    let mut pick: Option<usize> = None;
    ScrollArea::vertical()
        .id_salt("vyron-graph-side")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let name = |i: usize| place(&layout.graph.nodes[i].file, t);
            match g.selected {
                Some(s) => {
                    ui.label(RichText::new(name(s)).strong());
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(fill(t.pg_lines, &[&layout.graph.nodes[s].lines]))
                                .size(11.5)
                                .color(colors.text_muted),
                        );
                        if !g.by_folder && ui.small_button(t.pg_open).clicked() {
                            *open = Some(layout.graph.nodes[s].file.clone());
                        }
                    });
                    let uses: Vec<usize> = layout
                        .graph
                        .edges
                        .iter()
                        .filter(|e| e.0 == s)
                        .map(|e| e.1)
                        .collect();
                    let used_by: Vec<usize> = layout
                        .graph
                        .edges
                        .iter()
                        .filter(|e| e.1 == s)
                        .map(|e| e.0)
                        .collect();
                    for (title, list, color) in [
                        (fill(t.pg_uses, &[&uses.len()]), uses, colors.accent),
                        (fill(t.pg_used_by, &[&used_by.len()]), used_by, colors.info),
                    ] {
                        ui.add_space(6.0);
                        ui.label(RichText::new(title).color(color).strong());
                        for i in list {
                            if ui.link(RichText::new(name(i)).size(12.0)).clicked() {
                                pick = Some(i);
                            }
                        }
                    }
                }
                None => {
                    ui.label(RichText::new(t.pg_pick).size(12.0).color(colors.text_muted));
                }
            }
            ui.add_space(10.0);
            ui.separator();
            let cycles = &layout.cycles;
            ui.label(
                RichText::new(fill(t.pg_cycles, &[&cycles.len()]))
                    .strong()
                    .color(if cycles.is_empty() {
                        colors.success
                    } else {
                        colors.error
                    }),
            );
            if cycles.is_empty() {
                ui.label(
                    RichText::new(t.pg_no_cycles)
                        .size(12.0)
                        .color(colors.text_muted),
                );
            } else {
                ui.label(
                    RichText::new(t.pg_cycles_help)
                        .size(11.5)
                        .color(colors.text_muted),
                );
                for c in cycles {
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        // All of a height, the first row as the others.
                        ui.spacing_mut().interact_size.y = 0.0;
                        for &i in c {
                            let n = layout.graph.nodes[i].file.file_name().map_or_else(
                                || t.rw_root.to_owned(),
                                |n| n.to_string_lossy().into_owned(),
                            );
                            if chip(ui, &n, colors.error, colors)
                                .interact(Sense::click())
                                .clicked()
                            {
                                pick = Some(i);
                            }
                        }
                    });
                }
            }
        });
    if let Some(i) = pick {
        g.selected = Some(i);
        g.pan = layout.pos[i];
        g.fit = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::{Folder, Stage};
    use vyron_panel::fake::Fake;
    use vyron_understand::graph::Node;

    #[test]
    fn the_layout_calms_down_and_keeps_linked_files_close() {
        let node = |f: &str| Node {
            file: PathBuf::from(f),
            lines: 50,
        };
        let graph = Graph {
            nodes: vec![node("a.rs"), node("b.rs"), node("c.rs"), node("d.rs")],
            edges: vec![(0, 1), (1, 2)],
        };
        let mut l = Layout::new(graph);
        for _ in 0..400 {
            l.step();
        }
        assert!(!l.moving());
        let d = |a: usize, b: usize| (l.pos[a] - l.pos[b]).length();
        assert!(d(0, 1) < d(0, 3), "linked files are closer");
        assert!(l.pos.iter().all(|p| p.x.is_finite() && p.y.is_finite()));
    }

    #[test]
    fn a_file_is_found_with_its_links_and_opened() {
        let folder = Folder::with(&[
            (
                "src/cart.ts",
                "import { price } from './price';\nimport { tax } from './tax';\nimport { euro } from '../lib/money';\n",
            ),
            (
                "src/price.ts",
                "import { tax } from './tax';\nexport const price = 2;\n",
            ),
            ("src/tax.ts", "import { price } from './price';\n"),
            ("lib/money.ts", "export const euro = 1;\n"),
        ]);
        let mut stage = Stage::<GraphState>::open(Fake::on(&folder.0));
        stage.wait(|p| p.view.layout.is_some());
        stage.assert_shows(&["4 files · 5 links", "Cycles (1)", "price.ts", "tax.ts"]);
        let path = |dir: &str, file: &str| PathBuf::from(dir).join(file).display().to_string();
        let (cart, price) = (path("src", "cart.ts"), path("src", "price.ts"));
        let (tax, money) = (path("src", "tax.ts"), path("lib", "money.ts"));
        stage.write("Find a file…", "cart");
        stage.assert_shows(&[&cart, "3 lines", "Uses (3)", "Used by (0)"]);
        stage.assert_shows(&[&price, &tax, &money]);
        // A file it uses leads to its own links.
        stage.click(&price);
        stage.assert_shows(&["2 lines", "Uses (1)", "Used by (2)", &cart, &tax]);
        stage.assert_hides(&[&money]);
        stage.click("Open");
        assert_eq!(stage.host().opened, [folder.0.join("src").join("price.ts")]);
        assert!(!stage.view().open);
    }

    #[test]
    fn the_files_are_gathered_by_folder() {
        let folder = Folder::with(&[
            ("app/main.py", "import shop.cart\nimport shop.stock\n"),
            ("tools/count.py", "import shop.stock\n"),
            ("shop/cart.py", "import shop.stock\n"),
            ("shop/stock.py", "LEFT = 3\nSOLD = 4\n"),
        ]);
        let mut stage = Stage::<GraphState>::open(Fake::on(&folder.0));
        stage.wait(|p| p.view.layout.is_some());
        stage.assert_shows(&["4 files · 4 links", "Cycles (0)", "No cycle: well done."]);
        stage.click("Folders");
        stage.assert_shows(&["3 folders · 2 links"]);
        stage.write("Find a file…", "shop");
        stage.assert_shows(&["3 lines", "Uses (0)", "Used by (2)", "app", "tools"]);
        stage.click("Files");
        stage.assert_shows(&["4 files · 4 links"]);
    }

    #[test]
    fn the_folder_at_the_root_has_a_name() {
        let folder = Folder::with(&[
            ("main.py", "import shop.cart\n"),
            ("shop/cart.py", "import main\n"),
        ]);
        let mut stage = Stage::<GraphState>::open(Fake::on(&folder.0));
        stage.wait(|p| p.view.layout.is_some());
        stage.click("Folders");
        // In the drawing, and in the circle both folders make.
        let named = |stage: &Stage<GraphState>| {
            let texts = stage.texts();
            texts.iter().filter(|text| *text == "(root)").count()
        };
        stage.assert_shows(&["2 folders · 2 links", "Cycles (1)"]);
        assert_eq!(named(&stage), 2, "{:?}", stage.texts());
        stage.write("Find a file…", "shop");
        stage.assert_shows(&["Uses (1)", "Used by (1)"]);
        assert_eq!(named(&stage), 4, "{:?}", stage.texts());
    }

    #[test]
    fn nothing_is_left_of_a_project_once_it_is_closed() {
        let first = Folder::with(&[("a.js", "import \"./shop.js\";\n"), ("shop.js", "")]);
        let mut stage = Stage::<GraphState>::open(Fake::on(&first.0));
        stage.wait(|p| p.view.files.is_some() && p.view.job.is_none());
        stage.assert_shows(&["shop"]);
        // Closed, the tool lets it go too: its buttons cannot write there.
        stage.view().open = false;
        stage.goes_to(None);
        assert_eq!(stage.view().root, None);
        stage.view().open = true;
        stage.draw();
        stage.assert_hides(&["shop"]);
        stage.assert_shows(&["Open a project folder first."]);
    }
}
