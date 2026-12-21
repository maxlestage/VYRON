//! The models of Ollama, on this machine: downloaded and removed from the
//! panel of the assistant.

use crate::chrome::icon_button;
use crate::icons;
use crate::look::Palette;
use crate::workbench::Workbench;
use egui::{Frame, Margin, ProgressBar, RichText, Ui};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_panel::task::{self, Task};
pub use vyron_panels::ollama::*;

impl Workbench {
    /// Downloads a model into Ollama.
    pub(crate) fn pull_model(&mut self, model: &str) {
        let model = model.trim().to_owned();
        if model.is_empty() || self.ai.assistant.ollama.busy() {
            return;
        }
        let provider = self.provider();
        let name = model.clone();
        let news = Task::spawn("vyron-ollama-pull", &self.repaint, move |w| {
            vyron_ai::ollama_pull(&provider, &name, w.stop_flag(), |status, fraction| {
                w.send((status.to_owned(), fraction));
            })
        });
        let o = &mut self.ai.assistant.ollama;
        o.notice = None;
        o.confirm = None;
        o.work = Some(Work {
            model,
            removing: false,
            news,
            status: String::new(),
            fraction: None,
        });
    }

    /// Removes a model from Ollama.
    pub(crate) fn delete_model(&mut self, model: &str) {
        if self.ai.assistant.ollama.busy() {
            return;
        }
        let provider = self.provider();
        let name = model.to_owned();
        let news = Task::spawn("vyron-ollama-delete", &self.repaint, move |_| {
            vyron_ai::ollama_delete(&provider, &name)
        });
        let o = &mut self.ai.assistant.ollama;
        o.notice = None;
        o.confirm = None;
        o.work = Some(Work {
            model: model.to_owned(),
            removing: true,
            news,
            status: String::new(),
            fraction: None,
        });
    }

    /// Takes what came of the download, or the removal.
    pub(crate) fn ollama_poll(&mut self) {
        let t = self.strings();
        let Some(work) = &mut self.ai.assistant.ollama.work else {
            return;
        };
        for (status, fraction) in work.news.items() {
            work.status = status;
            if fraction.is_some() {
                work.fraction = fraction;
            }
        }
        // A work that stopped before its end did not do it.
        let Some(result) = work
            .news
            .poll()
            .map(|ended| task::done_or(ended, &fill(t.task_lost, &[&work.model])))
        else {
            return;
        };
        let Some(work) = self.ai.assistant.ollama.work.take() else {
            return;
        };
        let cancelled = work.news.stopping();
        match result {
            Ok(()) if work.removing => {
                let removed = tagged(&work.model);
                let model = self.config.settings.ai.model();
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
                self.ai.assistant.ollama.notice = Some(Ok(fill(t.ai_pull_done, &[&model])));
                self.ai.assistant.ollama.input.clear();
                self.change_settings(|s| {
                    let provider = s.ai.provider.clone();
                    s.ai.models.insert(provider, model);
                });
                self.ask_models(true);
            }
            Err(_) if cancelled => {}
            Err(e) => self.ai.assistant.ollama.notice = Some(Err(e)),
        }
    }
}

/// Under the header: the download under way, the removal to confirm, what
/// was last done.
pub(crate) fn status(wb: &mut Workbench, ui: &mut Ui, t: &Strings, colors: &Palette) {
    let mut stop = false;
    let mut remove = None;
    let o = &mut wb.ai.assistant.ollama;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_download_that_stops_unexpectedly_is_not_told_as_done() {
        let mut wb = Workbench::new(crate::Options::default());
        wb.ai.assistant.ollama.work = Some(Work {
            model: "nora-model".into(),
            removing: false,
            news: Task::spawn("vyron-test-lost-pull", &Default::default(), |w| {
                w.send(("pulling manifest".to_owned(), Some(0.5)));
                panic!("a bug while downloading")
            }),
            status: String::new(),
            fraction: None,
        });
        let start = std::time::Instant::now();
        while wb.ai.assistant.ollama.work.is_some() {
            assert!(
                start.elapsed() < std::time::Duration::from_secs(10),
                "still running"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
            wb.ollama_poll();
        }
        let t = wb.strings();
        assert_eq!(
            wb.ai.assistant.ollama.notice,
            Some(Err(fill(t.task_lost, &[&"nora-model"]))),
            "not « downloaded »"
        );
        assert!(
            !wb.config
                .settings
                .ai
                .models
                .values()
                .any(|m| m.contains("nora-model"))
        );
    }
}
