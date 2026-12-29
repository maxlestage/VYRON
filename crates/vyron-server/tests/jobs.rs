//! The work given to the workers of a team: who asks, who takes, who sees, and
//! what a worker never sees.

mod up;

use up::{One, Up};
use vyron_collaboration::wire::*;
use vyron_platform_core::{JobId, TeamId, WorkspaceId};

const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

/// A project with a Git address, in a team.
fn shop(nora: &One) -> (TeamId, WorkspaceId) {
    let (team, _) = nora.makes("Friends");
    let make = Make {
        name: "shop".into(),
        remote: Some("https://git.example.com/nora/shop.git".into()),
    };
    let made: Made = nora
        .post(&format!("/v1/teams/{team}/workspaces"), &make)
        .unwrap();
    (team, made.id.parse().unwrap())
}

fn ask(workflow: &str) -> AskJob {
    AskJob {
        workflow: workflow.into(),
        commit: COMMIT.into(),
        branch: "main".into(),
    }
}

fn asks(who: &One, shop: WorkspaceId, workflow: &str) -> Result<JobId, Refusal> {
    let made: Made = who.post(&format!("/v1/workspaces/{shop}/jobs"), &ask(workflow))?;
    Ok(made.id.parse().unwrap())
}

fn jobs(who: &One, shop: WorkspaceId) -> Result<Jobs, Refusal> {
    who.get(&format!("/v1/workspaces/{shop}/jobs"))
}

fn takes(worker: &One) -> Result<Option<Given>, Refusal> {
    worker.post("/v1/jobs", &())
}

fn tells(worker: &One, job: JobId, state: WorkState, lines: &str) -> Result<GoesOn, Refusal> {
    let told = TellJob {
        state,
        steps: vec![WorkStep {
            name: "Tests".into(),
            state,
        }],
        lines: lines.into(),
        why: None,
    };
    worker.put(&format!("/v1/jobs/{job}"), &told)
}

#[test]
fn a_worker_takes_a_job_and_says_how_it_goes() {
    let up = Up::new();
    let nora = up.admin("Nora");
    let (team, shop) = shop(&nora);
    let guest = up.join(&nora.invites(team, Role::Guest), "Grace").unwrap();
    assert_eq!(jobs(&nora, shop).unwrap().workers, 0);
    let worker = up
        .join(&nora.invites(team, Role::Worker), "builder")
        .unwrap();
    assert_eq!(jobs(&nora, shop).unwrap().workers, 1);
    assert_eq!(takes(&worker), Ok(None));

    let mut ear = nora.listens();
    ear.say(&Say::Watch {
        workspace: shop,
        after: 0,
    });
    ear.until("from where", |t| matches!(t, Tell::Watching { .. }));
    let first = asks(&nora, shop, "verify").unwrap();
    let second = asks(&nora, shop, "package").unwrap();
    ear.until(
        "the first",
        |t| matches!(t, Tell::Event(e) if e.what == Happened::Job { job: first }),
    );
    let given = takes(&worker).unwrap().unwrap();
    assert_eq!((given.job, given.workspace), (first, shop));
    assert_eq!(given.remote, "https://git.example.com/nora/shop.git");
    assert_eq!(
        (given.workflow.as_str(), given.commit.as_str()),
        ("verify", COMMIT)
    );
    let goes = tells(&worker, first, WorkState::Runs, "one\ntwo\n").unwrap();
    assert!(!goes.stop);
    // A guest sees how it goes, and asks nothing.
    let seen = jobs(&guest, shop).unwrap().jobs;
    assert_eq!(seen.len(), 2);
    let it = seen.iter().find(|job| job.job == first).unwrap();
    assert_eq!(
        (it.state, it.worker.as_str(), it.by.as_str()),
        (WorkState::Runs, "builder", "Nora")
    );
    assert_eq!(it.lines, "", "not in the list");
    let path = format!("/v1/workspaces/{shop}/jobs/{first}");
    assert_eq!(guest.get::<Job>(&path).unwrap().lines, "one\ntwo\n");
    assert_eq!(asks(&guest, shop, "verify"), Err(Refusal::Forbidden));
    assert_eq!(guest.delete(&path), Err(Refusal::Forbidden));
    tells(&worker, first, WorkState::Done, "all\n").unwrap();
    // Once over, it is over.
    assert_eq!(
        tells(&worker, first, WorkState::Runs, ""),
        Err(Refusal::Missing)
    );

    // Stopped while it waits: nobody takes it. While it runs: it is told.
    let waits = format!("/v1/workspaces/{shop}/jobs/{second}");
    nora.delete(&waits).unwrap();
    assert_eq!(takes(&worker), Ok(None));
    let third = asks(&nora, shop, "verify").unwrap();
    takes(&worker).unwrap().unwrap();
    nora.delete(&format!("/v1/workspaces/{shop}/jobs/{third}"))
        .unwrap();
    assert!(tells(&worker, third, WorkState::Runs, "").unwrap().stop);
    tells(&worker, third, WorkState::Stopped, "").unwrap();
    let states: Vec<WorkState> = jobs(&nora, shop)
        .unwrap()
        .jobs
        .iter()
        .map(|j| j.state)
        .collect();
    assert!(states.contains(&WorkState::Done));
    assert_eq!(
        states.iter().filter(|s| **s == WorkState::Stopped).count(),
        2
    );

    // What is not a workflow, nor a commit, is not asked.
    for (workflow, commit) in [
        ("a b", COMMIT),
        ("", COMMIT),
        ("verify", "main"),
        ("verify", "--upload-pack=x"),
    ] {
        let ask = AskJob {
            workflow: workflow.into(),
            commit: commit.into(),
            branch: "main".into(),
        };
        let done = nora.post::<Made>(&format!("/v1/workspaces/{shop}/jobs"), &ask);
        assert_eq!(done, Err(Refusal::Unreadable), "{workflow} {commit}");
    }
}

/// A project is known by where it is for Git, and it may move. Without an
/// address, no worker could take it.
#[test]
fn a_project_says_where_it_is_for_git() {
    let up = Up::new();
    let nora = up.admin("Nora");
    let (team, _) = nora.makes("Friends");
    let guest = up.join(&nora.invites(team, Role::Guest), "Grace").unwrap();
    let make = Make {
        name: "shop".into(),
        remote: None,
    };
    let path = format!("/v1/teams/{team}/workspaces");
    let made: Made = nora.post(&path, &make).unwrap();
    let shop: WorkspaceId = made.id.parse().unwrap();
    let worker = up
        .join(&nora.invites(team, Role::Worker), "builder")
        .unwrap();
    assert_eq!(asks(&nora, shop, "verify"), Err(Refusal::Missing));
    let says = |who: &One, remote: &str| -> Result<(), Refusal> {
        let address = Address {
            remote: remote.into(),
        };
        who.put(&format!("/v1/workspaces/{shop}/address"), &address)
    };
    let there = "https://git.example.com/nora/shop.git";
    assert_eq!(says(&guest, there), Err(Refusal::Forbidden));
    assert_eq!(says(&worker, there), Err(Refusal::Missing));
    assert_eq!(
        says(&nora, "https://nora:pw@git.example.com/shop"),
        Err(Refusal::Unreadable)
    );
    says(&nora, there).unwrap();
    asks(&nora, shop, "verify").unwrap();
    assert_eq!(takes(&worker).unwrap().unwrap().remote, there);
}

/// A worker runs what others write: it learns nothing more of the team.
#[test]
fn a_worker_sees_nothing_else() {
    let up = Up::new();
    let nora = up.admin("Nora");
    let (team, shop) = shop(&nora);
    nora.writes(shop, "notes", 0, "secret").unwrap();
    let worker = up
        .join(&nora.invites(team, Role::Worker), "builder")
        .unwrap();
    let other = up.join(&nora.invites(team, Role::Worker), "other").unwrap();
    let job = asks(&nora, shop, "verify").unwrap();
    let missing = Err(Refusal::Missing);
    let keep = Keep {
        id: vyron_platform_core::ArtifactId::of([1; 32]),
        files: vec![Piece {
            path: "dist/a".into(),
            print: "a".repeat(64),
            size: 1,
            runs: false,
        }],
        made: "{}".into(),
    };
    let sends = |who: &One| {
        let sent: Result<Awaited, Refusal> =
            who.post(&format!("/v1/workspaces/{shop}/artifacts"), &keep);
        sent.map(|awaited| awaited.missing.len())
    };
    assert_eq!(sends(&worker), Err(Refusal::Missing), "it has no job there");
    takes(&worker).unwrap().unwrap();
    for one in [&worker, &other] {
        assert_eq!(one.reads(shop, "notes").map(|_| ()), missing);
        assert_eq!(one.writes(shop, "notes", 1, "x").map(|_| ()), missing);
        assert_eq!(jobs(one, shop).map(|_| ()), missing);
        assert_eq!(asks(one, shop, "verify").map(|_| ()), missing);
        assert_eq!(
            one.get::<Team>(&format!("/v1/teams/{team}")).map(|_| ()),
            missing
        );
        let all = one.get::<Artifacts>(&format!("/v1/workspaces/{shop}/artifacts"));
        assert_eq!(all.map(|_| ()), missing);
        assert!(
            one.get::<Me>("/v1/me").unwrap().teams[0]
                .workspaces
                .is_empty()
        );
    }
    // Only the one that has the job speaks of it, and gives what it made.
    assert_eq!(tells(&other, job, WorkState::Done, "").map(|_| ()), missing);
    assert_eq!(sends(&other), Err(Refusal::Missing));
    assert_eq!(sends(&worker), Ok(1));
    tells(&worker, job, WorkState::Done, "").unwrap();
    assert_eq!(sends(&worker), Err(Refusal::Missing), "it is over");
    // Someone of the team is not a worker, and takes nothing.
    assert_eq!(takes(&nora).map(|_| ()), Err(Refusal::Forbidden));
}

/// A worker that is gone does not keep a job for ever, nor one that starts
/// again.
#[test]
fn a_job_whose_worker_is_gone_is_lost() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicI64, Ordering};
    use vyron_server::store::{Caller, SILENT, Store};
    let up = Up::new();
    let nora = up.admin("Nora");
    let (team, shop) = shop(&nora);
    let worker = up
        .join(&nora.invites(team, Role::Worker), "builder")
        .unwrap();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    let time = Arc::new(AtomicI64::new(now.unwrap().as_secs() as i64));
    let clock = Arc::clone(&time);
    let store = Store::at(
        &vyron_server::kept(&up.folder),
        Box::new(move || clock.load(Ordering::Relaxed)),
    )
    .unwrap();
    let caller = |one: &One, name: &str| Caller {
        person: one.joined.person,
        device: one.joined.device,
        name: name.into(),
        admin: false,
    };
    let (her, it) = (caller(&nora, "Nora"), caller(&worker, "builder"));
    let first = store.ask_job(&her, shop, &ask("verify")).unwrap();
    let second = store.ask_job(&her, shop, &ask("package")).unwrap();
    let state = |id: JobId| {
        let job = store.job(&her, shop, id).unwrap();
        (job.state, job.why)
    };
    assert_eq!(store.take_job(&it).unwrap().unwrap().job, first);
    time.fetch_add(SILENT - 1, Ordering::Relaxed);
    assert_eq!(state(first).0, WorkState::Runs);
    time.fetch_add(2, Ordering::Relaxed);
    assert_eq!(state(first), (WorkState::Failed, Some(NotRun::Gone)));
    // It starts again: what it had is lost at once, and it takes the next.
    assert_eq!(store.take_job(&it).unwrap().unwrap().job, second);
    let third = store.ask_job(&her, shop, &ask("verify")).unwrap();
    assert_eq!(store.take_job(&it).unwrap().unwrap().job, third);
    assert_eq!(state(second), (WorkState::Failed, Some(NotRun::Gone)));
    let fourth = store.ask_job(&her, shop, &ask("verify")).unwrap();
    time.fetch_add(25 * 3600, Ordering::Relaxed);
    assert_eq!(state(fourth), (WorkState::Stopped, Some(NotRun::Nobody)));
}

/// The file of a server made before there were workers is brought up to date
/// when it is opened, with what it holds; one of a later server is refused.
#[test]
fn a_server_of_before_opens_with_what_it_had() {
    use vyron_server::store::Store;
    let up = Up::new();
    let nora = up.admin("Nora");
    let (_, shop) = shop(&nora);
    let file = up.folder.join("before.db");
    up.store().copy_to(&file).unwrap();
    let sql = |text: &str| {
        let db = rusqlite::Connection::open(&file).unwrap();
        db.execute_batch(text).unwrap();
    };
    sql("DROP TABLE jobs; PRAGMA user_version = 1;");
    for time in ["first", "second"] {
        let store = Store::open(&file).unwrap_or_else(|e| panic!("{time}: {e}"));
        let caller = vyron_server::store::Caller {
            person: nora.joined.person,
            device: nora.joined.device,
            name: "Nora".into(),
            admin: true,
        };
        store.ask_job(&caller, shop, &ask("verify")).unwrap();
    }
    sql("PRAGMA user_version = 3;");
    let refused = Store::open(&file).err().unwrap();
    assert!(refused.contains("another version"), "{refused}");
}
