//! From a VYRON theme to the look of egui.

use egui::{Color32, CornerRadius, Stroke, Visuals};
use vyron_settings::{Color, Theme, ThemeKind};

/// A theme color as egui wants it.
pub fn color(c: Color) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r, c.g, c.b, c.a)
}

/// Mixes two colors: `t = 0` gives `a`, `t = 1` gives `b`.
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(
        m(a.r(), b.r()),
        m(a.g(), b.g()),
        m(a.b(), b.b()),
        m(a.a(), b.a()),
    )
}

/// The colors of the editor, taken from the theme.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    /// Around the islands: the frame of the window, darker than all.
    pub base: Color32,
    /// Behind the text.
    pub background: Color32,
    /// Panels.
    pub surface: Color32,
    /// Buttons, tabs, fields.
    pub surface_alt: Color32,
    /// Lines between areas.
    pub border: Color32,
    /// Text.
    pub text: Color32,
    /// Secondary text.
    pub text_muted: Color32,
    /// The color of VYRON.
    pub accent: Color32,
    /// Text on the accent color.
    pub accent_text: Color32,
    /// Selected text.
    pub selection: Color32,
    /// The caret.
    pub caret: Color32,
    /// The line of the caret.
    pub line_highlight: Color32,
    /// Line numbers.
    pub gutter: Color32,
    /// The number of the line of the caret.
    pub gutter_active: Color32,
    /// Errors.
    pub error: Color32,
    /// Warnings.
    pub warning: Color32,
    /// Success.
    pub success: Color32,
    /// Information.
    pub info: Color32,
    /// The colors of the code, in the order of [`Kind::ALL`](crate::highlight::Kind::ALL).
    pub code: [Color32; 37],
}

impl Palette {
    /// The colors of a theme.
    pub fn of(theme: &Theme) -> Palette {
        let c = &theme.colors;
        let dark = theme.kind == ThemeKind::Dark;
        let base = if dark {
            mix(color(c.background), Color32::BLACK, 0.42)
        } else {
            mix(color(c.surface), color(c.text), 0.055)
        };
        let mut p = Palette {
            base,
            background: color(c.background),
            surface: color(c.surface),
            surface_alt: color(c.surface_alt),
            border: color(c.border),
            text: color(c.text),
            text_muted: color(c.text_muted),
            accent: color(c.accent),
            accent_text: color(c.accent_text),
            selection: color(c.selection),
            caret: color(c.caret),
            line_highlight: color(c.line_highlight),
            gutter: color(c.gutter),
            gutter_active: color(c.gutter_active),
            error: color(c.error),
            warning: color(c.warning),
            success: color(c.success),
            info: color(c.info),
            code: [Color32::TRANSPARENT; 37],
        };
        for (i, kind) in crate::highlight::Kind::ALL.iter().enumerate() {
            let own = theme.syntax.get(kind.key());
            // The keys of data files take the color of the functions of
            // the theme, unless it gives them one: clearly apart from the
            // text and the strings, in every theme.
            let own = match kind {
                crate::highlight::Kind::Key => own.or_else(|| theme.syntax.get("function")),
                _ => own,
            };
            p.code[i] = own.map_or_else(|| p.derived(*kind), |c| color(*c));
        }
        p
    }

    /// The color of a piece of code.
    pub fn syntax(&self, kind: crate::highlight::Kind) -> Color32 {
        crate::highlight::Kind::ALL
            .iter()
            .position(|k| *k == kind)
            .map_or(self.text, |i| self.code[i])
    }

    /// A color for a kind of code the theme does not color, made from its
    /// other colors.
    fn derived(&self, kind: crate::highlight::Kind) -> Color32 {
        use crate::highlight::Kind as K;
        match kind {
            K::Text => self.text,
            K::Control => mix(self.accent, self.error, 0.55),
            K::Operator => mix(self.info, self.text, 0.35),
            K::Bracket(0) => self.warning,
            K::Bracket(1) => mix(self.accent, self.text, 0.15),
            K::Bracket(_) => self.info,
            K::Builtin => mix(self.error, self.warning, 0.6),
            K::FunctionDef => self.info,
            K::Method => mix(self.info, self.accent, 0.3),
            K::Parameter => mix(self.warning, self.error, 0.25),
            K::Variable => mix(self.accent, self.text, 0.6),
            K::Namespace => mix(self.text_muted, self.text, 0.35),
            K::Escape => self.info,
            K::Interpolation => self.warning,
            K::DocComment => mix(self.text_muted, self.background, 0.02),
            K::Todo => self.warning,
            K::Attribute => mix(self.accent, self.text, 0.3),
            K::Lifetime => mix(self.error, self.accent, 0.5),
            K::Strong => mix(self.warning, self.error, 0.4),
            K::Link | K::Url => self.info,
            K::Code => self.success,
            K::Quote => self.text_muted,
            K::Keyword => mix(self.accent, self.text, 0.12),
            K::Type => mix(self.info, self.text, 0.22),
            K::Function => mix(self.info, self.accent, 0.42),
            K::String => mix(self.success, self.text, 0.3),
            K::Number => mix(self.warning, self.error, 0.3),
            K::Comment => mix(self.text_muted, self.background, 0.12),
            K::Constant => mix(self.error, self.warning, 0.4),
            K::Macro => mix(self.accent, self.error, 0.5),
            K::Punct => mix(self.text, self.text_muted, 0.5),
            K::Property => mix(self.info, self.success, 0.35),
            K::Key => mix(self.info, self.accent, 0.42),
            K::Tag => mix(self.error, self.accent, 0.3),
            K::Heading => self.accent,
            K::Emphasis => self.warning,
        }
    }
}

/// The icons of Nerd Fonts (MIT license): file types, Git, diagnostics.
const NERD_SYMBOLS: &[u8] = include_bytes!("../fonts/SymbolsNerdFontMono-Regular.ttf");

/// Inter (SIL Open Font License), the font of the interface: its Latin letters.
const INTER: &[u8] = include_bytes!("../fonts/Inter-Regular.ttf");
const INTER_SEMIBOLD: &[u8] = include_bytes!("../fonts/Inter-SemiBold.ttf");

/// JetBrains Mono (SIL Open Font License), the font of the code, and its italics.
const MONO: &[u8] = include_bytes!("../fonts/JetBrainsMono-Regular.ttf");
const MONO_ITALIC: &[u8] = include_bytes!("../fonts/JetBrainsMono-Italic.ttf");

/// The family of the code in italics: the comments.
pub const MONO_ITALIC_FAMILY: &str = "vyron-mono-italic";

/// The family of titles and labels that stand out: Inter SemiBold.
pub const STRONG: &str = "vyron-strong";

/// A font of the interface, in its strong weight.
pub fn strong(size: f32) -> egui::FontId {
    egui::FontId::new(size, egui::FontFamily::Name(STRONG.into()))
}

/// A font of the interface, for icons (Codicons) and text alike.
pub fn icon(size: f32) -> egui::FontId {
    egui::FontId::proportional(size)
}

/// The fonts of VYRON: egui's, with Hack as a last resort for the
/// interface, so that every symbol of the interface has a glyph.
pub fn fonts() -> egui::FontDefinitions {
    fonts_with(Vec::new(), None)
}

/// The fonts of VYRON, and those of Neovim's screen: the font of the user
/// that `guifont` asks (its regular, bold and italic faces), then JetBrains
/// Mono, the Nerd Font symbols and emoji. The font chosen for the editor
/// comes before JetBrains Mono in the code and the terminal.
pub(crate) fn fonts_with(
    user: Vec<crate::nvim_view::UserFont>,
    editor: Option<crate::nvim_view::UserFont>,
) -> egui::FontDefinitions {
    use egui::{FontData, FontFamily};
    use std::sync::Arc;
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "nerd-symbols".to_owned(),
        Arc::new(FontData::from_static(NERD_SYMBOLS)),
    );
    fonts
        .font_data
        .insert("inter".to_owned(), Arc::new(FontData::from_static(INTER)));
    fonts.font_data.insert(
        "inter-semibold".to_owned(),
        Arc::new(FontData::from_static(INTER_SEMIBOLD)),
    );
    fonts
        .font_data
        .insert("mono".to_owned(), Arc::new(FontData::from_static(MONO)));
    fonts.font_data.insert(
        "mono-italic".to_owned(),
        Arc::new(FontData::from_static(MONO_ITALIC)),
    );
    if let Some(family) = fonts.families.get_mut(&egui::FontFamily::Monospace) {
        family.insert(0, "mono".to_owned());
    }
    // The font of the editor, its italic for the comments (its regular
    // when it has none).
    let mut editor_italic = None;
    if let Some(font) = editor {
        fonts.font_data.insert(
            "editor".to_owned(),
            Arc::new(FontData::from_owned(font.regular)),
        );
        editor_italic = Some(match font.italic {
            Some(bytes) => {
                fonts.font_data.insert(
                    "editor-italic".to_owned(),
                    Arc::new(FontData::from_owned(bytes)),
                );
                "editor-italic"
            }
            None => "editor",
        });
        if let Some(family) = fonts.families.get_mut(&egui::FontFamily::Monospace) {
            family.insert(0, "editor".to_owned());
        }
    }
    let fallbacks = fonts
        .families
        .get(&egui::FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let mut ui_family = vec!["inter".to_owned()];
    let mut strong_family = vec!["inter-semibold".to_owned()];
    for f in fallbacks
        .iter()
        .cloned()
        .chain(["nerd-symbols".to_owned(), "Hack".to_owned()])
    {
        if !ui_family.contains(&f) {
            ui_family.push(f.clone());
            strong_family.push(f);
        }
    }
    fonts.families.insert(FontFamily::Proportional, ui_family);
    fonts
        .families
        .insert(FontFamily::Name(STRONG.into()), strong_family);
    if let Some(family) = fonts.families.get_mut(&egui::FontFamily::Monospace) {
        family.push("nerd-symbols".to_owned());
    }
    let mut italic: Vec<String> = editor_italic.map(str::to_owned).into_iter().collect();
    italic.push("mono-italic".to_owned());
    italic.extend(
        fonts
            .families
            .get(&egui::FontFamily::Monospace)
            .cloned()
            .unwrap_or_default(),
    );
    fonts
        .families
        .insert(FontFamily::Name(MONO_ITALIC_FAMILY.into()), italic.clone());
    let monospace = fonts
        .families
        .get(&egui::FontFamily::Monospace)
        .cloned()
        .unwrap_or_default();
    let mut regular = Vec::new();
    let mut bold = Vec::new();
    let mut slanted = Vec::new();
    if user.is_empty() {
        slanted.extend(italic);
    }
    for font in user {
        let mut add = |face: &str, bytes: Vec<u8>| {
            let key = format!("user:{}:{face}", font.name);
            fonts
                .font_data
                .insert(key.clone(), Arc::new(FontData::from_owned(bytes)));
            key
        };
        let r = add("regular", font.regular);
        let b = font.bold.map(|b| add("bold", b));
        let i = font.italic.map(|i| add("italic", i));
        regular.push(r.clone());
        bold.push(b.unwrap_or_else(|| r.clone()));
        slanted.push(i.unwrap_or(r));
    }
    for list in [&mut regular, &mut bold, &mut slanted] {
        for f in &monospace {
            if !list.contains(f) {
                list.push(f.clone());
            }
        }
    }
    use crate::nvim_view::{FAMILY, FAMILY_BOLD, FAMILY_ITALIC};
    fonts
        .families
        .insert(FontFamily::Name(FAMILY.into()), regular);
    fonts
        .families
        .insert(FontFamily::Name(FAMILY_BOLD.into()), bold);
    fonts
        .families
        .insert(FontFamily::Name(FAMILY_ITALIC.into()), slanted);
    fonts
}

/// Sizes and spaces of the interface.
pub fn style(style: &mut egui::Style) {
    use egui::{FontFamily, FontId, TextStyle};
    style.text_styles = [
        (
            TextStyle::Small,
            FontId::new(11.5, FontFamily::Proportional),
        ),
        (TextStyle::Body, FontId::new(13.5, FontFamily::Proportional)),
        (
            TextStyle::Button,
            FontId::new(13.5, FontFamily::Proportional),
        ),
        (TextStyle::Heading, strong(19.0)),
        (
            TextStyle::Monospace,
            FontId::new(13.0, FontFamily::Monospace),
        ),
    ]
    .into();
    let s = &mut style.spacing;
    s.item_spacing = egui::vec2(8.0, 6.0);
    s.button_padding = egui::vec2(10.0, 4.0);
    s.interact_size.y = 24.0;
    s.menu_margin = egui::Margin::same(6);
    s.window_margin = egui::Margin::same(16);
    s.combo_width = 180.0;
    s.slider_width = 180.0;
    s.scroll.bar_width = 8.0;
    s.scroll.floating = true;
    s.icon_width = 16.0;
    s.icon_spacing = 6.0;
    style.interaction.selectable_labels = false;
    // Movements a little slower than egui's: smooth, never sluggish.
    style.animation_time = 0.14;
}

/// The look of egui for a theme.
pub fn visuals(theme: &Theme) -> Visuals {
    let p = Palette::of(theme);
    let dark = theme.kind == ThemeKind::Dark;
    let mut v = if dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    v.override_text_color = None;
    v.panel_fill = p.base;
    v.window_fill = p.surface;
    v.window_stroke = Stroke::new(1.0, p.border);
    v.window_corner_radius = CornerRadius::same(12);
    v.menu_corner_radius = CornerRadius::same(10);
    let shade = if dark { 120 } else { 40 };
    v.window_shadow = egui::Shadow {
        offset: [0, 14],
        blur: 40,
        spread: 0,
        color: Color32::from_black_alpha(shade),
    };
    v.popup_shadow = egui::Shadow {
        offset: [0, 8],
        blur: 24,
        spread: 0,
        color: Color32::from_black_alpha(shade - 20),
    };
    v.window_highlight_topmost = false;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    v.indent_has_left_vline = false;
    v.slider_trailing_fill = true;
    v.handle_shape = egui::style::HandleShape::Circle;
    v.collapsing_header_frame = false;
    v.extreme_bg_color = p.background;
    v.text_edit_bg_color = Some(p.background);
    v.faint_bg_color = p.surface_alt;
    v.code.bg_color = p.surface_alt;
    v.hyperlink_color = p.accent;
    v.warn_fg_color = p.warning;
    v.error_fg_color = p.error;
    v.selection.bg_fill = mix(p.surface_alt, p.accent, 0.55);
    v.selection.stroke = Stroke::new(1.0, p.accent_text);
    v.text_cursor.stroke = Stroke::new(2.0, p.caret);

    let radius = CornerRadius::same(7);
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = p.surface;
    w.noninteractive.weak_bg_fill = p.surface;
    w.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    w.noninteractive.fg_stroke = Stroke::new(1.0, p.text);
    w.noninteractive.corner_radius = radius;

    w.inactive.bg_fill = p.surface_alt;
    w.inactive.weak_bg_fill = p.surface_alt;
    w.inactive.bg_stroke = Stroke::new(1.0, mix(p.surface_alt, p.border, 0.6));
    w.inactive.fg_stroke = Stroke::new(1.0, p.text);
    w.inactive.corner_radius = radius;

    let hover = mix(p.surface_alt, p.text, 0.07);
    w.hovered.bg_fill = hover;
    w.hovered.weak_bg_fill = hover;
    w.hovered.bg_stroke = Stroke::new(1.0, mix(p.border, p.accent, 0.35));
    w.hovered.fg_stroke = Stroke::new(1.0, p.text);
    w.hovered.expansion = 0.0;
    w.hovered.corner_radius = radius;

    let active = mix(p.surface_alt, p.accent, 0.30);
    w.active.bg_fill = active;
    w.active.weak_bg_fill = active;
    w.active.bg_stroke = Stroke::new(1.0, p.accent);
    w.active.fg_stroke = Stroke::new(1.0, p.text);
    w.active.expansion = 0.0;
    w.active.corner_radius = radius;

    w.open.bg_fill = p.surface_alt;
    w.open.weak_bg_fill = p.surface_alt;
    w.open.bg_stroke = Stroke::new(1.0, p.border);
    w.open.fg_stroke = Stroke::new(1.0, p.text);
    w.open.corner_radius = radius;
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use vyron_settings::ThemeSet;

    #[test]
    fn every_built_in_theme_gives_a_look() {
        for theme in ThemeSet::built_in().all() {
            let v = visuals(theme);
            assert_eq!(v.dark_mode, theme.kind == ThemeKind::Dark, "{}", theme.name);
            assert_eq!(v.panel_fill, Palette::of(theme).base);
        }
    }

    #[test]
    fn the_editor_font_comes_first() {
        let bytes = || INTER.to_vec();
        let font = crate::nvim_view::UserFont {
            name: "Mine".to_owned(),
            regular: bytes(),
            bold: None,
            italic: None,
        };
        let fonts = fonts_with(Vec::new(), Some(font));
        let mono = &fonts.families[&egui::FontFamily::Monospace];
        assert_eq!(mono[..2], ["editor".to_owned(), "mono".to_owned()]);
        let italic = &fonts.families[&egui::FontFamily::Name(MONO_ITALIC_FAMILY.into())];
        assert_eq!(italic[0], "editor");
        let plain = fonts_with(Vec::new(), None);
        assert_eq!(plain.families[&egui::FontFamily::Monospace][0], "mono");
    }

    #[test]
    fn mixes_colors() {
        let a = Color32::from_rgb(0, 0, 0);
        let b = Color32::from_rgb(200, 100, 50);
        assert_eq!(mix(a, b, 0.0), a);
        assert_eq!(mix(a, b, 1.0), b);
        assert_eq!(mix(a, b, 0.5), Color32::from_rgb(100, 50, 25));
    }
}
