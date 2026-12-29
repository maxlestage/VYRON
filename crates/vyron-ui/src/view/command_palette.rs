//! The command palette: what it lists, and its window.

use super::*;
use vyron_filesystem::tasks::USER_FILE;
use vyron_panel::unread::{self, Unread};

/// The menu a command belongs to, shown before its name.
pub(crate) fn category_of(command: CommandId, t: &'static Strings) -> &'static str {
    match command.id().split('.').next().unwrap_or_default() {
        "file" | "online" => t.menu_file,
        "edit" => t.menu_edit,
        "view" => t.menu_view,
        "explorer" => t.explorer,
        "go" => t.menu_go,
        "search" => t.search,
        "terminal" => t.terminal,
        "tasks" => t.tasks,
        "extensions" => t.extensions,
        _ => vyron_core::NAME,
    }
}

/// What a line of the palette leads to.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Choice {
    Command(CommandId),
    File(PathBuf),
    /// A file that is only online: its page says so, and downloads it.
    Online(PathBuf),
    /// A file that is only online, to be downloaded.
    Download(&'static str),
    Line(usize, usize),
    Task(usize),
    Symbol(usize),
    ProjectSymbol(usize),
    Action(usize),
    Branch(usize),
    NewBranch(String),
    /// Put the changes aside under a name, the new files too or not.
    Stash(String, bool),
    /// Apply changes put aside again, and take them off the list.
    StashPop(usize),
    /// A copy of the history, to paste.
    Clip(usize),
    ClearClipboard,
    /// A folder opened before.
    Folder(PathBuf),
    /// Forget the recent folders and files.
    ForgetRecent,
    /// A tab closed, to open again where it was.
    Closed(PathBuf),
    /// An encoding: to read the file again in, or (true) to save it in.
    Encoding(vyron_filesystem::Encoding, bool),
    /// Line endings for the file.
    LineEnding(vyron_filesystem::LineEnding),
    /// A way to encode the selection in.
    EncodeAs(vyron_security::decoder::Step),
    /// A value to write at each caret.
    InsertValue(crate::insert_value::Value),
    /// A program that runs, to debug it: its number, and whether it is one of
    /// the container.
    Attach(u32, bool),
    /// A command the person made, by its name.
    Own(String),
    /// A command of an extension: the extension, the command.
    Extension(String, String),
}

/// A line of the palette.
pub(super) struct Item {
    /// Before the name, in a quieter color: "File:".
    pub(super) category: String,
    pub(super) name: String,
    /// After the name, quieter: the folder of a file.
    pub(super) detail: String,
    pub(super) keys: Option<String>,
    pub(super) choice: Choice,
}

pub(super) fn palette(
    wb: &mut Workbench,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) {
    let Some(mut state) = wb.app.palette.take() else {
        return;
    };
    let (found, note) = palette_items(wb, &mut state, t);
    // A window of its own for each opening: the size of the last one (two
    // lines) is not kept for the next, longer list.
    let window = state.window();
    // The keys are for the window in front, such as the settings opened over
    // the palette.
    let front = modal::is_front(ctx, window);
    let elsewhere = wb.only_elsewhere();
    let left_out = match state.mode {
        // They are listed, once known.
        Mode::Files | Mode::Tasks => Some(wb.unread()).filter(|u| matches!(u, Unread::Unsure)),
        Mode::CompareWith | Mode::ProjectSymbols => Some(wb.unread()),
        _ => None,
    };
    let left_out = match state.mode {
        Mode::Tasks if wb.tasks_away() => Some(fill(t.oa_not_followed, &[&USER_FILE])),
        _ => left_out.and_then(|unread| unread.text(t)),
    };
    let (down, up, enter) = ctx.input_mut(|i| {
        (
            front && i.consume_key(Modifiers::NONE, Key::ArrowDown),
            front && i.consume_key(Modifiers::NONE, Key::ArrowUp),
            front && i.consume_key(Modifiers::NONE, Key::Enter),
        )
    });
    // Enter before the files are found: the first one opens once they are.
    let asked = state.scoring.is_none() && std::mem::take(&mut state.enter_waits);
    let waits = enter && state.scoring.is_some();
    state.enter_waits |= waits;
    let enter = (enter && !waits) || asked;
    if down {
        state.selected = (state.selected + 1).min(found.len().saturating_sub(1));
    }
    if up {
        state.selected = state.selected.saturating_sub(1);
    }
    let hint = match state.mode {
        Mode::Commands => t.palette_hint,
        Mode::Files => t.files_hint,
        Mode::Line => t.command(CommandId::GoToLine),
        Mode::Tasks => t.tasks_hint,
        Mode::Symbols => t.symbols_hint,
        Mode::ProjectSymbols => t.project_symbols_hint,
        Mode::Actions => t.actions_hint,
        Mode::Branches => t.branches_hint,
        Mode::NewBranch => t.branch_new_hint,
        Mode::MergeBranch => &fill(t.br_merge_hint, &[&wb.git_here()]),
        Mode::DeleteBranch => t.br_delete_hint,
        Mode::Stash => t.git_stash_hint,
        Mode::Stashes => t.git_stashes_hint,
        Mode::Clipboard => t.clipboard_hint,
        Mode::Recent => t.recent_hint,
        Mode::Closed => t.closed_hint,
        Mode::CompareWith => t.cmp_file_hint,
        Mode::EncodingAction => t.enc_action_hint,
        Mode::ReopenEncoding | Mode::SaveEncoding => t.enc_hint,
        Mode::LineEnding => t.eol_hint,
        Mode::EncodeAs => t.enc_as_hint,
        Mode::InsertValue => t.iv_hint,
        Mode::Attach => t.dbg_attach_hint,
    };
    let mut chosen = None;
    let mut keep = true;
    // The rest of the window steps back.
    modal::veil(ctx, window);
    egui::Area::new(window)
        .order(Order::Foreground)
        .fade_in(false)
        .anchor(Align2::CENTER_TOP, vec2(0.0, 64.0))
        .show(ctx, |ui| {
            modal::is_window(ui);
            Frame::new()
                .fill(colors.surface)
                .stroke(Stroke::new(1.0, mix(colors.border, colors.text_muted, 0.2)))
                .corner_radius(14)
                .shadow(ui.visuals().popup_shadow)
                .inner_margin(Margin::same(8))
                .show(ui, |ui| {
                    ui.set_width(620.0_f32.min(ctx.content_rect().width() - 40.0));
                    ui.horizontal(|ui| {
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(icons::SEARCH)
                                .size(16.0)
                                .color(colors.text_muted),
                        );
                        let before = state.query.clone();
                        let r = ui.add(
                            TextEdit::singleline(&mut state.query)
                                .hint_text(hint)
                                .font(FontId::proportional(15.5))
                                .frame(egui::Frame::NONE)
                                .desired_width(f32::INFINITY)
                                .margin(Margin::symmetric(4, 8))
                                .id(Id::unique("vyron-palette-query")),
                        );
                        if modal::may_take_keyboard(ctx, window) {
                            r.request_focus();
                        }
                        if state.query != before {
                            state.selected = 0;
                            state.enter_waits = false;
                        }
                    });
                    let sep = ui.available_rect_before_wrap();
                    border_line(
                        ui,
                        pos2(sep.left() - 8.0, sep.top()),
                        pos2(sep.right() + 8.0, sep.top()),
                        colors,
                    );
                    ui.add_space(6.0);
                    if let Some(text) = &left_out {
                        ui.horizontal_wrapped(|ui| {
                            ui.add_space(14.0);
                            unread::line(ui, Some(text), colors);
                        });
                        ui.add_space(4.0);
                    }
                    if let Some(note) = &note {
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.add_space(14.0);
                            ui.label(RichText::new(note).color(colors.text_muted));
                        });
                        ui.add_space(6.0);
                    } else if found.is_empty() {
                        let none = match state.mode {
                            Mode::Files | Mode::CompareWith => t.files_no_match,
                            _ => t.no_results,
                        };
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.add_space(14.0);
                            ui.label(RichText::new(none).color(colors.text_muted));
                        });
                        ui.add_space(6.0);
                    }
                    // A list of its own for each opening: the size of the
                    // last one (two lines) is not kept for the next. Its
                    // height follows the lines found: a list sized while the
                    // files were being listed would otherwise stay two lines
                    // high and scroll.
                    let tall = (found.len() as f32 * 33.0).min(380.0);
                    let list = ScrollArea::vertical()
                        .max_height(380.0)
                        .min_scrolled_height(tall)
                        .id_salt(("vyron-palette-list", state.opening));
                    list.show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        for (i, item) in found.iter().enumerate() {
                            let selected = i == state.selected;
                            let (rect, r) = ui.allocate_exact_size(
                                vec2(ui.available_width(), 32.0),
                                Sense::click(),
                            );
                            r.widget_info(|| {
                                let name = match &item.choice {
                                    Choice::Online(_) => {
                                        format!("{} — {elsewhere}", item.name)
                                    }
                                    _ => item.name.clone(),
                                };
                                WidgetInfo::selected(Role::Button, true, selected, name)
                            });
                            if selected && (up || down) {
                                r.scroll_to_me(None);
                            }
                            // Up to a thousand files: only the lines in view
                            // are drawn.
                            if !ui.is_rect_visible(rect) {
                                continue;
                            }
                            palette_row(ui, rect, item, selected, r.hovered(), colors);
                            if r.clicked() {
                                chosen = Some(item.choice.clone());
                            }
                        }
                    });
                });
        });
    // Enter while the server has not answered yet: the list is awaited, not
    // closed empty.
    let loading = [
        t.actions_loading,
        t.symbols_loading,
        t.files_loading,
        t.git_reading,
        t.dbg_attach_reading,
    ];
    let awaited = found.is_empty() && note.as_deref().is_some_and(|n| loading.contains(&n));
    if enter && !awaited {
        chosen = chosen.or_else(|| found.get(state.selected).map(|i| i.choice.clone()));
        keep = false;
    }
    // The commands that put the keyboard elsewhere keep it there.
    let elsewhere = matches!(
        chosen,
        Some(Choice::Command(
            CommandId::AskAssistant | CommandId::AskAgent | CommandId::RenameTerminal
        ))
    );
    if let Some(choice) = chosen {
        keep = false;
        palette_choose(wb, state.mode, choice);
    }
    if keep && wb.app.palette.is_none() {
        wb.app.palette = Some(state);
    } else if !keep {
        wb.focus_editor = wb.active.is_some() && !elsewhere;
    }
}

/// Draws a line of the palette: its kind, its name, its detail, its keys.
fn palette_row(
    ui: &mut Ui,
    rect: Rect,
    item: &Item,
    selected: bool,
    hovered: bool,
    colors: &Palette,
) {
    let painter = ui.painter();
    if selected {
        painter.rect_filled(rect, 8.0, mix(colors.surface, colors.accent, 0.2));
        painter.rect_filled(
            Rect::from_min_size(rect.left_top() + vec2(0.0, 8.0), vec2(2.5, 16.0)),
            1.5,
            colors.accent,
        );
    } else if hovered {
        painter.rect_filled(rect, 8.0, mix(colors.surface, colors.text, 0.05));
    }
    let mut x = rect.left() + 14.0;
    if let Choice::File(path) = &item.choice {
        let lang = vyron_core::Language::from_path(path);
        let badge = painter.layout_no_wrap(
            lang.badge().to_owned(),
            FontId::monospace(10.0),
            language_color(lang, colors),
        );
        painter.galley(
            pos2(x, rect.center().y - badge.size().y / 2.0),
            badge,
            colors.text_muted,
        );
        x += 30.0;
    }
    let online = matches!(item.choice, Choice::Online(_) | Choice::Download(_));
    if online {
        painter.text(
            pos2(x, rect.center().y),
            Align2::LEFT_CENTER,
            icons::CLOUD,
            FontId::proportional(13.0),
            colors.text_muted,
        );
        x += 30.0;
    }
    if !item.category.is_empty() {
        let cat = painter.layout_no_wrap(
            item.category.clone(),
            FontId::proportional(13.0),
            colors.text_muted,
        );
        let w = cat.size().x;
        painter.galley(
            pos2(x, rect.center().y - cat.size().y / 2.0),
            cat,
            colors.text_muted,
        );
        x += w + 6.0;
    }
    let color = match online {
        true => colors.text_muted,
        false => colors.text,
    };
    let name = painter.layout_no_wrap(item.name.clone(), FontId::proportional(13.5), color);
    let w = name.size().x;
    painter.galley(pos2(x, rect.center().y - name.size().y / 2.0), name, color);
    x += w + 8.0;
    if !item.detail.is_empty() {
        let room = rect.right() - x - 12.0;
        // On its line, cut where the row ends.
        let mut detail = egui::text::LayoutJob::simple(
            item.detail.clone(),
            FontId::proportional(12.0),
            colors.text_muted,
            room.max(10.0),
        );
        detail.wrap.max_rows = 1;
        detail.wrap.break_anywhere = true;
        let detail = painter.layout_job(detail);
        let row = detail.rows.first().map_or(0.0, |r| r.height());
        let clip = Rect::from_min_max(pos2(x, rect.top()), pos2(rect.right() - 8.0, rect.bottom()));
        painter.with_clip_rect(clip).galley(
            pos2(x, rect.center().y - row / 2.0),
            detail,
            colors.text_muted,
        );
    }
    if let Some(label) = &item.keys {
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(rect.shrink2(vec2(10.0, 7.0)))
                .layout(Layout::right_to_left(Align::Center)),
        );
        child.spacing_mut().item_spacing.x = 3.0;
        for cap in chrome::split_caps(label).into_iter().rev() {
            chrome::keycap(&mut child, &cap, colors);
        }
    }
}

/// Does what the line chosen is for.
fn palette_choose(wb: &mut Workbench, mode: Mode, choice: Choice) {
    match choice {
        Choice::Command(command) => {
            if mode == Mode::Commands {
                wb.remember_command(command);
            }
            wb.queue.push(command);
        }
        Choice::File(path) if mode == Mode::CompareWith => wb.compare_files(None, path),
        Choice::File(path) | Choice::Online(path) => wb.open_path(path),
        Choice::Download(file) => wb.online_download_files(&[file.to_owned()]),
        Choice::Line(line, column) => {
            if let Some(d) = wb.active_document_mut() {
                let at = d.buffer.position_at(line, column);
                d.buffer.set_caret(at, false);
                d.view.scroll_to_caret = true;
            }
        }
        Choice::Symbol(i) => wb.lsp_go_to_symbol(i),
        Choice::ProjectSymbol(i) => wb.lsp_go_to_project_symbol(i),
        Choice::Action(i) => wb.lsp_run_action(i),
        Choice::Branch(i) => match mode {
            Mode::MergeBranch => wb.git_merge(i),
            Mode::DeleteBranch => wb.git_delete_branch(i),
            _ => wb.git_switch(i),
        },
        Choice::NewBranch(name) => wb.git_create_branch(name),
        Choice::Stash(name, untracked) => wb.git_stash_save(name, untracked),
        Choice::StashPop(i) => wb.git_stash_apply(i, true),
        Choice::Clip(i) => {
            if let Some(text) = wb.editing.clipboard.take(i)
                && let Some(d) = wb.active_document_mut()
            {
                d.buffer.paste(&text);
                d.view.scroll_to_caret = true;
            }
        }
        Choice::ClearClipboard => wb.editing.clipboard.clear(),
        Choice::Folder(folder) => wb.open_folder(folder),
        Choice::ForgetRecent => wb.forget_recent(),
        Choice::Closed(path) => wb.reopen_closed_file(&path),
        Choice::Encoding(e, false) => wb.reopen_with_encoding(e),
        Choice::Encoding(e, true) => wb.save_with_encoding(e),
        Choice::LineEnding(e) => wb.set_line_ending(e),
        Choice::EncodeAs(step) => wb.encode_selection(step),
        Choice::InsertValue(v) => wb.insert_value(v),
        Choice::Attach(pid, there) => wb.attach_to(pid, there),
        Choice::Own(name) => wb.run_own(&name),
        Choice::Extension(id, command) => wb.run_extension(&id, &command),
        Choice::Task(i) => {
            if let Some(task) = wb.running.tasks.list.get(i).cloned() {
                wb.run_task(task);
            }
        }
    }
}
