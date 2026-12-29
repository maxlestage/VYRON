//! Runs a workflow of a project from a terminal:
//! `cargo run -p vyron-workflow --example run -- <folder> [<id>]`.
//! VYRON builds itself so: its own is in `vyron.workflow.toml`.

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::AtomicBool;
use vyron_artifacts::Shelf;
use vyron_core::Strings;
use vyron_core::i18n::Locale;
use vyron_filesystem::{Exclude, tasks};
use vyron_workflow::{FILE, How, Keys, Said, With, read, run};

fn main() -> ExitCode {
    // It may be what puts up the wall around a step, and becomes that step.
    if let Some(code) = vyron_sandbox::instead(std::env::args_os().skip(1)) {
        return code;
    }
    match go() {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("{why}");
            ExitCode::FAILURE
        }
    }
}

fn go() -> Result<(), String> {
    let mut words = std::env::args().skip(1);
    let root = PathBuf::from(words.next().unwrap_or_else(|| ".".into()));
    let id = words.next();
    let t: &Strings = Locale::En.strings();
    let text = std::fs::read_to_string(root.join(FILE)).map_err(|e| format!("{FILE}: {e}"))?;
    let all = read(&text, &tasks::detect(&root).0).map_err(|faults| {
        let said: Vec<String> = faults.iter().map(|f| f.said(t)).collect();
        format!("{FILE}\n{}", said.join("\n"))
    })?;
    let chosen = all
        .iter()
        .find(|w| id.as_ref().is_none_or(|id| *id == w.id))
        .ok_or("no workflow of this name")?;
    if chosen.target.is_some() || chosen.goes_back {
        return Err("a delivery starts from the window of VYRON only".into());
    }
    let wall = vyron_sandbox::possible().ok();
    let wall = wall.and_then(|()| std::env::current_exe().ok());
    // Out of the project: Git sees nothing of it.
    let kept = std::env::temp_dir().join("vyron-kept");
    let shelf = Shelf::new(kept.clone());
    let with = With {
        root: &root,
        exclude: &Exclude::new(&[".git", "target"]),
        may: &|| true,
        // Neither keys nor agreements here: the window of VYRON has them.
        keys: &Keys::default(),
        answers: None,
        passed: None,
        shelf: Some(&shelf),
        wall: wall.as_deref(),
        // Nor extensions.
        room: None,
        checks: None,
        told: &[],
    };
    let over = run(
        chosen,
        &with,
        &AtomicBool::new(false),
        &mut |said| match said {
            Said::Starts(at) => println!("── {}", chosen.steps[at].name),
            // Several write at the same time: each line says whose it is.
            Said::Line(at, line) => print!("{} | {line}", chosen.steps[at].id),
            Said::Goes(_) | Said::Asks(_) => {}
            Said::Again(at, tried) => println!("── {} · try {tried}", chosen.steps[at].name),
            Said::Ends(at, left) => {
                println!(
                    "── {}: {:?} in {:.1?}",
                    chosen.steps[at].name, left.how, left.took
                );
                if left.kept.is_some() {
                    println!("── kept in {}", kept.display());
                }
            }
        },
    );
    if over.passed() {
        println!("passed in {:.1?}", over.took);
        return Ok(());
    }
    let left = over
        .steps
        .iter()
        .filter(|l| matches!(l.how, How::Skipped(_)));
    Err(format!("not passed; {} steps were not run", left.count()))
}
