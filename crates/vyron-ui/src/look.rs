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
}

impl Palette {
    /// The colors of a theme.
    pub fn of(theme: &Theme) -> Palette {
        let c = &theme.colors;
        Palette {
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
        }
    }
}

/// The icons of Nerd Fonts (MIT license): the symbols that Neovim plugins
/// draw (file types, Git, diagnostics) when the font of the user has none.
const NERD_SYMBOLS: &[u8] = include_bytes!("../fonts/SymbolsNerdFontMono-Regular.ttf");

/// The fonts of VYRON: egui's, with Hack as a last resort for the
/// interface, so that every symbol of the interface has a glyph.
pub fn fonts() -> egui::FontDefinitions {
    fonts_with(None)
}

/// The fonts of VYRON, and those of Neovim's screen: `nvim` (a font of the
/// user, as `guifont` asks), then Hack, the Nerd Font symbols and emoji.
pub fn fonts_with(nvim: Option<(String, Vec<u8>)>) -> egui::FontDefinitions {
    use egui::{FontData, FontFamily};
    use std::sync::Arc;
    let mut fonts = egui::FontDefinitions::default();
    if let Some(family) = fonts.families.get_mut(&FontFamily::Proportional)
        && !family.iter().any(|f| f == "Hack")
    {
        family.push("Hack".to_owned());
    }
    fonts.font_data.insert(
        "nerd-symbols".to_owned(),
        Arc::new(FontData::from_static(NERD_SYMBOLS)),
    );
    let monospace = fonts
        .families
        .get(&FontFamily::Monospace)
        .cloned()
        .unwrap_or_default();
    let mut screen = Vec::new();
    if let Some((name, bytes)) = nvim {
        let key = format!("user:{name}");
        fonts
            .font_data
            .insert(key.clone(), Arc::new(FontData::from_owned(bytes)));
        screen.push(key);
    }
    for f in monospace
        .iter()
        .chain(std::iter::once(&"nerd-symbols".to_owned()))
    {
        if !screen.contains(f) {
            screen.push(f.clone());
        }
    }
    if let Some(family) = fonts.families.get_mut(&FontFamily::Monospace) {
        family.push("nerd-symbols".to_owned());
    }
    fonts
        .families
        .insert(FontFamily::Name(crate::nvim_view::FAMILY.into()), screen);
    fonts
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
    v.panel_fill = p.surface;
    v.window_fill = p.surface;
    v.window_stroke = Stroke::new(1.0, p.border);
    v.window_corner_radius = CornerRadius::same(10);
    v.menu_corner_radius = CornerRadius::same(8);
    v.extreme_bg_color = p.background;
    v.text_edit_bg_color = Some(p.background);
    v.faint_bg_color = p.surface_alt;
    v.code.bg_color = p.surface_alt;
    v.hyperlink_color = p.accent;
    v.warn_fg_color = p.warning;
    v.error_fg_color = p.error;
    v.selection.bg_fill = p.selection;
    v.selection.stroke = Stroke::new(1.0, p.text);
    v.text_cursor.stroke = Stroke::new(2.0, p.caret);

    let radius = CornerRadius::same(6);
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = p.surface;
    w.noninteractive.weak_bg_fill = p.surface;
    w.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    w.noninteractive.fg_stroke = Stroke::new(1.0, p.text);
    w.noninteractive.corner_radius = radius;

    w.inactive.bg_fill = p.surface_alt;
    w.inactive.weak_bg_fill = p.surface_alt;
    w.inactive.bg_stroke = Stroke::NONE;
    w.inactive.fg_stroke = Stroke::new(1.0, p.text);
    w.inactive.corner_radius = radius;

    let hover = mix(p.surface_alt, p.accent, 0.18);
    w.hovered.bg_fill = hover;
    w.hovered.weak_bg_fill = hover;
    w.hovered.bg_stroke = Stroke::new(1.0, mix(p.border, p.accent, 0.5));
    w.hovered.fg_stroke = Stroke::new(1.5, p.text);
    w.hovered.corner_radius = radius;

    let active = mix(p.surface_alt, p.accent, 0.32);
    w.active.bg_fill = active;
    w.active.weak_bg_fill = active;
    w.active.bg_stroke = Stroke::new(1.0, p.accent);
    w.active.fg_stroke = Stroke::new(2.0, p.text);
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
            assert_eq!(v.panel_fill, color(theme.colors.surface));
        }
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
