//! The workflows that start by themselves, in the real window: what the
//! person saves and commits starts them, and nothing else does.

use crate::ai::with_a_place;
use crate::common::{harness, settle, temp};
use egui_kittest::kittest::{Queryable, by};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use vyron_core::CommandId;
use vyron_ui::{Options, Workbench};

type Window = egui_kittest::Harness<'static, Workbench>;

/// A project whose workflow writes a line each time, then runs `more`.
fn project(name: &str, start: &str, more: &str) -> PathBuf {
    let dir = temp(name);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.txt"), "one\n").unwrap();
    let text = format!(
        "format = 1\n[[workflow]]\nid = \"w\"\nname = \"Mine\"\nstart = [\"{start}\"]\n\
         [[workflow.step]]\nid = \"s\"\nrun = 'echo again>> ran.txt{more}'\n"
    );
    std::fs::write(dir.join("vyron.workflow.toml"), text).unwrap();
    std::fs::canonicalize(dir).unwrap()
}

fn runs(dir: &Path) -> usize {
    let ran = std::fs::read_to_string(dir.join("ran.txt"));
    ran.map_or(0, |ran| ran.lines().count())
}

fn open(options: Options, dir: &Path) -> Window {
    let mut h = harness(options, vec![Some(dir.to_path_buf())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h
}

/// Checks the box, and closes the window.
fn lets(h: &mut Window, when: &str) {
    h.state_mut().run(CommandId::ShowWorkflows);
    let label = format!("Start by itself: {when}");
    let start = Instant::now();
    while h.query_by_label(&label).is_none() {
        assert!(start.elapsed() < Duration::from_secs(20), "no box");
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    settle(h);
    h.get_by_label(&label).click();
    h.run();
    settle(h);
    h.state_mut().understand.workflows.open = false;
    h.run();
}

/// Draws long enough for what was going to start to have started and ended.
fn calm(h: &mut Window) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(1500) || h.state().understand.workflows.running()
    {
        assert!(start.elapsed() < Duration::from_secs(60), "it never ends");
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    settle(h);
}

/// It ran for the time `n`, and does not again.
#[track_caller]
fn ran(h: &mut Window, dir: &Path, n: usize) {
    let start = Instant::now();
    while runs(dir) < n {
        assert!(start.elapsed() < Duration::from_secs(60), "it never ran");
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    calm(h);
    assert_eq!(runs(dir), n);
}

fn types(h: &mut Window, text: &str) {
    let doc = h.state_mut().active_document_mut().unwrap();
    doc.buffer.insert(text);
    h.step();
}

fn commits(h: &mut Window, message: &str) {
    h.state_mut().run(CommandId::ShowGit);
    settle(h);
    // The one of the side bar: the other is the document.
    for field in h.query_all(by().role(egui::accesskit::Role::MultilineTextInput)) {
        if field.rect().left() < 200.0 {
            field.focus();
        }
    }
    h.run();
    h.event(egui::Event::Text(message.into()));
    h.run();
    h.state_mut().run(CommandId::GitCommit);
}

#[test]
fn a_save_of_the_person_starts_it_and_what_it_writes_does_not() {
    use vyron_settings::AutoSave;
    // It writes over the file that is open: read again, it is not a save.
    let dir = project("wf-save", "save", "&& echo by it> a.txt");
    let mut h = open(with_a_place(), &dir);
    lets(&mut h, "when I save");
    h.state_mut().open_path(dir.join("a.txt"));
    settle(&mut h);
    assert_eq!(runs(&dir), 0);
    types(&mut h, "mine ");
    h.state_mut().run(CommandId::Save);
    ran(&mut h, &dir, 1);
    let text = std::fs::read_to_string(dir.join("a.txt")).unwrap();
    assert!(text.starts_with("by it"), "{text}");
    // Saved without the person, nothing starts.
    h.state_mut().change_settings(|s| {
        s.files.auto_save = AutoSave::AfterDelay;
        s.files.auto_save_delay_ms = 0;
    });
    types(&mut h, "typed ");
    calm(&mut h);
    let text = std::fs::read_to_string(dir.join("a.txt")).unwrap();
    assert!(text.contains("typed "), "saved by itself: {text}");
    assert_eq!(runs(&dir), 1);
    drop(h);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_commit_starts_it_and_the_commit_it_makes_does_not() {
    let dir = project(
        "wf-commit",
        "commit",
        "&& git add -A && git commit -q -m again",
    );
    let git = |args: &[&str]| {
        let done = std::process::Command::new("git")
            .current_dir(&dir)
            .args(args)
            .output();
        done.ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
    };
    if git(&["init", "-q", "-b", "main"]).is_none() {
        return; // No git here.
    }
    for (key, value) in [
        ("user.name", "Nora Petit"),
        ("user.email", "nora@example.com"),
        ("commit.gpgsign", "false"),
    ] {
        git(&["config", key, value]).unwrap();
    }
    let mut h = open(with_a_place(), &dir);
    lets(&mut h, "when I commit");
    commits(&mut h, "first");
    ran(&mut h, &dir, 1);
    assert_eq!(git(&["log", "--format=%s"]).unwrap(), "again\nfirst");
    // A commit that fails, and a save, start nothing.
    git(&["config", "user.name", ""]).unwrap();
    std::fs::write(dir.join("a.txt"), "two\n").unwrap();
    commits(&mut h, "second");
    calm(&mut h);
    assert_eq!(git(&["log", "--format=%s"]).unwrap(), "again\nfirst");
    h.state_mut().open_path(dir.join("a.txt"));
    settle(&mut h);
    types(&mut h, "mine ");
    h.state_mut().run(CommandId::Save);
    calm(&mut h);
    assert_eq!(runs(&dir), 1);
    drop(h);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_folder_that_is_not_trusted_starts_nothing() {
    let dir = project("wf-held", "save", "");
    let options = Options {
        trust_folders: true,
        ..with_a_place()
    };
    let paths = options.paths.clone();
    let mut h = open(options, &dir);
    assert!(h.state().is_restricted());
    h.state_mut().run(CommandId::TrustFolder);
    settle(&mut h);
    lets(&mut h, "when I save");
    drop(h);
    // Its trust is taken back; what was agreed to stays there.
    let state = paths.as_ref().unwrap().state.clone();
    let _ = std::fs::remove_file(&state);
    let mut previous = state.into_os_string();
    previous.push(".previous");
    let _ = std::fs::remove_file(previous);
    let again = Options {
        trust_folders: true,
        paths,
        ..Options::default()
    };
    let mut h = open(again, &dir);
    assert!(h.state().is_restricted());
    h.state_mut().open_path(dir.join("a.txt"));
    settle(&mut h);
    types(&mut h, "mine ");
    h.state_mut().run(CommandId::Save);
    calm(&mut h);
    let text = std::fs::read_to_string(dir.join("a.txt")).unwrap();
    assert!(text.starts_with("mine "), "saved: {text}");
    assert_eq!(runs(&dir), 0);
    // The person trusts it: the next save starts it.
    h.state_mut().run(CommandId::TrustFolder);
    settle(&mut h);
    types(&mut h, "again ");
    h.state_mut().run(CommandId::Save);
    ran(&mut h, &dir, 1);
    drop(h);
    let _ = std::fs::remove_dir_all(dir);
}

/// Draws until `label` is there, then clicks it.
#[track_caller]
fn finds(h: &mut Window, label: &str) {
    let start = Instant::now();
    while h.query_all_by_label(label).next().is_none() {
        assert!(start.elapsed() < Duration::from_secs(20), "no {label}");
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    settle(h);
    h.query_all_by_label(label).next().unwrap().click();
    h.run();
    settle(h);
}

/// From the graph to the step that makes a file, to the file and to the CI.
#[test]
fn the_graph_leads_to_what_makes_a_file_and_to_the_file() {
    let dir = temp("wf-graph");
    let files = [
        ("Cargo.toml", "[package]\nname = \"shop\"\n"),
        ("src/main.rs", "fn main() {}\n"),
        (
            "vyron.workflow.toml",
            "format = 1\n[[workflow]]\nid = \"other\"\nname = \"Other\"\n\
             [[workflow.step]]\nid = \"x\"\nname = \"Not this\"\nrun = \"echo no\"\n\
             [[workflow]]\nid = \"ship\"\nname = \"Ship it\"\n\
             [[workflow.step]]\nid = \"hi\"\nname = \"Hello\"\nrun = \"echo hi\"\n\
             [[workflow.step]]\nid = \"wrap\"\nname = \"Wrap it\"\n\
             run = \"echo boxed> shop.deb\"\nkeep = [\"shop.deb\"]\n",
        ),
        (
            ".github/workflows/ci.yml",
            "name: Checks\non: push\njobs:\n  lint:\n    name: Read it\n\
             \x20   runs-on: ubuntu-latest\n    steps:\n      - run: echo no\n\
             \x20 build:\n    name: Release it\n    runs-on: ubuntu-latest\n    steps:\n\
             \x20     - run: cargo build --release\n",
        ),
    ];
    for (file, text) in files {
        let file = dir.join(file);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }
    let dir = std::fs::canonicalize(dir).unwrap();
    let mut h = open(with_a_place(), &dir);
    // It is run once, so that a file is kept.
    h.state_mut().run(CommandId::ShowWorkflows);
    finds(&mut h, "Ship it");
    finds(&mut h, &format!("{}  Run", vyron_panel::icons::PLAY));
    calm(&mut h);
    h.state_mut().understand.workflows.open = false;
    h.run();

    let at_the_graph = |h: &mut Window, label: &str| {
        h.state_mut().run(CommandId::ShowGraph);
        finds(h, label);
        assert!(!h.state().understand.project_graph.open, "{label}");
    };
    at_the_graph(&mut h, "Wrap it");
    assert!(h.state().understand.workflows.open);
    assert!(
        h.query_all_by_value("echo boxed> shop.deb")
            .next()
            .is_some()
    );
    h.state_mut().understand.workflows.open = false;
    let size = std::fs::metadata(dir.join("shop.deb")).unwrap().len();
    let file = format!("{} shop.deb · {size} B", vyron_panel::icons::FILE);
    at_the_graph(&mut h, &file);
    assert!(h.state().understand.workflows.open);
    h.get_by_label("Keep this version");
    h.state_mut().understand.workflows.open = false;
    at_the_graph(&mut h, "Release it");
    assert!(h.state().understand.pipeline.open);
    let runs = h.query_all_by_value("cargo build --release");
    assert!(runs.count() > 0, "the job is not the one shown");
}

/// The extension of the guide « An extension as a step of a workflow », and
/// its workflow, from the file that is wrong to the one repaired.
#[test]
fn a_step_done_by_an_extension_fails_leads_to_the_line_and_passes_once_repaired() {
    let dir = temp("wf-extension");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("src/till.py"), "a = 1\n# TODO later\n").unwrap();
    let text = "format = 1\n[[workflow]]\nid = \"ready\"\nname = \"Ready\"\n\
                [[workflow.step]]\nid = \"todos\"\nextension = \"nora.todos/check\"\n\
                files = [\"src\"]\n";
    std::fs::write(dir.join("vyron.workflow.toml"), text).unwrap();
    let dir = std::fs::canonicalize(dir).unwrap();
    let extension = crate::tools::extension_of("extension-checks.md", "wf-todos");
    let mut h = harness(with_a_place(), vec![Some(dir.clone()), Some(extension)]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    let until = |h: &mut Window, says: &str| {
        let start = Instant::now();
        while h.query_all_by_label_contains(says).next().is_none() {
            assert!(start.elapsed() < Duration::from_secs(60), "no {says:?}");
            h.step();
            std::thread::sleep(Duration::from_millis(10));
        }
        settle(h);
    };
    let run = format!("{}  Run", vyron_panel::icons::PLAY);
    h.state_mut().run(CommandId::ShowWorkflows);
    until(&mut h, &run);
    h.get_by_label(&run).click();
    h.run();
    until(&mut h, "the extension “nora.todos” is not installed");

    h.state_mut().understand.workflows.open = false;
    h.state_mut().run(CommandId::InstallExtension);
    settle(&mut h);
    h.get_by_label("Allow and install").click();
    settle(&mut h);
    h.state_mut().run(CommandId::ShowWorkflows);
    until(&mut h, "Resume");
    h.get_by_label_contains("Resume").click();
    h.run();
    until(&mut h, "This TODO names nobody");
    let at = format!("{}:2", Path::new("src").join("till.py").display());
    h.get_by_label(&at).click();
    h.run();
    settle(&mut h);
    let doc = h.state().active_document().unwrap();
    assert_eq!(doc.buffer.caret_position().0, 1);

    std::fs::write(dir.join("src/till.py"), "a = 1\n# TODO(Nora) later\n").unwrap();
    h.state_mut().run(CommandId::ShowWorkflows);
    until(&mut h, &run);
    h.get_by_label(&run).click();
    h.run();
    until(&mut h, "Ready: everything passed");
}
