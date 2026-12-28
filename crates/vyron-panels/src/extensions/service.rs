//! The key of the service an extension talks to: given once in a window of
//! VYRON, kept in the keychain of the system, and put by VYRON in what leaves.
//! It goes with the address it was given for: an extension that changes its
//! address has to be given one again.

use egui::{RichText, TextEdit, Ui};
use std::collections::BTreeMap;
use std::sync::Arc;
use vyron_core::i18n::{Strings, fill};
use vyron_extensions::service::Network;
use vyron_extensions::{Manifest, Reach, Service, Talk};
use vyron_panel::look::Palette;
use vyron_panel::task::{Ended, Repaint, Task};
use vyron_settings::{Drawer, Safe};

/// The name of the key of a service in the keychain.
fn place(id: &str, service: &Service) -> String {
    format!("{id} {}", service.address)
}

/// How the extensions talk to their services.
pub struct Services {
    /// What makes their requests.
    pub reach: Arc<dyn Reach>,
    /// The keys the keychain could not keep, by their place: until VYRON
    /// closes.
    now: BTreeMap<String, String>,
    /// The key being asked for.
    pub asking: Option<Asking>,
    /// Keys being forgotten, with what they were for.
    leaving: Vec<Task<()>>,
}

impl Default for Services {
    fn default() -> Services {
        Services {
            reach: Arc::new(Network),
            now: BTreeMap::new(),
            asking: None,
            leaving: Vec::new(),
        }
    }
}

/// What a command needs to talk to its service, still to be read from the
/// keychain.
#[derive(Clone)]
pub struct Caller {
    reach: Arc<dyn Reach>,
    now: Option<String>,
    kept: Option<(Drawer, String)>,
}

impl Caller {
    /// Reads the key. In the background: the keychain can wait for the person.
    pub fn talk(self) -> Talk {
        let kept = || match self.kept.map(|(drawer, place)| drawer.read(&place)) {
            Some(Safe::Found(key)) => Some(key),
            _ => None,
        };
        Talk {
            key: self.now.or_else(kept),
            reach: self.reach,
        }
    }
}

impl Services {
    /// What an extension needs to talk to its service; none when it has none.
    pub fn caller(&self, m: &Manifest, drawer: impl FnOnce() -> Drawer) -> Option<Caller> {
        let service = m.service.as_ref()?;
        let place = service.key.as_ref().map(|_| place(&m.id, service));
        Some(Caller {
            reach: self.reach.clone(),
            now: place.as_ref().and_then(|p| self.now.get(p).cloned()),
            kept: place.map(|place| (drawer(), place)),
        })
    }

    /// Asks the person for the key of the service of an extension, if it needs
    /// one.
    pub fn ask(&mut self, m: &Manifest, locale: &str, drawer: Drawer, repaint: &Repaint) {
        let Some(service) = m.service.as_ref().filter(|service| service.key.is_some()) else {
            return;
        };
        let place = place(&m.id, service);
        let there = drawer.clone();
        let at = place.clone();
        let read = Task::spawn("vyron-extension-key", repaint, move |_| there.read(&at));
        self.asking = Some(Asking {
            name: m.name_in(locale).to_owned(),
            host: service.address.host().to_owned(),
            typed: String::new(),
            chain: Chain::Reading,
            now: self.now.contains_key(&place),
            drawn: false,
            job: Some(Job::Read(read)),
            drawer,
            place,
        });
    }

    /// Forgets the key of an extension that goes, or that changes its address.
    pub fn forget(&mut self, m: &Manifest, drawer: Drawer, repaint: &Repaint) {
        self.leaving.retain_mut(|task| task.poll().is_none());
        let Some(service) = m.service.as_ref().filter(|service| service.key.is_some()) else {
            return;
        };
        let place = place(&m.id, service);
        self.now.remove(&place);
        let task = Task::spawn("vyron-extension-key", repaint, move |_| {
            // One that cannot be reached holds a key nothing asks for any more.
            let _ = drawer.keep(&place, None);
        });
        self.leaving.push(task);
    }

    /// Whether the keychain has still to answer.
    pub fn is_busy(&self) -> bool {
        let asked = self.asking.as_ref().is_some_and(|a| a.job.is_some());
        asked || !self.leaving.is_empty()
    }

    /// Takes what the keychain answered: something to tell the person.
    pub fn poll(&mut self) -> Option<News> {
        self.leaving.retain_mut(|task| task.poll().is_none());
        let asking = self.asking.as_mut()?;
        let name = asking.name.clone();
        match asking.job.as_mut()? {
            Job::Read(job) => {
                let said = job.poll()?;
                asking.job = None;
                asking.chain = match said {
                    Ended::Done(Safe::Found(_)) => Chain::Holds,
                    Ended::Done(Safe::Absent) => Chain::Empty,
                    Ended::Done(Safe::NoKeychain) => Chain::Missing,
                    Ended::Done(Safe::Locked) | Ended::Lost => Chain::Locked,
                };
                None
            }
            Job::Keep(job) => {
                let kept = matches!(job.poll()?, Ended::Done(true));
                let asking = self.asking.take()?;
                if kept {
                    self.now.remove(&asking.place);
                    return Some(News::Kept(name));
                }
                let key = asking.typed.trim().to_owned();
                self.now.insert(asking.place, key);
                Some(News::ForNow)
            }
            Job::Forget(job) => {
                let gone = matches!(job.poll()?, Ended::Done(true));
                let asking = self.asking.take()?;
                self.now.remove(&asking.place);
                Some(match gone {
                    true => News::Forgotten(name),
                    false => News::Still,
                })
            }
        }
    }
}

/// What came of a key, for the person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum News {
    /// It is in the keychain: of which extension.
    Kept(String),
    /// The keychain did not take it: it serves until VYRON closes.
    ForNow,
    /// It is forgotten: of which extension.
    Forgotten(String),
    /// The keychain did not forget it.
    Still,
}

impl News {
    /// It, in the language of the person, and whether it went wrong.
    pub fn told(&self, t: &Strings) -> (String, bool) {
        match self {
            News::Kept(name) => (fill(t.ext_key_done, &[name]), false),
            News::ForNow => (t.ext_key_for_now.to_owned(), true),
            News::Forgotten(name) => (fill(t.ext_key_gone, &[name]), false),
            News::Still => (t.ext_key_still.to_owned(), true),
        }
    }
}

/// What the keychain has of a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Chain {
    /// It has not answered yet.
    Reading,
    /// It holds one.
    Holds,
    /// It holds none.
    Empty,
    /// It does not open.
    Locked,
    /// There is none on this system.
    Missing,
}

/// What is being asked of the keychain.
enum Job {
    Read(Task<Safe>),
    Keep(Task<bool>),
    Forget(Task<bool>),
}

/// A key being asked for.
pub struct Asking {
    name: String,
    host: String,
    place: String,
    drawer: Drawer,
    typed: String,
    chain: Chain,
    /// Whether one is held until VYRON closes.
    now: bool,
    /// Whether the window was drawn, and its field given the keyboard.
    drawn: bool,
    job: Option<Job>,
}

/// What was clicked in the window of a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Click {
    /// Keep the key typed.
    Keep,
    /// Forget the one there.
    Forget,
    /// Leave all as it is.
    Cancel,
}

impl Asking {
    /// What the window is about.
    pub fn title(&self, t: &Strings) -> String {
        fill(t.ext_key_title, &[&self.name])
    }

    fn is_busy(&self) -> bool {
        self.job.is_some()
    }

    /// Does what was clicked; whether the window closes now.
    pub fn does(&mut self, click: Click, repaint: &Repaint) -> bool {
        let (drawer, place) = (self.drawer.clone(), self.place.clone());
        let key = self.typed.trim().to_owned();
        match click {
            Click::Cancel => return true,
            _ if self.is_busy() => {}
            Click::Keep if key.is_empty() => {}
            Click::Keep => {
                let keep = move |_: &_| drawer.keep(&place, Some(&key)).is_ok();
                let task = Task::spawn("vyron-extension-key", repaint, keep);
                self.job = Some(Job::Keep(task));
            }
            Click::Forget => {
                let forget = move |_: &_| drawer.keep(&place, None).is_ok();
                let task = Task::spawn("vyron-extension-key", repaint, forget);
                self.job = Some(Job::Forget(task));
            }
        }
        false
    }
}

/// The window of a key, under its title.
pub fn key(ui: &mut Ui, asking: &mut Asking, colors: &Palette, t: &Strings) -> Option<Click> {
    let mut clicked = None;
    let lead = fill(t.ext_key_lead, &[&asking.host]);
    ui.label(RichText::new(lead).color(colors.text));
    ui.add_space(8.0);
    let warning = match asking.chain {
        Chain::Locked => Some(t.ext_key_locked),
        Chain::Missing => Some(t.ext_key_nowhere),
        _ => None,
    };
    if let Some(warning) = warning {
        ui.label(RichText::new(warning).color(colors.warning).small());
        ui.add_space(6.0);
    }
    let held = asking.chain == Chain::Holds || asking.now;
    let hint = match (asking.chain, held) {
        (Chain::Reading, _) => t.ext_key_reading,
        (_, true) => t.ext_key_replace,
        (_, false) => t.ext_key_paste,
    };
    let busy = asking.is_busy();
    let name = asking.title(t);
    let field = TextEdit::singleline(&mut asking.typed)
        .id(egui::Id::unique("vyron-extension-key-field"))
        .password(true)
        .hint_text(hint)
        .desired_width(f32::INFINITY);
    let field = ui.add_enabled(!busy, field);
    field.widget_info(|| egui::WidgetInfo::labeled(egui::Role::PasswordInput, true, &name));
    // Ready for the key to be pasted, once the keychain has answered.
    if !busy && !asking.drawn {
        asking.drawn = true;
        field.request_focus();
    }
    if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
        clicked = Some(Click::Keep);
    }
    ui.add_space(12.0);
    ui.horizontal_wrapped(|ui| {
        let typed = !asking.typed.trim().is_empty();
        let keep = egui::Button::new(RichText::new(t.ext_key_keep).strong());
        if ui.add_enabled(typed && !busy, keep).clicked() {
            clicked = Some(Click::Keep);
        }
        if held && !busy && ui.button(t.ext_key_forget).clicked() {
            clicked = Some(Click::Forget);
        }
        if ui.button(t.cancel).clicked() {
            clicked = Some(Click::Cancel);
        }
    });
    clicked
}

#[cfg(test)]
mod tests;
