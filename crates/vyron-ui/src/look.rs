//! From a VYRON theme to the look of egui: the colors and sizes come from
//! `vyron-panel`, the fonts are loaded here.

pub use vyron_panel::look::*;

/// The icons of Nerd Fonts (MIT license): file types, Git, diagnostics.
const NERD_SYMBOLS: &[u8] = include_bytes!("../fonts/SymbolsNerdFontMono-Regular.ttf");

/// Inter (SIL Open Font License), the font of the interface: its Latin letters.
const INTER: &[u8] = include_bytes!("../fonts/Inter-Regular.ttf");
const INTER_SEMIBOLD: &[u8] = include_bytes!("../fonts/Inter-SemiBold.ttf");

/// JetBrains Mono (SIL Open Font License), the font of the code, and its italics.
const MONO: &[u8] = include_bytes!("../fonts/JetBrainsMono-Regular.ttf");
const MONO_ITALIC: &[u8] = include_bytes!("../fonts/JetBrainsMono-Italic.ttf");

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
    for f in fallbacks.iter().cloned().chain([
        "nerd-symbols".to_owned(),
        "mono".to_owned(),
        "Hack".to_owned(),
    ]) {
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

#[cfg(test)]
mod tests {
    use super::*;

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

    /// The keys of macOS in the menus and the tips (⌃ ⌥ ⇧ ⌘, the arrows,
    /// return…) each have a glyph in the fonts of the interface: no empty
    /// box in place of Control or Option.
    #[test]
    fn the_keys_of_macos_have_a_glyph() {
        let ctx = egui::Context::default();
        ctx.set_fonts(fonts());
        // One frame, so that the fonts are loaded.
        let mut frame = ctx.run_ui(Default::default(), |_| {});
        frame.textures_delta.clear();
        for family in [
            egui::FontFamily::Proportional,
            egui::FontFamily::Name(STRONG.into()),
        ] {
            let font = egui::FontId::new(13.0, family);
            for key in vyron_core::shortcut::MAC_KEY_GLYPHS.chars() {
                assert!(
                    ctx.fonts_mut(|f| f.has_glyph(&font, key)),
                    "no glyph for {key} in {font:?}"
                );
            }
        }
    }
}
