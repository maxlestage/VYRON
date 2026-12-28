//! The centre of the window: the editors, side by side or with the preview of their Markdown.

use super::*;

/// The options of the editor, from the settings.
pub(super) fn editor_options(wb: &Workbench) -> editor::Options {
    let settings = &wb.config.settings;
    editor::Options {
        strings: Some(wb.strings()),
        font_size: settings.appearance.editor_font_size,
        line_numbers: settings.editor.line_numbers,
        relative_numbers: settings.editor.relative_line_numbers,
        line_height: settings.editor.line_height,
        cursor_surrounding_lines: settings.editor.cursor_surrounding_lines,
        highlight_current_line: settings.editor.highlight_current_line,
        cursor_blink: settings.editor.cursor_blink,
        cursor_style: settings.editor.cursor_style,
        minimap: settings.editor.minimap,
        indent_guides: settings.editor.indent_guides,
        rulers: rulers(&settings.editor.rulers),
        match_brackets: settings.editor.match_brackets,
        highlight_occurrences: settings.editor.highlight_occurrences,
        inline_problems: settings.editor.inline_problems,
        pane: wb.navigation.pane,
        sticky_scroll: settings.editor.sticky_scroll,
        auto_close: settings.editor.auto_close,
        indent_on_paste: settings.editor.indent_on_paste,
        smooth_caret: settings.editor.smooth_caret && !settings.appearance.reduce_motion,
        gutter_help: wb.strings().gutter_help,
        never_help: wb.strings().tl_margin_never,
        tried_help: wb.strings().tl_margin_tried,
        breakpoint_help: wb.strings().breakpoint_help,
        debug_line: None,
        suggestion_hint: wb.strings().inline_take,
        pin_hint: wb.strings().pm_open_hint,
        http_send: wb.strings().hc_send,
        spell: settings.editor.spell_check,
        inlay_hints: settings.editor.inlay_hints,
        code_lens: settings.editor.code_lens,
        semantic: settings.editor.semantic_highlighting,
        word_wrap: settings.editor.word_wrap,
        render_whitespace: settings.editor.render_whitespace,
        color_swatches: settings.editor.color_swatches,
    }
}

/// The columns of the rulers typed in the settings: numbers apart by commas
/// or spaces, in order, each once.
pub(super) fn parse_rulers(typed: &str) -> Vec<usize> {
    let mut columns: Vec<usize> = typed
        .split(|c: char| c == ',' || c == ';' || c.is_whitespace())
        .filter_map(|w| w.trim().parse().ok())
        .filter(|c| (1..=1000).contains(c))
        .collect();
    columns.sort_unstable();
    columns.dedup();
    columns
}

/// The first four columns of the rulers, as the editor takes them.
pub(super) fn rulers(columns: &[usize]) -> [u16; 4] {
    let mut out = [0; 4];
    for (slot, col) in out.iter_mut().zip(columns) {
        *slot = u16::try_from(*col).unwrap_or(u16::MAX);
    }
    out
}

/// Tells a document what the tests run of its lines.
fn tried_lines(wb: &mut Workbench, index: usize) {
    let shown = wb.config.settings.editor.tried_lines;
    let radar = &wb.understand.test_radar;
    let covered = radar.covered().filter(|_| shown);
    let root = wb.explorer.tree.as_ref().map(|tree| tree.root());
    vyron_editor_view::tried::update(&mut wb.docs[index], root, covered);
}

/// The editor of the active document, in the space left.
pub(super) fn active_editor(
    wb: &mut Workbench,
    ui: &mut Ui,
    t: &'static Strings,
    colors: &Palette,
) {
    let Some(index) = wb.active else {
        return;
    };
    let options = editor_options(wb);
    // A click elsewhere this frame would take the focus back at once: the
    // editor takes it on the next. A window keeps it until it closes.
    let clicking = ui.input(|i| i.pointer.any_pressed() || i.pointer.any_click());
    let wanted = wb.focus_editor && !modal::is_open(ui.ctx());
    if clicking && wanted {
        ui.ctx().request_repaint();
    } else if wanted
        && std::mem::take(&mut wb.focus_editor)
        && !ui.memory(|m| m.has_focus(crate::explorer_keys::focus_id()))
    {
        // (The explorer keeps the keyboard while it shows files.)
        let id = editor::id(wb.docs[index].id, wb.navigation.pane);
        ui.memory_mut(|m| m.request_focus(id));
    }
    wb.light_matches();
    let rect = ui.available_rect_before_wrap();
    // The preview of Markdown takes the right half, when there is room.
    let preview = wb.files.preview.open
        && wb.navigation.split.is_none()
        && wb.docs[index].language == Language::Markdown
        && rect.width() > 520.0;
    let editor_rect = if preview {
        Rect::from_min_max(rect.min, pos2(rect.center().x.round(), rect.max.y))
    } else {
        rect
    };
    let mut left = ui.new_child(egui::UiBuilder::new().max_rect(editor_rect));
    let blame = wb.config.settings.editor.inline_blame;
    tried_lines(wb, index);
    let doc = &mut wb.docs[index];
    crate::git::update_hunks(doc);
    crate::git::update_blame(doc, blame, t);
    crate::lsp::before_editor(wb, &mut left, index);
    crate::inline::before_editor(wb, &mut left, index);
    crate::snippets::before_editor(wb, &mut left, index, options.pane);
    crate::emmet::before_editor(wb, &mut left, index, options.pane);
    crate::markdown_tools::before_editor(wb, &mut left, index, options.pane);
    let mut options = options;
    options.debug_line = wb.running.debug.line_in(&wb.docs[index]);
    let doc = &mut wb.docs[index];
    let label = doc.title();
    let doc_id = doc.id;
    let out = editor::show(&mut left, doc, options, colors, &label);
    wb.editor_wheel_zoom(&left, left.min_rect());
    if let Some(id) = out.pin {
        wb.show_memory(Some(id));
    }
    if let Some(c) = out.command {
        wb.queue.push(c);
    }
    if let Some(line) = out.http {
        wb.send_http(doc_id, line);
    }
    if let Some(at) = out.lens {
        wb.lsp_lens_run(doc_id, at);
    }
    crate::emmet::after_editor(wb, index);
    crate::snippets::after_editor(wb, index);
    let d = &mut wb.docs[index];
    d.view.carets.note(&d.buffer);
    crate::lsp::after_editor(wb, &mut left, index, &out);
    crate::inline::after_editor(wb, &left, index, &out);
    if let Some(word) = &out.spell_add {
        wb.spell_add(word);
    }
    wb.autocorrect(index, out.typed);
    crate::find::bar(wb, &mut left, editor_rect, options.minimap, t, colors);
    crate::ai_edit::bar(wb, &mut left, editor_rect, t, colors);
    crate::conflict::bar(wb, &mut left, editor_rect, t, colors);
    if preview {
        let right = Rect::from_min_max(pos2(editor_rect.max.x, rect.min.y), rect.max);
        markdown_preview(wb, ui, index, right, t, colors);
    }
    ui.advance_cursor_after_rect(rect);
}

/// The editor split in two: the chosen side, and the other one beside it.
pub(super) fn split_editors(
    wb: &mut Workbench,
    ui: &mut Ui,
    t: &'static Strings,
    colors: &Palette,
) {
    let Some(other_id) = wb.navigation.split.as_ref().map(|s| s.doc) else {
        return;
    };
    let Some(other) = wb.index_of(other_id) else {
        // Its document was closed: one side again.
        wb.navigation.split = None;
        wb.navigation.pane = 0;
        return;
    };
    let rect = ui.available_rect_before_wrap();
    let (down, share) = wb
        .navigation
        .split
        .as_ref()
        .map_or((false, 0.5), |s| (s.down, s.share));
    // The line between the sides: dragged, it gives one more room; a
    // double click puts it back in the middle.
    let (halves, line) = if down {
        let middle = (rect.top() + rect.height() * share).round();
        (
            [
                Rect::from_min_max(rect.min, pos2(rect.max.x, middle - 3.0)),
                Rect::from_min_max(pos2(rect.min.x, middle + 3.0), rect.max),
            ],
            Rect::from_min_max(
                pos2(rect.left(), middle - 3.0),
                pos2(rect.right(), middle + 3.0),
            ),
        )
    } else {
        let middle = (rect.left() + rect.width() * share).round();
        (
            [
                Rect::from_min_max(rect.min, pos2(middle - 3.0, rect.max.y)),
                Rect::from_min_max(pos2(middle + 3.0, rect.min.y), rect.max),
            ],
            Rect::from_min_max(
                pos2(middle - 3.0, rect.top()),
                pos2(middle + 3.0, rect.bottom()),
            ),
        )
    };
    let grip = ui
        .interact(
            line,
            Id::unique("vyron-split-line"),
            Sense::click_and_drag(),
        )
        .on_hover_cursor(if down {
            egui::CursorIcon::ResizeRow
        } else {
            egui::CursorIcon::ResizeColumn
        });
    let lit = grip.hovered() || grip.dragged();
    let stroke = if lit {
        Stroke::new(2.0, colors.accent)
    } else {
        Stroke::new(1.0, mix(colors.background, colors.border, 0.8))
    };
    if down {
        ui.painter().hline(
            (line.left() + 4.0)..=(line.right() - 4.0),
            line.center().y,
            stroke,
        );
    } else {
        ui.painter().vline(
            line.center().x,
            (line.top() + 4.0)..=(line.bottom() - 4.0),
            stroke,
        );
    }
    if let Some(split) = wb.navigation.split.as_mut() {
        if grip.double_clicked() {
            split.share = 0.5;
        } else if grip.dragged()
            && let Some(pos) = grip.interact_pointer_pos()
        {
            let share = if down {
                (pos.y - rect.top()) / rect.height()
            } else {
                (pos.x - rect.left()) / rect.width()
            };
            split.share = share.clamp(crate::split::SHARE_LEAST, 1.0 - crate::split::SHARE_LEAST);
        }
    }
    let chosen = wb.navigation.pane.min(1);

    // The chosen side: its breadcrumbs, its editor, everything as usual.
    let mut side = ui.new_child(egui::UiBuilder::new().max_rect(halves[chosen]));
    side.set_clip_rect(halves[chosen]);
    breadcrumbs(wb, &mut side, colors);
    crate::crumbs::show(wb, side.ctx(), colors);
    crate::json_tools::crammed_banner(wb, &mut side, t, colors);
    crate::lsp::install_banner(wb, &mut side, t, colors);
    active_editor(wb, &mut side, t, colors);

    // The other side: its name, and its editor with its own state.
    let area = halves[1 - chosen];
    let mut side = ui.new_child(egui::UiBuilder::new().max_rect(area));
    side.set_clip_rect(area);
    let (head, _) = side.allocate_exact_size(vec2(area.width(), 24.0), Sense::hover());
    let doc = &wb.docs[other];
    side.painter().text(
        pos2(head.left() + 16.0, head.center().y - 2.0),
        Align2::LEFT_CENTER,
        format!("●  {}", doc.title()),
        FontId::proportional(12.0),
        colors.text_muted,
    );
    let mut options = editor_options(wb);
    options.pane = 1 - chosen;
    if let Some(split) = wb.navigation.split.as_mut() {
        split.follow(&wb.docs[other]);
        split.trade(&mut wb.docs[other]);
    }
    tried_lines(wb, other);
    crate::git::update_hunks(&mut wb.docs[other]);
    crate::lsp::before_editor(wb, &mut side, other);
    crate::snippets::before_editor(wb, &mut side, other, options.pane);
    crate::emmet::before_editor(wb, &mut side, other, options.pane);
    crate::markdown_tools::before_editor(wb, &mut side, other, options.pane);
    options.debug_line = wb.running.debug.line_in(&wb.docs[other]);
    let doc = &mut wb.docs[other];
    let label = doc.title();
    let doc_id = doc.id;
    let out = editor::show(&mut side, doc, options, colors, &label);
    wb.editor_wheel_zoom(&side, side.min_rect());
    if let Some(id) = out.pin {
        wb.show_memory(Some(id));
    }
    if let Some(c) = out.command {
        wb.queue.push(c);
    }
    if let Some(line) = out.http {
        wb.send_http(doc_id, line);
    }
    if let Some(at) = out.lens {
        wb.lsp_lens_run(doc_id, at);
    }
    if let Some(word) = &out.spell_add {
        wb.spell_add(word);
    }
    crate::emmet::after_editor(wb, other);
    crate::snippets::after_editor(wb, other);
    let d = &mut wb.docs[other];
    d.view.carets.note(&d.buffer);
    wb.autocorrect(other, out.typed);
    if let Some(split) = wb.navigation.split.as_mut() {
        split.trade(&mut wb.docs[other]);
    }
    // A little in the shade, until it is chosen.
    side.painter()
        .rect_filled(area, 0.0, colors.background.gamma_multiply(0.18));
    if out.focused {
        wb.choose_side(1 - chosen);
        ui.ctx().request_repaint();
    }
    ui.advance_cursor_after_rect(rect);
}

/// The preview of the Markdown document, beside its text.
pub(super) fn markdown_preview(
    wb: &mut Workbench,
    ui: &mut Ui,
    index: usize,
    rect: Rect,
    t: &'static Strings,
    colors: &Palette,
) {
    let doc = &wb.docs[index];
    let (id, version) = (doc.id, doc.buffer.version());
    let blocks = wb
        .files
        .preview
        .blocks(id, version, || doc.buffer.rope().text());
    let (line, _) = doc.buffer.caret_position();
    wb.files.preview.follow(id, line, &blocks);
    // A line between the text and its preview, and a title with a close button.
    ui.painter().vline(
        rect.left(),
        rect.y_range(),
        Stroke::new(1.0, mix(colors.background, colors.border, 0.8)),
    );
    let head = Rect::from_min_max(rect.min, pos2(rect.max.x, rect.min.y + 30.0));
    let painter = ui.painter_at(head);
    painter.text(
        pos2(head.left() + 16.0, head.center().y),
        Align2::LEFT_CENTER,
        icons::PREVIEW,
        icon(13.0),
        colors.text_muted,
    );
    painter.text(
        pos2(head.left() + 36.0, head.center().y),
        Align2::LEFT_CENTER,
        t.preview,
        strong(12.0),
        colors.text_muted,
    );
    let title = ui.interact(
        Rect::from_min_max(head.min, pos2(head.left() + 120.0, head.max.y)),
        Id::unique("vyron-preview-title"),
        Sense::hover(),
    );
    title.on_hover_text(t.preview_help);
    let spot = Rect::from_center_size(pos2(head.right() - 18.0, head.center().y), vec2(22.0, 22.0));
    let mut b = ui.new_child(egui::UiBuilder::new().max_rect(spot));
    let close = format!("{} {}", t.close, t.preview);
    if icon_button(&mut b, icons::CLOSE, &close, 20.0, false, colors)
        .on_hover_text(t.command(CommandId::MarkdownPreview))
        .clicked()
    {
        wb.files.preview.open = false;
    }
    let body = Rect::from_min_max(pos2(rect.min.x + 1.0, head.max.y), rect.max);
    let base = wb.docs[index]
        .path
        .as_deref()
        .and_then(std::path::Path::parent)
        .map(std::path::Path::to_path_buf);
    match crate::markdown::show(
        ui,
        body,
        &mut wb.files.preview,
        &blocks,
        base.as_deref(),
        colors,
        t,
    ) {
        Some(crate::markdown::Action::Line(line)) => {
            let d = &mut wb.docs[index];
            let at = d.buffer.position_at(line, 0);
            d.buffer.set_caret(at, false);
            d.view.scroll_to_caret = true;
            wb.focus_editor = true;
        }
        Some(crate::markdown::Action::Task(line)) => {
            // Only the box changes: the caret and the selection stay.
            let d = &mut wb.docs[index];
            if line < d.buffer.rope().len_lines() {
                let text = d.buffer.rope().line(line).to_string();
                if let Some((at, done)) = crate::markdown_tools::task_box(&text) {
                    let from = d.buffer.position_at(line, 0) + at;
                    let tick = if done { " " } else { "x" };
                    d.buffer.apply_edits(&[(from..from + 1, tick.to_owned())]);
                }
            }
        }
        Some(crate::markdown::Action::Link(link)) => follow_link(wb, ui, index, &link, &blocks),
        None => {}
    }
}

/// Follows a link of the preview: a web page, a title of the document, a file.
pub(super) fn follow_link(
    wb: &mut Workbench,
    ui: &Ui,
    index: usize,
    link: &str,
    blocks: &[crate::markdown::Placed],
) {
    let t = wb.strings();
    if let Some(anchor) = link.strip_prefix('#') {
        if !wb.files.preview.go_to_anchor(anchor, blocks) {
            wb.say(Level::Warn, fill(t.preview_no_link, &[&link]));
        }
        return;
    }
    if link.contains("://") || link.starts_with("mailto:") {
        ui.ctx().open_url(egui::OpenUrl::new_tab(link));
        return;
    }
    let base = wb.docs[index]
        .path
        .as_ref()
        .and_then(|p| p.parent().map(Path::to_path_buf));
    // A Markdown file opens at the title its anchor names.
    if let Some(followed) =
        crate::markdown_links::resolve("", link, base.as_deref(), &|p| wb.online_has(p))
        && let Some(path) = followed.path
    {
        wb.open_at(path, followed.line, 0);
        return;
    }
    let file = link
        .split('#')
        .next()
        .unwrap_or_default()
        .replace("%20", " ");
    match base.map(|b| b.join(&file)) {
        Some(path) if !file.is_empty() && path.exists() => wb.open_path(path),
        _ => wb.say(Level::Warn, fill(t.preview_no_link, &[&link])),
    }
}

pub(super) fn central(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    let panel = egui::CentralPanel::default()
        .frame(Frame::new())
        .show(ui, |ui| {
            let page = wb.online_page().is_some();
            if !page
                && wb.neovim_running()
                && let Some(view) = &mut wb.app.nvim.view
            {
                // Neovim draws everything: its windows, tabs and status lines.
                let bg = view.nvim.screen().background;
                let fill = Color32::from_rgb((bg >> 16) as u8, (bg >> 8) as u8, bg as u8);
                let size = wb.app.nvim.font_size;
                island(fill, colors, Margin::same(6)).show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    crate::nvim_view::show(ui, view, size);
                });
                return;
            }
            let fill = colors.background;
            island(
                fill,
                colors,
                Margin {
                    left: 4,
                    right: 4,
                    top: 0,
                    bottom: 8,
                },
            )
            .show(ui, |ui| {
                ui.set_min_size(ui.available_size());
                if page {
                    tabs(wb, ui, colors);
                    online_parts::page(wb, ui, t, colors);
                    return;
                }
                if wb.docs.is_empty() {
                    wb.navigation.split = None;
                    wb.navigation.pane = 0;
                    welcome(wb, ui, t, colors);
                    return;
                }
                tabs(wb, ui, colors);
                if wb.navigation.split.is_some() {
                    split_editors(wb, ui, t, colors);
                } else {
                    breadcrumbs(wb, ui, colors);
                    crate::crumbs::show(wb, ui.ctx(), colors);
                    crate::json_tools::crammed_banner(wb, ui, t, colors);
                    if wb.notebook_shown() {
                        crate::notebook::show(wb, ui, t, colors);
                    } else {
                        crate::notebook::json_banner(wb, ui, t, colors);
                        crate::lsp::install_banner(wb, ui, t, colors);
                        crate::markdown_tools::toolbar(wb, ui, t, colors);
                        active_editor(wb, ui, t, colors);
                    }
                }
            });
        });
    // A file dragged from the explorer and let go over the editor opens.
    if !wb.neovim_running()
        && let Some(path) = dropped_on(ui.ctx(), panel.response.rect, colors)
    {
        wb.open_path_kept(path);
    }
}

/// A file of the explorer let go over `rect`: framed while it is held
/// there, given when it is let go.
pub(super) fn dropped_on(ctx: &egui::Context, rect: Rect, colors: &Palette) -> Option<PathBuf> {
    let held = egui::DragAndDrop::payload::<crate::files::Dragged>(ctx)?;
    if held.0.is_dir() || !ctx.pointer_latest_pos().is_some_and(|p| rect.contains(p)) {
        return None;
    }
    if !ctx.input(|i| i.pointer.any_released()) {
        if ctx.input(|i| i.modifiers.shift) {
            return None;
        }
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            Id::unique("vyron-drop-editor"),
        ));
        painter.rect_stroke(
            rect.shrink(6.0),
            10.0,
            Stroke::new(2.0, colors.accent.gamma_multiply(0.7)),
            egui::StrokeKind::Inside,
        );
        return None;
    }
    egui::DragAndDrop::take_payload::<crate::files::Dragged>(ctx).map(|d| d.0.clone())
}
