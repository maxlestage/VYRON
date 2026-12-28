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
    /// The colors of the code, in the order of [`Kind::ALL`](crate::kind::Kind::ALL).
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
        for (i, kind) in crate::kind::Kind::ALL.iter().enumerate() {
            let own = theme.syntax.get(kind.key());
            // The keys of data files take the color of the functions of
            // the theme, unless it gives them one: clearly apart from the
            // text and the strings, in every theme.
            let own = match kind {
                crate::kind::Kind::Key => own.or_else(|| theme.syntax.get("function")),
                _ => own,
            };
            p.code[i] = own.map_or_else(|| p.derived(*kind), |c| color(*c));
        }
        p
    }

    /// The color of a piece of code.
    pub fn syntax(&self, kind: crate::kind::Kind) -> Color32 {
        crate::kind::Kind::ALL
            .iter()
            .position(|k| *k == kind)
            .map_or(self.text, |i| self.code[i])
    }

    /// A color for a kind of code the theme does not color, made from its
    /// other colors.
    fn derived(&self, kind: crate::kind::Kind) -> Color32 {
        use crate::kind::Kind as K;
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
    // The bars go over the text: it is read through them, even under the
    // pointer.
    s.scroll.active_handle_opacity = 0.2;
    s.scroll.interact_handle_opacity = 0.32;
    s.scroll.active_background_opacity = 0.0;
    s.scroll.interact_background_opacity = 0.0;
    s.icon_width = 16.0;
    s.icon_spacing = 6.0;
    style.interaction.selectable_labels = false;
    // Movements a little slower than egui's: smooth, never sluggish.
    style.animation_time = 0.14;
}

/// What moves goes to its place at once.
pub fn without_motion(style: &mut egui::Style) {
    style.animation_time = 0.0;
    style.scroll_animation = egui::style::ScrollAnimation::none();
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
    fn mixes_colors() {
        let a = Color32::from_rgb(0, 0, 0);
        let b = Color32::from_rgb(200, 100, 50);
        assert_eq!(mix(a, b, 0.0), a);
        assert_eq!(mix(a, b, 1.0), b);
        assert_eq!(mix(a, b, 0.5), Color32::from_rgb(100, 50, 25));
    }
}
