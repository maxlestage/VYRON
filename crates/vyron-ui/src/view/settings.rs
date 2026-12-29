//! The settings window: its categories, its search, its rows.

use super::*;

/// The parts of the settings window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    /// The settings changed the most.
    Common,
    /// Theme, language, sizes.
    Appearance,
    /// The editor.
    Editor,
    /// Files.
    Files,
    /// The explorer and its file nesting.
    Explorer,
    /// The terminal: its shell.
    Terminal,
    /// Breaks and rest for the eyes.
    Comfort,
    /// The assistant.
    Assistant,
    /// Neovim as the editor.
    Neovim,
    /// Which panels are shown.
    Layout,
    /// Shortcuts.
    Shortcuts,
    /// The updates of VYRON.
    Updates,
}

impl Category {
    pub(super) const ALL: [Category; 12] = [
        Category::Common,
        Category::Appearance,
        Category::Editor,
        Category::Files,
        Category::Explorer,
        Category::Terminal,
        Category::Comfort,
        Category::Assistant,
        Category::Neovim,
        Category::Layout,
        Category::Shortcuts,
        Category::Updates,
    ];

    pub(super) fn icon(self) -> &'static str {
        match self {
            Category::Common => icons::STAR,
            Category::Appearance => icons::COLOR_MODE,
            Category::Editor => icons::EDIT,
            Category::Files => icons::FILES,
            Category::Explorer => icons::LIST_TREE,
            Category::Terminal => icons::TERMINAL,
            Category::Comfort => icons::COFFEE,
            Category::Assistant => icons::SPARKLE,
            Category::Neovim => icons::TERMINAL,
            Category::Layout => icons::SIDEBAR_LEFT,
            Category::Shortcuts => icons::KEYWORD,
            Category::Updates => icons::SYNC,
        }
    }

    pub(super) fn name(self, t: &Strings) -> &'static str {
        match self {
            Category::Common => t.common_section,
            Category::Appearance => t.appearance,
            Category::Editor => t.editor_section,
            Category::Files => t.files_section,
            Category::Explorer => t.explorer,
            Category::Terminal => t.terminal,
            Category::Comfort => t.comfort_section,
            Category::Assistant => t.assistant_section,
            Category::Neovim => t.nvim_section,
            Category::Layout => t.layout_section,
            Category::Shortcuts => t.welcome_shortcuts,
            Category::Updates => t.up_section,
        }
    }
}

/// The keys of the settings shown in "Commonly Used".
pub(super) const COMMON: [&str; 13] = [
    "appearance.theme",
    "appearance.follow_system",
    "appearance.dark_theme",
    "appearance.light_theme",
    "appearance.locale",
    "appearance.editor_font_size",
    "appearance.ui_scale",
    "editor.tab_size",
    "editor.minimap",
    "editor.smooth_caret",
    "files.exclude",
    "explorer.file_nesting.enabled",
    "comfort.break_every",
];

/// Opens the settings at those of the assistant.
pub(crate) fn open_assistant_settings(wb: &mut Workbench) {
    wb.config.preferences = Some(Preferences::new(&wb.config.user).on(Category::Assistant));
}

/// The state of the settings window while it is open.
#[derive(Debug, Clone)]
pub struct Preferences {
    /// The settings as they were when last applied.
    pub(super) base: Settings,
    /// The settings being edited.
    pub(super) draft: Settings,
    /// The excluded names, one per line.
    pub(super) exclude: String,
    /// The patterns of the files opened read only, one per line.
    pub(super) read_only: String,
    /// The columns of the rulers, as typed.
    pub(super) rulers: String,
    /// The font of the editor, as typed: applied when the field is left.
    pub(super) editor_font: String,
    /// The nesting rules, as rows.
    pub(super) patterns: Vec<(String, String)>,
    /// The shortcut of each command, as typed.
    pub(super) shortcuts: Vec<String>,
    /// What is searched.
    pub(super) search: String,
    /// Whether it was just opened: the keyboard goes to the search.
    pub(super) just_opened: bool,
    /// The part shown when nothing is searched.
    pub(super) category: Category,
}

impl Preferences {
    /// The settings window, for the user's settings.
    pub fn new(user: &Settings) -> Preferences {
        let shortcuts = CommandId::ALL
            .iter()
            .map(|c| match user.keybindings.get(c.id()) {
                Some(s) => s.clone(),
                None => c.default_shortcut().unwrap_or_default().to_owned(),
            })
            .collect();
        Preferences {
            base: user.clone(),
            draft: user.clone(),
            exclude: user.files.exclude.join("\n"),
            read_only: user.files.read_only.join("\n"),
            editor_font: user.appearance.editor_font.clone(),
            rulers: user
                .editor
                .rulers
                .iter()
                .map(usize::to_string)
                .collect::<Vec<_>>()
                .join(", "),
            patterns: user
                .explorer
                .file_nesting
                .patterns
                .iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
            shortcuts,
            search: String::new(),
            just_opened: true,
            category: Category::Common,
        }
    }

    /// Opens the window on a part.
    pub fn on(mut self, category: Category) -> Preferences {
        self.category = category;
        self
    }
}

/// Under this width, the control of a setting goes under its words: beside
/// them it would cover them.
const BESIDE: f32 = 480.0;

/// The room for the value beside a slider, with what is between them.
const VALUE: f32 = 86.0;

/// Lays out the rows of the settings, and filters them by the search.
pub(super) struct Rows<'a> {
    pub(super) search: String,
    pub(super) category: Category,
    pub(super) colors: &'a Palette,
    pub(super) shown: usize,
}

impl Rows<'_> {
    pub(super) fn visible(&self, category: Category, words: &[&str]) -> bool {
        if self.search.is_empty() {
            let key = words.last().copied().unwrap_or_default();
            return category == self.category
                || (self.category == Category::Common && COMMON.contains(&key));
        }
        // Each word typed, in any order and any of the texts: « tool server »
        // finds the servers of tools.
        let all = vyron_core::folded(&words.join("\n"));
        self.search.split_whitespace().all(|w| all.contains(w))
    }

    /// One setting: its title, what it does, its key, and its control on the right.
    pub(super) fn row(
        &mut self,
        ui: &mut Ui,
        category: Category,
        title: &str,
        description: &str,
        key: &str,
        control: impl FnOnce(&mut Ui),
    ) {
        if !self.visible(category, &[title, description, key]) {
            return;
        }
        self.shown += 1;
        let colors = self.colors;
        Frame::new()
            .fill(mix(colors.surface, colors.surface_alt, 0.5))
            .stroke(Stroke::new(1.0, mix(colors.border, colors.surface, 0.4)))
            .corner_radius(10)
            .inner_margin(Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let width = ui.available_width();
                let words = |ui: &mut Ui| {
                    let name = ui.label(RichText::new(title).font(strong(13.5)).color(colors.text));
                    ui.add(
                        egui::Label::new(
                            RichText::new(description)
                                .size(12.0)
                                .color(colors.text_muted),
                        )
                        .wrap(),
                    );
                    ui.label(RichText::new(key).monospace().size(11.0).color(mix(
                        colors.text_muted,
                        colors.accent,
                        0.35,
                    )));
                    name.id
                };
                if width < BESIDE {
                    let name = words(ui);
                    ui.add_space(4.0);
                    // Wider, it would push the window out of its size.
                    let slider = &mut ui.spacing_mut().slider_width;
                    *slider = slider.min(width - VALUE);
                    chrome::named_by(ui, name, control);
                    return;
                }
                // At least what a slider takes with its value.
                let control_width = (width * 0.42).clamp(240.0, 300.0);
                ui.horizontal_top(|ui| {
                    let name = ui.vertical(|ui| {
                        ui.set_width(ui.available_width() - control_width - 12.0);
                        words(ui)
                    });
                    ui.with_layout(Layout::top_down(Align::Max), |ui| {
                        ui.set_width(control_width);
                        chrome::named_by(ui, name.inner, control);
                    });
                });
            });
        ui.add_space(6.0);
    }

    /// Something of the settings that takes the whole width: its title, what
    /// it is, its key, and `add` under them.
    pub(super) fn part(
        &mut self,
        ui: &mut Ui,
        category: Category,
        (title, description, key): (&str, &str, &str),
        add: impl FnOnce(&mut Ui),
    ) {
        if !self.visible(category, &[title, description, key]) {
            return;
        }
        self.shown += 1;
        let colors = self.colors;
        Frame::new()
            .fill(mix(colors.surface, colors.surface_alt, 0.5))
            .stroke(Stroke::new(1.0, mix(colors.border, colors.surface, 0.4)))
            .corner_radius(10)
            .inner_margin(Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let name = ui.label(RichText::new(title).font(strong(13.5)).color(colors.text));
                let about = RichText::new(description)
                    .size(12.0)
                    .color(colors.text_muted);
                ui.add(egui::Label::new(about).wrap());
                let color = mix(colors.text_muted, colors.accent, 0.35);
                ui.label(RichText::new(key).monospace().size(11.0).color(color));
                ui.add_space(4.0);
                chrome::named_by(ui, name.id, add);
            });
        ui.add_space(6.0);
    }
}

pub(super) fn preferences(
    wb: &mut Workbench,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) {
    let Some(mut prefs) = wb.config.preferences.take() else {
        return;
    };
    if prefs.base != wb.config.user {
        let (category, search) = (prefs.category, prefs.search.clone());
        prefs = Preferences::new(&wb.config.user);
        prefs.category = category;
        prefs.search = search;
        prefs.just_opened = false;
    }
    let mut open = true;
    let mut open_file = false;
    let themes = wb.config.themes.all().to_vec();
    let has_paths = wb.paths.is_some();
    let nvim_found = wb.nvim_program().map(|p| p.display().to_string());
    wb.key_entry_before(&prefs.draft.ai);
    let assistant = &mut wb.ai.assistant;
    let screen = ctx.content_rect();
    let size = vec2(
        (screen.width() - 80.0).clamp(360.0, 960.0),
        (screen.height() - 150.0).clamp(260.0, 640.0),
    );
    let window = Id::unique("vyron-preferences");
    let mut nothing_typed = false;
    let escape = modal::escape_after_typing(ctx, window);
    modal::veil(ctx, window);
    egui::Window::new(t.settings_title)
        .id(window)
        .order(Order::Foreground)
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .fixed_size(size)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .frame(
            Frame::window(&ctx.global_style())
                .fill(colors.surface)
                .inner_margin(Margin::same(10)),
        )
        .show(ctx, |ui| {
            let height = size.y;
            ui.horizontal_top(|ui| {
                // Left: search and the parts.
                Frame::new()
                    .fill(mix(colors.surface, colors.background, 0.5))
                    .corner_radius(10)
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        ui.set_width(196.0);
                        ui.set_min_height(height);
                        ui.set_max_height(height);
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(icons::SEARCH).color(colors.text_muted));
                                let field = ui.add(
                                    TextEdit::singleline(&mut prefs.search)
                                        .hint_text(t.settings_search)
                                        .desired_width(f32::INFINITY),
                                );
                                if std::mem::take(&mut prefs.just_opened) {
                                    field.request_focus();
                                }
                                // Nothing typed there: Escape closes at once.
                                nothing_typed = field.has_focus() && prefs.search.is_empty();
                            });
                            ui.add_space(10.0);
                            // In a low window the parts scroll: all of them
                            // would push the title and the cross out of it.
                            ScrollArea::vertical()
                                .id_salt("vyron-settings-parts")
                                .auto_shrink(false)
                                .show(ui, |ui| {
                                    for category in Category::ALL {
                                        let selected =
                                            prefs.search.is_empty() && prefs.category == category;
                                        let (rect, r) = ui.allocate_exact_size(
                                            vec2(ui.available_width(), 32.0),
                                            Sense::click(),
                                        );
                                        let name = category.name(t);
                                        r.widget_info(|| {
                                            WidgetInfo::selected(Role::Tab, true, selected, name)
                                        });
                                        let painter = ui.painter();
                                        if selected {
                                            painter.rect_filled(
                                                rect,
                                                8.0,
                                                mix(colors.surface, colors.accent, 0.18),
                                            );
                                            painter.rect_filled(
                                                Rect::from_min_size(
                                                    rect.left_top() + vec2(0.0, 8.0),
                                                    vec2(2.5, 16.0),
                                                ),
                                                1.5,
                                                colors.accent,
                                            );
                                        } else if r.hovered() {
                                            painter.rect_filled(
                                                rect,
                                                8.0,
                                                mix(colors.surface, colors.text, 0.05),
                                            );
                                        }
                                        painter.text(
                                            rect.left_center() + vec2(14.0, 0.0),
                                            Align2::LEFT_CENTER,
                                            category.icon(),
                                            FontId::proportional(15.0),
                                            if selected {
                                                colors.accent
                                            } else {
                                                colors.text_muted
                                            },
                                        );
                                        painter.text(
                                            rect.left_center() + vec2(38.0, 0.0),
                                            Align2::LEFT_CENTER,
                                            name,
                                            FontId::proportional(13.0),
                                            if selected {
                                                colors.text
                                            } else {
                                                mix(colors.text, colors.text_muted, 0.4)
                                            },
                                        );
                                        if r.clicked() {
                                            prefs.category = category;
                                            prefs.search.clear();
                                        }
                                    }
                                });
                        });
                    });
                // Right: the settings.
                ui.vertical(|ui| {
                    ui.set_min_height(height);
                    ui.set_max_height(height);
                    ScrollArea::vertical()
                        .id_salt("vyron-settings-rows")
                        .auto_shrink(false)
                        .show(ui, |ui| {
                            Frame::new()
                                .inner_margin(Margin::symmetric(18, 14))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    let search = vyron_core::folded(prefs.search.trim());
                                    if search.is_empty() {
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(prefs.category.icon())
                                                    .size(20.0)
                                                    .color(colors.accent),
                                            );
                                            ui.label(
                                                RichText::new(prefs.category.name(t))
                                                    .font(strong(20.0))
                                                    .color(colors.text),
                                            );
                                        });
                                        ui.add_space(10.0);
                                    }
                                    let mut rows = Rows {
                                        search,
                                        category: prefs.category,
                                        colors,
                                        shown: 0,
                                    };
                                    settings_rows(
                                        ui,
                                        &mut rows,
                                        &mut prefs,
                                        assistant,
                                        t,
                                        &themes,
                                        nvim_found.as_deref(),
                                    );
                                    if rows.shown == 0 {
                                        ui.label(
                                            RichText::new(t.settings_none).color(colors.text_muted),
                                        );
                                    }
                                    ui.add_space(12.0);
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(
                                            RichText::new(t.settings_file_hint)
                                                .size(12.0)
                                                .color(colors.text_muted),
                                        );
                                        if has_paths
                                            && ui
                                                .button(format!(
                                                    "{}  {}",
                                                    icons::LINK,
                                                    t.open_settings_file
                                                ))
                                                .clicked()
                                        {
                                            open_file = true;
                                        }
                                    });
                                });
                        });
                });
            });
        });
    if nothing_typed {
        modal::note_no_typing(ctx, window);
    } else {
        modal::note_typing(ctx, window);
    }
    modal::ring_on_cross(ctx, window, colors);
    wb.key_entry_after(&prefs.draft.ai);
    if prefs.draft != prefs.base {
        let draft = prefs.draft.clone();
        wb.change_settings(|s| *s = draft);
        prefs.base = wb.config.user.clone();
        prefs.draft.clone_from(&wb.config.user);
    }
    // After the rest: what it changes of the settings is read again before
    // the next drawing.
    open &= !wb.agents_after() && !escape;
    wb.servers_after();
    if open_file {
        // The file opens in the editor, behind: the settings make room.
        open = false;
        wb.queue.push(CommandId::OpenSettingsFile);
    }
    if open {
        wb.config.preferences = Some(prefs);
    }
}

/// Gives a control the name of its row, for screen readers.
pub(super) fn named(response: egui::Response, name: &str) {
    response.widget_info(|| WidgetInfo::labeled(egui::Role::ComboBox, true, name));
}

/// A switch, named for screen readers by the title of its row.
pub(super) fn toggle(ui: &mut Ui, on: &mut bool, colors: &Palette, name: &str) {
    let value = *on;
    chrome::switch(ui, on, colors)
        .widget_info(|| WidgetInfo::selected(egui::Role::Switch, true, value, name));
}
