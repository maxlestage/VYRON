//! What the terminal is dressed in: the theme of VYRON, or colors of its own
//! that the person picks in a gallery, each shown as a real terminal would
//! wear it.

use crate::terminal::{ansi_colors, color32};
use egui::{
    Align2, Color32, FontId, Pos2, Rect, RichText, ScrollArea, Sense, Shape, Stroke, StrokeKind,
    Ui, pos2, vec2,
};
use std::sync::LazyLock;
use vyron_core::Strings;
use vyron_panel::chrome::filter_chip;
use vyron_panel::look::{Palette, mix, strong};
use vyron_settings::{Color, TerminalTheme, Theme, ThemeKind, ThemeSet};
use vyron_terminal::Colors;
use vyron_terminal::engine::vte::ansi::Rgb;

/// The colors a terminal is drawn with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Look {
    /// The text, what is behind it, the caret and the colors of programs.
    pub colors: Colors,
    /// Behind the selected text.
    pub selection: Color32,
    /// Whether a bold text takes the bright form of its color.
    pub bold_is_bright: bool,
}

impl Look {
    /// Dressed as a theme of VYRON.
    pub fn of_theme(theme: &Theme) -> Look {
        let p = Palette::of(theme);
        Look {
            colors: ansi_colors(&p, theme.kind == ThemeKind::Dark),
            selection: p.selection,
            bold_is_bright: true,
        }
    }

    /// Dressed in a palette of terminals.
    pub fn of_palette(t: &TerminalTheme) -> Look {
        let rgb = |c: Color| Rgb {
            r: c.r,
            g: c.g,
            b: c.b,
        };
        Look {
            colors: Colors {
                foreground: rgb(t.text),
                background: rgb(t.background),
                cursor: rgb(t.caret),
                ansi: t.ansi.map(rgb),
            },
            selection: color32(rgb(t.selection)),
            bold_is_bright: t.bold_is_bright,
        }
    }

    /// What the setting `terminal.theme` asks for. A name nobody bears any
    /// more, as that of an extension taken away, is as if there were none.
    pub fn asked(name: &str, themes: &ThemeSet, now: &Theme) -> Look {
        Look::named(name, themes.all()).unwrap_or_else(|| Look::of_theme(now))
    }

    /// The one of this name: a palette, or else a theme of VYRON.
    pub fn named(name: &str, themes: &[Theme]) -> Option<Look> {
        let theme = || themes.iter().find(|theme| theme.name == name);
        TerminalTheme::get(name)
            .map(Look::of_palette)
            .or_else(|| theme().map(Look::of_theme))
    }

    /// Text.
    pub fn text(&self) -> Color32 {
        color32(self.colors.foreground)
    }

    /// Behind the text.
    pub fn background(&self) -> Color32 {
        color32(self.colors.background)
    }

    /// One of the sixteen colors.
    fn ansi(&self, index: usize) -> Color32 {
        color32(self.colors.ansi[index])
    }
}

/// How much light a color gives, from 0 to 1, as the eye sees it (WCAG).
fn light(c: Rgb) -> f32 {
    // Asked for each cell of the screen: worked out once for each value.
    static LIGHT: LazyLock<[f32; 256]> = LazyLock::new(|| {
        std::array::from_fn(|i| {
            let v = i as f32 / 255.0;
            if v <= 0.040_45 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        })
    });
    0.2126 * LIGHT[c.r as usize] + 0.7152 * LIGHT[c.g as usize] + 0.0722 * LIGHT[c.b as usize]
}

/// How far apart two colors are for the eye: from 1, the same, to 21, black on
/// white.
fn contrast(a: Rgb, b: Rgb) -> f32 {
    let (a, b) = (light(a), light(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// The color to write in on `behind`: `text`, or, when the eye would not tell
/// it from what is behind, the nearest one that is read. Prompts made for a
/// dark terminal write their first part so on a light one.
pub fn readable(text: Rgb, behind: Rgb) -> Rgb {
    if contrast(text, behind) >= 1.8 {
        return text;
    }
    let (white, black) = (
        Rgb {
            r: 255,
            g: 255,
            b: 255,
        },
        Rgb { r: 0, g: 0, b: 0 },
    );
    let end = if contrast(white, behind) >= contrast(black, behind) {
        white
    } else {
        black
    };
    let towards = |from: u8, to: u8, step: u16| {
        ((u16::from(from) * (10 - step) + u16::from(to) * step) / 10) as u8
    };
    (1..10)
        .map(|step| Rgb {
            r: towards(text.r, end.r, step),
            g: towards(text.g, end.g, step),
            b: towards(text.b, end.b, step),
        })
        .find(|c| contrast(*c, behind) >= 3.0)
        .unwrap_or(end)
}

/// Whether a character is drawn rather than read: lines, blocks, and the
/// arrows between the parts of a prompt, which take the color of a background.
pub fn is_drawn(c: char) -> bool {
    matches!(c, '\u{2500}'..='\u{259f}' | '\u{e0b0}'..='\u{e0d7}' | '\u{1fb00}'..='\u{1fbff}')
}

/// The themes of VYRON that no palette hides: one that bears the name of a
/// palette would give the colors of the palette.
pub fn others(themes: &[Theme]) -> impl Iterator<Item = &Theme> {
    themes
        .iter()
        .filter(|theme| TerminalTheme::get(&theme.name).is_none())
}

/// The sixteen colors in two rows, on their background.
pub fn swatches(ui: &mut Ui, look: &Look) {
    let (rect, _) = ui.allocate_exact_size(vec2(108.0, 26.0), Sense::hover());
    ui.painter().rect_filled(rect, 5.0, look.background());
    dots(ui.painter(), rect.min + vec2(6.0, 5.0), 12.0, 8.0, look);
}

/// The two rows of colors, from `at`.
fn dots(painter: &egui::Painter, at: Pos2, step: f32, size: f32, look: &Look) {
    for i in 0..16 {
        let place = at + vec2((i % 8) as f32 * step, (i / 8) as f32 * (size + 1.0));
        let dot = Rect::from_min_size(place, vec2(size, size - 1.0));
        painter.rect_filled(dot, 2.0, look.ansi(i));
    }
}

/// The room of a card of the gallery.
const CARD: egui::Vec2 = vec2(212.0, 116.0);

/// A small terminal, as this look dresses it: a prompt in colored parts, a
/// command, what a compiler says, and its name.
fn small(painter: &egui::Painter, rect: Rect, look: &Look, name: &str) {
    let font = FontId::monospace(10.5);
    let write = |at: Pos2, text: &str, color: Color32| {
        painter.text(at, Align2::LEFT_CENTER, text, font.clone(), color)
    };
    let (left, top) = (rect.left() + 10.0, rect.top() + 17.0);
    // The prompt: the user, the folder, the branch, each on its color.
    let high = 7.5;
    let mut x = left;
    let parts = [
        (" nora ", 0, look.colors.foreground),
        (" ~/shop ", 4, look.colors.ansi[0]),
        (" main ", 3, look.colors.ansi[0]),
    ]
    .map(|(text, behind, color): (&str, usize, Rgb)| {
        let color = readable(color, look.colors.ansi[behind]);
        (text, look.ansi(behind), color32(color))
    });
    for (i, (text, behind, color)) in parts.iter().enumerate() {
        let galley = painter.layout_no_wrap((*text).to_owned(), font.clone(), *color);
        let end = x + galley.size().x + if i == 0 { 0.0 } else { 5.0 };
        let next = parts.get(i + 1).map_or(look.background(), |p| p.1);
        painter.rect_filled(
            Rect::from_min_max(pos2(x, top - high), pos2(end, top + high)),
            0.0,
            *behind,
        );
        painter.rect_filled(
            Rect::from_min_max(pos2(end, top - high), pos2(end + 5.0, top + high)),
            0.0,
            next,
        );
        painter.add(Shape::convex_polygon(
            vec![
                pos2(end, top - high),
                pos2(end + 5.0, top),
                pos2(end, top + high),
            ],
            *behind,
            Stroke::NONE,
        ));
        let inside = if i == 0 { x } else { x + 5.0 };
        painter.galley(pos2(inside, top - galley.size().y / 2.0), galley, *color);
        x = end;
    }
    let after = |r: Rect| pos2(r.right() + 6.0, r.center().y);
    let r = write(pos2(left, top + 19.0), "$", look.ansi(2));
    let r = write(after(r), "cargo test", look.text());
    write(after(r), "--all", look.ansi(8));
    let r = write(pos2(left, top + 34.0), "ok", look.ansi(2));
    let r = write(after(r), "warning", look.ansi(3));
    let r = write(after(r), "error", look.ansi(1));
    let r = write(after(r), "note", look.ansi(6));
    let caret = Rect::from_min_size(pos2(r.right() + 6.0, r.top()), vec2(6.0, r.height()));
    painter.rect_filled(caret, 0.0, color32(look.colors.cursor));
    dots(
        painter,
        pos2(rect.right() - 74.0, rect.bottom() - 23.0),
        8.0,
        6.5,
        look,
    );
    let room = Rect::from_min_max(rect.min, pos2(rect.right() - 78.0, rect.bottom()));
    painter.with_clip_rect(room).text(
        pos2(left, rect.bottom() - 16.0),
        Align2::LEFT_CENTER,
        name,
        strong(11.5),
        look.text(),
    );
}

/// The gallery: what is chosen in it is the name for `terminal.theme`, empty
/// for the theme of VYRON. `chosen` is the one in effect.
pub fn gallery(
    ui: &mut Ui,
    chosen: &str,
    themes: &ThemeSet,
    now: &Theme,
    t: &Strings,
    colors: &Palette,
) -> Option<String> {
    let id = ui.scope_id().with("kind");
    let mut kind: Option<ThemeKind> = ui.data(|d| d.get_temp(id)).flatten();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        for (label, of) in [
            (t.themes_all, None),
            (t.themes_dark, Some(ThemeKind::Dark)),
            (t.themes_light, Some(ThemeKind::Light)),
        ] {
            if filter_chip(ui, label, kind == of, colors) {
                kind = of;
            }
        }
    });
    ui.data_mut(|d| d.insert_temp(id, kind));
    ui.add_space(8.0);
    let kept = |k: ThemeKind| kind.is_none_or(|kind| kind == k);
    let as_vyron = (String::new(), t.tt_as_vyron.to_owned(), Look::of_theme(now));
    let own: Vec<_> = TerminalTheme::all()
        .iter()
        .filter(|theme| kept(theme.kind))
        .map(|theme| {
            (
                theme.name.clone(),
                theme.name.clone(),
                Look::of_palette(theme),
            )
        })
        .collect();
    let of_vyron: Vec<_> = others(themes.all())
        .filter(|theme| kept(theme.kind))
        .map(|theme| {
            (
                theme.name.clone(),
                theme.name.clone(),
                Look::of_theme(theme),
            )
        })
        .collect();
    // A name nobody bears any more is as if there were none.
    let current = Look::named(chosen, themes.all()).map_or("", |_| chosen);
    let first = ui.data_mut(|d| {
        let seen = d.get_temp_mut_or_default::<Option<String>>(id.with("seen"));
        let fresh = seen.is_none();
        *seen = Some(current.to_owned());
        fresh
    });
    let mut picked = None;
    ScrollArea::vertical()
        .id_salt("vyron-terminal-themes")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for (title, looks) in [
                (None, std::slice::from_ref(&as_vyron)),
                (Some(t.tt_palettes), &own[..]),
                (Some(t.tt_of_vyron), &of_vyron[..]),
            ] {
                if looks.is_empty() {
                    continue;
                }
                if let Some(title) = title {
                    ui.add_space(8.0);
                    ui.label(RichText::new(title).strong().color(colors.text_muted));
                    ui.add_space(4.0);
                }
                if let Some(name) = cards(ui, looks, current, first, colors) {
                    picked = Some(name);
                }
            }
        });
    picked
}

/// Some cards, as many a row as fit; the name of the one clicked.
fn cards(
    ui: &mut Ui,
    looks: &[(String, String, Look)],
    current: &str,
    first: bool,
    colors: &Palette,
) -> Option<String> {
    let gap = 10.0;
    // The bar that scrolls is over the last points.
    let width = ui.available_width() - 12.0;
    let columns = (((width + gap) / (CARD.x + gap)).floor() as usize).max(1);
    let wide = (width - gap * (columns - 1) as f32) / columns as f32;
    let mut picked = None;
    ui.spacing_mut().item_spacing = vec2(gap, gap);
    for row in looks.chunks(columns) {
        ui.horizontal(|ui| {
            for (name, label, look) in row {
                let on = name == current;
                let (rect, r) = ui.allocate_exact_size(vec2(wide, CARD.y), Sense::click());
                r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, label));
                if r.gained_focus() || (first && on) {
                    r.scroll_to_me(None);
                }
                if ui.is_rect_visible(rect) {
                    let edge = if on {
                        Stroke::new(2.0, colors.accent)
                    } else if r.hovered() {
                        Stroke::new(1.0, mix(colors.border, colors.accent, 0.6))
                    } else {
                        Stroke::new(1.0, colors.border)
                    };
                    let painter = ui.painter_at(rect);
                    painter.rect(rect, 9.0, look.background(), edge, StrokeKind::Inside);
                    small(&painter, rect, look, label);
                }
                if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    picked = Some(name.clone());
                }
            }
        });
    }
    picked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_lost_in_its_background_is_read() {
        let at = |v: u32| Rgb {
            r: (v >> 16) as u8,
            g: (v >> 8) as u8,
            b: v as u8,
        };
        for look in TerminalTheme::all().iter().map(Look::of_palette) {
            let c = look.colors;
            // The usual parts of a prompt.
            for (text, behind) in [(c.foreground, c.ansi[0]), (c.ansi[0], c.ansi[4])] {
                let read = contrast(readable(text, behind), behind);
                assert!(read >= 1.8, "{look:?}: {read}");
            }
            // What is read already keeps the color of its author.
            assert_eq!(readable(c.foreground, c.background), c.foreground);
        }
        // Dark on dark becomes light, light on light becomes dark.
        assert!(light(readable(at(0x1f2328), at(0x24292f))) > 0.1);
        assert!(light(readable(at(0xf0f0f0), at(0xffffff))) < 0.4);
        // The usual text of some light palettes is their very black.
        assert_ne!(readable(at(0x24292f), at(0x24292f)), at(0x24292f));
        assert!(is_drawn('\u{e0b0}') && is_drawn('█') && !is_drawn('a') && !is_drawn('\u{e0a0}'));
    }
    use crate::stage::Stage;
    use vyron_panel::fake::Fake;

    fn themes() -> ThemeSet {
        let mut set = ThemeSet::built_in();
        // One of the person, and one that a palette hides.
        for text in [
            "name = \"Evening\"\nextends = \"VYRON Dark\"\ncolors = { surface = \"#201018\" }",
            "name = \"Nord\"\nextends = \"VYRON Light\"",
        ] {
            set.add_text(text).unwrap();
        }
        set
    }

    #[test]
    fn a_name_gives_a_palette_or_a_theme_or_nothing() {
        let set = themes();
        let light = set.get("VYRON Light").unwrap();
        let of = |name: &str| Look::asked(name, &set, light);
        let nord = of("Nord");
        assert_eq!(nord.background(), Color32::from_rgb(0x2e, 0x34, 0x40));
        assert_eq!(nord.text(), Color32::from_rgb(0xd8, 0xde, 0xe9));
        assert_eq!(nord.ansi(1), Color32::from_rgb(0xbf, 0x61, 0x6a));
        assert_eq!(nord.selection, Color32::from_rgb(0x43, 0x4c, 0x5e));
        let evening = of("Evening").background();
        assert_eq!(evening, Color32::from_rgb(0x20, 0x10, 0x18));
        // None, and one that went with its extension: that of VYRON.
        assert_eq!(of(""), Look::of_theme(light));
        assert_eq!(of("Gone"), Look::of_theme(light));
    }

    #[test]
    fn a_theme_that_a_palette_hides_is_not_offered() {
        let set = themes();
        let names: Vec<_> = others(set.all()).map(|t| t.name.as_str()).collect();
        assert!(names.contains(&"Evening") && names.contains(&"VYRON Dark"));
        assert!(!names.contains(&"Nord") && !names.contains(&"Dracula"));
    }

    /// The gallery, and the name chosen in it.
    fn stage(chosen: &str) -> Stage<(String, ThemeSet)> {
        let view = (chosen.to_owned(), themes());
        Stage::with(Fake::default(), view, |ui, (chosen, set), _, t, colors| {
            let now = set.get("VYRON Dark").unwrap();
            if let Some(name) = gallery(ui, chosen, set, now, t, colors) {
                *chosen = name;
            }
            true
        })
    }

    #[test]
    fn a_click_in_the_gallery_chooses() {
        let mut stage = stage("");
        stage.assert_shows(&["Same as VYRON", "Dracula", "cargo test"]);
        stage.click("Dracula");
        assert_eq!(stage.view().0, "Dracula");
        stage.click("Same as VYRON");
        assert_eq!(stage.view().0, "");
    }

    #[test]
    fn the_gallery_shows_only_the_dark_or_the_light() {
        let mut stage = stage("");
        stage.click("Light");
        stage.assert_shows(&["Same as VYRON", "Solarized Light"]);
        stage.assert_hides(&["Dracula", "Solarized Dark"]);
        stage.click("Dark");
        stage.assert_shows(&["Dracula"]);
        stage.assert_hides(&["Solarized Light"]);
    }

    /// The one in effect is in view when the gallery opens, however far.
    #[test]
    fn the_gallery_opens_at_the_one_in_effect() {
        let mut stage = stage("Evening");
        stage.draw();
        stage.draw();
        stage.assert_shows(&["Evening"]);
        stage.assert_hides(&["Same as VYRON"]);
    }
}
