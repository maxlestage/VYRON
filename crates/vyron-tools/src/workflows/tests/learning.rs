//! What the runs teach: how long it takes, and hints that open the form.

use super::*;

const LINT_TEST: &str = "\
format = 1

[[workflow]]
id = \"w\"
name = \"The one\"

[[workflow.step]]
id = \"lint\"
run = \"echo lint\"

# They need nothing of it.
[[workflow.step]]
id = \"test\"
run = \"echo test\"
";

/// The window over a project where this workflow ran so many times, each step
/// in so many seconds.
fn after(times: usize, took: &[u64], text: &str) -> (Folder, Folder, Stage<WorkflowsState>) {
    let (kept, folder) = (Folder::with(&[]), Folder::with(&[(FILE, text)]));
    let project = vyron_panel::fake::project_in(&kept.0, &folder.0);
    let book = Book::new(project.file(&kept.0.join("workflows"), ""));
    let workflow = read(text, &[]).unwrap().remove(0);
    for _ in 0..times {
        let mut pen = book.start(&workflow).unwrap();
        let ends = took.iter().enumerate().map(|(at, secs)| {
            let left = Left {
                took: Duration::from_secs(*secs),
                tries: 1,
                ..Left::nothing(How::Passed)
            };
            pen.hear(&Said::Starts(at));
            pen.hear(&Said::Ends(at, left.clone()));
            left
        });
        let steps: Vec<Left> = ends.collect();
        let mut over = Over {
            took: steps.iter().map(|left| left.took).sum(),
            steps,
            broken: None,
        };
        pen.over(&mut over).unwrap();
    }
    let stage = keeping(&kept, &folder);
    (kept, folder, stage)
}

#[test]
fn it_says_how_long_it_takes_once_it_knows() {
    let (_kept, _folder, mut stage) = after(2, &[60, 90], LINT_TEST);
    stage.draw();
    stage.assert_hides(&["Usually"]);
    let (_kept, _folder, mut stage) = after(3, &[60, 90], LINT_TEST);
    stage.draw();
    stage.assert_shows(&["Usually: about 2 min 30 s.", "1 hint from its runs"]);
}

#[test]
fn a_hint_opens_the_form_and_only_the_person_writes_it() {
    let (_kept, folder, mut stage) = after(3, &[60, 90], LINT_TEST);
    stage.draw();
    stage.click("1 hint from its runs");
    stage.assert_shows(&[
        "Hints for “The one”",
        "Worked out from its 3 recent runs",
        "It waits for “lint” only because it is written below it.",
        "would save about 1 min.",
    ]);
    stage.assert_fits(1280.0);
    stage.click("Set up the step");
    stage.assert_shows(&["Change “test”"]);
    let file = folder.0.join(FILE);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), LINT_TEST);
    stage.click("Save");
    let now = std::fs::read_to_string(&file).unwrap();
    let linked = LINT_TEST.replace("id = \"test\"\n", "id = \"test\"\nneeds = []\n");
    assert_eq!(now, linked, "one line more, and nothing else");
    // It runs the same steps: what was learnt still holds, and is followed.
    stage.draw();
    stage.assert_shows(&["Usually: about 1 min 30 s."]);
    stage.assert_hides(&["hint"]);
}

#[test]
fn what_runs_says_how_long_is_left() {
    let waits = if cfg!(windows) {
        "ping -n 60 127.0.0.1"
    } else {
        "sleep 60"
    };
    let text = LINT_TEST.replace("echo lint", waits);
    let (_kept, _folder, mut stage) = after(3, &[60, 90], &text);
    run(&mut stage);
    stage.wait(|p| {
        p.view.poll(&mut p.host);
        let going = p.view.going.as_ref();
        going.is_some_and(|going| going.steps[0].started.is_some())
    });
    stage.draw();
    stage.assert_shows(&["left, going by the last times.", "usually 1 min"]);
    // While it runs, nothing is changed: no hint.
    stage.assert_hides(&["hint"]);
    // Far past its longest time, it says so in words.
    let going = stage.view().going.as_mut().unwrap();
    going.steps[0].started = Instant::now().checked_sub(Duration::from_secs(600));
    stage.draw();
    stage.assert_shows(&["far more than usual (1 min)"]);
    stage.view().leave_with(false);
}

#[test]
fn another_step_or_another_file_teaches_nothing_of_this_one() {
    let (_kept, folder, mut stage) = after(3, &[60, 90], LINT_TEST);
    stage.draw();
    stage.assert_shows(&["Usually"]);
    let other = LINT_TEST.replace("echo test", "echo other");
    std::fs::write(folder.0.join(FILE), other).unwrap();
    stage.wait(|p| {
        p.view.show(&mut p.host);
        p.view.kept.is_calm() || {
            p.view.poll(&mut p.host);
            true
        }
    });
    stage.draw();
    stage.assert_hides(&["Usually", "hint"]);
}
