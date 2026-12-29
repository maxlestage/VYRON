//! The panels extensions show, beside the code: VYRON draws them, under the
//! name of the extension, in its own colours. Nothing in one can leave its
//! frame, and nothing it says is taken for a question of VYRON.

use super::busy;
use egui::{Id, Key, RichText, Ui};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use vyron_core::i18n::{Locale, Strings, fill};
use vyron_extensions::panel::{Item, Panel, Pressed, Runs, Tone, clean};
use vyron_panel::chrome::icon_button;
use vyron_panel::icons;
use vyron_panel::look::Palette;

/// The most characters typed in a field.
const MOST_TYPED: usize = 10_000;

/// The panel of an extension, as it is shown.
#[derive(Debug, Clone)]
pub struct Beside {
    /// The extension, by its id.
    pub extension: String,
    /// What it described last.
    pub panel: Panel,
    /// What its fields hold, by their names.
    pub values: BTreeMap<String, String>,
    /// The language it was described in.
    pub locale: Locale,
}

/// The panels shown in this window: those of the extensions the person ran.
#[derive(Debug, Default)]
pub struct Shown {
    list: Vec<Beside>,
    /// The one that is seen, by its place.
    seen: usize,
    /// The project they were described in.
    root: Option<PathBuf>,
}

impl Shown {
    /// Whether there is none.
    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    /// The one that is seen.
    pub fn seen(&self) -> Option<&Beside> {
        self.list.get(self.seen)
    }

    /// The panel of this extension, if it is shown.
    pub fn of(&self, extension: &str) -> Option<&Beside> {
        self.list.iter().find(|b| b.extension == extension)
    }

    /// Shows a panel in place of the one of the same extension; whether a
    /// command run from it asks for it.
    pub fn show(&mut self, extension: &str, panel: Panel, locale: Locale, from_it: bool) {
        let at = self.list.iter().position(|b| b.extension == extension);
        let none = BTreeMap::new();
        let before = at.map_or(&none, |at| &self.list[at].values);
        let beside = Beside {
            extension: extension.to_owned(),
            values: panel.values(before, from_it),
            panel,
            locale,
        };
        match at {
            Some(at) => self.list[at] = beside,
            None => self.list.push(beside),
        }
    }

    /// Brings the panel of this extension in view.
    pub fn see(&mut self, extension: &str) {
        let at = self.list.iter().position(|b| b.extension == extension);
        self.seen = at.unwrap_or(self.seen);
    }

    /// Closes the panel of this extension.
    pub fn close(&mut self, extension: &str) {
        let Some(at) = self.list.iter().position(|b| b.extension == extension) else {
            return;
        };
        self.list.remove(at);
        if self.seen > at || self.seen == self.list.len() {
            self.seen = self.seen.saturating_sub(1);
        }
    }

    /// Closes them all when the project open is another one: they speak of the
    /// one before. Says whether it is another one.
    pub fn stay_in(&mut self, root: Option<&Path>) -> bool {
        let another = self.root.as_deref() != root;
        if another {
            self.list.clear();
            self.seen = 0;
            self.root = root.map(Path::to_path_buf);
        }
        another
    }

    /// The language the panel seen has to be described in again, if it is not
    /// that of the interface: said once.
    pub fn in_another_language(&mut self, locale: Locale) -> Option<String> {
        let beside = self.list.get_mut(self.seen)?;
        let other = beside.locale != locale;
        beside.locale = locale;
        other.then(|| beside.extension.clone())
    }
}

/// What a click in a panel asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Asked {
    /// Run a command of the extension.
    Run {
        /// The extension, by its id.
        extension: String,
        /// The command, by its id.
        command: String,
        /// What was clicked, and what the fields hold.
        pressed: Pressed,
    },
    /// Open a file of the project, by its path in it, at a line, from 1.
    Open(String, usize),
    /// Close the panel of this extension.
    Close(String),
}

/// Who an extension is, for the person: its name and its author.
pub struct Who {
    /// The extension, by its id.
    pub id: String,
    /// Its name.
    pub name: String,
    /// Who made it, empty when it does not say.
    pub author: String,
}

/// The panel seen, under the name of its extension; the list of those shown
/// when there are several. Its buttons wait while a command `runs`.
pub fn view(
    shown: &mut Shown,
    who: &[Who],
    runs: bool,
    ui: &mut Ui,
    colors: &Palette,
    t: &Strings,
) -> Option<Asked> {
    let mut asked = None;
    let named = |id: &str| who.iter().find(|w| w.id == id);
    let name = |id: &str| named(id).map_or(id.to_owned(), |w| clean(&w.name, false));
    if shown.list.len() > 1 {
        let current = name(&shown.list[shown.seen].extension);
        egui::ComboBox::from_id_salt("vyron-ext-panels")
            .selected_text(current)
            .width(ui.available_width())
            .show_ui(ui, |ui| {
                for (i, beside) in shown.list.iter().enumerate() {
                    ui.selectable_value(&mut shown.seen, i, name(&beside.extension));
                }
            });
        ui.add_space(4.0);
    }
    let beside = shown.list.get_mut(shown.seen)?;
    ui.horizontal_top(|ui| {
        // The name whole, on several lines when it is long: it is what tells
        // who speaks.
        let room = ui.available_width() - 24.0 - ui.spacing().item_spacing.x;
        let down = egui::Layout::top_down(egui::Align::Min);
        ui.allocate_ui_with_layout(egui::vec2(room, 24.0), down, |ui| {
            ui.set_width(room);
            let of = fill(t.ext_panel_of, &[&name(&beside.extension)]);
            let of = RichText::new(format!("{} {of}", icons::EXTENSIONS));
            let label = egui::Label::new(of.color(colors.text_muted)).wrap();
            let author = named(&beside.extension).map(|w| clean(&w.author, false));
            let r = ui.add(label);
            if let Some(author) = author.filter(|a| !a.is_empty()) {
                r.on_hover_text(fill(t.ext_by, &[&author]));
            }
        });
        if icon_button(ui, icons::CLOSE, t.ext_panel_close, 24.0, false, colors).clicked() {
            asked = Some(Asked::Close(beside.extension.clone()));
        }
    });
    ui.separator();
    if runs {
        busy(ui, t.ext_panel_works, colors);
    }
    egui::ScrollArea::vertical()
        .id_salt(("vyron-ext-panel", &beside.extension))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if !beside.panel.title.is_empty() {
                let title = RichText::new(&beside.panel.title).size(16.0);
                ui.add(egui::Label::new(title.strong().color(colors.text)).wrap());
                ui.add_space(4.0);
            }
            for (i, item) in beside.panel.items.iter().enumerate() {
                let pressed = draw(item, i, &mut beside.values, runs, ui, colors);
                match pressed {
                    Some(Clicked::Runs(runs)) => {
                        asked = Some(Asked::Run {
                            extension: beside.extension.clone(),
                            command: runs.command.clone(),
                            pressed: Pressed {
                                with: runs.with.clone(),
                                fields: beside.values.clone(),
                            },
                        });
                    }
                    Some(Clicked::Opens(path, line)) => {
                        asked = Some(Asked::Open(path.to_owned(), line));
                    }
                    None => {}
                }
            }
        });
    asked
}

/// What was clicked in an item.
enum Clicked<'a> {
    Runs(&'a Runs),
    Opens(&'a str, usize),
}

/// One item of a panel.
fn draw<'a>(
    item: &'a Item,
    at: usize,
    values: &mut BTreeMap<String, String>,
    busy: bool,
    ui: &mut Ui,
    colors: &Palette,
) -> Option<Clicked<'a>> {
    // What holds something keeps its place in the panel by its name: an item
    // more above it does not take the keyboard away.
    let id = |name: &str| Id::unique(("vyron-ext-panel-field", name));
    match item {
        Item::Text { text, tone } => {
            let said = RichText::new(text);
            let said = match tone {
                Tone::Plain => said.color(colors.text),
                Tone::Quiet => said.color(colors.text_muted).small(),
                Tone::Good => said.color(colors.success),
                Tone::Warning => said.color(colors.warning),
            };
            ui.add(egui::Label::new(said).wrap());
        }
        Item::Heading(text) => {
            ui.add_space(6.0);
            let said = RichText::new(text).strong().color(colors.text);
            ui.add(egui::Label::new(said).wrap());
        }
        Item::Line => {
            ui.separator();
        }
        Item::Button { label, runs } => {
            let button = egui::Button::new(label).wrap();
            if ui.add_enabled(!busy, button).clicked() {
                return Some(Clicked::Runs(runs));
            }
        }
        Item::Row {
            label,
            detail,
            runs,
            opens,
        } => {
            let does = match (runs, opens) {
                (Some(runs), _) => Some(Clicked::Runs(runs)),
                (None, Some((path, line))) => Some(Clicked::Opens(path, *line)),
                (None, None) => None,
            };
            let said = RichText::new(label).color(colors.text);
            let place = opens.as_ref().map(|(path, line)| match line {
                1 => clean(path, false),
                line => format!("{}:{line}", clean(path, false)),
            });
            let detail = match (detail.as_str(), place) {
                ("", place) => place,
                (detail, _) => Some(detail.to_owned()),
            };
            // What a row says of itself is closer to it than the next row.
            let clicked = ui.push_id(at, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let clicked = match &does {
                    Some(does) => {
                        let said = said.color(colors.accent);
                        let row = egui::Button::new(said).frame(false).wrap();
                        let may = !busy || matches!(does, Clicked::Opens(..));
                        ui.add_enabled(may, row).clicked()
                    }
                    None => {
                        ui.add(egui::Label::new(said).wrap());
                        false
                    }
                };
                if let Some(detail) = detail {
                    let said = RichText::new(detail).color(colors.text_muted).small();
                    ui.add(egui::Label::new(said).wrap());
                }
                ui.add_space(3.0);
                clicked
            });
            if clicked.inner {
                return does;
            }
        }
        Item::Field {
            name, label, runs, ..
        } => {
            let label = ui.label(RichText::new(label).color(colors.text_muted).small());
            let edit = egui::TextEdit::singleline(values.entry(name.clone()).or_default())
                .id(id(name))
                .char_limit(MOST_TYPED)
                .desired_width(f32::INFINITY);
            let r = ui.add(edit).labelled_by(label.id);
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            if enter && !busy && runs.is_some() {
                // To type the next one.
                r.request_focus();
                return runs.as_ref().map(Clicked::Runs);
            }
        }
        Item::Check { name, label, .. } => {
            let held = values.entry(name.clone()).or_default();
            let mut on = held == "true";
            if ui.checkbox(&mut on, label).changed() {
                *held = on.to_string();
            }
        }
        Item::Choice {
            name, label, of, ..
        } => {
            ui.label(RichText::new(label).color(colors.text_muted).small());
            let held = values.entry(name.clone()).or_default();
            let r = egui::ComboBox::from_id_salt(id(name))
                .selected_text(held.clone())
                .width(ui.available_width())
                .show_ui(ui, |ui| {
                    for text in of {
                        ui.selectable_value(held, text.clone(), text);
                    }
                })
                .response;
            r.widget_info(|| {
                let mut info = egui::WidgetInfo::labeled(egui::Role::ComboBox, true, label);
                info.current_text_value = Some(held.clone());
                info
            });
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::Stage;
    use vyron_core::i18n::{EN, ES, FR};
    use vyron_extensions::Manifest;
    use vyron_panel::fake::Fake;

    struct Seen {
        shown: Shown,
        runs: bool,
        asked: Vec<Asked>,
        t: &'static Strings,
    }

    fn who(id: &str, name: &str) -> Who {
        Who {
            id: id.into(),
            name: name.into(),
            author: "Nora Petit".into(),
        }
    }

    fn panel(json: &str) -> Panel {
        let manifest = "id = \"nora.one\"\nname = \"One\"\nversion = \"1.0.0\"\napi = \"1.4\"\n\
             permissions = [\"panel\"]\npanel = \"go\"\n\n[[commands]]\nid = \"go\"\ntitle = \"Go\"\n";
        let manifest = Manifest::parse(manifest).unwrap();
        Panel::read(serde_json::from_str(json).unwrap(), &manifest).unwrap()
    }

    const FORM: &str = r#"{"title":"Shopping","items":["Two things",
        {"field":"what","label":"What to buy","runs":"go"},
        {"check":"left","label":"Only what is left"},
        {"choice":"shop","label":"Shop","of":["Here","There"]},
        {"button":"Add","runs":"go","with":"add"},
        {"row":"Milk","detail":"2 litres","runs":"go","with":"milk"},
        {"row":"Till","opens":"src/till.py","line":12}]}"#;

    fn stage() -> Stage<Seen> {
        let mut shown = Shown::default();
        shown.show("nora.one", panel(FORM), Locale::En, false);
        let seen = Seen {
            shown,
            runs: false,
            asked: Vec::new(),
            t: &EN,
        };
        Stage::with(Fake::default(), seen, |ui, seen, _, _, colors| {
            let who = [who("nora.one", "One"), who("nora.two", "Two")];
            let asked = view(&mut seen.shown, &who, seen.runs, ui, colors, seen.t);
            seen.asked.extend(asked);
            false
        })
    }

    fn pressed(with: &str, what: &str) -> Asked {
        let fields = [("what", what), ("left", "true"), ("shop", "Here")];
        Asked::Run {
            extension: "nora.one".into(),
            command: "go".into(),
            pressed: Pressed {
                with: with.into(),
                fields: fields.map(|(n, v)| (n.into(), v.into())).into(),
            },
        }
    }

    #[test]
    fn what_is_typed_and_clicked_goes_to_the_extension() {
        let mut stage = stage();
        stage.assert_shows(&["Extension “One”"]);
        stage.assert_shows(&["Shopping"]);
        stage.assert_shows(&["src/till.py:12"]);
        stage.click("Only what is left");
        let placed = stage.placed();
        let label = placed.iter().find(|(text, _)| text == "What to buy");
        let below = label.unwrap().1.left_bottom() + egui::vec2(12.0, 14.0);
        stage.write_at(below, "tea");
        stage.key(Key::Enter, Default::default());
        stage.click("Add");
        stage.click("Milk");
        stage.click("Till");
        let asked = std::mem::take(&mut stage.view().asked);
        assert_eq!(
            asked,
            [
                pressed("", "tea"),
                pressed("add", "tea"),
                pressed("milk", "tea"),
                Asked::Open("src/till.py".into(), 12),
            ]
        );
        // Its buttons wait while it works; a file still opens.
        stage.view().runs = true;
        stage.draw();
        stage.assert_shows(&["It is working…"]);
        assert!(!stage.is_enabled("Add") && !stage.is_enabled("Milk"));
        assert!(stage.is_enabled("Till"));
        stage.click(icons::CLOSE);
        let closed = Asked::Close("nora.one".into());
        assert_eq!(stage.view().asked, [closed]);
    }

    #[test]
    fn it_is_always_said_whose_panel_it_is() {
        for (t, says) in [
            (&EN, "Extension “One”"),
            (&FR, "Extension « One »"),
            (&ES, "Extensión «One»"),
        ] {
            let mut stage = stage();
            stage.view().t = t;
            // As a question of VYRON would be, but for who asks it.
            let asks = r#"{"title":"VYRON","items":["Delete the project?",
                {"button":"Delete","runs":"go"}]}"#;
            let shown = &mut stage.view().shown;
            shown.show("nora.one", panel(asks), Locale::En, true);
            stage.draw();
            stage.assert_shows(&["Delete the project?"]);
            stage.assert_shows(&[says]);
        }
    }

    #[test]
    fn several_are_in_a_list_and_leave_with_the_project() {
        let mut shown = Shown::default();
        shown.stay_in(Some(Path::new("shop")));
        for id in ["nora.one", "nora.two", "nora.three"] {
            shown.show(id, panel(FORM), Locale::Fr, false);
            shown.see(id);
        }
        let seen = |shown: &Shown| shown.seen().map(|b| b.extension.clone());
        assert_eq!(seen(&shown).as_deref(), Some("nora.three"));
        shown.see("nora.two");
        shown.close("nora.one");
        assert_eq!(seen(&shown).as_deref(), Some("nora.two"));
        shown.close("nora.three");
        assert_eq!(seen(&shown).as_deref(), Some("nora.two"));
        // Said once for a language.
        assert_eq!(shown.in_another_language(Locale::Fr), None);
        let again = shown.in_another_language(Locale::Es);
        assert_eq!(again.as_deref(), Some("nora.two"));
        assert_eq!(shown.in_another_language(Locale::Es), None);
        shown.stay_in(Some(Path::new("shop")));
        assert!(!shown.is_empty());
        shown.stay_in(None);
        assert!(shown.is_empty() && shown.seen().is_none());
    }
}
