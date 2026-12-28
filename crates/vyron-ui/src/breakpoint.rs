//! When a breakpoint stops the program: the card that asks it, and what VYRON
//! judges itself when the debugger of the language cannot.

use crate::debug::{Card, Judged, Mark, Pending, Run, Voice, When};
use crate::look::Palette;
use crate::workbench::Workbench;
use egui::{FontId, Id, Key, RichText, TextEdit, Ui};
use std::path::{Path, PathBuf};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_dap::adapters::Kind;
use vyron_dap::points::{self, Point};
use vyron_dap::{Value, json};
use vyron_editor_view::lsp::popup_frame;

/// A breakpoint, for the debugger.
fn point(mark: &Mark) -> Point<'_> {
    Point {
        line: mark.line,
        condition: &mark.when.condition,
        hits: mark.when.hits,
        says: &mark.when.says,
    }
}

/// What `setBreakpoints` says of a breakpoint.
pub(crate) fn asked(mark: &Mark, kind: Kind, capabilities: &Value) -> Value {
    point(mark).asked(kind, capabilities)
}

/// Whether VYRON judges it, for the debugger of the session.
fn is_ours(run: &Run, mark: &Mark) -> bool {
    let kind = run.kind();
    kind.is_some_and(|kind| point(mark).is_ours(kind, &run.capabilities))
}

impl Workbench {
    /// Asks when the breakpoint of the line of the caret stops.
    pub(crate) fn edit_breakpoint(&mut self) {
        let at = self.language.caret_anchor;
        if let Some(doc) = self.active_document_mut() {
            let (line, _) = doc.buffer.caret_position();
            doc.breakpoints.asked = Some((line, at));
        }
    }

    /// Opens the card a right click or a command asked for.
    fn open_breakpoint_card(&mut self) {
        let Some(doc) = self.active_document_mut() else {
            return;
        };
        let Some((line, at)) = doc.breakpoints.asked.take() else {
            return;
        };
        let Some(path) = doc.path.clone() else {
            return;
        };
        let mark = doc.breakpoints.marks.iter().find(|m| m.line == line);
        let when = mark.map(|m| m.when.clone()).unwrap_or_default();
        let hits = (when.hits > 1).then(|| when.hits.to_string());
        self.running.debug.card = Some(Card {
            path,
            line,
            at,
            typed: [when.condition, hits.unwrap_or_default(), when.says],
            focus: true,
        });
    }

    /// The program stopped at a breakpoint that the debugger left to VYRON:
    /// whether it is one of them is asked first. Whether it was so.
    pub(crate) fn judges(&mut self, reason: &str, thread: i64, stop: &Value) -> bool {
        if reason != "breakpoint" {
            return false;
        }
        let Some(run) = self.running.debug.run.as_ref() else {
            return false;
        };
        let ours = |mark: &Mark| is_ours(run, mark);
        let open = self.docs.iter().flat_map(|d| &d.breakpoints.marks);
        let closed = self.running.debug.closed.values().flatten();
        if !open.chain(closed).any(ours) {
            return false;
        }
        if let Some(run) = self.running.debug.run.as_mut() {
            run.ask(
                "stackTrace",
                json!({ "threadId": thread, "startFrame": 0, "levels": 1 }),
                Pending::Judge(stop.clone()),
            );
        }
        true
    }

    /// The breakpoint of a line, when VYRON judges it.
    fn ours_at(&self, path: &Path, line: usize) -> Option<Mark> {
        let run = self.running.debug.run.as_ref()?;
        let open = self.docs.iter().find(|d| d.is_file(path));
        let marks = match open {
            Some(doc) => &doc.breakpoints.marks,
            None => self.running.debug.closed.get(path)?,
        };
        let mark = marks.iter().find(|m| m.line == line)?;
        is_ours(run, mark).then(|| mark.clone())
    }

    /// Where the program stopped is known.
    pub(crate) fn judge(&mut self, stop: Value, body: &Value) {
        let frame = &body["stackFrames"][0];
        let line = frame["line"].as_u64().unwrap_or(0).saturating_sub(1) as usize;
        let path = frame["source"]["path"].as_str().map(as_open);
        let mark = path.and_then(|path| Some((self.ours_at(&path, line)?, path)));
        let Some((mark, path)) = mark else {
            self.debug_stopped(stop);
            return;
        };
        let judged = Judged {
            stop,
            mark,
            path,
            frame: frame["id"].as_i64().unwrap_or(0),
        };
        if judged.mark.when.condition.is_empty() {
            self.condition_known(judged, true);
        } else {
            let condition = judged.mark.when.condition.clone();
            self.ask_there(condition, judged.frame, Pending::Condition(judged.into()));
        }
    }

    fn ask_there(&mut self, expression: String, frame: i64, what: Pending) {
        if let Some(run) = self.running.debug.run.as_mut() {
            let context = run.kind().map_or("repl", Kind::console_context);
            run.ask(
                "evaluate",
                json!({ "expression": expression, "frameId": frame, "context": context }),
                what,
            );
        }
    }

    /// The condition of a breakpoint is true or not: the program goes on, or
    /// it is the time to stop or to write.
    pub(crate) fn condition_known(&mut self, judged: Judged, is_true: bool) {
        let mut stops = is_true;
        if is_true && let Some(run) = self.running.debug.run.as_mut() {
            let passes = run.passes.entry((judged.path.clone(), judged.mark.line));
            let passes = passes.and_modify(|n| *n += 1).or_insert(1);
            stops = *passes >= judged.mark.when.hits;
        }
        if !stops {
            self.goes_on(&judged.stop);
        } else if judged.mark.when.says.is_empty() {
            self.debug_stopped(judged.stop);
        } else {
            let kind = self.running.debug.run.as_ref().and_then(Run::kind);
            let kind = kind.unwrap_or(Kind::Rythme);
            let text = points::as_text(kind, &judged.mark.when.says);
            self.ask_there(text, judged.frame, Pending::Says(judged.into()));
        }
    }

    /// What a breakpoint writes is known, or why it is not.
    pub(crate) fn says_known(&mut self, judged: &Judged, said: Result<&str, &str>) {
        let debug = &mut self.running.debug;
        match said {
            Ok(text) => debug.say(Voice::Info, points::unquoted(text)),
            Err(why) => debug.say(Voice::Problem, why),
        }
        self.goes_on(&judged.stop);
    }

    /// The condition of a breakpoint makes no sense for the debugger: the
    /// program stops there, and it is said why.
    pub(crate) fn condition_refused(&mut self, judged: Judged, why: &str) {
        let line = judged.mark.line + 1;
        let said = fill(self.strings().dbg_point_refused, &[&line, &why]);
        self.running.debug.say(Voice::Problem, said);
        self.debug_stopped(judged.stop);
    }

    fn goes_on(&mut self, stop: &Value) {
        if let Some(run) = self.running.debug.run.as_mut() {
            let thread = stop["threadId"].as_i64().or(run.threads.first().copied());
            let thread = thread.unwrap_or(1);
            run.ask("continue", json!({ "threadId": thread }), Pending::Other);
        }
    }
}

/// The path of a file as the open documents have it: a debugger writes it its
/// own way, and Windows has two.
pub(crate) fn as_open(path: &str) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.into())
}

/// A field with its name above it.
fn field(ui: &mut Ui, name: &str, hint: &str, text: &mut String, width: f32) -> egui::Response {
    let name = ui.label(RichText::new(name).size(12.0));
    let field = ui.add(
        TextEdit::singleline(text)
            .hint_text(hint)
            .desired_width(width)
            .font(FontId::monospace(13.0)),
    );
    ui.add_space(4.0);
    field.labelled_by(name.id)
}

/// The card that asks when a breakpoint stops.
pub(crate) fn card(wb: &mut Workbench, ctx: &egui::Context, t: &Strings, colors: &Palette) {
    wb.open_breakpoint_card();
    let Some(card) = wb.running.debug.card.as_mut() else {
        return;
    };
    let (mut done, mut remove, mut close) = (false, false, false);
    // The click that opens it is not one beside it.
    let opens = card.focus;
    let area = egui::Area::new(Id::unique("vyron-breakpoint"))
        .order(egui::Order::Foreground)
        .constrain(true)
        .fixed_pos(card.at)
        .show(ctx, |ui| {
            popup_frame(colors).show(ui, |ui| {
                let title = fill(t.dbg_point_title, &[&(card.line + 1)]);
                ui.label(RichText::new(title).strong());
                ui.add_space(4.0);
                let [condition, hits, says] = &mut card.typed;
                let first = field(ui, t.dbg_point_if, "total > 10", condition, 320.0);
                if std::mem::take(&mut card.focus) {
                    first.request_focus();
                }
                field(ui, t.dbg_point_hits, "1", hits, 80.0);
                hits.retain(|c| c.is_ascii_digit());
                field(ui, t.dbg_point_says, "total = {total}", says, 320.0);
                ui.horizontal(|ui| {
                    done = ui.button(t.dbg_point_done).clicked();
                    remove = ui.button(t.dbg_point_remove).clicked();
                });
                done |= ui.input(|i| i.key_pressed(Key::Enter));
                close = ui.input(|i| i.key_pressed(Key::Escape));
            });
        });
    close |= !done && !remove && !opens && area.response.clicked_elsewhere();
    let is_over = done || remove || close;
    let path = card.path.clone();
    if let Some(doc) = wb.docs.iter_mut().find(|d| d.is_file(&path)) {
        doc.breakpoints.asking = !is_over;
    }
    if !is_over {
        return;
    }
    let card = wb.running.debug.card.take();
    wb.focus_editor = true;
    let Some(card) = card.filter(|_| done || remove) else {
        return;
    };
    let doc = wb.docs.iter_mut().find(|d| d.is_file(&card.path));
    let Some(doc) = doc else {
        return;
    };
    let points = &mut doc.breakpoints;
    if done {
        let [condition, hits, says] = card.typed.map(|text| text.trim().to_owned());
        let hits = hits
            .parse()
            .unwrap_or(if hits.is_empty() { 0 } else { u32::MAX });
        points.set(
            card.line,
            When {
                condition,
                hits,
                says,
            },
        );
    } else if points.has(card.line) {
        points.toggle(card.line);
    }
}
