//! The files the person joins to the page of a release.

use egui::{RichText, Ui};
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::paths::{name_of, real};
use vyron_filesystem::is_private;
use vyron_forge::releases::{self, name_there};
use vyron_forge::{Fault, releases::Failed};
use vyron_panel::chrome::icon_button;
use vyron_panel::icons;
use vyron_panel::look::Palette;
use vyron_platform_core::permission::{Actor, Answer, Wish, decide};

/// A file that goes with the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Joined {
    path: PathBuf,
    /// Its name there.
    name: String,
    size: u64,
}

impl Joined {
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

/// Shows them, each with a way to leave it out.
pub(super) fn draw(files: &mut Vec<Joined>, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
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
    }
    if let Some(at) = out {
        files.remove(at);
    }
}

/// How far the sending is, seen from the window.
#[derive(Default)]
struct Far {
    at: AtomicUsize,
    bytes: AtomicU64,
    stop: AtomicBool,
}

/// The files on their way.
#[derive(Clone)]
pub(super) struct Sending {
    pub(super) files: Vec<Joined>,
    far: Arc<Far>,
}

impl Sending {
    pub(super) fn new(files: Vec<Joined>) -> Sending {
        let far = Arc::default();
        Sending { files, far }
    }

    /// Makes the page with them.
    pub(super) fn publish(
        &self,
        publisher: &dyn releases::Publisher,
        release: releases::Release,
    ) -> Result<releases::Shown, Failed> {
        let opens: Vec<_> = self.files.iter().map(open).collect();
        let files = self.files.iter().zip(&opens);
        let files: Vec<_> = files
            .map(|(file, open)| releases::File {
                name: &file.name,
                size: file.size,
                open,
            })
            .collect();
        publisher.publish(release, &files, &|at, bytes| {
            self.far.at.store(at, Ordering::Relaxed);
            self.far.bytes.store(bytes, Ordering::Relaxed);
            !self.far.stop.load(Ordering::Relaxed)
        })
    }

    /// Why there is no page, in words: `why` is that of the fault.
    pub(super) fn failed(&self, failed: &Failed, there: &str, why: &str, t: &Strings) -> String {
        let mut text = match failed
            .file
            .filter(|_| !self.is_stopped())
            .and_then(|at| self.files.get(at))
        {
            None => why.to_owned(),
            Some(file) => {
                let why = match failed.fault {
                    Fault::NotNow => fill(t.nv_page_file_refused, &[&there]),
                    Fault::Status(413) => fill(t.nv_page_file_big, &[&there]),
                    _ => why.to_owned(),
                };
                fill(t.nv_page_not_arrived, &[&file.name, &why])
            }
        };
        if failed.left {
            text.push(' ');
            text.push_str(&fill(t.nv_page_left, &[&there]));
        }
        text
    }

    /// Whether the person asked to stop.
    pub(super) fn is_stopped(&self) -> bool {
        self.far.stop.load(Ordering::Relaxed)
    }

    pub(super) fn draw(&self, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
        let at = self.far.at.load(Ordering::Relaxed);
        let Some(file) = self.files.get(at) else {
            return;
        };
        let sent = self.far.bytes.load(Ordering::Relaxed).min(file.size);
        let of = [
            &file.name as &dyn std::fmt::Display,
            &t.size(sent),
            &t.size(file.size),
        ];
        ui.label(RichText::new(fill(t.nv_page_sending, &of)).color(colors.text));
        let part = sent as f32 / file.size as f32;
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

fn open(file: &Joined) -> impl Fn() -> std::io::Result<Box<dyn Read>> {
    let path = file.path.clone();
    move || Ok(Box::new(File::open(&path)?) as Box<dyn Read>)
}
