use super::*;
use crate::stage::{self, Folder, Stage};
use vyron_panel::fake::{self, Fake};
use vyron_panel::task::Task;

/// A project whose own task prints what two compilers would, then fails.
fn shop(errors: &str) -> Folder {
    let folder = Folder::with(&[
        ("till.c", "int total;\n"),
        ("till.go", "package shop\n"),
        ("said.txt", errors),
    ]);
    tells(&folder, "exit 2");
    folder
}

fn write(folder: &Folder, file: &str, text: &str) {
    let file = folder.0.join(file);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, text).unwrap();
}

/// How the build of the project goes from now on.
fn tells(folder: &Folder, end: &str) {
    let show = if cfg!(windows) { "type" } else { "cat" };
    let command = format!("{show} said.txt&& {end}");
    let task = format!("[[task]]\nname = \"all\"\ncommand = '{command}'\ngroup = \"build\"\n");
    write(folder, ".vyron/tasks.toml", &task);
}

/// The words of the button: the title begins with the same one.
const BUILD: &str = "  Build";

const TWO: &str = "till.c:1:5: error: 'total' is wrong\n./till.go:1:9: undefined: shop\n\
                   till.c:1:1: warning: unused\n";

/// The project, and the folder where VYRON keeps things.
fn open(folder: &Folder, kept: &Folder) -> Stage<BuildCenterState> {
    let host = Fake {
        kept: Some(kept.0.clone()),
        project: Some(Known::at_once(Some(fake::project_in(&kept.0, &folder.0)))),
        ..Fake::on(&folder.0)
    };
    let mut stage = Stage::<BuildCenterState>::open(host);
    stage.wait(|p| p.view.history.is_none());
    stage
}

fn build(stage: &mut Stage<BuildCenterState>, builds: usize) {
    stage.click(BUILD);
    stage.wait(|p| !p.view.building());
    assert_eq!(stage.view().error, None);
    assert_eq!(stage.view().builds.len(), builds);
}

#[test]
fn an_error_leads_to_its_line_and_the_builds_are_kept() {
    let (folder, kept) = (shop(TWO), Folder::with(&[]));
    let mut stage = open(&folder, &kept);
    stage.assert_shows(&["Nothing was built yet."]);
    build(&mut stage, 1);
    let said = stage.host().said.pop().map(|(_, text)| text);
    let wanted = "Failed: all · errors: 2, in Build Center";
    assert_eq!(said.as_deref(), Some(wanted));
    stage.assert_shows(&["'total' is wrong", "undefined: shop", "unused"]);
    // Nothing to compare the first one with.
    stage.assert_hides(&["New", "no longer there"]);
    // Only the warnings.
    stage.click("Warnings (1)");
    stage.assert_hides(&["undefined: shop"]);
    stage.click("Errors (2)");
    stage.assert_hides(&["unused"]);

    // One is repaired, another comes.
    write(
        &folder,
        "said.txt",
        "till.go:1:9: undefined: shop\ntill.c:1:2: error: other\n",
    );
    build(&mut stage, 2);
    stage.assert_shows(&[
        "New",
        "Errors no longer there: 1",
        "+1 since the one before",
    ]);
    stage.click("undefined: shop");
    let place = (folder.0.join("till.go"), 0, 8);
    assert_eq!(stage.host().places.last(), Some(&place));
    assert!(!stage.view().open);

    // Another VYRON finds them again.
    drop(stage);
    tells(&folder, "exit 0");
    write(&folder, "said.txt", "done\n");
    let mut stage = open(&folder, &kept);
    stage.assert_shows(&["Errors no longer there: 1", "Failed"]);
    build(&mut stage, 3);
    stage.assert_shows(&["Succeeded", "Nothing to report here."]);

    stage.click("Forget the history");
    stage.assert_shows(&["Nothing to report here."]);
    stage.click("Sure? Click again");
    stage.wait(|p| p.view.forgetting.is_none());
    stage.assert_shows(&["Nothing was built yet."]);
    drop(stage);
    let stage = open(&folder, &kept);
    assert!(stage.shows("Nothing was built yet."));
}

#[test]
fn a_bar_shows_a_build_again() {
    let (folder, kept) = (shop(TWO), Folder::with(&[]));
    let mut stage = open(&folder, &kept);
    let ended = |at, message: &str| Build {
        at,
        title: "all".to_owned(),
        command: "make".to_owned(),
        took: 1000 * at.unsigned_abs(),
        exit: Some(1),
        tail: message.to_owned(),
        ..Build::default()
    };
    stage.view().builds = vec![ended(1, "the first"), ended(2, "the second")];
    stage.draw();
    stage.assert_shows(&["the second", "before: 1.0 s (+100%)"]);
    // The first bar is just above the filters.
    let all = stage
        .placed()
        .into_iter()
        .find(|(text, _)| text == "All (0)");
    let under = all.map(|(_, place)| place.left_top()).unwrap();
    stage.click_at(under + vec2(2.0, -20.0));
    stage.assert_shows(&["the first"]);
    stage.assert_hides(&["the second"]);
}

#[test]
fn nothing_is_built_before_the_folder_is_trusted_and_without_a_task() {
    let (folder, kept) = (shop(TWO), Folder::with(&[]));
    let mut stage = open(&folder, &kept);
    stage.host().held = vec![folder.0.clone()];
    stage.click(BUILD);
    assert!(!stage.view().building() && stage.view().builds.is_empty());

    let empty = Folder::with(&[]);
    stage.goes_to(Some(&empty.0));
    stage.assert_shows(&["No task that builds this project was found."]);
    stage.assert_hides(&["Nothing was built yet."]);
    stage.view().open = true;
    stage.goes_to(None);
    stage.assert_shows(&["Open a project folder first."]);
}

/// The version the project asks for is looked at first: the build waits.
#[test]
fn a_build_waits_for_the_versions_of_the_project() {
    let (folder, kept) = (shop(TWO), Folder::with(&[]));
    let mut stage = open(&folder, &kept);
    for (answer, builds) in [(Versions::No, 0), (Versions::Good, 1)] {
        stage.host().versions = Versions::Wait;
        stage.click(BUILD);
        stage.draw();
        assert!(!stage.view().building());
        stage.host().versions = answer;
        stage.draw();
        stage.wait(|p| !p.view.building());
        assert_eq!(stage.view().builds.len(), builds);
    }
}

/// A build said in a terminal is read, kept, and told.
#[test]
fn a_build_of_a_terminal_is_kept_too() {
    let (folder, kept) = (shop(TWO), Folder::with(&[]));
    let mut stage = open(&folder, &kept);
    let task = tasks::detect(&folder.0).0.remove(0);
    let end = (Some(1), Duration::from_secs(2));
    let mut text = Some(TWO.to_owned());
    stage.wait(|p| {
        if let Some(text) = text.take() {
            (p.view).built_in_terminal(&mut p.host, &task, &folder.0, text, end);
        }
        p.view.readings.is_empty()
    });
    stage.assert_shows(&["'total' is wrong", "2.0 s"]);
    let said = stage.host().said.pop().map(|(_, text)| text);
    assert!(said.is_some_and(|said| said.contains("errors: 2")));
    drop(stage);
    let mut stage = open(&folder, &kept);
    assert_eq!(stage.view().builds.len(), 1);
}

/// It goes on during a visit to another project, and is kept for its own.
#[test]
fn a_build_goes_on_during_a_visit() {
    let (first, second) = (shop(TWO), shop(TWO));
    let mut stage = Stage::<BuildCenterState>::open(Fake::on(&first.0));
    stage.host().goes_on = true;
    let going = |folder: &Folder| {
        let asked = Asked {
            title: "all".to_owned(),
            command: stage::ticking().to_owned(),
            root: folder.0.clone(),
            folder: folder.0.clone(),
        };
        let build = asked.clone();
        Some(Live {
            asked,
            task: Task::spawn("tests-build", &vyron_panel::task::Repaint::default(), {
                move |w| {
                    (
                        builds::build(&build, None, &|| true, w.stop_flag(), &mut |_, _| {}),
                        None,
                    )
                }
            }),
            lines: VecDeque::new(),
            errors: 0,
            started: Instant::now(),
        })
    };
    stage.view().live = going(&first);
    stage::ticks(&first.0);
    stage.goes_to(Some(&second.0));
    assert!(!stage.view().building());
    assert!(Tool::away(stage.view(), &first.0).is_some());
    stage::ticks_again(&first.0);
    stage.goes_to(Some(&first.0));
    assert!(stage.view().building());
    stage.click("Stop");
    stage.wait(|p| !p.view.building());
    // The person stopped it: there is nothing to say, nor to keep.
    assert!(stage.view().builds.is_empty());

    // Its folder is closed: it stops.
    stage.host().goes_on = false;
    stage.view().live = going(&first);
    stage::ticks(&first.0);
    stage.goes_to(Some(&second.0));
    stage::ticks_no_more(&first.0);
}
