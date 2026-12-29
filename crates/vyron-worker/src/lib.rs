//! A worker of a team: a program that takes the workflows given to it on the
//! server of the team, and runs them on a clean copy of the project.
//!
//! It works only for the projects its owner names ([`settings`]): what someone
//! writes in the server cannot send it elsewhere. What it runs is what the
//! project has at the commit that was asked for; a deployment, and a step
//! that waits for an agreement, are not for it.
//!
//! It sees nothing else of the server, and the server sees nothing of its
//! computer but what the steps write.

pub mod job;
pub mod settings;

use job::{Report, Site};
use settings::Settings;
use std::cell::Cell;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use vyron_artifacts::{Shelf, Version};
use vyron_collaboration::client::{Client, Trouble};
use vyron_collaboration::wire::{Given, Keep, NotRun, Piece, Refusal, TellJob, WorkState};
use vyron_workflow::Over;

/// How often it asks whether there is something to do.
const ASKS: Duration = Duration::from_secs(5);
/// How often the server is told that a job goes on, at most.
const TOLD: Duration = Duration::from_secs(2);
/// The longest wait when the server does not answer.
const LONGEST: Duration = Duration::from_secs(60);

/// Takes jobs, one after the other, until `stop` is set. `said` is given a
/// line for each thing that happens.
pub fn work(
    folder: &Path,
    client: &Client,
    wall: Option<&Path>,
    stop: &AtomicBool,
    said: &mut dyn FnMut(String),
) -> Result<(), String> {
    let site = Site { folder, wall };
    site.clean();
    let mut wait = ASKS;
    while !stop.load(Ordering::Relaxed) {
        match client.take_job() {
            Ok(Some(given)) => {
                wait = ASKS;
                // Read each time: its owner may add a project meanwhile.
                let settings = Settings::read(folder);
                let report = one(&site, client, &given, settings, stop, said);
                let state = format!("{:?}", report.state).to_lowercase();
                let why = report.why.map_or("", words);
                said(format!(
                    "{} · {}: {state} {why}",
                    given.name, given.workflow
                ));
                let _ = std::fs::remove_dir_all(site.work(&given));
                continue;
            }
            Ok(None) => wait = ASKS,
            Err(Trouble::Refused(Refusal::Forbidden)) => {
                return Err("this is not a worker of a team any more".into());
            }
            Err(Trouble::Refused(Refusal::Session)) => {
                return Err("the server does not want this worker any more".into());
            }
            Err(Trouble::Another) => {
                return Err("another server answers at this address".into());
            }
            Err(_) => wait = (wait * 2).min(LONGEST),
        }
        pause(wait, stop);
    }
    Ok(())
}

/// Why a job did not run, for the owner of the worker.
fn words(why: NotRun) -> &'static str {
    match why {
        NotRun::Stranger => "(this project is not in worker.toml)",
        NotRun::Settings => "(worker.toml, or the folder of the worker, cannot be used)",
        NotRun::Unreached => "(Git could not bring the project)",
        NotRun::Unpushed => "(this commit was not pushed)",
        NotRun::NoFile | NotRun::Faulty | NotRun::Unknown => "(no such workflow there)",
        NotRun::Delivers => "(a deployment is started by a person)",
        NotRun::Unsent => "(what it made could not be sent)",
        NotRun::Gone | NotRun::Nobody | NotRun::Other => "",
    }
}

fn pause(wait: Duration, stop: &AtomicBool) {
    let until = Instant::now() + wait;
    while Instant::now() < until && !stop.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Does one job, to its last word.
fn one(
    site: &Site,
    client: &Client,
    given: &Given,
    settings: Result<Settings, String>,
    stop: &AtomicBool,
    said: &mut dyn FnMut(String),
) -> Report {
    said(format!("{} · {}: taken", given.name, given.workflow));
    let project = settings.map(|settings| settings.of(&given.remote).cloned());
    let mut report = match project {
        Ok(Some(project)) => {
            // Stopped by the server, or with the program.
            let halt = AtomicBool::new(false);
            let last = Cell::new(Instant::now());
            let mut say = |report: &Report, moved: bool| {
                if stop.load(Ordering::Relaxed) {
                    halt.store(true, Ordering::Relaxed);
                }
                if !moved && last.get().elapsed() < TOLD {
                    return;
                }
                last.set(Instant::now());
                match client.tell_job(given.job, &told(report)) {
                    Ok(goes) if !goes.stop => {}
                    // Someone stopped it, or it is not this one's any more.
                    Ok(_) | Err(Trouble::Refused(Refusal::Missing)) => {
                        halt.store(true, Ordering::Relaxed);
                    }
                    // The network comes back, or the job is lost: not here.
                    Err(_) => {}
                }
            };
            let (mut report, over) = job::run(site, given, &project, &halt, &mut say);
            if let Some(over) = over
                && gives(site, client, given, &over).is_err()
            {
                report.why = Some(NotRun::Unsent);
            }
            report
        }
        Ok(None) => Report {
            state: WorkState::Failed,
            why: Some(NotRun::Stranger),
            ..Report::default()
        },
        Err(_) => Report {
            state: WorkState::Failed,
            why: Some(NotRun::Settings),
            ..Report::default()
        },
    };
    if report.state == WorkState::Runs {
        report.state = WorkState::Failed;
    }
    // Its last word matters: said again while the network is gone.
    let mut wait = Duration::from_secs(1);
    let end = Instant::now() + Duration::from_secs(600);
    while let Err(Trouble::Unreachable | Trouble::Refused(Refusal::Busy)) =
        client.tell_job(given.job, &told(&report))
    {
        if Instant::now() > end || stop.load(Ordering::Relaxed) {
            break;
        }
        pause(wait, stop);
        wait = (wait * 2).min(LONGEST);
    }
    report
}

fn told(report: &Report) -> TellJob {
    TellJob {
        state: report.state,
        steps: report.steps.clone(),
        lines: report.lines.clone(),
        why: report.why,
    }
}

/// Gives the team what the workflow made and keeps.
fn gives(site: &Site, client: &Client, given: &Given, over: &Over) -> Result<(), Trouble> {
    let shelf = site.shelf(given);
    let mut made: Vec<_> = over.steps.iter().filter_map(|left| left.kept).collect();
    made.dedup();
    if made.is_empty() {
        return Ok(());
    }
    let there = shelf.all().0;
    for version in there.iter().filter(|version| made.contains(&version.id)) {
        send(&shelf, client, given, version)?;
    }
    Ok(())
}

fn send(shelf: &Shelf, client: &Client, given: &Given, version: &Version) -> Result<(), Trouble> {
    let files = version.files.iter().map(|file| Piece {
        path: file.path.clone(),
        print: file.print.clone(),
        size: file.size,
        runs: file.runs,
    });
    let mut last = version.last().clone();
    if let Some(origin) = &mut last.origin {
        for ran in &mut origin.commands {
            ran.command = vyron_security::secrets::mask_text(&ran.command);
        }
    }
    let keep = Keep {
        id: version.id,
        files: files.collect(),
        made: serde_json::to_string(&last).map_err(|_| Trouble::NotOne)?,
    };
    client.send_files(given.workspace, &keep, &mut |piece, _, to| {
        let mut files = version.files.iter();
        let file = files.find(|file| file.print == piece.print);
        let file = file.ok_or(std::io::ErrorKind::NotFound)?;
        to(&mut shelf.opens(file)?)
    })
}
