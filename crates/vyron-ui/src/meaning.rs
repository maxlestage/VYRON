//! The window of the search by meaning: a question in plain words, the
//! model that answers and where the code goes, then the nearest pieces of
//! code, each one click from its line.

use crate::look::{Palette, mix, strong};
use crate::modal;
use crate::workbench::Workbench;
use egui::{Id, Margin, RichText, ScrollArea, Sense, TextEdit, Ui, WidgetInfo, pos2, vec2};
use std::collections::HashMap;
use std::path::Path;
use vyron_agent::semantic::MOST_PIECES;
use vyron_ai::Provider;
use vyron_core::i18n::fill;
use vyron_core::{Language, Strings};
use vyron_panel::chrome::primary;
use vyron_panels::ai::{decimal, provider_name};
use vyron_panels::meaning::{Ask, Hit, Meaning, OLLAMA_MODEL, Setup, line_now, relative};

impl Workbench {
    /// Opens the search by meaning.
    pub(crate) fn show_meaning(&mut self) {
        let root = self.explorer.tree.as_ref().map(|t| t.root().to_path_buf());
        self.understand.meaning.show(root);
        if self.embeddings_provider().is_none() {
            self.understand.meaning.setup = Some(self.meaning_setup());
        }
    }

    /// The choice of the model, on the one in use; at first, on Ollama: the
    /// code stays on this computer.
    fn meaning_setup(&self) -> Setup {
        let ai = &self.config.settings.ai;
        let (provider, model) = match self.embeddings_provider() {
            Some(p) => (p.entry.id.to_owned(), p.model),
            None => ("ollama".to_owned(), ai.embeddings.trim().to_owned()),
        };
        let model = if model.is_empty() {
            OLLAMA_MODEL.to_owned()
        } else {
            model
        };
        Setup::on(provider, model)
    }

    /// Searches the question written.
    pub(crate) fn meaning_search(&mut self) {
        let Some(root) = self.understand.meaning.root.clone() else {
            return;
        };
        let Some(provider) = self.embeddings_provider() else {
            self.understand.meaning.setup = Some(self.meaning_setup());
            return;
        };
        if provider.entry.needs_key && provider.key.is_none() {
            // Where the key is asked.
            self.understand.meaning.setup = Some(self.meaning_setup());
            return;
        }
        // The files open with changes are searched as they are in the editor.
        let open: HashMap<String, String> = self
            .docs
            .iter()
            .filter(|d| d.is_dirty())
            .filter_map(|d| Some((relative(&root, d.path.as_ref()?)?, d.buffer.text())))
            .collect();
        let under = root.join(vyron_panels::meaning::folder(
            &self.understand.meaning.under,
        ));
        self.understand.meaning.unread = self.unread().under(&under);
        let file = self.embeddings_file(&root, &provider);
        let ask = Ask {
            exclude: self.explorer.exclude.clone(),
            file: Box::new(file),
            open,
            provider,
            root,
        };
        self.understand.meaning.start(ask, &self.repaint);
    }

    /// Takes what the search found.
    pub(crate) fn meaning_poll(&mut self) {
        let t = self.strings();
        let lost = fill(t.task_lost, &[&t.bm_title]);
        self.understand.meaning.poll(&lost);
    }

    /// The provider of the choice under way, as the settings reach it.
    fn meaning_chosen(&self, setup: &Setup) -> Provider {
        let mut ai = self.config.settings.ai.clone();
        ai.provider.clone_from(&setup.provider);
        Provider {
            model: setup.model.trim().to_owned(),
            ..self.provider_of(&ai)
        }
    }

    /// Keeps the key typed, if any, for the provider of the choice under
    /// way; whether it could.
    fn meaning_key(&mut self) -> bool {
        let Some(setup) = &mut self.understand.meaning.setup else {
            return false;
        };
        if setup.key.trim().is_empty() {
            return true;
        }
        let key = std::mem::take(&mut setup.key);
        let provider = setup.provider.clone();
        let kept = self.config.keys.set(&provider, Some(key.trim()));
        let error = kept.err().map(|e| {
            let why = self.key_not_kept(&e);
            match self.config.keys.is_for_now(&provider) {
                true => format!("{}. {why}", self.strings().ai_key_for_now),
                false => why,
            }
        });
        let Some(setup) = &mut self.understand.meaning.setup else {
            return false;
        };
        setup.key_error = error;
        setup.unlist();
        setup.key_error.is_none()
    }

    /// Opens the file of a piece found, on its code.
    fn meaning_open(&mut self, hit: &Hit) {
        let Some(root) = self.understand.meaning.root.clone() else {
            return;
        };
        let path = root.join(&hit.path);
        let open = self
            .docs
            .iter()
            .find(|d| d.path.as_ref().and_then(|p| relative(&root, p)).as_ref() == Some(&hit.path))
            .map(|d| d.buffer.text());
        let text = open.or_else(|| {
            let bytes = std::fs::read(&path).ok()?;
            Some(vyron_filesystem::text::decode(&bytes).ok()?.text)
        });
        let line = line_now(&text.unwrap_or_default(), hit);
        self.understand.meaning.close();
        self.open_at(path, line, 0);
        self.focus_editor = true;
    }

    /// The model chosen answers from now on; none, when it is empty.
    fn meaning_use(&mut self, provider: String, model: String) {
        let same = self
            .embeddings_provider()
            .is_some_and(|p| p.entry.id == provider && p.model == model);
        if same {
            self.understand.meaning.setup = None;
            self.understand.meaning.focus = true;
            return;
        }
        self.change_settings(|s| {
            s.ai.embeddings = model;
            s.ai.embeddings_provider = provider;
        });
        let m = &mut self.understand.meaning;
        m.setup = None;
        m.model_changed();
        m.focus = true;
    }
}

/// What the window asks the workbench to do.
#[derive(Default)]
struct Asked {
    search: bool,
    stop: bool,
    change: bool,
    list: bool,
    choose: bool,
    /// Keep the key typed.
    key: bool,
    /// Use no model any more.
    none: bool,
    /// Leave the choice as it was.
    back: bool,
    open: Option<Hit>,
}

/// What the choice of the model shows besides it.
struct Chosen {
    /// The provider being chosen, as it would be asked.
    provider: Provider,
    /// A model is in use: the choice can be left.
    can_leave: bool,
    /// The model being chosen has answered already.
    answered: bool,
}

/// The window.
pub fn window(wb: &mut Workbench, ctx: &egui::Context, t: &'static Strings, colors: &Palette) {
    if !wb.understand.meaning.open {
        return;
    }
    // Another project was opened meanwhile: it starts again on it.
    let root = wb.explorer.tree.as_ref().map(|t| t.root().to_path_buf());
    if wb.understand.meaning.root != root {
        wb.show_meaning();
    }
    let in_use = wb.embeddings_provider();
    let destination = in_use.as_ref().map(|p| destination(p, t));
    let chosen = wb.understand.meaning.setup.as_ref().map(|setup| {
        let provider = wb.meaning_chosen(setup);
        Chosen {
            can_leave: in_use.is_some(),
            answered: wb.understand.meaning.answered() && in_use.as_ref() == Some(&provider),
            provider,
        }
    });
    let escape = ctx.input(|i| i.key_pressed(egui::Key::Escape));
    let list_open = egui::Popup::is_any_open(ctx);
    let mut asked = Asked::default();
    wb.say_unread(ctx, &wb.understand.meaning.unread);
    let m = &mut wb.understand.meaning;
    let header = modal::show(
        ctx,
        "vyron-meaning",
        t,
        colors,
        (crate::icons::SEARCH, t.bm_title, ""),
        (980.0, 760.0),
        None,
        |ui| {
            if m.root.is_none() {
                ui.label(RichText::new(t.tm_no_folder).color(colors.text_muted));
                return;
            }
            ui.label(
                RichText::new(t.bm_intro)
                    .size(12.0)
                    .color(colors.text_muted),
            );
            ui.add_space(8.0);
            if let (Some(setup), Some(chosen)) = (&mut m.setup, &chosen) {
                let focus = std::mem::take(&mut m.focus);
                choice(ui, setup, chosen, focus, t, colors, &mut asked);
                return;
            }
            question(ui, m, t, colors, &mut asked);
            if let Some(text) = &destination {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(text).size(11.5).color(colors.text_muted));
                    if ui
                        .small_button(RichText::new(t.bm_change).size(11.5))
                        .clicked()
                    {
                        asked.change = true;
                    }
                });
            }
            ui.add_space(8.0);
            found(ui, m, t, colors, &mut asked);
        },
    );
    if escape && list_open {
        // Escape closed the list of the providers, not the window.
        return;
    }
    if asked.back || (escape && chosen.is_some_and(|c| c.can_leave)) {
        wb.understand.meaning.setup = None;
        wb.understand.meaning.focus = true;
        return;
    }
    if header.close {
        wb.understand.meaning.close();
        wb.focus_editor = true;
        return;
    }
    if asked.stop {
        wb.understand.meaning.stop();
    }
    if asked.search {
        wb.meaning_search();
    }
    if asked.change {
        wb.understand.meaning.setup = Some(wb.meaning_setup());
        wb.understand.meaning.focus = true;
    }
    if asked.key {
        wb.meaning_key();
    }
    if asked.none {
        wb.meaning_use(String::new(), String::new());
        wb.understand.meaning.setup = Some(wb.meaning_setup());
    }
    if asked.list
        && let Some(setup) = &wb.understand.meaning.setup
    {
        let provider = wb.meaning_chosen(setup);
        let repaint = wb.repaint.clone();
        if let Some(setup) = &mut wb.understand.meaning.setup {
            setup.list(provider, &repaint);
        }
    }
    // A key typed and not added yet is not lost.
    if asked.choose
        && wb.meaning_key()
        && let Some(setup) = &wb.understand.meaning.setup
    {
        let (provider, model) = (setup.provider.clone(), setup.model.trim().to_owned());
        wb.meaning_use(provider, model);
    }
    if let Some(hit) = asked.open {
        wb.meaning_open(&hit);
    }
}

/// Where the code goes with this model, in a sentence. Only a program made
/// to run models here is said to keep it: another one on this computer may
/// pass it on, and so does Ollama for the models of its cloud.
fn destination(p: &Provider, t: &Strings) -> String {
    let name = provider_name(p.entry, t);
    if vyron_ai::stays_here(p) {
        fill(t.bm_local, &[&p.model, &name])
    } else if vyron_ai::in_ollama_cloud(p) {
        fill(t.bm_remote, &[&p.model, &name, &"https://ollama.com"])
    } else {
        fill(t.bm_remote, &[&p.model, &name, &p.endpoint])
    }
}

/// The question, the folder, and the button that searches, or stops.
fn question(ui: &mut Ui, m: &mut Meaning, t: &Strings, colors: &Palette, asked: &mut Asked) {
    let ready = !m.question.trim().is_empty();
    let id = Id::unique("vyron-meaning-question");
    let r = ui.add(
        TextEdit::singleline(&mut m.question)
            .hint_text(t.bm_hint)
            .font(egui::FontId::proportional(15.0))
            .desired_width(f32::INFINITY)
            .margin(Margin::symmetric(8, 7))
            .id(id),
    );
    if std::mem::take(&mut m.focus) {
        r.request_focus();
    }
    let enter = |ui: &Ui, r: &egui::Response| {
        r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
    };
    let mut go = enter(ui, &r);
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        let name = ui.label(RichText::new(t.bm_under).size(12.0));
        let r = ui
            .add(
                TextEdit::singleline(&mut m.under)
                    .hint_text(t.bm_under_hint)
                    .desired_width(240.0),
            )
            .labelled_by(name.id);
        go |= enter(ui, &r);
        if m.searching() {
            if ui
                .button(format!("{}  {}", crate::icons::STOP, t.mc_stop))
                .clicked()
            {
                asked.stop = true;
            }
        } else {
            let label = format!("{}  {}", crate::icons::SEARCH, t.bm_search);
            go |= primary(ui, ready, label, colors);
        }
    });
    if go {
        // The keyboard stays there, to ask again or go on to the answers.
        ui.memory_mut(|m| m.request_focus(id));
    }
    asked.search = go && ready;
}

/// The choice of the model, and of who runs it.
fn choice(
    ui: &mut Ui,
    setup: &mut Setup,
    chosen: &Chosen,
    focus: bool,
    t: &Strings,
    colors: &Palette,
    asked: &mut Asked,
) {
    let keyless = chosen.provider.entry.needs_key && chosen.provider.key.is_none();
    ui.label(t.bm_setup);
    ui.add_space(8.0);
    let entry = vyron_ai::find(&setup.provider);
    ui.horizontal_wrapped(|ui| {
        let name = ui.label(t.bm_provider);
        egui::ComboBox::from_id_salt("vyron-meaning-provider")
            .selected_text(provider_name(entry, t))
            .width(200.0)
            .height(420.0)
            .show_ui(ui, |ui| {
                for e in vyron_ai::CATALOG.iter().filter(|e| vyron_ai::embeds(e)) {
                    if ui
                        .selectable_label(e.id == entry.id, provider_name(e, t))
                        .clicked()
                        && e.id != entry.id
                    {
                        setup.provider = e.id.to_owned();
                        setup.model = if e.id == "ollama" {
                            OLLAMA_MODEL.to_owned()
                        } else {
                            String::new()
                        };
                        setup.forget();
                    }
                }
            })
            .response
            .labelled_by(name.id);
        let name = ui.label(t.bm_model);
        let r = ui
            .add(TextEdit::singleline(&mut setup.model).desired_width(260.0))
            .labelled_by(name.id);
        if focus {
            r.request_focus();
        }
        if keyless {
            // Without its key, it lists nothing.
        } else if setup.listing() {
            crate::spinner::spinner(ui);
        } else if ui.button(t.bm_list).clicked() {
            asked.list = true;
        }
    });
    match &setup.offered {
        Some(Ok(models)) if models.is_empty() => {
            let text = fill(t.bm_none_listed, &[&provider_name(entry, t)]);
            ui.label(RichText::new(text).size(12.0).color(colors.warning));
        }
        Some(Ok(models)) => {
            let clicked = ui.horizontal_wrapped(|ui| {
                models
                    .iter()
                    .filter(|m| ui.selectable_label(setup.is_chosen(m), *m).clicked())
                    .last()
                    .cloned()
            });
            if let Some(m) = clicked.inner {
                setup.model = m;
            }
        }
        Some(Err(e)) => {
            ui.add(egui::Label::new(RichText::new(t.plain(e)).color(colors.error)).wrap());
        }
        None => {}
    }
    if !entry.key_variable.is_empty() {
        // Shown too when there is one: it may be wrong.
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            let hint = if chosen.provider.key.is_some() {
                t.ai_key_saved
            } else {
                t.ai_key_paste
            };
            ui.add(
                TextEdit::singleline(&mut setup.key)
                    .password(true)
                    .hint_text(hint)
                    .desired_width(380.0),
            )
            .widget_info(|| WidgetInfo::labeled(egui::Role::PasswordInput, true, t.l_ai_key));
            let ready = !setup.key.trim().is_empty();
            if ui
                .add_enabled(ready, egui::Button::new(t.ai_add_key))
                .clicked()
            {
                asked.key = true;
            }
            if !entry.key_url.is_empty() {
                ui.hyperlink_to(RichText::new(t.ai_get_key).size(12.0), entry.key_url);
            }
        });
        if let Some(e) = &setup.key_error {
            ui.add(egui::Label::new(RichText::new(t.plain(e)).color(colors.error)).wrap());
        }
    }
    let here = vyron_ai::is_local(&chosen.provider.endpoint);
    let there = setup.has_it() || chosen.answered;
    if entry.id == "ollama" && here && !setup.model.trim().is_empty() && !there {
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(t.bm_pull).size(12.0).color(colors.text_muted));
            let command = format!("ollama pull {}", setup.model.trim());
            ui.label(RichText::new(command).monospace().size(12.0));
        });
    }
    let ready = !setup.model.trim().is_empty();
    if ready {
        // Where the code would go, before it is chosen.
        ui.add_space(4.0);
        let text = destination(&chosen.provider, t);
        ui.label(RichText::new(text).size(12.0).color(colors.text_muted));
    }
    ui.add_space(10.0);
    ui.horizontal_wrapped(|ui| {
        let label = format!("{}  {}", crate::icons::CHECK, t.bm_use);
        let keyless = keyless && setup.key.trim().is_empty();
        if primary(ui, ready && !keyless, label, colors) {
            asked.choose = true;
        }
        if chosen.can_leave {
            asked.back = ui.button(t.cancel).clicked();
            asked.none = ui.button(t.bm_none).clicked();
        }
    });
}

/// How the search goes, then what it found.
fn found(ui: &mut Ui, m: &Meaning, t: &Strings, colors: &Palette, asked: &mut Asked) {
    let muted = |text: String| RichText::new(text).size(12.0).color(colors.text_muted);
    if m.searching() {
        ui.horizontal(|ui| {
            crate::spinner::spinner(ui);
            ui.label(muted(match m.sent {
                None => t.bm_reading.to_owned(),
                Some((n, of)) if n < of => fill(t.bm_sending, &[&t.count(n), &t.count(of)]),
                Some(_) => t.bm_asking.to_owned(),
            }));
        });
        if let Some((n, of)) = m.sent {
            let part = n as f32 / of.max(1) as f32;
            ui.add(egui::ProgressBar::new(part).desired_height(6.0));
        }
        return;
    }
    if let Some(e) = &m.error {
        ui.add(egui::Label::new(RichText::new(t.plain(e)).color(colors.error)).wrap());
        return;
    }
    let Some(answer) = &m.answer else {
        return;
    };
    if answer.searched == 0 {
        ui.label(muted(t.bm_empty.to_owned()));
        return;
    }
    ui.label(muted(if answer.searched == 1 {
        fill(t.bm_found_one, &[&answer.question])
    } else {
        fill(t.bm_found, &[&answer.question, &t.count(answer.searched)])
    }));
    if answer.left_out {
        let text = fill(t.bm_left_out, &[&t.count(MOST_PIECES)]);
        ui.label(RichText::new(text).size(12.0).color(colors.warning));
    }
    ui.add_space(4.0);
    ScrollArea::vertical()
        .id_salt("vyron-meaning-found")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for hit in &answer.hits {
                if card(ui, hit, t, colors) {
                    asked.open = Some(hit.clone());
                }
                ui.add_space(8.0);
            }
        });
}

/// A piece of code found; whether it was clicked.
fn card(ui: &mut Ui, hit: &Hit, t: &Strings, colors: &Palette) -> bool {
    let language = Language::from_path(Path::new(&hit.path));
    let job = crate::markdown::code_job(&hit.code, Some(language), 12.0, colors);
    let code = ui.fonts_mut(|f| f.layout_job(job));
    let height = 34.0 + code.size().y + 10.0;
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    let lines = fill(t.bm_lines, &[&hit.lines.0, &hit.lines.1]);
    // Painted: a screen reader hears the file, the lines and the names.
    r.widget_info(|| {
        let names = hit.names.join(", ");
        WidgetInfo::labeled(
            egui::Role::Button,
            true,
            format!("{}, {lines} {names}", hit.path),
        )
    });
    let near = fill(t.bm_near, &[&decimal(f64::from(hit.near), 2, t)]);
    let about = format!("{}, {lines}\n{near}", hit.path);
    if ui.is_rect_visible(rect) {
        let lit = r.hovered() || r.has_focus();
        let tint = if lit { 0.1 } else { 0.04 };
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 8.0, mix(colors.surface, colors.accent, tint));
        let lines =
            painter.layout_no_wrap(lines, egui::FontId::proportional(11.5), colors.text_muted);
        // A long path is cut to leave room for the lines.
        let mut path =
            egui::text::LayoutJob::simple_singleline(hit.path.clone(), strong(13.0), colors.text);
        let room = (rect.width() - 34.0 - lines.size().x).max(1.0);
        path.wrap = egui::text::TextWrapping::truncate_at_width(room);
        let path = painter.layout_job(path);
        let mut x = rect.left() + 12.0;
        let middle = rect.top() + 18.0;
        for (galley, gap) in [
            (path, 10.0),
            (lines, 14.0),
            (
                painter.layout_no_wrap(
                    hit.names.join("  ·  "),
                    egui::FontId::monospace(11.5),
                    colors.accent,
                ),
                0.0,
            ),
        ] {
            let size = galley.size();
            painter.galley(pos2(x, middle - size.y / 2.0), galley, colors.text);
            x += size.x + gap;
        }
        painter.galley(
            pos2(rect.left() + 12.0, rect.top() + 34.0),
            code,
            colors.text,
        );
    }
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(about)
        .clicked()
}
