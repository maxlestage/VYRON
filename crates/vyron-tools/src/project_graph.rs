//! Project Graph: the files of the project as dots, linked to the files
//! they use, laid out by forces (`vyron-understand`); on the side, the
//! functions of a file, what uses them and the tests that try them, their
//! security problems, the agents at work there, and what the model says of it.

mod around;
mod ask;
mod element;
mod flows;
mod functions;
mod making;
mod parts;

use crate::test_radar::known_tests;
use egui::{Color32, Pos2, Rect, RichText, ScrollArea, Sense, Stroke, Ui, Vec2, vec2};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_panel::host::{AnswerView, Host, Window};
use vyron_panel::look::{Palette, mix};
use vyron_panel::modal::{self, chip};
use vyron_panel::task::{self, Task};
use vyron_panel::tool::Tool;
use vyron_panel::unread::Unread;
use vyron_understand::architecture::Architecture;
use vyron_understand::code::{Apart, Code, Flow};
use vyron_understand::graph::Graph;
use vyron_understand::test_radar::Stats;

use around::Around;
use element::Shown;
use functions::Asked;
pub use functions::Functions;

/// Above this many files, the graph opens by folder.
const MOST_FILE_NODES: usize = 500;
/// Up to that many dots, each one has its name in the drawing.
const FEW: usize = 40;

/// How far apart two dots do not push each other any more, in a graph of up
/// to [`MANY`] of them.
const FAR: f32 = 500.0;
/// Above that many dots, each one pushes only its nearest: as many of them,
/// however big the graph is.
const MANY: usize = 3_000;
/// With more links than that, those of what is chosen alone have an arrow:
/// the others are plain lines, drawn at once.
const MANY_LINKS: usize = 4_000;
/// With more links than that, those of what is chosen alone are drawn: all
/// together, they say nothing and hold the window.
const MOST_LINKS: usize = 20_000;
/// How many files a list of links has, and how many cycles or files of a
/// cycle are shown.
const LISTED: usize = 200;
/// The time a frame may take to lay out a big graph.
const FRAME: Duration = Duration::from_millis(6);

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
        let mut keys: HashMap<String, usize> = HashMap::new();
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
                let next = keys.len();
                *keys.entry(key.join("/")).or_insert(next)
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
        let far = self.far();
        let mut moves = vec![Vec2::ZERO; n];
        self.each_close(|i, j| {
            let d = self.pos[i] - self.pos[j];
            let dist2 = d.length_sq().max(1.0);
            // Farther, it does not matter.
            if dist2 <= far * far {
                let push = d * (k * k / dist2);
                moves[i] += push;
                moves[j] -= push;
            }
        });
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

    /// How far apart two dots push each other.
    fn far(&self) -> f32 {
        let many = self.pos.len().max(MANY) as f32;
        FAR * (MANY as f32 / many).sqrt()
    }

    /// Tells the pairs of dots that may be near enough to push each other,
    /// each once, always in the same order: those of a same square, and of
    /// two that touch. A big graph has far too many others.
    fn each_close(&self, mut tell: impl FnMut(usize, usize)) {
        let far = self.far();
        let square = |p: &Vec2| ((p.x / far).floor() as i32, (p.y / far).floor() as i32);
        let mut squares: BTreeMap<(i32, i32), Vec<usize>> = BTreeMap::new();
        for (i, p) in self.pos.iter().enumerate() {
            squares.entry(square(p)).or_default().push(i);
        }
        let squares: Vec<((i32, i32), Vec<usize>)> = squares.into_iter().collect();
        for (n, ((x, y), here)) in squares.iter().enumerate() {
            for (at, i) in here.iter().enumerate() {
                here[at + 1..].iter().for_each(|j| tell(*i, *j));
            }
            // Those before have seen this one.
            for side in [(*x, y + 1), (x + 1, y - 1), (x + 1, *y), (x + 1, y + 1)] {
                let after = &squares[n + 1..];
                let Ok(there) = after.binary_search_by_key(&side, |(at, _)| *at) else {
                    continue;
                };
                for i in here {
                    after[there].1.iter().for_each(|j| tell(*i, *j));
                }
            }
        }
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

/// A function asked for from the editor.
pub struct Wanted {
    /// Its file, from the root of the project.
    pub file: PathBuf,
    /// Its full name: `Cart.total`.
    pub name: String,
    /// Its line, from 1, in the text of the editor.
    pub line: usize,
}

/// The code, the files that do several things, and the types that go from
/// one part to another.
type CodeRead = (Code, Vec<Apart>, Vec<Flow>);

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
    /// The functions of the project, and which uses which.
    pub functions: Functions,
    code_job: Option<Task<CodeRead>>,
    /// The tests across their runs, as Test Radar kept them.
    known: Vec<Stats>,
    /// The function asked for, shown once the project is read.
    wanted: Option<Wanted>,
    /// The code and the past of what is chosen.
    pub shown: Shown,
    /// The security problems of the project, and its agents.
    pub around: Around,
    /// The question about what is looked at.
    pub question: ask::Question,
    /// The page on the parts of the project.
    pub parts: parts::Parts,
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
            functions: Functions::default(),
            code_job: None,
            known: Vec::new(),
            wanted: None,
            shown: Shown::default(),
            around: Around::default(),
            question: ask::Question::default(),
            parts: parts::Parts::default(),
            unread: Unread::default(),
        }
    }
}

impl GraphState {
    /// Whether the project is being read.
    pub fn reading(&self) -> bool {
        self.job.is_some()
    }

    /// Whether anything is still read for what it shows: its files, their
    /// functions, their security, or the code of what is chosen.
    pub fn is_busy(&self) -> bool {
        let around = self.around.reading() || self.around.reading_making();
        let parts = self.parts.reading();
        self.reading() || self.code_job.is_some() || self.shown.reading() || around || parts
    }

    /// What to say of a project too big to be read whole.
    fn left_out(&self, t: &Strings) -> Option<String> {
        let files = self.files.as_ref()?;
        let code = self.functions.code.as_ref();
        let (read, left) = match code.filter(|c| c.left_out > files.left_out) {
            Some(code) => (code.files.len(), code.left_out),
            None => (files.nodes.len(), files.left_out),
        };
        let count = |n: usize| t.count(n);
        (left > 0).then(|| fill(t.pg_cut, &[&count(read), &count(read + left)]))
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
        self.functions.find(&self.search);
        // A person writes `/` on Windows too, and reads `\\` there.
        let plain = |path: &str| path.to_lowercase().replace('\\', "/");
        let needle = plain(&self.search);
        if let Some(l) = &self.layout {
            self.selected = l
                .graph
                .nodes
                .iter()
                .position(|n| plain(&n.file.to_string_lossy()).contains(&needle));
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
        self.code_job = None;
        // What is shown may have changed too.
        self.shown = Shown::default();
        self.parts.read_again();
        let Some(root) = root else {
            return;
        };
        self.known = known_tests(host, &root);
        let exclude = host.exclude();
        self.unread = host.unread();
        self.around.read(root.clone(), host);
        self.job = Some(Task::spawn("vyron-graph", &host.repaint(), move |w| {
            vyron_understand::graph::build(&root, &exclude, w.stop_flag())
        }));
    }

    /// Takes the graph read.
    fn project_graph_poll(&mut self, host: &mut dyn Host) {
        if let Some(graph) = task::take(&mut self.job, host, |t| t.pg_title) {
            self.by_folder = graph.nodes.len() > MOST_FILE_NODES;
            self.functions = Functions::default();
            if let Some(root) = self.root.clone() {
                self.around.read_making(&root, graph.clone(), host);
                let (files, exclude) = (graph.clone(), host.exclude());
                let read = move |w: &task::Worker<()>| {
                    let code =
                        vyron_understand::code::of_graph(&root, &files, &exclude, w.stop_flag());
                    let apart = code.apart();
                    let flows = code.flows(&Architecture::of(&files));
                    (code, apart, flows)
                };
                self.code_job = Some(Task::spawn("vyron-code", &host.repaint(), read));
            }
            self.files = Some(graph);
            self.lay_out();
        }
        self.parts.poll(self.files.as_ref(), host);
        if std::mem::take(&mut self.parts.written) {
            self.open = false;
            if let Some(root) = &self.root {
                host.open_path(root.join(vyron_understand::rules::FILE));
            }
        }
        self.around.poll(host);
        if let Some(asked) = &mut self.question.last {
            asked.job.poll();
        }
        if let Some((code, apart, flows)) = task::take(&mut self.code_job, host, |t| t.pg_title) {
            self.functions.code = Some(code);
            (self.parts.apart, self.parts.flows) = (apart, flows);
            // What was written while it was read.
            self.functions.find(&self.search);
            if let Some(wanted) = self.wanted.take() {
                let code = self.functions.code.as_ref();
                let found = code.and_then(|c| c.named_in(&wanted.file, &wanted.name, wanted.line));
                match found {
                    Some(item) => self.choose(item),
                    None => {
                        let said = fill(host.strings().pg_not_saved, &[&wanted.name]);
                        host.say(Level::Warn, said);
                    }
                }
            }
        }
    }

    /// Shows what changing a function may break: the project is read again,
    /// then its card is opened.
    pub fn ask(&mut self, wanted: Wanted, host: &mut dyn Host) {
        self.search.clear();
        self.functions = Functions::default();
        self.show_project_graph(host);
        self.wanted = Some(wanted);
    }
}

impl GraphState {
    /// Chooses a file in the drawing, or its folder; false when it is not
    /// there.
    fn show_file(&mut self, file: &Path) -> bool {
        self.functions.chosen = None;
        let shown = match (self.by_folder, file.parent()) {
            (true, Some(folder)) => folder,
            _ => file,
        };
        let Some(layout) = &self.layout else {
            return false;
        };
        let found = layout.graph.nodes.iter().position(|n| n.file == shown);
        if let Some(i) = found {
            self.selected = Some(i);
            self.pan = layout.pos[i];
            self.fit = false;
        }
        found.is_some()
    }

    /// Lets go of the project read: what is asked for it, what was found.
    fn forget(&mut self) {
        self.job = None;
        self.code_job = None;
        self.functions = Functions::default();
        self.known.clear();
        self.wanted = None;
        self.shown = Shown::default();
        self.around.forget();
        self.question = ask::Question::default();
        self.parts = parts::Parts::default();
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
        match self.open {
            true => self.follow_choice(host),
            false => self.take_element(host),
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
    // The file to open, and the line, from 1, of the function chosen.
    let mut open: Option<(PathBuf, Option<usize>)> = None;
    let mut relayout = false;
    let mut elsewhere = None;
    me.around.agents = host.agents();
    me.around.slow = host.slow();
    let view = ask::view(host);
    let subtitle = match &me.layout {
        Some(l) => fill(
            if me.by_folder {
                t.pg_summary_folders
            } else {
                t.pg_summary
            },
            &[&t.count(l.graph.nodes.len()), &t.count(l.graph.edges.len())],
        ),
        None => String::new(),
    };
    let subtitle = match me.left_out(t) {
        Some(said) => format!("{subtitle} · {said}"),
        None => subtitle,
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
                let drawn = !g.parts.open;
                for (by_folder, name) in [(false, t.pg_files), (true, t.pg_folders)] {
                    let here = drawn && g.by_folder == by_folder;
                    if ui.selectable_label(here, name).clicked() {
                        relayout = g.by_folder != by_folder;
                        g.by_folder = by_folder;
                        g.parts.open = false;
                    }
                }
                if ui.selectable_label(g.parts.open, t.ar_title).clicked() {
                    g.parts.open = true;
                }
                if g.parts.open {
                    return;
                }
                if ui.button(t.pg_fit).clicked() {
                    g.fit = true;
                }
                ui.label(RichText::new(t.pg_help).size(11.5).color(colors.text_muted));
            });
            ui.add_space(4.0);
            if g.parts.open {
                let code = g.functions.code.as_ref();
                open = parts::page(ui, &mut g.parts, code, t, colors);
                return;
            }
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
                    elsewhere = side_panel(ui, g, view, t, colors, &mut open);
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
    me.send_question(host);
    if let Some(to) = elsewhere {
        me.open = false;
        match to {
            Elsewhere::Agent(id) => host.show_agent(id),
            Elsewhere::Window(to) => host.show_window(to),
        }
    } else if let Some((rel, line)) = open {
        let root = me.root.clone().unwrap_or_default();
        let path = root.join(rel);
        if path.is_file() {
            me.open = false;
            match line {
                Some(line) => host.open_file(path, line.saturating_sub(1), 0),
                None => host.open_path(path),
            }
        }
    } else if header.close {
        me.open = false;
        // The work before is told to stop.
        me.job = None;
        me.code_job = None;
        me.around.stop();
        me.parts.stop();
        me.wanted = None;
        me.shown = Shown::default();
        closed = true;
    } else {
        // Read while this frame is painted: the next one has it.
        me.follow_choice(host);
    }
    if me.open && me.layout.as_ref().is_some_and(Layout::moving) {
        ctx.request_repaint();
    }
    closed
}

/// What is shown out of this window, that closes.
enum Elsewhere {
    /// The conversation of an agent.
    Agent(u64),
    /// A place in the window of another tool.
    Window(Window),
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
    open: &mut Option<(PathBuf, Option<usize>)>,
) {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let Some(layout) = &mut g.layout else {
        return;
    };
    // More steps a frame for a small graph: it calms down sooner. A big one
    // never holds the window: what is left is for the next frames.
    let start = Instant::now();
    for _ in 0..(4_000 / layout.pos.len().max(1)).clamp(3, 30) {
        layout.step();
        if start.elapsed() > FRAME {
            break;
        }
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
        g.functions.chosen = None;
    }
    if response.double_clicked()
        && let Some(i) = hover
    {
        *open = Some((layout.graph.nodes[i].file.clone(), None));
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
    let links = layout.graph.edges.len();
    let (many, hidden) = (links > MANY_LINKS, links > MOST_LINKS);
    let mut plain = egui::Mesh::default();
    let under = painter.add(egui::Shape::Noop);
    let mut over = Vec::new();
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
        if !rect.intersects(Rect::from_two_pos(pa, pb)) {
            continue;
        }
        let dir = (pb - pa).normalized();
        if many && focus.is_none_or(|f| f != a && f != b) {
            if hidden {
                continue;
            }
            let half = vec2(-dir.y, dir.x) * (width / 2.0);
            let first = plain.vertices.len() as u32;
            for corner in [pa - half, pa + half, pb + half, pb - half] {
                plain.colored_vertex(corner, color);
            }
            plain.add_triangle(first, first + 1, first + 2);
            plain.add_triangle(first, first + 2, first + 3);
            continue;
        }
        let end = pb - dir * (layout.radius(b) * g.zoom + 2.0);
        // Those of what is chosen go over the other dots.
        let mut add = |shape| match focus {
            Some(f) if f == a || f == b => over.push(shape),
            _ => _ = painter.add(shape),
        };
        add(egui::Shape::line_segment(
            [pa, end],
            Stroke::new(width, color),
        ));
        if g.zoom > 0.5 || focus.is_some_and(|f| f == a || f == b) {
            let side = vec2(-dir.y, dir.x) * 3.5;
            add(egui::Shape::convex_polygon(
                vec![end, end - dir * 7.0 + side, end - dir * 7.0 - side],
                color,
                Stroke::NONE,
            ));
        }
    }
    painter.set(under, egui::Shape::mesh(plain));
    let font = egui::FontId::proportional(11.0);
    let busy = g.around.busy(g.by_folder);
    let hot = g.around.hot(g.by_folder);
    // What is chosen and what it is linked to come last: their names would
    // be under the other dots.
    let (mut last, others): (Vec<usize>, Vec<usize>) =
        (0..layout.pos.len()).partition(|i| near.contains(i));
    last.sort_by_key(|i| Some(*i) == focus);
    let mut over = Some(over);
    for i in others.into_iter().chain(last) {
        if near.contains(&i)
            && let Some(links) = over.take()
        {
            painter.extend(links);
        }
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
        // Above the dot: its gravest problem on the right, an agent on the
        // left. Under it: what is slow there.
        let file = layout.graph.nodes[i].file.as_path();
        let mark = |side: Vec2, icon: &str, color| {
            let at = p + side * (r * 0.7 + 5.0);
            painter.circle_filled(at, 8.0, colors.background);
            let size = egui::FontId::proportional(13.0);
            painter.text(at, egui::Align2::CENTER_CENTER, icon, size, color);
        };
        if busy.contains(file) {
            painter.circle_stroke(p, r + 3.0, Stroke::new(1.5, colors.accent));
        }
        if let Some(severity) = g.around.worst(file) {
            let color = crate::security_scanner::colour(severity, colors);
            mark(vec2(1.0, -1.0), vyron_panel::icons::SHIELD, color);
        }
        if busy.contains(file) {
            mark(vec2(-1.0, -1.0), vyron_panel::icons::ROCKET, colors.accent);
        }
        if hot.contains(file) {
            mark(vec2(-1.0, 1.0), vyron_panel::icons::FLAME, colors.warning);
        }
        let named = near.contains(&i)
            || r > 9.0
            || g.zoom > 1.6
            || layout.pos.len() <= FEW
            || busy.contains(file)
            || hot.contains(file);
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
            // Clear of the marks.
            let marked = busy.contains(file) || g.around.worst(file).is_some();
            let clear = if marked { 8.0 } else { 0.0 };
            painter.text(
                p + vec2(r + 3.0 + clear, 0.0),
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
    if hidden && focus.is_none() {
        let said = fill(t.pg_too_many, &[&t.count(links)]);
        let at = rect.left_bottom() + vec2(12.0, -10.0);
        let size = egui::FontId::proportional(12.0);
        painter.text(at, egui::Align2::LEFT_BOTTOM, said, size, colors.text_muted);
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

/// How many others a list too long has.
fn more_of(ui: &mut Ui, more: usize, t: &Strings, colors: &Palette) {
    if more > 0 {
        let said = fill(t.pg_more, &[&t.count(more)]);
        ui.label(RichText::new(said).size(12.0).color(colors.text_muted));
    }
}

/// Search, a question, the chosen file and its links, or the cycles. Gives
/// the agent whose conversation is asked for.
fn side_panel(
    ui: &mut Ui,
    g: &mut GraphState,
    view: AnswerView,
    t: &'static Strings,
    colors: &Palette,
    open: &mut Option<(PathBuf, Option<usize>)>,
) -> Option<Elsewhere> {
    let search = ui.add(
        egui::TextEdit::singleline(&mut g.search)
            .hint_text(t.pg_search)
            .desired_width(f32::INFINITY),
    );
    if search.changed() && !g.search.is_empty() {
        g.find();
    }
    ui.add_space(2.0);
    ask::field(ui, g, t, colors);
    ui.add_space(6.0);
    let layout = g.layout.as_ref()?;
    let spot = g.spot();
    let mut question = std::mem::take(&mut g.question);
    let mut cited: Option<Asked> = None;
    let mut pick: Option<usize> = None;
    let mut asked: Option<Asked> = None;
    ScrollArea::vertical()
        .id_salt("vyron-graph-side")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let name = |i: usize| place(&layout.graph.nodes[i].file, t);
            cited = ask::answer(ui, &mut question, view, t, colors);
            if g.functions.chosen.is_none() {
                asked = functions::found(ui, &g.functions, t, colors);
            }
            match g.selected {
                _ if g.functions.chosen.is_some() => {
                    asked = functions::card(
                        ui,
                        &g.functions,
                        &mut g.shown,
                        (&g.around, &spot),
                        t,
                        colors,
                    );
                }
                Some(s) => {
                    ui.label(RichText::new(name(s)).strong());
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(fill(t.pg_lines, &[&layout.graph.nodes[s].lines]))
                                .size(11.5)
                                .color(colors.text_muted),
                        );
                        if !g.by_folder && ui.small_button(t.pg_open).clicked() {
                            *open = Some((layout.graph.nodes[s].file.clone(), None));
                        }
                    });
                    let there = around::all(ui, &g.around, &spot, t, colors);
                    asked = there.or(asked.take());
                    element::show(ui, &mut g.shown, t, colors);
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
                        let more = list.len().saturating_sub(LISTED);
                        for i in list.into_iter().take(LISTED) {
                            if ui.link(RichText::new(name(i)).size(12.0)).clicked() {
                                pick = Some(i);
                            }
                        }
                        more_of(ui, more, t, colors);
                    }
                    if let Some(code) = &g.functions.code
                        && let node = &layout.graph.nodes[s].file
                        && let Some(a) = functions::of_file(ui, code, node, t, colors)
                    {
                        asked = Some(a);
                    }
                    if let (Some(code), Some(tests)) = (&g.functions.code, &g.shown.tests)
                        && let Some(a) = functions::tests_of_file(ui, code, tests, t, colors)
                    {
                        asked = Some(a);
                    }
                }
                None => {
                    if !g.search.is_empty() && g.functions.none_found() {
                        let said = fill(t.pg_none_found, &[&g.search]);
                        ui.label(RichText::new(said).color(colors.warning));
                        ui.add_space(4.0);
                    }
                    ui.label(RichText::new(t.pg_pick).size(12.0).color(colors.text_muted));
                    let there = around::all(ui, &g.around, &spot, t, colors);
                    asked = there.or(asked.take());
                }
            }
            if g.code_job.is_some() {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    vyron_panel::spinner::spinner(ui);
                    ui.label(RichText::new(t.pg_reading).size(12.0));
                });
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
                for c in cycles.iter().take(LISTED) {
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        // All of a height, the first row as the others.
                        ui.spacing_mut().interact_size.y = 0.0;
                        for &i in c.iter().take(LISTED) {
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
                    more_of(ui, c.len().saturating_sub(LISTED), t, colors);
                }
                more_of(ui, cycles.len().saturating_sub(LISTED), t, colors);
            }
        });
    if let Some(i) = pick {
        g.selected = Some(i);
        g.pan = layout.pos[i];
        g.fit = false;
        g.functions.chosen = None;
    }
    g.question = question;
    match cited.or(asked)? {
        Asked::Choose(item) => g.choose(item),
        Asked::Back => g.functions.chosen = None,
        Asked::Open(file, line) => *open = Some((file, Some(line))),
        Asked::File(file) => {
            if !g.show_file(&file) {
                *open = Some((file, None));
            }
        }
        Asked::Named(file, name, line) => g.go_to(&file, &name, line),
        Asked::Agent(id) => return Some(Elsewhere::Agent(id)),
        Asked::Window(to) => return Some(Elsewhere::Window(to)),
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::{Folder, Stage};
    use vyron_panel::fake::Fake;
    use vyron_understand::graph::Node;

    fn node(file: &str) -> Node {
        let file = PathBuf::from(file);
        Node { file, lines: 50 }
    }

    #[test]
    fn the_layout_calms_down_and_keeps_linked_files_close() {
        let graph = Graph {
            left_out: 0,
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
    fn the_dots_that_push_each_other_are_all_told_and_each_once() {
        let nodes = (0..900).map(|i| node(&format!("{i}.rs"))).collect();
        let mut layout = Layout::new(Graph {
            nodes,
            ..Graph::default()
        });
        // Wide enough for many squares, on both sides of zero.
        layout.pos.iter_mut().for_each(|p| *p *= 2.5);
        let mut told: Vec<(usize, usize)> = Vec::new();
        layout.each_close(|i, j| told.push((i.min(j), i.max(j))));
        let count = told.len();
        told.sort_unstable();
        told.dedup();
        assert_eq!(told.len(), count, "a pair is told twice");
        let told: HashSet<(usize, usize)> = told.into_iter().collect();
        let mut near = 0;
        for i in 0..900 {
            for j in i + 1..900 {
                if (layout.pos[i] - layout.pos[j]).length() <= FAR {
                    near += 1;
                    assert!(told.contains(&(i, j)), "{i} and {j} are close");
                }
            }
        }
        assert!(near > 900 && count < 900 * 899 / 2, "{near} of {count}");
    }

    #[test]
    fn a_project_too_big_says_what_was_read() {
        let folder = Folder::with(&[("src/a.ts", "import './b';\n"), ("src/b.ts", "")]);
        let mut stage = Stage::<GraphState>::open(Fake::on(&folder.0));
        stage.wait(|p| !p.view.is_busy());
        stage.assert_shows(&["2 files · 1 link"]);
        stage.assert_hides(&["too big"]);
        stage.view().files.as_mut().unwrap().left_out = 20_000;
        stage.draw();
        stage.assert_shows(&["2 files · 1 link · project too big: 2 files read out of 20,002"]);
        // Its files of the languages with functions alone are more.
        stage.view().functions.code.as_mut().unwrap().left_out = 30_000;
        stage.draw();
        stage.assert_shows(&["2 files read out of 30,002"]);
    }

    #[test]
    fn a_huge_graph_draws_the_links_of_what_is_chosen() {
        let folder = Folder::with(&[("a.ts", ""), ("b.ts", "")]);
        let mut stage = Stage::<GraphState>::open(Fake::on(&folder.0));
        stage.wait(|p| !p.view.is_busy());
        let hidden = "20,503 links: too many to draw them all. Pick something to see its own.";
        // Each uses all those written before it.
        let nodes = (0..203).map(|i| node(&format!("f{i:03}.ts"))).collect();
        let edges = (0..203).flat_map(|a| (0..a).map(move |b| (a, b))).collect();
        stage.view().layout = Some(Layout::new(Graph {
            nodes,
            edges,
            left_out: 0,
        }));
        stage.draw();
        stage.assert_shows(&[hidden]);
        stage.view().selected = Some(202);
        stage.draw();
        stage.assert_hides(&["too many"]);
        stage.assert_shows(&["Uses (202)"]);
        stage.view().selected = None;
        let layout = stage.view().layout.as_mut().unwrap();
        layout.graph.edges.truncate(MOST_LINKS);
        stage.draw();
        stage.assert_hides(&["too many"]);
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
        stage.write("Find a file or a function…", "cart");
        stage.assert_shows(&[&cart, "3 lines", "Uses (3)", "Used by (0)"]);
        stage.assert_shows(&[&price, &tax, &money]);
        // A file it uses leads to its own links. Its code and its past take
        // their place above them once read: a link still moves before.
        stage.wait(|p| !p.view.is_busy());
        stage.click(&price);
        stage.wait(|p| !p.view.is_busy());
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
        stage.write("Find a file or a function…", "shop");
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
        stage.write("Find a file or a function…", "shop");
        stage.assert_shows(&["Uses (1)", "Used by (1)"]);
        assert_eq!(named(&stage), 4, "{:?}", stage.texts());
    }

    #[test]
    fn a_function_says_what_uses_it_and_which_tests_try_it() {
        let folder = Folder::with(&[
            (
                "app/main.py",
                "from shop.cart import total\n\nprint(total([2]))\n",
            ),
            (
                "shop/cart.py",
                "def taxed(price):\n    return price * 2\n\n\ndef total(prices):\n    return sum(taxed(p) for p in prices)\n",
            ),
            (
                "shop/bag.py",
                "def weigh(bag):\n    return bag.settle_up()\n",
            ),
            (
                "shop/bill.py",
                "class Bill:\n    def settle_up(self):\n        return 1\n",
            ),
            (
                "tests/test_cart.py",
                "from shop.cart import total\n\n\ndef test_total():\n    assert total([1]) == 2\n",
            ),
        ]);
        let mut stage = Stage::<GraphState>::open(Fake::on(&folder.0));
        stage.wait(|p| p.view.functions.code.is_some());
        // A file says which functions it has, and how many use each.
        stage.write("Find a file or a function…", "cart.py");
        stage.assert_shows(&["Functions and types (2)", "taxed", "total"]);
        let read = |stage: &mut Stage<GraphState>| stage.wait(|p| !p.view.is_busy());
        // Its path does too, whichever way it is written.
        for path in ["shop/cart.py", "shop\\cart.py"] {
            for (search, shows) in [("bag.py", false), (path, true)] {
                stage.view().search = search.to_owned();
                stage.view().find();
                stage.draw();
                match shows {
                    true => stage.assert_shows(&["taxed"]),
                    false => stage.assert_hides(&["taxed"]),
                }
            }
        }
        read(&mut stage);
        stage.click("taxed");
        read(&mut stage);
        let cart = PathBuf::from("shop").join("cart.py").display().to_string();
        stage.assert_shows(&[&format!("{cart}:1"), "Used by (1)", "total · cart.py"]);
        // The test tries it through another function.
        stage.assert_shows(&[
            "Tests that try it (1)",
            "test_total · test_cart.py, in 2 steps",
        ]);
        stage.click("total · cart.py");
        read(&mut stage);
        stage.assert_shows(&["main.py (outside any function)", "Uses (1)"]);
        stage.click("Back to the file");
        read(&mut stage);
        stage.assert_shows(&["Functions and types (2)"]);
        // The name of a function finds it too; what may be another says so.
        stage.assert_hides(&["may be another"]);
        stage.view().search = "settle".to_owned();
        stage.view().find();
        stage.draw();
        stage.assert_shows(&["Functions found (1)"]);
        // As the cards write it too, and what is nowhere is said.
        for (search, said) in [
            ("Bill.settle", "Functions found (1)"),
            ("bill::settle_up", "Functions found (1)"),
            ("Bag.settle_up", "Nothing named “Bag.settle_up”."),
        ] {
            stage.view().search = search.to_owned();
            stage.view().find();
            stage.draw();
            stage.assert_shows(&[said]);
        }
        stage.view().search = "settle".to_owned();
        stage.view().find();
        stage.draw();
        read(&mut stage);
        stage.click("Bill.settle_up · bill.py");
        read(&mut stage);
        stage.assert_shows(&[
            "weigh · bag.py ?",
            "may be another of the same name",
            "No test found that tries it.",
        ]);
        stage.click("Open");
        let bill = folder.0.join("shop").join("bill.py");
        assert_eq!(stage.host().places, [(bill, 1, 0)]);
        assert!(!stage.view().open);
    }

    #[test]
    fn what_a_change_may_break_is_said_before_it() {
        let folder = Folder::with(&[
            (
                "cart.py",
                "def taxed(price):\n    return price * 2\n\n\ndef total(prices):\n    return sum(taxed(p) for p in prices)\n\n\ndef lost():\n    return 1\n",
            ),
            (
                "shop.py",
                "import cart\n\n\ndef pay(prices):\n    return cart.total(prices)\n\n\ndef open_shop():\n    return pay([])\n",
            ),
            (
                "test_cart.py",
                "from cart import taxed\n\n\ndef test_taxed():\n    assert taxed(1) == 2\n",
            ),
        ]);
        let run = |outcome| vyron_understand::test_radar::Run {
            results: vec![vyron_understand::test_radar::TestResult {
                suite: "test_cart.py".into(),
                name: "test_taxed".into(),
                outcome,
                ms: None,
                message: String::new(),
                shots: Vec::new(),
            }],
            ..Default::default()
        };
        let failed = vyron_understand::test_radar::Outcome::Failed;
        let away = Folder::with(&[]);
        let mut host = Fake::on(&folder.0);
        host.kept = Some(away.0.clone());
        // As Test Radar keeps it.
        let project = host.project(&folder.0).now().unwrap().unwrap();
        let kept = host.kept_file("test-radar").unwrap();
        let history = vyron_understand::test_radar::History::of_project(&kept, &project);
        history.add(&run(failed)).unwrap();
        let mut stage = Stage::<GraphState>::open(host);
        let ask = |stage: &mut Stage<GraphState>, name: &str| {
            let (file, name) = (PathBuf::from("cart.py"), name.to_owned());
            let mut wanted = Some(Wanted {
                file,
                name,
                line: 1,
            });
            stage.wait(|p| {
                if let Some(wanted) = wanted.take() {
                    p.view.ask(wanted, &mut p.host);
                }
                p.view.functions.code.is_some()
            });
            stage.texts().join("\n")
        };
        let taxed = ask(&mut stage, "taxed");
        for said in [
            "If you change it",
            "Tests that go through it: 1.",
            "Code that depends on it, near or far: 3 (files: 2).",
            "Failed in their last run, and prove nothing for now: test_taxed.",
        ] {
            assert!(taxed.contains(said), "{said}: {taxed}");
        }
        let total = ask(&mut stage, "total");
        assert!(total.contains("No test goes through it"), "{total}");
        assert!(!total.contains("Failed in their"), "{total}");
        assert!(ask(&mut stage, "lost").contains("Nothing uses it in the project."));
        // Written, and not saved yet.
        let new = ask(&mut stage, "brand_new");
        assert!(!new.contains("If you change it"), "{new}");
        let (_, said) = stage.host().said.last().unwrap();
        assert!(said.starts_with("“brand_new” is not in the project as saved"));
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
