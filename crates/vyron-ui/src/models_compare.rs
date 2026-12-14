//! Compare models: one request sent to several models at once, their
//! answers side by side with the time and the cost of each.

use crate::look::{Palette, mix};
use crate::modal::{self, chip};
use crate::workbench::Workbench;
use egui::{Frame, Margin, RichText, ScrollArea, Ui};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_panels::ai::{money, price_of, provider_name};
use vyron_panels::models_compare::{Cost, Lane, MOST, Pick, first_picks};

impl Workbench {
    /// Opens the comparison, with the question being written in the
    /// assistant if there is one.
    pub(crate) fn show_compare_models(&mut self) {
        let c = &mut self.ai_tools.compare;
        c.open = true;
        if c.picks.is_empty() {
            c.picks = first_picks(&self.settings.ai);
        }
        if c.question.trim().is_empty() {
            c.question = self.assistant.input.trim().to_owned();
        }
    }

    /// Sends the question to every model chosen.
    pub(crate) fn compare_send(&mut self) {
        let t = self.strings();
        let picks = self.ai_tools.compare.picks.clone();
        let providers = picks
            .iter()
            .map(|pick| {
                let mut ai = self.settings.ai.clone();
                ai.provider = pick.provider.clone();
                ai.models
                    .insert(pick.provider.clone(), pick.model.trim().to_owned());
                let provider = self.provider_of(&ai);
                let entry = provider.entry;
                let models = if self.settings.ai.provider == pick.provider {
                    &self.assistant.models
                } else {
                    &vyron_panels::ai::Models::Unknown
                };
                let price = price_of(entry.id, models, &provider.model);
                let ready = if entry.needs_key && provider.key.is_none() {
                    Err(fill(t.ai_key_missing, &[&entry.name, &entry.key_variable]))
                } else {
                    Ok(())
                };
                (provider, price, ready)
            })
            .collect();
        let repaint = self.repaint.clone();
        self.ai_tools
            .compare
            .start(t.ai_system, providers, move || {
                if let Some(ctx) = repaint.get() {
                    ctx.request_repaint();
                }
            });
    }

    /// The assistant uses the model of this answer from now on.
    fn compare_use(&mut self, lane: usize) {
        let Some(l) = self.ai_tools.compare.lanes.get(lane) else {
            return;
        };
        let provider = l.provider.entry.id.to_owned();
        let model = l.provider.model.clone();
        let shown = label(l, self.strings());
        self.change_settings(|s| {
            s.ai.provider = provider.clone();
            s.ai.models.insert(provider, model);
        });
        let t = self.strings();
        self.say(Level::Info, fill(t.mc_using, &[&shown]));
    }
}

/// The provider and the model of an answer, for a person.
fn label(lane: &Lane, t: &Strings) -> String {
    let name = provider_name(lane.provider.entry, t);
    if lane.provider.model.is_empty() {
        name
    } else {
        format!("{name} · {}", lane.provider.model)
    }
}

/// Seconds, with one decimal.
fn seconds(d: std::time::Duration, t: &Strings) -> String {
    vyron_panels::ai::decimal(d.as_secs_f64(), 1, t) + " s"
}

/// What a window asks the workbench to do.
#[derive(Default)]
struct Asked {
    send: bool,
    stop: bool,
    copy: Option<String>,
    use_model: Option<usize>,
}

/// The window.
pub fn window(wb: &mut Workbench, ctx: &egui::Context, t: &'static Strings, colors: &Palette) {
    if !wb.ai_tools.compare.open {
        return;
    }
    wb.ai_tools.compare.poll();
    let mut asked = Asked::default();
    let c = &mut wb.ai_tools.compare;
    let header = modal::show(
        ctx,
        "vyron-compare-models",
        t,
        colors,
        (crate::icons::SPLIT, t.mc_title, ""),
        (1200.0, 780.0),
        None,
        |ui| {
            ui.label(
                RichText::new(t.mc_intro)
                    .size(12.0)
                    .color(colors.text_muted),
            );
            ui.add_space(6.0);
            ui.add(
                egui::TextEdit::multiline(&mut c.question)
                    .hint_text(t.mc_question_hint)
                    .desired_rows(3)
                    .desired_width(f32::INFINITY),
            );
            ui.add_space(4.0);
            // The models: a provider and a name each.
            let mut remove = None;
            let many = c.picks.len() > 1;
            for (i, pick) in c.picks.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    picker(ui, i, pick, t);
                    ui.add(
                        egui::TextEdit::singleline(&mut pick.model)
                            .hint_text(t.mc_model_hint)
                            .desired_width(280.0),
                    );
                    if many
                        && ui
                            .small_button(crate::icons::CLOSE)
                            .on_hover_text(t.mc_remove)
                            .clicked()
                    {
                        remove = Some(i);
                    }
                });
            }
            if let Some(i) = remove {
                c.picks.remove(i);
            }
            ui.horizontal(|ui| {
                if c.picks.len() < MOST
                    && ui
                        .button(format!("{}  {}", crate::icons::ADD, t.mc_add))
                        .clicked()
                {
                    let provider = c
                        .picks
                        .last()
                        .map(|p| p.provider.clone())
                        .unwrap_or_default();
                    c.picks.push(Pick {
                        provider,
                        model: String::new(),
                    });
                }
                let ok = !c.question.trim().is_empty() && !c.picks.is_empty() && !c.writing();
                if crate::ai_tools::primary(
                    ui,
                    ok,
                    format!("{}  {}", crate::icons::SPARKLE, t.mc_send),
                    colors,
                ) {
                    asked.send = true;
                }
                if c.writing()
                    && ui
                        .button(format!("{}  {}", crate::icons::STOP, t.mc_stop))
                        .clicked()
                {
                    asked.stop = true;
                }
            });
            if c.lanes.is_empty() {
                return;
            }
            ui.add_space(8.0);
            let (fastest, cheapest) = c.best();
            let n = c.lanes.len();
            ui.columns(n, |cols| {
                for (i, (ui, lane)) in cols.iter_mut().zip(&c.lanes).enumerate() {
                    column(
                        ui,
                        i,
                        lane,
                        (fastest == Some(i), cheapest == Some(i)),
                        t,
                        colors,
                        &mut asked,
                    );
                }
            });
        },
    );
    if asked.send {
        wb.compare_send();
    }
    if asked.stop {
        wb.ai_tools.compare.stop();
    }
    if let Some(text) = asked.copy {
        ctx.copy_text(text);
        wb.say(Level::Info, t.gm_copied.to_owned());
    }
    if let Some(i) = asked.use_model {
        wb.compare_use(i);
    }
    if header.close {
        wb.ai_tools.compare.stop();
        wb.ai_tools.compare.open = false;
        wb.focus_editor = true;
    }
}

/// The choice of the provider of a model.
fn picker(ui: &mut Ui, i: usize, pick: &mut Pick, t: &Strings) {
    let name = ui.label(fill(t.mc_model_n, &[&(i + 1)]));
    let entry = vyron_ai::find(&pick.provider);
    egui::ComboBox::from_id_salt(("vyron-compare-provider", i))
        .selected_text(provider_name(entry, t))
        .width(200.0)
        .height(420.0)
        .show_ui(ui, |ui| {
            for e in vyron_ai::CATALOG {
                if ui
                    .selectable_label(e.id == entry.id, provider_name(e, t))
                    .clicked()
                {
                    pick.provider = e.id.to_owned();
                }
            }
        })
        .response
        .labelled_by(name.id);
}

/// The answer of one model: its time, its tokens, its cost, then the text.
fn column(
    ui: &mut Ui,
    i: usize,
    lane: &Lane,
    (fastest, cheapest): (bool, bool),
    t: &'static Strings,
    colors: &Palette,
    asked: &mut Asked,
) {
    Frame::new()
        .fill(mix(colors.surface, colors.accent, 0.04))
        .corner_radius(8)
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(egui::Label::new(RichText::new(label(lane, t)).strong().size(13.0)).truncate());
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if fastest {
                    chip(ui, t.mc_fastest, colors.success, colors);
                }
                if cheapest {
                    chip(ui, t.mc_cheapest, colors.accent, colors);
                }
            });
            let mut facts = Vec::new();
            if let Some(d) = lane.first {
                facts.push(fill(t.mc_first, &[&seconds(d, t)]));
            }
            if let Some(d) = lane.took {
                facts.push(fill(t.mc_took, &[&seconds(d, t)]));
            }
            if let Some((input, output, guessed)) = lane.usage {
                let about = if guessed { "≈ " } else { "" };
                facts.push(format!("{about}{}", fill(t.mc_tokens, &[&input, &output])));
            }
            if lane.took.is_some() && lane.error.is_none() {
                facts.push(match lane.cost() {
                    Cost::Free => t.mc_free.to_owned(),
                    Cost::Paid(c, guessed) => {
                        format!("{}{}", if guessed { "≈ " } else { "" }, money(c, t))
                    }
                    Cost::Unknown => t.mc_unknown_price.to_owned(),
                });
            }
            ui.label(
                RichText::new(facts.join(" · "))
                    .size(11.5)
                    .color(colors.text_muted),
            );
            if let Some(e) = &lane.error {
                ui.add(egui::Label::new(RichText::new(e).color(colors.error)).wrap());
                return;
            }
            if lane.text.is_empty() {
                ui.horizontal(|ui| {
                    crate::spinner::spinner(ui);
                    let what = if lane.thinking.is_empty() {
                        t.ai_writing
                    } else {
                        t.ai_thinking
                    };
                    ui.label(RichText::new(what).color(colors.text_muted));
                });
                return;
            }
            if !lane.writing() {
                ui.horizontal(|ui| {
                    if ui
                        .button(format!("{}  {}", crate::icons::CHECK, t.mc_use))
                        .clicked()
                    {
                        asked.use_model = Some(i);
                    }
                    if ui
                        .button(crate::icons::COPY)
                        .on_hover_text(t.ax_copy)
                        .clicked()
                    {
                        asked.copy = Some(lane.text.clone());
                    }
                });
            }
            ScrollArea::vertical()
                .id_salt(("vyron-compare-answer", i))
                .auto_shrink([false, false])
                .max_height(ui.available_height().max(200.0))
                .show(ui, |ui| {
                    let blocks = crate::markdown::parse(&lane.text);
                    crate::markdown::inline(ui, &blocks, colors, t, &mut |_, _, _| {});
                });
        });
}
