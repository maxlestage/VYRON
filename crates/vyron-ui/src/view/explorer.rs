//! The explorer: the files of the project, the open editors, the recent folders.

use super::*;
use crate::files::MenuOf;

pub(super) fn recent_list(wb: &mut Workbench, ui: &mut Ui, t: &Strings, colors: &Palette) {
    let recent = wb.recent_folders().to_vec();
    if recent.is_empty() {
        ui.label(RichText::new(t.welcome_no_recent).color(colors.text_muted));
    }
    for folder in recent.into_iter().take(8) {
        let (name, parent) = wb.shown_names(&folder);
        let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
        r.widget_info(|| WidgetInfo::labeled(Role::Button, true, &name));
        let painter = ui.painter();
        if r.hovered() {
            painter.rect_filled(rect, 8.0, mix(colors.surface, colors.text, 0.05));
        }
        painter.text(
            rect.left_center() + vec2(12.0, 0.0),
            Align2::LEFT_CENTER,
            icons::FOLDER,
            FontId::proportional(16.0),
            colors.accent,
        );
        painter.text(
            rect.left_top() + vec2(36.0, 4.0),
            Align2::LEFT_TOP,
            &name,
            FontId::proportional(13.0),
            colors.text,
        );
        let clip = Rect::from_min_max(
            rect.left_top() + vec2(36.0, 0.0),
            rect.right_bottom() - vec2(6.0, 0.0),
        );
        painter.with_clip_rect(clip).text(
            rect.left_top() + vec2(36.0, 21.0),
            Align2::LEFT_TOP,
            &parent,
            FontId::proportional(11.0),
            colors.text_muted,
        );
        let r = r
            .on_hover_text(wb.shown_path(&folder))
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if r.clicked() {
            wb.open_folder(folder);
        }
    }
}

pub(super) enum TreeAction {
    Toggle(PathBuf),
    ToggleNest(PathBuf),
    Open(PathBuf),
    /// One click on a file: a preview tab.
    Preview(PathBuf),
    File(crate::files::FileAction),
    /// A row clicked: the row of the keyboard; a folder (or a menu) also
    /// gives it the keyboard, a file leaves it to the editor.
    Focus(PathBuf, bool),
}

/// The copies and trashings running, with a way to stop a copy.
/// The folder open is not trusted: what does not run, and the button to
/// trust it.
pub(super) fn restricted_banner(
    wb: &mut Workbench,
    ui: &mut Ui,
    t: &'static Strings,
    colors: &Palette,
) {
    Frame::new()
        .fill(mix(colors.surface, colors.warning, 0.12))
        .stroke(Stroke::new(1.0, mix(colors.border, colors.warning, 0.5)))
        .corner_radius(8.0)
        .inner_margin(Margin::same(10))
        .outer_margin(Margin::symmetric(0, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(format!("{}  {}", icons::SHIELD, t.trust_title))
                    .strong()
                    .color(colors.warning),
            );
            ui.add_space(4.0);
            let why = wb.trust_reason();
            ui.add(egui::Label::new(RichText::new(why).color(colors.text)).wrap());
            ui.add_space(8.0);
            let trust = t.command(CommandId::TrustFolder);
            if ui
                .add(
                    Button::new(RichText::new(trust).color(colors.accent_text))
                        .fill(colors.accent)
                        .corner_radius(6.0),
                )
                .on_hover_text(t.trust_help)
                .clicked()
            {
                wb.queue.push(CommandId::TrustFolder);
            }
        });
}

pub(super) fn file_jobs(wb: &Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    if wb.editing.md_links.following() {
        ui.horizontal(|ui| {
            crate::spinner::spinner(ui);
            let text = fill(t.md_links_following, &[&wb.editing.md_links.looked()]);
            ui.label(RichText::new(text).color(colors.text_muted));
        });
        // The number of files looked at moves.
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(100));
    }
    for job in &wb.explorer.file_jobs {
        ui.horizontal(|ui| {
            crate::spinner::spinner(ui);
            let name = |p: &Path| {
                p.file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default()
            };
            match &job.work {
                crate::files::FileWork::Copy { from, .. } => {
                    let text = fill(t.ex_copying, &[&name(from), &job.done()]);
                    ui.label(RichText::new(text).color(colors.text_muted));
                    if ui.small_button(t.cancel).clicked() {
                        job.stop();
                    }
                }
                crate::files::FileWork::Trash(path) => {
                    let text = fill(t.ex_trashing, &[&name(path)]);
                    ui.label(RichText::new(text).color(colors.text_muted));
                }
                crate::files::FileWork::Delete(path) => {
                    let text = fill(t.ex_deleting, &[&name(path)]);
                    ui.label(RichText::new(text).color(colors.text_muted));
                }
            }
        });
    }
}

pub(super) fn explorer(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    let has_tree = wb.explorer.tree.is_some();
    let mut collapse = false;
    sidebar_header(ui, t.explorer, colors, |ui| {
        if has_tree {
            if icon_button(ui, icons::COLLAPSE_ALL, t.collapse_all, 24.0, false, colors).clicked() {
                collapse = true;
            }
            let refresh = t.command(CommandId::RefreshExplorer);
            if icon_button(ui, icons::REFRESH, refresh, 24.0, false, colors).clicked() {
                wb.queue.push(CommandId::RefreshExplorer);
            }
            let root = wb.explorer.tree.as_ref().map(|t| t.root().to_path_buf());
            if let Some(root) = root {
                if icon_button(ui, icons::FOLDER, t.ex_new_folder, 24.0, false, colors).clicked() {
                    wb.ask_name(crate::files::Naming::Folder(root.clone()));
                }
                if icon_button(ui, icons::NEW_FILE, t.ex_new_file, 24.0, false, colors).clicked() {
                    wb.ask_name(crate::files::Naming::File(root));
                }
            }
        }
    });
    if collapse && let Some(tree) = &mut wb.explorer.tree {
        tree.collapse_all();
    }
    if wb.is_ssh() {
        super::ssh::banner(wb, ui, t, colors);
    } else if wb.app.restricted {
        restricted_banner(wb, ui, t, colors);
    }
    file_jobs(wb, ui, t, colors);
    online_parts::downloading(wb, ui, t, colors);
    if !wb.docs.is_empty() {
        open_editors(wb, ui, t, colors);
    }
    let Some(tree) = &wb.explorer.tree else {
        ui.add_space(6.0);
        ui.label(RichText::new(t.no_folder).color(colors.text_muted));
        ui.add_space(8.0);
        let open = t.command(CommandId::OpenFolder);
        if ui
            .add(
                Button::new(
                    RichText::new(format!("{}  {open}", icons::FOLDER_OPENED))
                        .color(colors.accent_text),
                )
                .fill(colors.accent)
                .corner_radius(8.0)
                .min_size(vec2(ui.available_width(), 30.0)),
            )
            .clicked()
        {
            wb.queue.push(CommandId::OpenFolder);
        }
        ui.add_space(16.0);
        section_title(ui, t.welcome_recent, colors);
        ui.add_space(4.0);
        recent_list(wb, ui, t, colors);
        return;
    };
    let root_name = wb.project_name().unwrap_or_default();
    let mut root_action = None;
    let mut root_drop = Vec::new();
    let clip = wb.explorer.file_clip.as_ref();
    ui.horizontal(|ui| {
        ui.add_space(4.0);
        let r = ui.add(
            egui::Label::new(
                RichText::new(format!("{}  {}", icons::FOLDER_OPENED, root_name))
                    .font(strong(12.5))
                    .color(colors.text),
            )
            .truncate()
            .sense(Sense::click()),
        );
        let root = tree.root();
        r.context_menu(|ui| {
            root_action = crate::files::menu(ui, t, root, root, MenuOf::Root, None, clip)
        });
        drop_target(ui, &r, root, colors, &mut root_drop);
    });
    dragged_label(ui.ctx(), t, colors);
    ui.add_space(2.0);
    let page = wb.online_page().map(|page| page.file.path.clone());
    let active = match wb.nvim_file() {
        _ if page.is_some() => page,
        Some(file) => Some(file.to_path_buf()),
        None if wb.neovim_running() => None,
        None => wb.active_document().and_then(|d| d.path.clone()),
    };
    let mut actions = root_drop;
    let keys_here = ui.memory(|m| m.has_focus(crate::explorer_keys::focus_id()));
    let cursor = wb.explorer.keys.cursor.clone().filter(|_| keys_here);
    let scroll = std::mem::take(&mut wb.explorer.keys.scroll);
    let mut visible = Vec::new();
    let area = ScrollArea::vertical()
        .id_salt("vyron-explorer")
        .auto_shrink(false)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let root = tree.root().to_path_buf();
            let cx = TreeCtx {
                elsewhere: match wb.is_ssh() {
                    true => (t.ss_only_there, t.ss_only_there_folder),
                    false => (t.oa_only_online, t.oa_only_online_folder),
                },
                moves_away: wb.is_ssh(),
                rows: Default::default(),
                cursor: cursor.as_deref(),
                scroll,
                tree,
                git: &wb.git.state,
                active: active.as_deref(),
                picked: wb.files.compare.picked.as_deref(),
                clip: wb.explorer.file_clip.as_ref(),
                away: wb.away().map(|away| &**away),
                expand: wb.config.settings.explorer.file_nesting.expand,
                compact: wb.config.settings.explorer.compact_folders,
                t,
                colors,
            };
            // What is said above comes and goes: a menu that is open stays.
            let rows = egui::UiBuilder::new().scope_id(Id::unique("vyron-explorer-rows"));
            ui.scope_builder(rows, |ui| {
                folder_rows(ui, &cx, &root, 0, &mut actions);
            });
            visible = cx.rows.into_inner();
        });
    wb.explorer.keys.rows = visible;
    // The keyboard of the explorer: its arrows are its own.
    let keys = ui.interact(
        area.inner_rect,
        crate::explorer_keys::focus_id(),
        Sense::focusable_noninteractive(),
    );
    if keys.has_focus() {
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                crate::explorer_keys::focus_id(),
                egui::EventFilter {
                    tab: false,
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    escape: true,
                },
            )
        });
    }
    for action in actions {
        match action {
            TreeAction::Toggle(dir) => wb.toggle_folder(&dir),
            TreeAction::ToggleNest(file) => {
                if let Some(tree) = &mut wb.explorer.tree {
                    tree.toggle_nest(&file);
                }
            }
            TreeAction::Open(path) => {
                // Opened in earnest: the keyboard goes to the editor.
                ui.memory_mut(|m| m.surrender_focus(crate::explorer_keys::focus_id()));
                wb.open_path_kept(path)
            }
            TreeAction::Focus(path, true) => wb.focus_explorer(&ui.ctx().clone(), Some(path)),
            TreeAction::Focus(path, false) => {
                ui.memory_mut(|m| m.surrender_focus(crate::explorer_keys::focus_id()));
                wb.explorer.keys.cursor = Some(path);
            }
            TreeAction::Preview(path) => wb.open_path_preview(path),
            TreeAction::File(action) => wb.file_action(action, &ui.ctx().clone()),
        }
    }
    if let Some(action) = root_action {
        wb.file_action(action, &ui.ctx().clone());
    }
}

/// The open documents, above the tree: a click shows one, the cross closes it.
pub(super) fn open_editors(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click());
    let painter = ui.painter();
    if r.hovered() {
        painter.rect_filled(rect, 6.0, mix(colors.surface, colors.text, 0.04));
    }
    let shown = wb.layout.open_editors;
    painter.text(
        rect.left_center() + vec2(10.0, 0.0),
        Align2::CENTER_CENTER,
        if shown {
            icons::CHEVRON_DOWN
        } else {
            icons::CHEVRON_RIGHT
        },
        FontId::proportional(12.0),
        colors.text_muted,
    );
    let title = format!("{}  {}", t.open_editors.to_uppercase(), wb.docs.len());
    painter.text(
        rect.left_center() + vec2(22.0, 0.0),
        Align2::LEFT_CENTER,
        &title,
        strong(10.5),
        colors.text_muted,
    );
    r.widget_info(|| WidgetInfo::selected(Role::Button, true, shown, t.open_editors));
    if r.clicked() {
        wb.layout.open_editors = !shown;
    }
    if !shown {
        ui.add_space(4.0);
        return;
    }
    let root = wb
        .explorer
        .tree
        .as_ref()
        .map(|tree| tree.root().to_path_buf());
    let mut activate = None;
    let mut close = None;
    ScrollArea::vertical()
        .id_salt("vyron-open-editors")
        .max_height(26.0 * 7.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (i, doc) in wb.docs.iter().enumerate() {
                let selected = wb.active == Some(i);
                let title = doc.title();
                let dir = doc
                    .path
                    .as_ref()
                    .and_then(|p| p.parent())
                    .map(|p| match &root {
                        Some(root) => p
                            .strip_prefix(root)
                            .map(|r| r.display().to_string())
                            .unwrap_or_else(|_| wb.shown_path(p)),
                        None => wb.shown_path(p),
                    })
                    .unwrap_or_default();
                let (rect, r) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::click());
                let label = format!("{title}, {}", t.open_editors);
                r.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, &label));
                let x_rect = Rect::from_center_size(
                    pos2(rect.left() + 18.0, rect.center().y),
                    vec2(18.0, 18.0),
                );
                let x = ui.interact(
                    x_rect,
                    Id::unique(("vyron-open-editor-close", doc.id)),
                    Sense::click(),
                );
                let x_label = format!("× {title}, {}", t.open_editors);
                x.widget_info(|| WidgetInfo::labeled(Role::Button, true, &x_label));
                let painter = ui.painter();
                if selected {
                    painter.rect_filled(rect, 6.0, mix(colors.surface, colors.accent, 0.16));
                } else if r.hovered() || x.hovered() {
                    painter.rect_filled(rect, 6.0, mix(colors.surface, colors.text, 0.05));
                }
                if x.hovered() {
                    painter.rect_filled(x_rect, 4.0, mix(colors.surface_alt, colors.text, 0.1));
                }
                if r.hovered() || x.hovered() || selected {
                    painter.text(
                        x_rect.center(),
                        Align2::CENTER_CENTER,
                        icons::CLOSE,
                        FontId::proportional(12.0),
                        colors.text_muted,
                    );
                } else if doc.is_dirty() {
                    painter.circle_filled(x_rect.center(), 3.5, colors.text_muted);
                }
                let tint = language_color(doc.language, colors);
                let chip = Rect::from_center_size(
                    pos2(rect.left() + 40.0, rect.center().y),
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
                let name = italic_if(
                    painter,
                    &title,
                    FontId::proportional(13.0),
                    if selected {
                        colors.text
                    } else {
                        mix(colors.text, colors.text_muted, 0.25)
                    },
                    doc.preview,
                );
                let name_w = name.size().x;
                painter.galley(
                    pos2(rect.left() + 56.0, rect.center().y - name.size().y / 2.0),
                    name,
                    colors.text,
                );
                if !dir.is_empty() {
                    let clip =
                        Rect::from_min_max(rect.left_top(), rect.right_bottom() - vec2(6.0, 0.0));
                    painter.with_clip_rect(clip).text(
                        pos2(rect.left() + 64.0 + name_w, rect.center().y),
                        Align2::LEFT_CENTER,
                        &dir,
                        FontId::proportional(11.0),
                        colors.text_muted,
                    );
                }
                if x.clicked() {
                    close = Some(i);
                } else if r.clicked() {
                    activate = Some(i);
                }
            }
        });
    ui.add_space(6.0);
    let line = ui.available_rect_before_wrap();
    border_line(ui, line.left_top(), line.right_top(), colors);
    ui.add_space(6.0);
    if let Some(i) = activate {
        wb.activate(i);
    }
    if let Some(i) = close {
        wb.close(i);
    }
}
