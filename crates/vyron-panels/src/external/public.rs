//! The public list of agents, in the settings: read when the person asks for
//! it, and one of them installed after a yes. Then its form is filled, as for
//! one found on the computer: the person checks it, and saves it.

use super::small;
use egui::{Hyperlink, RichText, TextEdit, Ui};
use std::path::PathBuf;
use vyron_agent::public::{Doing, How, Offer, Trouble};
use vyron_core::i18n::fill;
use vyron_core::{Strings, folded};
use vyron_panel::look::Palette;
use vyron_panel::task::{Ended, Task};

/// What reads the list.
pub type Reads = Task<Result<Vec<Offer>, Trouble>>;
/// What installs an agent.
pub type Installs = Task<Result<PathBuf, Trouble>, Doing>;

/// The list, while it is open.
#[derive(Default)]
pub struct Public {
    list: Option<Result<Vec<Offer>, Trouble>>,
    reading: Option<Reads>,
    search: String,
    /// The one the person is asked about, by its id.
    sure: Option<String>,
    installing: Option<(Offer, Installs, Option<Doing>)>,
    trouble: Option<Trouble>,
}

/// What a click in it asks.
pub(super) enum Click {
    Read,
    Install(Box<Offer>),
    Close,
}

fn text(trouble: &Trouble, t: &Strings) -> String {
    match trouble {
        Trouble::Net(why) => fill(t.xp_bad_net, &[why]),
        Trouble::Print => t.xp_bad_print.to_owned(),
        Trouble::Large => t.xp_bad_large.to_owned(),
        Trouble::NoNpm => t.xp_bad_npm.to_owned(),
        Trouble::Install(why) => fill(t.xp_bad_install, &[why]),
        Trouble::NoProgram => t.xp_bad_program.to_owned(),
        Trouble::Disk(why) => fill(t.xp_bad_disk, &[why]),
        Trouble::Stopped => t.xp_stopped.to_owned(),
    }
}

impl Public {
    /// The list is being read.
    pub fn reads(&mut self, work: Reads) {
        self.reading = Some(work);
        self.list = None;
    }

    #[cfg(test)]
    pub(super) fn is_read(&self) -> bool {
        self.list.is_some()
    }

    /// This one is being installed.
    pub fn installs(&mut self, offer: Offer, work: Installs) {
        self.installing = Some((offer, work, None));
        self.trouble = None;
    }

    /// Takes what came. The agent just installed, with its program.
    pub(super) fn poll(&mut self) -> Option<(Offer, PathBuf)> {
        if let Some(ended) = self.reading.as_mut().and_then(Task::poll) {
            self.reading = None;
            self.list = Some(match ended {
                Ended::Done(list) => list,
                Ended::Lost => Err(Trouble::Net(String::new())),
            });
        }
        let (_, work, doing) = self.installing.as_mut()?;
        if let Some(last) = work.items().pop() {
            *doing = Some(last);
        }
        let ended = work.poll()?;
        let (offer, _, _) = self.installing.take()?;
        match ended {
            Ended::Done(Ok(program)) => return Some((offer, program)),
            Ended::Done(Err(why)) => self.trouble = Some(why),
            Ended::Lost => self.trouble = Some(Trouble::Install(String::new())),
        }
        None
    }

    pub(super) fn show(&mut self, ui: &mut Ui, t: &Strings, colors: &Palette) -> Option<Click> {
        let mut click = None;
        ui.label(RichText::new(t.xp_title).strong().color(colors.text));
        if let Some((offer, work, doing)) = &self.installing {
            let what = format!("{} {}", offer.name, offer.version);
            ui.horizontal_wrapped(|ui| {
                ui.spinner();
                ui.label(what);
                let said = match doing {
                    Some(Doing::Downloads(here, Some(all))) => {
                        let (here, all) = (t.size(*here), t.size(*all));
                        fill(t.xp_downloading, &[&format!("{here} / {all}")])
                    }
                    Some(Doing::Downloads(here, None)) => fill(t.xp_downloading, &[&t.size(*here)]),
                    Some(Doing::Installs) => t.xp_installing.to_owned(),
                    None => t.xp_starting.to_owned(),
                };
                small(ui, said, colors.text_muted);
                if work.stopping() {
                    small(ui, t.xa_stopping, colors.text_muted);
                } else if ui.button(t.po_stop).clicked() {
                    work.stop();
                }
            });
            return None;
        }
        if let Some(trouble) = &self.trouble {
            small(ui, text(trouble, t), colors.error);
        }
        let list = match &self.list {
            Some(Ok(list)) => list,
            Some(Err(why)) => {
                small(ui, text(why, t), colors.error);
                ui.horizontal(|ui| {
                    if ui.button(t.xp_again).clicked() {
                        click = Some(Click::Read);
                    }
                    if ui.button(t.xp_close).clicked() {
                        click = Some(Click::Close);
                    }
                });
                return click;
            }
            None => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    small(ui, t.xp_reading, colors.text_muted);
                });
                return None;
            }
        };
        ui.horizontal(|ui| {
            let search = TextEdit::singleline(&mut self.search);
            ui.add(search.hint_text(t.xp_search).desired_width(260.0));
            if ui.button(t.xp_close).clicked() {
                click = Some(Click::Close);
            }
        });
        let words = folded(&self.search);
        let has = |offer: &&Offer| {
            let all = folded(&format!("{} {} {}", offer.name, offer.id, offer.about));
            words.split_whitespace().all(|word| all.contains(word))
        };
        let mut any = false;
        for offer in list.iter().filter(has) {
            any = true;
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(&offer.name).strong().color(colors.text));
                let mut said = offer.version.clone();
                if !offer.license.is_empty() {
                    said = format!("{said} · {}", offer.license);
                }
                small(ui, said, colors.text_muted);
                if let Some(page) = &offer.page {
                    let page = Hyperlink::from_label_and_url(t.xp_page, page);
                    ui.add(page.open_in_new_tab(true));
                }
            });
            small(ui, &offer.about, colors.text_muted);
            let Some(how) = &offer.how else {
                small(ui, t.xp_not_here, colors.text_muted);
                continue;
            };
            if self.sure.as_deref() != Some(&offer.id) {
                if ui.button(t.xp_install).clicked() {
                    self.sure = Some(offer.id.clone());
                    self.trouble = None;
                }
                continue;
            }
            let from = how.from();
            let (from, proof) = match how {
                How::File { print, .. } => (
                    fill(t.xp_from_file, &[&from]),
                    if print.is_some() {
                        t.xp_print
                    } else {
                        t.xp_no_print
                    },
                ),
                How::Npm(_) => (fill(t.xp_from_npm, &[&from]), t.xp_npm_print),
            };
            small(
                ui,
                fill(t.xp_sure, &[&offer.name, &offer.version]),
                colors.text,
            );
            small(ui, format!("{from} {proof}"), colors.text);
            small(ui, t.xp_rights, colors.warning);
            ui.horizontal(|ui| {
                if ui.button(t.xp_go).clicked() {
                    click = Some(Click::Install(Box::new(offer.clone())));
                }
                if ui.button(t.cancel).clicked() {
                    self.sure = None;
                }
            });
        }
        if !any {
            small(ui, t.xp_none, colors.text_muted);
        }
        click
    }
}
