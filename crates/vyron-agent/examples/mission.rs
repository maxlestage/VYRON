//! One mission of the agent with a real model, yes given to everything, and
//! what came of it as one line of JSON: what `scripts/roles.py` compares the
//! agents with.
//!
//! What acts works in a copy, behind the wall of the system: nothing it runs
//! leaves it. Without a wall here, it does not start. The files it changed are
//! written under `<out>`; the project stays as it is.
//!
//! `cargo run --release -p vyron-agent --example mission <endpoint> <model>
//! <project> <agent> <level: 1, 2 or 3> <out> <request>`

use serde_json::json;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc;
use std::time::Instant;
use vyron_agent::aside::Store;
use vyron_agent::{Approval, Autonomy, Budget, Outcome, Permit, Reach, Specialty, Spent};
use vyron_agent::{Change, Proposed, Task, Update, run};
use vyron_filesystem::copies::Keeper;

/// The most actions of a mission.
const STEPS: usize = 30;

/// Writes the files a mission changed under `out`; gives those it deleted.
fn keep(changes: &[Change], out: &Path) -> std::io::Result<Vec<String>> {
    let mut deleted = Vec::new();
    for change in changes {
        let place = out.join(&change.path);
        match &change.proposed {
            Some(Proposed::Bytes(bytes)) => {
                std::fs::create_dir_all(place.parent().unwrap_or(out))?;
                std::fs::write(place, bytes)?;
            }
            Some(Proposed::Deleted) => deleted.push(change.path.clone()),
            None => {}
        }
    }
    Ok(deleted)
}

fn main() -> ExitCode {
    if let Some(code) = vyron_sandbox::instead(std::env::args_os().skip(1)) {
        return code;
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [endpoint, model, root, agent, level, out, request] = args.as_slice() else {
        eprintln!("mission <endpoint> <model> <project> <agent> <level> <out> <request>");
        return ExitCode::FAILURE;
    };
    let level = match level.as_str() {
        "1" => Autonomy::Advise,
        "2" => Autonomy::Propose,
        "4" => Autonomy::Alone,
        _ => Autonomy::Act,
    };
    let Some(specialty) = Specialty::from_id(agent) else {
        eprintln!("no agent {agent}");
        return ExitCode::FAILURE;
    };
    if let Err(lack) = vyron_sandbox::possible() {
        eprintln!("no wall here ({lack:?}): a model is not let free");
        return ExitCode::FAILURE;
    }
    let (root, out) = (PathBuf::from(root), PathBuf::from(out));
    let mut provider = vyron_ai::Provider::new(vyron_ai::find("custom"));
    provider.endpoint = endpoint.clone();
    provider.model = model.clone();
    let task = Task {
        provider,
        root,
        request: request.clone(),
        context: None,
        beside: Vec::new(),
        language: "English".into(),
        budget: Budget::steps(STEPS),
        spent: Spent::default(),
        room: 40_000,
        exclude: Vec::new(),
        lookup: None,
        semantic: None,
        sources: Default::default(),
        then: Vec::new(),
        reach: Reach {
            level,
            ..Reach::of(specialty)
        },
        commands: Permit::new(true),
        memory: None,
        copies: Keeper::nowhere(),
        history: None,
        runs: Default::default(),
        among: None,
        servers: Vec::new(),
        copy: level.acts().then(|| Store {
            folder: out.join(".work"),
            away: None,
        }),
        wall: std::env::current_exe().ok(),
        elsewhere: None,
    };
    let (say, answers) = mpsc::channel();
    let started = Instant::now();
    let (mut steps, mut acts, mut told) = (0, Vec::new(), None);
    let (mut said, mut end, mut deleted) = (String::new(), "", Vec::new());
    run(task, &AtomicBool::new(false), &answers, |update| {
        let answer = match update {
            Update::Approve { .. }
            | Update::ApproveTool { .. }
            | Update::ApproveFile(_)
            | Update::ApproveRead(_)
            | Update::ApproveTouch { .. } => Some(Approval::Once),
            Update::Reached(_) => Some(Approval::Refused),
            _ => None,
        };
        if let Some(answer) = answer {
            let _ = say.send(answer);
        }
        match update {
            Update::Step(step) => steps = step,
            Update::Act(act) => {
                eprintln!("{:>5.0} s  {act:?}", started.elapsed().as_secs_f32());
                acts.push(format!("{act:?}"));
            }
            Update::Result(false, why) => eprintln!("         ! {why}"),
            Update::Verdict(verdict) => told = Some(verdict),
            Update::End(outcome, changes) => {
                (end, said) = match outcome {
                    Outcome::Done(said) => ("done", said),
                    Outcome::Failed(why) => ("failed", why),
                    Outcome::Stopped => ("stopped", String::new()),
                    Outcome::Reached(limit) => ("reached", format!("{limit:?}")),
                    Outcome::NoCopy(why) => ("no copy", format!("{why:?}")),
                };
                match keep(&changes, &out) {
                    Ok(gone) => deleted = gone,
                    Err(why) => eprintln!("the changes are not kept: {why}"),
                }
            }
            _ => {}
        }
    });
    let told = told.map(|v| {
        json!({
            "proof": format!("{:?}", v.proof),
            "given": v.given.as_ref().map(|given| format!("{given:?}")),
            "holds": v.holds(),
            "expected": v.given.as_ref().map(|given| given.holds()),
        })
    });
    let line = json!({
        "agent": agent, "end": end, "said": said, "steps": steps, "acts": acts,
        "seconds": started.elapsed().as_secs(), "deleted": deleted, "verdict": told,
    });
    println!("{line}");
    ExitCode::SUCCESS
}
