//! The keyboard: what is typed, and the keys that move the caret.

use super::layout::Layout;
use super::{Frame, Output, reveal_carets, rows_for};
use crate::document::Document;
use crate::fold::Folds;
use crate::wrap::Rows;
use egui::{Event, EventFilter, Key, Modifiers, Ui};

/// Takes the keys of a frame, while the editor has the keyboard. The rows
/// are made again when the text changed.
pub(super) fn show(
    ui: &Ui,
    doc: &mut Document,
    f: &Frame<'_>,
    layout: &Layout<'_>,
    folds: &mut Rows,
    want_cols: Option<usize>,
    output: &mut Output,
) {
    // Escape never takes the keys away from the text: with several
    // carets it brings back one, with a selection it lets it go,
    // with a suggestion it leaves it, and else it does nothing.
    ui.memory_mut(|m| {
        m.set_focus_lock_filter(
            f.id,
            EventFilter {
                tab: true,
                horizontal_arrows: true,
                vertical_arrows: true,
                escape: true,
            },
        )
    });
    let page = ((f.viewport.height() / f.row).floor() as usize)
        .saturating_sub(1)
        .max(1);
    let events = ui.input(|i| i.events.clone());
    let before = doc.buffer.version();
    let caret_before = doc.buffer.selection();
    doc.buffer.indent_paste = f.options.indent_on_paste;
    for event in events {
        if let Event::Text(t) = &event {
            output.typed = t.chars().last();
        }
        handle(
            ui,
            doc,
            &event,
            page,
            f.options.auto_close,
            folds,
            layout.wrap_cols,
        );
    }
    output.changed = doc.buffer.version() != before;
    if output.changed {
        // An edit opens the block it reaches into.
        reveal_carets(doc, f.tab);
        *folds = rows_for(doc, want_cols, f.tab);
    } else if let Some((first, last)) = folds.hidden_range(doc.buffer.caret_position().0) {
        // A move into a folded block steps over it.
        let rope = doc.buffer.rope();
        let at = if doc.buffer.selection().head >= caret_before.head && last + 1 < rope.len_lines()
        {
            rope.line_to_char(last + 1)
        } else {
            rope.line_to_char(first - 1) + rope.line_len(first - 1)
        };
        let extend = !doc.buffer.selection().is_empty();
        doc.buffer.set_caret(at, extend);
    }
    if !output.changed {
        output.typed = None;
    }
    if output.changed {
        // Only the lines from the change on are colored again.
        doc.view
            .highlight
            .follow(doc.buffer.version(), doc.buffer.rope());
    }
    if output.changed || doc.buffer.selection() != caret_before {
        doc.view.scroll_to_caret = true;
        doc.view.last_activity = ui.input(|i| i.time);
    }
}

/// One input event, while the editor has the keyboard.
fn handle(
    ui: &Ui,
    doc: &mut Document,
    event: &Event,
    page: usize,
    auto_close: bool,
    folds: &Rows,
    wrap: Option<usize>,
) {
    // Up and down go through the rows of the wrapped lines.
    if let (
        Event::Key {
            key: key @ (Key::ArrowUp | Key::ArrowDown),
            pressed: true,
            modifiers,
            ..
        },
        Some(cols),
    ) = (event, wrap)
        && !modifiers.alt
        && !modifiers.ctrl
        && !modifiers.command
        && doc.buffer.caret_count() == 1
        && move_wrapped(doc, folds, cols, modifiers.shift, *key == Key::ArrowDown)
    {
        return;
    }
    // Home and End go first to the ends of the row of a wrapped line.
    if let (
        Event::Key {
            key: key @ (Key::Home | Key::End),
            pressed: true,
            modifiers,
            ..
        },
        Some(cols),
    ) = (event, wrap)
        && !modifiers.alt
        && !modifiers.ctrl
        && !modifiers.command
        && doc.buffer.caret_count() == 1
        && row_edge(doc, cols, modifiers.shift, *key == Key::End)
    {
        return;
    }
    doc.view.wrap_goal = None;
    let markdown = doc.language == vyron_core::Language::Markdown;
    if let Event::PasteImage(image) = event {
        // Saved beside the document by the workbench, a link put here.
        if markdown {
            doc.view.pasted_images.push(image.clone());
        }
        return;
    }
    let shell = doc.language == vyron_core::Language::Shell;
    let b = &mut doc.buffer;
    b.lists = markdown;
    b.shell = shell;
    match event {
        Event::Text(text) => {
            let text: String = text.chars().filter(|c| !c.is_control()).collect();
            let mut chars = text.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) if auto_close => b.type_char(c),
                _ if !text.is_empty() => b.insert(&text),
                _ => {}
            }
        }
        Event::Ime(egui::ImeEvent::Commit(text)) if !text.is_empty() => b.insert(text),
        Event::Paste(text) => {
            let text = text.replace("\r\n", "\n").replace('\r', "\n");
            let link = markdown
                .then(|| crate::markdown_tools::paste_link(&b.selected_text(), &text))
                .flatten();
            if let Some(link) = link
                && b.caret_count() == 1
            {
                b.insert(&link);
            } else if !text.is_empty() {
                b.paste(&text);
            }
        }
        Event::Copy => {
            let text = b.copy();
            if !text.is_empty() {
                ui.ctx().copy_text(text);
            }
        }
        Event::Cut => {
            let text = b.cut();
            if !text.is_empty() {
                ui.ctx().copy_text(text);
            }
        }
        Event::Key {
            key,
            pressed: true,
            modifiers,
            ..
        } => key_pressed(b, *key, *modifiers, page, folds),
        _ => {}
    }
}

fn key_pressed(b: &mut vyron_editor::Buffer, key: Key, m: Modifiers, page: usize, folds: &Folds) {
    let extend = m.shift;
    // Words: Alt on macOS, Control elsewhere. Lines: Command on macOS.
    let word = if cfg!(target_os = "macos") {
        m.alt
    } else {
        m.ctrl
    };
    let mac_line = cfg!(target_os = "macos") && m.mac_cmd;
    match key {
        Key::ArrowLeft if mac_line => b.move_line_start(extend),
        Key::ArrowRight if mac_line => b.move_line_end(extend),
        Key::ArrowUp if mac_line => b.move_doc_start(extend),
        Key::ArrowDown if mac_line => b.move_doc_end(extend),
        Key::ArrowLeft => b.move_left(extend, word),
        Key::ArrowRight => b.move_right(extend, word),
        Key::ArrowUp => move_rows(b, folds, extend, -1),
        Key::ArrowDown => move_rows(b, folds, extend, 1),
        Key::PageUp => move_rows(b, folds, extend, -(page as isize)),
        Key::PageDown => move_rows(b, folds, extend, page as isize),
        Key::Home if m.command => b.move_doc_start(extend),
        Key::End if m.command => b.move_doc_end(extend),
        Key::Home => b.move_line_start(extend),
        Key::End => b.move_line_end(extend),
        Key::Enter if !m.command => b.newline(),
        // Ctrl+T on macOS, as in the text fields of the system.
        Key::T if cfg!(target_os = "macos") && m.ctrl && !m.mac_cmd => b.transpose_characters(),
        Key::Backspace if mac_line => b.delete_to_line_start(),
        Key::Delete if mac_line => b.delete_to_line_end(),
        Key::Backspace if word => b.backspace_word(),
        Key::Delete if word => b.delete_word(),
        Key::Backspace => b.backspace(),
        Key::Delete => b.delete(),
        Key::Tab if m.shift => b.outdent(),
        Key::Tab if !m.ctrl && !m.command => b.indent(),
        // Escape: first back to one caret, then nothing selected.
        Key::Escape if !b.single() => {
            let at = b.selection().head;
            b.set_caret(at, false);
        }
        _ => {}
    }
}

/// The column on screen of each character of a line, and one past its end.
fn screen_columns(chars: &[char], tab: usize) -> Vec<usize> {
    let mut out = Vec::with_capacity(chars.len() + 1);
    let mut col = 0;
    for &c in chars {
        out.push(col);
        col += if c == '\t' { tab - col % tab } else { 1 };
    }
    out.push(col);
    out
}

/// Moves the one caret a row up or down where a line is wrapped, keeping to
/// its column on screen. Returns false where no wrapped line is involved:
/// the usual move does then.
pub(super) fn move_wrapped(
    doc: &mut Document,
    rows: &Rows,
    cols: usize,
    extend: bool,
    down: bool,
) -> bool {
    let tab = doc.buffer.indent.tab_size.max(1);
    let rope = doc.buffer.rope();
    let head = doc.buffer.selection().head;
    let (line, col) = doc.buffer.caret_position();
    // A line: its characters, where its rows start, their indent.
    let cut = |l: usize| {
        let chars: Vec<char> = rope.line(l).chars().collect();
        let (breaks, indent) = crate::wrap::breaks(&chars, tab, cols);
        let starts: Vec<usize> = std::iter::once(0).chain(breaks).collect();
        let screen = screen_columns(&chars, tab);
        (chars.len(), starts, indent, screen)
    };
    // The column on screen of a character on row `k`.
    let x_of = |starts: &[usize], indent: usize, screen: &[usize], k: usize, c: usize| {
        screen[c] - screen[starts[k]] + if k == 0 { 0 } else { indent }
    };
    let (_, starts, indent, screen) = cut(line);
    let k = starts.partition_point(|s| *s <= col) - 1;
    let goal = match doc.view.wrap_goal {
        Some((at, goal)) if at == head => goal,
        _ => x_of(&starts, indent, &screen, k, col),
    };
    let (to_line, to_row) = if down && k + 1 < starts.len() {
        (line, k + 1)
    } else if !down && k > 0 {
        (line, k - 1)
    } else {
        let row = rows.row_of(line);
        let next = if down {
            let next = row + rows.count(line);
            if next >= rows.rows(rope.len_lines()) {
                return false;
            }
            rows.line_of(next)
        } else if row == 0 {
            return false;
        } else {
            rows.line_of(row - 1)
        };
        let n = rope.line_len(next);
        // Neither line is wrapped: the usual move, which keeps its column.
        if starts.len() == 1 && n <= cols {
            return false;
        }
        let rows_of_next = if n > cols { cut(next).1.len() } else { 1 };
        (next, if down { 0 } else { rows_of_next - 1 })
    };
    let (len, starts, indent, screen) = cut(to_line);
    let from = starts[to_row];
    // Up to the last character of the row, or the end of the last row.
    let until = starts
        .get(to_row + 1)
        .map_or(len, |s| s.saturating_sub(1).max(from));
    let mut c = from;
    while c < until && x_of(&starts, indent, &screen, to_row, c + 1) <= goal {
        c += 1;
    }
    let at = rope.line_to_char(to_line) + c;
    doc.buffer.set_caret(at, extend);
    doc.view.wrap_goal = Some((doc.buffer.selection().head, goal));
    true
}

/// Moves the one caret to the start or the end of its row, on a wrapped
/// line, unless it is there already: the usual Home and End do then.
pub(super) fn row_edge(doc: &mut Document, cols: usize, extend: bool, end: bool) -> bool {
    let tab = doc.buffer.indent.tab_size.max(1);
    let (line, col) = doc.buffer.caret_position();
    let rope = doc.buffer.rope();
    if rope.line_len(line) <= cols {
        return false;
    }
    let chars: Vec<char> = rope.line(line).chars().collect();
    let (breaks, _) = crate::wrap::breaks(&chars, tab, cols);
    let k = breaks.partition_point(|b| *b <= col);
    let to = if end {
        // The last character of the row: the next one starts the next row.
        match breaks.get(k) {
            Some(next) => next - 1,
            None => return false,
        }
    } else if k > 0 {
        breaks[k - 1]
    } else {
        return false;
    };
    if to == col {
        return false;
    }
    let at = rope.line_to_char(line) + to;
    doc.buffer.set_caret(at, extend);
    true
}

/// Moves up or down by rows: the lines of a folded block are stepped over.
fn move_rows(b: &mut vyron_editor::Buffer, folds: &Folds, extend: bool, by: isize) {
    if folds.is_empty() {
        if by < 0 {
            b.move_up(extend, by.unsigned_abs());
        } else {
            b.move_down(extend, by.unsigned_abs());
        }
        return;
    }
    let lines = b.rope().len_lines();
    let line = b.caret_position().0;
    let row = folds.row_of(line);
    let last_row = folds.rows(lines) - 1;
    if by < 0 {
        let target = folds.line_of(row.saturating_sub(by.unsigned_abs()));
        b.move_up(extend, (line - target).max(1));
    } else if row == last_row {
        b.move_line_end(extend);
    } else {
        let target = folds.line_of((row + by as usize).min(last_row));
        b.move_down(extend, target - line);
    }
}
