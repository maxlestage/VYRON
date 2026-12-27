//! What the person is told of a copy the agent worked in: how it was made,
//! and, at the end, what does not come back from it. The same for the agent
//! of VYRON and for those that are programs of their own.

use crate::agent::fold;
use egui::{Color32, Label, RichText, ScrollArea, Ui};
use vyron_agent::aside::{Back, Left, Problem, Why};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_panel::icons;
use vyron_panel::look::Palette;

/// The most names told in one text.
const LINES: usize = 50;
/// The height given to a list.
const TALL: f32 = 220.0;

/// The copy a mission of VYRON's agent works in.
#[derive(Debug, Default)]
pub struct InCopy {
    /// How many files it holds, and what it lacks; none while it is made.
    pub made: Option<(usize, Vec<Left>)>,
    /// The files the agent changed there, by their paths in the project.
    pub changed: Vec<String>,
    /// What is told of it once the mission is over.
    pub back: Back,
    /// What it lacks is shown.
    lacks_open: bool,
    /// What stayed in it is shown.
    stayed_open: bool,
}

impl InCopy {
    /// How it was made, above the steps.
    pub(crate) fn top(&mut self, ui: &mut Ui, index: usize, t: &Strings, colors: &Palette) {
        if let Some((files, left)) = &self.made {
            made(
                ui,
                *files,
                left,
                &mut self.lacks_open,
                index,
                t,
                colors.text_muted,
            );
        }
    }

    /// Before the changes to review.
    pub(crate) fn above(&self, ui: &mut Ui, index: usize, t: &Strings, colors: &Palette) {
        lost(ui, &self.back, t, colors);
        told(ui, &self.back, index, t, colors);
    }

    /// After them.
    pub(crate) fn below(&mut self, ui: &mut Ui, index: usize, t: &Strings, colors: &Palette) {
        stayed(
            ui,
            &self.back.left,
            &mut self.stayed_open,
            index,
            t,
            colors.text_muted,
        );
    }
}

fn small(ui: &mut Ui, text: impl Into<String>, color: Color32) {
    ui.add(Label::new(RichText::new(text).size(12.0).color(color)).wrap());
}

fn warn(ui: &mut Ui, text: String, colors: &Palette) {
    small(ui, format!("{}  {text}", icons::WARNING), colors.warning);
}

/// How many files were copied, and what stayed out, once opened.
pub(crate) fn made(
    ui: &mut Ui,
    files: usize,
    left: &[Left],
    open: &mut bool,
    index: usize,
    t: &Strings,
    muted: Color32,
) {
    small(ui, fill(t.xa_copied, &[&files]), muted);
    if !left.is_empty() {
        let title = fill(t.xa_not_copied, &[&left.len()]);
        fold(ui, open, &title, muted, false);
        if *open {
            left_out(ui, ("vyron-xa-left", index), left, t, muted);
        }
    }
}

/// The copy could not be compared: said first of all, what is not shown
/// under it is lost.
pub(crate) fn lost(ui: &mut Ui, back: &Back, t: &Strings, colors: &Palette) {
    if let Some(problem) = &back.problem {
        let why = match problem {
            Problem::Disk(why) => t.plain(why),
            _ => t.xa_copy_gone.to_owned(),
        };
        warn(ui, fill(t.xa_not_compared, &[&why]), colors);
    }
}

/// Why the project could not be copied.
pub(crate) fn no_copy(problem: &Problem, t: &Strings) -> String {
    match problem {
        Problem::TooManyFiles => t.xa_no_copy[0].to_owned(),
        Problem::TooLarge => t.xa_no_copy[1].to_owned(),
        Problem::Gone | Problem::Cancelled => t.xa_no_copy[2].to_owned(),
        Problem::Disk(why) => fill(t.xa_no_copy[3], &[&t.plain(why)]),
    }
}

/// What the changes to review do not show.
pub(crate) fn told(ui: &mut Ui, back: &Back, index: usize, t: &Strings, colors: &Palette) {
    // Told apart: the project did not change there.
    let clashes: Vec<String> = (back.clashes.iter())
        .filter(|path| !back.online.contains(path))
        .cloned()
        .collect();
    for (part, text, files, color) in [
        ("clashes", t.xa_clashes, &clashes, colors.text),
        ("online", t.xa_online, &back.online, colors.warning),
        ("outside", t.mission_outside, &back.outside, colors.warning),
        ("taken", t.team_taken, &back.taken, colors.warning),
        ("meanwhile", t.xa_meanwhile, &back.meanwhile, colors.warning),
    ] {
        if !files.is_empty() {
            named(ui, (part, index), text, files, color);
        }
    }
    if back.meanwhile_cut {
        small(ui, t.xa_meanwhile_cut, colors.text_muted);
    }
    if back.cut {
        warn(ui, t.xa_cut.to_owned(), colors);
    }
}

/// Whether there is nothing to tell.
pub(crate) fn is_silent(back: &Back) -> bool {
    *back == Back::default()
}

/// The files that stayed in the copy, once opened.
pub(crate) fn stayed(
    ui: &mut Ui,
    left: &[Left],
    open: &mut bool,
    index: usize,
    t: &Strings,
    muted: Color32,
) {
    if left.is_empty() {
        return;
    }
    let title = fill(t.xa_stayed, &[&left.len()]);
    fold(ui, open, &title, muted, false);
    if *open {
        left_out(ui, ("vyron-xa-stayed", index), left, t, muted);
    }
}

/// A text that names files: there may be thousands.
fn named(ui: &mut Ui, salt: (&str, usize), text: &str, files: &[String], color: Color32) {
    let names = if files.len() > LINES {
        // Too many for one text: a line each, and only those on screen.
        files.len().to_string()
    } else {
        files.join(", ")
    };
    small(ui, fill(text, &[&names]), color);
    if files.len() > LINES {
        ScrollArea::vertical()
            .id_salt(("vyron-xa-named", salt))
            .max_height(TALL)
            .auto_shrink([false, true])
            .show_rows(ui, 14.0, files.len(), |ui, rows| {
                for file in &files[rows] {
                    let label = RichText::new(file.as_str()).size(11.5).color(color);
                    ui.add(Label::new(label).truncate())
                        .on_hover_text(file.as_str());
                }
            });
    }
}

/// Why a file is not in the copy, or does not come back from it.
pub fn why_text(why: Why, t: &Strings) -> &'static str {
    let place = match why {
        Why::Private => 0,
        Why::Ignored => 1,
        Why::Excluded => 2,
        Why::Link => 3,
        Why::TooLarge => 4,
        Why::Name => 5,
        Why::Git => 6,
        Why::NotAFile => 7,
        Why::Unreadable => 8,
        Why::Moved => 9,
        Why::Built => 10,
    };
    t.xa_whys[place]
}

/// The files that stayed on their side, one a line, each with why. There may
/// be thousands: only those on screen are laid out.
fn left_out(ui: &mut Ui, salt: impl egui::AsIdSalt, left: &[Left], t: &Strings, muted: Color32) {
    ScrollArea::vertical()
        .id_salt(salt)
        .max_height(TALL)
        .min_scrolled_height(TALL)
        .auto_shrink([false, true])
        .show_rows(ui, 14.0, left.len(), |ui, rows| {
            for item in &left[rows] {
                let text = format!("{} · {}", item.path, why_text(item.why, t));
                let label = RichText::new(text.as_str()).size(11.5).color(muted);
                ui.add(Label::new(label).truncate()).on_hover_text(text);
            }
        });
}
