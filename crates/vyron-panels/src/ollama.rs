//! The models of Ollama, on this machine: downloaded and removed from the
//! panel of the assistant.

use egui::{RichText, TextEdit, Ui};
use vyron_core::Strings;
use vyron_panel::look::Palette;
use vyron_panel::task::Task;

/// Models worth having, offered when none is typed.
pub const SUGGESTED: &[&str] = &[
    "qwen3:8b",
    "qwen2.5-coder:7b",
    "llama3.2",
    "gemma3",
    "deepseek-r1:8b",
    "gpt-oss:20b",
];

/// A download, or a removal, under way.
pub struct Work {
    /// The model.
    pub model: String,
    /// A removal, not a download.
    pub removing: bool,
    /// The work: what Ollama says as it goes (its step, and how much is
    /// done), then how it ended. Forgetting it stops the download.
    pub news: Task<Result<(), String>, (String, Option<f32>)>,
    /// The step of the download, as Ollama says it.
    pub status: String,
    /// How much of it is done.
    pub fraction: Option<f32>,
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
        // One at a time: the caller closes its window on a name.
        if (go || enter) && !o.input.trim().is_empty() && o.work.is_none() {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::Stage;
    use egui::{Key, Modifiers};
    use vyron_panel::fake::Fake;

    #[test]
    fn a_model_not_installed_is_offered_and_downloaded() {
        let installed = ["llama3.2:latest", "qwen3:8b"].map(str::to_owned);
        let mut stage = Stage::with(
            Fake::default(),
            Ollama::default(),
            move |ui, o, host, t, colors| {
                if let Some(model) = pull_row(o, &installed, ui, t, colors) {
                    host.asked.push(model);
                }
                false
            },
        );
        stage.assert_shows(&["qwen2.5-coder:7b", "gemma3"]);
        // Those installed are not, with their tag or without.
        assert!(!stage.shows("llama3.2"));
        assert!(!stage.texts().contains(&"qwen3:8b".to_owned()));
        stage.click("Download");
        assert!(stage.host().asked.is_empty(), "nothing is chosen yet");

        stage.click("gemma3");
        assert_eq!(stage.view().input, "gemma3");
        stage.click("Download");
        assert_eq!(stage.host().asked, ["gemma3"]);

        // Any other model, by its name, from the keyboard.
        stage.view().input.clear();
        stage.draw();
        stage.write("Model to download (qwen3:8b…)", " mistral:7b ");
        stage.key(Key::Enter, Modifiers::NONE);
        assert_eq!(stage.host().asked, ["gemma3", "mistral:7b"]);

        // One at a time.
        stage.view().work = Some(Work {
            model: "mistral:7b".into(),
            removing: false,
            news: Task::spawn("vyron-test-pull", &Default::default(), |_| Ok(())),
            status: String::new(),
            fraction: None,
        });
        stage.draw();
        stage.click("Download");
        stage.write("mistral:7b", "phi4");
        stage.key(Key::Enter, Modifiers::NONE);
        assert_eq!(stage.host().asked.len(), 2);
        assert_eq!(stage.view().input, "phi4", "it is kept for later");
    }
}
