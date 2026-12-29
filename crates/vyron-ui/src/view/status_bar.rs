//! The status bar.

use super::*;
use crate::word_count::Stats;

/// A ring that fills as the time of work goes toward the next break.
pub(super) fn work_ring(ui: &mut Ui, done: f32, colors: &Palette) -> egui::Response {
    let (rect, r) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::click());
    let painter = ui.painter();
    let center = rect.center();
    let radius = 5.5;
    painter.circle_stroke(
        center,
        radius,
        Stroke::new(2.0, mix(colors.base, colors.text_muted, 0.35)),
    );
    let done = done.clamp(0.0, 1.0);
    if done > 0.0 {
        let tint = if done >= 1.0 {
            colors.warning
        } else {
            mix(colors.success, colors.warning, (done - 0.6).max(0.0) / 0.4)
        };
        let steps = (48.0 * done).ceil().max(2.0) as usize;
        let points: Vec<egui::Pos2> = (0..=steps)
            .map(|i| {
                let a = -std::f32::consts::FRAC_PI_2
                    + std::f32::consts::TAU * done * i as f32 / steps as f32;
                center + vec2(a.cos(), a.sin()) * radius
            })
            .collect();
        painter.add(egui::Shape::line(points, Stroke::new(2.0, tint)));
    }
    r
}

/// Where the width of the right of the status bar is kept between frames.
pub(crate) fn status_right_id() -> egui::Id {
    egui::Id::unique("vyron-status-right")
}

/// The width a text of the bar takes.
fn text_width(ui: &Ui, text: &str) -> f32 {
    let font = egui::FontId::proportional(11.5);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font, Color32::PLACEHOLDER);
    galley.size().x
}

/// A button of the left of the bar: `whole` when it fits in `room`, else
/// `short`, which says the same to a screen reader.
pub(crate) fn fitted(
    ui: &mut Ui,
    room: f32,
    short: &str,
    whole: &str,
    color: Color32,
) -> egui::Response {
    let shown = if text_width(ui, whole) <= room {
        whole
    } else {
        short
    };
    let text = RichText::new(shown).size(11.5).color(color);
    let r = ui.add(Button::new(text).frame(false));
    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, whole));
    r
}

/// What the right of the bar can do without, the first to go first. Where
/// the cursor is, what is selected and a file that cannot be written stay.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Spare {
    Words,
    Indent,
    Ending,
    Encoding,
    Minutes,
    Language,
    Assistant,
    Locale,
}

/// What the left keeps in any case, in a bar of this width.
fn kept_for_left(bar: f32) -> f32 {
    (bar * 0.35).min(260.0)
}

/// What a click on the right of the bar asks for, done once it is drawn.
#[derive(Default)]
struct Asked {
    open_editor_settings: bool,
    toggle_read_only: bool,
    open_mode: Option<Mode>,
    open_ai_settings: bool,
    chosen_locale: Option<Locale>,
}

pub(super) fn status_bar(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    let mut asked = Asked::default();
    egui::Panel::bottom("vyron-status")
        .exact_size(28.0)
        .resizable(false)
        .frame(Frame::new().inner_margin(Margin {
            left: 14,
            right: 14,
            top: 0,
            bottom: 2,
        }))
        .show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 16.0;
                let small = |s: String, c: Color32| RichText::new(s).size(11.5).color(c);
                let folder = wb.project_name();
                let whole = ui.available_width();
                // The left keeps out of the right of the bar (as wide as at
                // the last frame): long names stop with an ellipsis, and the
                // least useful items give way in a small window.
                let right = ui
                    .data(|d| d.get_temp::<f32>(status_right_id()))
                    .unwrap_or(420.0);
                let recording = wb.navigation.macros.is_recording();
                let nvim = wb.neovim_running() && wb.app.nvim.view.is_some();
                // What must still be told further on, at least by its icon.
                let mut later = 0.0;
                for (shown, width) in [
                    (wb.app.restricted, 30.0),
                    (nvim, 70.0),
                    (recording, 30.0),
                    (wb.message.is_some(), 80.0),
                ] {
                    later += if shown { width } else { 0.0 };
                }
                let room = |ui: &Ui, later: f32| ui.available_width() - right - 24.0 - later;
                let height = ui.available_height();
                ui.allocate_ui(
                    egui::vec2((room(ui, later) * 0.45).max(24.0), height),
                    |ui| {
                        ui.add(
                            egui::Label::new(small(
                                format!(
                                    "{}  {}",
                                    icons::FOLDER,
                                    folder.as_deref().unwrap_or(vyron_core::NAME)
                                ),
                                mix(colors.text_muted, colors.text, 0.35),
                            ))
                            .truncate(),
                        )
                    },
                );
                if wb.is_ssh() {
                    later -= 30.0;
                    super::ssh::chip(wb, ui, t, colors, room(ui, later));
                } else if wb.app.restricted {
                    later -= 30.0;
                    let text = format!("{}  {}", icons::SHIELD, t.trust_status);
                    let free = room(ui, later);
                    let r = fitted(ui, free, icons::SHIELD, &text, colors.warning)
                        .on_hover_text(wb.trust_reason());
                    if r.clicked() {
                        wb.queue.push(CommandId::ShowExplorer);
                    }
                }
                if wb.neovim_running()
                    && let Some(view) = &wb.app.nvim.view
                {
                    // The mode of Neovim, and its version.
                    let mode = view.nvim.screen().current_mode().name;
                    let shown = mode.split('_').next().unwrap_or_default().to_uppercase();
                    let version = view.nvim.version().unwrap_or("…");
                    later -= 70.0;
                    let text = format!("NVIM {version}  {shown}");
                    let r = fitted(ui, room(ui, later), &shown, &text, colors.success)
                        .on_hover_text(t.command(CommandId::ToggleNeovim));
                    if r.clicked() {
                        wb.queue.push(CommandId::ToggleNeovim);
                    }
                }
                match wb.git.state.branch_label() {
                    // The name of an online project says its branch: what
                    // is not published yet is worth more.
                    None if wb.is_ssh() => {}
                    _ if wb.is_online() => {
                        crate::view::online::status(wb, ui, t, colors, room(ui, later))
                    }
                    Some(branch) => {
                        let changes = wb.git.state.status.as_ref().map_or(0, |s| s.files.len());
                        let text = if changes > 0 {
                            format!("{}  {branch}  ●{changes}", icons::BRANCH)
                        } else {
                            format!("{}  {branch}", icons::BRANCH)
                        };
                        if room(ui, later) > 40.0 {
                            let r = ui
                                .allocate_ui(egui::vec2(room(ui, later) * 0.6, height), |ui| {
                                    ui.add(
                                        Button::new(small(text, colors.text_muted))
                                            .frame(false)
                                            .truncate(),
                                    )
                                })
                                .inner
                                .on_hover_text(t.git_status_help);
                            if r.clicked() {
                                wb.queue.push(CommandId::GitSwitchBranch);
                            }
                        }
                    }
                    // There is one, where Git does not run yet: the banner
                    // of the explorer is where to trust it.
                    None if wb.git.state.held.is_some() => {
                        let free = room(ui, later);
                        if free > 16.0 {
                            let text = format!("{}  {}", icons::BRANCH, t.git_waits);
                            let r = fitted(ui, free, icons::BRANCH, &text, colors.text_muted)
                                .on_hover_text(wb.git_no_repo(t.git_not_repo_help));
                            if r.clicked() {
                                wb.queue.push(if wb.app.restricted {
                                    CommandId::ShowExplorer
                                } else {
                                    // It says which folder to open.
                                    CommandId::ShowGit
                                });
                            }
                        }
                    }
                    None if room(ui, later) > 40.0 => {
                        ui.allocate_ui(egui::vec2(room(ui, later) * 0.6, height), |ui| {
                            ui.add(
                                egui::Label::new(small(
                                    format!("{}  {}", icons::BRANCH, t.no_branch),
                                    colors.text_muted,
                                ))
                                .truncate(),
                            )
                        })
                        .inner
                        .on_hover_text(wb.git_no_repo(t.git_not_repo_help));
                    }
                    None => {}
                }
                let (errors, warnings) = wb.language.lsp.counts();
                let warnings = warnings + wb.config.problems.len();
                let color = if errors > 0 {
                    colors.error
                } else if warnings > 0 {
                    colors.warning
                } else {
                    colors.text_muted
                };
                if room(ui, later) > 70.0 {
                    let r = ui
                        .add(
                            Button::new(small(
                                format!(
                                    "{}  {errors}  {}  {warnings}",
                                    icons::ERROR,
                                    icons::WARNING
                                ),
                                color,
                            ))
                            .frame(false),
                        )
                        .on_hover_text(t.lsp_counts_help);
                    let label = fill(t.lsp_counts, &[&errors, &warnings]);
                    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, &label));
                    if r.clicked() {
                        crate::lsp::show_problems(wb);
                    }
                }
                if room(ui, later) > 16.0 {
                    others(wb, ui, t, colors, room(ui, later));
                }
                if room(ui, later) > 16.0 {
                    container(wb, ui, t, colors, room(ui, later));
                }
                // Its programs are not those one steps through.
                if wb.is_release() && room(ui, later) > 60.0 {
                    let text = small("Release".to_owned(), colors.accent);
                    let r = ui.add(Button::new(text).frame(false));
                    if r.on_hover_text(t.kit_release).clicked() {
                        wb.queue.push(CommandId::ShowProjectTools);
                    }
                }
                // A newer version first: it is what matters most here.
                if room(ui, later) > 120.0 {
                    crate::updates::status_item(wb, ui, t, colors);
                }
                if room(ui, later) > 16.0 {
                    crate::lsp::status_item(wb, ui, t, colors, room(ui, later));
                }
                if room(ui, later) > 16.0 {
                    crate::live::status_item(wb, ui, t, colors, room(ui, later));
                }
                if wb.config.settings.layout.frame_times
                    && let Some(s) = wb.app.frames.last
                {
                    let ms = |v: f32| crate::ai::decimal(f64::from(v), 1, t);
                    let text = fill(t.frame_times, &[&s.frames, &ms(s.p50), &ms(s.p95)]);
                    if text_width(ui, &text) <= room(ui, later) {
                        ui.label(small(text, colors.text_muted))
                            .on_hover_text(t.frame_times_help);
                    }
                }
                if recording {
                    later -= 30.0;
                    let text = format!("●  {}", t.macro_status);
                    let r =
                        fitted(ui, room(ui, later), "●", &text, colors.error).on_hover_text(fill(
                            t.macro_recording,
                            &[&wb
                                .config
                                .keymap
                                .label(CommandId::ToggleMacroRecording)
                                .unwrap_or_default()],
                        ));
                    if r.clicked() {
                        wb.queue.push(CommandId::ToggleMacroRecording);
                    }
                }
                let working = crate::extensions::working(wb, ui.ctx(), t);
                let own = wb.own_running();
                let mut stops = false;
                match &wb.message {
                    // A click stops it.
                    _ if own.is_some() => {
                        let text = format!("{}  {}", icons::STOP, own.unwrap_or_default());
                        let free = room(ui, later);
                        let said = fitted(ui, free, icons::STOP, &text, colors.text);
                        stops = said.on_hover_text(t.own_stop_help).clicked();
                    }
                    // What is being done now, rather than what was said.
                    _ if working.is_some() => {
                        if let Some(text) = working {
                            let free = room(ui, later).max(24.0);
                            ui.allocate_ui(egui::vec2(free, height), |ui| {
                                ui.add(egui::Label::new(small(text, colors.text)).truncate())
                            });
                        }
                    }
                    Some(m) => {
                        let (icon, color) = level_look(m.level, colors);
                        ui.label(small(icon.to_owned(), color));
                        ui.add_space(-12.0);
                        // One line in the bar: the rest of a long message
                        // (git's, a compiler's) on hover, and in the output.
                        // It stops before the right of the bar (as wide as at
                        // the last frame) with an ellipsis.
                        let mut lines = m.text.lines().map(str::trim).filter(|l| !l.is_empty());
                        let first = lines.next().unwrap_or_default();
                        let text = match lines.next() {
                            Some(_) => format!("{first} …"),
                            None => first.to_owned(),
                        };
                        let r = ui
                            .allocate_ui(egui::vec2(room(ui, 0.0).max(24.0), height), |ui| {
                                ui.add(egui::Label::new(small(text, color)).truncate())
                            })
                            .inner;
                        if r.hovered() {
                            r.on_hover_text(m.text.trim());
                        }
                    }
                    None => {
                        // Left out when the right of the bar needs the room.
                        if room(ui, later) > 60.0 {
                            ui.label(small(t.ready.to_owned(), colors.text_muted));
                        }
                        if let Some(keys) = wb.config.keymap.label(CommandId::ShowGuide)
                            && room(ui, later) > 90.0
                        {
                            let hint = fill(t.guide_help_hint, &[&keys]);
                            let r = ui
                                .add(
                                    Button::new(small(
                                        format!("{}  {hint}", icons::QUESTION),
                                        mix(colors.text_muted, colors.base, 0.25),
                                    ))
                                    .frame(false),
                                )
                                .on_hover_text(t.command(CommandId::ShowGuide));
                            if r.clicked() {
                                wb.queue.push(CommandId::ShowGuide);
                            }
                        }
                    }
                }
                if stops {
                    wb.stop_own();
                }
                let right = ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    status_right(wb, ui, t, colors, whole, &mut asked);
                });
                let width = right.response.rect.width();
                ui.data_mut(|d| d.insert_temp(status_right_id(), width));
            });
        });
    if asked.toggle_read_only {
        wb.run(CommandId::ToggleReadOnly);
    }
    if asked.open_editor_settings {
        wb.config.preferences = Some(Preferences::new(&wb.config.user).on(Category::Editor));
    }
    if let Some(mode) = asked.open_mode {
        wb.open_palette(mode);
    }
    if asked.open_ai_settings {
        open_assistant_settings(wb);
    }
    if let Some(l) = asked.chosen_locale {
        wb.change_settings(|s| s.appearance.locale = Some(l));
    }
}

/// Who else is on the project now, when it is shared: a click shows them.
fn others(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette, room: f32) {
    let names: Vec<&str> = wb.understand.team.others().map(|one| &*one.name).collect();
    let first = match names[..] {
        [] => return,
        [one] => one.to_owned(),
        [one, ..] => format!("{one} +{}", names.len() - 1),
    };
    let help = format!("{}\n{}", fill(t.eq_here, &[&names.len()]), names.join(", "));
    let icon = icons::PEOPLE;
    let r = fitted(ui, room, icon, &format!("{icon}  {first}"), colors.success);
    if r.on_hover_text(help).clicked() {
        wb.queue.push(CommandId::ShowTeam);
    }
}

/// The development container the project describes: a click shows it.
fn container(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette, room: f32) {
    let Some(root) = wb.open_root() else {
        return;
    };
    let joined = wb.running.rooms.of(&root);
    if joined.is_none() && !wb.understand.dev_container.describes(&root) {
        return;
    }
    let icon = icons::CONTAINER;
    let (text, color) = match &joined {
        Some(joined) => (format!("{icon}  {}", joined.name), colors.success),
        None => (format!("{icon}  {}", t.cn_chip), colors.text_muted),
    };
    let r = fitted(ui, room, icon, &text, color).on_hover_text(t.cn_title);
    if r.clicked() {
        wb.queue.push(CommandId::ShowDevContainer);
    }
}

/// The right of the bar: the open file, the language, the model, the time.
fn status_right(
    wb: &mut Workbench,
    ui: &mut Ui,
    t: &'static Strings,
    colors: &Palette,
    bar: f32,
    asked: &mut Asked,
) {
    let words = wb.word_stats();
    ui.spacing_mut().item_spacing.x = 16.0;
    let small = |s: String| RichText::new(s).size(11.5).color(colors.text_muted);
    let comfort = &wb.config.settings.comfort;
    let minutes = wb.layout.comfort.minutes(wb.now);
    let every = comfort.break_every;
    let spent = format!("{minutes} {}", t.minutes);
    // Who answers in the assistant: the agent chosen, which asks nothing of
    // the provider, or the provider.
    let agent = wb.external_panel();
    let answers = agent.as_deref().map_or_else(
        || {
            let entry = vyron_ai::find(&wb.config.settings.ai.provider);
            crate::ai::provider_name(entry, t).to_owned()
        },
        shortened,
    );
    let answers = format!("{}  {answers}", icons::SPARKLE);
    let current = wb.config.settings.locale();
    let locale = match current {
        Locale::Fr => "FR",
        Locale::En => "EN",
        Locale::Es => "ES",
    };
    let locale = format!("{}  {locale}", icons::GLOBE);
    let eyes = wb.layout.comfort.eye_until.map(|until| {
        let left = (until - wb.now).max(0.0).ceil() as u32;
        format!("{}  {} · {left}", icons::EYE, t.eye_rest)
    });
    let doc = wb.active_document().map(|doc| Shown::of(doc, words, t));

    // What there is no room for gives way: it is measured before anything is
    // drawn, for the two sides not to be over each other.
    let gap = 16.0;
    let padding = 2.0 * ui.spacing().button_padding.x;
    let mut spare = vec![
        (Spare::Minutes, text_width(ui, &spent) + 6.0),
        (Spare::Assistant, text_width(ui, &answers) + padding + gap),
        (Spare::Locale, text_width(ui, &locale) + padding + gap),
    ];
    let mut width = 14.0 + eyes.as_ref().map_or(0.0, |s| text_width(ui, s) + gap);
    if let Some(doc) = &doc {
        for (part, text) in [
            (Spare::Language, &doc.language),
            (Spare::Ending, &doc.ending),
            (Spare::Encoding, &doc.encoding),
            (Spare::Indent, &doc.indent),
        ] {
            spare.push((part, text_width(ui, text) + gap));
        }
        if let Some((text, _)) = &doc.words {
            spare.push((Spare::Words, text_width(ui, text) + gap));
        }
        for text in doc.always() {
            width += text_width(ui, text) + gap;
        }
    }
    width += spare.iter().map(|(_, w)| w).sum::<f32>();
    let most = bar - kept_for_left(bar);
    for part in [
        Spare::Words,
        Spare::Indent,
        Spare::Ending,
        Spare::Encoding,
        Spare::Minutes,
        Spare::Language,
        Spare::Assistant,
        Spare::Locale,
    ] {
        if width <= most {
            break;
        }
        if let Some(i) = spare.iter().position(|(p, _)| *p == part) {
            width -= spare.swap_remove(i).1;
        }
    }
    let fits = |part: Spare| spare.iter().any(|(p, _)| *p == part);

    // The time of work, and the rest for the eyes.
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let hint = format!(
            "{}\n{}",
            fill(t.session_time, &[&minutes]),
            t.command(CommandId::TakeBreak)
        );
        let text = fits(Spare::Minutes).then(|| {
            ui.add(egui::Label::new(small(spent)).sense(Sense::click()))
                .on_hover_text(&hint)
        });
        let done = if every > 0 {
            minutes as f32 / every as f32
        } else {
            0.0
        };
        let ring = work_ring(ui, done, colors).on_hover_text(&hint);
        ring.widget_info(|| {
            WidgetInfo::labeled(Role::Button, true, t.command(CommandId::TakeBreak))
        });
        if text.is_some_and(|r| r.clicked()) || ring.clicked() {
            wb.queue.push(CommandId::TakeBreak);
        }
    });
    // Who answers, and the language: one click to change either.
    if fits(Spare::Assistant) {
        let hint = match &agent {
            Some(name) => format!("{name}\n{}", t.wl_agent_hint),
            None => t.wl_ai_hint.to_owned(),
        };
        let r = ui
            .add(Button::new(small(answers)).frame(false))
            .on_hover_text(hint);
        if r.clicked() {
            asked.open_ai_settings = true;
        }
    }
    if fits(Spare::Locale) {
        ui.menu_button(small(locale), |ui| {
            for l in Locale::ALL {
                if ui.selectable_label(l == current, l.native_name()).clicked() {
                    asked.chosen_locale = Some(l);
                    ui.close();
                }
            }
        })
        .response
        .on_hover_text(t.interface_language);
    }
    if let Some(eyes) = eyes {
        ui.label(RichText::new(eyes).size(11.5).color(colors.accent));
    }
    let Some(shown) = doc else { return };
    let Some(doc) = wb.active_document() else {
        return;
    };
    if fits(Spare::Language) {
        let language = RichText::new(shown.language)
            .size(11.5)
            .color(language_color(doc.language, colors));
        let r = ui.label(language);
        let name = doc.language.name();
        r.widget_info(|| WidgetInfo::labeled(Role::Label, true, name));
    }
    if let Some(text) = &shown.read_only {
        let r = ui
            .add(
                egui::Label::new(RichText::new(text).size(11.5).color(colors.warning))
                    .sense(Sense::click()),
            )
            .on_hover_text(t.read_only_tip)
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        r.widget_info(|| WidgetInfo::labeled(Role::Button, true, t.read_only_badge));
        asked.toggle_read_only = r.clicked();
    }
    if fits(Spare::Ending) {
        let r = ui
            .add(egui::Label::new(small(shown.ending.clone())).sense(Sense::click()))
            .on_hover_text(t.eol_tip)
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        r.widget_info(|| WidgetInfo::labeled(Role::Label, true, &shown.ending));
        if r.clicked() {
            asked.open_mode = Some(crate::palette::Mode::LineEnding);
        }
    }
    if fits(Spare::Encoding) {
        let r = ui
            .add(egui::Label::new(small(shown.encoding.clone())).sense(Sense::click()))
            .on_hover_text(t.enc_tip)
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        r.widget_info(|| WidgetInfo::labeled(Role::Label, true, &shown.encoding));
        if r.clicked() {
            asked.open_mode = Some(crate::palette::Mode::EncodingAction);
        }
    }
    if fits(Spare::Indent) {
        let r = ui
            .add(egui::Label::new(small(shown.indent)).sense(Sense::click()))
            .on_hover_text(if doc.indent_from_editorconfig {
                t.indent_editorconfig
            } else {
                t.tab_size
            })
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if r.clicked() {
            asked.open_editor_settings = true;
        }
    }
    if let Some((text, tip)) = shown.words.filter(|_| fits(Spare::Words)) {
        let r = ui.label(small(text.clone())).on_hover_text(tip);
        r.widget_info(|| WidgetInfo::labeled(Role::Label, true, &text));
    }
    if let Some(selected) = shown.selected {
        ui.label(small(selected));
    }
    if let Some(carets) = shown.carets {
        ui.label(small(carets)).on_hover_text(t.carets_mouse_help);
    }
    ui.label(small(shown.place));
}

/// The start of a name the person chose, for the bar: whole in the hint.
fn shortened(name: &str) -> String {
    const MOST: usize = 24;
    match name.chars().count() {
        n if n > MOST => name.chars().take(MOST - 1).collect::<String>() + "…",
        _ => name.to_owned(),
    }
}

/// What the bar says of the open file.
struct Shown {
    language: String,
    read_only: Option<String>,
    ending: String,
    encoding: String,
    indent: String,
    /// The count of words, and all it counts.
    words: Option<(String, String)>,
    selected: Option<String>,
    carets: Option<String>,
    place: String,
}

impl Shown {
    fn of(
        doc: &crate::document::Document,
        words: Option<(Stats, Option<Stats>)>,
        t: &Strings,
    ) -> Self {
        let indent = doc.buffer.indent;
        let words = words.map(|(whole, picked)| {
            let text = match &picked {
                Some(p) => fill(t.wc_some_words, &[&p.words, &whole.words]),
                None if whole.words == 1 => t.wc_one_word.to_owned(),
                None => fill(t.wc_words, &[&whole.words]),
            };
            let s = picked.unwrap_or(whole);
            let tip = fill(
                t.wc_tip,
                &[
                    &s.words,
                    &s.chars,
                    &s.chars_no_spaces,
                    &s.lines,
                    &s.paragraphs,
                    &s.reading_minutes(),
                ],
            );
            (text, tip)
        });
        let selected = doc.buffer.selection().range().len();
        let carets = doc.buffer.caret_count();
        let (line, col) = doc.buffer.caret_position();
        Self {
            language: format!("● {}", doc.language.name()),
            read_only: doc
                .buffer
                .is_read_only()
                .then(|| format!("{}  {}", icons::LOCK, t.read_only_badge)),
            ending: doc.line_ending.to_string(),
            encoding: doc.encoding.to_string(),
            indent: if indent.insert_spaces {
                fill(t.spaces, &[&indent.tab_size])
            } else {
                fill(t.tab_size_status, &[&indent.tab_size])
            },
            words,
            selected: (selected > 0).then(|| fill(t.selected, &[&selected])),
            carets: (carets > 1).then(|| fill(t.carets, &[&carets])),
            place: fill(t.line_col, &[&(line + 1), &(col + 1)]),
        }
    }

    /// What is shown in a window of any width.
    fn always(&self) -> impl Iterator<Item = &String> {
        let some = [&self.read_only, &self.selected, &self.carets];
        some.into_iter().flatten().chain([&self.place])
    }
}

/// The icon and the colour of a message.
fn level_look(level: Level, colors: &Palette) -> (&'static str, Color32) {
    match level {
        Level::Error => (icons::ERROR, colors.error),
        Level::Warn => (icons::WARNING, colors.warning),
        _ => (icons::INFO, colors.text),
    }
}

/// A warning or an error, over the window of a tool that hides the status
/// bar: a button that refuses must say why where the person looks.
pub(super) fn message_over_window(wb: &Workbench, ctx: &egui::Context, colors: &Palette) {
    let Some(m) = &wb.message else { return };
    if !matches!(m.level, Level::Error | Level::Warn) || !vyron_panel::modal::is_shown(ctx) {
        return;
    }
    let (icon, color) = level_look(m.level, colors);
    let width = (ctx.content_rect().width() - 80.0).clamp(120.0, 640.0);
    egui::Area::new(Id::unique("vyron-message-over"))
        .order(egui::Order::Tooltip)
        .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -24.0))
        .interactable(false)
        .show(ctx, |ui| {
            Frame::new()
                .fill(mix(colors.surface, color, 0.12))
                .stroke(Stroke::new(1.0, color))
                .corner_radius(10)
                .shadow(ui.visuals().popup_shadow)
                .inner_margin(Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.set_max_width(width);
                    ui.horizontal_top(|ui| {
                        ui.label(RichText::new(icon).size(14.0).color(color));
                        // The start of a long one: all of it is in the output.
                        let mut job = egui::text::LayoutJob::simple(
                            m.text.trim().to_owned(),
                            egui::FontId::proportional(13.0),
                            colors.text,
                            ui.available_width(),
                        );
                        job.wrap.max_rows = 6;
                        ui.label(job);
                    });
                });
        });
}
