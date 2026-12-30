//! The steps changed from the drawing: what is written, and what never is.

use super::*;

const SHOP: &str = "\
# The shop of Nora.
format = 1

[[workflow]]
id = \"shop\"
name = \"Shop\"

[[workflow.step]]
id = \"build\"
name = \"Build\"
run = \"echo built\" # quick

# Never without them.
[[workflow.step]]
id = \"unit\"
name = \"Small tests\"
run = \"echo tested\"

[[workflow.step]]
id = \"ship\"
name = \"Ship\"
run = \"echo sent\"
# To be done: tell Nora.
";

fn file(folder: &Folder) -> String {
    std::fs::read_to_string(folder.0.join(FILE)).unwrap()
}

fn save(stage: &mut Stage<WorkflowsState>) {
    stage.click(&format!("{}  Save", vyron_panel::icons::CHECK));
}

/// Opens the form of a step.
fn change(stage: &mut Stage<WorkflowsState>, step: &str) {
    stage.click(step);
    stage.click("Change");
    stage.draw();
}

/// Writes another command in the form: its field is under the drawing, whose
/// card says it too.
fn command(stage: &mut Stage<WorkflowsState>, old: &str, new: &str) {
    let placed = stage.placed().into_iter().filter(|(said, _)| said == old);
    let field = placed.max_by(|a, b| a.1.top().total_cmp(&b.1.top()));
    stage.write_at(field.unwrap().1.center(), new);
    stage.draw();
}

#[test]
fn a_step_is_changed_and_put_back_without_touching_the_rest() {
    let (folder, mut stage) = open(&[(FILE, SHOP)]);
    change(&mut stage, "Small tests");
    stage.assert_shows(&["Change “Small tests”", "Waits for"]);
    let button = format!("{}  Save", vyron_panel::icons::CHECK);
    assert!(!stage.is_enabled(&button), "nothing changed yet");
    command(&mut stage, "echo tested", "echo tested twice");
    stage.assert_shows(&["echo tested twice"]);
    assert_eq!(file(&folder), SHOP, "nothing before the person saves");
    save(&mut stage);
    let new = SHOP.replace("echo tested", "echo tested twice");
    assert_eq!(file(&folder), new);
    stage.assert_shows(&["is written: only what you changed"]);
    stage.click("Undo the change");
    assert_eq!(file(&folder), SHOP);
    stage.assert_shows(&["The file is as it was before."]);
    stage.assert_hides(&["Undo the change"]);
}

#[test]
fn a_step_is_added_and_linked_from_the_drawing() {
    let (folder, mut stage) = open(&[(FILE, SHOP)]);
    stage.click("Build");
    stage.click("Add a step after it");
    stage.draw();
    stage.assert_shows(&["One more step"]);
    // Without a command it cannot be, and it is said.
    let button = format!("{}  Save", vyron_panel::icons::CHECK);
    assert!(!stage.is_enabled(&button));
    stage.assert_shows(&["Say what the step does"]);
    stage.write("The command, as in the terminal", "echo weighed");
    assert!(stage.is_enabled(&button));
    // It waits for Build; Small tests too once its card is clicked.
    stage.click("Small tests");
    stage.draw();
    save(&mut stage);
    let text = file(&folder);
    let added = "\n[[workflow.step]]\nid = \"step\"\n\
                 needs = [\"build\", \"unit\"]\nrun = \"echo weighed\"\n";
    assert_eq!(text, format!("{SHOP}{added}"));
    // What was written runs.
    run(&mut stage);
    stage.wait(|p| p.view.over().is_some());
    assert_eq!(stage.view().over().unwrap().broken, None);
}

#[test]
fn a_step_does_not_wait_for_those_that_wait_for_it() {
    let (folder, mut stage) = open(&[(FILE, SHOP)]);
    change(&mut stage, "Small tests");
    assert!(!stage.is_enabled("Ship"), "it waits for this one");
    // Neither from the drawing.
    stage.click("Ship");
    stage.click("Cancel");
    stage.draw();
    assert_eq!(file(&folder), SHOP);
    // Not waiting for Build any more, both start at once.
    change(&mut stage, "Small tests");
    stage.click("Build");
    save(&mut stage);
    let text = file(&folder);
    assert!(
        text.contains("name = \"Small tests\"\nneeds = []\n"),
        "{text}"
    );
}

#[test]
fn a_step_goes_away_and_the_others_keep_their_order() {
    let (folder, mut stage) = open(&[(FILE, SHOP)]);
    change(&mut stage, "Small tests");
    stage.click("Remove this step");
    let text = file(&folder);
    assert!(!text.contains("unit") && !text.contains("# Never without"));
    for kept in ["# The shop of Nora.", "# quick", "# To be done: tell Nora."] {
        assert!(text.contains(kept), "{text}");
    }
    let steps = &stage.view().workflow().unwrap().steps;
    assert_eq!(steps[1].id, "ship");
    assert_eq!(
        steps[1].needs,
        [0],
        "it waits for what the other waited for"
    );
}

#[test]
fn a_file_changed_by_another_hand_is_not_written() {
    let (folder, mut stage) = open(&[(FILE, SHOP)]);
    change(&mut stage, "Build");
    command(&mut stage, "echo built", "echo mine");
    let theirs = SHOP.replace("echo sent", "echo theirs");
    std::fs::write(folder.0.join(FILE), &theirs).unwrap();
    save(&mut stage);
    assert_eq!(file(&folder), theirs);
    stage.assert_shows(&["The file changed meanwhile", "echo theirs"]);
    // Nor put back over it.
    change(&mut stage, "Build");
    command(&mut stage, "echo built", "echo mine");
    save(&mut stage);
    let both = theirs.replace("echo built", "echo mine");
    assert_eq!(
        file(&folder),
        both,
        "theirs stays under what was changed here"
    );
    let again = both.replace("echo theirs", "echo others");
    std::fs::write(folder.0.join(FILE), &again).unwrap();
    stage.click("Undo the change");
    assert_eq!(file(&folder), again);
    stage.assert_shows(&["The file changed meanwhile"]);
}

#[test]
fn what_was_typed_is_not_lost_when_the_file_cannot_be_written() {
    let (folder, mut stage) = open(&[(FILE, SHOP)]);
    let path = folder.0.join(FILE).canonicalize().unwrap();
    stage.host().unsaved.push(path);
    change(&mut stage, "Build");
    command(&mut stage, "echo built", "echo mine");
    save(&mut stage);
    assert_eq!(file(&folder), SHOP);
    stage.assert_shows(&["could not be written", "echo mine"]);
    stage.host().unsaved.clear();
    save(&mut stage);
    assert_eq!(file(&folder), SHOP.replace("echo built", "echo mine"));
}

#[test]
fn a_check_takes_the_place_of_a_command_and_what_only_suits_one() {
    let text = SHOP.replace("# quick", "# quick\nlimit = \"2m\"\ntries = 2");
    let (folder, mut stage) = open(&[(FILE, &text)]);
    change(&mut stage, "Build");
    stage.click("A check by VYRON");
    stage.draw();
    save(&mut stage);
    let new = SHOP.replace("run = \"echo built\"", "check = \"secrets\"");
    assert_eq!(file(&folder), new);
}
