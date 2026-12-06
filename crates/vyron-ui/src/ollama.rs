//! The models of Ollama, on this machine: downloaded and removed from the
//! panel of the assistant.

use crate::chrome::icon_button;
use crate::icons;
use crate::look::Palette;
use crate::workbench::Workbench;
use egui::{Frame, Margin, ProgressBar, RichText, TextEdit, Ui};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use vyron_core::Strings;
use vyron_core::i18n::fill;

/// Models worth having, offered when none is typed.
pub(crate) const SUGGESTED: &[&str] = &[
    "qwen3:8b",
    "qwen2.5-coder:7b",
    "llama3.2",
    "gemma3",
    "deepseek-r1:8b",
    "gpt-oss:20b",
];

/// What a download, a removal, says to the panel.
enum News {
    /// Where the download is: its step, and how much is done.
    Progress(String, Option<f32>),
    /// The download, or the removal, is over.
    Done(Result<(), String>),
}

/// A download, or a removal, under way.
struct Work {
    /// The model.
    model: String,
    /// A removal, not a download.
    removing: bool,
    news: mpsc::Receiver<News>,
    cancel: Arc<AtomicBool>,
    /// The step of the download, as Ollama says it.
    status: String,
    /// How much of it is done.
    fraction: Option<f32>,
}

impl Drop for Work {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// The models of Ollama, as the panel handles them.
#[derive(Default)]
pub(crate) struct Ollama {
    /// The name of the model to download.
    pub input: String,
    /// The model whose removal waits for a yes.
    pub confirm: Option<String>,
    /// What was last done, for the person: a model ready, or why it failed.
    pub notice: Option<Result<String, String>>,
    work: Option<Work>,
}

impl Ollama {
    /// A download, or a removal, is under way.
    pub(crate) fn busy(&self) -> bool {
        self.work.is_some()
    }
}

/// The full name of a model: with its tag, as Ollama lists it.
pub(crate) fn tagged(model: &str) -> String {
    let model = model.trim();
    if model.contains(':') {
        model.to_owned()
    } else {
        format!("{model}:latest")
    }
}

impl Workbench {
    /// Downloads a model into Ollama.
    pub(crate) fn pull_model(&mut self, model: &str) {
        let model = model.trim().to_owned();
        if model.is_empty() || self.assistant.ollama.busy() {
            return;
        }
        let provider = self.provider();
        let (sender, news) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let repaint = self.repaint.clone();
        let name = model.clone();
        let _ = std::thread::Builder::new()
            .name("vyron-ollama-pull".into())
            .spawn(move || {
                let mut last = std::time::Instant::now();
                let result = vyron_ai::ollama_pull(&provider, &name, &stop, |status, fraction| {
                    let _ = sender.send(News::Progress(status.to_owned(), fraction));
                    if last.elapsed().as_millis() > 100
                        && let Some(ctx) = repaint.get()
                    {
                        last = std::time::Instant::now();
                        ctx.request_repaint();
                    }
                });
                let _ = sender.send(News::Done(result));
                if let Some(ctx) = repaint.get() {
                    ctx.request_repaint();
                }
            });
        let o = &mut self.assistant.ollama;
        o.notice = None;
        o.confirm = None;
        o.work = Some(Work {
            model,
            removing: false,
            news,
            cancel,
            status: String::new(),
            fraction: None,
        });
    }

    /// Removes a model from Ollama.
    pub(crate) fn delete_model(&mut self, model: &str) {
        if self.assistant.ollama.busy() {
            return;
        }
        let provider = self.provider();
        let (sender, news) = mpsc::channel();
        let repaint = self.repaint.clone();
        let name = model.to_owned();
        let _ = std::thread::Builder::new()
            .name("vyron-ollama-delete".into())
            .spawn(move || {
                let _ = sender.send(News::Done(vyron_ai::ollama_delete(&provider, &name)));
                if let Some(ctx) = repaint.get() {
                    ctx.request_repaint();
                }
            });
        let o = &mut self.assistant.ollama;
        o.notice = None;
        o.confirm = None;
        o.work = Some(Work {
            model: model.to_owned(),
            removing: true,
            news,
            cancel: Arc::new(AtomicBool::new(false)),
            status: String::new(),
            fraction: None,
        });
    }

    /// Takes what came of the download, or the removal.
    pub(crate) fn ollama_poll(&mut self) {
        let t = self.strings();
        let Some(work) = &mut self.assistant.ollama.work else {
            return;
        };
        let mut end = None;
        loop {
            match work.news.try_recv() {
                Ok(News::Progress(status, fraction)) => {
                    work.status = status;
                    if fraction.is_some() {
                        work.fraction = fraction;
                    }
                }
                Ok(News::Done(result)) => {
                    end = Some(result);
                    break;
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    end = Some(Ok(()));
                    break;
                }
            }
        }
        let Some(result) = end else {
            return;
        };
        let Some(work) = self.assistant.ollama.work.take() else {
            return;
        };
        let cancelled = work.cancel.load(Ordering::Relaxed);
        match result {
            Ok(()) if work.removing => {
                let removed = tagged(&work.model);
                let model = self.settings.ai.model();
                if !model.is_empty() && tagged(model) == removed {
                    self.change_settings(|s| {
                        let provider = s.ai.provider.clone();
                        s.ai.models.remove(&provider);
                    });
                }
                self.ask_models(true);
            }
            Ok(()) if cancelled => {}
            Ok(()) => {
                let model = tagged(&work.model);
                self.assistant.ollama.notice = Some(Ok(fill(t.ai_pull_done, &[&model])));
                self.assistant.ollama.input.clear();
                self.change_settings(|s| {
                    let provider = s.ai.provider.clone();
                    s.ai.models.insert(provider, model);
                });
                self.ask_models(true);
            }
            Err(_) if cancelled => {}
            Err(e) => self.assistant.ollama.notice = Some(Err(e)),
        }
    }
}

/// The end of the menu of the models: a model to download.
pub(crate) fn pull_row(
    o: &mut Ollama,
    installed: &[String],
    ui: &mut Ui,
    t: &Strings,
    colors: &Palette,
) -> Option<String> {
    let mut pull = None;
    ui.separator();
    ui.horizontal(|ui| {
        let edit = ui.add(
            TextEdit::singleline(&mut o.input)
                .hint_text(t.ai_pull_hint)
                .desired_width(170.0),
        );
        edit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, t.ai_pull_hint));
        let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let go = ui
            .add_enabled(
                !o.input.trim().is_empty() && o.work.is_none(),
                egui::Button::new(t.ai_pull),
            )
            .clicked();
        if (go || enter) && !o.input.trim().is_empty() {
            pull = Some(o.input.trim().to_owned());
        }
    });
    let offered: Vec<&str> = SUGGESTED
        .iter()
        .copied()
        .filter(|m| !installed.iter().any(|i| tagged(i) == tagged(m)))
        .collect();
    if !offered.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for m in offered {
                let r = ui.add(
                    egui::Button::new(RichText::new(m).size(11.0).color(colors.text_muted)).small(),
                );
                if r.clicked() {
                    o.input = m.to_owned();
                }
            }
        });
    }
    pull
}

/// Under the header: the download under way, the removal to confirm, what
/// was last done.
pub(crate) fn status(wb: &mut Workbench, ui: &mut Ui, t: &Strings, colors: &Palette) {
    let mut stop = false;
    let mut remove = None;
    let o = &mut wb.assistant.ollama;
    if let Some(work) = &o.work {
        Frame::new()
            .inner_margin(Margin::symmetric(0, 4))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    if work.removing {
                        ui.spinner();
                        ui.label(RichText::new(&work.model).size(12.0));
                    } else {
                        let text = fill(t.ai_pulling, &[&work.model]);
                        ui.label(RichText::new(text).size(12.0).strong());
                        if icon_button(ui, icons::STOP, t.cancel, 20.0, false, colors)
                            .on_hover_text(t.cancel)
                            .clicked()
                        {
                            stop = true;
                        }
                    }
                });
                if !work.removing {
                    let bar = match work.fraction {
                        Some(f) => ProgressBar::new(f).show_percentage(),
                        None => ProgressBar::new(0.0).animate(true),
                    };
                    ui.add(bar.desired_height(6.0));
                    if !work.status.is_empty() {
                        ui.label(
                            RichText::new(&work.status)
                                .size(11.0)
                                .color(colors.text_muted),
                        );
                    }
                }
            });
    } else if let Some(model) = o.confirm.clone() {
        ui.horizontal(|ui| {
            ui.label(RichText::new(fill(t.ai_delete_confirm, &[&model])).size(12.0));
            if ui.button(t.ai_delete_model).clicked() {
                remove = Some(model);
            }
            if ui.button(t.cancel).clicked() {
                o.confirm = None;
            }
        });
    } else if let Some(notice) = &o.notice {
        let (text, color) = match notice {
            Ok(text) => (format!("{}  {text}", icons::CHECK), colors.success),
            Err(e) => (format!("{}  {e}", icons::WARNING), colors.error),
        };
        ui.horizontal(|ui| {
            ui.label(RichText::new(text).size(12.0).color(color));
            if icon_button(ui, icons::CLOSE, t.close, 18.0, false, colors).clicked() {
                o.notice = None;
            }
        });
    }
    if stop {
        // Dropping the work stops the download.
        o.work = None;
    }
    if let Some(model) = remove {
        wb.delete_model(&model);
    }
}
