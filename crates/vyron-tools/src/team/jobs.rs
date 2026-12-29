//! The workflows given to the workers of the team, from the project open, and
//! what became of them.

use super::{same_remote, trouble_text};
use egui::{Button, ComboBox, Label, RichText, Ui};
use std::path::Path;
use vyron_collaboration::client::{Client, Trouble};
use vyron_collaboration::wire::{AskJob, Job, NotRun, WorkState};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_panel::host::Host;
use vyron_panel::look::Palette;
use vyron_panel::modal::chip;
use vyron_panel::task::{Ended, Task};
use vyron_platform_core::{JobId, WorkspaceId};
use vyron_workflow::FILE;

/// What is asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Act {
    /// Reads them again.
    Look,
    /// Chooses the workflow of the list.
    Choose(String),
    /// Gives it to the workers, at the commit the project is at.
    Run,
    Stop(JobId),
    /// Tells the team where the project is for Git.
    Address(String),
    /// Shows what this one wrote, or not any more.
    Open(Option<JobId>),
}

/// The project here, for a worker: only what Git has goes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Here {
    /// The workflows that a worker may run: their ids and their names.
    workflows: Vec<(String, String)>,
    /// Their file has faults.
    faulty: bool,
    commit: Option<String>,
    branch: String,
    /// Its Git address, without who opens it: none that others reach.
    remote: Option<String>,
    /// Some files are in no commit: the worker does not see them.
    unsaved: bool,
    /// The commit is on no branch of the server of Git, as far as is known.
    unpushed: bool,
}

struct Read {
    jobs: Vec<Job>,
    workers: usize,
    here: Here,
    open: Option<Job>,
}

type Work = Task<(Option<Trouble>, Option<Box<Read>>)>;

/// What the workers do for the project.
#[derive(Default)]
pub(super) struct Jobs {
    all: Option<Vec<Job>>,
    workers: usize,
    here: Here,
    chosen: Option<String>,
    open: Option<JobId>,
    shown: Option<Job>,
    act: Option<(Act, Work)>,
    trouble: Option<String>,
    old: bool,
}

/// The project as it is here, looked at in the background.
fn here(root: &Path) -> Here {
    let text = std::fs::read_to_string(root.join(FILE)).unwrap_or_default();
    let tasks = vyron_filesystem::tasks::detect(root).0;
    let read = vyron_workflow::read(&text, &tasks);
    let faulty = !text.is_empty() && read.is_err();
    let all = read.unwrap_or_default();
    // A deployment is started by a person, before their screen.
    let all = all
        .into_iter()
        .filter(|w| w.target.is_none() && !w.goes_back);
    let mut here = Here {
        workflows: all.map(|w| (w.id, w.name)).collect(),
        faulty,
        ..Here::default()
    };
    if let Some(repo) = vyron_git::Repo::discover(root) {
        here.commit = vyron_git::head(root);
        here.remote = repo
            .remote_url("origin")
            .and_then(|url| super::without_who(&url));
        here.branch = repo.current_branch().unwrap_or_else(|| "HEAD".into());
        here.unsaved = repo.status().is_ok_and(|status| !status.files.is_empty());
        here.unpushed = here
            .commit
            .as_deref()
            .is_some_and(|commit| !repo.is_on_a_remote(commit));
    }
    here
}

fn why(why: NotRun, t: &'static Strings) -> &'static str {
    match why {
        NotRun::Gone => t.jo_gone,
        NotRun::Nobody => t.jo_nobody,
        NotRun::Stranger => t.jo_stranger,
        NotRun::Settings => t.jo_settings,
        NotRun::Unreached => t.jo_unreached,
        NotRun::Unpushed => t.jo_unpushed,
        NotRun::NoFile | NotRun::Faulty | NotRun::Unknown => t.jo_no_workflow,
        NotRun::Delivers => t.jo_delivers,
        NotRun::Unsent => t.jo_unsent,
        NotRun::Other => t.jo_other,
    }
}

impl Jobs {
    /// The server says that they moved.
    pub(super) fn changed(&mut self) {
        self.old = true;
    }

    pub(super) fn states(&self) -> Vec<WorkState> {
        self.all.iter().flatten().map(|job| job.state).collect()
    }

    pub(super) fn is_ready(&self) -> bool {
        self.all.is_some() && self.act.is_none() && !self.old
    }

    pub(super) fn follow(
        &mut self,
        host: &mut dyn Host,
        client: &Client,
        workspace: WorkspaceId,
        shown: bool,
    ) {
        if let Some((act, work)) = &mut self.act {
            let Some(ended) = work.poll() else {
                return;
            };
            let act = act.clone();
            self.act = None;
            let (trouble, read) = match ended {
                Ended::Done(done) => done,
                Ended::Lost => (None, None),
            };
            if let Some(read) = read {
                self.all = Some(read.jobs);
                self.workers = read.workers;
                self.here = read.here;
                self.shown = read.open.filter(|job| self.open == Some(job.job));
            }
            if act != Act::Look || trouble.is_some() {
                let t = host.strings();
                let server = client.place().host();
                self.trouble = trouble.map(|trouble| trouble_text(trouble, server, t));
            }
        }
        if shown && (self.all.is_none() || self.old) {
            self.old = false;
            self.all.get_or_insert_default();
            self.ask(host, client, workspace, Act::Look);
        }
    }

    pub(super) fn ask(
        &mut self,
        host: &mut dyn Host,
        client: &Client,
        workspace: WorkspaceId,
        act: Act,
    ) {
        let act = match act {
            Act::Choose(id) => {
                self.chosen = Some(id);
                return;
            }
            Act::Open(open) => {
                self.open = open;
                self.shown = None;
                Act::Look
            }
            act => act,
        };
        if self.works() {
            return;
        }
        let Some(root) = host.root() else {
            return;
        };
        let ask = match &act {
            Act::Run => self.workflow().zip(self.here.commit.clone()),
            _ => None,
        };
        let ask = ask.map(|((workflow, _), commit)| AskJob {
            workflow: workflow.clone(),
            commit,
            branch: self.here.branch.clone(),
        });
        let (client, open, what) = (client.clone(), self.open, act.clone());
        // Git runs only where the person trusts what is there.
        let trusted = !host.is_held(&root);
        let work = Task::spawn("vyron-team-jobs", &host.repaint(), move |_| {
            let done = match what {
                Act::Run => ask.map_or(Ok(()), |ask| client.ask_job(workspace, &ask).map(|_| ())),
                Act::Stop(job) => client.stop_job(workspace, job),
                Act::Address(address) => client.set_address(workspace, &address),
                Act::Look | Act::Choose(_) | Act::Open(_) => Ok(()),
            };
            let here = if trusted {
                here(&root)
            } else {
                Here::default()
            };
            let open = open.and_then(|job| client.job(workspace, job).ok());
            match client.jobs(workspace) {
                Ok(all) => {
                    let read = Read {
                        jobs: all.jobs,
                        workers: all.workers,
                        here,
                        open,
                    };
                    (done.err(), Some(Box::new(read)))
                }
                Err(trouble) => (Some(done.err().unwrap_or(trouble)), None),
            }
        });
        self.act = Some((act, work));
    }

    fn works(&self) -> bool {
        self.act.as_ref().is_some_and(|(act, _)| *act != Act::Look)
    }

    /// The workflow that would run.
    fn workflow(&self) -> Option<&(String, String)> {
        let all = &self.here.workflows;
        let chosen = self.chosen.as_ref();
        let found = chosen.and_then(|id| all.iter().find(|(one, _)| one == id));
        found.or(all.first())
    }

    pub(super) fn show(
        &self,
        ui: &mut Ui,
        (writes, known): (bool, Option<&str>),
        t: &'static Strings,
        colors: &Palette,
    ) -> Option<Act> {
        let mut act = None;
        let muted = |text: &str| RichText::new(text).size(12.0).color(colors.text_muted);
        let warned = |text: &str| RichText::new(text).size(12.0).color(colors.warning);
        if let Some(trouble) = &self.trouble {
            ui.label(warned(trouble));
        }
        if self.workers == 0 {
            ui.label(muted(t.jo_no_worker));
        }
        // A worker takes the project where the team knows it to be.
        if writes && self.workers > 0 {
            match (known, self.here.remote.as_deref()) {
                (None, None) => {
                    ui.label(muted(t.jo_no_address));
                }
                (known, Some(here)) if known.is_none_or(|known| !same_remote(known, here)) => {
                    ui.label(warned(&match known {
                        None => t.jo_address_unknown.to_owned(),
                        Some(known) => fill(t.jo_address_other, &[&known]),
                    }));
                    let tell = Button::new(fill(t.jo_address_tell, &[&here])).wrap();
                    if ui.add_enabled(!self.works(), tell).clicked() {
                        act = Some(Act::Address(here.to_owned()));
                    }
                }
                _ => {}
            }
        }
        if writes && self.workers > 0 && known.is_some() {
            if let Some((id, name)) = self.workflow() {
                ui.horizontal_wrapped(|ui| {
                    let title = ui.label(muted(t.wf_title));
                    vyron_panel::chrome::named_by(ui, title.id, |ui| {
                        ComboBox::from_id_salt("vyron-team-workflow")
                            .selected_text(name)
                            .show_ui(ui, |ui| {
                                for (one, name) in &self.here.workflows {
                                    if ui.selectable_label(one == id, name).clicked() {
                                        act = Some(Act::Choose(one.clone()));
                                    }
                                }
                            });
                    });
                    let ready = self.here.commit.is_some() && !self.works();
                    let run = ui.add_enabled(ready, Button::new(t.jo_run));
                    if run.on_hover_text(t.jo_run_why).clicked() {
                        act = Some(Act::Run);
                    }
                    let commit = self.here.commit.as_deref().unwrap_or_default();
                    let commit = commit.get(..8).unwrap_or(commit);
                    ui.label(muted(&format!("{} · {commit}", self.here.branch)));
                });
                if self.here.unpushed {
                    ui.label(warned(t.jo_unpushed));
                } else if self.here.unsaved {
                    ui.label(warned(t.jo_unsaved));
                }
            } else if self.here.faulty {
                ui.label(warned(&fill(t.jo_faulty, &[&FILE])));
            } else {
                ui.label(muted(&fill(t.jo_no_file, &[&FILE])));
            }
        }
        for job in self.all.iter().flatten().take(MOST_SHOWN) {
            let (word, color) = match job.state {
                WorkState::Waits => (t.jo_waits, colors.text_muted),
                WorkState::Runs | WorkState::Asks => (t.jo_runs, colors.info),
                WorkState::Done => (t.jo_done, colors.success),
                WorkState::Stopped => (t.jo_stopped, colors.text_muted),
                WorkState::Failed | WorkState::Other => (t.jo_failed, colors.error),
            };
            let is_open = self.open == Some(job.job);
            ui.horizontal_wrapped(|ui| {
                chip(ui, word, color, colors);
                let mut names = self.here.workflows.iter();
                let name = names.find(|(id, _)| *id == job.workflow);
                let name = name.map_or(&job.workflow, |(_, name)| name);
                ui.label(RichText::new(name).strong().size(13.0));
                let when = crate::workflows::when(job.at.saturating_mul(1000), t);
                let commit = job.commit.get(..8).unwrap_or(&job.commit);
                let mut said = format!("{} {commit} · {} · {when}", job.branch, job.by);
                if !job.worker.is_empty() {
                    said = format!("{said} · {}", job.worker);
                }
                ui.label(muted(&said));
                let word = if is_open { t.jo_close } else { t.jo_open };
                if ui.small_button(word).clicked() {
                    act = Some(Act::Open((!is_open).then_some(job.job)));
                }
                let goes = matches!(job.state, WorkState::Waits | WorkState::Runs);
                if writes && goes && ui.small_button(t.po_stop).clicked() {
                    act = Some(Act::Stop(job.job));
                }
            });
            if let Some(reason) = job.why {
                ui.label(warned(why(reason, t)));
            }
            let Some(shown) = self.shown.as_ref().filter(|_| is_open) else {
                continue;
            };
            if !shown.lines.is_empty() {
                egui::ScrollArea::vertical()
                    .id_salt(("vyron-team-job", job.job))
                    .max_height(220.0)
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        let lines = RichText::new(&shown.lines).monospace().size(11.5);
                        ui.add(Label::new(lines).wrap().selectable(true));
                    });
            }
        }
        act
    }
}

/// How many are listed, the last ones.
const MOST_SHOWN: usize = 12;
