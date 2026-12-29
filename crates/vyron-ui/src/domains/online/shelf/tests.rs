//! The shelf without its window: what it says of each copy, what it refuses
//! and why, and what is left after. The host is a repository in a folder.

use super::*;
use crate::agent::Run;
use host::{Folder, Host};
use std::sync::mpsc;
use std::time::Instant;
use vyron_ai::Role;
use vyron_git::online::{Apart, Visit};
use vyron_panel::task::Writes;
use vyron_panel::tool::Tool;
use vyron_panels::ai::Turn;
use vyron_panels::changes;
use vyron_settings::{Paths, State};

use crate::domains::online::test_host as host;

const LIB: &str = "src/lib.rs";

struct Bench {
    host: Host,
    place: Folder,
}

impl Bench {
    /// A project of five commits.
    fn new(name: &str) -> Bench {
        let host = Host::new(name, &[(LIB, b"pub fn one() {}\n")]);
        host.change("Ignore the logs", &[(".gitignore", Some(b"*.log\n"))]);
        for n in ["two", "three"] {
            let text = format!("pub fn {n}() {{}}\n");
            host.change(n, &[(LIB, Some(text.as_bytes()))]);
        }
        let place = Folder::new(name);
        Bench { host, place }
    }

    fn paths(&self) -> Paths {
        Paths::under(&self.place.0.join("config"), &self.place.0.join("data"))
    }

    fn window(&self) -> Workbench {
        let mut wb = Workbench::new(crate::Options {
            paths: Some(self.paths()),
            trust_folders: true,
            ..crate::Options::default()
        });
        wb.change_settings(|s| s.appearance.locale = Some(vyron_core::Locale::En));
        settle(&mut wb);
        wb
    }

    /// A window with the project open.
    fn opened(&self) -> Workbench {
        let mut wb = self.window();
        self.open_in(&mut wb);
        wb
    }

    fn open_in(&self, wb: &mut Workbench) {
        let address = Address::for_tests(&self.host.bare());
        wb.open_online(address, "main", Access::Own);
        settle(wb);
        assert!(wb.is_online(), "{:?}", wb.message());
    }

    /// A window that shows the shelf, the project being here and closed.
    fn shelf(&self) -> Workbench {
        let mut wb = self.opened();
        wb.close_folder();
        wb.online_shelf(None);
        settle(&mut wb);
        wb
    }

    /// The only copy.
    fn copy(&self) -> Known {
        let list = Copy::list(&self.paths().online);
        assert_eq!(list.len(), 1);
        list[0].clone()
    }

    fn dir(&self) -> PathBuf {
        self.copy().dir
    }

    fn file(&self, name: &str) -> PathBuf {
        std::fs::canonicalize(self.copy().folder)
            .unwrap()
            .join(name)
    }

    /// What is where the copies are.
    fn left(&self) -> Vec<String> {
        let entries = std::fs::read_dir(self.paths().online).unwrap();
        let mut names: Vec<String> = entries
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }
}

/// Until nothing is at work.
fn settle(wb: &mut Workbench) {
    let start = Instant::now();
    loop {
        wb.wait_until_idle();
        wb.poll();
        if !wb.is_busy() {
            // What starts at the next image.
            wb.poll();
            if !wb.is_busy() {
                return;
            }
        }
        assert!(start.elapsed() < Duration::from_secs(60), "still at work");
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn message(wb: &Workbench) -> String {
    wb.message().map(|m| m.text.clone()).unwrap_or_default()
}

fn trouble(wb: &Workbench, dir: &Path) -> Option<Trouble> {
    wb.online.shelf.row(dir).unwrap().trouble.clone()
}

/// Asks to remove it: what would go with it, or why it cannot go.
fn ask(wb: &mut Workbench, dir: &Path) -> Result<Agreed, Trouble> {
    wb.online_remove_ask(dir);
    settle(wb);
    match wb.online.shelf.asked.clone() {
        Some((asked, agreed)) => {
            assert_eq!(asked, dir);
            assert_eq!(trouble(wb, dir), None);
            Ok(agreed)
        }
        None => Err(trouble(wb, dir).unwrap()),
    }
}

fn open(wb: &mut Workbench, path: &Path) {
    wb.open_path(path.to_path_buf());
    settle(wb);
    assert!(wb.docs.iter().any(|d| d.is_file(path)));
}

fn type_in(wb: &mut Workbench, path: &Path, text: &str) {
    let doc = wb.docs.iter_mut().find(|d| d.is_file(path)).unwrap();
    doc.buffer.set_text(text);
}

fn save(wb: &mut Workbench, path: &Path) {
    let i = wb.docs.iter().position(|d| d.is_file(path)).unwrap();
    assert!(wb.save(i));
    settle(wb);
    assert!(!wb.docs[i].is_dirty());
}

#[test]
fn the_shelf_tells_what_is_here_then_takes_it_away() {
    let bench = Bench::new("shelf");
    let mut wb = bench.shelf();
    let copy = bench.copy();
    let dir = copy.dir.clone();
    let shelf = &wb.online.shelf;
    assert_eq!(shelf.rows.len(), 1);
    assert_eq!(shelf.chosen.as_ref(), Some(&dir));
    let row = shelf.row(&dir).unwrap();
    let size = row.size.unwrap();
    // The files are measured as they are, and Git apart.
    let files = [LIB, ".git", ".gitignore", "README.md"].map(|f| bench.file(f));
    let files: u64 = files.iter().map(|f| f.metadata().unwrap().len()).sum();
    assert_eq!(size.files, files);
    assert!(size.git > 0);
    assert_eq!(shelf.total(), (1, size.total()));
    let work = row.work.clone().unwrap().unwrap();
    assert!(work.unpublished.is_empty() && !work.history);

    let tip = bench.host.says(&["rev-parse", "main"]);
    let folder = std::fs::canonicalize(&copy.folder).unwrap();
    wb.state.trust(&folder);
    wb.save_state();
    let state = || State::load(&bench.paths().state);
    assert!(state().recent_folders.contains(&folder));
    assert!(state().session(Some(&folder)).is_some());
    assert_eq!(ask(&mut wb, &dir), Ok(Agreed::default()));
    // Nothing goes before the yes, and one can say no.
    wb.online_remove_cancel();
    wb.online_remove();
    settle(&mut wb);
    assert!(dir.is_dir());
    ask(&mut wb, &dir).unwrap();
    wb.online_remove();
    settle(&mut wb);
    assert!(!dir.exists());
    assert_eq!(message(&wb), "app is no longer on this computer.");
    assert!(wb.online.shelf.rows.is_empty() && wb.online.shelf.chosen.is_none());
    assert!(wb.online.places.is_empty());
    // Only the name is kept, for no other copy to take it.
    let name = dir.file_name().unwrap().to_str().unwrap();
    assert_eq!(bench.left(), [format!("{name}.left")]);
    assert_eq!(bench.host.says(&["rev-parse", "main"]), tip);
    let left = std::fs::read_to_string(bench.paths().state).unwrap();
    assert!(!left.contains(name), "{left}");

    // Again: another folder, that nobody trusted.
    bench.open_in(&mut wb);
    assert_ne!(bench.dir(), dir);
    assert!(wb.is_restricted());
}

#[test]
fn work_that_is_only_here_keeps_it() {
    let bench = Bench::new("shelf-work");
    let mut wb = bench.opened();
    wb.trust_folder();
    let (dir, lib) = (bench.dir(), bench.file(LIB));
    open(&mut wb, &lib);
    wb.online_shelf(None);
    settle(&mut wb);
    // The window knows the project open by itself.
    let row = wb.online.shelf.row(&dir).unwrap();
    assert!(row.work.clone().unwrap().unwrap().unpublished.is_empty());

    type_in(&mut wb, &lib, "typed\n");
    assert_eq!(ask(&mut wb, &dir), Err(Trouble::Open));
    save(&mut wb, &lib);
    assert_eq!(ask(&mut wb, &dir), Err(Trouble::Work));
    assert!(wb.is_online() && wb.docs.len() == 1);
    assert_eq!(std::fs::read(&lib).unwrap(), b"typed\n");

    type_in(&mut wb, &lib, "pub fn three() {}\n");
    save(&mut wb, &lib);
    assert_eq!(ask(&mut wb, &dir), Ok(Agreed::default()));
    // Typed while it is asked.
    type_in(&mut wb, &lib, "one more thing\n");
    wb.online_remove();
    settle(&mut wb);
    assert_eq!(trouble(&wb, &dir), Some(Trouble::Open));
    assert!(wb.is_online() && wb.docs[0].is_dirty());
    assert_eq!(wb.docs[0].buffer.text(), "one more thing\n");
    // Written while it is asked, by this window, then by another program.
    type_in(&mut wb, &lib, "pub fn three() {}\n");
    save(&mut wb, &lib);
    ask(&mut wb, &dir).unwrap();
    std::fs::write(bench.file("new.txt"), "new").unwrap();
    wb.online_remove();
    settle(&mut wb);
    assert_eq!(trouble(&wb, &dir), Some(Trouble::Work));
    assert_eq!(std::fs::read(bench.file("new.txt")).unwrap(), b"new");
    std::fs::remove_file(bench.file("new.txt")).unwrap();

    ask(&mut wb, &dir).unwrap();
    wb.online_remove();
    settle(&mut wb);
    assert!(!dir.exists() && !wb.is_online() && wb.docs.is_empty());
}

#[test]
fn what_would_go_with_it_is_agreed_to_and_goes_to_the_trash() {
    let bench = Bench::new("shelf-trash");
    let mut wb = bench.shelf();
    let dir = bench.dir();
    std::fs::write(bench.file("debug.log"), "log").unwrap();
    std::fs::write(dir.join("beside.txt"), "beside").unwrap();
    let agreed = ask(&mut wb, &dir).unwrap();
    assert_eq!(agreed.ignored, [PathBuf::from("debug.log")]);
    assert!(matches!(&agreed.apart[..], [Apart::Beside(_)]));
    // A Trash that says no: it is all there.
    wb.online_remove_with(|_| Err("it is full".into()));
    settle(&mut wb);
    let refused = Fault::Untrashed("it is full".into());
    assert_eq!(trouble(&wb, &dir), Some(refused.into()));
    assert_eq!(std::fs::read(bench.file("debug.log")).unwrap(), b"log");

    // One more since the question: it is asked again, with it.
    ask(&mut wb, &dir).unwrap();
    std::fs::write(bench.file("late.log"), "late").unwrap();
    wb.online_remove_with(|_| unreachable!("the person did not see it"));
    settle(&mut wb);
    let (_, agreed) = wb.online.shelf.asked.clone().unwrap();
    assert_eq!(agreed.ignored.len(), 2);
    let trash = bench.place.0.join("trash");
    std::fs::create_dir_all(&trash).unwrap();
    let into = trash.clone();
    wb.online_remove_with(move |path| {
        let name = path.file_name().unwrap();
        std::fs::rename(path, into.join(name)).map_err(|e| e.to_string())
    });
    settle(&mut wb);
    assert!(!dir.exists());
    let name = dir.file_name().unwrap().to_str().unwrap();
    assert!(message(&wb).contains(name), "{}", message(&wb));
    let entry = std::fs::read_dir(&trash).unwrap().next().unwrap().unwrap();
    assert!(entry.file_name().to_str().unwrap().starts_with(name));
    assert!(entry.path().join("beside.txt").exists());
}

#[test]
fn another_window_keeps_it() {
    let bench = Bench::new("shelf-windows");
    let mut wb = bench.shelf();
    let (dir, lib) = (bench.dir(), bench.file(LIB));
    // One that only shows a file of it, not known there as a project yet.
    let mut other = bench.window();
    open(&mut other, &lib);
    assert!(!other.is_online());
    assert_eq!(Visit::alone(&dir).err(), Some(Fault::InUse));
    assert_eq!(ask(&mut wb, &dir), Err(Trouble::OtherWindow));
    bench
        .host
        .change("four", &[(LIB, Some(b"pub fn four() {}\n"))]);
    wb.online_update(&dir);
    settle(&mut wb);
    assert_eq!(trouble(&wb, &dir), Some(Trouble::OtherWindow));
    assert_eq!(std::fs::read(&lib).unwrap(), b"pub fn three() {}\n");
    // It comes in after the question.
    other.close(0);
    settle(&mut other);
    ask(&mut wb, &dir).unwrap();
    open(&mut other, &lib);
    wb.online_remove();
    settle(&mut wb);
    assert_eq!(trouble(&wb, &dir), Some(Trouble::OtherWindow));
    other.close(0);
    settle(&mut other);

    // One with the project open: told in the row, and refused.
    other.open_folder(bench.copy().folder);
    settle(&mut other);
    wb.online_shelf_refresh();
    settle(&mut wb);
    let work = wb.online.shelf.row(&dir).unwrap().work.clone();
    assert_eq!(work, Some(Err(Trouble::OtherWindow)));
    assert_eq!(ask(&mut wb, &dir), Err(Trouble::OtherWindow));
    other.close_folder();
    settle(&mut other);
    ask(&mut wb, &dir).unwrap();
    wb.online_remove();
    settle(&mut wb);
    assert!(!dir.exists());
}

#[test]
fn a_document_of_this_window_is_closed_with_it() {
    let bench = Bench::new("shelf-mine");
    let mut wb = bench.shelf();
    let (dir, lib) = (bench.dir(), bench.file(LIB));
    let near = bench.place.0.join("near.txt");
    std::fs::write(&near, "near").unwrap();
    let near = std::fs::canonicalize(near).unwrap();
    open(&mut wb, &near);
    open(&mut wb, &lib);
    // It does not take itself for another window.
    ask(&mut wb, &dir).unwrap();
    wb.online_remove();
    settle(&mut wb);
    assert!(!dir.exists(), "{:?}", trouble(&wb, &dir));
    assert_eq!(wb.docs.len(), 1);
    assert!(wb.docs[0].is_file(&near));
    assert!(wb.tabs.closed.iter().all(|t| t.path != lib));
    assert_eq!(bench.left().len(), 1, "no lock is left: {:?}", bench.left());
}

#[test]
fn a_text_kept_by_a_closed_window_keeps_it() {
    let bench = Bench::new("shelf-kept");
    let mut wb = bench.shelf();
    let (dir, lib) = (bench.dir(), bench.file(LIB));
    let kept = bench.paths().state.with_file_name("unsaved-1-0.json");
    let keep = |text: &str| {
        let lib = lib.to_str().unwrap();
        let json = serde_json::json!([{ "path": lib, "text": text }]);
        std::fs::write(&kept, json.to_string()).unwrap();
    };
    keep("typed, then closed\n");
    let names = Trouble::Kept(LIB.to_owned());
    assert_eq!(ask(&mut wb, &dir), Err(names.clone()));
    // For an update, the person is to see it.
    wb.online_update(&dir);
    settle(&mut wb);
    assert_eq!(trouble(&wb, &dir), Some(Trouble::Decide));
    // What the disk has already is not lost.
    keep("pub fn three() {}\n");
    ask(&mut wb, &dir).unwrap();
    // Left after the question.
    keep("typed, then closed\n");
    wb.online_remove();
    settle(&mut wb);
    assert_eq!(trouble(&wb, &dir), Some(names));
    std::fs::write(&kept, "[{\"text\":\"cu").unwrap();
    assert_eq!(ask(&mut wb, &dir), Err(Trouble::KeptUnread));
    assert!(dir.is_dir() && kept.exists());
    std::fs::remove_file(&kept).unwrap();

    // What this window kept before it was saved is not such a text.
    open(&mut wb, &lib);
    type_in(&mut wb, &lib, "typed\n");
    assert!(wb.keep_unsaved());
    type_in(&mut wb, &lib, "pub fn three() {}\n");
    save(&mut wb, &lib);
    ask(&mut wb, &dir).unwrap();
}

#[test]
fn an_agent_keeps_it() {
    let bench = Bench::new("shelf-agent");
    let mut wb = bench.shelf();
    let dir = bench.dir();
    let root = std::fs::canonicalize(bench.copy().folder).unwrap();
    let change = vyron_agent::Change {
        path: LIB.into(),
        before: Some("pub fn three() {}\n".into()),
        proposed: Some(vyron_agent::Proposed::Bytes("proposed\n".into())),
        ..Default::default()
    };
    let (answers, _) = mpsc::channel();
    let store = bench.place.0.join(vyron_filesystem::copies::FOLDER);
    let run = Run {
        steps: Vec::new(),
        thinking: String::new(),
        step: 0,
        budget: vyron_agent::Budget::steps(1),
        spent: Default::default(),
        pending: None,
        touched: Vec::new(),
        answers,
        updates: Task::spawn("vyron-test-agent", &Default::default(), |_| ()),
        outcome: Some(vyron_agent::Outcome::Done(String::new())),
        files: vec![changes::file_change(&root, change)],
        copies: vyron_filesystem::copies::Keeper::new(store, &root, ""),
        root,
        lookups: None,
        permit: vyron_agent::Permit::new(true),
        tests: Vec::new(),
        verdict: None,
        may: vyron_panels::changes::May::Yes,
        read_only: None,
        history: None,
        turn_after: None,
        writing: None,
        copy: None,
        elsewhere: false,
        specialty: Default::default(),
        then: Vec::new(),
        now: Default::default(),
        scribe: Default::default(),
        acts: false,
        queued: None,
        claim: None,
    };
    let mut turn = Turn::new(Role::Assistant, String::new(), None);
    turn.run = Some(Box::new(run));
    wb.ai.assistant.turns.push(turn);
    // It proposes a change that nobody accepted or refused.
    settle(&mut wb);
    assert_eq!(Visit::alone(&dir).err(), Some(Fault::InUse));
    assert_eq!(ask(&mut wb, &dir), Err(Trouble::Agent));
    let turn = &mut wb.ai.assistant.turns[0];
    turn.run.as_mut().unwrap().refuse_all();
    ask(&mut wb, &dir).unwrap();
    // At work again.
    let turn = &mut wb.ai.assistant.turns[0];
    turn.run.as_mut().unwrap().outcome = None;
    wb.online_remove();
    assert_eq!(trouble(&wb, &dir), Some(Trouble::Agent));
    assert!(dir.is_dir());
}

#[test]
fn a_copy_that_cannot_be_read_is_left_alone() {
    let bench = Bench::new("shelf-broken");
    let mut wb = bench.shelf();
    let dir = bench.dir();
    std::fs::write(dir.join("online.toml"), "cut in the mid").unwrap();
    wb.online_shelf_refresh();
    settle(&mut wb);
    let row = wb.online.shelf.row(&dir).unwrap();
    assert!(row.known.is_err());
    assert!(row.size.unwrap().files > 0);
    assert_eq!(ask(&mut wb, &dir), Err(Fault::Gone.into()));
    wb.online_update(&dir);
    wb.online_bring_history(&dir, None);
    settle(&mut wb);
    assert_eq!(trouble(&wb, &dir), Some(Fault::Gone.into()));
    assert!(dir.join("online.toml").exists());
}

#[test]
fn a_simple_update_is_done_from_there_and_the_others_are_opened() {
    let bench = Bench::new("shelf-update");
    let mut wb = bench.shelf();
    let (dir, lib) = (bench.dir(), bench.file(LIB));
    wb.online_update(&dir);
    settle(&mut wb);
    assert_eq!(message(&wb), "You already have the latest version.");
    let four = b"pub fn four() {}\n";
    bench.host.change("four", &[(LIB, Some(four))]);
    // Not while a change is still written in it.
    let writes = Writes::begin_in(&dir);
    wb.online_update(&dir);
    settle(&mut wb);
    assert_eq!(trouble(&wb, &dir), Some(Trouble::Busy));
    drop(writes);
    wb.online_update(&dir);
    settle(&mut wb);
    assert_eq!(message(&wb), "app now has the latest version.");
    assert_eq!(trouble(&wb, &dir), None);
    assert_eq!(std::fs::read(&lib).unwrap(), four);
    assert!(!wb.is_online());

    // Shown here, or with work: the person is to see what happens to it.
    bench
        .host
        .change("five", &[(LIB, Some(b"pub fn five() {}\n"))]);
    open(&mut wb, &lib);
    wb.online_update(&dir);
    settle(&mut wb);
    assert_eq!(trouble(&wb, &dir), Some(Trouble::Decide));
    wb.close(0);
    std::fs::write(&lib, "mine\n").unwrap();
    wb.online_update(&dir);
    settle(&mut wb);
    assert_eq!(trouble(&wb, &dir), Some(Trouble::Decide));
    assert_eq!(std::fs::read(&lib).unwrap(), b"mine\n");
    std::fs::write(&lib, four).unwrap();
    wb.online_shelf_open_update(&dir);
    settle(&mut wb);
    assert!(wb.is_online() && !wb.online.shelf.open);
    assert_eq!(std::fs::read(&lib).unwrap(), b"pub fn five() {}\n");

    // Redone online: not done behind the back of the person.
    wb.close_folder();
    bench.host.git(&["reset", "-q", "--hard", "HEAD~2"]);
    bench.host.rewrite("main");
    wb.online_shelf(None);
    settle(&mut wb);
    wb.online_update(&dir);
    settle(&mut wb);
    assert_eq!(trouble(&wb, &dir), Some(Trouble::Decide));
    assert_eq!(std::fs::read(&lib).unwrap(), b"pub fn five() {}\n");
}

#[test]
fn the_history_comes_and_what_waited_for_it_runs() {
    let bench = Bench::new("shelf-history");
    let mut wb = bench.shelf();
    let dir = bench.dir();
    // Of a project that is not open.
    let has = |wb: &Workbench| {
        let work = wb.online.shelf.row(&dir).unwrap().work.clone();
        work.unwrap().unwrap().history
    };
    assert!(!has(&wb));
    wb.online_bring_history(&dir, None);
    settle(&mut wb);
    assert_eq!(message(&wb), "The history is here.");
    assert!(has(&wb));

    // Of the one open, not trusted: what waits does not run.
    let bench = Bench::new("shelf-history-open");
    let mut wb = bench.opened();
    let dir = bench.dir();
    assert_eq!(wb.online.project().unwrap().history, Some(false));
    wb.online_shelf(None);
    settle(&mut wb);
    // Any command does.
    let then = Some(CommandId::NewFile);
    wb.online_bring_history(&dir, then);
    // Meanwhile, nothing waits for the copy without a word.
    assert_eq!(ask_now(&mut wb, &dir), Some(Trouble::Busy));
    wb.online_take(true);
    assert_eq!(message(&wb), "Getting the history…");
    settle(&mut wb);
    assert!(wb.docs.is_empty());
    assert!(message(&wb).contains("Trust this project first"));
    assert_eq!(wb.online.project().unwrap().history, Some(true));
    assert!(wb.online.shelf.open);
    wb.trust_folder();
    wb.online_bring_history(&dir, then);
    settle(&mut wb);
    assert!(wb.docs.len() == 1 && !wb.online.shelf.open);
}

/// What the row says at once.
fn ask_now(wb: &mut Workbench, dir: &Path) -> Option<Trouble> {
    wb.online_remove_ask(dir);
    trouble(wb, dir)
}

#[test]
fn a_history_that_does_not_come_changes_nothing() {
    let bench = Bench::new("shelf-no-host");
    let mut wb = bench.opened();
    let dir = bench.dir();
    let away = bench.host.home.0.join("away.git");
    std::fs::rename(bench.host.bare(), &away).unwrap();
    wb.online_shelf(None);
    wb.online_bring_history(&dir, Some(CommandId::NewFile));
    settle(&mut wb);
    assert!(matches!(trouble(&wb, &dir), Some(Trouble::Fault(_))));
    let project = wb.online.project().unwrap();
    assert_eq!(project.then, None);
    assert_eq!(project.history, Some(false));
    // Asked again, stopped, then closed: nothing runs after.
    std::fs::rename(&away, bench.host.bare()).unwrap();
    wb.trust_folder();
    wb.online_bring_history(&dir, Some(CommandId::NewFile));
    wb.online_shelf_close();
    settle(&mut wb);
    assert_eq!(wb.online.project().unwrap().history, Some(true));
    assert!(wb.docs.is_empty());
}

#[test]
fn looking_at_the_copies_does_not_keep_one_from_being_opened() {
    let bench = Bench::new("shelf-looking");
    let mut wb = bench.shelf();
    let dir = bench.dir();
    let copy = Copy::resume(&dir).unwrap();
    // As a look that lasts more than another window is waited for.
    let noted = wb.online.ours.note(&dir);
    let release = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(3500));
        drop((copy, noted));
    });
    wb.online_shelf_open(&dir);
    settle(&mut wb);
    release.join().unwrap();
    let project = wb.online.project().unwrap();
    assert!(project.copy().is_some(), "{:?}", project.trouble);
}

#[test]
fn a_token_is_asked_where_one_can_be_given() {
    let bench = Bench::new("shelf-token");
    let mut wb = bench.shelf();
    let dir = bench.dir();
    let address = bench.copy().address;
    wb.online_shelf_sign_in(&dir);
    let opening = &wb.online.opening;
    assert!(opening.open);
    assert_eq!(opening.address, address.url());
    // Back there, the shelf is as it was.
    assert!(wb.online.shelf.open);
}

/// Where to make another token differs from one host to the other.
#[test]
fn a_refusal_is_told_in_the_words_of_its_host() {
    let bench = Bench::new("shelf-words");
    let mut wb = bench.shelf();
    wb.online_shelf_close();
    let dir = bench.dir();
    let t = wb.strings();
    for (url, said) in [
        (
            "https://dev.azure.com/nora/Web/_git/app",
            t.ol_f_sign_in_azure,
        ),
        ("https://bitbucket.org/nora/app", t.ol_f_sign_in_bitbucket),
        ("https://git.example.com/nora/app.git", t.ol_f_sign_in),
    ] {
        let row = wb.online.shelf.row_mut(&dir).unwrap();
        row.known.as_mut().unwrap().address = Address::parse(url).unwrap();
        wb.online_shelf_refuse(&dir, Trouble::Fault(Fault::SignIn));
        assert!(message(&wb).contains(said), "{url}: {}", message(&wb));
    }
}

/// Until what is waited for is there, while the rest is still at work.
fn wait(wb: &mut Workbench, what: &str, done: impl Fn(&Workbench) -> bool) {
    let start = Instant::now();
    while !done(wb) {
        assert!(start.elapsed() < Duration::from_secs(60), "{what}");
        std::thread::sleep(Duration::from_millis(2));
        wb.poll();
    }
}

/// Does something to a copy that ends as told, once the test says so.
fn act(wb: &mut Workbench, known: &Known, what: Doing, reply: Reply) -> mpsc::Sender<()> {
    let (end, ended) = mpsc::channel::<()>();
    wb.online_act(known, what, 0, move |_| {
        let _ = ended.recv();
        reply
    });
    end
}

/// Two copies, of the branches `main` and `other`.
fn two(bench: &Bench) -> (Known, Known) {
    bench.host.git(&["branch", "other"]);
    bench.host.send("other");
    let root = bench.paths().online;
    std::fs::create_dir_all(&root).unwrap();
    let address = Address::for_tests(&bench.host.bare());
    for branch in ["main", "other"] {
        drop(Copy::open(&root, &address, branch, &Access::Own, &mut |_| true).unwrap());
    }
    let list = Copy::list(&root);
    let of = |branch: &str| list.iter().find(|k| k.branch == branch).unwrap().clone();
    (of("main"), of("other"))
}

/// Something ignored, for the copy to go to the Trash.
fn ignored(bench: &Bench) {
    std::fs::write(bench.file("debug.log"), "log").unwrap();
}

/// A Trash that takes its time: it says when it has the copy, and answers
/// once told.
#[allow(clippy::type_complexity)]
fn slow_trash(
    answer: Result<(), String>,
) -> (
    impl FnMut(&Path) -> Result<(), String> + Send + 'static,
    mpsc::Receiver<()>,
    mpsc::Sender<()>,
) {
    let (has, had) = mpsc::channel();
    let (end, ended) = mpsc::channel::<()>();
    let trash = move |path: &Path| {
        let _ = has.send(());
        let _ = ended.recv();
        if answer.is_ok() {
            std::fs::remove_dir_all(path).map_err(|e| e.to_string())?;
        }
        answer.clone()
    };
    (trash, had, end)
}

#[test]
fn what_changes_while_the_history_comes_is_seen() {
    let bench = Bench::new("shelf-history-look");
    let mut wb = bench.opened();
    wb.trust_folder();
    let clean = |wb: &Workbench| {
        let project = wb.online.project().unwrap();
        project.unpublished.as_ref().unwrap().is_empty()
    };
    let lib = bench.file(LIB);
    open(&mut wb, &lib);
    assert!(clean(&wb));
    let copy = wb.online.project().unwrap().copy().unwrap();
    let (end, ended) = mpsc::channel::<()>();
    let job = Task::spawn("vyron-test-history", &wb.repaint, move |_| {
        let _held = seen(&copy);
        let _ = ended.recv();
        Reply::of(Ok(Done::Brought(History::Cut)))
    });
    wb.online.project.as_mut().unwrap().bringing = Some(Bringing {
        progress: None,
        turn: 0,
        job,
    });
    type_in(&mut wb, &lib, "mine\n");
    assert!(wb.save(0));
    wait(&mut wb, "the change is seen", |wb| !clean(wb));
    assert!(wb.online.project().unwrap().bringing.is_some());
    end.send(()).unwrap();
    settle(&mut wb);
    assert!(!clean(&wb));
}

#[test]
fn an_answer_that_may_be_old_is_not_shown() {
    let bench = Bench::new("shelf-stale");
    let (main, other) = two(&bench);
    let mut wb = bench.window();
    wb.online_shelf(None);
    settle(&mut wb);
    let known = |wb: &Workbench, of: &Known| {
        let row = wb.online.shelf.row(&of.dir).unwrap();
        (row.size.is_some(), row.work.is_some())
    };
    assert_eq!(known(&wb, &main), (true, true));
    // One is worked on for long: the others are looked at all the same.
    let reply = Reply::of(Ok(Done::Latest));
    let end = act(&mut wb, &main, Doing::Updating, reply);
    std::fs::write(other.folder.join("mine.txt"), "mine").unwrap();
    wb.online_shelf_refresh();
    assert_eq!(known(&wb, &other), (false, false));
    wait(&mut wb, "the other one is looked at", |wb| {
        known(wb, &other) == (true, true)
    });
    let work = wb.online.shelf.row(&other.dir).unwrap().work.clone();
    assert!(!work.unwrap().unwrap().unpublished.is_empty());
    // And that one after.
    end.send(()).unwrap();
    wait(&mut wb, "it ends", |wb| wb.online.shelf.acting.is_none());
    settle(&mut wb);
    assert_eq!(known(&wb, &main), (true, true));
}

#[test]
fn all_that_is_only_here_is_told() {
    let bench = Bench::new("shelf-whole");
    let mut wb = bench.opened();
    wb.trust_folder();
    let (dir, lib) = (bench.dir(), bench.file(LIB));
    ignored(&bench);
    let ignored = |wb: &Workbench| {
        let work = wb.online.shelf.row(&dir).unwrap().work.clone();
        work.unwrap().unwrap().unpublished.ignored
    };
    // Of the project open, then of the same one closed.
    wb.online_shelf(None);
    settle(&mut wb);
    assert_eq!(ignored(&wb), [PathBuf::from("debug.log")]);
    let unsaved = |wb: &Workbench| {
        let shelf = &wb.online.shelf;
        shelf.unsaved(shelf.row(&dir).unwrap()).cloned()
    };
    assert_eq!(unsaved(&wb), None);
    open(&mut wb, &lib);
    type_in(&mut wb, &lib, "typed\n");
    wb.poll();
    assert_eq!(unsaved(&wb), Some(Trouble::Open));
    type_in(&mut wb, &lib, "pub fn three() {}\n");
    save(&mut wb, &lib);
    wb.poll();
    assert_eq!(unsaved(&wb), None);
    wb.close_folder();
    wb.close(0);
    // Typed in a window that was closed.
    let kept = bench.paths().state.with_file_name("unsaved-1-0.json");
    let json = serde_json::json!([{ "path": lib.to_str().unwrap(), "text": "typed\n" }]);
    std::fs::write(&kept, json.to_string()).unwrap();
    wb.online_shelf(None);
    settle(&mut wb);
    assert_eq!(ignored(&wb), [PathBuf::from("debug.log")]);
    assert_eq!(unsaved(&wb), Some(Trouble::Kept(LIB.to_owned())));
}

#[test]
fn one_being_taken_away_keeps_its_row() {
    let bench = Bench::new("shelf-leaving");
    let mut wb = bench.shelf();
    let dir = bench.dir();
    ignored(&bench);
    for answer in [Err("it is full".to_owned()), Ok(())] {
        let stays = answer.is_err();
        ask(&mut wb, &dir).unwrap();
        let (trash, had, end) = slow_trash(answer);
        wb.online_remove_with(trash);
        had.recv().unwrap();
        wb.online_shelf_close();
        wb.online_shelf(None);
        wb.online_shelf_refresh();
        wb.poll();
        let dirs: Vec<_> = wb.online.shelf.rows.iter().map(|r| &r.dir).collect();
        assert_eq!(dirs, [&dir]);
        assert!(wb.online.shelf.rows[0].known.is_ok());
        assert_eq!(wb.online.places.len(), 1);
        // Another window does not take it for one left there.
        let mut other = bench.window();
        other.online_shelf(None);
        assert_eq!(other.online.shelf.rows[0].known, Err(Fault::InUse));
        end.send(()).unwrap();
        settle(&mut wb);
        assert_eq!(wb.online.shelf.rows.len(), usize::from(stays));
        assert_eq!(wb.online.places.len(), usize::from(stays));
        if stays {
            let refused = Fault::Untrashed("it is full".into());
            assert_eq!(trouble(&wb, &dir), Some(refused.into()));
        }
    }
}

#[test]
fn the_window_closes_once_the_trash_has_all_of_it() {
    let bench = Bench::new("shelf-closing");
    let mut wb = bench.shelf();
    let dir = bench.dir();
    ignored(&bench);
    for answer in [Err("it is full".to_owned()), Ok(())] {
        let stays = answer.is_err();
        ask(&mut wb, &dir).unwrap();
        let (trash, had, end) = slow_trash(answer);
        wb.online_remove_with(trash);
        had.recv().unwrap();
        wb.quit();
        wb.poll();
        assert!(!wb.app.closing);
        assert!(message(&wb).contains("still removing"), "{}", message(&wb));
        end.send(()).unwrap();
        wait(&mut wb, "it ends", |wb| wb.online.shelf.acting.is_none());
        // One that stays is told, and the window with it.
        assert_eq!(wb.app.closing, !stays);
        assert_eq!(dir.exists(), stays);
        settle(&mut wb);
        assert_eq!(wb.app.closing, !stays);
    }
}

#[test]
fn looking_leaves_the_git_of_the_person_alone() {
    let bench = Bench::new("shelf-peek");
    let mut wb = bench.shelf();
    let dir = bench.dir();
    // As a fetch of theirs under way.
    let git = dir.join("vyron-git");
    let packs = git.join("objects/pack");
    std::fs::create_dir_all(&packs).unwrap();
    let theirs = [git.join("shallow.lock"), packs.join("tmp_pack_AbCdEf")];
    for path in &theirs {
        std::fs::write(path, "theirs").unwrap();
    }
    wb.online_shelf_refresh();
    settle(&mut wb);
    let work = wb.online.shelf.row(&dir).unwrap().work.clone();
    assert!(work.unwrap().is_ok());
    ask(&mut wb, &dir).unwrap();
    assert!(theirs.iter().all(|path| path.exists()));
}

#[test]
fn a_project_that_stays_is_told_though_the_window_was_closed() {
    let bench = Bench::new("shelf-late");
    let mut wb = bench.shelf();
    let dir = bench.dir();
    ask(&mut wb, &dir).unwrap();
    ignored(&bench);
    wb.online_remove();
    wb.online_shelf_close();
    settle(&mut wb);
    assert!(dir.exists());
    assert!(
        message(&wb).starts_with("app was not removed"),
        "{}",
        message(&wb)
    );
    assert!(wb.online.shelf.asked.is_none());
}

#[test]
fn an_update_to_settle_does_not_take_the_window() {
    let bench = Bench::new("shelf-to-settle");
    let mut wb = bench.shelf();
    let known = bench.copy();
    let settles = || Reply::of(Ok(Done::ToSettle));
    let end = act(&mut wb, &known, Doing::Updating, settles());
    wb.online_shelf_close();
    end.send(()).unwrap();
    settle(&mut wb);
    assert!(!wb.is_online());
    assert_eq!(trouble(&wb, &known.dir), Some(Trouble::ToSettle));
    assert!(
        message(&wb).starts_with("app: This update left files"),
        "{}",
        message(&wb)
    );
    // Who waits for it is brought there.
    wb.online_shelf(None);
    let end = act(&mut wb, &known, Doing::Updating, settles());
    end.send(()).unwrap();
    settle(&mut wb);
    assert!(wb.is_online() && !wb.online.shelf.open);
}

#[test]
fn what_works_for_another_project_goes_on() {
    use vyron_editor_view::lsp::{Server, ServerState};
    static SPEC: vyron_lsp::servers::Server = vyron_lsp::servers::Server {
        name: "",
        program: "",
        args: &[],
        markers: &[],
        install: vyron_lsp::servers::Install {
            any: None,
            linux: None,
            mac: None,
            windows: None,
            url: "",
        },
    };
    let bench = Bench::new("shelf-servers");
    let mut wb = bench.shelf();
    let dir = bench.dir();
    let near = bench.place.0.join("near");
    let server = |root: PathBuf| Server {
        spec: &SPEC,
        root,
        client: None,
        state: ServerState::Failed(String::new()),
        caps: Default::default(),
        init: 0,
        open: HashMap::new(),
        progress: HashMap::new(),
        program: PathBuf::new(),
        place: None,
        restarts: Vec::new(),
    };
    wb.language.lsp.servers.push(server(near));
    wb.online_vacate(&dir);
    assert_eq!(wb.language.lsp.servers.len(), 1);
    let folder = std::fs::canonicalize(bench.copy().folder).unwrap();
    wb.language.lsp.servers.push(server(folder));
    wb.online_vacate(&dir);
    assert!(wb.language.lsp.servers.is_empty());
}

#[test]
fn what_ends_is_told_of_its_own_project() {
    let bench = Bench::new("shelf-chosen");
    let (main, other) = two(&bench);
    let mut wb = bench.window();
    wb.online_shelf(Some(main.dir.clone()));
    settle(&mut wb);
    // Asked, then another one is looked at: the question comes with its own.
    wb.online_remove_ask(&main.dir);
    wb.online.shelf.chosen = Some(other.dir.clone());
    settle(&mut wb);
    let shelf = &mut wb.online.shelf;
    assert_eq!(shelf.chosen.as_ref(), Some(&main.dir));
    assert_eq!(shelf.asked.as_ref().map(|(dir, _)| dir), Some(&main.dir));
    // What fails behind another one is in the status bar too.
    shelf.asked = None;
    let fails = Reply::of(Err(Trouble::Cut));
    let end = act(&mut wb, &main, Doing::History, fails);
    wb.online.shelf.chosen = Some(other.dir.clone());
    end.send(()).unwrap();
    settle(&mut wb);
    assert_eq!(trouble(&wb, &main.dir), Some(Trouble::Cut));
    assert!(message(&wb).starts_with("app: "), "{}", message(&wb));
    // What went well is told in the window, until something else is asked.
    let end = act(&mut wb, &main, Doing::Updating, Reply::of(Ok(Done::Latest)));
    end.send(()).unwrap();
    settle(&mut wb);
    let said = wb.online.shelf.said.as_deref();
    assert_eq!(said, Some("You already have the latest version."));
    wb.online_remove_ask(&main.dir);
    assert_eq!(wb.online.shelf.said, None);
}

#[test]
fn the_size_is_measured_again_after_the_history() {
    let bench = Bench::new("shelf-size");
    let mut wb = bench.opened();
    let dir = bench.dir();
    wb.online_shelf(None);
    settle(&mut wb);
    let size = |wb: &Workbench| wb.online.shelf.row(&dir).unwrap().size.unwrap();
    let before = size(&wb);
    wb.online_bring_history(&dir, None);
    settle(&mut wb);
    assert_eq!(message(&wb), "The history is here.");
    assert!(size(&wb).git > before.git, "{before:?}");
}

#[test]
fn a_task_of_this_window_is_waited_for_as_long_as_it_takes() {
    let bench = Bench::new("shelf-ours");
    let wb = bench.shelf();
    let dir = bench.dir();
    let copy = Copy::resume(&dir).unwrap();
    let ours = wb.online.ours.clone();
    let noted = ours.note(&dir);
    let release = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(500));
        drop(copy);
        drop(noted);
    });
    let at = Duration::from_millis(100);
    assert!(super::super::resume(Copy::resume, &dir, at, &ours, &|| false).is_ok());
    release.join().unwrap();
}

#[test]
fn a_project_opened_while_the_list_brings_its_history_says_so() {
    let bench = Bench::new("shelf-recent");
    let mut wb = bench.shelf();
    let known = bench.copy();
    let cut = Reply::of(Ok(Done::Brought(History::Cut)));
    let copy = Copy::resume(&known.dir).unwrap();
    let noted = wb.online.ours.note(&known.dir);
    let end = act(&mut wb, &known, Doing::History, cut);
    wb.online_shelf_close();
    // From the recent folders.
    wb.open_folder(known.folder.clone());
    wb.poll();
    assert!(wb.is_online());
    assert!(wb.online_needs_history(CommandId::ShowHotspots));
    assert_eq!(message(&wb), "Getting the history…");
    drop((copy, noted));
    end.send(()).unwrap();
    settle(&mut wb);
    let project = wb.online.project().unwrap();
    assert!(project.copy().is_some(), "{:?}", project.trouble);
}

#[test]
fn one_another_window_took_away_is_told() {
    let bench = Bench::new("shelf-gone");
    let mut wb = bench.shelf();
    let dir = bench.dir();
    type Action = fn(&mut Workbench, &Path);
    let actions: [Action; 4] = [
        Workbench::online_shelf_open,
        Workbench::online_update,
        Workbench::online_remove_ask,
        |wb, dir| wb.online_bring_history(dir, None),
    ];
    let away = bench.place.0.join("away");
    for act in actions {
        std::fs::rename(&dir, &away).unwrap();
        act(&mut wb, &dir);
        settle(&mut wb);
        let shelf = &wb.online.shelf;
        assert!(shelf.open && shelf.rows.is_empty() && !wb.is_online());
        let gone = "app is no longer on this computer.";
        assert_eq!(shelf.said.as_deref(), Some(gone));
        std::fs::rename(&away, &dir).unwrap();
        wb.online_shelf_refresh();
        settle(&mut wb);
        assert_eq!(wb.online.shelf.rows.len(), 1);
    }
}

/// Puts a copy where only `src` was downloaded beside the others.
fn light(bench: &Bench) -> Known {
    let docs: [(&str, Option<&[u8]>); 1] = [("docs/a.txt", Some(b"a\n"))];
    bench.host.change("The guide", &docs);
    let address = Address::for_tests(&bench.host.bare());
    let place = bench.paths().online;
    std::fs::create_dir_all(&place).unwrap();
    let folders = [PathBuf::from("src")];
    let copy = Copy::open_light(
        &place,
        &address,
        "main",
        &folders,
        &Access::Own,
        &mut |_| true,
    );
    drop(copy.unwrap());
    bench.copy()
}

#[test]
fn what_reads_every_file_says_that_some_are_only_online() {
    let bench = Bench::new("shelf-light");
    let known = light(&bench);
    assert!(known.light);
    let mut wb = bench.window();
    wb.open_folder(known.folder.clone());
    let needs = "This tool reads all the files of the project, and some are online only.";
    let refused = |wb: &mut Workbench| {
        for command in [
            CommandId::ShowKnowledgeMap,
            CommandId::ShowTimeline,
            CommandId::ShowRepoWeight,
            CommandId::ShowSecretHistory,
        ] {
            wb.say(Level::Info, String::new());
            wb.run(command);
            assert_eq!(message(wb), needs, "{command:?}");
        }
        let open = [
            wb.understand.knowledge.is_open(),
            wb.understand.timeline.is_open(),
            wb.understand.repo_weight.is_open(),
            wb.security.secret_history.is_open(),
        ];
        assert_eq!(open, [false; 4]);
    };
    // Even before the copy was looked at.
    refused(&mut wb);
    settle(&mut wb);
    assert!(wb.is_online() && !is_there(&bench, "docs/a.txt"));
    // Hotspots only wait for the history.
    assert!(wb.online_needs_history(CommandId::ShowHotspots));
    wb.online_bring_history(&known.dir, None);
    settle(&mut wb);
    assert!(wb.has_history() && !wb.has_past_files());
    // As for any other project, it is trusted first.
    wb.trust_folder();
    settle(&mut wb);
    assert!(!wb.online_needs_history(CommandId::ShowHotspots));
    refused(&mut wb);

    // Once everything is here, it is a project as any other.
    wb.close_folder();
    settle(&mut wb);
    let mut copy = Copy::resume(&known.dir).unwrap();
    copy.bring_all(&Access::Own, &mut |_| true).unwrap();
    drop(copy);
    wb.open_folder(known.folder.clone());
    settle(&mut wb);
    assert!(is_there(&bench, "docs/a.txt") && wb.has_past_files());
    assert!(!wb.online_needs_files());
    wb.run(CommandId::ShowKnowledgeMap);
    assert!(wb.understand.knowledge.is_open());
}

fn is_there(bench: &Bench, name: &str) -> bool {
    bench.file(name).exists()
}

/// A tool left open follows the person into an online project: it waits to
/// know what is here, and opens nothing the person did not ask for.
#[test]
fn a_tool_left_open_waits_for_what_an_online_project_has() {
    let bench = Bench::new("shelf-again");
    let mut wb = bench.opened();
    let known = bench.copy();
    wb.trust_folder();
    wb.online_bring_history(&known.dir, None);
    settle(&mut wb);
    let other = bench.place.0.join("other");
    std::fs::create_dir_all(&other).unwrap();
    wb.open_folder(other.clone());
    wb.trust_folder();
    settle(&mut wb);
    wb.run(CommandId::ShowHotspots);
    wb.run(CommandId::ShowGitHistory);
    settle(&mut wb);
    // The past commits are here: only VYRON does not know it yet.
    wb.open_folder(known.folder.clone());
    settle(&mut wb);
    assert!(wb.is_online());
    let hotspots = &wb.understand.hotspots;
    let folder = wb.open_root();
    assert!(hotspots.open && hotspots.root == folder, "{}", message(&wb));
    assert!(wb.git.history.open);
    assert_eq!(wb.git.history.commits.len(), 5);

    // They are not: the tool closes, and says why.
    let bench = Bench::new("shelf-again-light");
    let known = light(&bench);
    let mut wb = bench.window();
    wb.open_folder(other);
    wb.trust_folder();
    settle(&mut wb);
    wb.run(CommandId::ShowHotspots);
    wb.run(CommandId::ShowRepoWeight);
    settle(&mut wb);
    wb.open_folder(known.folder.clone());
    settle(&mut wb);
    assert!(!wb.understand.hotspots.open && !wb.understand.repo_weight.open);
    let why = message(&wb);
    let needs = " · For this, VYRON needs the history of the project";
    assert!(why.starts_with("Hotspots") && why.contains(needs), "{why}");
    // No window comes that the person did not ask for.
    assert!(!wb.online.shelf.open);
    assert!(!wb.online.project().unwrap().choosing().open);
}

/// Nothing takes a copy away while a change is still written in it, the
/// project open or not.
#[test]
fn what_is_being_written_keeps_it() {
    let bench = Bench::new("shelf-writes");
    let mut wb = bench.opened();
    let dir = bench.dir();
    let lib = bench.file(LIB);
    let folder = std::fs::canonicalize(bench.copy().folder).unwrap();
    assert!(wb.online_keeps(&dir).is_none() && wb.online_can_go());
    // The files of a language server, on their way.
    let go = wb.lsp_hold(&folder);
    assert_eq!(wb.online_keeps(&dir), Some(Trouble::Busy));
    assert!(!wb.online_can_go());
    drop(go);
    settle(&mut wb);
    assert!(wb.online_keeps(&dir).is_none());
    // What any other tool writes, on a thread.
    let writes = Writes::begin_in(&folder);
    assert_eq!(wb.online_keeps(&dir), Some(Trouble::Busy));
    assert!(!wb.online_can_go());
    wb.close_folder();
    wb.online_visits();
    assert_eq!(wb.online_keeps(&dir), Some(Trouble::Busy));
    // Another window cannot take it either.
    assert_eq!(Visit::alone(&dir).err(), Some(Fault::InUse));
    drop(writes);
    wb.online_visits();
    assert!(wb.online_keeps(&dir).is_none());
    assert!(lib.is_file());
}
