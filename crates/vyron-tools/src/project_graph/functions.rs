//! The functions and the types of the project, in the side of Project Graph:
//! those of a file, those a search finds, and for one of them what uses it,
//! the tests that try it and what it uses (`vyron_understand::code`).

use super::GraphState;
use super::around::{self, Around, Spot};
use super::element::{self, Shown};
use egui::{RichText, Ui};
use std::path::PathBuf;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_panel::host::Window;
use vyron_panel::look::Palette;
use vyron_understand::code::{Breaks, Code, Item, Reached, Watch};
use vyron_understand::symbols;

/// How many functions found are listed: a search goes on to say more.
const FOUND: usize = 8;
/// How many rows a list has at most.
const ROWS: usize = 200;
/// How many tests are named in a sentence.
const NAMED: usize = 4;

/// What the side shows of the functions.
#[derive(Default)]
pub struct Functions {
    /// The definitions, and which uses which, once read.
    pub code: Option<Code>,
    /// Those whose name answers the search, the best first.
    found: Vec<usize>,
    /// The one chosen.
    pub chosen: Option<Chosen>,
}

/// A definition chosen.
pub struct Chosen {
    /// Which, in [`Code::items`].
    pub item: usize,
    /// What changing it may break, found once.
    pub breaks: Breaks,
}

/// What a click asks for.
pub enum Asked {
    /// Shows a definition.
    Choose(usize),
    /// Back to the file of the one shown.
    Back,
    /// Opens a file at a line, from 1.
    Open(PathBuf, usize),
    /// Shows a file in the drawing, or opens it when it is not there.
    File(PathBuf),
    /// Shows the definition of this name, near this line of this file.
    Named(PathBuf, String, usize),
    /// Shows the conversation of an agent.
    Agent(u64),
    /// Shows a place in the window of another tool.
    Window(Window),
}

impl Functions {
    /// Whether the search has nothing to show.
    pub fn none_found(&self) -> bool {
        self.code.is_some() && self.found.is_empty()
    }

    /// Looks for the definitions whose name answers, alone or after that of
    /// its type, as the cards write it: `Cart.total`, or `Cart::total`.
    pub fn find(&mut self, name: &str) {
        self.chosen = None;
        self.found.clear();
        let Some(code) = self.code.as_ref().filter(|_| !name.is_empty()) else {
            return;
        };
        let name = name.trim().replace("::", ".");
        let (owner, name) = name.rsplit_once('.').unwrap_or(("", &name));
        let owner = owner.to_lowercase();
        let query = symbols::Query::new(name);
        let owned = |i: &Item| owner.is_empty() || i.owner.to_lowercase().ends_with(&owner);
        let mut found: Vec<(u8, usize)> = code
            .items
            .iter()
            .enumerate()
            .filter(|(_, i)| i.kind != "file" && owned(i))
            .filter_map(|(n, i)| Some((query.rank(&i.name)?, n)))
            .collect();
        found.sort_by_key(|(rank, n)| (*rank, code.items[*n].test, *n));
        self.found = found.into_iter().map(|(_, n)| n).collect();
    }
}

impl GraphState {
    /// Shows a definition, and its file in the drawing.
    pub fn choose(&mut self, item: usize) {
        let Some(code) = &self.functions.code else {
            return;
        };
        let file = &code.files[code.items[item].file];
        let shown = match (self.by_folder, file.parent()) {
            (true, Some(folder)) => folder,
            _ => file,
        };
        if let Some(l) = &self.layout {
            self.selected = l.graph.nodes.iter().position(|n| n.file == shown);
            if let Some(i) = self.selected {
                self.pan = l.pos[i];
                self.fit = false;
            }
        }
        // Outside of any function, there is nothing but its file.
        let breaks = code.breaks(item, &self.known);
        self.functions.chosen =
            (code.items[item].kind != "file").then_some(Chosen { item, breaks });
    }
}

/// The definitions the search found.
pub fn found(ui: &mut Ui, f: &Functions, t: &Strings, colors: &Palette) -> Option<Asked> {
    let code = f.code.as_ref().filter(|_| !f.found.is_empty())?;
    title(ui, fill(t.pg_found, &[&f.found.len()]), colors);
    let mut asked = None;
    for n in f.found.iter().take(FOUND) {
        if row(ui, code, *n, code.items[*n].line, true, None, t) {
            asked = Some(Asked::Choose(*n));
        }
    }
    more(ui, f.found.len(), FOUND, t, colors);
    ui.add_space(10.0);
    ui.separator();
    asked
}

/// The definitions of a file, with how many use each.
pub fn of_file(
    ui: &mut Ui,
    code: &Code,
    file: &std::path::Path,
    t: &Strings,
    colors: &Palette,
) -> Option<Asked> {
    let file = code.files.iter().position(|f| f == file)?;
    let start = code.items.partition_point(|i| i.file < file);
    let end = code.items.partition_point(|i| i.file <= file);
    // The first is the file itself.
    let all = start + 1..end;
    if all.is_empty() {
        return None;
    }
    title(ui, fill(t.pg_code, &[&all.len()]), colors);
    let mut asked = None;
    for n in all.clone().take(ROWS) {
        let used = code.users(n).count();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().interact_size.y = 0.0;
            let name = code.items[n].full_name();
            if ui.link(RichText::new(name).size(12.0)).clicked() {
                asked = Some(Asked::Choose(n));
            }
            if !code.items[n].test {
                let used = fill(t.pg_used_by, &[&used]);
                ui.label(RichText::new(used).size(11.0).color(colors.text_muted));
            }
        });
    }
    more(ui, all.len(), ROWS, t, colors);
    asked
}

/// The tests that try something of a file.
pub fn tests_of_file(
    ui: &mut Ui,
    code: &Code,
    tests: &[Reached],
    t: &Strings,
    colors: &Palette,
) -> Option<Asked> {
    ui.add_space(6.0);
    let sure = tests.iter().filter(|r| r.sure).count();
    let said = fill(t.pg_tests, &[&count(sure, tests.len() - sure)]);
    ui.label(RichText::new(said).color(colors.success).strong());
    if tests.is_empty() {
        ui.label(
            RichText::new(t.pg_no_tests)
                .size(12.0)
                .color(colors.text_muted),
        );
    }
    let mut asked = None;
    for r in tests.iter().take(ROWS) {
        let line = code.items[r.item].line;
        if row(ui, code, r.item, line, r.sure, Some(r.steps), t) {
            asked = Some(Asked::Choose(r.item));
        }
    }
    more(ui, tests.len(), ROWS, t, colors);
    asked
}

/// The definition chosen: what uses it, the tests that try it, what it uses.
pub fn card(
    ui: &mut Ui,
    f: &Functions,
    shown: &mut Shown,
    (around, spot): (&Around, &Spot),
    t: &'static Strings,
    colors: &Palette,
) -> Option<Asked> {
    let (code, chosen) = (f.code.as_ref()?, f.chosen.as_ref()?);
    let item = &code.items[chosen.item];
    let file = &code.files[item.file];
    let mut asked = None;
    ui.label(RichText::new(item.full_name()).strong());
    let kind = if item.test { "test" } else { &item.kind };
    ui.label(
        RichText::new(format!("{kind} · {}:{}", file.display(), item.line))
            .size(11.5)
            .color(colors.text_muted),
    );
    ui.horizontal(|ui| {
        if ui.small_button(t.pg_open).clicked() {
            asked = Some(Asked::Open(file.clone(), item.line));
        }
        if ui.small_button(t.pg_back).clicked() {
            asked = Some(Asked::Back);
        }
    });
    if !item.test {
        if_changed(ui, code, &chosen.breaks, t, colors);
    }
    asked = around::all(ui, around, spot, t, colors).or(asked);
    element::show(ui, shown, t, colors);
    // Each: which, the line that says so, whether it is sure, how far.
    type Rows = Vec<(usize, usize, bool, Option<usize>)>;
    let mut users: Rows = code
        .users(chosen.item)
        .map(|l| (l.from, l.line, l.sure, None))
        .collect();
    let tests: Rows = chosen
        .breaks
        .tests
        .iter()
        .map(|r| (r.item, code.items[r.item].line, r.sure, Some(r.steps)))
        .collect();
    let mut uses: Rows = code
        .uses(chosen.item)
        .iter()
        .map(|l| (l.to, code.items[l.to].line, l.sure, None))
        .collect();
    users.sort_by_key(|r| !r.2);
    uses.sort_by_key(|r| !r.2);
    if [&users, &tests, &uses]
        .iter()
        .any(|l| l.iter().any(|r| !r.2))
    {
        ui.add_space(4.0);
        ui.label(RichText::new(t.pg_doubt).size(11.5).color(colors.warning));
    }
    let lists = [
        (t.pg_used_by, users, colors.info),
        (t.pg_tests, tests, colors.success),
        (t.pg_uses, uses, colors.accent),
    ];
    for (said, list, color) in lists {
        ui.add_space(6.0);
        let sure = list.iter().filter(|r| r.2).count();
        let title = fill(said, &[&count(sure, list.len() - sure)]);
        ui.label(RichText::new(title).color(color).strong());
        if list.is_empty() && said == t.pg_tests && !item.test {
            ui.label(
                RichText::new(t.pg_no_tests)
                    .size(12.0)
                    .color(colors.text_muted),
            );
        }
        for (n, line, sure, steps) in list.iter().take(ROWS) {
            if row(ui, code, *n, *line, *sure, *steps, t) {
                asked = Some(Asked::Choose(*n));
            }
        }
        more(ui, list.len(), ROWS, t, colors);
    }
    asked
}

/// What changing it may break, before it is changed.
fn if_changed(ui: &mut Ui, code: &Code, breaks: &Breaks, t: &Strings, colors: &Palette) {
    ui.add_space(6.0);
    ui.label(RichText::new(t.pg_if_changed).strong());
    let (said, color) = match breaks.watch() {
        Watch::Tested => {
            let sure = breaks.tests.iter().filter(|r| r.sure).count();
            (fill(t.pg_watched, &[&sure]), colors.success)
        }
        Watch::Perhaps => (t.pg_perhaps_watched.to_owned(), colors.warning),
        Watch::Blind => (t.pg_not_watched.to_owned(), colors.error),
        Watch::Alone => (t.pg_alone.to_owned(), colors.text_muted),
    };
    let say =
        |ui: &mut Ui, said: String, color| ui.label(RichText::new(said).size(12.0).color(color));
    say(ui, said, color);
    if breaks.depend > 0 {
        let said = fill(t.pg_depend, &[&breaks.depend, &breaks.files]);
        say(ui, said, colors.text);
    }
    if breaks.may_depend > 0 {
        say(
            ui,
            fill(t.pg_may_depend, &[&breaks.may_depend]),
            colors.text,
        );
    }
    for (tests, said) in [
        (&breaks.failing, t.pg_failing),
        (&breaks.unstable, t.pg_unstable),
    ] {
        let names: Vec<&str> = tests.iter().map(|n| code.items[*n].name.as_str()).collect();
        if let Some((last, _)) = names.split_last() {
            let shown = match names.len() {
                ..=NAMED => names.join(", "),
                n => format!("{}, … {last} ({n})", names[..NAMED - 1].join(", ")),
            };
            say(ui, fill(said, &[&shown]), colors.warning);
        }
    }
}

/// A definition in a list; whether it was clicked.
fn row(
    ui: &mut Ui,
    code: &Code,
    n: usize,
    line: usize,
    sure: bool,
    steps: Option<usize>,
    t: &Strings,
) -> bool {
    let item = &code.items[n];
    let file = &code.files[item.file];
    let short = file.file_name().unwrap_or_default().to_string_lossy();
    let mut said = match item.kind.as_str() {
        "file" => fill(t.pg_outside, &[&short]),
        _ => format!("{} · {short}", item.full_name()),
    };
    if let Some(steps) = steps.filter(|s| *s > 1) {
        said = fill(t.pg_steps, &[&said, &steps]);
    }
    if !sure {
        said.push_str(" ?");
    }
    ui.link(RichText::new(said).size(12.0))
        .on_hover_text(format!("{}:{line}", file.display()))
        .clicked()
}

/// How many are sure, then how many may be others of the same name.
fn count(sure: usize, perhaps: usize) -> String {
    match (sure, perhaps) {
        (_, 0) => sure.to_string(),
        (0, _) => format!("{perhaps} ?"),
        _ => format!("{sure} + {perhaps} ?"),
    }
}

/// The title of a list.
fn title(ui: &mut Ui, said: String, colors: &Palette) {
    ui.add_space(6.0);
    ui.label(RichText::new(said).color(colors.text).strong());
}

/// How many the list leaves out.
fn more(ui: &mut Ui, count: usize, shown: usize, t: &Strings, colors: &Palette) {
    if count > shown {
        let said = fill(t.pg_more, &[&(count - shown)]);
        ui.label(RichText::new(said).size(11.5).color(colors.text_muted));
    }
}
