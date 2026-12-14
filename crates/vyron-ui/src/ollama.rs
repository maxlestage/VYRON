//! The models of Ollama, on this machine: downloaded and removed from the
//! panel of the assistant.

use crate::chrome::icon_button;
use crate::icons;
use crate::look::Palette;
use crate::workbench::Workbench;
use egui::{Frame, Margin, ProgressBar, RichText, Ui};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use vyron_core::Strings;
use vyron_core::i18n::fill;
pub use vyron_panels::ollama::*;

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
                        crate::spinner::spinner(ui);
                        ui.label(RichText::new(&work.model).size(12.0));
                    } else {
                        let text = fill(t.ai_pulling, &[&work.model]);
                        ui.label(RichText::new(text).size(12.0).strong());
                        if icon_button(ui, icons::STOP, t.cancel, 20.0, false, colors).clicked() {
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
