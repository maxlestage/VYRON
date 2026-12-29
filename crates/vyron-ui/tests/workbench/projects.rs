//! A project has an identity: what VYRON keeps of it is found again once its
//! folder is moved or renamed, two copies do not mix, and none of it is a
//! trust.

use crate::common::*;
use crate::kept::*;
use egui_kittest::kittest::Queryable;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use vyron_core::CommandId;
use vyron_core::i18n::EN;
use vyron_deps::{Dependency, Ecosystem, Findings};
use vyron_filesystem::history::Origin;
use vyron_settings::Paths;
use vyron_understand::health_days::{Day, Days, before, today};
use vyron_understand::last_check::LastCheck;
use vyron_understand::test_radar::{History, Run};

/// Some time goes by between two folders, as when a person makes them: on
/// Windows, two made within the same tick of the clock have the same date,
/// and nothing tells them apart once they change places.
fn a_little_later() {
    std::thread::sleep(std::time::Duration::from_millis(20));
}

/// The code of a small project, and one dependency.
fn fill(dir: &Path) {
    a_little_later();
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("src/cart.rs"), "// The price in cents.\n").unwrap();
    std::fs::write(dir.join("requirements.txt"), "flask==1.0.0\n").unwrap();
    std::fs::write(dir.join("notes.txt"), "notes").unwrap();
}

/// Moves a folder. Windows refuses while a program works in it, as the Git that
/// the window asks from time to time: a person tries again.
#[track_caller]
fn moves(from: &Path, to: &Path) {
    let start = std::time::Instant::now();
    while let Err(why) = std::fs::rename(from, to) {
        let held = cfg!(windows) && start.elapsed() < std::time::Duration::from_secs(20);
        assert!(held, "{}: {why}", from.display());
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

/// A project named `name`, in a folder of its own.
fn a_project(name: &str) -> PathBuf {
    let dir = std::fs::canonicalize(temp("projects")).unwrap().join(name);
    fill(&dir);
    dir
}

/// A day of the health, long before today.
fn past(ago: i32, score: u8) -> Day {
    Day {
        day: before(today(), ago),
        score,
        steps: Vec::new(),
        spots: Vec::new(),
        worse: Vec::new(),
    }
}

/// A run of the tests, by its command.
fn a_run(at: i64, command: &str) -> Run {
    Run {
        at,
        command: command.into(),
        ..Run::default()
    }
}

/// What a VYRON that names its files after the folder left of a project: two
/// days, a run of the tests, a check of the dependencies.
fn kept_by_path(paths: &Paths, project: &Path) {
    let kept = |name: &str| paths.state.with_file_name(name);
    let days = Days::of(&kept("health"), project);
    days.keep(&past(40, 61)).unwrap();
    days.keep(&past(20, 62)).unwrap();
    let history = History::of(&kept("test-radar"), project);
    history.add(&a_run(1_790_000_000, "echo first")).unwrap();
    let flask = Dependency {
        ecosystem: Ecosystem::PyPI,
        name: "flask".into(),
        wanted: "1.0.0".into(),
        resolved: Some("1.0.0".into()),
        dev: false,
        manifest: PathBuf::from("requirements.txt"),
        line: 0,
    };
    let mut found = Findings {
        vulnerabilities_checked: true,
        ..Findings::default()
    };
    let latest = (Ecosystem::PyPI, "flask".to_owned());
    found.latest.insert(latest, "3.0.0".into());
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap();
    LastCheck::of(&kept("dependencies"), project)
        .keep(
            &[flask],
            &Default::default(),
            &found,
            now.as_secs() as i64 - 60,
        )
        .unwrap();
}

/// What the window knows of the project open.
#[derive(Debug, PartialEq)]
struct Known {
    /// The scores of the days before today.
    days: Vec<u8>,
    /// The commands of the runs of its tests.
    runs: Vec<String>,
    /// Whether its dependencies were checked.
    checked: bool,
    /// The versions of its notes that were saved here.
    saves: usize,
    /// How many texts a search by meaning sent, but for the question.
    sent: usize,
}

/// The server of embeddings, and the texts it was sent.
type Server = (String, Arc<Mutex<Vec<Vec<String>>>>);

/// A window that asks the server for its embeddings.
fn launches(paths: &Paths, server: &Server) -> Window {
    let mut h = launched(paths);
    h.state_mut().change_settings(|s| {
        s.ai.addresses.insert("custom".into(), server.0.clone());
        s.ai.embeddings_provider = "custom".into();
        s.ai.embeddings = "tiny-embed".into();
    });
    h
}

/// The same, on `folder`.
fn opens(paths: &Paths, server: &Server, folder: &Path) -> Window {
    let mut h = launches(paths, server);
    h.state_mut().open_folder(folder.to_path_buf());
    settle(&mut h);
    h
}

/// Opens every tool that keeps something, and says what each shows.
fn looks(h: &mut Window, server: &Server) -> Known {
    let root = h.state().tree().unwrap().root().to_path_buf();
    let shows = |h: &mut Window, command| {
        h.state_mut().run(command);
        h.run();
        settle(h);
    };
    shows(h, CommandId::ShowProjectHealth);
    let days = &h.state().understand.health.trend.days;
    let days = days.iter().filter(|d| d.day < today()).map(|d| d.score);
    let days = days.collect();
    h.state_mut().understand.health.open = false;
    shows(h, CommandId::ShowTestRadar);
    let runs = h.state().understand.test_radar.runs.iter();
    let runs = runs.map(|run| run.command.clone()).collect();
    h.state_mut().understand.test_radar.open = false;
    shows(h, CommandId::ShowDependencies);
    let checked = h.state().understand.guardian.findings.is_some();
    h.state_mut().understand.guardian.open = false;
    h.state_mut().open_path_kept(root.join("notes.txt"));
    settle(h);
    shows(h, CommandId::ShowTimeline);
    let saved = |v: &&vyron_ui::timeline::Version| {
        v.source == vyron_ui::timeline::Source::Kept(Origin::Saved)
    };
    let saves = &h.state().understand.timeline.versions;
    let saves = saves.iter().filter(saved).count();
    h.state_mut().understand.timeline.path = None;

    let before = server.1.lock().unwrap().concat().len();
    shows(h, CommandId::SearchByMeaning);
    h.state_mut().understand.meaning.question = "what is the price?".into();
    h.run();
    let button = format!("{}  {}", vyron_ui::icons::SEARCH, EN.bm_search);
    h.get_by_label(&button).click();
    h.step();
    h.step();
    let start = std::time::Instant::now();
    while h.state().understand.meaning.searching() {
        assert!(start.elapsed() < std::time::Duration::from_secs(20));
        wait(h, 10);
    }
    assert_eq!(h.state().understand.meaning.error, None);
    let sent = server.1.lock().unwrap().concat().len() - before - 1;
    h.state_mut().understand.meaning.close();
    h.run();
    Known {
        days,
        runs,
        checked,
        saves,
        sent,
    }
}

/// Changes and saves the notes of the project open.
fn saves_notes(h: &mut Window, text: &str) {
    let root = h.state().tree().unwrap().root().to_path_buf();
    h.state_mut().open_path_kept(root.join("notes.txt"));
    settle(h);
    h.event(egui::Event::Text(text.into()));
    h.run();
    h.state_mut().run(CommandId::Save);
    settle(h);
}

#[test]
fn a_project_moved_or_renamed_finds_everything() {
    let data = temp("projects-moved");
    let paths = Paths::under(&data, &data);
    let server = embeddings_server();
    let shop = a_project("shop");
    kept_by_path(&paths, &shop);
    let mut h = opens(&paths, &server, &shop);
    h.state_mut().trust_folder();
    settle(&mut h);
    saves_notes(&mut h, "more ");
    let first = looks(&mut h, &server);
    assert!(first.sent > 0, "its index is made");
    let known = Known { sent: 0, ..first };
    assert_eq!(
        known,
        Known {
            days: vec![61, 62],
            runs: vec!["echo first".into()],
            checked: true,
            saves: 1,
            sent: 0,
        }
    );
    closes(h);

    // Another name, then another place.
    let renamed = shop.with_file_name("The shop");
    let moved = shop.with_file_name("work").join("2026").join("shop");
    std::fs::create_dir_all(moved.parent().unwrap()).unwrap();
    let mut from = shop;
    for to in [renamed, moved] {
        moves(&from, &to);
        let mut h = opens(&paths, &server, &to);
        // What is known of it says nothing of the trust.
        assert!(h.state().is_restricted(), "asked again");
        h.state_mut().trust_folder();
        settle(&mut h);
        assert_eq!(looks(&mut h, &server), known, "{}", to.display());
        closes(h);
        from = to;
    }
}

/// Copies a folder as a person does.
fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let to = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy(&entry.path(), &to);
        } else {
            std::fs::copy(entry.path(), to).unwrap();
        }
    }
}

/// A project of which nothing is known.
const NOTHING: Known = Known {
    days: Vec::new(),
    runs: Vec::new(),
    checked: false,
    saves: 0,
    sent: 0,
};

#[test]
fn two_copies_never_mix() {
    let data = temp("projects-copies");
    let paths = Paths::under(&data, &data);
    let server = embeddings_server();
    let shop = a_project("shop");
    kept_by_path(&paths, &shop);
    let twin = shop.with_file_name("shop (copy)");
    a_little_later();
    copy(&shop, &twin);

    // The copy first: what is kept is that of the other one.
    let mut h = opens(&paths, &server, &twin);
    let sent = looks(&mut h, &server);
    assert!(sent.sent > 0);
    assert_eq!(Known { sent: 0, ..sent }, NOTHING);
    // Then both, in turn, in one window: each has its own.
    h.state_mut().open_folder(shop.clone());
    settle(&mut h);
    saves_notes(&mut h, "more ");
    let first = looks(&mut h, &server);
    assert_eq!((first.days.len(), first.runs.len()), (2, 1));
    assert!(first.checked && first.saves == 1 && first.sent > 0);
    h.state_mut().open_folder(twin.clone());
    settle(&mut h);
    assert_eq!(looks(&mut h, &server), NOTHING);
    closes(h);

    // The two change names.
    let aside = shop.with_file_name("aside");
    moves(&shop, &aside);
    moves(&twin, &shop);
    moves(&aside, &twin);
    let mut h = opens(&paths, &server, &twin);
    assert_eq!(looks(&mut h, &server), Known { sent: 0, ..first });
    h.state_mut().open_folder(shop);
    settle(&mut h);
    assert_eq!(looks(&mut h, &server), NOTHING);
}

/// Another folder takes the place of the project, under a window that shows
/// it: nothing of the first one is said of it.
#[test]
fn a_folder_put_in_the_place_of_a_project_has_nothing_of_it() {
    let data = temp("projects-replaced");
    let paths = Paths::under(&data, &data);
    let server = embeddings_server();
    let shop = a_project("shop");
    kept_by_path(&paths, &shop);
    let other = shop.with_file_name("other");
    fill(&other);
    let mut h = opens(&paths, &server, &shop);
    saves_notes(&mut h, "more ");
    assert_eq!(looks(&mut h, &server).saves, 1);
    h.state_mut().close_folder();
    let first = shop.with_file_name("first");
    moves(&shop, &first);
    moves(&other, &shop);
    h.state_mut().open_folder(shop.clone());
    settle(&mut h);
    let known = looks(&mut h, &server);
    // The window has the vectors of these same texts still.
    assert_eq!(Known { sent: 0, ..known }, NOTHING);
    h.state_mut().open_folder(first);
    settle(&mut h);
    let known = looks(&mut h, &server);
    assert_eq!((known.days, known.saves), (vec![61, 62], 1));
}

/// Another folder takes the place of the project while its window is open:
/// from the next thing asked, nothing of the one is said, or written, of the
/// other.
#[test]
fn a_folder_that_takes_the_place_of_the_project_open_has_its_own() {
    let data = temp("projects-under");
    let paths = Paths::under(&data, &data);
    let server = embeddings_server();
    let shop = a_project("shop");
    kept_by_path(&paths, &shop);
    let other = shop.with_file_name("other");
    fill(&other);
    let mut h = opens(&paths, &server, &shop);
    h.state_mut().trust_folder();
    settle(&mut h);
    saves_notes(&mut h, "more ");
    let known = looks(&mut h, &server);
    assert_eq!((known.runs.len(), known.saves), (1, 1));
    let first = shop.with_file_name("first");
    moves(&shop, &first);
    moves(&other, &shop);

    let command = "echo tests/test_a.py::test_of_the_other PASSED";
    h.state_mut().run(CommandId::ShowTestRadar);
    h.state_mut().understand.test_radar.command = command.into();
    h.run();
    h.get_by_label_contains(EN.tr_run).click();
    h.run_steps(2);
    let start = std::time::Instant::now();
    while h.state().understand.test_radar.running() {
        assert!(start.elapsed() < std::time::Duration::from_secs(20));
        wait(&mut h, 10);
    }
    settle(&mut h);
    let its = Known {
        runs: vec![command.into()],
        ..NOTHING
    };
    let sees = looks(&mut h, &server);
    assert!(sees.sent > 0, "the vectors are of the other one");
    assert_eq!(Known { sent: 0, ..sees }, its);
    closes(h);

    let mut h = opens(&paths, &server, &shop);
    assert_eq!(looks(&mut h, &server), its);
    h.state_mut().open_folder(first);
    settle(&mut h);
    assert_eq!(looks(&mut h, &server), Known { sent: 0, ..known });
}

/// The register could not be written when the project was opened: it is tried
/// again when something needs it, without opening the project again.
#[test]
fn a_project_not_known_at_its_opening_is_known_later() {
    let data = temp("projects-late");
    let paths = Paths::under(&data, &data);
    let shop = a_project("shop");
    kept_by_path(&paths, &shop);
    // Nothing can be written where the lock of the register goes.
    let lock = paths.state.with_file_name("projects.lock");
    std::fs::create_dir_all(&lock).unwrap();
    let mut h = launched(&paths);
    h.state_mut().open_folder(shop);
    settle(&mut h);
    let runs = |h: &mut Window| {
        h.state_mut().run(CommandId::ShowTestRadar);
        h.run();
        settle(h);
        h.state().understand.test_radar.runs.len()
    };
    assert_eq!(runs(&mut h), 0);
    std::fs::remove_dir(&lock).unwrap();
    assert_eq!(runs(&mut h), 1);
}

/// The project moved before this VYRON opened it: it had noted where the
/// recent folders were. Then two windows open it together, on a disk where
/// nothing can be written.
#[test]
fn a_project_moved_before_it_is_opened_again_is_found_by_two_windows() {
    let data = temp("projects-noted");
    let paths = Paths::under(&data, &data);
    let server = embeddings_server();
    let shop = a_project("shop");
    kept_by_path(&paths, &shop);
    let mut state = vyron_settings::State::default();
    state.remember_folder(&shop);
    state.save(&paths.state).unwrap();
    // Closed before anything is opened.
    closes(launched(&paths));

    let moved = shop.with_file_name("moved");
    moves(&shop, &moved);
    let may_write = |yes: bool| {
        for file in ["notes.txt", "requirements.txt", "src/cart.rs", "src", ""] {
            let file = moved.join(file);
            let mut allowed = std::fs::metadata(&file).unwrap().permissions();
            allowed.set_readonly(!yes);
            std::fs::set_permissions(&file, allowed).unwrap();
        }
    };
    may_write(false);
    let mut windows = [launches(&paths, &server), launches(&paths, &server)];
    for h in &mut windows {
        h.state_mut().open_folder(moved.clone());
        h.step();
    }
    for h in &mut windows {
        settle(h);
        let known = looks(h, &server);
        assert_eq!((known.days, known.runs.len()), (vec![61, 62], 1));
        assert!(known.checked);
    }
    may_write(true);
    let mut names: Vec<_> = std::fs::read_dir(&moved)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(names, ["notes.txt", "requirements.txt", "src"]);
}

/// A project with a commit, or none without git here.
fn a_repository(name: &str) -> Option<PathBuf> {
    let dir = a_project(name);
    let made = ran_git(&dir, &["init", "-q"]) && commits(&dir, "First");
    made.then_some(dir)
}

fn ran_git(dir: &Path, args: &[&str]) -> bool {
    let mut git = std::process::Command::new("git");
    git.args(["-c", "user.name=Nora Petit"]);
    git.args(["-c", "user.email=nora@example.com"]);
    let done = git.args(args).current_dir(dir).output();
    done.is_ok_and(|out| out.status.success())
}

fn commits(dir: &Path, message: &str) -> bool {
    ran_git(dir, &["add", "."]) && ran_git(dir, &["commit", "-qm", message])
}

/// The project was deleted and cloned again: VYRON asks, once, and only when
/// the folder is trusted.
#[test]
fn a_project_cloned_again_is_asked_about() {
    for yes in [true, false] {
        let data = temp("projects-cloned");
        let paths = Paths::under(&data, &data);
        let server = embeddings_server();
        let Some(shop) = a_repository("shop") else {
            return; // No git here.
        };
        kept_by_path(&paths, &shop);
        let mut h = opens(&paths, &server, &shop);
        h.state_mut().trust_folder();
        settle(&mut h);
        closes(h);

        // The clone is made elsewhere, under the same name.
        let clone = a_project("clones").join("shop");
        copy(&shop, &clone);
        std::fs::remove_dir_all(&shop).unwrap();
        let asks = |h: &Window| {
            h.query_by_label_contains(sentence(EN.pj_question))
                .is_some()
        };
        let mut h = opens(&paths, &server, &clone);
        assert!(h.state().is_restricted() && !asks(&h));
        let explorer = h.get_by_label("EXPLORER").rect().top();
        h.state_mut().trust_folder();
        settle(&mut h);
        h.run();
        assert!(asks(&h));
        h.get_by_label_contains(&vyron_core::paths::readable(&shop));
        // The band pushes what is under it by its whole content and its
        // margins: the answers are not cut.
        let content = h.get_by_label(EN.pj_no).rect().bottom()
            - h.get_by_label_contains(sentence(EN.pj_question))
                .rect()
                .top();
        let pushed = h.get_by_label("EXPLORER").rect().top() - explorer;
        assert!(pushed >= content + 28.0, "{pushed} for {content}");
        assert!(h.query_by_label(EN.sf_got_it).is_none(), "it is answered");
        // Left without an answer, it is asked again.
        h.state_mut().close_folder();
        h.run();
        assert!(!asks(&h));
        h.state_mut().open_folder(clone.clone());
        settle(&mut h);
        h.run();
        let nothing = looks(&mut h, &server);
        assert_eq!(Known { sent: 0, ..nothing }, NOTHING);
        assert!(asks(&h));
        h.get_by_label(if yes { EN.pj_yes } else { EN.pj_no })
            .click();
        h.run();
        settle(&mut h);
        h.run();
        assert!(!asks(&h));
        let known = |h: &mut Window| {
            let known = looks(h, &server);
            (known.days, known.runs.len(), known.checked)
        };
        let expected = match yes {
            true => (vec![61, 62], 1, true),
            false => (vec![], 0, false),
        };
        assert_eq!(known(&mut h), expected);
        closes(h);
        let mut h = opens(&paths, &server, &clone);
        assert!(!asks(&h));
        assert_eq!(known(&mut h), expected);
    }
}

/// The clone made in the place of the project has only its last commit, that
/// this VYRON never saw.
#[test]
fn a_project_cloned_again_without_its_history_is_asked_about() {
    let data = temp("projects-shallow");
    let paths = Paths::under(&data, &data);
    let server = embeddings_server();
    let Some(shop) = a_repository("shop") else {
        return; // No git here.
    };
    kept_by_path(&paths, &shop);
    let mut h = opens(&paths, &server, &shop);
    h.state_mut().trust_folder();
    settle(&mut h);
    closes(h);
    std::fs::write(shop.join("notes.txt"), "more notes").unwrap();
    assert!(commits(&shop, "Second"));
    let kept = shop.with_file_name("kept");
    moves(&shop, &kept);
    // From the folder that holds both: Git makes no folder from the path the
    // disk of Windows gives (`\\?\C:\...`).
    let above = shop.parent().unwrap();
    let clone = ["clone", "-q", "--no-local", "--depth", "1", "kept", "shop"];
    assert!(ran_git(above, &clone));
    std::fs::remove_dir_all(&kept).unwrap();

    let mut h = opens(&paths, &server, &shop);
    assert!(!h.state().is_restricted(), "trusted by its path");
    h.run();
    h.get_by_label(EN.pj_yes).click();
    h.run();
    settle(&mut h);
    let known = looks(&mut h, &server);
    assert_eq!((known.days, known.runs.len()), (vec![61, 62], 1));
    assert!(known.checked);
}

/// The register cannot be read any more, nor the copy before it.
#[test]
fn a_register_that_is_lost_is_said() {
    let data = temp("projects-lost");
    let paths = Paths::under(&data, &data);
    let register = paths.state.with_file_name("projects.json");
    let previous = register.with_file_name("projects.json.previous");
    std::fs::write(&register, "{\"version\": 1, \"proj").unwrap();
    std::fs::write(&previous, "").unwrap();
    let mut h = launched(&paths);
    h.state_mut().open_folder(a_project("shop"));
    settle(&mut h);
    h.run();
    h.get_by_label_contains(sentence(EN.pj_lost));
    assert_eq!(aside(&register).len(), 1);
    closes(h);
    let h = launched(&paths);
    let said = h.query_by_label_contains(sentence(EN.pj_lost));
    assert!(said.is_none(), "once");
}

/// Who writes a line in the file `ticks` of its folder, again and again, for
/// longer than a test waits.
fn ticking() -> &'static str {
    if cfg!(windows) {
        "for /L %i in (1,1,60) do @(echo tick>>ticks& ping -n 2 127.0.0.1 >NUL)"
    } else {
        "for i in $(seq 600); do echo tick >> ticks; sleep 0.05; done"
    }
}

fn ticks(dir: &Path) -> u64 {
    std::fs::metadata(dir.join("ticks")).map_or(0, |m| m.len())
}

/// The project is closed, or another one opened for the tests, while a tool runs
/// its program: the program ends, and nothing it said is in the next one.
#[test]
fn a_program_a_tool_runs_ends_with_its_project() {
    for command in [CommandId::ShowObservatory, CommandId::ShowTestRadar] {
        let (first, second) = (a_project("shop"), a_project("site"));
        let mut h = harness(
            vyron_ui::Options::default(),
            vec![Some(first.clone()), Some(second.clone())],
        );
        h.state_mut().run(CommandId::OpenFolder);
        settle(&mut h);
        h.state_mut().run(command);
        let understand = &mut h.state_mut().understand;
        match command {
            CommandId::ShowObservatory => understand.observatory.command = ticking().into(),
            _ => understand.test_radar.command = ticking().into(),
        }
        h.run_steps(2);
        let starts = match command {
            CommandId::ShowObservatory => "Observe",
            _ => "Run the tests",
        };
        h.get_by_label_contains(starts).click();
        let start = std::time::Instant::now();
        while ticks(&first) == 0 {
            assert!(start.elapsed().as_secs() < 30, "{command:?} never ran");
            wait(&mut h, 20);
        }
        match command {
            // What it measures goes on during a visit to another project.
            CommandId::ShowObservatory => h.state_mut().close_folder(),
            _ => h.state_mut().run(CommandId::OpenFolder),
        }
        h.run_steps(2);
        let understand = &h.state().understand;
        assert!(!understand.observatory.running(), "still observed");
        // Its window is still open, on the next project.
        assert!(understand.observatory.open || understand.test_radar.open);
        assert_ne!(understand.observatory.command, ticking());
        assert_ne!(understand.test_radar.command, ticking());
        assert!(understand.observatory.runs.is_empty() && understand.test_radar.runs.is_empty());
        // The program itself ends, and the tests are over with it.
        let quiet = if cfg!(windows) { 3_000 } else { 600 };
        loop {
            let before = ticks(&first);
            wait(&mut h, quiet);
            if ticks(&first) == before {
                break;
            }
            assert!(start.elapsed().as_secs() < 40, "{command:?} still runs");
        }
        assert!(!h.state().understand.test_radar.running(), "still tested");
        assert!(h.state().understand.test_radar.runs.is_empty());
        assert_eq!(ticks(&second), 0);
        // Back in the first one, its command is there again.
        h.state_mut().open_folder(first.clone());
        settle(&mut h);
        let understand = &h.state().understand;
        let its = match command {
            CommandId::ShowObservatory => &understand.observatory.command,
            _ => &understand.test_radar.command,
        };
        assert_eq!(its, ticking());
        drop(h);
        for dir in [first, second] {
            let _ = std::fs::remove_dir_all(dir.parent().unwrap());
        }
    }
}
