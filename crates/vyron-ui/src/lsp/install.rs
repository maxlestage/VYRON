//! The server of a language: found on the computer, or proposed and installed.

use super::*;
use vyron_core::paths::readable;

impl Workbench {
    /// The server installed for a language, looked for once.
    pub(super) fn lsp_find(&mut self, language: Language) -> Option<(&'static Spec, PathBuf)> {
        self.language
            .lsp
            .found
            .entry(language)
            .or_insert_with(|| {
                servers::for_language(language)
                    .iter()
                    .find_map(|s| vyron_core::process::which(s.program).map(|p| (s, p)))
            })
            .clone()
    }

    /// The offer of a server for the language of the active document,
    /// when it has none on the computer and the offer was not put off.
    pub(crate) fn lsp_offer(&mut self) -> Option<(Language, Offer)> {
        let doc = self.active_document()?;
        // None starts for a file of another computer yet.
        if self.is_ssh_folder(doc.path.as_ref()?) {
            return None;
        }
        let language = doc.language;
        if servers::for_language(language).is_empty()
            || self.language.lsp.later.contains(&language)
            || self.language.lsp.help == Some(language)
        {
            return None;
        }
        if let Some((server, missing)) = self.lsp_missing_component() {
            let offer = Offer {
                spec: server.spec,
                toolchain: Some(missing.version().to_owned()),
                command: Some(missing.command),
                missing_tool: None,
            };
            return Some((language, offer));
        }
        let path = doc.path.clone()?;
        if !matches!(self.lsp_there(&path, language), There::None)
            || self.lsp_find(language).is_some()
        {
            return None;
        }
        if let Some(offer) = self.language.lsp.offers.get(&language) {
            return Some((language, offer.clone()));
        }
        let offer = match self.running.rooms.of(&path) {
            Some(_) => offer_there(language)?,
            None => offer_for(language)?,
        };
        self.language.lsp.offers.insert(language, offer.clone());
        Some((language, offer))
    }

    /// Installs a server in the terminal, and looks for it until it is
    /// there. Not in a folder not trusted: installers read the settings it
    /// holds (`.npmrc`, `.cargo/config.toml`), and the server would not
    /// start there.
    pub(crate) fn lsp_install(&mut self, language: Language, name: &'static str, cmd: String) {
        let path = self.active_document().and_then(|d| d.path.clone());
        if path.is_some_and(|p| !self.may_run_in(&p)) {
            return;
        }
        let missing = self.lsp_missing_component().map(|(s, _)| s);
        let try_in = missing.map(|s| (s.program.clone(), s.root.clone()));
        let place = missing.and_then(|s| s.place.clone());
        if !self.terminal_run(cmd) {
            return;
        }
        let now = self.repaint.get().map_or(0.0, |c| c.input(|i| i.time));
        self.language.lsp.installing = Some(Installing {
            language,
            name,
            since: now,
            looked: now,
            try_in,
            place,
        });
        self.language.lsp.trying = None;
        self.language.lsp.help = None;
        self.lsp_forget_found(language);
    }

    /// The server of the active document, when the version of Rust of its
    /// project came without it.
    pub(super) fn lsp_missing_component(&self) -> Option<(&Server, servers::MissingComponent)> {
        let path = self.active_document()?.path.as_ref()?;
        let s = *self.language.lsp.by_path.get(path)?;
        let server = self.language.lsp.servers.get(s)?;
        let ServerState::Failed(why) = &server.state else {
            return None;
        };
        servers::missing_component(server.spec.program, why).map(|m| (server, m))
    }

    /// While a server installs: is it there yet?
    pub(super) fn lsp_watch_install(&mut self, ctx: &egui::Context) {
        let Some(i) = self.language.lsp.installing.clone() else {
            return;
        };
        let now = ctx.input(|x| x.time);
        ctx.request_repaint_after(std::time::Duration::from_secs(2));
        // Its program is there already: does it start now?
        if let Some((program, root)) = i.try_in.clone() {
            let lsp = &mut self.language.lsp;
            match lsp.trying.as_mut().map(Task::poll) {
                Some(None) => {}
                Some(Some(task::Ended::Done(true))) => {
                    lsp.trying = None;
                    lsp.installing = None;
                    self.lsp_restart();
                    let t = self.strings();
                    self.say(Level::Info, fill(t.lsp_installed, &[&i.name]));
                }
                Some(Some(_)) => {
                    lsp.trying = None;
                    if let Some(i) = &mut lsp.installing {
                        i.looked = now;
                    }
                }
                None if now - i.since > 30.0 * 60.0 => lsp.installing = None,
                None if now - i.looked >= 2.0 => {
                    lsp.trying = Some(Task::spawn(
                        "vyron-lsp-try",
                        &self.repaint,
                        move |_| match (&i.place, program.to_str()) {
                            (Some(place), Some(name)) => {
                                vyron_lsp::starts_there(place, name, &root)
                            }
                            _ => vyron_lsp::starts(&program, &root),
                        },
                    ));
                }
                None => {}
            }
            return;
        }
        if now - i.looked < 2.0 {
            return;
        }
        let Some(is_there) = self.lsp_look_again(i.language) else {
            return;
        };
        if is_there {
            self.language.lsp.installing = None;
            self.language.lsp.offers.remove(&i.language);
            let t = self.strings();
            self.say(Level::Info, fill(t.lsp_installed, &[&i.name]));
        } else if now - i.since > 30.0 * 60.0 {
            self.language.lsp.installing = None;
        } else if let Some(now_is) = &mut self.language.lsp.installing {
            now_is.looked = now;
            self.lsp_forget_found(i.language);
        }
    }

    /// Uses `program` as the language server of `language`, for the tests.
    #[doc(hidden)]
    pub fn use_language_server(&mut self, language: Language, program: PathBuf) {
        let spec = servers::for_language(language).first();
        self.language
            .lsp
            .found
            .insert(language, spec.map(|s| (s, program)));
        self.language.lsp.chosen.insert(language);
    }

    /// Uses no language server for `language`, whatever is installed, for
    /// the tests: what a server on the computer says (or how it fails) does
    /// not come into them.
    #[doc(hidden)]
    pub fn use_no_language_server(&mut self, language: Language) {
        self.language.lsp.found.insert(language, None);
        self.language.lsp.chosen.insert(language);
    }

    /// Uses the language server that is found for `language`, for the tests
    /// where one is put there.
    #[doc(hidden)]
    pub fn look_for_language_server(&mut self, language: Language) {
        self.language.lsp.found.remove(&language);
        self.language.lsp.chosen.remove(&language);
    }
}

pub(super) fn locale(wb: &Workbench) -> &'static str {
    match wb.settings().locale() {
        vyron_core::i18n::Locale::Fr => "fr",
        vyron_core::i18n::Locale::Es => "es",
        vyron_core::i18n::Locale::En => "en",
    }
}

pub(super) fn install_window(
    wb: &mut Workbench,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) {
    let Some(language) = wb.language.lsp.help else {
        return;
    };
    let screen = ctx.content_rect();
    let width = 520.0_f32.min(screen.width() - 40.0);
    let mut close = ctx.input(|i| i.key_pressed(Key::Escape));
    let mut run = None;
    let mut retry = false;
    let mut restart = false;
    let server = wb
        .active_document()
        .and_then(|d| d.path.as_ref())
        .and_then(|p| wb.language.lsp.by_path.get(p))
        .and_then(|&s| wb.language.lsp.servers.get(s));
    let state = server.map(|s| {
        (
            s.spec.name,
            s.state.clone(),
            s.caps.server.clone(),
            s.root.clone(),
        )
    });
    let missing = wb.lsp_missing_component().map(|(_, m)| m);
    // What is installed goes where the project runs.
    let there = wb
        .open_root()
        .is_some_and(|r| wb.running.rooms.of(&r).is_some());
    egui::Area::new(Id::unique("vyron-lsp-help"))
        .order(egui::Order::Foreground)
        .fixed_pos(pos2(screen.center().x - width / 2.0, screen.top() + 90.0))
        .show(ctx, |ui| {
            popup_frame(colors)
                .inner_margin(Margin::same(16))
                .show(ui, |ui| {
                    ui.set_width(width);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(icons::SPARKLE)
                                .size(18.0)
                                .color(colors.accent),
                        );
                        let title = match &state {
                            Some((name, _, _, _)) => {
                                fill(t.lsp_server_of, &[name, &language.name()])
                            }
                            None => fill(t.lsp_missing_title, &[&language.name()]),
                        };
                        ui.label(RichText::new(title).strong().size(15.0).color(colors.text));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if icon_button(ui, icons::CLOSE, t.close, 22.0, false, colors).clicked()
                            {
                                close = true;
                            }
                        });
                    });
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(t.lsp_what)
                            .size(12.5)
                            .color(colors.text_muted),
                    );
                    ui.add_space(8.0);
                    match &state {
                        Some((_, ServerState::Ready, version, root)) => {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new(icons::PASS).color(colors.success));
                                ui.label(
                                    RichText::new(version.clone().unwrap_or_default())
                                        .color(colors.text),
                                );
                            });
                            ui.label(
                                RichText::new(fill(t.lsp_root, &[&readable(root)]))
                                    .size(12.0)
                                    .color(colors.text_muted),
                            );
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(t.lsp_keys)
                                    .size(12.0)
                                    .color(colors.text_muted),
                            );
                        }
                        Some((_, ServerState::Starting, _, _)) => {
                            ui.horizontal(|ui| {
                                crate::spinner::spinner(ui);
                                ui.label(RichText::new(t.lsp_loading).color(colors.text_muted));
                            });
                        }
                        Some((name, ServerState::Failed(_), _, _)) if missing.is_some() => {
                            if let Some(m) = &missing {
                                ui.label(
                                    RichText::new(fill(
                                        t.lsp_missing_component,
                                        &[name, &m.version()],
                                    ))
                                    .color(colors.text),
                                );
                                ui.label(
                                    RichText::new(t.lsp_missing_component_help)
                                        .size(12.0)
                                        .color(colors.text_muted),
                                );
                                ui.label(
                                    RichText::new(&m.command)
                                        .font(FontId::monospace(12.0))
                                        .color(colors.accent),
                                );
                                ui.horizontal(|ui| {
                                    if ui.button(t.lsp_install).clicked() {
                                        run = Some((*name, m.command.clone()));
                                    }
                                    if ui.button(t.lsp_copy).clicked() {
                                        ui.ctx().copy_text(m.command.clone());
                                    }
                                });
                            }
                        }
                        Some((_, ServerState::Failed(why), _, _)) => {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new(icons::ERROR).color(colors.error));
                                ui.label(RichText::new(t.lsp_failed).color(colors.text));
                            });
                            if !why.is_empty() {
                                ui.label(
                                    RichText::new(t.plain(why))
                                        .font(FontId::monospace(11.5))
                                        .color(colors.text_muted),
                                );
                            }
                        }
                        None => {
                            for spec in servers::for_language(language) {
                                Frame::new()
                                    .fill(mix(colors.surface_alt, colors.background, 0.5))
                                    .corner_radius(6)
                                    .inner_margin(Margin::same(8))
                                    .show(ui, |ui| {
                                        ui.set_width(width - 16.0);
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(spec.name)
                                                    .strong()
                                                    .color(colors.text),
                                            );
                                            ui.hyperlink_to(
                                                RichText::new(t.lsp_page).size(11.5),
                                                spec.install.url,
                                            );
                                        });
                                        let command = if there {
                                            spec.install.command_there().map(str::to_owned)
                                        } else {
                                            spec.install.command_here()
                                        };
                                        match command {
                                            Some(cmd) => {
                                                ui.label(
                                                    RichText::new(&cmd)
                                                        .font(FontId::monospace(12.0))
                                                        .color(colors.accent),
                                                );
                                                let tool = servers::tool_of(&cmd);
                                                if !there
                                                    && vyron_core::process::which(tool).is_none()
                                                {
                                                    tool_needed(ui, t, colors, tool);
                                                }
                                                ui.horizontal(|ui| {
                                                    if ui.button(t.lsp_copy).clicked() {
                                                        ui.ctx().copy_text(cmd.clone());
                                                    }
                                                    if ui.button(t.lsp_run_in_terminal).clicked() {
                                                        run = Some((spec.name, cmd.clone()));
                                                    }
                                                });
                                            }
                                            None => {
                                                ui.label(
                                                    RichText::new(t.lsp_see_page)
                                                        .size(12.0)
                                                        .color(colors.text_muted),
                                                );
                                            }
                                        }
                                    });
                                ui.add_space(4.0);
                            }
                        }
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if state.is_none() {
                            if ui.button(t.lsp_retry).clicked() {
                                retry = true;
                            }
                        } else if ui.button(t.lsp_restart).clicked() {
                            restart = true;
                        }
                    });
                });
        });
    if let Some((name, cmd)) = run {
        wb.lsp_install(language, name, cmd);
    }
    if retry {
        wb.lsp_forget_found(language);
        wb.language.lsp.help = None;
        if wb.lsp_look_again(language) == Some(false) {
            let t = wb.strings();
            wb.say(Level::Warn, fill(t.lsp_still_missing, &[&language.name()]));
        }
    }
    if restart {
        wb.language.lsp.help = None;
        wb.lsp_restart();
    }
    if close {
        wb.language.lsp.help = None;
    }
}

/// The banner over a file whose language has no server on the computer:
/// install it from here, or later. While it installs, it says so.
pub(crate) fn install_banner(wb: &mut Workbench, ui: &mut Ui, t: &Strings, colors: &Palette) {
    let language = wb.active_document().map(|d| d.language);
    let installing = wb
        .language
        .lsp
        .installing
        .as_ref()
        .filter(|i| Some(i.language) == language)
        .map(|i| i.name);
    let offer = if installing.is_some() {
        None
    } else {
        match wb.lsp_offer() {
            Some(o) => Some(o),
            None => return,
        }
    };
    let (mut install, mut how, mut later) = (None, false, false);
    egui::Frame::new()
        .fill(mix(colors.background, colors.accent, 0.10))
        .inner_margin(Margin::symmetric(16, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if let Some(name) = installing {
                ui.horizontal_wrapped(|ui| {
                    crate::spinner::spinner(ui);
                    ui.label(
                        RichText::new(fill(t.lsp_installing, &[&name]))
                            .size(12.5)
                            .color(colors.text),
                    );
                });
                return;
            }
            let Some((language, offer)) = &offer else {
                return;
            };
            // The sentence on its own lines, the actions under it: a long
            // sentence never squeezes them.
            ui.add(
                egui::Label::new(
                    RichText::new(format!(
                        "{}  {}",
                        icons::SPARKLE,
                        match &offer.toolchain {
                            Some(version) => {
                                fill(t.lsp_missing_component, &[&offer.spec.name, version])
                            }
                            None => fill(t.lsp_offer, &[&language.name(), &offer.spec.name]),
                        }
                    ))
                    .size(12.5)
                    .color(colors.text),
                )
                .wrap(),
            );
            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| {
                match (&offer.command, &offer.missing_tool) {
                    (Some(cmd), None) => {
                        if ui.button(t.lsp_install).on_hover_text(cmd).clicked() {
                            install = Some((*language, offer.spec.name, cmd.clone()));
                        }
                    }
                    (Some(_), Some(tool)) => {
                        tool_needed(ui, t, colors, tool);
                        // Or without the tool: the server's own page.
                        ui.hyperlink_to(
                            RichText::new(t.lsp_page).size(12.0),
                            offer.spec.install.url,
                        );
                    }
                    (None, _) => {
                        ui.hyperlink_to(
                            RichText::new(t.lsp_page).size(12.0),
                            offer.spec.install.url,
                        );
                    }
                }
                if ui.button(t.lsp_how).clicked() {
                    how = true;
                }
                if ui
                    .add(egui::Button::new(t.lsp_later).frame(false))
                    .clicked()
                {
                    later = true;
                }
            });
        });
    if let Some((language, name, cmd)) = install {
        wb.lsp_install(language, name, cmd);
    }
    if let Some(language) = language {
        if how {
            wb.language.lsp.help = Some(language);
        }
        if later {
            wb.language.lsp.later.insert(language);
        }
    }
}
