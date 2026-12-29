//! The files the person joins to the page of a release.

use super::origin::{self, Looked, Seen};
use super::sums::{self, SUMS, Same};
use egui::{RichText, Ui};
use std::fmt::Display;
use std::fs::File;
use std::io::{self, Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use vyron_artifacts::PROVENANCE;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::paths::{name_of, real};
use vyron_filesystem::is_private;
use vyron_forge::releases::{self, name_there};
use vyron_forge::{Fault, releases::Failed};
use vyron_git::signing::SigningKey;
use vyron_panel::chrome::icon_button;
use vyron_panel::icons;
use vyron_panel::look::Palette;
use vyron_platform_core::permission::{Actor, Answer, Wish, decide};
use vyron_understand::signing::{self, Unsigned};

/// A file that goes with the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Joined {
    pub(super) path: PathBuf,
    /// Its name there.
    pub(super) name: String,
    pub(super) size: u64,
    /// How it was made, once it was looked for.
    seen: Option<Option<Seen>>,
}

impl Joined {
    /// How it was made, if VYRON saw it.
    pub(super) fn seen(&self) -> Option<&Seen> {
        self.seen.as_ref()?.as_ref()
    }

    /// The same, to be looked for again.
    pub(super) fn forgets(&mut self) {
        self.seen = None;
    }

    /// This file, or why it does not go there.
    pub(super) fn new(path: &Path, t: &Strings) -> Result<Joined, String> {
        // Under its name, and that of the file a link leads to.
        let path = &real(path);
        let name = name_of(path);
        let private = is_private(&path.to_string_lossy());
        let sent = Wish::Send {
            private,
            stays_here: false,
        };
        // Everyone who sees the project will have it: there is no question,
        // as there is for what goes to one service.
        if decide(Actor::Tool, &sent, &[]) != Answer::Allowed {
            return Err(fill(t.nv_page_private, &[&name]));
        }
        let told = path.metadata().ok().filter(|told| told.is_file());
        match told.map(|told| told.len()) {
            None | Some(0) => Err(fill(t.nv_page_empty, &[&name])),
            Some(size) => Ok(Joined {
                path: path.clone(),
                name: name_there(&name),
                size,
                seen: None,
            }),
        }
    }
}

/// Adds a file; one of the same name takes the place of the other.
pub(super) fn add(files: &mut Vec<Joined>, file: Joined) {
    match files.iter_mut().find(|one| one.name == file.name) {
        Some(one) => *one = file,
        None => files.push(file),
    }
}

/// Those whose making was not looked for yet.
pub(super) fn unseen(files: &[Joined]) -> Vec<Joined> {
    let unseen = files.iter().filter(|file| file.seen.is_none());
    unseen.cloned().collect()
}

/// Keeps what was found of the files that are still there.
pub(super) fn learn(files: &mut [Joined], found: Vec<Looked>) {
    for (of, seen) in found {
        if let Some(file) = files.iter_mut().find(|file| **file == of) {
            file.seen = Some(seen);
        }
    }
}

/// Shows them, each with a way to leave it out, and where it comes from: `tag`
/// is that of the release.
pub(super) fn draw(
    files: &mut Vec<Joined>,
    tag: &str,
    ui: &mut Ui,
    t: &'static Strings,
    colors: &Palette,
) {
    let mut out = None;
    for (at, file) in files.iter().enumerate() {
        ui.horizontal(|ui| {
            let without = fill(t.nv_page_leave_out, &[&file.name]);
            if icon_button(ui, icons::CLOSE, &without, 20.0, false, colors).clicked() {
                out = Some(at);
            }
            let text = format!("{} · {}", file.name, t.size(file.size));
            ui.label(RichText::new(text).color(colors.text));
        });
        if let Some(seen) = file.seen() {
            origin::draw(ui, seen, tag, t, colors);
        }
    }
    if let Some(at) = out {
        files.remove(at);
    }
}

/// What goes with the files, for whoever wants to check them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Proof {
    /// Whether the list of their prints goes too.
    pub(super) list: bool,
    /// The key that signs this list.
    pub(super) key: Option<SigningKey>,
    /// Whether what is known of their making goes too: the address of the
    /// project, that it names.
    pub(super) origin: Option<String>,
}

/// What is being done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Doing {
    Reading,
    Signing,
    Sending,
}

/// Why there is no page.
pub(super) enum NoPage {
    /// The server did not take it, or a file did not arrive: its name.
    Failed(Failed, Option<String>),
    /// Nothing was sent, for the list could not be signed.
    Unsigned(Unsigned),
}

/// How far the sending is, seen from the window.
#[derive(Default)]
struct Far {
    /// What is done, of which file, and its size.
    now: Mutex<Option<(Doing, String, u64)>>,
    bytes: AtomicU64,
    stop: AtomicBool,
}

impl Far {
    fn now(&self) -> MutexGuard<'_, Option<(Doing, String, u64)>> {
        self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Says how far it is; gives whether to go on.
    fn say(&self, doing: Doing, name: &str, size: u64, bytes: u64) -> bool {
        let mut now = self.now();
        let same = |now: &(Doing, String, u64)| now.0 == doing && now.1 == name;
        if !now.as_ref().is_some_and(same) {
            *now = Some((doing, name.to_owned(), size));
        }
        self.bytes.store(bytes, Ordering::Relaxed);
        !self.stop.load(Ordering::Relaxed)
    }
}

/// What the server is sent: its name, its size, and how it is opened.
type Piece<'a> = (String, u64, Box<dyn Fn() -> io::Result<Box<dyn Read>> + 'a>);

/// The files on their way.
#[derive(Clone)]
pub(super) struct Sending {
    files: Vec<Joined>,
    proof: Proof,
    /// The project.
    root: PathBuf,
    far: Arc<Far>,
}

impl Sending {
    pub(super) fn new(files: Vec<Joined>, mut proof: Proof, root: &Path) -> Sending {
        proof.list &= may_have_a_list(&files);
        proof.origin.take_if(|_| !may_say_the_origin(&files));
        let far = Arc::<Far>::default();
        // There is something to show before it begins.
        if let Some(file) = files.first() {
            let doing = match proof.list || proof.origin.is_some() {
                true => Doing::Reading,
                false => Doing::Sending,
            };
            far.say(doing, &file.name, file.size, 0);
        }
        Sending {
            files,
            proof,
            root: root.to_path_buf(),
            far,
        }
    }

    /// The prints of the files, in their order.
    fn prints(&self) -> Result<Vec<String>, NoPage> {
        let one = |(at, file): (usize, &Joined)| {
            let failed = |fault| {
                let file = Some(file.name.clone());
                NoPage::Failed(
                    Failed {
                        fault,
                        file: Some(at),
                        left: false,
                    },
                    file,
                )
            };
            let said = |bytes| self.far.say(Doing::Reading, &file.name, file.size, bytes);
            let print = File::open(&file.path)
                .and_then(|mut from| sums::print(&mut from, file.size, &said));
            let print = print.map_err(|_| failed(Fault::NoFile))?;
            let print = print.ok_or_else(|| failed(Fault::Stopped))?;
            // What is said of its making is said of what it was then.
            let seen = file.seen().filter(|_| self.proof.origin.is_some());
            if seen.is_some_and(|seen| seen.print != print) {
                return Err(failed(Fault::NoFile));
            }
            Ok(print)
        };
        self.files.iter().enumerate().map(one).collect()
    }

    /// What says where the files come from, the list of all their prints, and
    /// its signature.
    fn lists(&self, mut prints: Vec<String>) -> Result<Vec<(String, Vec<u8>)>, NoPage> {
        let mut all = Vec::new();
        let mut names: Vec<&str> = self.files.iter().map(|file| &*file.name).collect();
        if let Some(project) = &self.proof.origin {
            let said = origin::written(&self.files, project);
            // The list holds it too: it is signed with them.
            names.push(PROVENANCE);
            prints.push(sums::of(&said));
            all.push((PROVENANCE.to_owned(), said));
        }
        if !self.proof.list {
            return Ok(all);
        }
        let list = sums::list(names.into_iter().zip(prints.iter().map(String::as_str)));
        let list = list.into_bytes();
        all.push((SUMS.to_owned(), list.clone()));
        if let Some(key) = &self.proof.key {
            self.far.say(Doing::Signing, SUMS, 0, 0);
            let may = || !self.is_stopped();
            let list = (SUMS, &*list);
            let signature = signing::sign(key, list, &self.root, &may, &self.far.stop);
            let signature = signature.map_err(NoPage::Unsigned)?;
            all.push((format!("{SUMS}{}", signing::ending(key.kind)), signature));
        }
        Ok(all)
    }

    /// Makes the page with them.
    pub(super) fn publish(
        &self,
        publisher: &dyn releases::Publisher,
        release: releases::Release,
    ) -> Result<releases::Shown, NoPage> {
        let (mut prints, mut lists) = (Vec::new(), Vec::new());
        if self.proof.list || self.proof.origin.is_some() {
            prints = self.prints()?;
            lists = self.lists(prints.clone())?;
        }
        let open = |(at, file): (usize, &Joined)| -> Piece {
            let (path, size) = (file.path.clone(), file.size);
            let print = prints.get(at).cloned();
            let open = move || {
                let from = File::open(&path)?;
                Ok(match &print {
                    Some(print) => Box::new(Same::new(from, size, print)) as Box<dyn Read>,
                    None => Box::new(from),
                })
            };
            (file.name.clone(), size, Box::new(open))
        };
        let mut pieces: Vec<Piece> = self.files.iter().enumerate().map(open).collect();
        for (name, content) in lists {
            let size = content.len() as u64;
            let open = move || Ok(Box::new(Cursor::new(content.clone())) as Box<dyn Read>);
            pieces.push((name, size, Box::new(open)));
        }
        let files: Vec<_> = pieces
            .iter()
            .map(|(name, size, open)| releases::File {
                name,
                size: *size,
                open,
            })
            .collect();
        let said = |at: usize, bytes| {
            let (name, size, _) = &pieces[at];
            self.far.say(Doing::Sending, name, *size, bytes)
        };
        let made = publisher.publish(release, &files, &said);
        made.map_err(|failed| {
            let file = failed.file.and_then(|at| pieces.get(at));
            let file = file.map(|(name, ..)| name.clone());
            NoPage::Failed(failed, file)
        })
    }

    /// Whether the person asked to stop.
    pub(super) fn is_stopped(&self) -> bool {
        self.far.stop.load(Ordering::Relaxed)
    }

    pub(super) fn draw(&self, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
        let Some((doing, name, size)) = self.far.now().clone() else {
            return;
        };
        let done = self.far.bytes.load(Ordering::Relaxed).min(size);
        let of = [&name as &dyn Display, &t.size(done), &t.size(size)];
        let text = match doing {
            Doing::Reading => fill(t.nv_page_reading, &of),
            Doing::Sending => fill(t.nv_page_sending, &of),
            // The window of the key may be behind this one.
            Doing::Signing => fill(t.nv_page_signing, &[&name]),
        };
        ui.label(RichText::new(text).color(colors.text));
        let part = match size {
            0 => 0.0,
            size => done as f32 / size as f32,
        };
        ui.add(egui::ProgressBar::new(part).desired_width(360.0));
        let going = !self.is_stopped();
        if ui
            .add_enabled(going, egui::Button::new(t.bf_stop))
            .clicked()
        {
            self.far.stop.store(true, Ordering::Relaxed);
        }
        ui.ctx().request_repaint_after(Duration::from_millis(200));
    }
}

/// Whether a list of their prints can go with these files: there are some, and
/// none is such a list already.
pub(super) fn may_have_a_list(files: &[Joined]) -> bool {
    !files.is_empty() && !files.iter().any(|file| sums::is_ours(&file.name))
}

/// Whether something can be said of the making of these files.
pub(super) fn may_say_the_origin(files: &[Joined]) -> bool {
    let known = files.iter().any(|file| file.seen().is_some());
    known && !files.iter().any(|file| origin::is_ours(&file.name))
}

/// Asks whether what is known of the making of the files goes with them.
pub(super) fn draw_origin(
    says: &mut bool,
    files: &[Joined],
    ui: &mut Ui,
    t: &'static Strings,
    colors: &Palette,
) {
    let label = fill(t.nv_page_origin, &[&PROVENANCE]);
    ui.checkbox(says, label).on_hover_ui(|ui| {
        ui.label(t.nv_page_origin_shown);
        ui.label(RichText::new(origin::shown(files)).monospace().size(12.0));
    });
    let unknown = files.iter().filter(|file| file.seen().is_none());
    let unknown: Vec<&str> = unknown.map(|file| &*file.name).collect();
    if *says && !unknown.is_empty() {
        let text = fill(t.nv_page_origin_without, &[&unknown.join(", ")]);
        ui.indent("vyron-release-origin", |ui| {
            ui.label(RichText::new(text).size(12.0).color(colors.warning));
        });
    }
}

/// Asks what goes with the files. `key` is that of the person, if they have
/// one, and `signs` whether they want it used.
pub(super) fn draw_proof(
    (list, signs): (&mut bool, &mut bool),
    key: Option<&SigningKey>,
    ui: &mut Ui,
    t: &'static Strings,
) {
    ui.checkbox(list, fill(t.nv_page_list, &[&SUMS]));
    if let Some(key) = key.filter(|_| *list) {
        let named = match key.itself() {
            Some(itself) => itself.chars().take(40).collect(),
            None => key.key.clone(),
        };
        ui.indent("vyron-release-key", |ui| {
            ui.checkbox(signs, fill(t.nv_page_sign, &[&named]));
        });
    }
}

/// Why there is no page, in words: `why` says it of a fault.
pub(super) fn told(no: &NoPage, there: &str, why: &str, t: &Strings) -> String {
    let (failed, file) = match no {
        NoPage::Unsigned(Unsigned::Missing(program)) => {
            let why = fill(t.nv_page_no_program, &[program]);
            return fill(t.nv_page_unsigned, &[&why]);
        }
        NoPage::Unsigned(Unsigned::Failed(why)) => return fill(t.nv_page_unsigned, &[why]),
        NoPage::Unsigned(Unsigned::Stopped) => return t.nv_page_stopped.to_owned(),
        NoPage::Failed(failed, file) => (failed, file),
    };
    let mut text = match file {
        Some(name) if failed.fault != Fault::Stopped => {
            let why = match failed.fault {
                Fault::NotNow => fill(t.nv_page_file_refused, &[&there]),
                Fault::Status(413) => fill(t.nv_page_file_big, &[&there]),
                _ => why.to_owned(),
            };
            fill(t.nv_page_not_arrived, &[name, &why])
        }
        _ => why.to_owned(),
    };
    if failed.left {
        text.push(' ');
        text.push_str(&fill(t.nv_page_left, &[&there]));
    }
    text
}
