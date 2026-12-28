//! The settings of the editor.

use super::*;

pub(super) fn typing_rows(
    ui: &mut Ui,
    rows: &mut Rows,
    prefs: &mut Preferences,
    t: &'static Strings,
) {
    use Category as C;
    let colors = rows.colors;
    let d = &mut prefs.draft;
    // Editor.
    rows.row(
        ui,
        C::Editor,
        t.tab_size,
        t.d_tab_size,
        "editor.tab_size",
        |ui| {
            ui.add(egui::DragValue::new(&mut d.editor.tab_size).range(1..=16));
        },
    );
    rows.row(
        ui,
        C::Editor,
        t.insert_spaces,
        t.d_insert_spaces,
        "editor.insert_spaces",
        |ui| toggle(ui, &mut d.editor.insert_spaces, colors, t.insert_spaces),
    );
    rows.row(
        ui,
        C::Editor,
        t.detect_indentation,
        t.d_detect_indentation,
        "editor.detect_indentation",
        |ui| {
            toggle(
                ui,
                &mut d.editor.detect_indentation,
                colors,
                t.detect_indentation,
            )
        },
    );
    rows.row(
        ui,
        C::Editor,
        t.line_numbers,
        t.d_line_numbers,
        "editor.line_numbers",
        |ui| toggle(ui, &mut d.editor.line_numbers, colors, t.line_numbers),
    );
    rows.row(
        ui,
        C::Editor,
        t.l_relative_numbers,
        t.d_relative_numbers,
        "editor.relative_line_numbers",
        |ui| {
            toggle(
                ui,
                &mut d.editor.relative_line_numbers,
                colors,
                t.l_relative_numbers,
            )
        },
    );
    rows.row(
        ui,
        C::Editor,
        t.l_line_height,
        t.d_line_height,
        "editor.line_height",
        |ui| {
            ui.add(egui::Slider::new(&mut d.editor.line_height, 1.0..=2.5).step_by(0.01));
        },
    );
    rows.row(
        ui,
        C::Editor,
        t.l_surrounding_lines,
        t.d_surrounding_lines,
        "editor.cursor_surrounding_lines",
        |ui| {
            ui.add(egui::Slider::new(
                &mut d.editor.cursor_surrounding_lines,
                0..=20,
            ));
        },
    );
    rows.row(
        ui,
        C::Editor,
        t.highlight_line,
        t.d_highlight,
        "editor.highlight_current_line",
        |ui| {
            toggle(
                ui,
                &mut d.editor.highlight_current_line,
                colors,
                t.highlight_line,
            )
        },
    );
    rows.row(
        ui,
        C::Editor,
        t.cursor_blink,
        t.d_cursor_blink,
        "editor.cursor_blink",
        |ui| toggle(ui, &mut d.editor.cursor_blink, colors, t.cursor_blink),
    );
    rows.row(
        ui,
        C::Editor,
        t.l_cursor_style,
        t.d_cursor_style,
        "editor.cursor_style",
        |ui| {
            use vyron_settings::CursorStyle;
            let styles = [
                (CursorStyle::Line, t.cursor_line),
                (CursorStyle::Block, t.cursor_block),
                (CursorStyle::Underline, t.cursor_underline),
            ];
            let name = |s: CursorStyle| {
                styles
                    .iter()
                    .find(|(x, _)| *x == s)
                    .map_or(t.cursor_line, |(_, n)| *n)
            };
            named(
                egui::ComboBox::from_id_salt("vyron-cursor-style")
                    .selected_text(name(d.editor.cursor_style))
                    .show_ui(ui, |ui| {
                        for (s, n) in styles {
                            ui.selectable_value(&mut d.editor.cursor_style, s, n);
                        }
                    })
                    .response,
                t.l_cursor_style,
            );
        },
    );
    rows.row(
        ui,
        C::Editor,
        t.md_toolbar,
        t.d_md_toolbar,
        "editor.markdown_toolbar",
        |ui| toggle(ui, &mut d.editor.markdown_toolbar, colors, t.md_toolbar),
    );
    rows.row(
        ui,
        C::Editor,
        t.l_minimap,
        t.d_minimap,
        "editor.minimap",
        |ui| toggle(ui, &mut d.editor.minimap, colors, t.l_minimap),
    );
    rows.row(
        ui,
        C::Editor,
        t.l_guides,
        t.d_guides,
        "editor.indent_guides",
        |ui| toggle(ui, &mut d.editor.indent_guides, colors, t.l_guides),
    );
    let typed = &mut prefs.rulers;
    rows.row(
        ui,
        C::Editor,
        t.l_rulers,
        t.d_rulers,
        "editor.rulers",
        |ui| {
            if ui
                .add(
                    TextEdit::singleline(typed)
                        .hint_text("80, 100")
                        .desired_width(160.0),
                )
                .changed()
            {
                d.editor.rulers = parse_rulers(typed);
            }
        },
    );
    rows.row(
        ui,
        C::Editor,
        t.l_smooth_caret,
        t.d_smooth_caret,
        "editor.smooth_caret",
        |ui| toggle(ui, &mut d.editor.smooth_caret, colors, t.l_smooth_caret),
    );
    rows.row(
        ui,
        C::Editor,
        t.l_match_brackets,
        t.d_match_brackets,
        "editor.match_brackets",
        |ui| toggle(ui, &mut d.editor.match_brackets, colors, t.l_match_brackets),
    );
    rows.row(
        ui,
        C::Editor,
        t.l_occurrences,
        t.d_occurrences,
        "editor.highlight_occurrences",
        |ui| {
            toggle(
                ui,
                &mut d.editor.highlight_occurrences,
                colors,
                t.l_occurrences,
            )
        },
    );
}

pub(super) fn text_rows(
    ui: &mut Ui,
    rows: &mut Rows,
    prefs: &mut Preferences,
    t: &'static Strings,
) {
    use Category as C;
    let colors = rows.colors;
    let d = &mut prefs.draft;
    rows.row(
        ui,
        C::Editor,
        t.l_auto_close,
        t.d_auto_close,
        "editor.auto_close",
        |ui| toggle(ui, &mut d.editor.auto_close, colors, t.l_auto_close),
    );
    rows.row(
        ui,
        C::Editor,
        t.l_indent_on_paste,
        t.d_indent_on_paste,
        "editor.indent_on_paste",
        |ui| {
            toggle(
                ui,
                &mut d.editor.indent_on_paste,
                colors,
                t.l_indent_on_paste,
            )
        },
    );
    rows.row(ui, C::Editor, t.l_emmet, t.d_emmet, "editor.emmet", |ui| {
        toggle(ui, &mut d.editor.emmet, colors, t.l_emmet)
    });
    rows.row(
        ui,
        C::Editor,
        t.l_snippets,
        t.d_snippets,
        "editor.snippets",
        |ui| toggle(ui, &mut d.editor.snippets, colors, t.l_snippets),
    );
    rows.row(
        ui,
        C::Editor,
        t.l_inlay_hints,
        t.d_inlay_hints,
        "editor.inlay_hints",
        |ui| toggle(ui, &mut d.editor.inlay_hints, colors, t.l_inlay_hints),
    );
    rows.row(
        ui,
        C::Editor,
        t.l_code_lens,
        t.d_code_lens,
        "editor.code_lens",
        |ui| toggle(ui, &mut d.editor.code_lens, colors, t.l_code_lens),
    );
    rows.row(
        ui,
        C::Editor,
        t.l_semantic,
        t.d_semantic,
        "editor.semantic_highlighting",
        |ui| {
            toggle(
                ui,
                &mut d.editor.semantic_highlighting,
                colors,
                t.l_semantic,
            )
        },
    );
    rows.row(
        ui,
        C::Editor,
        t.l_word_wrap,
        t.d_word_wrap,
        "editor.word_wrap",
        |ui| toggle(ui, &mut d.editor.word_wrap, colors, t.l_word_wrap),
    );
    rows.row(
        ui,
        C::Editor,
        t.l_word_count,
        t.d_word_count,
        "editor.word_count",
        |ui| toggle(ui, &mut d.editor.word_count, colors, t.l_word_count),
    );
    rows.row(
        ui,
        C::Editor,
        t.l_mouse_wheel_zoom,
        t.d_mouse_wheel_zoom,
        "editor.mouse_wheel_zoom",
        |ui| {
            toggle(
                ui,
                &mut d.editor.mouse_wheel_zoom,
                colors,
                t.l_mouse_wheel_zoom,
            )
        },
    );
    rows.row(
        ui,
        C::Editor,
        t.l_render_whitespace,
        t.d_render_whitespace,
        "editor.render_whitespace",
        |ui| {
            toggle(
                ui,
                &mut d.editor.render_whitespace,
                colors,
                t.l_render_whitespace,
            )
        },
    );
    rows.row(
        ui,
        C::Editor,
        t.l_color_swatches,
        t.d_color_swatches,
        "editor.color_swatches",
        |ui| toggle(ui, &mut d.editor.color_swatches, colors, t.l_color_swatches),
    );
    rows.row(
        ui,
        C::Editor,
        t.l_inline_problems,
        t.d_inline_problems,
        "editor.inline_problems",
        |ui| {
            toggle(
                ui,
                &mut d.editor.inline_problems,
                colors,
                t.l_inline_problems,
            )
        },
    );
    rows.row(
        ui,
        C::Editor,
        t.l_word_suggestions,
        t.d_word_suggestions,
        "editor.word_suggestions",
        |ui| {
            toggle(
                ui,
                &mut d.editor.word_suggestions,
                colors,
                t.l_word_suggestions,
            )
        },
    );
    rows.row(
        ui,
        C::Editor,
        t.l_inline_blame,
        t.d_inline_blame,
        "editor.inline_blame",
        |ui| toggle(ui, &mut d.editor.inline_blame, colors, t.l_inline_blame),
    );
    rows.row(
        ui,
        C::Editor,
        t.l_tried_lines,
        t.d_tried_lines,
        "editor.tried_lines",
        |ui| toggle(ui, &mut d.editor.tried_lines, colors, t.l_tried_lines),
    );
    rows.row(
        ui,
        C::Editor,
        t.l_spell_check,
        t.d_spell_check,
        "editor.spell_check",
        |ui| toggle(ui, &mut d.editor.spell_check, colors, t.l_spell_check),
    );
    rows.row(
        ui,
        C::Editor,
        t.l_spell_languages,
        t.d_spell_languages,
        "editor.spell_languages",
        |ui| {
            // Those in use, chosen or not: a change makes the choice.
            let used = crate::spell::languages(d);
            ui.horizontal(|ui| {
                for lang in vyron_editor_view::spelling::Lang::ALL {
                    let mut on = used.contains(&lang);
                    if ui.checkbox(&mut on, lang.native_name()).changed() {
                        let mut chosen: Vec<String> =
                            used.iter().map(|l| l.code().to_owned()).collect();
                        chosen.retain(|c| c != lang.code());
                        if on {
                            chosen.push(lang.code().to_owned());
                        }
                        d.editor.spell_languages = chosen;
                    }
                }
            });
        },
    );
    rows.row(
        ui,
        C::Editor,
        t.l_autocorrect,
        t.d_autocorrect,
        "editor.autocorrect",
        |ui| toggle(ui, &mut d.editor.autocorrect, colors, t.l_autocorrect),
    );
    rows.row(
        ui,
        C::Editor,
        t.l_sticky_scroll,
        t.d_sticky_scroll,
        "editor.sticky_scroll",
        |ui| toggle(ui, &mut d.editor.sticky_scroll, colors, t.l_sticky_scroll),
    );
    rows.row(
        ui,
        C::Editor,
        t.l_format_on_save,
        t.d_format_on_save,
        "editor.format_on_save",
        |ui| toggle(ui, &mut d.editor.format_on_save, colors, t.l_format_on_save),
    );
}
