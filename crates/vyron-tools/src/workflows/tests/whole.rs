//! A workflow added, changed or taken away as a whole, from the window.

use super::*;

const SHOP: &str = "\
format = 1

# Every day.
[[workflow]]
id = \"shop\"
name = \"Shop\"

[[workflow.step]]
id = \"build\"
run = \"echo built\"
";

const NIGHT: &str = "
# On Sundays.
[[workflow]]
id = \"night\"
name = \"Night\"

[[workflow.step]]
id = \"only\"
run = \"echo slept\"
";

fn file(folder: &Folder) -> String {
    std::fs::read_to_string(folder.0.join(FILE)).unwrap()
}

fn save() -> String {
    format!("{}  Save", vyron_panel::icons::CHECK)
}

#[test]
fn a_workflow_is_named_and_may_start_by_itself() {
    let (kept, folder) = (Folder::with(&[]), Folder::with(&[(FILE, SHOP)]));
    let mut stage = keeping(&kept, &folder);
    stage.click("Change the workflow");
    stage.assert_shows(&["Change “Shop”", "Can start by itself", "VYRON chooses"]);
    assert!(!stage.is_enabled(&save()), "nothing changed yet");
    // The last one of the file is not taken away.
    stage.assert_hides(&["Remove this workflow"]);
    stage.click("when I save");
    assert_eq!(file(&folder), SHOP);
    stage.click(&save());
    let start = "name = \"Shop\"\nstart = [\"save\"]\n";
    assert_eq!(file(&folder), SHOP.replace("name = \"Shop\"\n", start));
    // The file only says that it may: the person has not agreed yet.
    stage.assert_shows(&[
        "is written: only what you changed",
        "Start by itself: when I save",
    ]);
    let workflow = stage.view().workflow().unwrap().clone();
    assert_eq!(
        stage.view().kept.alone(&workflow),
        Some(vyron_workflow::Alone::No)
    );
    stage.click("Undo the change");
    assert_eq!(file(&folder), SHOP);
}

#[test]
fn a_workflow_is_added_with_its_first_step() {
    let (folder, mut stage) = open(&[(FILE, SHOP)]);
    stage.click("Add a workflow");
    stage.assert_shows(&["One more workflow", "Its first step"]);
    stage.assert_hides(&["Waits for", "Runs"]);
    stage.assert_shows(&["Say what the step does"]);
    assert!(!stage.is_enabled(&save()), "its step does nothing yet");
    stage.write("For example: Before publishing", "Before sending");
    stage.write("The command, as in the terminal", "echo weighed");
    stage.click(&save());
    let added = "\n[[workflow]]\nid = \"before-sending\"\nname = \"Before sending\"\n\n\
                 [[workflow.step]]\nid = \"step\"\nrun = \"echo weighed\"\n";
    assert_eq!(file(&folder), format!("{SHOP}{added}"));
    // It is the one shown, and it runs.
    assert_eq!(stage.view().workflow().unwrap().id, "before-sending");
    run(&mut stage);
    stage.wait(|p| p.view.over().is_some());
    assert_eq!(stage.view().over().unwrap().broken, None);
    // A step more goes in this one.
    stage.click("Add a step after it");
    stage.assert_shows(&["Waits for"]);
}

#[test]
fn a_workflow_goes_away_once_the_person_is_sure() {
    let all = format!("{SHOP}{NIGHT}");
    let (folder, mut stage) = open(&[(FILE, &all)]);
    stage.click("Night");
    stage.click("Change the workflow");
    stage.click("Remove this workflow");
    stage.assert_shows(&["Remove “Night” and all its steps?"]);
    stage.click("Cancel");
    stage.assert_hides(&["and all its steps?"]);
    assert_eq!(file(&folder), all);
    stage.click("Remove this workflow");
    stage.click("Remove this workflow");
    assert_eq!(file(&folder), SHOP);
    assert_eq!(stage.view().workflow().unwrap().id, "shop");
    stage.click("Undo the change");
    assert_eq!(file(&folder), all);
}

#[test]
fn a_file_changed_by_another_hand_is_left() {
    let (folder, mut stage) = open(&[(FILE, SHOP)]);
    for button in ["Change the workflow", "Add a workflow"] {
        std::fs::write(folder.0.join(FILE), SHOP).unwrap();
        stage.click(button);
        if button == "Add a workflow" {
            stage.write("The command, as in the terminal", "echo mine");
        } else {
            stage.click("when I commit");
        }
        let theirs = SHOP.replace("echo built", "echo theirs");
        std::fs::write(folder.0.join(FILE), &theirs).unwrap();
        stage.click(&save());
        assert_eq!(file(&folder), theirs, "{button}");
        stage.assert_shows(&["The file changed meanwhile", "echo theirs"]);
        std::fs::write(folder.0.join(FILE), SHOP).unwrap();
        // What is shown is not what the file says any more.
        stage.click(button);
        stage.assert_shows(&["The file changed meanwhile"]);
    }
}

/// One that puts the project somewhere never starts by itself: it is not even
/// offered.
#[test]
fn a_delivery_has_no_start_to_choose() {
    let text = SHOP.replace(
        "name = \"Shop\"\n",
        "name = \"Shop\"\ntarget = \"production\"\n",
    );
    let (_folder, mut stage) = open(&[(FILE, &text)]);
    stage.click("Change the workflow");
    stage.assert_shows(&["Name of the workflow", "Steps at once, at most"]);
    stage.assert_hides(&["Can start by itself"]);
}
