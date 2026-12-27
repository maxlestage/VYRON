//! Which project the folder open is (`vyron_filesystem::projects`): looked
//! for aside when a folder is opened, so that what VYRON keeps of it is found
//! again wherever it was moved. The question asked when only the person can
//! tell, in the band under the title bar.
//!
//! It says nothing of the trust: the folder is trusted, or not, by its path.

use crate::look::Palette;
use crate::view::Notice;
use crate::workbench::Workbench;
use egui::{Button, RichText, Ui};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_filesystem::projects::{
    Answer, Asked, Git, Known, Project, ProjectId, Question, REGISTER, Register, Trouble,
};
use vyron_panel::task::{Ended, Task};

/// The recent folders noted the first time: the others have the time to be
/// opened again.
const MOST_NOTED: usize = 10;

/// What is known of the projects opened since VYRON started.
#[derive(Default)]
pub(crate) struct Identity {
    /// By folder.
    known: HashMap<PathBuf, Known>,
    work: Vec<Task<Found>>,
    /// The folder open, and what to ask of it.
    question: Option<(PathBuf, Question)>,
}

impl Identity {
    /// Whether a project is still looked for.
    pub(crate) fn is_busy(&self) -> bool {
        !self.work.is_empty()
    }

    /// The project another one may be the follower of, while it is asked.
    pub(crate) fn question(&self) -> Option<&Question> {
        self.question.as_ref().map(|(_, question)| question)
    }
}

/// What a thread found.
struct Found {
    /// The folder looked at; none when it was the recent ones.
    folder: Option<PathBuf>,
    answer: Answer,
    /// The person said it is another project too.
    joined: bool,
    /// It is not the project this window knew there.
    another: bool,
}

impl Workbench {
    /// Which project a folder is. Nothing is kept of one that was not opened.
    pub(crate) fn identity_of(&self, folder: &Path) -> Known {
        let known = self.project.identity.known.get(folder);
        known.cloned().unwrap_or_else(|| Known::at_once(None))
    }

    /// The same, looked at again: another folder can have taken the place of
    /// the one open. What is to be kept, or read, for the project open asks
    /// this first.
    pub(crate) fn identity_now(&mut self, folder: &Path) -> Known {
        let known = self.project.identity.known.contains_key(folder);
        if known && self.open_root().as_deref() == Some(folder) {
            self.find(folder, None, |register, asked, before| {
                match before.filter(|before| before.is_still_in(&asked.folder)) {
                    Some(before) => Answer {
                        project: Some(before),
                        ..Answer::default()
                    },
                    // Or nothing could be kept of it the last time.
                    None => register.project_of(asked),
                }
            });
        }
        self.identity_of(folder)
    }

    /// The folder open, to ask which project it is.
    fn asked(&self, folder: &Path) -> Asked {
        let mut asked = Asked::of(folder);
        asked.online = self.online_id(folder).or_else(|| self.ssh_id(folder));
        // Git runs, and reads the configuration of a repository, only where
        // the person trusts it.
        asked.git = (!self.app.restricted).then_some(Git {
            head: vyron_git::head,
            has: vyron_git::has_commit,
        });
        asked
    }

    /// Looks which project the folder open is, now that whether it is trusted
    /// is known. What needs it waits on its thread.
    pub(crate) fn identify(&mut self, folder: &Path) {
        self.identify_from(folder, None);
    }

    /// The same, for a project that starts from what another one had.
    pub(crate) fn identify_from(&mut self, folder: &Path, from: Option<ProjectId>) {
        self.project.identity.question = None;
        self.find(folder, from, |register, asked, _| {
            register.project_of(asked)
        });
    }

    /// The folder open is trusted now: Git can say more of it.
    pub(crate) fn identify_again(&mut self, folder: &Path) {
        self.find(folder, None, |register, asked, before| {
            let mut answer = register.project_of(asked);
            answer.project = answer.project.or(before);
            answer
        });
    }

    /// Looks for the project of the folder open on a thread: `work` is given
    /// the one known there before. From now on who asks for it waits.
    fn find(
        &mut self,
        folder: &Path,
        from: Option<ProjectId>,
        work: impl FnOnce(&Register, &Asked, Option<Arc<Project>>) -> Answer + Send + 'static,
    ) {
        self.find_or_join(folder, from, |register, asked, before| {
            (work(register, asked, before), false)
        });
    }

    /// The same, when the project may be joined to another one.
    fn find_or_join(
        &mut self,
        folder: &Path,
        from: Option<ProjectId>,
        work: impl FnOnce(&Register, &Asked, Option<Arc<Project>>) -> (Answer, bool) + Send + 'static,
    ) {
        let Some(paths) = &self.paths else {
            return;
        };
        let register = Register::beside(&paths.state);
        let mut asked = self.asked(folder);
        asked.from = from;
        let (known, teller) = Known::later();
        let folder = folder.to_path_buf();
        let known_before = self.project.identity.known.insert(folder.clone(), known);
        self.look(move || {
            let before = known_before.as_ref().map(Known::wait);
            let (answer, joined) = work(&register, &asked, before.clone().flatten());
            teller.tell(answer.project.clone());
            let id = |project: &Option<Arc<Project>>| project.as_ref().map(|p| p.id);
            let now = id(&answer.project);
            Found {
                folder: Some(folder),
                joined,
                another: now.is_some() && before.is_some_and(|before| id(&before) != now),
                answer,
            }
        });
    }

    /// The first time, writes down which projects the recent folders are: one
    /// that is moved before it is opened again is still found.
    pub(crate) fn note_recent_projects(&mut self) {
        let Some(paths) = &self.paths else {
            return;
        };
        if self.state.recent_folders.is_empty() || paths.state.with_file_name(REGISTER).exists() {
            return;
        }
        let register = Register::beside(&paths.state);
        let recent = self.state.recent_folders.iter();
        let recent = recent.filter(|f| !self.is_online_folder(f) && !self.is_ssh_folder(f));
        let recent: Vec<PathBuf> = recent.take(MOST_NOTED).cloned().collect();
        self.look(move || Found {
            folder: None,
            answer: Answer {
                trouble: register.note(&recent),
                ..Answer::default()
            },
            joined: false,
            another: false,
        });
    }

    fn look(&mut self, work: impl FnOnce() -> Found + Send + 'static) {
        let work = Task::spawn("vyron-project", &self.repaint, move |_| work());
        self.project.identity.work.push(work);
    }

    /// The person said whether the folder open is the project another one was.
    pub(crate) fn answer_which_project(&mut self, yes: bool) {
        let Some((folder, question)) = self.project.identity.question.take() else {
            return;
        };
        self.find_or_join(&folder, None, move |register, asked, before| match register
            .answer(&question, yes)
        {
            Ok(()) => {
                let mut answer = register.project_of(asked);
                let joined = yes && answer.project.is_some();
                answer.project = answer.project.or(before);
                (answer, joined)
            }
            Err(e) => {
                let answer = Answer {
                    project: before,
                    trouble: Some(Trouble::Disk(e)),
                    ..Answer::default()
                };
                (answer, false)
            }
        });
    }

    /// Another folder is opened, or none: nothing is asked of the one left.
    pub(crate) fn leave_project(&mut self) {
        self.project.identity.question = None;
    }

    /// Takes which projects were found.
    pub(crate) fn identity_poll(&mut self) {
        let mut found = Vec::new();
        self.project.identity.work.retain_mut(|work| {
            let ended = work.poll();
            let runs = ended.is_none();
            if let Some(Ended::Done(one)) = ended {
                found.push(one);
            }
            runs
        });
        for one in found {
            self.take_identity(one);
        }
    }

    fn take_identity(&mut self, found: Found) {
        match found.answer.trouble {
            None => {}
            Some(Trouble::Newer(file)) => self.tell_newer(&file),
            Some(Trouble::Lost(aside)) => {
                let text = self.strings().pj_lost;
                self.notice(Notice::with(text, aside));
            }
            // The state, beside it, says when the disk refuses.
            Some(Trouble::Disk(e)) => tracing::warn!("could not note the project: {e}"),
        }
        let Some(folder) = found.folder else {
            return;
        };
        if self.open_root().as_ref() != Some(&folder) {
            return;
        }
        if found.another {
            // It was about the one before.
            self.project.identity.question = None;
        }
        if let Some(question) = found.answer.question {
            self.project.identity.question = Some((folder, question));
        }
        // Another project was put there, or it was published to a new branch.
        if found.joined || found.another {
            self.read_kept_again();
        }
        if found.joined {
            let t = self.strings();
            self.say(Level::Info, t.pj_joined.to_owned());
        }
    }

    /// What is kept of the project open is not what it was: what shows it
    /// reads it again.
    fn read_kept_again(&mut self) {
        self.understand.test_radar.read_again();
        self.understand.guardian.read_again();
        if self.understand.health.root.is_some() {
            self.read_health_kept();
        }
    }
}

/// The question, in the band: what it is about, and its two answers.
pub(crate) fn question(
    ui: &mut Ui,
    asked: &Question,
    t: &Strings,
    colors: &Palette,
) -> Option<bool> {
    let place = vyron_core::paths::readable(&asked.path);
    let text = RichText::new(fill(t.pj_question, &[&place])).color(colors.text);
    ui.add(egui::Label::new(text).wrap());
    let more = RichText::new(t.pj_question_more).color(colors.text_muted);
    ui.add(egui::Label::new(more).wrap());
    let mut answer = None;
    ui.horizontal_wrapped(|ui| {
        let yes = Button::new(RichText::new(t.pj_yes).color(colors.accent_text));
        if ui.add(yes.fill(colors.accent).corner_radius(6.0)).clicked() {
            answer = Some(true);
        }
        if ui.button(t.pj_no).clicked() {
            answer = Some(false);
        }
    });
    ui.add_space(4.0);
    answer
}
