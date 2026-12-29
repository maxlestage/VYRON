//! A file that was downloaded: its checksums, then what its author gave with
//! it, a list of prints and signatures. In the background: it may be large.

use crate::toolkit::beside::{self, Says};
use crate::toolkit::hashes::{self, Sums};
use egui::{ProgressBar, RichText, Ui};
use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::Duration;
use vyron_artifacts::{Told, told};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_git::signing::Signers;
use vyron_panel::icons::{CHECK, CLOSE, INFO, WARNING};
use vyron_panel::look::Palette;
use vyron_panel::task::{Ended, Repaint, Task};
use vyron_understand::signing::Unsigned;
use vyron_understand::signing::check::{Seen, kind_of, of_whom};

/// The lists and signatures looked at: a folder of downloads may hold those of
/// many other files.
const MOST: usize = 6;

/// What one of the files beside it says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Said {
    /// A list of prints, by its name.
    List(String, Says),
    /// The signature of this file, the one read or a list, and what it is
    /// worth.
    Signed(String, Result<Seen, Unsigned>),
    /// How the file was made, as another one says it, by its name.
    Made(String, Told, Worth),
}

/// What the file that says how others were made is worth.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Worth {
    /// Someone the person knows signed it, or the list that holds it.
    Signed,
    /// Nobody they know did.
    Nobody,
    /// It is not the one of the list.
    Changed,
}

/// What is known of a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Looked {
    /// Its name.
    pub name: String,
    /// Its checksums.
    pub sums: Sums,
    /// What was beside it.
    pub said: Vec<Said>,
}

/// None once it was asked to stop.
type Answer = Result<Option<Looked>, String>;

/// A file being read.
pub struct Reading {
    job: Task<Answer, u64>,
    name: String,
    size: u64,
    read: u64,
}

fn name_of(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

/// The signatures of this file.
fn signed(file: &Path, signers: &Signers, stop: &std::sync::atomic::AtomicBool) -> Vec<Said> {
    let all = beside::signatures(file).into_iter();
    let of = |signature: PathBuf| {
        let kind = kind_of(&signature)?;
        let seen = of_whom((file, &signature, kind), signers, stop);
        Some(Said::Signed(name_of(file), seen))
    };
    all.filter_map(of).collect()
}

/// How the file was made, when something beside it says so.
fn made(
    file: &Path,
    sums: &Sums,
    said: &[Said],
    signed: impl Fn(&Path) -> Vec<Said>,
) -> Option<Said> {
    let (path, text) = beside::provenance(file).filter(|(path, _)| path != file)?;
    let told = told(&text, &sums.sha256)?;
    // It is a file as the others: the lists know it, and may be signed.
    let lists = beside::lists(&path, &hashes::sums(text.as_bytes()));
    let known = |of: &str, said: &[Said]| {
        let by = |one: &Said| matches!(one, Said::Signed(by, Ok(Seen::Known { .. })) if by == of);
        let broken = |one: &Said| matches!(one, Said::Signed(by, Ok(Seen::Broken)) if by == of);
        said.iter().any(by) && !said.iter().any(broken)
    };
    let own = signed(&path);
    let name = name_of(&path);
    let holds = |list: &beside::List| list.says == Says::Same && known(&name_of(&list.path), said);
    let broken = |one: &Said| matches!(one, Said::Signed(_, Ok(Seen::Broken)));
    let other = lists.iter().any(|list| list.says == Says::Other);
    let worth = if other || own.iter().any(broken) {
        Worth::Changed
    } else if known(&name, &own) || lists.iter().any(holds) {
        Worth::Signed
    } else {
        Worth::Nobody
    };
    Some(Said::Made(name, told, worth))
}

impl Reading {
    /// Starts reading this file.
    pub fn start(path: PathBuf, repaint: &Repaint) -> Reading {
        let name = name_of(&path);
        let size = std::fs::metadata(&path).map_or(0, |it| it.len());
        let job = Task::spawn("vyron-toolkit-file", repaint, move |worker| {
            let wrong = |e: std::io::Error| format!("{}: {e}", path.display());
            let mut file = File::open(&path).map_err(wrong)?;
            let sums = hashes::sums_of(&mut file, &mut |read| {
                worker.send(read);
                !worker.stopped()
            });
            let Some(sums) = sums.map_err(wrong)? else {
                return Ok(None);
            };
            let (signers, stop) = (Signers::of_the_person(), worker.stop_flag());
            let mut said = signed(&path, &signers, stop);
            for list in beside::lists(&path, &sums).into_iter().take(MOST) {
                let proves = list.says != Says::Other;
                said.push(Said::List(name_of(&list.path), list.says));
                if proves {
                    said.extend(signed(&list.path, &signers, stop));
                }
            }
            // Two signatures that say the same are one.
            said.dedup();
            let signed = |path: &Path| signed(path, &signers, stop);
            said.extend(made(&path, &sums, &said, signed));
            let name = name_of(&path);
            Ok((!worker.stopped()).then_some(Looked { name, sums, said }))
        });
        Reading {
            job,
            name,
            size,
            read: 0,
        }
    }

    /// How it ended, once.
    pub fn poll(&mut self) -> Option<Ended<Answer>> {
        if let Some(read) = self.job.items().last() {
            self.read = *read;
        }
        self.job.poll()
    }

    /// Asks it to stop.
    pub fn stop(&self) {
        self.job.stop();
    }

    /// How far it is, and a button to stop it.
    pub fn draw(&self, ui: &mut Ui, t: &'static Strings) {
        let read = self.read.min(self.size);
        let of = [&self.name as &dyn std::fmt::Display, &t.size(read)];
        ui.label(fill(t.tk_dl_reading, &[of[0], of[1], &t.size(self.size)]));
        ui.horizontal(|ui| {
            let part = read as f32 / self.size.max(1) as f32;
            ui.add(ProgressBar::new(part).desired_width(360.0));
            let going = !self.job.stopping();
            if ui
                .add_enabled(going, egui::Button::new(t.bf_stop))
                .clicked()
            {
                self.stop();
            }
        });
        ui.ctx().request_repaint_after(Duration::from_millis(200));
    }
}

/// Of whom the file is, when what is beside it proves it.
fn proved<'a>(name: &str, said: &'a [Said]) -> Option<&'a str> {
    let bad = said.iter().any(|one| {
        matches!(
            one,
            Said::List(_, Says::Other) | Said::Signed(_, Ok(Seen::Broken))
        )
    });
    let known = said.iter().find_map(|one| match one {
        Said::Signed(of, Ok(Seen::Known { who, .. })) => Some((of, who)),
        _ => None,
    });
    let (of, who) = known.filter(|_| !bad)?;
    let listed = |one: &Said| matches!(one, Said::List(list, _) if list == of);
    (of == name || said.iter().any(listed)).then_some(who)
}

fn line(ui: &mut Ui, icon: &str, text: &str, color: egui::Color32) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(icon).color(color));
        ui.add(egui::Label::new(RichText::new(text).color(color)).wrap());
    });
}

/// What a signature is worth, in words.
fn draw_signed(
    ui: &mut Ui,
    (of, seen): (&str, &Result<Seen, Unsigned>),
    t: &'static Strings,
    colors: &Palette,
) {
    let (warning, error) = (colors.warning, colors.error);
    let owner = |who: &Option<String>| match who {
        Some(who) => format!(" {}", fill(t.tk_dl_claims, &[who])),
        None => String::new(),
    };
    match seen {
        Ok(Seen::Known { who, key }) => {
            let text = fill(t.tk_dl_known, &[&of, who, key]);
            line(ui, CHECK, &text, colors.success);
        }
        Ok(Seen::Stranger { who, key }) => {
            let text = fill(t.tk_dl_stranger, &[&of, key]) + &owner(who);
            line(ui, WARNING, &text, warning);
        }
        Ok(Seen::Refused { who, key }) => {
            let text = fill(t.tk_dl_refused, &[&of, key]) + &owner(who);
            line(ui, CLOSE, &text, error);
        }
        Ok(Seen::NoKey(key)) => {
            let text = fill(t.tk_dl_no_key, &[&of, key]);
            line(ui, WARNING, &text, warning);
        }
        Ok(Seen::Broken) => line(ui, CLOSE, &fill(t.tk_dl_broken, &[&of]), error),
        Err(Unsigned::Missing(program)) => {
            let text = fill(t.tk_dl_no_program, &[&of, program]);
            line(ui, WARNING, &text, warning);
        }
        Err(Unsigned::Failed(why)) => {
            line(ui, WARNING, &fill(t.tk_dl_failed, &[&of, why]), warning);
        }
        Err(Unsigned::Stopped) => {}
    }
}

/// How the file was made, in words.
fn draw_made(
    ui: &mut Ui,
    (of, told, worth): (&str, &Told, Worth),
    t: &'static Strings,
    colors: &Palette,
) {
    if worth == Worth::Changed {
        let text = fill(t.tk_dl_made_changed, &[&of]);
        line(ui, CLOSE, &text, colors.error);
        return;
    }
    let commands = match &told.commands[..] {
        [] => t.tk_dl_made_nothing.to_owned(),
        commands => commands.join(" ; "),
    };
    let mut text = match (&told.commit, &told.project) {
        (Some(commit), Some(project)) => fill(t.tk_dl_made, &[commit, project, &commands]),
        _ => fill(t.tk_dl_made_unknown, &[&commands]),
    };
    if let Some(system) = &told.system {
        text = format!("{text} ({system})");
    }
    let (icon, color) = match worth {
        Worth::Signed => (CHECK, colors.text),
        _ => (INFO, colors.text_muted),
    };
    line(ui, icon, &text, color);
    if told.unsaved > 0 {
        let unsaved = usize::try_from(told.unsaved).unwrap_or(usize::MAX);
        let text = fill(t.tk_dl_made_more, &[&t.count(unsaved)]);
        line(ui, WARNING, &text, colors.warning);
    }
    if worth == Worth::Nobody {
        let text = fill(t.tk_dl_made_nobody, &[&of]);
        line(ui, INFO, &text, colors.text_muted);
    }
}

/// What was found beside a file.
pub fn draw(ui: &mut Ui, looked: &Looked, t: &'static Strings, colors: &Palette) {
    ui.add_space(8.0);
    if looked.said.is_empty() {
        line(ui, INFO, t.tk_dl_none, colors.text_muted);
        return;
    }
    if let Some(who) = proved(&looked.name, &looked.said) {
        let text = fill(t.tk_dl_proved, &[&who]);
        ui.label(RichText::new(text).strong().color(colors.success));
    }
    for one in &looked.said {
        match one {
            Said::List(list, Says::Same) => {
                line(ui, CHECK, &fill(t.tk_dl_same, &[list]), colors.success);
            }
            Said::List(list, Says::Under(name)) => {
                let text = fill(t.tk_dl_under, &[list, name]);
                line(ui, WARNING, &text, colors.warning);
            }
            Said::List(list, Says::Other) => {
                line(ui, CLOSE, &fill(t.tk_dl_other, &[list]), colors.error);
            }
            Said::Signed(of, seen) => draw_signed(ui, (of, seen), t, colors),
            Said::Made(of, told, worth) => draw_made(ui, (of, told, *worth), t, colors),
        }
    }
    let is_signed = |one: &Said| matches!(one, Said::Signed(..));
    let listed = |one: &Said| matches!(one, Said::List(_, Says::Same | Says::Under(_)));
    if looked.said.iter().any(listed) && !looked.said.iter().any(is_signed) {
        line(ui, INFO, t.tk_dl_unsigned, colors.text_muted);
    }
}

#[cfg(test)]
mod tests;
