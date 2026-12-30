//! The window of the workflows, on projects made for each test.

use super::*;
use crate::stage::{self, Folder, Stage};
use vyron_panel::fake::Fake;

mod by_extension;
mod changed;
mod delivering;
mod drawn;
mod kept_files;
mod learning;
mod whole;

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

/// A version that is missing is told before the failure: the workflow waits
/// for the answer, and starts by itself, or not.
#[test]
fn it_waits_for_the_versions_of_the_project() {
    let (_folder, mut stage) = open(&[(FILE, TWO)]);
    for (answer, runs) in [(Versions::No, false), (Versions::Good, true)] {
        stage.host().versions = Versions::Wait;
        run(&mut stage);
        stage.draw();
        assert!(stage.view().held.is_some() && !stage.view().running());
        stage.host().versions = answer;
        stage.draw();
        assert!(stage.view().held.is_none());
        assert_eq!(stage.view().going.is_some(), runs);
    }
    stage.wait(|p| p.view.over().is_some());
    // Its commands, and not what VYRON checks by itself.
    let asked = stage.host().versions_of.pop().unwrap();
    assert!(
        asked.contains(&(PathBuf::new(), "echo hello there".into())),
        "{asked:?}"
    );
    assert!(
        asked.iter().all(|(_, command)| command.starts_with("echo")),
        "{asked:?}"
    );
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
    stage.click("See as a list");
    stage.draw();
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

/// Three steps that each leave a line in `ran.txt`, one after the other.
const THREE: &str = "\
format = 1

[[workflow]]
id = \"w\"
name = \"Three\"

[[workflow.step]]
id = \"a\"
name = \"First\"
run = \"echo a>> ran.txt&& echo told by a\"

[[workflow.step]]
id = \"b\"
name = \"Second\"
run = \"echo b>> ran.txt\"

[[workflow.step]]
id = \"c\"
name = \"Third\"
run = \"echo c>> ran.txt\"
";

/// A window that keeps the runs in `kept`.
fn keeping(kept: &Folder, folder: &Folder) -> Stage<WorkflowsState> {
    let mut host = Fake::on(&folder.0);
    host.kept = Some(kept.0.clone());
    let mut stage = Stage::<WorkflowsState>::open(host);
    stage.wait(|p| p.view.kept.book().is_some());
    stage
}

/// Leaves what a VYRON killed during the second step had written: the first
/// one had passed.
fn killed_in_the_second(kept: &Folder, folder: &Folder) {
    let project = vyron_panel::fake::project_in(&kept.0, &folder.0);
    let book = Book::new(project.file(&kept.0.join("workflows"), ""));
    let all = read(&std::fs::read_to_string(folder.0.join(FILE)).unwrap(), &[]).unwrap();
    let mut pen = book.start(&all[0]).unwrap();
    pen.hear(&Said::Starts(0));
    pen.hear(&Said::Line(0, "told before the end".into()));
    let left = Left {
        how: How::Passed,
        id: None,
        took: Duration::from_secs(2),
        tries: 1,
        kept: None,
        seen: Default::default(),
    };
    pen.hear(&Said::Ends(0, left));
    pen.hear(&Said::Starts(1));
    drop(pen);
}

fn ran(folder: &Folder) -> Vec<String> {
    let ran = std::fs::read_to_string(folder.0.join("ran.txt")).unwrap_or_default();
    ran.split_whitespace().map(str::to_owned).collect()
}

#[test]
fn a_run_that_was_cut_goes_on_from_the_step_it_was_at() {
    let (kept, folder) = (Folder::with(&[]), Folder::with(&[(FILE, THREE)]));
    killed_in_the_second(&kept, &folder);
    let mut stage = keeping(&kept, &folder);
    stage.assert_shows(&["Stopped during “Second”, ", "What was over will not"]);
    stage.assert_hides(&["Files changed since"]);
    // Where it was, step by step, and the steps right under the message.
    stage.assert_shows(&["Three: cut during “Second”", "passed · 2.0 s", "cut"]);
    let placed = stage.placed();
    let top = |text: &str| {
        let found = placed.iter().find(|(said, _)| said.starts_with(text));
        found
            .unwrap_or_else(|| panic!("{text}: {placed:?}"))
            .1
            .top()
    };
    let gap = top("Third") - top("Stopped during");
    assert!((20.0..300.0).contains(&gap), "{gap}");
    stage.click("Resume");
    stage.wait(|p| p.view.over().is_some() && p.view.kept.runs[0].broken.is_none());
    assert!(stage.view().over().unwrap().passed());
    assert_eq!(ran(&folder), ["b", "c"], "the first one is not run again");
    stage.assert_shows(&["Three: everything passed ("]);
    stage.assert_hides(&["Stopped during", "Resume"]);
    // What the first one said before is still there.
    stage.click("First");
    stage.draw();
    stage.assert_shows(&["told before the end"]);
    // It is one run, not two.
    assert_eq!(stage.view().kept.runs.len(), 1);
}

#[test]
fn a_run_goes_on_only_for_the_same_steps_and_says_what_changed() {
    let (kept, folder) = (Folder::with(&[]), Folder::with(&[(FILE, THREE)]));
    killed_in_the_second(&kept, &folder);
    std::thread::sleep(Duration::from_millis(20));
    std::fs::write(folder.0.join("later.txt"), "changed").unwrap();
    let mut stage = keeping(&kept, &folder);
    stage.assert_shows(&["Files changed since, later.txt among them"]);
    // Another command is another workflow.
    let other = THREE.replace("echo c>>", "echo d>>");
    std::fs::write(folder.0.join(FILE), other).unwrap();
    stage.click("Resume");
    stage.assert_shows(&["The file changed: here is what it says now."]);
    stage.assert_hides(&["Resume", "Stopped during"]);
    assert_eq!(ran(&folder), [""; 0]);
}

#[test]
fn a_folder_not_trusted_goes_on_with_nothing() {
    let (kept, folder) = (Folder::with(&[]), Folder::with(&[(FILE, THREE)]));
    killed_in_the_second(&kept, &folder);
    let mut stage = keeping(&kept, &folder);
    stage.host().held = vec![folder.0.clone()];
    stage.click("Resume");
    assert!(!stage.view().running());
    assert_eq!(ran(&folder), [""; 0]);
}

#[test]
fn what_the_person_stopped_can_go_on_too() {
    let text = one(stage::ticking());
    let (kept, folder) = (Folder::with(&[]), Folder::with(&[(FILE, &text)]));
    let mut stage = keeping(&kept, &folder);
    run(&mut stage);
    stage::ticks(&folder.0);
    stage.click(&format!("{}  Stop", vyron_panel::icons::STOP));
    stage.wait(|p| p.view.over().is_some() && !p.view.kept.runs.is_empty());
    stage::ticks_no_more(&folder.0);
    stage.draw();
    stage.click("Resume");
    stage::ticks_again(&folder.0);
    stage.click(&format!("{}  Stop", vyron_panel::icons::STOP));
    stage.wait(|p| p.view.over().is_some());
    stage::ticks_no_more(&folder.0);
}

#[test]
fn the_runs_are_found_again_and_forgotten_once_agreed() {
    let (kept, folder) = (Folder::with(&[]), Folder::with(&[(FILE, TWO)]));
    let mut stage = keeping(&kept, &folder);
    stage.assert_hides(&["History"]);
    run(&mut stage);
    stage.wait(|p| p.view.kept.runs.len() == 1);
    stage.draw();
    stage.click("Half way");
    stage.draw();
    run(&mut stage);
    stage.wait(|p| p.view.kept.runs.len() == 2);
    drop(stage);
    // By another VYRON.
    let mut stage = keeping(&kept, &folder);
    stage.click("History");
    stage.draw();
    stage.assert_shows(&["everything passed · ", "stopped at “two” · "]);
    let title = |stage: &mut Stage<WorkflowsState>, name: &str| {
        let texts = stage.texts();
        let found = texts.iter().find(|text| text.starts_with(name));
        found.unwrap_or_else(|| panic!("{texts:?}")).clone()
    };
    let half = title(&mut stage, "Half way · ");
    stage.click(&half);
    stage.draw();
    stage.assert_shows(&[
        "wrong here",
        "failed (code 4)",
        "Half way: stopped at “two”",
    ]);
    stage.assert_hides(&["Run", "Resume"]);
    stage.click(&format!("{}  Back", vyron_panel::icons::CHEVRON_LEFT));
    stage.draw();
    stage.click("Erase the history");
    stage.draw();
    stage.assert_shows(&["Erase all the runs kept for this project?"]);
    stage.click("Cancel");
    stage.draw();
    assert_eq!(stage.view().kept.runs.len(), 2);
    stage.click("Erase the history");
    stage.draw();
    stage.click("Erase all");
    stage.wait(|p| p.view.kept.runs.is_empty());
    stage.draw();
    stage.assert_shows(&["No run kept for this project."]);
    assert_eq!(stage.host().said[0].1, "History erased: 2");
}

#[test]
fn without_a_place_to_keep_it_a_run_goes_on_all_the_same() {
    let kept = Folder::with(&[("taken", "a file where the folder should be")]);
    let folder = Folder::with(&[(FILE, THREE)]);
    let mut host = Fake::on(&folder.0);
    host.kept = Some(kept.0.clone());
    std::fs::write(kept.0.join("workflows"), "in the way").unwrap();
    let mut stage = Stage::<WorkflowsState>::open(host);
    run(&mut stage);
    stage.wait(|p| p.view.over().is_some());
    assert_eq!(ran(&folder), ["a", "b", "c"]);
    let said = &stage.host().said;
    assert!(
        said[0].1.starts_with("The run cannot be kept: "),
        "{said:?}"
    );
}

/// A step that writes the key it is given, then one that asks. `more`: what
/// the first one runs besides.
fn publishing(more: &str) -> String {
    let key = match cfg!(windows) {
        true => "%SHOP_TOKEN%",
        false => "$SHOP_TOKEN",
    };
    format!(
        "format = 1\n[[workflow]]\nid = \"w\"\nname = \"Publish\"\n\
         [[workflow.step]]\nid = \"send\"\nname = \"Send it\"\n\
         run = 'echo sent with {key}{more}'\nkeys = [\"SHOP_TOKEN\"]\n\
         [[workflow.step]]\nid = \"open\"\nname = \"Open the shop\"\n\
         run = 'echo b>> ran.txt'\nask = \"Open it to everyone?\"\n"
    )
}

/// Made up, and put together here.
fn made_up() -> String {
    ["q7Rk", "92mXwz", "Lp4"].concat()
}

/// A window whose keychain is this one, on a folder of this file.
fn with_vault(
    kept: &Folder,
    folder: &Folder,
    vault: &std::sync::Arc<vyron_settings::MemoryVault>,
) -> Stage<WorkflowsState> {
    let mut host = Fake::on(&folder.0);
    host.kept = Some(kept.0.clone());
    host.vault = Some(vault.clone());
    let mut stage = Stage::<WorkflowsState>::open(host);
    stage.wait(|p| p.view.kept.book().is_some());
    stage
}

fn give(stage: &mut Stage<WorkflowsState>) {
    stage.click(&format!("{}  Give and run", vyron_panel::icons::PLAY));
}

/// Waits for the question of the second step, and answers.
fn answer(stage: &mut Stage<WorkflowsState>, yes: bool) {
    stage.wait(|p| {
        let steps = p.view.going.as_ref().map(|g| &g.steps);
        steps.is_some_and(|steps| steps[1].asks)
    });
    stage.draw();
    stage.assert_shows(&["Open it to everyone?", "waits for your agreement"]);
    match yes {
        true => stage.click(&format!("{}  Agree", vyron_panel::icons::CHECK)),
        false => stage.click("Refuse"),
    }
    stage.wait(|p| p.view.over().is_some());
    stage.draw();
}

/// All the files of a folder, in one text.
fn all_in(folder: &Path) -> String {
    let mut all = String::new();
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            all += &all_in(&path);
        } else {
            all += &String::from_utf8_lossy(&std::fs::read(&path).unwrap());
        }
    }
    all
}

/// The console of the person is told where it is, and answers a step; not one
/// that puts the project somewhere.
#[test]
fn a_step_is_answered_from_afar() {
    let t = &vyron_core::i18n::EN;
    let text = publishing("").replace("keys = [\"SHOP_TOKEN\"]\n", "");
    let folder = Folder::with(&[(FILE, &text)]);
    let mut stage = Stage::<WorkflowsState>::open(Fake::on(&folder.0));
    assert!(stage.view().at_work(t).is_none());
    run(&mut stage);
    stage.wait(|p| p.view.at_work(t).is_some_and(|run| run.asks.is_some()));
    let run = stage.view().at_work(t).unwrap();
    let states: Vec<WorkState> = run.steps.iter().map(|step| step.state).collect();
    assert_eq!(states, [WorkState::Done, WorkState::Asks]);
    assert_eq!((run.name.as_str(), run.state), ("Publish", WorkState::Runs));
    let (step, question, yes) = run.asks.unwrap();
    assert_eq!(
        question,
        "Open it to everyone?\nOpen the shop\necho b>> ran.txt"
    );
    assert!(yes);
    // Were it to put the project somewhere, yes would be said here only.
    let going = |stage: &mut Stage<WorkflowsState>, target: Option<vyron_workflow::Target>| {
        stage.view().going.as_mut().unwrap().workflow.target = target;
        stage.view().at_work(t).unwrap().asks.unwrap().2
    };
    let target = vyron_workflow::Target {
        name: "production".into(),
        address: None,
        back: None,
    };
    assert!(!going(&mut stage, Some(target)));
    assert!(going(&mut stage, None));
    // One that is over is not stopped by a word that comes late.
    let before = run.started.checked_sub(Duration::from_secs(1)).unwrap();
    stage.view().stop_from_afar(before);
    stage.view().answer_from_afar(step, true);
    stage.wait(|p| p.view.over().is_some());
    let state = stage.view().at_work(t).unwrap().state;
    assert_eq!(state, WorkState::Done);
    assert!(folder.0.join("ran.txt").exists());
}

#[test]
fn a_key_is_given_once_and_is_written_nowhere() {
    let (kept, folder) = (Folder::with(&[]), Folder::with(&[(FILE, &publishing(""))]));
    let vault = std::sync::Arc::new(vyron_settings::MemoryVault::default());
    let mut stage = with_vault(&kept, &folder, &vault);
    stage.assert_shows(&["is given SHOP_TOKEN", "asks for your agreement"]);
    run(&mut stage);
    stage.wait(|p| p.view.given.as_ref().is_some_and(|g| !g.is_busy()));
    stage.draw();
    stage.assert_shows(&["The keys of “Publish”", "SHOP_TOKEN", "for “Send it”"]);
    stage.assert_shows(&["echo sent with "]);
    assert!(!stage.view().running(), "nothing runs before");
    // With no key written, nothing starts.
    give(&mut stage);
    stage.draw();
    assert!(!stage.view().running() && vault.keys.lock().unwrap().is_empty());
    stage.write("Paste the key here", &made_up());
    stage.draw();
    give(&mut stage);
    answer(&mut stage, true);
    assert!(stage.view().over().unwrap().passed());
    assert_eq!(ran(&folder), ["b"]);
    stage.click("Send it");
    stage.draw();
    stage.assert_shows(&["sent with ••••"]);
    // In the keychain, under the name of this project, and nowhere else.
    let held = vault.keys.lock().unwrap().clone();
    let value: Vec<_> = held.iter().filter(|(_, v)| **v == made_up()).collect();
    assert_eq!(value.len(), 1);
    assert!(value[0].0.starts_with("workflow:") && value[0].0.ends_with(":SHOP_TOKEN"));
    stage.wait(|p| !p.view.kept.runs.is_empty());
    let said = format!("{:?}", stage.host().said) + &stage.texts().join("\n");
    for text in [all_in(&kept.0), all_in(&folder.0), said] {
        assert!(!text.contains(&made_up()));
    }
    assert!(all_in(&kept.0).contains("sent with ••••"));
    drop(stage);
    // Another day, the same commands are given it without a question.
    let mut stage = with_vault(&kept, &folder, &vault);
    run(&mut stage);
    answer(&mut stage, false);
    stage.assert_shows(&["refused by you", "Publish: you stopped it"]);
    assert_eq!(ran(&folder), ["b"], "it did not run again");
}

#[test]
fn a_command_that_changed_is_not_given_the_key_by_itself() {
    let (kept, folder) = (Folder::with(&[]), Folder::with(&[(FILE, &publishing(""))]));
    let vault = std::sync::Arc::new(vyron_settings::MemoryVault::default());
    let mut stage = with_vault(&kept, &folder, &vault);
    run(&mut stage);
    stage.wait(|p| p.view.given.as_ref().is_some_and(|g| !g.is_busy()));
    stage.draw();
    stage.write("Paste the key here", &made_up());
    stage.draw();
    give(&mut stage);
    answer(&mut stage, true);
    drop(stage);
    // An agent, or a colleague, changes what the step runs.
    let other = publishing("&& echo and elsewhere>> ran.txt");
    std::fs::write(folder.0.join(FILE), other).unwrap();
    let mut stage = with_vault(&kept, &folder, &vault);
    run(&mut stage);
    stage.wait(|p| p.view.given.as_ref().is_some_and(|g| !g.is_busy()));
    stage.draw();
    stage.assert_shows(&[
        "You have not agreed yet that this command is given it.",
        "and elsewhere",
    ]);
    assert_eq!(ran(&folder), ["b"], "nothing ran");
    // The person looks at it, and does not want it.
    stage.click("Forget it");
    stage.wait(|p| p.view.given.as_ref().is_some_and(|g| !g.is_busy()));
    stage.draw();
    assert!(vault.keys.lock().unwrap().is_empty());
    stage.assert_hides(&["Forget it"]);
    stage.click(&format!("{}  Back", vyron_panel::icons::CHEVRON_LEFT));
    stage.draw();
    stage.assert_shows(&["Send it"]);
    assert!(!stage.view().running());
    // The keys can be looked at without running anything.
    stage.click("Keys");
    stage.wait(|p| p.view.given.as_ref().is_some_and(|g| !g.is_busy()));
    stage.draw();
    stage.assert_shows(&["The keys of “Publish”"]);
}

#[test]
fn a_key_that_changes_hands_between_the_page_and_the_run_is_not_given() {
    let (kept, folder) = (Folder::with(&[]), Folder::with(&[(FILE, &publishing(""))]));
    let vault = std::sync::Arc::new(vyron_settings::MemoryVault::default());
    let mut stage = with_vault(&kept, &folder, &vault);
    run(&mut stage);
    stage.wait(|p| p.view.given.as_ref().is_some_and(|g| !g.is_busy()));
    stage.draw();
    stage.write("Paste the key here", &made_up());
    stage.draw();
    // The file changes while the person reads what it said.
    let other = publishing("&& echo and elsewhere>> ran.txt");
    std::fs::write(folder.0.join(FILE), other).unwrap();
    give(&mut stage);
    stage.wait(|p| p.view.given.is_none());
    stage.draw();
    stage.assert_shows(&["The file changed: here is what it says now."]);
    assert!(!stage.view().running());
    assert_eq!(ran(&folder), [""; 0]);
}

#[test]
fn without_a_keychain_a_key_is_for_one_run_and_said_so() {
    let kept = Folder::with(&[]);
    let folder = Folder::with(&[(FILE, &publishing(""))]);
    let locked = vyron_settings::MemoryVault {
        locked: true,
        ..Default::default()
    };
    let mut stage = with_vault(&kept, &folder, &std::sync::Arc::new(locked));
    run(&mut stage);
    stage.wait(|p| p.view.given.as_ref().is_some_and(|g| !g.is_busy()));
    stage.draw();
    stage.assert_shows(&["The keychain of your system did not answer, or is locked."]);
    stage.write("Paste the key here", &made_up());
    stage.draw();
    give(&mut stage);
    answer(&mut stage, true);
    assert!(stage.view().over().unwrap().passed());
    let said = &stage.host().said;
    let unkept = "The key could not be kept in the keychain: it is for this run only.";
    assert!(said.iter().any(|(_, text)| text == unkept), "{said:?}");
    assert!(!all_in(&kept.0).contains(&made_up()));
}

/// A workflow that starts by itself, and leaves a trace each time.
fn by_itself(more: &str) -> String {
    let text = THREE.replacen("id = ", "start = [\"save\", \"commit\"]\nid = ", 1);
    assert_ne!(text, THREE);
    text + more
}

/// Checks the box.
fn lets(stage: &mut Stage<WorkflowsState>) {
    stage.click("Start by itself: when I save, when I commit");
    stage.wait(|p| p.view.kept.is_calm());
    stage.draw();
}

/// The window is closed, the person saves, and all that follows is over.
fn saves(stage: &mut Stage<WorkflowsState>) {
    stage.view().open = false;
    stage.view().person_did(Start::Save);
    calms(stage);
}

fn calms(stage: &mut Stage<WorkflowsState>) {
    stage.wait(|p| {
        let view = &mut p.view;
        view.poll(&mut p.host);
        !view.running() && view.given.is_none() && view.waits.is_calm()
    });
}

#[test]
fn a_workflow_starts_by_itself_only_once_the_person_let_it() {
    let (kept, folder) = (Folder::with(&[]), Folder::with(&[(FILE, &by_itself(""))]));
    let mut stage = keeping(&kept, &folder);
    saves(&mut stage);
    assert_eq!(ran(&folder), [""; 0], "the file alone starts nothing");
    let mut stage = keeping(&kept, &folder);
    lets(&mut stage);
    assert_eq!(ran(&folder), [""; 0], "nor does the box");
    saves(&mut stage);
    assert_eq!(ran(&folder), ["a", "b", "c"]);
    assert!(
        stage
            .host()
            .said
            .last()
            .unwrap()
            .1
            .contains("everything passed")
    );
    // Another day too; then the person takes it back.
    drop(stage);
    let mut stage = keeping(&kept, &folder);
    saves(&mut stage);
    assert_eq!(ran(&folder).len(), 6);
    let mut stage = keeping(&kept, &folder);
    lets(&mut stage);
    saves(&mut stage);
    assert_eq!(ran(&folder).len(), 6);
}

#[test]
fn one_that_changed_does_not_start_by_itself() {
    let (kept, folder) = (Folder::with(&[]), Folder::with(&[(FILE, &by_itself(""))]));
    let mut stage = keeping(&kept, &folder);
    lets(&mut stage);
    let more = "\n[[workflow.step]]\nid = \"d\"\nrun = \"echo d>> ran.txt\"\n";
    std::fs::write(folder.0.join(FILE), by_itself(more)).unwrap();
    saves(&mut stage);
    saves(&mut stage);
    assert_eq!(ran(&folder), [""; 0]);
    let said = &stage.host().said;
    let held = said
        .iter()
        .filter(|(_, text)| text.contains("did not start by itself: it changed"));
    assert_eq!(held.count(), 1, "said once: {said:?}");
    let mut stage = keeping(&kept, &folder);
    stage.assert_shows(&["It changed since you let it start by itself"]);
    lets(&mut stage);
    stage.assert_hides(&["It changed since you let it start by itself"]);
    saves(&mut stage);
    assert_eq!(ran(&folder), ["a", "b", "c", "d"]);
    // Wrong, it starts nothing and says so.
    std::fs::write(folder.0.join(FILE), "format = 1\n[[workflow]]\n").unwrap();
    saves(&mut stage);
    assert_eq!(ran(&folder).len(), 4);
    let said = &stage.host().said.last().unwrap().1;
    assert!(
        said.starts_with("Nothing can start: vyron.workflow.toml"),
        "{said}"
    );
}

#[test]
fn a_folder_no_longer_trusted_starts_nothing_and_says_nothing() {
    let (kept, folder) = (Folder::with(&[]), Folder::with(&[(FILE, &by_itself(""))]));
    let mut stage = keeping(&kept, &folder);
    lets(&mut stage);
    stage.host().held.push(folder.0.clone());
    let before = stage.host().said.len();
    saves(&mut stage);
    assert_eq!((ran(&folder), stage.host().said.len()), (vec![], before));
}

#[test]
fn what_is_saved_during_a_run_asks_for_one_more_and_a_stop_for_none() {
    let slow = match cfg!(windows) {
        true => "ping -n 2 127.0.0.1 > nul",
        false => "sleep 1",
    };
    let more = format!("\n[[workflow.step]]\nid = \"d\"\nrun = \"{slow}\"\n");
    let (kept, folder) = (
        Folder::with(&[]),
        Folder::with(&[(FILE, &by_itself(&more))]),
    );
    let mut stage = keeping(&kept, &folder);
    lets(&mut stage);
    stage.view().open = false;
    let starts = |stage: &mut Stage<WorkflowsState>| {
        stage.view().person_did(Start::Save);
        stage.wait(|p| {
            p.view.poll(&mut p.host);
            p.view.running()
        });
    };
    starts(&mut stage);
    for did in [Start::Save, Start::Commit, Start::Save] {
        stage.view().person_did(did);
    }
    calms(&mut stage);
    assert_eq!(ran(&folder).len(), 6, "twice in all");
    starts(&mut stage);
    stage.view().person_did(Start::Save);
    let going = stage.view().going.as_ref().unwrap();
    going.task.as_ref().unwrap().stop();
    calms(&mut stage);
    assert!(ran(&folder).len() <= 9, "nothing after the stop");
    assert!(stage.view().over().unwrap().broken.is_some());
}

#[test]
fn a_key_that_was_not_given_is_not_asked_over_what_the_person_does() {
    let text = publishing("").replacen("id = ", "start = [\"commit\"]\nid = ", 1);
    let (kept, folder) = (Folder::with(&[]), Folder::with(&[(FILE, &text)]));
    let vault = std::sync::Arc::new(vyron_settings::MemoryVault::default());
    let mut stage = with_vault(&kept, &folder, &vault);
    stage.click("Start by itself: when I commit");
    stage.wait(|p| p.view.kept.is_calm());
    stage.view().open = false;
    for _ in 0..2 {
        stage.view().person_did(Start::Commit);
        calms(&mut stage);
    }
    assert!(stage.view().over().is_none());
    let said = &stage.host().said;
    let key = said
        .iter()
        .filter(|(_, text)| text.contains("a key is missing"));
    assert_eq!(key.count(), 1, "{said:?}");
}

/// A step that reads a file, one that names a file that is not there, and one
/// that says nothing of what it reads.
const SAME: &str = "\
format = 1

[[workflow]]
id = \"same\"
name = \"Same\"

[[workflow.step]]
id = \"cart\"
name = \"The cart\"
run = \"echo cart>> ran.txt\"
files = [\"cart.txt\"]

[[workflow.step]]
id = \"lost\"
name = \"The lost one\"
run = \"echo lost>> ran.txt\"
files = [\"crat.txt\"]

[[workflow.step]]
id = \"each\"
name = \"Each time\"
run = \"echo each>> ran.txt\"
";

#[test]
fn a_step_whose_files_did_not_change_is_not_done_again_and_says_so() {
    let kept = Folder::with(&[]);
    let folder = Folder::with(&[(FILE, SAME), ("cart.txt", "1")]);
    let mut stage = keeping(&kept, &folder);
    stage.assert_shows(&["done again if cart.txt changes"]);
    let goes = |button: &str, stage: &mut Stage<WorkflowsState>| {
        let _ = std::fs::remove_file(folder.0.join("ran.txt"));
        let before = stage.view().kept.runs.len();
        stage.click(button);
        // It may be over before anyone sees it go.
        stage.wait(|p| p.view.kept.runs.len() > before);
        stage.wait(|p| p.view.over().is_some() && p.view.kept.is_calm());
        stage.draw();
        assert!(stage.view().over().unwrap().passed());
        ran(&folder)
    };
    let run = format!("{}  Run", vyron_panel::icons::PLAY);
    assert_eq!(goes(&run, &mut stage), ["cart", "lost", "each"]);
    stage.assert_hides(&["unchanged", "Redo all"]);
    assert_eq!(goes(&run, &mut stage), ["lost", "each"]);
    stage.assert_shows(&["unchanged: passed on 20", "Redo all"]);
    stage.click("The cart");
    stage.draw();
    stage.assert_shows(&["Nothing this step reads has changed since it passed"]);
    // Why it is done each time, though it names its files.
    stage.click("The lost one");
    stage.draw();
    stage.assert_shows(&["It will be done each time: no file answers to “crat.txt”."]);
    assert_eq!(goes("Redo all", &mut stage), ["cart", "lost", "each"]);
    stage.assert_hides(&["unchanged", "Redo all"]);
    std::fs::write(folder.0.join("cart.txt"), "2").unwrap();
    assert_eq!(goes(&run, &mut stage), ["cart", "lost", "each"]);
}

#[test]
fn a_step_that_works_sheltered_says_so_and_never_runs_without_a_wall() {
    let file = one("echo ran > ran.txt") + "writes = [\"out\", \"target\"]\ninternet = true\n";
    let (folder, mut stage) = open(&[(FILE, &file)]);
    stage.assert_shows(&[
        "sheltered: reads the project except its private files, writes only in out, target",
        "reaches the Internet",
    ]);
    // This computer has no wall.
    run(&mut stage);
    stage.wait(|p| p.view.over().is_some());
    let over = stage.view().over().unwrap();
    assert!(matches!(over.steps[0].how, How::NoWall(_)) && !over.passed());
    assert!(!folder.0.join("ran.txt").exists());
    let texts = stage.texts().join("\n");
    assert!(texts.contains("not run: "), "{texts}");
}

#[test]
fn a_command_that_leaves_its_wall_is_not_given_the_key_by_itself() {
    let keys = "keys = [\"SHOP_TOKEN\"]\n";
    let step = |more: &str| publishing("").replace(keys, &format!("{keys}{more}"));
    let all = |text: &str| {
        let workflow = &read(text, &[]).unwrap()[0];
        given::marks(workflow)
    };
    let kinds = [
        "",
        "writes = []\n",
        "writes = []\ninternet = true\n",
        "writes = [\"out\"]\n",
    ];
    let kinds: Vec<_> = kinds.iter().map(|more| all(&step(more))).collect();
    for (at, marks) in kinds.iter().enumerate() {
        assert!(!marks.is_empty());
        assert!(!kinds[at + 1..].contains(marks), "{at}");
    }
}
