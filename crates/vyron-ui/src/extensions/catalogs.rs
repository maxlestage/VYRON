//! The catalogs online: that of VYRON, and those of other people, added by
//! their address.

use super::Get;
use crate::chrome::section_title;
use crate::icons;
use crate::look::Palette;
use crate::workbench::Workbench;
use egui::{RichText, Ui, WidgetInfo};
use vyron_core::i18n::{Strings, fill};
use vyron_core::log::Level;
use vyron_extensions::address::BadAddress;
use vyron_extensions::{API, Entry, Index, online};
use vyron_filesystem::project::Job;
use vyron_panels::extensions::catalogs::{
    MOST, MOST_SHOWN, SEARCH_FROM, Wrong, matches as is_wanted,
};
use vyron_panels::extensions::{Act, busy, card, category, entry, host, place};

/// What is typed in the view, apart while it is drawn.
pub(super) struct Fields {
    typed: String,
    search: String,
}

impl Fields {
    /// Takes them from the window.
    pub(super) fn take(wb: &mut Workbench) -> Fields {
        wb.follow_catalogs();
        let added = &mut wb.app.extensions.added;
        Fields {
            typed: std::mem::take(&mut added.typed),
            search: std::mem::take(&mut added.search),
        }
    }

    /// Gives them back; an address typed again is no longer wrong.
    pub(super) fn give_back(self, wb: &mut Workbench, changed: bool) {
        let added = &mut wb.app.extensions.added;
        added.typed = self.typed;
        added.search = self.search;
        if changed {
            added.wrong = None;
        }
    }
}

impl Workbench {
    /// Follows the catalogs of the settings.
    pub(super) fn follow_catalogs(&mut self) {
        let urls = &self.config.settings.extensions.catalogs;
        self.app.extensions.added.follow(urls);
    }

    /// Reads a catalog that was added, beside the interface.
    pub(super) fn read_added(&mut self, url: &str) {
        let waker = self.waker();
        let list = &mut self.app.extensions.added.list;
        let Some(one) = list.iter_mut().find(|one| one.url == url) else {
            return;
        };
        if one.job.is_some() {
            return;
        }
        let url = url.to_owned();
        let read = move || Index::fetch_added(&url, &online::http_get).map_err(|e| e.to_string());
        one.job = Some(Job::start(move |_| read(), waker));
    }

    /// Takes the catalogs that were read; whether one was.
    pub(super) fn added_read(&mut self) -> bool {
        let view = &mut self.app.extensions;
        let mut any = false;
        for one in &mut view.added.list {
            let Some(read) = one.job.as_ref().and_then(Job::answer) else {
                continue;
            };
            one.job = None;
            any = true;
            if let Err(e) = &read {
                tracing::warn!("catalog {}: {e}", one.url);
            }
            // Looked for by itself, a network that fails says nothing, and
            // takes nothing away.
            if read.is_ok() || !view.by_itself {
                one.read = Some(read);
            }
        }
        any
    }

    /// Adds the catalog whose address was typed, and reads it.
    pub(super) fn add_catalog(&mut self) {
        let view = &mut self.app.extensions;
        let url = match view.added.to_add(&view.online_url) {
            Ok(url) => url,
            Err(wrong) => {
                view.added.wrong = Some(wrong);
                return;
            }
        };
        view.added.wrong = None;
        view.added.typed.clear();
        view.by_itself = false;
        let kept = url.clone();
        self.change_settings(|s| s.extensions.catalogs.push(kept));
        self.follow_catalogs();
        self.read_added(&url);
    }

    /// Takes a catalog away. What came from it stays.
    pub(super) fn remove_catalog(&mut self, url: &str) {
        self.change_settings(|s| s.extensions.catalogs.retain(|one| one != url));
        self.follow_catalogs();
        let text = fill(self.strings().ext_cat_removed, &[&place(url)]);
        self.say(Level::Info, text);
    }
}

/// The catalogs online: a button until they are asked for, then what each has
/// that is not here yet; and a place to add one.
pub(super) fn online(
    wb: &Workbench,
    ui: &mut Ui,
    fields: &mut Fields,
    locale: &str,
    colors: &Palette,
    t: &Strings,
) -> (Option<Act>, bool) {
    let mut act = None;
    let view = &wb.app.extensions;
    ui.add_space(12.0);
    section_title(ui, t.ext_online, colors);
    ui.add_space(4.0);
    let all: usize = view.indexes().map(|index| index.extensions.len()).sum();
    if all >= SEARCH_FROM {
        let search = egui::TextEdit::singleline(&mut fields.search);
        let search = search.hint_text(t.ext_search).desired_width(f32::INFINITY);
        let named = || WidgetInfo::labeled(egui::Role::TextInput, true, t.ext_search);
        ui.add(search).widget_info(named);
        ui.add_space(4.0);
    }
    // What was typed before the field went filters nothing.
    let search = match all >= SEARCH_FROM {
        true => fields.search.trim(),
        false => "",
    };
    let searches = !search.is_empty();
    let mut found = 0;
    if view.online_job.is_some() {
        busy(ui, t.ext_online_reading, colors);
    } else {
        match &view.online {
            Some(Ok(index)) => {
                let wanted = wanted(wb, index, search, locale);
                found += wanted.len();
                if !searches || !wanted.is_empty() {
                    act = offers(wb, ui, &wanted, None, locale, colors);
                }
            }
            read => {
                if let Some(Err(why)) = read {
                    unread(ui, why, colors, t);
                }
                let hint = fill(t.ext_online_hint, &[&host(&view.online_url)]);
                ui.label(RichText::new(hint).color(colors.text_muted).small());
                ui.add_space(4.0);
                if ui
                    .button(RichText::new(t.ext_online_look).strong())
                    .clicked()
                {
                    act = Some(Act::LookOnline);
                }
            }
        }
    }
    for one in &view.added.list {
        let read = one.read.as_ref().filter(|_| one.job.is_none());
        let wanted = match read {
            Some(Ok(index)) => wanted(wb, index, search, locale),
            _ => Vec::new(),
        };
        found += wanted.len();
        // A search shows only the catalogs that have something for it.
        if searches && wanted.is_empty() && matches!(read, Some(Ok(_))) {
            continue;
        }
        ui.add_space(10.0);
        if title(ui, &one.url, colors, t) {
            act = Some(Act::RemoveCatalog(one.url.clone()));
        }
        match (&one.job, &one.read) {
            (Some(_), _) => busy(ui, t.ext_online_reading, colors),
            (None, Some(Ok(_))) => {
                let from = Some(one.url.as_str());
                act = offers(wb, ui, &wanted, from, locale, colors).or(act);
            }
            (None, Some(Err(why))) => unread(ui, why, colors, t),
            (None, None) => {
                ui.label(RichText::new(t.ext_cat_unread).color(colors.text_muted));
            }
        }
    }
    let reading = view.online_job.is_some() || view.added.list.iter().any(|one| one.job.is_some());
    if searches && found == 0 && !reading {
        ui.label(RichText::new(t.ext_search_none).color(colors.text_muted));
    }
    let changed = add(wb, ui, fields, colors, t, &mut act);
    (act, changed)
}

/// Where an added catalog is, and what takes it off the list, on one line: its
/// button is not under one of its extensions. Whether it is to be removed.
fn title(ui: &mut Ui, url: &str, colors: &Palette, t: &Strings) -> bool {
    let name = place(url);
    ui.horizontal(|ui| {
        let sides = egui::Layout::right_to_left(egui::Align::Center);
        ui.with_layout(sides, |ui| {
            let remove = ui.small_button(t.ext_cat_remove);
            remove.widget_info(|| {
                let name = format!("{} {name}", t.ext_cat_remove);
                WidgetInfo::labeled(egui::Role::Button, true, name)
            });
            let removed = remove.on_hover_text(t.ext_cat_remove_hint).clicked();
            let rest = egui::Layout::left_to_right(egui::Align::Center);
            ui.with_layout(rest, |ui| {
                let title = RichText::new(format!("{} {name}", icons::GLOBE)).strong();
                ui.add(egui::Label::new(title.color(colors.text)).truncate())
                    .on_hover_text(url);
            });
            removed
        })
        .inner
    })
    .inner
}

/// Why a catalog could not be read.
fn unread(ui: &mut Ui, why: &str, colors: &Palette, t: &Strings) {
    let text = fill(t.ext_online_error, &[&t.plain(why)]);
    let text = RichText::new(format!("{} {text}", icons::WARNING));
    ui.add(egui::Label::new(text.color(colors.warning).small()).wrap());
    ui.add_space(4.0);
}

/// Where the address of a catalog is typed; whether it changed.
fn add(
    wb: &Workbench,
    ui: &mut Ui,
    fields: &mut Fields,
    colors: &Palette,
    t: &Strings,
    act: &mut Option<Act>,
) -> bool {
    ui.add_space(12.0);
    let lead = RichText::new(t.ext_cat_lead);
    ui.label(lead.color(colors.text_muted).small());
    ui.add_space(4.0);
    let typed = egui::TextEdit::singleline(&mut fields.typed);
    let typed = typed
        .hint_text(t.ext_cat_address)
        .desired_width(f32::INFINITY);
    let field = ui.add(typed);
    field.widget_info(|| WidgetInfo::labeled(egui::Role::TextInput, true, t.ext_cat_address));
    let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    if let Some(wrong) = wb.app.extensions.added.wrong {
        let why = match wrong {
            Wrong::Address(BadAddress::NotHttps) => t.ext_cat_https.to_owned(),
            Wrong::Address(BadAddress::NotPlain) => t.ext_cat_plain.to_owned(),
            Wrong::There => t.ext_cat_there.to_owned(),
            Wrong::Many => fill(t.ext_cat_many, &[&MOST]),
        };
        let why = RichText::new(format!("{} {why}", icons::WARNING));
        ui.add(egui::Label::new(why.color(colors.warning).small()).wrap());
    }
    ui.add_space(4.0);
    let may = !fields.typed.trim().is_empty();
    let button = egui::Button::new(t.ext_cat_add);
    if ui.add_enabled(may, button).clicked() || (enter && may) {
        *act = Some(Act::AddCatalog);
    }
    field.changed()
}

/// What a catalog has that is not here yet, and that a search finds.
fn wanted<'a>(wb: &Workbench, index: &'a Index, search: &str, locale: &str) -> Vec<&'a Entry> {
    let view = &wb.app.extensions;
    let library = view.library.as_ref();
    let mut entries: Vec<&Entry> = index
        .offered()
        .filter(|e| {
            let Some(version) = e.semver() else {
                return false;
            };
            // What is installed is updated from its card; what comes with
            // VYRON, at this version or a later one, is not offered again.
            let installed = library.and_then(|l| l.get(&e.id));
            let here = installed.is_some_and(|i| !i.modified || i.manifest.version >= version);
            let mut with_vyron = view.catalog.iter().flatten();
            let with_vyron =
                with_vyron.any(|p| p.manifest.id == e.id && p.manifest.version >= version);
            !here && !with_vyron && is_wanted(search, e, locale)
        })
        .collect();
    entries.sort_by_key(|e| e.category);
    entries
}

/// The extensions a catalog offers, `from` one that was added.
fn offers(
    wb: &Workbench,
    ui: &mut Ui,
    entries: &[&Entry],
    from: Option<&str>,
    locale: &str,
    colors: &Palette,
) -> Option<Act> {
    let mut act = None;
    let t = wb.strings();
    let library = wb.app.extensions.library.as_ref();
    let mut last = None;
    for e in entries.iter().take(MOST_SHOWN) {
        category(ui, &mut last, e.category, colors, t);
        card(ui, colors, ("vyron-ext-online", from, &e.id), |ui| {
            entry(ui, e, locale, colors, t);
            ui.add_space(6.0);
            let installed = library.and_then(|l| l.get(&e.id));
            let get = Get {
                id: &e.id,
                name: e.name_in(locale),
                label: match installed {
                    Some(_) => fill(t.ext_update, &[&e.version]),
                    None => t.ext_install.to_owned(),
                },
                waits: e.api.to_update(API).map(|side| (side, e.api)),
                may: true,
            };
            if get.button(ui, wb, colors, t) {
                act = Some(Act::Download(Box::new((*e).clone())));
            }
        });
    }
    let more = entries.len().saturating_sub(MOST_SHOWN);
    if more > 0 {
        let more = fill(t.ext_cat_more, &[&t.count(more)]);
        ui.label(RichText::new(more).color(colors.text_muted));
    }
    if entries.is_empty() {
        ui.label(RichText::new(t.ext_online_none).color(colors.text_muted));
    }
    act
}
