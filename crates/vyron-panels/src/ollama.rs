//! The models of Ollama, on this machine: downloaded and removed from the
//! panel of the assistant.

use egui::{RichText, TextEdit, Ui};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use vyron_core::Strings;
use vyron_panel::look::Palette;

/// Models worth having, offered when none is typed.
pub const SUGGESTED: &[&str] = &[
    "qwen3:8b",
    "qwen2.5-coder:7b",
    "llama3.2",
    "gemma3",
    "deepseek-r1:8b",
    "gpt-oss:20b",
];

/// What a download, a removal, says to the panel.
pub enum News {
    /// Where the download is: its step, and how much is done.
    Progress(String, Option<f32>),
    /// The download, or the removal, is over.
    Done(Result<(), String>),
}

/// A download, or a removal, under way.
pub struct Work {
    /// The model.
    pub model: String,
    /// A removal, not a download.
    pub removing: bool,
    /// What Ollama says as it goes.
    pub news: mpsc::Receiver<News>,
    /// Set to stop it.
    pub cancel: Arc<AtomicBool>,
    /// The step of the download, as Ollama says it.
    pub status: String,
    /// How much of it is done.
    pub fraction: Option<f32>,
}

impl Drop for Work {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// The models of Ollama, as the panel handles them.
#[derive(Default)]
pub struct Ollama {
    /// The name of the model to download.
    pub input: String,
    /// The model whose removal waits for a yes.
    pub confirm: Option<String>,
    /// What was last done, for the person: a model ready, or why it failed.
    pub notice: Option<Result<String, String>>,
    /// The download or removal under way.
    pub work: Option<Work>,
}

impl Ollama {
    /// A download, or a removal, is under way.
    pub fn busy(&self) -> bool {
        self.work.is_some()
    }
}

/// The full name of a model: with its tag, as Ollama lists it.
pub fn tagged(model: &str) -> String {
    let model = model.trim();
    if model.contains(':') {
        model.to_owned()
    } else {
        format!("{model}:latest")
    }
}

/// The end of the menu of the models: a model to download.
pub fn pull_row(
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
