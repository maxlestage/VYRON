//! The tree of the explorer, row by row.

use super::*;
use crate::files::MenuOf;

/// What the explorer needs to draw its rows.
pub(super) struct TreeCtx<'a> {
    pub(super) tree: &'a FileTree,
    pub(super) git: &'a crate::git::GitState,
    pub(super) active: Option<&'a Path>,
    /// The file chosen in the explorer to be compared.
    pub(super) picked: Option<&'a Path>,
    /// What was copied or cut: a cut one is drawn faded.
    pub(super) clip: Option<&'a crate::files::FileClip>,
    /// What is only online, when the project is an online one.
    pub(super) away: Option<&'a vyron_filesystem::Away>,
    /// What is said of such a file, and of such a folder.
    pub(super) elsewhere: (&'static str, &'static str),
    /// Such a file gets another name, or goes, without being here.
    pub(super) moves_away: bool,
    /// The rows drawn, for the keyboard.
    pub(super) rows: std::cell::RefCell<Vec<crate::explorer_keys::Visible>>,
    /// The row of the keyboard, when the explorer has it.
    pub(super) cursor: Option<&'a Path>,
    /// That row comes into view.
    pub(super) scroll: bool,
    pub(super) expand: bool,
    /// Chains of single folders on one row.
    pub(super) compact: bool,
    pub(super) t: &'a Strings,
    pub(super) colors: &'a Palette,
}

pub(super) fn folder_rows(
    ui: &mut Ui,
    cx: &TreeCtx,
    dir: &Path,
    depth: usize,
    actions: &mut Vec<TreeAction>,
) {
    let indent = 12.0 + depth as f32 * 14.0;
    match cx.tree.folder(dir) {
        None | Some(Folder::Loading) => {
            ui.horizontal(|ui| {
                ui.add_space(indent + 16.0);
                ui.weak(cx.t.loading);
            });
        }
        Some(Folder::Failed(e)) => {
            ui.horizontal(|ui| {
                ui.add_space(indent + 16.0);
                ui.colored_label(cx.colors.error, e);
            });
        }
        Some(Folder::Loaded(entries)) if entries.is_empty() && depth == 0 => {
            ui.weak(cx.t.empty_folder);
        }
        Some(Folder::Loaded(entries)) => {
            for entry in entries {
                entry_rows(ui, cx, entry, depth, actions);
            }
        }
    }
}

pub(super) fn entry_rows(
    ui: &mut Ui,
    cx: &TreeCtx,
    entry: &Entry,
    depth: usize,
    actions: &mut Vec<TreeAction>,
) {
    // A chain of single folders is one row, `src/main/java`: the row is
    // the last of them, the one whose content is shown under it.
    let chain = if entry.is_dir && cx.compact {
        cx.tree.chain(&entry.path)
    } else {
        vec![entry.path.clone()]
    };
    let path = chain.last().unwrap_or(&entry.path);
    // The last folder of a chain can be only online, and not the first.
    let away = if path == &entry.path {
        entry.away
    } else {
        cx.tree.entry(path).is_some_and(|last| last.away)
    };
    let open_dir = entry.is_dir && chain.iter().all(|d| cx.tree.is_open(d));
    let nested = !entry.children.is_empty();
    let open_nest = nested && cx.tree.nest_is_open(path, cx.expand);
    // A row out of view only takes its place: a folder of 10 000 files
    // draws the few rows that can be seen.
    let place = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), TREE_ROW));
    if !ui.is_rect_visible(place) {
        // The rows of the explorer have no space between them.
        ui.add_space(TREE_ROW);
        let cursor = cx.cursor == Some(path);
        if cursor && cx.scroll {
            ui.scroll_to_rect(place, None);
        }
        cx.rows.borrow_mut().push(crate::explorer_keys::Visible {
            path: path.to_path_buf(),
            is_dir: entry.is_dir,
            open: open_dir,
            depth,
        });
        if open_dir {
            folder_rows(ui, cx, path, depth + 1, actions);
        }
        if open_nest {
            for child in &entry.children {
                entry_rows(ui, cx, child, depth + 1, actions);
            }
        }
        return;
    }
    let name = if chain.len() > 1 {
        chain
            .iter()
            .filter_map(|p| p.file_name())
            .map(|n| n.to_string_lossy())
            .collect::<Vec<_>>()
            .join(" / ")
    } else {
        entry.name.clone()
    };
    let selected = cx.active == Some(path);
    let row = Row {
        path,
        depth,
        name: &name,
        kind: if entry.is_dir {
            RowKind::Folder { open: open_dir }
        } else {
            RowKind::File {
                language: Language::from_path(path),
                nested: nested.then_some((open_nest, entry.children.len())),
            }
        },
        selected,
        cut: cx.clip.is_some_and(|c| c.cut && c.path == *path),
        away: away.then_some(match entry.is_dir {
            true => cx.elsewhere.1,
            false => cx.elsewhere.0,
        }),
        cursor: cx.cursor == Some(path),
        git: cx.git.mark(path),
    };
    cx.rows.borrow_mut().push(crate::explorer_keys::Visible {
        path: path.to_path_buf(),
        is_dir: entry.is_dir,
        open: open_dir,
        depth,
    });
    let (r, on_chevron) = tree_row(ui, &row, cx.colors);
    if row.cursor && cx.scroll {
        r.scroll_to_me(None);
    }
    if r.clicked() || r.secondary_clicked() {
        let take = entry.is_dir || r.secondary_clicked();
        actions.push(TreeAction::Focus(path.to_path_buf(), take));
    }
    if !away {
        // Dragged onto a folder (or a file of it): moved there.
        r.dnd_set_drag_payload(crate::files::Dragged(path.to_path_buf()));
        let dir = if entry.is_dir {
            path
        } else {
            path.parent().unwrap_or(path)
        };
        drop_target(ui, &r, dir, cx.colors, actions);
    }
    let r = match (row.away, row.git) {
        (Some(why), _) => r.on_hover_text(why),
        (None, Some((change, false))) => r.on_hover_text(crate::git::change_name(change, cx.t)),
        _ => r,
    };
    r.context_menu(|ui| {
        let dir = if entry.is_dir {
            path
        } else {
            path.parent().unwrap_or(path)
        };
        let root = cx.tree.root();
        let some_away = cx.away.is_some_and(|list| list.count_under(path) > 0);
        let chosen = if away {
            crate::files::away_menu(ui, cx.t, path, entry.is_dir, root, cx.moves_away)
        } else {
            // A folder that is here in part: the rest of it.
            let rest = some_away && ui.button(cx.t.oa_download).clicked();
            if some_away {
                ui.separator();
            }
            if rest {
                ui.close();
                Some(crate::files::FileAction::DownloadFolder(path.to_path_buf()))
            } else {
                let row = match cx.moves_away {
                    true => MenuOf::There,
                    false => MenuOf::Here,
                };
                crate::files::menu(ui, cx.t, path, dir, row, cx.picked, cx.clip)
            }
        };
        if let Some(a) = chosen {
            actions.push(TreeAction::File(a));
        }
    });
    if r.double_clicked() && !entry.is_dir && !(nested && on_chevron) {
        actions.push(TreeAction::Open(path.to_path_buf()));
    } else if r.clicked() {
        actions.push(if entry.is_dir {
            TreeAction::Toggle(path.to_path_buf())
        } else if nested && on_chevron {
            TreeAction::ToggleNest(path.to_path_buf())
        } else {
            TreeAction::Preview(path.to_path_buf())
        });
    }
    if open_dir {
        folder_rows(ui, cx, path, depth + 1, actions);
    }
    if open_nest {
        for child in &entry.children {
            entry_rows(ui, cx, child, depth + 1, actions);
        }
    }
}

/// A row where a file dragged in the explorer can land, in `dir`: framed
/// while one is held over it, if it can go there.
pub(super) fn drop_target(
    ui: &Ui,
    r: &egui::Response,
    dir: &Path,
    colors: &Palette,
    actions: &mut Vec<TreeAction>,
) {
    let Some(held) = r.dnd_hover_payload::<crate::files::Dragged>() else {
        return;
    };
    let copy = ui.input(|i| i.modifiers.command);
    if vyron_filesystem::ops::paste_path(&held.0, dir, !copy).is_none() {
        return;
    }
    ui.painter().rect_stroke(
        r.rect.shrink2(vec2(4.0, 1.0)),
        6.0,
        Stroke::new(1.5, colors.accent),
        egui::StrokeKind::Inside,
    );
    if let Some(dropped) = r.dnd_release_payload::<crate::files::Dragged>() {
        actions.push(TreeAction::File(crate::files::FileAction::Drop {
            from: dropped.0.clone(),
            dir: dir.to_path_buf(),
            copy,
        }));
    }
}

/// The name of what is dragged in the explorer, next to the pointer.
pub(super) fn dragged_label(ctx: &egui::Context, t: &Strings, colors: &Palette) {
    let Some(held) = egui::DragAndDrop::payload::<crate::files::Dragged>(ctx) else {
        return;
    };
    let Some(pos) = ctx.pointer_latest_pos() else {
        return;
    };
    let name = held
        .0
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let copy = ctx.input(|i| i.modifiers.command);
    let text = if copy { format!("+ {name}") } else { name };
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Tooltip,
        Id::unique("vyron-dragged-file"),
    ));
    let galley = painter.layout_no_wrap(text, egui::FontId::proportional(12.5), colors.text);
    // A file: what Shift does over the text.
    let hint = (!held.0.is_dir()).then(|| {
        painter.layout_no_wrap(
            t.drop_shift_hint.to_owned(),
            egui::FontId::proportional(11.0),
            colors.text_muted,
        )
    });
    let mut size = galley.size();
    if let Some(h) = &hint {
        size = vec2(size.x.max(h.size().x), size.y + h.size().y + 2.0);
    }
    let rect = egui::Rect::from_min_size(pos + vec2(14.0, 10.0), size).expand2(vec2(8.0, 4.0));
    painter.rect_filled(rect, 6.0, mix(colors.surface, colors.accent, 0.22));
    let below = rect.min + vec2(8.0, 4.0 + galley.size().y + 2.0);
    painter.galley(rect.min + vec2(8.0, 4.0), galley, colors.text);
    if let Some(h) = hint {
        painter.galley(below, h, colors.text_muted);
    }
}

/// One row of the explorer.
pub(super) struct Row<'a> {
    /// What it is a row of.
    pub(super) path: &'a Path,
    pub(super) depth: usize,
    pub(super) name: &'a str,
    pub(super) kind: RowKind,
    pub(super) selected: bool,
    /// Cut, waiting to be pasted elsewhere: faded.
    pub(super) cut: bool,
    /// Only online: greyed, with a cloud, and what is said of it.
    pub(super) away: Option<&'static str>,
    /// The row of the keyboard: framed.
    pub(super) cursor: bool,
    /// What Git says of it: its change, and whether it is a folder holding one.
    pub(super) git: Option<(vyron_git::Change, bool)>,
}

pub(super) enum RowKind {
    Folder {
        open: bool,
    },
    File {
        language: Language,
        nested: Option<(bool, usize)>,
    },
}

/// The short mark of a language, on the badge of its files.
pub(crate) fn badge(language: Language) -> &'static str {
    match language {
        Language::Rust => "RS",
        Language::Python => "PY",
        Language::JavaScript => "JS",
        Language::TypeScript => "TS",
        Language::C => "C",
        Language::Cpp => "C+",
        Language::CSharp => "C#",
        Language::Java => "JV",
        Language::Go => "GO",
        Language::Swift => "SW",
        Language::Kotlin => "KT",
        Language::Dart => "DT",
        Language::Php => "PH",
        Language::Ruby => "RB",
        Language::Html => "<>",
        Language::Css => "#",
        Language::Sql => "SQ",
        Language::Rythme => "RY",
        Language::Toml => "TM",
        Language::Json => "{}",
        Language::Yaml => "YM",
        Language::Markdown => "MD",
        Language::Shell => ">_",
        Language::Http => "HT",
        Language::Lua => "LU",
        Language::Zig => "ZG",
        Language::Haskell => "HS",
        Language::Elixir => "EX",
        Language::Erlang => "ER",
        Language::Scala => "SC",
        Language::R => "R",
        Language::Julia => "JL",
        Language::Perl => "PL",
        Language::ObjectiveC => "OC",
        Language::OCaml => "ML",
        Language::FSharp => "F#",
        Language::Clojure => "CJ",
        Language::Lisp => "LS",
        Language::Nim => "NM",
        Language::Crystal => "CR",
        Language::Fortran => "FO",
        Language::Pascal => "PS",
        Language::Ada => "AD",
        Language::Cobol => "CB",
        Language::Assembly => "AS",
        Language::GdScript => "GD",
        Language::Glsl => "GL",
        Language::Hlsl => "HL",
        Language::Wgsl => "WG",
        Language::Solidity => "SO",
        Language::Groovy => "GY",
        Language::PowerShell => "PW",
        Language::Batch => "BT",
        Language::Dockerfile => "DK",
        Language::Makefile => "MK",
        Language::CMake => "CM",
        Language::Nix => "NX",
        Language::Hcl => "TF",
        Language::Protobuf => "PB",
        Language::GraphQL => "GQ",
        Language::Ini => "IN",
        Language::Latex => "TX",
        Language::VisualBasic => "VB",
        Language::Elm => "EL",
        Language::Gleam => "GM",
        Language::Odin => "OD",
        Language::Vhdl => "VH",
        Language::Verilog => "SV",
        Language::Prisma => "PM",
        Language::Haxe => "HX",
        Language::VimScript => "VI",
        Language::Mojo => "MJ",
        Language::Xml => "XM",
        Language::Vue => "VU",
        Language::Svelte => "SV",
        Language::Astro => "AS",
        Language::GoMod => "MOD",
        Language::PlainText => "··",
    }
}

/// The color of a language.
pub(crate) fn language_color(language: Language, colors: &Palette) -> Color32 {
    if language == Language::PlainText {
        return colors.text_muted;
    }
    // On a light background, deeper and darker, so that it can be read.
    let b = colors.background;
    let light = b.r() as u32 + b.g() as u32 + b.b() as u32 > 384;
    let (saturation, value) = if light { (0.8, 0.62) } else { (0.55, 0.92) };
    let hsva = egui::ecolor::Hsva::new(language.hue() / 360.0, saturation, value, 1.0);
    mix(hsva.into(), colors.text, 0.12)
}

/// A chevron: pointing right when closed, down when open.
pub(super) fn chevron(painter: &egui::Painter, center: egui::Pos2, open: bool, color: Color32) {
    let s = 3.2;
    let points = if open {
        vec![
            center + vec2(-s, -s * 0.5),
            center + vec2(0.0, s * 0.6),
            center + vec2(s, -s * 0.5),
        ]
    } else {
        vec![
            center + vec2(-s * 0.5, -s),
            center + vec2(s * 0.6, 0.0),
            center + vec2(-s * 0.5, s),
        ]
    };
    painter.add(egui::Shape::line(points, Stroke::new(1.4, color)));
}

/// Draws a row; returns its response, and whether the click was on its chevron.
/// The height of a row of the explorer.
pub(super) const TREE_ROW: f32 = 24.0;

pub(super) fn tree_row(ui: &mut Ui, row: &Row, colors: &Palette) -> (egui::Response, bool) {
    let height = TREE_ROW;
    // Known by its path, not by its place: a file that comes above it leaves
    // its menu, open, that of the same file.
    let (_, rect) = ui.allocate_space(vec2(ui.available_width(), height));
    let id = ui.scope_id().with(row.path);
    // Dragged, it moves to a folder.
    let r = ui.interact(rect, id, egui::Sense::click_and_drag());
    let label = match row.kind {
        RowKind::Folder { open } => format!("{} {}", if open { "▾" } else { "▸" }, row.name),
        _ => row.name.to_owned(),
    };
    let label = match row.away {
        Some(why) => format!("{label} · {why}"),
        None => label,
    };
    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, &label));
    let x0 = rect.left() + 12.0 + row.depth as f32 * 14.0;
    let chevron_rect =
        egui::Rect::from_min_size(egui::pos2(x0 - 2.0, rect.top()), vec2(18.0, height));
    let on_chevron = r
        .interact_pointer_pos()
        .is_some_and(|p| chevron_rect.contains(p));
    if !ui.is_rect_visible(rect) {
        return (r, on_chevron);
    }
    let painter = ui.painter();
    let hovered = r.hovered();
    if row.selected {
        painter.rect_filled(
            rect.shrink2(vec2(4.0, 1.0)),
            6.0,
            mix(colors.surface, colors.accent, 0.16),
        );
        painter.rect_filled(
            egui::Rect::from_min_size(rect.left_top() + vec2(4.0, 5.0), vec2(2.5, height - 10.0)),
            2.0,
            colors.accent,
        );
    } else if hovered {
        painter.rect_filled(
            rect.shrink2(vec2(4.0, 1.0)),
            6.0,
            mix(colors.surface, colors.text, 0.06),
        );
    }
    // Indent guides.
    let guide = mix(colors.surface, colors.text_muted, 0.22);
    for d in 0..row.depth {
        let x = rect.left() + 12.0 + d as f32 * 14.0 + 6.5;
        painter.line_segment(
            [egui::pos2(x, rect.top()), egui::pos2(x, rect.bottom())],
            Stroke::new(1.0, guide),
        );
    }
    if row.cursor {
        painter.rect_stroke(
            rect.shrink2(vec2(4.0, 1.0)),
            6.0,
            Stroke::new(1.0, colors.accent),
            egui::StrokeKind::Inside,
        );
    }
    let mid = rect.center().y;
    let muted = if hovered {
        colors.text
    } else {
        colors.text_muted
    };
    let icon_x = x0 + 16.0;
    let git_color = row.git.map(|(c, _)| crate::git::change_color(c, colors));
    let name_color = match (git_color, row.git) {
        (Some(c), Some((_, false))) => mix(c, colors.text, if row.selected { 0.25 } else { 0.1 }),
        _ if row.selected => colors.text,
        _ => mix(colors.text, colors.text_muted, 0.25),
    };
    let name_color = if row.cut {
        name_color.gamma_multiply(0.45)
    } else if row.away.is_some() {
        colors.text_muted
    } else {
        name_color
    };
    // Its icon fades, and its name can still be read.
    let faded = |color: Color32| match row.away {
        Some(_) => color.gamma_multiply(0.45),
        None => color,
    };
    // The mark of Git, on the right: a letter, or a dot for a folder.
    let mark_width = match (row.git, git_color) {
        _ if row.away.is_some() => {
            painter.text(
                egui::pos2(rect.right() - 14.0, mid),
                Align2::CENTER_CENTER,
                icons::CLOUD,
                icon(12.0),
                colors.text_muted,
            );
            22.0
        }
        (Some((change, false)), Some(c)) => {
            painter.text(
                egui::pos2(rect.right() - 14.0, mid),
                Align2::CENTER_CENTER,
                change.letter(),
                egui::FontId::monospace(11.0),
                c,
            );
            22.0
        }
        (Some((_, true)), Some(c)) => {
            painter.circle_filled(
                egui::pos2(rect.right() - 14.0, mid),
                3.0,
                c.gamma_multiply(0.8),
            );
            22.0
        }
        _ => 0.0,
    };
    let font = egui::FontId::proportional(13.0);
    let mut name_x = icon_x + 22.0;
    match &row.kind {
        RowKind::Folder { open } => {
            chevron(painter, egui::pos2(x0 + 6.5, mid), *open, muted);
            // A folder: a tab and a body.
            let body =
                egui::Rect::from_center_size(egui::pos2(icon_x + 8.0, mid + 1.0), vec2(15.0, 10.5));
            let tint = faded(if *open {
                colors.accent
            } else {
                mix(colors.accent, colors.text_muted, 0.45)
            });
            painter.rect_filled(
                egui::Rect::from_min_size(body.left_top() + vec2(0.0, -2.5), vec2(6.5, 4.0)),
                1.5,
                tint,
            );
            painter.rect_filled(
                body,
                2.5,
                if *open {
                    mix(tint, colors.surface, 0.25)
                } else {
                    tint
                },
            );
        }
        RowKind::File { language, nested } => {
            if let Some((open, _)) = nested {
                chevron(painter, egui::pos2(x0 + 6.5, mid), *open, muted);
            }
            let tint = faded(language_color(*language, colors));
            let chip =
                egui::Rect::from_center_size(egui::pos2(icon_x + 8.0, mid), vec2(17.0, 13.0));
            painter.rect_filled(chip, 3.5, tint.gamma_multiply(0.16));
            painter.text(
                chip.center() + vec2(0.0, 0.5),
                Align2::CENTER_CENTER,
                badge(*language),
                egui::FontId::monospace(8.0),
                tint,
            );
        }
    }
    let galley = painter.layout_no_wrap(row.name.to_owned(), font, name_color);
    let max = rect.right() - 8.0 - mark_width - name_x;
    painter
        .with_clip_rect(rect.intersect(egui::Rect::from_min_max(
            egui::pos2(name_x, rect.top()),
            egui::pos2(rect.right() - 6.0 - mark_width, rect.bottom()),
        )))
        .galley(
            egui::pos2(name_x, mid - galley.size().y / 2.0),
            galley.clone(),
            name_color,
        );
    name_x += galley.size().x.min(max);
    if let RowKind::File {
        nested: Some((false, count)),
        ..
    } = row.kind
    {
        let text = format!("+{count}");
        let g = painter.layout_no_wrap(text, egui::FontId::proportional(10.5), colors.text_muted);
        let pill = egui::Rect::from_min_size(
            egui::pos2(name_x + 6.0, mid - 7.5),
            vec2(g.size().x + 10.0, 15.0),
        );
        if pill.right() < rect.right() - 4.0 {
            painter.rect_filled(pill, 7.5, mix(colors.surface, colors.text_muted, 0.14));
            painter.galley(pill.center() - g.size() / 2.0, g, colors.text_muted);
        }
    }
    (
        r.on_hover_cursor(egui::CursorIcon::PointingHand),
        on_chevron,
    )
}
