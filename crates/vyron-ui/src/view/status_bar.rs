//! The status bar.

use super::*;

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
                // The left keeps out of the right of the bar (as wide as at
                // the last frame): long names stop with an ellipsis, and the
                // least useful items give way in a small window.
                let right = ui
                    .data(|d| d.get_temp::<f32>(status_right_id()))
                    .unwrap_or(420.0);
                let room = |ui: &Ui| ui.available_width() - right - 24.0;
                let height = ui.available_height();
                ui.allocate_ui(egui::vec2((room(ui) * 0.45).max(24.0), height), |ui| {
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
                });
                if wb.app.restricted {
                    let r = ui
                        .add(
                            Button::new(small(
                                format!("{}  {}", icons::SHIELD, t.trust_status),
                                colors.warning,
                            ))
                            .frame(false),
                        )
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
                    let r = ui
                        .add(
                            Button::new(small(format!("NVIM {version}  {shown}"), colors.success))
                                .frame(false),
                        )
                        .on_hover_text(t.command(CommandId::ToggleNeovim));
                    if r.clicked() {
                        wb.queue.push(CommandId::ToggleNeovim);
                    }
                }
                match wb.git.state.branch_label() {
                    // The name of an online project says its branch: what
                    // is not published yet is worth more.
                    _ if wb.is_online() => crate::view::online::status(wb, ui, t, colors, room(ui)),
                    Some(branch) => {
                        let changes = wb.git.state.status.as_ref().map_or(0, |s| s.files.len());
                        let text = if changes > 0 {
                            format!("{}  {branch}  ●{changes}", icons::BRANCH)
                        } else {
                            format!("{}  {branch}", icons::BRANCH)
                        };
                        if room(ui) > 40.0 {
                            let r = ui
                                .allocate_ui(egui::vec2(room(ui) * 0.6, height), |ui| {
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
                    None if room(ui) > 40.0 => {
                        ui.allocate_ui(egui::vec2(room(ui) * 0.6, height), |ui| {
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
                if room(ui) > 70.0 {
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
                // A newer version first: it is what matters most here.
                if room(ui) > 120.0 {
                    crate::updates::status_item(wb, ui, t, colors);
                }
                crate::lsp::status_item(wb, ui, t, colors);
                crate::live::status_item(wb, ui, t, colors);
                if wb.config.settings.layout.frame_times
                    && let Some(s) = wb.app.frames.last
                {
                    let ms = |v: f32| crate::ai::decimal(f64::from(v), 1, t);
                    ui.label(small(
                        fill(t.frame_times, &[&s.frames, &ms(s.p50), &ms(s.p95)]),
                        colors.text_muted,
                    ))
                    .on_hover_text(t.frame_times_help);
                }
                if wb.navigation.macros.is_recording() {
                    let r = ui
                        .add(
                            Button::new(small(format!("●  {}", t.macro_status), colors.error))
                                .frame(false),
                        )
                        .on_hover_text(fill(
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
                match &wb.message {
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
                            .allocate_ui(egui::vec2(room(ui).max(40.0), height), |ui| {
                                ui.add(egui::Label::new(small(text, color)).truncate())
                            })
                            .inner;
                        if r.hovered() {
                            r.on_hover_text(m.text.trim());
                        }
                    }
                    None => {
                        // Left out when the right of the bar needs the room.
                        if room(ui) > 60.0 {
                            ui.label(small(t.ready.to_owned(), colors.text_muted));
                        }
                        if let Some(keys) = wb.config.keymap.label(CommandId::ShowGuide)
                            && room(ui) > 90.0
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
                let right = ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    status_right(wb, ui, t, colors, &mut asked);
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

/// The right of the bar: the open file, the language, the model, the time.
fn status_right(
    wb: &mut Workbench,
    ui: &mut Ui,
    t: &'static Strings,
    colors: &Palette,
    asked: &mut Asked,
) {
    let words = wb.word_stats();
    ui.spacing_mut().item_spacing.x = 16.0;
    let small = |s: String| RichText::new(s).size(11.5).color(colors.text_muted);
    // The time of work, and the rest for the eyes.
    let comfort = &wb.config.settings.comfort;
    let minutes = wb.layout.comfort.minutes(wb.now);
    let every = comfort.break_every;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let hint = format!(
            "{}\n{}",
            fill(t.session_time, &[&minutes]),
            t.command(CommandId::TakeBreak)
        );
        let text = ui
            .add(egui::Label::new(small(format!("{minutes} {}", t.minutes))).sense(Sense::click()))
            .on_hover_text(&hint);
        let done = if every > 0 {
            minutes as f32 / every as f32
        } else {
            0.0
        };
        let ring = work_ring(ui, done, colors).on_hover_text(&hint);
        ring.widget_info(|| {
            WidgetInfo::labeled(Role::Button, true, t.command(CommandId::TakeBreak))
        });
        if text.clicked() || ring.clicked() {
            wb.queue.push(CommandId::TakeBreak);
        }
    });
    // The model that helps, and the language: one click to
    // change either.
    let entry = vyron_ai::find(&wb.config.settings.ai.provider);
    let r = ui
        .add(
            Button::new(small(format!(
                "{}  {}",
                icons::SPARKLE,
                crate::ai::provider_name(entry, t)
            )))
            .frame(false),
        )
        .on_hover_text(t.wl_ai_hint);
    if r.clicked() {
        asked.open_ai_settings = true;
    }
    let current = wb.config.settings.locale();
    ui.menu_button(
        small(format!(
            "{}  {}",
            icons::GLOBE,
            match current {
                Locale::Fr => "FR",
                Locale::En => "EN",
                Locale::Es => "ES",
            }
        )),
        |ui| {
            for l in Locale::ALL {
                if ui.selectable_label(l == current, l.native_name()).clicked() {
                    asked.chosen_locale = Some(l);
                    ui.close();
                }
            }
        },
    )
    .response
    .on_hover_text(t.interface_language);
    if let Some(until) = wb.layout.comfort.eye_until {
        let left = (until - wb.now).max(0.0).ceil() as u32;
        ui.label(
            RichText::new(format!("{}  {} · {left}", icons::EYE, t.eye_rest))
                .size(11.5)
                .color(colors.accent),
        );
    }
    let Some(doc) = wb.active_document() else {
        return;
    };
    let language = RichText::new(format!("● {}", doc.language.name()))
        .size(11.5)
        .color(language_color(doc.language, colors));
    let r = ui.label(language);
    let name = doc.language.name();
    r.widget_info(|| WidgetInfo::labeled(Role::Label, true, name));
    if doc.buffer.is_read_only() {
        let text = format!("{}  {}", icons::LOCK, t.read_only_badge);
        let r = ui
            .add(
                egui::Label::new(RichText::new(&text).size(11.5).color(colors.warning))
                    .sense(Sense::click()),
            )
            .on_hover_text(t.read_only_tip)
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        r.widget_info(|| WidgetInfo::labeled(Role::Button, true, t.read_only_badge));
        asked.toggle_read_only = r.clicked();
    }
    let eol = doc.line_ending.to_string();
    let r = ui
        .add(egui::Label::new(small(eol.clone())).sense(Sense::click()))
        .on_hover_text(t.eol_tip)
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    r.widget_info(|| WidgetInfo::labeled(Role::Label, true, &eol));
    if r.clicked() {
        asked.open_mode = Some(crate::palette::Mode::LineEnding);
    }
    let encoding = doc.encoding.to_string();
    let r = ui
        .add(egui::Label::new(small(encoding.clone())).sense(Sense::click()))
        .on_hover_text(t.enc_tip)
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    r.widget_info(|| WidgetInfo::labeled(Role::Label, true, &encoding));
    if r.clicked() {
        asked.open_mode = Some(crate::palette::Mode::EncodingAction);
    }
    let indent = doc.buffer.indent;
    let indent = if indent.insert_spaces {
        fill(t.spaces, &[&indent.tab_size])
    } else {
        fill(t.tab_size_status, &[&indent.tab_size])
    };
    let r = ui
        .add(egui::Label::new(small(indent)).sense(Sense::click()))
        .on_hover_text(if doc.indent_from_editorconfig {
            t.indent_editorconfig
        } else {
            t.tab_size
        })
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if r.clicked() {
        asked.open_editor_settings = true;
    }
    if let Some((whole, picked)) = words {
        let text = match picked {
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
        let r = ui.label(small(text.clone())).on_hover_text(tip);
        r.widget_info(|| WidgetInfo::labeled(Role::Label, true, &text));
    }
    let selected = doc.buffer.selection().range().len();
    if selected > 0 {
        ui.label(small(fill(t.selected, &[&selected])));
    }
    let carets = doc.buffer.caret_count();
    if carets > 1 {
        ui.label(small(fill(t.carets, &[&carets])))
            .on_hover_text(t.carets_mouse_help);
    }
    let (line, col) = doc.buffer.caret_position();
    ui.label(small(fill(t.line_col, &[&(line + 1), &(col + 1)])));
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
