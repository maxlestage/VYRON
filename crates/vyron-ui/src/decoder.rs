//! Decoder: a pasted text with its layers of encoding taken off one by
//! one, the JSON Web Token it may be and what is wrong with it, the kind of
//! hash it looks like, the date behind a number, and its own hashes
//! (`vyron-insight`). The model, on request, explains what it holds and how
//! to protect it.

use crate::ai_job::AiJob;
use crate::look::{Palette, mix};
use crate::modal::{self, chip};
use crate::workbench::Workbench;
use egui::{Color32, Frame, Margin, RichText, ScrollArea, Ui};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_insight::decoder::{self, Jwt, JwtWarning, Layer, Step};

/// How much of the input is read (the rest is left out).
const LIMIT: usize = 64 * 1024;

/// What the input holds, worked out once for each input.
pub struct Analysis {
    /// The input it was worked out for.
    pub input: String,
    /// The layers taken off.
    pub layers: Vec<Layer>,
    /// The token found in the input or one of its layers.
    pub jwt: Option<Jwt>,
    /// The kinds of hash the input looks like.
    pub kind: Vec<(&'static str, bool)>,
    /// The date behind the input, if it is a number.
    pub date: Option<String>,
    /// The hashes of the input.
    pub hashes: [(&'static str, String); 4],
}

impl Analysis {
    /// Works out what `input` holds.
    pub fn of(input: &str) -> Analysis {
        let mut end = input.len().min(LIMIT);
        while !input.is_char_boundary(end) {
            end -= 1;
        }
        let text = &input[..end];
        let layers = decoder::magic(text);
        let jwt = decoder::find_jwt(text).or_else(|| {
            layers
                .iter()
                .filter(|l| !l.binary)
                .find_map(|l| decoder::find_jwt(&l.text))
        });
        Analysis {
            input: input.to_owned(),
            layers,
            jwt,
            kind: decoder::hash_kind(text),
            date: decoder::timestamp(text).map(|d| d.strftime("%Y-%m-%d %H:%M:%S").to_string()),
            hashes: decoder::hashes(text),
        }
    }
}

/// The Decoder window.
#[derive(Default)]
pub struct DecoderState {
    /// Whether it is open.
    pub open: bool,
    /// The text pasted.
    pub input: String,
    /// The input written in one way, when asked.
    pub encoded: Option<(Step, String)>,
    /// What the model answers.
    pub ai: Option<AiJob>,
    focus: bool,
    analysis: Option<Analysis>,
}

impl DecoderState {
    /// What the input holds (worked out again when it changed).
    pub fn analysis(&mut self) -> &Analysis {
        if self.analysis.as_ref().is_none_or(|a| a.input != self.input) {
            self.analysis = Some(Analysis::of(&self.input));
        }
        self.analysis.get_or_insert_with(|| Analysis::of(""))
    }
}

/// What a warning says.
pub fn warning_text(t: &Strings, jwt: &Jwt, w: &JwtWarning) -> String {
    let date = |claim: &str| {
        jwt.times
            .iter()
            .find(|(c, _)| *c == claim)
            .and_then(|(_, s)| jiff::Timestamp::from_second(*s).ok())
            .map(|d| d.strftime("%Y-%m-%d %H:%M").to_string())
            .unwrap_or_default()
    };
    match w {
        JwtWarning::NoSignature => t.dc_w_no_signature.to_owned(),
        JwtWarning::Expired(_) => fill(t.dc_w_expired, &[&date("exp")]),
        JwtWarning::NotYet(_) => fill(t.dc_w_not_yet, &[&date("nbf")]),
        JwtWarning::NoExpiry => t.dc_w_no_expiry.to_owned(),
        JwtWarning::SharedSecret => fill(t.dc_w_shared_secret, &[&jwt.alg]),
    }
}

/// The question asked to the model: the text, then what was found in it.
pub fn question(a: &Analysis, t: &Strings) -> String {
    let mut q = format!(
        "```\n{}\n```\n",
        a.input.chars().take(4000).collect::<String>()
    );
    for l in &a.layers {
        let text: String = l.text.chars().take(1500).collect();
        q.push_str(&format!("\n{}:\n```\n{text}\n```\n", l.step.name()));
    }
    if let Some(jwt) = &a.jwt {
        q.push_str(&format!(
            "\nJWT header: {}\nJWT claims: {}\n",
            jwt.header, jwt.payload
        ));
        for w in &jwt.warnings {
            q.push_str(&format!("- {}\n", warning_text(t, jwt, w)));
        }
    }
    if !a.kind.is_empty() {
        let kinds: Vec<&str> = a.kind.iter().map(|(k, _)| *k).collect();
        q.push_str(&format!("\nHash: {}\n", kinds.join(" / ")));
    }
    q
}

#[derive(Default)]
struct Asked {
    copy: Option<String>,
    input: Option<String>,
    encode: Option<Step>,
    ai: bool,
}

impl Workbench {
    /// Opens the Decoder.
    pub(crate) fn show_decoder(&mut self) {
        self.decoder.open = true;
        self.decoder.focus = true;
    }

    /// Takes what the model answers.
    pub(crate) fn decoder_poll(&mut self) {
        if let Some(job) = &mut self.decoder.ai {
            job.poll();
        }
    }

    /// Asks the model what the input holds and how to protect it.
    fn ask_decoder_ai(&mut self) {
        let t = self.strings();
        let q = question(self.decoder.analysis(), t);
        let job = self.ask_ai(t.dc_ai_system, q);
        self.decoder.ai = Some(job);
    }
}

/// The window of the Decoder.
pub fn window(wb: &mut Workbench, ctx: &egui::Context, t: &'static Strings, colors: &Palette) {
    if !wb.decoder.open {
        return;
    }
    let mut asked = Asked::default();
    let count = wb.decoder.analysis().layers.len();
    let subtitle = if count > 0 {
        fill(t.dc_layers_count, &[&count])
    } else {
        String::new()
    };
    let state = &mut wb.decoder;
    let header = modal::show(
        ctx,
        "vyron-decoder",
        t,
        colors,
        (crate::icons::KEY, t.dc_title, &subtitle),
        (1100.0, 800.0),
        None,
        |ui| {
            ui.label(
                RichText::new(t.dc_intro)
                    .size(12.0)
                    .color(colors.text_muted),
            );
            ui.add_space(6.0);
            let edit = egui::TextEdit::multiline(&mut state.input)
                .font(egui::TextStyle::Monospace)
                .hint_text(t.dc_input_hint)
                .desired_rows(4)
                .desired_width(f32::INFINITY);
            ScrollArea::vertical()
                .id_salt("vyron-decoder-input")
                .max_height(110.0)
                .show(ui, |ui| {
                    let r = ui.add(edit);
                    if std::mem::take(&mut state.focus) {
                        r.request_focus();
                    }
                });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(t.dc_encode).color(colors.text_muted));
                for step in Step::ALL {
                    if ui.small_button(step.name()).clicked() {
                        asked.encode = Some(step);
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(t.dc_clear).clicked() {
                        asked.input = Some(String::new());
                    }
                    let busy = state.ai.as_ref().is_some_and(|j| !j.done);
                    if ui
                        .add_enabled(
                            !busy && !state.input.trim().is_empty(),
                            egui::Button::new(format!(
                                "{}  {}",
                                crate::icons::SPARKLE,
                                t.sc_explain_ai
                            )),
                        )
                        .on_hover_text(t.dc_ai_hint)
                        .clicked()
                    {
                        asked.ai = true;
                    }
                });
            });
            ui.add_space(6.0);
            let encoded = state.encoded.clone();
            state.analysis();
            let ai = state.ai.as_ref();
            let Some(a) = state.analysis.as_ref() else {
                return;
            };
            ScrollArea::vertical()
                .id_salt("vyron-decoder-body")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if let Some((step, text)) = &encoded {
                        let title = fill(t.dc_encoded, &[&step.name()]);
                        card(ui, &title, text, colors, t, &mut asked);
                        ui.add_space(6.0);
                    }
                    if let Some(job) = ai {
                        answer(ui, job, t, colors);
                        ui.add_space(6.0);
                    }
                    if a.input.trim().is_empty() {
                        return;
                    }
                    if let Some(jwt) = &a.jwt {
                        token(ui, jwt, t, colors);
                        ui.add_space(6.0);
                    }
                    facts(ui, a, t, colors);
                    section(ui, t.dc_layers, colors);
                    if a.layers.is_empty() {
                        ui.label(RichText::new(t.dc_no_layer).color(colors.text_muted));
                    }
                    for (k, layer) in a.layers.iter().enumerate() {
                        let mut title = format!("{}. {}", k + 1, layer.step.name());
                        if layer.binary {
                            title.push_str(" — ");
                            title.push_str(t.dc_binary);
                        }
                        card(ui, &title, &layer.text, colors, t, &mut asked);
                        ui.add_space(4.0);
                    }
                    ui.add_space(6.0);
                    section(ui, t.dc_hashes, colors);
                    egui::Grid::new("vyron-decoder-hashes")
                        .num_columns(3)
                        .spacing([10.0, 4.0])
                        .show(ui, |ui| {
                            for (name, value) in &a.hashes {
                                ui.label(RichText::new(*name).color(colors.text_muted));
                                ui.label(RichText::new(value).monospace().size(11.5));
                                if ui.small_button(t.dc_copy).clicked() {
                                    asked.copy = Some(value.clone());
                                }
                                ui.end_row();
                            }
                        });
                });
        },
    );
    if let Some(step) = asked.encode {
        let text = decoder::encode(step, &wb.decoder.input);
        wb.decoder.encoded = Some((step, text));
    }
    if let Some(input) = asked.input {
        wb.decoder.input = input;
        wb.decoder.encoded = None;
    }
    if asked.ai {
        wb.ask_decoder_ai();
    }
    if let Some(text) = asked.copy {
        ctx.copy_text(text);
        wb.say(Level::Info, t.dc_copied.to_owned());
    }
    if header.close {
        wb.decoder.open = false;
        if let Some(job) = &mut wb.decoder.ai {
            job.stop();
        }
        wb.focus_editor = true;
    }
}

fn section(ui: &mut Ui, title: &str, colors: &Palette) {
    ui.label(RichText::new(title).strong().color(colors.text));
    ui.add_space(2.0);
}

/// A text, with buttons to copy it or to read it again as the input.
fn card(ui: &mut Ui, title: &str, text: &str, colors: &Palette, t: &Strings, asked: &mut Asked) {
    Frame::new()
        .fill(colors.background)
        .corner_radius(8)
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                chip(ui, title, colors.accent, colors);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button(t.dc_copy).clicked() {
                        asked.copy = Some(text.to_owned());
                    }
                    if ui.small_button(t.dc_use).clicked() {
                        asked.input = Some(text.to_owned());
                    }
                });
            });
            let shown: String = text.chars().take(4000).collect();
            ui.add(
                egui::Label::new(
                    RichText::new(shown)
                        .monospace()
                        .size(12.0)
                        .color(colors.text),
                )
                .wrap(),
            );
        });
}

/// The kinds of hash and the date the input may be.
fn facts(ui: &mut Ui, a: &Analysis, t: &Strings, colors: &Palette) {
    if !a.kind.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(t.dc_hash_kind).color(colors.text));
            for (name, strong) in &a.kind {
                let (color, note) = if *strong {
                    (colors.success, t.dc_hash_strong)
                } else {
                    (colors.warning, t.dc_hash_weak)
                };
                chip(ui, name, color, colors).on_hover_text(note);
            }
            let strong = a.kind.iter().all(|(_, s)| *s);
            ui.label(
                RichText::new(if strong {
                    t.dc_hash_strong
                } else {
                    t.dc_hash_weak
                })
                .size(11.5)
                .color(colors.text_muted),
            );
        });
        ui.add_space(6.0);
    }
    if let Some(date) = &a.date {
        ui.label(RichText::new(fill(t.dc_timestamp, &[date])).color(colors.text));
        ui.add_space(6.0);
    }
}

/// The token: its algorithm, what is wrong with it, its dates, its header
/// and its claims.
fn token(ui: &mut Ui, jwt: &Jwt, t: &Strings, colors: &Palette) {
    let bad = jwt
        .warnings
        .iter()
        .any(|w| matches!(w, JwtWarning::NoSignature | JwtWarning::Expired(_)));
    let tint = if bad {
        colors.error
    } else if jwt.warnings.is_empty() {
        colors.success
    } else {
        colors.warning
    };
    Frame::new()
        .fill(mix(colors.background, tint, 0.07))
        .stroke(egui::Stroke::new(1.0, mix(colors.border, tint, 0.4)))
        .corner_radius(8)
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(t.dc_jwt).strong().color(colors.text));
                ui.label(
                    RichText::new(fill(t.dc_jwt_alg, &[&jwt.alg, &jwt.signature]))
                        .size(11.5)
                        .color(colors.text_muted),
                );
            });
            ui.add_space(4.0);
            if jwt.warnings.is_empty() {
                line(ui, colors.success, t.dc_jwt_ok, colors);
            }
            for w in &jwt.warnings {
                let color = match w {
                    JwtWarning::NoSignature | JwtWarning::Expired(_) => colors.error,
                    _ => colors.warning,
                };
                line(ui, color, &warning_text(t, jwt, w), colors);
            }
            if !jwt.times.is_empty() {
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    for (claim, seconds) in &jwt.times {
                        let name = match *claim {
                            "exp" => t.dc_exp,
                            "iat" => t.dc_iat,
                            _ => t.dc_nbf,
                        };
                        let date = jiff::Timestamp::from_second(*seconds)
                            .map(|d| d.strftime("%Y-%m-%d %H:%M:%S").to_string())
                            .unwrap_or_default();
                        ui.label(RichText::new(name).color(colors.text_muted));
                        ui.label(RichText::new(date).monospace().size(12.0));
                        ui.add_space(10.0);
                    }
                });
            }
            ui.add_space(4.0);
            ui.columns(2, |cols| {
                for (col, (title, value)) in cols.iter_mut().zip([
                    (t.dc_jwt_header, &jwt.header),
                    (t.dc_jwt_payload, &jwt.payload),
                ]) {
                    col.label(RichText::new(title).color(colors.text_muted));
                    let pretty = indented(&serde_json::to_string_pretty(value).unwrap_or_default());
                    col.add(egui::Label::new(RichText::new(pretty).monospace().size(12.0)).wrap());
                }
            });
        });
}

/// The text with the spaces that start each line made non-breaking, so
/// that wrapping keeps them.
fn indented(text: &str) -> String {
    text.lines()
        .map(|l| {
            let body = l.trim_start_matches(' ');
            "\u{a0}".repeat(l.len() - body.len()) + body
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn line(ui: &mut Ui, color: Color32, text: &str, colors: &Palette) {
    ui.horizontal_top(|ui| {
        let (r, _) = ui.allocate_exact_size(egui::vec2(8.0, 14.0), egui::Sense::hover());
        ui.painter()
            .circle_filled(egui::pos2(r.center().x, r.top() + 8.0), 3.5, color);
        ui.add(egui::Label::new(RichText::new(text).color(colors.text)).wrap());
    });
}

/// What the model answered.
fn answer(ui: &mut Ui, job: &AiJob, t: &'static Strings, colors: &Palette) {
    if let Some(e) = &job.error {
        ui.label(RichText::new(e).color(colors.error));
        return;
    }
    if job.answer.is_empty() {
        ui.horizontal(|ui| {
            crate::spinner::spinner(ui);
            ui.label(RichText::new(t.sc_thinking).color(colors.text_muted));
        });
        return;
    }
    Frame::new()
        .fill(mix(colors.background, colors.accent, 0.06))
        .corner_radius(6)
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let blocks = crate::markdown::parse(&job.answer);
            crate::markdown::inline(ui, &blocks, colors, t, &mut |_, _, _| {});
        });
}
