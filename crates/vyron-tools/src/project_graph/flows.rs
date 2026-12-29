//! The data that go from one part to another, in the page on the parts of
//! the project: each type, the parts that give it, those that use it.

use super::place;
use egui::{Label, RichText, TextEdit, Ui};
use std::path::PathBuf;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_panel::look::Palette;
use vyron_understand::code::{Code, Flow, Side};

/// The most types shown at once: a name is written to find another.
const MOST: usize = 8;
/// The most parts shown on a line, and names in what a line says more.
const SIDES: usize = 6;
/// The place to open: a file, and its line.
type Open = Option<(PathBuf, Option<usize>)>;

/// The types that go from one part to another, those that hold `wanted` in
/// their name or in the one of a part. Gives the place to open.
pub(super) fn flows(
    ui: &mut Ui,
    code: &Code,
    all: &[Flow],
    wanted: &mut String,
    t: &Strings,
    colors: &Palette,
) -> Open {
    let title = fill(t.ar_flows, &[&t.count(all.len())]);
    ui.add(Label::new(RichText::new(title).size(13.5).strong()).truncate());
    let small = |text: String| RichText::new(text).size(12.0).color(colors.text_muted);
    ui.add(Label::new(small(t.ar_flows_why.to_owned())).wrap());
    if all.len() > MOST {
        ui.add_space(4.0);
        let field = TextEdit::singleline(wanted).hint_text(t.ar_flows_find);
        ui.add(field.desired_width(320.0));
    }
    let search = vyron_core::folded(wanted.trim());
    let is_wanted = |flow: &&Flow| {
        let sides = flow.given.iter().chain(&flow.taken).map(|side| &side.part);
        let mut parts = sides.chain([&flow.home]);
        let holds = |text: &str| vyron_core::folded(text).contains(&search);
        search.is_empty()
            || holds(&code.items[flow.item].name)
            || parts.any(|part| holds(&place(part, t)))
    };
    let mut open = None;
    let mut found = 0;
    for flow in all.iter().filter(is_wanted) {
        found += 1;
        if found > MOST {
            continue;
        }
        let one = &code.items[flow.item];
        ui.add_space(6.0);
        ui.push_id(("vyron-flow", flow.item), |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui.link(RichText::new(&one.name).size(13.0)).clicked() {
                    open = Some(place_of(code, flow.item));
                }
                ui.label(small(fill(t.ar_flow_home, &[&place(&flow.home, t)])));
            });
            ui.indent("sides", |ui| {
                for (said, sides) in [(t.ar_given, &flow.given), (t.ar_taken, &flow.taken)] {
                    open = open.take().or(line(ui, code, said, sides, t, colors));
                }
            });
        });
    }
    if found == 0 {
        ui.label(small(t.ar_flows_none.to_owned()));
    }
    if found > MOST {
        ui.add_space(4.0);
        ui.label(small(fill(t.pg_more, &[&t.count(found - MOST)])));
    }
    open
}

/// The parts on one side of a type. Gives the place to open.
fn line(
    ui: &mut Ui,
    code: &Code,
    said: &str,
    sides: &[Side],
    t: &Strings,
    colors: &Palette,
) -> Open {
    if sides.is_empty() {
        return None;
    }
    let small = |text: &str| RichText::new(text).size(12.0);
    let mut open = None;
    ui.horizontal_wrapped(|ui| {
        ui.label(small(said).color(colors.text_muted));
        for side in sides.iter().take(SIDES) {
            let name = format!("{} ({})", place(&side.part, t), t.count(side.items.len()));
            // Who does it there: the first is opened.
            let names = side.items.iter().map(|&n| code.items[n].full_name());
            let more = rest(names.collect(), t);
            if ui.link(small(&name)).on_hover_text(more).clicked() {
                open = side.items.first().map(|&n| place_of(code, n));
            }
        }
        if sides.len() > SIDES {
            let parts = sides[SIDES..].iter().map(|side| place(&side.part, t));
            let parts = parts.collect::<Vec<_>>().join("\n");
            let more = fill(t.pg_more, &[&t.count(sides.len() - SIDES)]);
            let more = ui.label(small(&more).color(colors.text_muted));
            more.on_hover_text(parts);
        }
    });
    open
}

/// These names, one on each line, and how many are left.
fn rest(mut names: Vec<String>, t: &Strings) -> String {
    let left = names.len().saturating_sub(SIDES);
    if left > 0 {
        names.truncate(SIDES);
        names.push(fill(t.pg_more, &[&t.count(left)]));
    }
    names.join("\n")
}

fn place_of(code: &Code, item: usize) -> (PathBuf, Option<usize>) {
    let one = &code.items[item];
    (code.files[one.file].clone(), Some(one.line))
}
