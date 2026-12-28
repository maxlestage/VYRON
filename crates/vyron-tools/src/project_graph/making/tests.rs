use super::super::GraphState;
use crate::stage::{Folder, Stage};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Duration;
use vyron_artifacts::{Made, Making as When, Shelf};
use vyron_panel::fake::{Fake, project_in};
use vyron_panel::host::{Slow, Window};
use vyron_workflow::{Book, FILE, How, Left, Said, read};

/// `app` uses `core`; `tools` is on its own.
const STEPS: &str = "format = 1\n[[workflow]]\nid = \"all\"\nname = \"Everything\"\n\
    [[workflow.step]]\nid = \"tests\"\nname = \"Try it\"\nrun = \"cargo test -p shop-core\"\n\
    [[workflow.step]]\nid = \"build\"\nname = \"Build it\"\nrun = \"cargo build -p shop-app\"\n\
    [[workflow.step]]\nid = \"pack\"\nname = \"Wrap it\"\nrun = \"sh wrap.sh\"\n\
    keep = [\"out/*\"]\n\
    [[workflow.step]]\nid = \"told\"\nrun = \"echo over\"\n";

const CI: &str = "name: Checks\non: push\njobs:\n  lint:\n    name: Read it\n\
    \x20   runs-on: ubuntu-latest\n    steps:\n      - run: cargo clippy --workspace\n\
    \x20 build:\n    name: Release it\n    runs-on: ubuntu-latest\n    steps:\n\
    \x20     - run: cargo build --release -p shop-app\n\
    \x20 wrap:\n    name: The installer\n    needs: build\n    runs-on: ubuntu-latest\n    steps:\n\
    \x20     - run: sh wrap.sh\n      - uses: actions/upload-artifact@v7\n        with:\n\
    \x20         name: shop-setup\n";

fn shop() -> Folder {
    Folder::with(&[
        (FILE, STEPS),
        (".github/workflows/ci.yml", CI),
        ("Cargo.toml", "[workspace]\n"),
        ("app/Cargo.toml", "[package]\nname = \"shop-app\"\n"),
        (
            "app/src/main.rs",
            "use shop_core::total;\nfn main() {\n    total();\n}\n",
        ),
        ("core/Cargo.toml", "[package]\nname = \"shop-core\"\n"),
        (
            "core/src/lib.rs",
            "pub fn total() {}\n\npub fn weigh() {}\n",
        ),
        ("tools/Cargo.toml", "[package]\nname = \"shop-tools\"\n"),
        ("tools/src/lib.rs", "pub fn sweep() {}\n"),
        ("out/shop.deb", "a package"),
    ])
}

/// The window, in a project whose first step passed and whose installer is
/// kept. Gives the id of its version too.
fn open(folder: &Folder, kept: &Folder, slow: Vec<Slow>) -> (Stage<GraphState>, String) {
    let project = project_in(&kept.0, &folder.0);
    let all = read(STEPS, &[]).unwrap();
    let book = Book::new(project.file(&kept.0.join("workflows"), ""));
    let mut pen = book.start(&all[0]).unwrap();
    pen.hear(&Said::Starts(0));
    let left = Left {
        how: How::Passed,
        id: None,
        took: Duration::from_secs(2),
        tries: 1,
        kept: None,
        seen: Default::default(),
    };
    pen.hear(&Said::Ends(0, left));
    drop(pen);
    let shelf = Shelf::new(project.file(&kept.0.join("artifacts"), ""));
    let made = |step: &str| Made {
        at: jiff::Timestamp::now().as_millisecond(),
        workflow: "all".to_owned(),
        step: step.to_owned(),
        origin: None,
    };
    let files = [PathBuf::from("out/shop.deb")];
    let version = shelf
        .keep(
            &folder.0,
            &files,
            When::Now(made("pack")),
            &AtomicBool::new(false),
        )
        .unwrap();
    let mut host = Fake::on(&folder.0);
    host.kept = Some(kept.0.clone());
    host.slow = slow;
    let mut stage = Stage::<GraphState>::open(host);
    stage.wait(|p| p.view.functions.code.is_some() && !p.view.is_busy());
    stage.draw();
    (stage, version.version.id.to_string())
}

fn find(stage: &mut Stage<GraphState>, name: &str) {
    stage.view().search = name.to_owned();
    stage.view().find();
    stage.wait(|p| !p.view.is_busy());
    stage.draw();
}

/// From a crate to the workflow that builds it, then to the installer.
#[test]
fn a_file_leads_to_what_builds_it_and_to_what_comes_out() {
    let (folder, kept) = (shop(), Folder::with(&[]));
    let (mut stage, version) = open(&folder, &kept, Vec::new());
    // The one that only says something is not told.
    stage.assert_shows(&["Workflows and CI (6)", "No speed measure yet"]);
    stage.assert_hides(&["told"]);
    // `core` is in what builds `app`, and in the installers.
    find(&mut stage, "core/src/lib.rs");
    stage.assert_shows(&[
        "Workflows and CI (6)",
        "Build it",
        "builds · Everything",
        "Wrap it",
        "shop.deb · 9 B",
        "Release it",
        "builds · Checks",
        "The installer",
        "Out of it: shop-setup",
        "Try it",
        "tests · Everything · passed · ",
        "Read it",
        "checks · Checks",
    ]);
    stage.click("shop.deb · 9 B");
    assert_eq!(stage.host().windows, [Window::Kept(version)]);
    assert!(!stage.view().open);

    // The tests of `core` are not those of `app`.
    let (mut stage, _) = open(&folder, &kept, Vec::new());
    find(&mut stage, "main.rs");
    stage.assert_shows(&["Workflows and CI (5)", "Build it"]);
    stage.assert_hides(&["Try it"]);
    stage.click("Build it");
    let step = Window::Step {
        workflow: "all".to_owned(),
        step: "build".to_owned(),
    };
    assert_eq!(stage.host().windows, [step]);

    let (mut stage, _) = open(&folder, &kept, Vec::new());
    find(&mut stage, "tools/src/lib.rs");
    stage.assert_shows(&["Workflows and CI (1)", "Read it"]);
    stage.click("Read it");
    let job = Window::Job {
        file: Path::new(".github/workflows/ci.yml").to_path_buf(),
        job: "lint".to_owned(),
    };
    assert_eq!(stage.host().windows, [job]);
}

#[test]
fn a_project_without_a_workflow_says_it() {
    let folder = Folder::with(&[("shop.py", "def total():\n    pass\n")]);
    let mut stage = Stage::<GraphState>::open(Fake::on(&folder.0));
    stage.wait(|p| p.view.functions.code.is_some() && !p.view.is_busy());
    stage.draw();
    stage.assert_shows(&["VYRON sees no workflow that tests or builds it."]);
}

/// Its command says nothing of the files it reads: it is not hidden for that.
#[test]
fn a_script_that_makes_files_is_told_for_the_project() {
    let steps = "format = 1\n[[workflow]]\nid = \"all\"\nname = \"Everything\"\n\
        [[workflow.step]]\nid = \"pack\"\nname = \"Wrap it\"\nrun = \"sh wrap.sh\"\n\
        keep = [\"out/*\"]\n\
        [[workflow.step]]\nid = \"told\"\nname = \"Say it\"\nrun = \"echo over\"\n";
    let folder = Folder::with(&[("shop.py", "def total():\n    pass\n"), (FILE, steps)]);
    let mut stage = Stage::<GraphState>::open(Fake::on(&folder.0));
    stage.wait(|p| p.view.functions.code.is_some() && !p.view.is_busy());
    stage.draw();
    stage.assert_shows(&["Wrap it"]);
    stage.assert_hides(&["Say it"]);
    find(&mut stage, "shop.py");
    stage.assert_hides(&["Wrap it"]);
}

#[test]
fn a_slow_function_is_seen_on_its_file_and_leads_to_its_line() {
    let slow = |name: &str, line: usize, part: f32, memory: bool| Slow {
        name: name.to_owned(),
        file: Path::new("core").join("src").join("lib.rs"),
        line,
        part,
        share: format!("{part}"),
        memory,
        command: "cargo run".to_owned(),
    };
    let (folder, kept) = (shop(), Folder::with(&[]));
    let measured = vec![slow("total", 1, 62.0, false), slow("weigh", 3, 2.0, true)];
    let (mut stage, _) = open(&folder, &kept, measured);
    stage.assert_shows(&[
        "Slow points (2)",
        "total",
        "62% of the computing time of “cargo run”",
        "2% of the memory of “cargo run”",
    ]);
    stage.assert_hides(&["No speed measure yet"]);
    let file = Path::new("core/src/lib.rs");
    let around = &stage.view().around;
    assert!(around.hot(false).contains(file));
    assert!(around.hot(true).contains(Path::new("core/src")));
    assert_eq!(around.hot(false).len(), 1);
    find(&mut stage, "main.rs");
    stage.assert_hides(&["Slow points"]);
    find(&mut stage, "core/src/lib.rs");
    stage.assert_shows(&["Slow points (2)", "· line 1"]);
    stage.click("weigh");
    assert_eq!(stage.host().places, [(folder.0.join(file), 2, 0)]);
}

/// The model is given them too.
#[test]
fn a_question_is_given_what_was_measured_and_what_builds_it() {
    let (folder, kept) = (shop(), Folder::with(&[]));
    let (mut stage, version) = open(&folder, &kept, Vec::new());
    find(&mut stage, "main.rs");
    stage.view().question.text = "What builds this?".to_owned();
    stage.draw();
    stage.view().question.ask();
    stage.draw();
    stage.draw();
    let sent = stage.host().asked.join("\n");
    for said in [
        "Build it (builds · Everything",
        "out of which come: out/shop.deb",
    ] {
        assert!(sent.contains(said), "{said} is not in {sent}");
    }
    assert!(!version.is_empty() && !sent.contains(&version));
}

/// A file that has to be corrected is not passed over in silence.
#[test]
fn a_file_of_workflows_with_a_fault_is_told() {
    let folder = Folder::with(&[
        (FILE, "format = 1\n[[workflow]]\nid = 3\n"),
        ("Cargo.toml", "[package]\nname = \"shop\"\n"),
        ("src/lib.rs", "pub fn total() {}\n"),
    ]);
    let mut stage = Stage::<GraphState>::open(Fake::on(&folder.0));
    stage.wait(|p| p.view.functions.code.is_some() && !p.view.is_busy());
    stage.draw();
    stage.assert_shows(&["vyron.workflow.toml has to be corrected"]);
}
