//! The window of the workflows, on projects made for each test.

use super::*;
use crate::stage::{self, Folder, Stage};
use vyron_panel::fake::Fake;

/// Two workflows: one that passes with a check, one that fails in its
/// middle.
const TWO: &str = "\
format = 1

[[workflow]]
id = \"good\"
name = \"All good\"

[[workflow.step]]
id = \"hello\"
name = \"Say hello\"
run = \"echo hello there\"

[[workflow.step]]
id = \"secrets\"
check = \"secrets\"

[[workflow]]
id = \"bad\"
name = \"Half way\"

[[workflow.step]]
id = \"one\"
run = \"echo one\"

[[workflow.step]]
id = \"two\"
run = \"echo wrong here&& exit 4\"

[[workflow.step]]
id = \"three\"
run = \"echo never > never.txt\"
";

fn one(command: &str) -> String {
    format!(
        "format = 1\n[[workflow]]\nid = \"w\"\nname = \"The one\"\n\
         [[workflow.step]]\nid = \"s\"\nrun = '{command}'\n"
    )
}

fn open(files: &[(&str, &str)]) -> (Folder, Stage<WorkflowsState>) {
    let folder = Folder::with(files);
    let stage = Stage::<WorkflowsState>::open(Fake::on(&folder.0));
    (folder, stage)
}

fn run(stage: &mut Stage<WorkflowsState>) {
    stage.click(&format!("{}  Run", vyron_panel::icons::PLAY));
}

#[test]
fn a_workflow_runs_to_its_end_and_shows_each_step() {
    let (_folder, mut stage) = open(&[(FILE, TWO)]);
    stage.assert_shows(&["All good", "Half way", "Say hello", "echo hello there"]);
    stage.assert_shows(&["VYRON looks for keys and passwords in the files"]);
    run(&mut stage);
    stage.wait(|p| p.view.over().is_some());
    assert!(stage.view().over().unwrap().passed());
    stage.assert_shows(&["All good: everything passed (", "passed · "]);
    stage.click("Say hello");
    stage.draw();
    stage.assert_shows(&["hello there"]);
    // Its first letters are in sight too: eleven of them, over 6 points each.
    let placed = stage.placed();
    let output = placed.iter().find(|(said, _)| said == "hello there");
    let width = output.unwrap().1.width();
    assert!(width > 66.0, "{width}");
    let (level, said) = stage.host().said.pop().unwrap();
    assert!(level == Level::Info && said.starts_with("All good: everything passed ("));
    assert_eq!(stage.host().changes.len(), 1, "what it wrote is followed");
}

#[test]
fn the_step_that_fails_is_shown_and_the_rest_is_not_run() {
    let (folder, mut stage) = open(&[(FILE, TWO)]);
    stage.click("Half way");
    run(&mut stage);
    stage.wait(|p| p.view.over().is_some());
    stage.draw();
    stage.assert_shows(&[
        "Half way: stopped at \u{201c}two\u{201d}",
        "failed (code 4) · ",
        "wrong here",
        "not run",
    ]);
    assert!(!folder.0.join("never.txt").exists());
    let said = &stage.host().said;
    assert_eq!(said[0].0, Level::Warn);
}

#[test]
fn how_a_run_went_is_not_said_over_a_file_that_became_wrong() {
    let (folder, mut stage) = open(&[(FILE, &one("echo a"))]);
    run(&mut stage);
    stage.wait(|p| p.view.over().is_some());
    stage.draw();
    stage.assert_shows(&["The one: everything passed ("]);
    let wrong = one("echo a").replace("run =", "launch =");
    std::fs::write(folder.0.join(FILE), wrong).unwrap();
    run(&mut stage);
    stage.draw();
    stage.assert_shows(&["Line 7: “launch” is not a word known here. It has to be one of these"]);
    stage.assert_hides(&["everything passed"]);
}

#[test]
fn a_file_that_goes_round_starts_nothing_and_its_line_opens() {
    let text = TWO.replace("id = \"one\"\n", "id = \"one\"\nneeds = [\"three\"]\n");
    let (folder, mut stage) = open(&[(FILE, &text)]);
    let said = "Line 21: These steps wait for each other, and none could start: \
                one → three → two → one";
    stage.assert_shows(&[
        "Nothing can start: vyron.workflow.toml has to be corrected",
        said,
    ]);
    stage.assert_hides(&["Run"]);
    stage.click(said);
    assert_eq!(stage.host().places, [(folder.0.join(FILE), 20, 0)]);
    assert!(stage.closed());
}

#[test]
fn a_first_file_is_offered_written_once_asked_and_can_run() {
    let (folder, mut stage) = open(&[("notes.txt", "a\n")]);
    stage.assert_shows(&["This project has no workflow yet", "check = \"secrets\""]);
    let path = folder.0.join(FILE);
    assert!(!path.exists(), "nothing is written before");
    stage.click(&format!("{}  Create {FILE}", vyron_panel::icons::CHECK));
    stage.draw();
    assert!(path.exists());
    stage.assert_shows(&["vyron.workflow.toml is written", "No secret in the files"]);
    run(&mut stage);
    stage.wait(|p| p.view.over().is_some());
    assert!(stage.view().over().unwrap().passed());
}

#[test]
fn a_first_file_never_takes_the_place_of_another() {
    let (folder, mut stage) = open(&[]);
    let path = folder.0.join(FILE);
    std::fs::write(&path, TWO).unwrap();
    stage.click(&format!("{}  Create {FILE}", vyron_panel::icons::CHECK));
    stage.draw();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), TWO);
    stage.assert_shows(&["All good"]);
    assert_eq!(stage.host().said[0].0, Level::Error);
}

#[test]
fn a_secret_found_leads_to_its_line() {
    // Made up, and put together here so that no scanner takes it for a real
    // one.
    let secret = format!("AKIA{}", "QX7RT2LMN4VB8ZKP");
    let code = format!("\nkey = \"{secret}\"\n");
    let text = TWO.replace("echo hello there", "echo hi");
    let (folder, mut stage) = open(&[(FILE, &text), ("src/key.py", &code)]);
    run(&mut stage);
    stage.wait(|p| p.view.over().is_some());
    stage.draw();
    let place = Path::new("src").join("key.py");
    let at = format!("{}:2", place.display());
    stage.assert_shows(&["1 place to look at", &at]);
    stage.assert_hides(&[&secret]);
    stage.click(&at);
    assert_eq!(stage.host().places, [(folder.0.join(place), 1, 0)]);
}

#[test]
fn a_folder_not_trusted_runs_nothing() {
    let (folder, mut stage) = open(&[(FILE, &one("echo ran > ran.txt"))]);
    stage.host().held = vec![folder.0.clone()];
    run(&mut stage);
    stage.draw();
    assert!(!stage.view().running());
    assert_eq!(stage.host().said.len(), 1, "why is said");
    assert!(!folder.0.join("ran.txt").exists());
}

#[test]
fn what_runs_is_what_was_seen() {
    let (folder, mut stage) = open(&[(FILE, &one("echo seen > ran.txt"))]);
    // Another program changed the file since it was shown.
    std::fs::write(folder.0.join(FILE), one("echo other > ran.txt")).unwrap();
    run(&mut stage);
    stage.draw();
    assert!(!stage.view().running());
    stage.assert_shows(&["The file changed", "echo other > ran.txt"]);
    assert!(!folder.0.join("ran.txt").exists());
    // Seen now, it runs.
    run(&mut stage);
    stage.wait(|p| p.view.over().is_some());
    let ran = std::fs::read_to_string(folder.0.join("ran.txt")).unwrap();
    assert_eq!(ran.trim(), "other");
}

#[test]
fn the_person_stops_it() {
    let (folder, mut stage) = open(&[(FILE, &one(stage::ticking()))]);
    run(&mut stage);
    stage::ticks(&folder.0);
    stage.draw();
    stage.assert_shows(&["The one · 0 steps over of 1 · "]);
    stage.click(&format!("{}  Stop", vyron_panel::icons::STOP));
    stage.wait(|p| p.view.over().is_some());
    stage::ticks_no_more(&folder.0);
    stage.assert_shows(&["The one: you stopped it"]);
    assert_eq!(stage.host().said, [], "they know");
}

#[test]
fn it_goes_on_when_the_person_goes_to_another_project() {
    let (folder, mut stage) = open(&[(FILE, &one(stage::ticking()))]);
    let other = Folder::with(&[]);
    stage.host().goes_on = true;
    run(&mut stage);
    stage::ticks(&folder.0);
    stage.goes_to(Some(&other.0));
    assert!(!stage.view().running());
    assert_eq!(stage.view().away(&folder.0).as_deref(), Some("The one"));
    stage::ticks_again(&folder.0);
    // Found again, with its steps, and still going on.
    stage.goes_to(Some(&folder.0));
    stage.wait(|p| {
        Tool::show(&mut p.view, &mut p.host);
        true
    });
    assert!(stage.view().running());
    // It may not go on: it stops with its project.
    stage.host().goes_on = false;
    stage.goes_to(Some(&other.0));
    stage::ticks_no_more(&folder.0);
    assert_eq!(stage.view().away(&folder.0), None);
}

#[test]
fn a_project_left_too_long_is_stopped_and_said() {
    let (folder, mut stage) = open(&[(FILE, &one(stage::ticking()))]);
    let other = Folder::with(&[]);
    stage.host().goes_on = true;
    run(&mut stage);
    stage::ticks(&folder.0);
    stage.goes_to(Some(&other.0));
    stage.wait(|p| {
        p.view.poll_away(&mut p.host, Duration::ZERO);
        p.view.away(&folder.0).is_none()
    });
    stage::ticks_no_more(&folder.0);
    let said = &stage.host().said;
    assert!(said[0].1.contains("Stopped: The one"), "{said:?}");
}

#[test]
fn several_steps_run_at_the_same_time_and_say_when_they_run() {
    let ticking = stage::ticking();
    let text = format!(
        "format = 1\n[[workflow]]\nid = \"w\"\nname = \"The one\"\nat_once = 2\n\
         [[workflow.step]]\nid = \"a\"\nrun = '{ticking}'\n\
         [[workflow.step]]\nid = \"b\"\nneeds = []\nlimit = \"2m\"\ntries = 3\nrun = '{ticking}'\n\
         [[workflow.step]]\nid = \"end\"\nneeds = [\"a\", \"b\"]\nwhen = \"always\"\nrun = \"echo end\"\n"
    );
    let (folder, mut stage) = open(&[(FILE, &text)]);
    stage.assert_shows(&[
        "from the start · at most 2 min · 3 tries at most",
        "after a, b · even after a failure",
    ]);
    run(&mut stage);
    stage::ticks(&folder.0);
    stage.wait(|p| {
        let going = p.view.going.as_ref().unwrap();
        going.steps[1].started.is_some()
    });
    stage.draw();
    let shown = stage.texts();
    let both = shown.iter().filter(|text| text.starts_with("running · "));
    assert_eq!(both.count(), 2, "{shown:?}");
    // What runs is in line with what waits.
    let placed = stage.placed();
    let left = |name: &str| {
        let left = |(text, rect): &(String, egui::Rect)| (text == name).then_some(rect.left());
        placed.iter().find_map(left).unwrap()
    };
    assert_eq!(left("b"), left("end"));
    stage.click(&format!("{}  Stop", vyron_panel::icons::STOP));
    stage.wait(|p| p.view.over().is_some());
    stage::ticks_no_more(&folder.0);
    stage.assert_shows(&["not run"]);
}

#[test]
fn what_is_tried_again_and_what_is_left_aside_are_said() {
    let other = if cfg!(windows) { "linux" } else { "windows" };
    let text = format!(
        "format = 1\n[[workflow]]\nid = \"w\"\nname = \"The one\"\n\
         [[workflow.step]]\nid = \"far\"\non = [\"{other}\"]\nrun = \"echo far\"\n\
         [[workflow.step]]\nid = \"poor\"\ntries = 2\nrun = \"echo poor& exit 5\"\n\
         [[workflow.step]]\nid = \"sorry\"\nwhen = \"failed\"\nrun = \"echo sorry\"\n"
    );
    let text = if cfg!(windows) {
        text
    } else {
        text.replace("poor& exit", "poor; exit")
    };
    let (_folder, mut stage) = open(&[(FILE, &text)]);
    run(&mut stage);
    stage.wait(|p| p.view.over().is_some());
    stage.draw();
    stage.assert_shows(&[
        "left aside: not for this system",
        "failed (code 5) · 2 tries · ",
        "── try 2 of 2 ──",
        "The one: stopped at \u{201c}poor\u{201d}",
        "passed · ",
    ]);
}
