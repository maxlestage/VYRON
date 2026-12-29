//! Drawing the workbench: title bar, activity bar, sidebars, tabs, editor,
//! panels, the command palette, the settings, dialogs.

mod areas;
mod comfort;
mod command_palette;
mod dialogs;
mod editors;
mod explorer;
mod menus;
mod notices;
pub(crate) mod online;
mod online_accounts;
mod online_folders;
mod online_parts;
mod online_publish;
mod online_shelf;
mod online_take;
mod palette_items;
mod settings;
mod settings_editor;
mod settings_rows;
mod sidebars;
pub(crate) mod ssh;
mod status_bar;
mod tabs;
mod title_bar;
mod tree;
mod welcome;

use crate::chrome::{self, card, icon_button, section_title};
use crate::editor;
use crate::icons;
use crate::look::{Palette, icon, mix, strong};
use crate::modal;
use crate::palette::{Mode, PaletteState, filter};
use crate::workbench::{Answer, BottomView, Confirm, LeftView, RightView, Workbench};
use egui::{
    Align, Align2, Button, Color32, FontId, Frame, Id, Key, Layout, Margin, Modifiers, Order, Rect,
    RichText, Role, ScrollArea, Sense, Stroke, TextEdit, Ui, WidgetInfo, pos2, vec2,
};
use std::path::{Path, PathBuf};
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_core::{CommandId, Language, Locale, Strings};
use vyron_filesystem::tasks::Task;
use vyron_filesystem::{Entry, FileTree, Folder};
use vyron_settings::Settings;

use self::areas::{Area, Places};
use self::comfort::*;
pub(crate) use self::command_palette::category_of;
use self::command_palette::*;
use self::dialogs::*;
use self::editors::*;
use self::explorer::*;
use self::menus::*;
pub use self::notices::Notice;
use self::notices::*;
pub(crate) use self::online_parts::to_compare;
use self::palette_items::*;
pub(crate) use self::settings::open_assistant_settings;
use self::settings::*;
pub use self::settings::{Category, Preferences};
use self::settings_editor::*;
use self::settings_rows::*;
use self::sidebars::*;
pub(crate) use self::ssh::{search_there, terminal_held};
pub(crate) use self::status_bar::fitted;
use self::status_bar::*;
use self::tabs::*;
use self::title_bar::*;
use self::tree::*;
pub(crate) use self::tree::{badge, language_color};
use self::welcome::*;

/// Draws the whole window.
///
/// The window is a base, darker than all, with islands on it: the side
/// panels and the editor, rounded, apart from each other. The eyes rest on
/// the code; the rest stays quiet around it.
pub fn draw(wb: &mut Workbench, ui: &mut Ui) {
    let t = wb.strings();
    let colors = wb.colors();
    // The base of the window, under the gaps between the islands, is not
    // painted: the window is cleared to it (`Workbench::clear_color`). Nor
    // are the panels on it: painting the window again in the same colour
    // costs as much as a frame of text where there is no graphics card.
    let ctx = ui.ctx().clone();
    chrome::follow_keyboard(&ctx);
    let places = modal::page(&ctx, || page(wb, ui, t, &colors));
    areas::step(wb, &ctx, ui.layer_id(), &places);
    comfort(wb, &ctx, t, &colors);
    palette(wb, &ctx, t, &colors);
    crate::tab_switcher::show(wb, &ctx, &colors);
    preferences(wb, &ctx, t, &colors);
    about(wb, &ctx, t, &colors);
    confirm(wb, &ctx, t);
    crate::files::windows(wb, &ctx, t);
    crate::git::diff_window(wb, &ctx, t, &colors);
    crate::git_history::window(wb, &ctx, t, &colors);
    crate::bug_report::window(wb, &ctx, t, &colors);
    crate::updates::window(wb, &ctx, t, &colors);
    // Before the window that opens a project: it goes behind it for a moment,
    // and the same Escape does not close both.
    online_shelf::window(wb, &ctx, t, &colors);
    online::window(wb, &ctx, t, &colors);
    online_publish::window(wb, &ctx, t, &colors);
    online_folders::window(wb, &ctx, t, &colors);
    ssh::window(wb, &ctx, t, &colors);
    crate::domains::project::windows(wb, &ctx, t, &colors);
    crate::compare::window(wb, &ctx, t, &colors);
    crate::image_view::window(wb, &ctx, t, &colors);
    crate::domains::understand::windows(wb, &ctx, t, &colors);
    crate::kits::window(wb, &ctx, t);
    crate::domains::everyday::windows(wb, &ctx, t, &colors);
    crate::domains::security::windows(wb, &ctx, t, &colors);
    crate::domains::studios::windows(wb, &ctx, t, &colors);
    crate::domains::ai::windows(wb, &ctx, t, &colors);
    crate::git::confirm_discard(wb, &ctx, t, &colors);
    crate::branches::window(wb, &ctx, t, &colors);
    crate::extensions::windows(wb, &ctx, t, &colors);
    if let Some(at) = wb
        .active_document()
        .filter(|d| d.git.open.is_some())
        .map(|d| d.git.card_at)
    {
        crate::git::hunk_card(wb, &ctx, t, &colors, at);
    }
    crate::breakpoint::card(wb, &ctx, t, &colors);
    crate::lsp::draw(wb, &ctx, t, &colors);
    crate::terminal::themes_window(wb, &ctx, t, &colors);
    crate::guide::window(wb, &ctx, t, &colors);
    message_over_window(wb, &ctx, &colors);
    if modal::just_closed(&ctx) {
        keyboard_after_windows(wb, &ctx);
        ctx.request_repaint();
    }
    chrome::shows_keyboard(&ctx, crate::nvim_view::screen_id());
    chrome::focus_ring(&ctx, &colors);
}

/// Who has the keyboard once the windows are closed. What they opened keeps
/// it, such as the search bar or the explorer. Otherwise it goes back to where
/// it was, or else to the text.
fn keyboard_after_windows(wb: &mut Workbench, ctx: &egui::Context) {
    // The tools ask for the text when they close, even when none is shown.
    let text = std::mem::take(&mut wb.focus_editor) && wb.text_shown();
    if modal::keyboard_is_taken(ctx) || wb.explorer.keys.back {
        return;
    }
    if text || !modal::give_back_keyboard(ctx) {
        wb.focus_editor = wb.text_shown();
        if !wb.focus_editor && wb.neovim_running() {
            ctx.memory_mut(|m| m.request_focus(crate::nvim_view::screen_id()));
        }
    }
}

/// What the windows open over. Where its areas are.
fn page(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) -> Places {
    let mut places = Places::new();
    if wb.layout.focus {
        focus_view(wb, ui, t, colors);
        return places;
    }
    places.note(ui, Area::Title, |ui| title_bar(wb, ui, t, colors));
    notices(wb, ui, t, colors);
    places.note(ui, Area::Status, |ui| status_bar(wb, ui, t, colors));
    places.note(ui, Area::Activity, |ui| activity_bar(wb, ui, t, colors));
    // The panels slide in and out; dragging one closed hides it.
    let layout = wb.config.settings.layout.clone();
    let mut open = layout.left_sidebar;
    places.note(ui, Area::Left, |ui| {
        left_sidebar(wb, ui, t, colors, &mut open)
    });
    if open != layout.left_sidebar {
        wb.queue.push(CommandId::ToggleLeftSidebar);
    }
    let mut open = layout.right_sidebar;
    places.note(ui, Area::Right, |ui| {
        right_sidebar(wb, ui, t, colors, &mut open)
    });
    if open != layout.right_sidebar {
        wb.queue.push(CommandId::ToggleRightSidebar);
    }
    let mut open = layout.bottom_panel;
    places.note(ui, Area::Bottom, |ui| {
        bottom_panel(wb, ui, t, colors, &mut open)
    });
    if open != layout.bottom_panel {
        wb.queue.push(CommandId::ToggleBottomPanel);
    }
    central(wb, ui, t, colors);
    places
}

/// The space between two islands.
const GAP: i8 = 6;

/// An island: a rounded panel on the base of the window, `GAP` away from
/// what is on its right and below it.
fn island(fill: Color32, colors: &Palette, inner: Margin) -> Frame {
    Frame::new()
        .fill(fill)
        .corner_radius(12)
        .stroke(Stroke::new(1.0, mix(colors.border, fill, 0.45)))
        .outer_margin(Margin {
            left: 0,
            right: GAP,
            top: 0,
            bottom: GAP,
        })
        .inner_margin(inner)
}

/// A line between two areas.
fn border_line(ui: &Ui, from: egui::Pos2, to: egui::Pos2, colors: &Palette) {
    ui.painter()
        .line_segment([from, to], Stroke::new(1.0, colors.border));
}

// ── Title bar ──────────────────────────────────────────────────────────

// ── Status bar ─────────────────────────────────────────────────────────

// ── Activity bar and left sidebar ──────────────────────────────────────

// ── Right sidebar ──────────────────────────────────────────────────────

// ── Bottom panel ───────────────────────────────────────────────────────

// ── Center: tabs, editor, welcome ──────────────────────────────────────

// ── Focus mode and comfort ─────────────────────────────────────────────

// ── Command palette ────────────────────────────────────────────────────

// ── Settings ───────────────────────────────────────────────────────────

// ── About and questions ────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rulers_are_read_as_typed() {
        assert_eq!(parse_rulers("100, 80"), vec![80, 100]);
        assert_eq!(parse_rulers("80 80;120 x 0"), vec![80, 120]);
        assert!(parse_rulers("").is_empty());
        assert_eq!(rulers(&[80, 100]), [80, 100, 0, 0]);
        assert_eq!(rulers(&[1, 2, 3, 4, 5]), [1, 2, 3, 4]);
    }

    #[test]
    fn branches_are_listed_and_made() {
        use vyron_git::Branch;
        let mut wb = Workbench::new(crate::Options::default());
        wb.change_settings(|s| s.appearance.locale = Some(vyron_core::Locale::En));
        let t = wb.strings();
        let branch = |name: &str, current, remote, upstream: Option<&str>| Branch {
            name: name.into(),
            current,
            remote,
            upstream: upstream.map(str::to_owned),
            when: 0,
        };
        wb.git.state.branches = vec![
            branch("main", true, false, Some("origin/main")),
            branch("fix", false, false, None),
            branch("origin/feature", false, true, None),
        ];
        let mut state = PaletteState {
            mode: Mode::Branches,
            ..PaletteState::default()
        };
        let shown = |items: &[Item]| -> Vec<(String, String, String)> {
            items
                .iter()
                .map(|i| (i.category.clone(), i.name.clone(), i.detail.clone()))
                .collect()
        };
        let (items, _) = palette_items(&mut wb, &mut state, t);
        assert_eq!(
            shown(&items),
            [
                ("Branch:".into(), "main".into(), "current".into()),
                ("Branch:".into(), "fix".into(), String::new()),
                ("Remote:".into(), "origin/feature".into(), String::new()),
            ]
        );
        state.query = "feat".into();
        let (items, _) = palette_items(&mut wb, &mut state, t);
        assert_eq!(items[0].choice, Choice::Branch(2));
        assert_eq!(items[1].choice, Choice::NewBranch("feat".into()), "or made");
        state.query = "fix".into();
        let (items, _) = palette_items(&mut wb, &mut state, t);
        assert_eq!(items.len(), 1, "already there: nothing to make");
        state.mode = Mode::NewBranch;
        state.query = "a..b".into();
        assert_eq!(
            palette_items(&mut wb, &mut state, t).1.as_deref(),
            Some(t.branch_bad_name)
        );
    }

    #[test]
    fn code_actions_are_listed_by_kind() {
        let mut wb = Workbench::new(crate::Options::default());
        wb.change_settings(|s| s.appearance.locale = Some(vyron_core::Locale::En));
        let t = wb.strings();
        wb.new_document();
        let doc = wb.docs[0].id;
        let mut state = PaletteState {
            mode: Mode::Actions,
            ..PaletteState::default()
        };
        wb.language.lsp.actions = Some(crate::lsp::Actions {
            doc,
            server: 0,
            read: Default::default(),
            list: None,
        });
        assert_eq!(
            palette_items(&mut wb, &mut state, t).1.as_deref(),
            Some(t.actions_loading)
        );
        let list = vyron_lsp::proto::code_actions(&vyron_lsp::json!([
            { "title": "Extract into function", "kind": "refactor.extract" },
            { "title": "Add missing `;`", "kind": "quickfix", "isPreferred": true },
            { "title": "Organize imports", "kind": "source.organizeImports" },
            { "title": "Run", "command": "run" },
        ]));
        wb.language.lsp.actions.as_mut().unwrap().list = Some(list);
        let (items, _) = palette_items(&mut wb, &mut state, t);
        let shown: Vec<_> = items
            .iter()
            .map(|i| (i.category.as_str(), i.name.as_str(), i.detail.as_str()))
            .collect();
        assert_eq!(
            shown,
            [
                ("Fix:", "Add missing `;`", "★"),
                ("Refactor:", "Extract into function", ""),
                ("File:", "Organize imports", ""),
                ("Action:", "Run", ""),
            ]
        );
        state.query = "extract".into();
        let (items, _) = palette_items(&mut wb, &mut state, t);
        assert_eq!(items[0].choice, Choice::Action(1));
        wb.language.lsp.actions.as_mut().unwrap().list = Some(Vec::new());
        assert_eq!(
            palette_items(&mut wb, &mut state, t).1.as_deref(),
            Some(t.actions_none)
        );
    }

    #[test]
    fn symbols_are_listed_then_reached() {
        use vyron_lsp::proto::{Encoding, Position, Symbol};
        let mut wb = Workbench::new(crate::Options::default());
        wb.change_settings(|s| s.appearance.locale = Some(vyron_core::Locale::En));
        let t = wb.strings();
        wb.new_document();
        wb.docs[0]
            .buffer
            .insert("fn main() {}\n\nstruct Workbench {\n    fn new() {}\n}\n");
        let doc = wb.docs[0].id;
        let symbol = |name: &str, kind, container: &str, depth, line, character| Symbol {
            name: name.to_owned(),
            kind,
            container: container.to_owned(),
            depth,
            at: Position { line, character },
            span: Default::default(),
        };
        let mut state = PaletteState {
            mode: Mode::Symbols,
            ..PaletteState::default()
        };
        assert!(
            palette_items(&mut wb, &mut state, t).0.is_empty(),
            "none asked"
        );
        wb.language.lsp.symbols = Some(crate::lsp::Symbols {
            doc,
            enc: Encoding::default(),
            list: None,
        });
        assert_eq!(
            palette_items(&mut wb, &mut state, t).1.as_deref(),
            Some(t.symbols_loading)
        );
        wb.language.lsp.symbols.as_mut().unwrap().list = Some(vec![
            symbol("main", 12, "", 0, 0, 3),
            symbol("Workbench", 23, "", 0, 2, 7),
            symbol("new", 6, "Workbench", 1, 3, 7),
        ]);
        let (items, note) = palette_items(&mut wb, &mut state, t);
        assert!(note.is_none());
        let shown: Vec<_> = items
            .iter()
            .map(|i| (i.category.as_str(), i.name.as_str(), i.detail.as_str()))
            .collect();
        assert_eq!(
            shown,
            [
                ("Function:", "main", ":1"),
                ("Struct:", "Workbench", ":3"),
                ("    Method:", "new", ":4"),
            ],
            "in the order of the file, indented"
        );
        state.query = "new".into();
        let (items, _) = palette_items(&mut wb, &mut state, t);
        assert_eq!(items[0].detail, "Workbench  :4", "found: where it is");
        assert_eq!(items[0].category, "Method:");
        let Choice::Symbol(i) = items[0].choice else {
            panic!("a symbol");
        };
        wb.lsp_go_to_symbol(i);
        assert_eq!(wb.docs[0].buffer.caret_position(), (3, 7));
        wb.language.lsp.symbols.as_mut().unwrap().list = Some(Vec::new());
        assert_eq!(
            palette_items(&mut wb, &mut state, t).1.as_deref(),
            Some(t.symbols_none)
        );
    }
}
