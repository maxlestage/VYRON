//! Every setting, category by category.

use super::*;
use vyron_panels::terminal_look;
use vyron_settings::{TerminalTheme, Theme, ThemeKind};

pub(super) fn settings_rows(
    ui: &mut Ui,
    rows: &mut Rows,
    prefs: &mut Preferences,
    assistant: &mut crate::ai::Assistant,
    t: &'static Strings,
    themes: &[Theme],
    nvim_found: Option<&str>,
) {
    appearance_rows(ui, rows, prefs, t, themes);
    typing_rows(ui, rows, prefs, t);
    text_rows(ui, rows, prefs, t);
    files_rows(ui, rows, prefs, t);
    explorer_rows(ui, rows, prefs, t);
    terminal_rows(ui, rows, prefs, t, themes);
    comfort_rows(ui, rows, prefs, t);
    updates_rows(ui, rows, prefs, t);
    neovim_rows(ui, rows, prefs, t, nvim_found);
    assistant_rows(ui, rows, prefs, assistant, t);
    layout_rows(ui, rows, prefs, t);
    shortcuts_rows(ui, rows, prefs, t);
}

/// A list of themes, to choose one by its name.
fn theme_list<'a>(
    ui: &mut Ui,
    id: &str,
    title: &str,
    chosen: &mut String,
    themes: impl IntoIterator<Item = &'a Theme>,
) {
    named(
        egui::ComboBox::from_id_salt(id)
            .selected_text(chosen.clone())
            .show_ui(ui, |ui| {
                for theme in themes {
                    ui.selectable_value(chosen, theme.name.clone(), &theme.name);
                }
            })
            .response,
        title,
    );
}

fn appearance_rows(
    ui: &mut Ui,
    rows: &mut Rows,
    prefs: &mut Preferences,
    t: &'static Strings,
    themes: &[Theme],
) {
    use Category as C;
    let colors = rows.colors;
    let d = &mut prefs.draft;
    // Appearance.
    rows.row(
        ui,
        C::Appearance,
        t.theme,
        t.d_theme,
        "appearance.theme",
        |ui| {
            theme_list(ui, "vyron-theme", t.theme, &mut d.appearance.theme, themes);
        },
    );
    rows.row(
        ui,
        C::Appearance,
        t.lk_follow,
        t.lk_follow_help,
        "appearance.follow_system",
        |ui| toggle(ui, &mut d.appearance.follow_system, colors, t.lk_follow),
    );
    if d.appearance.follow_system {
        let kinds = [
            (
                t.lk_dark,
                t.lk_dark_help,
                "appearance.dark_theme",
                ThemeKind::Dark,
                &mut d.appearance.dark_theme,
            ),
            (
                t.lk_light,
                t.lk_light_help,
                "appearance.light_theme",
                ThemeKind::Light,
                &mut d.appearance.light_theme,
            ),
        ];
        for (title, help, key, kind, name) in kinds {
            let of_kind = themes.iter().filter(|t| t.kind == kind);
            rows.row(ui, C::Appearance, title, help, key, |ui| {
                theme_list(ui, key, title, name, of_kind);
            });
        }
    }
    rows.row(
        ui,
        C::Appearance,
        t.lk_still,
        t.lk_still_help,
        "appearance.reduce_motion",
        |ui| toggle(ui, &mut d.appearance.reduce_motion, colors, t.lk_still),
    );
    rows.row(
        ui,
        C::Appearance,
        t.interface_language,
        t.d_locale,
        "appearance.locale",
        |ui| {
            let current = d
                .appearance
                .locale
                .map(Locale::native_name)
                .unwrap_or(t.system_language);
            named(
                egui::ComboBox::from_id_salt("vyron-locale")
                    .selected_text(current)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut d.appearance.locale, None, t.system_language);
                        for l in Locale::ALL {
                            ui.selectable_value(&mut d.appearance.locale, Some(l), l.native_name());
                        }
                    })
                    .response,
                t.interface_language,
            );
        },
    );
    rows.row(
        ui,
        C::Appearance,
        t.ui_scale,
        t.d_ui_scale,
        "appearance.ui_scale",
        |ui| {
            ui.add(egui::Slider::new(&mut d.appearance.ui_scale, 0.5..=3.0).step_by(0.05));
        },
    );
    rows.row(
        ui,
        C::Appearance,
        t.font_size,
        t.d_font_size,
        "appearance.editor_font_size",
        |ui| {
            ui.add(egui::Slider::new(&mut d.appearance.editor_font_size, 8.0..=48.0).step_by(1.0));
        },
    );
    let typed = &mut prefs.editor_font;
    rows.row(
        ui,
        C::Appearance,
        t.l_editor_font,
        t.d_editor_font,
        "appearance.editor_font",
        |ui| {
            let field = ui.add(
                TextEdit::singleline(typed)
                    .hint_text("JetBrains Mono")
                    .desired_width(200.0),
            );
            if field.lost_focus() {
                d.appearance.editor_font = typed.trim().to_owned();
            }
        },
    );
}

fn files_rows(ui: &mut Ui, rows: &mut Rows, prefs: &mut Preferences, t: &'static Strings) {
    use Category as C;
    let colors = rows.colors;
    let d = &mut prefs.draft;
    // Files.
    rows.row(
        ui,
        C::Files,
        t.large_file_limit,
        t.d_large_file,
        "files.large_file_mb",
        |ui| {
            ui.add(
                egui::DragValue::new(&mut d.files.large_file_mb)
                    .range(1..=4096)
                    .suffix(format!(" M{}", t.byte_letter)),
            );
        },
    );
    rows.row(
        ui,
        C::Files,
        t.final_newline,
        t.d_final_newline,
        "files.insert_final_newline",
        |ui| {
            toggle(
                ui,
                &mut d.files.insert_final_newline,
                colors,
                t.final_newline,
            )
        },
    );
    rows.row(
        ui,
        C::Files,
        t.l_auto_save,
        t.d_auto_save,
        "files.auto_save",
        |ui| {
            use vyron_settings::AutoSave;
            let modes = [AutoSave::Off, AutoSave::AfterDelay, AutoSave::OnFocusChange];
            let name =
                |m: AutoSave| t.auto_save_modes[modes.iter().position(|x| *x == m).unwrap_or(0)];
            named(
                egui::ComboBox::from_id_salt("vyron-auto-save")
                    .selected_text(name(d.files.auto_save))
                    .show_ui(ui, |ui| {
                        for m in modes {
                            ui.selectable_value(&mut d.files.auto_save, m, name(m));
                        }
                    })
                    .response,
                t.l_auto_save,
            );
        },
    );
    rows.row(
        ui,
        C::Files,
        t.l_auto_save_delay,
        t.d_auto_save_delay,
        "files.auto_save_delay_ms",
        |ui| {
            ui.add(
                egui::DragValue::new(&mut d.files.auto_save_delay_ms)
                    .range(100..=60_000)
                    .speed(50)
                    .suffix(" ms"),
            );
        },
    );
    rows.row(
        ui,
        C::Files,
        t.l_local_history,
        t.d_local_history,
        "files.local_history",
        |ui| toggle(ui, &mut d.files.local_history, colors, t.l_local_history),
    );
    rows.row(
        ui,
        C::Files,
        t.l_restore_session,
        t.d_restore_session,
        "files.restore_session",
        |ui| {
            toggle(
                ui,
                &mut d.files.restore_session,
                colors,
                t.l_restore_session,
            )
        },
    );
    rows.row(
        ui,
        C::Files,
        t.l_hot_exit,
        t.d_hot_exit,
        "files.hot_exit",
        |ui| toggle(ui, &mut d.files.hot_exit, colors, t.l_hot_exit),
    );
    rows.row(
        ui,
        C::Files,
        t.trim_whitespace,
        t.d_trim,
        "files.trim_trailing_whitespace",
        |ui| {
            toggle(
                ui,
                &mut d.files.trim_trailing_whitespace,
                colors,
                t.trim_whitespace,
            )
        },
    );
    rows.row(
        ui,
        C::Files,
        t.l_editorconfig,
        t.d_editorconfig,
        "files.editorconfig",
        |ui| toggle(ui, &mut d.files.editorconfig, colors, t.l_editorconfig),
    );
    let read_only = &mut prefs.read_only;
    rows.row(
        ui,
        C::Files,
        t.l_read_only_files,
        t.d_read_only_files,
        "files.read_only",
        |ui| {
            if ui
                .add(
                    TextEdit::multiline(read_only)
                        .desired_rows(3)
                        .desired_width(f32::INFINITY)
                        .hint_text("*.lock\ngenerated/**")
                        .code_editor()
                        // Tab goes to the next setting, and writes nothing.
                        .lock_focus(false),
                )
                .changed()
            {
                d.files.read_only = read_only
                    .lines()
                    .map(str::trim)
                    .filter(|l| !l.is_empty())
                    .map(str::to_owned)
                    .collect();
            }
        },
    );
    let exclude = &mut prefs.exclude;
    rows.row(
        ui,
        C::Files,
        t.excluded,
        t.d_exclude,
        "files.exclude",
        |ui| {
            if ui
                .add(
                    TextEdit::multiline(exclude)
                        .desired_rows(4)
                        .desired_width(f32::INFINITY)
                        .code_editor()
                        // Tab goes to the next setting, and writes nothing.
                        .lock_focus(false),
                )
                .changed()
            {
                d.files.exclude = exclude
                    .lines()
                    .map(str::trim)
                    .filter(|l| !l.is_empty())
                    .map(str::to_owned)
                    .collect();
            }
        },
    );
}

fn explorer_rows(ui: &mut Ui, rows: &mut Rows, prefs: &mut Preferences, t: &'static Strings) {
    use Category as C;
    let colors = rows.colors;
    let d = &mut prefs.draft;
    // Explorer.
    rows.row(
        ui,
        C::Explorer,
        t.l_preview_tabs,
        t.d_preview_tabs,
        "explorer.preview_tabs",
        |ui| toggle(ui, &mut d.explorer.preview_tabs, colors, t.l_preview_tabs),
    );
    rows.row(
        ui,
        C::Explorer,
        t.l_tab_limit,
        t.d_tab_limit,
        "explorer.tab_limit",
        |ui| {
            ui.add(egui::Slider::new(&mut d.explorer.tab_limit, 0..=50));
        },
    );
    rows.row(
        ui,
        C::Explorer,
        t.l_compact_folders,
        t.d_compact_folders,
        "explorer.compact_folders",
        |ui| {
            toggle(
                ui,
                &mut d.explorer.compact_folders,
                colors,
                t.l_compact_folders,
            )
        },
    );
    let nest = &mut d.explorer.file_nesting;
    rows.row(
        ui,
        C::Explorer,
        t.l_nesting,
        t.d_nesting,
        "explorer.file_nesting.enabled",
        |ui| toggle(ui, &mut nest.enabled, colors, t.l_nesting),
    );
    rows.row(
        ui,
        C::Explorer,
        t.l_nesting_expand,
        t.d_nesting_expand,
        "explorer.file_nesting.expand",
        |ui| toggle(ui, &mut nest.expand, colors, t.l_nesting_expand),
    );
    if rows.visible(
        C::Explorer,
        &[t.l_patterns, t.d_patterns, "explorer.file_nesting.patterns"],
    ) {
        rows.shown += 1;
        let colors = rows.colors;
        Frame::new()
            .fill(mix(colors.surface, colors.surface_alt, 0.5))
            .stroke(Stroke::new(1.0, mix(colors.border, colors.surface, 0.4)))
            .corner_radius(10)
            .inner_margin(Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new(t.l_patterns)
                        .font(strong(13.5))
                        .color(colors.text),
                );
                ui.add(
                    egui::Label::new(
                        RichText::new(t.d_patterns)
                            .size(12.0)
                            .color(colors.text_muted),
                    )
                    .wrap(),
                );
                ui.label(
                    RichText::new("explorer.file_nesting.patterns")
                        .monospace()
                        .size(11.0)
                        .color(mix(colors.text_muted, colors.accent, 0.35)),
                );
                ui.add_space(6.0);
                let mut remove = None;
                let mut changed = false;
                let width = ui.available_width();
                for (i, (key, value)) in prefs.patterns.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        changed |= ui
                            .add(
                                TextEdit::singleline(key)
                                    .desired_width((width * 0.28).clamp(90.0, 200.0))
                                    .font(egui::TextStyle::Monospace),
                            )
                            .accessible_name(format!("{} {}", t.l_patterns, i + 1))
                            .changed();
                        ui.label(RichText::new(icons::ARROW_RIGHT).color(colors.text_muted));
                        changed |= ui
                            .add(
                                TextEdit::singleline(value)
                                    .desired_width((ui.available_width() - 34.0).max(120.0))
                                    .font(egui::TextStyle::Monospace),
                            )
                            // What goes under the pattern before it.
                            .accessible_name(format!("{} {}, {key}", t.l_patterns, i + 1))
                            .changed();
                        if icon_button(ui, icons::CLOSE, t.clear, 22.0, false, colors).clicked() {
                            remove = Some(i);
                        }
                    });
                }
                if let Some(i) = remove {
                    prefs.patterns.remove(i);
                    changed = true;
                }
                ui.horizontal(|ui| {
                    if ui
                        .button(format!("{}  {}", icons::ADD, t.add_rule))
                        .clicked()
                    {
                        prefs
                            .patterns
                            .push(("*.ext".into(), "${capture}.other".into()));
                        changed = true;
                    }
                    if ui.button(format!("{}  {}", icons::SYNC, t.reset)).clicked() {
                        let defaults = vyron_settings::FileNesting::default().patterns;
                        prefs.patterns = defaults.into_iter().collect();
                        changed = true;
                    }
                });
                if changed {
                    prefs.draft.explorer.file_nesting.patterns = prefs
                        .patterns
                        .iter()
                        .filter(|(k, v)| !k.trim().is_empty() && !v.trim().is_empty())
                        .map(|(k, v)| (k.trim().to_owned(), v.trim().to_owned()))
                        .collect();
                }
            });
        ui.add_space(6.0);
    }
}

fn terminal_rows(
    ui: &mut Ui,
    rows: &mut Rows,
    prefs: &mut Preferences,
    t: &'static Strings,
    themes: &[Theme],
) {
    use Category as C;
    let d = &mut prefs.draft;
    // Terminal.
    rows.row(
        ui,
        C::Terminal,
        t.tt_title,
        t.tt_setting,
        "terminal.theme",
        |ui| {
            let theme = &mut d.terminal.theme;
            let shown = if theme.is_empty() {
                t.tt_as_vyron
            } else {
                theme.as_str()
            };
            named(
                egui::ComboBox::from_id_salt("vyron-terminal-theme")
                    .selected_text(shown.to_owned())
                    .width(180.0)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(theme, String::new(), t.tt_as_vyron);
                        ui.separator();
                        for own in TerminalTheme::all() {
                            ui.selectable_value(theme, own.name.clone(), &own.name);
                        }
                        ui.separator();
                        for other in terminal_look::others(themes) {
                            ui.selectable_value(theme, other.name.clone(), &other.name);
                        }
                    })
                    .response,
                t.tt_title,
            );
            if let Some(look) = terminal_look::Look::named(theme, themes) {
                terminal_look::swatches(ui, &look);
            }
        },
    );
    rows.row(
        ui,
        C::Terminal,
        t.l_term_shell,
        t.d_term_shell,
        "terminal.shell",
        |ui| {
            ui.add(
                TextEdit::singleline(&mut d.terminal.shell)
                    .hint_text(t.term_system_shell)
                    .desired_width(220.0)
                    .font(egui::TextStyle::Monospace),
            );
            let shells = crate::terminal::installed_shells();
            let current = shells
                .iter()
                .find(|s| s.program == d.terminal.shell.trim())
                .map_or(t.term_system_shell, |s| s.name.as_str());
            let current = if d.terminal.shell.trim().is_empty() {
                t.term_system_shell
            } else {
                current
            };
            named(
                egui::ComboBox::from_id_salt("vyron-terminal-shell")
                    .selected_text(current)
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_label(
                                d.terminal.shell.trim().is_empty(),
                                t.term_system_shell,
                            )
                            .clicked()
                        {
                            d.terminal.shell.clear();
                            d.terminal.args.clear();
                        }
                        for shell in shells {
                            let on = d.terminal.shell.trim() == shell.program;
                            if ui.selectable_label(on, &shell.name).clicked() {
                                d.terminal.shell = shell.program.clone();
                                d.terminal.args = shell.args.clone();
                            }
                        }
                    })
                    .response,
                t.l_term_shell,
            );
        },
    );
    rows.row(
        ui,
        C::Terminal,
        t.l_term_args,
        t.d_term_args,
        "terminal.args",
        |ui| {
            // The text as typed: spaces between arguments stay while typing.
            let id = Id::unique("vyron-terminal-args");
            let mut text = ui
                .data(|m| m.get_temp::<String>(id))
                .filter(|t| {
                    t.split_whitespace()
                        .eq(d.terminal.args.iter().map(String::as_str))
                })
                .unwrap_or_else(|| d.terminal.args.join(" "));
            let r = ui.add(
                TextEdit::singleline(&mut text)
                    .hint_text("-l")
                    .desired_width(300.0)
                    .font(egui::TextStyle::Monospace),
            );
            if r.changed() {
                d.terminal.args = text.split_whitespace().map(String::from).collect();
            }
            ui.data_mut(|m| m.insert_temp(id, text));
        },
    );
    rows.row(
        ui,
        C::Terminal,
        t.l_term_clipboard,
        t.d_term_clipboard,
        "terminal.clipboard_write",
        |ui| {
            use vyron_settings::ClipboardWrite;
            let modes = [
                ClipboardWrite::Ask,
                ClipboardWrite::Always,
                ClipboardWrite::Never,
            ];
            let name = |m: ClipboardWrite| {
                t.term_clipboard_modes[modes.iter().position(|x| *x == m).unwrap_or(0)]
            };
            named(
                egui::ComboBox::from_id_salt("vyron-terminal-clipboard")
                    .selected_text(name(d.terminal.clipboard_write))
                    .show_ui(ui, |ui| {
                        for m in modes {
                            ui.selectable_value(&mut d.terminal.clipboard_write, m, name(m));
                        }
                    })
                    .response,
                t.l_term_clipboard,
            );
        },
    );
}

fn comfort_rows(ui: &mut Ui, rows: &mut Rows, prefs: &mut Preferences, t: &'static Strings) {
    use Category as C;
    let colors = rows.colors;
    let d = &mut prefs.draft;
    // Comfort.
    rows.row(
        ui,
        C::Comfort,
        t.l_break_every,
        t.d_break_every,
        "comfort.break_every",
        |ui| {
            ui.add(egui::Slider::new(&mut d.comfort.break_every, 0..=180).suffix(" min"));
        },
    );
    rows.row(
        ui,
        C::Comfort,
        t.l_break_length,
        t.d_break_length,
        "comfort.break_length",
        |ui| {
            ui.add(egui::Slider::new(&mut d.comfort.break_length, 1..=30).suffix(" min"));
        },
    );
    rows.row(
        ui,
        C::Comfort,
        t.l_eye_rest,
        t.d_eye_rest,
        "comfort.eye_rest",
        |ui| toggle(ui, &mut d.comfort.eye_rest, colors, t.l_eye_rest),
    );
    rows.row(
        ui,
        C::Comfort,
        t.nt_call,
        t.nt_call_help,
        "comfort.call_back",
        |ui| toggle(ui, &mut d.comfort.call_back, colors, t.nt_call),
    );
}

fn updates_rows(ui: &mut Ui, rows: &mut Rows, prefs: &mut Preferences, t: &'static Strings) {
    use Category as C;
    let colors = rows.colors;
    let d = &mut prefs.draft;
    // Updates: looked for by default, nothing installed without a click.
    rows.row(
        ui,
        C::Updates,
        t.l_up_check,
        t.d_up_check,
        "updates.check",
        |ui| toggle(ui, &mut d.updates.check, colors, t.l_up_check),
    );
    rows.row(
        ui,
        C::Updates,
        t.l_up_channel,
        t.d_up_channel,
        "updates.channel",
        |ui| {
            use vyron_settings::UpdateChannel as U;
            let name = |c: U| t.up_channels[usize::from(c == U::Preview)];
            named(
                egui::ComboBox::from_id_salt("vyron-update-channel")
                    .selected_text(name(d.updates.channel))
                    .show_ui(ui, |ui| {
                        for c in [U::Stable, U::Preview] {
                            ui.selectable_value(&mut d.updates.channel, c, name(c));
                        }
                    })
                    .response,
                t.l_up_channel,
            );
        },
    );
}

fn neovim_rows(
    ui: &mut Ui,
    rows: &mut Rows,
    prefs: &mut Preferences,
    t: &'static Strings,
    nvim_found: Option<&str>,
) {
    use Category as C;
    let colors = rows.colors;
    let d = &mut prefs.draft;
    // Neovim: off unless asked.
    rows.row(
        ui,
        C::Neovim,
        t.l_nvim_enabled,
        t.d_nvim_enabled,
        "neovim.enabled",
        |ui| {
            ui.vertical(|ui| {
                toggle(ui, &mut d.neovim.enabled, colors, t.l_nvim_enabled);
                let found = match nvim_found {
                    Some(p) => fill(t.nvim_found, &[&p]),
                    None => t.nvim_missing.to_owned(),
                };
                ui.label(RichText::new(found).size(11.5).color(colors.text_muted));
            });
        },
    );
    for (label, help, key, value) in [
        (
            t.l_nvim_path,
            t.d_nvim_path,
            "neovim.path",
            &mut d.neovim.path,
        ),
        (
            t.l_nvim_appname,
            t.d_nvim_appname,
            "neovim.appname",
            &mut d.neovim.appname,
        ),
        (
            t.l_nvim_server,
            t.d_nvim_server,
            "neovim.server",
            &mut d.neovim.server,
        ),
    ] {
        rows.row(ui, C::Neovim, label, help, key, |ui| {
            ui.add(
                TextEdit::singleline(value)
                    .hint_text(label)
                    .desired_width(300.0)
                    .font(egui::TextStyle::Monospace),
            );
        });
    }
    rows.row(
        ui,
        C::Neovim,
        t.l_nvim_args,
        t.d_nvim_args,
        "neovim.args",
        |ui| {
            // The text as typed: spaces between arguments stay while typing.
            let id = Id::unique("vyron-nvim-args");
            let mut text = ui
                .data(|m| m.get_temp::<String>(id))
                .filter(|t| {
                    t.split_whitespace()
                        .eq(d.neovim.args.iter().map(String::as_str))
                })
                .unwrap_or_else(|| d.neovim.args.join(" "));
            let r = ui.add(
                TextEdit::singleline(&mut text)
                    .hint_text("--clean")
                    .desired_width(300.0)
                    .font(egui::TextStyle::Monospace),
            );
            if r.changed() {
                d.neovim.args = text.split_whitespace().map(String::from).collect();
            }
            ui.data_mut(|m| m.insert_temp(id, text));
        },
    );
    if cfg!(windows) {
        rows.row(
            ui,
            C::Neovim,
            t.l_nvim_wsl,
            t.d_nvim_wsl,
            "neovim.wsl",
            |ui| toggle(ui, &mut d.neovim.wsl, colors, t.l_nvim_wsl),
        );
    }
    rows.row(
        ui,
        C::Neovim,
        t.l_neovide,
        t.d_neovide,
        "neovim.neovide_compatible",
        |ui| {
            ui.vertical(|ui| {
                toggle(ui, &mut d.neovim.neovide_compatible, colors, t.l_neovide);
                ui.label(
                    RichText::new(t.nvim_variables)
                        .size(11.0)
                        .color(colors.text_muted),
                );
            });
        },
    );
}

fn assistant_rows(
    ui: &mut Ui,
    rows: &mut Rows,
    prefs: &mut Preferences,
    assistant: &mut crate::ai::Assistant,
    t: &'static Strings,
) {
    use Category as C;
    let colors = rows.colors;
    let d = &mut prefs.draft;
    // Assistant.
    let key = &mut assistant.key;
    let provider = d.ai.provider.clone();
    let entry = vyron_ai::find(&provider);
    rows.row(
        ui,
        C::Assistant,
        t.l_ai_provider,
        t.d_ai_provider,
        "ai.provider",
        |ui| {
            named(
                egui::ComboBox::from_id_salt("vyron-ai-provider")
                    .selected_text(crate::ai::provider_name(entry, t))
                    .show_ui(ui, |ui| {
                        for e in vyron_ai::CATALOG {
                            let mut name = crate::ai::provider_name(e, t);
                            if e.free {
                                name = format!("{name} · {}", t.ai_free);
                            }
                            ui.selectable_value(&mut d.ai.provider, e.id.to_owned(), name);
                        }
                    })
                    .response,
                t.l_ai_provider,
            );
        },
    );
    rows.row(
        ui,
        C::Assistant,
        t.l_ai_level,
        t.d_ai_level,
        "ai.level",
        |ui| {
            let current = vyron_ai::Level::parse(&d.ai.level).unwrap_or_default();
            named(
                egui::ComboBox::from_id_salt("vyron-ai-level")
                    .selected_text(t.ai_levels[current.index()])
                    .show_ui(ui, |ui| {
                        for l in vyron_ai::Level::ALL {
                            ui.selectable_value(
                                &mut d.ai.level,
                                l.id().to_owned(),
                                t.ai_levels[l.index()],
                            )
                            .on_hover_text(t.ai_level_details[l.index()]);
                        }
                    })
                    .response,
                t.l_ai_level,
            );
        },
    );
    for (label, help, key, map, hint) in [
        (
            t.l_ai_model,
            t.d_ai_model,
            "ai.models",
            &mut d.ai.models,
            entry.models.first().copied().unwrap_or_default(),
        ),
        (
            t.l_ai_endpoint,
            t.d_ai_endpoint,
            "ai.addresses",
            &mut d.ai.addresses,
            entry.base,
        ),
    ] {
        rows.row(ui, C::Assistant, label, help, key, |ui| {
            let mut value = map.get(&provider).cloned().unwrap_or_default();
            let r = ui.add(
                TextEdit::singleline(&mut value)
                    .hint_text(hint)
                    .desired_width(300.0)
                    .font(egui::TextStyle::Monospace),
            );
            if r.changed() {
                if value.trim().is_empty() {
                    map.remove(&provider);
                } else {
                    map.insert(provider.clone(), value);
                }
            }
        });
    }
    rows.row(ui, C::Assistant, t.l_ai_key, t.d_ai_key, "ai.key", |ui| {
        ui.vertical(|ui| {
            if !entry.key_variable.is_empty() {
                ui.horizontal(|ui| {
                    let hint = if key.saved {
                        t.ai_key_saved
                    } else {
                        t.ai_key_paste
                    };
                    ui.add(
                        TextEdit::singleline(&mut key.input)
                            .password(true)
                            .hint_text(hint)
                            .desired_width(220.0)
                            .font(egui::TextStyle::Monospace),
                    )
                    .widget_info(|| {
                        WidgetInfo::labeled(egui::Role::PasswordInput, true, t.l_ai_key)
                    });
                    if key.saved && ui.button(t.ai_key_forget).clicked() {
                        key.forget = true;
                    }
                });
                if key.saved {
                    let (mark, text) = if key.for_now {
                        (icons::WARNING, t.ai_key_for_now)
                    } else if key.in_keychain {
                        (icons::LOCK, t.ai_key_in_keychain)
                    } else {
                        (icons::FILE, t.ai_key_in_file)
                    };
                    // As wide as the field and its button: a long line
                    // wraps instead of running out of the card.
                    ui.horizontal_wrapped(|ui| {
                        ui.set_max_width(290.0);
                        ui.label(
                            RichText::new(mark)
                                .font(icon(11.0))
                                .color(colors.text_muted),
                        );
                        ui.label(RichText::new(text).size(11.0).color(colors.text_muted));
                    });
                }
                let set = std::env::var(entry.key_variable).is_ok_and(|k| !k.trim().is_empty());
                ui.horizontal(|ui| {
                    let (mark, color) = if key.saved || set {
                        (icons::CHECK, colors.success)
                    } else {
                        (icons::WARNING, colors.warning)
                    };
                    ui.label(RichText::new(mark).font(icon(12.0)).color(color));
                    ui.label(
                        RichText::new(entry.key_variable)
                            .monospace()
                            .size(11.0)
                            .color(colors.text_muted),
                    );
                    if !entry.key_url.is_empty() {
                        ui.hyperlink_to(RichText::new(t.ai_get_key).size(12.0), entry.key_url);
                    }
                });
            }
            ui.horizontal_wrapped(|ui| {
                let label = if entry.key_variable.is_empty() {
                    t.ai_test
                } else {
                    t.ai_key_save_test
                };
                if ui
                    .add_enabled(!key.testing(), egui::Button::new(label))
                    .clicked()
                {
                    key.save = true;
                }
                if key.testing() {
                    crate::spinner::spinner(ui);
                    ui.label(RichText::new(t.ai_key_testing).color(colors.text_muted));
                } else {
                    match &key.result {
                        Some(Ok(n)) => {
                            ui.label(
                                RichText::new(format!(
                                    "{}  {}",
                                    icons::CHECK,
                                    fill(t.ai_key_ok, &[n])
                                ))
                                .color(colors.success),
                            );
                        }
                        Some(Err(e)) => {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(format!("{}  {e}", icons::ERROR))
                                        .color(colors.error),
                                )
                                .wrap(),
                            );
                        }
                        None => {}
                    }
                }
            });
        });
    });
    rows.row(
        ui,
        C::Assistant,
        t.l_ai_inline,
        t.d_ai_inline,
        "ai.inline",
        |ui| toggle(ui, &mut d.ai.inline, colors, t.l_ai_inline),
    );
    rows.row(
        ui,
        C::Assistant,
        t.l_keep_talk,
        t.d_keep_talk,
        "ai.keep_conversations",
        |ui| toggle(ui, &mut d.ai.keep_conversations, colors, t.l_keep_talk),
    );
    let agents = &mut assistant.agents;
    let about = (t.xa_title, t.xa_about, "ai.external");
    rows.part(ui, C::Assistant, about, |ui| {
        agents.rows(ui, &d.ai.external, t, colors);
    });
    let servers = &mut assistant.servers;
    let about = (t.ts_title, t.ts_about, "ai.servers");
    rows.part(ui, C::Assistant, about, |ui| {
        servers.rows(ui, &d.ai.servers, t, colors);
    });
}

fn layout_rows(ui: &mut Ui, rows: &mut Rows, prefs: &mut Preferences, t: &'static Strings) {
    use Category as C;
    let colors = rows.colors;
    let d = &mut prefs.draft;
    // Layout.
    for (command, key, value) in [
        (
            CommandId::ToggleLeftSidebar,
            "layout.left_sidebar",
            &mut d.layout.left_sidebar,
        ),
        (
            CommandId::ToggleRightSidebar,
            "layout.right_sidebar",
            &mut d.layout.right_sidebar,
        ),
        (
            CommandId::ToggleBottomPanel,
            "layout.bottom_panel",
            &mut d.layout.bottom_panel,
        ),
    ] {
        rows.row(ui, C::Layout, t.command(command), "", key, |ui| {
            toggle(ui, value, colors, t.command(command))
        });
    }
    rows.row(
        ui,
        C::Layout,
        t.l_security_tools,
        t.d_security_tools,
        "layout.security_tools",
        |ui| toggle(ui, &mut d.layout.security_tools, colors, t.l_security_tools),
    );
    rows.row(
        ui,
        C::Layout,
        t.l_frame_times,
        t.d_frame_times,
        "layout.frame_times",
        |ui| toggle(ui, &mut d.layout.frame_times, colors, t.l_frame_times),
    );
}

fn shortcuts_rows(ui: &mut Ui, rows: &mut Rows, prefs: &mut Preferences, t: &'static Strings) {
    use Category as C;
    let colors = rows.colors;
    let d = &mut prefs.draft;
    // Shortcuts.
    for (i, command) in CommandId::ALL.into_iter().enumerate() {
        let key = format!("keybindings.\"{}\"", command.id());
        let text = &mut prefs.shortcuts[i];
        rows.row(
            ui,
            C::Shortcuts,
            t.command(command),
            t.d_shortcuts,
            &key,
            |ui| {
                let valid = text.is_empty() || text.parse::<vyron_core::Shortcut>().is_ok();
                let r = ui.add(
                    TextEdit::singleline(text)
                        .desired_width(160.0)
                        .font(egui::TextStyle::Monospace)
                        .text_color(if valid { colors.text } else { colors.error }),
                );
                if r.changed() && valid {
                    let default = command.default_shortcut().unwrap_or_default();
                    if text.as_str() == default {
                        d.keybindings.remove(command.id());
                    } else {
                        d.keybindings.insert(command.id().to_owned(), text.clone());
                    }
                }
            },
        );
    }
}
