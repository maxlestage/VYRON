//! The window of Merge Requests.

use super::{About, Doing, Draft, ReviewsState, Writing};
use crate::pipeline::follow::Refused;
use std::path::Path;

use egui::{Align2, Color32, FontId, Frame, Margin, RichText, ScrollArea, Sense, Stroke, Ui, vec2};
use vyron_core::i18n::fill;
use vyron_core::{Language, Strings};
use vyron_forge::reviews::{
    Comment, FilePatch, Line, PatchLine, Ready, Request, Side, Standing, Verdict, Way, What, Whole,
};
use vyron_panel::host::{CodeView, Host, MarkdownView};
use vyron_panel::icons;
use vyron_panel::look::{Palette, mix};
use vyron_panel::modal::{self, chip};

/// The width of the column of the files.
const SIDE: f32 = 270.0;
/// The height of a line of a difference.
const ROW: f32 = 18.0;
/// The most lines of a file that are drawn.
const MOST_LINES: usize = 3000;

/// What is asked in the window, done once it is drawn.
enum Ask {
    /// This one; none: the list.
    Choose(Option<u64>),
    /// Something of the server.
    Send(Doing),
    /// A new proposal.
    Start,
    /// The account of the person there.
    Connect,
}

/// The window; whether it was closed.
pub(super) fn window(
    me: &mut ReviewsState,
    host: &mut dyn Host,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) -> bool {
    if !me.open {
        return false;
    }
    let mut ask = None;
    let views = (host.markdown_view(), host.code_view());
    let subtitle = me.server.as_ref().map_or_else(String::new, |server| {
        format!("{} · {}", server.address.host(), server.path)
    });
    let state = &mut *me;
    let header = modal::show(
        ctx,
        "vyron-reviews",
        t,
        colors,
        (icons::MERGE, t.mr_title, &subtitle),
        (1180.0, 740.0),
        Some(t.pw_refresh),
        |ui| {
            if state.root.is_none() {
                ui.label(RichText::new(t.tm_no_folder).color(colors.text_muted));
                return;
            }
            if state.there().is_none() {
                ui.label(RichText::new(t.mr_none_here).color(colors.text_muted));
                return;
            }
            said(ui, state, &mut ask, t, colors);
            if state.draft.is_some() {
                new(ui, state, &mut ask, t, colors);
            } else if state.chosen.is_some() {
                one(ui, state, &mut ask, views, t, colors);
            } else {
                list(ui, state, &mut ask, t, colors);
            }
        },
    );
    if header.refresh {
        me.show_reviews(host);
    }
    if header.close {
        me.open = false;
    }
    match ask {
        Some(Ask::Choose(number)) => me.choose(host, number),
        Some(Ask::Send(doing)) => me.send(host, doing),
        Some(Ask::Start) => me.start(),
        Some(Ask::Connect) => {
            if let Some(server) = me.server.clone() {
                me.open = false;
                host.connect_account(&server);
            }
        }
        None => {}
    }
    header.close
}

/// What came of the last thing asked, and what is being asked.
fn said(
    ui: &mut Ui,
    state: &ReviewsState,
    ask: &mut Option<Ask>,
    t: &'static Strings,
    colors: &Palette,
) {
    let mut refusal = |ui: &mut Ui, why: &Refused| {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(&why.text).size(12.5).color(colors.warning));
            if why.sign_in && ui.button(t.vp_connect).clicked() {
                *ask = Some(Ask::Connect);
            }
        });
    };
    if let Some(why) = &state.trouble {
        refusal(ui, why);
    }
    match &state.said {
        Some(Ok(text)) => {
            ui.label(RichText::new(text).size(12.5).color(colors.success));
        }
        Some(Err(why)) => refusal(ui, why),
        None => {}
    }
}

fn muted(ui: &mut Ui, text: &str, colors: &Palette) {
    ui.label(RichText::new(text).size(12.0).color(colors.text_muted));
}

/// When something happened, in words.
fn ago(at: i64, t: &'static Strings) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    match at {
        0 => String::new(),
        at => vyron_panel::ago(t, (now - at).max(0)),
    }
}

/// The proposals that wait.
fn list(
    ui: &mut Ui,
    state: &ReviewsState,
    ask: &mut Option<Ask>,
    t: &'static Strings,
    colors: &Palette,
) {
    let on = state.branch.as_deref();
    let base = state.base.as_deref();
    ui.horizontal(|ui| {
        let mine = |request: &Request| Some(request.from.as_str()) == on;
        let proposed = state.list.iter().flatten().any(mine);
        if let (Some(on), Some(base), true) = (on, base, state.is_signed()) {
            if on == base {
                muted(ui, &fill(t.mr_on_base, &[&base]), colors);
            } else if !proposed {
                let text = fill(t.mr_new, &[&on]);
                if ui.button(format!("{}  {text}", icons::ADD)).clicked() {
                    *ask = Some(Ask::Start);
                }
            }
        }
        if state.is_busy() {
            vyron_panel::spinner::spinner(ui);
        }
    });
    let Some(all) = &state.list else {
        if state.trouble.is_none() {
            muted(ui, t.mr_loading, colors);
        }
        return;
    };
    if all.is_empty() {
        muted(ui, t.mr_empty, colors);
        return;
    }
    ui.add_space(4.0);
    ScrollArea::vertical()
        .id_salt("vyron-reviews-list")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for request in all {
                let card = Frame::new()
                    .fill(mix(colors.surface, colors.background, 0.45))
                    .stroke(Stroke::new(1.0, colors.border))
                    .corner_radius(10)
                    .inner_margin(Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            let title = RichText::new(&request.title).strong().size(13.5);
                            if ui.link(title).clicked() {
                                *ask = Some(Ask::Choose(Some(request.number)));
                            }
                            standing(ui, request.standing, t, colors);
                        });
                        let moved = ago(request.at, t);
                        let line = format!(
                            "#{} · {} · {} → {} · {moved}",
                            request.number, request.author, request.from, request.into
                        );
                        muted(ui, &line, colors);
                    })
                    .response;
                if card.interact(Sense::click()).clicked() {
                    *ask = Some(Ask::Choose(Some(request.number)));
                }
                ui.add_space(6.0);
            }
        });
}

/// Where a proposal stands, in a word.
fn standing(ui: &mut Ui, standing: Standing, t: &'static Strings, colors: &Palette) {
    let (text, color) = match standing {
        Standing::Open => return,
        Standing::Draft => (t.mr_draft, colors.text_muted),
        Standing::Merged => (t.mr_merged, colors.accent),
        Standing::Closed => (t.mr_closed, colors.error),
    };
    chip(ui, text, color, colors);
}

/// The form of a new proposal.
fn new(
    ui: &mut Ui,
    state: &mut ReviewsState,
    ask: &mut Option<Ask>,
    t: &'static Strings,
    colors: &Palette,
) {
    let busy = state.doing.is_some();
    let Some(draft) = &mut state.draft else {
        return;
    };
    ui.add(
        egui::TextEdit::singleline(&mut draft.title)
            .hint_text(t.mr_new_title)
            .desired_width(f32::INFINITY),
    );
    ui.add(
        egui::TextEdit::multiline(&mut draft.body)
            .hint_text(t.mr_new_body)
            .desired_rows(10)
            .desired_width(f32::INFINITY),
    );
    ui.horizontal(|ui| {
        ui.label(RichText::new(format!("{}  →", draft.from)).color(colors.text));
        ui.add(egui::TextEdit::singleline(&mut draft.into).desired_width(180.0));
        ui.checkbox(&mut draft.draft, t.mr_new_draft);
    });
    muted(ui, t.mr_new_note, colors);
    let ready = [&draft.title, &draft.into];
    let ready = !busy && ready.iter().all(|text| !text.trim().is_empty());
    let mut stop = false;
    ui.horizontal(|ui| {
        let send = egui::Button::new(RichText::new(t.mr_new_make).color(colors.accent_text));
        if ui.add_enabled(ready, send.fill(colors.accent)).clicked() {
            *ask = Some(Ask::Send(Doing::Make(Draft::clone(draft))));
        }
        stop = ui.button(t.cancel).clicked();
        if busy {
            vyron_panel::spinner::spinner(ui);
        }
    });
    if stop {
        state.draft = None;
    }
}

/// The proposal looked at.
fn one(
    ui: &mut Ui,
    state: &mut ReviewsState,
    ask: &mut Option<Ask>,
    (markdown, code): (MarkdownView, CodeView),
    t: &'static Strings,
    colors: &Palette,
) {
    let (signed, mine, busy) = (state.is_signed(), state.is_mine(), state.is_busy());
    let verdicts = state.asks_with.as_ref().map_or(&[][..], |r| r.verdicts());
    ui.horizontal(|ui| {
        if ui.button(format!("‹  {}", t.mr_all)).clicked() {
            *ask = Some(Ask::Choose(None));
        }
        if busy {
            vyron_panel::spinner::spinner(ui);
        }
        if let Some(whole) = &state.whole {
            let title = format!("#{}  {}", whole.request.number, whole.request.title);
            ui.add(egui::Label::new(RichText::new(title).strong().size(15.0)).truncate());
        }
    });
    let Some(whole) = &state.whole else {
        if state.trouble.is_none() {
            muted(ui, t.mr_loading, colors);
        }
        return;
    };
    let request = &whole.request;
    ui.horizontal_wrapped(|ui| {
        standing(ui, request.standing, t, colors);
        let line = format!("{} · {} → {}", request.author, request.from, request.into);
        muted(ui, &line, colors);
        for said in &whole.verdicts {
            let (text, color) = match said.verdict {
                Verdict::Approve => (t.mr_approved_by, colors.success),
                Verdict::Change | Verdict::Comment => (t.mr_refused_by, colors.warning),
            };
            chip(ui, &fill(text, &[&said.who]), color, colors);
        }
        let waits = matches!(request.standing, Standing::Open | Standing::Draft);
        match request.ready {
            Ready::Conflict if waits => {
                chip(ui, t.mr_conflict, colors.error, colors);
            }
            Ready::Held if waits => {
                chip(ui, t.mr_held, colors.warning, colors).on_hover_text(t.mr_held_help);
            }
            Ready::Yes | Ready::Conflict | Ready::Held | Ready::Unsaid => {}
        }
        if let Some(page) = &request.page {
            let host = state.server.as_ref().map_or("", |s| s.address.host());
            if ui.link(fill(t.mr_page, &[&host])).clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(page));
            }
        }
    });
    let waits = matches!(request.standing, Standing::Open | Standing::Draft);
    if signed && waits {
        let (writing, question) = (&mut state.writing, &mut state.question);
        answer(
            ui,
            request,
            (verdicts, mine, busy),
            writing,
            question,
            ask,
            t,
            colors,
        );
    } else if !signed {
        ui.horizontal(|ui| {
            let host = state.server.as_ref().map_or("", |s| s.address.host());
            muted(ui, &fill(t.mr_sign, &[&host]), colors);
            if ui.button(t.vp_connect).clicked() {
                *ask = Some(Ask::Connect);
            }
        });
    }
    ui.separator();
    let height = ui.available_height();
    let down = egui::Layout::top_down(egui::Align::Min);
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(vec2(SIDE, height), down, |ui| {
            ui.set_width(SIDE);
            files(ui, whole, &mut state.file, t, colors);
        });
        ui.separator();
        let width = ui.available_width();
        ui.allocate_ui_with_layout(vec2(width, height), down, |ui| {
            let can = signed && waits && !busy;
            let mut talk = Talk {
                writing: &mut state.writing,
                can,
                markdown,
                code,
                ask,
                t,
                colors,
            };
            match state.file.and_then(|i| whole.files.get(i)) {
                Some(file) => talk.file(ui, whole, file),
                None => talk.everything(ui, whole, &mut state.file),
            }
        });
    });
}

/// What the person answers to the whole: a yes, a no, words, or the merge.
#[allow(clippy::too_many_arguments)]
fn answer(
    ui: &mut Ui,
    request: &Request,
    (verdicts, mine, busy): (&[Verdict], bool, bool),
    writing: &mut Option<Writing>,
    question: &mut Option<Way>,
    ask: &mut Option<Ask>,
    t: &'static Strings,
    colors: &Palette,
) {
    if let Some(way) = *question {
        ui.horizontal_wrapped(|ui| {
            let text = fill(t.mr_merge_ask, &[&request.number, &request.into]);
            ui.label(RichText::new(text).color(colors.text));
            let mut squash = way == Way::Squash;
            if ui.checkbox(&mut squash, t.mr_squash).changed() {
                *question = Some(if squash { Way::Squash } else { Way::Merge });
            }
            let yes = egui::Button::new(RichText::new(t.mr_merge_yes).color(colors.accent_text));
            if ui.add_enabled(!busy, yes.fill(colors.accent)).clicked() {
                *ask = Some(Ask::Send(Doing::Merge(way)));
            }
            if ui.button(t.cancel).clicked() {
                *question = None;
            }
        });
        return;
    }
    let open = matches!(writing, Some(w) if w.about == About::All);
    if open && let Some(typed) = writing {
        field(ui, typed, t.mr_say_hint, 3);
    }
    ui.horizontal_wrapped(|ui| {
        if !open {
            if ui.button(t.mr_answer).clicked() {
                *writing = Some(Writing {
                    about: About::All,
                    text: String::new(),
                    focused: false,
                });
            }
            let ready = !busy && request.standing == Standing::Open;
            let merge = egui::Button::new(format!("{}  {}", icons::MERGE, t.mr_merge));
            if ui.add_enabled(ready, merge).clicked() {
                *question = Some(Way::Merge);
            }
            return;
        }
        let text = writing.as_ref().map_or("", |w| w.text.trim()).to_owned();
        for verdict in verdicts {
            let (label, needs_words) = match verdict {
                Verdict::Approve => (t.mr_approve, false),
                Verdict::Change => (t.mr_change, true),
                Verdict::Comment => (t.mr_comment, true),
            };
            // Nobody answers for their own work.
            if mine && *verdict != Verdict::Comment {
                continue;
            }
            let ready = !busy && !(needs_words && text.is_empty());
            if ui.add_enabled(ready, egui::Button::new(label)).clicked() {
                *ask = Some(Ask::Send(match (verdict, &*writing) {
                    (Verdict::Comment, Some(said)) => Doing::Say(said.clone()),
                    _ => Doing::Judge(*verdict, text.clone()),
                }));
            }
        }
        if ui.button(t.cancel).clicked() {
            *writing = None;
        }
    });
}

/// The field of what is being written.
fn field(ui: &mut Ui, typed: &mut Writing, hint: &str, rows: usize) {
    let field = ui.add(
        egui::TextEdit::multiline(&mut typed.text)
            .hint_text(hint)
            .desired_rows(rows)
            .desired_width(f32::INFINITY),
    );
    if !std::mem::replace(&mut typed.focused, true) {
        field.request_focus();
    }
}

/// The column of the files.
fn files(
    ui: &mut Ui,
    whole: &Whole,
    chosen: &mut Option<usize>,
    t: &'static Strings,
    colors: &Palette,
) {
    let talks = whole.comments.len();
    let text = format!("{}  {talks}", t.mr_talk);
    if ui.selectable_label(chosen.is_none(), text).clicked() {
        *chosen = None;
    }
    muted(ui, &fill(t.mr_files, &[&whole.files.len()]), colors);
    if whole.cut {
        ui.label(RichText::new(t.mr_cut).size(12.0).color(colors.warning));
    }
    ScrollArea::vertical()
        .id_salt("vyron-reviews-files")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for (i, file) in whole.files.iter().enumerate() {
                let color = match file.what {
                    What::Added => colors.success,
                    What::Removed => colors.error,
                    What::Moved => colors.info,
                    What::Changed => colors.text,
                };
                let (more, less) = file.counts();
                let on = |c: &&Comment| c.line.as_ref().is_some_and(|l| l.path == file.path);
                let said = whole.comments.iter().filter(on).count();
                let row = ui.horizontal(|ui| {
                    let right = egui::Layout::right_to_left(egui::Align::Center);
                    ui.with_layout(right, |ui| {
                        ui.label(
                            RichText::new(format!("−{less}"))
                                .size(11.0)
                                .color(colors.error),
                        );
                        let added = RichText::new(format!("+{more}")).size(11.0);
                        ui.label(added.color(colors.success));
                        if said > 0 {
                            chip(ui, &said.to_string(), colors.accent, colors);
                        }
                        let left = egui::Layout::left_to_right(egui::Align::Center);
                        ui.with_layout(left, |ui| {
                            let (folder, name) = match file.path.rsplit_once('/') {
                                Some((folder, name)) => (folder, name),
                                None => ("", file.path.as_str()),
                            };
                            let text = RichText::new(name).size(12.5).color(color);
                            let button = egui::Button::selectable(*chosen == Some(i), text);
                            let row = ui.add(button.truncate()).on_hover_text(&file.path);
                            if row.clicked() {
                                *chosen = Some(i);
                            }
                            if !folder.is_empty() {
                                let text = RichText::new(folder).size(11.0);
                                let text = text.color(colors.text_muted);
                                ui.add(egui::Label::new(text).truncate());
                            }
                        });
                    });
                });
                if row.response.interact(Sense::click()).clicked() {
                    *chosen = Some(i);
                }
            }
        });
}

/// The talks of a proposal, and what is written in them.
struct Talk<'a> {
    writing: &'a mut Option<Writing>,
    /// Whether the person can answer now.
    can: bool,
    markdown: MarkdownView,
    code: CodeView,
    ask: &'a mut Option<Ask>,
    t: &'static Strings,
    colors: &'a Palette,
}

/// Each talk: its first words, then its answers.
fn talks(whole: &Whole) -> impl Iterator<Item = &[Comment]> {
    let same = |a: &Comment, b: &Comment| a.thread.is_some() && a.thread == b.thread;
    whole.comments.chunk_by(same)
}

/// Whether a comment is about this line, as it is now.
fn is_on(said: &Comment, file: &FilePatch, line: &PatchLine) -> bool {
    let Some(at) = said.line.as_ref().filter(|_| !said.outdated) else {
        return false;
    };
    let same = match (at.new, at.old) {
        (Some(new), _) => line.new == Some(new),
        (None, Some(old)) => line.old == Some(old) && line.new.is_none(),
        (None, None) => false,
    };
    at.path == file.path && same
}

impl Talk<'_> {
    /// What its author says, and all that was said.
    fn everything(&mut self, ui: &mut Ui, whole: &Whole, file: &mut Option<usize>) {
        let (t, colors) = (self.t, self.colors);
        ScrollArea::vertical()
            .id_salt("vyron-reviews-talk")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if whole.request.body.trim().is_empty() {
                    muted(ui, t.mr_no_body, colors);
                } else {
                    (self.markdown)(ui, &whole.request.body, t, colors);
                }
                ui.add_space(8.0);
                for talk in talks(whole) {
                    if let Some(line) = talk[0].line.as_ref() {
                        let at = line.new.or(line.old).unwrap_or(0);
                        let at = format!("{}:{at}", line.path);
                        if ui.link(RichText::new(at).monospace().size(11.5)).clicked() {
                            *file = whole.files.iter().position(|f| f.path == line.path);
                        }
                    }
                    self.one(ui, talk);
                }
            });
    }

    /// A talk, and the way to answer it.
    fn one(&mut self, ui: &mut Ui, talk: &[Comment]) {
        let (t, colors) = (self.t, self.colors);
        Frame::new()
            .fill(mix(colors.surface, colors.background, 0.45))
            .stroke(Stroke::new(1.0, colors.border))
            .corner_radius(8)
            .inner_margin(Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                for said in talk {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&said.author).strong().size(12.0));
                        muted(ui, &ago(said.at, t), colors);
                        if said.outdated {
                            chip(ui, t.mr_outdated, colors.text_muted, colors);
                        }
                        if said.settled == Some(true) {
                            chip(ui, t.mr_settled, colors.success, colors);
                        }
                    });
                    (self.markdown)(ui, &said.text, t, colors);
                }
                let first = &talk[0];
                if first.thread.is_some() && self.can {
                    self.answers(ui, About::Talk(Box::new(first.clone())), Some(t.pm_reply));
                }
            });
        ui.add_space(6.0);
    }

    /// The field of what is about this, or the button that opens it.
    fn answers(&mut self, ui: &mut Ui, about: About, button: Option<&str>) {
        let t = self.t;
        let is_it = matches!(&self.writing, Some(w) if w.about == about);
        if !is_it {
            if let Some(label) = button
                && ui.small_button(label).clicked()
            {
                *self.writing = Some(Writing {
                    about,
                    text: String::new(),
                    focused: false,
                });
            }
            return;
        }
        let Some(typed) = self.writing else { return };
        ui.add_space(6.0);
        field(ui, typed, t.pm_reply_hint, 2);
        ui.add_space(4.0);
        let ready = self.can && !typed.text.trim().is_empty();
        let mut stop = false;
        ui.horizontal(|ui| {
            let send = egui::Button::new(t.mr_send);
            if ui.add_enabled(ready, send).clicked() {
                *self.ask = Some(Ask::Send(Doing::Say(typed.clone())));
            }
            stop = ui.button(t.cancel).clicked();
        });
        ui.add_space(6.0);
        if stop {
            *self.writing = None;
        }
    }

    /// The same as [`Talk::one`], between two lines that touch each other.
    fn talk_at_a_line(&mut self, ui: &mut Ui, talk: &[Comment]) {
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            self.one(ui, talk);
        });
    }

    /// What changes in a file, with what was said at its lines.
    fn file(&mut self, ui: &mut Ui, whole: &Whole, file: &FilePatch) {
        let (t, colors) = (self.t, self.colors);
        let name = match file.before == file.path {
            true => file.path.clone(),
            false => format!("{} → {}", file.before, file.path),
        };
        ui.label(RichText::new(name).monospace().size(12.0));
        let here: Vec<&[Comment]> = talks(whole)
            .filter(|talk| talk[0].line.as_ref().is_some_and(|l| l.path == file.path))
            .collect();
        if file.hunks.is_empty() {
            muted(ui, t.mr_no_lines, colors);
        }
        let language = Language::from_path(Path::new(&file.path));
        let lines = file.hunks.iter().map(|h| h.lines.len()).sum::<usize>();
        ScrollArea::vertical()
            .id_salt(("vyron-reviews-file", &file.path))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let mut drawn = 0;
                let mut shown = vec![false; here.len()];
                for hunk in &file.hunks {
                    if drawn >= MOST_LINES {
                        break;
                    }
                    ui.add_space(4.0);
                    let about = format!("⋯ {}", hunk.about);
                    ui.label(
                        RichText::new(about)
                            .monospace()
                            .size(11.0)
                            .color(colors.info),
                    );
                    for line in &hunk.lines {
                        drawn += 1;
                        if drawn > MOST_LINES {
                            break;
                        }
                        self.line(ui, (file, language), line);
                        for (i, talk) in here.iter().enumerate() {
                            if !shown[i] && is_on(&talk[0], file, line) {
                                shown[i] = true;
                                ui.add_space(6.0);
                                self.talk_at_a_line(ui, talk);
                            }
                        }
                        self.answers(ui, About::Line(place(file, line)), None);
                    }
                }
                if lines > MOST_LINES {
                    muted(ui, t.mr_long, colors);
                }
                // What was said of lines that are no longer there.
                for (talk, shown) in here.iter().zip(&shown) {
                    if !shown {
                        ui.add_space(6.0);
                        self.one(ui, talk);
                    }
                }
            });
    }

    /// A line of the difference: pressed, it is commented.
    fn line(&mut self, ui: &mut Ui, (file, language): (&FilePatch, Language), line: &PatchLine) {
        let colors = self.colors;
        let size = vec2(ui.available_width(), ROW);
        let sense = if self.can {
            Sense::click()
        } else {
            Sense::hover()
        };
        let (rect, row) = ui.allocate_exact_size(size, sense);
        let (sign, tint): (&str, Option<Color32>) = match line.side {
            Side::New => ("+", Some(colors.success)),
            Side::Old => ("−", Some(colors.error)),
            Side::Both => (" ", None),
        };
        let code = line.text.replace('\t', "    ");
        let text = format!("{sign} {code}");
        let can = self.can;
        row.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, can, text.as_str()));
        if ui.is_rect_visible(rect) {
            let painter = ui.painter_at(rect);
            if let Some(tint) = tint {
                painter.rect_filled(rect, 0.0, mix(colors.background, tint, 0.13));
            }
            if can && row.hovered() {
                painter.rect_filled(rect, 0.0, colors.accent.gamma_multiply(0.12));
            }
            let number = |n: Option<u32>| n.map_or_else(String::new, |n| n.to_string());
            let y = rect.center().y;
            for (x, n) in [(38.0, line.old), (80.0, line.new)] {
                painter.text(
                    egui::pos2(rect.left() + x, y),
                    Align2::RIGHT_CENTER,
                    number(n),
                    FontId::monospace(10.5),
                    colors.text_muted,
                );
            }
            let left = egui::pos2(rect.left() + 90.0, y);
            let font = FontId::monospace(12.0);
            let sign = painter.text(left, Align2::LEFT_CENTER, sign, font, colors.text_muted);
            let mut job = (self.code)(&code, Some(language), 12.0, colors);
            job.wrap.max_width = f32::INFINITY;
            let code = ui.painter().layout_job(job);
            let at = egui::pos2(left.x + 2.0 * sign.width(), y - code.size().y / 2.0);
            painter.galley(at, code, colors.text);
        }
        let row = match can {
            true => row.on_hover_text(self.t.mr_comment_line),
            false => row,
        };
        if row.clicked() {
            *self.writing = Some(Writing {
                about: About::Line(place(file, line)),
                text: String::new(),
                focused: false,
            });
        }
    }
}

/// Where a line of a difference is.
fn place(file: &FilePatch, line: &PatchLine) -> Line {
    Line {
        path: file.path.clone(),
        before: file.before.clone(),
        old: line.old,
        new: line.new,
    }
}
