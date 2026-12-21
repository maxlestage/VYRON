//! Emmet in the editor: Tab after an abbreviation writes the HTML or the
//! CSS it stands for (see `vyron_core::emmet`). And the tags closed as
//! they are typed (see `vyron_core::tags`).

use crate::workbench::Workbench;
use egui::{Event, Key, Modifiers, Ui};
pub use vyron_editor_view::emmet::*;

/// After the editor: a name changed changes the name of its pair, as one
/// step of the history with what was typed.
pub(crate) fn after_editor(wb: &mut Workbench, index: usize) {
    if !wb.config.settings.editor.close_tags {
        return;
    }
    let doc = &mut wb.docs[index];
    let Some(pair) = doc.view.linked.pair.clone() else {
        return;
    };
    let b = &doc.buffer;
    if b.version() == pair.version {
        return;
    }
    doc.view.linked = Linked::default();
    let rope = b.rope();
    let old = pair.name.chars().count();
    let delta = rope.len_chars() as isize - pair.total as isize;
    let Ok(len) = usize::try_from(old as isize + delta) else {
        return;
    };
    let caret = b.selection().head;
    if b.caret_count() > 1 || caret < pair.start || caret > pair.start + len {
        return;
    }
    let name = rope.slice(pair.start, pair.start + len);
    if !name.chars().all(vyron_core::tags::name_char) || name == pair.name {
        return;
    }
    let partner = if pair.partner > pair.start {
        (pair.partner as isize + delta) as usize
    } else {
        pair.partner
    };
    if rope.slice(partner, partner + old) != pair.name {
        return;
    }
    doc.buffer.amend(partner..partner + old, &name);
    // Still linked, even with no name left, to type a new one.
    let (start, partner) = if partner > pair.start {
        (pair.start, partner)
    } else {
        (
            (pair.start as isize + len as isize - old as isize) as usize,
            partner,
        )
    };
    let b = &doc.buffer;
    doc.view.linked = Linked {
        key: Some((b.version(), b.selection().head)),
        pair: Some(Pair {
            version: b.version(),
            total: b.rope().len_chars(),
            start,
            name,
            partner,
        }),
    };
}

/// Before the editor reads the keys: Tab after an abbreviation expands it,
/// `>` and `</` close the tags.
pub(crate) fn before_editor(wb: &mut Workbench, ui: &mut Ui, index: usize, pane: usize) {
    let doc = &wb.docs[index];
    if ui.memory(|m| m.focused()) != Some(crate::editor::id(doc.id, pane)) {
        return;
    }
    if wb.config.settings.editor.close_tags {
        close_tags(wb, ui, index);
        link(&mut wb.docs[index]);
    }
    if !wb.config.settings.editor.emmet {
        return;
    }
    let doc = &wb.docs[index];
    let tab = ui.input(|i| {
        i.events.iter().any(|e| {
            matches!(
                e,
                Event::Key {
                    key: Key::Tab,
                    pressed: true,
                    modifiers,
                    ..
                } if *modifiers == Modifiers::NONE
            )
        })
    });
    if !tab {
        return;
    }
    let Some((range, e)) = expansion(doc) else {
        return;
    };
    let mut taken = false;
    ui.input_mut(|i| {
        i.events.retain(|ev| match ev {
            Event::Key {
                key: Key::Tab,
                pressed: true,
                modifiers,
                ..
            } if *modifiers == Modifiers::NONE && !taken => {
                taken = true;
                false
            }
            _ => true,
        });
    });
    let doc = &mut wb.docs[index];
    doc.buffer.replace_with_caret(range, &e.text, e.caret);
    doc.view.scroll_to_caret = true;
}

/// `>` and `</` typed: the tag is closed.
fn close_tags(wb: &mut Workbench, ui: &mut Ui, index: usize) {
    let typed = ui.input(|i| {
        let texts: Vec<&Event> = i
            .events
            .iter()
            .filter(|e| matches!(e, Event::Text(_) | Event::Paste(_)))
            .collect();
        match texts.as_slice() {
            [Event::Text(t)] if t == ">" || t == "/" => Some(t.clone()),
            _ => None,
        }
    });
    let Some(typed) = typed else {
        return;
    };
    let Some((text, caret)) = closing(&wb.docs[index], &typed) else {
        return;
    };
    ui.input_mut(|i| {
        i.events
            .retain(|e| !matches!(e, Event::Text(t) if *t == typed))
    });
    let doc = &mut wb.docs[index];
    let at = doc.buffer.selection().head;
    doc.buffer.replace_with_caret(at..at, &text, caret);
    doc.view.scroll_to_caret = true;
}
