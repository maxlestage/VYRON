//! Decoder: a pasted text with its layers of encoding taken off one by
//! one, the JSON Web Token it may be and what is wrong with it, the kind of
//! hash it looks like, the date behind a number, and its own hashes
//! (`vyron-security`). The model, on request, explains what it holds and how
//! to protect it.

use egui::{Color32, Frame, Margin, RichText, ScrollArea, Ui};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_panel::ai_job::AiJob;
use vyron_panel::host::Host;
use vyron_panel::look::{Palette, mix};
use vyron_panel::modal::{self, chip};
use vyron_panel::tool::Tool;
use vyron_security::decoder::{self, Jwt, JwtWarning, Layer, Step};

/// How much of the input is read (the rest is left out), but for its
/// hashes: those of a part would be those of another text.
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
            hashes: decoder::hashes(input),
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

impl DecoderState {
    /// Opens the Decoder.
    fn show_decoder(&mut self, _host: &mut dyn Host) {
        self.open = true;
        self.focus = true;
    }

    /// Forgets what was made from the text before, now that it changed: its
    /// encoding, and the answer about it. An answer still on its way stops.
    fn forget_made(&mut self) {
        self.encoded = None;
        self.ai = None;
    }

    /// Takes what the model answers.
    fn decoder_poll(&mut self, _host: &mut dyn Host) {
        if let Some(job) = &mut self.ai {
            job.poll();
        }
    }

    /// Asks the model what the input holds and how to protect it.
    fn ask_decoder_ai(&mut self, host: &mut dyn Host) {
        let t = host.strings();
        let q = question(self.analysis(), t);
        let job = host.ask_ai(t.dc_ai_system, q);
        self.ai = Some(job);
    }
}

impl Tool for DecoderState {
    fn is_open(&self) -> bool {
        self.open
    }

    fn show(&mut self, host: &mut dyn Host) {
        self.show_decoder(host);
    }

    fn leave(&mut self, _host: &mut dyn Host, _left: &std::path::Path) {
        // It is tied to no project.
    }

    fn poll(&mut self, host: &mut dyn Host) {
        self.decoder_poll(host);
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

/// The window of the Decoder.
fn window(
    me: &mut DecoderState,
    host: &mut dyn Host,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) -> bool {
    if !me.open {
        return false;
    }
    let mut closed = false;
    let answer = host.answer_view();
    let mut asked = Asked::default();
    let count = me.analysis().layers.len();
    let subtitle = if count > 0 {
        fill(t.dc_layers_count, &[&count])
    } else {
        String::new()
    };
    let state = &mut *me;
    let header = modal::show(
        ctx,
        "vyron-decoder",
        t,
        colors,
        (vyron_panel::icons::KEY, t.dc_title, &subtitle),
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
            let mut changed = false;
            ScrollArea::vertical()
                .id_salt("vyron-decoder-input")
                .max_height(110.0)
                .show(ui, |ui| {
                    let r = ui.add(edit);
                    if std::mem::take(&mut state.focus) {
                        r.request_focus();
                    }
                    changed = r.changed();
                });
            if changed {
                state.forget_made();
            }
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
                                vyron_panel::icons::SPARKLE,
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
        let text = decoder::encode(step, &me.input);
        me.encoded = Some((step, text));
    }
    if let Some(input) = asked.input {
        me.input = input;
        me.forget_made();
    }
    if asked.ai {
        me.ask_decoder_ai(host);
    }
    if let Some(text) = asked.copy {
        ctx.copy_text(text);
        host.say(Level::Info, t.dc_copied.to_owned());
    }
    if header.close {
        me.open = false;
        if let Some(job) = &mut me.ai {
            job.stop();
        }
        closed = true;
    }
    closed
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::Stage;
    use vyron_panel::fake::Fake;

    /// What the field shows before anything is pasted.
    const HINT: &str = "A token, a cookie, a URL, an encoded value, a hash…";

    #[test]
    fn the_layers_come_off_one_by_one_and_one_becomes_the_input() {
        let mut stage = Stage::<DecoderState>::open(Fake::default());
        let inner = "name=Nora%20Petit";
        stage.write(HINT, &decoder::encode(Step::Base64, inner));
        stage.assert_shows(&[
            "Layers taken off: 2",
            "1. Base64",
            inner,
            "2. URL",
            "name=Nora Petit",
        ]);
        // The first layer as the input: the second is alone.
        stage.click("Use as input");
        assert_eq!(stage.view().input, inner);
        stage.assert_shows(&["Layers taken off: 1", "1. URL"]);
        stage.assert_hides(&["Base64 ", "2. URL"]);

        stage.write(inner, "abc");
        stage.assert_shows(&[
            "No encoding recognised",
            "900150983cd24fb0d6963f7d28e17f72",
            "a9993e364706816aba3e25717850c26c9cd0d89d",
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        ]);
        stage.click("Hex");
        stage.assert_shows(&["Encoded as Hex", "616263"]);
        stage.click("Clear");
        stage.assert_shows(&[HINT]);
        stage.assert_hides(&["616263", "900150983cd24fb0d6963f7d28e17f72"]);
    }

    #[test]
    fn a_hash_and_a_date_are_recognised() {
        let mut stage = Stage::<DecoderState>::open(Fake::default());
        stage.write(HINT, "1700000000");
        stage.assert_shows(&["This number is a date: 2023-11-14 22:13:20 (UTC)"]);
        stage.assert_hides(&["Looks like a hash:"]);
        let sha1 = "a9993e364706816aba3e25717850c26c9cd0d89d";
        stage.write("1700000000", sha1);
        stage.assert_shows(&["Looks like a hash:", "too fast for passwords"]);
        assert!(stage.texts().iter().filter(|t| *t == "SHA-1").count() == 2);
        stage.assert_hides(&["This number is a date"]);
    }

    #[test]
    fn a_token_shows_its_claims_and_its_faults_and_the_model_is_asked_about_them() {
        // Built here, so that this file holds no real-looking token.
        let part = |json: &str| decoder::encode(Step::Base64Url, json);
        let token = format!(
            "{}.{}.{}",
            part(r#"{"alg":"HS256"}"#),
            part(r#"{"sub":"nora","iat":1690000000,"exp":1700000000}"#),
            part("signed")
        );
        let host = Fake {
            answer: "A session that ended in 2023.".to_owned(),
            ..Fake::default()
        };
        let mut stage = Stage::<DecoderState>::open(host);
        stage.write(HINT, &format!("Cookie: session={token}"));
        let faults = [
            "Expired since 2023-11-14 22:13 (UTC).",
            "Signed with a shared secret (HS256)",
        ];
        stage.assert_shows(&faults);
        stage.assert_shows(&[
            "Algorithm HS256 · signature of 6 bytes",
            "2023-07-22 04:26:40",
            "2023-11-14 22:13:20",
            "\"sub\": \"nora\"",
        ]);
        stage.assert_hides(&["No signature", "No expiry date"]);

        stage.click(Fake::default().strings().sc_explain_ai);
        stage.assert_shows(&["A session that ended in 2023."]);
        let asked = stage.host().asked.clone();
        assert_eq!(asked.len(), 1);
        assert!(asked[0].contains(r#""sub":"nora""#), "{asked:?}");
        for fault in faults {
            assert!(asked[0].contains(fault), "{asked:?}");
        }
    }

    #[test]
    fn the_hashes_are_those_of_the_whole_text_however_long() {
        let mut stage = Stage::<DecoderState>::open(Fake::default());
        stage.write(HINT, &"a".repeat(65_546));
        // As `sha256sum` gives it.
        stage.assert_shows(&["60a6f1743f9405aa728afbe26ac3b294914341e6aa867f4542c5c116cb816a4f"]);
    }

    #[test]
    fn an_answer_goes_with_the_text_it_was_about() {
        let host = Fake {
            answer: "The name of a person.".to_owned(),
            ..Fake::default()
        };
        let explain = host.strings().sc_explain_ai;
        let answer = ["The name of a person."];
        let mut stage = Stage::<DecoderState>::open(host);
        let inner = "name=Nora%20Petit";
        let ask = |stage: &mut Stage<DecoderState>| {
            stage.click(explain);
            stage.assert_shows(&answer);
        };
        stage.write(HINT, "abc");
        ask(&mut stage);
        // Another text typed.
        stage.write("abc", &decoder::encode(Step::Base64, inner));
        stage.assert_hides(&answer);
        ask(&mut stage);
        // A layer taken as the input.
        stage.click("Use as input");
        assert_eq!(stage.view().input, inner);
        stage.assert_hides(&answer);
        ask(&mut stage);
        // Nothing any more.
        stage.click("Clear");
        stage.assert_hides(&answer);
    }

    #[test]
    fn an_encoding_goes_with_the_text_it_was_made_from() {
        let mut stage = Stage::<DecoderState>::open(Fake::default());
        stage.write(HINT, "abc");
        stage.click("Hex");
        stage.assert_shows(&["Encoded as Hex", "616263"]);
        stage.write("abc", "Nora");
        stage.assert_hides(&["Encoded as Hex", "616263"]);
        stage.click("Hex");
        stage.assert_shows(&["Encoded as Hex", "4e6f7261"]);
    }
}
