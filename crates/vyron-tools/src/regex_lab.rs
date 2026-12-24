//! Regex Lab: a regular expression tried on a text as it is written — its
//! matches highlighted, its groups listed, its replacement shown — and
//! explained piece by piece (`vyron_core::regex_lab`).

use egui::text::{LayoutJob, TextFormat};
use egui::{
    Color32, FontId, Frame, Margin, RichText, ScrollArea, TextBuffer, TextEdit, Ui, Widget, vec2,
};
use std::ops::Range;
use std::sync::Arc;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::regex_lab::{self, Flags, Piece, Trial, What};
use vyron_panel::host::Host;
use vyron_panel::look::{Palette, mix};
use vyron_panel::modal::{self, chip};
use vyron_panel::tool::Tool;

/// The most text taken from the open file.
const FROM_FILE: usize = 64 * 1024;

/// The tab on the right.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    /// The matches and their groups.
    #[default]
    Matches,
    /// The pattern, piece by piece.
    Explain,
    /// The pattern written in code.
    Code,
}

/// What the pattern gave, for the text it was tried on.
#[derive(Debug, Clone)]
struct Done {
    key: (String, Flags, String, String),
    trial: Result<Trial, String>,
    pieces: Result<Vec<Piece>, String>,
}

/// The Regex Lab window.
#[derive(Default)]
pub struct RegexLabState {
    /// Whether it is open.
    pub open: bool,
    /// The regular expression.
    pub pattern: String,
    /// Its flags.
    pub flags: Flags,
    /// The text it is tried on.
    pub text: String,
    /// The replacement; nothing is replaced when it is empty.
    pub replace: String,
    /// The tab on the right.
    pub tab: Tab,
    /// The match chosen in the list.
    pub selected: Option<usize>,
    /// The field of the pattern takes the keyboard at the next frame.
    pub focus: bool,
    done: Option<Done>,
}

impl RegexLabState {
    /// Tries the pattern again if it, its flags, the text or the
    /// replacement changed.
    pub fn refresh(&mut self) {
        let key = (
            self.pattern.clone(),
            self.flags,
            self.text.clone(),
            self.replace.clone(),
        );
        if self.done.as_ref().is_some_and(|d| d.key == key) {
            return;
        }
        let replace = (!self.replace.is_empty()).then_some(self.replace.as_str());
        let trial = regex_lab::trial(&self.pattern, self.flags, &self.text, replace);
        let pieces = if self.pattern.is_empty() {
            Ok(Vec::new())
        } else {
            regex_lab::explain(&self.pattern, self.flags.verbose)
        };
        if self
            .done
            .as_ref()
            .is_none_or(|d| d.key.0 != key.0 || d.key.2 != key.2)
        {
            self.selected = None;
        }
        self.done = Some(Done { key, trial, pieces });
    }

    /// What the pattern gave: its matches, or why it is not a pattern.
    pub fn trial(&self) -> Option<&Result<Trial, String>> {
        self.done.as_ref().map(|d| &d.trial)
    }

    /// The pattern as the search bar takes it: its flags written in it,
    /// but for the case, which the bar has its own button for.
    fn for_find(&self) -> String {
        let f = Flags {
            ignore_case: false,
            ..self.flags
        };
        let letters = f.letters();
        if letters.is_empty() {
            self.pattern.clone()
        } else {
            format!("(?{letters}){}", self.pattern)
        }
    }
}

impl RegexLabState {
    /// Opens Regex Lab, with the selection — or else the open file — as
    /// the text to try the pattern on.
    fn show_regex_lab(&mut self, host: &mut dyn Host) {
        let selected = host.selected_text();
        let file = host.document_text().map(|text| {
            let mut end = text.len().min(FROM_FILE);
            while !text.is_char_boundary(end) {
                end -= 1;
            }
            text[..end].to_owned()
        });
        let lab = &mut *self;
        if let Some(s) = selected {
            lab.text = s;
        } else if lab.text.is_empty()
            && let Some(f) = file
        {
            lab.text = f;
        }
        lab.open = true;
        lab.focus = true;
        lab.refresh();
    }

    /// Puts the pattern in the search bar of the file, and closes the lab.
    fn regex_lab_to_find(&mut self, host: &mut dyn Host) {
        let query = self.for_find();
        let case_sensitive = !self.flags.ignore_case;
        self.open = false;
        host.find_in_file(query, true, case_sensitive);
    }
}

impl Tool for RegexLabState {
    fn is_open(&self) -> bool {
        self.open
    }

    fn show(&mut self, host: &mut dyn Host) {
        self.show_regex_lab(host);
    }

    fn leave(&mut self, _host: &mut dyn Host, _left: &std::path::Path) {
        // It is tied to no project.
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

/// A position in bytes as a line and a column, from 1.
fn line_column(text: &str, at: usize) -> (usize, usize) {
    let before = &text[..at.min(text.len())];
    let line = before.matches('\n').count() + 1;
    let column = before.rsplit('\n').next().unwrap_or("").chars().count() + 1;
    (line, column)
}

/// What a piece of the pattern does, in words.
fn words(what: &What, flags: Flags, t: &Strings) -> String {
    let perl = |kind: char, not: bool| match (kind, not) {
        ('d', false) => t.rx_w_digit,
        ('d', true) => t.rx_w_not_digit,
        ('s', false) => t.rx_w_space,
        ('s', true) => t.rx_w_not_space,
        (_, false) => t.rx_w_word,
        (_, true) => t.rx_w_not_word,
    };
    match what {
        What::Text(s) => fill(t.rx_w_text, &[&blank(s)]),
        What::Any if flags.dot_all => t.rx_w_any_all.into(),
        What::Any => t.rx_w_any.into(),
        What::Start { line } if *line && flags.multi_line => t.rx_w_start_line.into(),
        What::Start { .. } => t.rx_w_start_text.into(),
        What::End { line } if *line && flags.multi_line => t.rx_w_end_line.into(),
        What::End { .. } => t.rx_w_end_text.into(),
        What::WordEdge { not: false } => t.rx_w_word_edge.into(),
        What::WordEdge { not: true } => t.rx_w_not_word_edge.into(),
        What::Perl { kind, not } => perl(*kind, *not).into(),
        What::Unicode { name, not: false } => fill(t.rx_w_unicode, &[name]),
        What::Unicode { name, not: true } => fill(t.rx_w_not_unicode, &[name]),
        What::OneOf { items, not } => fill(
            if *not { t.rx_w_none_of } else { t.rx_w_one_of },
            &[&items.join("  ")],
        ),
        What::Repeat { min, max, lazy } => {
            let base = match (min, max) {
                (0, Some(1)) => t.rx_w_optional.into(),
                (0, None) => t.rx_w_any_times.into(),
                (1, None) => t.rx_w_one_or_more.into(),
                (n, None) => fill(t.rx_w_at_least, &[n]),
                (a, Some(b)) if a == b => fill(t.rx_w_exactly, &[a]),
                (a, Some(b)) => fill(t.rx_w_between, &[a, b]),
            };
            if *lazy {
                format!("{base} {}", t.rx_w_lazy)
            } else {
                base
            }
        }
        What::Capture { index, name: None } => fill(t.rx_w_capture, &[index]),
        What::Capture {
            index,
            name: Some(n),
        } => fill(t.rx_w_named, &[index, n]),
        What::Group => t.rx_w_group.into(),
        What::Either(n) => fill(t.rx_w_either, &[n]),
        What::SetFlags(f) => fill(t.rx_w_flags, &[f]),
        What::Empty => t.rx_w_empty.into(),
    }
}

/// The text, with its matches on a tinted background: one tint, then the
/// other, so that two matches side by side are told apart; the chosen one
/// stronger.
fn highlighted(
    text: &str,
    ranges: &[Range<usize>],
    selected: Option<usize>,
    colors: &Palette,
) -> LayoutJob {
    let font = FontId::monospace(13.0);
    let plain = TextFormat {
        font_id: font.clone(),
        color: colors.text,
        ..TextFormat::default()
    };
    let mut job = LayoutJob::default();
    let mut at = 0;
    for (i, r) in ranges.iter().enumerate() {
        if r.start < at || r.end > text.len() {
            continue;
        }
        job.append(&text[at..r.start], 0.0, plain.clone());
        let tint = if Some(i) == selected {
            0.55
        } else if i % 2 == 0 {
            0.28
        } else {
            0.18
        };
        // An empty match is still seen: a thin mark where it is.
        let shown = if r.is_empty() {
            "\u{200B}"
        } else {
            &text[r.clone()]
        };
        job.append(
            shown,
            0.0,
            TextFormat {
                background: mix(colors.surface, colors.accent, tint),
                color: colors.text,
                ..plain.clone()
            },
        );
        at = r.end;
    }
    job.append(&text[at..], 0.0, plain);
    job
}

/// Shows Regex Lab, if it is open.
fn window(
    me: &mut RegexLabState,
    host: &mut dyn Host,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) -> bool {
    if !me.open {
        return false;
    }
    let mut closed = false;
    me.refresh();
    let subtitle = match me.trial() {
        Some(Ok(_)) if me.pattern.is_empty() => String::new(),
        Some(Ok(trial)) => {
            let count = match trial.found.len() {
                0 => t.rx_none.to_owned(),
                1 => t.rx_match_one.to_owned(),
                n => fill(t.rx_matches, &[&n]),
            };
            if trial.cut {
                format!("{count} · {}", fill(t.rx_cut, &[&regex_lab::MOST]))
            } else {
                count
            }
        }
        _ => String::new(),
    };
    let mut to_find = false;
    let state = &mut *me;
    let header = modal::show(
        ctx,
        "vyron-regex-lab",
        t,
        colors,
        (vyron_panel::icons::REGEX, t.rx_title, &subtitle),
        (1040.0, 680.0),
        None,
        |ui| {
            top(ui, state, t, colors);
            ui.add_space(6.0);
            let height = ui.available_height() - 30.0;
            let width = ui.available_width();
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(
                    vec2(width * 0.55, height),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| left(ui, state, t, colors),
                );
                ui.separator();
                ui.allocate_ui_with_layout(
                    vec2(ui.available_width(), height),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| right(ui, state, t, colors),
                );
            });
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(t.rx_syntax)
                        .size(11.0)
                        .color(colors.text_muted),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let ok = !state.pattern.is_empty() && state.trial().is_some_and(|r| r.is_ok());
                    if ui
                        .add_enabled(
                            ok,
                            egui::Button::new(format!(
                                "{}  {}",
                                vyron_panel::icons::SEARCH,
                                t.rx_use_find
                            )),
                        )
                        .clicked()
                    {
                        to_find = true;
                    }
                });
            });
        },
    );
    if header.close {
        me.open = false;
        closed = true;
    }
    if to_find {
        me.regex_lab_to_find(host);
    }
    closed
}

/// The pattern and its flags; its error, if it is not one.
fn top(ui: &mut Ui, state: &mut RegexLabState, t: &Strings, colors: &Palette) {
    ui.horizontal(|ui| {
        let flags_w = 4.0 * 30.0;
        let field = TextEdit::singleline(&mut state.pattern)
            .font(FontId::monospace(15.0))
            .hint_text(t.rx_pattern)
            .desired_width(ui.available_width() - flags_w - 12.0)
            .margin(Margin::symmetric(8, 6))
            .ui(ui);
        if std::mem::take(&mut state.focus) {
            field.request_focus();
        }
        for (on, letter, tip) in [
            (&mut state.flags.ignore_case, "i", t.rx_flag_i),
            (&mut state.flags.multi_line, "m", t.rx_flag_m),
            (&mut state.flags.dot_all, "s", t.rx_flag_s),
            (&mut state.flags.verbose, "x", t.rx_flag_x),
        ] {
            ui.toggle_value(on, RichText::new(letter).monospace().size(14.0))
                .on_hover_text(tip);
        }
    });
    if let Some(Err(e)) = state.trial() {
        Frame::new()
            .fill(mix(colors.surface, colors.error, 0.12))
            .corner_radius(6)
            .inner_margin(Margin::symmetric(8, 4))
            .show(ui, |ui| {
                ui.label(RichText::new(e).monospace().size(12.0).color(colors.error));
            });
    }
}

/// The text with its matches, the replacement and what it gives.
fn left(ui: &mut Ui, state: &mut RegexLabState, t: &Strings, colors: &Palette) {
    ui.label(RichText::new(t.rx_text).size(12.0).color(colors.text_muted));
    let (known, ranges): (String, Vec<Range<usize>>) = match &state.done {
        Some(Done {
            key, trial: Ok(tr), ..
        }) => (
            key.2.clone(),
            tr.found.iter().map(|f| f.start..f.end).collect(),
        ),
        _ => (String::new(), Vec::new()),
    };
    let (pattern, flags, selected) = (state.pattern.clone(), state.flags, state.selected);
    let colors_l = *colors;
    let mut layouter = move |ui: &Ui, buf: &dyn TextBuffer, wrap: f32| -> Arc<egui::Galley> {
        let text = buf.as_str();
        // Typed this frame: tried again here, so that the highlight
        // follows the text without waiting for the next frame.
        let ranges = if text == known {
            ranges.clone()
        } else {
            regex_lab::trial(&pattern, flags, text, None)
                .map(|tr| tr.found.iter().map(|f| f.start..f.end).collect())
                .unwrap_or_default()
        };
        let mut job = highlighted(text, &ranges, selected, &colors_l);
        job.wrap.max_width = wrap;
        ui.fonts_mut(|f| f.layout_job(job))
    };
    let has_replace = !state.replace.is_empty();
    let text_h = if has_replace {
        ui.available_height() * 0.55
    } else {
        ui.available_height() - 44.0
    };
    Frame::new()
        .fill(colors.background)
        .corner_radius(8)
        .inner_margin(Margin::same(6))
        .show(ui, |ui| {
            ScrollArea::vertical()
                .id_salt("rx-text")
                .max_height(text_h)
                .min_scrolled_height(text_h)
                .show(ui, |ui| {
                    TextEdit::multiline(&mut state.text)
                        .hint_text(t.rx_text_hint)
                        .desired_width(f32::INFINITY)
                        .desired_rows(12)
                        .min_size(vec2(0.0, text_h))
                        .frame(Frame::NONE)
                        .layouter(&mut layouter)
                        .ui(ui);
                });
        });
    ui.add_space(6.0);
    TextEdit::singleline(&mut state.replace)
        .font(FontId::monospace(13.0))
        .hint_text(t.rx_replace)
        .desired_width(f32::INFINITY)
        .margin(Margin::symmetric(8, 5))
        .ui(ui);
    if let Some(Done {
        trial: Ok(Trial {
            replaced: Some(r), ..
        }),
        ..
    }) = &state.done
    {
        ui.add_space(4.0);
        ui.label(
            RichText::new(t.rx_result)
                .size(12.0)
                .color(colors.text_muted),
        );
        Frame::new()
            .fill(colors.background)
            .corner_radius(8)
            .inner_margin(Margin::same(6))
            .show(ui, |ui| {
                ScrollArea::vertical()
                    .id_salt("rx-replaced")
                    .max_height(ui.available_height() - 8.0)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new(r).monospace().size(13.0));
                    });
            });
    }
}

/// The tabs: the matches, the explanation, the code.
fn right(ui: &mut Ui, state: &mut RegexLabState, t: &Strings, colors: &Palette) {
    ui.horizontal(|ui| {
        for (tab, label) in [
            (Tab::Matches, t.rx_tab_matches),
            (Tab::Explain, t.rx_tab_explain),
            (Tab::Code, t.rx_tab_code),
        ] {
            if ui.selectable_label(state.tab == tab, label).clicked() {
                state.tab = tab;
            }
        }
    });
    ui.add_space(4.0);
    if state.pattern.is_empty() {
        ui.label(RichText::new(t.rx_empty).color(colors.text_muted));
        return;
    }
    let Some(done) = state.done.clone() else {
        return;
    };
    ScrollArea::vertical()
        .id_salt("rx-right")
        .auto_shrink([false, false])
        .show(ui, |ui| match state.tab {
            Tab::Matches => matches(ui, state, &done, t, colors),
            Tab::Explain => explain(ui, state.flags, &done, t, colors),
            Tab::Code => code(ui, state, t, colors),
        });
}

fn matches(ui: &mut Ui, state: &mut RegexLabState, done: &Done, t: &Strings, colors: &Palette) {
    let Ok(trial) = &done.trial else {
        return;
    };
    for (i, m) in trial.found.iter().enumerate() {
        let (line, column) = line_column(&done.key.2, m.start);
        let chosen = state.selected == Some(i);
        let response = Frame::new()
            .fill(if chosen {
                mix(colors.surface, colors.accent, 0.14)
            } else {
                Color32::TRANSPARENT
            })
            .corner_radius(6)
            .inner_margin(Margin::symmetric(6, 3))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("#{}", i + 1)).color(colors.text_muted));
                    chip(ui, &shown(&m.text), colors.accent, colors);
                    ui.label(
                        RichText::new(fill(t.rx_at, &[&line, &column]))
                            .size(11.0)
                            .color(colors.text_muted),
                    );
                });
                for g in &m.groups {
                    ui.horizontal(|ui| {
                        ui.add_space(18.0);
                        let name = match &g.name {
                            Some(n) => format!("{} «{n}»", fill(t.rx_group, &[&g.index])),
                            None => fill(t.rx_group, &[&g.index]),
                        };
                        ui.label(RichText::new(name).size(12.0).color(colors.text_muted));
                        match &g.found {
                            Some((_, _, s)) => {
                                chip(ui, &shown(s), colors.success, colors);
                            }
                            None => {
                                ui.label(
                                    RichText::new(t.rx_unmatched)
                                        .italics()
                                        .size(12.0)
                                        .color(colors.text_muted),
                                );
                            }
                        }
                    });
                }
            })
            .response
            .interact(egui::Sense::click());
        if response.clicked() {
            state.selected = (!chosen).then_some(i);
        }
    }
}

/// Spaces alone, seen: `␣`; nothing at all: `∅`.
fn blank(s: &str) -> String {
    if s.is_empty() {
        "∅".into()
    } else if s.trim().is_empty() {
        s.replace(' ', "␣").replace('\t', "⇥").replace('\n', "⏎")
    } else {
        s.to_owned()
    }
}

/// A match as it can be read: its line breaks and tabs shown, an empty
/// one as ∅.
fn shown(s: &str) -> String {
    if s.is_empty() {
        return "∅".into();
    }
    s.replace('\n', "⏎").replace('\t', "⇥")
}

fn explain(ui: &mut Ui, flags: Flags, done: &Done, t: &Strings, colors: &Palette) {
    let Ok(pieces) = &done.pieces else {
        return;
    };
    for p in pieces {
        ui.horizontal_wrapped(|ui| {
            ui.add_space(p.depth as f32 * 18.0);
            chip(ui, &blank(&p.source), colors.accent, colors);
            ui.label(words(&p.what, flags, t));
        });
    }
}

fn code(ui: &mut Ui, state: &RegexLabState, t: &Strings, colors: &Palette) {
    for (language, snippet) in regex_lab::snippets(&state.pattern, state.flags) {
        ui.horizontal(|ui| {
            ui.label(RichText::new(language).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if !snippet.is_empty()
                    && ui
                        .small_button(format!("{}  {}", vyron_panel::icons::COPY, t.rx_copy))
                        .clicked()
                {
                    ui.ctx().copy_text(snippet.clone());
                }
            });
        });
        if snippet.is_empty() {
            // Only JavaScript may have none.
            let part = regex_lab::javascript(&state.pattern, state.flags).err();
            let why = fill(t.rx_no_js, &[&part.unwrap_or_default()]);
            ui.label(RichText::new(why).color(colors.warning));
            ui.add_space(8.0);
            continue;
        }
        Frame::new()
            .fill(colors.background)
            .corner_radius(6)
            .inner_margin(Margin::symmetric(8, 6))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add(egui::Label::new(RichText::new(&snippet).monospace().size(13.0)).wrap());
            });
        ui.add_space(8.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::Stage;
    use vyron_core::Language;
    use vyron_panel::fake::Fake;

    /// Regex Lab opened on a file of these lines.
    fn lab(text: &str) -> Stage<RegexLabState> {
        let document = ("notes.txt".to_owned(), None::<Language>, text.to_owned());
        Stage::open(Fake {
            document: Some(document),
            ..Fake::default()
        })
    }

    #[test]
    fn a_pattern_typed_shows_its_matches_its_groups_and_the_text_replaced() {
        let mut stage = lab("Nora 2024-01-15\nTeam 2026-12-06\n");
        stage.write("Regular expression…", r"(?P<year>\d{4})-(\d\d)(x)?");
        stage.assert_shows(&["2 matches", "2024-01", "2026-12"]);
        stage.assert_shows(&["line 1, column 6", "line 2, column 6"]);
        stage.assert_shows(&["Group 1 «year»", "Group 2", "took no part"]);
        let texts = stage.texts();
        for group in ["2024", "01", "2026", "12"] {
            assert!(texts.iter().any(|text| text == group), "{group}: {texts:?}");
        }
        stage.write("Replacement: $1, ${name}…", "$2/${year}");
        stage.assert_shows(&["Nora 01/2024-15\nTeam 12/2026-06\n"]);
        stage.click("Explanation");
        stage.assert_shows(&["capture group 1 “year”:", "exactly 4 times:", "a digit"]);
        stage.assert_shows(&["optional:", "the text “x”"]);
    }

    #[test]
    fn a_flag_changes_what_matches_and_a_broken_pattern_says_why() {
        let mut stage = lab("Nora\nteam\nTEAM\n");
        stage.write("Regular expression…", "^team");
        stage.assert_shows(&["No match"]);
        stage.click("m");
        stage.assert_shows(&["1 match", "line 2, column 1"]);
        stage.click("i");
        stage.assert_shows(&["2 matches", "line 3, column 1"]);
        stage.click("Code");
        stage.assert_shows(&[
            r#"Regex::new(r"(?im)^team")"#,
            "/^team/gim",
            r#"re.compile(r"^team", re.I | re.M)"#,
        ]);
        stage.write("^team", "(team");
        stage.assert_shows(&["unclosed group"]);
        stage.assert_hides(&["2 matches"]);
        // Not a pattern: it is not taken to the search of the file.
        stage.click("Find in the File");
        assert!(stage.view().open);
        stage.write("(team", "(team)");
        stage.click("Find in the File");
        assert!(!stage.view().open);
    }

    #[test]
    fn the_code_says_what_javascript_cannot_say() {
        let mut stage = lab("");
        stage.write("Regular expression…", r"(?P<year>\d{4}) # a year");
        stage.click("x");
        stage.click("Code");
        stage.assert_shows(&[r"/(?<year>\d{4})/g", "JavaScript"]);
        stage.write(r"(?P<year>\d{4}) # a year", "[a-z&&[^aeiou]]+");
        stage.assert_shows(&[
            r#"Regex::new(r"(?x)[a-z&&[^aeiou]]+")"#,
            "VYRON knows no equivalent for a-z&&[^aeiou]",
        ]);
        stage.assert_hides(&["/[a-z"]);
    }
}
