//! Writing Markdown: bold, italic, code and struck text put on or taken
//! off, links, titles, lists, quotes, tables laid out in columns and a
//! table of contents kept up to date. A bar of buttons above a `.md`
//! file, and the same as commands.

use crate::look::{Palette, mix};
use crate::workbench::Workbench;
use egui::{Event, Frame, Key, Margin, Modifiers, RichText, Ui};
use vyron_core::log::Level;
use vyron_core::{CommandId, Language, Strings};
pub use vyron_editor_view::markdown_tools::*;

impl Workbench {
    /// Applies an edit to the document being edited.
    fn md_apply(&mut self, edit: Edit) {
        let Some(d) = self.active_document_mut() else {
            return;
        };
        let caret = edit.text.chars().count();
        d.buffer.replace_with_caret(edit.range, &edit.text, caret);
        d.buffer.select(edit.select.start, edit.select.end);
        self.focus_editor = true;
    }

    /// Runs a writing tool of Markdown on the document being edited.
    pub(crate) fn markdown_tool(&mut self, command: CommandId) {
        let t = self.strings();
        let Some(d) = self.active_document() else {
            return;
        };
        if d.language != Language::Markdown {
            self.say(Level::Info, t.md_not_markdown.to_owned());
            return;
        }
        let text = d.buffer.text();
        let s = d.buffer.selection();
        let sel = s.range();
        let edit = match command {
            CommandId::MarkdownBold => wrap(&text, sel, "**"),
            CommandId::MarkdownItalic => wrap(&text, sel, "*"),
            CommandId::MarkdownStrikethrough => wrap(&text, sel, "~~"),
            CommandId::MarkdownCode => wrap(&text, sel, "`"),
            CommandId::MarkdownLink => link(&text, sel),
            CommandId::MarkdownHeading => heading(&text, sel),
            CommandId::MarkdownBulletList => prefix(&text, sel, Prefix::Bullet),
            CommandId::MarkdownNumberedList => prefix(&text, sel, Prefix::Numbered),
            CommandId::MarkdownTaskList => prefix(&text, sel, Prefix::Task),
            CommandId::MarkdownQuote => prefix(&text, sel, Prefix::Quote),
            CommandId::MarkdownInsertFootnote => insert_footnote(&text, sel),
            CommandId::MarkdownRenumberList => {
                let (line, _) = d.buffer.caret_position();
                match renumber_list(&text, line, sel) {
                    Some(edit) => edit,
                    None => {
                        self.say(Level::Info, t.markdown_no_numbered_list.to_owned());
                        return;
                    }
                }
            }
            CommandId::MarkdownPromoteHeading | CommandId::MarkdownDemoteHeading => {
                let (first, last) = lines_of(&text, &sel);
                let deeper = command == CommandId::MarkdownDemoteHeading;
                match shift_headings(&text, first, last, deeper, sel) {
                    Ok(edit) => edit,
                    Err(refusal) => {
                        let why = match refusal {
                            HeadingRefusal::NoHeading => t.markdown_no_heading,
                            HeadingRefusal::Edge => t.markdown_heading_edge,
                        };
                        self.say(Level::Info, why.to_owned());
                        return;
                    }
                }
            }
            CommandId::MarkdownToggleTask => {
                let (first, last) = lines_of(&text, &sel);
                match toggle_tasks(&text, first, last, sel) {
                    Some(edit) => edit,
                    None => {
                        self.say(Level::Info, t.markdown_no_task.to_owned());
                        return;
                    }
                }
            }
            CommandId::MarkdownTableOfContents => toc_edit(&text, s.head),
            CommandId::MarkdownTableInsertRow
            | CommandId::MarkdownTableInsertColumn
            | CommandId::MarkdownTableDeleteColumn
            | CommandId::MarkdownTableAlignColumn
            | CommandId::MarkdownTableMoveColumnLeft
            | CommandId::MarkdownTableMoveColumnRight
            | CommandId::MarkdownTableSortByColumn => {
                let (line, column) = d.buffer.caret_position();
                let change = match command {
                    CommandId::MarkdownTableInsertRow => TableChange::InsertRow,
                    CommandId::MarkdownTableInsertColumn => TableChange::InsertColumn,
                    CommandId::MarkdownTableAlignColumn => TableChange::AlignColumn,
                    CommandId::MarkdownTableMoveColumnLeft => TableChange::MoveColumnLeft,
                    CommandId::MarkdownTableMoveColumnRight => TableChange::MoveColumnRight,
                    CommandId::MarkdownTableSortByColumn => TableChange::SortByColumn,
                    _ => TableChange::DeleteColumn,
                };
                match change_table(&text, line, column, change, t.md_column) {
                    Ok(edit) => edit,
                    Err(refusal) => {
                        let why = match refusal {
                            TableRefusal::NoTable => t.markdown_table_nothing,
                            TableRefusal::LastColumn => t.table_last_column,
                            TableRefusal::Edge => t.table_column_edge,
                        };
                        self.say(Level::Info, why.to_owned());
                        return;
                    }
                }
            }
            CommandId::MarkdownTable => {
                let (line, _) = d.buffer.caret_position();
                match table_at(&text, line) {
                    Some((first, last, rows)) => rewrite_lines(&text, first, last, &rows),
                    None => {
                        let table = new_table(t);
                        let at = sel.start;
                        let prefix = if at > 0 && text.chars().nth(at - 1) != Some('\n') {
                            "\n\n"
                        } else {
                            ""
                        };
                        let all = format!("{prefix}{table}");
                        // The first title selected, to be typed over.
                        let from = at + prefix.chars().count() + 2;
                        let len = t.md_column.chars().count() + 2;
                        Edit {
                            range: sel,
                            text: all,
                            select: from..from + len,
                        }
                    }
                }
            }
            _ => return,
        };
        self.md_apply(edit);
    }
}

/// Before the editor reads the keys: Tab and Shift+Tab in a Markdown
/// table go from cell to cell.
pub(crate) fn before_editor(wb: &mut Workbench, ui: &mut Ui, index: usize, pane: usize) {
    let doc = &wb.docs[index];
    if doc.language != Language::Markdown
        || doc.buffer.is_read_only()
        || doc.buffer.selections().len() > 1
        || ui.memory(|m| m.focused()) != Some(crate::editor::id(doc.id, pane))
    {
        return;
    }
    let is_tab = |e: &Event| {
        matches!(
            e,
            Event::Key {
                key: Key::Tab,
                pressed: true,
                modifiers,
                ..
            } if *modifiers == Modifiers::NONE || *modifiers == Modifiers::SHIFT
        )
    };
    let Some(back) = ui.input(|i| {
        i.events.iter().find(|e| is_tab(e)).map(|e| match e {
            Event::Key { modifiers, .. } => modifiers.shift,
            _ => false,
        })
    }) else {
        return;
    };
    if !caret_in_table(doc) {
        return;
    }
    let (line, column) = doc.buffer.caret_position();
    let text = doc.buffer.text();
    let Some(edit) = table_tab(&text, line, column, back) else {
        return;
    };
    let mut taken = false;
    ui.input_mut(|i| {
        i.events.retain(|e| {
            if !taken && is_tab(e) {
                taken = true;
                return false;
            }
            true
        })
    });
    let doc = &mut wb.docs[index];
    let caret = edit.text.chars().count();
    doc.buffer.replace_with_caret(edit.range, &edit.text, caret);
    doc.buffer.select(edit.select.start, edit.select.end);
    doc.view.scroll_to_caret = true;
}

/// The bar of the writing tools, above a Markdown document.
pub(crate) fn toolbar(wb: &mut Workbench, ui: &mut Ui, t: &Strings, colors: &Palette) {
    if !wb
        .active_document()
        .is_some_and(|d| d.language == Language::Markdown)
    {
        return;
    }
    if !wb.config.settings.editor.markdown_toolbar {
        return;
    }
    // The tools of a table, when the caret is in one.
    let in_table = wb.active_document().is_some_and(caret_in_table);
    let mut chosen = None;
    Frame::new()
        .fill(mix(colors.background, colors.surface, 0.5))
        .inner_margin(Margin::symmetric(12, 3))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            // On the next line when there is no room left, never one over
            // the other.
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let mut b = |ui: &mut Ui, text: RichText, c: CommandId| {
                    let r = ui
                        .add(
                            egui::Button::new(text)
                                .frame(false)
                                .min_size(egui::vec2(26.0, 22.0)),
                        )
                        .on_hover_text(t.command(c));
                    r.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::Button, true, t.command(c))
                    });
                    if r.clicked() {
                        chosen = Some(c);
                    }
                };
                let s = |x: &str| RichText::new(x).size(13.0).color(colors.text);
                b(ui, s("B").strong(), CommandId::MarkdownBold);
                b(ui, s("I").italics(), CommandId::MarkdownItalic);
                b(ui, s("S").strikethrough(), CommandId::MarkdownStrikethrough);
                b(ui, s("</>").monospace(), CommandId::MarkdownCode);
                b(ui, s(crate::icons::LINK), CommandId::MarkdownLink);
                ui.separator();
                b(ui, s("H").strong(), CommandId::MarkdownHeading);
                b(ui, s("•"), CommandId::MarkdownBulletList);
                b(ui, s("1."), CommandId::MarkdownNumberedList);
                b(ui, s("[ ]").monospace(), CommandId::MarkdownTaskList);
                b(ui, s(">").monospace(), CommandId::MarkdownQuote);
                ui.separator();
                b(ui, s(crate::icons::TABLE), CommandId::MarkdownTable);
                b(
                    ui,
                    s(crate::icons::LIST_TREE),
                    CommandId::MarkdownTableOfContents,
                );
                // Last, so that nothing moves when they come and go.
                if in_table {
                    ui.separator();
                    let m = |x: &str| RichText::new(x).size(12.0).monospace().color(colors.text);
                    b(ui, m("+\u{2015}"), CommandId::MarkdownTableInsertRow);
                    b(ui, m("+\u{2502}"), CommandId::MarkdownTableInsertColumn);
                    b(
                        ui,
                        m("\u{2212}\u{2502}"),
                        CommandId::MarkdownTableDeleteColumn,
                    );
                    b(ui, m("\u{2261}"), CommandId::MarkdownTableAlignColumn);
                    b(
                        ui,
                        m("\u{2190}\u{2502}"),
                        CommandId::MarkdownTableMoveColumnLeft,
                    );
                    b(
                        ui,
                        m("\u{2502}\u{2192}"),
                        CommandId::MarkdownTableMoveColumnRight,
                    );
                    b(ui, m("\u{21C5}"), CommandId::MarkdownTableSortByColumn);
                }
                let preview = RichText::new(t.md_preview).size(12.0);
                let preview = egui::Button::new(preview).frame(false);
                let font = egui::FontId::proportional(12.0);
                let text = t.md_preview.to_owned();
                let wide = (ui.painter()).layout_no_wrap(text, font, colors.text);
                let around = 2.0 * ui.spacing().button_padding.x;
                if ui.available_size_before_wrap().x < wide.size().x + around {
                    ui.end_row();
                }
                let line = egui::vec2(ui.available_size_before_wrap().x, 22.0);
                let right = egui::Layout::right_to_left(egui::Align::Center);
                ui.allocate_ui_with_layout(line, right, |ui| {
                    if ui.add(preview).clicked() {
                        chosen = Some(CommandId::MarkdownPreview);
                    }
                });
            });
        });
    if let Some(c) = chosen {
        wb.queue.push(c);
    }
}
