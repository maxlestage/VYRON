//! A question to the model about what Project Graph shows. The model is
//! given the elements around what is looked at, each with a number, and says
//! which ones it speaks of: they are links in the answer's own list.

use super::around::Spot;
use super::functions::Asked;
use super::making::cost;
use super::{GraphState, place};
use crate::security_scanner::{severity_name, title};
use egui::{Frame, Key, Margin, RichText, TextEdit, Ui};
use std::path::{Path, PathBuf};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_panel::ai_job::{AboutFile, AiJob};
use vyron_panel::chrome::icon_button;
use vyron_panel::host::{AnswerView, Host, Window};
use vyron_panel::icons;
use vyron_panel::look::Palette;
use vyron_understand::code::Code;

/// How many elements of a kind the model is given.
const EACH: usize = 20;
/// How many lines of the code looked at it is given.
const LINES: usize = 200;

/// The question being written, and the last one asked.
#[derive(Default)]
pub struct Question {
    /// What is typed.
    pub text: String,
    /// It is to be sent.
    send: bool,
    /// The last one asked, with its answer.
    pub last: Option<Answered>,
}

impl Question {
    /// Sends what is typed.
    #[cfg(test)]
    pub(super) fn ask(&mut self) {
        self.send = true;
    }
}

/// A question asked, and what came of it.
pub struct Answered {
    /// What it is about.
    about: String,
    /// The question.
    question: String,
    /// What the model was given: the number of each is its place, from 1.
    given: Vec<Given>,
    /// The answer.
    pub job: AiJob,
}

/// An element the model was given.
struct Given {
    said: String,
    leads: Leads,
}

/// Where the click on one goes. Not an index: the project may be read again
/// since.
enum Leads {
    File(PathBuf),
    Named(PathBuf, String, usize),
    Line(PathBuf, usize),
    Agent(u64),
    Window(Window),
}

/// What is written for the model, as it is put together.
#[derive(Default)]
struct Letter {
    text: String,
    given: Vec<Given>,
}

impl Letter {
    fn one(&mut self, said: String, more: &str, leads: Leads) {
        self.given.push(Given {
            said: said.clone(),
            leads,
        });
        self.text += &format!("[{}] {said}{more}\n", self.given.len());
    }

    /// Several of a kind, the first ones only: it is told how many it lacks.
    fn several(&mut self, title: &str, all: Vec<(String, &str, Leads)>) {
        if all.is_empty() {
            return;
        }
        let left = all.len().saturating_sub(EACH);
        self.text += &format!("\n{title}:\n");
        for (said, more, leads) in all.into_iter().take(EACH) {
            self.one(said, more, leads);
        }
        if left > 0 {
            self.text += &format!("… and {left} more, not listed\n");
        }
    }
}

impl GraphState {
    /// What is looked at, for its problems and its agents.
    pub(super) fn spot(&self) -> Spot {
        if let (Some(code), Some(chosen)) = (&self.functions.code, &self.functions.chosen) {
            let item = &code.items[chosen.item];
            return Spot::File(code.files[item.file].clone(), Some((item.line, item.end)));
        }
        let node = self
            .layout
            .as_ref()
            .zip(self.selected)
            .map(|(l, i)| l.graph.nodes[i].file.clone());
        match node {
            Some(folder) if self.by_folder => Spot::Folder(folder),
            Some(file) => Spot::File(file, None),
            None => Spot::Project,
        }
    }

    /// Its name, none for the whole project.
    fn looked_at(&self, t: &Strings) -> Option<String> {
        if let (Some(code), Some(chosen)) = (&self.functions.code, &self.functions.chosen) {
            return Some(code.items[chosen.item].full_name());
        }
        match self.spot() {
            Spot::Project => None,
            Spot::Folder(path) => Some(place(&path, t)),
            Spot::File(path, _) => Some(path.file_name().unwrap_or_default().display().to_string()),
        }
    }

    /// What the model is told of what is looked at, and of what is around.
    fn letter(&self, t: &'static Strings) -> Letter {
        let mut letter = Letter::default();
        let spot = self.spot();
        let doubt = |sure: bool| {
            if sure {
                ""
            } else {
                " (not sure: maybe another of the same name)"
            }
        };
        let chosen = self
            .functions
            .code
            .as_ref()
            .zip(self.functions.chosen.as_ref());
        if let Some((code, chosen)) = chosen {
            let item = &code.items[chosen.item];
            letter.text += "The person looks at this:\n";
            let (said, leads) = named(code, chosen.item);
            letter.one(
                said,
                &format!(" ({}, lines {} to {})", item.kind, item.line, item.end),
                leads,
            );
            let of = |(n, sure): (usize, bool)| {
                let (said, leads) = named(code, n);
                (said, doubt(sure), leads)
            };
            let users = code.users(chosen.item).map(|l| of((l.from, l.sure)));
            letter.several("Used by", users.collect());
            let tests = chosen.breaks.tests.iter().map(|r| of((r.item, r.sure)));
            letter.several("Tests that go through it", tests.collect());
            if chosen.breaks.tests.is_empty() && !item.test {
                letter.text += "\nNo test goes through it.\n";
            }
            let uses = code.uses(chosen.item).iter().map(|l| of((l.to, l.sure)));
            letter.several("It uses", uses.collect());
        } else if let Some(layout) = &self.layout {
            let graph = &layout.graph;
            let node = |i: usize| {
                (
                    place(&graph.nodes[i].file, t),
                    "",
                    Leads::File(graph.nodes[i].file.clone()),
                )
            };
            if let Some(s) = self.selected {
                letter.text += if self.by_folder {
                    "The person looks at this folder:\n"
                } else {
                    "The person looks at this file:\n"
                };
                let (said, _, leads) = node(s);
                letter.one(said, &format!(" ({} lines)", graph.nodes[s].lines), leads);
                let to = graph.edges.iter().filter(|e| e.0 == s).map(|e| node(e.1));
                letter.several("It uses", to.collect());
                let from = graph.edges.iter().filter(|e| e.1 == s).map(|e| node(e.0));
                letter.several("Used by", from.collect());
                if let (Some(code), Spot::File(file, _)) = (&self.functions.code, &spot) {
                    let its = code.items.iter().enumerate();
                    let its = its.filter(|(_, i)| i.kind != "file" && code.files[i.file] == *file);
                    let its = its
                        .map(|(n, _)| named(code, n))
                        .map(|(said, leads)| (said, "", leads));
                    letter.several("What is written in it", its.collect());
                    let tests = self.shown.tests.iter().flatten().map(|r| {
                        let (said, leads) = named(code, r.item);
                        (said, doubt(r.sure), leads)
                    });
                    letter.several("Tests that go through it", tests.collect());
                }
            } else {
                letter.text += &format!(
                    "The person looks at the whole project: {} {}, {} links between them.\n",
                    graph.nodes.len(),
                    if self.by_folder { "folders" } else { "files" },
                    graph.edges.len(),
                );
                let mut used = vec![0_usize; graph.nodes.len()];
                for (_, to) in &graph.edges {
                    used[*to] += 1;
                }
                let mut order: Vec<usize> = (0..used.len()).collect();
                order.sort_by_key(|&i| std::cmp::Reverse((used[i], graph.nodes[i].lines)));
                letter.several("The most used first", order.into_iter().map(node).collect());
                let circles = layout.cycles.iter().flatten().map(|&i| node(i));
                letter.several(
                    "In a circle of files that use each other",
                    circles.collect(),
                );
            }
        }
        let problems = self.around.findings(&spot).map(|f| {
            let said = format!(
                "{} ({}) {}:{}",
                title(t, f.rule.id),
                severity_name(f.rule.severity, t),
                f.file.display(),
                f.line + 1
            );
            let more = if f.in_tests { " (in a test)" } else { "" };
            (said, more, Leads::Line(f.file.clone(), f.line + 1))
        });
        letter.several(
            "Security problems a set of rules found there",
            problems.collect(),
        );
        let agents = self
            .around
            .agents(&spot)
            .map(|a| (format!("{}: {}", a.about, a.state), "", Leads::Agent(a.id)));
        letter.several(
            "Agents at work there (what each was asked: how far it is)",
            agents.collect(),
        );
        let slow = self.around.slow(&spot).map(|s| {
            let said = format!(
                "{} ({}:{}): {}",
                s.name,
                s.file.display(),
                s.line,
                cost(s, t)
            );
            (said, "", Leads::Line(s.file.clone(), s.line))
        });
        letter.several("Functions measured there", slow.collect());
        let making = self.around.making.iter().flat_map(|m| m.there(&spot));
        let makers = making.map(|(maker, does)| {
            let mut said = format!("{} ({})", maker.name, maker.said(does, t));
            let out = maker.out();
            if !out.is_empty() {
                said += &format!(", out of which come: {}", out.join(", "));
            }
            (said, "", Leads::Window(maker.window()))
        });
        letter.several(
            "Steps of its workflows and jobs of its CI that build, test or check it",
            makers.collect(),
        );
        letter
    }

    /// Asks what was typed, once it is to be sent.
    pub(super) fn send_question(&mut self, host: &mut dyn Host) {
        if !std::mem::take(&mut self.question.send) {
            return;
        }
        let question = self.question.text.trim().to_owned();
        let Some(root) = self.root.clone().filter(|_| !question.is_empty()) else {
            return;
        };
        let t = host.strings();
        let Letter { text, given } = self.letter(t);
        let about = self.looked_at(t).unwrap_or_else(|| t.pg_whole.to_owned());
        let after = format!("\nThe question: {question}");
        let system = t.pg_ask_system;
        let job = match code_of(&root, &self.spot()) {
            None => host.ask_ai(system, text + &after),
            Some((file, code, first, piece)) => host.ask_ai_about(
                system,
                AboutFile {
                    file,
                    before: format!("{text}\nIts code:\n```\n"),
                    text: code,
                    piece,
                    after: format!("\n```\n{after}"),
                    rewrites: false,
                    numbered: Some(first),
                },
            ),
        };
        self.question.text.clear();
        self.question.last = Some(Answered {
            about,
            question,
            given,
            job,
        });
    }

    /// Goes to a definition as it is now in the project.
    pub(super) fn go_to(&mut self, file: &Path, name: &str, line: usize) {
        let code = self.functions.code.as_ref();
        match code.and_then(|c| c.named_in(file, name, line)) {
            Some(item) => self.choose(item),
            None => {
                self.show_file(file);
            }
        }
    }
}

/// A definition as the model is given it, and where its link leads.
fn named(code: &Code, item: usize) -> (String, Leads) {
    let item = &code.items[item];
    let file = &code.files[item.file];
    if item.kind == "file" {
        return (file.display().to_string(), Leads::File(file.clone()));
    }
    let name = item.full_name();
    (
        format!("{name} {}:{}", file.display(), item.line),
        Leads::Named(file.clone(), name, item.line),
    )
}

/// The lines looked at: the file, its text, the number of the first one, and
/// where they are in the text. None when it is not one file, or not one to
/// read.
fn code_of(root: &Path, spot: &Spot) -> Option<(PathBuf, String, usize, std::ops::Range<usize>)> {
    let Spot::File(file, lines) = spot else {
        return None;
    };
    let path = root.join(file);
    let small = std::fs::metadata(&path).is_ok_and(|m| m.len() <= vyron_understand::code::LARGEST);
    let text = small.then(|| std::fs::read_to_string(&path).ok())??;
    let (first, last) = (*lines).unwrap_or((1, usize::MAX));
    let last = last.min(first.saturating_add(LINES - 1));
    let mut at = 0;
    let (mut start, mut end) = (text.len(), text.len());
    for (n, line) in text.split_inclusive('\n').enumerate() {
        if n + 1 == first {
            start = at;
        }
        at += line.len();
        if n + 1 == last {
            end = at;
            break;
        }
    }
    let piece = start.min(end)..end;
    Some((path, text, first, piece))
}

/// The numbers an answer cites, `[2]` or `[2, 5]`, each once and in order.
/// What is written as code is code: `prices[0]` cites nothing.
fn cited(answer: &str) -> Vec<usize> {
    let mut found = Vec::new();
    let mut fenced = false;
    for line in answer.lines() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
            continue;
        }
        if fenced {
            continue;
        }
        // Every other piece is between backquotes.
        for said in line.split('`').step_by(2) {
            for piece in said.split('[').skip(1) {
                let Some((inside, _)) = piece.split_once(']') else {
                    continue;
                };
                let numbers: Option<Vec<usize>> = inside
                    .split([',', ';'])
                    .map(|n| n.trim().parse().ok())
                    .collect();
                for n in numbers.into_iter().flatten() {
                    if !found.contains(&n) {
                        found.push(n);
                    }
                }
            }
        }
    }
    found
}

/// Where the question is typed.
pub fn field(ui: &mut Ui, g: &mut GraphState, t: &Strings, colors: &Palette) {
    let hint = match g.looked_at(t) {
        Some(name) => fill(t.pg_ask, &[&name]),
        None => t.pg_ask_project.to_owned(),
    };
    let busy = g.question.last.as_ref().is_some_and(|a| !a.job.done);
    ui.horizontal(|ui| {
        let room = (ui.available_width() - 30.0).max(60.0);
        let field = ui.add(
            TextEdit::singleline(&mut g.question.text)
                .id_salt("vyron-graph-question")
                .hint_text(hint)
                .desired_width(room),
        );
        let entered = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        let ready = !busy && !g.question.text.trim().is_empty();
        let send = ui
            .add_enabled_ui(ready, |ui| {
                icon_button(ui, icons::SEND, t.pg_ask_send, 22.0, false, colors)
            })
            .inner;
        g.question.send |= ready && (entered || send.clicked());
    });
}

/// How an answer is drawn: with it, what left for the model.
pub(super) fn view(host: &dyn Host) -> AnswerView {
    host.answer_view()
}

/// The last question, its answer, and the elements it cites.
pub fn answer(
    ui: &mut Ui,
    question: &mut Question,
    view: AnswerView,
    t: &'static Strings,
    colors: &Palette,
) -> Option<Asked> {
    let last = question.last.as_ref()?;
    let (mut asked, mut close) = (None, false);
    let small = |text: String| RichText::new(text).size(12.0);
    Frame::new()
        .stroke(egui::Stroke::new(1.0, colors.border))
        .corner_radius(6.0)
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let row = egui::vec2(ui.available_width(), 20.0);
            let from_right = egui::Layout::right_to_left(egui::Align::Center);
            ui.allocate_ui_with_layout(row, from_right, |ui| {
                close =
                    icon_button(ui, icons::CLOSE, t.pg_ask_close, 20.0, false, colors).clicked();
                let about = small(fill(t.pg_asked, &[&last.about])).color(colors.text_muted);
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add(egui::Label::new(about).truncate());
                });
            });
            ui.add(egui::Label::new(RichText::new(&last.question).strong()).wrap());
            ui.add_space(4.0);
            view(ui, &last.job, t, colors);
            if !last.job.done || last.job.error.is_some() || last.job.answer.is_empty() {
                return;
            }
            let (known, unknown): (Vec<usize>, Vec<usize>) = cited(&last.job.answer)
                .into_iter()
                .partition(|n| (1..=last.given.len()).contains(n));
            ui.add_space(4.0);
            if known.is_empty() {
                let said = small(t.pg_cites_none.to_owned()).color(colors.warning);
                ui.add(egui::Label::new(said).wrap());
            } else {
                let said = fill(t.pg_cited, &[&known.len()]);
                ui.label(RichText::new(said).color(colors.accent).strong());
            }
            for n in known {
                let given = &last.given[n - 1];
                if ui.link(small(format!("[{n}] {}", given.said))).clicked() {
                    asked = Some(match &given.leads {
                        Leads::File(file) => Asked::File(file.clone()),
                        Leads::Named(file, name, line) => {
                            Asked::Named(file.clone(), name.clone(), *line)
                        }
                        Leads::Line(file, line) => Asked::Open(file.clone(), *line),
                        Leads::Agent(id) => Asked::Agent(*id),
                        Leads::Window(to) => Asked::Window(to.clone()),
                    });
                }
            }
            if !unknown.is_empty() {
                let all: Vec<String> = unknown.iter().map(|n| format!("[{n}]")).collect();
                let said = small(fill(t.pg_cites_unknown, &[&all.join(", ")]));
                ui.add(egui::Label::new(said.color(colors.warning)).wrap());
            }
        });
    ui.add_space(8.0);
    if close {
        question.last = None;
    }
    asked
}

#[cfg(test)]
mod tests {
    use super::cited;

    #[test]
    fn only_numbers_in_brackets_out_of_the_code_are_cited() {
        for (answer, numbers) in [
            ("total [1] is used by pay [3], then [1] again", vec![1, 3]),
            ("both [2, 5] and [4;6]", vec![2, 5, 4, 6]),
            ("`a[1]` and a list [x], [ ], [2", vec![]),
            ("```\na[1]\n```\nthen [2]", vec![2]),
            ("[link](http://example.com) [7]", vec![7]),
        ] {
            assert_eq!(cited(answer), numbers, "{answer}");
        }
    }
}
