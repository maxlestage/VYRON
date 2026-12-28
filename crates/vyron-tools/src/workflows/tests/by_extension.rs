//! The steps that an extension does: what the page says of them, and where
//! what they found leads.

use super::*;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use vyron_core::checks::{Checked, Checks, Problem};

/// Commands made up for the page: one finds the file where a word is, one is
/// about the project as a whole.
struct Made;

impl Checks for Made {
    fn all(&self) -> Vec<(String, String)> {
        vec![
            (
                "nora.todos/check".into(),
                "Todos · Find what is left".into(),
            ),
            ("nora.todos/whole".into(), "Todos · Look at it all".into()),
        ]
    }

    fn print(&self, _: &str) -> Option<String> {
        None
    }

    fn check(
        &self,
        command: &str,
        files: Option<&[PathBuf]>,
        _: &AtomicBool,
        say: &mut dyn FnMut(String),
    ) -> Checked {
        let problem = |file: &Path, line: usize| Problem {
            file: file.to_path_buf(),
            line,
            what: "This one names nobody".into(),
        };
        match (command, files) {
            ("nora.todos/check", Some(files)) => {
                say(format!("{} files", files.len()));
                let found = files.iter().flat_map(|f| (1..=4).map(|n| problem(f, n)));
                Checked::Over(found.collect())
            }
            ("nora.todos/whole", _) => Checked::Over(vec![problem(Path::new(""), 1)]),
            _ => Checked::Unable("the extension is not installed".into()),
        }
    }
}

fn step(command: &str, more: &str) -> String {
    format!(
        "format = 1\n[[workflow]]\nid = \"w\"\nname = \"Mine\"\n\
         [[workflow.step]]\nid = \"todos\"\nname = \"Each has a name\"\n\
         extension = \"{command}\"\n{more}"
    )
}

/// The page of a project whose step is this command, with the extensions.
fn page(command: &str, more: &str) -> (Folder, Stage<WorkflowsState>) {
    let folder = Folder::with(&[
        (FILE, &step(command, more)),
        ("src/a.py", "one\n"),
        ("src/b.py", "one\n"),
    ]);
    let host = Fake {
        checks: Some(Arc::new(Made)),
        ..Fake::on(&folder.0)
    };
    let stage = Stage::<WorkflowsState>::open(host);
    (folder, stage)
}

fn done(stage: &mut Stage<WorkflowsState>) {
    run(stage);
    stage.wait(|p| p.view.over().is_some());
    stage.draw();
}

#[test]
fn what_an_extension_finds_leads_to_each_place() {
    let (folder, mut stage) = page("nora.todos/check", "files = [\"src\"]\n");
    stage.assert_shows(&["Each has a name", "The extension nora.todos: check"]);
    done(&mut stage);
    let place = Path::new("src").join("b.py");
    let at = format!("{}:3", place.display());
    stage.assert_shows(&["8 places to look at", &at, "This one names nobody"]);
    stage.click(&at);
    assert_eq!(stage.host().places, [(folder.0.join(place), 2, 0)]);
}

#[test]
fn what_is_about_the_whole_project_leads_nowhere() {
    let (_folder, mut stage) = page("nora.todos/whole", "");
    done(&mut stage);
    stage.assert_shows(&["1 place to look at", "This one names nobody"]);
    stage.assert_hides(&[":1"]);
}

#[test]
fn what_cannot_run_says_why_and_goes_on_once_repaired() {
    let kept = Folder::with(&[]);
    let (folder, stage) = page("nora.none/check", "files = [\"src\"]\n");
    drop(stage);
    let host = Fake {
        kept: Some(kept.0.clone()),
        checks: Some(Arc::new(Made)),
        ..Fake::on(&folder.0)
    };
    let mut stage = Stage::<WorkflowsState>::open(host);
    done(&mut stage);
    // To go on with it, what was kept of it has to be read again.
    stage.wait(|p| {
        p.view
            .kept
            .runs
            .first()
            .is_some_and(|past| past.can_resume())
    });
    stage.draw();
    stage.assert_shows(&[
        "Mine: stopped at “Each has a name”",
        "could not check: the extension is not installed",
        "Resume",
    ]);
}

#[test]
fn without_extensions_the_step_says_so() {
    let (_folder, mut stage) = open(&[(FILE, &step("nora.todos/check", ""))]);
    done(&mut stage);
    stage.assert_shows(&["could not check: no extension can run here"]);
}

#[test]
fn a_command_of_an_extension_is_chosen_in_the_form() {
    let text = "format = 1\n[[workflow]]\nid = \"w\"\nname = \"Mine\"\n\
                [[workflow.step]]\nid = \"s\"\nname = \"The one\"\nrun = \"echo one\"\n";
    let (folder, mut stage) = page("nora.todos/check", "");
    std::fs::write(folder.0.join(FILE), text).unwrap();
    drop(stage);
    let host = Fake {
        checks: Some(Arc::new(Made)),
        ..Fake::on(&folder.0)
    };
    stage = Stage::open(host);
    stage.click("The one");
    stage.click("Change");
    stage.draw();
    stage.click("A command of an extension");
    stage.draw();
    let save = format!("{}  Save", vyron_panel::icons::CHECK);
    stage.assert_shows(&["Todos · Find what is left"]);
    stage.assert_shows(&["Files it looks at (one per line)"]);
    stage.write("src/*.py", "src\n!src/b.py");
    stage.click(&save);
    let new = text.replace(
        "run = \"echo one\"",
        "extension = \"nora.todos/check\"\nfiles = [\"src\", \"!src/b.py\"]",
    );
    assert_eq!(std::fs::read_to_string(folder.0.join(FILE)).unwrap(), new);
    done(&mut stage);
    stage.assert_shows(&["4 places to look at"]);
}

#[test]
fn without_an_extension_the_form_does_not_offer_one() {
    let (_folder, mut stage) = open(&[(FILE, &one("echo one"))]);
    stage.click("s");
    stage.click("Change");
    stage.draw();
    assert!(!stage.is_enabled("A command of an extension"));
}
