//! The tabs of the open files, their menu, and the path under them.

use super::*;
use vyron_core::paths::readable;

pub(super) fn tabs(wb: &mut Workbench, ui: &mut Ui, colors: &Palette) {
    let t = wb.strings();
    let mut activate = None;
    let mut close = None;
    let mut close_many = None;
    let mut run = None;
    let closed_count = wb.closed_tabs().len();
    // A page over Neovim has its own tab: the documents wait for the editor
    // of VYRON.
    let over = wb.neovim_running();
    let closed_any = closed_count > 0 && !over;
    let mut file_action = None;
    let mut pin = None;
    let mut keep = None;
    let mut of_page = None;
    let mut rects = Vec::with_capacity(wb.docs.len());
    let mut dragged = None;
    let height = 42.0;
    let (strip, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    // At the right, the tabs closed that can come back: a click lists them.
    let mut tabs_rect = strip.shrink2(vec2(4.0, 0.0));
    if closed_any {
        let label = format!("{} {closed_count}", icons::HISTORY);
        let width = 54.0;
        let place = Rect::from_min_max(
            pos2(tabs_rect.right() - width, tabs_rect.top() + 9.0),
            pos2(tabs_rect.right(), tabs_rect.bottom() - 9.0),
        );
        tabs_rect.max.x -= width + 4.0;
        let hint = fill(t.tabs_closed, &[&closed_count]);
        // In a child of its own: the row below keeps its place.
        let mut corner = ui.new_child(egui::UiBuilder::new().max_rect(place));
        let r = corner
            .put(
                place,
                egui::Button::new(
                    RichText::new(label)
                        .font(icon(13.0))
                        .color(colors.text_muted),
                )
                .frame(false),
            )
            .on_hover_text(&hint);
        r.widget_info(|| WidgetInfo::labeled(Role::Button, true, &hint));
        if r.clicked() {
            run = Some(CommandId::ReopenClosedTabFrom);
        }
    }
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(tabs_rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    ScrollArea::horizontal()
        .id_salt("vyron-tabs")
        .auto_shrink([false, true])
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(&mut child, |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.horizontal(|ui| {
                let docs = wb.docs.iter().enumerate();
                for (i, doc) in docs.filter(|_| !over) {
                    let selected = wb.active == Some(i);
                    let title = doc.title();
                    let dirty = doc.is_dirty();
                    let font = if selected {
                        strong(13.0)
                    } else {
                        FontId::proportional(13.0)
                    };
                    let color = if selected {
                        colors.text
                    } else {
                        colors.text_muted
                    };
                    // A preview tab: in italics, until it is kept.
                    let galley = italic_if(ui.painter(), &title, font, color, doc.preview);
                    let width = galley.size().x + 66.0;
                    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
                    // Its own id: the drag follows the tab when it moves.
                    let r = ui.interact(
                        rect,
                        Id::unique(("vyron-tab", doc.id)),
                        Sense::click_and_drag(),
                    );
                    rects.push(rect);
                    if r.drag_started() {
                        activate = Some(i);
                    }
                    if r.dragged() {
                        dragged = r.interact_pointer_pos().map(|p| (i, p.x));
                    }
                    r.widget_info(|| WidgetInfo::selected(Role::Tab, true, selected, &title));
                    let pill = rect.shrink2(vec2(0.0, 6.0));
                    let painter = ui.painter();
                    let tint = language_color(doc.language, colors);
                    if selected {
                        painter.rect_filled(pill, 9.0, mix(colors.background, colors.text, 0.06));
                        painter.rect_filled(
                            Rect::from_center_size(
                                pos2(pill.center().x, pill.bottom() - 1.0),
                                vec2(pill.width() - 24.0, 2.0),
                            ),
                            1.0,
                            mix(tint, colors.accent, 0.4),
                        );
                    } else if r.hovered() {
                        painter.rect_filled(pill, 9.0, mix(colors.background, colors.text, 0.035));
                    }
                    let chip = Rect::from_center_size(
                        pos2(pill.left() + 18.0, pill.center().y),
                        vec2(17.0, 13.0),
                    );
                    painter.rect_filled(chip, 3.5, tint.gamma_multiply(0.16));
                    painter.text(
                        chip.center() + vec2(0.0, 0.5),
                        Align2::CENTER_CENTER,
                        badge(doc.language),
                        FontId::monospace(8.0),
                        tint,
                    );
                    painter.galley(
                        pos2(pill.left() + 34.0, pill.center().y - galley.size().y / 2.0),
                        galley,
                        colors.text,
                    );
                    // Close: a dot when there are changes, a cross on hover.
                    let x_rect = Rect::from_center_size(
                        pos2(pill.right() - 15.0, pill.center().y),
                        vec2(20.0, 20.0),
                    );
                    let x = ui.interact(
                        x_rect,
                        Id::unique(("vyron-tab-close", doc.id)),
                        Sense::click(),
                    );
                    let x_label = if doc.pinned {
                        format!("{} {title}", t.tab_unpin)
                    } else {
                        format!("× {title}")
                    };
                    x.widget_info(|| WidgetInfo::labeled(Role::Button, true, &x_label));
                    let painter = ui.painter();
                    if x.hovered() {
                        painter.rect_filled(x_rect, 6.0, mix(colors.surface_alt, colors.text, 0.1));
                    }
                    if dirty && !x.hovered() {
                        painter.circle_filled(x_rect.center(), 4.0, colors.accent);
                    } else if doc.pinned {
                        // The pin, which unpins.
                        painter.text(
                            x_rect.center(),
                            Align2::CENTER_CENTER,
                            icons::PINNED,
                            FontId::proportional(12.5),
                            if x.hovered() {
                                colors.text
                            } else {
                                colors.text_muted
                            },
                        );
                    } else if doc.buffer.is_read_only() && !x.hovered() {
                        // A lock: read only; the cross when pointed at.
                        painter.text(
                            x_rect.center(),
                            Align2::CENTER_CENTER,
                            icons::LOCK,
                            FontId::proportional(12.0),
                            colors.warning,
                        );
                    } else if selected || r.hovered() || x.hovered() {
                        painter.text(
                            x_rect.center(),
                            Align2::CENTER_CENTER,
                            icons::CLOSE,
                            FontId::proportional(13.0),
                            colors.text_muted,
                        );
                    }
                    if x.clicked() && doc.pinned {
                        pin = Some(i);
                    } else if x.clicked() {
                        close = Some(i);
                    } else if r.clicked() {
                        activate = Some(i);
                    }
                    if r.double_clicked() && doc.preview {
                        keep = Some(i);
                    }
                    if doc.preview && r.hovered() {
                        r.clone().on_hover_text(t.tab_preview);
                    }
                    if r.middle_clicked() && !doc.pinned {
                        close = Some(i);
                    }
                    if doc.pinned && x.hovered() {
                        x.clone().on_hover_text(t.tab_unpin);
                    }
                    r.context_menu(|ui| {
                        match tab_menu(ui, t, doc.path.as_deref(), doc.pinned, closed_any) {
                            Some(TabAction::Close) => close = Some(i),
                            Some(TabAction::Pin) => pin = Some(i),
                            Some(TabAction::Many(c)) => close_many = Some((c, i)),
                            Some(TabAction::Run(c)) => run = Some(c),
                            Some(TabAction::File(a)) => file_action = Some(a),
                            None => {}
                        }
                    });
                }
                of_page = online_parts::page_tabs(wb, ui, height, t, colors);
            });
        });
    match of_page {
        Some(online_parts::TabAct::Show(path)) => wb.online_show_page(&path),
        Some(online_parts::TabAct::Close(path)) => wb.online_close_page(&path),
        Some(online_parts::TabAct::Keep(path)) => wb.online_keep_page(&path),
        None => {}
    }
    if let Some(i) = activate {
        wb.activate(i);
    }
    // A tab dragged past the middle of another takes its place.
    if let Some((from, x)) = dragged {
        let to = rects.iter().enumerate().find_map(|(j, r)| {
            let past = if j > from {
                x > r.center().x
            } else {
                x < r.center().x
            };
            (j != from && r.x_range().contains(x) && past).then_some(j)
        });
        if let Some(to) = to {
            wb.move_tab(from, to);
        }
    }
    if let Some(i) = close {
        wb.close(i);
    }
    if let Some(i) = pin {
        wb.toggle_pin(i);
    }
    if let Some(i) = keep {
        wb.keep_tab(i);
    }
    if let Some((command, i)) = close_many {
        let ids = wb.tabs_to_close(command, Some(i));
        wb.close_many(ids);
    }
    if let Some(command) = run {
        wb.run(command);
    }
    if let Some(action) = file_action {
        let ctx = ui.ctx().clone();
        wb.file_action(action, &ctx);
    }
}

/// A name laid out on one line, in italics for a preview tab.
pub(super) fn italic_if(
    painter: &egui::Painter,
    text: &str,
    font: FontId,
    color: Color32,
    italics: bool,
) -> std::sync::Arc<egui::Galley> {
    if !italics {
        return painter.layout_no_wrap(text.to_owned(), font, color);
    }
    let mut job = egui::text::LayoutJob::default();
    job.append(
        text,
        0.0,
        egui::TextFormat {
            font_id: font,
            color,
            italics: true,
            ..Default::default()
        },
    );
    painter.layout_job(job)
}

/// What the menu of a tab asked for.
pub(super) enum TabAction {
    Close,
    /// Pin the tab, or unpin it.
    Pin,
    /// Close several; `CloseTab` stands for the tabs to the right.
    Many(CommandId),
    /// Run a command (open a closed tab again).
    Run(CommandId),
    File(crate::files::FileAction),
}

/// The menu of a tab.
pub(super) fn tab_menu(
    ui: &mut Ui,
    t: &Strings,
    path: Option<&Path>,
    pinned: bool,
    closed: bool,
) -> Option<TabAction> {
    use crate::files::FileAction;
    let mut chosen = None;
    let mut item = |ui: &mut Ui, label: &str, action: TabAction| {
        if ui.button(label).clicked() {
            chosen = Some(action);
            ui.close();
        }
    };
    item(ui, t.command(CommandId::CloseTab), TabAction::Close);
    for c in [
        CommandId::CloseOtherTabs,
        CommandId::CloseSavedTabs,
        CommandId::CloseAllTabs,
    ] {
        item(ui, t.command(c), TabAction::Many(c));
    }
    item(
        ui,
        t.tab_close_right,
        TabAction::Many(CommandId::CloseTabsToRight),
    );
    item(
        ui,
        t.command(CommandId::CloseTabsToLeft),
        TabAction::Many(CommandId::CloseTabsToLeft),
    );
    ui.menu_button(t.tab_sort, |ui| {
        for c in [
            CommandId::SortTabsByName,
            CommandId::SortTabsByFolder,
            CommandId::SortTabsByType,
        ] {
            item(ui, t.command(c), TabAction::Run(c));
        }
    });
    ui.separator();
    // Open a closed tab again, when there is one.
    ui.add_enabled_ui(closed, |ui| {
        for c in [
            CommandId::ReopenClosedTab,
            CommandId::ReopenClosedTabFrom,
            CommandId::ReopenAllClosedTabs,
        ] {
            item(ui, t.command(c), TabAction::Run(c));
        }
    });
    ui.separator();
    let pin = if pinned { t.tab_unpin } else { t.tab_pin };
    item(ui, pin, TabAction::Pin);
    if let Some(path) = path {
        let path = path.to_path_buf();
        ui.separator();
        item(
            ui,
            t.ex_copy_path,
            TabAction::File(FileAction::CopyPath(path.clone())),
        );
        item(
            ui,
            t.ex_copy_relative,
            TabAction::File(FileAction::CopyRelativePath(path.clone())),
        );
        item(
            ui,
            t.ex_reveal,
            TabAction::File(FileAction::Reveal(path.clone())),
        );
        item(
            ui,
            t.command(CommandId::ShowTimeline),
            TabAction::File(FileAction::Timeline(path)),
        );
    }
    chosen
}

/// Where the active document is: project › folders › file.
pub(super) fn breadcrumbs(wb: &mut Workbench, ui: &mut Ui, colors: &Palette) {
    let json_path = wb.json_path();
    let Some(doc) = wb.active_document() else {
        return;
    };
    let mut parts: Vec<String> = Vec::new();
    // The place of each part, to list it on a click.
    let mut places: Vec<PathBuf> = Vec::new();
    match (&doc.path, &wb.explorer.tree) {
        (Some(path), Some(tree)) if path.starts_with(tree.root()) => {
            parts.push(wb.project_name().unwrap_or_else(|| tree.name()));
            places.push(tree.root().to_path_buf());
            if let Ok(rel) = path.strip_prefix(tree.root()) {
                let mut at = tree.root().to_path_buf();
                for p in rel.iter() {
                    at.push(p);
                    parts.push(p.to_string_lossy().into_owned());
                    places.push(at.clone());
                }
            }
        }
        (Some(path), _) => {
            let shown: Vec<&Path> = path.ancestors().take(3).collect();
            for at in shown.into_iter().rev() {
                parts.push(
                    at.file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| readable(at)),
                );
                places.push(at.to_path_buf());
            }
        }
        (None, _) => parts.push(doc.title()),
    }
    let mut crumb = None;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
    let painter = ui.painter_at(rect);
    let mut x = rect.left() + 16.0;
    let y = rect.center().y - 2.0;
    let last = parts.len().saturating_sub(1);
    for (i, part) in parts.iter().enumerate() {
        let color = if i == last {
            mix(colors.text_muted, colors.text, 0.6)
        } else {
            colors.text_muted
        };
        if i == last {
            let tint = language_color(doc.language, colors);
            painter.text(
                pos2(x, y),
                Align2::LEFT_CENTER,
                "●",
                FontId::proportional(9.0),
                tint,
            );
            x += 12.0;
        }
        let g = painter.layout_no_wrap(part.clone(), FontId::proportional(12.0), color);
        painter.galley(pos2(x, y - g.size().y / 2.0), g.clone(), color);
        if let Some(place) = places.get(i) {
            let area = Rect::from_min_max(
                pos2(x - 2.0, rect.top()),
                pos2(x + g.size().x + 2.0, rect.bottom()),
            );
            let r = ui.interact(area, Id::unique(("vyron-crumb-part", i)), Sense::click());
            r.widget_info(|| WidgetInfo::labeled(Role::Link, true, part));
            let r = r
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(wb.strings().crumb_hint);
            if r.hovered() {
                ui.painter().line_segment(
                    [
                        pos2(x, area.bottom() - 4.0),
                        pos2(x + g.size().x, area.bottom() - 4.0),
                    ],
                    Stroke::new(1.0, colors.text_muted.gamma_multiply(0.6)),
                );
            }
            if r.clicked() {
                // A folder lists itself; the file, the folder it is in.
                let (folder, current) = if i == last {
                    (place.parent().map(Path::to_path_buf), Some(part.clone()))
                } else {
                    (Some(place.clone()), None)
                };
                if let Some(folder) = folder {
                    crumb = Some((folder, current, pos2(x - 6.0, rect.bottom() + 2.0)));
                }
            }
        }
        x += g.size().x;
        if i != last {
            painter.text(
                pos2(x + 8.0, y),
                Align2::CENTER_CENTER,
                icons::CHEVRON_RIGHT,
                FontId::proportional(11.0),
                mix(colors.text_muted, colors.background, 0.3),
            );
            x += 16.0;
        }
    }
    // The symbols the caret is in, from the outline: a click goes there.
    let chain = wb.caret_symbols();
    let list = wb
        .language
        .lsp
        .outline
        .as_ref()
        .and_then(|o| o.list.clone());
    let mut go = None;
    if let Some(list) = list {
        for i in chain {
            let s = &list[i];
            let muted = mix(colors.text_muted, colors.background, 0.3);
            painter.text(
                pos2(x + 8.0, y),
                Align2::CENTER_CENTER,
                icons::CHEVRON_RIGHT,
                FontId::proportional(11.0),
                muted,
            );
            x += 16.0;
            let start = x;
            let (glyph, tint) = crate::outline::kind_icon(s.kind, colors);
            painter.text(
                pos2(x + 6.0, y),
                Align2::CENTER_CENTER,
                glyph,
                icon(12.0),
                tint,
            );
            x += 16.0;
            let g = painter.layout_no_wrap(
                s.name.clone(),
                FontId::proportional(12.0),
                colors.text_muted,
            );
            painter.galley(pos2(x, y - g.size().y / 2.0), g.clone(), colors.text_muted);
            x += g.size().x;
            let area = Rect::from_min_max(pos2(start, rect.top()), pos2(x, rect.bottom()));
            let r = ui.interact(area, Id::unique(("vyron-crumb", i)), Sense::click());
            r.widget_info(|| WidgetInfo::labeled(Role::Link, true, &s.name));
            if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                go = Some(i);
            }
            if x > rect.right() - 40.0 {
                break;
            }
        }
    }
    // In JSON, the path of the value under the caret: a click copies it.
    let mut copy_path = false;
    if let Some(path) = json_path.filter(|p| !p.is_empty() && x < rect.right() - 80.0) {
        let muted = mix(colors.text_muted, colors.background, 0.3);
        painter.text(
            pos2(x + 8.0, y),
            Align2::CENTER_CENTER,
            icons::CHEVRON_RIGHT,
            FontId::proportional(11.0),
            muted,
        );
        x += 16.0;
        let room = (rect.right() - 40.0 - x).max(40.0);
        let mut shown = path.clone();
        let font = FontId::monospace(11.5);
        let tint = colors.syntax(crate::highlight::Kind::Key);
        let mut g = painter.layout_no_wrap(shown.clone(), font.clone(), tint);
        while g.size().x > room && shown.chars().count() > 2 {
            // The end of a long path is what tells most: keep it.
            let cut = shown.chars().count() / 5 + 1;
            shown = format!("…{}", shown.chars().skip(cut + 1).collect::<String>());
            g = painter.layout_no_wrap(shown.clone(), font.clone(), tint);
        }
        painter.galley(pos2(x, y - g.size().y / 2.0), g.clone(), tint);
        let area = Rect::from_min_max(pos2(x, rect.top()), pos2(x + g.size().x, rect.bottom()));
        let t = wb.strings();
        let r = ui.interact(area, Id::unique("vyron-json-path"), Sense::click());
        r.widget_info(|| WidgetInfo::labeled(Role::Link, true, &path));
        if r.on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(format!("{path}\n{}", t.json_path_hint))
            .clicked()
        {
            copy_path = true;
        }
    }
    if copy_path {
        wb.json_copy_path();
        return;
    }
    if let Some(i) = go {
        wb.outline_go(i);
        wb.focus_editor = true;
        return;
    }
    let language = doc.language;
    if let Some((folder, current, at)) = crumb {
        let frame = ui.ctx().cumulative_frame_nr();
        wb.crumb_open(folder, current, at, frame);
    }
    // The preview of Markdown, one click away.
    if language == Language::Markdown {
        let t = wb.strings();
        let open = wb.files.preview.open;
        let name = t.command(CommandId::MarkdownPreview);
        let label = match wb.config.keymap.label(CommandId::MarkdownPreview) {
            Some(keys) => format!("{name}  ({keys})"),
            None => name.to_owned(),
        };
        let spot = Rect::from_center_size(pos2(rect.right() - 20.0, y), vec2(22.0, 22.0));
        let mut b = ui.new_child(egui::UiBuilder::new().max_rect(spot));
        if icon_button(&mut b, icons::PREVIEW, &label, 22.0, open, colors)
            .on_hover_text(&label)
            .clicked()
        {
            wb.queue.push(CommandId::MarkdownPreview);
        }
    }
    // A web page: the Live Preview, one click away too.
    if language == Language::Html {
        let t = wb.strings();
        let on = wb.files.live.is_some();
        let name = t.command(CommandId::LivePreview);
        let spot = Rect::from_center_size(pos2(rect.right() - 20.0, y), vec2(22.0, 22.0));
        let mut b = ui.new_child(egui::UiBuilder::new().max_rect(spot));
        if icon_button(&mut b, icons::GLOBE, name, 22.0, on, colors)
            .on_hover_text(name)
            .clicked()
        {
            wb.queue.push(CommandId::LivePreview);
        }
    }
}
