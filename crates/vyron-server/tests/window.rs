//! The Team window of VYRON against a real server, as two people use it. It is
//! here and not beside the window: the desktop needs no server, even to be
//! tested.

mod up;

#[path = "../../vyron-panel/tests/stage/mod.rs"]
mod stage;

use stage::{Folder, Stage};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use up::Up;
use vyron_collaboration::wire::Role;
use vyron_panel::fake::Fake;
use vyron_panel::host::Host;
use vyron_settings::MemoryVault;
use vyron_tools::team::{Talk, TeamState};
use vyron_understand::memory::{Entry, Memory};

/// The computer of someone: their files, their keychain, and the project.
struct Desk {
    home: Folder,
    shop: Folder,
    vault: Arc<MemoryVault>,
}

fn notes(titles: &[&str]) -> String {
    let mut memory = Memory::default();
    for (at, title) in titles.iter().enumerate() {
        memory.entries.push(Entry {
            id: title.len() as u64 * 1000 + at as u64,
            title: (*title).into(),
            time: 1,
            ..Entry::default()
        });
    }
    memory.text().unwrap()
}

fn titles(text: &str) -> Vec<String> {
    let memory = Memory::parse(text).unwrap();
    let mut all: Vec<String> = memory.entries.into_iter().map(|e| e.title).collect();
    all.sort();
    all
}

impl Desk {
    fn new() -> Desk {
        let shop = Folder::with(&[("src/cart.rs", "let a = 1;\n"), (".env", "KEY=1\n")]);
        let remote = "https://nora:secret@example.com/nora/shop.git";
        for args in [&["init", "-q"][..], &["remote", "add", "origin", remote]] {
            let mut git = std::process::Command::new("git");
            vyron_core::process::no_window(&mut git);
            git.current_dir(vyron_core::process::plain(&shop.0));
            assert!(git.args(args).status().unwrap().success());
        }
        Desk {
            home: Folder::with(&[]),
            shop,
            vault: Arc::default(),
        }
    }

    /// VYRON is opened there, with these notes in the project.
    fn opens(&self, notes: &str) -> Stage<TeamState> {
        let host = Fake {
            kept: Some(self.home.0.clone()),
            vault: Some(Arc::clone(&self.vault)),
            notes: Some((1, notes.to_owned())),
            git: true,
            ..Fake::on(&self.shop.0)
        };
        Stage::<TeamState>::open(host)
    }

    fn file(&self, name: &str) -> PathBuf {
        self.shop.0.join(name)
    }
}

/// Joins the server, as a person does in the window.
fn join(stage: &mut Stage<TeamState>, up: &Up, invitation: &str, name: &str) {
    let coming = &mut stage.view().coming;
    coming.web = format!("http://{}", up.at);
    coming.invitation = invitation.into();
    coming.name = name.into();
    coming.device = "laptop".into();
    stage.draw();
    stage.click("Join");
    stage.wait(|p| p.view.talk == Talk::Open && p.view.me.is_some());
    stage.draw();
}

/// Goes to the end of the window: the computers of the person are there.
fn down(stage: &mut Stage<TeamState>) {
    stage.draw();
    stage.scroll("Your teams", 2000.0);
    stage.draw();
}

fn here(stage: &mut Stage<TeamState>) -> Vec<String> {
    let notes = stage.host().notes.clone().unwrap().1;
    titles(&notes)
}

#[test]
fn two_people_share_a_project_its_notes_and_where_they_are() {
    let up = Up::new();
    let (hers, his) = (Desk::new(), Desk::new());
    let mut nora = hers.opens(&notes(&["Cents"]));
    nora.assert_shows(&["VYRON works without it."]);
    let first = up.store().invite_admin().unwrap().invitation;
    join(&mut nora, &up, &first, "Nora Petit");
    nora.assert_shows(&["Connected", "The shop", "You are in no team yet."]);
    nora.assert_shows(&["It is not shared. Nothing of it goes to the server."]);
    nora.view().team_name = "Friends".into();
    nora.draw();
    nora.click("Make a team");
    nora.wait(|p| p.view.teams.len() == 1);
    nora.draw();
    nora.click("Share it with Friends");
    nora.wait(|p| p.view.workspace().is_some());
    nora.draw();
    nora.assert_shows(&["Shared as", "Nobody else is on it now."]);
    // The server is not told who opens the project.
    let me = nora.view().me.clone().unwrap();
    let remote = me.teams[0].workspaces[0].remote.as_deref();
    assert_eq!(remote, Some("https://example.com/nora/shop.git"));

    nora.click("Invite a member");
    nora.wait(|p| p.view.invitation.is_some());
    let given = nora.view().invitation.clone().unwrap().invitation;
    let mut ada = his.opens(&notes(&["Server"]));
    join(&mut ada, &up, &given, "Ada King");
    // Her project has the same address: it is offered, and nothing is shared
    // before she says so.
    ada.assert_hides(&["Shared as"]);
    assert_eq!(here(&mut ada), ["Server"]);
    let shared = ada.texts().into_iter().find(|t| t.starts_with("Open with"));
    ada.click(&shared.expect("the workspace is offered"));
    ada.wait(|p| p.view.workspace().is_some());

    // What each had is with both.
    let both = |p: &mut stage::Playing<TeamState>| {
        titles(&p.host.notes.as_ref().unwrap().1) == ["Cents", "Server"]
    };
    ada.wait(both);
    nora.wait(both);
    // Each sees the other, and no file: nobody said it may be told.
    let sees = |name: &'static str, file: Option<&'static str>| {
        move |p: &mut stage::Playing<TeamState>| {
            p.view
                .others()
                .any(|one| one.name == name && one.file.as_deref() == file)
        }
    };
    ada.host().active = Some(his.file("src/cart.rs"));
    nora.wait(sees("Ada King", None));
    ada.draw();
    ada.click("Let the others see which file I look at");
    let mut quiet = false;
    nora.wait(|p| {
        // Both windows live at once.
        ada.draw();
        quiet = sees("Ada King", Some("src/cart.rs"))(p);
        quiet
    });
    nora.draw();
    nora.assert_shows(&["Ada King", "src/cart.rs"]);
    // The name of a file that keeps secrets is told to nobody.
    ada.host().active = Some(his.file(".env"));
    nora.wait(|p| {
        ada.draw();
        sees("Ada King", None)(p)
    });

    // Ada writes, Nora has it at once.
    ada.host().notes = Some((9, {
        let mut memory = Memory::parse(&ada.host().notes.clone().unwrap().1).unwrap();
        memory.entries[0].title = "Cents, always".into();
        memory.text().unwrap()
    }));
    nora.wait(|p| {
        ada.draw();
        titles(&p.host.notes.as_ref().unwrap().1).contains(&"Cents, always".to_owned())
    });

    // The way to the console, for a browser.
    down(&mut ada);
    ada.click("Open the console");
    ada.wait(|p| p.view.code.is_some());
    ada.draw();
    let code = ada.view().code.clone().unwrap().code;
    ada.assert_shows(&["/console", &code, "for five minutes"]);
    let session = up.store().enter(&code).unwrap();
    assert_eq!(up.store().caller(&session.token).unwrap().name, "Ada King");

    // Neither writes again what the other just wrote.
    let shared = nora.view().workspace().unwrap().workspace;
    let store = up.store();
    let caller = store.caller(&session.token).unwrap();
    let written = store.document(&caller, shared, "notes").unwrap().written;
    assert!(written <= 4, "written {written} times");
    drop(store);

    // She stops: she is not there, and what she writes stays here.
    ada.draw();
    ada.scroll("Your teams", -4000.0);
    ada.draw();
    ada.click("Stop sharing here");
    nora.wait(|p| {
        ada.draw();
        p.view.others().count() == 0
    });
}

/// What a workflow made on one computer goes to the other, when each says so.
#[test]
fn files_made_here_are_taken_there() {
    use vyron_artifacts::{Made, Making, Origin, Ran, Shelf};
    let up = Up::new();
    let (hers, his) = (Desk::new(), Desk::new());
    let shelf = |desk: &Desk| {
        let mut host = Fake {
            kept: Some(desk.home.0.clone()),
            git: true,
            ..Fake::on(&desk.shop.0)
        };
        let project = host.project_now(&desk.shop.0).wait().unwrap();
        Shelf::new(project.file(&host.kept_file("artifacts").unwrap(), ""))
    };
    let go = std::sync::atomic::AtomicBool::new(false);
    std::fs::create_dir(hers.file("dist")).unwrap();
    std::fs::write(hers.file("dist/shop.tar"), vec![7; 3_000_000]).unwrap();
    let made = Made {
        at: 1_700_000_000_000,
        workflow: "release".into(),
        step: "package".into(),
        origin: Some(Origin {
            commit: Some("a".repeat(40)),
            unsaved: vec![".env".into(), "src/cart.rs".into()],
            unsaved_in_all: 2,
            commands: vec![Ran {
                step: "package".into(),
                command: format!("pack --token=ghp_{}", "aB3".repeat(12)),
            }],
            tools: Vec::new(),
            system: "linux x86_64".into(),
        }),
    };
    let files = [PathBuf::from("dist/shop.tar")];
    let kept = shelf(&hers).keep(&hers.shop.0, &files, Making::Now(made), &go);
    let kept = kept.unwrap().version;

    let mut nora = hers.opens(&notes(&[]));
    let first = up.store().invite_admin().unwrap().invitation;
    join(&mut nora, &up, &first, "Nora Petit");
    nora.view().team_name = "Friends".into();
    nora.draw();
    nora.click("Make a team");
    nora.wait(|p| p.view.teams.len() == 1);
    nora.draw();
    nora.click("Share it with Friends");
    nora.wait(|p| p.view.workspace().is_some());
    nora.wait(|p| p.view.files_ready());
    nora.draw();
    nora.assert_shows(&["Files the project made", "Nobody sent any yet.", "package"]);
    let shared = nora.view().workspace().unwrap().workspace;
    nora.click("Invite a member");
    nora.wait(|p| p.view.invitation.is_some());
    let given = nora.view().invitation.clone().unwrap().invitation;
    nora.click("Send to the team");
    nora.wait(|p| p.view.files_ready());
    nora.draw();
    nora.assert_shows(&["The team has them.", "on this computer"]);

    let mut ada = his.opens(&notes(&[]));
    join(&mut ada, &up, &given, "Ada King");
    let there = ada.texts().into_iter().find(|t| t.starts_with("Open with"));
    ada.click(&there.expect("the workspace is offered"));
    ada.wait(|p| p.view.workspace().is_some());
    ada.wait(|p| p.view.files_ready());
    ada.draw();
    ada.assert_shows(&["package", "Nora Petit", "Take"]);
    assert!(shelf(&his).all().0.is_empty(), "nothing comes by itself");
    ada.click("Take");
    ada.wait(|p| p.view.files_ready());
    ada.draw();
    ada.assert_shows(&["They are with your versions"]);
    let come = shelf(&his).all().0.remove(0);
    assert_eq!((come.id, come.held), (kept.id, true));
    shelf(&his).check(&come, &go).unwrap();
    // It says where it comes from, without what is of one computer alone.
    let origin = come.last().origin.clone().unwrap();
    assert_eq!(origin.commit.unwrap().len(), 40);
    assert_eq!(origin.unsaved, ["src/cart.rs"]);
    assert!(origin.commands[0].command.starts_with("pack --token="));
    assert!(!origin.commands[0].command.contains("aB3aB3"));

    // Taken away from the server, it stays on both computers.
    ada.click("Take away");
    ada.draw();
    ada.click("Take away from the server");
    ada.wait(|p| p.view.files_ready());
    ada.draw();
    ada.assert_shows(&["Nobody sent any yet."]);
    nora.wait(|p| {
        ada.draw();
        p.view.files_ready() && p.view.team_files() == 0
    });
    let grace = up.admin("Grace");
    let path = format!("/v1/workspaces/{shared}/artifacts");
    assert!(
        grace
            .get::<vyron_collaboration::wire::Artifacts>(&path)
            .is_err()
    );
    assert_eq!(shelf(&hers).all().0.len(), 1);
    assert_eq!(shelf(&his).all().0.len(), 1);
}

/// A workflow of the project is given to a worker of the team, and what comes
/// of it is read in the window.
#[test]
fn a_workflow_is_given_to_a_worker_of_the_team() {
    use vyron_collaboration::wire::{Given, GoesOn, TellJob, WorkState, WorkStep};
    let up = Up::new();
    let desk = Desk::new();
    let step = "[[workflow.step]]\nid = \"tests\"\nname = \"The tests\"\nrun = \"echo ok\"\n";
    let text = format!(
        "format = 1\n[[workflow]]\nid = \"verify\"\nname = \"Check it all\"\n{step}\
         [[workflow]]\nid = \"live\"\nname = \"Deploy\"\ntarget = \"production\"\n{step}"
    );
    std::fs::write(desk.file("vyron.workflow.toml"), text).unwrap();
    for args in [
        &["add", "vyron.workflow.toml"][..],
        &["-c", "user.name=Nora", "-c", "user.email=nora@example.com"],
    ] {
        let mut git = std::process::Command::new("git");
        vyron_core::process::no_window(&mut git);
        git.current_dir(vyron_core::process::plain(&desk.shop.0))
            .args(args);
        if args.len() > 2 {
            git.args(["commit", "-q", "-m", "One"]);
        }
        assert!(git.status().unwrap().success());
    }
    let mut nora = desk.opens(&notes(&[]));
    let first = up.store().invite_admin().unwrap().invitation;
    join(&mut nora, &up, &first, "Nora Petit");
    nora.view().team_name = "Friends".into();
    nora.draw();
    nora.click("Make a team");
    nora.wait(|p| p.view.teams.len() == 1);
    nora.draw();
    nora.click("Share it with Friends");
    nora.wait(|p| p.view.workspace().is_some());
    nora.wait(|p| p.view.jobs_ready());
    nora.draw();
    nora.assert_shows(&["This team has no worker"]);
    down(&mut nora);
    nora.click("Add a worker");
    nora.wait(|p| p.view.invitation.is_some());
    let given = nora.view().invitation.clone().unwrap().invitation;
    nora.draw();
    let command = format!("vyron-worker join worker http://{} {given} builder", up.at);
    nora.assert_shows(&["On the computer that will do the work", &command]);
    let worker = up.join(&given, "builder").unwrap();
    // The project went elsewhere since it was shared: the team is told.
    let mut git = std::process::Command::new("git");
    vyron_core::process::no_window(&mut git);
    git.current_dir(vyron_core::process::plain(&desk.shop.0));
    git.args(["remote", "set-url", "origin"]);
    git.arg("https://nora:made-up@example.com/shops/one.git");
    assert!(git.status().unwrap().success());
    // It is heard that someone came: the window sees that there is a worker.
    nora.wait(|p| {
        let people = &p.view.teams[0].people;
        people.iter().any(|one| one.role == Role::Worker)
    });
    nora.wait(|p| p.view.jobs_ready());
    nora.draw();
    nora.assert_shows(&["For the team, this project is at https://example.com/nora/shop.git"]);
    let there = "https://example.com/shops/one.git";
    nora.click(&format!("Say it is at {there}"));
    nora.wait(|p| p.view.workspace().unwrap().remote.as_deref() == Some(there));
    nora.wait(|p| p.view.jobs_ready());
    nora.draw();
    nora.assert_hides(&["For the team, this project is at"]);
    // This commit is only here: it is said before. A deployment is not
    // proposed.
    nora.assert_shows(&["Check it all", "push it first"]);
    nora.assert_hides(&["Deploy"]);
    nora.click("Run there");
    nora.wait(|p| p.view.jobs_ready());
    nora.draw();
    nora.assert_shows(&["Waiting", "Check it all", "Nora Petit"]);
    let job: Option<Given> = worker.post("/v1/jobs", &()).unwrap();
    let job = job.unwrap();
    assert_eq!(job.workflow, "verify");
    assert_eq!(job.remote, there);
    let told = TellJob {
        state: WorkState::Done,
        steps: vec![WorkStep {
            name: "The tests".into(),
            state: WorkState::Done,
        }],
        lines: "── The tests\nok\n".into(),
        why: None,
    };
    let goes: GoesOn = worker.put(&format!("/v1/jobs/{}", job.job), &told).unwrap();
    assert!(!goes.stop);
    nora.wait(|p| p.view.job_states().first() == Some(&WorkState::Done));
    nora.draw();
    nora.assert_shows(&["Passed", "builder"]);
    nora.click("See");
    nora.wait(|p| p.view.jobs_ready());
    nora.draw();
    nora.assert_shows(&["── The tests\nok\n"]);
}

/// What goes on is told once the person ticked it, and answered from their
/// console; unticked, nothing of it is left there.
#[test]
fn what_goes_on_is_seen_and_answered_from_the_console() {
    use vyron_tools::team::{Asked, AsksTo, FromAfar, Work, WorkKind, WorkState};
    let up = Up::new();
    let desk = Desk::new();
    let mut nora = desk.opens(&notes(&[]));
    let first = up.store().invite_admin().unwrap().invitation;
    join(&mut nora, &up, &first, "Nora Petit");
    let work = Work {
        id: "w-1".into(),
        kind: WorkKind::Agent,
        title: "Prices in cents".into(),
        project: "shop".into(),
        state: WorkState::Asks,
        said: String::new(),
        since: 1,
        stops: true,
        steps: Vec::new(),
        changes: Vec::new(),
        asks: Some(Asked {
            number: 4,
            to: AsksTo::Run,
            what: "cargo test".into(),
            yes: true,
        }),
    };
    assert!(!nora.view().tells_work(), "nobody asked for it");
    nora.click("My console shows what goes on here, and I answer it");
    nora.assert_shows(&["Whoever runs the server could answer in your place."]);
    assert!(nora.view().tells_work());
    let again = work.clone();
    nora.view().tell_work(vec![work]);
    nora.click("Open the console");
    nora.wait(|p| p.view.code.is_some());
    let code = nora.view().code.clone().unwrap().code;
    let mut phone = up::Browser::new(&up);
    assert_eq!(phone.send("/console/enter", &[("code", &code)]).status, 200);
    let sees = |nora: &mut Stage<TeamState>, phone: &mut up::Browser, part: &str| {
        let mut page = phone.get("/console/work");
        nora.wait(|_| {
            std::thread::sleep(std::time::Duration::from_millis(50));
            page = phone.get("/console/work");
            page.body.contains(part)
        });
        page
    };
    let page = sees(&mut nora, &mut phone, "cargo test");
    page.shows(&["Prices in cents", "Allow once"]);
    let place = page.body.split("action=\"/console/work/").nth(1).unwrap();
    let place = format!("/console/work/{}", place.split('"').next().unwrap());
    let mark = page.mark();
    let yes = [("mark", &*mark), ("do", "yes"), ("number", "4")];
    assert_eq!(phone.ask("POST", &place, &yes).status, 303);
    let mut answers = Vec::new();
    nora.wait(|p| {
        answers.extend(p.view.heard_from_afar());
        !answers.is_empty()
    });
    let wanted = FromAfar::Answer {
        work: "w-1".into(),
        number: 4,
        yes: true,
    };
    assert_eq!(answers, [wanted]);
    // It was not done here: told again, it is asked again.
    let work = again;
    nora.view().tell_work(vec![work]);
    sees(&mut nora, &mut phone, "Allow once");
    nora.draw();
    nora.click("My console shows what goes on here, and I answer it");
    nora.wait(|_| {
        std::thread::sleep(std::time::Duration::from_millis(50));
        phone
            .get("/console/work")
            .body
            .contains("Nothing goes on now.")
    });
}

/// The server stops: what is written waits, and goes once it is back. VYRON
/// that starts again finds its place, its key and what was put together.
#[test]
fn what_is_written_without_a_connection_goes_later() {
    let up = Up::new();
    let desk = Desk::new();
    let mut nora = desk.opens(&notes(&["One", "Three"]));
    let first = up.store().invite_admin().unwrap().invitation;
    join(&mut nora, &up, &first, "Nora");
    nora.view().team_name = "Friends".into();
    nora.draw();
    nora.click("Make a team");
    nora.wait(|p| p.view.teams.len() == 1);
    nora.draw();
    nora.click("Share it with Friends");
    nora.wait(|p| p.view.workspace().is_some());
    let shared = nora.view().workspace().unwrap().workspace;
    let team = nora.view().me.clone().unwrap().teams[0].team;
    let path = format!("/v1/workspaces/{shared}/documents/notes");
    let there = |one: &up::One| {
        let document: vyron_collaboration::wire::Document = one.get(&path).unwrap();
        titles(&document.text)
    };
    // Someone who only reads what is there.
    let me = nora.view().me.clone().unwrap();
    let watcher = up.admin("Grace");
    let store = up.store();
    let owner = vyron_server::store::Caller {
        person: me.person,
        device: me.device,
        name: me.name,
        admin: true,
    };
    let invite = vyron_collaboration::wire::Invite { role: Role::Guest };
    let given = store.invite(&owner, team, invite).unwrap();
    let grace = up.join(&given.invitation, "Grace").unwrap();
    drop((watcher, store));
    // Not at each image: a server tells to wait who asks without end.
    let written = |times| {
        std::thread::sleep(std::time::Duration::from_millis(100));
        grace.reads(shared, "notes").unwrap().written == times
    };
    nora.wait(|_| written(1));
    assert_eq!(there(&grace), ["One", "Three"]);

    let at = up.at;
    let folder = up.down();
    nora.wait(|p| p.view.talk == Talk::Cut);
    nora.draw();
    nora.assert_shows(&["No connection", "VYRON tries again by itself."]);
    // One is erased and one written while nothing answers; VYRON is closed.
    drop(nora);
    let mut nora = desk.opens(&notes(&["Three", "Four, since"]));
    nora.wait(|p| p.view.talk == Talk::Cut);
    let settings = vyron_server::settings::Settings {
        listen: at,
        ..Default::default()
    };
    let up = Up::with(folder, settings);
    nora.wait(|p| p.view.talk == Talk::Open);
    nora.wait(|_| written(2));
    assert_eq!(
        there(&grace),
        ["Four, since", "Three"],
        "the one erased is gone"
    );

    // The key is in the keychain, and nowhere in the files.
    for file in files(&desk.home.0) {
        let text = std::fs::read_to_string(&file).unwrap_or_default();
        assert!(
            !text.contains("MFMC") && !text.contains("private"),
            "{}",
            file.display()
        );
    }
    // Leaving leaves nothing.
    down(&mut nora);
    nora.click("Leave this server");
    nora.click("This computer will need a new invitation. Leave?");
    nora.wait(|p| p.view.place.is_none());
    assert_eq!(files(&desk.home.0), Vec::<PathBuf>::new());
    drop(up);
}

fn files(folder: &Path) -> Vec<PathBuf> {
    let mut all = Vec::new();
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        match entry.path().is_dir() {
            true => all.extend(files(&entry.path())),
            false => all.push(entry.path()),
        }
    }
    all.retain(|file| file.extension().is_none_or(|ending| ending != "lock"));
    all
}

/// What is wrong is said in words, and nothing is kept of it.
#[test]
fn what_keeps_from_joining_is_said() {
    let up = Up::new();
    let desk = Desk::new();
    let mut nora = desk.opens(&notes(&[]));
    let web = format!("http://{}", up.at);
    for (web, invitation, said) in [
        ("http://team.example.com", "x", "This address is in http"),
        ("ftp://x", "x", "This is not the address of a server."),
        ("http://127.0.0.1:1", "x", "127.0.0.1 does not answer."),
        (&web, "never-was", "This invitation was already used"),
    ] {
        let coming = &mut nora.view().coming;
        coming.web = web.into();
        coming.invitation = invitation.into();
        coming.name = "Nora".into();
        coming.device = "laptop".into();
        nora.draw();
        nora.click("Join");
        nora.wait(|p| p.view.trouble.is_some());
        nora.draw();
        nora.assert_shows(&[said]);
        nora.view().trouble = None;
    }
    assert!(nora.view().place.is_none());
    assert_eq!(files(&desk.home.0), Vec::<PathBuf>::new());
    // Without a keychain that works, it does not go further.
    nora.host().vault = None;
    let given = up.store().invite_admin().unwrap().invitation;
    nora.view().coming.invitation = given;
    nora.draw();
    nora.click("Join");
    nora.wait(|p| p.view.trouble.is_some());
    nora.draw();
    nora.assert_shows(&["The key of this computer is not in the keychain"]);
    assert_eq!(up.store().people().unwrap().len(), 0);
}
