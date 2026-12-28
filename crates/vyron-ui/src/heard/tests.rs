//! What a project left leaves behind: nothing in the next one, whatever was
//! going on in it.

use super::LISTENERS;
use crate::Options;
use crate::workbench::Workbench;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Sender, channel};
use std::time::{Duration, Instant};
use vyron_core::CommandId;
use vyron_core::Language;
use vyron_event_bus::{Listener, PlatformEvent};
use vyron_filesystem::project::Job;
use vyron_filesystem::tasks;
use vyron_panel::ai_job::AiJob;
use vyron_panel::task::Task;

/// Two projects, `shop` and `site`, gone at the end.
struct Two {
    place: PathBuf,
    shop: PathBuf,
    site: PathBuf,
}

impl Two {
    /// Their place is named after the test: they run side by side.
    fn new(name: &str) -> Two {
        let name = format!("vyron-heard-{name}-{}", std::process::id());
        let place = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&place);
        for project in ["shop", "site"] {
            std::fs::create_dir_all(place.join(project)).unwrap();
        }
        let place = place.canonicalize().unwrap();
        Two {
            shop: place.join("shop"),
            site: place.join("site"),
            place,
        }
    }

    /// A window with `shop` open; `asks`, it asks before trusting a folder.
    fn window(&self, asks: bool) -> Workbench {
        Workbench::new(Options {
            folder: Some(self.shop.clone()),
            trust_folders: asks,
            ..Options::default()
        })
    }
}

impl Drop for Two {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.place);
    }
}

/// Work that ends with `value` once the other end is dropped.
fn held<T: Send + 'static>(value: T) -> (Job<T>, Sender<()>) {
    let (go, wait) = channel();
    let job = Job::start(
        move |_| {
            let _ = wait.recv();
            value
        },
        || {},
    );
    (job, go)
}

/// The same, for a model that writes.
fn writing() -> (AiJob, Sender<()>) {
    let (go, wait) = channel::<()>();
    let work = Task::spawn("vyron-test-held", &Default::default(), move |_| {
        let _ = wait.recv();
    });
    (AiJob::running(work, String::new()), go)
}

/// Takes what comes until `done`.
#[track_caller]
fn until(wb: &mut Workbench, what: &str, mut done: impl FnMut(&mut Workbench) -> bool) {
    let start = Instant::now();
    while !done(wb) {
        assert!(start.elapsed() < Duration::from_secs(30), "{what}");
        std::thread::sleep(Duration::from_millis(5));
        wb.poll();
    }
}

/// Images enough for all that waits for one to be done.
fn images(wb: &mut Workbench) {
    for _ in 0..40 {
        wb.poll();
    }
}

fn git(dir: &Path, args: &[&str]) -> bool {
    let mut git = std::process::Command::new("git");
    vyron_core::process::no_window(&mut git);
    git.args(["-c", "user.name=Nora Petit"]);
    git.args(["-c", "user.email=nora@example.com"]);
    git.args(["-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"]);
    let done = git.args(args).current_dir(dir).output();
    done.is_ok_and(|out| out.status.success())
}

/// A repository with a commit; false without git here.
fn repository(dir: &Path) -> bool {
    std::fs::write(dir.join("a.txt"), "one\n").unwrap();
    git(dir, &["init", "-q", "-b", "main"])
        && git(dir, &["add", "."])
        && git(dir, &["commit", "-qm", "First"])
}

fn said(wb: &Workbench) -> String {
    wb.message().map(|m| m.text.clone()).unwrap_or_default()
}

#[test]
fn the_next_commit_is_that_of_its_project() {
    let two = Two::new("message");
    let mut wb = two.window(false);
    wb.git_tick(true);
    let g = &mut wb.git.state;
    g.message = "Fix the cart".into();
    g.amend = true;
    g.confirm_discard = Some("cart.rs".into());
    g.confirm_abort = true;
    g.error = Some("cart.rs is locked".into());
    wb.open_folder(two.site.clone());
    wb.git_tick(true);
    let g = &mut wb.git.state;
    assert_eq!((g.message.as_str(), g.amend), ("", false));
    assert!(g.confirm_discard.is_none() && !g.confirm_abort && g.error.is_none());
    g.message = "New page".into();
    // What was being written waits for the person in its project.
    wb.open_folder(two.shop.clone());
    assert_eq!(wb.git.state.message, "Fix the cart");
    wb.close_folder();
    assert_eq!(wb.git.state.message, "");
    wb.open_folder(two.site.clone());
    assert_eq!(wb.git.state.message, "New page");
}

/// Sending the commits of one project does not hold the next one, and says
/// whose they were.
#[test]
fn a_command_of_git_ends_in_its_own_project() {
    let two = Two::new("push");
    let mut wb = two.window(false);
    wb.git_tick(true);
    let (job, go) = held(Ok("2 commits sent".to_owned()));
    wb.git.state.action = Some(job);
    wb.open_folder(two.site.clone());
    assert!(!wb.git.state.action_running(), "nothing runs in site");
    wb.git_tick(true);
    assert!(wb.git.state.job.is_some(), "site is read meanwhile");
    // Back in it, it still runs.
    wb.open_folder(two.shop.clone());
    assert!(wb.git.state.action_running());
    wb.open_folder(two.site.clone());
    drop(go);
    until(&mut wb, "nothing said", |wb| {
        said(wb).contains("2 commits sent")
    });
    assert_eq!(said(&wb), "shop: Git: 2 commits sent");
}

#[test]
fn the_history_shown_is_that_of_the_project_open() {
    let two = Two::new("history");
    if !repository(&two.shop) || !repository(&two.site) {
        return;
    }
    assert!(git(
        &two.site,
        &["commit", "--allow-empty", "-qm", "Of the site"]
    ));
    let mut wb = two.window(false);
    wb.run(CommandId::ShowGitHistory);
    until(&mut wb, "shop", |wb| wb.git.history.commits.len() == 1);
    wb.git.history.branch_name = "cart".into();
    wb.open_folder(two.site.clone());
    let h = &wb.git.history;
    assert!(h.open && h.commits.is_empty() && h.branch_name.is_empty());
    until(&mut wb, "site", |wb| wb.git.history.commits.len() == 2);
    wb.close_folder();
    assert!(wb.git.history.commits.is_empty() && wb.git.history.repo.is_none());
}

#[test]
fn what_a_model_writes_of_a_project_is_not_given_to_the_next_one() {
    let two = Two::new("model");
    let mut wb = two.window(false);
    let (commit, _go) = writing();
    let tools = &mut wb.ai.tools;
    tools.commit = Some(commit);
    tools.review.open = true;
    tools.review.base = "cart".into();
    tools.review.job = Some(AiJob::answered("[high] cart.rs:3 — the price is wrong"));
    wb.poll();
    assert_eq!(wb.ai.tools.review.findings.len(), 1);
    wb.open_folder(two.site.clone());
    let tools = &wb.ai.tools;
    assert!(tools.commit.is_none());
    let review = &tools.review;
    assert!(review.findings.is_empty() && review.job.is_none());
    assert!(review.base != "cart", "a branch of shop");
}

/// A question that waits for the tools of the project comes back, unsent.
#[test]
fn a_question_being_prepared_is_given_back() {
    let two = Two::new("question");
    let mut wb = two.window(false);
    let (go, wait) = channel::<()>();
    wb.ai.assistant.gathering = Some(crate::ai::Gathering {
        question: "Is the cart safe? @hotspots".into(),
        context: None,
        mentions: Vec::new(),
        done: Task::spawn("vyron-test-facts", &Default::default(), move |_| {
            let _ = wait.recv();
        }),
        left: 1,
        agent: false,
        root: Some(two.shop.clone()),
    });
    wb.open_folder(two.site.clone());
    drop(go);
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(100) {
        wb.poll();
    }
    let assistant = &wb.ai.assistant;
    assert!(assistant.turns.is_empty(), "it was sent in site");
    assert!(assistant.gathering.is_none());
    assert_eq!(assistant.input, "Is the cart safe? @hotspots");
}

#[test]
fn the_files_named_in_a_question_are_those_of_the_project_open() {
    let two = Two::new("mentions");
    std::fs::write(two.shop.join("cart.rs"), "").unwrap();
    std::fs::write(two.site.join("page.html"), "").unwrap();
    let mut wb = two.window(false);
    wb.want_project_files();
    until(&mut wb, "shop", |wb| wb.project_file_names().is_some());
    let turn = wb.go_to_files().unwrap().2;
    wb.open_folder(two.site.clone());
    let names = wb.project_file_names().unwrap_or_default();
    assert!(!names.contains(&"cart.rs".to_owned()), "{names:?}");
    wb.want_project_files();
    until(&mut wb, "site", |wb| wb.project_file_names().is_some());
    let names = wb.project_file_names().unwrap();
    assert_eq!(*names, ["page.html"]);
    assert!(
        wb.go_to_files().unwrap().2 > turn,
        "a list kept would not see it"
    );
}

fn task(name: &str) -> tasks::Task {
    tasks::Task {
        name: name.into(),
        first: Vec::new(),
        command: "echo built".into(),
        folder: PathBuf::new(),
        source: tasks::Source::User,
        group: tasks::Group::Build,
    }
}

/// Run again, it would be a program of the project left, in this one.
#[test]
fn the_last_task_is_that_of_its_project() {
    let two = Two::new("task");
    let mut wb = two.window(false);
    wb.run_task(task("build"));
    assert_eq!(wb.running.terminal.tabs.len(), 1);
    wb.open_folder(two.site.clone());
    wb.run(CommandId::RerunLastTask);
    assert_eq!(wb.running.terminal.tabs.len(), 1);
    // The same name in two projects is not the same task: the terminal of
    // the first one, where it may still run, stays.
    wb.run_task(task("build"));
    let of = |wb: &Workbench| -> Vec<Option<PathBuf>> {
        let tabs = wb.running.terminal.tabs.iter();
        tabs.map(|tab| tab.directory.clone()).collect()
    };
    let both = [Some(two.shop.clone()), Some(two.site.clone())];
    assert_eq!(of(&wb), both);
    // Its next run takes its place.
    wb.run_task(task("build"));
    assert_eq!(of(&wb), both);
    // Outside of any project, its terminal is still there to be found.
    assert_eq!(wb.running.terminal.active, 1);
}

/// The person agreed for the requests of one project: those of another one
/// are shown first.
#[test]
fn a_variable_allowed_for_a_project_is_asked_again_in_the_next_one() {
    let Some(name) = ["HOME", "USERPROFILE"]
        .into_iter()
        .find(|name| std::env::var(name).is_ok())
    else {
        return;
    };
    let two = Two::new("http");
    let request = format!("GET http://127.0.0.1:9/me\nX-Home: {{{{$processEnv {name}}}}}\n");
    let mut wb = two.window(false);
    let sends = |wb: &mut Workbench| {
        wb.new_document();
        let doc = wb.active_document_mut().unwrap();
        doc.language = Language::Http;
        doc.buffer.set_text(&request);
        let id = doc.id;
        wb.send_http(id, 0);
    };
    sends(&mut wb);
    assert!(wb.running.http.asking.is_some());
    wb.http_allow();
    assert!(wb.running.http.asking.is_none());
    until(&mut wb, "no answer", |wb| !wb.running.http.sending());
    sends(&mut wb);
    assert!(wb.running.http.asking.is_none(), "allowed in shop");
    until(&mut wb, "no answer", |wb| !wb.running.http.sending());
    wb.open_folder(two.site.clone());
    let sent = wb.running.http.history.len();
    sends(&mut wb);
    assert!(wb.running.http.asking.is_some(), "it was sent from site");
    assert_eq!(wb.running.http.history.len(), sent);
    // Asked in one, it is not answered in the other.
    wb.open_folder(two.shop.clone());
    assert!(wb.running.http.asking.is_none());
}

#[test]
fn a_tour_ends_with_its_project() {
    let two = Two::new("tour");
    let tour =
        r#"{"title": "The cart", "steps": [{"file": "a.txt", "line": 1, "description": "Here."}]}"#;
    std::fs::create_dir_all(two.shop.join(".tours")).unwrap();
    std::fs::write(two.shop.join(".tours/cart.tour"), tour).unwrap();
    std::fs::write(two.shop.join("a.txt"), "one\n").unwrap();
    let mut wb = two.window(false);
    wb.show_tours();
    assert_eq!(wb.project.tours.tours.len(), 1);
    wb.tour_start(0);
    wb.project.tours.recording = Some(0);
    wb.project.tours.form = Some(Default::default());
    wb.project.tours.open = true;
    wb.open_folder(two.site.clone());
    images(&mut wb);
    let tours = &wb.project.tours;
    assert!(
        tours.step().is_none(),
        "a card over site, for a file of shop"
    );
    assert!(tours.recording.is_none() && tours.form.is_none());
    assert!(tours.tours.is_empty() && tours.root.as_ref() == Some(&two.site));
}

/// A workspace being made in one project is not gone to from another one.
#[test]
fn a_workspace_made_does_not_take_the_person_away() {
    use crate::workspaces::{Work, Working};
    let two = Two::new("workspace");
    let made = two.place.join("shop-cart");
    std::fs::create_dir_all(&made).unwrap();
    let mut wb = two.window(false);
    let (job, go) = held(Ok(()));
    wb.project.workspaces.working = Some(Working {
        work: Work::Create {
            branch: "cart".into(),
            path: made.clone(),
            open: true,
        },
        job,
        since: Instant::now(),
        left: None,
    });
    wb.open_folder(two.site.clone());
    drop(go);
    until(&mut wb, "still made", |wb| !wb.project.workspaces.working());
    assert_eq!(wb.open_root().as_ref(), Some(&two.site));
    assert!(said(&wb).starts_with("shop: "), "{}", said(&wb));

    // Nor when the project left still had files to write.
    wb.open_folder(two.shop.clone());
    wb.project.workspaces.switching = Some(made.clone());
    wb.project.workspaces.saving = true;
    wb.project.workspaces.removing = Some((made, true));
    wb.open_folder(two.site.clone());
    wb.poll();
    assert_eq!(wb.open_root().as_ref(), Some(&two.site));
    assert!(wb.project.workspaces.removing.is_none());
}

/// A trust goes to the workspaces of the repository it was given for, and to
/// no other's.
#[test]
fn a_trust_is_not_that_of_the_workspace_of_another_project() {
    use crate::workspaces::{Work, Working};
    let two = Two::new("trust");
    let made = two.place.join("shop-cart");
    std::fs::create_dir_all(&made).unwrap();
    let mut wb = two.window(true);
    assert!(wb.is_restricted());
    let (job, go) = held(Ok(()));
    wb.project.workspaces.working = Some(Working {
        work: Work::Create {
            branch: "cart".into(),
            path: made.clone(),
            open: true,
        },
        job,
        since: Instant::now(),
        left: None,
    });
    wb.open_folder(two.site.clone());
    wb.trust_folder();
    drop(go);
    until(&mut wb, "still made", |wb| !wb.project.workspaces.working());
    wb.open_folder(made);
    assert!(
        wb.is_restricted(),
        "shop is not trusted, nor is its workspace"
    );
}

/// Trusted, the folder open is read again with Git, without closing the
/// window of the tool.
#[test]
fn a_tool_that_reads_git_reads_again_once_the_folder_is_trusted() {
    let two = Two::new("pipeline");
    if !repository(&two.shop) {
        return;
    }
    let url = "https://github.com/nora/shop.git";
    assert!(git(&two.shop, &["remote", "add", "origin", url]));
    let mut wb = two.window(true);
    wb.run(CommandId::ShowPipeline);
    assert_eq!(wb.understand.pipeline.follow.branch, None);
    wb.trust_folder();
    images(&mut wb);
    assert!(wb.understand.pipeline.open);
    assert_eq!(
        wb.understand.pipeline.follow.branch.as_deref(),
        Some("main")
    );
}

/// What the person was writing in the journal waits in its project.
#[test]
fn a_note_of_the_journal_stays_in_its_project() {
    let two = Two::new("note");
    let mut wb = two.window(false);
    wb.run(CommandId::ShowWorkJournal);
    wb.everyday.work_journal.note = "Ask about the cart".into();
    wb.open_folder(two.site.clone());
    images(&mut wb);
    assert!(wb.everyday.work_journal.open);
    assert_eq!(wb.everyday.work_journal.note, "");
    wb.open_folder(two.shop.clone());
    images(&mut wb);
    assert_eq!(wb.everyday.work_journal.note, "Ask about the cart");
}

/// The tools that read the project follow it, their window open; one closed
/// keeps nothing of it.
#[test]
fn the_tools_open_read_the_next_project() {
    let two = Two::new("tools");
    std::fs::write(two.shop.join("requirements.txt"), "flask==1.0.0\n").unwrap();
    std::fs::write(two.site.join("requirements.txt"), "jinja2==3.0.0\n").unwrap();
    let mut wb = two.window(false);
    wb.run(CommandId::ShowDependencies);
    wb.run(CommandId::ShowTestRadar);
    wb.understand.test_radar.command = "run the cart".into();
    wb.understand.test_radar.open = false;
    let deps = |wb: &Workbench| -> Vec<String> {
        let deps = wb.understand.guardian.deps.iter();
        deps.map(|d| d.name.clone()).collect()
    };
    assert_eq!(deps(&wb), ["flask"]);
    wb.open_folder(two.site.clone());
    images(&mut wb);
    assert_eq!(deps(&wb), ["jinja2"]);
    let radar = &wb.understand.test_radar;
    assert_eq!((radar.command.as_str(), radar.root.as_ref()), ("", None));
    // Without a project, each says that there is none.
    wb.close_folder();
    let guardian = &wb.understand.guardian;
    assert!(guardian.open && guardian.deps.is_empty() && guardian.root.is_none());
}

thread_local! {
    /// What was told in a test: the event, the folder the window showed then,
    /// and whether it was trusted.
    static TOLD: RefCell<Vec<(PlatformEvent, Option<PathBuf>, bool)>> = const { RefCell::new(Vec::new()) };
}

const WRITES: &[Listener<Workbench>] = &[Listener {
    name: "writes",
    hear: |wb: &mut Workbench, event| {
        let now = (event.clone(), wb.open_root(), !wb.is_restricted());
        TOLD.with_borrow_mut(|told| told.push(now));
    },
}];

/// What was told since the last time: `-` a folder left, `+` one open, `!`
/// one trusted, by their names; each while the window showed that very
/// folder.
fn told() -> Vec<String> {
    let told = TOLD.with_borrow_mut(std::mem::take);
    let told = told.into_iter().map(|(event, shown, trusted)| {
        let (sign, place) = match event {
            PlatformEvent::ProjectClosed(place) => ('-', place),
            PlatformEvent::ProjectOpened(place) => ('+', place),
            PlatformEvent::FolderTrusted(place) => ('!', place),
            PlatformEvent::FilesChanged(changes) => panic!("nobody wrote: {changes:?}"),
            PlatformEvent::PersonDid(deed) => panic!("the person did nothing: {deed:?}"),
        };
        assert_eq!(shown.as_ref(), Some(&place.folder), "{sign}");
        let name = vyron_core::paths::name_of(&place.folder);
        let kept = if trusted { "" } else { " held" };
        format!("{sign}{name}{kept}")
    });
    told.collect()
}

/// Whatever the way, each project open is said to be left, then the next one
/// to be there, with the trust of its own.
#[test]
fn each_way_to_another_project_is_told() {
    let two = Two::new("ways");
    let mut wb = two.window(true);
    wb.heard.listeners = WRITES;
    wb.trust_folder();
    assert_eq!(told(), ["!shop"]);
    wb.open_folder(two.site.clone());
    assert_eq!(told(), ["-shop", "+site held"]);
    // The same one again, by another way to write it: nothing happened.
    wb.open_folder(two.site.join("..").join("site"));
    assert_eq!(told(), [""; 0]);
    // A folder that is not there.
    wb.open_folder(two.place.join("gone"));
    assert_eq!(told(), [""; 0]);
    // A workspace of the project, its tabs closed first.
    wb.switch_workspace(two.shop.clone());
    assert_eq!(told(), ["-site held", "+shop"]);
    // A tool that opens a project it made.
    vyron_panel::host::Host::open_project(&mut wb, two.site.clone());
    assert_eq!(told(), ["-shop", "+site held"]);
    wb.close_folder();
    assert_eq!(told(), ["-site held"]);
    wb.close_folder();
    assert_eq!(told(), [""; 0]);
    // From the window without a project, where one is only gone to.
    wb.switch_workspace(two.shop.clone());
    assert_eq!(told(), ["+shop"]);
}

/// An event gives no right: said by whom it may, the folder is asked for its
/// trust where that is kept.
#[test]
fn an_event_trusts_nothing() {
    let two = Two::new("event");
    std::fs::create_dir_all(two.shop.join(".vyron")).unwrap();
    let tasks = "[[task]]\nname = \"build\"\ncommand = \"echo built\"\n";
    std::fs::write(two.shop.join(".vyron/tasks.toml"), tasks).unwrap();
    let mut wb = two.window(true);
    wb.say_trusted(&two.shop);
    assert!(wb.is_restricted());
    assert!(!wb.state.trusts(&two.shop));
    wb.run_task(task("build"));
    assert!(wb.running.terminal.tabs.is_empty());
}

/// None of those who are told counts on another one: told in the other
/// order, the window ends the same.
#[test]
fn the_order_of_those_told_changes_nothing() {
    let two = Two::new("order");
    std::fs::write(two.site.join("requirements.txt"), "jinja2==3.0.0\n").unwrap();
    let ends = |listeners| {
        let mut wb = two.window(false);
        wb.heard.listeners = listeners;
        for command in [
            CommandId::ShowDependencies,
            CommandId::ShowWorkJournal,
            CommandId::ShowTours,
            CommandId::ShowGameStudio,
            CommandId::ShowMemory,
        ] {
            wb.run(command);
        }
        wb.git.state.message = "Fix the cart".into();
        wb.run_task(task("build"));
        wb.open_folder(two.site.clone());
        images(&mut wb);
        let deps = wb.understand.guardian.deps.iter();
        (
            deps.map(|d| d.name.clone()).collect::<Vec<_>>(),
            wb.git.state.message.clone(),
            wb.git.state.messages.clone(),
            wb.running.tasks.last.is_none(),
            wb.project.tours.root.clone(),
            wb.everyday.work_journal.note.clone(),
            wb.studios.game.open,
            wb.understand.guardian.open,
        )
    };
    let reversed: Vec<_> = LISTENERS.iter().rev().copied().collect();
    assert_eq!(ends(LISTENERS), ends(Vec::leak(reversed)));
}

/// One of those told fails: the others are told all the same, and so is what
/// comes next.
#[test]
fn one_that_fails_holds_nobody() {
    let two = Two::new("fails");
    let mut wb = two.window(false);
    wb.heard.listeners = Vec::leak(vec![
        Listener {
            name: "breaks",
            hear: |_, _| panic!("a drawer is stuck"),
        },
        WRITES[0],
    ]);
    wb.open_folder(two.site.clone());
    wb.close_folder();
    assert_eq!(told(), ["-shop", "+site", "-site"]);
}

/// What is said while others are being told waits for them: all hear the same
/// things in the same order.
#[test]
fn what_is_said_meanwhile_is_told_after() {
    let two = Two::new("meanwhile");
    let mut wb = two.window(false);
    wb.heard.listeners = Vec::leak(vec![
        Listener {
            name: "says",
            hear: |wb: &mut Workbench, event| {
                if let PlatformEvent::ProjectOpened(place) = event {
                    wb.say_trusted(&place.folder);
                }
            },
        },
        WRITES[0],
    ]);
    wb.open_folder(two.site.clone());
    assert_eq!(told(), ["-shop", "+site", "!site"]);
}

/// Replacing in every file ends in the project it began in, and says so.
#[test]
fn a_replacement_ends_in_its_own_project() {
    let two = Two::new("replace");
    std::fs::write(two.shop.join("a.txt"), "cart\n").unwrap();
    std::fs::write(two.site.join("a.txt"), "cart\n").unwrap();
    let mut wb = two.window(false);
    wb.open_project_search();
    wb.project.search.query = "cart".into();
    wb.project.search.replace = "basket".into();
    wb.search_if_changed();
    until(&mut wb, "searched", |wb| !wb.project.search.is_busy());
    wb.replace_in_project(None);
    wb.open_folder(two.site.clone());
    // Asked again before the next search, it replaces nothing in site.
    until(&mut wb, "replaced", |wb| !wb.project.search.is_busy());
    assert!(said(&wb).starts_with("shop: "), "{}", said(&wb));
    wb.replace_in_project(None);
    wb.poll();
    let text = |dir: &Path| std::fs::read_to_string(dir.join("a.txt")).unwrap();
    assert_eq!(
        (text(&two.shop).as_str(), text(&two.site).as_str()),
        ("basket\n", "cart\n")
    );
}

/// Opens a file in a tab.
fn tab(wb: &mut Workbench, path: &Path) {
    wb.open_path(path.to_path_buf());
    wb.wait_until_idle();
    assert_eq!(
        wb.active_document().and_then(|d| d.path.clone()).as_deref(),
        Some(path)
    );
}

/// The person chose where the requests of a project go: what they do in
/// another one does not send the next to the first environment of the list.
#[test]
fn the_environment_chosen_stays_with_its_project() {
    let two = Two::new("environment");
    let envs = |host: &str| {
        format!(
            r#"{{"production": {{"h": "127.0.0.1:9/{host}/prod"}}, "staging": {{"h": "127.0.0.1:9/{host}/staging"}}}}"#
        )
    };
    for (project, name) in [(&two.shop, "shop"), (&two.site, "site")] {
        std::fs::write(project.join("http-client.env.json"), envs(name)).unwrap();
        std::fs::write(project.join("a.http"), "DELETE http://{{h}}/cart\n").unwrap();
    }
    let mut wb = two.window(false);
    // Sends the request of a tab, and gives where it went.
    let sent = |wb: &mut Workbench, project: &Path| {
        tab(wb, &project.join("a.http"));
        let id = wb.active_document().unwrap().id;
        wb.send_http(id, 0);
        let url = wb.running.http.history.last().unwrap().ready.url.clone();
        until(wb, "no answer", |wb| !wb.running.http.sending());
        url.trim_start_matches("http://127.0.0.1:9/").to_owned()
    };
    assert_eq!(sent(&mut wb, &two.shop), "shop/prod/cart");
    wb.running.http.env = Some("staging".into());
    assert_eq!(sent(&mut wb, &two.shop), "shop/staging/cart");
    // Only looked at, then sent from: that one was not chosen for it.
    wb.open_folder(two.site.clone());
    wb.open_folder(two.shop.clone());
    assert_eq!(sent(&mut wb, &two.shop), "shop/staging/cart");
    wb.open_folder(two.site.clone());
    assert_eq!(sent(&mut wb, &two.site), "site/prod/cart");
    // From a tab of the first one, left open, and once back in it.
    assert_eq!(sent(&mut wb, &two.shop), "shop/staging/cart");
    wb.open_folder(two.shop.clone());
    assert_eq!(sent(&mut wb, &two.shop), "shop/staging/cart");
    // The list says which one it is.
    let http = &wb.running.http;
    assert_eq!(http.env.as_deref(), Some("staging"));
    assert_eq!(http.envs, ["production", "staging"]);
}

/// The tabs stay open from a project to the next: a tool read again by itself
/// does not take the file of the one left for one of the project open.
#[test]
fn a_tab_of_the_project_left_is_not_read_in_the_next_one() {
    let two = Two::new("tabs");
    std::fs::write(two.shop.join("server.log"), "12:00:00 ERROR the cart\n").unwrap();
    std::fs::write(two.site.join("web.log"), "12:00:00 INFO the page\n").unwrap();
    std::fs::write(two.shop.join("metrics.csv"), "step,loss\n1,0.5\n2,0.4\n").unwrap();
    std::fs::write(two.site.join("stock.csv"), "name,left\npen,2\n").unwrap();
    let mut wb = two.window(false);
    tab(&mut wb, &two.shop.join("server.log"));
    wb.run(CommandId::ShowLogLens);
    until(&mut wb, "the log", |wb| wb.everyday.log_lens.log.is_some());
    tab(&mut wb, &two.shop.join("metrics.csv"));
    wb.run(CommandId::ShowDataViewer);
    wb.run(CommandId::ShowModelStudio);
    until(&mut wb, "the data", |wb| {
        wb.everyday.data_viewer.data.is_some()
    });
    assert!(wb.studios.model.run_path.ends_with("metrics.csv"));
    // The last tab is the log: each tool has had its own file there.
    for log_first in [false, true] {
        if log_first {
            wb.open_folder(two.shop.clone());
            tab(&mut wb, &two.shop.join("server.log"));
            wb.run(CommandId::ShowLogLens);
        }
        wb.open_folder(two.site.clone());
        until(&mut wb, "the files of site", |wb| {
            wb.everyday.log_lens.path.is_some() && wb.everyday.data_viewer.path.is_some()
        });
        let shown = |path: &Option<PathBuf>| path.as_deref().map(vyron_core::paths::name_of);
        let everyday = &wb.everyday;
        assert_eq!(shown(&everyday.log_lens.path).as_deref(), Some("web.log"));
        assert_eq!(
            shown(&everyday.data_viewer.path).as_deref(),
            Some("stock.csv")
        );
        assert!(!wb.studios.model.run_path.contains("metrics.csv"));
    }
    // Nor once no project is open.
    wb.open_folder(two.shop.clone());
    tab(&mut wb, &two.shop.join("server.log"));
    wb.run(CommandId::ShowLogLens);
    wb.close_folder();
    images(&mut wb);
    assert_eq!(wb.everyday.log_lens.path, None);
    // Asked for by the person, the tab shown is read, wherever it is.
    wb.run(CommandId::ShowLogLens);
    assert_eq!(wb.everyday.log_lens.path, Some(two.shop.join("server.log")));
}

/// A note begun with no project open is not thrown away, nor written over.
#[test]
fn a_note_written_without_a_project_waits_too() {
    let two = Two::new("no-project-note");
    let mut wb = Workbench::new(Options::default());
    let note = |wb: &mut Workbench| {
        wb.run(CommandId::ShowWorkJournal);
        wb.everyday.work_journal.note.clone()
    };
    assert_eq!(note(&mut wb), "");
    wb.everyday.work_journal.note = "Ask about the cart".into();
    wb.everyday.work_journal.open = false;
    wb.open_folder(two.shop.clone());
    wb.trust_folder();
    wb.open_folder(two.site.clone());
    images(&mut wb);
    assert_eq!(note(&mut wb), "Ask about the cart");
    // One already waits where the person goes: it is that one, and the other
    // is still there after it.
    wb.close_folder();
    images(&mut wb);
    assert_eq!(note(&mut wb), "");
    wb.everyday.work_journal.note = "Call Nora".into();
    wb.open_folder(two.site.clone());
    images(&mut wb);
    assert_eq!(note(&mut wb), "Ask about the cart");
    wb.close_folder();
    images(&mut wb);
    assert_eq!(note(&mut wb), "Call Nora");
}

/// The message of the last commit, said better, still replaces it.
#[test]
fn a_commit_being_amended_is_still_amended_on_coming_back() {
    let two = Two::new("amend");
    if !repository(&two.shop) {
        return;
    }
    assert!(git(&two.shop, &["config", "user.name", "Nora Petit"]));
    assert!(git(
        &two.shop,
        &["config", "user.email", "nora@example.com"]
    ));
    assert!(git(&two.shop, &["config", "commit.gpgsign", "false"]));
    std::fs::write(two.shop.join("a.txt"), "two\n").unwrap();
    let mut wb = two.window(false);
    wb.git.state.message = "First, said better".into();
    wb.git.state.amend = true;
    wb.open_folder(two.site.clone());
    assert!(!wb.git.state.amend);
    wb.open_folder(two.shop.clone());
    wb.git_tick(true);
    until(&mut wb, "shop", |wb| wb.git.state.status.is_some());
    wb.git_commit();
    until(&mut wb, "committed", |wb| !wb.git.state.is_busy());
    wb.run(CommandId::ShowGitHistory);
    until(&mut wb, "the commits", |wb| !wb.git.history.reading());
    let commits = &wb.git.history.commits;
    let subjects: Vec<_> = commits.iter().map(|c| c.subject.as_str()).collect();
    assert_eq!(subjects, ["First, said better"]);
}

/// A program that waits longer than a test.
fn waits() -> &'static str {
    if cfg!(windows) {
        "ping -n 60 127.0.0.1"
    } else {
        "sleep 60"
    }
}

/// A program stopped because its project is left: the person is told, then and
/// on coming back.
#[test]
fn a_program_stopped_with_its_project_is_said() {
    let two = Two::new("stopped");
    let mut wb = two.window(false);
    wb.run(CommandId::ShowObservatory);
    wb.understand.observatory.command = waits().into();
    wb.with_tool(
        |w| &mut w.understand.observatory,
        |tool, host| tool.observe(host),
    );
    assert!(wb.understand.observatory.running());
    wb.understand.observatory.open = false;
    wb.close_folder();
    images(&mut wb);
    let told = said(&wb);
    assert!(
        told.starts_with("shop: ") && told.contains(waits()),
        "{told}"
    );
    assert!(!wb.understand.observatory.running());
    wb.open_folder(two.shop.clone());
    wb.run(CommandId::ShowObservatory);
    let why = wb.understand.observatory.error.clone().unwrap_or_default();
    assert!(why.contains(waits()), "{why}");
}

/// A short visit to another project does not stop what is measured: it is said,
/// and is there again. A folder that is not trusted any more stops it.
#[test]
fn what_is_measured_goes_on_when_another_project_is_opened() {
    let two = Two::new("visit");
    let mut wb = two.window(false);
    let observe = |wb: &mut Workbench| {
        wb.run(CommandId::ShowObservatory);
        wb.understand.observatory.command = waits().into();
        wb.with_tool(
            |w| &mut w.understand.observatory,
            |tool, host| tool.observe(host),
        );
        assert!(wb.understand.observatory.running());
    };
    let away =
        |wb: &Workbench| vyron_panel::tool::Tool::away(&wb.understand.observatory, &two.shop);
    observe(&mut wb);
    wb.open_folder(two.site.clone());
    images(&mut wb);
    let told = said(&wb);
    assert_eq!(told, format!("shop: Goes on: {}", waits()));
    assert_eq!(away(&wb).as_deref(), Some(waits()));
    wb.open_folder(two.shop.clone());
    wb.run(CommandId::ShowObservatory);
    assert!(wb.understand.observatory.running());
    // From there, its folder is refused: nothing of it runs any more.
    wb.open_folder(two.site.clone());
    images(&mut wb);
    wb.refuse_folder(&two.shop);
    until(&mut wb, "it still runs", |wb| away(wb).is_none());
}

/// What the person was writing for a project waits there, whatever the tool.
#[test]
fn what_is_being_written_waits_in_its_project() {
    let two = Two::new("written");
    let tour =
        r#"{"title": "The cart", "steps": [{"file": "a.txt", "line": 1, "description": "Here."}]}"#;
    std::fs::create_dir_all(two.shop.join(".tours")).unwrap();
    std::fs::write(two.shop.join(".tours/cart.tour"), tour).unwrap();
    std::fs::write(two.shop.join("a.txt"), "one\n").unwrap();
    let mut wb = two.window(false);
    wb.poll();
    wb.run(CommandId::ShowTestRadar);
    wb.understand.test_radar.command = "run only the cart".into();
    wb.understand.test_radar.open = false;
    wb.run(CommandId::ShowGameStudio);
    wb.studios.game.mechanic = "The player dashes".into();
    wb.show_tours();
    wb.project.tours.recording = Some(0);
    wb.project.tours.open = false;
    wb.project.tours.new_title = "The till".into();
    wb.project.tours.form = Some(crate::tours::StepForm {
        file: "a.txt".into(),
        line: 1,
        description: "The price is read here".into(),
        ..Default::default()
    });
    wb.run(CommandId::ShowMemory);
    let mut entry = crate::memory::Form::default();
    entry.title = "Prices are in cents".into();
    wb.understand.memory.form = Some(entry);
    wb.open_folder(two.site.clone());
    images(&mut wb);
    wb.run(CommandId::ShowTestRadar);
    assert_eq!(wb.understand.test_radar.command, "");
    assert_eq!(wb.studios.game.mechanic, "");
    let tours = &wb.project.tours;
    assert!(tours.form.is_none() && tours.recording.is_none() && tours.new_title.is_empty());
    assert!(wb.understand.memory.form.is_none());
    wb.understand.test_radar.open = false;

    wb.open_folder(two.shop.clone());
    images(&mut wb);
    wb.run(CommandId::ShowTestRadar);
    assert_eq!(wb.understand.test_radar.command, "run only the cart");
    assert_eq!(wb.studios.game.mechanic, "The player dashes");
    let form = wb.understand.memory.form.as_ref().expect("the entry");
    assert_eq!(form.title, "Prices are in cents");
    let tours = &wb.project.tours;
    assert_eq!(tours.new_title, "The till");
    let form = tours.form.as_ref().expect("the step");
    assert_eq!(form.description, "The price is read here");
    // It still goes in its tour.
    assert_eq!(tours.recording, Some(0));
    assert_eq!(tours.tours[0].path, Path::new(".tours/cart.tour"));
}

/// No project is open any more: its health is not shown either.
#[test]
fn the_health_shown_goes_with_its_project() {
    let two = Two::new("health");
    let mut wb = two.window(false);
    wb.run(CommandId::ShowProjectHealth);
    until(&mut wb, "the health", |wb| {
        wb.understand.health.data.is_some()
    });
    wb.close_folder();
    images(&mut wb);
    let health = &wb.understand.health;
    assert!(health.open && health.root.is_none() && health.data.is_none());
}

/// The tools left open are not all read in the image that opens the project:
/// the window would wait for the sum of them.
#[test]
fn the_tools_open_are_read_one_at_a_time() {
    let two = Two::new("one-by-one");
    let mut wb = two.window(false);
    for command in [
        CommandId::ShowDependencies,
        CommandId::ShowTestRadar,
        CommandId::ShowObservatory,
        CommandId::ShowPipeline,
        CommandId::ShowTours,
        CommandId::ShowGameStudio,
    ] {
        wb.run(command);
    }
    let read = |wb: &Workbench| {
        let understand = &wb.understand;
        let roots = [
            &understand.guardian.root,
            &understand.test_radar.root,
            &understand.pipeline.root,
            &wb.project.tours.root,
            &wb.studios.game.root,
        ];
        let site = Some(&two.site);
        roots.iter().filter(|root| root.as_ref() == site).count()
    };
    assert_eq!(read(&wb), 0);
    wb.open_folder(two.site.clone());
    let mut before = read(&wb);
    assert_eq!(before, 0);
    for _ in 0..40 {
        wb.poll();
        let now = read(&wb);
        assert!(now <= before + 1, "{now} after {before}");
        before = now;
    }
    assert_eq!(before, 5);
}

/// Only the person chooses the project of the window: one opened by a
/// listener would leave the others in two projects.
#[test]
fn one_of_those_told_does_not_change_the_project() {
    let two = Two::new("detour");
    let third = two.place.join("third");
    std::fs::create_dir_all(&third).unwrap();
    let mut wb = two.window(false);
    wb.heard.listeners = Vec::leak(vec![
        Listener {
            name: "goes away",
            hear: |wb: &mut Workbench, event| {
                let place = match event {
                    PlatformEvent::ProjectClosed(place) => place,
                    PlatformEvent::ProjectOpened(_) => return wb.close_folder(),
                    PlatformEvent::FolderTrusted(_)
                    | PlatformEvent::FilesChanged(_)
                    | PlatformEvent::PersonDid(_) => return,
                };
                wb.open_folder(place.folder.with_file_name("third"));
            },
        },
        WRITES[0],
    ]);
    wb.open_folder(two.site.clone());
    assert_eq!(told(), ["-shop", "+site"]);
    assert_eq!(wb.open_root().as_ref(), Some(&two.site));
    wb.heard.listeners = WRITES;
    wb.open_folder(third);
    assert_eq!(told(), ["-site", "+third"]);
}
